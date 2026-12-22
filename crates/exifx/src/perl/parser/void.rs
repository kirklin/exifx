// SPDX-License-Identifier: GPL-3.0-or-later
//! Warnings about expressions whose value isn't used, although they have no other effect.

use super::expr::scalar;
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
                for (_, test, b) in &i.arms {
                    // (Perl leaves out the blocks that a constant excludes)
                    let is_used = known_value(&test.expr).map(|v| v.truthy() != test.negate);
                    if is_used != Some(false) {
                        self.check_last(b);
                    }
                    if is_used == Some(true) {
                        return;
                    }
                }
                if let Some(b) = &i.other {
                    self.check_last(b);
                }
            }
            StmtOp::Block(b) => self.check_last(&b.body),
            // (this has been done when the loop was complete)
            StmtOp::Given(b) => self.check_last(&b.1),
            StmtOp::When(w) => self.check_last(&w.body),
            StmtOp::Loop(_) | StmtOp::Foreach(_) | StmtOp::Signature(_) | StmtOp::Nop => {}
        }
    }

    /// Check the last statement of a block whose value isn't used.
    pub(super) fn check_last(&mut self, b: &Block) {
        if let Some(s) = b.stmts.last() {
            self.check_unused(s);
        }
    }

    /// The value of an expression for a scalar context. Only the last item of a list is used.
    pub(super) fn in_scalar(&mut self, e: Expr) -> Expr {
        self.check_scalar(&e, self.line());
        scalar(e)
    }

    /// Check an expression that is evaluated in scalar context.
    fn check_scalar(&mut self, e: &Expr, line: u32) {
        match e {
            Expr::KeyPairs(_) | Expr::IndexPairs(_) => self.check_pairs(e, line),
            Expr::List(l) => {
                if let Some((last, others)) = l.split_last() {
                    others.iter().for_each(|x| self.unused(x, line));
                    self.check_scalar(last, line);
                }
            }
            // (the first operand has been checked)
            Expr::Logic(_, l) => l.iter().skip(1).for_each(|x| self.check_scalar(x, line)),
            Expr::Cond(b) => {
                self.check_scalar(&b.1, line);
                self.check_scalar(&b.2, line);
            }
            Expr::Do(b) | Expr::Eval(b) => self.check_scalar_block(b),
            _ => {}
        }
    }

    /// Check the last statement of a block that is evaluated in scalar context.
    pub(super) fn check_scalar_block(&mut self, b: &Block) {
        let Some(s) = b.stmts.last() else { return };
        match &s.op {
            StmtOp::Expr(e) => self.check_scalar(e, s.line.number),
            StmtOp::If(i) => {
                for (_, _, b) in &i.arms {
                    self.check_scalar_block(b);
                }
                if let Some(b) = &i.other {
                    self.check_scalar_block(b);
                }
            }
            StmtOp::Block(b) => self.check_scalar_block(&b.body),
            StmtOp::Given(b) => self.check_scalar_block(&b.1),
            StmtOp::When(w) => self.check_scalar_block(&w.body),
            StmtOp::Loop(_) | StmtOp::Foreach(_) | StmtOp::Signature(_) | StmtOp::Nop => {}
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
            Expr::Logic(op, l) => {
                let mut l = &l[..];
                while let [first, others @ ..] = l
                    && !others.is_empty()
                    && let Some(v) = known_value(first)
                {
                    // (Perl leaves out the operator, and accepts that the rest is a constant)
                    let is_constant = matches!(others, [e] if known_value(e).is_some());
                    if is_decided(*op, &v) || is_constant {
                        return;
                    }
                    l = others;
                }
                if let Some(x) = l.last() {
                    self.unused(x, line);
                }
                return;
            }
            Expr::Cond(b) => match known_value(&b.0).map(|v| v.truthy()) {
                Some(true) => return self.unused(&b.1, line),
                Some(false) => return self.unused(&b.2, line),
                None => {
                    self.unused(&b.1, line);
                    return self.unused(&b.2, line);
                }
            },
            Expr::Do(b) | Expr::Eval(b) => return self.check_last(b),
            Expr::Call(c) => match c.constant() {
                Some(v) => return self.unused(&Expr::Const(v), line),
                None => return,
            },
            e => match without_effect(e) {
                Some(what) => what.to_string(),
                None => return,
            },
        };
        self.note_warning(format!("Useless use of {what} in void context at {} line {line}.\n", self.file));
    }
}

