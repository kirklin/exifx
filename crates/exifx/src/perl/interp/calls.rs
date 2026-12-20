// SPDX-License-Identifier: GPL-3.0-or-later
//! Calls of subroutines and methods, and `eval`.

use super::messages::jump_name;
use super::{Caller, Ctl, Frame, Interp, Out, Place, Want, R};
use crate::engine::registry::{SubDef, SubFn};
use crate::perl::ast::*;
use crate::perl::eval::{PerlSub, SubCode};
use crate::perl::parser::{self, Source, Strict};
use crate::perl::symtab::{self, Sigil};
use crate::perl::{objects, ArrayRef, CodeRef, PStr, ScalarRef, Sv};
use std::cell::RefCell;
use std::rc::Rc;

impl Interp<'_> {
    /// Evaluate the arguments of a call.
    fn arguments(&mut self, args: &[Expr]) -> R<Vec<Sv>> {
        let mut v = Vec::with_capacity(args.len());
        for a in args {
            self.list(a, &mut v)?;
        }
        Ok(v)
    }

    pub(super) fn call(&mut self, c: &Call, want: Want) -> R<Out> {
        if c.same_args {
            // `&foo;` shares the arguments of the current subroutine
            let code = self.callee(&c.code)?;
            let args = self.frame.args.get_or_insert_default().clone();
            return self.call_with(&code, args, want).map(|(out, _)| out);
        }
        let args = self.arguments(&c.args)?;
        let code = self.callee(&c.code)?;
        let elements = referenced_elements(&args, &c.args);
        let out = self.call_aliased(&code, args, &c.args, want)?;
        // (a reference to an element of an array or hash refers to a copy)
        for (copy, element) in elements {
            let val = copy.borrow().clone();
            if !super::same(&self.scalar(element)?, &val) {
                self.assign(element, val)?;
            }
        }
        Ok(out)
    }

    /// The code of a call.
    pub(super) fn callee(&mut self, c: &Callee) -> R<CodeRef> {
        match c {
            Callee::Named(g) => Ok(g.code()),
            Callee::Expr(e) => {
                let v = self.scalar(e)?;
                self.code_of(&v)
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
                Expr::Const(_) | Expr::Interp(_) | Expr::Binary(..) | Expr::Ref(_) => (1, None),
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
            CodeRef::Native(d) => self.call_native(d, &args, want).map(|o| (o, Some(0))),
            CodeRef::Perl(s) => self.call_perl(s, args, want),
            CodeRef::Missing(name) => {
                // it may have been defined since the reference was made
                match symtab::glob(name).code() {
                    CodeRef::Missing(_) => {}
                    code => return self.call_with(&code, args, want),
                }
                let package = name.windows(2).rposition(|w| w == b"::").map_or(&b"main"[..], |i| &name[..i]);
                if let Some(auto) = objects::find_method(package, b"AUTOLOAD") {
                    symtab::glob(&[package, b"::AUTOLOAD"].concat()).set(name.clone());
                    return self.call_with(&auto, args, want);
                }
                if has_autoload(package) {
                    let msg = format!("Undefined subroutine {name} called at Image/ExifTool.pm line 5615\n");
                    return Err(Box::new(Ctl::Die(msg.into())));
                }
                Err(self.die(format!("Undefined subroutine &{name} called")))
            }
        }
    }

    fn call_native(&mut self, d: &'static SubDef, args: &ArrayRef, want: Want) -> R<Out> {
        if !crate::engine::table::is_sub_loaded(d.name) {
            return Err(self.die(format!("Undefined subroutine &{} called", d.name)));
        }
        let mut a = args.borrow().clone();
        let code = CodeRef::Native(d);
        // another ExifTool object takes the place of the current one
        if let Some(Sv::EtObj(o)) = a.first() {
            let o = o.clone();
            if let Ok(mut et) = o.0.try_borrow_mut() {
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
            package: self.package().into(),
            file: self.frame.file.clone(),
            line: self.line,
            sub: s.name().into(),
            want,
        });
        let outer = std::mem::replace(&mut self.frame, frame);
        let line = self.line;
        let matched = self.matched.clone();
        let r = self.run_body(&body);
        self.matched = matched;
        self.line = line;
        let inner = std::mem::replace(&mut self.frame, outer);
        self.callers.pop();
        let out = r.map_err(|c| match *c {
            Ctl::Jump(j, _) => {
                self.die(format!("Can't \"{}\" outside a loop block", jump_name(j)))
            }
            c => Box::new(c),
        })?;
        Ok((out, (!inner.args_replaced).then_some(inner.shifted)))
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
                    let code = self.code_of(&v)?;
                    let mut args = vec![object];
                    for a in &m.args {
                        self.list(a, &mut args)?;
                    }
                    return self.call_code(&code, args, want);
                }
                v.to_pstr()
            }
        };
        let mut args = Vec::with_capacity(m.args.len() + 1);
        args.push(object.clone());
        for a in &m.args {
            self.list(a, &mut args)?;
        }
        let mut class = match objects::class_of(&object) {
            Some(c) => c,
            None if object.is_undef() => {
                return Err(self.die(format!("Can't call method \"{name}\" on an undefined value")));
            }
            None => {
                if let Some(out) = self.handle_method(&object, &name, &args[1..])? {
                    return Ok(out);
                }
                if object.is_ref() {
                    return Err(self.die(format!("Can't call method \"{name}\" on unblessed reference")));
                }
                let class = object.to_pstr();
                if class.is_empty() || !class.iter().all(|&c| c.is_ascii_alphanumeric() || b"_:'".contains(&c)) {
                    let how = if class.is_empty() { "without a package or object reference" } else {
                        return Err(self.die(format!(
                            "Can't locate object method \"{name}\" via package \"{class}\" (perhaps you forgot \
                             to load \"{class}\"?)"
                        )));
                    };
                    return Err(self.die(format!("Can't call method \"{name}\" {how}")));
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
            b"isa" => return Ok(Out::Scalar(Sv::bool(objects::is_a(&class, &text(args.get(1)))))),
            b"can" => {
                let found = objects::find_method(&class, &text(args.get(1)));
                return Ok(Out::Scalar(found.map_or(Sv::bool(false), Sv::Code)));
            }
            b"VERSION" => {
                return Ok(Out::Scalar(symtab::glob(&[&class[..], b"::VERSION"].concat()).get()));
            }
            b"import" | b"unimport" => return Ok(Out::new(want)),
            _ => {}
        }
        if objects::is_a(&class, b"Image::ExifTool") {
            let code = CodeRef::Missing([&b"Image::ExifTool::"[..], &name].concat().into());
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

    /// `eval { ... }`
    pub(super) fn eval_block(&mut self, b: &Block, want: Want) -> R<Out> {
        let mut out = Out::new(want);
        let mark = self.saved.len();
        let frames = self.callers.len();
        let r = self.block(b, &mut out);
        self.after_eval(r.map(|()| out), want, mark, frames)
    }

    /// Set `$@`, and turn an error into an undefined value.
    fn after_eval(&mut self, r: R<Out>, want: Want, mark: usize, callers: usize) -> R<Out> {
        let err = symtab::glob(b"main::@");
        match r {
            Ok(out) => {
                err.set("");
                Ok(out)
            }
            Err(c) => {
                if !matches!(*c, Ctl::Die(_)) {
                    return Err(c); // (a `return` or `next` in the block)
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
        let r = self.run_string(src, e, want);
        self.after_eval(r, want, mark, callers)
    }

    fn run_string(&mut self, src: PStr, e: &EvalStr, want: Want) -> R<Out> {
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
        let source = Source { src, file: file.clone(), package: e.package.clone(), strict: e.strict, run_early: Some(&mut run) };
        let parsed = source.parse_nested(&e.scope, &pad, outer);
        let parsed = parsed.map_err(|m| Box::new(Ctl::Die(Sv::Str(m))))?;
        for w in &parsed.warnings {
            if self.warnings_enabled() {
                self.issue_warning(w.clone())?;
            }
        }
        let body = parsed.body;
        let mut new = vec![Sv::Undef; body.slots];
        for (outer, inner) in &body.captures {
            if let Some(p) = new.get_mut(*inner as usize) {
                *p = self.pad(*outer).clone();
            }
        }
        for f in &parsed.free {
            let v = self.given.iter().find(|(s, n, _)| *s == f.sigil && n.as_bytes() == &f.name[..]);
            let v = match v {
                Some((_, _, v)) => v.clone(),
                None => match crate::perl::eval::known_variable(f.sigil, &f.name) {
                    Some(v) => v,
                    None => {
                        let msg = parser::undeclared_message(f.sigil, &f.name, &file, f.line);
                        return Err(Box::new(Ctl::Die(msg.into())));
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
            package: self.package().into(),
            file: self.frame.file.clone(),
            line: self.line,
            sub: "(eval)".into(),
            want,
        });
        let old = std::mem::replace(&mut self.frame, frame);
        let line = self.line;
        let matched = self.matched.clone();
        let r = self.run_body(&body);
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

    /// Read and run a file (`require` and `do`). Its code is compiled in the current package.
    pub(in crate::perl) fn run_source(&mut self, src: PStr, file: &str, want: Want) -> R<Out> {
        let file: Rc<str> = file.into();
        let package: Rc<str> = self.package().into();
        let mut run = |s: &Rc<PerlSub>| self.run_early(s);
        let source =
            Source { src, file: file.clone(), package, strict: Strict::default(), run_early: Some(&mut run) };
        let parsed = source.parse_file().map_err(|m| Box::new(Ctl::Die(Sv::Str(m))))?;
        for w in &parsed.warnings {
            if self.warnings_enabled() {
                self.issue_warning(w.clone())?;
            }
        }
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
            package: self.package().into(),
            file: self.frame.file.clone(),
            line: self.line,
            sub: "(eval)".into(),
            want,
        });
        let old = std::mem::replace(&mut self.frame, frame);
        let line = self.line;
        let r = self.run_body(&body);
        self.line = line;
        self.frame = old;
        self.callers.pop();
        r
    }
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

/// The arguments that are references to an element, such as `\$_[0]`, with the element.
fn referenced_elements<'a>(args: &[Sv], exprs: &'a [Expr]) -> Vec<(ScalarRef, &'a Expr)> {
    if args.len() != exprs.len() {
        return Vec::new(); // (some of the expressions are lists)
    }
    let pairs = args.iter().zip(exprs).filter_map(|(a, e)| match (a, e) {
        (Sv::Ref(copy), Expr::Ref(x)) if matches!(**x, Expr::Index(_) | Expr::Key(_)) && is_variable(x) => {
            Some((copy.clone(), &**x))
        }
        _ => None,
    });
    pairs.collect()
}

/// Can the expression be evaluated a second time to assign a value to it? This is needed if a
/// subroutine changes its arguments.
fn is_variable(e: &Expr) -> bool {
    fn simple(e: &Expr) -> bool {
        match e {
            Expr::Const(_) | Expr::Lex(_) | Expr::Pkg(_) | Expr::Topic => true,
            Expr::Index(b) => array(&b.0) && simple(&b.1),
            Expr::Key(b) => hash(&b.0) && simple(&b.1),
            Expr::Deref(e, _) => simple(e),
            Expr::Interp(l) => l.iter().all(simple),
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
        Expr::Const(_) | Expr::Interp(_) => false,
        Expr::Array(a) => array(a),
        e => simple(e),
    }
}
