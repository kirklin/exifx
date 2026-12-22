// SPDX-License-Identifier: GPL-3.0-or-later
//! Calls of subroutines and methods, and `eval`.

use super::jumps::Active;
use super::messages::signal_handler;
use super::operands::last_change;
use super::{Called, Caller, Ctl, Frame, Interp, Out, Place, Want, R};
use crate::engine::registry::{self, SubDef, SubFn};
use crate::perl::ast::*;
use crate::perl::eval::{self, PerlSub, SubCode};
use crate::perl::parser::{self, Source, Strict};
use crate::perl::symtab::{self, Package, Sigil};
use crate::perl::warnings::{Line, Warnings};
use crate::perl::{
    collect_warnings, destroy, library, modules, objects, undefined, version, ArrayRef, CodeRef, PStr, Sv, Var,
};
use std::rc::Rc;

/// Memory that calls of subroutines have used. It takes longer to free it and allocate it again than most
/// subroutines take.
#[derive(Default)]
pub(super) struct Spare {
    /// Arrays for `@_`
    args: Vec<ArrayRef>,
    /// Those that can stand for the variables of the caller
    aliases: Vec<ArrayRef>,
    items: Vec<Vec<(Sv, Option<Place>)>>,
    /// The last jump, or `return`
    pub control: Option<Box<Ctl>>,
}

/// What a subroutine with the attribute `lvalue` returns.
#[derive(Default)]
pub(super) enum Returned {
    #[default]
    Value,
    /// The caller assigns something to the result.
    Wanted,
    /// The variable
    Place(Place),
}

/// The number of calls within each other for which memory is kept.
const MAX_SPARE: usize = 32;

/// Empty a variable whose subroutine has ended, or forget it if something else refers to it.
fn recycle(v: &mut Sv) {
    fn is_sole<T: crate::perl::var::Content>(var: &Rc<Var<T>>) -> bool {
        Rc::strong_count(var) == 1 && Rc::weak_count(var) == 0 && !var.is_magical()
    }
    match v {
        Sv::Undef => {}
        Sv::Ref(c) if is_sole(c) => drop(c.take()),
        Sv::Array(a) if is_sole(a) && a.borrow().capacity() <= 1000 => a.borrow_mut().clear(),
        Sv::Hash(h) if is_sole(h) && h.borrow().capacity() <= 1000 => h.borrow_mut().clear(),
        v => *v = Sv::Undef,
    }
}

