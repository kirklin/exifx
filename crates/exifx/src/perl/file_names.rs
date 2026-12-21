// SPDX-License-Identifier: GPL-3.0-or-later
//! Names of files: the modules `File::Spec` and `File::Basename` of Perl, with the rules of Unix and of Windows.

use super::regex::Regex;
use super::{die, objects, symtab, PStr, Sv};
use crate::engine::files::{forward_slashes, path_bytes};
use crate::engine::registry::{SubDef, SubFn};
use crate::pcat;
use std::cell::Cell;

/// The rules for names of files.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rules {
    Unix,
    Windows,
}

/// Start of a path on Windows: a drive, or the name of a computer and a directory.
const VOLUME: &str = r"(?:[a-zA-Z]:|(?:\\\\|//)[^\\/]+[\\/][^\\/]+)";

/// `$text =~ /$re/$flags`
fn matches(re: &str, flags: &str, text: &[u8]) -> bool {
    Regex::cached(re.as_bytes(), flags).is_ok_and(|re| re.is_match(text))
}

/// `$text =~ s/$re/$with/$flags`. Returns the groups if there was a match.
fn replace(text: &mut Vec<u8>, re: &str, flags: &str, with: &[u8]) -> Option<Vec<Option<PStr>>> {
    let re = Regex::cached(re.as_bytes(), flags).ok()?;
    let mut groups = None;
    let new = re.replace(text, |m| {
        groups = Some((0..m.len()).map(|i| m.get(i).map(PStr::from)).collect());
        with.into()
    })?;
    *text = new.into_vec();
    groups
}

/// The groups of a match in a text.
fn groups<const N: usize>(re: &str, flags: &str, text: &[u8]) -> [PStr; N] {
    let re = Regex::cached(re.as_bytes(), flags);
    let found = re.as_ref().ok().and_then(|re| re.captures(text));
    std::array::from_fn(|i| found.as_ref().map(|m| m.pstr(i + 1)).unwrap_or_default())
}

/// The current directory with forward slashes.
pub fn current_directory() -> Option<PStr> {
    let dir = path_bytes(&std::env::current_dir().ok()?);
    Some(if cfg!(windows) { forward_slashes(&dir) } else { dir })
}

impl Rules {
    /// Those of this system.
    pub fn of_system() -> Rules {
        if symtab::is_windows() { Rules::Windows } else { Rules::Unix }
    }

