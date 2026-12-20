// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Ricoh.pm`.

use crate::engine::binary::{get16u, get32u, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::registry::find_code;
use crate::engine::table::{add_tag_to_table, Table};
use crate::engine::tag::{Conv, TagId, TagInfo};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{Hv, PStr, Sv};
use crate::rx;

/// More empty records of real-time metadata than this are ignored.
const MAX_EMPTY_RECORDS: i64 = 1_000_000;

/// Process Ricoh RDT* real-time metadata.
///
/// @perl Image::ExifTool::Ricoh::ProcessRicohRDT
fn process_ricoh_rdt(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let dir_len = dir.len();
    let name = dir.name();
    if dir_len < 16 {
        return 0;
    }
    let embedded = et.options.extract_embedded.to_int();
    if embedded == 0 {
        et.warn_minor("Use ExtractEmbedded option to read Ricoh real-time metadata", 3);
        return 1;
    }
    set_byte_order(if data.substr(8, 2) == "\x23\x01" { "II" } else { "MM" });
    let mut count = get32u(&data, 0);
    let len = get16u(&data, 6);
    let is_rdtg = name == "RicohRDTG";
    if is_rdtg {
        if embedded < 2 {
            et.warn_minor("Set ExtractEmbedded option to 2 or higher to extract frame timestamps", 3);
            return 1;
        }
        if len > 8 {
            et.warn("Unexpected RDTG record length");
        }
    }
    if count * len + 16 > dir_len {
        et.warn(format!("Truncated {name} data"));
        count = (dir_len - 16) / len;
    }
    et.verbose_dir(&name[..], None, None);
    if len == 0 && count > MAX_EMPTY_RECORDS {
        return 1; // (there may be billions of empty records in a damaged file)
    }
    dir.dir_len = Some(len);
    for i in 0..count {
        et.next_doc();
        if is_rdtg {
            et.handle_tag(tags, 100, i);
        }
        dir.dir_start = Some(16 + i * len);
        et.process_binary_data(dir, tags);
    }
    et.doc_num = Sv::Undef;
    1
}

/// Process Ricoh text-based maker notes.
///
/// @perl Image::ExifTool::Ricoh::ProcessRicohText
fn process_ricoh_text(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let start = dir.start();
    let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(dir.data_len.unwrap_or(0) - start);
    let data = dir.data().substr(start, len);
    if data.starts_with(b"\0") {
        return 1; // blank Ricoh maker notes
    }
    et.verbose_dir("RicohText", None, Some(len));
    // validate text maker notes
    if !data.starts_with(b"Rev") && !data.starts_with(b"Rv") {
        et.warn("Bad Ricoh maker notes");
        return 0;
    }
    for m in rx!(r"([A-Z][a-z]{1,2})([0-9A-F]+);").captures_iter(&data) {
        let (id, val) = (m.pstr(1), m.pstr(2));
        let mut tag = et.get_tag_info(tags, &id);
        if et.verbose() > 0 {
            let p = Parms { table: Some(tags), ..Parms::value(&val) };
            et.verbose_info(Some(&TagId::new(id.clone())), tag.as_ref(), &p);
        }
        if tag.is_none() {
            if et.unknown() == 0 {
                continue;
            }
            let info = TagInfo::new(format!("Ricoh_Text_{id}"));
            info.set("Unknown", 1);
            info.set_print_conv(Some(Conv::Code(find_code("Image::ExifTool::LimitLongValues"))));
            // add tag information to table
            tag = Some(add_tag_to_table(tags, &id, info, false));
        }
        if let Some(tag) = &tag {
            et.found_tag(tag, val);
        }
    }
    1
}

/// Process Ricoh APP5 RMETA information.
///
/// @perl Image::ExifTool::Ricoh::ProcessRicohRMETA
fn process_ricoh_rmeta(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let start = dir.start();
    let dir_len = data.len() as i64 - start;
    if et.verbose() > 0 {
        et.verbose_dir("Ricoh RMETA", None, None);
    }
    if dir_len < 20 {
        et.warn_minor("Truncated Ricoh RMETA data", 1);
        return 0;
    }
    let order = data.substr(start, 2);
    // (0 = same order as container)
    if order != "\0\0" && !set_byte_order(&order) {
        et.warn_minor("Bad Ricoh RMETA data", 1);
        return 0;
    }
    // get the RMETA segment number
    if get16u(&data, start + 4) != 0 {
        // not sure how to recognize audio, so do it by checking for "RIFF" header
        // and assume all subsequent RMETA segments are part of the audio data
        // (but it looks like the int16u at $dirStart+6 is the next block number
        // if the data is continued, or 0 for the last block)
        if data.substr(20, 7) == "BARCODE" {
            let codes = barcodes(&data.substr(20, i64::MAX));
            if !codes.is_empty() {
                et.handle_tag(tags, "_barcode", Sv::list(codes));
            }
            return 1;
        }
        if data.substr(18, 5) == "ASCII" {
            return 1; // (ignore barcode tag names for now)
        }
        return audio_data(et, tags, &data, start);
    }
    let Some(sections) = read_rmeta_sections(et, dir, &data) else { return 0 };
    if !sections.names.is_empty() || !sections.values.is_empty() {
        rmeta_tags(et, dir, tags, &sections);
    }
    1
}

/// Texts of the bar codes: each has a length, a comma, and the text.
fn barcodes(data: &PStr) -> Vec<Sv> {
    let text = data.split(|c| *c == 0).next().unwrap_or_default();
    let mut text = rx!(r"^BARCODE\w+,\d{2},").replace(text, |_| PStr::EMPTY).unwrap_or_else(|| text.into());
    let mut codes = Vec::new();
    while let Some(m) = rx!(r"(\d+),").captures(&text) {
        let len = Sv::from(m.pstr(1)).to_int();
        let rest = PStr::from([m.before(), m.after()].concat());
        if (rest.len() as i64) < len {
            break;
        }
        codes.push(rest.substr(0, len).into());
        if rest.len() as i64 == len {
            break;
        }
        text = rest.substr(len + 1, i64::MAX);
    }
    codes
}

/// Extract sound, or add it to the sound of the previous segments.
fn audio_data(et: &mut ExifTool, tags: Table, data: &PStr, start: i64) -> i64 {
    let len = get16u(data, start + 12);
    if start + 14 + len > data.len() as i64 {
        et.warn_minor("Truncated Ricoh RMETA audio data", 1);
        return 0;
    }
    let audio = data.substr(start + 14, len);
    if audio.starts_with(b"RIFF") {
        et.handle_tag(tags, "_audio", Sv::bin(audio));
        return 1;
    }
    let Some(Sv::Ref(sound)) = et.value.get(&b"SoundFile"[..]).filter(|v| v.truthy()) else {
        et.warn_minor("Unknown Ricoh RMETA type", 1);
        return 0;
    };
    let all = [&sound.borrow().to_pstr()[..], &audio].concat();
    *sound.borrow_mut() = all.into();
    1
}

/// Contents of the RMETA tag directory.
#[derive(Default)]
struct Rmeta {
    count: i64,
    names: Vec<PStr>,
    values: Vec<PStr>,
    /// Position of the first string value
    value_pos: i64,
    /// Numerical values: 0=empty, 0xffff=text input, otherwise menu item number
    numbers: Vec<i64>,
    number_pos: Option<i64>,
}

/// `split /\0/, $data, $limit`
fn split_strings(data: &PStr, limit: i64) -> Vec<PStr> {
    if data.is_empty() { vec![] } else { data.splitn(limit as usize, |c| *c == 0).map(PStr::from).collect() }
}

/// Decode the standard RMETA tag directory.
fn read_rmeta_sections(et: &mut ExifTool, dir: &DirInfo, data: &PStr) -> Option<Rmeta> {
    let len = data.len() as i64;
    let mut pos = dir.start() + get16u(data, dir.start() + 8);
    let count = get16u(data, pos);
    if count > 100 {
        et.warn("Bad RMETA entry count");
        return None;
    }
    let mut meta = Rmeta { count, ..Rmeta::default() };
    pos += 10; // start of first RMETA section
    // loop through RMETA sections
    while pos <= len - 4 {
        let (section, size) = (get16u(data, pos), get16u(data, pos + 2));
        if size == 0 {
            break;
        }
        pos += 4;
        let size = size - 2;
        if size < 0 || pos + size > len {
            et.warn_minor("Corrupted Ricoh RMETA data", 1);
            break;
        }
        let block = data.substr(pos, size);
        if et.verbose() > 0 {
            et.vprint(2, format!("{}RMETA section type={section} size={size}\n", et.indent));
            et.verbose_dump(&block, DumpOpts { addr: Some(dir.pos() + pos), ..DumpOpts::default() });
        }
        match section {
            // section 1: tag names
            1 => meta.names = split_strings(&block, count + 1),
            // section 2/18: string values (G800 uses type 18)
            // (assume "ASCII\0" encoding since others never seen)
            2 | 18 => {
                meta.values = split_strings(&block, count + 1);
                meta.value_pos = pos;
            }
            // section 3: numerical values
            3 if size < count * 2 => {
                et.warn("Truncated RMETA section 3");
            }
            3 => {
                meta.numbers = (0..count).map(|i| get16u(&block, i * 2)).collect();
                meta.number_pos = Some(pos);
            }
            16 => {}
            _ => {
                et.warn(format!("Unrecognized RMETA section (type {section}, len {size})"));
            }
        }
        pos += size;
    }
    Some(meta)
}

/// Extract the tags of the RMETA directory.
fn rmeta_tags(et: &mut ExifTool, dir: &DirInfo, tags: Table, meta: &Rmeta) {
    let mut value_pos = meta.value_pos;
    for i in 0..meta.count as usize {
        let id = meta.names.get(i).cloned().unwrap_or_default();
        let val = meta.values.get(i).cloned().unwrap_or_default();
        if id.is_empty() && val.is_empty() {
            value_pos += 1;
            continue; // (skip empty entries)
        }
        // use string value directly if no numerical value
        let num = meta.numbers.get(i).map_or_else(|| Sv::from(&val), |n| Sv::from(*n));
        let tag = et.get_tag_info(tags, &id).unwrap_or_else(|| {
            add_tag_to_table(tags, &id, TagInfo::new(rmeta_name(&id)), false)
        });
        // make sure print conversion is defined
        let conv = tag.print_conv().and_then(|c| c.as_hash().cloned()).unwrap_or_else(|| {
            let conv = Sv::hash(Hv::new());
            tag.set_print_conv(Conv::from_sv(&conv));
            tag.print_conv().and_then(|c| c.as_hash().cloned()).unwrap_or_default()
        });
        // add conversion for this value (replacing any existing entry)
        conv.borrow_mut().insert(num.to_pstr(), if val.is_empty() { num.clone() } else { Sv::from(&val) });
        if et.verbose() > 0 {
            let at = |start, size, format: &str| Parms {
                data_pos: dir.data_pos,
                format: Some(format.into()),
                ..Parms::at(&dir.data(), start, size)
            };
            let p = match meta.number_pos {
                _ if !val.is_empty() => at(value_pos, val.len() as i64, "string"),
                Some(pos) => at(pos + i as i64 * 2, 2, "int16u"),
                None => Parms::default(),
            };
            let p = Parms { table: Some(tags), value: Some(num.clone()), ..p };
            et.verbose_info(Some(&TagId::new(id.clone())), Some(&tag), &p);
        }
        et.found_tag(&tag, num);
        value_pos += val.len() as i64 + 1;
    }
}

/// Name of a tag that isn't in the table.
fn rmeta_name(id: &PStr) -> PStr {
    // capitalize all words
    let upper = |c: &[u8]| PStr::from(c.to_ascii_uppercase());
    let name = rx!(r"\b([a-z])").replace_all(id, |m| upper(&m.pstr(1))).unwrap_or_else(|| id.clone());
    // remove special characters
    let name = rx!(r" (\w)").replace_all(&name, |m| upper(&m.pstr(1))).unwrap_or(name);
    if name.is_empty() { "RMETA_Unknown".into() } else { name }
}

crate::subs! { "Image::ExifTool::Ricoh" =>
    Process ProcessRicohRDT = process_ricoh_rdt;
    Process ProcessRicohText = process_ricoh_text;
    Process ProcessRicohRMETA = process_ricoh_rmeta;
}
