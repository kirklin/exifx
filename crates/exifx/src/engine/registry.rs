// SPDX-License-Identifier: GPL-3.0-or-later
//! Lookup of subroutines by their Perl name.
//!
//! Tag tables refer to their processing functions by name, and expressions call
//! helper functions by name. Each module lists the functions that can be reached
//! this way in its `SUBS` table; everything else is called directly.

use super::dirinfo::DirInfo;
use super::table::Table;
use super::tag::TagRef;
use super::ExifTool;
use crate::pdata;
use crate::perl::{eval, CodeRef, NativeFn, PStr, Sv};
use rustc_hash::FxHashMap;
use std::sync::OnceLock;

/// Function called from an expression with its arguments (`@_`).
pub type ValFn = fn(&mut ExifTool, &[Sv]) -> Sv;
/// Function that returns a list.
pub type ListFn = fn(&mut ExifTool, &[Sv]) -> Vec<Sv>;
/// Function that changes its arguments (elements of `@_` are aliases in Perl).
pub type MutFn = fn(&mut ExifTool, &mut [Sv]) -> Sv;
/// `PROCESS_PROC`: returns 1 on success, 0 on failure. The table is [`Table::none`] when the
/// function is called to process a file (the file is in `raf` of the [`DirInfo`]).
pub type ProcessFn = fn(&mut ExifTool, &mut DirInfo, Table) -> i64;
/// `WRITE_PROC`: returns the new directory data, or `None` for no change.
pub type WriteFn = fn(&mut ExifTool, &mut DirInfo, Table) -> Option<PStr>;
/// `CHECK_PROC`: may change the value; returns an error message if it is invalid.
pub type CheckFn = fn(&mut ExifTool, &TagRef, &mut Sv) -> Option<PStr>;
/// `LANG_INFO`: definition of a tag for another language.
pub type LangFn = fn(&mut ExifTool, &TagRef, &[u8]) -> Option<TagRef>;
/// `INIT_TABLE`
pub type InitFn = fn(Table);

#[derive(Clone, Copy)]
pub enum SubFn {
    Val(ValFn),
    List(ListFn),
    /// Function whose result depends on the context: in scalar context, and in list context.
    Ctx((ValFn, ListFn)),
    Mut(MutFn),
    Process(ProcessFn),
    Write(WriteFn),
    /// One subroutine that is both `PROCESS_PROC` and `WRITE_PROC` of a table.
    Both((ProcessFn, WriteFn)),
    Check(CheckFn),
    Lang(LangFn),
    Init(InitFn),
    /// Function of one of Perl's modules that needs the interpreter.
    Native(NativeFn),
    /// Same for one that changes its arguments.
    Args(NativeFn),
}

/// A subroutine that can be found by its Perl name.
pub struct SubDef {
    /// Full Perl name: "Image::ExifTool::Exif::ProcessExif".
    pub name: &'static str,
    pub f: SubFn,
}

impl SubDef {
    /// Is it declared, if code already has a reference to it? (Functions of Perl's modules get their names when the
    /// module is loaded.)
    pub fn is_declared(&self) -> bool {
        !self.name.starts_with("Image::") || is_declared(self.name)
    }

    /// Is it defined, if code already has a reference to it?
    pub fn is_defined(&self) -> bool {
        !self.name.starts_with("Image::") || is_defined(self.name)
    }

    pub const fn new(name: &'static str, f: SubFn) -> SubDef {
        SubDef { name, f }
    }
}

/// Declare the `SUBS` table of a module:
///
/// ```ignore
/// subs! { "Image::ExifTool::Sony" =>
///     Process ProcessSRF = process_srf;
///     Both ProcessMoreInfo = (process_more_info, write_more_info);
///     Val ConvLensSpec = |_, a| conv_lens_spec(&a[0]);
/// }
/// ```
#[macro_export]
macro_rules! subs {
    ($pkg:literal => $( $kind:ident $name:ident = $f:expr; )*) => {
        /// Functions of this module that can be found by their Perl name.
        pub static SUBS: &[$crate::engine::registry::SubDef] = &[
            $( $crate::engine::registry::SubDef::new(
                concat!($pkg, "::", stringify!($name)),
                $crate::engine::registry::SubFn::$kind($f),
            ), )*
        ];
    };
}

fn index() -> &'static FxHashMap<&'static str, &'static SubDef> {
    static INDEX: OnceLock<FxHashMap<&'static str, &'static SubDef>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut m = FxHashMap::default();
        for list in crate::all_subs() {
            for d in *list {
                m.insert(d.name, d);
            }
        }
        m
    })
}

