// SPDX-License-Identifier: GPL-3.0-or-later
//! Internal functions for writing that Perl code can call: `WriteDirectory`, `GetNewValueHash` and others.
//!
//! They aren't documented, but configuration files with an own `WRITE_PROC` use them. A new value
//! (`$nvHash`) is a hash with the contents of a [`NewValue`]. It is a copy: changing it has no effect.

use super::image_data::ImageBlock;
use super::new_value::{NewValue, NvRef};
use crate::engine::binary::Order;
use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::table::{get_lang_info, Table};
use crate::engine::tag::{TagId, TagRef};
use crate::engine::value::ValueType;
use crate::engine::ExifTool;
use crate::perl::{Hv, PStr, Sv};

/// An argument (undef if it is missing).
fn arg(a: &[Sv], i: usize) -> Sv {
    a.get(i).cloned().unwrap_or_default()
}

fn text(a: &[Sv], i: usize) -> Option<PStr> {
    arg(a, i).defined().map(|v| v.to_pstr())
}

fn table(a: &[Sv], i: usize) -> Option<Table> {
    match a.get(i) {
        Some(Sv::Table(t)) => Some(*t),
        _ => None,
    }
}

fn tag(a: &[Sv], i: usize) -> Option<TagRef> {
    match a.get(i) {
        Some(Sv::Tag(t)) => Some(t.clone()),
        _ => None,
    }
}

/// A new value as Perl code sees it.
fn new_value_hash(nv: &NewValue) -> Sv {
    let mut h = Hv::new();
    let mut put = |name: &str, v: Sv| {
        if v.is_defined() {
            h.insert(name.into(), v);
        }
    };
    let flag = |b: bool| if b { Sv::Int(1) } else { Sv::Undef };
    put("TagInfo", Sv::Tag(nv.tag.clone()));
    put("WriteGroup", nv.write_group().into());
    put("IsNVH", Sv::Int(1));
    put("Order", nv.order.get().into());
    put("Value", nv.value.borrow().clone().into());
    put("DelValue", nv.del_value.borrow().clone().into());
    put("IsCreating", nv.is_creating.get().into());
    put("EditOnly", flag(nv.edit_only.get()));
    put("CreateOnly", flag(nv.create_only.get()));
    put("NoReplace", flag(nv.no_replace.get()));
    put("AddBefore", nv.add_before.get().into());
    put("Shift", nv.shift.borrow().clone());
    put("ShiftOffset", nv.shift_offset.borrow().clone());
    put("Save", Some(nv.save.get()).filter(|n| *n != 0).into());
    let groups = nv.create_groups.borrow().borrow().iter().map(|g| (g.clone(), Sv::Int(1))).collect::<Hv>();
    put("CreateGroups", Some(groups).filter(|g| !g.is_empty()).map(Sv::hash).into());
    put("Next", nv.next().map(|next| new_value_hash(&next)).into());
    // (SetNewValue sets this even if no group was specified)
    if let Some(group) = nv.want_group.borrow().clone() {
        h.insert("WantGroup".into(), group.into());
    }
    Sv::hash(h)
}

/// The new value that belongs to a hash made by [`new_value_hash`].
pub(super) fn find_new_value(et: &ExifTool, hash: &Sv) -> Option<NvRef> {
    let Sv::Tag(tag) = hash.get("TagInfo") else { return None };
    let order = hash.get("Order").to_int();
    let mut next = et.get_new_value_hash(&tag, None);
    while let Some(nv) = next {
        if nv.order.get() == order {
            return Some(nv);
        }
        next = nv.next();
    }
    None
}

/// `$self->GetNewValue($tag, \$nvHash)` stores the entry with the values in the variable.
pub(super) fn store_new_value(place: &Sv, nv: Option<&NvRef>) {
    if let Sv::Ref(r) = place {
        *r.borrow_mut() = nv.map(|nv| new_value_hash(nv)).into();
    }
}

/// `$self->GetNewValueHash($tagInfo, $writeGroup, $option, $protectSaved, $deleting)`
fn get_new_value_hash(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let Some(tag) = tag(a, 1) else { return Sv::Undef };
    let group = text(a, 2).unwrap_or_default();
    let protect = arg(a, 4).defined().map(|n| n.to_int());
    let nv = match &arg(a, 3).to_pstr()[..] {
        b"create" => et.create_new_value(&tag, &group, protect, arg(a, 5).truthy()),
        b"delete" => {
            et.delete_new_value(&tag, &group, protect);
            None
        }
        _ => et.get_new_value_hash(&tag, Some(&group)),
    };
    nv.map(|nv| new_value_hash(&nv)).into()
}

