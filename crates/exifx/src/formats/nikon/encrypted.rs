// SPDX-License-Identifier: GPL-3.0-or-later
//! Encrypted information of Nikon cameras.
//!
//! The keys are the serial number and the shutter count, which are in other tags of the
//! maker notes. Only the parts that contain known tags are decrypted, unless the unknown
//! information is shown as well.

use crate::{rx, tables};
use crate::engine::ExifTool;
use crate::engine::binary::{byte_order, format_size, get32u, set_byte_order, set_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{add_tag_to_table, define_table, defined_table, Table};
use crate::engine::tag::{TagId, TagInfo, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::tables::def::{SubDir, TableDef};
use crate::value::{num, Str, Value};
use std::sync::OnceLock;

/// Decryption of a block of data. The algorithm is symmetrical, so this encrypts as well.
#[derive(Clone)]
struct Cipher {
    ci: u8,
    cj: u8,
    /// Start of the encrypted data: position of the first call of [`Cipher::apply`].
    start: Option<i64>,
}

impl Cipher {
    const CK: i128 = 0x60;

    /// Initialize the decryption parameters from the serial number and the shutter count.
    fn new(serial: &Value, count: &Value) -> Cipher {
        let key = num::to_uv(count).to_le_bytes()[..4].iter().fold(0, |key, b| key ^ b);
        let [table0, table1] = tables();
        Cipher { ci: table0[usize::from(num::to_uv(serial) as u8)], cj: table1[usize::from(key)], start: None }
    }

    /// Decrypt a part of the data (up to its end by default).
    ///
    /// The first call must be for the beginning of the encrypted data (the length may be zero).
    /// Later calls may decrypt data at any start point within the full data block.
    fn apply(&mut self, data: &mut [u8], start: i64, len: Option<i64>) {
        let n = i128::from(start - *self.start.get_or_insert(start));
        let (mut cj, mut ck) = (
            (i128::from(self.cj) + i128::from(self.ci) * (n * Cipher::CK + n * (n - 1) / 2)) as u8,
            (Cipher::CK + n) as u8,
        );
        let rest = usize::try_from(start).ok().and_then(|start| data.get_mut(start..)).unwrap_or_default();
        let len = len.map_or(rest.len(), |n| usize::try_from(n).unwrap_or(0).min(rest.len()));
        for b in &mut rest[..len] {
            cj = cj.wrapping_add(self.ci.wrapping_mul(ck));
            ck = ck.wrapping_add(1);
            *b ^= cj;
        }
    }
}

/// The decoding tables (ref 4: <http://www.cybercom.net/~dcoffin/dcraw/>).
fn tables() -> &'static [[u8; 256]; 2] {
    static TABLES: OnceLock<[[u8; 256]; 2]> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut tables = [[0; 256]; 2];
        for (table, list) in tables.iter_mut().zip(tables::nikon::XLAT.iter()) {
            for (b, n) in table.iter_mut().zip(*list) {
                *b = *n as u8;
            }
        }
        tables
    })
}

/// How much of the data to decrypt.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Only the parts that are used.
    Piecewise,
    /// Continuous to the end of the last known section.
    Known,
    All,
}

// ---- limits of known tags -------------------------------------------------------------

/// First definition of a tag, ignoring its condition.
fn first_info(table: Table, id: impl Into<TagId>) -> Option<TagRef> {
    table.entry(id)?.as_slice().first().cloned()
}

/// The offset of the end of the value of a tag. `None` if it can't be determined.
fn tag_end(table: Table, id: &TagId, ignore_sub_dir: bool) -> Option<i64> {
    let tag = first_info(table, id);
    // (can't pre-determine position of offset-based subdirectories)
    if ignore_sub_dir && tag.as_ref().is_some_and(|t| t.is_sub_dir()) {
        return None;
    }
    let format = tag.and_then(|t| t.format()).or_else(|| table.format()).unwrap_or_else(|| "int8u".into());
    let (format, count) = match rx!(r"^(.*)\[(\d+)\]$").captures(&format) {
        Some(c) => (c.str(1), c.int(2)),
        None => (format, 1),
    };
    let size = format_size(&format);
    (size != 0).then(|| id.num() as i64 + size * count)
}

