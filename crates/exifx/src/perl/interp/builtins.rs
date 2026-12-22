// SPDX-License-Identifier: GPL-3.0-or-later
//! Built-in functions.

use super::handles::selected;
use super::lists::Item;
use super::{Called, Interp, Place, Want, R};
use crate::perl::ast::*;
use crate::perl::modules::restricted;
use crate::perl::symtab;
use crate::perl::num::to_iv;
use crate::perl::pstr::Joined;
use crate::perl::unicode::cases::{self, Case};
use crate::perl::{
    num, objects, overload, pack, prototypes, pstr, sprintf, time, utf8, ArrayRef, CodeRef, PStr, Sv,
};
use crate::pcat;
use std::cell::Cell;

/// Most bits that `vec` can access at once.
const MAX_BITS: usize = 64;

impl Interp<'_> {
    /// Evaluate an argument that is used as a string. `sole` says that no other argument could be
    /// undefined.
    pub(super) fn string_arg(&mut self, e: &Expr, op: &str, sole: bool) -> R<PStr> {
        let s = match self.scalar(e)? {
            Sv::Str(s) => s,
            v => {
                if v.is_undef() {
                    self.uninitialized(e, op, sole)?;
                }
                self.text(&v)?
            }
        };
        Ok(if s.is_utf8() { self.with_rules(s) } else { s })
    }

    /// A string of characters as functions see it: `use bytes` gives them the bytes that are stored.
    pub(super) fn with_rules(&self, s: PStr) -> PStr {
        if self.line.bytes { s.with_utf8(false) } else { s }
    }

    /// The warnings about the malformed character at the start of a string.
    fn warn_malformed(&mut self, s: &[u8], op: &str) -> R<()> {
        utf8::malformed_messages(s).iter().try_for_each(|message| self.warn(format!("{message} in {op}")))
    }

    /// The warning if the last character of a string isn't complete.
    pub(super) fn check_end(&mut self, s: &PStr, op: &str) -> R<()> {
        if s.is_utf8() && utf8::ends_early(s) {
            self.warn(format!("Malformed UTF-8 character (unexpected end of string) in {op}"))?;
        }
        Ok(())
    }

    /// `lc`, `uc`...: the letters that are changed in strings of bytes depend on `use feature 'unicode_strings'`.
    fn change_case(&mut self, e: &Expr, f: Func) -> R<PStr> {
        let s = self.string_arg(e, f.desc(), true)?;
        if s.is_utf8() && !s.is_ascii() {
            let is_first = matches!(f, Func::Ucfirst | Func::Lcfirst);
            if let Some(at) = utf8::find_malformed(&s).filter(|at| *at == 0 || !is_first) {
                self.warn_malformed(&s[at..], f.desc())?;
                return Err(self.die("Malformed UTF-8 character (fatal)"));
            }
        }
        if self.line.unicode_strings && !s.is_ascii() {
            let (case, only_first) = match f {
                Func::Uc => (Case::Upper, false),
                Func::Lc => (Case::Lower, false),
                Func::Fc => (Case::Fold, false),
                Func::Ucfirst => (Case::Title, true),
                _ => (Case::Lower, true),
            };
            return Ok(cases::change_bytes(&s, case, only_first));
        }
        Ok(match f {
            Func::Uc => s.uc(),
            Func::Fc if s.is_utf8() => cases::change(&s, Case::Fold),
            Func::Lc | Func::Fc => s.lc(),
            Func::Ucfirst => s.ucfirst(),
            _ => s.lcfirst(),
        })
    }

    /// Evaluate an argument that is used as a number.
    pub(super) fn number_arg(&mut self, e: &Expr, op: &str) -> R<Sv> {
        let v = self.scalar(e)?;
        let v = self.number_if_object(v)?;
        self.check_number(&v, e, op)?;
        Ok(self.number_of_text(&v).unwrap_or(v))
    }

    /// Same for a function with several arguments, which are all given in `all`.
    fn number_of(&mut self, e: &Expr, op: &str, all: &[Expr]) -> R<Sv> {
        let v = self.scalar(e)?;
        let v = self.number_if_object(v)?;
        self.check_operand(&v, e, op, &all.iter().collect::<Vec<_>>())?;
        Ok(v)
    }

    /// Same for a function that needs a floating point number.
    fn float_of(&mut self, e: &Expr, op: &str, all: &[Expr]) -> R<f64> {
        let v = self.scalar(e)?;
        let v = self.number_if_object(v)?;
        self.check_float(&v, e, op, all)?;
        Ok(v.to_num())
    }

    /// Warn if the value of an argument isn't a floating point number.
    fn check_float(&mut self, v: &Sv, e: &Expr, op: &str, all: &[Expr]) -> R<()> {
        if matches!(v, Sv::Str(s) if num::looks_like_float(s)) {
            return Ok(());
        }
        self.check_operand(v, e, op, &all.iter().collect::<Vec<_>>())
    }

    /// Run something that may give warnings without a position, and issue them properly. The
    /// arguments (and the one before them) are needed to find the names of undefined variables, and
    /// strings that were used as numbers before.
    pub(super) fn with_warnings<T>(
        &mut self,
        first: Option<&Expr>,
        args: &[Expr],
        values: &[Sv],
        op: &str,
        f: impl FnOnce() -> T,
    ) -> R<T> {
        // (the pragmas for this statement decide which of them are issued)
        let old = symtab::enable_warnings(true);
        let (r, warnings) = crate::perl::collect_warnings(f);
        symtab::enable_warnings(old);
        let mut undefined = values.iter().enumerate().filter(|(_, v)| v.is_undef()).map(|(i, _)| i);
        let mut next = 0;
        // variables that have been used before in the same list
        let mut seen: Vec<Place> = Vec::new();
        for w in warnings {
            let text = w.slice(..w.len() - usize::from(w.ends_with(b"\n")));
            if text.starts_with(b"Use of uninitialized value") {
                match undefined.next() {
                    Some(i) => self.uninitialized_item(first, args, i, op)?,
                    None => self.warn(&text)?,
                }
                continue;
            }
            if let Some(shown) = text.strip_prefix(b"Argument \"") {
                let is_it = |v: &Sv| match v {
                    Sv::Str(s) => {
                        let end = shown.strip_prefix(&num::displayed(s)[..]);
                        end.is_some_and(|e| e.starts_with(b"\" isn't numeric")) && !num::looks_like_number(s)
                    }
                    _ => false,
                };
                if let Some(i) = values.iter().skip(next).position(is_it) {
                    let i = i + next;
                    next = i + 1;
                    if let Sv::Str(s) = &values[i] {
                        if !self.used_as_number(s) {
                            let place = self.item(args, i).and_then(|item| self.place_of_item(item));
                            if let Some(p) = &place {
                                if seen.iter().any(|old| old.is_same(p)) {
                                    continue;
                                }
                                seen.push(p.clone());
                            }
                            self.remember_number(s, place);
                            self.warn(&text)?;
                        }
                        continue;
                    }
                }
            }
            self.warn(&text)?;
        }
        Ok(r)
    }

    /// The variable that an item of a list comes from.
    fn place_of_item(&mut self, item: Item) -> Option<Place> {
        match item {
            Item::Expr(e) if super::calls::is_variable(e) => self.place(e).ok(),
            Item::Index(a, i) => Some(Place::Index(self.array(a, false).ok()??, usize::try_from(i).ok()?)),
            _ => None,
        }
    }

    /// `prototype(\&f)` or `prototype("CORE::push")`
    fn prototype_of(&mut self, v: &Sv) -> R<Sv> {
        let text = v.to_text();
        if let Some(name) = text.strip_prefix("CORE::").filter(|_| !v.is_ref()) {
            return match prototypes::of_core(name) {
                Some(p) => Ok(p.map_or(Sv::Undef, Sv::str)),
                None => Err(self.die(format!("Can't find an opnumber for \"{name}\""))),
            };
        }
        Ok(self.code_of(v, false)?.prototype().into())
    }

    /// Call a built-in function in scalar context.
    pub(super) fn func(&mut self, f: Func, args: &[Expr]) -> R<Sv> {
        let op = f.desc();
        if overload::is_used() {
            if let Some(v) = self.overloaded_function(f, args)? {
                return Ok(v);
            }
        }
        Ok(match (f, args) {
            // ---- strings
            (Func::Length, [e]) => match self.scalar(e)? {
                Sv::Undef => Sv::Undef,
                Sv::Str(s) if !s.is_utf8() => s.len().into(),
                v => {
                    let s = self.text(&v)?;
                    let s = self.with_rules(s);
                    self.check_end(&s, op)?;
                    s.char_count().into()
                }
            },
            (Func::Substr, [e, start, rest @ ..]) => return self.substr(e, start, rest, args),
            (Func::Index | Func::Rindex, [text, what, rest @ ..]) => {
                let text = self.string_arg(text, op, false)?;
                let what = self.string_arg(what, op, false)?;
                let from = match rest.first() {
                    Some(e) => Some(to_iv(&self.number_of(e, op, args)?)),
                    None => None,
                };
                find_text(&text, &what, from, f == Func::Rindex).map_or(Sv::Int(-1), Sv::from)
            }
            (Func::Lc | Func::Uc | Func::Fc | Func::Ucfirst | Func::Lcfirst, [e]) => self.change_case(e, f)?.into(),
            (Func::Quotemeta, [e]) => {
                let s = self.string_arg(e, op, true)?;
                if self.line.unicode_strings && !s.is_ascii() {
                    // (only the way of storing it may change)
                    let quoted = super::super::quote_text(&s.upgraded());
                    let s = if s.is_utf8() { None } else { quoted.downgraded() };
                    return Ok(s.unwrap_or(quoted).into());
                }
                super::super::quote_text(&s).into()
            }
            (Func::Stringify, [e]) => Sv::Str(self.string_arg(e, op, true)?),
            (Func::Ord, [e]) => {
                let s = self.string_arg(e, op, true)?;
                let c = s.chars().next().unwrap_or(0);
                if c == 0 && s.is_utf8() && s.first().is_some_and(|b| *b != 0) {
                    self.warn_malformed(&s, op)?;
                }
                c.into()
            }
            (Func::Chr, [e]) => {
                let v = self.scalar(e)?;
                let v = self.number_if_object(v)?;
                if let Some(n) = num::special(&v) {
                    return Err(self.die(format!("Cannot chr {}", num::fmt_num(n))));
                }
                self.check_number(&v, e, op)?;
                match to_iv(&v) {
                    n @ 0..=0xff => vec![n as u8].into(),
                    n if self.line.bytes => vec![n as u8].into(),
                    _ if v.to_num() >= 9_223_372_036_854_775_807.0 => {
                        return Err(self.die(utf8::not_allowed_message(&format!("{:X}", num::to_uv(&v)), 16)));
                    }
                    n if n < 0 => {
                        self.warn(format!("Invalid negative number ({}) in chr", v.to_text()))?;
                        PStr::utf8("\u{fffd}").into()
                    }
                    n => PStr::from_chars([n as u64]).into(),
                }
            }
            (Func::Join, [sep, list @ ..]) => {
                let sep = self.scalar(sep)?;
                let items = self.values(list)?;
                // (the separator isn't used for a single item)
                if sep.is_undef() && items.len() != 1 {
                    self.uninitialized_operand(&args[0], op, &args.iter().collect::<Vec<_>>(), true)?;
                }
                return self.join(&sep, &items, op, args.first(), list);
            }
            (Func::Reverse, _) => {
                if args.is_empty() {
                    return Ok(self.string_arg(&Expr::Topic, op, true)?.reversed().into());
                }
                let items = self.values(args)?;
                self.join(&Sv::str(""), &items, op, None, args)?.to_pstr().reversed().into()
            }
            (Func::Sprintf, [format, list @ ..]) => {
                let format = self.string_arg(format, op, list.is_empty())?;
                let items = self.values(list)?;
                if items.iter().any(Sv::is_undef) {
                    self.create_items(list)?;
                }
                return self.sprintf(&format, &items, args.first(), list);
            }
            (Func::Pack, [template, list @ ..]) => {
                let template = self.string_arg(template, op, false)?;
                let items = self.values(list)?;
                let items = self.packed_values(&template, items)?;
                let r = self.with_warnings(args.first(), list, &items, op, || pack::try_pack(&template, &items))?;
                Sv::Str(r.map_err(|e| self.die(without_newline(&e)))?)
            }
            (Func::Unpack, [template, data @ ..]) => {
                let template = self.string_arg(template, op, false)?;
                let data = self.string_arg(data.first().unwrap_or(&Expr::Topic), op, false)?;
                let r = self.with_warnings(None, &[], &[], op, || pack::try_unpack1(&template, &data))?;
                r.map_err(|e| self.die(without_newline(&e)))?
            }
            (Func::Vec, [e, index, bits]) => {
                let s = self.string_arg(e, op, false)?;
                let index = self.number_of(index, op, args)?.to_int();
                let bits = self.number_of(bits, op, args)?.to_int();
                self.check_bits(bits)?;
                if index < 0 {
                    return Err(self.die("Negative offset to vec in lvalue context"));
                }
                Sv::uint(vec_get(&self.vec_bytes(&s)?, index as usize, bits as usize))
            }
            (Func::Hex | Func::Oct, [e]) => {
                let s = self.string_arg(e, op, true)?;
                let s = s.downgraded().ok_or_else(|| self.die(format!("Wide character in {op}")))?;
                self.with_warnings(None, &[], &[], op, || if f == Func::Hex { num::hex(&s) } else { num::oct(&s) })?
            }
            (Func::Chomp | Func::Chop, _) => return self.chomp(f, args),
            (Func::Study, [e]) => {
                self.scalar(e)?;
                Sv::bool(true)
            }

            // ---- numbers
            (Func::Int, [e]) => num::int(&self.number_arg(e, op)?),
            (Func::Abs, [e]) => num::abs(&self.number_arg(e, op)?),
            (Func::Sqrt, [e]) => {
                let n = self.float_of(e, op, args)?;
                if n < 0.0 {
                    return Err(self.die(format!("Can't take sqrt of {}", num::fmt_g(n, 6, false, false))));
                }
                n.sqrt().into()
            }
            (Func::Log, [e]) => {
                let n = self.float_of(e, op, args)?;
                if n <= 0.0 {
                    return Err(self.die(format!("Can't take log of {}", num::fmt_g(n, 6, false, false))));
                }
                n.ln().into()
            }
            (Func::Exp, [e]) => self.float_of(e, op, args)?.exp().into(),
            (Func::Sin, [e]) => self.float_of(e, op, args)?.sin().into(),
            (Func::Cos, [e]) => self.float_of(e, op, args)?.cos().into(),
            (Func::Atan2, [y, x]) => {
                let (y_value, x_value) = (self.scalar(y)?, self.scalar(x)?);
                self.check_float(&x_value, x, op, args)?;
                self.check_float(&y_value, y, op, args)?;
                let (y, x) = (y_value.to_num(), x_value.to_num());
                y.atan2(x).into()
            }
            (Func::Rand, _) => {
                let max = match args.first() {
                    Some(e) => self.float_of(e, op, args)?,
                    None => 1.0,
                };
                (random() * if max == 0.0 { 1.0 } else { max }).into()
            }
            (Func::Srand, _) => {
                let seed = match args.first() {
                    Some(e) => to_iv(&self.number_arg(e, op)?),
                    None => (time::now() * 1e6) as i64 & 0xffff_ffff,
                };
                seed_random(seed as u64);
                if seed == 0 { "0 but true".into() } else { seed.into() }
            }

            // ---- variables
            (Func::Defined, [e]) => Sv::bool(self.is_defined(e)?),
            (Func::Undef, _) => {
                if let Some(e) = args.first() {
                    self.undefine(e)?;
                }
                Sv::Undef
            }
            (Func::Scalar, [e]) => return self.scalar(e),
            (Func::Ref, [e]) => {
                let v = self.scalar(e)?;
                if v.is_ref() { objects::ref_type(&v).into() } else { Sv::str("") }
            }
            (Func::Prototype, [e]) => {
                let v = self.scalar(e)?;
                self.prototype_of(&v)?
            }
            (Func::Lock, [e]) => self.scalar(e)?,
            (Func::Tie, _) => self.tie(args)?,
            (Func::Tied, _) => self.tied(args)?,
            (Func::Untie, _) => self.untie(args)?,
            (Func::Bless, [e, rest @ ..]) => {
                let v = self.scalar(e)?;
                let class = match rest.first() {
                    Some(e) => {
                        let class = self.scalar(e)?;
                        if class.is_ref() && !overload::may_have(&class) {
                            return Err(self.die("Attempt to bless into a reference"));
                        }
                        if class.is_undef() {
                            self.uninitialized(e, "bless", true)?;
                        }
                        self.text(&class)?
                    }
                    None => PStr::from(&*self.package()),
                };
                let class = if class.is_empty() {
                    self.warn("Explicit blessing to '' (assuming package main)")?;
                    "main".into()
                } else {
                    class
                };
                if !objects::bless(&v, class) {
                    return Err(self.die("Can't bless non-reference value"));
                }
                v
            }
            (Func::Exists, [e]) => Sv::bool(self.exists(e)?),
            (Func::Pos, [e]) => {
                let p = self.place(e)?;
                self.position(&p)?.into()
            }

            // ---- arrays and hashes
            (Func::Push | Func::Unshift, _) => {
                let array = self.add_items(f, args)?;
                array.map_or(Ok(0), |a| self.array_len(&a))?.into()
            }
            (Func::Pop, _) => match self.array_arg(args.first().unwrap_or(&self.default_array()))? {
                Some(a) => self.array_pop(&a)?,
                None => Sv::Undef,
            },
            (Func::Shift, _) => {
                match self.array_of_shift(args)? {
                    Some(a) => {
                        let v = self.array_shift(&a)?;
                        if crate::perl::modules::keeps_arguments() {
                            self.keep_argument(&a, &v);
                        }
                        v
                    }
                    None => Sv::Undef,
                }
            }
            (Func::Delete, [e]) => {
                let mut l = Vec::new();
                self.delete(e, &mut l)?;
                l.pop().unwrap_or_default()
            }
            (Func::Keys | Func::Values, [e]) => match e {
                Expr::Array(a) => match self.array(a, true)? {
                    Some(a) => {
                        self.reset_iterator(a.addr());
                        self.array_len(&a)?.into()
                    }
                    None => Sv::Int(0),
                },
                Expr::Hash(h) => match self.hash(h, true)? {
                    Some(h) => {
                        self.reset_iterator(h.addr());
                        self.hash_len(&h)?.into()
                    }
                    None => Sv::Int(0),
                },
                _ => return Err(self.die(format!("Experimental {op} on scalar is now forbidden"))),
            },
            (Func::Require, [e]) => {
                let v = self.scalar(e)?;
                return self.require(&v);
            }

            // ---- errors
            (Func::Die, _) => {
                let items = self.values(args)?;
                return Err(self.die_with(&items, args)?);
            }
            (Func::Warn, _) => {
                let items = self.values(args)?;
                let err = symtab::eval_error().get();
                if let [v] = &items[..] {
                    if v.is_ref() && self.has_warning_handler() {
                        // (the function gets the object itself)
                        self.issue_warning_value(v.clone())?;
                        return Ok(Sv::Int(1));
                    }
                }
                let mut msg = match &items[..] {
                    [v] if v.is_ref() => self.text(v)?,
                    _ => self.join(&Sv::str(""), &items, op, None, args)?.to_pstr(),
                };
                if msg.is_empty() {
                    msg = match err.to_pstr() {
                        e if e.is_empty() => "Warning: something's wrong".into(),
                        e => pcat![e, "\t...caught"],
                    };
                }
                if !msg.ends_with(b"\n") {
                    msg = pcat![msg, self.at_line()];
                }
                self.issue_warning(msg)?;
                Sv::Int(1)
            }

            // ---- these return a list, of which only the length or the last item matters
            (Func::Split, _) => self.split(args, None)?.len().into(),
            (Func::Each, [e]) => self.next_pair(e, false)?.map(|(k, _)| k).unwrap_or_default(),
            (Func::Splice, _) => {
                let mut l = Vec::new();
                self.splice(args, &mut l)?;
                l.pop().unwrap_or_default()
            }
            (Func::Localtime | Func::Gmtime, _) => match self.broken_down(f, args)? {
                Some(t) => t.to_text().into(),
                None => Sv::Undef,
            },
            (Func::Time, _) => Sv::Int(time::now() as i64),
            (Func::Caller, _) => {
                let mut l = Vec::new();
                self.caller(args, &mut l)?;
                l.into_iter().next().unwrap_or_default()
            }
            _ => return self.file_func(f, args),
        })
    }

    /// Call a built-in function in list context.
    pub(super) fn func_list(&mut self, f: Func, args: &[Expr], out: &mut Vec<Sv>) -> R<()> {
        let op = f.desc();
        match (f, args) {
            (Func::Unpack, [template, data @ ..]) => {
                let template = self.string_arg(template, op, false)?;
                let data = self.string_arg(data.first().unwrap_or(&Expr::Topic), op, false)?;
                let r = self.with_warnings(None, &[], &[], op, || pack::try_unpack(&template, &data))?;
                out.extend(r.map_err(|e| self.die(without_newline(&e)))?);
            }
            (Func::Split, _) => out.extend(self.split(args, None)?),
            (Func::Reverse, _) => {
                let start = out.len();
                for a in args {
                    self.list(a, out)?;
                }
                out[start..].reverse();
            }
            (Func::Keys, [e]) => match e {
                Expr::Array(a) => {
                    let n = match self.array(a, true)? {
                        Some(a) => {
                            self.reset_iterator(a.addr());
                            self.array_len(&a)?
                        }
                        None => 0,
                    };
                    out.extend((0..n).map(Sv::from));
                }
                Expr::Hash(h) => {
                    if let Some(h) = self.hash(h, true)? {
                        self.reset_iterator(h.addr());
                        let object = if let Sv::Hash(h) = &h { h.tied() } else { None };
                        match object {
                            Some(object) => out.extend(self.tied_keys(&object)?),
                            None => out.extend(self.hash_keys(&h)?.into_iter().map(Sv::Str)),
                        }
                    }
                }
                _ => return Err(self.die(format!("Experimental {op} on scalar is now forbidden"))),
            },
            (Func::Values, [e]) => match e {
                Expr::Array(_) => self.list(e, out)?,
                Expr::Hash(h) => {
                    if let Some(h) = self.hash(h, true)? {
                        self.reset_iterator(h.addr());
                        match &h {
                            Sv::Hash(h) if !h.is_magical() => out.extend(h.borrow().values().cloned()),
                            h => {
                                let mut items = Vec::new();
                                self.hash_items(h, &mut items)?;
                                out.extend(items.into_iter().skip(1).step_by(2));
                            }
                        }
                    }
                }
                _ => return Err(self.die(format!("Experimental {op} on scalar is now forbidden"))),
            },
            (Func::Each, [e]) => {
                if let Some((k, v)) = self.next_pair(e, true)? {
                    out.extend([k, v]);
                }
            }
            (Func::Splice, _) => self.splice(args, out)?,
            (Func::Delete, [e]) => self.delete(e, out)?,
            (Func::Localtime | Func::Gmtime, _) => {
                if let Some(t) = self.broken_down(f, args)? {
                    out.extend(t.to_array().map(Sv::Int));
                }
            }
            (Func::Caller, _) => self.caller(args, out)?,
            (Func::Undef, []) => out.push(Sv::Undef),
            _ => {
                if !self.file_func_list(f, args, out)? {
                    let v = self.func(f, args)?;
                    out.push(v);
                }
            }
        }
        Ok(())
    }

    // ---- strings ---------------------------------------------------------------------------------

    /// `sprintf`, also for `printf`. `args` are the expressions for the values.
    pub(super) fn sprintf(&mut self, format: &PStr, values: &[Sv], first: Option<&Expr>, args: &[Expr]) -> R<Sv> {
        // (objects are rare, but their text includes their class)
        let texts: Vec<Sv>;
        let values = if values.iter().any(|v| v.is_ref() && objects::class_of(v).is_some()) {
            texts = self.format_values(format, values)?;
            &texts
        } else {
            values
        };
        if *format == "%.0f" && matches!(values, [Sv::Undef]) {
            // (Perl tries a faster way first, which can't be used for 0)
            self.uninitialized_item(first, args, 0, "sprintf")?;
        }
        let bytes: Vec<Sv>;
        let values = if self.line.bytes {
            bytes = values.iter().map(|v| v.as_pstr().map_or_else(|| v.clone(), |s| s.clone().with_utf8(false).into())).collect();
            &bytes
        } else {
            values
        };
        let r = self.with_warnings(first, args, values, "sprintf", || sprintf::try_sprintf(format, values))?;
        r.map(Sv::Str).map_err(|e| self.die(without_newline(&e)))
    }

    fn substr(&mut self, e: &Expr, start: &Expr, rest: &[Expr], args: &[Expr]) -> R<Sv> {
        const OP: &str = "substr";
        if let [len, with] = rest {
            let place = self.place(e)?;
            let start = to_iv(&self.number_of(start, OP, args)?);
            let len = self.scalar(len)?.defined().map(|v| to_iv(&v));
            let with = self.string_arg(with, OP, false)?;
            let old = self.load(&place)?;
            if old.is_undef() {
                self.uninitialized(e, OP, false)?;
            }
            let s = self.text(&old)?;
            drop(old);
            self.check_end(&s, OP)?;
            let Some((a, b)) = s.clip(start, len) else {
                return Err(self.die("substr outside of string"));
            };
            let cut = s.slice(a..b).with_utf8(s.is_utf8() && !s.is_ascii());
            self.store(&place, replace_part(s, (a, b), &with).into())?;
            return Ok(cut.into());
        }
        let text = self.scalar(e)?;
        let from = to_iv(&self.number_of(start, OP, args)?);
        let len = match rest.first() {
            // (an undefined length means zero)
            Some(e) => Some(to_iv(&self.number_of(e, OP, args)?)),
            None => None,
        };
        let s = match text {
            Sv::Str(s) => s,
            v => {
                if v.is_undef() {
                    self.uninitialized(e, OP, false)?;
                }
                self.text(&v)?
            }
        };
        // (a part of a string that has only ASCII characters doesn't have the flag)
        let s = if s.is_utf8() && (self.line.bytes || s.is_ascii()) { s.with_utf8(false) } else { s };
        self.check_end(&s, OP)?;
        match s.clip(from, len) {
            Some((a, b)) => Ok(Sv::Str(self.new_text(s.slice(a..b)))),
            None => {
                self.warn("substr outside of string")?;
                Ok(Sv::Undef)
            }
        }
    }

    /// The bytes that `vec` works on.
    pub(super) fn vec_bytes(&mut self, s: &PStr) -> R<PStr> {
        let bytes = s.downgraded();
        bytes.ok_or_else(|| self.die("Use of strings with code points over 0xFF as arguments to vec is forbidden"))
    }

    pub(super) fn check_bits(&mut self, bits: i64) -> R<()> {
        if bits < 1 || bits as usize > MAX_BITS || !(bits as usize).is_power_of_two() {
            return Err(self.die("Illegal number of bits in vec"));
        }
        Ok(())
    }

    /// `chomp` returns the number of characters that were removed, and `chop` the last one.
    fn chomp(&mut self, f: Func, args: &[Expr]) -> R<Sv> {
        let sep = symtab::glob(b"main::/").get();
        let mut count = 0i64;
        let mut last = Sv::str("");
        let mut places = Vec::new();
        for a in args {
            match a {
                Expr::Array(_) | Expr::List(_) | Expr::AssignList(_) => self.aliases(a, &mut places)?,
                Expr::Hash(_) => {
                    let values = match a {
                        Expr::Hash(h) => self.hash(h, true)?,
                        _ => None,
                    };
                    if let Some(h) = values {
                        for k in self.hash_keys(&h)? {
                            places.push((self.hash_get(&h, &k)?, Some(Place::Key(h.clone(), k))));
                        }
                    }
                }
                e => {
                    let p = self.place(e)?;
                    let v = self.load(&p)?;
                    if v.is_undef() {
                        let e = if let Expr::Assign(b) = e { &b.0 } else { e };
                        self.uninitialized(e, if f == Func::Chomp { "scalar chomp" } else { "scalar chop" }, true)?;
                    }
                    places.push((v, Some(p)));
                }
            }
        }
        for (v, p) in places {
            let (Some(p), true) = (p, v.is_defined()) else { continue };
            let s = self.text(&v)?;
            drop(v);
            let end = if f == Func::Chop {
                if s.is_utf8() { utf8::char_start(&s, s.len().saturating_sub(1)) } else { s.len().saturating_sub(1) }
            } else {
                match &sep {
                    Sv::Undef | Sv::Ref(_) => s.len(),
                    // an empty separator removes all line feeds
                    sep => match sep.to_pstr() {
                        x if x.is_empty() => s.iter().rposition(|&c| c != b'\n').map_or(0, |i| i + 1),
                        x => {
                            let x = if s.is_utf8() { Some(x.upgraded()) } else { x.downgraded() };
                            let rest = x.and_then(|x| s.strip_suffix(&x[..]).map(<[u8]>::len));
                            rest.unwrap_or(s.len())
                        }
                    },
                }
            };
            if end < s.len() {
                let removed = s.slice(end..);
                count += removed.char_count() as i64;
                last = removed.into();
                self.store(&p, s.slice(..end).into())?;
            }
        }
        Ok(if f == Func::Chomp { Sv::Int(count) } else { last })
    }

    // ---- variables -------------------------------------------------------------------------------

    fn is_defined(&mut self, e: &Expr) -> R<bool> {
        Ok(match e {
            Expr::Array(a) => match self.array(a, false)? {
                Some(a) => self.array_len(&a)? > 0,
                None => false,
            },
            Expr::Hash(h) => match self.hash(h, false)? {
                Some(h) => self.hash_len(&h)? > 0,
                None => false,
            },
            Expr::CodeRef(g) => g.is_sub_defined(),
            Expr::CodeDeref(e) => {
                let v = self.scalar(e)?;
                self.is_code_known(&v, symtab::Glob::is_sub_defined)
            }
            // (this neither makes an entry for the name, nor does `use strict` forbid it)
            Expr::GlobDeref(name, _) => match self.scalar(name)? {
                Sv::Undef => return Err(self.die("Can't use an undefined value as a symbol reference")),
                v if v.is_ref() || matches!(v, Sv::Glob(_)) => {
                    self.scalar(&Expr::GlobDeref(Box::new(Expr::Const(v)), true))?.is_defined()
                }
                v => symtab::find(&self.full_name(&v.to_pstr())).is_some_and(|g| g.is_known()),
            },
            Expr::Deref(e, strict) => {
                let c = self.deref_scalar(e, *strict, true)?;
                self.cell_value(&c)?.is_defined()
            }
            e => self.scalar(e)?.is_defined(),
        })
    }

    /// `defined &$sub` and `exists &$sub`: is this the name of such a subroutine, or a reference to one?
    fn is_code_known(&self, sub: &Sv, test: fn(&symtab::Glob) -> bool) -> bool {
        match sub {
            Sv::Code(c) => !matches!(c, CodeRef::Missing(_)),
            Sv::Undef => false,
            v if v.is_ref() => false,
            v => test(&symtab::glob(&self.full_name(&v.to_pstr()))),
        }
    }

    fn undefine(&mut self, e: &Expr) -> R<()> {
        match e {
            Expr::Array(a) => {
                if let Some(a) = self.array(a, true)? {
                    if a.tied().is_some() {
                        self.array_resize(&a, 0)?;
                    }
                    self.array_clear(&a)?;
                }
            }
            Expr::Hash(h) => {
                if let Some(Sv::Hash(h)) = &self.hash(h, false)? {
                    if restricted::is_restricted(h) {
                        return Err(self.die("Modification of a read-only value attempted"));
                    }
                }
                if let Some(h) = self.hash(h, true)? {
                    if let Sv::Hash(h) = &h {
                        match h.tied() {
                            Some(object) => drop(self.tied_scalar(&object, "CLEAR", Vec::new())?),
                            None => drop(h.take()),
                        }
                    } else {
                        for k in self.hash_keys(&h)? {
                            self.hash_delete(&h, &k)?;
                        }
                    }
                }
            }
            Expr::CodeRef(g) => g.set_code(None),
            Expr::Glob(g) => drop(g.take()),
            e => {
                let p = self.place(e)?;
                self.store(&p, Sv::Undef)?;
            }
        }
        Ok(())
    }

    fn exists(&mut self, e: &Expr) -> R<bool> {
        Ok(match e {
            Expr::Key(b) => {
                let Some(h) = self.hash(&b.0, true)? else { return Ok(false) };
                let k = self.scalar(&b.1)?;
                if k.is_undef() {
                    self.uninitialized(&b.1, "exists", true)?;
                }
                let k = self.key_text(k)?;
                self.hash_exists(&h, &k)?
            }
            Expr::Index(b) => {
                let Some(a) = self.array(&b.0, true)? else { return Ok(false) };
                let i = self.index_value(&b.1)?;
                self.array_exists(&a, i)?
            }
            Expr::CodeRef(g) => g.is_sub_declared(),
            Expr::CodeDeref(e) => {
                let v = self.scalar(e)?;
                self.is_code_known(&v, symtab::Glob::is_sub_declared)
            }
            _ => return Err(self.die("exists argument is not a HASH or ARRAY element or a subroutine")),
        })
    }

    /// `delete`: adds the deleted values to a list.
    fn delete(&mut self, e: &Expr, out: &mut Vec<Sv>) -> R<()> {
        match e {
            Expr::Key(b) => {
                if let Some(h) = self.hash(&b.0, true)? {
                    let k = self.scalar(&b.1)?;
                    if k.is_undef() {
                        self.uninitialized(&b.1, "delete", true)?;
                    }
                    let k = self.key_text(k)?;
                    let v = self.hash_delete(&h, &k)?;
                    out.push(v);
                }
            }
            Expr::KeySlice(b) | Expr::KeyPairs(b) => {
                let mut keys = Vec::new();
                self.list(&b.1, &mut keys)?;
                if let Some(h) = self.hash(&b.0, true)? {
                    for k in keys {
                        let text = self.key_text(k.clone())?;
                        let v = self.hash_delete(&h, &text)?;
                        if matches!(e, Expr::KeyPairs(_)) {
                            out.push(k);
                        }
                        out.push(v);
                    }
                }
            }
            Expr::Index(b) => {
                if let Some(a) = self.array(&b.0, true)? {
                    let i = self.index_value(&b.1)?;
                    out.push(self.array_delete(&a, i)?);
                }
            }
            Expr::Slice(b) | Expr::IndexPairs(b) => {
                let mut index = Vec::new();
                self.list(&b.1, &mut index)?;
                if let Some(a) = self.array(&b.0, true)? {
                    for i in index {
                        let at = self.index_of(&i)?;
                        let v = self.array_delete(&a, at)?;
                        if matches!(e, Expr::IndexPairs(_)) {
                            out.push(i);
                        }
                        out.push(v);
                    }
                }
            }
            Expr::Local(x) => {
                // `delete local $h{x}`: the values come back at the end of the block
                for (key, place) in self.element_places(x)? {
                    let v = self.load(&place)?;
                    match place {
                        Place::Key(h, k) => {
                            self.localize_element(Place::Key(h.clone(), k.clone()))?;
                            self.hash_delete(&h, &k)?;
                        }
                        Place::Index(a, i) => {
                            self.localize_item(a.clone(), i as i64)?;
                            self.array_delete(&a, i as i64)?;
                        }
                        _ => {}
                    }
                    out.extend(key);
                    out.push(v);
                }
            }
            _ => return Err(self.die("delete argument is not a HASH or ARRAY element or slice")),
        }
        Ok(())
    }

    /// The elements that `delete local` names, for a slice with keys (`%h{...}`) also these.
    fn element_places(&mut self, e: &Expr) -> R<Vec<(Option<Sv>, Place)>> {
        let mut places = Vec::new();
        match e {
            Expr::KeySlice(b) | Expr::KeyPairs(b) => {
                let mut keys = Vec::new();
                self.list(&b.1, &mut keys)?;
                if let Some(h) = self.hash(&b.0, true)? {
                    for k in keys {
                        let place = Place::Key(h.clone(), self.key_text(k.clone())?);
                        places.push((matches!(e, Expr::KeyPairs(_)).then_some(k), place));
                    }
                }
            }
            Expr::Slice(b) | Expr::IndexPairs(b) => {
                let mut index = Vec::new();
                self.list(&b.1, &mut index)?;
                if let Some(a) = self.array(&b.0, true)? {
                    for i in index {
                        let at = self.index_of(&i)?;
                        let at = if at < 0 { at + self.array_len(&a)? as i64 } else { at };
                        let place = Place::Index(a.clone(), usize::try_from(at).unwrap_or(usize::MAX));
                        places.push((matches!(e, Expr::IndexPairs(_)).then_some(i), place));
                    }
                }
            }
            Expr::Key(_) | Expr::Index(_) => places.push((None, self.place(e)?)),
            _ => return Err(self.die("delete argument is not a HASH or ARRAY element or slice")),
        }
        Ok(places)
    }

    // ---- arrays ------------------------------------------------------------------------------------

    /// The array that a function changes.
    fn array_arg(&mut self, e: &Expr) -> R<Option<ArrayRef>> {
        match e {
            Expr::Array(a) => self.array(a, true),
            Expr::List(l) if l.len() == 1 => self.array_arg(&l[0]),
            // `push(my @x, ...)`
            _ => {
                let v = self.scalar(e)?;
                self.as_array(v, true, true)
            }
        }
    }

    /// The array from which `shift` takes an item.
    pub(super) fn array_of_shift(&mut self, args: &[Expr]) -> R<Option<ArrayRef>> {
        match args.first() {
            Some(e) => self.array_arg(e),
            None => {
                let e = self.default_array();
                self.array_arg(&e)
            }
        }
    }

    /// The array of `shift` and `pop` without arguments.
    fn default_array(&self) -> Expr {
        let in_sub = self.frame.args.is_some();
        Expr::Array(if in_sub { Array::Args } else { Array::Pkg(symtab::glob(b"main::ARGV")) })
    }

    fn splice(&mut self, args: &[Expr], out: &mut Vec<Sv>) -> R<()> {
        const OP: &str = "splice";
        let [array, rest @ ..] = args else { return Ok(()) };
        let Some(array) = self.array_arg(array)? else { return Ok(()) };
        if let Some(object) = array.tied() {
            let values = self.values(rest)?;
            out.extend(self.tied_call(&object, "SPLICE", values, Want::List)?.into_list());
            return Ok(());
        }
        let start = match rest.first() {
            Some(e) => to_iv(&self.number_arg(e, OP)?),
            None => 0,
        };
        let count = match rest.get(1) {
            Some(e) => Some(to_iv(&self.number_arg(e, OP)?)),
            None => None,
        };
        let new = self.values(rest.get(2..).unwrap_or(&[]))?;
        let len = self.array_len(&array)? as i64;
        let from = if start < 0 { start + len } else { start };
        if from < 0 {
            return Err(self.die(format!("Modification of non-creatable array value attempted, subscript {start}")));
        }
        if from > len {
            self.warn("splice() offset past end of array")?;
        }
        let from = from.min(len);
        let to = match count {
            None => len,
            Some(n) if n < 0 => (len + n).max(from),
            Some(n) => from.saturating_add(n).min(len),
        };
        out.extend(self.array_splice(&array, from as usize, (to - from) as usize, new)?);
        Ok(())
    }

    // ---- iterators -----------------------------------------------------------------------------------

    fn reset_iterator(&mut self, addr: usize) {
        self.iterators.retain(|i| i.0 != addr);
        self.tied_iterators.retain(|i| i.0 != addr);
    }

    /// `push` and `unshift`
    pub(super) fn add_items(&mut self, f: Func, args: &[Expr]) -> R<Option<ArrayRef>> {
        let [array, list @ ..] = args else { return Ok(None) };
        let Some(array) = self.array_arg(array)? else { return Ok(None) };
        let items = match list {
            [e] if !is_list(e) => {
                let v = self.scalar(e)?;
                if f == Func::Push && !array.is_magical() {
                    array.borrow_mut().push(v);
                    return Ok(Some(array));
                }
                vec![v]
            }
            list => self.values(list)?,
        };
        if f == Func::Push { self.array_push(&array, items)? } else { self.array_unshift(&array, items)? };
        Ok(Some(array))
    }

    /// `each`: the next key or index, and its value if this is needed.
    fn next_pair(&mut self, e: &Expr, with_value: bool) -> R<Option<(Sv, Sv)>> {
        match e {
            Expr::Array(a) => {
                let Some(a) = self.array(a, true)? else { return Ok(None) };
                let n = self.array_len(&a)?;
                let Some(i) = self.next_item(a.addr(), n) else { return Ok(None) };
                let v = if with_value { self.array_get(&a, i as i64)? } else { Sv::Undef };
                Ok(Some((i.into(), v)))
            }
            Expr::Hash(h) => {
                let Some(h) = self.hash(h, true)? else { return Ok(None) };
                let object = if let Sv::Hash(h) = &h { h.tied() } else { None };
                if let Some(object) = object {
                    let last = self.tied_iterators.iter().position(|i| i.0 == h.addr());
                    let last = last.map(|i| self.tied_iterators.swap_remove(i).1);
                    let Some(k) = self.next_tied_key(&object, last)? else { return Ok(None) };
                    self.tied_iterators.push((h.addr(), k.clone()));
                    let v = if with_value { self.tied_scalar(&object, "FETCH", vec![k.clone()])? } else { Sv::Undef };
                    return Ok(Some((k, v)));
                }
                let n = self.hash_len(&h)?;
                let Some(i) = self.next_item(h.addr(), n) else { return Ok(None) };
                let key = match &h {
                    Sv::Hash(h) => h.borrow().get_index(i).map(|(k, _)| k.clone()),
                    h => self.hash_keys(h)?.into_iter().nth(i),
                };
                let Some(k) = key else { return Ok(None) };
                let v = if with_value { self.hash_get(&h, &k)? } else { Sv::Undef };
                Ok(Some((Sv::Str(k), v)))
            }
            _ => Err(self.die("Experimental each on scalar is now forbidden")),
        }
    }

    /// Index of the next item for `each`, or `None` after the last one.
    fn next_item(&mut self, addr: usize, len: usize) -> Option<usize> {
        let i = match self.iterators.iter_mut().find(|i| i.0 == addr) {
            Some(i) => {
                i.1 += 1;
                i.1
            }
            None => {
                self.iterators.push((addr, 0));
                0
            }
        };
        if i < len {
            return Some(i);
        }
        self.reset_iterator(addr);
        None
    }

    // ---- other ---------------------------------------------------------------------------------------

    fn broken_down(&mut self, f: Func, args: &[Expr]) -> R<Option<time::Tm>> {
        let v = match args.first() {
            Some(e) => Some(Sv::Num(self.float_of(e, f.desc(), args)?)),
            None => None,
        };
        self.with_warnings(None, &[], &[], f.desc(), || {
            if f == Func::Gmtime { time::gmtime_sv(v.as_ref()) } else { time::localtime_sv(v.as_ref()) }
        })
    }

    /// The error for `die`.
    fn die_with(&mut self, items: &[Sv], args: &[Expr]) -> R<Box<super::Ctl>> {
        if let [v] = items {
            if v.is_ref() {
                return Ok(Box::new(super::Ctl::Die(v.clone())));
            }
        }
        let mut msg = self.join(&Sv::str(""), items, "die", None, args)?.to_pstr();
        if msg.is_empty() {
            let err = symtab::eval_error().get();
            if err.is_ref() {
                return Ok(Box::new(super::Ctl::Die(err)));
            }
            msg = match err.to_pstr() {
                e if e.is_empty() => "Died".into(),
                e => pcat![e, "\t...propagated"],
            };
        }
        if !msg.ends_with(b"\n") {
            msg = pcat![msg, self.at_line()];
        }
        Ok(Box::new(super::Ctl::Die(msg.into())))
    }

    /// `caller` and `caller($n)`
    fn caller(&mut self, args: &[Expr], out: &mut Vec<Sv>) -> R<()> {
        let level = match args.first() {
            Some(e) => Some(to_iv(&self.scalar(e)?).max(0) as usize),
            None => None,
        };
        let i = self.callers.len().checked_sub(level.unwrap_or(0) + 1);
        let Some(c) = i.and_then(|i| self.callers.get(i)) else { return Ok(()) };
        out.push(Sv::str(&*c.package));
        out.push(Sv::str(&*c.file));
        out.push(c.line.into());
        if level.is_some() {
            out.push(Sv::Str(c.called.name()));
            out.push(match c.called {
                Called::Sub { has_args, .. } => Sv::bool(has_args),
                _ => Sv::Int(0),
            });
            out.push(match c.want {
                Want::List => Sv::Int(1),
                Want::Scalar => Sv::str(""),
                Want::Void => Sv::Undef,
            });
            // the text of the code, and whether it is a file
            out.extend(match &c.called {
                Called::Text(text) => [Sv::Str(text.clone()), Sv::bool(false)],
                Called::File(name) => [Sv::Str(name.clone()), Sv::bool(true)],
                _ => [Sv::Undef, Sv::Undef],
            });
            if let Some(args) = c.args.as_ref().filter(|_| &*self.line.package.name() == "DB") {
                // (the arguments, for code in this package)
                let all = c.shifted.iter().chain(&*args.borrow()).cloned().collect();
                *symtab::glob(b"DB::args").array().borrow_mut() = all;
            }
            let pragmas = c.warnings.pragmas();
            let hash = pragmas.hash.iter().map(|(k, v)| (k.clone(), Sv::Str(v.to_pstr())));
            let hash = if pragmas.hash.is_empty() { Sv::Undef } else { Sv::hash(hash.collect()) };
            let all = || symtab::warnings_enabled().then(|| Sv::Str([0x55; 19][..].into()));
            let mask = pragmas.mask.map(Sv::Str).or_else(all).unwrap_or_default();
            out.extend([i64::from(pragmas.hints | 0x100).into(), mask, hash]);
        }
        Ok(())
    }

    /// Evaluate the operands of `print`, and write them.
    pub(super) fn print(&mut self, p: &Print) -> R<Sv> {
        let handle = match &p.to {
            Some(e) => self.output_handle(e)?,
            None => Some(selected()),
        };
        let values = self.values(&p.args)?;
        if let Some(result) = self.print_tied(p, handle.as_ref(), &values)? {
            return Ok(result);
        }
        let op = if p.format { "printf" } else if p.newline { "say" } else { "print" };
        let mut data = Joined::default();
        if p.format {
            let (format, rest) = match values.split_first() {
                Some((f, rest)) => (f.to_pstr(), rest),
                None => (PStr::EMPTY, &[][..]),
            };
            let texts = self.format_values(&format, rest)?;
            let rest = &texts[..];
            // (only if there is one expression for each value it is known where they come from)
            let args = if p.args.len() == values.len() { &p.args[1..] } else { &[] };
            let r = self.with_warnings(p.args.first(), args, rest, "printf", || sprintf::try_sprintf(&format, rest))?;
            data.push(&r.map_err(|e| self.die(without_newline(&e)))?);
        } else {
            let (sep, end) = (symtab::glob(b"main::,").get(), symtab::glob(b"main::\\").get());
            let is_text = |v: &Sv| matches!(v, Sv::Str(s) if s.is_utf8() && !s.is_ascii());
            if is_text(&sep) || is_text(&end) || values.iter().any(is_text) {
                return self.print_characters(p, handle, &values, &[sep, end], op);
            }
            data.ascii().reserve(values.len() * 16);
            for (i, v) in values.iter().enumerate() {
                if i > 0 && sep.is_defined() {
                    sep.add_to(&mut data);
                }
                match v {
                    Sv::Undef => {
                        self.uninitialized_item(None, &p.args, i, op)?;
                    }
                    v if v.is_ref() => data.push(&self.text(v)?),
                    v => v.add_to(&mut data),
                }
            }
            if p.newline {
                data.push_bytes(b"\n");
            }
            end.add_to(&mut data);
        }
        self.write_to(handle, &data.finish(), op)
    }
}

