// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions and methods of ExifTool.pm by their Perl name, for expressions in tag tables, on
//! the command line and in configuration files. The arguments are the same as in Perl.

use super::binary::{self, Order};
use super::charset::TextOrder;
use super::found::TagArg;
use super::info::Info;
use super::value::ValueType;
use super::{filetype, globals, lists, shortcuts, table, EtHandle, ExifTool};
use crate::engine::extract::Source;
use crate::engine::raf::Raf;
use crate::engine::tag::TagRef;
use crate::perl::{die, symtab, wants_list, warn, PStr, Sv};

fn arg(a: &[Sv], i: usize) -> Sv {
    a.get(i).cloned().unwrap_or_default()
}

fn text(a: &[Sv], i: usize) -> PStr {
    a.get(i).map(Sv::to_pstr).unwrap_or_default()
}

fn string(a: &[Sv], i: usize) -> String {
    text(a, i).to_text().into_owned()
}

/// An argument that may be left out.
fn optional(a: &[Sv], i: usize) -> Option<String> {
    a.get(i).filter(|v| v.is_defined()).map(|v| v.to_text())
}

/// The result of a function that returns a list in list context, and otherwise the given value.
fn by_context(list: impl FnOnce() -> Vec<Sv>, scalar: impl FnOnce(Vec<Sv>) -> Sv) -> Vec<Sv> {
    let list = list();
    if wants_list() { list } else { vec![scalar(list)] }
}

// ---- numbers in binary data -----------------------------------------------------------------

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

/// `Get16s($dataPt, $pos)`, written with `substr` in Perl: a negative position counts from the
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

/// `Set16u($val, $dataPt, $pos)`: the value is also written to the data if this is given.
fn packed(a: &[Sv], bytes: impl AsRef<[u8]>) -> Sv {
    let bytes = PStr::from(bytes.as_ref());
    if let Some(Sv::Ref(r)) = a.get(1) {
        let mut data = r.borrow().to_pstr().into_vec();
        let pos = arg(a, 2).to_int();
        let pos = if pos < 0 { pos + data.len() as i64 } else { pos };
        match usize::try_from(pos) {
            Ok(p) if p <= data.len() => {
                let end = (p + bytes.len()).min(data.len());
                data.splice(p..end, bytes.iter().copied());
                *r.borrow_mut() = data.into();
            }
            _ => return die("substr outside of string".into()),
        }
    }
    bytes.into()
}

fn read_value(a: &[Sv]) -> Vec<Sv> {
    let data = arg(a, 0).data();
    let number = |i: usize| a.get(i).filter(|v| v.is_defined()).map(Sv::to_int);
    let offset = arg(a, 1).to_int();
    if wants_list() {
        return binary::read_values(&data, offset, text(a, 2), number(3), number(4));
    }
    vec![binary::read_value(&data, offset, text(a, 2), number(3), number(4))]
}

// ---- methods ----------------------------------------------------------------------------------

/// Byte order in the arguments of `Decode` and `Encode`.
fn text_order(v: &Sv) -> TextOrder {
    if v.str_eq("Unknown") {
        return TextOrder::Unknown;
    }
    v.as_pstr().and_then(Order::parse).into()
}

fn decode(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let val = text(a, 1);
    let (from, to) = (optional(a, 2), optional(a, 4));
    et.decode_to(&val, from.as_deref(), text_order(&arg(a, 3)), to.as_deref(), text_order(&arg(a, 5))).into()
}

/// `$self->Options($name)`, or `$self->Options($name => $value, ...)`
fn options(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let mut old = Sv::Undef;
    for pair in a.get(1..).unwrap_or_default().chunks(2) {
        let name = pair[0].to_text();
        old = match pair.get(1) {
            Some(v) => et.set_option(&name, v.clone()),
            None => et.option(&name),
        };
    }
    old
}