/// The part of a directory with known tags, relative to its start. The rest isn't decrypted, to save time.
struct KnownPart {
    /// Not set if it is the start of the encrypted data.
    start: Option<i64>,
    end: Option<i64>,
}

/// Find the known tags in a table for encrypted data.
fn known_part(sub: &SubDir, table: Table) -> KnownPart {
    let start = sub.decrypt_start.unwrap_or(0);
    let mut ids = table.keys();
    let offset = match sub.dir_offset {
        Some(offset) => offset + start, // (relative to the start of the encrypted data)
        None => {
            // ignore tags that come before the start of encryption
            ids.retain(|id| id.num() >= start as f64);
            0
        }
    };
    let by_number = |a: &&TagId, b: &&TagId| a.num().total_cmp(&b.num());
    let (Some(first), Some(last)) = (ids.iter().min_by(by_number), ids.iter().max_by(by_number)) else {
        return KnownPart { start: Some(start), end: Some(start) };
    };
    KnownPart {
        start: (first.num() + offset as f64 > start as f64).then(|| first.num() as i64 + offset),
        end: tag_end(table, last, false).map(|end| end + offset),
    }
}

/// The end of the known tags in a directory that an offset table refers to.
fn known_end(offsets: Table, id: i64) -> Option<i64> {
    let table = offsets.entry(id)?.single()?.sub_dir()?.table()?;
    let last = table.keys().into_iter().max_by(|a, b| a.num().total_cmp(&b.num()))?;
    tag_end(table, &last, true)
}

// ---- offset tables ----------------------------------------------------------------------

/// A section of the data that an offset table points to.
struct Section {
    /// Position of the offset: ID of the tag.
    id: i64,
    offset: i64,
    known: bool,
}

/// Prepare to process a table of offsets, and decrypt the necessary data.
///
/// Returns the end of the decrypted data (or `None` for piecewise decryption). The lengths of the directories are added
/// to `lens`, with the IDs of their tags.
fn prepare_nikon_offsets(
    et: &mut ExifTool,
    data: &mut [u8],
    table: Table,
    start: i64,
    mode: Mode,
    cipher: &mut Cipher,
    lens: &mut Vec<(i64, i64)>,
) -> Option<i64> {
    let offset = table.var("NIKON_OFFSETS").to_int();
    let data_len = data.len() as i64;
    if offset + 4 > data_len || offset < start {
        return None;
    }
    let mut pos = offset + 4; // decrypt up to NumberOffsets
    cipher.apply(data, start, Some(pos - start));
    let count = get32u(data, offset);
    let more = count * 4; // more bytes to decrypt entire offsets table
    if offset + 4 + more > data_len {
        return None;
    }
    cipher.apply(data, pos, Some(more));
    pos += more;
    let mut sections = read_offsets(et, data, table, offset + 4, count);
    // sort offsets in ascending order, and use the differences to calculate
    // the lengths of the directories
    sections.sort_by_key(|s| (s.offset, s.id));
    sections.push(Section { id: 0, offset: data_len, known: false });
    let mut end = None;
    for pair in sections.windows(2) {
        let [this, next] = pair else { continue };
        let len = next.offset - this.offset;
        // just take the first tag ignoring the condition because we can't
        // necessarily evaluate the Condition before the data has been decrypted
        let tag = first_info(table, this.id);
        lens.push((this.id, len));
        match tag {
            _ if mode != Mode::Piecewise => {
                // keep track of end of last known directory
                if this.known {
                    end = Some(next.offset);
                }
            }
            Some(tag) if tag.unknown() == 0 => {
                // decrypt data piecewise as necessary
                let known_end = known_end(table, this.id).unwrap_or(0);
                if known_end > len {
                    et.warn_minor(format!("Data too short for {}", tag.name()), 1);
                }
                let len = if known_end != 0 { known_end.min(len) } else { len };
                cipher.apply(data, this.offset, Some(len));
            }
            _ => {}
        }
    }
    if mode == Mode::Piecewise {
        return None;
    }
    // decrypt the remaining required data
    let end = end.filter(|&end| mode != Mode::All && end >= pos).unwrap_or(data_len);
    cipher.apply(data, pos, Some(end - pos));
    Some(end)
}