impl Interp<'_> {
    /// An empty array for the arguments of a call.
    fn new_args(&mut self) -> ArrayRef {
        self.spare.args.pop().unwrap_or_default()
    }

    /// A call has ended: keep the memory of its arguments if nothing refers to them.
    fn recycle_args(&mut self, args: ArrayRef) {
        if Rc::strong_count(&args) > 1 {
            return;
        }
        if !args.is_magical() {
            if Rc::weak_count(&args) == 0 && self.spare.args.len() < MAX_SPARE {
                args.borrow_mut().clear();
                self.spare.args.push(args);
            }
        } else if self.spare.aliases.len() < MAX_SPARE && Var::has_only_aliases(&args) {
            args.forget_aliases();
            args.borrow_mut().clear();
            self.spare.aliases.push(args);
        }
    }

    /// Evaluate the arguments of a call.
    fn arguments(&mut self, args: &[Expr], out: &mut Vec<Sv>) -> R<()> {
        self.evaluate(args, out, |it, a, out| it.argument(a, out), true)
    }

    /// Evaluate an argument of a call. Arrays and hashes that don't exist are created, because the
    /// subroutine could change them.
    fn argument(&mut self, a: &Expr, out: &mut Vec<Sv>) -> R<()> {
        match a {
            Expr::List(l) => self.arguments(l, out)?,
            Expr::Array(a @ Array::Deref(..)) => {
                if let Some(a) = self.array(a, true)? {
                    out.extend_from_slice(&a.borrow());
                }
            }
            Expr::Hash(h @ Hash::Deref(..)) => {
                if let Some(h) = self.hash(h, true)? {
                    self.hash_items(&h, out)?;
                }
            }
            // (the elements are created as well)
            Expr::Slice(_) | Expr::KeySlice(_) => {
                let mut items = Vec::new();
                self.aliases(a, &mut items)?;
                for (v, place) in items {
                    if let Some(p) = place.filter(|_| v.is_undef()) {
                        self.store(&p, Sv::Undef)?;
                    }
                    out.push(v);
                }
            }
            a => self.list(a, out)?,
        }
        Ok(())
    }

    pub(super) fn call(&mut self, c: &Call, want: Want) -> R<Out> {
        if c.same_args {
            // `&foo;` shares the arguments of the current subroutine
            let code = self.callee(&c.code)?;
            let args = self.frame.args.get_or_insert_default().clone();
            self.same_args = true;
            let r = self.call_with(&code, args, want);
            self.same_args = false;
            return r;
        }
        if self.needs_places(&c.code, &c.args) {
            let mut items = self.spare.items.pop().unwrap_or_default();
            self.argument_places(&c.args, &mut items)?;
            let code = self.callee(&c.code)?;
            return self.call_with_places(&code, items, want);
        }
        let args = self.new_args();
        let mut values = args.take();
        self.arguments(&c.args, &mut values)?;
        args.replace(values);
        let code = self.callee(&c.code)?;
        self.call_with(&code, args, want)
    }

    /// Does it matter for a call which variables are its arguments? This is so if the subroutine can change them.
    fn needs_places(&mut self, code: &Callee, args: &[Expr]) -> bool {
        if args.iter().all(is_value) {
            return false;
        }
        if args.iter().any(|e| matches!(e, Expr::Group(_))) {
            // (`$1` changes when the subroutine uses a pattern)
            return true;
        }
        match code {
            Callee::Named(g) => changes_arguments(&g.code()),
            Callee::Expr(e, _) => match e {
                Expr::Lex(s) => match self.pad(*s) {
                    Sv::Ref(c) => match &*c.borrow() {
                        Sv::Code(code) => changes_arguments(code),
                        _ => true,
                    },
                    _ => true,
                },
                _ => true,
            },
        }
    }

    /// Evaluate the arguments of a call. Each value comes with the variable that has it, if there is one.
    pub(super) fn argument_places(&mut self, args: &[Expr], out: &mut Vec<(Sv, Option<Place>)>) -> R<()> {
        for a in args {
            self.aliases(a, out)?;
        }
        // (a variable has the value that it gets while the arguments after it are evaluated)
        if last_change(args) > 0 {
            for (v, place) in out {
                if let Some(p) = place {
                    *v = self.load(p)?;
                }
            }
        }
        Ok(())
    }

    /// Call a subroutine that may change its arguments.
    fn call_with_places(&mut self, code: &CodeRef, mut items: Vec<(Sv, Option<Place>)>, want: Want) -> R<Out> {
        if let CodeRef::Native(_) = code {
            self.read_aliases(&mut items)?;
            let (values, places): (Vec<Sv>, Vec<_>) = items.into_iter().unzip();
            let old = values.clone();
            let args = Rc::new(Var::new(values));
            let r = self.call_with(code, args.clone(), want);
            self.assign_arguments(&old, &args, &places)?;
            return r;
        }
        let args = self.spare.aliases.pop().unwrap_or_default();
        Var::<Vec<Sv>>::fill(&args, &mut items);
        if self.spare.items.len() < MAX_SPARE {
            self.spare.items.push(items);
        }
        self.call_with(code, args, want)
    }

    /// The code of a call.
    pub(super) fn callee(&mut self, c: &Callee) -> R<CodeRef> {
        match c {
            Callee::Named(g) => Ok(g.code()),
            Callee::Expr(e, strict) => {
                let v = self.scalar(e)?;
                self.code_of(&v, *strict)
            }
        }
    }

    /// An argument was removed from `@_`, but `@DB::args` still has it.
    pub(super) fn keep_argument(&mut self, array: &ArrayRef, v: &Sv) {
        let sub = self.callers.iter_mut().rev().find(|c| c.args.as_ref().is_some_and(|a| Rc::ptr_eq(a, array)));
        sub.into_iter().for_each(|c| c.shifted.push(v.clone()));
    }

    /// Call a subroutine with the given arguments.
    pub(super) fn call_code(&mut self, code: &CodeRef, args: Vec<Sv>, want: Want) -> R<Out> {
        self.call_with(code, Rc::new(Var::new(args)), want)
    }

    /// Call a subroutine with the given `@_`.
    pub(in crate::perl) fn call_with(&mut self, code: &CodeRef, args: ArrayRef, want: Want) -> R<Out> {
        match code {
            CodeRef::Native(d) => {
                let out = self.call_native(d, &args, want)?;
                self.recycle_args(args);
                self.update_links()?;
                Ok(out)
            }
            CodeRef::Perl(s) => self.call_perl(s, args, want),
            CodeRef::Missing(name) => {
                // it may have been defined since the reference was made
                match symtab::glob(name).code() {
                    CodeRef::Missing(_) => self.call_undefined(name, args, want),
                    code => self.call_with(&code, args, want),
                }
            }
        }
    }

    /// Call a subroutine that doesn't exist, or is only declared: this is what AUTOLOAD is for.
    fn call_undefined(&mut self, name: &PStr, args: ArrayRef, want: Want) -> R<Out> {
        let package = name.windows(2).rposition(|w| w == b"::").map_or(&b"main"[..], |i| &name[..i]);
        let is_declared_only = |code: &CodeRef| matches!(code, CodeRef::Perl(s) if s.is_forward());
        if let Some(auto) = objects::find_method(package, b"AUTOLOAD").filter(|auto| !is_declared_only(auto)) {
            objects::set_autoload_name(&auto, package, name.get(package.len() + 2..).unwrap_or_default());
            return self.call_with(&auto, args, want);
        }
        if has_autoload(package) {
            return Err(not_autoloaded(&name.to_text()));
        }
        Err(self.die(format!("Undefined subroutine &{name} called")))
    }

    fn call_native(&mut self, d: &'static SubDef, args: &ArrayRef, want: Want) -> R<Out> {
        if let SubFn::Native(f) | SubFn::Args(f) = &d.f {
            // (the arguments aren't copied, because there may be many of them)
            let mut list = args.take();
            let r = self.run_native_fn(d.name, f, &mut list, want);
            args.replace(list);
            return r;
        }
        if d.name.starts_with("Image::") && !crate::engine::table::is_sub_loaded(d.name) {
            return Err(self.die(format!("Undefined subroutine &{} called", d.name)));
        }
        if !registry::load_file_of(d.name) {
            return Err(not_autoloaded(d.name));
        }
        // (a function that Perl code installed for warnings gets those of this one as well)
        if signal_handler("__WARN__").is_none() {
            return self.run_native(d, args, want);
        }
        let (r, warnings) = collect_warnings(|| self.run_native(d, args, want));
        for w in warnings {
            self.issue_warning(w)?;
        }
        r
    }

    /// Call a function of ExifTool. Code of the user that it calls may die.
    fn run_native(&mut self, d: &'static SubDef, args: &ArrayRef, want: Want) -> R<Out> {
        crate::perl::catch_death(|| self.run_function(d, args, want)).unwrap_or_else(|e| Err(self.native_error(e)))
    }

    fn run_function(&mut self, d: &'static SubDef, args: &ArrayRef, want: Want) -> R<Out> {
        let mut a = args.borrow().clone();
        if let Some(result) = undefined::call(d.name, &a) {
            return Ok(Out::Scalar(result));
        }
        let code = CodeRef::Native(d);
        // another ExifTool object takes the place of the current one
        if let Some(Sv::EtObj(o)) = a.first() {
            let o = o.clone();
            if let Ok(mut et) = o.0.try_borrow_mut() {
                // (the only method with the current object as an argument)
                if d.name == "Image::ExifTool::SetNewValuesFromFile" && matches!(a.get(1), Some(Sv::Et)) {
                    return Ok(Out::Scalar(crate::write::methods::copy_from_current(self.et, &mut et, &a)));
                }
                let own = std::mem::replace(&mut a[0], Sv::Et);
                let outer = objects::swap_current_class(objects::class_of(&own));
                let result = match want {
                    Want::List => et.call_code_list(&code, &mut a).map(Out::List),
                    _ => et.call_code(&code, &mut a).map(Out::Scalar),
                };
                objects::swap_current_class(outer);
                return result.map_err(|e| self.native_error(e));
            }
            a[0] = Sv::Et;
        }
        let r = match want {
            Want::List => self.et.call_code_list(&code, &mut a).map(Out::List),
            _ => self.et.call_code(&code, &mut a).map(Out::Scalar),
        };
        if matches!(d.f, SubFn::Mut(_)) {
            // (all others can't change their arguments)
            let mut args = args.borrow_mut();
            for (old, new) in args.iter_mut().zip(a) {
                if !super::same(old, &new) {
                    *old = new;
                }
            }
        }
        r.map_err(|e| self.native_error(e))
    }

    /// An error returned by a function, with the current position if it has none.
    fn native_error(&self, e: PStr) -> Box<Ctl> {
        if e.ends_with(b"\n") { Box::new(Ctl::Die(Sv::Str(e))) } else { self.die(e) }
    }

    fn call_perl(&mut self, s: &Rc<PerlSub>, args: ArrayRef, want: Want) -> R<Out> {
        let code = match s.code() {
            Ok(c) => c,
            Err(e) => return Err(Box::new(Ctl::Die(Sv::Str(e)))),
        };
        let (body, captured) = match code {
            SubCode::Constant(l) => {
                return Ok(match want {
                    Want::List => Out::List(l),
                    _ => Out::Scalar(l.last().cloned().unwrap_or_default()),
                });
            }
            SubCode::Missing => return self.call_undefined(&s.name().into(), args, want),
            SubCode::Body(b, c) => (b, c),
        };
        let has_args = !std::mem::take(&mut self.same_args);
        if library::is_own(&body.file) {
            registry::load_file_of(s.name());
        }
        let mut pad = body.spare.borrow_mut().pop().unwrap_or_default();
        pad.resize(body.slots, Sv::Undef);
        // (the variables of `state` follow after those that are captured)
        let slots = body.captures.iter().map(|(_, slot)| slot).chain(body.statics.iter().map(|(slot, _)| slot));
        for (slot, v) in slots.zip(captured.iter()) {
            if let Some(p) = pad.get_mut(*slot as usize) {
                *p = v.clone();
            }
        }
        let all_args = Some(args.clone());
        let frame = Frame {
            pad,
            args: Some(args),
            want,
            file: body.file.clone(),
            early: Vec::new(),
            body: Some(body.clone()),
        };
        self.callers.push(Caller {
            package: self.package(),
            file: self.frame.file.clone(),
            line: self.line.number,
            warnings: self.line.warnings,
            called: Called::Sub { name: s.shared_name(), has_args, code: Some(s.clone()) },
            want,
            args: all_args,
            shifted: Vec::new(),
        });
        let outer = std::mem::replace(&mut self.frame, frame);
        let line = self.line;
        let matched = self.matched.clone();
        let level = destroy::enter();
        let r = self.within(Active::Sub, |p| p.run_body(&body));
        self.matched = matched;
        self.line = line;
        let mut inner = std::mem::replace(&mut self.frame, outer);
        self.callers.pop();
        // (the next subroutine gets the same arguments)
        let is_goto = matches!(&r, Err(c) if matches!(**c, Ctl::Goto(_)));
        let args = if is_goto { inner.args.take() } else { None };
        let mut destroyed = Ok(());
        inner.pad.iter_mut().rev().for_each(recycle);
        let mut spare = body.spare.borrow_mut();
        if spare.len() < MAX_SPARE {
            spare.push(inner.pad);
        }
        drop(spare);
        if let Some(args) = inner.args {
            self.recycle_args(args);
        }
        if destroy::is_scoped() && destroy::is_pending() {
            destroyed = self.destroy_objects();
        }
        destroy::leave(level);
        destroyed?;
        match r {
            Err(c) => match *c {
                // (the next subroutine is called from where this one was called)
                Ctl::Goto(code) => self.call_with(&code, args.unwrap_or_default(), want),
                c => Err(Box::new(c)),
            },
            r => r,
        }
    }

    /// Make a reference to an anonymous subroutine, with the variables it uses.
    pub(super) fn closure(&mut self, body: &Rc<Body>) -> Rc<PerlSub> {
        let mut captured = Vec::with_capacity(body.captures.len());
        for (i, (outer, _)) in body.captures.iter().enumerate() {
            if self.pad(*outer).is_undef() {
                let name = body.captures.get(i).and_then(|(_, inner)| body.names.get(*inner as usize));
                let sigil = Sigil::of(name.and_then(|n| n.first().copied())).unwrap_or(Sigil::Scalar);
                self.set_pad(*outer, parser::new_variable(sigil));
            }
            captured.push(self.pad(*outer).clone());
        }
        for (_, v) in &body.statics {
            let sigil = match v {
                Sv::Array(_) => Sigil::Array,
                Sv::Hash(_) => Sigil::Hash,
                _ => Sigil::Scalar,
            };
            captured.push(parser::new_variable(sigil));
        }
        let name = [body.package.as_bytes(), b"::", &body.name].concat();
        PerlSub::new(name.into(), body.clone(), captured)
    }

    /// `__SUB__`: the subroutine that is running
    pub(super) fn current_sub(&self) -> Sv {
        // (strings for `eval` have a level of their own)
        let code = self.callers.iter().rev().find_map(|c| match &c.called {
            Called::Sub { code, .. } => Some(code.clone()),
            _ => None,
        });
        code.flatten().map_or(Sv::Undef, |s| Sv::Code(CodeRef::Perl(s)))
    }

    /// Give the parameters of a signature the values of the arguments.
    #[inline(never)]
    pub(super) fn bind_parameters(&mut self, s: &Signature) -> R<()> {
        let args = self.frame.args.clone().unwrap_or_default();
        let n = self.array_len(&args)?;
        let is_few = n < s.required;
        if is_few || s.rest.is_none() && n > s.params.len() {
            let name = match self.callers.last().map(|c| &c.called) {
                Some(Called::Sub { name, .. }) => name.to_string(),
                _ => String::new(),
            };
            let (how, expected) = if is_few { ("few", s.required) } else { ("many", s.params.len()) };
            let is_exact = s.rest.is_none() && s.required == s.params.len();
            let limit = if is_exact { "" } else if is_few { "at least " } else { "at most " };
            let msg = format!("Too {how} arguments for subroutine '{name}' (got {n}; expected {limit}{expected})");
            return Err(self.die(msg));
        }
        for (i, p) in s.params.iter().enumerate() {
            let v = if i < n {
                self.array_get(&args, i as i64)?
            } else {
                match &p.default {
                    Some(Some(e)) => self.scalar(e)?,
                    _ => Sv::Undef,
                }
            };
            if let Some(slot) = p.slot {
                self.new_variable(slot, Sigil::Scalar);
                self.cell(slot).replace(v);
            }
        }
        let Some((sigil, slot)) = &s.rest else { return Ok(()) };
        let mut rest = Vec::new();
        for i in s.params.len()..n {
            rest.push(self.array_get(&args, i as i64)?);
        }
        if *sigil == Sigil::Hash && rest.len() % 2 == 1 {
            let name = match self.callers.last().map(|c| &c.called) {
                Some(Called::Sub { name, .. }) => name.to_string(),
                _ => String::new(),
            };
            return Err(self.die(format!("Odd name/value argument for subroutine '{name}'")));
        }
        if let Some(slot) = slot {
            self.new_variable(*slot, *sigil);
            let v = if *sigil == Sigil::Hash { Sv::hash(super::pairs(self.text_keys(rest)?)) } else { Sv::list(rest) };
            self.set_pad(*slot, v);
        }
        Ok(())
    }

    /// The variable that a subroutine with the attribute `lvalue` returns.
    #[inline(never)]
    pub(super) fn call_place(&mut self, c: &Call) -> R<Place> {
        let mut args = Vec::with_capacity(c.args.len());
        if c.same_args {
            args = self.frame.args.as_ref().map(|a| a.borrow().clone()).unwrap_or_default();
        } else {
            self.arguments(&c.args, &mut args)?;
        }
        let code = self.callee(&c.code)?;
        let is_lvalue = matches!(&code, CodeRef::Perl(s) if s.is_lvalue());
        if !is_lvalue {
            if let CodeRef::Missing(_) = code {
                return self.call_code(&code, args, Want::Scalar).map(|v| Place::Temp(v.into_scalar()));
            }
            return Err(self.die(format!("Can't modify non-lvalue subroutine call of &{}", code.name())));
        }
        self.returned = Returned::Wanted;
        let v = self.call_code(&code, args, Want::Scalar);
        match std::mem::take(&mut self.returned) {
            Returned::Place(p) => v.map(|_| p),
            _ => v.map(|v| Place::Temp(v.into_scalar())),
        }
    }

    // ---- methods ---------------------------------------------------------------------------------

    /// Is this a file handle, or the name of one? They have the methods of `IO::File`, which is loaded when it is needed.
    fn has_methods_of_files(&mut self, object: &Sv) -> R<bool> {
        let g = match object {
            Sv::Glob(_) | Sv::Ref(_) => objects::handle_of(object),
            Sv::Str(_) => self.handle(object)?,
            _ => None,
        };
        Ok(g.is_some_and(|g| g.io().is_some()))
    }

    pub(super) fn method(&mut self, m: &Method, want: Want) -> R<Out> {
        let object = self.scalar(&m.object)?;
        let name = match &m.name {
            MethodName::Named(n) => n.clone(),
            MethodName::Expr(e) => {
                let v = self.scalar(e)?;
                if v.is_code() {
                    let code = self.code_of(&v, false)?;
                    let mut args = vec![object];
                    self.arguments(&m.args, &mut args)?;
                    return self.call_code(&code, args, want);
                }
                v.to_pstr()
            }
        };
        let mut args = Vec::with_capacity(m.args.len() + 1);
        args.push(object.clone());
        let known = objects::class_of(&object).or_else(|| (!object.is_ref()).then(|| object.to_pstr()));
        let mut places = None;
        if known.and_then(|c| objects::find_method(&c, &name)).is_none_or(|code| changes_arguments(&code)) {
            // (the method can change the variables that are its arguments)
            let place = if is_variable(&m.object) { Some(self.place(&m.object)?) } else { None };
            let mut items = vec![(object.clone(), place)];
            self.argument_places(&m.args, &mut items)?;
            args.extend(items.iter().skip(1).map(|(v, _)| v.clone()));
            places = Some(items);
        } else {
            self.arguments(&m.args, &mut args)?;
        }
        // (messages contain only the last part of the name)
        let short = name.windows(2).rposition(|w| w == b"::").map_or(name.clone(), |i| name.slice(i + 2..));
        let mut class = match objects::class_of(&object) {
            Some(c) => c,
            None if object.is_undef() => {
                return Err(self.die(format!("Can't call method \"{short}\" on an undefined value")));
            }
            None if self.has_methods_of_files(&object)? => {
                // (the methods get a reference to the symbol, and not its name)
                if let (false, Some(g)) = (object.is_ref(), self.handle(&object)?) {
                    args[0] = g.reference();
                    places.iter_mut().for_each(|items| items[0] = (g.reference(), None));
                }
                "IO::File".into()
            }
            None => {
                if object.is_ref() {
                    return Err(self.die(format!("Can't call method \"{short}\" on unblessed reference")));
                }
                let class = object.to_pstr();
                if class.is_empty() || !class.iter().all(|&c| c.is_ascii_alphanumeric() || b"_:'".contains(&c)) {
                    let how = if class.is_empty() { "without a package or object reference" } else {
                        return Err(self.die(format!(
                            "Can't locate object method \"{name}\" via package \"{class}\" (perhaps you forgot \
                             to load \"{class}\"?)"
                        )));
                    };
                    return Err(self.die(format!("Can't call method \"{short}\" {how}")));
                }
                class
            }
        };
        let mut name = name;
        let mut is_super = false;
        let code = if let Some(rest) = name.strip_prefix(b"SUPER::") {
            // look in the parents of the package of this code
            is_super = true;
            let found = objects::find_inherited_method(m.package.as_bytes(), rest);
            class = PStr::from(&*m.package);
            name = rest.into();
            found
        } else if let Some(i) = name.windows(2).rposition(|w| w == b"::") {
            let (package, method) = (name.slice(..i), name.slice(i + 2..));
            let found = objects::find_method(&package, &method);
            (class, name) = (package, method);
            found
        } else {
            let found = objects::find_method(&class, &name);
            // (this class is loaded when a file handle needs it)
            if found.is_none() && class == "IO::File" && !modules::is_loaded("IO/File.pm") {
                // (Perl does this in a string of code, which counts)
                eval::next_eval();
                self.require(&"IO/File.pm".into())?;
                objects::find_method(&class, &name)
            } else {
                found
            }
        };
        if let Some(c) = code {
            // (a class method gets the name of the class)
            return match places {
                Some(items) => self.call_with_places(&c, items, want),
                None => self.call_code(&c, args, want),
            };
        }
        // methods that all classes have
        match &name[..] {
            b"DOES" => {
                let role = args.get(1).cloned().unwrap_or_default();
                let role = self.text(&role)?;
                let is_it = match objects::find_method(&class, b"isa") {
                    _ if role == class => Sv::Int(1),
                    Some(code) => self.call_code(&code, vec![args[0].clone(), role.into()], Want::Scalar)?.into_scalar(),
                    None => Sv::Undef,
                };
                return Ok(Out::Scalar(is_it));
            }
            b"VERSION" if objects::class_of(&object).is_none() && class == "IO::File" => {
                return Err(self.die("Cannot find version of an unblessed reference"));
            }
            b"VERSION" => {
                let version = version::version(&class.to_text(), args.get(1));
                return version.map(Out::Scalar).map_err(|e| self.die(e));
            }
            b"import" | b"unimport" => return Ok(Out::new(want)),
            _ => {}
        }
        if !is_super && objects::is_a(&class, b"Image::ExifTool") {
            let code = CodeRef::Missing(Rc::new([&b"Image::ExifTool::"[..], &name].concat().into()));
            return self.call_code(&code, args, want);
        }
        let auto = if is_super {
            objects::find_inherited_method(&class, b"AUTOLOAD")
        } else {
            objects::find_method(&class, b"AUTOLOAD")
        };
        if let Some(auto) = auto {
            objects::set_autoload_name(&auto, &class, &name);
            return self.call_code(&auto, args, want);
        }
        if let Some(class) = objects::recursive_class(&class, false) {
            return Err(self.die(format!("Recursive inheritance detected in package '{class}'")));
        }
        let hint = if objects::package_exists(&class.to_text()) {
            String::new()
        } else {
            format!(" (perhaps you forgot to load \"{class}\"?)")
        };
        Err(self.die(format!("Can't locate object method \"{name}\" via package \"{class}\"{hint}")))
    }

    // ---- eval ------------------------------------------------------------------------------------

    /// The code that follows is within a block, which `next` or `last` can end.
    pub(in crate::perl) fn enter_block(&mut self) {
        self.active.push(Active::Loop(None));
    }

    /// A configuration file is read by `eval { require $file }` in ExifTool.pm, which `use Image::ExifTool` in
    /// the script is loading.
    pub(in crate::perl) fn enter_config(&mut self, file: &str) {
        let levels = [
            (file, 0, Called::Block, Want::Void),
            (file, 0, Called::Sub { name: "main::BEGIN".into(), has_args: true, code: None }, Want::Void),
            ("exiftool", 43, Called::File("Image/ExifTool.pm".into()), Want::Scalar),
        ];
        for (file, line, called, want) in levels {
            let (warnings, args, shifted) = (self.line.warnings, None, Vec::new());
            self.callers.push(Caller {
                package: "main".into(),
                file: file.into(),
                line,
                warnings,
                called,
                want,
                args,
                shifted,
            });
        }
        // (it is within a block, which ends if the file has a `next` outside of loops)
        self.active.extend([Active::Eval, Active::Sub, Active::Eval, Active::Loop(None), Active::Eval]);
        self.line.number = 10298;
        self.enter_eval(Want::Void);
    }

    fn enter_eval(&mut self, want: Want) {
        self.callers.push(Caller {
            package: self.package(),
            file: self.frame.file.clone(),
            line: self.line.number,
            warnings: self.line.warnings,
            called: Called::Block,
            want,
            args: None,
            shifted: Vec::new(),
        });
    }

    /// `eval { ... }`
    pub(super) fn eval_block(&mut self, b: &Block, want: Want) -> R<Out> {
        let mut out = Out::new(want);
        let mark = self.saved.len();
        let frames = self.callers.len();
        symtab::eval_error().set("");
        self.enter_eval(want);
        let outer = std::mem::replace(&mut self.frame.want, want);
        let mut r = self.within(Active::Eval, |p| p.block(b, &mut out));
        self.frame.want = outer;
        if let Err(c) = r {
            // (this ends only the block)
            r = match *c {
                Ctl::Return(value) => {
                    out = value;
                    Ok(())
                }
                c => Err(Box::new(c)),
            };
        }
        self.after_eval(r.map(|()| out), want, mark, frames)
    }

    /// Set `$@`, and turn an error into an undefined value.
    fn after_eval(&mut self, r: R<Out>, want: Want, mark: usize, callers: usize) -> R<Out> {
        let err = symtab::eval_error();
        match r {
            Ok(out) => {
                self.callers.truncate(callers);
                err.set("");
                Ok(out)
            }
            Err(c) => {
                if !matches!(*c, Ctl::Die(_)) {
                    self.callers.truncate(callers);
                    return Err(c); // (a `next` in the block)
                }
                let c = self.died(c);
                self.restore(mark);
                self.callers.truncate(callers);
                if let Ctl::Die(v) = *c {
                    err.set(v);
                }
                Ok(if want == Want::List { Out::List(Vec::new()) } else { Out::Scalar(Sv::Undef) })
            }
        }
    }

    /// `eval $string`
    pub(super) fn eval_string(&mut self, e: &EvalStr, want: Want) -> R<Out> {
        let src = self.scalar(&e.src)?;
        let src = self.text(&src)?;
        let mark = self.saved.len();
        let callers = self.callers.len();
        symtab::eval_error().set("");
        let r = self.within(Active::Eval, |p| p.run_string(src, e, want));
        self.after_eval(r, want, mark, callers)
    }

    fn run_string(&mut self, src: PStr, e: &EvalStr, want: Want) -> R<Out> {
        // (the constants in it are parts of the string: they are new ones each time)
        let src = PStr::copy_from(&src).with_utf8(src.is_utf8());
        let text = src.clone();
        // make sure that all variables exist, because the string may refer to them
        for (name, slot) in &e.scope {
            if self.pad(*slot).is_undef() {
                let sigil = Sigil::of(name.first().copied()).unwrap_or(Sigil::Scalar);
                self.set_pad(*slot, parser::new_variable(sigil));
            }
        }
        let file: Rc<str> = format!("(eval {})", eval::next_eval()).into();
        let pad = self.frame.pad.clone();
        let outer = !self.given.is_empty();
        let mut run = |s: &Rc<PerlSub>, line| self.run_early(s, line);
        let source = Source { src, file: file.clone(), package: e.package.clone(), strict: e.strict, warnings: e.warnings, run_early: Some(&mut run) };
        let parsed = source.parse_nested(e, &pad, outer, want);
        let body = parsed.body;
        let mut new = vec![Sv::Undef; body.slots];
        for (outer, inner) in &body.captures {
            if let Some(p) = new.get_mut(*inner as usize) {
                *p = self.pad(*outer).clone();
            }
        }
        let mut missing = Vec::new();
        for (i, f) in parsed.free.iter().enumerate() {
            let v = self.given.iter().find(|(s, n, _)| *s == f.sigil && n.as_bytes() == &f.name[..]);
            let v = match v {
                Some((_, _, v)) => v.clone(),
                None => match crate::perl::eval::known_variable(f.sigil, &f.name) {
                    Some(v) => v,
                    None => {
                        missing.push(i);
                        continue;
                    }
                },
            };
            if let Some(p) = new.get_mut(f.slot as usize) {
                *p = v;
            }
        }
        let args = self.frame.args.clone();
        let frame = Frame {
            pad: new,
            args,
            want,
            file,
            early: Vec::new(),
            body: Some(body.clone()),
        };
        self.callers.push(Caller {
            package: self.package(),
            file: self.frame.file.clone(),
            line: self.line.number,
            warnings: self.line.warnings,
            called: Called::Text(text),
            want,
            args: None,
            shifted: Vec::new(),
        });
        let old = std::mem::replace(&mut self.frame, frame);
        let line = self.line;
        let matched = self.matched.clone();
        let r = self.read_notes(&parsed.notes, &parsed.free, &missing).and_then(|()| self.run_body(&body));
        self.matched = matched;
        self.line = line;
        self.frame = old;
        self.callers.pop();
        r
    }

    /// Run code while other code is being parsed (`BEGIN`, `use`).
    pub(in crate::perl) fn run_early(&mut self, s: &Rc<PerlSub>, line: u32) -> Result<Vec<Sv>, PStr> {
        // (for `caller`, it is called by an `eval` at the current position of the parser)
        let Ok(SubCode::Body(body, _)) = s.code() else { return Ok(Vec::new()) };
        let place = Line { number: line, package: Package::new(&"main".into()), ..self.line };
        let old = (std::mem::replace(&mut self.frame.file, body.file.clone()), std::mem::replace(&mut self.line, place));
        self.enter_eval(Want::Void);
        let r = self.call_perl(s, ArrayRef::default(), Want::List);
        self.callers.pop();
        (self.frame.file, self.line) = old;
        match r {
            Ok(out) => Ok(out.into_list()),
            Err(c) => Err(super::error_text(*c)),
        }
    }

    /// Run the text of a file (`require` and `do`), or a string that ExifTool itself evaluates and where its `use strict`
    /// applies. The code is compiled in the current package.
    pub(in crate::perl) fn run_source(&mut self, src: PStr, file: &str, is_file: bool, want: Want) -> R<Out> {
        let name = PStr::from(file);
        let file: Rc<str> = file.into();
        let package = self.package();
        let mut run = |s: &Rc<PerlSub>, line| self.run_early(s, line);
        let (strict, warnings) = (if is_file { Strict::default() } else { Strict::ALL }, Warnings::default());
        let source = Source { src, file: file.clone(), package, strict, warnings, run_early: Some(&mut run) };
        let parsed = source.parse_file(is_file);
        let body = parsed.body;
        let frame = Frame {
            pad: vec![Sv::Undef; body.slots],
            args: None,
            want,
            file,
            early: Vec::new(),
            body: Some(body.clone()),
        };
        self.callers.push(Caller {
            package: self.package(),
            file: self.frame.file.clone(),
            line: self.line.number,
            warnings: self.line.warnings,
            called: Called::File(name),
            want,
            args: None,
            shifted: Vec::new(),
        });
        let old = std::mem::replace(&mut self.frame, frame);
        let line = self.line;
        let r = self.read_notes(&parsed.notes, &[], &[]);
        let r = r.and_then(|()| self.within(Active::Eval, |p| p.run_body(&body)));
        self.line = line;
        self.frame = old;
        self.callers.pop();
        r
    }
}

