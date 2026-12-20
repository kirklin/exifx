// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MakerNotes.pm`: which table to use for the maker notes of a camera (see the
//! conditions in `MakerNotes::Main`), and finding the IFD and the base of its offsets.

use super::exif::format_bytes;
use super::exif::ifd::process_exif;
use crate::engine::binary::{byte_order, get16u, get32u, set_byte_order, toggle_byte_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{table, Table};
use crate::engine::tag::SubDir;
use crate::engine::ExifTool;
use crate::outf;
use crate::perl::eval::Vars;
use crate::perl::num::numify_warn;
use crate::perl::pstr;
use crate::perl::{Hv, PStr, Sv};
use crate::rx;
use crate::write::exif::write_exif;
use std::collections::BTreeMap;

/// Amount of a shift that may be the text of the FixBase option, with the warning that Perl gives if that
/// isn't a number.
fn shift_amount(fix: &Sv) -> i64 {
    numify_warn(fix, "addition (+)").to_int()
}

/// Amount by which [`fix_base`] has moved the base of a directory, for the offsets in the new one.
pub fn fixed_by(dir: &DirInfo) -> i64 {
    let fix = dir.get("FixedBy");
    if fix.truthy() { shift_amount(&fix) } else { 0 }
}

/// Move the base of a directory. (The position of the data is relative to it.)
fn shift_base(dir: &mut DirInfo, shift: i64) {
    dir.base = Some(dir.base() + shift);
    dir.data_pos = Some(dir.pos() - shift);
}

// ---- layout of the values in an IFD ---------------------------------------------

/// Get normal offset of value data from end of maker note IFD, which depends on the
/// camera. Returns a flag for relative offsets (`None` for no change), and the possible
/// offsets from the end of the IFD to the first value. There are none if it is unknown.
/// The first one is used for writing.
///
/// @perl Image::ExifTool::MakerNotes::GetMakerNoteOffset
pub fn get_maker_note_offset(et: &ExifTool) -> (Option<i64>, Vec<i64>) {
    // figure out where we expect the value data based on camera type
    let (make, model) = (et.str("Make"), et.str("Model"));
    let is = |name: &str| make.starts_with(name.as_bytes());
    let mut relative = None;

    // normally value data starts 4 bytes after end of directory, so this is the default.
    // offsets of 0 and 4 are always allowed even if not specified,
    // but the first offset specified is the one used when writing
    let offsets: &[i64] = if is("Canon") {
        let old = rx!(r"\b(20D|350D|REBEL XT|Kiss Digital N)\b").is_match(&model);
        let mut offsets = vec![if old { 6 } else { 4 }];
        // some Canon models (FV-M30, Optura50, Optura60) leave 24 unused bytes
        // at the end of the IFD (2 spare IFD entries?)
        if rx!(r"\b(FV\b|OPTURA)").is_match(&model) {
            offsets.push(28);
        }
        // some Canon PowerShot models leave 12 unused bytes
        if rx!("(PowerShot|IXUS|IXY)").is_match(&model) {
            offsets.push(16);
        }
        return (None, offsets);
    } else if is("CASIO") {
        // Casio AVI and MOV images use no padding, and their JPEG's use 4,
        // except some models like the EX-S770,Z65,Z70,Z75 and Z700 which use 16,
        // and the EX-Z35 which uses 2 (grrrr...)
        if et.file_type == "RIFF" || et.file_type == "MOV" {
            &[0]
        } else {
            &[4, 16, 2]
        }
    } else if rx!("^(General Imaging Co.|GEDSC IMAGING CORP.)"; "i").is_match(&make) {
        &[0]
    } else if is("KYOCERA") {
        &[12]
    } else if is("Leica Camera AG") {
        match &model[..] {
            // lots of empty space before first value in S2 images
            b"S2" if et.file_type == "JPEG" => &[4, 286],
            b"S2" => &[4, 274],
            b"LEICA M MONOCHROM (Typ 246)" => &[4, 130],
            b"LEICA M (Typ 240)" => &[4, 118],
            m if rx!(r"^(R8|R9|M8)\b").is_match(m) => &[6],
            _ => &[4],
        }
    } else if is("OLYMPUS") && rx!(r"^E-(1|300|330)\b").is_match(&model) {
        &[16]
    } else if is("OLYMPUS")
        // these Olympus models are just weird
        && rx!(r"^(C2500L|C-1Z?|C-5000Z|X-2|C720UZ|C725UZ|C150|C2Z|E-10|E-20|FerrariMODEL2003|u20D|u10D)\b")
            .is_match(&model)
    {
        // no expected offset --> determine offset empirically via fix_base()
        &[]
    } else if rx!(r"^(Panasonic|JVC)\b").is_match(&make) {
        &[0]
    } else if is("SONY") {
        // earlier DSLR and "PREMI" models use an offset of 4
        if rx!("^(DSLR-.*|SLT-A(33|35|55V)|NEX-(3|5|C3|VG10E))$").is_match(&model) || et.flag("OlympusCAMER") {
            &[4]
        } else {
            &[0]
        }
    } else if et.tiff_type == "SRW" && make == "SAMSUNG" && model == "EK-GN120" {
        &[40] // patch to read most of the maker notes, but breaks PreviewIFD
    } else if make == "FUJIFILM" {
        // some models have offset of 6, so allow that too (A345,A350,A360,A370)
        &[4, 6]
    } else if is("TOSHIBA") {
        // similar to Canon, can also have 24 bytes of padding
        &[0, 24]
    } else if is("PENTAX") {
        // the Pentax addressing mode is determined automatically, but
        // sometimes the algorithm gets it wrong, but Pentax always uses
        // absolute addressing, so force it to be absolute
        relative = Some(0);
        &[4]
    } else if rx!("^Konica Minolta"; "i").is_match(&make) {
        // patch for DiMAGE X50, Xg, Z2 and Z10
        &[4, -16]
    } else if is("Minolta") {
        // patch for DiMAGE 7, X20 and Z1
        &[4, -8, -12]
    } else {
        &[4] // the normal offset
    };
    (relative, offsets.to_vec())
}

/// Values of an IFD that are too long for its entries.
#[derive(Default, Debug, PartialEq)]
pub struct ValueBlocks {
    /// Size of the longest value at each offset.
    pub sizes: BTreeMap<i64, i64>,
    /// Same with the offsets adjusted for offsets that are relative to the entry.
    pub adjusted: BTreeMap<i64, i64>,
    /// Lowest adjusted offset.
    pub min: Option<i64>,
    /// End of an adjusted value. (ExifTool wants to calculate the last one, but it gets
    /// the first one of those that it looks at.)
    pub max: i64,
    /// Offsets of the values by their tag ID.
    pub tags: BTreeMap<i64, i64>,
}

/// Get offsets and sizes of the values in an IFD that starts at `start`. The size of the
/// directory should be validated before calling this function.
///
/// The Perl function returns `sizes` and `adjusted` (with the entries MIN and MAX), so it
/// is `adjusted` if only one value is assigned.
///
/// @perl Image::ExifTool::MakerNotes::GetValueBlocks
pub fn get_value_blocks(data: &[u8], start: i64) -> ValueBlocks {
    let mut v = ValueBlocks::default();
    let longest = |sizes: &mut BTreeMap<i64, i64>, offset: i64, size: i64| {
        let update = sizes.get(&offset).is_none_or(|n| *n <= size);
        if update {
            sizes.insert(offset, size);
        }
        update
    };
    for index in 0..get16u(data, start) {
        let entry = start + 2 + 12 * index;
        let format = get16u(data, entry + 2);
        if !(1..=13).contains(&format) {
            break;
        }
        let size = get32u(data, entry + 4) * format_bytes(format);
        if size <= 4 {
            continue;
        }
        let offset = get32u(data, entry + 8);
        v.tags.insert(get16u(data, entry), offset);
        // save location and size of longest block at this offset
        longest(&mut v.sizes, offset, size);
        // adjust for case of value-based offsets
        let offset = offset + 12 * index;
        if longest(&mut v.adjusted, offset, size) {
            let end = offset + size;
            match v.min {
                Some(min) => {
                    // save minimum only if it has a value of 12 or greater
                    if min < 12 || min > offset {
                        v.min = Some(offset);
                    }
                    v.max = v.max.min(end);
                }
                None => (v.min, v.max) = (Some(offset), end),
            }
        }
    }
    v
}

/// Gaps between the values of an IFD.
struct Gaps {
    /// Lowest valid offset.
    min: i64,
    /// Number of values that start 12 bytes too early.
    neg12: i64,
    /// Number of values without gap.
    zero: i64,
    /// Number of overlapping values.
    overlap: i64,
}

impl Gaps {
    fn new(sizes: &BTreeMap<i64, i64>, first: i64, expected: i64, ifd_len: i64, entry_based: bool) -> Gaps {
        let mut g = Gaps { min: first, neg12: 0, zero: 0, overlap: 0 };
        let mut last = None;
        for (&offset, size) in sizes {
            if let Some(last) = last {
                match offset - last {
                    0 | 1 => g.zero += 1,
                    // you get this when value offsets are relative to the IFD entry
                    -12 if !entry_based => g.neg12 += 1,
                    // any other negative difference indicates overlapping values
                    // (but ignore zero value pointers)
                    ..0 => g.overlap += i64::from(offset != 0),
                    // ignore previous minimum if we took a jump to near the expected value
                    // (some values can be stored before the IFD)
                    gap if gap >= ifd_len && (offset - expected).abs() <= 4 => g.min = offset,
                    _ => {}
                }
                // an offset less than 12 is surely garbage, so ignore it
                if g.min < 12 {
                    g.min = offset;
                }
            }
            last = Some(offset + size);
        }
        g
    }
}

/// The original offset of Canon maker notes, which is in a TIFF header at their end.
fn canon_footer(data: &PStr, pos: i64) -> Option<i64> {
    let footer = data.substr(pos, 8);
    let magic: &[u8] = match byte_order() {
        Order::Little => b"II\x2a\0",
        Order::Big => b"MM\0\x2a",
    };
    footer.starts_with(magic).then(|| get32u(&footer, 4))
}

/// Fix base for value offsets in maker notes IFD (if necessary). Returns the amount of the
/// shift. `base` and `data_pos` of the directory are updated, "FixedBy" is set if offsets
/// were fixed, and "Relative" or "EntryBased" may be set.
///
/// @perl Image::ExifTool::MakerNotes::FixBase
pub fn fix_base(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    // don't fix base if fixing offsets individually or if we don't want to fix them
    if dir.flag("FixOffsets") || dir.flag("NoFixBase") {
        return 0;
    }
    let data = dir.data();
    let (data_pos, dir_start, dir_len) = (dir.pos(), dir.start(), dir.dir_len.unwrap_or(0));
    let name = dir.name();
    // the base may be set by an option (it is only fixed automatically if this is empty)
    let mut option = et.options.fix_base.clone().defined();
    let set_base = option.clone().filter(|v| !v.to_pstr().is_empty());

    // get positions of value blocks
    let values = get_value_blocks(&data, dir_start);
    let (Some((&first, _)), Some((&last, &last_len))) =
        (values.sizes.first_key_value(), values.sizes.last_key_value())
    else {
        return 0;
    };
    // handle special case of Canon maker notes with TIFF footer containing original offset
    if et.str("Make").starts_with(b"Canon") && dir_len > 8 {
        if let Some(old_offset) = canon_footer(&data, dir_start + dir_len - 8) {
            let fix = match set_base {
                Some(v) => v,
                None => {
                    let fix = dir_start + data_pos - old_offset;
                    if fix == 0 {
                        return 0;
                    }
                    // Picasa and ACDSee have a bug where they update other offsets without
                    // updating the TIFF footer (PH - 2009/02/25), so test for this case:
                    // validate Canon maker note footer fix by checking offset of last value
                    let end = last + last_len;
                    // compare to end of maker notes, taking 8-byte footer into account
                    let end_diff = dir_start + dir_len - (end - data_pos) - 8;
                    // ignore footer offset only if end difference is exactly correct
                    // (allow for possible padding byte, although I have never seen this)
                    if end_diff == 0 || end_diff == 1 {
                        et.warn_minor("Canon maker note footer may be invalid (ignored)", 1);
                        return 0;
                    }
                    fix.into()
                }
            };
            et.warn_minor([b"Adjusted ", &name[..], b" base by ", &fix.to_pstr()].concat(), 1);
            let shift = shift_amount(&fix);
            dir.set("FixedBy", fix);
            shift_base(dir, shift);
            return shift;
        }
    }
    // analyze value offsets to see if they need fixing.  The first task is to determine
    // the minimum valid offset used (this is tricky, because we have to weed out bad
    // offsets written by some cameras)
    dir.set("MinOffset", first); // if life were simple, this would be it
    let num_len = 12 * get16u(&data, dir_start);
    let ifd_len = 2 + num_len;
    let ifd_end = dir_start + ifd_len;
    let (mut relative, mut offsets) = get_maker_note_offset(et);
    let mut make_diff = offsets.first().copied();
    // calculate expected minimum value offset
    let expected = data_pos + ifd_end + make_diff.unwrap_or(4);
    let entry_based = dir.flag("EntryBased");
    let gaps = Gaps::new(&values.sizes, first, expected, ifd_len, entry_based);
    let min = values.min.unwrap_or(0);

    // could this IFD be using entry-based offsets?
    let (diff, shift);
    if ((gaps.neg12 > gaps.zero && min >= ifd_len - 2) || min == ifd_len - 2 || min == ifd_len + 2)
        && values.max <= dir_len - 2
    {
        // looks like these offsets are entry-based, so use the offsets
        // which have been correcting for individual entry position
        if et.verbose() != 0 {
            et.warn_minor([&name[..], b" offsets are entry-based"].concat(), 1);
        }
        // most of my entry-based samples have first value immediately
        // after last IFD entry (ie. no padding or next IFD pointer)
        make_diff = Some(0);
        offsets.push(4); // but some do have a next IFD pointer
        // corrected entry-based offsets are relative to start of first entry
        diff = min - num_len;
        // set up directory to read values with entry-based offsets
        // (ignore everything and set base to start of first entry)
        shift = data_pos + dir_start + 2;
        shift_base(dir, shift);
        dir.set("EntryBased", 1);
        dir.set("Relative", 1); // entry-based offsets are relative
        dir.fix_base = None; // no automatic base fix
        if set_base.is_none() {
            option = None;
        }
    } else {
        // calculate offset difference from end of IFD to first value
        diff = (gaps.min - data_pos) - ifd_end;
        shift = 0;
        if gaps.overlap != 0 {
            et.warn_minor([b"Overlapping ", &name[..], b" values"].concat(), 1);
        }
        if entry_based {
            et.warn_minor([&name[..], b" offsets do NOT look entry-based"].concat(), 1);
            relative = None;
        }
        // use PrintIM tag to do special check for correct absolute offsets
        if let Some(offset) = values.tags.get(&0xe00).filter(|n| **n != 0) {
            let pos = offset - data_pos;
            if pos > 0 && data.substr(pos, 8) == "PrintIM\0" {
                return 0;
            }
        }
        // allow a range of reasonable differences for Unknown maker notes
        if dir.fix_base == Some(2) && (0..=24).contains(&diff) {
            return 0;
        }
    }
    // return without doing shift if offsets look OK
    if set_base.is_none() {
        // don't try to fix offsets for whacky cameras.  Normal value data starts 4 bytes
        // after IFD, but allow 0 or 4, and also check for make-specific differences
        if make_diff.is_none() || diff == 0 || diff == 4 || offsets.contains(&diff) {
            return shift;
        }
    }
    // apply the fix, or issue a warning
    // (use default padding of 4 bytes unless already specified)
    let mut fix = make_diff.unwrap_or(4) - diff; // assume standard diff for this make
    let mut fixed_by: Option<Sv> = None;
    if dir.fix_base.unwrap_or(0) != 0 {
        // set flag if offsets are relative (base is at or above directory start)
        if data_pos - fix + dir_start <= 0 {
            dir.set("Relative", relative.unwrap_or(1));
        }
        if let Some(v) = set_base {
            fix += shift_amount(&v);
            fixed_by = Some(v);
        }
    } else if option.is_some() {
        if let Some(v) = &set_base {
            fix = shift_amount(v);
        }
        fixed_by = Some(set_base.unwrap_or_else(|| fix.into()));
    } else {
        // print warning unless difference looks reasonable
        if !(0..=16).contains(&diff) || diff & 1 != 0 {
            et.warn_minor(format!("Possibly incorrect maker notes offsets (fix by {fix}?)"), 1);
        }
        // don't do the fix (but we already adjusted base if entry-based)
        return shift;
    }
    if let Some(v) = fixed_by {
        et.warn_minor([b"Adjusted ", &name[..], b" base by ", &v.to_pstr()].concat(), 1);
        dir.set("FixedBy", v);
    }
    shift_base(dir, fix);
    fix + shift
}

// ---- finding the IFD --------------------------------------------------------------

/// Find start of IFD in unknown maker notes. Returns its offset from the start of the
/// directory. The directory may have a `tag_info` which says where it is. `dir_start`,
/// `dir_len`, `base` and `data_pos` are updated, and "Relative" is set if offsets are
/// relative to the IFD. This also changes the byte order!
///
/// @perl Image::ExifTool::MakerNotes::LocateIFD
pub fn locate_ifd(et: &mut ExifTool, dir: &mut DirInfo) -> Option<i64> {
    let dir_start = dir.start();
    // (ignore MakerNotes DirLen since sometimes this is incorrect)
    let size = dir.data_len.unwrap_or_else(|| dir.data().len() as i64) - dir_start;
    let dir_len = dir.dir_len.unwrap_or(size);
    // the IFD should be within the first 32 bytes
    // (Kyocera sets the current record at 22 bytes)
    let mut tries = (0, 32);
    let mut ifd_offset_pos = None;
    // make sure Base and DataPos are defined
    shift_base(dir, 0);

    // use tag information (if provided) to determine directory location
    if let Some(sub) = dir.tag_info.as_ref().and_then(|t| t.sub_dir()) {
        if !has_proc(&sub, "ProcessUnknown") && !has_proc(&sub, "ProcessUnknownOrPreview") {
            let start = ifd_of_sub_dir(et, dir, &sub);
            // add offset to the start of the directory if necessary
            let offset_pt = sub.get("OffsetPt");
            if offset_pt.truthy() {
                let order = sub.byte_order.clone().unwrap_or_default();
                match Order::parse(&order) {
                    Some(o) if order.len() > 2 => crate::engine::binary::set_order(o),
                    _ => {
                        crate::perl::warn(
                            "Can't have variable byte ordering for SubDirectories using OffsetPt\n",
                        );
                        return None;
                    }
                };
                let mut vars = Vars::et();
                vars.set("valuePtr", dir_start);
                let pos = et.run_src(&offset_pt.to_pstr(), &mut vars).unwrap_or_default();
                ifd_offset_pos = Some(pos.to_int() - dir_start);
            }
            // pinpoint position to look for this IFD
            tries = (start - dir_start, start - dir_start);
        }
    }
    // scan for something that looks like an IFD
    // (14 bytes is minimum size for an IFD)
    for offset in (tries.0..=tries.1).step_by(2) {
        if offset + 14 > dir_len {
            break;
        }
        let pos = dir_start + offset;
        let data = dir.data();
        // look for a standard TIFF header (Nikon uses it, others may as well),
        if set_byte_order(data.substr(pos, 2)) && get16u(&data, pos + 2) == 0x2a {
            ifd_offset_pos = Some(4);
        }
        if let Some(ptr_pos) = ifd_offset_pos.take() {
            // get pointer to IFD
            let ptr = get32u(&data, pos + ptr_pos);
            if ptr >= ptr_pos + 4 && ptr + offset + 14 <= dir_len {
                // shift directory start and shorten dirLen accordingly
                skip(dir, ptr + offset);
                // shift pointer base to the start of the TIFF header
                let shift = dir.pos() + dir_start + offset;
                shift_base(dir, shift);
                dir.set("Relative", 1); // set "relative offsets" flag
                return Some(ptr + offset);
            }
        }
        // look for a standard IFD (starts with 2-byte entry count)
        let mut num = get16u(&data, pos);
        // number of entries in an IFD should be between 1 and 255
        if num == 0 {
            continue;
        } else if num & 0xff == 0 {
            // lower byte is zero -- byte order could be wrong
            toggle_byte_order();
            num >>= 8;
        } else if num & 0xff00 != 0 {
            // upper byte isn't zero -- not an IFD
            continue;
        }
        let bytes_from_end = size - (offset + 2 + 12 * num);
        if bytes_from_end < 4 && bytes_from_end != 2 && bytes_from_end != 0 {
            continue;
        }
        if is_ifd(et, dir, pos, num, size) {
            skip(dir, offset); // update directory start
            return Some(offset); // success!!
        }
    }
    None
}

/// Move the start of a directory.
fn skip(dir: &mut DirInfo, offset: i64) {
    dir.dir_start = Some(dir.start() + offset);
    dir.dir_len = Some(dir.dir_len.unwrap_or(0) - offset);
}

/// Does this sub-directory have one of the subroutines of this module as `ProcessProc`?
fn has_proc(sub: &SubDir, name: &str) -> bool {
    let is = |c: &crate::perl::CodeRef| c.is(&format!("Image::ExifTool::MakerNotes::{name}"));
    sub.process_proc.as_ref().is_some_and(is)
}

/// Look for the IFD at the "Start" specified in the sub-directory information, and shift
/// the base of the directory if there is a "Base".
fn ifd_of_sub_dir(et: &mut ExifTool, dir: &mut DirInfo, sub: &SubDir) -> i64 {
    let mut start = dir.start();
    if let Some(e) = &sub.start {
        let mut vars = Vars::et();
        vars.set("valuePtr", start);
        start = et.run_int(e, &mut vars);
    }
    let Some(e) = sub.base.as_ref().filter(|e| !e.src.is_empty() && e.src != "0") else { return start };
    // calculate subdirectory start relative to $base for eval
    let mut vars = Vars::et();
    vars.set("start", start + dir.pos());
    vars.set("base", dir.base());
    let shift = et.run_int(e, &mut vars);
    // shift directory base (note: we may do this again below
    // if an OffsetPt is defined, but that doesn't matter since
    // the base shift is relative to DataPos, which we set too)
    shift_base(dir, shift);
    // this is a relative directory if Base depends on $start
    if rx!(r"\$start\b").is_match(&e.src) {
        dir.set("Relative", 1);
        // hack to fix Leica quirk
        if has_proc(sub, "FixLeicaBase") {
            let old = dir.dir_start.replace(start);
            shift_leica_base(dir);
            dir.dir_start = old;
        }
    }
    start
}

/// Do a quick validation of all format types of an IFD with `num` entries at `pos`.
fn is_ifd(et: &mut ExifTool, dir: &mut DirInfo, pos: i64, num: i64, size: i64) -> bool {
    let data = dir.data();
    let make = et.str("Make");
    for index in 0..num {
        let entry = pos + 2 + 12 * index;
        let format = get16u(&data, entry + 2);
        let count = get32u(&data, entry + 4);
        if format == 0 {
            // patch for buggy Samsung NX200 JPEG MakerNotes entry count
            if num == 23 && index == 21 && make == "SAMSUNG" {
                et.patch16(dir, pos, 21); // really 21 IFD entries!
                et.warn_minor("Fixed incorrect Makernote entry count", 1);
                break;
            }
            // allow everything to be zero if not first entry
            // because some manufacturers pad with null entries
            if count == 0 && index != 0 {
                continue;
            }
            // patch for Canon EOS 40D firmware 1.0.4 bug: allow zero format for last entry
            if index == num - 1 && pstr::index(&et.str("Model"), b"EOS 40D", 0).is_some() {
                continue;
            }
        }
        // patch for Sony cameras like the DSC-P10 that have invalid MakerNote entries
        if num == 12 && make == "SONY" && index >= 8 {
            continue;
        }
        // patch for Apple ProRaw DNG which uses format 16 in the maker notes
        if format == 16 && make == "Apple" {
            continue;
        }
        // (would like to verify tag ID, but some manufactures don't
        //  sort entries in order of tag ID so we don't have much of
        //  a handle to verify this field)
        // verify format
        if !(1..=13).contains(&format) {
            return false;
        }
        // count must be reasonable (can't test for zero count because
        // cameras like the 1DmkIII use this value)
        if count & 0xff00_0000 != 0 {
            return false;
        }
        // extra tests to avoid mis-identifying Samsung makernotes (GT-I9000, etc)
        if num == 1 {
            let value_size = count * format_bytes(format);
            if value_size > 4 && (value_size > size || get32u(&data, entry + 8) > 0x10000) {
                return false;
            }
        }
    }
    true
}

/// The base of Leica maker notes is 8 bytes earlier if there is unused space.
fn shift_leica_base(dir: &mut DirInfo) {
    let data = dir.data();
    let start = dir.start();
    let values = get_value_blocks(&data, start);
    if let Some((first, _)) = values.sizes.first_key_value() {
        if first - (get16u(&data, start) * 12 + 4) > 8 {
            shift_base(dir, -8);
        }
    }
}

// ---- processing -------------------------------------------------------------------

/// Fix base offset for Leica maker notes.
///
/// @perl Image::ExifTool::MakerNotes::FixLeicaBase
fn fix_leica_base(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    shift_leica_base(dir);
    process_exif(et, dir, table)
}

/// Process Canon maker notes.
///
/// @perl Image::ExifTool::MakerNotes::ProcessCanon
fn process_canon(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // identify Canon MakerNote footer in HtmlDump
    // (this code moved from FixBase so it also works for Adobe MakN in DNG images)
    let dir_len = dir.dir_len.unwrap_or(0);
    if et.is_dump() && dir_len > 8 {
        let pos = dir.start() + dir_len - 8;
        if let Some(old) = canon_footer(&dir.data(), pos) {
            let mut tip = format!("Original maker note offset: 0x{old:04x}");
            let new = dir.start() + dir.pos();
            if old != new {
                tip += &format!("\nCurrent maker note offset: 0x{new:04x}");
            }
            et.hdump(dir.base() + dir.pos() + pos, 8, "[Canon MakerNotes footer]", Some(&tip), 0, None);
        }
    }
    // process as normal
    process_exif(et, dir, table)
}

/// Process GE type 2 maker notes.
///
/// @perl Image::ExifTool::MakerNotes::ProcessGE2
fn process_ge2(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // these maker notes are missing the IFD entry count, but they
    // always have 25 entries, so write the entry count manually
    et.patch16(dir, dir.start(), 25);
    process_exif(et, dir, table)
}

/// Process broken Kodak type 8b maker notes.
///
/// @perl Image::ExifTool::MakerNotes::ProcessKodakPatch
fn process_kodak_patch(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // these maker notes have an 2 extra null bytes either before or after the entry count,
    // so fix this by making a 2-byte entry count just before the first IFD entry
    if dir.dir_len.unwrap_or(0) < 4 {
        return 0;
    }
    let (data, start) = (dir.data(), dir.start());
    let num = match get16u(&data, start) {
        0 => get16u(&data, start + 2),
        n => n,
    };
    et.patch16(dir, start + 2, num);
    dir.dir_start = Some(start + 2);
    process_exif(et, dir, table)
}

/// Is this a JPEG image instead of a directory?
fn is_preview(dir: &DirInfo) -> bool {
    dir.len() > 6 && dir.data().substr(dir.start(), 3) == b"\xff\xd8\xff"
}

/// Process unknown maker notes or PreviewImage.
///
/// @perl Image::ExifTool::MakerNotes::ProcessUnknownOrPreview
fn process_unknown_or_preview(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // check to see if this is a preview image
    if !is_preview(dir) {
        return process_unknown(et, dir, table);
    }
    et.verbose_dir("PreviewImage", None, None);
    if et.is_dump() {
        let pos = dir.pos() + dir.base() + dir.start();
        let tip = format!("Size: {} bytes", dir.len());
        et.hdump(pos, dir.len(), "(MakerNotes:PreviewImage data)", Some(&tip), 0, None);
    }
    et.found_tag("PreviewImage", dir.data().substr(dir.start(), dir.len()));
    1
}

/// Write unknown maker notes or PreviewImage. Returns the data (empty to delete it).
///
/// @perl Image::ExifTool::MakerNotes::WriteUnknownOrPreview
fn write_unknown_or_preview(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> Option<PStr> {
    // check to see if this is a preview image
    if !is_preview(dir) {
        // rewrite MakerNote IFD
        return write_exif(et, dir, tags);
    }
    let data = dir.data().substr(dir.start(), dir.len());
    let preview = table("Extra").info("PreviewImage")?;
    let Some(nv) = et.get_new_value_hash(&preview, None) else { return Some(data) };
    // write or delete new preview (if deleted, it can't currently be added back again)
    let val = et.get_new_value(&nv).filter(Sv::truthy).map(|v| v.data()).unwrap_or_default();
    if et.verbose() > 1 {
        et.verbose_value("- MakerNotes:PreviewImage", &data.clone().into(), "");
        if !val.is_empty() {
            et.verbose_value("+ MakerNotes:PreviewImage", &val.clone().into(), "");
        }
    }
    et.w.changed += 1;
    Some(val)
}

/// Process unknown maker notes assuming it is in EXIF IFD format.
///
/// @perl Image::ExifTool::MakerNotes::ProcessUnknown
fn process_unknown(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    if locate_ifd(et, dir).is_none() {
        et.set("UnknownByteOrder", ""); // indicates we tried but didn't set byte order
        et.warn_minor([b"Unrecognized ", &dir.name()[..]].concat(), 1);
        return 0;
    }
    et.set("UnknownByteOrder", byte_order().name());
    if et.verbose() > 1 {
        let indent = et.indent.strip_suffix("| ").map(|i| format!("{i}  "));
        let indent = indent.as_ref().unwrap_or(&et.indent);
        let pos = dir.start() + dir.pos() + dir.base();
        outf!(et.options.text_out, "{indent}Found IFD at offset 0x{pos:04x} in maker notes:\n");
    }
    process_exif(et, dir, table)
}

// ---- functions for Perl code ------------------------------------------------------

/// `LocateIFD($et, $dirInfo)`: the offset of the IFD, or undef.
fn locate_ifd_in(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let hash = a.get(1).unwrap_or(&Sv::Undef);
    let mut dir = DirInfo::from_sv(hash);
    let found = locate_ifd(et, &mut dir);
    dir.write_back(hash);
    found.map_or(Sv::Undef, Sv::Int)
}

/// `GetValueBlocks($dataPt, $dirStart, $tagPtr)`: the two lookups. The last one is the result in
/// scalar context.
fn value_blocks(_: &mut ExifTool, a: &[Sv]) -> Vec<Sv> {
    let data = a.first().map(Sv::data).unwrap_or_default();
    let blocks = get_value_blocks(&data, a.get(1).map_or(0, Sv::to_int));
    if let Some(Sv::Hash(tags)) = a.get(2) {
        tags.borrow_mut().extend(blocks.tags.iter().map(|(id, pos)| (id.to_string().into(), Sv::Int(*pos))));
    }
    let lookup = |sizes: &BTreeMap<i64, i64>| -> Hv {
        sizes.iter().map(|(pos, size)| (pos.to_string().into(), Sv::Int(*size))).collect()
    };
    let mut adjusted = lookup(&blocks.adjusted);
    if let Some(min) = blocks.min {
        adjusted.extend([("MIN".into(), Sv::Int(min)), ("MAX".into(), Sv::Int(blocks.max))]);
    }
    vec![Sv::hash(lookup(&blocks.sizes)), Sv::hash(adjusted)]
}

crate::subs! { "Image::ExifTool::MakerNotes" =>
    Process FixBase = |et, dir, _| fix_base(et, dir);
    Val LocateIFD = locate_ifd_in;
    Ctx GetMakerNoteOffset = (
        // (it ends with an array, which gives the number of its elements in scalar context)
        |et, _| Sv::Int(get_maker_note_offset(et).1.len() as i64),
        |et, _| {
            let (relative, offsets) = get_maker_note_offset(et);
            let relative = relative.map_or(Sv::Undef, Sv::Int);
            std::iter::once(relative).chain(offsets.into_iter().map(Sv::Int)).collect()
        },
    );
    Ctx GetValueBlocks = (|et, a| value_blocks(et, a).pop().unwrap_or_default(), value_blocks);
    Process FixLeicaBase = fix_leica_base;
    Process ProcessCanon = process_canon;
    Process ProcessGE2 = process_ge2;
    Process ProcessKodakPatch = process_kodak_patch;
    Process ProcessUnknown = process_unknown;
    Process ProcessUnknownOrPreview = process_unknown_or_preview;
    Write WriteUnknownOrPreview = write_unknown_or_preview;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::put16;
    use crate::engine::binary::{set16, set32, set_order};

    /// IFD with strings of the given lengths, which start `pad` bytes after the entries.
    /// `shift` is added to their offsets, or they are relative to their entry.
    fn ifd(pad: usize, shift: i64, entry_based: bool, sizes: &[i64]) -> Vec<u8> {
        let start = (2 + 12 * sizes.len() + pad) as i64 + shift;
        let mut d = set16(sizes.len() as i64).to_vec();
        let mut values = Vec::new();
        for (i, &n) in (0..).zip(sizes) {
            let entry = if entry_based { 2 + 12 * i } else { 0 };
            d.extend([set16(i + 1), set16(2)].concat());
            d.extend([set32(n), set32(start - entry + values.len() as i64)].concat());
            values.resize(values.len() + n as usize, b'x');
        }
        d.resize(d.len() + pad, 0);
        d.extend(values);
        d
    }

    fn reader(make: &str, model: &str) -> ExifTool {
        let mut et = ExifTool::new();
        et.init();
        et.set("Make", make);
        et.set("Model", model);
        set_order(Order::Big);
        et
    }

    /// Result of fix_base(), new base, and the entries "Relative" and "FixedBy".
    fn fix(make: &str, option: Option<&str>, data: Vec<u8>, edit: fn(&mut DirInfo)) -> String {
        let mut et = reader(make, "");
        et.options.fix_base = option.map(PStr::from).into();
        let mut dir = DirInfo { base: Some(12), data_pos: Some(0), ..DirInfo::from_data(data) };
        edit(&mut dir);
        let sum = dir.base() + dir.pos();
        let shift = fix_base(&mut et, &mut dir);
        assert_eq!(dir.base() + dir.pos(), sum);
        let text = |key| dir.get(key).defined().map_or("-".into(), |v| v.to_text());
        format!("{shift} {} {} {}", dir.base(), text("Relative"), text("FixedBy"))
    }

    #[test]
    fn base_of_offsets() {
        set_order(Order::Big);
        let normal = |d: &mut DirInfo| d.dir_name = Some("MakerNotes".into());
        let fixed = |d: &mut DirInfo| d.fix_base = Some(1);
        let far = |d: &mut DirInfo| (d.fix_base, d.data_pos) = (Some(1), Some(500));
        let sizes = [10, 20, 30];
        let moved = || ifd(4, 100, false, &sizes);
        assert_eq!(fix("", None, ifd(4, 0, false, &sizes), normal), "0 12 - -");
        assert_eq!(fix("", None, moved(), normal), "0 12 - -");
        assert_eq!(fix("", None, moved(), fixed), "-100 -88 - -");
        assert_eq!(fix("", None, ifd(4, 18, false, &sizes), |d| d.fix_base = Some(2)), "0 12 - -");
        assert_eq!(fix("", None, ifd(4, 0, false, &sizes), far), "500 512 1 -");
        assert_eq!(fix("PENTAX", None, ifd(4, 0, false, &sizes), far), "500 512 0 -");
        assert_eq!(fix("", None, ifd(0, 0, true, &sizes), normal), "2 14 1 -");
        assert_eq!(fix("", None, ifd(6, 0, true, &sizes), fixed), "2 14 1 -");
        // FixBase option
        assert_eq!(fix("", Some("+7"), moved(), normal), "7 19 - +7");
        assert_eq!(fix("", Some("+7"), moved(), fixed), "-93 -81 - +7");
        assert_eq!(fix("", Some(""), moved(), normal), "-100 -88 - -100");
        // original offset at the end of Canon maker notes
        let canon = |pad: &[u8]| [&ifd(4, 0, false, &sizes)[..], pad, b"MM\0\x2a", &set32(900)].concat();
        assert_eq!(fix("Canon", None, canon(b"xx"), normal), "-900 -888 - -900");
        assert_eq!(fix("Canon", None, canon(b""), normal), "0 12 - -");
        assert_eq!(fix("Canon", Some("-5"), canon(b""), normal), "-5 7 - -5");
        // the offset of PrintIM is only used if it is right
        let mut d = ifd(4, 30, false, &sizes);
        put16(0xe00, &mut d, 2);
        assert_eq!(fix("", None, d.clone(), fixed), "-30 -18 - -");
        d.splice(72.., *b"PrintIM\0");
        assert_eq!(fix("", None, d, fixed), "0 12 - -");
    }

    /// Result of locate_ifd(), base, byte order, and the entry count that was found.
    fn locate(make: &str, model: &str, data: &[u8]) -> Option<(i64, i64, &'static str, i64)> {
        let mut et = reader(make, model);
        let mut dir = DirInfo { base: Some(12), data_pos: Some(50), ..DirInfo::from_data(data) };
        let offset = locate_ifd(&mut et, &mut dir)?;
        assert_eq!((dir.start(), dir.len()), (offset, data.len() as i64 - offset));
        Some((offset, dir.base(), byte_order().name(), get16u(&dir.data(), offset)))
    }

    #[test]
    fn start_of_ifd() {
        set_order(Order::Big);
        let big = ifd(4, 0, false, &[10, 20]);
        set_order(Order::Little);
        let little = ifd(4, 0, false, &[10, 20]);
        set_order(Order::Big);
        assert_eq!(locate("", "", &big), Some((0, 12, "MM", 2)));
        assert_eq!(locate("", "", &[b"ACME\0\0\0\0", &big[..]].concat()), Some((8, 12, "MM", 2)));
        assert_eq!(locate("", "", &[b"ACME", &little[..]].concat()), Some((4, 12, "II", 2)));
        let tiff = [b"ACMEII\x2a\0\x0a\0\0\0zz", &little[..]].concat();
        assert_eq!(locate("", "", &tiff), Some((14, 66, "II", 2)));
        assert_eq!(locate("", "", &[b'x'; 200]), None);
        // wrong number of entries, and empty entries
        set_order(Order::Big);
        let entry = |id, format, count| [&set16(id)[..], &set16(format), &set32(count), &set32(65)].concat();
        let mut nx200 = set16(23).to_vec();
        (0..23).for_each(|i| nx200.extend(if i < 21 { entry(i + 1, 2, 4) } else { entry(i + 1, 0, 1) }));
        nx200.extend([0; 8]);
        assert_eq!(locate("SAMSUNG", "NX200", &nx200), Some((0, 12, "MM", 21)));
        assert_eq!(locate("", "", &nx200), Some((4, 12, "MM", 2)));
        let last = [&set16(2)[..], &entry(1, 2, 10), &entry(2, 0, 5), &[0; 34]].concat();
        assert_eq!(locate("Canon", "Canon EOS 40D", &last).map(|r| r.0), Some(0));
        assert_eq!(locate("Canon", "Canon EOS 50D", &last).map(|r| r.0), Some(4));
    }
}