/// `$self->GetValue($tag, $type)`
fn get_value(et: &mut ExifTool, a: &[Sv]) -> Vec<Sv> {
    let ty = match &string(a, 2)[..] {
        "PrintConv" => Some(ValueType::PrintConv),
        "ValueConv" => Some(ValueType::ValueConv),
        "Both" => Some(ValueType::Both),
        "Raw" => Some(ValueType::Raw),
        "Bin" => Some(ValueType::Bin),
        "Rational" => Some(ValueType::Rational),
        _ => None,
    };
    if wants_list() {
        return et.get_values(text(a, 1), ty);
    }
    vec![et.get_value(text(a, 1), ty)]
}

/// `$self->GetGroup($tag, $family)`
fn get_group(et: &mut ExifTool, a: &[Sv]) -> Vec<Sv> {
    let key = text(a, 1);
    let info: Option<TagRef> = match arg(a, 1) {
        Sv::Tag(t) => Some(t),
        _ => None,
    };
    let family = arg(a, 2);
    let is_spec = family.as_pstr().is_some_and(|f| f.iter().any(|c| !c.is_ascii_digit()) && *f != "-1");
    if is_spec {
        let family = family.to_text();
        return vec![match &info {
            Some(t) => et.get_group_spec(t, &family),
            None => et.get_group_spec(&key, &family),
        }
        .into()];
    }
    let number = family.clone().defined().map(|f| f.to_int());
    if (number.is_none() || number == Some(-1)) && wants_list() {
        let extended = number == Some(-1);
        let list = match &info {
            Some(t) => et.get_all_groups_of(t, extended),
            None => et.get_all_groups_of(&key, extended),
        };
        return list.into_iter().map(Sv::from).collect();
    }
    let number = number.unwrap_or(0);
    vec![match &info {
        Some(t) => et.get_group(t, number),
        None => et.get_group(&key, number),
    }
    .into()]
}

/// `$self->FoundTag($tag, $value)`
fn found_tag(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let val = arg(a, 2);
    match arg(a, 1) {
        Sv::Tag(t) => et.found_tag(&t, val).into(),
        name => et.found_tag(TagArg::from(name.to_pstr()), val).into(),
    }
}

/// `$self->Warn($message, $ignorable)`
fn warn_method(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let r = match arg(a, 2) {
        v if v.truthy() => et.warn_minor(text(a, 1), v.to_int()),
        _ => et.warn(text(a, 1)),
    };
    Sv::from(i64::from(r))
}

/// The data in a file that has been opened by Perl code, from the current position.
fn rest_of_file(g: &symtab::Glob) -> PStr {
    let mut data = Vec::new();
    if let Some(f) = g.io() {
        while let Some(part) = f.read(1 << 20).filter(|p| !p.is_empty()) {
            data.extend_from_slice(&part);
        }
    }
    data.into()
}

/// A file or data to be read: name, reference to data, or file handle.
fn source(v: &Sv) -> Source {
    match v {
        Sv::Ref(r) => match &*r.borrow() {
            Sv::Glob(g) => Source::Raf(Raf::from_data(rest_of_file(g))),
            data => Source::Raf(Raf::from_data(data.to_pstr())),
        },
        v => Source::File(v.to_pstr()),
    }
}

/// Arguments of `ImageInfo` and `GetInfo` after the file: names of tags, references to lists of
/// them, and references to hashes with options.
struct InfoArgs {
    source: Option<Source>,
    tags: Vec<String>,
    /// Lists for the names of the tags that are found.
    lists: Vec<Sv>,
    options: Vec<(String, Sv)>,
}

impl InfoArgs {
    fn new(args: &[Sv], with_source: bool) -> InfoArgs {
        let mut r = InfoArgs { source: None, tags: Vec::new(), lists: Vec::new(), options: Vec::new() };
        for v in args {
            match v {
                Sv::Hash(h) => r.options.extend(h.borrow().iter().map(|(k, v)| (k.to_text().into_owned(), v.clone()))),
                Sv::Array(l) => {
                    r.tags.extend(l.borrow().iter().map(Sv::to_text));
                    r.lists.push(v.clone());
                }
                _ if with_source && r.source.is_none() => r.source = Some(source(v)),
                v => r.tags.push(v.to_text()),
            }
        }
        r
    }

