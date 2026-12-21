// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions and methods of ExifTool that Perl code calls by name.
//!
//! The expressions in tag tables and in configuration files use the interface of the Perl
//! version: `$self->GetValue("Make")`, `Get16u(\$val, 0)`. This module translates the
//! arguments and results; the functions themselves are in other modules of the engine.
//! Conversions, dates and identifiers are registered in [`super::convert`], and functions that
//! encode values or set new ones in [`crate::write`].
//!
//! The first argument of a method is the object.

use super::binary::*;
use super::charset::{self, TextOrder};
use super::dirinfo::{DirInfo, Parms};
use super::dirs::TagLookup;
use super::extract::Source;
use super::found::TagArg;
use super::info::{GroupOf, Info};
use super::out::OutFile;
use super::table::{self, CompositeSource, Table};
use super::tag::{TagId, TagInfo, TagRef};
use super::value::{self, ValueType};
use super::{composite, filetype, globals, lists, raf, shortcuts, EtHandle, ExifTool};
use crate::pcat;
use crate::perl::{die, not_a_reference, num, pstr, sprintf, symtab, warn, PStr, Sv};
use std::rc::Rc;

/// An argument (undef if it is missing).
fn arg(a: &[Sv], i: usize) -> Sv {
    a.get(i).cloned().unwrap_or_default()
}

/// Text of an optional argument.
fn opt_text(a: &[Sv], i: usize) -> Option<String> {
    a.get(i).filter(|v| v.is_defined()).map(|v| v.to_text().to_string())
}

fn list(items: impl IntoIterator<Item = impl Into<Sv>>) -> Vec<Sv> {
    items.into_iter().map(Into::into).collect()
}

// ---- numbers in binary data -------------------------------------------------------------

/// `Get16u($dataPt, $pos)`, written with `unpack` in Perl: a position after the end is an error.
fn unpacked<T: Into<Sv>>(a: &[Sv], size: usize, get: impl Fn(&[u8], usize) -> T) -> Sv {
    let data = arg(a, 0).data();
    let pos = arg(a, 1).to_int();
    match usize::try_from(pos) {
        Err(_) => die("Invalid type '-' in unpack".into()),
        Ok(p) if p > data.len() => die("'x' outside of string in unpack".into()),
        Ok(p) if p + size > data.len() => Sv::Undef,
        Ok(p) => get(&data, p).into(),
    }
}

/// `Get64u($dataPt, $pos)`, written with `substr` in Perl: a negative position counts from the
/// end, and outside of the data the result is undefined.
fn from_substr<T: Into<Sv>>(a: &[Sv], size: usize, get: impl Fn(&[u8], usize) -> T) -> Sv {
    let data = arg(a, 0).data();
    let pos = arg(a, 1).to_int();
    let pos = if pos < 0 { pos + data.len() as i64 } else { pos };
    match usize::try_from(pos) {
        Ok(p) if p + size <= data.len() => get(&data, p).into(),
        Ok(p) if p <= data.len() => Sv::Undef,
        _ => {
            warn("substr outside of string");
            Sv::Undef
        }
    }
}

/// `Get16s($dataPt, $pos)` and others that read the bytes one by one if the byte order isn't that of the
/// computer, with a warning for each one that is outside of the data.
fn by_bytes<T: Into<Sv>>(a: &[Sv], size: usize, get: impl Fn(&[u8], usize) -> T) -> Sv {
    if (byte_order() == Order::Little) == cfg!(target_endian = "little") {
        return from_substr(a, size, get);
    }
    let (data, pos) = (arg(a, 0).data(), arg(a, 1).to_int());
    let mut bytes = Vec::with_capacity(size);
    for i in (0..size as i64).rev() {
        match pstr::clip(data.len(), pos.saturating_add(i), Some(1)) {
            Some((a, b)) => bytes.extend_from_slice(&data[a..b]),
            None => {
                warn("substr outside of string");
                num::warn_undef("concatenation (.) or string");
            }
        }
    }
    bytes.reverse();
    if bytes.len() < size { Sv::Undef } else { get(&bytes, 0).into() }
}

/// `ReadValue($dataPt, $offset, $format, $count, $size, $ratPt)`
fn read(a: &[Sv]) -> Sv {
    let (data, format) = (arg(a, 0).data(), arg(a, 2).to_pstr());
    let (count, size) = (arg(a, 3).defined().map(|n| n.to_int()), arg(a, 4).defined().map(|n| n.to_int()));
    let Some(Sv::Ref(rational)) = a.get(5) else { return read_value(&data, arg(a, 1).to_int(), &format, count, size) };
    let (val, rat) = read_value_rat(&data, arg(a, 1).to_int(), &format, count, size);
    if let Some(rat) = rat {
        *rational.borrow_mut() = rat.into();
    }
    val
}

fn read_list(a: &[Sv]) -> Vec<Sv> {
    let (count, size) = (arg(a, 3).defined().map(|n| n.to_int()), arg(a, 4).defined().map(|n| n.to_int()));
    read_values(&arg(a, 0).data(), arg(a, 1).to_int(), arg(a, 2).to_pstr(), count, size)
}

/// `SetByteOrder($order)`: returns the previous byte order, or 0 if the name is unknown.
fn change_byte_order(order: &Sv) -> Sv {
    let old = byte_order().name();
    if set_byte_order(order.to_pstr()) { old.into() } else { Sv::Int(0) }
}