/// Native implementation of a subroutine.
pub fn find_sub(name: &str) -> Option<&'static SubDef> {
    index().get(name).copied()
}

/// The names of the native subroutines of a package, without the package.
pub fn names_in(package: &str) -> Vec<&'static str> {
    let of_package = |name: &&'static str| name.rsplit_once("::").filter(|n| n.0 == package).map(|n| n.1);
    index().keys().filter_map(of_package).filter(|n| is_declared(&format!("{package}::{n}"))).collect()
}

/// Subroutines in files that are loaded when one of them is called: file, package, names. The
/// second list has those that aren't declared in the module. Until the file is loaded, they have no
/// prototype and can't be called without parentheses.
///
/// @perl Image::ExifTool::DoAutoLoad, Image::ExifTool::AUTOLOAD
static AUTOLOADED: &[(&str, &str, &str, &str)] = &[
    (
        "Writer.pl",
        "",
        "AddNewTrailers AddUserDefinedTags CheckBinaryData CopyBlock CopyFileAttrs CountNewValues DumpTrailer \
         DumpUnknownTrailer EncodeBits Get64s Get64u GetAllGroups GetAllTags GetDeleteGroups GetExtended \
         GetFixed64s GetGeolocateTags GetLangInfo GetNewFileName GetNewGroups GetNewTagInfoHash GetNewTagInfoList \
         GetNewValue GetNewValues GetWritableTags HexDump ImageDataHash InsertTagValues InverseDateTime IsRawType \
         IsSameFile IsWritable LoadAllTables MakeTiffHeader NewGUID NewUUID PackUTF8 Rationalize Rename \
         RestoreNewValues SaveNewValues Set64s Set64u SetAlternateFile SetFileModifyDate SetFileName SetFileTime \
         SetNewValue SetNewValuesFromFile SetPreferredByteOrder SetSystemTags Tell TimeNow Unlink UnpackUTF8 \
         VerboseInfo VerboseValue Write WriteBinaryData WriteDirectory WriteInfo WriteTIFF WriteTrailerBuffer \
         WriteValue",
        "AssembleRational CheckImage CheckValue ConvInv CopyImageData DateFmt GetAddDirHash GetNewValueHash \
         GetWriteGroup GetWriteGroup1 InitWriteDirs IsOverwriting LastInList NextFreeTagKey NoDups PushValue \
         RemoveNewValueHash RemoveNewValuesForGroup ReverseLookup Sanitize Set16s Set32s SetDouble SetFixed16s \
         SetFixed16u SetFixed32s SetFixed32u SetFloat SetRational32s SetRational32u SetRational64s SetRational64u \
         SetTags WriteJPEG WriteMultiSegment WriteMultiXMP",
    ),
    ("Shift.pl", "", "", "CheckShift DaysInMonth ShiftTime"),
    ("WriteCanonRaw.pl", "CanonRaw", "CheckCanonRaw WriteCRW WriteCanonRaw", "WriteCR2"),
    (
        "WriteExif.pl",
        "Exif",
        "CheckExif ConvertLensInfo EncodeExifText InverseOffsetTime ProcessTiffIFD WriteExif",
        "GetCFAPattern",
    ),
    (
        "WriteIPTC.pl",
        "IPTC",
        "CheckIPTC PrintInvCodedCharset WriteIPTC",
        "ConvertPictureNumber InvConvertPictureNumber InverseDateOrTime IptcDate IptcTime",
    ),
    ("WritePDF.pl", "PDF", "CheckPDF", "WritePDF WritePDFValue"),
    ("WritePNG.pl", "PNG", "CalculateCRC HexEncode", ""),
    ("WritePhotoshop.pl", "Photoshop", "WritePhotoshop", ""),
    ("WritePostScript.pl", "PostScript", "WritePS", ""),
    (
        "WriteQuickTime.pl",
        "QuickTime",
        "CheckQTValue ConvInvISO6709 GetLangInfo PrintInvGPSCoordinates WriteKeys WriteMOV WriteNextbase \
         WriteQuickTime",
        "",
    ),
    ("WriteRIFF.pl", "RIFF", "WriteRIFF", ""),
    ("WriteXMP.pl", "XMP", "CheckXMP EncodeBase64 FormatXMPDate WriteGSpherical WriteXMP", "ProcessGSpherical"),
];

