// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Panasonic.pm`.

use super::exif::ifd::process_exif;
use super::maker_notes::get_value_blocks;
use crate::engine::binary::{byte_order, get16u, get32u, set_byte_order, set_order, toggle_byte_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{get_tag_table, Table};
use crate::engine::ExifTool;
use crate::perl::num::{self, numify_named, warn_undef_var};
use crate::perl::{PStr, Sv};
use crate::write::exif::rebuild_maker_notes;
use crate::{pdata, rx};

/// Size of the header of Leica maker notes ("LEICA\0" and two bytes).
const LEICA_HEADER: i64 = 8;

// ---- conversions -----------------------------------------------------------------------

/// Inverse conversion for Leica M9 lens codes. The result is undef if the value isn't valid.
///
/// @perl Image::ExifTool::Panasonic::LensTypeConvInv
fn lens_type_conv_inv(val: &Sv) -> Sv {
    if val.is_undef() {
        warn_undef_var("$val", "pattern match (m//)");
        warn_undef_var("$val", "pattern match (m//)");
    }
    let text = val.to_pstr();
    let two = Sv::from(2);
    if let Some(m) = rx!(r"^(\d+) (\d+)$").captures(&text) {
        let bits = num::bitop(b'&', &m.pstr(2).into(), &3.into());
        return num::add(&num::shl(&m.pstr(1).into(), &two), &bits);
    }
    if !rx!(r"^\d+$").is_match(&text) {
        return Sv::Undef;
    }
    match pdata!("Panasonic.pm/frameSelectorBits").lookup(&text) {
        Some(bits) => num::bitop(b'|', &num::shl(&text.into(), &two), &bits.to_int().into()),
        None => Sv::Undef,
    }
}

/// Convert Leica Kelvin white balance, or do the inverse conversion. The result is undef if
/// the value isn't valid.
///
/// @perl Image::ExifTool::Panasonic::WhiteBalanceConv
fn white_balance_conv(val: &Sv, inverse: bool) -> Sv {
    const KELVIN: i64 = 0x8000;
    if inverse {
        if val.is_undef() {
            warn_undef_var("$val", "pattern match (m//)");
        }
        let digits = rx!(r"(\d+)").captures(&val.to_pstr()).map(|m| Sv::from(m.pstr(1)));
        return digits.map_or(Sv::Undef, |n| num::add(&n, &KELVIN.into()));
    }
    if numify_named(val, "$val", "numeric gt (>)").to_num() > KELVIN as f64 {
        return format!("{} Kelvin", num::sub(val, &KELVIN.into()).to_text()).into();
    }
    Sv::Undef
}

// ---- directories ----------------------------------------------------------------------------

/// Process Leica makernotes in LEIC atom of MP4 videos (Leica T and X Vario).
///
/// @perl Image::ExifTool::Panasonic::ProcessLeicaLEIC
fn process_leica_leic(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let start = dir.start();
    let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(data.len() as i64 - start);
    if len < 6 {
        return 0;
    }
    set_byte_order("II");
    let entries = get16u(&data, start);
    let size = get32u(&data, start + 2);
    if !(1..=255).contains(&entries) || size < entries * 12 || size + 6 > len {
        return 0;
    }
    // the Leica programmers want to make things difficult, so they store
    // the entry count before the directory size, making it impossible to
    // process as a standard TIFF IFD without a bit of reorganization...
    et.patch16(dir, start + 4, entries);
    let mut d = DirInfo {
        dir_start: Some(start + 4),
        dir_len: Some(size - 4),
        data_pos: Some(dir.data_pos.unwrap_or(0) - start),
        base: Some(dir.base.unwrap_or(0) + start),
        ..dir.clone()
    };
    process_exif(et, &mut d, tags)
}

// ---- trailer ----------------------------------------------------------------------------------

/// Process MakerNote trailer written by Leica S2 (and M Typ 240). The trailer is described by
/// `leica_trailer` of the writing state. This may be called twice for a file: first with
/// the position from the maker note entry, and then with the actual position and size of
/// the trailer if that didn't succeed (then `leica_trailer` still exists). If successful,
/// it sets the "LeicaTrailerPos" member. The file position doesn't change.
///
/// For writing, `new_pos` is the new position of the trailer in the file, and the new data
/// is returned. (In this case, the byte order may be different afterwards.)
///
/// @perl Image::ExifTool::Panasonic::ProcessLeicaTrailer
pub fn process_leica_trailer(et: &mut ExifTool, new_pos: Option<i64>) -> Option<PStr> {
    let trailer = et.w.leica_trailer.clone()?;
    let raf = et.raf.clone()?;
    // (we know the actual position the second time)
    let trail_pos = trailer.trail_pos.filter(|p| *p != 0);
    let pos = trail_pos.unwrap_or(trailer.offset);
    let len = trailer.trail_len.filter(|n| *n != 0).unwrap_or(trailer.size);
    if trail_pos.is_some() {
        et.w.leica_trailer = None; // done after this
    }
    if len <= 0 {
        if trail_pos.is_some() {
            et.warn_minor("Missing Leica MakerNote trailer", 1);
        }
        et.w.leica_trailer = None;
        return None;
    }
    let old_pos = raf.tell();
    let data = if raf.seek(pos, 0) { raf.read_exact(len) } else { None };
    raf.seek(old_pos, 0);
    let Some(data) = data else {
        if trail_pos.is_some() {
            et.warn_minor("Error reading Leica MakerNote trailer", 1);
        }
        return None;
    };
    // look for Leica MakerNote header (should be at start of
    // trailer, but allow up to 256 bytes of garbage just in case)
    let start = rx!(r"^(.{0,256})LEICA\0...."; "s").captures(&data).map(|c| c.pstr(1).len() as i64);
    let Some(start) = start.filter(|n| *n == 0 || trail_pos.is_some()) else {
        let what = if trail_pos.is_some() { "trailer" } else { "offset" };
        et.warn_minor(format!("Invalid Leica MakerNote {what}"), 1);
        return None;
    };
    // all checks passed -- go ahead and process the trailer now
    let tag = trailer.tag_info?;
    let name = tag.name().to_text().to_string();
    if et.is_dump() {
        let tip = "Leica MakerNote trailer";
        et.hdump(pos + start, len - start, &format!("{name} value"), Some(tip), 4, None);
        et.hdump(pos + start, LEICA_HEADER, "MakerNotes header", Some(&name), 0, None);
    } else {
        et.vprint(0, format!("Leica MakerNote trailer ({len} bytes at offset 0x{pos:x}):\n"));
    }
    // delete LeicaTrailer member so we don't try to process it again
    et.w.leica_trailer = None;
    et.set("LeicaTrailerPos", pos + start); // return actual start position of Leica trailer

    let old_order = byte_order();
    let dir_start = start + LEICA_HEADER;
    let num = get16u(&data, dir_start); // get entry count
    if num >> 8 > num & 0xff {
        toggle_byte_order(); // set byte order
    }
    // use specialized algorithm to automatically fix offsets
    // (this doesn't work if the byte order had to be changed, because the count is wrong then)
    let fix = leica_base(et, &data, pos, dir_start, dir_start + 2 + 12 * num + 4);
    // generate dirInfo for Leica MakerNote directory
    let mut dir = DirInfo {
        base: Some(fix),
        data_pt: Some(data.clone()),
        data_pos: Some(pos - fix),
        data_len: Some(len),
        dir_start: Some(dir_start),
        dir_len: Some(len - dir_start),
        dir_name: Some("MakerNotes".into()),
        parent: Some("ExifIFD".into()),
        tag_info: Some(tag.clone()),
        ..DirInfo::default()
    }
    .with("Name", tag.name());
    let table = get_tag_table(tag.sub_dir()?.tag_table.as_ref()?)?;
    if let Some(new_pos) = new_pos.filter(|n| *n != 0) {
        // are we writing?
        if et.str("Model") != "S2" {
            et.warn_minor("Leica MakerNote trailer too messed up to edit.  Copying as a block", 1);
            return Some(data);
        }
        // set position of new MakerNote IFD (+ 8 for Leica MakerNote header)
        dir.set("NewDataPos", new_pos + start + LEICA_HEADER);
        let result = et.write_directory(&mut dir, table);
        // write preview image last if necessary and fix up the preview offsets
        let preview = et.w.preview_info.take();
        let Some(result) = result.clone().filter(|r| !r.is_empty()) else {
            set_order(old_order);
            return result;
        };
        let mut result = result.into_vec();
        if let Some(p) = preview {
            // set preview offset (relative to start of makernotes, + 8 for makernote header)
            let offset = result.len() as i64 + LEICA_HEADER;
            p.fixup.set_marker_pointers(&mut result, "PreviewImage", offset, 0);
            result.extend_from_slice(&p.data);
        }
        return Some([&data.slice(..dir_start as usize)[..], &result].concat().into());
    } else {
        // extract information
        et.process_directory(&mut dir, table);
        // also extract as a block if necessary
        if et.options.maker_notes.truthy() || et.is_requested(&name.to_lowercase()) {
            // (including the corrections that were made while it was parsed)
            let data = et.patches.apply(&data);
            dir.data_pt = Some(data.clone());
            // makernote header must be included in RebuildMakerNotes call
            dir.dir_start = Some(dir.start() - LEICA_HEADER);
            dir.dir_len = Some(dir.len() + LEICA_HEADER);
            et.w.maker_note_byte_order = Some(byte_order());
            // rebuild maker notes (creates the fixup)
            let val = rebuild_maker_notes(et, &mut dir, table);
            if val.is_none() && len > 4 {
                et.warn("Error rebuilding maker notes (may be corrupt)");
            }
            let key = et.found_tag(&tag, val.unwrap_or(data));
            let fixup = et.w.maker_note_fixup.take();
            if let Some(key) = key {
                et.set_group(&key, "ExifIFD");
                if fixup.is_some() {
                    et.tag_extra.entry(key).or_default().fixup = fixup;
                }
            }
        }
    }
    set_order(old_order);
    None
}

/// Shift for the base of the offsets in a Leica trailer at `pos`, determined from its
/// values, which start at `start`.
fn leica_base(et: &mut ExifTool, data: &PStr, pos: i64, dir_start: i64, start: i64) -> i64 {
    if start >= data.len() as i64 {
        return 0;
    }
    // find the minimum offset (excluding the PreviewImage tag 0x300 and 0x301)
    let tags = get_value_blocks(data, dir_start).tags;
    let valid = |tag: i64, offset: i64| tag != 0x300 && tag != 0x301 && offset != 0 && offset != 0xffff_ffff;
    let Some(min) = tags.into_iter().filter(|(tag, n)| valid(*tag, *n)).map(|(_, n)| n).min() else { return 0 };
    let diff = min - (start + pos);
    let values = data.substr(start, data.len() as i64);
    let expected = if et.str("Model") == "S2" {
        // scan value data for the first non-zero byte
        // (S2 writes 282 bytes of zeros, exiftool writes none)
        values.iter().position(|b| *b != 0).map(|n| if n >= 282 { 282 } else { 0 })
    } else {
        // M (Type 240)
        // scan for the lens type (M writes 114 bytes of garbage first)
        rx!(r"^.{114}[\x20-\x7e]*\0*"; "s").captures(&values).and_then(|c| (c.end() >= 164).then_some(114))
    };
    let option = et.options.fix_base.clone().defined();
    let Some(expected) = expected else {
        et.warn("Unrecognized Leica trailer structure");
        return 0;
    };
    if diff == expected && option.is_none() {
        return 0;
    }
    let fix = Sv::from(expected - diff);
    let Some(option) = option else {
        et.warn_minor(format!("Possibly incorrect maker notes offsets (fixed by {})", fix.to_text()), 1);
        return fix.to_int();
    };
    let fix = if option.to_pstr().is_empty() { fix } else { option };
    et.warn_minor(format!("Adjusted MakerNotes base by {}", fix.to_text()), 1);
    numify_named(&fix, "", "subtraction (-)").to_int()
}

crate::subs! { "Image::ExifTool::Panasonic" =>
    Val LensTypeConvInv = |_, a| lens_type_conv_inv(&a[0]);
    Val WhiteBalanceConv = |_, a| white_balance_conv(&a[0], a.get(1).is_some_and(Sv::truthy));
    Process ProcessLeicaLEIC = process_leica_leic;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        let lens = |v: &str| lens_type_conv_inv(&v.into()).to_text();
        assert_eq!(lens("6 0"), "24");
        assert_eq!(lens("51 7"), "207");
        assert_eq!(lens("5"), "23");
        assert!(lens_type_conv_inv(&"12345".into()).is_undef());
        assert!(lens_type_conv_inv(&"5 x".into()).is_undef());
        let balance = |v: &str, inverse| white_balance_conv(&v.into(), inverse).to_text();
        assert_eq!(balance("38368", false), "5600 Kelvin");
        assert_eq!(balance("5600 Kelvin", true), "38368");
        assert!(white_balance_conv(&"32768".into(), false).is_undef());
        assert!(white_balance_conv(&"Auto".into(), true).is_undef());
    }
}