    /// Call a function with these options, which gives values and the names of the tags.
    fn run(self, et: &mut ExifTool, f: impl FnOnce(&mut ExifTool, &[&str]) -> (Info, Vec<PStr>)) -> Sv {
        let options: Vec<(&str, Sv)> = self.options.iter().map(|(k, v)| (&k[..], v.clone())).collect();
        let tags: Vec<&str> = self.tags.iter().map(|t| &t[..]).collect();
        let (info, found) = et.with_options(&options, |et| f(et, &tags));
        if let Some(Sv::Array(l)) = self.lists.first() {
            *l.borrow_mut() = found.into_iter().map(Sv::from).collect();
        }
        let mut h = crate::perl::sv::Hv::new();
        for (k, v) in info.iter() {
            h.insert(k.clone(), v.clone());
        }
        Sv::hash(h)
    }
}

/// `$self->ImageInfo($file, ...)`, or `ImageInfo($file, ...)`
fn image_info(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let (method, rest) = match a.first() {
        Some(Sv::Et) => (true, &a[1..]),
        Some(v) if v.str_eq("Image::ExifTool") => (false, &a[1..]),
        _ => (false, a),
    };
    let mut args = InfoArgs::new(rest, true);
    let Some(src) = args.source.take() else { return Sv::Undef };
    let run = |et: &mut ExifTool| {
        args.run(et, |et, tags| {
            et.extract_file(src, tags);
            et.get_info_list()
        })
    };
    if method { run(et) } else { run(&mut ExifTool::new()) }
}

/// `$self->ExtractInfo($file, ...)`
fn extract_info(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let mut args = InfoArgs::new(a.get(1..).unwrap_or_default(), true);
    let src = args.source.take();
    // extracting information from embedded data (`$self->ExtractInfo(\$val, { ReEntry => 1 })`)
    let again = args.options.iter().any(|(k, v)| k == "ReEntry" && v.truthy());
    let r = match src {
        Some(Source::Raf(raf)) if again => et.extract_embedded(raf),
        Some(src) => {
            let tags: Vec<&str> = args.tags.iter().map(|t| &t[..]).collect();
            let options: Vec<(&str, Sv)> = args.options.iter().map(|(k, v)| (&k[..], v.clone())).collect();
            et.with_options(&options, |et| et.extract_file(src, &tags))
        }
        None => et.extract_info(),
    };
    Sv::from(i64::from(r))
}

/// `$self->GetInfo(...)`
fn get_info(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let args = InfoArgs::new(a.get(1..).unwrap_or_default(), false);
    args.run(et, |et, tags| if tags.is_empty() { et.get_info_list() } else { et.get_info_list_for(tags) })
}

fn names(list: Vec<PStr>) -> Vec<Sv> {
    list.into_iter().map(Sv::from).collect()
}

/// (these return a reference to an array... or the number of items in scalar context)
fn count(list: Vec<Sv>) -> Sv {
    list.len().into()
}

/// `$self->NextTagKey($key)`: next instance of a tag. The variable is changed.
fn next_tag_key(et: &mut ExifTool, a: &mut [Sv]) -> Sv {
    let key = text(a, 1);
    match et.next_tag_key(&key) {
        Some(k) => {
            if let Some(v) = a.get_mut(1) {
                *v = k.into();
            }
            Sv::Int(1)
        }
        None => Sv::Int(0),
    }
}