    fn root(self) -> &'static [u8] {
        match self {
            Rules::Unix => b"/",
            Rules::Windows => b"\\",
        }
    }

    /// Remove what has no effect from a path.
    fn canonpath(self, path: &[u8]) -> PStr {
        match self {
            _ if path.is_empty() => PStr::EMPTY,
            Rules::Windows => join_windows(path, &[]),
            Rules::Unix => {
                let is_absolute = path.starts_with(b"/");
                let mut parts = path.split(|&c| c == b'/').filter(|p| !p.is_empty() && *p != b".").peekable();
                if is_absolute {
                    while parts.next_if(|p| *p == b"..").is_some() {}
                }
                let path = parts.collect::<Vec<_>>().join(&b'/');
                match is_absolute {
                    true => pcat!["/", path],
                    false if path.is_empty() => ".".into(),
                    false => path.into(),
                }
            }
        }
    }

    fn catdir(self, parts: &[PStr]) -> PStr {
        match self {
            Rules::Unix => self.canonpath(&parts.iter().flat_map(|p| [&p[..], b"/"]).collect::<Vec<_>>().concat()),
            Rules::Windows if parts.is_empty() => PStr::EMPTY,
            Rules::Windows => self.catfile(parts),
        }
    }

    fn catfile(self, parts: &[PStr]) -> PStr {
        if self == Rules::Windows {
            // (compatible with earlier versions of the module)
            return match parts {
                [] => join_windows(b"/", &[]),
                [first, rest @ ..] if first.is_empty() => join_windows(b"/", rest),
                [first, rest @ ..] if matches(r"^[a-zA-Z]:\z", "", first) => join_windows(&pcat![first, "\\"], rest),
                [first, rest @ ..] => join_windows(first, rest),
            };
        }
        let Some((file, dirs)) = parts.split_last() else { return PStr::EMPTY };
        let file = self.canonpath(file);
        if dirs.is_empty() {
            return file;
        }
        let dir = self.catdir(dirs);
        if dir.ends_with(b"/") { pcat![dir, file] } else { pcat![dir, "/", file] }
    }

    /// Does a name start at the root? (The result is 2 on Windows if it has a volume, too.)
    fn is_absolute(self, file: &[u8]) -> i64 {
        match self {
            Rules::Unix => file.starts_with(b"/").into(),
            Rules::Windows => {
                let [volume] = groups(&format!("^({VOLUME})"), "", file);
                match &volume[..] {
                    [] => file.first().is_some_and(|c| matches!(c, b'\\' | b'/')).into(),
                    [_, b':'] => 2 * i64::from(matches!(file.get(2), Some(b'\\' | b'/'))),
                    _ => 2,
                }
            }
        }
    }

    /// Volume, directory and file. The path is that of a directory if `no_file` is set.
    fn splitpath(self, path: &[u8], no_file: bool) -> [PStr; 3] {
        match (self, no_file) {
            (Rules::Unix, true) => [PStr::EMPTY, path.into(), PStr::EMPTY],
            (Rules::Unix, false) => {
                let [dir, file] = groups(r"^((?:.*/(?:\.\.?\z)?)?)([^/]*)", "s", path);
                [PStr::EMPTY, dir, file]
            }
            (Rules::Windows, true) => {
                let [volume, dir] = groups(&format!("^({VOLUME}?)(.*)"), "s", path);
                [volume, dir, PStr::EMPTY]
            }
            (Rules::Windows, false) => {
                groups(&format!(r"^({VOLUME}?)((?:.*[\\/](?:\.\.?\Z(?!\n))?)?)(.*)"), "s", path)
            }
        }
    }

    fn splitdir(self, dirs: &[u8]) -> Vec<PStr> {
        let is_slash = |c: &u8| *c == b'/' || *c == b'\\' && self == Rules::Windows;
        if dirs.is_empty() { Vec::new() } else { dirs.split(is_slash).map(PStr::from).collect() }
    }

    fn catpath(self, volume: &[u8], dir: &[u8], file: &[u8]) -> PStr {
        let is_slash = |c: Option<&u8>| matches!((self, c), (_, Some(b'/')) | (Rules::Windows, Some(b'\\')));
        if self == Rules::Unix {
            let needs_slash = !dir.is_empty() && !file.is_empty() && !is_slash(dir.last()) && !is_slash(file.first());
            return if needs_slash { pcat![dir, "/", file] } else { pcat![dir, file] };
        }
        // the separator after the name of a computer is the one at its start
        let is_network = matches(r"^([\\/])[\\/][^\\/]+[\\/][^\\/]+\Z(?!\n)", "s", volume);
        let mut path = volume.to_vec();
        if is_network && !dir.is_empty() && !is_slash(dir.first()) {
            path.push(volume[0]);
        }
        path.extend_from_slice(dir);
        let is_drive = matches(r"^[a-zA-Z]:\Z(?!\n)", "s", &path);
        let has_name = file.iter().any(|c| !is_slash(Some(c)));
        if !is_drive && !path.is_empty() && !is_slash(path.last()) && has_name {
            let separator = path.iter().copied().find(|c| is_slash(Some(c)));
            path.push(separator.unwrap_or(b'\\'));
        }
        path.extend_from_slice(file);
        path.into()
    }

    fn rel2abs(self, path: &[u8], base: Option<&PStr>) -> PStr {
        let current = || current_directory().unwrap_or_default();
        let base = |volume: &[u8]| match base {
            Some(b) if !b.is_empty() && self.is_absolute(b) == 0 => self.rel2abs(b, None),
            Some(b) if !b.is_empty() => self.canonpath(b),
            // (an empty base stands for the root if Perl's functions for Windows are used on another system)
            Some(b) if self == Rules::Windows && !cfg!(windows) => b.clone(),
            _ => directory_of_drive(volume).unwrap_or_else(current),
        };
        match (self, self.is_absolute(path)) {
            (Rules::Unix, 0) => self.catdir(&[base(b""), path.into()]),
            (Rules::Windows, 0) => {
                let base = base(&self.splitpath(path, false)[0]);
                let [_, dirs, _] = self.splitpath(path, true);
                let [volume, base, _] = self.splitpath(&base, true);
                self.canonpath(&self.catpath(&volume, &self.catdir(&[base, dirs]), b""))
            }
            // only the volume is missing
            (Rules::Windows, 1) => self.canonpath(&pcat![self.splitpath(&current(), false)[0], path]),
            _ => self.canonpath(path),
        }
    }

    fn abs2rel(self, path: &[u8], base: Option<&PStr>) -> PStr {
        let current = || current_directory().unwrap_or_default();
        let base = base.filter(|b| !b.is_empty()).cloned().unwrap_or_else(current);
        let (mut path, mut base) = (self.canonpath(path), self.canonpath(&base));
        let (path_dirs, base_dirs);
        if self.is_absolute(&path) != 0 || self.is_absolute(&base) != 0 {
            (path, base) = (self.rel2abs(&path, None), self.rel2abs(&base, None));
            let ([path_volume, dirs, _], [volume, mut from, _]) = (self.splitpath(&path, true), self.splitpath(&base, true));
            if path_volume != volume {
                return path;
            }
            if from.is_empty() && self.is_absolute(&base) != 0 {
                from = self.root().into();
            }
            (path_dirs, base_dirs) = (dirs, from);
        } else {
            let [_, dir, _] = self.splitpath(&current(), true);
            (path_dirs, base_dirs) = (self.catdir(&[dir.clone(), path]), self.catdir(&[dir, base]));
        }
        let (path, base) = (self.splitdir(&path_dirs), self.splitdir(&base_dirs));
        let result = |parts: &[PStr]| self.canonpath(&self.catpath(b"", &self.catdir(parts), b""));
        if base_dirs == self.root() {
            return if path_dirs == self.root() { ".".into() } else { result(&path[1.min(path.len())..]) };
        }
        let is_same = |a: &PStr, b: &PStr| match self {
            Rules::Unix => a == b,
            Rules::Windows => a.eq_ignore_ascii_case(b),
        };
        let same = path.iter().zip(&base).take_while(|(a, b)| is_same(a, b)).count();
        if same == path.len() && same == base.len() {
            return ".".into();
        }
        // the way back to the common directory: ".." for each directory, and the name of the directory for each ".."
        let mut common = path[..same].to_vec();
        let mut back: Vec<PStr> = Vec::new();
        for dir in &base[same..] {
            if dir != ".." {
                back.push("..".into());
                common.push(dir.clone());
            } else if let Some(last) = common.pop() {
                if back.last().is_some_and(|b| b == "..") {
                    back.pop();
                } else {
                    back.push(last);
                }
            }
        }
        back.reverse();
        back.extend_from_slice(&path[same..]);
        result(&back)
    }

    /// Directory for temporary files.
    fn tmpdir(self) -> PStr {
        let vars: &[&str] = if self == Rules::Unix { &["TMPDIR"] } else { &["TMPDIR", "TEMP", "TMP"] };
        let others: &[&str] = match self {
            Rules::Unix => &["/tmp"],
            Rules::Windows => &["SYS:/temp", r"C:\system\temp", "C:/temp", "/tmp", "/"],
        };
        let env = symtab::glob(b"main::ENV").hash();
        let names = vars.iter().filter_map(|v| env.get(v).defined()).map(|v| v.to_pstr());
        let is_usable = |name: &PStr| {
            let dir = std::fs::metadata(crate::engine::files::path(name));
            dir.is_ok_and(|d| d.is_dir() && super::system::may_access(&d, super::system::Access::Write))
        };
        let dir = names.chain(others.iter().map(|n| (*n).into())).find(is_usable);
        let dir = self.canonpath(&dir.unwrap_or_else(|| ".".into()));
        if self.is_absolute(&dir) == 0 { self.rel2abs(&dir, None) } else { dir }
    }

    /// The directories in which programs are searched.
    fn path(self) -> Vec<Sv> {
        let Some(path) = symtab::glob(b"main::ENV").hash().get("PATH").defined() else {
            return if self == Rules::Windows { vec![Sv::str(".")] } else { Vec::new() };
        };
        let path = path.to_pstr();
        // (empty names at the end are left out)
        let list = |separator: u8| {
            let mut list: Vec<&[u8]> = path.split(|c| *c == separator).collect();
            list.truncate(list.iter().rposition(|n| !n.is_empty()).map_or(0, |i| i + 1));
            list
        };
        match self {
            Rules::Unix => list(b':').into_iter().map(|n| if n.is_empty() { Sv::str(".") } else { n.into() }).collect(),
            Rules::Windows => {
                let without_quotes = |n: &[u8]| n.iter().copied().filter(|c| *c != b'"').collect::<Vec<u8>>();
                let names = list(b';').into_iter().map(without_quotes).filter(|n| !n.is_empty());
                std::iter::once(Sv::str(".")).chain(names.map(Sv::from)).collect()
            }
        }
    }
}

