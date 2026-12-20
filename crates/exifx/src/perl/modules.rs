// SPDX-License-Identifier: GPL-3.0-or-later
//! Modules of the Perl library for configuration files and expressions.
//!
//! Only the functions that are likely to be used there are available. They are found by their
//! full names, like those of ExifTool. Importing a function gives it another name in the package
//! of the user.

use super::symtab::{self, Sigil};
use super::eval::PerlSub;
use super::{die, glob, library, num, objects, system, time, CodeRef, Hv, PStr, Sv};
use crate::engine::binary::Order;
use crate::engine::registry::{SubDef, SubFn};
use crate::engine::{charset, table, ExifTool};
use crate::pdata;
use std::cell::RefCell;
use std::rc::Rc;

/// A module, the functions that it exports by default, and those that it exports on request.
struct Module {
    name: &'static str,
    default: &'static str,
    other: &'static str,
}

const fn module(name: &'static str, default: &'static str, other: &'static str) -> Module {
    Module { name, default, other }
}

static MODULES: &[Module] = &[
    module(
        "POSIX",
        "strftime mktime floor ceil fmod pow strtol strtod tan asin acos atan sinh cosh tanh log10 toupper tolower \
         tzset isatty ctime asctime difftime setlocale getcwd INT_MAX INT_MIN UINT_MAX LONG_MAX LONG_MIN DBL_MAX \
         DBL_MIN DBL_EPSILON FLT_MAX FLT_MIN FLT_EPSILON LC_ALL LC_CTYPE \
         LC_NUMERIC LC_TIME",
        "round trunc lround log2 cbrt expm1 log1p copysign fmax fmin rint",
    ),
    module(
        "List::Util",
        "",
        "first any all none notall reduce reductions sum sum0 product min max minstr maxstr shuffle uniq uniqnum \
         uniqstr uniqint pairs unpairs pairkeys pairvalues pairmap pairgrep head tail",
    ),
    module("Scalar::Util", "", "blessed reftype refaddr looks_like_number dualvar weaken unweaken isweak readonly openhandle"),
    module("Time::Local", "timegm timelocal", "timegm_nocheck timelocal_nocheck timegm_modern timelocal_modern timegm_posix timelocal_posix"),
    module("Time::HiRes", "", "time sleep usleep gettimeofday tv_interval"),
    module("File::Basename", "basename dirname fileparse", ""),
    module("File::Glob", "", "bsd_glob"),
    module("File::RandomAccess", "", ""),
    module("File::Spec", "", ""),
    module("File::Spec::Functions", "canonpath curdir rootdir updir no_upwards file_name_is_absolute path catdir catfile", "devnull tmpdir splitpath splitdir catpath abs2rel rel2abs"),
    module("Cwd", "cwd getcwd", "abs_path realpath"),
    module("Encode", "encode decode encode_utf8 decode_utf8 is_utf8 from_to find_encoding", "_utf8_on _utf8_off"),
    module("MIME::Base64", "encode_base64 decode_base64", ""),
    module("MIME::QuotedPrint", "encode_qp decode_qp", ""),
    module("Digest::MD5", "", "md5 md5_hex md5_base64"),
    module("Digest::SHA", "", "sha1 sha224 sha256 sha256_hex sha384 sha512 sha512_hex"),
    module("Data::Dumper", "Dumper", ""),
    module("Carp", "carp croak confess cluck", ""),
    module("Storable", "", "dclone"),
    module("Sys::Hostname", "hostname", ""),
    module("Math::Trig", "pi pi2 pip2 tan sec asin acos atan sinh cosh tanh deg2rad rad2deg", "great_circle_distance"),
    module("Fcntl", "", "SEEK_SET SEEK_CUR SEEK_END LOCK_SH LOCK_EX LOCK_UN LOCK_NB"),
    module("Errno", "", ""),
    module("Exporter", "", "import"),
    module("FileHandle", "", ""),
    module("IO::File", "", ""),
    module("IO::Handle", "", ""),
    module("Symbol", "gensym ungensym qualify qualify_to_ref", ""),
    module("Text::ParseWords", "shellwords quotewords nested_quotewords parse_line", ""),
    module("Compress::Zlib", "", ""),
    module("Win32", "", ""),
];

/// Files that contain parts of ExifTool's code, but no package of their own.
fn is_exiftool_file(name: &str) -> bool {
    pdata!("module/package").lookup(name).is_some()
}

/// Is this a module that is built in? Its name can be given as `Foo::Bar` or `Foo/Bar.pm`. A
/// module of ExifTool counts as loaded afterwards.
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
    let name = base.replace('/', "::");
    if let Some(m) = MODULES.iter().find(|m| m.name == name) {
        load(m.name);
        return true;
    }
    PRAGMAS.contains(&&name[..])
}

/// Is this a module of Perl's library that is a part of this program?
pub fn is_built_in(name: &str) -> bool {
    MODULES.iter().any(|m| m.name == name) || PRAGMAS.contains(&name)
}

thread_local! {
    /// Modules of the library that have been loaded.
    static LOADED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

/// Modules that ExifTool always loads before it evaluates expressions.
const ALWAYS_LOADED: [&str; 5] = ["Exporter", "File::Basename", "File::RandomAccess", "List::Util", "Scalar::Util"];

/// `require Module`: from now on, code can use the functions of this module of Perl's library.
/// ExifTool loads some of them when it needs them.
pub fn load(name: &'static str) {
    if ALWAYS_LOADED.contains(&name) || LOADED.with_borrow(|l| l.contains(&name)) {
        return;
    }
    LOADED.with_borrow_mut(|l| l.push(name));
    let path = name.replace("::", "/") + ".pm";
    if let Sv::Hash(inc) = symtab::glob(b"main::INC").hash() {
        inc.borrow_mut().entry(path.as_str().into()).or_insert_with(|| path.into());
    }
    let others: &[&str] = match name {
        "POSIX" => &["Carp", "Fcntl"],
        "Encode" => &["Carp", "Fcntl", "Storable"],
        "Time::Local" | "Data::Dumper" => &["Carp"],
        "Digest::SHA" => &["Fcntl"],
        "FileHandle" => &["IO::File"],
        "IO::File" => &["Carp", "Fcntl", "IO::Handle", "Symbol"],
        _ => &[],
    };
    others.iter().for_each(|m| load(m));
    for (constant, value) in constants(name).into_iter().flat_map(|(_, list)| list) {
        let g = symtab::glob(format!("{name}::{constant}").as_bytes());
        g.set_code(Some(CodeRef::Perl(PerlSub::constant(g.name.clone(), vec![Sv::Int(i64::from(*value))]))));
    }
}

/// Constants of the system that a module has, and whether they are exported by default.
fn constants(name: &str) -> Vec<(bool, &'static [(&'static str, i32)])> {
    let [open_flags, file_modes] = system::file_constants();
    match name {
        "Errno" => vec![(false, system::error_numbers())],
        "POSIX" => vec![(true, system::error_numbers()), (true, open_flags), (true, file_modes)],
        "Fcntl" => vec![(true, open_flags), (false, file_modes)],
        _ => Vec::new(),
    }
}

