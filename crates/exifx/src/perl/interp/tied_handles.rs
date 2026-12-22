// SPDX-License-Identifier: GPL-3.0-or-later
//! `tie *HANDLE`: file handles whose functions are methods of an object.

use super::handles::selected;
use super::operands::has_no_effects;
use super::{Interp, Out, Place, Want, R};
use crate::perl::ast::*;
use crate::perl::symtab::{self, Glob};
use crate::perl::{io, objects, Sv, Var};
use std::rc::Rc;

impl Interp<'_> {
    /// Call the method for a built-in function if its handle is tied. `None` if it isn't.
    #[inline]
    pub(super) fn tied_function(&mut self, f: Func, args: &[Expr], want: Want) -> R<Option<Out>> {
        if symtab::has_tied_handles() { self.tied_handle_function(f, args, want) } else { Ok(None) }
    }

    #[inline(never)]
    fn tied_handle_function(&mut self, f: Func, args: &[Expr], want: Want) -> R<Option<Out>> {
        let method = match f {
            Func::Open => "OPEN",
            Func::Close => "CLOSE",
            Func::Binmode => "BINMODE",
            Func::Eof => "EOF",
            Func::Fileno => "FILENO",
            Func::Seek | Func::Sysseek => "SEEK",
            Func::Tell => "TELL",
            Func::Read | Func::Sysread => "READ",
            Func::Syswrite => "WRITE",
            Func::Getc => "GETC",
            Func::Readline => "READLINE",
            _ => return Ok(None),
        };
        let handle: Option<Rc<Glob>> = match args.first() {
            Some(e) if has_no_effects(e) || matches!(e, Expr::Glob(_)) => {
                let v = self.scalar(e)?;
                if v.is_ref() { objects::handle_of(&v) } else { self.handle(&v)? }
            }
            Some(_) => None,
            None => match f {
                Func::Close => Some(selected()),
                Func::Getc | Func::Readline => Some(symtab::glob(b"main::STDIN")),
                _ => io::last_read_handle(),
            },
        };
        let Some(object) = handle.and_then(|g| g.tied()) else { return Ok(None) };
        let rest = args.get(1..).unwrap_or_default();
        let mut values = match f {
            // (this tells the method how it was called)
            Func::Eof => vec![Sv::Int(i64::from(!args.is_empty()))],
            Func::Read | Func::Sysread => {
                // the method assigns to the variable
                let mut places = Vec::new();
                for e in rest {
                    self.aliases(e, &mut places)?;
                }
                return self.call_tied_with(&object, method, places).map(Some);
            }
            _ => self.values(rest)?,
        };
        if f == Func::Syswrite && values.len() == 1 {
            values.push(self.text(&values[0].clone())?.len().into());
        }
        let want = if f == Func::Readline { want } else { Want::Scalar };
        self.tied_call(&object, method, values, want).map(Some)
    }

    /// Call a method whose arguments are variables.
    fn call_tied_with(&mut self, object: &Sv, name: &str, items: Vec<(Sv, Option<Place>)>) -> R<Out> {
        let code = self.tied_method(object, name)?;
        let (mut values, mut places) = (vec![object.clone()], vec![None]);
        for (v, place) in items {
            values.push(v);
            places.push(place);
        }
        let args = Rc::new(Var::new(values));
        Var::set_aliases(&args, places);
        self.call_with(&code, args, Want::Scalar)
    }

    /// `print` and the like for a handle that is tied. `None` if it isn't.
    #[inline]
    pub(super) fn print_tied(&mut self, p: &Print, handle: Option<&Rc<Glob>>, values: &[Sv]) -> R<Option<Sv>> {
        if !symtab::has_tied_handles() {
            return Ok(None);
        }
        let Some(object) = handle.and_then(|g| g.tied()) else { return Ok(None) };
        let method = if p.format { "PRINTF" } else { "PRINT" };
        if !p.newline {
            return self.tied_scalar(&object, method, values.to_vec()).map(Some);
        }
        // (`say` is `print` with another value of `$\`)
        let mark = self.saved.len();
        let end = symtab::glob(b"main::\\");
        self.localize_scalar(end.clone());
        end.set("\n");
        let r = self.tied_scalar(&object, method, values.to_vec());
        self.restore(mark);
        r.map(Some)
    }
}