/// The current directory of a drive ("C:"), or that of the program without a drive. `None` if the system has no drives.
fn directory_of_drive(volume: &[u8]) -> Option<PStr> {
    if !cfg!(windows) || volume.len() > 2 {
        return None;
    }
    let name = if volume.is_empty() { ".".into() } else { crate::engine::files::path(volume) };
    Some(path_bytes(&std::path::absolute(name).ok()?))
}

/// Join the parts of a path with backslashes, and remove what has no effect.
fn join_windows(first: &[u8], rest: &[PStr]) -> PStr {
    let mut first = first.to_vec();
    let group = |g: &[Option<PStr>], i: usize| g.get(i).cloned().flatten();
    let volume = if let Some(g) = replace(&mut first, r"\A([A-Za-z]:)([\\/]?)", "", b"") {
        let drive = group(&g, 1).unwrap_or_default().to_ascii_uppercase();
        let has_slash = group(&g, 2).is_some_and(|s| !s.is_empty());
        if has_slash { pcat![drive, "\\"] } else { drive.into() }
    } else if let Some(g) = replace(&mut first, r"\A(?:\\\\|//)([^\\/]+)(?:[\\/]([^\\/]+))?[\\/]?", "s", b"") {
        let computer = group(&g, 1).unwrap_or_default();
        match group(&g, 2) {
            Some(dir) => pcat!["\\\\", computer, "\\", dir, "\\"],
            None => pcat!["\\\\", computer, "\\"],
        }
    } else if matches!(first.first(), Some(b'\\' | b'/')) {
        first.remove(0);
        "\\".into()
    } else {
        PStr::EMPTY
    };
    // all parts with one backslash between them
    let mut path: Vec<u8> = Vec::new();
    let parts = std::iter::once(&first[..]).chain(rest.iter().map(|p| &p[..]));
    for (i, part) in parts.enumerate() {
        for c in (i > 0).then_some(b'\\').into_iter().chain(part.iter().copied()) {
            let c = if c == b'/' { b'\\' } else { c };
            if c != b'\\' || path.last() != Some(&c) {
                path.push(c);
            }
        }
    }
    // "a\.\b" is "a\b", and "a\b\..\c" is "a\c"
    let single_dots = Regex::cached(br"(?:(?:\A|\\)\.(?:\\\.)*(?:\\|\z))+", "");
    if let Some(p) = single_dots.ok().and_then(|re| re.replace_all(&path, |_| "\\".into())) {
        path = p.into_vec();
    }
    let up = r"(?:(?:\A|\\)[^\\]+\\\.\.(?<!\A\.\.\\\.\.)(?<!\\\.\.\\\.\.)(?:\\|\z))+";
    while replace(&mut path, up, "s", b"\\").is_some() {}
    if path.first() == Some(&b'\\') {
        path.remove(0);
    }
    if path.last() == Some(&b'\\') {
        path.pop();
    }
    if volume.ends_with(b"\\") {
        // there is nothing above the root
        replace(&mut path, r"\A\.\.(?:\\\.\.)*(?:\\|\z)", "", b"");
        if let Some(name) = volume.strip_suffix(b"\\").filter(|v| path.is_empty() && v.starts_with(br"\\")) {
            return name.into();
        }
    }
    if path.is_empty() && volume.is_empty() { ".".into() } else { pcat![volume, path] }
}