/// The error for a subroutine that ExifTool's `AUTOLOAD` doesn't find.
fn not_autoloaded(name: &str) -> Box<Ctl> {
    Box::new(Ctl::Die(format!("Undefined subroutine {name} called at Image/ExifTool.pm line 5615\n").into()))
}

/// Packages of ExifTool that load functions for writing when they are called the first time. They
/// have their own message for functions that don't exist.
///
/// @perl Image::ExifTool::AUTOLOAD
/// @perl Image::ExifTool::DoAutoLoad
fn has_autoload(package: &[u8]) -> bool {
    const MODULES: &[&str] =
        &["IPTC", "QuickTime", "RIFF", "XMP", "Exif", "CanonRaw", "PDF", "PNG", "Photoshop", "PostScript"];
    match package.strip_prefix(b"Image::ExifTool") {
        Some(b"") => true,
        Some(rest) => MODULES.iter().any(|m| rest.strip_prefix(b"::") == Some(m.as_bytes())),
        None => false,
    }
}

/// Can a subroutine see whether its arguments are the variables of the caller?
fn changes_arguments(code: &CodeRef) -> bool {
    match code {
        CodeRef::Native(d) => matches!(d.f, SubFn::Mut(_) | SubFn::Args(_)),
        CodeRef::Perl(s) => s.uses_aliases(),
        // (an `AUTOLOAD` may pass them on)
        CodeRef::Missing(_) => true,
    }
}

