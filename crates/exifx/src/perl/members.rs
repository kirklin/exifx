// SPDX-License-Identifier: GPL-3.0-or-later
//! The members of the ExifTool object as Perl code sees them.
//!
//! In Perl the object is a hash, and some of its members are hashes too: `$$self{VALUE}{Make}`.
//! Those that are fields of [`ExifTool`] are represented by an [`EtPart`].

use super::{PStr, Sv};
use crate::engine::options::Options;
use crate::engine::tag::TagRef;
use crate::engine::{ExifTool, TagExtra};
use std::rc::Rc;

/// A member of the ExifTool object that is a hash.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum EtPart {
    /// `$$self{VALUE}`
    Value,
    /// `$$self{TAG_INFO}`
    TagInfo,
    /// `$$self{TAG_EXTRA}`
    TagExtra,
    /// `$$self{TAG_EXTRA}{$tag}`. (With the name itself, all values would be larger.)
    ExtraOf(Rc<PStr>),
    /// `$$self{OPTIONS}`
    Options,
    /// `$$self{FILE_ORDER}`
    FileOrder,
    /// `$$self{PRIORITY}`
    Priority,
    /// `$$self{DUPL_TAG}`
    DuplTag,
    /// `$$self{FOUND_DIR}`
    FoundDir,
    /// `$$self{HAS_DOC}`
    HasDoc,
    /// `$$self{WAS_WARNED}`
    WasWarned,
    /// `$$self{REQ_TAG_LOOKUP}`
    ReqTagLookup,
    /// `$$self{EXCL_TAG_LOOKUP}`
    ExclTagLookup,
    /// `$$self{DIR_COUNT}`
    DirCount,
    /// `$$self{PROCESSED}`
    Processed,
    /// `$$self{LOW_PRIORITY_DIR}`
    LowPriorityDir,
    /// `$$self{ALT_EXIFTOOL}`
    AltExifTool,
    /// `$$self{ADD_DIRS}`
    AddDirs,
    /// `$$self{EDIT_DIRS}`
    EditDirs,
    /// `$$self{DEL_GROUP}`
    DelGroup,
    /// `$$self{FORCE_WRITE}`
    ForceWrite,
    /// `$$self{WRITTEN}`
    Written,
}

/// All of them, by name.
const PARTS: [(&str, EtPart); 21] = [
    ("VALUE", EtPart::Value),
    ("TAG_INFO", EtPart::TagInfo),
    ("TAG_EXTRA", EtPart::TagExtra),
    ("OPTIONS", EtPart::Options),
    ("FILE_ORDER", EtPart::FileOrder),
    ("PRIORITY", EtPart::Priority),
    ("DUPL_TAG", EtPart::DuplTag),
    ("FOUND_DIR", EtPart::FoundDir),
    ("HAS_DOC", EtPart::HasDoc),
    ("WAS_WARNED", EtPart::WasWarned),
    ("REQ_TAG_LOOKUP", EtPart::ReqTagLookup),
    ("EXCL_TAG_LOOKUP", EtPart::ExclTagLookup),
    ("DIR_COUNT", EtPart::DirCount),
    ("PROCESSED", EtPart::Processed),
    ("LOW_PRIORITY_DIR", EtPart::LowPriorityDir),
    ("ALT_EXIFTOOL", EtPart::AltExifTool),
    ("ADD_DIRS", EtPart::AddDirs),
    ("EDIT_DIRS", EtPart::EditDirs),
    ("DEL_GROUP", EtPart::DelGroup),
    ("FORCE_WRITE", EtPart::ForceWrite),
    ("WRITTEN", EtPart::Written),
];

/// Members with a field that [`ExifTool::get`] knows, for `keys %$self`.
const FIELDS: [&str; 21] = [
    "FILENAME", "FILE_TYPE", "FILE_EXT", "TIFF_TYPE", "BASE", "DIR_NAME", "INDENT", "DOC_NUM", "DOC_COUNT",
    "SET_GROUP0", "SET_GROUP1", "NUM_FOUND", "PRIORITY_DIR", "EXIF_DATA", "EXIF_POS", "FIRST_EXIF_POS",
    "FILE_SEQUENCE", "FILES_WRITTEN", "PATH", "HTML_DUMP", "CHANGED",
];

