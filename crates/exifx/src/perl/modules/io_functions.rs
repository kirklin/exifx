// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions of the modules `IO::Handle`, `IO::File`, `IO::Seekable`, `IO::Poll` and `IO::Socket` for file handles

use super::constants::EINVAL;
use crate::pcat;
use crate::perl::interp::{result, Interp, Out, Want, R};
use crate::perl::io::{self, FileHandle};
use crate::perl::{objects, symtab, Sv};
use std::rc::Rc;

library! {
    "IO::Handle::blocking" ("handle, blk = -1") |it, a, _| {
        // (all files wait for their data)
        result::value(if file(it, &a[0])?.is_some() { Sv::Int(1) } else { Sv::Undef })
    };
    "IO::Handle::getline" ("...") |it, a, _| read_lines(it, a, "getline", Want::Scalar);
    "IO::Handle::gets" ("...") |it, a, _| read_lines(it, a, "gets", Want::Scalar);
    "IO::Handle::getlines" ("...") |it, a, want| match want {
        Want::List => read_lines(it, a, "getlines", want),
        _ => Err(it.error("Can't call $io->getlines in a scalar context, use $io->getline")),
    };
    "IO::Handle::ungetc" ("handle, c") |it, a, _| {
        let c = it.iv(&a[1])?;
        let Some(h) = file(it, &a[0])? else { return result::value(-1) };
        if h.layers.is_text() {
            h.layers.give_back(c as u64);
            return result::value(c);
        }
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
    "IO::File::new_tmpfile" ("packname = \"IO::File\"") |it, a, _| {
        let class = match a.first() {
            Some(v) => it.pv(v)?,
            None => "IO::File".into(),
        };
        let glob = symtab::anonymous(pcat![&class, "::_GEN_0"]);
        if !io::set_file(&glob, FileHandle::temporary()) {
            return result::value(Sv::Undef);
        }
        let object = glob.reference();
        objects::bless(&object, class);
        result::value(object)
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

/// The methods that read lines, like the operator `<$fh>` does
fn read_lines(it: &mut Interp, a: &[Sv], name: &str, want: Want) -> R<Out> {
    let [handle] = a else {
        let name = if name == "getlines" { name } else { "getline" };
        return Err(it.error(format!("usage: $io->{name}()")));
    };
    let glob = objects::handle_of(handle);
    if want != Want::List {
        return result::value(it.read_line(glob)?);
    }
    let mut lines = Vec::new();
    it.read_lines(glob, &mut lines)?;
    result::list(lines)
}

fn not_here(it: &Interp, name: &str) -> R<Out> {
    Err(it.error(format!("{name} not implemented on this architecture")))
}
