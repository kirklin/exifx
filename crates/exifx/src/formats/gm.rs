// SPDX-License-Identifier: GPL-3.0-or-later
//! PDR (performance data recorder) metadata of GM cars (`GM.pm`): the 'marl' (Marlin) boxes of
//! timed metadata in their videos, and the dictionary with the channels that are used there.
//!
//! Reference: <https://exiftool.org/forum/index.php?topic=11335>

use crate::engine::binary::{be32, get64u_sv, get_double};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::out::OutFile;
use crate::engine::table::{add_tag_to_table, make_tag_name, require, table, Table};
use crate::engine::tag::{Conv, TagInfo};
use crate::engine::ExifTool;
use crate::formats::quicktime::convert::printable_tag_id;
use crate::formats::xmp::add_flattened_tags;
use crate::perl::{num, Hv, PStr, Sv};
use crate::{pdata, psprintf};
use rustc_hash::FxHashMap;

crate::subs! { "Image::ExifTool::GM" =>
    Process Process_mrlv = process_mrlv;
    Process Process_mrld = process_mrld;
    Process Process_marl = process_marl;
}

/// A Perl array that may have large gaps.
struct Sparse<T> {
    len: i64,
    items: FxHashMap<i64, T>,
}

impl<T> Default for Sparse<T> {
    fn default() -> Sparse<T> {
        Sparse { len: 0, items: FxHashMap::default() }
    }
}

impl<T> Sparse<T> {
    /// Negative indexes count from the end.
    fn index(&self, i: i64) -> i64 {
        if i < 0 { i + self.len } else { i }
    }

    fn get(&self, i: i64) -> Option<&T> {
        self.items.get(&self.index(i))
    }

    fn set(&mut self, i: i64, val: T) {
        let i = self.index(i);
        if i >= 0 {
            self.items.insert(i, val);
            self.len = self.len.max(i + 1);
        }
    }
}

/// What we need to know about a channel to process its data.
#[derive(Clone)]
struct Channel {
    name: PStr,
    mult: Sv,
    offset: Sv,
    /// Initial value for difference readings
    init: Sv,
    /// Conversion for the values in CSV output
    csv_conv: Option<Sv>,
}

/// State while the metadata of a video is read.
#[derive(Default)]
struct State {
    /// Channels defined in the dictionary (`GMDictionary`)
    channels: Option<Sparse<Channel>>,
    /// Running values for each channel, 0 = time stamp (`GMVals`)
    values: Sparse<Sv>,
    /// Running channel number (`GMChan`)
    channel: Option<i64>,
    /// Channels with measurements since the last CSV row (`GMCsv`)
    csv: Option<Vec<i64>>,
    /// Largest time stamp until now (`GMMaxTS`)
    max_time: Sv,
}

/// Print a CSV row (`$time` is a time stamp).
///
/// @perl Image::ExifTool::GM::PrintCSV
fn print_csv(et: &mut ExifTool, time: Option<&Sv>) {
    let state = et.state::<State>();
    // get the list of channels with measurements
    let Some(used) = state.csv.as_mut().filter(|c| !c.is_empty()).map(std::mem::take) else { return };
    let Some(channels) = &state.channels else { return };
    let mut items: FxHashMap<i64, PStr> = FxHashMap::default();
    let time = time.filter(|t| t.truthy()).unwrap_or(&state.max_time);
    items.insert(0, Sv::Num(time.to_num() / 1e7).to_pstr());
    // fill in scaled measurements for this TimeStamp
    for i in used {
        let (Some(channel), Some(val)) = (channels.get(i), state.values.get(i)) else { continue };
        let val = channel.scale(val).to_pstr();
        // apply CSV conversion if applicable (ie. Gear)
        let conv = channel.csv_conv.as_ref().and_then(|c| c.as_hash()?.get(&val).cloned());
        items.insert(channels.index(i), conv.map_or(val, |v| v.to_pstr()));
    }
    let row = csv_row(channels.len, &items);
    et.options.text_out.write(row);
}

/// Items separated by commas. The items that are missing are empty.
fn csv_row(len: i64, items: &FxHashMap<i64, PStr>) -> Vec<u8> {
    let mut row = Vec::new();
    for i in 0..len {
        if i > 0 {
            row.push(b',');
        }
        if let Some(item) = items.get(&i) {
            row.extend_from_slice(item);
        }
    }
    row.push(b'\n');
    row
}