/// Is this certainly neither a variable nor a constant?
fn is_value(e: &Expr) -> bool {
    match e {
        Expr::Interp(_) | Expr::Concat(_) | Expr::Binary(..) | Expr::Chain(_) | Expr::Ref(_) => true,
        Expr::AnonArray(_) | Expr::AnonHash(_) | Expr::AnonSub(_) | Expr::CodeRef(_) => true,
        Expr::List(l) => l.iter().all(is_value),
        _ => false,
    }
}

/// Is this a variable or an element, which can be found again without any effects?
pub(super) fn is_variable(e: &Expr) -> bool {
    fn simple(e: &Expr) -> bool {
        match e {
            Expr::Const(_) | Expr::Lex(_) | Expr::Pkg(_) | Expr::Topic => true,
            Expr::Index(b) => array(&b.0) && simple(&b.1),
            Expr::Key(b) => hash(&b.0) && simple(&b.1),
            Expr::Deref(e, _) => simple(e),
            Expr::Interp(l) | Expr::Concat(l) => l.iter().all(simple),
            _ => false,
        }
    }
    fn array(a: &Array) -> bool {
        match a {
            Array::Lex(_) | Array::Pkg(_) | Array::Args => true,
            Array::Deref(e, _) => simple(e),
            _ => false,
        }
    }
    fn hash(h: &Hash) -> bool {
        match h {
            Hash::Lex(_) | Hash::Pkg(_) => true,
            Hash::Deref(e, _) => simple(e),
            _ => false,
        }
    }
    match e {
        Expr::Const(_) | Expr::Interp(_) | Expr::Concat(_) => false,
        Expr::Array(a) => array(a),
        e => simple(e),
    }
}