// ---- text -------------------------------------------------------------------------------

/// Byte order of UTF-16 text and similar.
fn text_order(v: &Sv) -> TextOrder {
    match &*v.to_text() {
        "Unknown" => TextOrder::Unknown,
        o => Order::parse(o).into(),
    }
}

/// `$self->Decode($val, $from, $fromOrder, $to, $toOrder)`, or without an object
fn decode(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let original = arg(a, 1);
    if original.is_undef() {
        return original;
    }
    let val = original.to_pstr();
    let (from, to) = (opt_text(a, 2), opt_text(a, 4));
    let (from_order, to_order) = (text_order(&arg(a, 3)), text_order(&arg(a, 5)));
    let converted = if arg(a, 0).truthy() {
        et.decode_to(&val, from.as_deref(), from_order, to.as_deref(), to_order)
    } else {
        charset::convert(&val, &from.unwrap_or_default(), from_order, &to.unwrap_or_default(), to_order)
    };
    // (a reference to binary data stays one)
    if original.is_ref() && converted == val { original } else { converted.into() }
}

// ---- reading files ----------------------------------------------------------------------

/// Arguments of `ImageInfo`, `ExtractInfo` and `GetInfo`: a file, the names of tags,
/// references to lists of names, and hashes with options, in any order.
#[derive(Default)]
struct InfoArgs {
    source: Option<Source>,
    tags: Vec<PStr>,
    options: Vec<(PStr, Sv)>,
    /// A list of tags that is replaced by the keys of the tags that were found
    found: Option<Sv>,
}

impl InfoArgs {
    /// `has_file` if the first text is the name of a file.
    fn parse(args: &[Sv], mut has_file: bool) -> InfoArgs {
        let mut p = InfoArgs::default();
        for v in args {
            match v {
                Sv::Array(l) => {
                    p.tags.extend(l.borrow().iter().map(Sv::to_pstr));
                    p.found = Some(v.clone());
                }
                Sv::Hash(h) => p.options.extend(h.borrow().iter().map(|(k, v)| (k.clone(), v.clone()))),
                Sv::Ref(_) | Sv::Raf(_) if p.source.is_none() => {
                    has_file = false;
                    p.source = raf::from_perl(v).map(Source::Raf);
                }
                Sv::Ref(_) | Sv::Raf(_) => {}
                v if v.is_ref() => warn([b"Don't understand ImageInfo argument ", &v.to_pstr()[..], b"\n"].concat()),
                v if has_file => {
                    has_file = false;
                    p.source = Some(Source::File(v.to_pstr()));
                }
                v => p.tags.push(v.to_pstr()),
            }
        }
        p
    }

    fn has_option(&self, name: &str) -> bool {
        self.options.iter().any(|(k, v)| *k == name && v.truthy())
    }

    /// Set the file, the options and the requested tags. The previous options should be
    /// restored afterwards.
    fn apply(&mut self, et: &mut ExifTool) {
        (et.filename, et.raf) = match self.source.take() {
            Some(Source::File(f)) => (Some(f), None),
            Some(Source::Raf(r)) => (Some(PStr::EMPTY), Some(r)),
            None => (None, None),
        };
        self.set_options(et);
        et.parse_tag_args(&self.tags);
    }

    fn set_options(&self, et: &mut ExifTool) {
        // a single new group option overrides all old group options
        if self.options.iter().any(|(name, _)| name.starts_with(b"Group")) {
            et.options.remove_groups();
        }
        for (name, val) in &self.options {
            et.set_option(&name.to_text(), val.clone());
        }
    }

    /// The values of the requested tags.
    fn result(&self, info: Info, keys: Vec<PStr>) -> Sv {
        if let Some(Sv::Array(l)) = &self.found {
            *l.borrow_mut() = list(keys);
        }
        Sv::hash(info.into_iter().collect())
    }
}

/// `Image::ExifTool->new`, or the same for a class that inherits from it
fn new_object(class: &PStr) -> Sv {
    let object = Sv::EtObj(EtHandle::new(ExifTool::new()));
    if !class.is_empty() && class != "Image::ExifTool" {
        crate::perl::objects::bless(&object, class.clone());
    }
    object
}

/// `$self->ImageInfo($file, @args)`, or without an object
fn image_info(et: &mut ExifTool, a: &[Sv]) -> Sv {
    if !matches!(a.first(), Some(Sv::Et | Sv::EtObj(_))) {
        let is_class = a.first().is_some_and(|v| v.str_eq("Image::ExifTool"));
        let args: Vec<Sv> = [Sv::Et].into_iter().chain(a.iter().skip(is_class.into()).cloned()).collect();
        return image_info(&mut ExifTool::new(), &args);
    }
    let mut args = InfoArgs::parse(&a[1..], true);
    let saved = et.options.clone();
    args.apply(et);
    et.extract_info();
    let (info, keys) = et.get_info_list();
    et.options = saved;
    args.result(info, keys)
}