fn part(name: &[u8]) -> Option<EtPart> {
    if !name.first().is_some_and(u8::is_ascii_uppercase) || name.iter().any(u8::is_ascii_lowercase) {
        return None;
    }
    PARTS.iter().find(|(n, _)| n.as_bytes() == name).map(|(_, p)| p.clone())
}

/// `$$self{$name}`
pub fn get(et: &mut ExifTool, name: &PStr) -> Sv {
    if let Some(p) = part(name) {
        return Sv::EtPart(p);
    }
    match &name[..] {
        b"FOUND_TAGS" => et.found_tags.as_ref().map_or(Sv::Undef, |l| l.iter().map(Sv::from).collect::<Vec<_>>().into()),
        b"REQUESTED_TAGS" => et.requested_tags.iter().map(Sv::from).collect::<Vec<_>>().into(),
        b"NO_LIST" => et.no_list.map(i64::from).into(),
        b"NO_UNKNOWN" => i64::from(et.no_unknown).into(),
        b"GLOBAL_TIME_OFFSET" => et.global_time_offset.clone().unwrap_or_default(),
        b"RAF" => et.raf.clone().map_or(Sv::Undef, Sv::Raf),
        _ => et.get(name),
    }
}

/// `$$self{$name} = $val`
pub fn set(et: &mut ExifTool, name: PStr, v: Sv) {
    if let Some(p) = part(&name) {
        // replacing the whole hash: only known from saving and restoring it
        if v.is_undef() {
            for k in part_keys(et, &p) {
                part_delete(et, &p, &k);
            }
        } else if let Sv::Hash(h) = &v {
            for (k, v) in h.borrow().iter() {
                part_set(et, &p, k.clone(), v.clone());
            }
        }
        return;
    }
    match &name[..] {
        b"PATH" => et.path = v.as_list().map(|l| l.iter().map(Sv::to_pstr).collect()).unwrap_or_default(),
        b"FOUND_TAGS" => et.found_tags = v.as_list().map(|l| l.iter().map(Sv::to_pstr).collect()),
        b"NO_LIST" => et.no_list = v.defined().map(|v| v.truthy()),
        b"NO_UNKNOWN" => et.no_unknown = v.truthy(),
        b"NUM_FOUND" => et.num_found = v.to_int(),
        b"EXIF_POS" => et.exif_pos = v.defined().map(|v| v.to_int()),
        b"FIRST_EXIF_POS" => et.first_exif_pos = v.defined().map(|v| v.to_int()),
        b"FILE_SEQUENCE" => et.file_sequence = v.to_int(),
        b"FILES_WRITTEN" => et.files_written = v.to_int(),
        b"GLOBAL_TIME_OFFSET" => et.global_time_offset = v.defined(),
        b"RAF" => {
            et.raf = match v {
                Sv::Raf(r) => Some(r),
                _ => None,
            }
        }
        _ => et.set(name, v),
    }
}

/// `delete $$self{$name}`
pub fn delete(et: &mut ExifTool, name: &PStr) -> Sv {
    let old = get(et, name);
    if et.members.remove(name).is_none() && (part(name).is_some() || old.is_defined()) {
        set(et, name.clone(), Sv::Undef);
    }
    old
}

/// `exists $$self{$name}`
pub fn exists(et: &mut ExifTool, name: &PStr) -> bool {
    part(name).is_some() || et.members.contains_key(name) || get(et, name).is_defined()
}

/// `keys %$self`
pub fn keys(et: &ExifTool) -> Vec<PStr> {
    let mut k: Vec<PStr> = PARTS.iter().map(|(n, _)| PStr::from(*n)).collect();
    k.extend(FIELDS.iter().filter(|n| et.get(n).is_defined()).map(|n| PStr::from(*n)));
    k.extend(et.members.keys().cloned());
    k
}

