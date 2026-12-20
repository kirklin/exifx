// SPDX-License-Identifier: GPL-3.0-or-later
//! Warnings about expressions whose value isn't used, although they have no other effect.

use super::Parser;
use crate::perl::ast::*;
use crate::perl::interp::shown_text;
use crate::perl::Sv;

impl Parser<'_> {
    /// Check a statement that isn't the last one of its block.
    pub(super) fn check_unused(&mut self, s: &Stmt) {
        match &s.op {
            StmtOp::Expr(e) => self.unused(e, s.line.number),
            StmtOp::If(i) => {
                for (_, _, b) in &i.arms {
                    self.check_last(b);
                }
                if let Some(b) = &i.other {
                    self.check_last(b);
                }
            }
            StmtOp::Block(b) => self.check_last(&b.body),
            // (this has been done when the loop was complete)
            StmtOp::Loop(_) | StmtOp::Foreach(_) | StmtOp::Nop => {}
        }
    }

    /// Check the last statement of a block whose value isn't used.
    pub(super) fn check_last(&mut self, b: &Block) {
        if let Some(s) = b.stmts.last() {
            self.check_unused(s);
        }
    }

    /// Only the last item of a list is used in scalar context.
    pub(super) fn check_list(&mut self, e: &Expr) {
        if let Expr::List(l) = e {
            let line = self.line();
            for x in l.split_last().map_or(&[][..], |(_, others)| others) {
                self.unused(x, line);
            }
        }
    }

    /// The value of an expression isn't used.
    fn unused(&mut self, e: &Expr, line: u32) {
        let what = match e {
            Expr::Const(Sv::Undef) => return,
            Expr::Const(Sv::Str(s)) => format!("a constant ({})", String::from_utf8_lossy(&shown_text(s))),
            // (0 and 1 are often used where something is needed)
            Expr::Const(Sv::Int(0 | 1)) => return,
            Expr::Const(v) => format!("a constant ({})", v.to_text()),
            Expr::List(l) => return l.iter().for_each(|x| self.unused(x, line)),
            Expr::Logic(_, l) => {
                if let Some(x) = l.last() {
                    self.unused(x, line);
                }
                return;
            }
            Expr::Cond(b) => {
                self.unused(&b.1, line);
                return self.unused(&b.2, line);
            }
            Expr::Do(b) | Expr::Eval(b) => return self.check_last(b),
            e => match without_effect(e) {
                Some(what) => what.to_string(),
                None => return,
            },
        };
        self.note_warning(format!("Useless use of {what} in void context at {} line {line}.\n", self.file));
    }
}

/// Description of an expression that doesn't change anything.
fn without_effect(e: &Expr) -> Option<&'static str> {
    Some(match e {
        Expr::Lex(_) => "private variable",
        Expr::Pkg(_) | Expr::Topic | Expr::Group(_) | Expr::Special(_) | Expr::Deref(..) => "a variable",
        Expr::Array(Array::Lex(_)) => "private array",
        Expr::Hash(Hash::Lex(_)) => "private hash",
        Expr::Array(Array::My(_)) | Expr::Hash(Hash::My(_)) => return None,
        Expr::Array(_) | Expr::Hash(_) => "a variable",
        Expr::Index(_) => "array element",
        Expr::Key(_) => "hash element",
        Expr::Slice(_) => "array slice",
        Expr::KeySlice(_) => "hash slice",
        Expr::IndexPairs(_) => "index/value array slice",
        Expr::KeyPairs(_) => "key/value hash slice",
        Expr::ListSlice(_) => "list slice",
        Expr::LastIndex(_) => "array length",
        // (Perl leaves out the conversion if a function returns the string)
        Expr::Interp(l) => match &l[..] {
            [e @ (Expr::Join(_) | Expr::Func(Func::Uc | Func::Lc | Func::Ucfirst | Func::Lcfirst, _))] => {
                return without_effect(e);
            }
            [Expr::Func(Func::Quotemeta, _)] => "quotemeta",
            _ => "string",
        },
        Expr::Join(_) => "join or string",
        Expr::Concat(_) => BinOp::Concat.desc(),
        Expr::Binary(op, _) => op.desc(),
        Expr::Unary(UnOp::Neg, _) => "negation (-)",
        Expr::Unary(UnOp::BitNot, _) => "1's complement (~)",
        Expr::Unary(UnOp::Not, x) if matches!(**x, Expr::Match(_) | Expr::Subst(_) | Expr::Trans(_)) => return None,
        Expr::Unary(UnOp::Not, _) => "not",
        Expr::Range(..) => "range (or flop)",
        Expr::RepeatList(_) => "repeat (x)",
        Expr::AnonArray(_) => "anonymous array ([])",
        Expr::AnonHash(_) => "anonymous hash ({})",
        Expr::Ref(_) | Expr::AnonSub(_) | Expr::CodeRef(_) => "single ref constructor",
        Expr::Subst(s) if s.copy => "non-destructive substitution (s///r)",
        Expr::Trans(t) if t.copy => "non-destructive transliteration (tr///r)",
        Expr::Sort(_) => "sort",
        Expr::WantArray => "wantarray",
        // (the result of a function of constants is a constant)
        Expr::Func(_, l) if !l.is_empty() && l.iter().all(|e| matches!(e, Expr::Const(_))) => return None,
        Expr::Func(Func::Substr, l) if l.len() > 3 => return None,
        Expr::Func(
            f @ (Func::Ref | Func::Defined | Func::Hex | Func::Oct | Func::Length | Func::Vec | Func::Index
            | Func::Rindex | Func::Sprintf | Func::Unpack | Func::Pack | Func::Join | Func::Caller | Func::Fileno
            | Func::Eof | Func::Tell | Func::Readlink | Func::Time | Func::Localtime | Func::Gmtime | Func::Ord
            | Func::Chr | Func::Ucfirst | Func::Lcfirst | Func::Uc | Func::Lc | Func::Quotemeta | Func::Int
            | Func::Abs | Func::Sin | Func::Cos | Func::Exp | Func::Log | Func::Sqrt | Func::Atan2 | Func::Substr
            | Func::Reverse | Func::Split),
            _,
        ) => f.desc(),
        _ => return None,
    })
}