/// The file that has to be loaded for a subroutine, and whether it is declared before.
fn autoloaded(name: &str) -> Option<(&'static str, bool)> {
    // (package and name; this is needed for each call of a function)
    type Files = FxHashMap<(&'static str, &'static str), (&'static str, bool)>;
    static FILES: OnceLock<Files> = OnceLock::new();
    let files = FILES.get_or_init(|| {
        let mut files = Files::default();
        for (file, package, declared, others) in AUTOLOADED {
            for (names, is_declared) in [(declared, true), (others, false)] {
                for name in names.split_ascii_whitespace() {
                    files.entry((*package, name)).or_insert((*file, is_declared));
                }
            }
        }
        files
    });
    let name = name.strip_prefix("Image::ExifTool::")?;
    files.get(&name.rsplit_once("::").unwrap_or(("", name))).copied()
}

/// Is this a function of XMPStruct.pl, which hasn't been loaded yet? (Everything in ExifTool that needs
/// one of its functions loads this file itself.)
fn is_struct_missing(name: &str) -> bool {
    let is_in_file = |n: &str| matches!(n, "EscapeJSON" | "InflateStruct" | "SerializeStruct");
    name.strip_prefix("Image::ExifTool::XMP::").is_some_and(is_in_file)
        && !super::table::is_loaded(crate::formats::xmp_struct::FILE)
}

/// Load the file with a subroutine before it is called. False if ExifTool doesn't find it.
pub fn load_file_of(name: &str) -> bool {
    let Some((file, _)) = autoloaded(name) else {
        let is_missing = is_struct_missing(name);
        if is_missing {
            super::table::require("Image/ExifTool/WriteXMP.pl"); // (where ExifTool looks for it)
        }
        return !is_missing;
    };
    // (ExifTool expects only one subroutine in this file)
    let is_found = file != "Shift.pl"
        || name == "Image::ExifTool::ShiftTime"
        || super::table::is_loaded("Image/ExifTool/Shift.pl");
    super::table::require(&format!("Image/ExifTool/{}", if is_found { file } else { "Writer.pl" }));
    is_found
}

/// Is a subroutine declared, or defined in a file that has been loaded? Only then can it be called
/// without parentheses.
pub fn is_declared(name: &str) -> bool {
    super::table::is_sub_loaded(name)
        && !is_struct_missing(name)
        && match autoloaded(name) {
            Some((file, false)) => super::table::is_loaded(&format!("Image/ExifTool/{file}")),
            _ => true,
        }
}

/// Is a subroutine defined in a file that has been loaded (`defined &x`)?
pub fn is_defined(name: &str) -> bool {
    super::table::is_sub_loaded(name)
        && !is_struct_missing(name)
        && autoloaded(name).is_none_or(|(file, _)| super::table::is_loaded(&format!("Image/ExifTool/{file}")))
}

/// Code reference for a subroutine by its full Perl name. Subroutines defined in
/// configuration files are found as well.
pub fn find_code(name: &str) -> CodeRef {
    if let Some(d) = find_sub(name) {
        return CodeRef::Native(d);
    }
    match eval::find_perl_sub(name) {
        Some(s) => CodeRef::Perl(s),
        None => CodeRef::Missing(std::rc::Rc::new(name.into())),
    }
}

/// Call a function with the directory in the arguments of a `PROCESS_PROC` or `WRITE_PROC` that is
/// called from an expression: `ProcessGPSLog($self, { DataPt => \$val }, $tagTablePtr)`
fn with_dir<R>(args: &[Sv], f: impl FnOnce(&mut DirInfo, Table) -> R) -> R {
    let hash = args.get(1);
    let mut dir = hash.map(DirInfo::from_sv).unwrap_or_default();
    let result = f(&mut dir, table_arg(args));
    if let Some(v) = hash {
        dir.write_back(v);
    }
    result
}

/// The table in these arguments, which may be missing.
fn table_arg(args: &[Sv]) -> Table {
    match args.get(2) {
        Some(Sv::Table(t)) => *t,
        _ => Table::none(),
    }
}

/// Names of all native subroutines.
pub fn sub_names() -> Vec<&'static str> {
    let mut v: Vec<_> = index().keys().copied().collect();
    v.sort_unstable();
    v
}

/// `&{$$table{INIT_TABLE}}($table)`: change a table when it is loaded.
pub(crate) fn call_init_table(c: &CodeRef, t: Table) {
    match c {
        CodeRef::Native(SubDef { f: SubFn::Init(f), .. }) => f(t),
        // (a table of a configuration file, whose code gets nothing but the table)
        CodeRef::Perl(sub) => {
            if let Err(message) = eval::call_sub(&mut ExifTool::without_tables(), sub, &mut [Sv::Table(t)]) {
                crate::perl::die_uncaught(message);
            }
        }
        _ => {}
    }
}