/// `$$self{NAME}{$key}`
pub fn part_get(et: &mut ExifTool, p: &EtPart, k: &PStr) -> Sv {
    let flag = |b: bool| if b { Sv::Int(1) } else { Sv::Undef };
    match p {
        EtPart::Value => et.value.get(k).cloned().unwrap_or_default(),
        EtPart::TagInfo => et.tag_info.get(k).cloned().map_or(Sv::Undef, Sv::Tag),
        EtPart::TagExtra => Sv::EtPart(EtPart::ExtraOf(Rc::new(k.clone()))),
        EtPart::ExtraOf(tag) => et.tag_extra.get(&**tag).map_or(Sv::Undef, |x| extra_get(x, k)),
        EtPart::Options => et.option(&k.to_text()),
        EtPart::FileOrder => et.file_order.get(k).map(|n| number(*n)).into(),
        EtPart::Priority => et.priority.get(k).copied().into(),
        EtPart::DuplTag => et.dupl_tag.get(k).copied().into(),
        EtPart::FoundDir => flag(et.found_dir.contains(k)),
        EtPart::HasDoc => flag(et.has_doc.contains(k)),
        EtPart::WasWarned => et.was_warned.get(k).copied().into(),
        EtPart::ReqTagLookup => flag(et.req_tag_lookup.contains(k)),
        EtPart::ExclTagLookup => flag(et.excl_tag_lookup.contains(k)),
        EtPart::DirCount => et.dir_count.get(k).copied().into(),
        EtPart::Processed => et.processed.get(&Sv::from(k).to_int()).cloned().into(),
        EtPart::LowPriorityDir => flag(et.low_priority_dir.contains(k)),
        EtPart::AltExifTool => et.alt_exiftool.get(k).cloned().map_or(Sv::Undef, Sv::EtObj),
        EtPart::AddDirs => et.w.add_dirs.get(k).cloned().flatten().into(),
        EtPart::EditDirs => et.w.edit_dirs.get(k).cloned().flatten().into(),
        EtPart::DelGroup => et.w.del_group.get(k).copied().into(),
        EtPart::ForceWrite => flag(et.w.force_write.contains(k)),
        EtPart::Written => et.w.written.get(k).copied().into(),
    }
}

/// `$$self{NAME}{$key} = $val`
pub fn part_set(et: &mut ExifTool, p: &EtPart, k: PStr, v: Sv) {
    fn set_in(set: &mut rustc_hash::FxHashSet<PStr>, k: PStr, v: &Sv) {
        if v.truthy() { set.insert(k) } else { set.remove(&k) };
    }
    match p {
        EtPart::Value => {
            // (the converted values are cached)
            et.both.remove(&k);
            et.value.insert(k, v);
        }
        EtPart::TagInfo => {
            let info: Option<TagRef> = match &v {
                Sv::Tag(t) => Some(t.clone()),
                Sv::Hash(_) => Some(crate::engine::tag::TagInfo::from_sv(&v).into_ref()),
                _ => None,
            };
            if let Some(t) = info {
                et.tag_info.insert(k, t);
            }
        }
        EtPart::TagExtra => {
            let mut x = TagExtra::default();
            if let Sv::Hash(h) = &v {
                for (k, v) in h.borrow().iter() {
                    extra_set(&mut x, k, v.clone());
                }
            }
            et.tag_extra.insert(k, x);
        }
        EtPart::ExtraOf(tag) => extra_set(et.tag_extra.entry(PStr::clone(tag)).or_default(), &k, v),
        EtPart::Options => {
            et.set_option(&k.to_text(), v);
        }
        EtPart::FileOrder => {
            et.file_order.insert(k, v.to_num());
        }
        EtPart::Priority => {
            et.priority.insert(k, v.to_int());
        }
        EtPart::DuplTag => {
            et.dupl_tag.insert(k, v.to_int());
        }
        EtPart::FoundDir => set_in(&mut et.found_dir, k, &v),
        EtPart::HasDoc => set_in(&mut et.has_doc, k, &v),
        EtPart::WasWarned => {
            et.was_warned.insert(k, v.to_int());
        }
        EtPart::ReqTagLookup => set_in(&mut et.req_tag_lookup, k, &v),
        EtPart::ExclTagLookup => set_in(&mut et.excl_tag_lookup, k, &v),
        EtPart::DirCount => {
            et.dir_count.insert(k, v.to_int());
        }
        EtPart::Processed => {
            et.processed.insert(Sv::from(k).to_int(), v.to_pstr());
        }
        EtPart::LowPriorityDir => set_in(&mut et.low_priority_dir, k, &v),
        EtPart::AltExifTool => {
            if let Sv::EtObj(o) = v {
                et.alt_exiftool.insert(k, o);
            }
        }
        EtPart::AddDirs => {
            et.w.add_dirs.insert(k, v.defined().map(|v| v.to_pstr()));
        }
        EtPart::EditDirs => {
            et.w.edit_dirs.insert(k, v.defined().map(|v| v.to_pstr()));
        }
        EtPart::DelGroup => {
            et.w.del_group.insert(k, v.to_int());
        }
        EtPart::ForceWrite => set_in(&mut et.w.force_write, k, &v),
        EtPart::Written => {
            et.w.written.insert(k, v.to_int());
        }
    }
}