crate::subs! { "Image::ExifTool" =>
    // ---- numbers in binary data
    Val GetByteOrder = |_, _| binary::byte_order().name().into();
    Val SetByteOrder = |_, a| Sv::from(i64::from(binary::set_byte_order(text(a, 0))));
    Val ToggleByteOrder = |_, _| { binary::toggle_byte_order(); Sv::Int(1) };
    Val Get8s = |_, a| unpacked(a, 1, |d, p| binary::get8s(d, p));
    Val Get8u = |_, a| unpacked(a, 1, |d, p| binary::get8u(d, p));
    Val Get16s = |_, a| from_substr(a, 2, |d, p| binary::get16s(d, p));
    Val Get16u = |_, a| unpacked(a, 2, |d, p| binary::get16u(d, p));
    Val Get32s = |_, a| from_substr(a, 4, |d, p| binary::get32s(d, p));
    Val Get32u = |_, a| unpacked(a, 4, |d, p| binary::get32u(d, p));
    Val Get64s = |_, a| from_substr(a, 8, |d, p| binary::get64s(d, p));
    Val Get64u = |_, a| from_substr(a, 8, |d, p| binary::get64u_sv(d, p));
    Val GetFloat = |_, a| from_substr(a, 4, |d, p| binary::get_float(d, p));
    Val GetDouble = |_, a| from_substr(a, 8, |d, p| binary::get_double(d, p));
    Val GetExtended = |_, a| from_substr(a, 10, |d, p| binary::get_extended(d, p));
    Val Get16uRev = |_, a| unpacked(a, 2, |d, p| binary::get16u_rev(d, p));
    Val Get32uRev = |_, a| unpacked(a, 4, |d, p| binary::get32u_rev(d, p));
    Val GetRational32s = |_, a| from_substr(a, 4, |d, p| binary::get_rational32s(d, p));
    Val GetRational32u = |_, a| unpacked(a, 4, |d, p| binary::get_rational32u(d, p));
    Val GetRational64s = |_, a| from_substr(a, 8, |d, p| binary::get_rational64s(d, p));
    Val GetRational64u = |_, a| unpacked(a, 8, |d, p| binary::get_rational64u(d, p));
    Val GetFixed16s = |_, a| from_substr(a, 2, |d, p| binary::get_fixed16s(d, p));
    Val GetFixed16u = |_, a| unpacked(a, 2, |d, p| binary::get_fixed16u(d, p));
    Val GetFixed32s = |_, a| from_substr(a, 4, |d, p| binary::get_fixed32s(d, p));
    Val GetFixed32u = |_, a| unpacked(a, 4, |d, p| binary::get_fixed32u(d, p));
    Val GetFixed64s = |_, a| from_substr(a, 8, |d, p| binary::get_fixed64s(d, p));
    Val Set8s = |_, a| packed(a, [arg(a, 0).to_int() as u8]);
    Val Set8u = |_, a| packed(a, [arg(a, 0).to_int() as u8]);
    Val Set16s = |_, a| packed(a, binary::set16(arg(a, 0).to_int()));
    Val Set16u = |_, a| packed(a, binary::set16(arg(a, 0).to_int()));
    Val Set16uRev = |_, a| packed(a, binary::set16_rev(arg(a, 0).to_int()));
    Val Set32s = |_, a| packed(a, binary::set32(arg(a, 0).to_int()));
    Val Set32u = |_, a| packed(a, binary::set32(arg(a, 0).to_int()));
    Val SetFloat = |_, a| packed(a, binary::set_float(arg(a, 0).to_num()));
    Val SetDouble = |_, a| packed(a, binary::set_double(arg(a, 0).to_num()));
    List ReadValue = |_, a| read_value(a);
    Val FormatSize = |_, a| binary::format_size(text(a, 0)).into();

    // ---- options, messages and text
    Val new = |_, _| Sv::EtObj(EtHandle::new(ExifTool::new()));
    Val Options = |et, a| options(et, a);
    Val ClearOptions = |et, _| { et.clear_options(); Sv::Undef };
    Val Warn = |et, a| warn_method(et, a);
    Val WarnOnce = |et, a| warn_method(et, a);
    Val Error = |et, a| Sv::from(i64::from(et.error_minor(text(a, 1), arg(a, 2).truthy())));
    Val SetWarning = |_, a| { globals::set_warning(arg(a, 0).defined().map(|v| v.to_pstr())); Sv::Undef };
    Val GetWarning = |_, _| globals::get_warning().into();
    Val CleanWarning = |_, a| {
        let w = arg(a, 0).defined().map(|v| v.to_pstr());
        globals::clean_warning(w.as_deref().map(|w| &w[..])).into()
    };
    Val VPrint = |et, a| {
        if et.verbose() > arg(a, 1).to_int() {
            for v in a.get(2..).unwrap_or_default() {
                et.vprint(arg(a, 1).to_int(), v.to_pstr());
            }
        }
        Sv::Undef
    };
    Val Decode = |et, a| decode(et, a);
    Val Encode = |et, a| {
        let to = string(a, 2);
        et.encode(&text(a, 1), &to, text_order(&arg(a, 3))).into()
    };
    Val HDump = |et, a| {
        let (tip, ifd) = (optional(a, 4), optional(a, 6));
        et.hdump(arg(a, 1).to_int(), arg(a, 2).to_int(), &string(a, 3), tip.as_deref(), arg(a, 5).to_int(), ifd.as_deref());
        Sv::Undef
    };
    Val TimeNow = |et, a| et.time_now(arg(a, 1).truthy()).into();

    // ---- extracted information
    Val ImageInfo = |et, a| image_info(et, a);
    Val ExtractInfo = |et, a| extract_info(et, a);
    Val GetInfo = |et, a| get_info(et, a);
    List GetValue = |et, a| get_value(et, a);
    List GetGroup = |et, a| get_group(et, a);
    List GetFoundTags = |et, a| by_context(
        || names(et.get_found_tags(optional(a, 1).as_deref(), optional(a, 2).as_deref())), count);
    List GetRequestedTags = |et, _| by_context(|| names(et.get_requested_tags().to_vec()), count);
    Val GetDescription = |et, a| et.get_description(&text(a, 1)).into();
    Val GetTableName = |et, a| et.get_table_name(&text(a, 1)).into();
    Val GetTagIndex = |et, a| et.get_tag_index(&text(a, 1)).into();
    List GetTagID = |et, a| {
        let (id, lang) = et.get_tag_id(&text(a, 1));
        let id = id.map_or(Sv::str(""), |id| id.to_sv());
        if wants_list() { vec![id, lang.into()] } else { vec![id] }
    };
    Mut NextTagKey = next_tag_key;
    Val FoundTag = |et, a| found_tag(et, a);
    Val HandleTag = |et, a| match arg(a, 1) {
        Sv::Table(t) => et.handle_tag(t, text(a, 2), arg(a, 3)).into(),
        _ => Sv::Undef,
    };
    Val DeleteTag = |et, a| { et.delete_tag(&text(a, 1)); Sv::Undef };
    Val SetGroup = |et, a| {
        match arg(a, 3).defined() {
            Some(family) => et.set_group_family(&text(a, 1), text(a, 2), family.to_int()),
            None => et.set_group(&text(a, 1), text(a, 2)),
        }
        Sv::Undef
    };
    Val SetPriorityDir = |et, _| { et.set_priority_dir(); Sv::Undef };
    Val SetFileType = |et, a| {
        et.set_file_type_to(optional(a, 1).as_deref(), optional(a, 2).as_deref(), optional(a, 3).as_deref());
        Sv::Undef
    };
    Val OverrideFileType = |et, a| {
        et.override_file_type(&string(a, 1), optional(a, 2).as_deref(), optional(a, 3).as_deref());
        Sv::Undef
    };
    Val ModifyMimeType = |et, a| { et.modify_mime_type(&string(a, 1)); Sv::Undef };

    // ---- tables and lists
    Val GetTagTable = |_, a| table::get_tag_table(text(a, 0)).map_or(Sv::Undef, Sv::Table);
    Val AddUserDefinedTags = |_, _| Sv::Int(0); // TODO(port)
    Val LoadAllTables = |_, _| { lists::load_all_tables(); Sv::Undef };
    List GetFileType = |_, a| by_context(
        || names(filetype::get_file_types(&text(a, 0), false)),
        |_| filetype::get_file_type(&text(a, 0)).into());
    Val GetFileExtension = |_, a| filetype::get_file_extension(&text(a, 0)).into();
    Val CanWrite = |_, a| filetype::can_write(&text(a, 0)).map_or(Sv::Undef, |b| Sv::from(i64::from(b)));
    Val CanCreate = |_, a| filetype::can_create(&text(a, 0)).map_or(Sv::Undef, |b| Sv::from(i64::from(b)));
    List GetShortcuts = |_, _| by_context(|| names(shortcuts::names()), count);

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
    Val NewGUID = |_, _| super::generate::new_guid().into();
    Val NewUUID = |_, _| super::generate::new_uuid().into();
}
