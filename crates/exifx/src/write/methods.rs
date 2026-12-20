// SPDX-License-Identifier: GPL-3.0-or-later
//! Methods for setting new values and writing files that Perl code calls by name.
//!
//! Tags use them to set or delete others when they are written (`Geolocate`), and programs in
//! configuration files can do everything with them that is possible with ExifTool itself. The methods
//! for reading are in [`crate::engine::methods`].

use super::internal::{find_new_value, store_new_value};
use super::writer::{Dest, SetArg, SetOpts};
use crate::engine::extract::Source;
use crate::engine::info::Info;
use crate::engine::insert::Missing;
use crate::engine::lookup::{add_user_defined_tags, is_writable};
use crate::engine::out::OutFile;
use crate::engine::{lists, raf, ExifTool};
use crate::perl::{Hv, PStr, Sv};
use std::cell::RefCell;
use std::rc::Rc;

/// An argument (undef if it is missing).
fn arg(a: &[Sv], i: usize) -> Sv {
    a.get(i).cloned().unwrap_or_default()
}

/// Bytes of an optional argument.
fn opt_bytes(a: &[Sv], i: usize) -> Option<PStr> {
    a.get(i).cloned().and_then(Sv::defined).map(|v| v.to_pstr())
}

fn list(items: impl IntoIterator<Item = PStr>) -> Vec<Sv> {
    items.into_iter().map(Sv::Str).collect()
}

/// Arguments in pairs of a name and a value.
fn pairs(a: &[Sv]) -> Hv {
    a.chunks(2).map(|p| (p[0].to_pstr(), arg(p, 1))).collect()
}

/// `$self->SetNewValue($tag, $value, %options)`: the number of tags set, and an error message in list
/// context. In scalar context this is a warning.
fn set_new_value(et: &mut ExifTool, a: &[Sv], want_list: bool) -> (i64, Option<PStr>) {
    let Some(tag) = opt_bytes(a, 1) else {
        et.clear_new_values();
        return (1, None);
    };
    let opts = SetOpts::from_hash(&pairs(a.get(3..).unwrap_or_default()));
    if want_list {
        et.set_new_value(tag, arg(a, 2), &opts)
    } else {
        (et.set_new_value_or_warn(tag, arg(a, 2), &opts), None)
    }
}

/// The names of tags and hashes with options for [`ExifTool::set_new_values_from_file`].
fn tags_to_set(a: &[Sv]) -> Vec<SetArg> {
    let arg = |v: &Sv| match v {
        Sv::Hash(h) => SetArg::Opts(SetOpts::from_hash(&h.borrow())),
        v => SetArg::Tag(v.to_pstr()),
    };
    a.get(2..).unwrap_or_default().iter().map(arg).collect()
}

/// `$self->SetNewValuesFromFile($file, @tags)`: the file is a name, a reference to its data, or an
/// object that has read it.
fn set_new_values_from_file(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let tags = tags_to_set(a);
    let info = match arg(a, 1) {
        Sv::EtObj(source) => match source.0.try_borrow_mut() {
            Ok(mut source) => et.set_new_values_from(&mut source, &tags),
            Err(_) => Info::new(),
        },
        ref file @ (Sv::Ref(_) | Sv::Raf(_)) => match raf::from_perl(file) {
            Some(raf) => et.set_new_values_from_file(raf, &tags),
            None => Info::new(),
        },
        file => et.set_new_values_from_file(Source::File(file.to_pstr()), &tags),
    };
    Sv::hash(info.into_iter().collect())
}

/// `$other->SetNewValuesFromFile($self, @tags)`: copy the tags of the current object to another one.
pub(crate) fn copy_from_current(et: &mut ExifTool, other: &mut ExifTool, a: &[Sv]) -> Sv {
    Sv::hash(other.set_new_values_from(et, &tags_to_set(a)).into_iter().collect())
}

/// `$self->GetNewValue($tag)` in list context
fn get_new_value(et: &mut ExifTool, a: &[Sv]) -> Vec<Sv> {
    match arg(a, 1) {
        Sv::Tag(tag) => {
            let nv = et.get_new_value_hash(&tag, None);
            store_new_value(&arg(a, 2), nv.as_ref());
            nv.map_or_else(Vec::new, |nv| et.get_new_value_list(&nv))
        }
        nv @ Sv::Hash(_) => find_new_value(et, &nv).map_or_else(Vec::new, |nv| et.get_new_value_list(&nv)),
        Sv::Undef => Vec::new(),
        tag => et.get_new_values(tag.to_pstr()),
    }
}

fn first(list: Vec<Sv>) -> Sv {
    list.into_iter().next().unwrap_or_default()
}