/// Read the non-zero offsets, and create unknown subdirectories for them if Unknown > 1.
fn read_offsets(et: &ExifTool, data: &[u8], table: Table, start: i64, count: i64) -> Vec<Section> {
    let mut sections = Vec::new();
    for id in (0..count).map(|i| start + 4 * i) {
        let offset = get32u(data, id);
        if offset == 0 {
            continue;
        }
        let entry = table.entry(id);
        let known = entry.as_ref().is_some_and(|e| e.single().is_none_or(|t| t.unknown() == 0));
        if entry.is_none() && et.unknown() > 1 {
            add_unknown_section(table, id);
        }
        sections.push(Section { id, offset, known });
    }
    sections
}

/// Add an unknown entry in the offset table, with a new table for its information.
fn add_unknown_section(offsets: Table, id: i64) {
    let name = format!("Nikon::UnknownInfo{id:02x}");
    let info = defined_table(&name).unwrap_or_else(|| {
        define_table(TableDef {
            groups: ["MakerNotes", "", "Unknown"],
            writable: "1",
            first_entry: Some(0),
            ..TableDef::binary_rw(name.leak())
        })
    });
    let tag = TagInfo::new(format!("UnknownOffset{id:02x}"));
    tag.set_format("int32u");
    tag.set_sub_dir(Some(SubDir::of(info.def())));
    tag.set_unknown(2);
    add_tag_to_table(offsets, id, tag, false);
}

// ---- encrypted directories --------------------------------------------------------------

/// Decrypted data and what is necessary to encrypt it again.
struct Decrypted {
    data: Vec<u8>,
    /// Start of the directory in the data.
    offset: i64,
    /// Encrypted part of the data.
    start: i64,
    len: i64,
    /// Lengths of the directories inside.
    sub_dir_lens: Vec<(i64, i64)>,
}

/// New keys, if the serial number or shutter count changes.
#[derive(Default)]
struct NewKeys {
    serial: Option<Value>,
    count: Option<Value>,
}

impl NewKeys {
    fn get(et: &ExifTool) -> NewKeys {
        let key = |name: &str| Some(et.get(name)).filter(Value::truthy);
        NewKeys { serial: key("NewNikonSerialKey"), count: key("NewNikonCountKey") }
    }

    fn changed(&self) -> bool {
        self.serial.is_some() || self.count.is_some()
    }
}

/// The serial number and the shutter count, if they can be used as keys. Otherwise there is
/// a warning, unless both are missing.
fn keys(et: &mut ExifTool) -> Option<(Value, Value)> {
    let is_key = |v: &Value| rx!(r"^\d+$").is_match(&v.to_str());
    let (serial, count) = (et.get("NikonSerialKey"), et.get("NikonCountKey"));
    let problem = match (serial.is_defined(), count.is_defined()) {
        (true, true) if !is_key(&serial) => Some("invalid SerialNumber"),
        (true, true) if !is_key(&count) => Some("invalid ShutterCount"),
        (true, true) => return Some((serial, count)),
        (true, false) => Some("no ShutterCount"),
        (false, true) => Some("no SerialNumber"),
        (false, false) => None,
    };
    if let Some(problem) = problem {
        et.warn(format!("Can't decrypt Nikon information ({problem} key)"));
    }
    et.delete("NikonSerialKey");
    et.delete("NikonCountKey");
    None
}