/// Can the expression give more or less than one value?
fn is_list(e: &Expr) -> bool {
    !matches!(
        e,
        Expr::Const(_)
            | Expr::Interp(_)
            | Expr::Concat(_)
            | Expr::Lex(_)
            | Expr::Topic
            | Expr::Pkg(_)
            | Expr::Index(_)
            | Expr::Key(_)
            | Expr::AnonArray(_)
            | Expr::AnonHash(_)
            | Expr::Binary(..)
            | Expr::Chain(_)
    )
}

/// An error without the line feed that would keep its position from being added.
fn without_newline(e: &PStr) -> PStr {
    e.slice(..e.len() - usize::from(e.ends_with(b"\n")))
}

/// `index` and `rindex` (`last`): the position of a character. `from` is where the search starts.
fn find_text(text: &PStr, what: &PStr, from: Option<i64>, last: bool) -> Option<usize> {
    // (both strings have to be stored in the same way)
    let what = match (text.is_utf8(), what.is_utf8()) {
        (true, false) => &what.upgraded(),
        // (a character that doesn't fit into a byte can't be in a string of bytes)
        (false, true) => &what.downgraded()?,
        _ => what,
    };
    let from = from.map(|n| text.byte_position(usize::try_from(n).unwrap_or(0)));
    let found = match last {
        false => pstr::index(text, what, from.unwrap_or(0)),
        true => pstr::rindex(text, what, from.unwrap_or(usize::MAX)),
    };
    found.map(|at| text.char_position(at))
}

