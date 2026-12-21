// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions for files, directories and time that belong to modules: `Cwd`, `File::Glob`, `Time::HiRes`, `Sys::Hostname`,
//! `Data::Dumper` and `Storable`

use super::{arg, number, text};
use crate::perl::interp::{result, Want};
use crate::perl::{dumper, file_names, glob, io, objects, time, PStr, Sv};

library! {
    // ---- methods of all classes, which can also be called as functions
    "UNIVERSAL::isa" Val |_, a| objects::isa(&arg(a, 0), &text(a, 1));
    "UNIVERSAL::can" Val |_, a| objects::can(&arg(a, 0), &text(a, 1));
    "UNIVERSAL::DOES" Val |_, a| objects::does(&arg(a, 0), &text(a, 1));

    "Fcntl::S_IMODE" ("...") |it, a, _| {
        let mode = a.first().cloned().unwrap_or_default();
        result::value(it.iv(&mode)? & 0o7777)
    };
    "Fcntl::S_IFMT" ("...") |it, a, _| match a.first() {
        Some(mode) => result::value(it.iv(mode)? & FILE_TYPE),
        None => result::value(FILE_TYPE),
    };
    "Fcntl::S_ISREG" ("mode") |it, a, _| result::boolean(it.iv(&a[0])? & FILE_TYPE == 0o100_000);
    "Fcntl::S_ISDIR" ("mode") |it, a, _| result::boolean(it.iv(&a[0])? & FILE_TYPE == 0o040_000);
    "Fcntl::S_ISLNK" ("mode") |it, a, _| result::boolean(it.iv(&a[0])? & FILE_TYPE == 0o120_000);
    "Fcntl::S_ISSOCK" ("mode") |it, a, _| result::boolean(it.iv(&a[0])? & FILE_TYPE == 0o140_000);
    "Fcntl::S_ISBLK" ("mode") |it, a, _| result::boolean(it.iv(&a[0])? & FILE_TYPE == 0o060_000);
    "Fcntl::S_ISCHR" ("mode") |it, a, _| result::boolean(it.iv(&a[0])? & FILE_TYPE == 0o020_000);
    "Fcntl::S_ISFIFO" ("mode") |it, a, _| result::boolean(it.iv(&a[0])? & FILE_TYPE == 0o010_000);

    "Time::HiRes::sleep" Val |_, a| sleep(number(a, 0));
    "Time::HiRes::usleep" Val |_, a| sleep(number(a, 0) / 1e6);
    "Time::HiRes::gettimeofday" List |_, _| {
        let t = time::now();
        vec![Sv::Int(t as i64), Sv::Int((t.fract() * 1e6) as i64)]
    };
    "File::Glob::bsd_glob" ("pattern_sv, ...") |it, a, _| {
        let pattern = it.pv(&a[0])?;
        result::list(glob::bsd_glob(&pattern).into_iter().map(Sv::Str).collect())
    };
    "File::Glob::csh_glob" ("...") |it, a, _| {
        let patterns = a.first().map_or(Ok(PStr::default()), |p| it.pv(p))?;
        result::list(glob::glob(&patterns).into_iter().map(Sv::Str).collect())
    };
    "File::Glob::bsd_glob_override" ("...") |it, a, _| {
        let pattern = a.first().map_or(Ok(PStr::default()), |p| it.pv(p))?;
        result::list(glob::bsd_glob(&pattern).into_iter().map(Sv::Str).collect())
    };
    "File::Glob::GLOB_ERROR" ("") |_, _, _| result::value(0);
    "Cwd::cwd" Val |_, _| cwd();
    "Cwd::getcwd" Val |_, _| cwd();
    "Cwd::abs_path" Val |_, a| real_path(a);
    "Cwd::realpath" Val |_, a| real_path(a);
    "Data::Dumper::Dumpxs" ("href, ...") |it, a, want| {
        let texts = match &a[0] {
            object if object.is_ref() => dumper::dump_object(it.et, object),
            _ => dumper::dump(it.et, a.get(1), a.get(2)),
        };
        if want == Want::List { result::list(texts) } else { result::value(Sv::join("", &texts)) }
    };
    "Storable::dclone" Val |_, a| arg(a, 0).deep_clone();
    "Sys::Hostname::ghname" ("") |_, _, _| result::value(hostname());
}

/// The bits of a file's mode for its type.
const FILE_TYPE: i64 = 0o170_000;

fn sleep(seconds: f64) -> Sv {
    if seconds > 0.0 && seconds < 1e9 {
        std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
    }
    Sv::Num(seconds)
}

pub fn cwd() -> Sv {
    file_names::current_directory().map_or(Sv::Undef, Sv::Str)
}

fn real_path(a: &[Sv]) -> Sv {
    let name = if a.is_empty() { PStr::from(".") } else { text(a, 0) };
    match crate::engine::files::real_path(&name) {
        Some(p) => p.into(),
        None => {
            io::set_error(&std::io::Error::last_os_error());
            Sv::Undef
        }
    }
}

fn hostname() -> Sv {
    let run = |c: &str| std::process::Command::new(c).output().ok().filter(|o| o.status.success());
    match run("hostname") {
        Some(o) => o.stdout.trim_ascii().into(),
        None => Sv::Undef,
    }
}
