// SPDX-License-Identifier: GPL-3.0-or-later
//! Parsing of statements and declarations.

use super::expr::scalar;
use super::lex::{is_space, is_word_start, name_end, normal_name};
use super::strings::Within;
use super::{Note, Parser, Result, Strict, Unit};
use crate::perl::ast::*;
use crate::perl::eval::{self, PerlSub, Redefinition};
use crate::perl::features::{Feature, Features};
use crate::perl::io::FileHandle;
use crate::perl::layers::Spec;
use crate::perl::symtab::{self, Sigil};
use crate::perl::version::check_perl;
use crate::perl::warnings::{Line, Pragmas, Warnings, HINT_BYTES, HINT_LOCALE, HINT_UTF8};
use crate::pcat;
use crate::perl::{modules, CodeRef, PStr, Sv};
use std::rc::Rc;

impl Parser<'_> {
    /// Statements up to the end of the source, or to a closing brace.
    pub(super) fn statements(&mut self, to_end: bool) -> Result<Block> {
        let first_slot = self.unit().slots;
        let mut stmts = Vec::new();
        let mut labels = Vec::new();
        loop {
            self.skip_pod();
            if self.eof() {
                if to_end {
                    break;
                }
                return Err(self.missing_brace());
            }
            match self.peek() {
                b'}' if to_end => return Err(self.syntax_error()),
                b'}' => break,
                b';' => {
                    self.pos += 1;
                    continue;
                }
                _ => {}
            }
            if matches!(self.word(), b"__END__" | b"__DATA__") {
                if self.word() == b"__DATA__" && self.in_file {
                    self.open_data();
                }
                self.pos = self.src.len();
                break;
            }
            self.forget_line();
            let is_our = matches!(self.word(), b"our" | b"state");
            let stmt = self.statement()?;
            labels.extend(self.labels.drain(..).map(|l| (l, stmts.len())));
            self.introduce();
            if !matches!(stmt.op, StmtOp::Nop) {
                stmts.push((stmt, is_our));
            }
        }
        self.introduce();
        for (s, is_our) in stmts.split_last().map_or(&[][..], |(_, others)| others) {
            // (a declaration has an effect, although this can't be seen in the tree)
            if !is_our {
                self.check_unused(s);
            }
        }
        let labels = (!labels.is_empty()).then(|| labels.into());
        let slots = first_slot..self.unit().slots;
        Ok(Block { stmts: stmts.into_iter().map(|(s, _)| s).collect(), labels, slots })
    }

    /// The rest of a file after `__DATA__` can be read with `<DATA>`.
    fn open_data(&mut self) {
        let rest = self.rest();
        let start = rest.iter().position(|c| *c == b'\n').map_or(self.src.len(), |i| self.pos + i + 1);
        let name = PStr::from(self.file.as_bytes());
        let is_same = std::fs::read(crate::engine::files::path(&name)).is_ok_and(|d| d[..] == self.src[..]);
        let h = if is_same {
            let h = FileHandle::open("<", &[Sv::Str(name)]);
            h.iter().for_each(|h| _ = h.seek(start as i64, 0));
            h
        } else {
            FileHandle::open("<", &[Sv::new_ref(Sv::Str(self.src.slice(start..)))])
        };
        // (with `use utf8` not only the code is in UTF-8)
        if self.warnings.has_hint(HINT_UTF8) {
            h.iter().for_each(|h| _ = h.add_layers(&[Spec::new("utf8")]));
        }
        symtab::glob(format!("{}::DATA", self.package).as_bytes()).set_io(h);
    }

    /// `{ ... }`
    pub(super) fn block(&mut self) -> Result<Block> {
        self.expect(b'{')?;
        self.rest_of_block()
    }

    /// The same as the first argument of a function, where the brace could be the start of a
    /// hash as well. This makes a difference for the line of the statement.
    pub(super) fn argument_block(&mut self) -> Result<Block> {
        self.expect(b'{')?;
        self.skip();
        self.rest_of_block()
    }

    fn rest_of_block(&mut self) -> Result<Block> {
        let line = self.line();
        self.forget_line();
        let within = std::mem::replace(&mut self.within, Within::Code);
        let (strict, warnings, package) = (self.strict, self.warnings, self.package.clone());
        let features = self.features;
        self.open_block();
        let b = self.statements(false)?;
        self.close_block();
        (self.strict, self.warnings, self.package) = (strict, warnings, package);
        self.features = features;
        self.within = within;
        self.expect(b'}')?;
        self.forget_line();
        self.note(line);
        Ok(b)
    }

    fn statement(&mut self) -> Result<Stmt> {
        self.mark();
        let line = self.here();
        if self.peek() == b'{' && !self.is_anon_hash() {
            return Ok(Stmt { line, op: self.bare_block(None)? });
        }
        let word = self.word().to_vec();
        let end = self.pos + word.len();
        if !word.is_empty() {
            // a label
            let mut colon = end;
            while self.src.get(colon).is_some_and(|&c| is_space(c)) {
                colon += 1;
            }
            let is_label = self.src.get(colon) == Some(&b':')
                && self.src.get(colon + 1) != Some(&b':')
                && Func::find(&word).is_none()
                && !matches!(&word[..], b"q" | b"qq" | b"qw" | b"m" | b"s" | b"y" | b"tr" | b"qr" | b"default");
            if is_label {
                self.pos = colon + 1;
                self.skip_pod();
                let label = PStr::from(word);
                let stmt = self.labeled(Some(label.clone()))?;
                self.labels.push(label);
                return Ok(stmt);
            }
            if !self.arrow_follows(end) && !self.src[end..].starts_with(b"::") {
                if let Some(op) = self.compound(&word, None)? {
                    return Ok(Stmt { line, op });
                }
                if let Some(op) = self.declaration_statement(&word)? {
                    return Ok(Stmt { line, op });
                }
            }
        }
        self.simple_statement()
    }

    /// The statement after a label.
    fn labeled(&mut self, label: Option<PStr>) -> Result<Stmt> {
        let line = self.here();
        if self.peek() == b'{' {
            return Ok(Stmt { line, op: self.bare_block(label)? });
        }
        let word = self.word().to_vec();
        if let Some(op) = self.compound(&word, label)? {
            return Ok(Stmt { line, op });
        }
        if matches!(self.peek(), b';' | b'}') || self.eof() {
            return Ok(Stmt { line, op: StmtOp::Nop });
        }
        self.statement()
    }

    fn bare_block(&mut self, label: Option<PStr>) -> Result<StmtOp> {
        let body = self.block()?;
        let cont = self.continue_block()?;
        Ok(StmtOp::Block(Box::new(Bare { label, body, cont })))
    }

    fn continue_block(&mut self) -> Result<Option<Block>> {
        self.skip();
        if self.word() != b"continue" || self.next_char(self.pos + 8) != b'{' {
            return Ok(None);
        }
        self.pos += 8;
        self.block().map(Some)
    }

    /// An expression with an optional modifier.
    fn simple_statement(&mut self) -> Result<Stmt> {
        let e = self.full_expr()?;
        self.skip();
        let word = self.word().to_vec();
        let cond = match &word[..] {
            b"if" | b"unless" | b"while" | b"until" | b"for" | b"foreach" => {
                self.modifier(&word);
                let cond = self.full_expr()?;
                if matches!(&word[..], b"if" | b"unless") {
                    self.condition(&cond);
                }
                Some(cond)
            }
            b"when" if self.features.has(Feature::Switch) => {
                self.modifier(&word);
                self.warning("when is experimental");
                let cond = self.full_expr()?;
                Some(self.when_condition(cond))
            }
            _ => None,
        };
        self.skip();
        match self.peek() {
            b';' => self.note_line(),
            b'}' => {}
            _ if self.eof() => {}
            _ => return Err(self.syntax_error()),
        }
        let line = self.take_line();
        self.place_barewords(line);
        self.eat(b";");
        let line = Line { number: line, ..self.here() };
        let Some(cond) = cond else { return Ok(Stmt { line, op: StmtOp::Expr(e) }) };
        let op = match &word[..] {
            b"if" => StmtOp::Expr(Expr::Logic(Logic::And, vec![self.in_scalar(cond), e])),
            b"unless" => StmtOp::Expr(Expr::Logic(Logic::Or, vec![self.in_scalar(cond), e])),
            b"when" => {
                let body = Block::new(line, StmtOp::Expr(e));
                StmtOp::When(Box::new(When { cond: Some(cond), body }))
            }
            b"while" | b"until" => {
                let post = matches!(e, Expr::Do(_));
                let cond = loop_condition(cond, word == b"until");
                let body = Block::new(line, StmtOp::Expr(e));
                self.check_last(&body);
                StmtOp::Loop(Box::new(Loop { label: None, init: None, cond: Some(cond), step: None, body, cont: None, post }))
            }
            _ => {
                let body = Block::new(line, StmtOp::Expr(e));
                self.check_last(&body);
                let var = LoopVar::Pkg(symtab::topic());
                StmtOp::Foreach(Box::new(Foreach { label: None, var, list: cond, body, cont: None }))
            }
        };
        Ok(Stmt { line, op })
    }

    /// The words without a meaning that were found belong to a statement at the given line.
    fn place_barewords(&mut self, line: u32) {
        for b in self.barewords.iter_mut().rev().take_while(|b| b.1 == 0) {
            b.1 = line;
        }
        let slices = self.units.last_mut().map(|u| &mut u.slices);
        for s in slices.into_iter().flat_map(|l| l.iter_mut().rev()).take_while(|s| s.1 == 0) {
            s.1 = line;
        }
    }

    pub(super) fn modifier(&mut self, word: &[u8]) {
        self.mark();
        self.pos += word.len();
    }

    /// Statements that contain blocks.
    fn compound(&mut self, word: &[u8], label: Option<PStr>) -> Result<Option<StmtOp>> {
        match word {
            b"if" | b"unless" => self.if_statement(word == b"unless").map(Some),
            b"while" | b"until" => {
                self.modifier(word);
                self.expect(b'(')?;
                self.open_block();
                self.skip();
                let cond = if self.peek() == b')' { None } else { Some(self.full_expr()?) };
                self.expect(b')')?;
                self.place_barewords(self.line());
                self.introduce();
                let cond = cond.map(|c| loop_condition(c, word == b"until"));
                let body = self.block()?;
                self.check_last(&body);
                let cont = self.continue_block()?;
                self.close_block();
                Ok(Some(StmtOp::Loop(Box::new(Loop { label, init: None, cond, step: None, body, cont, post: false }))))
            }
            b"for" | b"foreach" => self.for_statement(word, label).map(Some),
            _ => self.switch_statement(word),
        }
    }

    fn if_statement(&mut self, unless: bool) -> Result<StmtOp> {
        let mut arms = Vec::new();
        let mut other = None;
        let mut negate = unless;
        let mut blocks = 0;
        let mut line = self.line();
        self.pos += if unless { 6 } else { 2 };
        loop {
            self.expect(b'(')?;
            self.open_block();
            blocks += 1;
            let cond = self.full_expr()?;
            self.condition(&cond);
            self.expect(b')')?;
            self.place_barewords(line);
            self.introduce();
            let cond = Test { expr: self.in_scalar(cond), negate };
            negate = false;
            arms.push((line, cond, self.block()?));
            self.skip();
            match self.word() {
                b"elsif" => {
                    self.mark();
                    line = self.line();
                    self.pos += 5;
                }
                b"else" => {
                    self.mark();
                    self.pos += 4;
                    other = Some(self.block()?);
                    break;
                }
                _ => break,
            }
        }
        // (variables declared in the conditions are visible to the end of the statement)
        for _ in 0..blocks {
            self.close_block();
        }
        Ok(StmtOp::If(Box::new(If { arms, other })))
    }

    fn for_statement(&mut self, word: &[u8], label: Option<PStr>) -> Result<StmtOp> {
        self.modifier(word);
        self.skip();
        self.open_block();
        let mut var = LoopVar::Pkg(symtab::topic());
        let how = self.word();
        if !how.is_empty() {
            // (a type may follow after `my`)
            let mut i = self.pos;
            if matches!(how, b"my" | b"our" | b"state") {
                i = self.after_space(i + how.len());
            }
            i = self.after_space(name_end(&self.src, i, true));
            if self.src.get(i) != Some(&b'$') {
                return Err(self.fatal("Missing $ on loop variable"));
            }
        }
        if matches!(how, b"my" | b"our" | b"state") {
            let our = how == b"our";
            self.pos += how.len();
            self.skip();
            self.variable_type()?;
            let name = self.loop_variable()?;
            var = if our {
                LoopVar::Pkg(self.declare_our(Sigil::Scalar, &name))
            } else {
                LoopVar::Lex(self.declare(Sigil::Scalar, &name))
            };
        } else if self.peek() == b'$' {
            let name = self.loop_variable()?;
            var = match self.scalar(&name) {
                Expr::Lex(s) => LoopVar::Lex(s),
                Expr::Pkg(g) => LoopVar::Pkg(g),
                _ => LoopVar::Pkg(symtab::topic()),
            };
        } else {
            // `for (init; condition; step)`
            self.expect(b'(')?;
            self.skip();
            let first = if matches!(self.peek(), b';' | b')') { None } else { Some(self.full_expr()?) };
            self.skip();
            if self.peek() == b';' {
                return self.for_loop(first, label);
            }
            self.expect(b')')?;
            let list = first.unwrap_or_else(|| Expr::List(Vec::new()));
            return self.foreach_body(label, var, list);
        }
        self.expect(b'(')?;
        self.skip();
        // (the variable isn't visible in the list)
        let pending = std::mem::take(&mut self.unit().pending);
        let list = if self.peek() == b')' { Expr::List(Vec::new()) } else { self.full_expr()? };
        self.expect(b')')?;
        self.unit().pending.extend(pending);
        self.introduce();
        self.foreach_body(label, var, list)
    }

    /// The name of the variable of a loop. The position is at the dollar sign.
    fn loop_variable(&mut self) -> Result<PStr> {
        if self.peek() != b'$' {
            return Err(self.syntax_error());
        }
        self.mark();
        self.pos += 1;
        let end = name_end(&self.src, self.pos, true);
        if end == self.pos {
            return Err(self.syntax_error());
        }
        let name = normal_name(&self.src[self.pos..end]);
        self.pos = end;
        Ok(name)
    }

    fn foreach_body(&mut self, label: Option<PStr>, var: LoopVar, list: Expr) -> Result<StmtOp> {
        self.place_barewords(self.line());
        let body = self.block()?;
        self.check_last(&body);
        let cont = self.continue_block()?;
        self.close_block();
        Ok(StmtOp::Foreach(Box::new(Foreach { label, var, list, body, cont })))
    }

    /// `for (init; condition; step)`: the position is at the first semicolon.
    fn for_loop(&mut self, init: Option<Expr>, label: Option<PStr>) -> Result<StmtOp> {
        self.introduce();
        self.expect(b';')?;
        self.skip();
        let cond = if self.peek() == b';' { None } else { Some(scalar(self.full_expr()?)) };
        self.expect(b';')?;
        self.skip();
        let step = if self.peek() == b')' { None } else { Some(self.full_expr()?) };
        self.expect(b')')?;
        self.place_barewords(self.line());
        let body = self.block()?;
        self.check_last(&body);
        self.close_block();
        let cond = cond.map(|expr| Test { expr, negate: false });
        Ok(StmtOp::Loop(Box::new(Loop { label, init, cond, step, body, cont: None, post: false })))
    }

    // ---- declarations ----------------------------------------------------------------

    fn declaration_statement(&mut self, word: &[u8]) -> Result<Option<StmtOp>> {
        match word {
            b"sub" if is_word_start(self.next_char(self.pos + 3)) => {
                self.pos += 3;
                self.skip();
                let end = name_end(&self.src, self.pos, true);
                let name = normal_name(&self.src[self.pos..end]);
                self.pos = end;
                self.named_sub(&name)?;
            }
            // (these are subroutines also without the word "sub")
            b"AUTOLOAD" | b"DESTROY" if self.next_char(self.pos + word.len()) == b'{' => {
                self.pos += word.len();
                self.named_sub(word)?;
            }
            b"BEGIN" | b"UNITCHECK" | b"CHECK" | b"INIT" | b"END" if self.next_char(self.pos + word.len()) == b'{' => {
                self.pos += word.len();
                let words = self.barewords.len();
                let sub = self.sub_code(PStr::from(word))?;
                if !self.is_sub_right(words, word == b"BEGIN")? || !self.report_barewords(words) {
                    return Ok(Some(StmtOp::Nop));
                }
                match word {
                    b"END" => eval::add_end_block(sub),
                    // (these run after the script has been compiled, and before it starts)
                    b"CHECK" | b"INIT" => {
                        if !eval::add_start_block(sub, word == b"INIT") {
                            self.warning(format!("Too late to run {} block", String::from_utf8_lossy(word)));
                        }
                    }
                    b"UNITCHECK" => self.unit_checks.push(sub),
                    _ => drop(self.run_now(&sub)?),
                }
            }
            b"format" if self.is_format().is_some() => {
                if let Some((name, pos)) = self.is_format() {
                    self.format(&name, pos)?;
                }
            }
            b"package" => {
                self.pos += 7;
                self.skip();
                let end = name_end(&self.src, self.pos, true);
                if end == self.pos {
                    return Err(self.syntax_error());
                }
                let name = normal_name(&self.src[self.pos..end]).to_text().into_owned();
                self.pos = end;
                self.skip();
                if let Some(version) = self.module_version()? {
                    let glob = symtab::glob(format!("{name}::VERSION").as_bytes());
                    glob.set(version);
                    self.skip();
                }
                if self.peek() == b'{' {
                    let outer = std::mem::replace(&mut self.package, name.as_str().into());
                    let body = self.block()?;
                    self.package = outer;
                    return Ok(Some(StmtOp::Block(Box::new(Bare { label: None, body, cont: None }))));
                }
                self.end_of_statement()?;
                self.package = name.as_str().into();
            }
            b"use" | b"no" => {
                self.pos += word.len();
                return self.use_statement(word == b"no").map(Some);
            }
            b"format" if is_word_start(self.next_char(self.pos + 6)) => {
                return Err(self.fatal("format is not supported"));
            }
            _ => return Ok(None),
        }
        Ok(Some(StmtOp::Nop))
    }

    fn end_of_statement(&mut self) -> Result<()> {
        self.skip();
        match self.peek() {
            b';' => self.pos += 1,
            b'}' => {}
            _ if self.eof() => {}
            _ => return Err(self.syntax_error()),
        }
        Ok(())
    }

    /// `sub name { ... }`: the position is after the name.
    fn named_sub(&mut self, name: &[u8]) -> Result<()> {
        let g = symtab::glob(&self.qualify(name));
        let start = self.pos;
        // a declaration without code makes the prototype known
        let has_signature = self.features.has(Feature::Signatures);
        self.skip();
        let mut proto = if self.peek() == b'(' && !has_signature { Some(self.prototype_text()?) } else { None };
        let known = self.notes.len();
        let attributes = self.sub_attributes()?;
        self.notes.truncate(known);
        proto = attributes.proto.or(proto);
        self.skip();
        if self.peek() == b';' {
            self.pos += 1;
            if !self.has_errors() && g.own_code().is_none() && matches!(g.code(), CodeRef::Missing(_)) {
                g.set_code(Some(CodeRef::Perl(PerlSub::forward(&g.name, proto))));
            }
            return Ok(());
        }
        // (messages have the line where the block starts)
        let line = self.line();
        self.pos = start;
        let is_defined = g.is_sub_defined();
        let old = g.code();
        let words = self.barewords.len();
        let code = self.sub_code(g.name.clone())?;
        if !self.is_sub_right(words, name == b"BEGIN")? {
            return Ok(());
        }
        if name == b"END" || name == b"BEGIN" {
            // (these are blocks also after the word "sub")
            g.set_code(None);
            if !self.report_barewords(words) {
                return Ok(());
            }
            if name == b"END" {
                eval::add_end_block(code);
            } else {
                self.run_now(&code)?;
            }
            return Ok(());
        }
        let sub = CodeRef::Perl(code);
        let change = Redefinition::new(&old, &sub, &g.name, &String::from_utf8_lossy(name));
        // (a declaration without a prototype isn't compared)
        if let Some(text) = change.mismatch.filter(|_| is_defined || old.prototype().is_some()) {
            self.warning(text);
        }
        if is_defined {
            let text = format!("{} at {} line {line}.\n", change.redefined, self.file);
            let kind = if change.is_other_constant { text.as_bytes() } else { b" redefined" };
            self.note_if(self.warnings.fixed_for_text(kind), text);
        }
        g.set_code(Some(sub));
        self.report_barewords(words);
        Ok(())
    }

    /// May a subroutine be used that has just been read? It is ignored if there are errors, and Perl gives up if it is a
    /// `BEGIN` block. `words` is the number of words without a meaning before it.
    fn is_sub_right(&mut self, words: usize, is_begin: bool) -> Result<bool> {
        if !self.has_errors() {
            return Ok(true);
        }
        self.barewords.truncate(words);
        if is_begin {
            let msg = "BEGIN not safe after errors--compilation aborted";
            return Err(super::ParseError::last(format!("{msg} at {} line {}.\n", self.file, self.line())));
        }
        Ok(false)
    }

    /// `($$;$)`
    fn prototype_text(&mut self) -> Result<PStr> {
        self.expect(b'(')?;
        let Some(n) = self.rest().iter().position(|&c| c == b')') else {
            return Err(self.fatal("Prototype not terminated"));
        };
        let text: Vec<u8> = self.rest()[..n].iter().copied().filter(|&c| !is_space(c)).collect();
        self.pos += n + 1;
        Ok(text.into())
    }

    /// `sub { ... }`: the position is after `sub`.
    pub(super) fn anonymous_sub(&mut self) -> Result<Expr> {
        self.skip();
        let has_signature = self.features.has(Feature::Signatures);
        let proto = if self.peek() == b'(' && !has_signature { Some(self.prototype_text()?) } else { None };
        self.sub_body(proto)
    }

    /// The block of an anonymous subroutine.
    pub(super) fn sub_body(&mut self, proto: Option<PStr>) -> Result<Expr> {
        let attributes = self.sub_attributes()?;
        let words = self.barewords.len();
        let mut body = self.signature_and_block("__ANON__".into(), attributes.proto.or(proto))?;
        if self.is_sub_right(words, false)? {
            self.report_barewords(words);
        }
        body.lvalue = attributes.lvalue;
        let e = Expr::AnonSub(Rc::new(body));
        if !attributes.others.is_empty() {
            self.check_attributes("CODE", &Sv::Undef, attributes.others)?;
        }
        Ok(e)
    }

    /// The parameters of a subroutine, if they are allowed here, and its block.
    fn signature_and_block(&mut self, name: PStr, proto: Option<PStr>) -> Result<Body> {
        self.units.push(Unit { blocks: vec![0], ..Unit::default() });
        self.skip();
        let line = self.here();
        let signature = if self.peek() == b'(' { Some(self.signature()?) } else { None };
        let mut block = self.block()?;
        if let Some(s) = signature {
            block.stmts.insert(0, Stmt { line, op: StmtOp::Signature(Box::new(s)) });
            for (_, i) in block.labels.iter_mut().flat_map(|l| Rc::make_mut(l).iter_mut()) {
                *i += 1;
            }
        }
        Ok(self.finish_unit(block, name, proto))
    }

    /// A subroutine that exists while the code around it is being parsed. The position is
    /// before its prototype or block.
    fn sub_code(&mut self, name: PStr) -> Result<Rc<PerlSub>> {
        self.skip();
        let has_signature = self.features.has(Feature::Signatures);
        let proto = if self.peek() == b'(' && !has_signature { Some(self.prototype_text()?) } else { None };
        let attributes = self.sub_attributes()?;
        let short = name.windows(2).rposition(|w| w == b"::").map_or(name.clone(), |i| name.slice(i + 2..));
        let mut body = self.signature_and_block(short, attributes.proto.or(proto))?;
        body.lvalue = attributes.lvalue;
        let unit = self.units.len() - 1;
        let captured = body.captures.iter().map(|(outer, _)| self.early_variable(unit, *outer, None)).collect();
        let sub = PerlSub::new(name, Rc::new(body), captured);
        self.check_attributes("CODE", &Sv::Code(CodeRef::Perl(sub.clone())), attributes.others)?;
        Ok(sub)
    }

    /// Run code while parsing. It can change the pragmas of the code that follows.
    pub(super) fn run_now(&mut self, sub: &Rc<PerlSub>) -> Result<Vec<Sv>> {
        let line = self.line();
        let Some(run) = &mut self.run_early else {
            return Err(self.fatal("BEGIN is not supported here"));
        };
        let outer = Pragmas::current();
        self.warnings.pragmas().publish();
        let result = run(sub, line);
        self.warnings = Warnings::new(Pragmas::current());
        self.strict = Strict::from_hints(self.warnings.pragmas().hints);
        outer.publish();
        match result {
            Ok(v) => Ok(v),
            Err(e) => {
                let mut text = e.to_vec();
                text.extend_from_slice(
                    format!("BEGIN failed--compilation aborted at {} line {}.\n", self.file, self.line()).as_bytes(),
                );
                Err(super::ParseError::fatal(text))
            }
        }
    }

    /// Call a subroutine with some values while parsing.
    pub(super) fn run_with(&mut self, code: &CodeRef, args: Vec<Sv>) -> Result<Vec<Sv>> {
        let args = args.into_iter().map(Expr::Const).collect();
        let call = Call { code: Callee::Expr(Expr::Const(Sv::Code(code.clone())), false), args, same_args: false };
        let block = Block::new(self.here(), StmtOp::Expr(Expr::Call(Box::new(call))));
        let body = Body { block, ..Body::empty(self.file.clone(), self.package.clone()) };
        self.run_now(&PerlSub::new("BEGIN".into(), Rc::new(body), Vec::new()))
    }

    /// The value of an expression that is needed while parsing.
    fn early_list(&mut self) -> Result<Vec<Sv>> {
        let line = self.here();
        self.units.push(Unit { blocks: vec![0], ..Unit::default() });
        let e = self.full_expr()?;
        let mut values = Vec::new();
        if constant(&e, &mut values) {
            self.units.pop();
            return Ok(values);
        }
        let block = Block::new(line, StmtOp::Expr(e));
        let body = self.finish_unit(block, "BEGIN".into(), None);
        let unit = self.units.len() - 1;
        let captured = body.captures.iter().map(|(outer, _)| self.early_variable(unit, *outer, None)).collect();
        self.run_now(&PerlSub::new("BEGIN".into(), Rc::new(body), captured))
    }

    /// `use` and `no`: the position is after the word.
    fn use_statement(&mut self, no: bool) -> Result<StmtOp> {
        self.skip();
        let words = self.barewords.len();
        // a version of Perl
        if self.peek().is_ascii_digit() || self.peek() == b'v' && self.peek_at(1).is_ascii_digit() {
            let required = self.module_version()?.unwrap_or_default();
            self.end_of_statement()?;
            self.is_sub_right(words, true)?;
            let strict = check_perl(&required, no).map_err(|msg| {
                self.failed_import(format!("{msg} at {} line {}.\n", self.file, self.line()).as_bytes())
            })?;
            if !no {
                self.strict.set_default(strict);
                self.features = Features::of_version(minor_version(&required));
                self.set_strict_hints();
            }
            return Ok(StmtOp::Nop);
        }
        let end = name_end(&self.src, self.pos, true);
        if end == self.pos {
            return Err(self.syntax_error());
        }
        let module = normal_name(&self.src[self.pos..end]).to_text().into_owned();
        self.pos = end;
        self.skip();
        let required = self.module_version()?;
        if let Some(name) = modules::pragma(&module) {
            modules::load(name);
            let list = if self.at_term() { Some(self.early_list()?) } else { None };
            self.end_of_statement()?;
            self.is_sub_right(words, true)?;
            self.place_barewords(self.line());
            if !self.report_barewords(words) {
                return Ok(StmtOp::Nop);
            }
            if list.as_ref().is_some_and(Vec::is_empty) {
                // (`use bytes ()` loads only the module)
                return Ok(StmtOp::Nop);
            }
            self.pragma(&module, no, list.as_deref()).map_err(|msg| {
                self.failed_import(format!("{msg} at {} line {}.\n", self.file, self.line()).as_bytes())
            })?;
            return Ok(StmtOp::Nop);
        }
        self.import(module, required, no)?;
        Ok(StmtOp::Nop)
    }

    /// Keep the bits of `$^H` the same as `self.strict`.
    fn set_strict_hints(&mut self) {
        let hints = self.strict.change_hints(self.warnings.pragmas().hints);
        self.warnings.set_hints(hints);
    }

    /// The rest of `use Module VERSION LIST`, which is the same as
    /// `BEGIN { require Module; Module->VERSION(VERSION); Module->import(LIST) }`.
    fn import(&mut self, module: String, required: Option<Sv>, no: bool) -> Result<()> {
        self.units.push(Unit { blocks: vec![0], ..Unit::default() });
        let words = self.barewords.len();
        let list = if self.at_term() { Some(self.full_expr()?) } else { None };
        self.end_of_statement()?;
        self.is_sub_right(words, true)?;
        self.place_barewords(self.line());
        if !self.report_barewords(words) {
            self.units.pop();
            return Ok(());
        }
        let file = module.replace("::", "/") + ".pm";
        let call = |name: &str, args: Vec<Expr>| {
            let (object, name) = (Expr::Const(Sv::str(&module)), MethodName::Named(name.into()));
            Expr::Method(Box::new(Method { object, name, args, package: self.package.clone() }))
        };
        let mut steps = vec![Expr::Func(Func::Require, vec![Expr::Const(Sv::str(&file))])];
        steps.extend(required.map(|v| call("VERSION", vec![Expr::Const(v)])));
        // (nothing is imported if the list is "()")
        if !matches!(&list, Some(Expr::List(l)) if l.is_empty()) {
            steps.push(call(if no { "unimport" } else { "import" }, list.into_iter().collect()));
        }
        let line = self.here();
        let mut block = Block::new(line, StmtOp::Nop);
        block.stmts = steps.into_iter().map(|e| Stmt { line, op: StmtOp::Expr(e) }).collect();
        let body = self.finish_unit(block, "BEGIN".into(), None);
        let unit = self.units.len() - 1;
        let captured = body.captures.iter().map(|(outer, _)| self.early_variable(unit, *outer, None)).collect();
        let name = PStr::from([self.package.as_bytes(), b"::BEGIN"].concat());
        self.run_now(&PerlSub::new(name, Rc::new(body), captured)).map(|_| ())
    }

    /// The minimum version in `use Module 1.5 qw(list)`.
    fn module_version(&mut self) -> Result<Option<Sv>> {
        let start = self.pos;
        if self.peek().is_ascii_digit() {
            self.number()?;
            if self.next_char(self.pos) == b',' {
                self.pos = start; // (it is a part of the list)
                return Ok(None);
            }
        } else if self.peek() == b'v' && self.peek_at(1).is_ascii_digit() {
            while self.peek().is_ascii_alphanumeric() || matches!(self.peek(), b'.' | b'_') {
                self.pos += 1;
            }
        }
        Ok(Some(PStr::from(&self.src[start..self.pos])).filter(|v| !v.is_empty()).map(Sv::Str))
    }

    /// The error if a module can't be used.
    pub(super) fn failed_import(&self, msg: &[u8]) -> Box<super::ParseError> {
        let end = format!("BEGIN failed--compilation aborted at {} line {}.\n", self.file, self.line());
        super::ParseError::fatal([msg, end.as_bytes()].concat())
    }

    /// `use constant NAME => ...` and `use constant { ... }`
    fn constants(&mut self, mut values: Vec<Sv>) {
        let define = |p: &mut Self, name: &[u8], values: Vec<Sv>| {
            let g = symtab::glob(&p.qualify(name));
            let values_len = values.len();
            let new = CodeRef::Perl(PerlSub::constant(g.name.clone(), values));
            // (the function for a list isn't compared)
            if values_len == 1 && g.is_sub_defined() {
                let change = Redefinition::new(&g.code(), &new, &g.name, &g.name.to_text());
                // (this doesn't depend on the warnings of the code that uses the module)
                let text = format!("{} at constant.pm line 171.\n", change.redefined);
                p.notes.push(Note::Warning { text: text.into(), global: !change.is_other_constant });
            }
            g.set_code(Some(new));
        };
        if let Some(h) = values.first().and_then(Sv::as_hash) {
            for (name, v) in h.iter() {
                define(self, name, vec![v.clone()]);
            }
        } else if !values.is_empty() {
            let name = values.remove(0).to_pstr();
            define(self, &name, values);
        }
    }

    /// Modules that change how code is parsed.
    fn pragma(&mut self, module: &str, no: bool, list: Option<&[Sv]>) -> std::result::Result<(), PStr> {
        let all = list.is_none();
        let list = list.unwrap_or(&[]);
        match module {
            "constant" => self.constants(list.to_vec()),
            "strict" => {
                let has = |k: &str| all || list.iter().any(|v| v.str_eq(k));
                let wrong: Vec<&Sv> = list.iter().filter(|v| !["refs", "subs", "vars"].iter().any(|k| v.str_eq(k))).collect();
                if !wrong.is_empty() {
                    return Err(format!("Unknown 'strict' tag(s) '{}'", Sv::join(" ", wrong)).into());
                }
                let strict = &mut self.strict;
                if has("refs") {
                    (strict.refs, strict.is_set.0) = (!no, true);
                }
                if has("vars") {
                    (strict.vars, strict.is_set.1) = (!no, true);
                }
                if has("subs") {
                    (strict.subs, strict.is_set.2) = (!no, true);
                }
                self.set_strict_hints();
            }
            "warnings" => {
                let result = self.warnings.change(!no, list);
                result.map_err(|name| PStr::from(format!("Unknown warnings category '{name}'")))?;
            }
            "vars" => {
                for v in list {
                    let v = v.to_pstr();
                    if let (Some(sigil), Some(name)) = (Sigil::of(v.first().copied()), v.get(1..)) {
                        symtab::glob(&self.qualify(name)).declare(sigil);
                    }
                }
            }
            "feature" => self.features.change(!no, list)?,
            "experimental" => {
                for name in list {
                    // (the feature is enabled, and there is no warning about it)
                    let mut features = self.features;
                    if features.change(!no, std::slice::from_ref(name)).is_ok() {
                        self.features = features;
                    }
                    let warning = Sv::Str(pcat!["experimental::", name.to_pstr()]);
                    drop(self.warnings.change(no, &[warning]));
                }
            }
            "integer" | "locale" | "bytes" | "utf8" => {
                let bit = match module {
                    "integer" => 0x1,
                    "locale" => HINT_LOCALE,
                    "bytes" => HINT_BYTES,
                    _ => HINT_UTF8,
                };
                let hints = self.warnings.pragmas().hints;
                self.warnings.set_hints(if no { hints & !bit } else { hints | bit });
            }
            _ => {}
        }
        Ok(())
    }
}