impl Channel {
    /// Value in the units of the channel.
    fn scale(&self, val: &Sv) -> Sv {
        num::add(&num::mul(val, &self.mult), &self.offset)
    }
}

/// Process GM Marlin values ('mrlv' box).
///
/// @perl Image::ExifTool::GM::Process_mrlv
pub fn process_mrlv(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let len = data.len() as i64;
    let mut pos = 0;
    et.verbose_dir("mrlv", None, Some(len));
    while pos + 8 <= len {
        let tag = data.substr(pos, 4);
        let format = data.substr(pos + 4, 4);
        // data lengths for known formats
        let size = match &format[..] {
            b"strs" | b"lang" => 64,
            b"strl" => 256,
            b"time" | b"date" | b"tmzn" => 32,
            b"tstm" => 8,
            b"focc" => 4,
            b"kvp\0" => 64 + 256,
            _ => {
                // (ExifTool ends with an error here, because it can't find PrintableTagID)
                let (tag, format) = (printable_tag_id(&tag, 0), printable_tag_id(&format, 0));
                et.warn([b"Unknown format (", &format[..], b") for tag ", &tag[..]].concat());
                break;
            }
        };
        if pos + 8 + size > len {
            et.warn("Truncated mrlv data");
            break;
        }
        let parms = Parms { data_pos: dir.data_pos, ..Parms::at(&data, pos + 8, size) };
        et.handle_tag_with(table, &tag, Sv::Undef, parms);
        pos += 8 + size;
    }
    1
}

/// Length of each record in the dictionary.
const DICT_RECORD: i64 = 448;

/// Process GM Marlin dictionary ('mrld' box).
///
/// @perl Image::ExifTool::GM::Process_mrld
pub fn process_mrld(et: &mut ExifTool, dir: &mut DirInfo, tag_table: Table) -> i64 {
    let data = dir.data();
    let struct_opt = et.options.struct_.to_int();
    let marl = table("GM::marl");

    et.verbose_dir("mrld", None, Some(data.len() as i64));
    require("Image/ExifTool/XMPStruct.pl");
    add_flattened_tags(tag_table, None, false, true);
    let mut titles = et.option("PrintCSV").truthy().then(FxHashMap::default);

    let mut channels = Sparse::default();
    for pos in (0..=data.len() as i64 - DICT_RECORD).step_by(DICT_RECORD as usize) {
        let (number, fields) = dict_record(et, &data.substr(pos, DICT_RECORD));
        extract_channel(et, tag_table, number, &fields, struct_opt);
        let channel = add_channel(et, marl, &fields);
        channels.set(number, channel);
        if let Some(titles) = &mut titles {
            let units = &fields.units;
            let units = if units.truthy() { [b" (", &units[..], b")"].concat() } else { Vec::new() };
            titles.insert(number, [&fields.name[..], &units].concat().into());
        }
    }
    let mut csv = None;
    let mut dictionary = None;
    // channel 0 must not be defined because we use it for the TimeStamp
    if channels.get(0).is_some() {
        et.warn("Internal error: PDR channel 0 is used");
    } else {
        if let Some(mut titles) = titles {
            titles.insert(0, "Time (s)".into());
            et.options.text_out.write(csv_row(channels.len.max(1), &titles));
            csv = Some(Vec::new());
        }
        dictionary = Some(channels);
    }
    et.add_cleanup(|et| print_csv(et, None)); // print last CSV line when we are done
    // initialize variables for processing marl box
    let state = et.state::<State>();
    state.channels = dictionary;
    if csv.is_some() {
        state.csv = csv;
    }
    state.values = Sparse::default();
    state.max_time = Sv::Int(0);
    1
}

/// A record of the dictionary.
struct DictRecord {
    /// Units as in the file
    raw_units: PStr,
    /// Units, name and description of the channel
    units: PStr,
    name: PStr,
    description: PStr,
    /// Raw minimum and maximum
    range: (Sv, Sv),
    mult: f64,
    offset: f64,
    /// The values of all fields, for the structure
    values: Vec<Sv>,
}

