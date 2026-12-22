// SPDX-License-Identifier: GPL-3.0-or-later
//! Modules of the Perl library for configuration files and expressions.
//!
//! Most of them are the original source, which is a part of this program (see [`archive`]) and runs in the
//! interpreter. `require` finds them like files in a directory of `@INC`. Only the functions that Perl has in C are
//! written in Rust: every file in this directory has a table with those of a few modules. Code can use them as soon
//! as the module has been loaded, which in most cases does this with `XSLoader`.

pub mod archive;
mod exports;

pub use exports::initial_array;

use super::symtab;
use super::eval::{self, PerlSub};
use super::{file_names, io, time, CodeRef, Hv, PStr, Sv};
use crate::engine::registry::SubDef;
use crate::engine::{table, ExifTool};
use crate::pdata;
use std::cell::{Cell, RefCell};

/// Declare a table of functions by their full names. Those that need the interpreter have the arguments that Perl
/// shows in its messages: `"POSIX::strtol" ("str, base = 0") strtol;`
macro_rules! library {
    (@row $name:literal ($usage:literal) $f:expr) => {
        library!(@row $name (Native $usage) $f)
    };
    (@row $name:literal ($kind:ident $usage:literal) $f:expr) => {
        $crate::engine::registry::SubDef::new(
            $name,
            $crate::engine::registry::SubFn::$kind($crate::perl::NativeFn::new($usage, $f)),
        )
    };
    (@row $name:literal $kind:ident $f:expr) => {
        $crate::engine::registry::SubDef::new($name, $crate::engine::registry::SubFn::$kind($f))
    };
    ($( $name:literal $how:tt $f:expr; )*) => {
        /// Functions of Perl's modules by their full names.
        pub static SUBS: &[$crate::engine::registry::SubDef] = &[ $( library!(@row $name $how $f), )* ];
    };
}

mod base64;
mod constants;
mod digest;
mod encode;
mod io_functions;
mod langinfo;
mod list_util;
mod normalize;
mod perlio;
mod posix;
mod posix_constants;
mod posix_math;
mod posix_system;
mod pragmas;
pub(super) mod restricted;
mod scalar_util;
mod storable;
mod symbols;
mod system;
mod time_piece;
mod utf16;
mod utf8;
mod versions;

/// The functions of all modules.
pub static TABLES: &[&[SubDef]] = &[
    base64::SUBS,
    digest::SUBS,
    digest::ALGORITHMS,
    encode::SUBS,
    io_functions::SUBS,
    langinfo::SUBS,
    list_util::SUBS,
    normalize::SUBS,
    perlio::SUBS,
    posix::SUBS,
    pragmas::SUBS,
    restricted::SUBS,
    scalar_util::SUBS,
    storable::SUBS,
    symbols::SUBS,
    system::SUBS,
    time_piece::SUBS,
    utf16::SUBS,
    utf8::SUBS,
    versions::SUBS,
    file_names::FILE_BASENAME,
    file_names::FILE_SPEC,
    time::SUBS,
];

/// Modules with functions written in Rust, and the packages that have them. These functions don't exist until the
/// module is loaded. (Those of all other packages always exist.)
const NATIVE: &[(&str, &[&str])] = &[
    ("Cwd", &["Cwd"]),
    ("Data::Dumper", &["Data::Dumper"]),
    ("Digest::MD5", &["Digest::MD5"]),
    ("Digest::SHA", &["Digest::SHA"]),
    ("Encode", &["Encode", "Encode::XS", "Encode::utf8"]),
    ("Encode::Unicode", &["Encode::Unicode"]),
    ("Errno", &["Errno"]),
    ("Fcntl", &["Fcntl"]),
    ("File::Basename", &["File::Basename"]),
    ("File::Glob", &["File::Glob"]),
    ("File::Spec", &["File::Spec"]),
    ("File::Spec::Functions", &["File::Spec::Functions"]),
    ("File::Spec::Unix", &["File::Spec::Unix"]),
    ("File::Spec::Win32", &["File::Spec::Win32"]),
    ("Hash::Util", &["Hash::Util"]),
    ("I18N::Langinfo", &["I18N::Langinfo"]),
    ("IO", &["IO::Handle", "IO::File", "IO::Seekable", "IO::Poll", "IO::Socket"]),
    ("List::Util", &["List::Util", "Scalar::Util", "Sub::Util"]),
    ("MIME::Base64", &["MIME::Base64", "MIME::QuotedPrint"]),
    ("POSIX", &["POSIX"]),
    ("PerlIO::encoding", &[]),
    ("PerlIO::scalar", &[]),
    ("Storable", &["Storable"]),
    ("Sys::Hostname", &["Sys::Hostname"]),
    ("Time::HiRes", &["Time::HiRes"]),
    ("Time::Piece", &["Time::Piece"]),
    ("Unicode::Normalize", &["Unicode::Normalize"]),
];