/// Decrypt the necessary part of a directory. This may set the byte order.
fn decrypt(et: &mut ExifTool, dir: &DirInfo, table: Table, keys: &(Value, Value), new: Option<&NewKeys>) -> Decrypted {
    let mut data = dir.data().substr(dir.start(), dir.len()).into_vec();
    let mut cipher = Cipher::new(&keys.0, &keys.1);
    let (mut start, mut offset, mut len) = (0, 0, None);
    let mut done = false;
    let mut sub_dir_lens = Vec::new();
    if let Some(sub) = dir.tag_info.as_ref().and_then(|t| t.sub_dir()) {
        start = sub.decrypt_start.unwrap_or(0);
        // DirOffset, if specified, is the offset to the start of the
        // directory relative to start of encrypted data
        offset = sub.dir_offset.map_or(0, |n| n + start);
        // (the byte order is needed for the offsets)
        if !sub.byte_order.is_empty() {
            set_byte_order(sub.byte_order);
        }
        let mode = match new {
            Some(new) if new.changed() => Mode::All,
            Some(_) => Mode::Known,
            None if et.verbose() > 2 || et.unknown() > 1 => Mode::All,
            None => Mode::Piecewise,
        };
        if table.var("NIKON_OFFSETS").truthy() {
            len = prepare_nikon_offsets(et, &mut data, table, start, mode, &mut cipher, &mut sub_dir_lens);
            done = true;
        } else if mode != Mode::All {
            let known = known_part(&sub, table);
            if let (Mode::Piecewise, Some(known)) = (mode, known.start.filter(|&n| n != 0)) {
                // initialize the decryption for the start of the encrypted data
                cipher.apply(&mut data, start, Some(0));
                // change decryption start to skip unnecessary data
                start = known;
            }
            len = known.end.filter(|&n| n != 0).map(|end| end - start);
        }
    }
    // decrypt all the data unless the length was specified
    let max_len = data.len() as i64 - start;
    let len = len.filter(|&n| n != 0 && n < max_len).unwrap_or(max_len);
    if !done {
        cipher.apply(&mut data, start, Some(len));
    }
    Decrypted { data, offset, start, len, sub_dir_lens }
}

/// The directory inside of the decrypted data.
fn decrypted_dir(dir: &DirInfo, d: &Decrypted) -> DirInfo {
    let len = d.data.len() as i64;
    DirInfo {
        data_pt: Some(d.data.clone().into()),
        data_pos: Some(dir.pos() + dir.start()),
        dir_start: Some(d.offset),
        dir_len: Some(len - d.offset),
        dir_name: dir.dir_name.clone(),
        base: dir.base,
        sub_dir_lens: d.sub_dir_lens.clone(),
        ..DirInfo::default()
    }
}

/// Read an encrypted data block.
pub fn process_nikon_encrypted(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let Some(keys) = keys(et) else { return 0 };
    let old_order = byte_order();
    let decrypted = decrypt(et, dir, table, &keys, None);
    if et.verbose() > 2 {
        let name = dir.tag_info.as_ref().map(|t| t.name()).unwrap_or_default();
        et.verbose_dir(format!("Decrypted {name}"), None, None);
        // (the position isn't given because it is useful to have decrypted offsets start at 0)
        let opts = DumpOpts { prefix: format!("{}  ", et.indent), ..DumpOpts::default() };
        et.verbose_dump(&decrypted.data, opts);
    }
    // process the decrypted information
    let rtn = et.process_binary_data(&mut decrypted_dir(dir, &decrypted), table);
    set_order(old_order);
    rtn
}