// ---- File::Spec ----------------------------------------------------------------------------------

fn text(a: &[Sv], i: usize) -> PStr {
    a.get(i).map(objects::text).unwrap_or_default()
}

fn texts(a: &[Sv]) -> Vec<PStr> {
    a.iter().map(objects::text).collect()
}

/// An argument that may be left out.
fn optional(a: &[Sv], i: usize) -> Option<PStr> {
    a.get(i).filter(|v| !v.is_undef()).map(objects::text)
}

fn list<const N: usize>(parts: [PStr; N]) -> Vec<Sv> {
    parts.into_iter().map(Sv::Str).collect()
}

fn count(items: Vec<Sv>) -> Sv {
    Sv::Int(items.len() as i64)
}

/// A function with the given rules. `Count` is for one whose value in scalar context is the number of items.
macro_rules! function {
    (Count $f:expr, $rules:expr, $a:ident $args:expr) => {
        SubFn::Ctx((|_, $a| count($f($rules, $args)), |_, $a| $f($rules, $args)))
    };
    ($kind:ident $f:expr, $rules:expr, $a:ident $args:expr) => {
        SubFn::$kind(|_, $a| $f($rules, $args))
    };
}

/// The functions of `File::Spec`, which are methods of a class, or functions in `File::Spec::Functions`.
macro_rules! file_spec {
    ($( $name:literal $kind:ident $f:expr; )*) => {
        /// Functions of the classes for names of files.
        pub static FILE_SPEC: &[SubDef] = &[ $(
            SubDef::new(concat!("File::Spec::", $name), function!($kind $f, Rules::of_system(), a arguments(a))),
            SubDef::new(concat!("File::Spec::Unix::", $name), function!($kind $f, Rules::Unix, a arguments(a))),
            SubDef::new(concat!("File::Spec::Win32::", $name), function!($kind $f, Rules::Windows, a arguments(a))),
            SubDef::new(concat!("File::Spec::Functions::", $name), function!($kind $f, Rules::of_system(), a a)),
        )* ];
    };
}

