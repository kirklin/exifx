// SPDX-License-Identifier: GPL-3.0-or-later
//! Pattern matching, substitution and transliteration.

use super::{Interp, Matched, Place, R};
use crate::perl::ast::*;
use crate::perl::regex::{self, Captures, Regex};
use crate::perl::{num, objects, PStr, Sv};
use std::rc::Rc;
use std::sync::Arc;

const MATCH: &str = "pattern match (m//)";
const SUBST: &str = "substitution (s///)";

/// `pos($x)`: where the next match with the modifier `g` starts.
pub(super) struct Position {
    /// Identifies the variable.
    owner: (usize, PStr),
    /// The string that was matched. The position isn't valid any more if the variable has
    /// another value.
    text: PStr,
    pos: usize,
    /// The last match was empty, so the next one can't be empty at the same position.
    empty: bool,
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

    fn save_position(&mut self, p: &Place, text: &PStr, new: Option<(usize, bool)>) {
        let Some(owner) = owner(p) else { return };
        self.positions.retain(|x| x.owner != owner);
        if let Some((pos, empty)) = new {
            self.positions.push(Position { owner, text: text.clone(), pos, empty });
        }
    }

    /// `pos($x)`
    pub(super) fn position(&mut self, p: &Place) -> R<Option<usize>> {
        let text = self.load(p)?;
        let Sv::Str(text) = text else { return Ok(None) };
        Ok(self.find_position(p, &text).map(|x| x.pos))
    }