/// `$self->ExtractInfo($file, @args)`
fn extract_info(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let mut args = InfoArgs::parse(a.get(1..).unwrap_or_default(), true);
    if args.has_option("ReEntry") {
        // The name of a file isn't known while it is written. ExifTool then tries all types that a
        // name can stand for, and stops at the first one, because it has no module. (The caller
        // doesn't get a value from the `RawConv` of an embedded image because of that, and what has
        // been set for the embedded file stays.)
        if et.filename.is_none() {
            if let Some(Source::Raf(raf)) = args.source {
                et.raf = Some(raf);
            }
            et.processed.clear();
            (et.exif_data, et.exif_pos) = (None, None);
            et.file_type = "360".into();
            return crate::perl::die("Can't locate Image/ExifTool/360.pm in @INC".into());
        }
        if matches!(arg(a, 1), Sv::Ref(r) if r.borrow().is_undef()) {
            // (the first attempt to read something)
            num::warn_undef("subtraction (-)");
        }
        return match args.source {
            Some(Source::Raf(r)) => Sv::bool(et.extract_embedded(r)),
            _ => Sv::Int(0),
        };
    }
    if arg(a, 1).is_undef() {
        return Sv::bool(et.extract_info());
    }
    // (the arguments are only evaluated after this)
    let state = et.call_state();
    let saved = et.options.clone();
    args.apply(et);
    let ok = et.extract_with(state);
    et.options = saved;
    Sv::bool(ok)
}

/// `IsUTF8(\$val, $trunc)`
fn is_utf8(_: &mut ExifTool, a: &[Sv]) -> Sv {
    let text = match arg(a, 0) {
        r if r.is_ref() => r.data(),
        Sv::Undef => {
            num::warn_undef("scalar assignment");
            num::warn_undef("pattern match (m//)");
            return 0.into();
        }
        v => return die(not_a_reference(&v, "a SCALAR")),
    };
    charset::is_utf8(&text, arg(a, 1).truthy()).into()
}

/// `$self->GetInfo(@args)`
fn get_info(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let args = InfoArgs::parse(a.get(1..).unwrap_or_default(), false);
    if a.len() > 1 && a[1].is_undef() {
        let (info, keys) = et.get_info_list();
        return args.result(info, keys);
    }
    let saved = et.options.clone();
    args.set_options(et);
    let (info, keys) = et.get_info_list_for(&args.tags);
    et.options = saved;
    args.result(info, keys)
}

/// `$self->Options($name)` or `$self->Options($name => $value, ...)`: returns the previous
/// value of the last option.
fn options(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let mut old = Sv::Undef;
    for pair in a.get(1..).unwrap_or_default().chunks(2) {
        let name = pair[0].to_text();
        old = match pair.get(1) {
            Some(val) => et.set_option(&name, val.clone()),
            None => et.option(&name),
        };
    }
    old
}

/// Result of `GetFileType($file, $wantDescription)` in scalar context
enum FileTypes {
    One(Option<PStr>),
    /// All supported extensions, if there is no file
    List(Vec<PStr>),
}

fn file_types(a: &[Sv]) -> FileTypes {
    let (file, flag) = (arg(a, 0), arg(a, 1));
    if file.is_undef() {
        // (0 to get the types that are only recognized as well)
        return FileTypes::List(filetype::supported_extensions(flag.str_eq("0")));
    }
    let file = file.to_pstr();
    FileTypes::One(if flag.truthy() {
        Some(filetype::get_file_description(&file))
    } else {
        filetype::get_file_type(&file)
    })
}

// ---- tags and groups --------------------------------------------------------------------

/// Name of a conversion, as in `Type => 'PrintConv'`.
fn value_type(v: &Sv) -> Option<ValueType> {
    Some(match &*v.to_text() {
        "PrintConv" => ValueType::PrintConv,
        "ValueConv" => ValueType::ValueConv,
        "Both" => ValueType::Both,
        "Raw" => ValueType::Raw,
        "Bin" => ValueType::Bin,
        "Rational" => ValueType::Rational,
        _ => return None,
    })
}

/// `$self->GetGroup($tag, $family)`: the names for all families are only returned in list
/// context without a family.
fn get_group(et: &mut ExifTool, a: &[Sv], want_list: bool) -> Vec<Sv> {
    let (tag, family) = (arg(a, 1), arg(a, 2));
    let key = tag.to_pstr();
    let of = match &tag {
        Sv::Tag(t) => GroupOf::Tag(t),
        _ => GroupOf::Key(&key),
    };
    let families = family.to_pstr();
    if family.is_undef() || families == "-1" {
        if want_list {
            return list(et.get_all_groups_of(of, family.is_defined()));
        }
        return vec![et.get_group(of, 0).into()];
    }
    if families.is_empty() {
        num::numify_warn(&family, "numeric eq (==)");
        return vec![Sv::Undef];
    }
    if families.iter().all(u8::is_ascii_digit) {
        return vec![et.get_group(of, family.to_int()).into()];
    }
    if families.iter().any(u8::is_ascii_digit) {
        return vec![et.get_group_spec(of, &families.to_text()).into()];
    }
    vec![et.get_group(of, 0).into()]
}

/// A tag definition given as a reference to one in a table, or to a hash.
fn tag_ref(v: &Sv) -> Option<TagRef> {
    match v {
        Sv::Tag(t) => Some(t.clone()),
        Sv::Hash(_) => Some(Rc::new(TagInfo::from_sv(v))),
        _ => None,
    }
}

/// `$self->FoundTag($tag, $value, $group0, $group1)`
fn found_tag(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let (tag, val) = (arg(a, 1), arg(a, 2));
    let group = |i| arg(a, i).defined().map(|g| g.to_pstr());
    let info = tag_ref(&tag);
    let tag = match &info {
        Some(t) => TagArg::Info(t),
        None => TagArg::Name(tag.to_pstr()),
    };
    et.found_tag_in(tag, val, group(3), group(4)).into()
}