/// Modules whose functions written in Rust exist even before they are loaded.
const ALWAYS_THERE: &[&str] = &["attributes", "mro", "re"];

/// Modules that change how code is compiled, and which the parser knows. Their source only runs if code calls their
/// functions, for example `strict->import` in the function `import` of another module.
const PRAGMAS: &[&str] =
    &["strict", "warnings", "vars", "utf8", "bytes", "integer", "constant", "feature", "locale"];

/// May code ask for all arguments of the subroutines that are running (`@DB::args`)? Carp does this for its messages.
pub fn keeps_arguments() -> bool {
    KEEPS_ARGUMENTS.get()
}

/// Code uses the variable `@DB::args`.
pub fn keep_arguments() {
    KEEPS_ARGUMENTS.set(true);
}

/// The static name of a module that the parser knows.
pub fn pragma(module: &str) -> Option<&'static str> {
    let name = PRAGMAS.iter().find(|m| **m == module).copied();
    // (if there are new categories of warnings, only the original code knows them)
    let is_original = || symtab::find(b"warnings::LAST_BIT").is_some_and(|g| g.get().to_int() > 150);
    name.filter(|m| *m != "warnings" || !is_original())
}

/// Modules that ExifTool always loads.
const ALWAYS_LOADED: [&str; 9] = [
    "Exporter",
    "Exporter::Heavy",
    "File::RandomAccess",
    "overload",
    "overloading",
    "strict",
    "vars",
    "warnings",
    "warnings::register",
];

thread_local! {
    /// Modules that ExifTool has loaded. Their source has to run before other code uses something of it.
    static PENDING: RefCell<Vec<&'static str>> = RefCell::new(ALWAYS_LOADED.to_vec());
    static ANY_PENDING: Cell<bool> = const { Cell::new(true) };
    static KEEPS_ARGUMENTS: Cell<bool> = const { Cell::new(false) };
}

/// Files that contain parts of ExifTool's code, but no package of their own.
fn is_exiftool_file(name: &str) -> bool {
    pdata!("module/package").lookup(name).is_some()
}

/// Is this a module of ExifTool, or one that the parser knows? Its name can be given as `Foo::Bar` or
/// `Foo/Bar.pm`. A module of ExifTool counts as loaded afterwards.
pub fn is_known(name: &str) -> bool {
    let file = name.replace("::", "/");
    let base = file.strip_suffix(".pm").unwrap_or(&file);
    if base == "Image/ExifTool" {
        return true;
    }
    if let Some(m) = file.strip_prefix("Image/ExifTool/") {
        let m = if m.contains('.') { m.to_string() } else { format!("{m}.pm") };
        if !is_exiftool_file(&m) {
            return false;
        }
        table::require(&format!("Image/ExifTool/{m}"));
        return true;
    }
    match PRAGMAS.iter().find(|m| **m == base) {
        Some(name) => {
            load(name);
            true
        }
        None => false,
    }
}

/// The first value of a hash of ExifTool or Perl that isn't part of the tag tables.
pub fn initial_hash(name: &str) -> Option<Hv> {
    if name != "main::INC" {
        return exports::initial_hash(name);
    }
    let files = ALWAYS_LOADED.iter().map(|m| file_name(m)).chain(["Image/ExifTool.pm".into()]);
    Some(files.map(|f| (PStr::from(&*f), f.into())).collect())
}

/// Has a file been read by `require`?
pub fn is_loaded(file: &str) -> bool {
    matches!(symtab::glob(b"main::INC").hash(), Sv::Hash(inc) if inc.borrow().contains_key(file.as_bytes()))
}

/// The name of a file in `%INC`.
fn file_name(module: &str) -> String {
    module.replace("::", "/") + ".pm"
}