/// A string with another one in the place of some of its bytes.
pub(super) fn replace_part(s: PStr, (from, to): (usize, usize), new: &PStr) -> PStr {
    if s.is_utf8() == new.is_utf8() {
        let utf8 = s.is_utf8();
        let mut bytes = s.into_vec();
        bytes.splice(from..to, new.iter().copied());
        return PStr::from(bytes).with_utf8(utf8);
    }
    pcat![s.slice(..from), new, s.slice(to..)]
}

/// `vec($s, $index, $bits)`: `bits` is a power of two.
pub(super) fn vec_get(s: &[u8], index: usize, bits: usize) -> u64 {
    if bits < 8 {
        let at = index.saturating_mul(bits);
        let byte = s.get(at / 8).copied().unwrap_or(0);
        return u64::from(byte >> (at % 8)) & ((1 << bits) - 1);
    }
    let n = bits / 8;
    let start = index.saturating_mul(n);
    // (bytes after the end are zero)
    (0..n).fold(0, |v, i| v << 8 | u64::from(s.get(start.saturating_add(i)).copied().unwrap_or(0)))
}

/// `vec($s, $index, $bits) = $v`
pub(super) fn vec_set(s: &mut Vec<u8>, index: usize, bits: usize, v: u64) {
    let at = index.saturating_mul(bits);
    let end = (at.saturating_add(bits)).div_ceil(8);
    if end > 1 << 30 {
        return;
    }
    if s.len() < end {
        s.resize(end, 0);
    }
    if bits < 8 {
        let mask = ((1u16 << bits) - 1) as u8;
        let shift = at % 8;
        s[at / 8] = s[at / 8] & !(mask << shift) | (v as u8 & mask) << shift;
        return;
    }
    let n = bits / 8;
    for i in 0..n {
        s[at / 8 + i] = (v >> (8 * (n - 1 - i))) as u8;
    }
}