/// Has this module of the library been loaded? (Other packages count as loaded.)
pub fn is_loaded(package: &str) -> bool {
    ALWAYS_LOADED.contains(&package)
        || LOADED.with_borrow(|l| l.contains(&package))
        || !MODULES.iter().any(|m| m.name == package)
}

const PRAGMAS: &[&str] =
    &["strict", "warnings", "vars", "utf8", "bytes", "integer", "lib", "constant", "feature", "overload", "locale"];

/// The error for a module that doesn't exist.
pub fn not_found(file: &str, position: impl AsRef<[u8]>) -> PStr {
    let inc = symtab::glob(b"main::INC").array();
    let dirs = Sv::join(" ", inc.borrow().iter());
    let hint = match file.strip_suffix(".pm") {
        Some(m) => format!(" (you may need to install the {} module)", m.replace('/', "::")),
        None => String::new(),
    };
    [format!("Can't locate {file} in @INC{hint} (@INC contains: {dirs})").as_bytes(), position.as_ref()].concat().into()
}

/// `use Module LIST`: make functions of a module available in a package. `list` is `None` if
/// there is no list at all, which stands for the default functions.
pub fn import(name: &str, package: &str, list: Option<&[Sv]>) -> Result<(), PStr> {
    let Some(m) = MODULES.iter().find(|m| m.name == name) else {
        return import_from_perl(name, package, list);
    };
    let alias = |f: &str| {
        let g = symtab::glob(format!("{package}::{f}").as_bytes());
        g.set_code(Some(symtab::glob(format!("{name}::{f}").as_bytes()).code()));
    };
    let constants = constants(name);
    let names = |default: bool| {
        let own = library::names(name).filter(move |_| default == (name == "POSIX"));
        constants.iter().filter(move |c| c.0 == default).flat_map(|c| c.1).map(|c| c.0).chain(own)
    };
    let default = || m.default.split_whitespace().chain(names(true));
    let Some(list) = list else {
        default().for_each(alias);
        return Ok(());
    };
    let other = || m.other.split_whitespace().chain(names(false));
    let mut unknown = Vec::new();
    for item in list {
        let item = item.to_text();
        let f = item.strip_prefix('&').unwrap_or(&item);
        if f.starts_with([':', '!', '/']) {
            default().chain(other()).for_each(alias);
        } else if default().chain(other()).any(|n| n == f) {
            alias(f);
        } else if !f.starts_with(|c: char| c.is_ascii_digit()) {
            unknown.push(format!("\"{item}\" is not exported by the {name} module\n"));
        }
    }
    if unknown.is_empty() {
        return Ok(());
    }
    Err((unknown.concat() + "Can't continue after import errors").into())
}

/// What the modules of ExifTool export if they are asked to (`%EXPORT_TAGS` and `@EXPORT_OK`).
const EXIFTOOL_EXPORTS: &[(&str, &str, &str)] = &[
    (
        "Image::ExifTool",
        "DataAccess",
        "ReadValue GetByteOrder SetByteOrder ToggleByteOrder Get8u Get8s Get16u Get16s Get32u Get32s Get64u Get64s \
         GetFloat GetDouble GetFixed32s Write WriteValue Tell Set8u Set8s Set16u Set32u Set64u Set64s",
    ),
    (
        "Image::ExifTool",
        "Public",
        "ImageInfo AvailableOptions GetTagName GetShortcuts GetAllTags GetWritableTags GetAllGroups GetDeleteGroups \
         GetFileType CanWrite CanCreate AddUserDefinedTags OrderedKeys",
    ),
    ("Image::ExifTool", "Utils", "GetTagTable TagTableKeys GetTagInfoList AddTagToTable HexDump"),
    ("Image::ExifTool", "Vars", "%allTables @tableOrder @fileTypes"),
    ("Image::ExifTool::AES", "", "Crypt"),
    ("Image::ExifTool::BZZ", "", "Decode"),
    ("Image::ExifTool::HTML", "", "EscapeHTML UnescapeHTML"),
    ("Image::ExifTool::Import", "", "ReadCSV ReadJSON"),
    ("Image::ExifTool::NikonCustom", "", "%buttonsZ8 %buttonsZ9"),
    ("Image::ExifTool::TagLookup", "", "FindTagInfo TagExists"),
    ("Image::ExifTool::XMP", "", "EscapeXML UnescapeXML"),
];

