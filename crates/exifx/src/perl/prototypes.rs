// SPDX-License-Identifier: GPL-3.0-or-later
//! Prototypes of native functions: `sub ConvertDuration($)`
//!
//! They decide how Perl compiles a call: an array for a `$` gives its length, a block can be the
//! first argument for a `&`, and the wrong number of arguments is an error. The list was made by
//! `tools/prototypes.pl`.

use rustc_hash::FxHashMap;
use std::sync::OnceLock;

static LIST: &str = include_str!("prototypes.txt");

/// The prototype of a function by its full name, if it has one.
pub fn find(name: &str) -> Option<&'static str> {
    static INDEX: OnceLock<FxHashMap<(&'static str, &'static str), &'static str>> = OnceLock::new();
    let index = INDEX.get_or_init(|| {
        let mut index = FxHashMap::default();
        let mut package = "";
        for line in LIST.lines() {
            let Some((proto, names)) = line.strip_prefix('\t').and_then(|l| l.split_once('\t')) else {
                package = line;
                continue;
            };
            index.extend(names.split(' ').map(|n| ((package, n), proto)));
        }
        index
    });
    index.get(&name.rsplit_once("::")?).copied()
}

/// The prototypes of Perl's own functions: `prototype("CORE::push")`
static CORE: &[(&str, &str)] = &[
    ("abs", "_"), ("alarm", "_"), ("atan2", "$$"), ("binmode", "*;$"), ("bless", "$;$"), ("caller", ";$"),
    ("chdir", ";$"), ("chmod", "@"), ("chown", "@"), ("chr", "_"), ("close", ";*"), ("closedir", "*"),
    ("cos", "_"), ("crypt", "$$"), ("die", "@"), ("each", "\\[%@]"), ("eof", ";*"), ("exit", ";$"),
    ("exp", "_"), ("fc", "_"), ("fileno", "*"), ("flock", "*$"), ("fork", ""), ("getc", ";*"),
    ("getgrgid", "$"), ("getgrnam", "$"), ("getlogin", ""), ("getppid", ""), ("getpwnam", "$"),
    ("getpwuid", "$"), ("glob", "_;"), ("gmtime", ";$"), ("hex", "_"), ("index", "$$;$"), ("int", "_"),
    ("join", "$@"), ("keys", "\\[%@]"), ("kill", "@"), ("lc", "_"), ("lcfirst", "_"), ("length", "_"),
    ("link", "$$"), ("localtime", ";$"), ("lock", "\\[$@%&*]"), ("log", "_"), ("lstat", ";*"), ("mkdir", "_;$"),
    ("oct", "_"), ("open", "*;$@"), ("opendir", "*$"), ("ord", "_"), ("pack", "$@"), ("pipe", "**"),
    ("pop", ";\\@"), ("pos", ";\\[$*]"), ("prototype", "_"), ("push", "\\@@"), ("quotemeta", "_"),
    ("rand", ";$"), ("read", "*\\$$;$"), ("readdir", "*"), ("readline", ";*"), ("readlink", "_"),
    ("readpipe", "_"), ("ref", "_"), ("rename", "$$"), ("reset", ";$"), ("reverse", "@"), ("rewinddir", "*"),
    ("rindex", "$$;$"), ("rmdir", "_"), ("scalar", "$"), ("seek", "*$$"), ("seekdir", "*$"), ("shift", ";\\@"),
    ("sin", "_"), ("sleep", ";$"), ("splice", "\\@;$$@"), ("sprintf", "$@"), ("sqrt", "_"), ("srand", ";$"),
    ("stat", ";*"), ("study", "_"), ("substr", "$$;$$"), ("symlink", "$$"), ("syscall", "$@"),
    ("sysopen", "*$$;$"), ("sysread", "*\\$$;$"), ("sysseek", "*$$"), ("syswrite", "*$;$$"), ("tell", ";*"),
    ("telldir", "*"), ("tie", "\\[$@%*]$@"), ("tied", "\\[$@%*]"), ("time", ""), ("times", ""),
    ("truncate", "$$"), ("uc", "_"), ("ucfirst", "_"), ("umask", ";$"), ("undef", ";\\[$@%&*]"),
    ("unlink", "@"), ("unpack", "$_"), ("unshift", "\\@@"), ("untie", "\\[$@%*]"), ("utime", "@"),
    ("values", "\\[%@]"), ("vec", "$$$"), ("wait", ""), ("waitpid", "$$"), ("wantarray", ""), ("warn", "@"),
    ("write", ";*"),
];

/// Perl's own functions with a special syntax
const WITHOUT_PROTOTYPE: &str =
    "chomp chop defined delete do exec exists goto grep last local map my next no our \
     print printf redo require return say select sort split state sub system use";

/// The prototype of one of Perl's own functions, `None` if there is no such function, or no text if it can't
/// have one.
pub fn of_core(name: &str) -> Option<Option<&'static str>> {
    if WITHOUT_PROTOTYPE.split_whitespace().any(|n| n == name) {
        return Some(None);
    }
    CORE.iter().find(|c| c.0 == name).map(|c| Some(c.1))
}

/// The smallest and largest number of arguments that a prototype allows.
pub fn arity(proto: &[u8]) -> (usize, usize) {
    let (mut min, mut max, mut optional) = (0, 0, false);
    let mut chars = proto.iter().copied().filter(|c| *c != b' ');
    while let Some(c) = chars.next() {
        match c {
            b';' => {
                optional = true;
                continue;
            }
            b'@' | b'%' => return (min, usize::MAX),
            b'\\' => {
                if chars.next() == Some(b'[') {
                    chars.by_ref().find(|c| *c == b']');
                }
            }
            b'_' => optional = true,
            _ => {}
        }
        max += 1;
        min += usize::from(!optional);
    }
    (min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// perl -MList::Util -MImage::ExifTool -e 'print prototype("List::Util::first")'
    #[test]
    fn prototypes() {
        assert_eq!(find("List::Util::first"), Some("&@"));
        assert_eq!(find("Image::ExifTool::ConvertDuration"), Some("$"));
        assert_eq!(find("Image::ExifTool::Options"), Some("$$;@"));
        assert_eq!(find("Image::ExifTool::GetByteOrder"), Some(""));
        assert_eq!(find("Image::ExifTool::DateFmt"), Some("$"));
        assert_eq!(find("Image::ExifTool::NoSuch"), None);
        assert_eq!(find("none"), None);
    }

    #[test]
    fn numbers_of_arguments() {
        assert_eq!(arity(b""), (0, 0));
        assert_eq!(arity(b"$$"), (2, 2));
        assert_eq!(arity(b"$$;$$"), (2, 4));
        assert_eq!(arity(b"&@"), (1, usize::MAX));
        assert_eq!(arity(b"\\@\\[$%];_"), (2, 3));
        assert_eq!(arity(b"$_"), (1, 2));
    }
}
