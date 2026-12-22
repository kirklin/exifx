// SPDX-License-Identifier: GPL-3.0-or-later
//! Pattern matching, substitution and transliteration.

use super::messages::match_operands;
use super::ops::{is_plain, single_part};
use super::{Interp, Matched, Place, R};
use crate::perl::ast::*;
use crate::perl::regex::{self, Captures, Regex};
use crate::perl::num::to_iv;
use crate::perl::pstr::Joined;
use crate::perl::{num, PStr, Sv};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

const MATCH: &str = "pattern match (m//)";
const SUBST: &str = "substitution (s///)";

/// `pos($x)`: where the next match with the modifier `g` starts.
pub(super) struct Position {
    /// Identifies the variable.
    owner: (usize, PStr),
    /// The variable itself, so that its address isn't used for another one.
    place: Place,
    /// The string that was matched. The position isn't valid any more if the variable has
    /// another value.
    text: PStr,
    pos: usize,
    /// The last match was empty, so the next one can't be empty at the same position.
    empty: bool,
}

impl Position {
    /// Does anything else still refer to the variable?
    fn is_used(&self) -> bool {
        match &self.place {
            Place::Cell(c) => Rc::strong_count(c) > 1,
            Place::Index(a, _) => Rc::strong_count(a) > 1,
            Place::Key(Sv::Hash(h), _) => Rc::strong_count(h) > 1,
            _ => true,
        }
    }
}

/// The variable at a place.
fn owner(p: &Place) -> Option<(usize, PStr)> {
    Some(match p {
        Place::Cell(c) => (Rc::as_ptr(c) as *const u8 as usize, PStr::EMPTY),
        Place::Index(a, i) => (Rc::as_ptr(a) as *const u8 as usize, i.to_string().into()),
        Place::Key(h, k) => (h.addr(), k.clone()),
        _ => return None,
    })
}

/// Is this the same buffer (and not just an equal string)?
fn is_same(a: &PStr, b: &PStr) -> bool {
    a.as_ptr() == b.as_ptr() && a.len() == b.len()
}