/// `delete $$self{NAME}{$key}`
pub fn part_delete(et: &mut ExifTool, p: &EtPart, k: &PStr) -> Sv {
    let old = part_get(et, p, k);
    match p {
        EtPart::Value => {
            et.both.remove(k);
            et.value.remove(k);
        }
        EtPart::TagInfo => drop(et.tag_info.remove(k)),
        EtPart::TagExtra => drop(et.tag_extra.remove(k)),
        EtPart::ExtraOf(tag) => {
            if let Some(x) = et.tag_extra.get_mut(&**tag) {
                extra_set(x, k, Sv::Undef);
            }
        }
        EtPart::FileOrder => drop(et.file_order.remove(k)),
        EtPart::Priority => drop(et.priority.remove(k)),
        EtPart::DuplTag => drop(et.dupl_tag.remove(k)),
        EtPart::WasWarned => drop(et.was_warned.shift_remove(k)),
        EtPart::DirCount => drop(et.dir_count.remove(k)),
        EtPart::Processed => drop(et.processed.remove(&Sv::from(k).to_int())),
        EtPart::AltExifTool => drop(et.alt_exiftool.shift_remove(k)),
        EtPart::AddDirs => drop(et.w.add_dirs.shift_remove(k)),
        EtPart::EditDirs => drop(et.w.edit_dirs.shift_remove(k)),
        EtPart::DelGroup => drop(et.w.del_group.shift_remove(k)),
        EtPart::Written => drop(et.w.written.remove(k)),
        // setting these to undef removes them
        p => part_set(et, p, k.clone(), Sv::Undef),
    }
    old
}

/// `exists $$self{NAME}{$key}`
pub fn part_exists(et: &mut ExifTool, p: &EtPart, k: &PStr) -> bool {
    match p {
        EtPart::Value => et.value.contains_key(k),
        EtPart::TagExtra => et.tag_extra.contains_key(k),
        // (the parent of the topmost directory is undefined)
        EtPart::AddDirs => et.w.add_dirs.contains_key(k),
        EtPart::EditDirs => et.w.edit_dirs.contains_key(k),
        EtPart::Options => Options::NAMES.contains(&&*k.to_text()) || et.option(&k.to_text()).is_defined(),
        p => part_get(et, p, k).is_defined(),
    }
}

/// `keys %{$$self{NAME}}`
pub fn part_keys(et: &ExifTool, p: &EtPart) -> Vec<PStr> {
    match p {
        // (in the order in which tags were found)
        EtPart::Value => by_order(et, et.value.keys()),
        EtPart::TagInfo => by_order(et, et.tag_info.keys()),
        EtPart::TagExtra => by_order(et, et.tag_extra.keys()),
        EtPart::FileOrder => by_order(et, et.file_order.keys()),
        EtPart::Priority => by_order(et, et.priority.keys()),
        EtPart::ExtraOf(tag) => et.tag_extra.get(&**tag).map(extra_keys).unwrap_or_default(),
        EtPart::Options => Options::NAMES.iter().map(|n| PStr::from(*n)).collect(),
        EtPart::DuplTag => et.dupl_tag.keys().cloned().collect(),
        EtPart::FoundDir => et.found_dir.iter().cloned().collect(),
        EtPart::HasDoc => et.has_doc.iter().cloned().collect(),
        EtPart::WasWarned => et.was_warned.keys().cloned().collect(),
        EtPart::ReqTagLookup => et.req_tag_lookup.iter().cloned().collect(),
        EtPart::ExclTagLookup => et.excl_tag_lookup.iter().cloned().collect(),
        EtPart::DirCount => et.dir_count.keys().cloned().collect(),
        EtPart::Processed => et.processed.keys().map(|k| PStr::from(k.to_string())).collect(),
        EtPart::LowPriorityDir => et.low_priority_dir.iter().cloned().collect(),
        EtPart::AltExifTool => et.alt_exiftool.keys().cloned().collect(),
        EtPart::AddDirs => et.w.add_dirs.keys().cloned().collect(),
        EtPart::EditDirs => et.w.edit_dirs.keys().cloned().collect(),
        EtPart::DelGroup => et.w.del_group.keys().cloned().collect(),
        EtPart::ForceWrite => et.w.force_write.iter().cloned().collect(),
        EtPart::Written => et.w.written.keys().cloned().collect(),
    }
}