/// Unpack a 448-byte record. Returns the channel number and the fields:
///
/// |     | Format     | Field |
/// |-----|------------|-------|
/// |  0. | int32u     | channel number |
/// |  1. | int32u     | measurement type |
/// |  2. | int32u     | units number |
/// |  3. | string\[64] | units string |
/// |  4. | int32u     | flags (0.visible, 1.linear conversion, 2.interpolation OK) |
/// |  5. | int64u     | interval |
/// |  6. | int32s     | min reading |
/// |  7. | int32s     | max reading |
/// |  8. | double     | disp min |
/// |  9. | double     | disp max |
/// | 10. | double     | multiplier |
/// | 11. | double     | offset |
/// | 12. | string\[64] | channel name |
/// | 13. | string\[64] | channel description |
fn dict_record(et: &mut ExifTool, data: &PStr) -> (i64, DictRecord) {
    let int = |pos| Sv::Int(be32(data, pos));
    // convert signed ints (ExifTool tests the wrong bit: 0x8000000)
    let signed = |pos| {
        let val = be32(data, pos);
        Sv::Int(if val & 0x8000000 != 0 { val - 4294967296 } else { val })
    };
    let double = |pos| get_double(data, pos);
    let text = |pos| data.substr(pos, 64).before_null();
    let raw_units = text(12);
    let units = et.decode(&raw_units, "UTF8");
    let range = (signed(88), signed(92));
    let (name, description) = (text(128), text(192));
    let values = vec![
        int(4),
        int(8),
        units.clone().into(),
        int(76),
        get64u_sv(data, 80),
        range.0.clone(),
        range.1.clone(),
        double(96).into(),
        double(104).into(),
        double(112).into(),
        double(120).into(),
        name.clone().into(),
        description.clone().into(),
    ];
    let record =
        DictRecord { raw_units, units, name, description, range, mult: double(112), offset: double(120), values };
    (be32(data, 0) & 0x0fffffff, record)
}

/// Extract the information about a channel as a structure and/or as separate tags.
fn extract_channel(et: &mut ExifTool, table: Table, number: i64, record: &DictRecord, struct_opt: i64) {
    let id = format!("Channel{number:02}");
    let tag = table.info(&*id).unwrap_or_else(|| {
        let info = TagInfo::new(&*id);
        // (all channels have the same structure)
        info.set_struct_table(table.info("Channel01").and_then(|t| t.struct_table()));
        let tag = add_tag_to_table(table, &*id, info, false);
        add_flattened_tags(table, Some(&(&*id).into()), false, true);
        tag
    });
    let names: Vec<PStr> = pdata!("@GM.pm/channel").items().skip(1).map(|n| n.text().into()).collect();
    // extract channel structure if specified
    if struct_opt != 0 {
        let mut hash: Hv = names.iter().cloned().zip(record.values.iter().cloned()).collect();
        let keys = names.iter().map(|n| Sv::from(n.clone())).collect();
        hash.insert("_ordered_keys_".into(), Sv::list(keys));
        et.found_tag(&tag, Sv::hash(hash));
    }
    // extract flattened channel elements
    if struct_opt == 0 || struct_opt == 2 {
        for (name, val) in names.iter().zip(&record.values) {
            et.handle_tag(table, format!("{id}{name}"), val.clone());
        }
    }
}

/// Add the tag for a channel to the table for the timed metadata.
fn add_channel(et: &mut ExifTool, marl: Table, record: &DictRecord) -> Channel {
    let name = make_tag_name(&record.name);
    let tag = marl.info(&name).unwrap_or_else(|| {
        et.vprint(0, [et.indent.as_bytes(), b"[adding ", &name[..], b"]\n"].concat());
        add_tag_to_table(marl, &name, TagInfo::default(), false)
    });
    if !tag.flag("Description") {
        tag.set("Description", record.description.clone());
    }
    let units = pdata!("GM.pm/convertUnits").lookup(&record.raw_units);
    let units = units.map_or_else(|| record.raw_units.clone(), |u| u.text().into());
    if tag.print_conv().is_none() {
        // add a default print conversion
        let conv = pdata!("GM.pm/printConv").lookup(&units).map(|c| PStr::from(c.text()));
        let conv = conv.unwrap_or_else(|| [b"\"$val ", &quote_meta(&units)[..], b"\""].concat().into());
        tag.set_print_conv(Some(Conv::expr(conv)));
    }
    // adjust multiplier/offset as necessary to scale to more appropriate units
    // (ie. to the units actually specified in this dictionary -- d'oh)
    let scale = pdata!("GM.pm/changeScale").lookup(&units).map_or(Sv::Int(1), |n| n.to_sv());
    let offset = pdata!("GM.pm/changeOffset").lookup(&units).map_or(Sv::Int(0), |n| n.to_sv());
    let sum = record.range.0.to_int() + record.range.1.to_int();
    Channel {
        name,
        mult: num::mul(&record.mult.into(), &scale),
        offset: num::add(&num::mul(&record.offset.into(), &scale), &offset),
        init: Sv::Int(sum / 2), // initial value for difference readings
        csv_conv: tag.get("CSVConv").defined(),
    }
}