/// `$self->IsOverwriting($nvHash, $value)`. The new value is updated when it is shifted.
fn is_overwriting(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let hash = arg(a, 1);
    let Some(nv) = find_new_value(et, &hash) else { return Sv::Int(0) };
    let result = et.is_overwriting(&nv, a.get(2).filter(|v| v.is_defined()));
    if let (Sv::Hash(old), Sv::Hash(new)) = (&hash, new_value_hash(&nv)) {
        old.borrow_mut().extend(new.borrow().iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    result.into()
}

/// `$self->ConvInv($val, $tagInfo, $tag, $group1, $convType, $wantGroup)`: the raw value and an error.
fn conv_inv(et: &mut ExifTool, a: &[Sv]) -> Vec<Sv> {
    let Some(tag) = tag(a, 2) else { return Vec::new() };
    let ty = match &arg(a, 5).to_pstr()[..] {
        b"PrintConv" => Some(ValueType::PrintConv),
        b"ValueConv" => Some(ValueType::ValueConv),
        b"" => None,
        _ => Some(ValueType::Raw),
    };
    let (name, group) = (text(a, 3).unwrap_or_default(), text(a, 4).unwrap_or_default());
    let (val, err) = et.conv_inv(arg(a, 1), &tag, &name, &group, ty, text(a, 6).as_ref());
    vec![val, err.into()]
}

/// `$self->WriteDirectory($dirInfo, $table, $writeProc)`
fn write_directory(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let Some(table) = table(a, 2) else { return Sv::Undef };
    let mut dir = DirInfo::from_sv(&arg(a, 1));
    let proc = match arg(a, 3) {
        Sv::Code(c) => Some(c),
        _ => None,
    };
    let result = et.write_directory_with(&mut dir, table, proc.as_ref());
    dir.write_back(&arg(a, 1));
    result.into()
}

/// `$self->InitWriteDirs($fileType, $preferredGroup, $altGroup)`: the directories are given by the
/// type of the file, or by a hash with their parents.
fn init_write_dirs(et: &mut ExifTool, a: &[Sv]) {
    let group = |i| text(a, i).map(|g| g.to_text().into_owned());
    let (preferred, alt) = (group(2), group(3));
    match arg(a, 1) {
        Sv::Hash(dirs) => et.init_write_dirs_map(&dirs.borrow(), preferred.as_deref(), alt.as_deref()),
        file_type => et.init_write_dirs(&file_type.to_text(), preferred.as_deref(), alt.as_deref()),
    }
}

/// Tags by their identifiers.
fn by_id(tags: impl IntoIterator<Item = (TagId, TagRef)>) -> Sv {
    Sv::hash(tags.into_iter().map(|(id, t)| (id.to_pstr(), Sv::Tag(t))).collect())
}

/// `$self->CopyImageData(\@blocks, $outfile)`: each block has a position, a size, and a number of
/// bytes to add.
fn copy_image_data(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let Some(out) = OutFile::from_perl(&arg(a, 2)) else { return Sv::bool(false) };
    let blocks = arg(a, 1);
    let number = |b: &Sv, i: usize| b.as_list().and_then(|l| l.get(i).map(Sv::to_int)).unwrap_or(0);
    let block = |b: &Sv| ImageBlock::new(number(b, 0), number(b, 1), number(b, 2));
    let blocks: Vec<_> = blocks.as_list().map(|l| l.iter().map(block).collect()).unwrap_or_default();
    i64::from(et.copy_image_data(&blocks, &out)).into()
}

crate::subs! { "Image::ExifTool" =>
    // ---- new values
    Val GetNewValueHash = get_new_value_hash;
    List GetNewTagInfoList = |et, a| et.get_new_tag_info_list(table(a, 1)).into_iter().map(Sv::Tag).collect();
    Val GetNewTagInfoHash = |et, a| {
        let tables: Vec<Table> = (1..a.len()).filter_map(|i| table(a, i)).collect();
        by_id(et.get_new_tag_info_hash(&tables))
    };
    Ctx GetAddDirHash = (
        |et, a| table(a, 1).map(|t| by_id(et.get_add_dir_hash(t, text(a, 2).as_ref()).0)).into(),
        |et, a| table(a, 1).map_or_else(Vec::new, |t| {
            let (add, edit) = et.get_add_dir_hash(t, text(a, 2).as_ref());
            vec![by_id(add), by_id(edit)]
        })
    );
    Val IsOverwriting = is_overwriting;
    Val RemoveNewValueHash = |et, a| {
        if let Some(nv) = find_new_value(et, &arg(a, 1)) {
            et.remove_new_value(&nv);
        }
        Sv::Undef
    };
    Val RemoveNewValuesForGroup = |et, a| {
        et.remove_new_values_for_group(&text(a, 1).unwrap_or_default());
        Sv::Undef
    };
    List ConvInv = conv_inv;
    Val Sanitize = |et, a| {
        if let Sv::Ref(r) = arg(a, 1) {
            let new = et.sanitize(&r.borrow());
            *r.borrow_mut() = new;
        }
        Sv::Undef
    };
    Val GetLangInfo = |_, a| tag(a, 0).and_then(|t| get_lang_info(&t, &text(a, 1).unwrap_or_default())).into();

    // ---- directories and files
    Val WriteDirectory = write_directory;
    Val InitWriteDirs = |et, a| {
        init_write_dirs(et, a);
        Sv::Undef
    };
    Val SetPreferredByteOrder = |et, a| {
        let default = text(a, 1).and_then(Order::parse);
        et.set_preferred_byte_order(default).name().into()
    };
    Val IsRawType = |et, _| Some(et.is_raw_type()).filter(|n| *n != 0).into();
    Val IsSameFile = |et, a| {
        let (file, file2) = (text(a, 1).unwrap_or_default(), text(a, 2).unwrap_or_default());
        match et.is_same_file(&file, &file2) {
            true => Sv::Int(1),
            false if file.eq_ignore_ascii_case(&file2) => Sv::Undef,
            false => Sv::Int(0),
        }
    };
    Val CopyImageData = copy_image_data;
    Val AddNewTrailers = |et, a| {
        let has_data = arg(a, 1).is_ref();
        let types: Vec<String> = a.iter().skip(1 + usize::from(has_data)).map(Sv::to_text).collect();
        let types: Vec<&str> = types.iter().map(String::as_str).collect();
        et.add_new_trailers(has_data.then(|| arg(a, 1).data()), &types).map(Sv::bin).into()
    };
    Val WriteTrailerBuffer = |et, a| match OutFile::from_perl(&arg(a, 2)) {
        Some(out) => Sv::bool(et.write_trailer_buffer(&DirInfo::from_sv(&arg(a, 1)), &out)),
        None => Sv::bool(false),
    };
}