/// `require Module` in ExifTool: from now on, code can use the functions of this module of Perl's library. Its source
/// only runs if code does so.
pub fn load(name: &'static str) {
    let path = file_name(name);
    let Sv::Hash(inc) = symtab::glob(b"main::INC").hash() else { return };
    if inc.borrow().contains_key(path.as_bytes()) {
        return;
    }
    inc.borrow_mut().insert(path.as_str().into(), path.into());
    PENDING.with_borrow_mut(|p| p.push(name));
    ANY_PENDING.set(true);
    if name == "Carp" {
        keep_arguments();
    }
    let others: &[&str] = match name {
        "Encode" => &["Carp", "Storable", "Exporter"],
        "File::Basename" => &["File::Spec"],
        "File::Spec" => &["Cwd", if symtab::is_windows() { "File::Spec::Win32" } else { "File::Spec::Unix" }],
        "File::Spec::Win32" => &["File::Spec::Unix"],
        "POSIX" => &["Carp", "Fcntl", "Tie::Hash"],
        "Scalar::Util" => &["List::Util"],
        "Time::Local" => &["Carp"],
        _ => &[],
    };
    others.iter().for_each(|m| load(m));
}

/// `XSLoader::load $module`: make the functions written in Rust available. False if there are none.
pub fn load_native(module: &str) -> bool {
    if ALWAYS_THERE.contains(&module) {
        return true;
    }
    let Some((_, packages)) = NATIVE.iter().find(|n| n.0 == module) else { return false };
    let of_module = |d: &&SubDef| d.name.rsplit_once("::").is_some_and(|(package, _)| packages.contains(&package));
    for d in TABLES.iter().flat_map(|t| t.iter()).filter(of_module) {
        symtab::glob(d.name.as_bytes()).set_code(Some(CodeRef::Native(d)));
    }
    for (name, value) in constants::of_module(module) {
        // (all constants of IO belong to packages within it)
        let g = symtab::glob(format!("{module}::{name}").as_bytes());
        g.set_code(Some(CodeRef::Perl(PerlSub::constant(g.name.clone(), vec![value]))));
    }
    true
}

/// Put all functions of a package that are written in Rust into the symbol table.
fn define_all(package: &str) {
    let of_package = |d: &&SubDef| d.name.rsplit_once("::").is_some_and(|(p, _)| p == package);
    for d in TABLES.iter().flat_map(|t| t.iter()).filter(of_package) {
        symtab::glob(d.name.as_bytes()).set_code(Some(CodeRef::Native(d)));
    }
}

/// Is this package a part of a module with functions written in Rust? They don't exist until it is loaded.
fn has_native_functions(package: &str) -> bool {
    NATIVE.iter().any(|(_, packages)| packages.contains(&package))
}

/// The entries of `%main::` for packages that exist although no code has used them yet: those of Perl itself, and of
/// modules that ExifTool has loaded.
pub fn packages() -> Vec<PStr> {
    let first = |name: &str| PStr::from([name.split("::").next().unwrap_or(name), "::"].concat());
    let functions = TABLES.iter().flat_map(|t| t.iter()).map(|d| d.name).filter(|n| !needs_loading(n));
    let pending = PENDING.with_borrow(|p| p.clone());
    functions.chain(pending).map(first).chain(["CORE::", "main::", "version::"].map(PStr::from)).collect()
}

/// Is a function a part of such a package?
pub fn needs_loading(function: &str) -> bool {
    function.rsplit_once("::").is_some_and(|(package, _)| has_native_functions(package))
}

/// Something of a package is needed that doesn't exist. If ExifTool has loaded this module, it is there after its
/// source has run. False if nothing has changed.
pub fn run_pending(package: &str) -> bool {
    if !ANY_PENDING.get() {
        return false;
    }
    // (some modules have several packages, such as POSIX::SigSet)
    let is_part = |m: &str| package.strip_prefix(m).is_some_and(|rest| rest.is_empty() || rest.starts_with("::"));
    let found = PENDING.with_borrow_mut(|p| {
        let i = (0..p.len()).filter(|&i| is_part(p[i])).max_by_key(|&i| p[i].len())?;
        let module = p.remove(i);
        ANY_PENDING.set(!p.is_empty());
        Some(module)
    });
    let Some(module) = found else { return false };
    if let Some(source) = archive::source(&file_name(module)) {
        // (this would have happened long ago, so the code that needs the module must not notice it)
        let (error, errno) = (symtab::eval_error().get(), io::errno_number());
        let result = eval::run_file(&mut ExifTool::without_tables(), &file_name(module), &source);
        debug_assert!(result.is_ok(), "{module}: {result:?}");
        symtab::eval_error().set(error);
        io::set_errno(errno as i32);
    }
    true
}

