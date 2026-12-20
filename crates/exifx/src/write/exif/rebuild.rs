// SPDX-License-Identifier: GPL-3.0-or-later
//! Extraction of maker notes as a block.

use crate::engine::binary::{byte_order, set_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::Table;
use crate::engine::ExifTool;
use crate::formats::maker_notes::locate_ifd;
use crate::perl::PStr;
use crate::rx;
use crate::write::fixup::{Fixup, FixupRef};
use crate::write::writer::SetOpts;

/// `RebuildMakerNotes($self, $dirInfo, $table)`: maker notes that contain the data of all
/// values, even if it is outside the maker notes in the file. (Some manufacturers put value
/// data outside maker notes!!) `None` if there is an error. Also sets the fixup for the
/// offsets in the new data (`MAKER_NOTE_FIXUP`).
///
/// @perl Image::ExifTool::Exif::RebuildMakerNotes
pub fn rebuild_maker_notes(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    et.w.maker_note_fixup = None;
    let data = dir.data().substr(dir.start(), dir.len());
    if !needs_rebuild(dir, &data, table) {
        return Some(data);
    }
    let order = byte_order();
    let new = rebuild(et, dir, &data, table);
    set_order(order);
    new
}

/// Text, BinaryData or PreviewImage maker notes don't need to be rebuilt.
fn needs_rebuild(dir: &DirInfo, data: &[u8], table: Table) -> bool {
    let Some(tag) = &dir.tag_info else { return true };
    let proc = tag.sub_dir().and_then(|s| s.process_proc.clone()).or_else(|| table.process_proc());
    let is_exif = proc.as_ref().is_none_or(|p| p.is("Image::ExifTool::Exif::ProcessExif"));
    let is_binary = proc.is_some_and(|p| p.is("Image::ExifTool::ProcessBinaryData"));
    let is_text = !is_exif && rx!("Text").is_match(&tag.name());
    let is_preview = tag.flag("PossiblePreview") && data.len() > 6 && data.starts_with(b"\xff\xd8\xff");
    !(is_text || is_binary || is_preview)
}

/// Rewrite the maker notes without changing any value.
fn rebuild(et: &mut ExifTool, dir: &DirInfo, data: &PStr, table: Table) -> Option<PStr> {
    let mut sub_dir = dir.clone();
    let loc = locate_ifd(et, &mut sub_dir)?;
    let fixup = Fixup::new();
    sub_dir.fixup = Some(fixup.clone());
    let mut writer = maker_note_writer(et);
    let new = writer.write_directory(&mut sub_dir, table)?;
    if new.is_empty() {
        return Some(new);
    }
    let mut new = new.into_vec();
    // add the dummy/empty preview image if necessary
    if let Some(preview) = writer.w.preview_info.take() {
        let pos = new.len() as i64;
        fixup.set_marker_pointers(&mut new, "PreviewImage", pos, 0);
        new.extend_from_slice(&preview.data);
    }
    // add makernote header
    if loc != 0 {
        let header = make_header(et, dir, data.substr(0, loc), &fixup);
        // adjust fixup for shift in start position
        fixup.add_start(header.len() as i64);
        new.splice(0..0, header.iter().copied());
    }
    // shift offsets according to original position of maker notes,
    // and relative to the makernotes Base
    let start = dir.pos() + dir.start();
    fixup.add_shift(start + dir.base() - sub_dir.base());
    // repair incorrect offsets if offsets were fixed
    fixup.add_shift(sub_dir.get("FixedBy").to_int());
    // fix up pointers to the specified offset
    fixup.apply(&mut new);
    // save fixup information unless offsets were relative
    if !sub_dir.flag("Relative") {
        // set shift so offsets are all relative to start of maker notes
        fixup.add_shift(-start);
        et.w.maker_note_fixup = Some(fixup); // save fixup for later
    }
    Some(new.into())
}

/// Header of the maker notes. Pentax/Samsung DNG maker notes are converted to JPEG style.
/// (In JPEG, Pentax makernotes are absolute and start with "AOC\0" for some
/// models, but in DNG images they are stored in tag 0xc634 of IFD0 and
/// start with either "PENTAX \0" or "SAMSUNG\0".)
fn make_header(et: &mut ExifTool, dir: &DirInfo, header: PStr, fixup: &FixupRef) -> PStr {
    // convert to JPEG-style AOC maker notes if used by this model
    // (Note: this expression also appears in Exif.pm)
    let is_aoc = || rx!(r"\b(K(-[57mrx]|(10|20|100|110|200)D|2000)|GX(10|20))\b").is_match(&et.str("Model"));
    let is_dng = dir.parent() == "IFD0" && (header.starts_with(b"PENTAX \0") || header.starts_with(b"SAMSUNG\0"));
    if !is_dng || !is_aoc() {
        return header;
    }
    // save fixup because AOC maker notes have absolute offsets
    et.w.maker_note_fixup = Some(fixup.clone());
    [&b"AOC\0"[..], &header[8..]].concat().into()
}

/// New object to rewrite the directory without changing it.
fn maker_note_writer(et: &ExifTool) -> ExifTool {
    let mut writer = ExifTool::new();
    writer.options.ignore_minor_errors = et.options.ignore_minor_errors.clone();
    // fix base offsets if specified
    writer.options.fix_base = et.options.fix_base.clone();
    writer.init(); // must do this before calling WriteDirectory()!
    // don't copy over preview image
    writer.set_new_value("PreviewImage", "", &SetOpts::default());
    // copy all transient members over in case they are used for writing
    // (Make, Model, etc)
    let is_transient = |name: &PStr| name.iter().any(u8::is_ascii_lowercase);
    let members = et.members.iter().filter(|(name, _)| is_transient(name));
    writer.members.extend(members.map(|(name, val)| (name.clone(), val.clone())));
    writer.w.leica_trailer = et.w.leica_trailer.clone();
    writer.w.hidden_data = et.w.hidden_data.clone();
    // set GENERATE_PREVIEW_INFO flag so PREVIEW_INFO will be generated
    writer.set("GENERATE_PREVIEW_INFO", 1);
    // drop any large tags
    writer.set("DropTags", 1);
    // initialize other necessary data members
    writer.file_type = et.file_type.clone();
    writer.tiff_type = et.tiff_type.clone();
    writer
}