fn table_of(v: &Sv) -> Option<Table> {
    match v {
        Sv::Table(t) => Some(*t),
        _ => None,
    }
}

/// Named parameters of `HandleTag` and `VerboseInfo`.
fn parms(a: &[Sv]) -> Parms {
    let mut parms = Parms::default();
    for pair in a.chunks(2) {
        let v = arg(pair, 1);
        let (int, text) = (v.clone().defined().map(|n| n.to_int()), v.clone().defined().map(|t| t.to_pstr()));
        match pair[0].to_pstr().as_bytes() {
            b"Index" => parms.index = int,
            b"DataPt" => parms.data_pt = v.defined().map(|d| d.data()),
            b"DataPos" => parms.data_pos = int,
            b"Base" => parms.base = int,
            b"Start" => parms.start = int,
            b"Size" => parms.size = int,
            b"Parent" => parms.parent = text,
            b"TagInfo" => parms.tag_info = tag_ref(&v),
            b"ProcessProc" => {
                if let Sv::Code(c) = v {
                    parms.process_proc = Some(c);
                }
            }
            b"RAF" => {
                if let Sv::Raf(r) = v {
                    parms.raf = Some(r);
                }
            }
            b"Format" => parms.format = text,
            b"Count" => parms.count = int,
            b"MakeTagInfo" => parms.make_tag_info = v.to_int(),
            b"Table" => parms.table = table_of(&v),
            b"Value" => parms.value = v.defined(),
            b"Extra" => parms.extra = text,
            b"Name" => parms.name = text,
            b"Prefix" => parms.prefix = text,
            b"MaxLen" => parms.max_len = int,
            b"Addr" => parms.addr = int,
            b"Out" => parms.out = OutFile::from_perl(&v),
            _ => {}
        }
    }
    parms
}

/// `$self->HandleTag($table, $id, $val, %parms)`
fn handle_tag(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let Some(table) = table_of(&arg(a, 1)) else { return Sv::Undef };
    let parms = parms(a.get(4..).unwrap_or_default());
    et.handle_tag_with(table, TagId::from(&arg(a, 2).to_pstr()), arg(a, 3), parms).into()
}

/// `$self->GetTagInfo($table, $id, $valPt, $format, $count)`: the definition of a tag, or an empty
/// string if a condition depends on the value, which isn't given.
fn get_tag_info(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let Some(table) = table_of(&arg(a, 1)) else { return Sv::Undef };
    let val = arg(a, 3).defined().map(|v| Sv::Str(v.data()));
    let (format, count) = (arg(a, 4).defined().map(|f| f.to_pstr()), arg(a, 5).defined().map(|n| n.to_int()));
    match et.find_tag_info(table, &TagId::from(&arg(a, 2).to_pstr()), val.as_ref(), format.as_ref(), count) {
        TagLookup::Found(t) => Sv::Tag(t),
        TagLookup::NeedValue => Sv::str(""),
        TagLookup::None => Sv::Undef,
    }
}

/// `$self->SetFoundTags()`: the keys of the requested tags, and the indices of those that were
/// requested by value, and with a wildcard.
fn set_found_tags(et: &mut ExifTool) -> Vec<Sv> {
    let found = et.set_found_tags();
    let indices = |l: Vec<usize>| Sv::list(l.into_iter().map(Sv::from).collect());
    et.found_tags = Some(found.keys.clone());
    vec![Sv::list(list(found.keys)), indices(found.by_value), indices(found.wild)]
}

/// `ExpandShortcuts(\@tags, $removeSuffix)`
fn expand_shortcuts(a: &[Sv]) {
    if let Sv::Array(l) = arg(a, 0) {
        let mut tags: Vec<PStr> = l.borrow().iter().map(Sv::to_pstr).collect();
        shortcuts::expand(&mut tags, arg(a, 1).truthy());
        *l.borrow_mut() = list(tags);
    }
}

/// `$self->ImageDataHash($raf, $size, $type, $noMsg)`
fn image_data_hash(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let Sv::Raf(raf) = arg(a, 1) else { return Sv::Int(0) };
    let size = arg(a, 2).defined().map(|n| n.to_int());
    et.image_data_hash(&raf, size, opt_text(a, 3).as_deref(), arg(a, 4).truthy()).into()
}

/// `$self->ProcessDirectory($dirInfo, $table, $proc)`
fn process_directory(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let Some(table) = table_of(&arg(a, 2)) else { return Sv::Int(0) };
    let mut dir = DirInfo::from_sv(&arg(a, 1));
    let proc = match arg(a, 3) {
        Sv::Code(c) => Some(c),
        _ => None,
    };
    let result = et.process_directory_with(&mut dir, table, proc.as_ref());
    dir.write_back(&arg(a, 1));
    result.into()
}

/// `AddTagToTable($table, $id, $tagInfo, $noPrefix)`
fn add_tag_to_table(a: &[Sv]) -> Sv {
    let Some(t) = table_of(&arg(a, 0)) else { return Sv::Undef };
    let info = match arg(a, 2) {
        Sv::Undef => TagInfo::default(),
        Sv::Hash(h) => TagInfo::from_sv(&Sv::Hash(h)),
        name => TagInfo::new(name.to_pstr()),
    };
    table::add_tag_to_table(t, TagId::from(&arg(a, 1).to_pstr()), info, arg(a, 3).truthy());
    Sv::Undef
}