fn exiftool_exports(module: &str) -> impl Iterator<Item = (&'static str, Vec<Sv>)> + '_ {
    let of_module = EXIFTOOL_EXPORTS.iter().filter(move |e| e.0 == module);
    of_module.map(|(_, tag, names)| (*tag, names.split_whitespace().map(Sv::from).collect()))
}

/// The first value of an array of one of ExifTool's modules that isn't part of the tag tables.
pub fn initial_array(name: &str) -> Option<Vec<Sv>> {
    let list: Vec<Sv> = exiftool_exports(name.strip_suffix("::EXPORT_OK")?).flat_map(|(_, names)| names).collect();
    Some(list).filter(|l| !l.is_empty())
}

/// The first value of a hash of one of ExifTool's modules that isn't part of the tag tables.
pub fn initial_hash(name: &str) -> Option<Hv> {
    let tags = exiftool_exports(name.strip_suffix("::EXPORT_TAGS")?).filter(|(tag, _)| !tag.is_empty());
    Some(tags.map(|(tag, names)| (PStr::from(tag), Sv::list(names))).collect()).filter(|h: &Hv| !h.is_empty())
}

/// Give a variable or subroutine (`name` has a sigil) the same name in another package.
fn alias_symbol(from: &str, package: &str, name: &[u8]) {
    let (sigil, short) = match name.first() {
        Some(b'$' | b'@' | b'%' | b'&' | b'*') => (name[0], &name[1..]),
        _ => (b'&', name),
    };
    let source = symtab::glob(&[from.as_bytes(), b"::", short].concat());
    let target = symtab::glob(&[package.as_bytes(), b"::", short].concat());
    if Rc::ptr_eq(&source, &target) {
        return;
    }
    match Sigil::of(Some(sigil)) {
        Some(Sigil::Scalar) => drop(target.swap_scalar(Some(source.scalar()))),
        Some(Sigil::Array) => drop(target.swap_array(Some(source.array()))),
        Some(Sigil::Hash) => drop(target.swap_hash(Some(source.hash()))),
        None => {
            target.set_code(Some(source.code()));
            return;
        }
    }
    if let Some(s) = Sigil::of(Some(sigil)) {
        target.declare(s);
    }
}

/// The names that an item of an import list stands for, or an error message: `:tag`, `/pattern/` or a name.
fn imported_names(module: &str, item: &PStr, default: &[PStr], ok: &[PStr]) -> Result<Vec<PStr>, String> {
    if let Some(tag) = item.strip_prefix(b":") {
        let tags = symtab::glob(format!("{module}::EXPORT_TAGS").as_bytes()).hash();
        return match tags.get(&String::from_utf8_lossy(tag)).as_list() {
            Some(l) => Ok(l.iter().map(Sv::to_pstr).collect()),
            None if tag == b"DEFAULT" => Ok(default.to_vec()),
            None => Err(format!("\"{}\" is not defined in %{module}::EXPORT_TAGS", String::from_utf8_lossy(tag))),
        };
    }
    if let Some(pattern) = item.strip_prefix(b"/").and_then(|p| p.strip_suffix(b"/")) {
        let re = super::Regex::new(pattern, "").map_err(|e| e.to_string())?;
        return Ok(default.iter().chain(ok).filter(|n| re.is_match(n)).cloned().collect());
    }
    Ok(vec![item.clone()])
}

/// A module that is written in Perl: `@EXPORT` and `@EXPORT_OK` say what can be imported.
fn import_from_perl(name: &str, package: &str, list: Option<&[Sv]>) -> Result<(), PStr> {
    let names = |v: &str| -> Vec<PStr> {
        symtab::glob(format!("{name}::{v}").as_bytes()).array().borrow().iter().map(Sv::to_pstr).collect()
    };
    let default = names("EXPORT");
    let Some(list) = list else {
        default.iter().for_each(|n| alias_symbol(name, package, n));
        return Ok(());
    };
    let ok = names("EXPORT_OK");
    if default.is_empty() && ok.is_empty() {
        return Ok(()); // (it has no method "import")
    }
    let mut errors = Vec::new();
    let mut imports: Vec<PStr> = Vec::new();
    for (i, item) in list.iter().map(Sv::to_pstr).enumerate() {
        if item.first().is_some_and(u8::is_ascii_digit) {
            super::version::version(name, Some(&Sv::Str(item)))?;
            continue;
        }
        let removed = item.strip_prefix(b"!");
        if removed.is_some() && i == 0 {
            imports.extend(default.iter().cloned());
        }
        match imported_names(name, &removed.map_or_else(|| item.clone(), PStr::from), &default, &ok) {
            Ok(names) if removed.is_some() => imports.retain(|n| !names.contains(n)),
            Ok(names) => imports.extend(names),
            Err(e) => errors.push(e + "\n"),
        }
    }
    let plain = |n: &PStr| n.strip_prefix(b"&").map_or_else(|| n.clone(), PStr::from);
    let is_exported = |item: &PStr| default.iter().chain(&ok).any(|n| plain(n) == plain(item));
    let unknown = imports.iter().filter(|n| !is_exported(n));
    errors.extend(unknown.map(|n| format!("\"{}\" is not exported by the {name} module\n", plain(n))));
    if errors.is_empty() {
        imports.iter().for_each(|n| alias_symbol(name, package, n));
        return Ok(());
    }
    Err((errors.concat() + "Can't continue after import errors").into())
}

// ---- functions -----------------------------------------------------------------------------------

fn arg(a: &[Sv], i: usize) -> Sv {
    a.get(i).cloned().unwrap_or_default()
}

fn number(a: &[Sv], i: usize) -> f64 {
    a.get(i).map_or(0.0, Sv::to_num)
}

fn text(a: &[Sv], i: usize) -> PStr {
    a.get(i).map(objects::text).unwrap_or_default()
}

macro_rules! library {
    ($( $name:literal $kind:ident $f:expr; )*) => {
        /// Functions of Perl's modules by their full names.
        pub static SUBS: &[SubDef] = &[ $( SubDef::new($name, SubFn::$kind($f)), )* ];
    };
}

/// A function of one number.
macro_rules! math {
    ($f:expr) => {
        |_, a| {
            let f: fn(f64) -> f64 = $f;
            whole(f(number(a, 0)))
        }
    };
}

/// A constant.
macro_rules! constant {
    ($v:expr) => {
        |_, _| Sv::from($v)
    };
}

/// A number as Perl stores it: an integer if it has no fraction.
fn whole(n: f64) -> Sv {
    if n.fract() == 0.0 && n.abs() < 9e15 { Sv::Int(n as i64) } else { Sv::Num(n) }
}

library! {
    // ---- methods of all classes, which can also be called as functions
    "UNIVERSAL::isa" Val |_, a| objects::isa(&arg(a, 0), &text(a, 1));
    "UNIVERSAL::can" Val |_, a| objects::can(&arg(a, 0), &text(a, 1));

    // ---- POSIX
    "POSIX::floor" Val math!(f64::floor);
    "POSIX::ceil" Val math!(f64::ceil);
    "POSIX::round" Val math!(f64::round);
    "POSIX::lround" Val math!(f64::round);
    "POSIX::trunc" Val math!(f64::trunc);
    "POSIX::rint" Val math!(f64::round_ties_even);
    "POSIX::fmod" Val |_, a| whole(number(a, 0) % number(a, 1));
    "POSIX::pow" Val |_, a| num::pow(&arg(a, 0), &arg(a, 1));
    "POSIX::tan" Val math!(f64::tan);
    "POSIX::asin" Val math!(f64::asin);
    "POSIX::acos" Val math!(f64::acos);
    "POSIX::atan" Val math!(f64::atan);
    "POSIX::sinh" Val math!(f64::sinh);
    "POSIX::cosh" Val math!(f64::cosh);
    "POSIX::tanh" Val math!(f64::tanh);
    "POSIX::log10" Val math!(f64::log10);
    "POSIX::log2" Val math!(f64::log2);
    "POSIX::cbrt" Val math!(f64::cbrt);
    "POSIX::expm1" Val math!(f64::exp_m1);
    "POSIX::log1p" Val math!(f64::ln_1p);
    "POSIX::fmax" Val |_, a| whole(number(a, 0).max(number(a, 1)));
    "POSIX::fmin" Val |_, a| whole(number(a, 0).min(number(a, 1)));
    "POSIX::copysign" Val |_, a| whole(number(a, 0).copysign(number(a, 1)));
    "POSIX::toupper" Val |_, a| text(a, 0).to_ascii_uppercase().into();
    "POSIX::tolower" Val |_, a| text(a, 0).to_ascii_lowercase().into();
    "POSIX::strtol" Ctx (|_, a| strtol(a).swap_remove(0), |_, a| strtol(a));
    "POSIX::strtod" Ctx (|_, a| strtod(a).swap_remove(0), |_, a| strtod(a));
    "POSIX::mktime" Val |_, a| mktime(a);
    "POSIX::tzset" Val |_, _| Sv::Undef;
    "POSIX::ctime" Val |_, a| (time::localtime(number(a, 0) as i64).to_text() + "\n").into();
    "POSIX::difftime" Val |_, a| whole(number(a, 0) - number(a, 1));
    "POSIX::setlocale" Val |_, _| Sv::str("C");
    "POSIX::getcwd" Val |_, _| cwd();
    "POSIX::isatty" Val |_, _| Sv::bool(std::io::IsTerminal::is_terminal(&std::io::stdin()));
    "POSIX::INT_MAX" Val constant!(i64::from(i32::MAX));
    "POSIX::INT_MIN" Val constant!(i64::from(i32::MIN));
    "POSIX::UINT_MAX" Val constant!(i64::from(u32::MAX));
    "POSIX::LONG_MAX" Val constant!(i64::MAX);
    "POSIX::LONG_MIN" Val constant!(i64::MIN);
    "POSIX::DBL_MAX" Val constant!(f64::MAX);
    "POSIX::DBL_MIN" Val constant!(f64::MIN_POSITIVE);
    "POSIX::DBL_EPSILON" Val constant!(f64::EPSILON);
    "POSIX::FLT_MAX" Val constant!(f64::from(f32::MAX));
    "POSIX::FLT_MIN" Val constant!(f64::from(f32::MIN_POSITIVE));
    "POSIX::FLT_EPSILON" Val constant!(f64::from(f32::EPSILON));
    "POSIX::LC_ALL" Val constant!(0i64);
    "POSIX::LC_CTYPE" Val constant!(2i64);
    "POSIX::LC_NUMERIC" Val constant!(4i64);
    "POSIX::LC_TIME" Val constant!(5i64);

    "List::Util::first" Val |et, a| find(et, a, |v, found| found.then(|| v.clone())).unwrap_or_default();
    "List::Util::any" Val |et, a| Sv::bool(find(et, a, |_, t| t.then_some(())).is_some());
    "List::Util::all" Val |et, a| Sv::bool(find(et, a, |_, t| (!t).then_some(())).is_none());
    "List::Util::none" Val |et, a| Sv::bool(find(et, a, |_, t| t.then_some(())).is_none());
    "List::Util::notall" Val |et, a| Sv::bool(find(et, a, |_, t| (!t).then_some(())).is_some());
    "List::Util::reduce" Val reduce;
    "List::Util::reductions" List reductions;
    "List::Util::sum" Val |_, a| a.iter().fold(None, |s: Option<Sv>, v| Some(s.map_or(v.numify(), |s| num::add(&s, v)))).unwrap_or_default();
    "List::Util::sum0" Val |_, a| a.iter().fold(Sv::Int(0), |s, v| num::add(&s, v));
    "List::Util::product" Val |_, a| a.iter().fold(Sv::Int(1), |s, v| num::mul(&s, v));
    "List::Util::min" Val |_, a| extreme(a, |v, best| num::cmp(v, best) == Some(std::cmp::Ordering::Less));
    "List::Util::max" Val |_, a| extreme(a, |v, best| num::cmp(v, best) == Some(std::cmp::Ordering::Greater));
    "List::Util::minstr" Val |_, a| extreme(a, |v, best| v.to_pstr() < best.to_pstr());
    "List::Util::maxstr" Val |_, a| extreme(a, |v, best| v.to_pstr() > best.to_pstr());
    "List::Util::shuffle" List |_, a| shuffle(a);
    "List::Util::uniq" List |_, a| unique(a, objects::text);
    "List::Util::uniqstr" List |_, a| unique(a, objects::text);
    "List::Util::uniqnum" List |_, a| unique(a, |v| v.numify().to_pstr());
    "List::Util::uniqint" List |_, a| unique(a, |v| Sv::Int(v.to_int()).to_pstr());
    "List::Util::pairs" List |_, a| a.chunks(2).map(|p| Sv::list(vec![p[0].clone(), arg(p, 1)])).collect();
    "List::Util::unpairs" List |_, a| a.iter().flat_map(|p| [p.at(0), p.at(1)]).collect();
    "List::Util::pairkeys" List |_, a| a.chunks(2).map(|p| p[0].clone()).collect();
    "List::Util::pairvalues" List |_, a| a.chunks(2).map(|p| arg(p, 1)).collect();
    "List::Util::pairmap" List |et, a| pair_map(et, a, false);
    "List::Util::pairgrep" List |et, a| pair_map(et, a, true);
    "List::Util::head" List |_, a| slice(a, true);
    "List::Util::tail" List |_, a| slice(a, false);

    "Scalar::Util::blessed" Val |_, a| objects::class_of(&arg(a, 0)).into();
    "Scalar::Util::reftype" Val |_, a| if arg(a, 0).is_ref() { arg(a, 0).ref_type().into() } else { Sv::Undef };
    "Scalar::Util::refaddr" Val |_, a| if arg(a, 0).is_ref() { arg(a, 0).addr().into() } else { Sv::Undef };
    "Scalar::Util::looks_like_number" Val |_, a| Sv::bool(match arg(a, 0) {
        Sv::Undef => false,
        Sv::Str(s) => num::looks_like_number(&s),
        v => !v.is_ref(),
    });
    "Scalar::Util::dualvar" Val |_, a| arg(a, 1);
    "Scalar::Util::weaken" Val |_, _| Sv::Undef;
    "Scalar::Util::unweaken" Val |_, _| Sv::Undef;
    "Scalar::Util::isweak" Val |_, _| Sv::bool(false);
    "Scalar::Util::readonly" Val |_, _| Sv::bool(false);
    "Scalar::Util::openhandle" Val |_, a| {
        let open = objects::handle_of(&arg(a, 0)).and_then(|g| super::io::stream(&g)).is_some_and(|h| h.is_open());
        if open { arg(a, 0) } else { Sv::Undef }
    };

    "Time::Local::timegm_nocheck" Val |_, a| time::timegm(six(a)).unwrap_or_else(die);
    "Time::Local::timelocal_nocheck" Val |_, a| time::timelocal(six(a)).unwrap_or_else(die);
    "Time::Local::timegm_modern" Val |_, a| time::timegm(six(a)).unwrap_or_else(die);
    "Time::Local::timelocal_modern" Val |_, a| time::timelocal(six(a)).unwrap_or_else(die);
    "Time::Local::timegm_posix" Val |_, a| time::timegm(posix_year(a)).unwrap_or_else(die);
    "Time::Local::timelocal_posix" Val |_, a| time::timelocal(posix_year(a)).unwrap_or_else(die);
    "Time::HiRes::sleep" Val |_, a| sleep(number(a, 0));
    "Time::HiRes::usleep" Val |_, a| sleep(number(a, 0) / 1e6);
    "Time::HiRes::gettimeofday" List |_, _| {
        let t = time::now();
        vec![Sv::Int(t as i64), Sv::Int((t.fract() * 1e6) as i64)]
    };
    "Time::HiRes::tv_interval" Val |_, a| {
        let seconds = |v: Sv| v.at(0).to_num() + v.at(1).to_num() / 1e6;
        let end = if a.len() > 1 { seconds(arg(a, 1)) } else { time::now() };
        Sv::Num(end - seconds(arg(a, 0)))
    };

    "File::Basename::basename" Val |_, a| basename(a);
    "File::Basename::dirname" Val |_, a| dirname(&text(a, 0)).into();
    "File::Basename::fileparse" List |_, a| file_parse(a);
    "File::Glob::bsd_glob" List |_, a| glob::bsd_glob(&text(a, 0)).into_iter().map(Sv::Str).collect();
    "File::Spec::catfile" Val |_, a| join_path(&a[1.min(a.len())..]);
    "File::Spec::catdir" Val |_, a| join_path(&a[1.min(a.len())..]);
    "File::Spec::canonpath" Val |_, a| canonical(&text(a, 1)).into();
    "File::Spec::curdir" Val constant!(".");
    "File::Spec::updir" Val constant!("..");
    "File::Spec::rootdir" Val constant!("/");
    "File::Spec::devnull" Val constant!(if cfg!(windows) { "nul" } else { "/dev/null" });
    "File::Spec::tmpdir" Val |_, _| crate::engine::files::path_bytes(&std::env::temp_dir()).into();
    "File::Spec::file_name_is_absolute" Val |_, a| Sv::bool(is_absolute(&text(a, 1)));
    "File::Spec::rel2abs" Val |_, a| absolute(&text(a, 1), a.get(2));
    "File::Spec::splitdir" List |_, a| text(a, 1).split(|&c| c == b'/').map(Sv::from).collect();
    "File::Spec::splitpath" List |_, a| split_path(&text(a, 1));
    "File::Spec::Functions::catfile" Val |_, a| join_path(a);
    "File::Spec::Functions::catdir" Val |_, a| join_path(a);
    "File::Spec::Functions::canonpath" Val |_, a| canonical(&text(a, 0)).into();
    "File::Spec::Functions::curdir" Val constant!(".");
    "File::Spec::Functions::updir" Val constant!("..");
    "File::Spec::Functions::rootdir" Val constant!("/");
    "File::Spec::Functions::tmpdir" Val |_, _| crate::engine::files::path_bytes(&std::env::temp_dir()).into();
    "File::Spec::Functions::file_name_is_absolute" Val |_, a| Sv::bool(is_absolute(&text(a, 0)));
    "File::Spec::Functions::rel2abs" Val |_, a| absolute(&text(a, 0), a.get(1));
    "File::Spec::Functions::splitdir" List |_, a| text(a, 0).split(|&c| c == b'/').map(Sv::from).collect();
    "File::Spec::Functions::splitpath" List |_, a| split_path(&text(a, 0));

    "Cwd::cwd" Val |_, _| cwd();
    "Cwd::getcwd" Val |_, _| cwd();
    "Cwd::abs_path" Val |_, a| real_path(a);
    "Cwd::realpath" Val |_, a| real_path(a);

    "Encode::encode" Val |_, a| recode(&arg(a, 1), None, Some(&text(a, 0)));
    "Encode::decode" Val |_, a| recode(&arg(a, 1), Some(&text(a, 0)), None);
    "Encode::encode_utf8" Val |_, a| arg(a, 0);
    "Encode::decode_utf8" Val |_, a| arg(a, 0);
    "Encode::is_utf8" Val |_, _| Sv::bool(false);
    "Encode::_utf8_on" Val |_, _| Sv::Undef;
    "Encode::_utf8_off" Val |_, _| Sv::Undef;
    "Encode::from_to" Mut |_, a| {
        let v = recode(&arg(a, 0), Some(&text(a, 1)), Some(&text(a, 2)));
        let n = v.to_pstr().len();
        if let Some(x) = a.first_mut() {
            *x = v;
        }
        n.into()
    };

    "MIME::Base64::encode_base64" Val |_, a| {
        let eol = a.get(1).map_or("\n".into(), Sv::to_pstr);
        encode_base64(&text(a, 0), &eol).into()
    };
    "MIME::Base64::decode_base64" Val |_, a| decode_base64(&text(a, 0)).into();
    "Digest::MD5::md5" Val |_, a| md5(a).into();
    "Digest::MD5::md5_hex" Val |_, a| hex_text(&md5(a)).into();
    "Digest::MD5::md5_base64" Val |_, a| encode_base64(&md5(a), b"").trim_end_matches('=').into();
    "Digest::SHA::sha1" Val |_, a| sha1(a).into();
    "Digest::SHA::sha224" Val |_, a| sha224(a).into();
    "Digest::SHA::sha384" Val |_, a| sha384(a).into();
    "Digest::SHA::sha256" Val |_, a| sha256(a).into();
    "Digest::SHA::sha256_hex" Val |_, a| hex_text(&sha256(a)).into();
    "Digest::SHA::sha512" Val |_, a| sha512(a).into();
    "Digest::SHA::sha512_hex" Val |_, a| hex_text(&sha512(a)).into();

    "Data::Dumper::Dumper" Val super::dumper::dump;
    "Data::Dumper::_dump" List |et, a| super::dumper::dump_object(et, &arg(a, 0));
    "Carp::croak" Val |_, a| die(with_position(a));
    "Carp::confess" Val |_, a| die(with_position(a));
    "Carp::carp" Val |_, a| { super::warn(with_newline(with_position(a))); Sv::Int(1) };
    "Carp::cluck" Val |_, a| { super::warn(with_newline(with_position(a))); Sv::Int(1) };
    "Storable::dclone" Val |_, a| arg(a, 0).deep_clone();
    "Sys::Hostname::hostname" Val |_, _| hostname();
    "Symbol::gensym" Val |_, _| Sv::new_ref(Sv::Glob(symtab::numbered()));
    "FileHandle::new" Val open_file;
    "IO::File::new" Val open_file;
    "Text::ParseWords::shellwords" List |_, a| words(&Sv::join(" ", a));

    "Math::Trig::pi" Val constant!(std::f64::consts::PI);
    "Math::Trig::pi2" Val constant!(2.0 * std::f64::consts::PI);
    "Math::Trig::pip2" Val constant!(std::f64::consts::FRAC_PI_2);
    "Math::Trig::tan" Val math!(f64::tan);
    "Math::Trig::sec" Val math!(|x| 1.0 / x.cos());
    "Math::Trig::asin" Val math!(f64::asin);
    "Math::Trig::acos" Val math!(f64::acos);
    "Math::Trig::atan" Val math!(f64::atan);
    "Math::Trig::sinh" Val math!(f64::sinh);
    "Math::Trig::cosh" Val math!(f64::cosh);
    "Math::Trig::tanh" Val math!(f64::tanh);
    // (these return an angle within one turn)
    "Math::Trig::deg2rad" Val math!(|x| (x % 360.0) * (std::f64::consts::PI / 180.0));
    "Math::Trig::rad2deg" Val math!(|x| (x % (2.0 * std::f64::consts::PI)) * (180.0 / std::f64::consts::PI));
    "Math::Trig::great_circle_distance" Val |_, a| {
        // (the angles are longitude, and 90 degrees minus latitude)
        let (t0, p0, t1, p1) = (number(a, 0), number(a, 1), number(a, 2), number(a, 3));
        let radius = if a.len() > 4 { number(a, 4) } else { 1.0 };
        let (lat0, lat1) = (std::f64::consts::FRAC_PI_2 - p0, std::f64::consts::FRAC_PI_2 - p1);
        whole(radius * (lat0.cos() * lat1.cos() * (t0 - t1).cos() + lat0.sin() * lat1.sin()).clamp(-1.0, 1.0).acos())
    };

    "Fcntl::SEEK_SET" Val constant!(0i64);
    "Fcntl::SEEK_CUR" Val constant!(1i64);
    "Fcntl::SEEK_END" Val constant!(2i64);
    "Fcntl::LOCK_SH" Val constant!(1i64);
    "Fcntl::LOCK_EX" Val constant!(2i64);
    "Fcntl::LOCK_NB" Val constant!(4i64);
    "Fcntl::LOCK_UN" Val constant!(8i64);
    "Exporter::import" Val |_, _| Sv::Undef;
}

fn six(a: &[Sv]) -> [Sv; 6] {
    std::array::from_fn(|i| arg(a, i))
}

/// The arguments of `timegm_posix`: years count from 1900.
fn posix_year(a: &[Sv]) -> [Sv; 6] {
    let mut t = six(a);
    t[5] = Sv::Int(t[5].to_int() + 1900);
    t
}

fn sleep(seconds: f64) -> Sv {
    if seconds > 0.0 && seconds < 1e9 {
        std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
    }
    Sv::Num(seconds)
}

/// `mktime($sec, $min, $hour, $mday, $mon, $year)`: values may be out of range.
fn mktime(a: &[Sv]) -> Sv {
    let n = |i: usize| a.get(i).map_or(0, Sv::to_int);
    let start = time::timelocal([0, 0, 0, 1, 0, 1900 + n(5) + n(4).div_euclid(12)]);
    let Ok(start) = start else { return Sv::Undef };
    let month = n(4).rem_euclid(12);
    // noon isn't affected by daylight saving time
    let days = time::timegm([0, 0, 0, 1, month, 1900 + n(5) + n(4).div_euclid(12)]);
    let first = time::timegm([0, 0, 0, 1, 0, 1900 + n(5) + n(4).div_euclid(12)]);
    let (Ok(days), Ok(first)) = (days, first) else { return Sv::Undef };
    let days = (days.to_int() - first.to_int()) / 86400 + n(3) - 1;
    let guess = start.to_int() + days * 86400 + n(2) * 3600 + n(1) * 60 + n(0);
    let hours = |t: i64| time::localtime(t);
    let (want, have) = ((n(2) * 3600 + n(1) * 60 + n(0)).rem_euclid(86400), hours(guess));
    let mut diff = want - (have.hour * 3600 + have.min * 60 + have.sec);
    if diff > 43200 {
        diff -= 86400;
    } else if diff < -43200 {
        diff += 86400;
    }
    Sv::Int(guess + diff)
}

/// `strtol($text, $base)`: the number, and how many characters are left.
fn strtol(a: &[Sv]) -> Vec<Sv> {
    let s = text(a, 0);
    let mut base = a.get(1).map_or(10, Sv::to_int);
    let mut t = s.trim_ascii_start();
    let negative = t.starts_with(b"-");
    if t.starts_with(b"-") || t.starts_with(b"+") {
        t = &t[1..];
    }
    let hex = t.len() > 2 && t[0] == b'0' && t[1] | 0x20 == b'x';
    if (base == 0 || base == 16) && hex {
        base = 16;
        t = &t[2..];
    } else if base == 0 {
        base = if t.starts_with(b"0") { 8 } else { 10 };
    }
    let base = base.clamp(2, 36);
    let mut n = 0i64;
    let mut used = 0;
    for &c in t {
        let Some(d) = (c as char).to_digit(base as u32) else { break };
        n = n.saturating_mul(base).saturating_add(d.into());
        used += 1;
    }
    vec![Sv::Int(if negative { -n } else { n }), (t.len() - used).into()]
}

/// `strtod($text)`: the number, and how many characters are left.
fn strtod(a: &[Sv]) -> Vec<Sv> {
    let s = text(a, 0);
    let t = s.trim_ascii_start();
    let end = (0..=t.len()).rev().find(|&n| n > 0 && num::looks_like_number(&t[..n]) && !t[n - 1].is_ascii_whitespace());
    let n = end.unwrap_or(0);
    vec![num::parse_num(&t[..n]), (t.len() - n).into()]
}

// ---- List::Util

/// The function that was given as the first argument, and the list.
fn code_and_list(a: &[Sv]) -> Option<(CodeRef, &[Sv])> {
    let (f, list) = a.split_first()?;
    match f {
        Sv::Code(c) => Some((c.clone(), list)),
        _ => None,
    }
}

/// Call a function with `$_` set to each item until `f` returns something.
fn find<T>(et: &mut ExifTool, a: &[Sv], f: impl Fn(&Sv, bool) -> Option<T>) -> Option<T> {
    let (code, list) = code_and_list(a)?;
    let topic = symtab::topic();
    let old = topic.swap_scalar(None);
    let mut result = None;
    for v in list {
        topic.swap_scalar(Some(Rc::new(std::cell::RefCell::new(v.clone()))));
        match et.call_code(&code, &mut []) {
            Ok(r) => result = f(v, r.truthy()),
            Err(e) => {
                die(e);
                break;
            }
        }
        if result.is_some() {
            break;
        }
    }
    topic.swap_scalar(old);
    result
}

/// Run something with values for `$a` and `$b` in the package of a subroutine.
fn with_pair(et: &mut ExifTool, code: &CodeRef, a: Sv, b: Sv, list: bool) -> Vec<Sv> {
    let package = match code {
        CodeRef::Perl(s) => s.package(),
        _ => "main".into(),
    };
    let vars = ["a", "b"].map(|n| symtab::glob(format!("{package}::{n}").as_bytes()));
    let old = [(&vars[0], a), (&vars[1], b)].map(|(g, v)| g.swap_scalar(Some(Rc::new(std::cell::RefCell::new(v)))));
    let r = if list { et.call_code_list(code, &mut []) } else { et.call_code(code, &mut []).map(|v| vec![v]) };
    for (g, v) in vars.iter().zip(old) {
        g.swap_scalar(v);
    }
    r.unwrap_or_else(|e| {
        die(e);
        Vec::new()
    })
}

fn reduce(et: &mut ExifTool, a: &[Sv]) -> Sv {
    reductions(et, a).pop().unwrap_or_default()
}

/// The first item, and all intermediate results of `reduce`
fn reductions(et: &mut ExifTool, a: &[Sv]) -> Vec<Sv> {
    let Some((code, list)) = code_and_list(a) else { return Vec::new() };
    let mut items = list.iter();
    let mut results: Vec<Sv> = items.next().cloned().into_iter().collect();
    for v in items {
        let last = results.last().cloned().unwrap_or_default();
        results.push(with_pair(et, &code, last, v.clone(), false).pop().unwrap_or_default());
    }
    results
}

fn pair_map(et: &mut ExifTool, a: &[Sv], grep: bool) -> Vec<Sv> {
    let Some((code, list)) = code_and_list(a) else { return Vec::new() };
    let mut out = Vec::new();
    for p in list.chunks(2) {
        let r = with_pair(et, &code, p[0].clone(), arg(p, 1), !grep);
        if !grep {
            out.extend(r);
        } else if r.last().is_some_and(Sv::truthy) {
            out.extend([p[0].clone(), arg(p, 1)]);
        }
    }
    out
}

fn extreme(a: &[Sv], better: impl Fn(&Sv, &Sv) -> bool) -> Sv {
    let mut items = a.iter();
    let Some(mut best) = items.next() else { return Sv::Undef };
    for v in items {
        if better(v, best) {
            best = v;
        }
    }
    best.clone()
}

fn shuffle(a: &[Sv]) -> Vec<Sv> {
    let mut v = a.to_vec();
    for i in (1..v.len()).rev() {
        v.swap(i, (super::interp::random() * (i + 1) as f64) as usize);
    }
    v
}

fn unique(a: &[Sv], key: impl Fn(&Sv) -> PStr) -> Vec<Sv> {
    let mut seen = rustc_hash::FxHashSet::default();
    a.iter().filter(|v| seen.insert(key(v))).cloned().collect()
}

fn slice(a: &[Sv], head: bool) -> Vec<Sv> {
    let Some((n, list)) = a.split_first() else { return Vec::new() };
    let (n, len) = (n.to_int(), list.len() as i64);
    let n = if n < 0 { (len + n).max(0) } else { n.min(len) } as usize;
    if head { list[..n].to_vec() } else { list[list.len() - n..].to_vec() }
}

// ---- file names

fn is_absolute(s: &[u8]) -> bool {
    s.starts_with(b"/") || cfg!(windows) && (s.starts_with(b"\\") || s.get(1) == Some(&b':'))
}

fn strip_slashes(s: &[u8]) -> &[u8] {
    let n = s.iter().rposition(|&c| c != b'/').map_or(0, |i| i + 1);
    if n == 0 && !s.is_empty() { &s[..1] } else { &s[..n] }
}

fn dirname(s: &[u8]) -> PStr {
    let s = strip_slashes(s);
    match s.iter().rposition(|&c| c == b'/') {
        Some(0) => "/".into(),
        Some(i) => strip_slashes(&s[..i]).into(),
        None => ".".into(),
    }
}

/// `basename($path, @suffixes)`: suffixes are taken literally.
fn basename(a: &[Sv]) -> Sv {
    let path = text(a, 0);
    let s = strip_slashes(&path);
    let name = s.iter().rposition(|&c| c == b'/').filter(|_| s.len() > 1).map_or(s, |i| &s[i + 1..]);
    for suffix in a.iter().skip(1).map(Sv::to_pstr) {
        if let Some(n) = name.strip_suffix(&suffix[..]).filter(|n| !n.is_empty()) {
            return n.into();
        }
    }
    name.into()
}

/// `fileparse($path, @suffixes)`: name, directory and suffix. Suffixes are regular expressions.
fn file_parse(a: &[Sv]) -> Vec<Sv> {
    let path = text(a, 0);
    let i = path.iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1);
    let dir: PStr = if i == 0 { "./".into() } else { path.slice(..i) };
    let mut name = path.slice(i..);
    let mut tail = Vec::new();
    for suffix in &a[1.min(a.len())..] {
        let src = match suffix {
            Sv::Regex(r) => r.to_pstr(),
            v => v.to_pstr(),
        };
        let re = [b"(?:", &src[..], b")$"].concat();
        if let Ok(r) = super::regex::Regex::cached(&re, "s") {
            if let Some(start) = r.captures(&name).map(|c| c.start()) {
                tail = [&name[start..], &tail[..]].concat();
                name = name.slice(..start);
            }
        }
    }
    if a.len() > 1 { vec![name.into(), dir.into(), tail.into()] } else { vec![name.into(), dir.into(), Sv::str("")] }
}