/// `&$writeProc()`: a call without arguments only loads the file with the code to write a table
/// ("WriteExif.pl"), which may change the table. False if its tags can't be written.
///
/// @perl Image::ExifTool::DoAutoLoad, Image::ExifTool::AUTOLOAD
pub fn load_writer(c: &CodeRef) -> bool {
    let name = c.name();
    // "Image::ExifTool::MODULE::FUNCTION" is in WriteMODULE.pl unless the module has it
    if let [_, _, module, _] = name.split("::").collect::<Vec<_>>()[..] {
        let file = format!("Write{module}.pl");
        if pdata!("module/package").contains(&file) {
            super::table::require(&format!("Image/ExifTool/{file}"));
        }
    }
    // (this function expects its arguments)
    name != "Image::ExifTool::Kodak::WriteKodakIFD"
}

/// Code that Perl modules run when they are loaded, other than defining tables.
pub(crate) fn on_load(file: &str) {
    match file {
        "Geolocation.pm" => crate::formats::geolocation::on_load(),
        "Validate.pm" => crate::formats::validate::on_load(),
        "WriteQuickTime.pl" => crate::write::quicktime::on_load(),
        _ => {}
    }
}

impl ExifTool {
    fn missing(&mut self, c: &CodeRef) {
        self.warn(format!("Not implemented: {}", c.name()));
    }

    /// Call a `PROCESS_PROC`.
    pub fn call_process(&mut self, c: &CodeRef, dir: &mut DirInfo, table: Table) -> i64 {
        match c {
            CodeRef::Native(SubDef { f: SubFn::Process(f) | SubFn::Both((f, _)), .. }) => f(self, dir, table),
            CodeRef::Perl(s) => {
                // (the functions for types of files get no table)
                let args = [Sv::Et, dir.to_sv(), Sv::Table(table)];
                let count = if table == Table::none() { 2 } else { 3 };
                let result = self.call_perl(s, &args[..count]).to_int();
                dir.read_back(&args[1]);
                result
            }
            _ => {
                self.missing(c);
                0
            }
        }
    }

    /// Call a function for a type of file or trailer by its Perl name
    /// (`&$proc($self, $dirInfo)`), without a table.
    pub fn call_process_sub(&mut self, name: &str, dir: &mut DirInfo) -> i64 {
        self.call_process(&find_code(name), dir, Table::none())
    }

    /// Call a `WRITE_PROC`.
    pub fn call_write(&mut self, c: &CodeRef, dir: &mut DirInfo, table: Table) -> Option<PStr> {
        match c {
            CodeRef::Native(SubDef { name, f: SubFn::Write(f) | SubFn::Both((_, f)) }) => {
                load_file_of(name);
                f(self, dir, table)
            }
            CodeRef::Perl(s) => {
                let args = [Sv::Et, dir.to_sv(), Sv::Table(table)];
                let result = self.call_perl(s, &args).defined().map(|v| v.to_pstr());
                dir.read_back(&args[1]);
                result
            }
            _ => {
                self.missing(c);
                None
            }
        }
    }

    /// Call a `CHECK_PROC`.
    pub fn call_check(&mut self, c: &CodeRef, tag: &TagRef, val: &mut Sv) -> Option<PStr> {
        match c {
            CodeRef::Native(SubDef { name, f: SubFn::Check(f) }) => {
                load_file_of(name);
                f(self, tag, val)
            }
            CodeRef::Perl(s) => {
                let r = Sv::new_ref(val.clone());
                let rtn = self.call_perl(s, &[Sv::Et, Sv::Tag(tag.clone()), r.clone()]);
                if let Sv::Ref(r) = r {
                    *val = r.borrow().clone();
                }
                rtn.defined().map(|v| v.to_pstr())
            }
            _ => {
                self.missing(c);
                None
            }
        }
    }

    /// Call a `CHECK_PROC` with the arguments of an expression: `CheckXMP($self, $tagInfo, \$val)`
    fn check_args(&mut self, f: CheckFn, args: &[Sv]) -> Option<PStr> {
        let (Some(Sv::Tag(tag)), Some(Sv::Ref(r))) = (args.get(1), args.get(2)) else { return None };
        let mut val = r.borrow().clone();
        // (expressions don't pass the form of the value)
        let ty = self.w.check_type.take();
        let error = f(self, tag, &mut val);
        self.w.check_type = ty;
        r.replace(val);
        error
    }

    /// Call a `LANG_INFO` function.
    pub fn call_lang_info(&mut self, c: &CodeRef, tag: &TagRef, lang: &[u8]) -> Option<TagRef> {
        match c {
            CodeRef::Native(SubDef { f: SubFn::Lang(f), .. }) => f(self, tag, lang),
            CodeRef::Perl(s) => match self.call_perl(s, &[Sv::Tag(tag.clone()), Sv::from(lang)]) {
                Sv::Tag(t) => Some(t),
                _ => None,
            },
            _ => {
                self.missing(c);
                None
            }
        }
    }