/// `"\Q$text\E"`: a backslash before each character that isn't part of a word.
fn quote_meta(text: &[u8]) -> Vec<u8> {
    let quote = |b: &u8| if b.is_ascii_alphanumeric() || *b == b'_' { vec![*b] } else { vec![b'\\', *b] };
    text.iter().flat_map(quote).collect()
}

/// Process GM 'marl' ctbx data (ref PH).
/// (see <https://exiftool.org/forum/index.php?topic=11335.msg61393#msg61393>)
///
/// @perl Image::ExifTool::GM::Process_marl
pub fn process_marl(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    et.verbose_dir("marl", None, Some(data.len() as i64));
    if et.state::<State>().channels.is_none() {
        et.warn("Missing marl dictionary");
        return 0;
    }
    // (we use the 0th channel for the TimeStamp)
    let state = et.state::<State>();
    let time = state.values.get(0).cloned().unwrap_or(Sv::Int(-1));
    state.values.set(0, time.clone());
    let requested = |et: &ExifTool, name: &[u8]| et.req_tag_lookup.contains(name);
    let gps_time = requested(et, b"gpsdatetime");
    let mut reader = MarlReader {
        table,
        data_pos: dir.pos() + dir.base(),
        time_stamp: !gps_time || requested(et, b"timestamp"),
        gps_time,
        verbose: et.verbose() > 1,
        time,
        max_time: et.state::<State>().max_time.clone(),
        data,
    };
    let mut pos = 0;
    while pos + 8 <= reader.data.len() as i64 {
        match reader.record(et, pos) {
            Some(size) => pos += size,
            None => break,
        }
    }
    let state = et.state::<State>();
    state.max_time = reader.time.clone();
    state.values.set(0, reader.time); // save last timestamp
    et.doc_num = Sv::Undef;
    1
}

/// Reads the timed metadata.
struct MarlReader {
    table: Table,
    data: PStr,
    data_pos: i64,
    /// Extract the TimeStamp and GPSDateTime tags?
    time_stamp: bool,
    gps_time: bool,
    /// Show the binary data of each measurement?
    verbose: bool,
    /// Running time stamp
    time: Sv,
    max_time: Sv,
}

/// A measurement.
struct Measurement {
    channel: Channel,
    number: i64,
    val: Sv,
    /// Differences of the channel number and the value, for a difference record
    diff: Option<(i64, i64)>,
}

impl State {
    fn channel(&self, number: i64) -> Option<Channel> {
        self.channels.as_ref()?.get(number).cloned()
    }
}

impl MarlReader {
    /// Process one record. Returns its size, or `None` after the last one.
    fn record(&mut self, et: &mut ExifTool, pos: i64) -> Option<i64> {
        let words = (be32(&self.data, pos), be32(&self.data, pos + 4));
        let state = et.state::<State>();
        let (measurement, size) = match (words.0 >> 24) & 0xc0 {
            // 16-byte full record
            0xc0 => {
                if words.0 >> 24 == 0xff {
                    return None; // exit at first empty record
                }
                let number = words.0 & 0x0fffffff;
                state.channel = Some(number);
                let Some(channel) = state.channel(number) else { return Some(8) }; // (shouldn't happen)
                let val = Sv::Int(signed(words.1, 32));
                state.values.set(number, val.clone());
                if pos + 16 > self.data.len() as i64 {
                    return None; // (shouldn't happen)
                }
                let high = num::mul(&be32(&self.data, pos + 8).into(), &4294967296i64.into());
                self.time = num::add(&high, &be32(&self.data, pos + 12).into());
                (Measurement { channel, number, val, diff: None }, 16)
            }
            // 8-byte difference record
            0x40 => match self.difference(state, words) {
                Some(measurement) => (measurement, 8),
                None => return Some(8), // (shouldn't happen)
            },
            _ => return Some(8), // (shouldn't happen)
        };
        self.new_time(et);
        if let Some(csv) = &mut et.state::<State>().csv {
            csv.push(measurement.number);
            return Some(size);
        }
        let scaled = measurement.channel.scale(&measurement.val);
        et.handle_tag(self.table, &measurement.channel.name, scaled.clone());
        if self.verbose {
            self.show(pos, words, &measurement, &scaled);
        }
        Some(size)
    }

