// SPDX-License-Identifier: GPL-3.0-or-later
//! `format NAME =`: pictures of lines, each of which may be followed by a line with the values for its fields.

use super::expr::block_expr;
use super::lex::{is_space, is_word_start, name_end, normal_name};
use super::{ParseError, Parser, Result, Unit};
use crate::perl::ast::*;
use crate::perl::eval::PerlSub;
use crate::perl::symtab;
use crate::perl::{PStr, Sv};
use std::rc::Rc;

impl Parser<'_> {
    /// Is this a format, and not the word "format" with another meaning? Returns its name and the position after `=`.
    pub(super) fn is_format(&self) -> Option<(PStr, usize)> {
        let mut pos = self.after_space(self.pos + b"format".len());
        let mut name = PStr::from("STDOUT");
        if self.src.get(pos).is_some_and(|c| is_word_start(*c)) {
            let end = name_end(&self.src, pos, true);
            name = normal_name(&self.src[pos..end]);
            pos = self.after_space(end);
        }
        if self.src.get(pos) != Some(&b'=') {
            return None;
        }
        // (only a comment may follow in this line)
        let rest = &self.src[pos + 1..];
        let line = rest.split(|c| *c == b'\n').next().unwrap_or_default();
        let is_empty = line.trim_ascii().is_empty() || line.trim_ascii_start().starts_with(b"#");
        is_empty.then_some((name, pos + 1))
    }

    /// The pictures of a format, up to a line with nothing but a point.
    pub(super) fn format(&mut self, name: &[u8], start: usize) -> Result<()> {
        let first = self.line();
        self.pos = start;
        self.units.push(Unit { blocks: vec![0], ..Unit::default() });
        let mut stmts = Vec::new();
        let mut picture = Vec::new();
        self.next_line();
        loop {
            if self.eof() {
                self.units.pop();
                // (Perl notices this after the end, and adds a line to a string that is evaluated)
                let line = self.line() + if self.file.starts_with("(eval ") { 2 } else { 1 };
                let place = format!("at {} line {line}, at", self.file);
                let msg = format!("Format not terminated {place} end of line\nsyntax error {place} EOF\n");
                return Err(ParseError::fatal(msg.into_bytes()));
            }
            let line = self.whole_line();
            let is_end = line.strip_prefix(b".").is_some_and(|r| r.trim_ascii_end().is_empty());
            let here = self.here();
            self.pos += line.len();
            let has_fields = !line.starts_with(b"#") && line.iter().any(|c| matches!(c, b'@' | b'^'));
            if !is_end && !line.starts_with(b"#") {
                picture.extend_from_slice(&line);
            }
            if is_end || has_fields {
                let mut args = vec![Expr::Const(Sv::Str(std::mem::take(&mut picture).into()))];
                if has_fields {
                    self.format_values(&mut args)?;
                }
                if !matches!(&args[0], Expr::Const(Sv::Str(s)) if s.is_empty()) {
                    stmts.push(Stmt { line: here, op: StmtOp::Expr(Expr::Func(Func::Formline, args)) });
                }
            }
            if is_end {
                break;
            }
        }
        if self.has_errors() {
            self.units.pop();
            return Ok(());
        }
        let slots = 0..self.unit().slots;
        let g = symtab::glob(&self.qualify(name));
        let body = self.finish_unit(Block { stmts, labels: None, slots }, g.name.clone(), None);
        let unit = self.units.len() - 1;
        let captured = body.captures.iter().map(|(outer, _)| self.early_variable(unit, *outer, None)).collect();
        let sub = PerlSub::new(g.name.clone(), Rc::new(body), captured);
        if g.set_format(sub).is_some() {
            let text = format!("Format {} redefined at {} line {first}.\n", String::from_utf8_lossy(name), self.file);
            self.note_if(self.warnings.fixed_for_text(b" redefined"), text);
        }
        Ok(())
    }

    /// The line at the current position with its end.
    fn whole_line(&self) -> PStr {
        let end = self.rest().iter().position(|c| *c == b'\n').map_or(self.src.len(), |i| self.pos + i + 1);
        self.src.slice(self.pos..end)
    }

    fn next_line(&mut self) {
        self.pos += self.whole_line().len();
    }

    /// The values for the fields of a picture: the next line, or everything between braces.
    fn format_values(&mut self, args: &mut Vec<Expr>) -> Result<()> {
        let line = self.whole_line();
        let blanks = line.iter().take_while(|c| is_space(**c) && **c != b'\n').count();
        let list = if line.get(blanks) == Some(&b'{') {
            self.pos += blanks;
            let block = self.block()?;
            self.next_line();
            block_expr(block)
        } else {
            let number = self.line();
            self.pos += line.len();
            if line.trim_ascii().is_empty() {
                return Ok(());
            }
            let outer = self.enter(line, number);
            let list = self.full_expr();
            let is_whole = { self.skip(); self.eof() || self.peek() == b';' };
            let list = if is_whole { list } else { list.and_then(|_| Err(self.syntax_error())) };
            self.leave(outer);
            list?
        };
        match list {
            Expr::List(l) => args.extend(l),
            e => args.push(e),
        }
        Ok(())
    }
}