/// The arguments of a method without the class.
fn arguments(a: &[Sv]) -> &[Sv] {
    &a[1.min(a.len())..]
}

file_spec! {
    "canonpath" Val |r: Rules, a: &[Sv]| optional(a, 0).map_or(Sv::Undef, |p| r.canonpath(&p).into());
    "catdir" Val |r: Rules, a: &[Sv]| r.catdir(&texts(a)).into();
    "catfile" Val catfile;
    "join" Val catfile;
    "curdir" Val |_, _| Sv::str(".");
    "updir" Val |_, _| Sv::str("..");
    "rootdir" Val |r: Rules, _| r.root().into();
    "devnull" Val |r, _| Sv::str(if r == Rules::Unix { "/dev/null" } else { "nul" });
    "tmpdir" Val |r: Rules, _| r.tmpdir().into();
    "path" Count |r: Rules, _| r.path();
    "case_tolerant" Val |r, _| Sv::Int((r == Rules::Windows).into());
    "no_upwards" Count no_upwards;
    "file_name_is_absolute" Val |r: Rules, a: &[Sv]| match (r, r.is_absolute(&text(a, 0))) {
        (Rules::Unix, n) => Sv::bool(n != 0),
        (Rules::Windows, n) => Sv::Int(n),
    };
    "splitpath" List |r: Rules, a: &[Sv]| list(r.splitpath(&text(a, 0), a.get(1).is_some_and(Sv::truthy)));
    "splitdir" Count |r: Rules, a: &[Sv]| r.splitdir(&text(a, 0)).into_iter().map(Sv::Str).collect();
    "catpath" Val |r: Rules, a: &[Sv]| r.catpath(&text(a, 0), &text(a, 1), &text(a, 2)).into();
    "rel2abs" Val |r: Rules, a: &[Sv]| r.rel2abs(&text(a, 0), optional(a, 1).as_ref()).into();
    "abs2rel" Val |r: Rules, a: &[Sv]| r.abs2rel(&text(a, 0), optional(a, 1).as_ref()).into();
}

/// All names except "." and "..".
fn no_upwards(_: Rules, a: &[Sv]) -> Vec<Sv> {
    a.iter().filter(|v| !matches!(&v.to_pstr()[..], b"." | b"..")).cloned().collect()
}

fn catfile(r: Rules, a: &[Sv]) -> Sv {
    if a.is_empty() && r == Rules::Unix { Sv::Undef } else { r.catfile(&texts(a)).into() }
}