/// `$self->WriteInfo($infile, $outfile, $type)`: the files are names or references to their data.
fn write_info(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let (infile, outfile) = (arg(a, 1), arg(a, 2));
    let source = match &infile {
        Sv::Undef => None,
        Sv::Ref(_) | Sv::Raf(_) => raf::from_perl(&infile).map(Source::Raf),
        name => Some(Source::File(name.to_pstr())),
    };
    let new_type = opt_bytes(a, 3).map(|t| t.to_text().to_string());
    let write = |et: &mut ExifTool| {
        let out = OutFile::mem();
        let result = et.write_info(source.clone(), Dest::Out(out.clone()), new_type.as_deref());
        (result, out.take())
    };
    let result = match (&infile, &outfile) {
        // the new data is added to the old value
        (_, Sv::Ref(data)) => {
            let (result, new) = write(et);
            let old = data.borrow().to_pstr();
            *data.borrow_mut() = Sv::Str([&old[..], &new].concat().into());
            result
        }
        // the data is only replaced if something changed
        (Sv::Ref(data), Sv::Undef) => {
            let (result, new) = write(et);
            if result == 1 {
                *data.borrow_mut() = Sv::Str(new);
            }
            result
        }
        (_, Sv::Undef) => et.write_info(source, Dest::Overwrite, new_type.as_deref()),
        (_, name) => et.write_info(source, Dest::Path(name.to_pstr()), new_type.as_deref()),
    };
    result.into()
}

/// `$self->InsertTagValues($string, \@foundTags, $missing, $docGroup)`
fn insert_tag_values(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let found: Option<Vec<PStr>> = arg(a, 2).as_list().map(|l| l.iter().map(Sv::to_pstr).collect());
    let doc_group = opt_bytes(a, 4).map(|d| d.to_text().to_string());
    let (text, doc_group) = (arg(a, 1).to_pstr(), doc_group.as_deref());
    let mut insert = |missing: Missing<'_>| et.insert_tag_values(&text, found.as_deref(), missing, doc_group, None);
    match arg(a, 3) {
        Sv::Hash(values) => {
            let mut new = values.borrow().clone();
            let result = insert(Missing::Info(&mut new));
            *values.borrow_mut() = new;
            result
        }
        missing => insert(match &missing.to_pstr()[..] {
            b"Error" => Missing::Error,
            b"Warn" => Missing::Warn,
            b"Silent" => Missing::Silent,
            _ => Missing::Empty,
        }),
    }
    .into()
}

/// `GetAllGroups($family)` or `$self->GetAllGroups($family)`
fn get_all_groups(et: &mut ExifTool, a: &[Sv]) -> Vec<Sv> {
    let is_method = arg(a, 0).is_ref();
    let family = arg(a, is_method.into()).to_pstr();
    let family = if family.truthy() { family.to_text() } else { "0".into() };
    list(lists::get_all_groups(&family, is_method && et.options.hex_tag_ids.truthy()))
}

crate::subs! { "Image::ExifTool" =>
    // ---- new values
    Ctx SetNewValue = (|et, a| set_new_value(et, a, false).0.into(), |et, a| {
        let (count, error) = set_new_value(et, a, true);
        vec![count.into(), error.into()]
    });
    Val SetNewValuesFromFile = set_new_values_from_file;
    Ctx GetNewValue = (|et, a| first(get_new_value(et, a)), get_new_value);
    Ctx CountNewValues = (|et, _| et.count_new_values().0.into(), |et, _| {
        let (count, pseudo) = et.count_new_values();
        vec![count.into(), pseudo.into()]
    });
    Val SaveNewValues = |et, _| et.save_new_values().into();
    Val RestoreNewValues = |et, _| {
        et.restore_new_values();
        Sv::Undef
    };
    Val SetAlternateFile = |et, a| {
        i64::from(et.set_alternate_file(&arg(a, 1).to_text(), opt_bytes(a, 2).as_ref())).into()
    };
    Val SetNewGroups = |et, a| {
        let groups: Vec<_> = a.iter().skip(1).map(|g| g.to_text().to_string()).collect();
        et.set_new_groups(&groups.iter().map(String::as_str).collect::<Vec<_>>());
        Sv::Undef
    };
    List GetNewGroups = |et, _| list(et.get_new_groups());
    Val InsertTagValues = insert_tag_values;

    // ---- files
    Val WriteInfo = write_info;

    // ---- names of tags and groups
    Val AddUserDefinedTags = |_, a| {
        let tags = pairs(a.get(1..).unwrap_or_default());
        add_user_defined_tags(&arg(a, 0).to_pstr(), Rc::new(RefCell::new(tags))).into()
    };
    Val IsWritable = |_, a| is_writable(&arg(a, 0).to_pstr()).map(i64::from).into();
    List GetAllTags = |_, a| list(lists::get_all_tags(opt_bytes(a, 0).as_deref()));
    List GetWritableTags = |_, a| list(lists::get_writable_tags(opt_bytes(a, 0).as_deref()));
    List GetAllGroups = get_all_groups;
    List GetDeleteGroups = |_, _| list(lists::get_delete_groups());
}
