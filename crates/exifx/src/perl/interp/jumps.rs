// SPDX-License-Identifier: GPL-3.0-or-later
//! `next`, `last`, `redo` and `goto`: what they jump to is looked for in all code that is being run, also in
//! the code that has called the current subroutine.

use super::{Ctl, Interp, Out, R};
use crate::perl::ast::{Block, Callee, Expr, Jump, Labels};
use crate::perl::{CodeRef, PStr, Sv};

/// Code that is being run.
pub(in crate::perl) enum Active {
    /// A loop, or a block that isn't part of another statement, with its label.
    Loop(Option<PStr>),
    /// Statements that have labels.
    Statements(Labels),
    Sub,
    Eval,
    /// The code that compares the items for `sort`.
    Sort,
    /// `given` if true, otherwise a loop that sets `$_`
    Topic(bool),
    When,
}

impl Active {
    /// The name of what is left, for warnings.
    fn exited(&self) -> Option<&'static str> {
        match self {
            Active::Loop(_) | Active::Statements(_) | Active::Topic(_) | Active::When => None,
            Active::Sub => Some("subroutine"),
            Active::Eval => Some("eval"),
            Active::Sort => Some("pseudo-block"),
        }
    }

    fn is_target(&self, jump: Jump, label: Option<&PStr>) -> bool {
        match self {
            Active::Loop(own) => jump != Jump::Goto && (label.is_none() || own.as_ref() == label),
            Active::Statements(l) => jump == Jump::Goto && l.iter().any(|(own, _)| Some(own) == label),
            _ => false,
        }
    }
}

impl Interp<'_> {
    /// Is an `eval` being executed?
    pub(super) fn is_in_eval(&self) -> bool {
        self.active.iter().any(|a| matches!(a, Active::Eval))
    }

    /// Run something from which code can jump to somewhere else.
    pub(super) fn within<T>(&mut self, what: Active, run: impl FnOnce(&mut Self) -> T) -> T {
        self.active.push(what);
        let r = run(self);
        self.active.pop();
        r
    }

    /// Run the statements of a block that has labels.
    pub(super) fn labeled_statements(&mut self, b: &Block, labels: &Labels, out: &mut Out) -> R<()> {
        let mut start = 0;
        loop {
            let r = self.within(Active::Statements(labels.clone()), |p| p.statements_from(b, start, out));
            let Err(c) = r else { return Ok(()) };
            let index = match &*c {
                Ctl::Jump(Jump::Goto, Some(label)) => labels.iter().find(|(own, _)| own == label).map(|(_, i)| *i),
                _ => None,
            };
            start = index.ok_or(c)?;
        }
    }

    /// `next`, `last` and `redo` with an optional label, and `goto LABEL`
    pub(super) fn jump(&mut self, jump: Jump, label: Option<&Expr>) -> Box<Ctl> {
        let label = match label.map(|e| self.scalar(e)).transpose() {
            Ok(label) => label,
            Err(c) => return c,
        };
        if let (Jump::Goto, Some(Sv::Code(sub))) = (jump, &label) {
            return self.goto_sub(sub);
        }
        let label = match label.map(|v| self.text(&v)).transpose() {
            Ok(label) => label,
            Err(c) => return c,
        };
        self.find_target(jump, label).unwrap_or_else(|c| c)
    }

    /// Is there something to jump to? If not, this is an error in the current code.
    fn find_target(&mut self, jump: Jump, label: Option<PStr>) -> R<Box<Ctl>> {
        let name = jump.name();
        for i in (0..self.active.len()).rev() {
            let Some(a) = self.active.get(i) else { break };
            if a.is_target(jump, label.as_ref()) {
                return Ok(self.control(Ctl::Jump(jump, label)));
            }
            let is_sort = matches!(a, Active::Sort);
            match a.exited() {
                Some(what) if jump != Jump::Goto => self.warn(format!("Exiting {what} via {name}"))?,
                Some(_) if is_sort => return Ok(self.die("Can't \"goto\" out of a pseudo block")),
                _ => {}
            }
            if is_sort {
                return Ok(self.die(format!("Can't \"{name}\" outside a loop block")));
            }
        }
        Ok(match label {
            Some(label) if jump == Jump::Goto => self.die(format!("Can't find label {label}")),
            Some(label) => self.die(format!("Label not found for \"{name} {label}\"")),
            None if jump == Jump::Goto => self.die("goto must have label"),
            None => self.die(format!("Can't \"{name}\" outside a loop block")),
        })
    }

    /// `goto &name`
    pub(super) fn goto_callee(&mut self, c: &Callee) -> R<Box<Ctl>> {
        let code = self.callee(c)?;
        Ok(self.goto_sub(&code))
    }

    /// `goto $sub`: call another subroutine instead of the current one, with its arguments.
    fn goto_sub(&mut self, sub: &CodeRef) -> Box<Ctl> {
        match self.active.iter().rev().find(|a| matches!(a, Active::Sub | Active::Eval | Active::Sort)) {
            Some(Active::Sub) => Box::new(Ctl::Goto(sub.clone())),
            Some(Active::Sort) => self.die("Can't goto subroutine from a sort sub (or similar callback)"),
            Some(_) => self.die("Can't goto subroutine from an eval-block"),
            None => self.die("Can't goto subroutine outside a subroutine"),
        }
    }
}