/// Remove what has no effect from a path.
fn canonical(path: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    if path.starts_with(b"/") {
        out.push(b'/');
    }
    let mut parts = path.split(|&c| c == b'/').filter(|p| !p.is_empty() && *p != b".").peekable();
    if out == b"/" {
        while parts.next_if(|p| *p == b"..").is_some() {}
    }
    for (i, p) in parts.enumerate() {
        if i > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(p);
    }
    if out.is_empty() && !path.is_empty() {
        out.push(b'.');
    }
    out
}

fn join_path(a: &[Sv]) -> Sv {
    if a.is_empty() {
        return Sv::str("");
    }
    // (an empty first part stands for the root)
    let joined = Sv::join("/", a);
    canonical(&joined).into()
}

fn split_path(path: &[u8]) -> Vec<Sv> {
    let i = path.iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1);
    vec![Sv::str(""), path[..i].into(), path[i..].into()]
}

fn cwd() -> Sv {
    match std::env::current_dir() {
        Ok(p) => crate::engine::files::path_bytes(&p).into(),
        Err(_) => Sv::Undef,
    }
}

fn absolute(path: &PStr, base: Option<&Sv>) -> Sv {
    if is_absolute(path) {
        return canonical(path).into();
    }
    let base = base.cloned().and_then(Sv::defined).unwrap_or_else(cwd).to_pstr();
    canonical(&[&base[..], b"/", path].concat()).into()
}