    /// Update the running values with a difference record.
    fn difference(&mut self, state: &mut State, words: (i64, i64)) -> Option<Measurement> {
        let last = state.channel?;
        self.time = num::add(&self.time, &words.1.into()); // increment time stamp
        let step = signed((words.0 >> 24) & 0x3f, 6);
        let number = last + step; // increment the running channel number
        state.channel = Some(number);
        let channel = state.channel(number)?;
        // initialize the value if necessary
        let old = state.values.get(number).unwrap_or(&channel.init);
        // increment the running value for this channel
        let val_step = signed(words.0 & 0x00ffffff, 24);
        let val = num::add(old, &val_step.into());
        state.values.set(number, val.clone());
        Some(Measurement { channel, number, val, diff: Some((step, val_step)) })
    }

    /// Start a new document or CSV row if there is a new time stamp.
    fn new_time(&mut self, et: &mut ExifTool) {
        // ensure that the timestamps are monotonically increasing
        // (have seen backward steps up to 0.033 sec, so fudge these)
        if num::cmp(&self.time, &self.max_time).is_none_or(|order| order.is_le()) {
            return;
        }
        if et.state::<State>().csv.is_some() {
            print_csv(et, Some(&self.max_time));
        } else {
            et.next_doc();
            if self.time_stamp {
                et.handle_tag(self.table, "TimeStamp", self.time.clone());
            }
            if self.gps_time {
                et.handle_tag(self.table, "GPSDateTime", self.time.clone());
            }
        }
        self.max_time = self.time.clone();
    }

    /// Show the binary data of a measurement (always in the standard output).
    fn show(&self, pos: i64, words: (i64, i64), measurement: &Measurement, scaled: &Sv) {
        let Measurement { channel, number, val, diff } = measurement;
        let out = OutFile::stdout();
        let addr = self.data_pos + pos;
        let (number_diff, val_diff) = diff.map_or_else(Default::default, |(n, v)| (format!("{n:+}"), format!("{v:+}")));
        let start = psprintf!("| %8.4x: %.8x %.8x chan%s=%.2d ", addr, words.0, words.1, number_diff, *number);
        let (mult, offset) = (channel.mult.to_text(), channel.offset.to_text());
        let values = format!("{val_diff} = {} * {mult} + {offset} = {}\n", val.to_text(), scaled.to_text());
        out.write([&start[..], &channel.name[..], values.as_bytes()].concat());
        if diff.is_none() {
            let time = (be32(&self.data, pos + 8), be32(&self.data, pos + 12));
            let sec = self.time.to_num() / 1e7;
            let text = "| %8.4x: %.8x %.8x         TimeStamp = %.6f sec\n";
            out.write(psprintf!(text, addr + 8, time.0, time.1, sec));
        }
    }
}

/// Signed value of an integer with a number of bits.
fn signed(val: i64, bits: u32) -> i64 {
    if val & (1 << (bits - 1)) != 0 { val - (1 << bits) } else { val }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perl_array() {
        let mut array = Sparse::default();
        array.set(-1, 0); // (not possible)
        assert_eq!((array.get(-1), array.len), (None, 0));
        array.set(3, 1);
        array.set(1, 2);
        assert_eq!((array.get(3), array.get(-1), array.get(-3), array.get(2)), (Some(&1), Some(&1), Some(&2), None));
        array.set(-2, 5);
        assert_eq!((array.get(2), array.len), (Some(&5), 4));
    }

    #[test]
    fn row_of_csv() {
        let items = [(0, "Time (s)".into()), (3, "a".into())].into_iter().collect();
        assert_eq!(csv_row(5, &items), b"Time (s),,,a,\n");
    }

    #[test]
    fn signed_numbers() {
        assert_eq!((signed(0x3f, 6), signed(0x20, 6), signed(0x1f, 6)), (-1, -32, 31));
        assert_eq!((signed(0x800000, 24), signed(0xffffffff, 32)), (-0x800000, -1));
    }

    #[test]
    fn quoted_text() {
        assert_eq!(quote_meta(b"km/h \xc2\xb0_1"), b"km\\/h\\ \\\xc2\\\xb0_1");
    }
}