/// `$self->SetFileType($fileType, $mimeType, $extension)` and similar functions
fn file_type_args(a: &[Sv]) -> [Option<String>; 3] {
    [opt_text(a, 1), opt_text(a, 2), opt_text(a, 3)]
}

/// Apply a filter to the scalar in the last argument.
fn filter(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let Sv::Ref(r) = arg(a, 2) else { return Sv::bool(true) };
    let mut val = r.borrow().clone();
    let ok = et.filter(&arg(a, 1), &mut val);
    *r.borrow_mut() = val;
    Sv::bool(ok)
}

/// An array in scalar context: the number of its elements.
fn count<T>(list: impl AsRef<[T]>) -> Sv {
    (list.as_ref().len() as i64).into()
}

/// `$self->GetFoundTags($sort, $sort2)`
fn found_tags(et: &mut ExifTool, a: &[Sv]) -> Vec<Sv> {
    list(et.get_found_tags(opt_text(a, 1).as_deref(), opt_text(a, 2).as_deref()))
}

/// `$self->GetTagList($info, $sort, $sort2)`
fn tag_list(et: &mut ExifTool, a: &[Sv]) -> Vec<Sv> {
    let tags = match arg(a, 1) {
        Sv::Hash(h) => h.borrow().keys().cloned().collect(),
        Sv::Array(l) => l.borrow().iter().map(Sv::to_pstr).collect(),
        _ => et.get_found_tags(Some("Input"), None),
    };
    list(et.get_tag_list(tags, opt_text(a, 2).as_deref(), opt_text(a, 3).as_deref()))
}