fn real_path(a: &[Sv]) -> Sv {
    let name = if a.is_empty() { PStr::from(".") } else { text(a, 0) };
    match crate::engine::files::real_path(&name) {
        Some(p) => p.into(),
        None => {
            super::io::set_error(&std::io::Error::last_os_error());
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

/// `IO::File->new($file, $mode)`
fn open_file(_: &mut ExifTool, a: &[Sv]) -> Sv {
    let g = symtab::numbered();
    if a.len() > 1 {
        let mode = match a.get(2).map(Sv::to_text).as_deref() {
            Some("w" | ">") => ">",
            Some("a" | ">>") => ">>",
            Some("r+" | "+<") => "+<",
            Some("w+" | "+>") => "+>",
            _ => "<",
        };
        match super::io::FileHandle::open(mode, &[arg(a, 1)]) {
            Some(h) => g.set_io(Some(h)),
            None => return Sv::Undef,
        }
    }
    Sv::new_ref(Sv::Glob(g))
}

/// Words separated by white space, which may be quoted.
fn words(s: &[u8]) -> Vec<Sv> {
    let mut out: Vec<Sv> = Vec::new();
    let mut word: Option<Vec<u8>> = None;
    let mut quote = 0;
    let mut chars = s.iter().copied();
    while let Some(c) = chars.next() {
        if c == b'\\' && quote != b'\'' {
            word.get_or_insert_default().extend(chars.next());
        } else if quote != 0 && c == quote {
            quote = 0;
        } else if quote == 0 && matches!(c, b'"' | b'\'') {
            quote = c;
            word.get_or_insert_default();
        } else if quote == 0 && c.is_ascii_whitespace() {
            out.extend(word.take().map(Sv::from));
        } else {
            word.get_or_insert_default().push(c);
        }
    }
    out.extend(word.map(Sv::from));
    out
}

// ---- character sets and encodings

/// Convert text between character sets. Strings of Perl characters are UTF-8 here, which is what
/// `None` stands for.
fn recode(v: &Sv, from: Option<&PStr>, to: Option<&PStr>) -> Sv {
    if v.is_undef() {
        return Sv::Undef;
    }
    let charset = |n: Option<&PStr>| -> Option<Option<&'static str>> {
        let Some(n) = n else { return Some(None) };
        let name: String = n.to_text().to_ascii_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
        Some(match &name[..] {
            "utf8" | "utf8strict" | "ascii" | "usascii" => None,
            "latin1" | "iso88591" | "cp1252" | "windows1252" => Some("Latin"),
            "latin2" | "iso88592" | "cp1250" | "windows1250" => Some("Latin2"),
            "cp1251" | "windows1251" => Some("Cyrillic"),
            "cp1253" | "windows1253" => Some("Greek"),
            "cp1254" | "windows1254" => Some("Turkish"),
            "cp1255" | "windows1255" => Some("Hebrew"),
            "cp1256" | "windows1256" => Some("Arabic"),
            "cp1257" | "windows1257" => Some("Baltic"),
            "cp1258" | "windows1258" => Some("Vietnam"),
            "cp874" => Some("Thai"),
            "macroman" => Some("MacRoman"),
            "shiftjis" | "sjis" | "cp932" => Some("ShiftJIS"),
            "utf16" | "utf16be" | "utf16le" | "ucs2" | "ucs2be" | "ucs2le" => Some("UTF16"),
            _ => return None,
        })
    };
    let (Some(source), Some(target)) = (charset(from), charset(to)) else {
        let name = if charset(from).is_none() { from } else { to };
        let name = name.cloned().unwrap_or_default();
        return die(format!("Unknown encoding '{name}'").into());
    };
    // the byte order is part of the name, or big-endian
    let order = |n: Option<&PStr>| {
        let little = n.is_some_and(|n| n.to_ascii_lowercase().ends_with(b"le"));
        if little { Order::Little } else { Order::Big }
    };
    charset::convert(&v.to_pstr(), source.unwrap_or("UTF8"), order(from), target.unwrap_or("UTF8"), order(to)).into()
}

/// Base64 with lines of 76 characters.
pub(super) fn encode_base64(data: &[u8], eol: &[u8]) -> String {
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(data.len() * 4 / 3 + 4);
    for line in data.chunks(57) {
        for c in line.chunks(3) {
            let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
            for i in 0..4 {
                out.push(if i <= c.len() { CHARS[(n >> (18 - 6 * i)) as usize & 63] } else { b'=' });
            }
        }
        out.extend_from_slice(eol);
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Decode Base64, ignoring other characters.
fn decode_base64(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut n, mut bits) = (0u32, 0);
    for &c in s {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        n = n << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    out
}

fn md5(a: &[Sv]) -> Vec<u8> {
    use md5::Digest;
    md5::Md5::digest(Sv::join("", a)).to_vec()
}

fn sha256(a: &[Sv]) -> Vec<u8> {
    use sha2::Digest;
    sha2::Sha256::digest(Sv::join("", a)).to_vec()
}

/// SHA-1 (RFC 3174)
fn sha1(a: &[Sv]) -> Vec<u8> {
    let mut data = Sv::join("", a).into_vec();
    let bits = data.len() as u64 * 8;
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend(bits.to_be_bytes());
    let mut state = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];
    for block in data.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (w, b) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *w = b.iter().fold(0, |n, &b| n << 8 | u32::from(b));
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (i, w) in w.iter().enumerate() {
            let (f, k) = match i {
                0..20 => (b & c | !b & d, 0x5a82_7999),
                20..40 => (b ^ c ^ d, 0x6ed9_eba1),
                40..60 => (b & c | b & d | c & d, 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d, e]) {
            *s = s.wrapping_add(v);
        }
    }
    state.iter().flat_map(|s| s.to_be_bytes()).collect()
}

fn sha224(a: &[Sv]) -> Vec<u8> {
    use sha2::Digest;
    sha2::Sha224::digest(Sv::join("", a)).to_vec()
}

fn sha384(a: &[Sv]) -> Vec<u8> {
    use sha2::Digest;
    sha2::Sha384::digest(Sv::join("", a)).to_vec()
}

fn sha512(a: &[Sv]) -> Vec<u8> {
    use sha2::Digest;
    sha2::Sha512::digest(Sv::join("", a)).to_vec()
}

fn hex_text(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// The message of `croak`. The position is added by the interpreter.
fn with_position(a: &[Sv]) -> PStr {
    let s = Sv::join("", a);
    if s.is_empty() { "Died".into() } else { s }
}

fn with_newline(s: PStr) -> PStr {
    if s.ends_with(b"\n") { s } else { [&s[..], b"\n"].concat().into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(name: &str, args: &[Sv]) -> String {
        let mut et = ExifTool::new();
        let code = symtab::glob(name.as_bytes()).code();
        let r = et.call_code_list(&code, &mut args.to_vec()).unwrap();
        r.iter().map(Sv::to_text).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn library_functions() {
        let s = |t: &str| Sv::str(t);
        assert_eq!(run("POSIX::floor", &[Sv::Num(-1.5)]), "-2");
        assert_eq!(run("POSIX::strtol", &[s("0x1fz"), Sv::Int(0)]), "31|1");
        assert_eq!(run("POSIX::strtod", &[s("1.5e3abc")]), "1500|3");
        assert_eq!(run("List::Util::max", &[Sv::Int(3), s("10"), Sv::Num(2.5)]), "10");
        assert_eq!(run("List::Util::sum", &[]), "");
        assert_eq!(run("List::Util::uniq", &[s("a"), s("b"), s("a")]), "a|b");
        assert_eq!(run("File::Basename::basename", &[s("/a/b.txt/"), s(".txt")]), "b");
        assert_eq!(run("File::Basename::dirname", &[s("a/b/")]), "a");
        assert_eq!(run("File::Spec::catfile", &[s("File::Spec"), s("a/"), s("./b"), s("c")]), "a/b/c");
        assert_eq!(run("MIME::Base64::encode_base64", &[s("hello"), s("")]), "aGVsbG8=");
        assert_eq!(run("MIME::Base64::decode_base64", &[s("aGVs\nbG8=")]), "hello");
        assert_eq!(run("Digest::MD5::md5_hex", &[s("a")]), "0cc175b9c0f1b6a831c399e269772661");
        assert_eq!(run("Text::ParseWords::shellwords", &[s("a 'b c' d\\ e \"f\"")]), "a|b c|d e|f");
    }

    #[test]
    fn known_modules() {
        assert!(is_known("POSIX") && is_known("Time/Local.pm") && is_known("Image::ExifTool"));
        assert!(is_known("Image::ExifTool::Canon") && is_known("Image/ExifTool/Shift.pl"));
        assert!(!is_known("Image::ExifTool::NoSuchModule") && !is_known("Foo::Bar"));
    }
}
