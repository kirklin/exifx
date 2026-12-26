// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WriteExif.pl`. It also has functions that are needed for reading: inverse
//! conversions, and checks of IFDs and the image data they refer to.

mod entry;
mod ifd;
mod image;
mod offsets;
mod rebuild;
mod subdir;
mod value;

pub use rebuild::rebuild_maker_notes;

use crate::value::ToSize;
use crate::{rx, strcat};
use crate::engine::ExifTool;
use crate::engine::binary::{byte_order, get16u, get32u, set16, set32, set_byte_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::Table;
use crate::engine::tag::TagRef;
use crate::formats::exif::format_bytes;
use crate::formats::exif::ifd::{process_exif, OffsetInfo};
use crate::formats::exif::lens::get_lens_info;
use crate::regex::split_words;
use crate::value::{num, Str, Value};
use crate::warnings::warn;
use crate::write::values::check_value;
use ifd::IfdWriter;

// ---- inverse conversions ----------------------------------------------------------

/// `InverseOffsetTime`: time zone for the OffsetTime tags from a time zone, a
/// date and time, or "now".
pub fn inverse_offset_time(et: &mut ExifTool, val: &Str) -> Option<Str> {
    let mut val = val.clone();
    if val.eq_ignore_ascii_case(b"now") {
        val = et.time_now(true).into();
    }
    if rx!(r"Z$").is_match(&val) {
        return Some("+00:00".into());
    }
    let c = rx!(r"([-+])(\d{1,2}):?(\d{2})").captures(&val)?;
    Some(format!("{}{:02}:{:02}", c.text(1), c.int(2), c.int(3)).into())
}

/// `ConvertLensInfo`: the four numbers of LensInfo from a string like
/// "12-20mm f/3.8-4.5".
pub fn convert_lens_info(val: &Value) -> Value {
    // (allow unknown "?" values)
    match get_lens_info(&val.to_str(), true) {
        Some(a) => a.join(&b' ').into(),
        None => val.clone(),
    }
}

/// `GetCFAPattern`: numbers for CFAPattern from `[Blue,Green][Green,Red]`.
pub fn get_cfa_pattern(val: &Str) -> Option<Str> {
    const COLORS: [&str; 7] = ["red", "green", "blue", "cyan", "magenta", "yellow", "white"];
    let rows = rx!(r"\]\s*\[").split(val, 0);
    let Some(first) = rows.first() else {
        warn("Rows not properly bracketed by '[]'\n");
        return None;
    };
    let count = rx!(r",").split(first, 0).len();
    if count == 0 {
        warn("Colors not separated by ','\n");
        return None;
    }
    let mut out = format!("{} {count}", rows.len());
    for row in &rows {
        let cols = rx!(r",").split(row, 0);
        if cols.len() != count {
            warn("Inconsistent number of colors in each row\n");
            return None;
        }
        for col in cols {
            // remove remaining brackets and any spaces
            let name: Vec<u8> = col.iter().copied().filter(|b| !matches!(b, b' ' | b'[' | b']')).collect();
            let Some(i) = COLORS.iter().position(|c| name.eq_ignore_ascii_case(c.as_bytes())) else {
                warn(strcat!["Unknown color '", name, "'\n"]);
                return None;
            };
            out.push_str(&format!(" {i}"));
        }
    }
    Some(out.into())
}

/// `EncodeExifText`: text with an 8-byte character code. This must be called
/// from RawConvInv, so that the byte order of the EXIF is known.
pub fn encode_exif_text(et: &mut ExifTool, val: &Str) -> Str {
    // does the string contain special characters?
    if val.is_ascii() {
        return [b"ASCII\0\0\0", &val[..]].concat().into();
    }
    let order = et.get_new_values("ExifUnicodeByteOrder").first().and_then(|v| Order::parse(v.to_str()));
    let text = et.encode(val, "UTF16", order);
    [b"UNICODE\0", &text[..]].concat().into()
}

// ---- checks ------------------------------------------------------------------------

/// `CheckExif`: check a raw value before writing it.
pub fn check_exif(_: &mut ExifTool, tag: &TagRef, val: &mut Value) -> Option<Str> {
    let set = |v: Option<Str>| v.filter(|v| !v.is_empty() && *v != "0");
    let table = tag.table();
    let format =
        set(tag.format()).or_else(|| set(tag.writable())).or_else(|| set(table.and_then(|t| t.writable())));
    match format.filter(|f| *f != "1") {
        Some(f) => check_value(val, &f.to_text(), tag.count()),
        // OK to have no format for makernotes
        None if tag.groups().is_some_and(|g| g.name(0) == "MakerNotes") => None,
        None => Some("No writable format".into()),
    }
}

/// `ValidateIFD`: do the entries of an IFD look right? This is a strict
/// test for IFDs that may not exist. The IFD is read from the file.
pub fn validate_ifd(dir: &DirInfo, dir_start: Option<i64>) -> bool {
    let Some(raf) = &dir.raf else { return false };
    let start = dir_start.unwrap_or_else(|| dir.start()) + dir.pos() + dir.base();
    if !raf.seek(start, 0) {
        return false;
    }
    let Some(count) = raf.read_exact(2).map(|d| get16u(&d, 0)) else { return false };
    if count <= 1 || count >= 64 {
        return false;
    }
    let Some(entries) = raf.read_exact(12 * count) else { return false };
    let mut last_id = -1;
    for pos in (0..count).map(|i| 12 * i) {
        let id = get16u(&entries, pos);
        let format = get16u(&entries, pos + 2);
        if id <= last_id && !dir.flag("AllowOutOfOrderTags")
            || !(1..=13).contains(&format)
            || get32u(&entries, pos + 4) == 0
        {
            return false;
        }
        last_id = id;
    }
    true
}

/// `GetOffList`: offsets of values after
/// the end of an IFD. They are sorted as text, not as numbers. This is needed to fix the
/// count of tags in Kodak SubIFD3.
pub fn get_off_list(data: &[u8], dir_start: i64, data_pos: i64, entries: i64, table: Table) -> Vec<i64> {
    let ifd_end = dir_start + 2 + 12 * entries + data_pos;
    let mut offsets: Vec<i64> = Vec::new();
    for entry in (0..entries).map(|i| dir_start + 2 + 12 * i) {
        let format = get16u(data, entry + 2);
        if !(1..=13).contains(&format) {
            continue;
        }
        let size = format_bytes(format) * get16u(data, entry + 4);
        if size <= 4 && !table.info(get16u(data, entry)).is_some_and(|t| t.flag("FixCount")) {
            continue;
        }
        let offset = get16u(data, entry + 8);
        if offset >= ifd_end && !offsets.contains(&offset) {
            offsets.push(offset);
        }
    }
    offsets.sort_by_key(i64::to_string);
    offsets
}

/// `ValidateImageData`: check the size of the image data
/// if it isn't compressed. `writing` makes some of the problems an error.
pub fn validate_image_data(et: &mut ExifTool, info: &OffsetInfo, dir_name: &str, writing: bool) {
    // determine the expected size of the image data for an uncompressed image
    // (0x102 BitsPerSample, 0x103 Compression and 0x115 SamplesPerPixel
    //  all default to a value of 1 if they don't exist)
    let compression = info.value(0x103);
    let (width, height) = (info.value(0x100), info.value(0x101));
    if compression.is_defined() && !compression.str_eq("1") || !width.truthy() || !height.truthy() {
        return;
    }
    let Some((counts_tag, counts)) = info.pair(0x117).or_else(|| info.pair(0x145)) else { return };
    let samples = info.value(0x115);
    let samples = if samples.truthy() { samples } else { Value::Int(1) };
    if samples.to_num() > 1000.0 {
        if writing {
            et.error("Invalid SamplesPerPixel");
        } else {
            et.warn("Invalid SamplesPerPixel");
        }
        return;
    }
    let bits = info.value(0x102);
    let bits: Vec<Value> = if bits.truthy() {
        split_words(&bits.to_str()).into_iter().map(Value::from).collect()
    } else {
        vec![Value::Int(1); samples.to_int().max(0).to_size()]
    };
    let bits = check_bits_per_sample(et, bits, &samples, dir_name);
    let sum = |list: Vec<Value>| list.iter().fold(Value::Int(0), |total, n| num::add(&total, n));
    let total = sum(split_words(&counts.to_str()).into_iter().map(Value::from).collect());
    let expected = num::mul(&num::mul(&width, &height), &sum(bits));
    let expected = num::int(&num::div(&num::add(&expected, &Value::Int(7)), &Value::Int(8)).unwrap_or_default());
    if expected.num_eq(&total)
        // (this problem seems normal for certain types of RAW files...)
        || matches!(&et.tiff_type[..], b"K25" | b"KDC" | b"MEF" | b"ORF" | b"SRF")
    {
        return;
    }
    // undersized is a bigger problem because we may lose data
    let under = expected.to_num() > total.to_num();
    let msg = format!(
        "{}sized {dir_name} {} ({} bytes, but expected {})",
        if under { "Under" } else { "Over" },
        counts_tag.name(),
        total.to_text(),
        expected.to_text(),
    );
    if under && writing {
        // this is a serious error if we are writing the file and there
        // is a chance that we may not copy all of the image data
        // (but make it minor to allow the file to be written anyway)
        et.error_minor(msg, true);
    } else {
        et.warn_minor(msg, i64::from(!under));
    }
}

/// Check that there is a valid number of bits for each sample. Missing values are added.
fn check_bits_per_sample(et: &mut ExifTool, mut bits: Vec<Value>, samples: &Value, dir_name: &str) -> Vec<Value> {
    let count = samples.to_num();
    if bits.len() as f64 == count {
        return bits;
    }
    let minor = i64::from(et.doc_num.truthy() || et.file_type != "TIFF");
    if et.file_type != "EPS" || bits.len() != 1 {
        // (just a warning for this problem)
        let s = if samples.str_eq("1") { "" } else { "s" };
        et.warn_minor(format!("{dir_name} BitsPerSample should have {} value{s}", samples.to_text()), minor);
    }
    let first = bits.first().cloned().unwrap_or_default();
    while (bits.len() as f64) < count {
        bits.push(first.clone());
    }
    for b in &bits {
        if !b.str_eq(first.to_str()) {
            et.warn_minor(format!("{dir_name} BitsPerSample values are different"), minor);
        }
        if b.to_num() < 1.0 || b.to_num() > 32.0 {
            et.warn_minor(format!("Invalid {dir_name} BitsPerSample value"), minor);
        }
    }
    bits
}

/// `AddImageDataHash`: add the image data that an IFD refers to
/// to the hash for ImageDataHash.
pub fn add_image_data_hash(et: &mut ExifTool, dir: &DirInfo, info: &OffsetInfo) {
    /// Size of data that runs to the end of the file (for Panasonic).
    const ALL: i64 = 999_999_999;
    let Some(raf) = dir.raf.clone() else { return };
    let number = |v: &Str| {
        let digits = !v.is_empty() && v.iter().all(u8::is_ascii_digit);
        digits.then(|| Value::from(v).to_int())
    };
    for id in info.ids() {
        // (ignore values that are only used for validation)
        let Some((tag, offsets)) = info.pair(id) else { continue };
        if !tag.flag("IsImageData") {
            continue; // only consider image data
        }
        let sizes = if tag.flag("NotRealPair") {
            vec![Some(ALL)]
        } else {
            match tag.offset_pair().and_then(|i| info.pair(i)) {
                Some((_, sizes)) => split_words(&sizes.to_str()).iter().map(number).collect(),
                None => continue,
            }
        };
        let mut total = 0;
        for (offset, size) in split_words(&offsets.to_str()).iter().zip(sizes) {
            if let (Some(offset), Some(size @ 1..)) = (number(offset), size) {
                if raf.seek(offset, 0) {
                    // (offset is absolute)
                    total += et.image_data_hash(&raf, Some(size), None, false);
                }
            }
        }
        if et.verbose() != 0 {
            let name = format!("{}:{}", dir.name(), tag.name());
            let name = rx!(r"Offsets?|Start$").replace(name.as_bytes(), |_| Str::EMPTY).unwrap_or(name.into());
            et.vprint(0, format!("{}(ImageDataHash: {total} bytes of {name} data)\n", et.indent));
        }
    }
}

// ---- IFDs --------------------------------------------------------------------------

/// Read an IFD with a header like a TIFF file, and offsets relative to it (camera profiles
/// in DNG files).
pub fn process_tiff_ifd(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    match tiff_ifd_header(et, dir) {
        Ok(mut ifd) => {
            if et.is_dump() {
                let name = dir.name();
                let endian = if byte_order() == Order::Little { "Little" } else { "Big" };
                let tip = format!(
                    "Byte order: {endian} endian\nIdentifier: 0x{:04x}\n{name} offset: 0x{:04x}",
                    tiff_ifd_magic(dir),
                    ifd.start()
                );
                et.hdump(ifd.base(), 8, &format!("{name} header"), Some(&tip), 0, None);
            }
            process_exif(et, &mut ifd, table)
        }
        Err(msg) => {
            if let Some(m) = msg {
                et.warn(m);
            }
            0
        }
    }
}

/// Write an IFD with a header like a TIFF file.
pub fn write_tiff_ifd(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<Str> {
    match tiff_ifd_header(et, dir) {
        Ok(mut ifd) => {
            let new = write_exif(et, &mut ifd, table)?;
            // don't add header if directory is being deleted
            if new.is_empty() {
                return Some(new);
            }
            // return directory with TIFF-like header
            let order = byte_order().name().as_bytes();
            Some([order, &set16(tiff_ifd_magic(dir)), &set32(8), &new[..]].concat().into())
        }
        Err(Some(msg)) => {
            et.error(msg);
            None
        }
        // (the result of the original if there is no header is 0, which is written like that)
        Err(None) => Some(Str::from_static(b"0")),
    }
}

/// Identifier expected in the header.
fn tiff_ifd_magic(dir: &DirInfo) -> i64 {
    dir.tag_info.as_ref().and_then(|t| t.sub_dir()?.more_int("Magic")).unwrap_or(0x2a)
}

/// Read the header of an IFD, and set the byte order. Returns the location of the IFD, or an
/// error message (if there is a header at all).
fn tiff_ifd_header(_: &mut ExifTool, dir: &DirInfo) -> Result<DirInfo, Option<String>> {
    let raf = dir.raf.clone().ok_or(None)?;
    let base = dir.base();
    if !raf.seek(base, 0) {
        return Err(None);
    }
    let header = raf.read_exact(8).ok_or(None)?;
    if !set_byte_order(&header[..2]) || get16u(&header, 2) != tiff_ifd_magic(dir) {
        return Err(Some(format!("Invalid {} header", dir.name())));
    }
    let offset = get32u(&header, 4);
    let mut ifd = DirInfo::from_data(header);
    ifd.dir_name = dir.dir_name.clone();
    ifd.parent = dir.parent.clone();
    ifd.base = Some(base);
    ifd.data_len = Some(8);
    ifd.data_pos = Some(0);
    ifd.dir_start = Some(offset);
    ifd.dir_len = Some(8 - offset);
    ifd.raf = Some(raf);
    ifd.set("NewDataPos", 8);
    Ok(ifd)
}

/// `WriteExif`: write an IFD and everything it refers to.
pub fn write_exif(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<Str> {
    IfdWriter::new(et, dir, table).write()
}

/// `SortIFD`: sort the entries of an IFD by tag ID.
/// `allow_zero` means that 0 is a valid ID, and not an empty entry.
fn sort_ifd(data: &mut [u8], dir_start: i64, entries: i64, allow_zero: bool) {
    let start = usize::try_from(dir_start + 2).unwrap_or(0);
    let len = 12 * usize::try_from(entries).unwrap_or(0);
    let Some(dir) = data.get_mut(start..start + len) else { return };
    let mut sorted: Vec<(i64, &[u8])> = Vec::new();
    for (i, entry) in dir.as_chunks::<12>().0.iter().enumerate() {
        let id = get16u(entry, 0);
        // silly software can pad directories with zero entries -- put these at the end
        let is_padding = id == 0 && i != 0 && !allow_zero;
        sorted.push((if is_padding { 0x10000 } else { id }, entry));
    }
    // (duplicate tag IDs, which shouldn't normally happen, stay in the same order)
    sorted.sort_by_key(|(id, _)| *id);
    let new = sorted.iter().flat_map(|(_, entry)| entry.iter().copied()).collect::<Vec<u8>>();
    dir.copy_from_slice(&new);
}

/// Bytes of a 32-bit integer.
fn int32(n: i64) -> Str {
    set32(n).as_slice().into()
}