fn by_order<'a>(et: &ExifTool, keys: impl Iterator<Item = &'a PStr>) -> Vec<PStr> {
    let mut k: Vec<(f64, PStr)> = keys.map(|k| (et.file_order.get(k).copied().unwrap_or(0.0), k.clone())).collect();
    k.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    k.into_iter().map(|(_, k)| k).collect()
}

/// An order as Perl would have it: a whole number is an integer.
fn number(n: f64) -> Sv {
    if n == n.trunc() && n.abs() < 1e15 { Sv::Int(n as i64) } else { Sv::Num(n) }
}

// ---- $$self{TAG_EXTRA}{$tag} -------------------------------------------------------------------

/// Names of the values that have a field in [`TagExtra`].
const GROUPS: [(&str, i64); 6] = [("G0", 0), ("G1", 1), ("G3", 3), ("G5", 5), ("G6", 6), ("G8", 8)];

fn extra_get(x: &TagExtra, k: &PStr) -> Sv {
    if let Some((_, family)) = GROUPS.iter().find(|(n, _)| *k == *n) {
        return x.group(*family).cloned().into();
    }
    match &k[..] {
        b"BinVal" => x.bin_val.clone().into(),
        b"Rational" => x.rational.clone().into(),
        b"NoList" => x.no_list.clone().into(),
        b"NoListDel" => if x.no_list_del { Sv::Int(1) } else { Sv::Undef },
        _ => x.get(&k.to_text()),
    }
}

fn extra_set(x: &mut TagExtra, k: &PStr, v: Sv) {
    let name = v.clone().defined().map(|v| v.to_pstr());
    match &k[..] {
        b"G0" => x.g0 = name,
        b"G1" => x.g1 = name,
        b"G3" => x.g3 = name,
        b"G5" => x.g5 = name,
        b"G6" => x.g6 = name,
        b"G8" => x.g8 = name,
        b"BinVal" => x.bin_val = name,
        b"Rational" => x.rational = name,
        b"NoList" => x.no_list = v.as_list().map(|l| l.clone()),
        b"NoListDel" => x.no_list_del = v.truthy(),
        _ => {
            // (the names of all others are known in advance: they are few, so they can be kept)
            let old = x.other.iter().position(|(n, _)| *k == *n);
            match (old, v.is_undef()) {
                (Some(i), true) => drop(x.other.remove(i)),
                (Some(i), false) => x.other[i].1 = v,
                (None, true) => {}
                (None, false) => x.other.push((static_name(&k.to_text()), v)),
            }
        }
    }
}

fn extra_keys(x: &TagExtra) -> Vec<PStr> {
    let mut keys: Vec<PStr> =
        GROUPS.iter().filter(|(_, f)| x.group(*f).is_some()).map(|(n, _)| PStr::from(*n)).collect();
    for (name, set) in [
        ("BinVal", x.bin_val.is_some()),
        ("Rational", x.rational.is_some()),
        ("NoList", x.no_list.is_some()),
        ("NoListDel", x.no_list_del),
    ] {
        if set {
            keys.push(name.into());
        }
    }
    keys.extend(x.other.iter().map(|(n, _)| PStr::from(*n)));
    keys
}

/// A name that lives as long as the program. Each one is only stored once.
pub fn static_name(name: &str) -> &'static str {
    use std::cell::RefCell;
    thread_local! {
        static NAMES: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }
    NAMES.with(|l| {
        let mut l = l.borrow_mut();
        if let Some(n) = l.iter().find(|n| **n == name) {
            return *n;
        }
        let n: &'static str = Box::leak(name.to_string().into_boxed_str());
        l.push(n);
        n
    })
}