// ---- File::Basename ------------------------------------------------------------------------------

thread_local! {
    /// The type that was set with `fileparse_set_fstype()`.
    static TYPE: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// The type of names that the functions of `File::Basename` expect.
fn name_type() -> &'static str {
    TYPE.get().unwrap_or(if Rules::of_system() == Rules::Windows { "MSWin32" } else { "Unix" })
}

/// Have the names the rules of Windows (or DOS)?
fn is_dos() -> bool {
    name_type() != "Unix"
}

/// `fileparse_set_fstype($type)`: returns the type from before.
fn set_name_type(a: &[Sv]) -> Sv {
    let old = name_type();
    if let Some(name) = a.first().map(|v| v.to_pstr().to_ascii_lowercase()) {
        let known = ["MSWin32", "MSDOS", "DOS"].into_iter().rfind(|t| name.starts_with(t.to_ascii_lowercase().as_bytes()));
        TYPE.set(Some(known.unwrap_or("Unix")));
    }
    old.into()
}

fn is_separator(c: u8, dos: bool) -> bool {
    c == b'/' || dos && c == b'\\'
}

/// Directory with a separator at the end, and name. With `dos`, the rules of Windows are used.
fn split_name(path: &[u8], dos: bool) -> (PStr, &[u8]) {
    let start = path.iter().rposition(|&c| is_separator(c, dos) || dos && c == b':').map_or(0, |i| i + 1);
    let (dir, name) = path.split_at(start);
    let dir = match dir.last() {
        Some(&c) if is_separator(c, dos) => dir.into(),
        _ if dos => pcat![dir, ".\\"],
        _ => "./".into(),
    };
    (dir, name)
}

/// Remove separators at the end unless there is nothing else (or only a drive).
fn strip_separators(path: &[u8], dos: bool) -> &[u8] {
    let end = path.iter().rposition(|&c| !is_separator(c, dos)).map_or(0, |i| i + 1);
    match path.get(end) {
        // keep the first separator
        Some(_) if end == 0 || dos && path[end - 1] == b':' => &path[..=end],
        _ => &path[..end],
    }
}

/// `dirname($path)`: the directory without a separator at the end.
pub fn dirname(path: &[u8], dos: bool) -> PStr {
    let (dir, name) = split_name(path, dos);
    let dir = strip_separators(&dir, dos);
    if name.is_empty() { strip_separators(&split_name(dir, dos).0, dos).into() } else { dir.into() }
}

/// `basename($path)`
pub fn basename(path: &[u8], dos: bool) -> PStr {
    let (dir, name) = split_name(strip_separators(path, dos), dos);
    if name.is_empty() { dir } else { name.into() }
}

/// `fileparse($path, @suffixes)`: name, directory and suffix. The suffixes are regular expressions.
fn file_parse(path: &[u8], suffixes: &[PStr], dos: bool) -> Result<[PStr; 3], PStr> {
    let (dir, name) = split_name(path, dos);
    let (mut name, mut tail) = (PStr::from(name), PStr::EMPTY);
    for suffix in suffixes {
        let re = Regex::cached(&pcat![if dos { "(?i)" } else { "" }, "(", suffix, ")$"], "s")?;
        let mut found = PStr::EMPTY;
        let rest = re.replace(&name, |m| {
            found = m.pstr(1);
            PStr::EMPTY
        });
        if let Some(rest) = rest {
            (name, tail) = (rest, pcat![found, tail]);
        }
    }
    Ok([name, dir, tail])
}

/// `basename($path, @suffixes)`: the suffixes are no regular expressions.
fn name_without(a: &[Sv]) -> Result<PStr, PStr> {
    let suffixes: Vec<PStr> = a.iter().skip(1).map(|s| super::quotemeta(&objects::text(s))).collect();
    let [name, dir, suffix] = file_parse(strip_separators(&text(a, 0), is_dos()), &suffixes, is_dos())?;
    Ok([name, suffix, dir].into_iter().find(|t| !t.is_empty()).unwrap_or_default())
}

