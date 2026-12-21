// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions of the modules `IO::Handle`, `IO::File`, `IO::Seekable`, `IO::Poll` and `IO::Socket` for file handles

use super::constants::EINVAL;
use crate::perl::interp::{result, Interp, Out, R};
use crate::perl::io::{self, FileHandle};
use crate::perl::Sv;
use std::rc::Rc;

library! {
    "IO::Handle::blocking" ("handle, blk = -1") |it, a, _| {
        // (all files wait for their data)
        result::value(if file(it, &a[0])?.is_some() { Sv::Int(1) } else { Sv::Undef })
    };
    "IO::Handle::ungetc" ("handle, c") |it, a, _| {
        let c = it.iv(&a[1])?;
        let Some(h) = file(it, &a[0])? else { return result::value(-1) };
        result::value(if h.unread(c as u8) { c } else { -1 })
    };
    "IO::Handle::error" ("handle") |it, a, _| {
        let file = file(it, &a[0])?;
        result::value(i64::from(file.is_none_or(|h| h.has_failed())))
    };
    "IO::Handle::clearerr" ("handle") |it, a, _| {
        let Some(h) = file(it, &a[0])? else { return result::value(-1) };
        h.set_error(0);
        result::value(0)
    };
    "IO::Handle::untaint" ("handle") |it, a, _| {
        let file = file(it, &a[0])?;
        result::value(if file.is_some() { 0 } else { -1 })
    };
    // (nothing is kept in a buffer)
    "IO::Handle::flush" ("handle") |it, a, _| {
        let file = file(it, &a[0])?;
        result::status(if file.is_some() { 0 } else { -1 })
    };
    "IO::Handle::sync" ("arg") |it, a, _| match file(it, &a[0])?.map(|h| h.with_file(std::fs::File::sync_all)) {
        Some(Ok(())) => result::status(0),
        Some(Err(e)) => {
            io::set_error(&e);
            result::value(Sv::Undef)
        }
        None => result::value(Sv::Undef),
    };
    "IO::Handle::setbuf" ("handle, ...") |it, _, _| not_here(it, "IO::Handle::setbuf");
    "IO::Handle::setvbuf" ("...") |it, _, _| not_here(it, "IO::Handle::setvbuf");
    "IO::Seekable::getpos" ("handle") |it, a, _| {
        let file = file(it, &a[0])?;
        result::value(file.map_or(Sv::Undef, |h| h.tell().into()))
    };
    "IO::Seekable::setpos" ("handle, pos") |it, a, _| {
        let pos = it.iv(&a[1])?;
        result::status(if file(it, &a[0])?.is_some_and(|h| h.seek(pos, 0)) { 0 } else { -1 })
    };
    "IO::Poll::_poll" ("timeout, ...") |it, a, _| {
        // (files are always ready)
        let _ = it.iv(&a[0])?;
        result::value(((a.len() - 1) / 2) as i64)
    };
    "IO::Socket::sockatmark" ("sock") |_, _, _| {
        io::set_errno(EINVAL);
        result::value(Sv::Undef)
    };
}

fn file(it: &mut Interp, v: &Sv) -> R<Option<Rc<FileHandle>>> {
    let file = it.file_argument(v)?.filter(|h| h.is_open());
    if file.is_none() {
        io::set_errno(EINVAL);
    }
    Ok(file)
}

fn not_here(it: &Interp, name: &str) -> R<Out> {
    Err(it.error(format!("{name} not implemented on this architecture")))
}