impl Interp<'_> {
    // ---- pos -------------------------------------------------------------------------------------

    fn find_position(&mut self, p: &Place, text: &PStr) -> Option<&mut Position> {
        let owner = owner(p)?;
        let i = self.positions.iter().position(|x| x.owner == owner)?;
        if !is_same(&self.positions[i].text, text) {
            self.positions.swap_remove(i);
            return None;
        }
        self.positions.get_mut(i)
    }

    /// A variable gets another value, so it has no position any more.
    pub(super) fn forget_position(&mut self, p: &Place) {
        if !self.positions.is_empty() {
            self.save_position(p, &PStr::EMPTY, None);
        }
    }

    /// Where the next match of `m//g` starts, and whether the last one was empty.
    fn next_position(&mut self, m: &Match, p: &Place, text: &PStr) -> (usize, bool) {
        let known = match p {
            Place::Const(_) => m.constant.borrow().as_ref().filter(|(old, _)| old == text).map(|(_, pos)| *pos),
            _ => self.find_position(p, text).map(|x| (x.pos, x.empty)),
        };
        known.unwrap_or_default()
    }

    /// Remember where the next match starts.
    fn keep_position(&mut self, m: &Match, p: &Place, text: &PStr, new: Option<(usize, bool)>) {
        match p {
            Place::Const(_) => *m.constant.borrow_mut() = new.map(|pos| (text.clone(), pos)),
            _ => self.save_position(p, text, new),
        }
    }

    fn save_position(&mut self, p: &Place, text: &PStr, new: Option<(usize, bool)>) {
        let Some(owner) = owner(p) else { return };
        self.positions.retain(|x| x.owner != owner && x.is_used());
        if let Some((pos, empty)) = new {
            self.positions.push(Position { owner, place: p.clone(), text: text.clone(), pos, empty });
        }
    }

    /// `pos($x)`
    pub(super) fn position(&mut self, p: &Place) -> R<Option<usize>> {
        let text = self.load(p)?;
        let Sv::Str(text) = text else { return Ok(None) };
        Ok(self.find_position(p, &text).map(|x| text.char_position(x.pos)))
    }

    /// `pos($x) = $v`
    pub(super) fn set_position(&mut self, p: &Place, v: &Sv) -> R<()> {
        let old = self.load(p)?;
        let text = match old {
            Sv::Str(s) => s,
            v => {
                // the position is only known for strings
                let s = self.text(&v)?;
                self.store(p, Sv::Str(s.clone()))?;
                s
            }
        };
        let new = v.clone().defined().map(|v| {
            let n = num::to_iv(&v);
            let len = text.char_count() as i64;
            let n = if n < 0 { (n + len).max(0) } else { n.min(len) };
            (text.byte_position(n as usize), false)
        });
        self.save_position(p, &text, new);
        Ok(())
    }

    // ---- patterns ----------------------------------------------------------------------------------

    /// The compiled regular expression of a pattern.
    pub(super) fn regex(&mut self, p: &Pattern) -> R<Arc<Regex>> {
        if let Some(r) = p.compiled.get() {
            return Ok(r.clone());
        }
        let v = match &p.src {
            // a pattern that consists of one variable may be a compiled one
            Expr::Interp(parts) if parts.len() == 1 => {
                let v = self.scalar(&parts[0])?;
                if v.is_undef() {
                    self.uninitialized(&parts[0], "regexp compilation", true)?;
                }
                v
            }
            Expr::Interp(parts) | Expr::Concat(parts) => {
                let mut out = Joined::default();
                for part in parts {
                    let v = self.scalar(part)?;
                    if v.is_undef() {
                        self.uninitialized_operand(part, "regexp compilation", &parts.iter().collect::<Vec<_>>(), true)?;
                    }
                    match self.overloaded_pattern(&v)? {
                        Some(r) => out.push(&Sv::Regex(r).to_pstr()),
                        None if v.is_ref() => out.push(&self.text(&v)?),
                        None => v.add_to(&mut out),
                    }
                }
                out.finish().into()
            }
            e => self.scalar(e)?,
        };
        let v = match v {
            // (a reference to a pattern can be used as well)
            Sv::Ref(r) if matches!(&*r.borrow(), Sv::Regex(_)) => r.borrow().clone(),
            v => self.overloaded_pattern(&v)?.map_or(v, Sv::Regex),
        };
        if let Sv::Regex(r) = &v {
            // (it keeps its own modifiers)
            return Ok(r.clone());
        }
        let src = self.text(&v)?;
        if let Some((old, r)) = &*p.last.borrow() {
            if *old == src && old.is_utf8() == src.is_utf8() {
                return Ok(r.clone());
            }
        }
        let r = if p.constant {
            Regex::new(&src, p.flags).map(Arc::new)
        } else {
            Regex::cached(&src, p.flags)
        };
        let r = r.map_err(|e| self.die(e))?;
        for w in r.warnings() {
            self.warn(w)?;
        }
        if p.constant {
            let _ = p.compiled.set(r.clone());
        } else {
            *p.last.borrow_mut() = Some((src, r.clone()));
        }
        Ok(r)
    }

    /// The expression for a match. An empty pattern stands for the last one that matched.
    fn match_regex(&mut self, p: &Pattern) -> R<Arc<Regex>> {
        let r = self.regex(p)?;
        if r.source().is_empty() {
            if let Some(last) = self.matched.as_ref().and_then(|m| m.regex.clone()) {
                return Ok(last);
            }
        }
        Ok(r)
    }

    /// Set the variables `$1` etc.
    pub(super) fn set_matched(&mut self, text: &PStr, c: &Captures<'_>, regex: &Arc<Regex>) {
        let spans = (0..c.len()).map(|i| c.span(i).map(|s| (s.start, s.end))).collect();
        let last_closed = c.last_closed_group();
        self.matched = Some(Rc::new(Matched { text: text.clone(), spans, last_closed, regex: Some(regex.clone()) }));
    }

    /// The string to be matched, the variable that has it, and the regular expression.
    fn target(&mut self, m: &Match) -> R<(PStr, Option<Place>, Arc<Regex>)> {
        let e = m.target.as_ref().unwrap_or(&Expr::Topic);
        if !m.global {
            let v = self.scalar(e)?;
            let regex = self.match_regex(&m.pattern)?;
            if v.is_undef() {
                self.uninitialized_operand(e, MATCH, &match_operands(m.target.as_ref(), &m.pattern), true)?;
            }
            return Ok((self.text(&v)?, None, regex));
        }
        let p = self.place(e)?;
        let v = self.load(&p)?;
        let regex = self.match_regex(&m.pattern)?;
        if v.is_undef() {
            self.uninitialized_operand(e, MATCH, &match_operands(m.target.as_ref(), &m.pattern), true)?;
        }
        let text = match v {
            Sv::Str(s) => s,
            v => {
                let s = self.text(&v)?;
                if v.is_defined() && !v.is_ref() {
                    // keep the string, because the position belongs to it
                    if owner(&p).is_some() {
                        self.store(&p, Sv::Str(s.clone()))?;
                    }
                }
                s
            }
        };
        Ok((text, Some(p), regex))
    }

    /// The match for a pattern without the modifier `g`. It starts at the position of the last one if it has a `\G`.
    fn first_match<'t>(&mut self, m: &Match, text: &'t PStr, r: &Regex) -> R<Option<Captures<'t>>> {
        if self.positions.is_empty() || memchr::memmem::find(r.source(), b"\\G").is_none() {
            return Ok(r.captures(text));
        }
        let p = self.place(m.target.as_ref().unwrap_or(&Expr::Topic))?;
        let pos = self.find_position(&p, text).map_or(0, |x| x.pos);
        Ok(r.next_match(text, pos, false))
    }

    /// `m//` in scalar context
    pub(super) fn match_scalar(&mut self, m: &Match) -> R<Sv> {
        match &m.once {
            None => self.match_next(m),
            Some(done) if done.get() => Ok(Sv::bool(false)),
            Some(done) => {
                let r = self.match_next(m)?;
                done.set(r.truthy());
                Ok(r)
            }
        }
    }

    fn match_next(&mut self, m: &Match) -> R<Sv> {
        let (text, place, r) = self.target(m)?;
        let Some(place) = place else {
            let Some(c) = self.first_match(m, &text, &r)? else { return Ok(Sv::bool(false)) };
            self.set_matched(&text, &c, &r);
            return Ok(Sv::bool(true));
        };
        let (pos, empty) = self.next_position(m, &place, &text);
        match r.next_match(&text, pos, empty) {
            Some(c) => {
                self.keep_position(m, &place, &text, Some((c.end(), c.zero_length())));
                self.set_matched(&text, &c, &r);
                Ok(Sv::bool(true))
            }
            None => {
                if !m.keep_pos {
                    self.keep_position(m, &place, &text, None);
                }
                Ok(Sv::bool(false))
            }
        }
    }

    /// `m//` in list context
    pub(super) fn match_list(&mut self, m: &Match, out: &mut Vec<Sv>) -> R<()> {
        match &m.once {
            None => self.match_all(m, out),
            Some(done) if done.get() => Ok(()),
            Some(done) => {
                let before = out.len();
                self.match_all(m, out)?;
                done.set(out.len() > before);
                Ok(())
            }
        }
    }

    fn match_all(&mut self, m: &Match, out: &mut Vec<Sv>) -> R<()> {
        let (text, place, r) = self.target(m)?;
        let group = |text: &PStr, c: &Captures<'_>, i: usize| c.span(i).map_or(Sv::Undef, |s| Sv::Str(text.slice(s)));
        let Some(place) = place else {
            let Some(c) = self.first_match(m, &text, &r)? else { return Ok(()) };
            self.set_matched(&text, &c, &r);
            if c.len() == 1 {
                out.push(Sv::Int(1));
            } else {
                let text = self.new_text(text.clone());
                out.extend((1..c.len()).map(|i| group(&text, &c, i)));
            }
            return Ok(());
        };
        let (mut pos, mut empty) = self.next_position(m, &place, &text);
        let mut last = None;
        while let Some(c) = r.next_match(&text, pos, empty) {
            if c.len() == 1 {
                out.push(group(&text, &c, 0));
            } else {
                out.extend((1..c.len()).map(|i| group(&text, &c, i)));
            }
            (pos, empty) = (c.end(), c.zero_length());
            last = Some(c);
        }
        if let Some(c) = &last {
            self.set_matched(&text, c, &r);
        }
        self.keep_position(m, &place, &text, if m.keep_pos { last.map(|_| (pos, empty)) } else { None });
        Ok(())
    }

    /// `s///`
    pub(super) fn substitute(&mut self, s: &Subst) -> R<Sv> {
        let target = s.target.as_ref().unwrap_or(&Expr::Topic);
        let place = if s.copy { Place::Temp(self.scalar(target)?) } else { self.place(target)? };
        let v = self.load(&place)?;
        let r = self.match_regex(&s.pattern)?;
        let is_undef = v.is_undef();
        if is_undef {
            self.create(&place)?;
            self.uninitialized(target, SUBST, true)?;
        }
        let text = self.text(&v)?;
        // (this keeps its type if nothing is replaced)
        let copied = s.copy.then_some(v);
        let mut out = Joined::default();
        let (mut pos, mut empty) = (0, false);
        let mut n = 0i64;
        while let Some(c) = r.next_match(&text, pos, empty) {
            n += 1;
            if n == 1 && is_undef {
                // (Perl converts the value a second time)
                match s.copy {
                    true => self.warn_undefined(None, SUBST)?,
                    false => self.uninitialized(target, SUBST, true)?,
                }
            }
            out.push_part(&text, pos..c.start());
            match &s.with {
                Expr::Const(Sv::Str(with)) => {
                    out.push(with);
                    if !s.global {
                        self.set_matched(&text, &c, &r);
                    }
                }
                with => {
                    self.set_matched(&text, &c, &r);
                    let matched = self.matched.clone();
                    // (a string that consists of one variable isn't made first)
                    let with = single_part(with);
                    let v = self.scalar(with)?;
                    if v.is_undef() {
                        // the value of a variable is known before the first match
                        let known = is_plain(with) || matches!(with, Expr::Group(_));
                        self.uninitialized(with, if known { SUBST } else { "substitution iterator" }, true)?;
                    }
                    if v.is_ref() { out.push(&self.text(&v)?) } else { v.add_to(&mut out) }
                    self.matched = matched;
                }
            }
            (pos, empty) = (c.end(), c.zero_length());
            if !s.global {
                break;
            }
            if n == 1 || matches!(s.with, Expr::Const(_)) {
                self.set_matched(&text, &c, &r);
            }
        }
        if n == 0 {
            return Ok(copied.unwrap_or(Sv::bool(false)));
        }
        out.push_part(&text, pos..text.len());
        let new = Sv::Str(out.finish());
        if s.copy {
            return Ok(new);
        }
        self.store(&place, new)?;
        Ok(Sv::Int(n))
    }

    /// Create the element of an array or hash that is about to be changed.
    fn create(&mut self, place: &Place) -> R<()> {
        match place {
            Place::Index(..) | Place::Key(Sv::Hash(_), _) => self.store(place, Sv::Undef),
            _ => Ok(()),
        }
    }

    /// Warn about an undefined operand of `tr///`. Elements aren't named here.
    fn uninitialized_target(&mut self, e: &Expr, op: &str) -> R<()> {
        if is_plain(e) { self.uninitialized(e, op, true) } else { self.warn_undefined(None, op) }
    }

    /// `tr///`
    pub(super) fn transliterate(&mut self, t: &Trans) -> R<Sv> {
        const OP: &str = "transliteration (tr///)";
        let target = t.target.as_ref().unwrap_or(&Expr::Topic);
        if t.count_only || t.copy {
            let v = self.scalar(target)?;
            if v.is_undef() {
                self.uninitialized_target(target, OP)?;
            }
            let s = self.text(&v)?;
            return Ok(if t.copy { Sv::Str(t.tr.apply_to(&s).0) } else { t.tr.count_chars(&s).into() });
        }
        let place = self.place(target)?;
        let v = self.load(&place)?;
        if v.is_undef() {
            self.create(&place)?;
            self.uninitialized_target(target, OP)?;
            return Ok(Sv::Int(0));
        }
        let old = self.text(&v)?;
        drop(v);
        let (new, n) = t.tr.apply_to(&old);
        if new != old {
            self.store(&place, Sv::Str(new))?;
        }
        Ok(n.into())
    }

    /// `split /pattern/, $text, $limit`
    pub(super) fn split(&mut self, args: &[Expr], count: Option<usize>) -> R<Vec<Sv>> {
        let [pattern, text, limit @ ..] = args else { return Ok(Vec::new()) };
        let words = match pattern {
            Expr::Const(_) => None,
            Expr::Pattern(p) => {
                // an expression that gives a single space means the same as a constant
                match &p.src {
                    Expr::Const(_) => Some(self.regex(p)?),
                    e if !matches!(e, Expr::Interp(_) | Expr::Concat(_)) || matches!(p.flags, "" | "u") => {
                        let v = self.scalar(e)?;
                        let is_space = v.as_pstr().is_some_and(|s| *s == " ") && !p.from_slashes;
                        if is_space { None } else { Some(self.regex(p)?) }
                    }
                    _ => Some(self.regex(p)?),
                }
            }
            _ => None,
        };
        let v = self.scalar(text)?;
        if v.is_undef() {
            self.uninitialized(text, "split", true)?;
        }
        let text = self.text(&v)?;
        let text = self.with_rules(text);
        self.check_end(&text, "split")?;
        let limit = match (count, limit.first()) {
            (Some(n), _) => n as i64 + 1,
            (None, Some(e)) => to_iv(&self.scalar(e)?),
            (None, None) => 0,
        };
        Ok(match words {
            Some(r) => r.split_sv(&text, limit),
            None => regex::split_words_limit(&text, limit, self.line.unicode_strings).into_iter().map(Sv::Str).collect(),
        })
    }
}

thread_local! {
    /// The patterns `m?...?` of each package
    static SINGLE_MATCHES: RefCell<Vec<(Rc<str>, Weak<Cell<bool>>)>> = const { RefCell::new(Vec::new()) };
}

/// The state of a pattern `m?...?` in a package.
pub(in crate::perl) fn new_single_match(package: &Rc<str>) -> Rc<Cell<bool>> {
    let done = Rc::default();
    SINGLE_MATCHES.with_borrow_mut(|l| {
        l.retain(|(_, d)| d.strong_count() > 0);
        l.push((package.clone(), Rc::downgrade(&done)));
    });
    done
}

/// `reset`: the patterns `m?...?` of a package can match again.
pub(super) fn forget_single_matches(package: &str) {
    SINGLE_MATCHES.with_borrow(|l| {
        l.iter().filter(|(p, _)| **p == *package).filter_map(|(_, d)| d.upgrade()).for_each(|d| d.set(false));
    });
}