fn parsed(a: &[Sv]) -> Result<Vec<Sv>, PStr> {
    let Some((path, suffixes)) = a.split_first().filter(|(path, _)| !path.is_undef()) else {
        return Err("fileparse(): need a valid pathname".into());
    };
    let source = |v: &Sv| match v {
        Sv::Regex(r) => r.to_pstr(),
        v => objects::text(v),
    };
    let suffixes: Vec<PStr> = suffixes.iter().map(source).collect();
    file_parse(&objects::text(path), &suffixes, is_dos()).map(list)
}

/// The values, or none after an error.
fn or_die<T: Default>(result: Result<T, PStr>) -> T {
    result.unwrap_or_else(|e| {
        die(e);
        T::default()
    })
}

/// Functions of `File::Basename`.
pub static FILE_BASENAME: &[SubDef] = &[
    SubDef::new("File::Basename::basename", SubFn::Val(|_, a| or_die(name_without(a)).into())),
    SubDef::new("File::Basename::dirname", SubFn::Val(|_, a| dirname(&text(a, 0), is_dos()).into())),
    SubDef::new(
        "File::Basename::fileparse",
        SubFn::Ctx((|_, a| or_die(parsed(a)).into_iter().next().unwrap_or_default(), |_, a| or_die(parsed(a)))),
    ),
    SubDef::new("File::Basename::fileparse_set_fstype", SubFn::Val(|_, a| set_name_type(a))),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_names() {
        // path, dirname, basename; then the same for Windows
        for (path, dir, name, dos_dir, dos_name) in [
            ("", ".", "./", ".", ".\\"),
            ("/", "/", "/", "/", "/"),
            ("//", "/", "/", "/", "/"),
            ("a", ".", "a", ".", "a"),
            ("a//", ".", "a", ".", "a"),
            ("/a", "/", "a", "/", "a"),
            ("a//b//", "a", "b", "a", "b"),
            ("./a", ".", "a", ".", "a"),
            ("../", ".", "..", ".", ".."),
            ("a/b/c.d", "a/b", "c.d", "a/b", "c.d"),
            ("C:", ".", "C:", "C:.", "C:.\\"),
            ("C:a", ".", "C:a", "C:.", "a"),
            ("C:\\", ".", "C:\\", "C:\\", "C:\\"),
            ("C:\\a", ".", "C:\\a", "C:\\", "a"),
            ("C:\\a\\b.c", ".", "C:\\a\\b.c", "C:\\a", "b.c"),
            ("C:/a/b", "C:/a", "b", "C:/a", "b"),
            ("\\\\srv\\share\\x", ".", "\\\\srv\\share\\x", "\\\\srv\\share", "x"),
            ("a/b\\", "a", "b\\", "a", "b"),
            ("a\n/b\n", "a\n", "b\n", "a\n", "b\n"),
        ] {
            let split = |dos| (dirname(path.as_bytes(), dos), basename(path.as_bytes(), dos));
            assert_eq!(split(false), (dir.into(), name.into()), "{path}");
            assert_eq!(split(true), (dos_dir.into(), dos_name.into()), "{path}");
        }
    }

    #[test]
    fn join_names() {
        for (parts, unix, windows) in [
            (&["a/", "./b", "c"][..], "a/b/c", r"a\b\c"),
            (&["", "a"], "/a", r"\a"),
            (&["C:", "a/../b"], "C:/a/../b", r"C:\b"),
            (&["//host/share", "..", "a"], "/host/share/../a", r"\\host\share\a"),
        ] {
            let parts: Vec<PStr> = parts.iter().map(|p| PStr::from(*p)).collect();
            assert_eq!(Rules::Unix.catfile(&parts), unix);
            assert_eq!(Rules::Windows.catfile(&parts), windows);
        }
    }

    #[test]
    fn relative_names() {
        for (rules, path, base, relative) in [
            (Rules::Unix, "/a/b/c", "/a/d", "../b/c"),
            (Rules::Unix, "/a", "/a/", "."),
            (Rules::Windows, r"c:\a\b", r"C:\A\c", r"..\b"),
            (Rules::Windows, r"c:\a", r"d:\a", r"C:\a"),
        ] {
            assert_eq!(rules.abs2rel(path.as_bytes(), Some(&base.into())), relative);
            if relative != "." && rules == Rules::Unix {
                assert_eq!(rules.rel2abs(relative.as_bytes(), Some(&base.into())), "/a/d/../b/c");
            }
        }
    }
}