/// The value of an expression that Perl replaces by a constant.
fn known_value(e: &Expr) -> Option<Sv> {
    match e {
        Expr::Const(v) => Some(v.clone()),
        Expr::Call(c) => c.constant(),
        Expr::Unary(UnOp::Not, e) => Some(Sv::bool(!known_value(e)?.truthy())),
        Expr::Logic(op, l) => {
            let mut last = None;
            for e in l {
                let v = known_value(e)?;
                if is_decided(*op, &v) {
                    return Some(v);
                }
                last = Some(v);
            }
            last
        }
        _ => None,
    }
}

/// Is this the result of an operator, without looking at the other operand?
fn is_decided(op: Logic, v: &Sv) -> bool {
    match op {
        Logic::And => !v.truthy(),
        Logic::Or => v.truthy(),
        Logic::Defined => v.is_defined(),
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
        Expr::Local(e) if matches!(**e, Expr::LastIndex(_)) => "array length",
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
        Expr::Unary(UnOp::Not, x) if matches!(**x, Expr::Match(_) | Expr::Subst(_) | Expr::Trans(_)) => return None,
        Expr::Unary(op, _) => op.desc(),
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
            | Func::Reverse | Func::Split | Func::Telldir),
            _,
        ) => f.desc(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::engine::ExifTool;
    use crate::perl::collect_warnings;
    use crate::perl::eval::{compile_cached, compile_scalar, run, Vars};

    #[test]
    fn unused_values() {
        // code, and the values that aren't used according to Perl if the result is used in scalar and list context
        let cases: &[(&str, &[&str], &[&str])] = &[
            ("our $x; $x, 5", &["a variable"], &[]),
            ("our $x; $x => 5", &["a variable"], &[]),
            ("our $x; $x; 5", &["a variable"], &["a variable"]),
            ("0, 1, 5", &[], &[]),
            ("(4, 5)", &["a constant (4)"], &[]),
            ("not (4, 5)", &["a constant (4)"], &["a constant (4)"]),
            ("our %x; $x{a} && ($x{b}, 5)", &["hash element"], &[]),
            ("our %x; ($x{a}, 4) && 5", &["hash element"], &["hash element"]),
            ("our @x; $x[0] ? ($x[1], 5) : (length($x[2]), 6)", &["array element", "length"], &[]),
            ("our $x; if ($x) { 1 } else { $x, 5 }", &["a variable"], &[]),
            ("our $x; do { $x, 5 }", &["a variable"], &[]),
            ("our $x; eval { $x, 5 }", &["a variable"], &[]),
            ("return (4, 5)", &[], &[]),
        ];
        for (code, scalar, list) in cases {
            for (compile, names) in [(compile_scalar as fn(&_) -> _, scalar), (compile_cached, list)] {
                let (_, warnings) = collect_warnings(|| {
                    let prog = compile(&format!("no warnings 'uninitialized'; {code}").as_str().into()).unwrap();
                    run(&mut ExifTool::new(), &prog, &mut Vars::new()).unwrap()
                });
                let warnings: Vec<String> = warnings.iter().map(|w| w.to_text().into_owned()).collect();
                let found: Vec<&str> = warnings
                    .iter()
                    .map(|w| {
                        let rest = w.strip_prefix("Useless use of ").unwrap_or_else(|| panic!("{code}: {w}"));
                        rest.split_once(" in void context at (eval ").unwrap_or_else(|| panic!("{code}: {w}")).0
                    })
                    .collect();
                assert_eq!(found, *names, "{code}");
            }
        }
    }
}