    /// `pos($x) = $v`
    pub(super) fn set_position(&mut self, p: &Place, v: &Sv) -> R<()> {
        let old = self.load(p)?;
        let text = match old {
            Sv::Str(s) => s,
            v => {
                // the position is only known for strings
                let s = objects::text(&v);
                self.store(p, Sv::Str(s.clone()))?;
                s
            }
        };
        let new = v.clone().defined().map(|v| {
            let n = num::to_iv(&v);
            let len = text.len() as i64;
            let n = if n < 0 { (n + len).max(0) } else { n.min(len) };
            (n as usize, false)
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
            Expr::Interp(parts) => {
                let mut out = Vec::new();
                for part in parts {
                    let v = self.scalar(part)?;
                    if v.is_undef() {
                        self.uninitialized(part, "regexp compilation", false)?;
                    }
                    if v.is_ref() { out.extend_from_slice(&objects::text(&v)) } else { v.append_to(&mut out) }
                }
                out.into()
            }
            e => self.scalar(e)?,
        };
        let v = match v {
            // (a reference to a pattern can be used as well)
            Sv::Ref(r) if matches!(&*r.borrow(), Sv::Regex(_)) => r.borrow().clone(),
            v => v,
        };
        if let Sv::Regex(r) = &v {
            if p.flags.is_empty() {
                return Ok(r.clone());
            }
        }
        let src = objects::text(&v);
        if let Some((old, r)) = &*p.last.borrow() {
            if *old == src {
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
    fn set_matched(&mut self, text: &PStr, c: &Captures<'_>, regex: &Arc<Regex>) {
        let spans = (0..c.len()).map(|i| c.span(i).map(|s| (s.start, s.end))).collect();
        self.matched = Some(Rc::new(Matched { text: text.clone(), spans, regex: Some(regex.clone()) }));
    }

    /// The string to be matched, and the variable that has it.
    fn target(&mut self, e: Option<&Expr>, global: bool, op: &str) -> R<(PStr, Option<Place>)> {
        let e = e.unwrap_or(&Expr::Topic);
        if !global {
            let v = self.scalar(e)?;
            if v.is_undef() {
                self.uninitialized(e, op, true)?;
            }
            return Ok((objects::text(&v), None));
        }
        let p = self.place(e)?;
        let v = self.load(&p)?;
        if v.is_undef() {
            self.uninitialized(e, op, true)?;
        }
        let text = match v {
            Sv::Str(s) => s,
            v => {
                let s = objects::text(&v);
                if v.is_defined() && !v.is_ref() {
                    // keep the string, because the position belongs to it
                    if owner(&p).is_some() {
                        self.store(&p, Sv::Str(s.clone()))?;
                    }
                }
                s
            }
        };
        Ok((text, Some(p)))
    }

    /// `m//` in scalar context
    pub(super) fn match_scalar(&mut self, m: &Match) -> R<Sv> {
        let (text, place) = self.target(m.target.as_ref(), m.global, MATCH)?;
        let r = self.match_regex(&m.pattern)?;
        let Some(place) = place else {
            let Some(c) = r.captures(&text) else { return Ok(Sv::bool(false)) };
            self.set_matched(&text, &c, &r);
            return Ok(Sv::bool(true));
        };
        let (pos, empty) = self.find_position(&place, &text).map_or((0, false), |p| (p.pos, p.empty));
        match r.next_match(&text, pos, empty) {
            Some(c) => {
                self.save_position(&place, &text, Some((c.end(), c.zero_length())));
                self.set_matched(&text, &c, &r);
                Ok(Sv::bool(true))
            }
            None => {
                if !m.keep_pos {
                    self.save_position(&place, &text, None);
                }
                Ok(Sv::bool(false))
            }
        }
    }

    /// `m//` in list context
    pub(super) fn match_list(&mut self, m: &Match, out: &mut Vec<Sv>) -> R<()> {
        let (text, place) = self.target(m.target.as_ref(), m.global, MATCH)?;
        let r = self.match_regex(&m.pattern)?;
        let group = |text: &PStr, c: &Captures<'_>, i: usize| c.span(i).map_or(Sv::Undef, |s| Sv::Str(text.slice(s)));
        let Some(place) = place else {
            let Some(c) = r.captures(&text) else { return Ok(()) };
            self.set_matched(&text, &c, &r);
            if c.len() == 1 {
                out.push(Sv::Int(1));
            } else {
                let text = self.new_text(text.clone());
                out.extend((1..c.len()).map(|i| group(&text, &c, i)));
            }
            return Ok(());
        };
        let (mut pos, mut empty) = self.find_position(&place, &text).map_or((0, false), |p| (p.pos, p.empty));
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
        self.save_position(&place, &text, if m.keep_pos { last.map(|_| (pos, empty)) } else { None });
        Ok(())
    }

    /// `s///`
    pub(super) fn substitute(&mut self, s: &Subst) -> R<Sv> {
        let target = s.target.as_ref().unwrap_or(&Expr::Topic);
        let place = if s.copy { Place::Temp(self.scalar(target)?) } else { self.place(target)? };
        let v = self.load(&place)?;
        if v.is_undef() {
            self.uninitialized(target, SUBST, true)?;
        }
        let text = objects::text(&v);
        drop(v);
        let r = self.match_regex(&s.pattern)?;
        let mut out: Vec<u8> = Vec::new();
        let (mut pos, mut empty) = (0, false);
        let mut n = 0i64;
        while let Some(c) = r.next_match(&text, pos, empty) {
            n += 1;
            out.extend_from_slice(text.get(pos..c.start()).unwrap_or(&[]));
            match &s.with {
                Expr::Const(Sv::Str(with)) => {
                    out.extend_from_slice(with);
                    if !s.global {
                        self.set_matched(&text, &c, &r);
                    }
                }
                with => {
                    self.set_matched(&text, &c, &r);
                    let matched = self.matched.clone();
                    let v = self.scalar(with)?;
                    if v.is_undef() {
                        self.uninitialized(with, "substitution iterator", true)?;
                    }
                    if v.is_ref() { out.extend_from_slice(&objects::text(&v)) } else { v.append_to(&mut out) }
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
            return Ok(if s.copy { Sv::Str(text) } else { Sv::bool(false) });
        }
        out.extend_from_slice(text.get(pos..).unwrap_or(&[]));
        if s.copy {
            return Ok(Sv::from(out));
        }
        self.store(&place, Sv::from(out))?;
        Ok(Sv::Int(n))
    }

    /// `tr///`
    pub(super) fn transliterate(&mut self, t: &Trans) -> R<Sv> {
        const OP: &str = "transliteration (tr///)";
        let target = t.target.as_ref().unwrap_or(&Expr::Topic);
        if t.count_only || t.copy {
            let v = self.scalar(target)?;
            if v.is_undef() {
                self.uninitialized(target, OP, true)?;
            }
            let mut s = objects::text(&v).into_vec();
            let n = t.tr.apply(&mut s);
            return Ok(if t.copy { Sv::from(s) } else { n.into() });
        }
        let place = self.place(target)?;
        let v = self.load(&place)?;
        if v.is_undef() {
            self.uninitialized(target, OP, true)?;
            return Ok(Sv::Int(0));
        }
        let old = objects::text(&v);
        drop(v);
        let mut s = old.to_vec();
        let n = t.tr.apply(&mut s);
        if s != old[..] {
            self.store(&place, Sv::from(s))?;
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
                    e if !matches!(e, Expr::Interp(_)) || p.flags.is_empty() => {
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
        let text = objects::text(&v);
        let limit = match limit.first() {
            Some(e) => self.scalar(e)?.to_int(),
            // (Perl only splits as much as is needed)
            None => count.map_or(0, |n| n as i64 + 1),
        };
        Ok(match words {
            Some(r) => r.split_sv(&text, limit),
            None => regex::split_words_limit(&text, limit).into_iter().map(Sv::Str).collect(),
        })
    }
}