    /// Call a function used as a conversion, or from an expression in scalar
    /// context. An error (`die`) is returned as `Err`.
    pub fn call_code(&mut self, c: &CodeRef, args: &mut [Sv]) -> Result<Sv, PStr> {
        match c {
            CodeRef::Native(d) => {
                let v = match d.f {
                    SubFn::Val(f) | SubFn::Ctx((f, _)) => Ok(f(self, args)),
                    SubFn::Mut(f) => Ok(f(self, args)),
                    SubFn::List(f) => Ok(f(self, args).pop().unwrap_or_default()),
                    SubFn::Process(f) | SubFn::Both((f, _)) => {
                        Ok(with_dir(args, |dir, table| f(self, dir, table)).into())
                    }
                    SubFn::Write(f) => Ok(with_dir(args, |dir, table| f(self, dir, table)).into()),
                    SubFn::Check(f) => Ok(self.check_args(f, args).into()),
                    SubFn::Native(_) | SubFn::Args(_) => return eval::call_function(self, c, args),
                    _ => Err(PStr::from(format!("Can't call {} from an expression", d.name))),
                }?;
                crate::perl::take_die().map_or(Ok(v), Err)
            }
            CodeRef::Perl(s) => eval::call_sub(self, s, args),
            CodeRef::Missing(n) => Err(format!("Undefined subroutine &{n} called").into()),
        }
    }

    /// Call a function in list context.
    pub fn call_code_list(&mut self, c: &CodeRef, args: &mut [Sv]) -> Result<Vec<Sv>, PStr> {
        match c {
            CodeRef::Native(SubDef { f: SubFn::List(f) | SubFn::Ctx((_, f)), .. }) => {
                let list = f(self, args);
                crate::perl::take_die().map_or(Ok(list), Err)
            }
            CodeRef::Native(SubDef { f: SubFn::Native(_) | SubFn::Args(_), .. }) => {
                eval::call_function_list(self, c, args)
            }
            CodeRef::Perl(s) => eval::call_sub_list(self, s, args),
            _ => self.call_code(c, args).map(|v| vec![v]),
        }
    }

    /// Call a function outside of `eval`: an error in code of the user ends the program.
    pub fn call_uncaught(&mut self, c: &CodeRef, args: &mut [Sv]) -> Result<Sv, PStr> {
        let is_perl = matches!(c, CodeRef::Perl(_));
        self.call_code(c, args).map_err(|e| if is_perl { crate::perl::die_uncaught(e) } else { e })
    }

    /// Call a Perl subroutine.
    fn call_perl(&mut self, s: &std::rc::Rc<eval::PerlSub>, args: &[Sv]) -> Sv {
        let mut args = args.to_vec();
        match eval::call_sub(self, s, &mut args) {
            Ok(v) => v,
            Err(e) => crate::perl::die_uncaught(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_are_registered_once() {
        let mut names: Vec<_> = crate::all_subs().flat_map(|l| l.iter()).map(|d| d.name).collect();
        names.sort_unstable();
        let twice: Vec<_> = names.windows(2).filter(|n| n[0] == n[1]).map(|n| n[0]).collect();
        assert_eq!(twice, [""; 0]);
    }

    #[test]
    fn files_of_subroutines() {
        // (true if the module declares the subroutine before the file is loaded)
        for (name, expected) in [
            ("Image::ExifTool::WriteInfo", Some(("Writer.pl", true))),
            ("Image::ExifTool::CheckImage", Some(("Writer.pl", false))),
            ("Image::ExifTool::ShiftTime", Some(("Shift.pl", false))),
            ("Image::ExifTool::PNG::HexEncode", Some(("WritePNG.pl", true))),
            ("Image::ExifTool::XMP::ProcessGSpherical", Some(("WriteXMP.pl", false))),
            ("Image::ExifTool::PNG::WriteInfo", None),
            ("Image::ExifTool::HexEncode", None),
            ("ShiftTime", None),
        ] {
            assert_eq!(autoloaded(name), expected, "{name}");
        }
        // each name is found again in the first list that has it
        for (file, package, declared, others) in AUTOLOADED {
            for name in declared.split_ascii_whitespace().chain(others.split_ascii_whitespace()) {
                let full = ["Image::ExifTool", package, name].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>();
                assert_eq!(autoloaded(&full.join("::")).map(|f| f.0), Some(*file), "{name}");
            }
        }
    }
}