crate::subs! { "Image::ExifTool" =>
    // ---- numbers in binary data
    Val GetByteOrder = |_, _| byte_order().name().into();
    Val SetByteOrder = |_, a| change_byte_order(&arg(a, 0));
    Val ToggleByteOrder = |_, _| change_byte_order(&byte_order().reversed().name().into());
    Val Get8s = |_, a| unpacked(a, 1, get8s);
    Val Get8u = |_, a| unpacked(a, 1, get8u);
    Val Get16s = |_, a| by_bytes(a, 2, get16s);
    Val Get16u = |_, a| unpacked(a, 2, get16u);
    Val Get32s = |_, a| by_bytes(a, 4, get32s);
    Val Get32u = |_, a| unpacked(a, 4, get32u);
    Val Get64s = |_, a| from_substr(a, 8, get64s);
    Val Get64u = |_, a| from_substr(a, 8, get64u_sv);
    Val GetFloat = |_, a| by_bytes(a, 4, get_float);
    Val GetDouble = |_, a| from_substr(a, 8, get_double);
    Val GetExtended = |_, a| from_substr(a, 10, get_extended);
    Val Get16uRev = |_, a| unpacked(a, 2, get16u_rev);
    Val Get32uRev = |_, a| unpacked(a, 4, get32u_rev);
    Val GetRational32s = |_, a| from_substr(a, 4, get_rational32s);
    Val GetRational32u = |_, a| unpacked(a, 4, get_rational32u);
    Val GetRational64s = |_, a| from_substr(a, 8, get_rational64s);
    Val GetRational64u = |_, a| unpacked(a, 8, get_rational64u);
    Val GetFixed16s = |_, a| from_substr(a, 2, get_fixed16s);
    Val GetFixed16u = |_, a| unpacked(a, 2, get_fixed16u);
    Val GetFixed32s = |_, a| from_substr(a, 4, get_fixed32s);
    Val GetFixed32u = |_, a| unpacked(a, 4, get_fixed32u);
    Val GetFixed64s = |_, a| from_substr(a, 8, get_fixed64s);
    Val RoundFloat = |_, a| sprintf(&pcat!["%.", arg(a, 1).to_pstr(), "g"], &[arg(a, 0).clone()]).into();
    Val FormatSize = |_, a| Some(format_size(arg(a, 0).to_pstr())).filter(|n| *n != 0).into();
    Ctx ReadValue = (|_, a| read(a), |_, a| read_list(a));

    // ---- text
    Val Decode = decode;
    Val Encode = |et, a| match arg(a, 1) {
        Sv::Undef => Sv::Undef,
        v => et.encode(&v.to_pstr(), &opt_text(a, 2).unwrap_or_default(), text_order(&arg(a, 3))).into(),
    };
    Val IsUTF8 = is_utf8;
    Val PackUTF8 = |_, a| charset::pack_utf8(&a.iter().map(|c| c.to_int() as u32).collect::<Vec<_>>()).into();
    List UnpackUTF8 = |_, a| list(charset::unpack_utf8(&arg(a, 0).to_pstr()).into_iter().map(i64::from));
    Val MakeDescription = |_, a| {
        let id = arg(a, 1).defined().map(|i| i.to_pstr());
        table::make_description(&arg(a, 0).to_pstr(), id.as_deref()).into()
    };
    List OrderedKeys = |_, a| arg(a, 0).as_hash().map(|h| list(value::ordered_keys(&h))).unwrap_or_default();

    // ---- messages
    Val WarnOnce = |et, a| Sv::bool(et.warn_minor(arg(a, 1).to_pstr(), arg(a, 2).to_int()));
    Val SetWarning = |_, a| {
        globals::set_warning(arg(a, 0).defined().map(|v| v.to_pstr()));
        Sv::Undef
    };
    Val GetWarning = |_, _| globals::get_warning().into();
    Val CleanWarning = |_, a| {
        let text = arg(a, 0).defined().map(|v| v.to_pstr());
        globals::clean_warning(text.as_deref()).into()
    };

    // ---- options and files
    Val new = |_, a| new_object(&arg(a, 0).to_pstr());
    Val Options = options;
    Val ClearOptions = |et, _| {
        et.clear_options();
        Sv::Undef
    };
    Val ImageInfo = image_info;
    Val ExtractInfo = extract_info;
    Val GetInfo = get_info;
    Val Exists = |et, a| Sv::bool(et.exists(&arg(a, 1).to_pstr(), arg(a, 2).truthy()));
    Val IsDirectory = |et, a| Sv::bool(et.is_directory(&arg(a, 1).to_pstr()));
    Ctx GetFileType = (
        |_, a| match file_types(a) {
            FileTypes::One(t) => t.into(),
            FileTypes::List(l) => Sv::from(l.len() as i64),
        },
        |_, a| match file_types(a) {
            FileTypes::One(_) if !arg(a, 1).truthy() => {
                list(filetype::get_file_types(&arg(a, 0).to_pstr(), arg(a, 1).is_defined()))
            }
            FileTypes::One(t) => vec![t.into()],
            FileTypes::List(l) => list(l),
        }
    );
    Val CanWrite = |_, a| filetype::can_write_value(&arg(a, 0).to_pstr());
    Val CanCreate = |_, a| filetype::can_create(&arg(a, 0).to_pstr()).map(i64::from).into();
    Val GetFileExtension = |_, a| filetype::get_file_extension(&arg(a, 0).to_pstr()).into();
    Val IsPC = |_, _| Sv::bool(false);

    // ---- returning tags
    Ctx GetValue = (
        |et, a| et.get_value(arg(a, 1).to_pstr(), value_type(&arg(a, 2))),
        |et, a| et.get_values(arg(a, 1).to_pstr(), value_type(&arg(a, 2)))
    );
    Ctx GetGroup = (|et, a| get_group(et, a, false).pop().unwrap_or_default(), |et, a| get_group(et, a, true));
    List GetGroups = |et, a| {
        let has_info = arg(a, 1).is_hash();
        let keys = arg(a, 1).as_hash().map(|h| h.keys().cloned().collect::<Vec<_>>());
        let family = opt_text(a, if has_info { 2 } else { 1 }).unwrap_or_else(|| "0".into());
        list(et.get_groups(keys.as_deref(), &family))
    };
    Ctx GetFoundTags = (|et, a| count(found_tags(et, a)), |et, a| found_tags(et, a));
    Ctx GetRequestedTags = (|et, _| count(et.get_requested_tags()), |et, _| list(et.get_requested_tags().iter().cloned()));
    Ctx GetTagList = (|et, a| count(tag_list(et, a)), |et, a| tag_list(et, a));
    Ctx GetTagID = (
        |et, a| et.get_tag_id(&arg(a, 1).to_pstr()).0.map_or("".into(), |id| id.to_pstr().into()),
        |et, a| match et.get_tag_id(&arg(a, 1).to_pstr()) {
            (Some(id), lang) => vec![id.to_pstr().into(), lang.into()],
            _ => vec!["".into()],
        }
    );
    Val GetDescription = |et, a| et.get_description(&arg(a, 1).to_pstr()).into();
    Val GetTableName = |et, a| et.get_table_name(&arg(a, 1).to_pstr()).into();
    Val GetTagIndex = |et, a| et.get_tag_index(&arg(a, 1).to_pstr()).into();
    Val FindValue = |et, a| et.find_value(&arg(a, 1).to_text(), &arg(a, 2).to_text());
    Val NextTagKey = |et, a| et.next_tag_key(&arg(a, 1).to_pstr()).into();

    // ---- storing tags
    Val Warn = |et, a| Sv::bool(et.warn_minor(arg(a, 1).to_pstr(), arg(a, 2).to_int()));
    Val Error = |et, a| Sv::bool(et.error_minor(arg(a, 1).to_pstr(), arg(a, 2).truthy()));
    Val FoundTag = found_tag;
    Val HandleTag = handle_tag;
    Val SetGroup = |et, a| {
        et.set_group_family(&arg(a, 1).to_pstr(), arg(a, 2).to_pstr(), arg(a, 3).defined().map_or(1, |f| f.to_int()));
        Sv::Undef
    };
    Val DeleteTag = |et, a| {
        et.delete_tag(&arg(a, 1).to_pstr());
        Sv::Undef
    };
    Val SetPriorityDir = |et, _| {
        et.set_priority_dir();
        Sv::Undef
    };
    Val SetFileType = |et, a| {
        let [ty, mime, ext] = file_type_args(a);
        et.set_file_type_to(ty.as_deref(), mime.as_deref(), ext.as_deref());
        Sv::Undef
    };
    Val OverrideFileType = |et, a| {
        let [ty, mime, ext] = file_type_args(a);
        et.override_file_type(&ty.unwrap_or_default(), mime.as_deref(), ext.as_deref());
        Sv::Undef
    };
    Val ModifyMimeType = |et, a| {
        et.modify_mime_type(&arg(a, 1).to_text());
        Sv::Undef
    };
    Val Filter = filter;

    // ---- advanced formatting expressions, which work on $_
    Val DateFmt = |et, a| {
        let v = et.date_fmt(&symtab::topic().get(), &arg(a, 0));
        symtab::topic().set(v.clone());
        v
    };
    Val NoDups = |et, a| {
        let v = et.no_dups(&symtab::topic().get(), arg(a, 0).truthy());
        symtab::topic().set(v.clone());
        v
    };
    Val SetTags = |et, a| {
        let (image, result) = et.set_tags(&symtab::topic().get(), a);
        symtab::topic().set(image);
        result.into()
    };

    // ---- tables and directories
    Val LoadAllTables = |_, _| {
        lists::load_all_tables();
        Sv::Undef
    };
    List GetShortcuts = |_, _| list(shortcuts::names());
    Val GetTagTable = |_, a| table::get_tag_table(arg(a, 0).to_pstr()).map_or(Sv::Undef, Sv::Table);
    Val AddTagToTable = |_, a| add_tag_to_table(a);
    Val GetTagInfo = get_tag_info;
    Val GetCompositeTagInfo = |_, a| composite::get_composite_tag_info(&arg(a, 0).to_text()).into();
    Val AddTagsToLookup = |_, a| {
        if let Some(t) = table_of(&arg(a, 0)) {
            table::add_tags_to_lookup(&t.name().to_text(), &arg(a, 1).to_text());
        }
        Sv::Undef
    };
    Val ExpandShortcuts = |_, a| {
        expand_shortcuts(a);
        Sv::Undef
    };
    Val Purge = |_, a| {
        table::purge(arg(a, 0).to_int());
        Sv::Undef
    };
    Val AddCompositeTags = |_, a| {
        let replace = arg(a, 1).truthy();
        match arg(a, 0) {
            tags if tags.is_ref() => table::add_composite_tags(CompositeSource::User(&tags), replace),
            module => table::add_composite_tags(CompositeSource::Module(&module.to_text()), replace),
        }
        Sv::Undef
    };
    Val ProcessDirectory = process_directory;
    Val MetadataPath = |et, _| et.metadata_path().into();
    Val IdentifyTrailer = |et, a| match arg(a, 1) {
        Sv::Raf(raf) => et.identify_trailer(&raf, arg(a, 2).to_int()).map(|dir| dir.to_sv()).into(),
        _ => Sv::Undef,
    };
    Process ProcessTrailers = |et, dir, _| et.process_trailers(dir);
    Val JpegMarkerName = |_, a| super::jpeg::jpeg_marker_name(arg(a, 0).to_int() as u8).into();
    Val ImageDataHash = image_data_hash;
    Val Init = |et, _| {
        et.init();
        Sv::Undef
    };
    Val ParseArguments = |et, a| {
        InfoArgs::parse(a.get(1..).unwrap_or_default(), true).apply(et);
        Sv::Undef
    };
    Val BuildCompositeTags = |et, a| {
        et.build_composite_tags(arg(a, 1).truthy());
        Sv::Undef
    };
    Val DoneExtract = |et, _| {
        et.done_extract();
        Sv::Undef
    };
    Ctx SetFoundTags = (|et, _| set_found_tags(et).swap_remove(0), |et, _| set_found_tags(et));
    Val ExtractBinary = |et, a| {
        et.extract_binary(arg(a, 1), arg(a, 2), opt_text(a, 3).as_deref()).into()
    };

    // ---- verbose output
    Val VPrint = |et, a| {
        et.vprint(arg(a, 1).to_int(), Sv::join("", a.get(2..).unwrap_or_default()));
        Sv::Undef
    };
    Val VerboseDir = |et, a| {
        et.verbose_dir_num(arg(a, 1).to_pstr(), arg(a, 2), &arg(a, 3));
        Sv::Undef
    };
    Val VerboseInfo = |et, a| {
        let id = arg(a, 1).defined().map(|id| TagId::from(&id.to_pstr()));
        let parms = parms(a.get(3..).unwrap_or_default());
        et.verbose_info(id.as_ref(), tag_ref(&arg(a, 2)).as_ref(), &parms);
        Sv::Undef
    };
    Val VerboseValue = |et, a| {
        et.verbose_value(arg(a, 1).to_pstr(), &arg(a, 2), &arg(a, 3).to_text());
        Sv::Undef
    };
    Process DumpTrailer = |et, dir, _| {
        et.dump_trailer(dir);
        1
    };
    Process DumpUnknownTrailer = |et, dir, _| {
        et.dump_unknown_trailer(dir.clone());
        1
    };
    Val HDump = |et, a| {
        let (pos, len, comment) = (arg(a, 1).to_int(), arg(a, 2).to_int(), arg(a, 3).to_pstr());
        let (tip, ifd) = (arg(a, 4).defined().map(|v| v.to_pstr()), opt_text(a, 6));
        et.hdump_bytes(pos, len, &comment, tip.as_deref(), arg(a, 5).to_int(), ifd.as_deref());
        Sv::Undef
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::registry::find_code;
    use crate::perl::collect_warnings;

    fn call(et: &mut ExifTool, name: &str, args: &[Sv]) -> Vec<Sv> {
        et.call_code_list(&find_code(&format!("Image::ExifTool::{name}")), &mut args.to_vec()).unwrap()
    }

    /// Result in list context, with "|" between the values.
    fn text(et: &mut ExifTool, name: &str, args: &[Sv]) -> String {
        let show = |v: &Sv| if v.is_undef() { "undef".into() } else { v.to_text().to_string() };
        call(et, name, args).iter().map(show).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn numbers() {
        let et = &mut ExifTool::new();
        set_order(Order::Big);
        let data = Sv::bin(b"\0\x01\xff\xfe\0\0\0\x03\x3f\x80\0\0".to_vec());
        let mut get = |name: &str, pos: i64| text(et, name, &[data.clone(), pos.into()]);
        assert_eq!((&get("Get16u", 0)[..], &get("Get16s", 2)[..], &get("Get8s", 3)[..]), ("1", "-2", "-2"));
        assert_eq!((&get("Get32u", 4)[..], &get("Get16uRev", 0)[..], &get("GetFloat", 8)[..]), ("3", "256", "1"));
        assert_eq!((&get("GetRational64u", 0)[..], &get("GetFixed16s", 2)[..]), ("43690", "-0.008"));
        // after the end
        assert_eq!((&get("Get16u", 11)[..], &get("Get32s", 20)[..]), ("undef", "undef"));
        // signed numbers are read in another way: with a position from the end, and with warnings about each
        // byte if the order must be changed
        let mut warnings = |order: Order, name: &str, pos: i64| {
            set_order(order);
            let (v, warnings) = collect_warnings(|| text(et, name, &[Sv::bin(b"abc".to_vec()), pos.into()]));
            (v, warnings.len())
        };
        let (native, other) = match cfg!(target_endian = "little") {
            true => (Order::Little, Order::Big),
            false => (Order::Big, Order::Little),
        };
        for (pos, first, second) in [(1, 0, 0), (2, 0, 0), (3, 0, 2), (4, 1, 4), (-5, 1, 2)] {
            assert_eq!(warnings(native, "Get16s", pos).1, first, "{pos}");
            assert_eq!(warnings(other, "Get16s", pos).1, second, "{pos}");
        }
        assert_eq!((warnings(other, "Get16s", -1).0, warnings(native, "Get16s", -1).0), ("25441".into(), "undef".into()));
        set_order(Order::Big);
        // lists, and the byte order
        assert_eq!(text(et, "SetByteOrder", &["LittleEndian".into()]), "MM");
        assert_eq!(text(et, "SetByteOrder", &["XX".into()]), "0");
        assert_eq!(text(et, "GetByteOrder", &[]), "II");
        assert_eq!(text(et, "ReadValue", &[data.clone(), 0.into(), "int16u".into(), 2.into()]), "256|65279");
        let code = find_code("Image::ExifTool::ReadValue");
        let joined = et.call_code(&code, &mut [data, 0.into(), "int16u".into(), 2.into()]).unwrap();
        assert_eq!(joined.to_text(), "256 65279");
        set_order(Order::Big);
    }

    #[test]
    fn options_and_text() {
        let et = &mut ExifTool::new();
        et.init();
        assert_eq!(text(et, "Options", &[Sv::Et, "Unknown".into(), 2.into()]), "0");
        assert_eq!(text(et, "Options", &[Sv::Et, "unknown".into()]), "2");
        let latin = Sv::from(&b"\xe9"[..]);
        assert_eq!(text(et, "Decode", &[Sv::Et, latin.clone(), "Latin".into()]), "\u{e9}");
        assert_eq!(text(et, "Encode", &[Sv::Et, "\u{e9}".into(), "UCS2".into(), "MM".into()]), "\0\u{fffd}");
        assert_eq!(text(et, "Decode", &[Sv::Undef, latin, "Latin".into(), Sv::Undef, "UTF8".into()]), "\u{e9}");
        assert_eq!(text(et, "Decode", &[Sv::Et, Sv::Undef, "Latin".into()]), "undef");
        assert_eq!(text(et, "GetFileType", &["a.raw".into()]), "RAW|TIFF");
        assert_eq!(text(et, "GetFileType", &["a.nef".into(), 1.into()]), "Nikon (RAW) Electronic Format");
    }

    #[test]
    fn tags() {
        let et = &mut ExifTool::new();
        et.init();
        assert_eq!(text(et, "FoundTag", &[Sv::Et, "MyTag".into(), "abc".into(), "G0".into(), "G1".into()]), "MyTag");
        assert_eq!(text(et, "GetValue", &[Sv::Et, "MyTag".into()]), "abc");
        assert_eq!(text(et, "GetValue", &[Sv::Et, "Other".into()]), "");
        let group = |et: &mut ExifTool, family: Sv| text(et, "GetGroup", &[Sv::Et, "MyTag".into(), family]);
        assert_eq!((&group(et, 1.into())[..], &group(et, "0:1".into())[..]), ("G1", "G0:G1"));
        assert!(group(et, Sv::Undef).starts_with("G0|G1|"));
        assert_eq!(text(et, "Warn", &[Sv::Et, "message".into(), 1.into()]), "1");
        assert_eq!(text(et, "GetValue", &[Sv::Et, "Warning".into()]), "[minor] message");
        text(et, "DeleteTag", &[Sv::Et, "MyTag".into()]);
        assert_eq!(text(et, "NextTagKey", &[Sv::Et, "MyTag".into()]), "undef");
        let info = call(et, "GetInfo", &[Sv::Et, "Warning".into(), "Make".into()]);
        let keys: Vec<_> = info[0].as_hash().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["Warning"]);
    }
}