// ---- random numbers ------------------------------------------------------------------------------

thread_local! {
    /// State of the generator of random numbers (`drand48`), or `None` before the first use.
    static RANDOM: Cell<Option<u64>> = const { Cell::new(None) };
}

fn seed_random(seed: u64) {
    RANDOM.set(Some((seed & 0xffff_ffff) << 16 | 0x330e));
}

/// The next random number from 0 to 1. This is the generator that Perl uses, so that programs
/// which call `srand` get the same numbers.
pub(in crate::perl) fn random() -> f64 {
    if RANDOM.get().is_none() {
        let pid = u64::from(std::process::id());
        seed_random((time::now() * 1e6) as u64 ^ pid << 12);
    }
    let x = RANDOM.get().unwrap_or(0).wrapping_mul(0x5_deec_e66d).wrapping_add(0xb) & 0xffff_ffff_ffff;
    RANDOM.set(Some(x));
    x as f64 / (1u64 << 48) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_vectors() {
        assert_eq!(vec_get(b"abc", 0, 8), 97);
        assert_eq!(vec_get(b"abc", 3, 4), 6);
        assert_eq!(vec_get(b"a", 0, 32), 1627389952);
        let mut s = Vec::new();
        vec_set(&mut s, 3, 4, 5);
        assert_eq!(s, [0, 0x50]);
        vec_set(&mut s, 0, 16, 0x1234);
        assert_eq!(s, [0x12, 0x34]);
    }

    /// perl -e 'srand(42); print rand(), "\n"'
    #[test]
    fn random_numbers() {
        seed_random(42);
        assert_eq!(num::fmt_num(random()), "0.744525000061007");
        assert_eq!(num::fmt_num(random()), "0.342701478718908");
    }
}
