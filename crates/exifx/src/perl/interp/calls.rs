// SPDX-License-Identifier: GPL-3.0-or-later
//! Calls of subroutines and methods, and `eval`.

use super::jumps::Active;
use super::messages::signal_handler;
use super::{Called, Caller, Ctl, Frame, Interp, Out, Place, Want, R};
use crate::engine::registry::{self, SubDef, SubFn};
use crate::perl::ast::*;
use crate::perl::eval::{PerlSub, SubCode};
use crate::perl::parser::{self, Source, Strict};
use crate::perl::symtab::{self, Sigil};
use crate::perl::warnings::Warnings;
use crate::perl::{collect_warnings, library, objects, undefined, version, ArrayRef, CodeRef, PStr, Sv};
use std::cell::RefCell;
use std::rc::Rc;

impl Interp<'_> {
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
                    self.hash_items(&h, out);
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
            return r.map(|(out, _)| out);
        }
        let mut args = Vec::with_capacity(c.args.len());
        self.arguments(&c.args, &mut args)?;
        let code = self.callee(&c.code)?;
        self.call_aliased(&code, args, &c.args, want)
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

    /// Call a subroutine. Changes of the elements of `@_` are written back to the variables that
    /// were given as arguments.
    fn call_aliased(&mut self, code: &CodeRef, args: Vec<Sv>, exprs: &[Expr], want: Want) -> R<Out> {
        let changes = match code {
            CodeRef::Native(d) => matches!(d.f, SubFn::Mut(_)),
            _ => true,
        };
        if !changes || !exprs.iter().any(is_variable) {
            return self.call_code(code, args, want);
        }
        let old = args.clone();
        let array = Rc::new(RefCell::new(args));
        let (out, shifted) = self.call_with(code, array.clone(), want)?;
        if let Some(shifted) = shifted {
            let changed: Vec<(usize, Sv)> = {
                let now = array.borrow();
                let pairs = now.iter().enumerate().map(|(i, v)| (i + shifted, v));
                pairs
                    .filter(|(i, v)| old.get(*i).is_some_and(|o| !super::same(o, v)))
                    .map(|(i, v)| (i, v.clone()))
                    .collect()
            };
            if !changed.is_empty() {
                self.change_arguments(exprs, &changed)?;
            }
        }
        Ok(out)
    }

    /// Assign new values to the variables that were given as arguments.
    fn change_arguments(&mut self, exprs: &[Expr], changed: &[(usize, Sv)]) -> R<()> {
        let mut start = 0;
        for e in exprs {
            let (n, place) = match e {
                Expr::Array(a @ (Array::Lex(_) | Array::Pkg(_) | Array::Args | Array::Deref(..))) => {
                    let array = self.array(a, false)?;
                    let n = array.as_ref().map_or(0, |a| a.borrow().len());
                    for (i, v) in changed.iter().filter(|(i, _)| (start..start + n).contains(i)) {
                        if let Some(a) = &array {
                            self.store(&Place::Index(a.clone(), i - start), v.clone())?;
                        }
                    }
                    (n, None)
                }
                Expr::Hash(h) => (self.hash(h, false)?.map_or(0, |h| self.hash_len(&h) * 2), None),
                e if is_variable(e) => (1, Some(e)),
                // (nothing can be said about the number of values of other lists)
                Expr::Const(_) | Expr::Interp(_) | Expr::Concat(_) | Expr::Binary(..) | Expr::Chain(_) | Expr::Ref(_) => {
                    (1, None)
                }
                _ => return Ok(()),
            };
            if let (Some(e), Some((_, v))) = (place, changed.iter().find(|(i, _)| *i == start)) {
                self.assign(e, v.clone())?;
            }
            start += n;
        }
        Ok(())
    }

    /// Call a subroutine with the given arguments.
    pub(super) fn call_code(&mut self, code: &CodeRef, args: Vec<Sv>, want: Want) -> R<Out> {
        self.call_with(code, Rc::new(RefCell::new(args)), want).map(|(out, _)| out)
    }

    /// Call a subroutine with the given `@_`. Returns the number of arguments that were removed
    /// from its start as well, or `None` if they have been replaced.
    pub(in crate::perl) fn call_with(&mut self, code: &CodeRef, args: ArrayRef, want: Want) -> R<(Out, Option<usize>)> {
        match code {
            CodeRef::Native(d) => {
                let out = self.call_native(d, &args, want)?;
                self.update_links()?;
                Ok((out, Some(0)))
            }
            CodeRef::Perl(s) => self.call_perl(s, args, want),
            CodeRef::Missing(name) => {
                // it may have been defined since the reference was made
                match symtab::glob(name).code() {
                    CodeRef::Missing(_) => {}
                    code => return self.call_with(&code, args, want),
                }
                let package = name.windows(2).rposition(|w| w == b"::").map_or(&b"main"[..], |i| &name[..i]);
                if let Some(auto) = objects::find_method(package, b"AUTOLOAD") {
                    symtab::glob(&[package, b"::AUTOLOAD"].concat()).set(PStr::clone(name));
                    return self.call_with(&auto, args, want);
                }
                if has_autoload(package) {
                    return Err(not_autoloaded(&name.to_text()));
                }
                Err(self.die(format!("Undefined subroutine &{name} called")))
            }
        }
    }

    fn call_native(&mut self, d: &'static SubDef, args: &ArrayRef, want: Want) -> R<Out> {
        if !crate::engine::table::is_sub_loaded(d.name) {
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
                a[0] = Sv::Et;
                return match want {
                    Want::List => et.call_code_list(&code, &mut a).map(Out::List),
                    _ => et.call_code(&code, &mut a).map(Out::Scalar),
                }
                .map_err(|e| self.native_error(e));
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

    fn call_perl(&mut self, s: &Rc<PerlSub>, args: ArrayRef, want: Want) -> R<(Out, Option<usize>)> {
        let code = match s.code() {
            Ok(c) => c,
            Err(e) => return Err(Box::new(Ctl::Die(Sv::Str(e)))),
        };
        let (body, captured) = match code {
            SubCode::Constant(l) => {
                return Ok((
                    match want {
                        Want::List => Out::List(l),
                        _ => Out::Scalar(l.last().cloned().unwrap_or_default()),
                    },
                    Some(0),
                ));
            }
            SubCode::Missing => {
                let name = PStr::from(s.name());
                return Err(self.die(format!("Undefined subroutine &{name} called")));
            }
            SubCode::Body(b, c) => (b, c),
        };
        let has_args = !std::mem::take(&mut self.same_args);
        if library::is_own(&body.file) {
            registry::load_file_of(s.name());
        }
        let mut pad = vec![Sv::Undef; body.slots];
        for ((_, slot), v) in body.captures.iter().zip(captured.iter()) {
            if let Some(p) = pad.get_mut(*slot as usize) {
                *p = v.clone();
            }
        }
        let frame = Frame {
            pad,
            args: Some(args),
            shifted: 0,
            args_replaced: false,
            want,
            file: body.file.clone(),
            early: Vec::new(),
            body: Some(body.clone()),
        };
        self.callers.push(Caller {
            package: self.package(),
            file: self.frame.file.clone(),
            line: self.line.number,
            called: Called::Sub { name: s.name().into(), has_args },
            want,
        });
        let outer = std::mem::replace(&mut self.frame, frame);
        let line = self.line;
        let matched = self.matched.clone();
        let r = self.within(Active::Sub, |p| p.run_body(&body));
        self.matched = matched;
        self.line = line;
        let inner = std::mem::replace(&mut self.frame, outer);
        self.callers.pop();
        Ok((r?, (!inner.args_replaced).then_some(inner.shifted)))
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
        let name = [body.package.as_bytes(), b"::", &body.name].concat();
        PerlSub::new(name.into(), body.clone(), captured)
    }

    // ---- methods ---------------------------------------------------------------------------------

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
        self.arguments(&m.args, &mut args)?;
        // (messages contain only the last part of the name)
        let short = name.windows(2).rposition(|w| w == b"::").map_or(name.clone(), |i| name.slice(i + 2..));
        let mut class = match objects::class_of(&object) {
            Some(c) => c,
            None if object.is_undef() => {
                return Err(self.die(format!("Can't call method \"{short}\" on an undefined value")));
            }
            None => {
                if let Some(out) = self.handle_method(&object, &name, &args[1..])? {
                    return Ok(out);
                }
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
        let code = if let Some(rest) = name.strip_prefix(b"SUPER::") {
            // look in the parents of the package of this code
            let parents = symtab::glob(&[m.package.as_bytes(), b"::ISA"].concat()).array();
            let parents: Vec<PStr> = parents.borrow().iter().map(Sv::to_pstr).collect();
            let found = parents.iter().find_map(|p| objects::find_method(p, rest));
            class = PStr::from(&*m.package);
            name = rest.into();
            found
        } else if let Some(i) = name.windows(2).rposition(|w| w == b"::") {
            let (package, method) = (name.slice(..i), name.slice(i + 2..));
            let found = objects::find_method(&package, &method);
            (class, name) = (package, method);
            found
        } else {
            objects::find_method(&class, &name)
        };
        if let Some(c) = code {
            // (a class method gets the name of the class)
            return self.call_aliased_method(&c, args, m, want);
        }
        // methods that all classes have
        let text = |v: Option<&Sv>| v.map(Sv::to_pstr).unwrap_or_default();
        match &name[..] {
            b"isa" => return Ok(Out::Scalar(objects::isa(&args[0], &text(args.get(1))))),
            b"can" => return Ok(Out::Scalar(objects::can(&args[0], &text(args.get(1))))),
            b"VERSION" => {
                let version = version::version(&class.to_text(), args.get(1));
                return version.map(Out::Scalar).map_err(|e| self.die(e));
            }
            b"import" => {
                let list = args.get(1..).unwrap_or_default();
                let list = Some(list).filter(|l| !l.is_empty());
                let package = self.line.package.name();
                let imported = crate::perl::modules::import(&class.to_text(), &package, list);
                return imported.map(|()| Out::new(want)).map_err(|e| self.die(e));
            }
            b"unimport" => return Ok(Out::new(want)),
            _ => {}
        }
        if objects::is_a(&class, b"Image::ExifTool") {
            let code = CodeRef::Missing(Rc::new([&b"Image::ExifTool::"[..], &name].concat().into()));
            return self.call_code(&code, args, want);
        }
        if let Some(auto) = objects::find_method(&class, b"AUTOLOAD") {
            symtab::glob(&[&class[..], b"::AUTOLOAD"].concat()).set([&class[..], b"::", &name].concat());
            return self.call_code(&auto, args, want);
        }
        let hint = if objects::package_exists(&class.to_text()) {
            String::new()
        } else {
            format!(" (perhaps you forgot to load \"{class}\"?)")
        };
        Err(self.die(format!("Can't locate object method \"{name}\" via package \"{class}\"{hint}")))
    }

    /// Call a method, writing changed arguments back.
    fn call_aliased_method(&mut self, code: &CodeRef, args: Vec<Sv>, m: &Method, want: Want) -> R<Out> {
        let changes = match code {
            CodeRef::Native(d) => matches!(d.f, SubFn::Mut(_)),
            _ => true,
        };
        if !changes || !m.args.iter().any(is_variable) {
            return self.call_code(code, args, want);
        }
        let old = args.clone();
        let array = Rc::new(RefCell::new(args));
        let (out, shifted) = self.call_with(code, array.clone(), want)?;
        if let Some(shifted) = shifted {
            let changed: Vec<(usize, Sv)> = {
                let now = array.borrow();
                now.iter()
                    .enumerate()
                    .map(|(i, v)| (i + shifted, v))
                    .filter(|(i, v)| *i > 0 && old.get(*i).is_some_and(|o| !super::same(o, v)))
                    .map(|(i, v)| (i - 1, v.clone()))
                    .collect()
            };
            if !changed.is_empty() {
                self.change_arguments(&m.args, &changed)?;
            }
        }
        Ok(out)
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
            (file, 0, Called::Sub { name: "main::BEGIN".into(), has_args: true }, Want::Void),
            ("exiftool", 43, Called::File("Image/ExifTool.pm".into()), Want::Scalar),
        ];
        for (file, line, called, want) in levels {
            self.callers.push(Caller { package: "main".into(), file: file.into(), line, called, want });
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
            called: Called::Block,
            want,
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
                Ctl::Return(list) => {
                    out.set(list);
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
        let src = objects::text(&src);
        let mark = self.saved.len();
        let callers = self.callers.len();
        symtab::eval_error().set("");
        let r = self.within(Active::Eval, |p| p.run_string(src, e, want));
        self.after_eval(r, want, mark, callers)
    }

    fn run_string(&mut self, src: PStr, e: &EvalStr, want: Want) -> R<Out> {
        // (the constants in it are parts of the string: they are new ones each time)
        let src = PStr::copy_from(&src);
        let text = src.clone();
        // make sure that all variables exist, because the string may refer to them
        for (name, slot) in &e.scope {
            if self.pad(*slot).is_undef() {
                let sigil = Sigil::of(name.first().copied()).unwrap_or(Sigil::Scalar);
                self.set_pad(*slot, parser::new_variable(sigil));
            }
        }
        let file: Rc<str> = format!("(eval {})", crate::perl::eval::next_eval()).into();
        let pad = self.frame.pad.clone();
        let outer = !self.given.is_empty();
        let mut run = |s: &Rc<PerlSub>| self.run_early(s);
        let source = Source { src, file: file.clone(), package: e.package.clone(), strict: e.strict, warnings: e.warnings, run_early: Some(&mut run) };
        let parsed = source.parse_nested(e, &pad, outer);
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
            shifted: 0,
            args_replaced: false,
            want,
            file,
            early: Vec::new(),
            body: Some(body.clone()),
        };
        self.callers.push(Caller {
            package: self.package(),
            file: self.frame.file.clone(),
            line: self.line.number,
            called: Called::Text(text),
            want,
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
    pub(in crate::perl) fn run_early(&mut self, s: &Rc<PerlSub>) -> Result<Vec<Sv>, PStr> {
        match self.call_perl(s, ArrayRef::default(), Want::List) {
            Ok((out, _)) => Ok(out.into_list()),
            Err(c) => Err(super::error_text(*c)),
        }
    }

    /// Run the text of a file (`require` and `do`), or a string that ExifTool itself evaluates and where its `use strict`
    /// applies. The code is compiled in the current package.
    pub(in crate::perl) fn run_source(&mut self, src: PStr, file: &str, is_file: bool, want: Want) -> R<Out> {
        let name = PStr::from(file);
        let file: Rc<str> = file.into();
        let package = self.package();
        let mut run = |s: &Rc<PerlSub>| self.run_early(s);
        let (strict, warnings) = (if is_file { Strict::default() } else { Strict::ALL }, Warnings::default());
        let source = Source { src, file: file.clone(), package, strict, warnings, run_early: Some(&mut run) };
        let parsed = source.parse_file(is_file);
        let body = parsed.body;
        let frame = Frame {
            pad: vec![Sv::Undef; body.slots],
            args: None,
            shifted: 0,
            args_replaced: false,
            want,
            file,
            early: Vec::new(),
            body: Some(body.clone()),
        };
        self.callers.push(Caller {
            package: self.package(),
            file: self.frame.file.clone(),
            line: self.line.number,
            called: Called::File(name),
            want,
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

/// Can the expression be evaluated a second time to assign a value to it? This is needed if a
/// subroutine changes its arguments.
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
