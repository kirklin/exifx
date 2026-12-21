// SPDX-License-Identifier: GPL-3.0-or-later
//! Built-in functions for processes, users and groups, and `reset`.

use super::{Interp, Place, R};
use crate::perl::ast::*;
use crate::perl::symtab::{self, Sigil};
use crate::perl::system::{self, UserKey};
use crate::perl::io::{self, FileHandle};
use crate::perl::Sv;

impl Interp<'_> {
    /// Functions for processes and the databases of the system in scalar context.
    pub(super) fn process_func(&mut self, f: Func, args: &[Expr]) -> R<Sv> {
        Ok(match f {
            Func::Fork => {
                // (both processes would write what is waiting)
                crate::engine::out::OutFile::stdout().flush();
                Self::result(system::fork())
            }
            Func::Wait => self.wait(-1, 0)?,
            Func::Waitpid => {
                let id = self.number_arg(&args[0], f.desc())?.to_int();
                let flags = self.number_arg(&args[1], f.desc())?.to_int();
                self.wait(id, flags as i32)?
            }
            Func::Pipe => self.pipe(args)?,
            Func::Getpgrp => {
                let id = args.first().map_or(Ok(0), |e| self.scalar(e).map(|v| v.to_int()))?;
                Self::result(system::process_group(id))
            }
            Func::Setpgrp => {
                let ids: Vec<i64> = self.values(args)?.iter().map(Sv::to_int).collect();
                let id = |i: usize| ids.get(i).copied().unwrap_or(0);
                Self::succeeded(system::set_process_group(id(0), id(1)))
            }
            Func::Getpriority => {
                let ids: Vec<i64> = self.values(args)?.iter().map(Sv::to_int).collect();
                Self::result(system::priority(ids[0], ids[1]))
            }
            Func::Setpriority => {
                let ids: Vec<i64> = self.values(args)?.iter().map(Sv::to_int).collect();
                Self::succeeded(system::set_priority(ids[0], ids[1], ids[2]))
            }
            Func::Getlogin => system::login_name(),
            Func::Getpwuid | Func::Getpwnam | Func::Getgrgid | Func::Getgrnam | Func::Getpwent | Func::Getgrent => {
                let mut l = Vec::new();
                self.process_func_list(f, args, &mut l)?;
                // the number for a name, and the name otherwise
                let i = if matches!(f, Func::Getpwnam | Func::Getgrnam) { 2 } else { 0 };
                l.into_iter().nth(i).unwrap_or_default()
            }
            Func::Setpwent | Func::Endpwent | Func::Setgrent | Func::Endgrent => {
                system::rewind(matches!(f, Func::Setpwent | Func::Endpwent));
                Sv::Int(1)
            }
            Func::Times => Sv::Num(system::times()[0]),
            Func::Reset => self.reset(args)?,
            // functions that this program doesn't have
            _ => return Err(self.die(format!("The {} function is unimplemented", f.name()))),
        })
    }

    /// The same functions in list context. Returns false for those that return a single value.
    pub(super) fn process_func_list(&mut self, f: Func, args: &[Expr], out: &mut Vec<Sv>) -> R<bool> {
        match f {
            Func::Getpwuid | Func::Getgrgid => {
                let id = UserKey::Id(crate::perl::num::to_iv(&self.number_arg(&args[0], f.desc())?));
                out.extend(if f == Func::Getpwuid { system::user(&id) } else { system::group(&id) });
            }
            Func::Getpwnam | Func::Getgrnam => {
                let name = UserKey::Name(self.string_arg(&args[0], f.desc(), true)?.to_vec());
                out.extend(if f == Func::Getpwnam { system::user(&name) } else { system::group(&name) });
            }
            Func::Getpwent => out.extend(system::user(&UserKey::Next)),
            Func::Getgrent => out.extend(system::group(&UserKey::Next)),
            Func::Times => out.extend(system::times().map(Sv::Num)),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The number that a function of the system returns, or `undef` if it fails.
    fn result(r: std::io::Result<i64>) -> Sv {
        match r {
            Ok(n) => Sv::Int(n),
            Err(e) => {
                io::set_error(&e);
                Sv::Undef
            }
        }
    }

    /// `wait` and `waitpid`: the number of the process that has ended. Its status is in `$?`.
    fn wait(&mut self, id: i64, flags: i32) -> R<Sv> {
        let status = symtab::glob(b"main::?");
        Ok(match system::wait(id, flags) {
            Ok((id, code)) => {
                status.set(if id > 0 { i64::from(code) } else { -1 });
                Sv::Int(id)
            }
            Err(e) => {
                io::set_error(&e);
                status.set(-1);
                Sv::Int(-1)
            }
        })
    }

    /// `pipe($read, $write)`
    fn pipe(&mut self, args: &[Expr]) -> R<Sv> {
        let mut globs = Vec::new();
        for a in args {
            globs.push(self.new_handle(a)?);
        }
        let (read, write) = match std::io::pipe() {
            Ok(ends) => ends,
            Err(e) => {
                io::set_error(&e);
                return Ok(Sv::Undef);
            }
        };
        let ends = [FileHandle::from_file(into_file(read), true), FileHandle::from_file(into_file(write), false)];
        for (g, h) in globs.iter().zip(ends) {
            g.set_io(Some(h));
        }
        Ok(Sv::Int(1))
    }

    /// `reset 'a-z'`: package variables whose names start with one of these characters lose their values.
    /// `reset` alone lets `m?...?` match again.
    fn reset(&mut self, args: &[Expr]) -> R<Sv> {
        let Some(e) = args.first() else {
            super::patterns::forget_single_matches(&self.package());
            return Ok(Sv::Int(1));
        };
        let list = self.string_arg(e, "symbol reset", true)?;
        let mut chosen = [false; 256];
        let mut rest = &list[..];
        while let [first, more @ ..] = rest {
            let last = match more {
                [b'-', last, more @ ..] => {
                    rest = more;
                    *last
                }
                _ => {
                    rest = more;
                    *first
                }
            };
            (*first..=last).for_each(|c| chosen[usize::from(c)] = true);
        }
        let package = [self.package().as_bytes(), b"::"].concat();
        let is_chosen = |name: &[u8]| {
            let own = name.strip_prefix(&package[..]).filter(|n| !n.windows(2).any(|w| w == b"::"));
            own.and_then(|n| n.first()).is_some_and(|c| chosen[usize::from(*c)])
        };
        for g in symtab::all(is_chosen) {
            if g.has(Sigil::Scalar) {
                let c = g.scalar();
                if !c.is_constant() {
                    self.store(&Place::Cell(c), Sv::Undef)?;
                }
            }
            if g.has(Sigil::Array) {
                g.array().borrow_mut().clear();
            }
            if g.has(Sigil::Hash) {
                if let Sv::Hash(h) = g.hash() {
                    h.borrow_mut().clear();
                }
            }
        }
        Ok(Sv::Int(1))
    }
}

/// One end of a pipe as a file.
#[cfg(unix)]
fn into_file(end: impl Into<std::os::fd::OwnedFd>) -> std::fs::File {
    end.into().into()
}

/// One end of a pipe as a file.
#[cfg(windows)]
fn into_file(end: impl Into<std::os::windows::io::OwnedHandle>) -> std::fs::File {
    end.into().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ends_of_a_pipe() {
        let (read, write) = std::io::pipe().unwrap();
        let (read, write) =
            (FileHandle::from_file(into_file(read), true), FileHandle::from_file(into_file(write), false));
        assert!(write.write(b"text\nmore"));
        assert!(write.close());
        assert_eq!(read.read(5).unwrap(), "text\n");
    }
}