/// Write an encrypted data block. Returns `None` if nothing changed.
pub fn write_nikon_encrypted(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<Str> {
    let Some((mut serial, mut count)) = keys(et) else { return Some("0".into()) };
    let old_order = byte_order();
    // must re-encrypt when writing if serial number or shutter count changes
    let new = NewKeys::get(et);
    let decrypted = decrypt(et, dir, table, &(serial.clone(), count.clone()), Some(&new));
    let changed = et.w.changed;
    let mut sub_dir = decrypted_dir(dir, &decrypted);
    let written = et.write_binary_data(&mut sub_dir, table);
    if new.changed() {
        serial = new.serial.unwrap_or(serial);
        count = new.count.unwrap_or(count);
        et.w.changed += 1;
    }
    set_order(old_order);
    if et.w.changed == changed {
        return None; // nothing changed so use original data
    }
    // add back any un-encrypted data at start
    let start = usize::try_from(decrypted.offset).unwrap_or(0).min(decrypted.data.len());
    let mut data = [&decrypted.data[..start], &written.unwrap_or_default()].concat();
    // re-encrypt data (symmetrical algorithm)
    Cipher::new(&serial, &count).apply(&mut data, decrypted.start, Some(decrypted.len));
    let name = dir.tag_info.as_ref().map(|t| t.name()).unwrap_or_default();
    et.vprint(2, format!("{}  [recrypted {name}]", et.indent));
    Some(data.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(data: &[u8]) -> String {
        data.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn sample() -> Vec<u8> {
        (0..40).map(|i: u8| i.wrapping_mul(7)).collect()
    }

    // (all expected values are from Perl)

    #[test]
    fn decryption() {
        let decrypt = |serial: Value, count: Value, start: i64, len: Option<i64>| {
            let mut data = sample();
            Cipher::new(&serial, &count).apply(&mut data, start, len);
            hex(&data)
        };
        assert_eq!(
            decrypt(3001234.into(), 5678.into(), 4, None),
            "00070e15a99bb4562b9d5224f5e7d8f22f71ee78c1130c2ec3857aec7dcfe09ad7e92690194b84a6"
        );
        assert_eq!(
            decrypt(0x60.into(), 0x1234_5678.into(), 0, Some(8)),
            "b4b6c5174ae47f31383f464d545b626970777e858c939aa1a8afb6bdc4cbd2d9e0e7eef5fc030a11"
        );
        // (only the lower 32 bits of the shutter count are used)
        assert_eq!(
            decrypt("4294967299".into(), "4294967297".into(), 0, None),
            "9c8e8d9f829cc71948fa61db46c053bdf43675674a242f61705299d37ed8ab358c1e7dcf12ac7749"
        );
        assert_eq!(
            decrypt(1.into(), 2.into(), 38, Some(10)),
            "00070e151c232a31383f464d545b626970777e858c939aa1a8afb6bdc4cbd2d9e0e7eef5fc0363d9"
        );
    }

    /// The example is from t/Nikon.t.
    #[test]
    fn decryption_in_two_parts() {
        let mut data = vec![0x34, 0xa2, 0x90, 0xd3];
        let mut cipher = Cipher::new(&0x1234_5678.into(), &0x123.into());
        cipher.apply(&mut data, 0, Some(1));
        assert_eq!(hex(&data), "caa290d3");
        cipher.apply(&mut data, 1, None);
        assert_eq!(hex(&data), "cae17d2f");
    }

    #[test]
    fn piecewise_decryption() {
        let cipher = || Cipher::new(&3001234.into(), &5678.into());
        let (mut data, mut c) = (sample(), cipher());
        c.apply(&mut data, 4, Some(6));
        c.apply(&mut data, 20, Some(5));
        c.apply(&mut data, 30, Some(100));
        assert_eq!(
            hex(&data),
            "00070e15a99bb4562b9d464d545b626970777e85c1130c2ec3afb6bdc4cbe09ad7e92690194b84a6"
        );
        // start of the encrypted data without decrypting it
        let (mut data, mut c) = (vec![0; 70000], cipher());
        c.apply(&mut data, 4, Some(0));
        c.apply(&mut data, 69990, Some(6));
        assert_eq!(hex(&data[69988..]), "0000eed7a352e45900000000");
    }
}