/// The second part of a version of Perl, such as "v5.10.1" or "5.010".
fn minor_version(v: &Sv) -> u64 {
    let text = v.to_text();
    let mut parts = text.trim_start_matches('v').splitn(3, '.');
    let (major, minor) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let is_decimal = parts.next().is_none() && !text.starts_with('v');
    // (5.01 is v5.10, and 5.010001 is v5.10.1)
    let minor: String = if is_decimal { format!("{minor:0<3}").chars().take(3).collect() } else { minor.into() };
    match (major.parse::<u64>(), minor.parse()) {
        (Ok(5), Ok(minor)) => minor,
        (Ok(6..), _) => 35,
        _ => 0,
    }
}

/// The value of an expression that doesn't have to be evaluated.
fn constant(e: &Expr, out: &mut Vec<Sv>) -> bool {
    match e {
        Expr::Const(v) => out.push(v.clone()),
        Expr::List(l) => return l.iter().all(|x| constant(x, out)),
        Expr::AnonHash(l) => {
            let mut items = Vec::new();
            if !l.iter().all(|x| constant(x, &mut items)) {
                return false;
            }
            let pairs = items.chunks(2).map(|p| (p[0].to_pstr(), p.get(1).cloned().unwrap_or_default()));
            out.push(Sv::hash(pairs.collect()));
        }
        _ => return false,
    }
    true
}

/// `while (...)`: reading a line or a directory entry is true as long as there is one.
fn loop_condition(e: Expr, until: bool) -> Test {
    let expr = match scalar(e) {
        e @ (Expr::ReadLine(_) | Expr::Func(Func::Readdir | Func::Each | Func::Shift | Func::Glob, _))
            if !matches!(e, Expr::Func(Func::Shift | Func::Each, _)) =>
        {
            defined(Expr::Assign(Box::new((Expr::Topic, e))))
        }
        Expr::Assign(b) if matches!(b.1, Expr::ReadLine(_) | Expr::Func(Func::Readdir | Func::Glob, _)) => {
            defined(Expr::Assign(b))
        }
        e => e,
    };
    Test { expr, negate: until }
}

fn defined(e: Expr) -> Expr {
    Expr::Func(Func::Defined, vec![e])
}