/// Same for the package of a variable or function.
pub fn run_pending_for(name: &[u8]) -> bool {
    if !ANY_PENDING.get() || name.starts_with(b"Image::") || name.starts_with(b"main::") {
        return false;
    }
    let package = name.windows(2).rposition(|w| w == b"::").and_then(|i| std::str::from_utf8(&name[..i]).ok());
    package.is_some_and(run_pending)
}

/// Does the code of a module have parts that are written in Rust? Then no other version of it can be used.
pub fn has_native_part(file: &str) -> bool {
    archive::is_own(file) || has_native_functions(&file.strip_suffix(".pm").unwrap_or(file).replace('/', "::"))
}

/// Is a file searched in the directories of `@INC`?
pub fn is_searched(file: &[u8]) -> bool {
    let has_drive = cfg!(windows) && file.get(1) == Some(&b':');
    !(file.starts_with(b"/") || file.starts_with(b"./") || file.starts_with(b"../") || has_drive)
}

/// The error for a module or another file that doesn't exist.
pub fn not_found(file: &str, position: impl AsRef<[u8]>) -> PStr {
    if !is_searched(file.as_bytes()) {
        return [format!("Can't locate {file}").as_bytes(), position.as_ref()].concat().into();
    }
    let inc = symtab::glob(b"main::INC").array();
    let dirs = Sv::join(" ", inc.borrow().iter());
    let is_name = |m: &str| {
        !m.starts_with(|c: char| !c.is_ascii_alphabetic() && c != '_')
            && m.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'/')
    };
    let hint = match file.strip_suffix(".pm") {
        Some(m) if is_name(m) => format!(" (you may need to install the {} module)", m.replace('/', "::")),
        _ if file.ends_with(".h") => " (change .h to .ph maybe?) (did you run h2ph?)".into(),
        _ if file.ends_with(".ph") => " (did you run h2ph?)".into(),
        _ => String::new(),
    };
    [format!("Can't locate {file} in @INC{hint} (@INC contains: {dirs})").as_bytes(), position.as_ref()].concat().into()
}

/// The argument with this index.
fn arg(a: &[Sv], i: usize) -> Sv {
    a.get(i).cloned().unwrap_or_default()
}

fn number(a: &[Sv], i: usize) -> f64 {
    a.get(i).map_or(0.0, Sv::to_num)
}

/// An object whose value is a string.
fn new_object(class: &PStr, value: PStr) -> Sv {
    let v = Sv::new_ref(value.into());
    super::objects::bless(&v, class.clone());
    v
}

/// The string of such an object.
fn object_value(v: &Sv) -> Option<PStr> {
    match v {
        Sv::Ref(r) => match &*r.borrow() {
            Sv::Str(s) => Some(s.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn set_object_value(v: &Sv, value: PStr) {
    if let Sv::Ref(r) = v {
        *r.borrow_mut() = value.into();
    }
}

fn text(a: &[Sv], i: usize) -> PStr {
    a.get(i).map(super::objects::text).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_modules() {
        assert!(is_known("strict") && is_known("Image::ExifTool"));
        assert!(is_known("Image::ExifTool::Canon") && is_known("Image/ExifTool/Shift.pl"));
        assert!(!is_known("Image::ExifTool::NoSuchModule") && !is_known("Foo::Bar"));
    }

    #[test]
    fn functions_exist_after_loading() {
        let exists = |name: &str| symtab::glob(name.as_bytes()).is_sub_defined();
        assert!(!exists("Storable::dclone") && !exists("Fcntl::LOCK_EX") && exists("UNIVERSAL::isa"));
        assert!(load_native("Storable") && load_native("Fcntl") && !load_native("Foo::Bar"));
        assert!(exists("Storable::dclone") && exists("Fcntl::LOCK_EX") && !exists("Fcntl::FOO"));
    }

    #[test]
    fn modules_of_exiftool_run_when_they_are_needed() {
        let exists = |name: &str| symtab::glob(name.as_bytes()).is_sub_defined();
        assert!(!exists("Time::Local::timegm"));
        load("Time::Local");
        assert!(exists("Time::Local::timegm") && exists("Carp::croak"));
        assert!(symtab::glob(b"Time::Local::VERSION").get().truthy());
    }
}
