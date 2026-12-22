// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `ID3.pm`: ID3 and Lyrics3 information, and MP3 files.

use super::{ape, flac, mpc, mpeg, ogg};
use crate::engine::binary::{be16, be32, get16s, get8u, set_byte_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{self, add_tag_to_table, get_lang_info, get_tag_table, require, table, Table};
use crate::engine::tag::{TagId, TagInfo, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::pstr::index;
use crate::perl::zlib::{self, Wrap};
use crate::perl::{num, tr, PStr, Sv};
use crate::write::values::reverse_lookup;
use crate::{pdata, psprintf, rx};

crate::subs! { "Image::ExifTool::ID3" =>
    Process ProcessID3v2 = process_id3v2;
    Val UnSyncSafe = |_, a| un_sync_safe(a.first().map_or(0, Sv::to_int)).into();
    Process ProcessPrivate = process_private;
    Process ProcessSynText = process_syn_text;
    Process ProcessID3Dir = |et, dir, _| process_id3_dir(et, dir);
    Process ProcessID3 = |et, dir, _| process_id3(et, dir);
    Process ProcessGEOB = process_geob;
    Process ProcessMP3 = |et, dir, _| process_mp3(et, dir);
    Val ConvertID3v1Text = |et, a| a.get(1).map_or(Sv::Undef, |v| convert_id3v1_text(et, &v.to_pstr()).into());
    Val ConvertTimeStamp = |_, a| a.first().map_or(Sv::Undef, |v| convert_time_stamp(&v.to_pstr()).into());
    Val PrintGenre = |_, a| a.first().map_or(Sv::Undef, |v| print_genre(&v.to_pstr()).into());
    Ctx GetGenreID = (
        |et, a| get_genre_id(et, &a.first().cloned().unwrap_or_default()),
        |et, a| {
            let name = a.first().cloned().unwrap_or_default();
            crate::write::values::reverse_lookup_list(et, &name, &pdata!("ID3.pm/genre").to_sv())
        },
    );
}

/// Audio formats that we process after an ID3v2 header (in order), with their modules.
const AUDIO_FORMATS: [(&str, &str); 5] =
    [("APE", "APE"), ("MPC", "MPC"), ("FLAC", "FLAC"), ("OGG", "Ogg"), ("MP3", "ID3")];

/// Size of the ID3v1 trailer.
const TRAILER_SIZE: i64 = 128;
/// Size of the "Enhanced TAG" information in front of it.
const ENHANCED_SIZE: i64 = 227;

/// Make tag name for user-defined tag.
///
/// @perl Image::ExifTool::ID3::MakeTagName
fn make_tag_name(name: &PStr) -> PStr {
    if let Some(n) = pdata!("ID3.pm/userTagName").lookup(name) {
        return n.to_pstr();
    }
    let mut name = name.clone();
    if !name.iter().any(u8::is_ascii_lowercase) {
        // convert all uppercase to mixed case
        name = ucfirst(name.to_ascii_lowercase());
    }
    let upper = |m: &crate::perl::regex::Captures<'_>| [&m[1], &m[2].to_ascii_uppercase()[..]].concat().into();
    let name = rx!(r"([a-z])[_ ]([a-z])").replace_all(&name, upper).unwrap_or(name);
    table::make_tag_name(&name)
}

fn ucfirst(mut s: Vec<u8>) -> PStr {
    if let Some(c) = s.first_mut() {
        c.make_ascii_uppercase();
    }
    s.into()
}

/// Convert ID3v1 text to exiftool character set.
///
/// @perl Image::ExifTool::ID3::ConvertID3v1Text
fn convert_id3v1_text(et: &mut ExifTool, val: &PStr) -> PStr {
    let charset = et.options.charset_id3.to_pstr();
    et.decode(val, &charset.to_text())
}

/// Re-format time stamp in synchronized lyrics (eg. "[84.030]Da do do do" to
/// "[01:24.03]Da do do do").
///
/// @perl Image::ExifTool::ID3::ConvertTimeStamp
fn convert_time_stamp(val: &PStr) -> PStr {
    // do nothing if this isn't a time stamp (frame count doesn't contain a decimal)
    let Some(m) = rx!(r"^\[(\d+\.\d+)\]").captures(val) else { return val.clone() };
    let mut time = Sv::Str(m.pstr(1)).to_num();
    // print hours only if more than 60 minutes
    let hours = (time / 3600.0).trunc();
    let mut h = Sv::str("");
    if hours != 0.0 {
        time -= hours * 3600.0;
        h = Sv::from(format!("{hours}:"));
    }
    let mut min = (time / 60.0).trunc() as i64;
    let mut sec = psprintf!("%05.2f", time - min as f64 * 60.0);
    if Sv::Str(sec.clone()).to_num() >= 60.0 {
        sec = "00.00".into();
        min += 1;
        if min >= 60 {
            min -= 60;
            if h.truthy() {
                num::numify_warn(&h, "preincrement (++)");
            }
            h = num::inc(&h); // (this removes the colon)
        }
    }
    let time = psprintf!("[%s%.2d:%s]", h, min, sec);
    [&time[..], m.after()].concat().into()
}

/// Position of the first null character of UTF-16 text.
fn wide_null(text: &[u8]) -> Option<usize> {
    text.as_chunks::<2>().0.iter().position(|c| *c == [0, 0]).map(|i| i * 2)
}

/// Process ID3 synchronized lyrics/text.
///
/// @perl Image::ExifTool::ID3::ProcessSynText
fn process_syn_text(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    et.verbose_dir("SynLyrics", Some(0), Some(data.len() as i64));
    if data.len() <= 6 {
        return 0;
    }
    let (enc, time_code, kind) = (get8u(&data, 0), get8u(&data, 4), get8u(&data, 5));
    let lang = data.slice(1..4).to_ascii_lowercase();
    let lang = Some(lang).filter(|l| l.iter().all(u8::is_ascii_lowercase) && l != b"eng");
    let wide = enc == 1 || enc == 2;
    let term_len = if wide { 2 } else { 1 };
    let find_null = |start: usize| match data.get(start..) {
        Some(d) if wide => wide_null(d),
        Some(d) => d.iter().position(|b| *b == 0),
        None => None,
    };
    let mut pos = 6;
    let Some(n) = find_null(pos) else { return 0 };
    let desc = decode_string(et, &data.slice(pos..pos + n), Some(enc));
    pos += n + term_len;

    let tag_info = |et: &mut ExifTool, id: &str| {
        let info = et.get_tag_info(table, id);
        match (&info, &lang) {
            (Some(t), Some(l)) => get_lang_info(t, l),
            _ => info,
        }
    };
    let info = tag_info(et, "desc");
    et.handle_tag(table, "type", kind);
    et.handle_tag_with(table, "desc", desc, Parms { tag_info: info, ..Parms::default() });
    let info = tag_info(et, "text");

    while let Some(n) = find_null(pos) {
        let end = pos + n + term_len;
        if end + 4 > data.len() {
            break;
        }
        let time = be32(&data, end);
        let text = decode_string(et, &data.slice(pos..pos + n), Some(enc));
        let time = match time_code {
            2 => psprintf!("%.3f", time as f64 / 1000.0), // time in ms
            1 => psprintf!("%.4d", time),                 // time in MPEG frames
            _ => psprintf!("%.4d?", time),
        };
        let val = [b"[", &time[..], b"]", &text[..]].concat();
        et.handle_tag_with(table, "text", val, Parms { tag_info: info.clone(), ..Parms::default() });
        pos = end + 4;
    }
    1
}

/// Process ID3 PRIV data.
///
/// @perl Image::ExifTool::ID3::ProcessPrivate
fn process_private(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let len = data.len() as i64;
    et.verbose_dir("PRIV", Some(0), Some(len));
    let (mut tag, start) = match data.iter().position(|b| *b == 0) {
        Some(n) => (data.slice(..n), n as i64 + 1),
        None => (PStr::EMPTY, 0),
    };
    if !table.is_true(&TagId::from(&tag)) {
        // translate '/' to '_' and remove spaces
        let name = tag.iter().filter(|b| **b != b' ').map(|b| if *b == b'/' { b'_' } else { *b });
        tag = name.collect::<Vec<u8>>().into();
        if !rx!(r"^[-\w]{1,24}$").is_match(&tag) {
            tag = "private".into();
        }
        if !table.is_true(&TagId::from(&tag)) {
            let info = TagInfo::new(ucfirst(tag.to_vec()));
            info.set_binary(1);
            add_tag_to_table(table, &tag, info, false);
        }
    }
    let key = et.handle_tag_with(table, &tag, Sv::Undef, Parms::at(&data, start, len - start));
    // set group1 name
    if let Some(key) = key {
        let group = et.str("ID3_Ver");
        et.set_group(&key, group);
    }
    1
}

/// Print ID3v2 Genre: content type with decoded genre numbers.
///
/// @perl Image::ExifTool::ID3::PrintGenre
pub fn print_genre(val: &PStr) -> PStr {
    let genres = pdata!("ID3.pm/genre").to_sv();
    let find = |id: &[u8]| genres.as_hash().and_then(|h| h.get(id).cloned()).unwrap_or_default();
    let name = |id: &[u8]| find(id).to_pstr();
    // make sure that %genre has an entry for all numbers we are interested in
    // (genre numbers are in brackets for ID3v2.2 and v2.3. They are separated by nulls in
    //  ID3v2.4, but nulls are converted to '/' by DecodeString())
    for pattern in [rx!(r"\((\d+)\)"), rx!(r"(?:^|\/)(\d+)(\/|$)")] {
        for m in pattern.captures_iter(val) {
            if let (Sv::Hash(h), false) = (&genres, name(&m[1]).truthy()) {
                h.borrow_mut().insert(m.pstr(1), Sv::from(format!("Unknown ({})", m.text(1))));
            }
        }
    }
    let mut val = val.clone();
    if let Some(v) = rx!(r"\((\d+)\)").replace_all(&val, |m| [b"(", &name(&m[1])[..], b")"].concat().into()) {
        val = v;
    }
    if let Some(v) = rx!(r"(^|\/)(\d+)(?=\/|$)").replace_all(&val, |m| {
        let genre = find(&m[2]);
        if genre.is_undef() {
            num::warn_undef("concatenation (.) or string"); // (every second unknown number has no entry)
        }
        [&m[1], &genre.to_pstr()[..]].concat().into()
    }) {
        val = v;
    }
    // clean up by removing brackets and duplicates
    rx!(r"^\(([^)]+)\)\1?$").replace(&val, |m| m.pstr(1)).unwrap_or(val)
}

/// Get Genre ID: genre number for a name, or undef.
///
/// @perl Image::ExifTool::ID3::GetGenreID
pub fn get_genre_id(et: &mut ExifTool, name: &Sv) -> Sv {
    reverse_lookup(et, name, &pdata!("ID3.pm/genre").to_sv())
}

/// Decode ID3 text, which is a list of strings if it contains null characters. It begins
/// with an encoding byte unless the encoding is given: 0=ISO-8859-1, 1=UTF-16 BOM,
/// 2=UTF-16BE, 3=UTF-8.
///
/// @perl Image::ExifTool::ID3::DecodeString
fn decode_strings(et: &mut ExifTool, val: &PStr, enc: Option<i64>) -> Vec<PStr> {
    if val.is_empty() {
        return vec![PStr::EMPTY];
    }
    let (enc, val) = match enc {
        Some(e) => (e, val.clone()),
        None => (get8u(val, 0), val.slice(1..)), // remove encoding byte
    };
    match enc {
        0 | 3 => {
            // ISO 8859-1 or UTF-8
            let text = val.trim_nulls(); // remove any null padding
            if text.is_empty() {
                return Vec::new();
            }
            // (must split before converting because conversion routines truncate at null)
            let charset = if enc == 3 { "UTF8" } else { "Latin" };
            text.split(|b| *b == 0).map(|s| et.decode(&s.into(), charset)).collect()
        }
        1 | 2 => decode_wide(et, val.into_vec()), // UTF-16 with BOM, or UTF-16BE
        _ => vec![[format!("<Unknown encoding {enc}> ").as_bytes(), &val.trim_nulls()[..]].concat().into()],
    }
}

/// Decode UTF-16 strings that are terminated by nulls. A byte order mark is also used for
/// the strings after it.
fn decode_wide(et: &mut ExifTool, mut text: Vec<u8>) -> Vec<PStr> {
    let mut order = Order::Big;
    let mut vals = Vec::new();
    let mut pos = 0;
    while let Some(rest) = text.get(pos..).filter(|r| r.len() > 1) {
        // split string at null terminators on word boundaries, or at any other position if
        // there aren't any (in this case, a byte is left over for the next string)
        let odd = || Some((1, wide_null(rest.get(1..)?)? + 1));
        let (start, end) = wide_null(rest).map(|n| (0, n)).or_else(odd).unwrap_or((0, rest.len()));
        let mut v = PStr::from(&rest[start..end]);
        let first = rest[0];
        pos += end + 2 - start;
        if let (1, Some(b)) = (start, text.get_mut(pos)) {
            *b = first;
        }
        if v.starts_with(b"\xfe\xff") || v.starts_with(b"\xff\xfe") {
            order = if v[0] == 0xfe { Order::Big } else { Order::Little };
            v = v.slice(2..);
        }
        vals.push(et.decode_order(&v, "UTF16", order));
    }
    vals
}

/// Decode ID3 text: strings that are separated by nulls are joined by slashes.
fn decode_string(et: &mut ExifTool, val: &PStr, enc: Option<i64>) -> PStr {
    decode_strings(et, val, enc).join(&b"/"[..]).into()
}

/// Convert sync-safe integer to a number we can use, or `None` on invalid value.
///
/// @perl Image::ExifTool::ID3::UnSyncSafe
fn un_sync_safe(val: i64) -> Option<i64> {
    if val & 0x80808080 != 0 {
        return None;
    }
    Some(val & 0x7f | (val & 0x7f00) >> 1 | (val & 0x7f0000) >> 2 | (val & 0x7f000000) >> 3)
}

/// Reverse the unsynchronization: `s/\xff\x00/\xff/g`
fn remove_sync(data: &PStr) -> PStr {
    let mut out = Vec::with_capacity(data.len());
    let mut rest = &data[..];
    while let Some(n) = index(rest, b"\xff\x00", 0) {
        out.extend_from_slice(&rest[..n + 1]);
        rest = &rest[n + 2..];
    }
    out.extend_from_slice(rest);
    out.into()
}

/// Header of an ID3v2 frame. The value is at `offset`.
struct Frame {
    id: PStr,
    offset: i64,
    len: i64,
    flags: Flags,
}

/// Format flags of an ID3v2 frame, by name.
struct Flags(Vec<&'static str>);

impl Flags {
    fn new(flags: i64, vers: i64) -> Flags {
        // (in the order of their names)
        let bits: &[(i64, &str)] = if vers < 0x0400 {
            &[(0x80, "Compress"), (0x40, "Encrypt"), (0x20, "GroupID")]
        } else {
            &[(0x08, "Compress"), (0x01, "DataLen"), (0x04, "Encrypt"), (0x40, "GroupID"), (0x02, "Unsync")]
        };
        Flags(bits.iter().filter(|(bit, _)| flags & bit != 0).map(|(_, name)| *name).collect())
    }

    fn has(&self, name: &str) -> bool {
        self.0.contains(&name)
    }

    /// Text for verbose messages.
    fn extra(&self) -> Option<PStr> {
        (!self.0.is_empty()).then(|| format!(", Flags={}", self.0.join(",")).into())
    }
}

/// Read the header of the next frame, at `offset`.
fn read_frame(et: &mut ExifTool, data: &PStr, offset: i64, size: i64, vers: i64) -> Option<Frame> {
    if vers < 0x0300 {
        // version 2.2 frame header is 6 bytes
        let id = data.substr(offset, 3);
        if offset + 6 > size || id == b"\0\0\0" {
            return None;
        }
        let len = be16(data, offset + 4) + (get8u(data, offset + 3) << 16);
        return Some(Frame { id, offset: offset + 6, len, flags: Flags::new(0, vers) });
    }
    // version 2.3/2.4 frame header is 10 bytes
    let id = data.substr(offset, 4);
    if offset + 10 > size || id == b"\0\0\0\0" {
        return None;
    }
    let len = be32(data, offset + 4);
    let flags = Flags::new(be16(data, offset + 8), vers);
    let offset = offset + 10;
    let len = if vers >= 0x0400 { frame_length(et, offset, size, len) } else { len };
    Some(Frame { id, offset, len, flags })
}

/// Length of an ID3v2.4 frame, which is a "sync-safe" integer. (Reportedly some versions of
/// iTunes write this as a normal integer. ExifTool has a patch for this, which has no effect
/// because it looks for the next frame at the same position again.)
fn frame_length(et: &mut ExifTool, offset: i64, size: i64, len: i64) -> i64 {
    let Some(len) = un_sync_safe(len) else { return len };
    if len > 0x7f && offset + len + 10 > size {
        if offset + len == size {
            et.warn_minor("Missing ID3 terminating frame", 1);
        } else {
            et.warn("Invalid ID3 frame size");
        }
    }
    len
}

/// Get the contents of a frame. `None` with a warning if this isn't possible.
fn read_contents(et: &mut ExifTool, data: &PStr, frame: &Frame, id: &PStr) -> Option<PStr> {
    let flags = &frame.flags;
    if flags.has("Encrypt") {
        et.warn("Encrypted frames currently not supported");
        return None;
    }
    // extract the value
    let mut val = data.substr(frame.offset, frame.len);
    if flags.has("Unsync") {
        val = remove_sync(&val);
    }
    let short = |et: &mut ExifTool| et.warn(format!("Short {id} frame"));
    // read grouping identity
    if flags.has("GroupID") {
        if val.is_empty() {
            short(et);
            return None;
        }
        val = val.slice(1..); // (ignore it)
    }
    // read data length
    let mut data_len = None;
    if flags.has("DataLen") || flags.has("Compress") {
        if val.len() < 4 {
            short(et);
            return None;
        }
        data_len = Some(be32(&val, 0)); // save the data length word
        val = val.slice(4..);
    }
    // uncompress data
    if flags.has("Compress") {
        let Some(d) = zlib::inflate(&val, Wrap::Zlib) else {
            et.warn(format!("Error inflating {id} frame"));
            return None;
        };
        val = d.into();
    }
    // validate data length
    if let Some(n) = data_len {
        let Some(n) = un_sync_safe(n) else {
            et.warn(format!("Invalid length for {id} frame"));
            return None;
        };
        if n != val.len() as i64 {
            et.warn(format!("Wrong length for {id} frame"));
            return None;
        }
    }
    Some(val)
}

/// Process ID3v2 information.
///
/// @perl Image::ExifTool::ID3::ProcessID3v2
fn process_id3v2(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let (mut offset, size) = (dir.start(), dir.len());
    let vers = dir.get("Version").to_int();
    et.verbose_dir(table.group(1), Some(0), Some(size));
    et.verbose_dump(&data, DumpOpts { start: offset, len: Some(size), ..DumpOpts::default() });

    let mut other = None;
    while let Some(frame) = read_frame(et, &data, offset, size, vers) {
        offset = frame.offset + frame.len;
        if offset > size {
            break;
        }
        process_frame(et, dir, table, &mut other, &data, &frame);
    }
    1
}

/// Find the definition of a frame. The ID of an unknown frame is changed so that it can be
/// used as a tag ID. `None` if the frame should be ignored.
fn frame_info(et: &mut ExifTool, table: Table, other: &mut Option<Table>, id: &mut PStr) -> Option<Option<TagRef>> {
    let info = et.get_tag_info(table, &*id);
    if info.is_some() {
        return Some(info);
    }
    // check for existence of the tag in other ID3 versions
    if other.is_none() {
        *other = match &table.name()[..] {
            b"Image::ExifTool::ID3::v2_4" => get_tag_table("Image::ExifTool::ID3::v2_3"),
            b"Image::ExifTool::ID3::v2_3" => get_tag_table("Image::ExifTool::ID3::v2_4"),
            _ => None,
        };
    }
    if let Some(info) = other.and_then(|t| et.get_tag_info(t, &*id)) {
        et.warn_minor([b"Frame '", &id[..], b"' is not valid for this ID3 version"].concat(), 1);
        return Some(Some(info));
    }
    if !et.options.verbose.truthy() && !et.options.unknown.truthy() {
        return None;
    }
    *id = tr::keep(id, b"-A-Za-z0-9_");
    if id.is_empty() {
        *id = "unknown".into();
    }
    if table.is_true(&TagId::from(&*id)) {
        return Some(None);
    }
    let info = TagInfo::new(format!("ID3_{id}"));
    info.set_binary(1);
    Some(Some(add_tag_to_table(table, &*id, info, false)))
}

/// Value of a frame.
enum Decoded {
    Val(Sv),
    /// The value of a tag with another ID and definition.
    Tag(PStr, Option<TagRef>, Sv),
    /// Text in some language.
    Text(PStr, PStr),
    /// The frame has been processed, or it is invalid.
    Done,
}

/// Extract the information of a frame.
fn process_frame(
    et: &mut ExifTool,
    dir: &DirInfo,
    table: Table,
    other: &mut Option<Table>,
    data: &PStr,
    frame: &Frame,
) {
    let mut id = frame.id.clone();
    let Some(mut info) = frame_info(et, table, other, &mut id) else { return };
    let Some(val) = read_contents(et, data, frame, &id) else { return };
    let parms = Parms {
        data_pos: dir.data_pos,
        extra: frame.flags.extra(),
        ..Parms::at(data, frame.offset, frame.len)
    };
    let Some(tag) = info.clone() else {
        if et.options.verbose.truthy() {
            let p = Parms { table: Some(table), value: Some(Sv::Str(val)), ..parms };
            et.verbose_info(Some(&TagId::from(&id)), None, &p);
        }
        return;
    };
    let val = match decode_frame(et, table, &tag, &id, val) {
        Decoded::Val(v) => v,
        Decoded::Tag(i, t, v) => {
            (id, info) = (i, t);
            v
        }
        Decoded::Text(lang, v) => {
            if lang.len() == 3 && lang.iter().all(u8::is_ascii_alphabetic) && lang != b"eng" {
                info = get_lang_info(&tag, &lang.to_ascii_lowercase());
            }
            Sv::Str(v)
        }
        Decoded::Done => return,
    };
    et.handle_tag_with(table, &id, val, Parms { tag_info: info, ..parms });
}

/// Decode data in a frame. (It is bad form to hard-code these, but the ID3 frame formats
/// are so variable that it would be more work to define format types for each of them.)
fn decode_frame(et: &mut ExifTool, table: Table, info: &TagRef, id: &PStr, val: PStr) -> Decoded {
    let len = val.len(); // actual value length (after decompression, etc)
    let min_len = match &id[..] {
        b"COM" | b"COMM" | b"ULT" | b"USLT" | b"USER" => 5,
        b"CNT" | b"PCNT" | b"PIC" | b"APIC" => 4,
        _ => 0,
    };
    if len < min_len {
        et.warn(format!("Short {id} frame"));
        return Decoded::Done;
    }
    let text = match &id[..] {
        b"TXX" | b"TXXX" => return user_text(et, table, id, &val),
        [b'T', ..] | b"IPL" | b"IPLS" | b"GP1" | b"MVI" | b"MVN" => decode_string(et, &val, None),
        b"WXX" | b"WXXX" => return user_url(et, table, id, &val),
        [b'W', ..] => val.before_null(), // truncate at null
        b"COM" | b"COMM" | b"ULT" | b"USLT" => {
            // description and text
            let vals = decode_strings(et, &val.slice(4..), Some(get8u(&val, 0)));
            let str = |i: usize| vals.get(i).cloned().unwrap_or_default();
            let (desc, text) = (str(0), str(1));
            let text = if desc.is_empty() { text } else { [b"(", &desc[..], b") ", &text[..]].concat().into() };
            return Decoded::Text(val.slice(1..4), text);
        }
        b"USER" => {
            let text = decode_string(et, &val.slice(4..), Some(get8u(&val, 0)));
            return Decoded::Text(val.slice(1..4), text);
        }
        b"CNT" | b"PCNT" => return Decoded::Val(counter(be32(&val, 0) as u64, &val[4..])),
        b"PIC" | b"APIC" => match picture(et, table, id, &val) {
            Some(v) => v,
            None => return Decoded::Done,
        },
        b"POP" | b"POPM" => {
            // _email, 00, rating(1), counter(4-N)
            let n = val.iter().position(|b| *b == 0).unwrap_or(len);
            let Some((rating, count)) = val.get(n + 1..).and_then(|d| d.split_first()) else {
                et.warn(format!("Invalid {id} frame"));
                return Decoded::Done;
            };
            let count = counter(0, count).to_text();
            [&val[..n], format!(" {rating} {count}").as_bytes()].concat().into()
        }
        b"OWNE" => {
            // enc(1), _price, 00, _date(8), Seller
            let mut strs = decode_strings(et, &val, None);
            if let Some(s) = strs.get_mut(1) {
                // format date
                let date = |m: &crate::perl::regex::Captures<'_>| {
                    format!("{}:{}:{} ", m.text(1), m.text(2), m.text(3)).into()
                };
                if let Some(d) = rx!(r"^(\d{4})(\d{2})(\d{2})"; "s").replace(s, date) {
                    *s = d;
                }
            }
            strs.join(&b" "[..]).into()
        }
        b"RVA" | b"RVAD" => match relative_volume(&val) {
            Some(v) => v,
            None => {
                et.warn(format!("Short {id} frame"));
                return Decoded::Done;
            }
        },
        b"RVA2" => relative_volume2(&val),
        b"PRIV" => {
            // save version number to set group1 name for tag later
            et.set("ID3_Ver", table.group(1));
            et.handle_tag(table, id, val);
            return Decoded::Done;
        }
        _ if info.format().is_some_and(|f| f.truthy()) || info.is_sub_dir() => {
            et.handle_tag_with(table, id, Sv::Undef, Parms { data_pt: Some(val), ..Parms::default() });
            return Decoded::Done;
        }
        b"GRP1" | b"MVNM" | b"MVIN" => {
            // (PH guess)
            rx!(r"(^\0+|\0+$)").replace_all(&val, |_| PStr::EMPTY).unwrap_or(val)
        }
        _ if !info.binary() => {
            et.warn(format!("Don't know how to handle {id} frame"));
            return Decoded::Done;
        }
        _ => val,
    };
    Decoded::Val(Sv::Str(text))
}

/// Counter with any number of bytes.
fn counter(first: u64, bytes: &[u8]) -> Sv {
    Sv::uint(bytes.iter().fold(first, |n, b| (n << 8).wrapping_add((*b).into())))
}

/// The tag for a user-defined frame.
fn user_tag(table: Table, id: &PStr, desc: &PStr, name: &PStr, val: PStr) -> Decoded {
    let id = PStr::from([&id[..], b"_", &desc[..]].concat());
    let info = table.info(&id).unwrap_or_else(|| {
        add_tag_to_table(table, &id, TagInfo::new(make_tag_name(name)), false)
    });
    Decoded::Tag(id, Some(info), Sv::Str(val))
}

/// Decode a user-defined text frame: two encoded strings separated by a null.
fn user_text(et: &mut ExifTool, table: Table, id: &PStr, val: &PStr) -> Decoded {
    let vals = decode_strings(et, val, None);
    let str = |i: usize| vals.get(i).cloned().unwrap_or_default();
    let (desc, text) = (str(0), str(1));
    if desc.is_empty() {
        return Decoded::Val(Sv::Str(text));
    }
    user_tag(table, id, &desc, &desc, text)
}

/// Decode a user-defined URL: one encoded string and one Latin string separated by a null.
fn user_url(et: &mut ExifTool, table: Table, id: &PStr, val: &PStr) -> Decoded {
    if val.is_empty() {
        num::warn_undef_var("$enc", "numeric eq (==)");
    }
    let enc = get8u(val, 0);
    let rest = val.slice(1..);
    // (the encoding byte is kept as part of the description)
    let split = if enc == 1 || enc == 2 {
        wide_null(&rest).map(|n| (n, n + 2))
    } else {
        rest.iter().position(|b| *b == 0).map(|n| (n, n + 1))
    };
    let Some((end, next)) = split else {
        et.warn(format!("Invalid {id} frame value"));
        return Decoded::Done;
    };
    let desc = decode_string(et, &val.slice(..end + 1), None);
    let url = et.decode(&rest.slice(next..).before_null(), "Latin");
    if desc.is_empty() {
        return Decoded::Val(Sv::Str(url));
    }
    let mut name = desc.clone();
    if !rx!(r"url"; "i").is_match(&name) {
        name = [&name[..], b"_URL"].concat().into();
    }
    user_tag(table, id, &desc, &name, url)
}

/// Extract the attributes of a picture, and return the image. `None` if the frame is
/// invalid.
fn picture(et: &mut ExifTool, table: Table, id: &PStr, val: &PStr) -> Option<PStr> {
    let enc = get8u(val, 0);
    // header: encoding, image format or MIME type, picture type, description
    let header = match (enc == 1 || enc == 2, &id[..]) {
        (true, b"PIC") => rx!(r"^.(...)(.)((?:..)*?)\0\0"; "s"),
        (true, _) => rx!(r"^.(.*?)\0(.)((?:..)*?)\0\0"; "s"),
        (false, b"PIC") => rx!(r"^.(...)(.)(.*?)\0"; "s"),
        (false, _) => rx!(r"^.(.*?)\0(.)(.*?)\0"; "s"),
    };
    let Some(m) = header.captures(val) else {
        et.warn(format!("Invalid {id} frame"));
        return None;
    };
    let mut attrs = vec![Sv::Str(m.pstr(1)), Sv::Int(get8u(&m[2], 0))];
    attrs.extend(decode_strings(et, &m.pstr(3), Some(enc)).into_iter().map(Sv::Str));
    for (i, attr) in attrs.into_iter().enumerate() {
        // must store descriptions even if they are empty to maintain
        // sync between copy numbers when multiple images
        et.handle_tag(table, format!("{id}-{}", i + 1), attr);
    }
    Some(val.slice(m.end()..))
}

/// Decode the relative volume adjustment of ID3v2.2 and v2.3. `None` if the frame is short.
fn relative_volume(val: &[u8]) -> Option<PStr> {
    const CHANNELS: [(&str, usize, usize, u8); 6] = [
        ("Right", 0, 2, 0x01),
        ("Left", 1, 3, 0x02),
        ("Back-right", 4, 6, 0x04),
        ("Back-left", 5, 7, 0x08),
        ("Center", 8, 9, 0x10),
        ("Bass", 10, 11, 0x20),
    ];
    let (flag, bits, dat) = match val {
        [flag, bits, dat @ ..] if *bits != 0 => (*flag, *bits, dat),
        _ => return None,
    };
    let bytes = usize::from(bits).div_ceil(8);
    let max = num::sub(&num::shl(&Sv::Int(1), &Sv::Int(bits.into())), &Sv::Int(1));
    let mut vals = Vec::new();
    for (name, vol, peak, bit) in CHANNELS {
        // (the peak volume is not used in the printout)
        let (Some(d), true) = (dat.get(vol * bytes..), dat.len() >= (peak + 1) * bytes) else { break };
        let add = |n: Sv, b: &u8| num::add(&num::mul(&n, &Sv::Int(256)), &Sv::Int((*b).into()));
        let mut rel = d.iter().take(bytes).fold(Sv::Int(0), add);
        if flag & bit == 0 {
            rel = num::neg(&rel);
        }
        let percent = num::div(&num::mul(&Sv::Int(100), &rel), &max).unwrap_or_default();
        vals.push(psprintf!("%+.1f%% %s", percent, name));
    }
    Some(vals.join(&b", "[..]).into())
}

/// Decode the relative volume adjustment of ID3v2.4.
fn relative_volume2(val: &PStr) -> PStr {
    let (mut pos, id) = match val.iter().position(|b| *b == 0) {
        Some(n) => (n as i64 + 1, val.slice(..n)),
        None => (1, PStr::EMPTY),
    };
    let mut vals = Vec::new();
    while pos + 4 <= val.len() as i64 {
        let channel = match get8u(val, pos) {
            0 => "Other",
            1 => "Master",
            2 => "Front-right",
            3 => "Front-left",
            4 => "Back-right",
            5 => "Back-left",
            6 => "Front-centre",
            7 => "Back-centre",
            8 => "Subwoofer",
            n => &format!("Unknown({n})"),
        };
        let db = get16s(val, pos + 1) as f64 / 512.0;
        // convert dB to percent as displayed by iTunes 10.5
        // (not sure why I need to divide by 20 instead of 10 as expected - PH)
        let percent = num::pow(&Sv::Int(10), &Sv::Num(db / 20.0 + 2.0)).to_num() - 100.0;
        vals.push(psprintf!("%+.1f%% %s", percent, channel));
        // step to next channel (ignoring peak volume)
        pos += 4 + (get8u(val, pos + 3) + 7) / 8;
    }
    let mut text = vals.join(&b", "[..]);
    if id.truthy() {
        text.extend_from_slice(&[b" (", &id[..], b")"].concat());
    }
    text.into()
}

/// An ID3v2 header, or the trailers of ID3v1.
struct Block {
    dir: DirInfo,
    table: &'static str,
    title: String,
}

/// Read the ID3v2 header after its first 3 bytes. Returns the information in it, and the
/// position of its end if it is valid.
fn read_id3v2(et: &mut ExifTool, raf: &Raf, data_pos: i64) -> Option<Block> {
    let Some(head) = raf.read_exact(7) else {
        et.warn("Short ID3 header");
        return None;
    };
    let (vers, flags) = (be16(&head, 0), get8u(&head, 2));
    let Some(size) = un_sync_safe(be32(&head, 3)) else {
        et.warn("Invalid ID3 header");
        return None;
    };
    let name = format!("2.{}.{}", vers >> 8, vers & 0xff);
    if vers >= 0x0500 {
        et.warn(format!("Unsupported ID3 version: {name}"));
        return None;
    }
    let mut buff = raf.read(size);
    if buff.len() as i64 != size {
        et.warn("Truncated ID3 data");
        return None;
    }
    // this flag only indicates use of unsynchronized frames in ID3v2.4
    if flags & 0x80 != 0 && vers < 0x0400 {
        // reverse the unsynchronization
        buff = remove_sync(&buff);
    }
    let mut pos = 10;
    if flags & 0x40 != 0 {
        // skip the extended header
        if size < 4 {
            et.warn("Bad ID3 extended header");
            return None;
        }
        if buff.len() < 4 {
            num::warn_undef_var("$val", "bitwise and (&)");
        }
        // (the original goes on with an undefined value if it isn't valid)
        let len = un_sync_safe(be32(&buff, 0)).unwrap_or_else(|| {
            ["numeric gt (>)", "substr", "addition (+)"].iter().for_each(|op| num::warn_undef_var("$len", op));
            0
        });
        if len > buff.len() as i64 {
            et.warn("Truncated ID3 extended header");
            return None;
        }
        buff = buff.slice(len as usize..);
        pos += len;
    }
    if flags & 0x10 != 0 {
        // ignore v2.4 footer (10 bytes long)
        raf.seek(10, 1);
    }
    let table = match vers {
        0x0400.. => "ID3::v2_4",
        0x0300.. => "ID3::v2_3",
        _ => "ID3::v2_2",
    };
    let title = format!("ID3v{name}");
    let dir = DirInfo {
        data_pos: Some(data_pos + pos),
        dir_start: Some(0),
        dir_len: Some(buff.len() as i64),
        dir_name: Some(title.clone().into()),
        ..DirInfo::from_data(buff)
    };
    Some(Block { dir: dir.with("Version", vers), table, title })
}

/// Read ID3v1 trailer if it exists, and the "Enhanced TAG" information in front of it.
fn read_id3v1(raf: &Raf, data_pos: i64) -> Vec<Block> {
    let block = |data: PStr, pos: i64, table, title: &str| {
        let len = data.len() as i64;
        let dir = DirInfo {
            data_pos: Some(pos),
            dir_start: Some(0),
            dir_len: Some(len),
            ..DirInfo::from_data(data)
        };
        Block { dir, table, title: title.into() }
    };
    let read_tag = |pos: i64, len: i64| {
        let data = if raf.seek(pos, 2) { raf.read_exact(len) } else { None };
        data.filter(|d| d.starts_with(b"TAG"))
    };
    let Some(data) = read_tag(-TRAILER_SIZE, TRAILER_SIZE) else { return Vec::new() };
    let pos = data_pos + raf.tell() - TRAILER_SIZE;
    let mut blocks = vec![block(data, pos, "ID3::v1", "ID3v1")];
    if let Some(d) = read_tag(-TRAILER_SIZE - ENHANCED_SIZE, ENHANCED_SIZE) {
        blocks.push(block(d, pos - ENHANCED_SIZE, "ID3::v1_Enh", "ID3v1 Enhanced TAG"));
    }
    blocks
}

/// Read Lyrics3 trailer if it exists.
fn read_lyrics3(et: &mut ExifTool, raf: &Raf, trailer_size: i64) {
    if !raf.seek(-trailer_size - 15, 2) {
        return;
    }
    let buff = raf.read(15);
    let Some(m) = rx!(r"^(.{6})LYRICS(END|200)$").captures(&buff) else { return };
    // Lyrics3 version ('END' for version 1)
    let v1 = &m[2] == b"END";
    let max_len = if v1 { 5100.0 } else { num::numify_warn(&m.pstr(1).into(), "addition (+)").to_num() + 15.0 };
    let num = max_len.min(raf.tell() as f64);
    let len = num as i64;
    let data = if num.fract() == 0.0 && raf.seek(-len, 1) { raf.read_exact(len) } else { None };
    let Some((data, start)) = data.and_then(|d| index(&d, b"LYRICSBEGIN", 0).map(|n| (d, n as i64))) else {
        et.warn("Error reading Lyrics3 trailer");
        return;
    };
    et.set("DoneID3", trailer_size + len - start); // update trailer length
    let indent = et.indent.clone();
    et.indent.push_str("| ");
    process_lyrics3(et, data, start, len, v1);
    et.indent = indent;
}

/// Process Lyrics3 data from "LYRICSBEGIN", which is at `start`.
fn process_lyrics3(et: &mut ExifTool, mut data: PStr, start: i64, len: i64, v1: bool) {
    let mut pos = start + 11;
    // (the search for fields starts at this position, but Perl forgets it in verbose mode
    // if the data is changed)
    let mut search_pos = pos as usize;
    if et.options.verbose.truthy() {
        et.vprint(0, "Lyrics3:\n");
        et.verbose_dir("Lyrics3", None, Some(len));
        if start > 0 {
            data = data.slice(start as usize..);
            pos = 11;
            search_pos = 0;
        }
        et.verbose_dump(&data, DumpOpts::default());
    }
    let table = table("ID3::Lyrics3");
    if v1 {
        // Lyrics3 v1.00
        let val = data.substr(pos, len - pos - 9);
        let val = et.decode(&val, "Latin");
        et.handle_tag(table, "LYR", val);
        return;
    }
    // Lyrics3 v2.00
    // (note: the size field is 5 digits,, not 6 as per the documentation)
    while let Some(m) = rx!(r"\G(.{3})(\d{5})").captures_at(&data, search_pos) {
        let (tag, size) = (m.pstr(1), m.int(2));
        pos += 8;
        if pos + size > data.len() as i64 {
            break;
        }
        if !table.is_true(&TagId::from(&tag)) {
            let name = table::make_tag_name(&[b"Lyrics3_", &tag[..]].concat());
            add_tag_to_table(table, &tag, TagInfo::new(name), false);
        }
        let val = et.decode(&data.substr(pos, size), "Latin");
        et.handle_tag(table, &tag, val);
        pos += size;
        search_pos = pos as usize;
    }
    if pos != data.len() as i64 - 15 {
        et.warn("Malformed Lyrics3 v2.00 block");
    }
}

/// Process the audio data at a position in the file: try the formats that may contain ID3
/// information.
fn process_audio(et: &mut ExifTool, dir: &mut DirInfo, raf: &Raf, start: i64) {
    let old_type = et.file_type.clone(); // save file type
    let mut types = AUDIO_FORMATS;
    types.sort_by_key(|(t, _)| old_type != *t); // check current file type first
    for (ty, module) in types {
        // seek to end of ID3 header
        raf.seek(start, 0);
        // set type for this file if we are successful
        et.file_type = ty.into();
        require(&format!("Image::ExifTool::{module}"));
        // process the file
        let done = match ty {
            "APE" => ape::process_ape(et, dir),
            "MPC" => mpc::process_mpc(et, dir),
            "FLAC" => flac::process_flac(et, dir),
            "OGG" => ogg::process_ogg(et, dir),
            _ => process_mp3(et, dir),
        };
        if done != 0 {
            break;
        }
    }
    et.file_type = old_type; // restore original file type
}

/// Extract ID3 information from an audio file (`RAF`) or a block of data (`DataPt`).
/// Returns 1 on success, 0 if this file didn't contain ID3 information.
/// - also processes audio data if any ID3 information was found
/// - sets ExifTool DoneID3 to 1 when called, or to trailer size if an ID3v1 trailer exists
///
/// @perl Image::ExifTool::ID3::ProcessID3
pub fn process_id3(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    if et.flag("DoneID3") {
        return 0; // avoid infinite recursion
    }
    et.set("DoneID3", 1);

    // allow this to be called with either RAF or DataPt
    let raf = dir.raf.clone().unwrap_or_else(|| Raf::from_data(dir.data()));
    let data_pos = dir.pos();

    // read first 3 bytes of file
    raf.seek(0, 0);
    let Some(buff) = raf.read_exact(3) else { return 0 };
    // identify ID3v2 header
    let mut found = buff == b"ID3";
    let header = if found { read_id3v2(et, &raf, data_pos) } else { None };
    let header_end = if header.is_some() { raf.tell() } else { 0 };
    let mut id3_len = header.as_ref().map_or(0, |h| h.dir.len() + 10);

    // read ID3v1 trailer if it exists
    let trailer = read_id3v1(&raf, data_pos);
    let trailer_size = trailer.iter().map(|b| b.dir.len()).sum();
    if let Some(b) = trailer.first() {
        found = true;
        id3_len += b.dir.len();
        et.set("DoneID3", trailer_size); // save trailer size
    }
    read_lyrics3(et, &raf, trailer_size);

    // process the information
    if found {
        // first process audio data if it exists
        if dir.raf.is_some() {
            process_audio(et, dir, &raf, header_end);
        }
        // set file type to MP3 if we didn't find audio data
        et.set_file_type_to(Some("MP3"), None, None);
        // record the size of the ID3 metadata
        et.found_tag("ID3Size", id3_len);
        if let Some(mut block) = header {
            et.vprint(0, format!("{}:\n", block.title));
            et.process_directory(&mut block.dir, table(block.table));
        }
        for mut block in trailer {
            et.vprint(0, format!("{}:\n", block.title));
            if block.table == "ID3::v1" {
                set_byte_order("MM");
            }
            et.process_directory(&mut block.dir, table(block.table));
        }
    }
    // return file pointer to start of file to read audio data if necessary
    raf.seek(0, 0);
    found.into()
}

/// Process ID3 directory.
///
/// @perl Image::ExifTool::ID3::ProcessID3Dir
fn process_id3_dir(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    et.verbose_dir("ID3", None, Some(dir.data().len() as i64));
    process_id3(et, dir)
}

/// Process ID3 General Encapsulated Object.
///
/// @perl Image::ExifTool::ID3::ProcessGEOB
fn process_geob(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    et.verbose_dir("GEOB", None, Some(data.len() as i64));
    if data.len() < 4 {
        et.warn("Short GEOB frame");
        return 0;
    }
    let enc = get8u(&data, 0);
    // header: encoding, mime, filename, description
    let header = if enc == 1 || enc == 2 {
        rx!(r"^.(.*?)\0((?:..)*?)\0\0((?:..)*?)\0\0"; "s")
    } else {
        rx!(r"^.(.*?)\0(.*?)\0(.*?)\0"; "s")
    };
    let Some(m) = header.captures(&data) else {
        et.warn("Invalid GEOB frame");
        return 0;
    };
    let mime = m.pstr(1);
    let mut names = decode_strings(et, &m.pstr(2), Some(enc));
    names.extend(decode_strings(et, &m.pstr(3), Some(enc)));
    let data = data.slice(m.end()..); // remove header
    dir.data_pt = Some(data.clone());
    let tags = ["GEOB-Mime", "GEOB-File", "GEOB-Desc"];
    for (tag, val) in tags.into_iter().zip([mime.clone()].into_iter().chain(names)) {
        if !val.is_empty() {
            et.handle_tag(table, tag, val);
        }
    }
    if table.is_true(&TagId::from(&mime)) {
        et.handle_tag_with(table, &mime, Sv::Undef, Parms::at(&data, 0, data.len() as i64));
    } else {
        et.handle_tag(table, "GEOB-Data", Sv::bin(data));
    }
    1
}

/// Extract ID3 information from an MP3 audio file. Returns 1 on success, 0 if this wasn't a
/// valid MP3 file.
///
/// @perl Image::ExifTool::ID3::ProcessMP3
pub fn process_mp3(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    // must first check for leading/trailing ID3 information
    // (and process the rest of the file if found)
    let mut found = !et.flag("DoneID3") && process_id3(et, dir) != 0;

    // check for MPEG A/V data if not already processed above
    if !found {
        let Some(raf) = dir.raf.clone() else { return 0 };
        let ext = et.file_ext.clone().unwrap_or_default();
        // extract information from first audio/video frame headers
        // (if found in the first $scanLen bytes)
        // scan further into a file that should be an MP3
        let scan_len = if ext == "MP3" { 8192 } else { 256 };
        let mut buff = raf.read(scan_len);
        if !buff.is_empty() {
            require("Image::ExifTool::MPEG");
            if rx!(r"\0\0\x01(\xb3|\xc0)").is_match(&buff) {
                // look for A/V headers in first 64kB
                buff = [&buff[..], &raf.read(0x10000 - scan_len)[..]].concat().into();
                found = mpeg::parse_mpeg_audio_video(et, &buff);
            } else {
                // look for audio frame sync in first $scanLen bytes
                // (set MP3 flag to 1 so this will fail unless layer 3 audio)
                let mp3 = ext != "MUS"; // MUS files are MP2
                found = mpeg::parse_mpeg_audio(et, &buff, mp3);
            }
        }
    }

    // check for an APE trailer if this was a valid A/V file and we haven't already done it
    if found && !et.flag("DoneAPE") {
        require("Image::ExifTool::APE");
        ape::process_ape(et, dir);
    }
    found.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text() {
        let mut et = ExifTool::new();
        let mut list = |s: &[u8]| {
            let v = decode_strings(&mut et, &s.into(), None);
            v.iter().map(|s| s.to_text().into_owned()).collect::<Vec<_>>().join("|")
        };
        assert_eq!(list(b""), "");
        assert_eq!(list(b"\0abc\0"), "abc");
        assert_eq!(list(b"\0\0abc\0\0def\0\0"), "|abc||def");
        assert_eq!(list(b"\0caf\xe9"), "caf\u{e9}");
        assert_eq!(list(b"\x03caf\xc3\xa9\0b"), "caf\u{e9}|b");
        assert_eq!(list(b"\x05caf\0"), "<Unknown encoding 5> caf");
        // the byte order mark is also used for the second string
        assert_eq!(list(b"\x01\xff\xfea\0b\0\0\0c\0"), "ab|c");
        assert_eq!(list(b"\x02\0a\0\0\xff\xfeb\0"), "a|b");
        // terminator at an odd position: the first byte is left over for the next string
        assert_eq!(list(b"\x02\0ab\0\0\0c"), "a\u{6200}");
        assert_eq!(list(b"\x02a\0\0b\0\0c\0\0d"), "\u{6100}b||\u{6364}");
    }

    #[test]
    fn time_stamps() {
        let conv = |s: &str| convert_time_stamp(&s.into()).to_text().into_owned();
        assert_eq!(conv("[84.030]Da do"), "[01:24.03]Da do");
        assert_eq!(conv("[3599.999]x"), "[100:00.00]x"); // (as ExifTool does it)
        assert_eq!(conv("[7199.996]y"), "[200:00.00]y");
        assert_eq!(conv("[59.996]z"), "[01:00.00]z");
        assert_eq!(conv("[3600.5]"), "[1:00:00.50]");
        assert_eq!(conv("[12]a"), "[12]a");
        assert_eq!(conv("[4294967.295]q"), "[1193:02:47.29]q");
    }

    #[test]
    fn genres() {
        let print = |s: &str| print_genre(&s.into()).to_text().into_owned();
        assert_eq!(print("(4)"), "Disco");
        assert_eq!(print("(4)Eurodisco"), "(Disco)Eurodisco");
        assert_eq!(print("(4)Disco"), "Disco");
        assert_eq!(print("17"), "Rock");
        assert_eq!(print("4/200/201/202"), "Disco//Unknown (201)/");
        assert_eq!(print("(300)"), "(Unknown (300))");
        assert_eq!(print("(RX)"), "RX");
        assert_eq!(print("RX"), "RX");
        assert_eq!(print("(4)(5)"), "(Disco)(Funk)");
        assert_eq!(print("4/5"), "Disco/Funk");
        assert_eq!(print("(4)4"), "(Disco)4");
        assert_eq!(print("4\n"), "Disco\n");
    }

    #[test]
    fn names_of_user_tags() {
        let name = |s: &str| make_tag_name(&s.into()).to_text().into_owned();
        assert_eq!(name("MusicBrainz Album Id"), "MusicBrainzAlbumId");
        assert_eq!(name("ALBUMARTISTSORT"), "AlbumArtistSort");
        assert_eq!(name("FOO BAR"), "FooBar");
        assert_eq!(name("foo_bar_baz"), "FooBarBaz");
        assert_eq!(name("a_b_c"), "AB_c");
        assert_eq!(name("x"), "TagX");
        assert_eq!(name("1"), "Tag1");
        assert_eq!(name(""), "Tag");
        assert_eq!(name("ASIN"), "ASIN");
    }

    #[test]
    fn volume() {
        let v3 = |d: &[u8]| relative_volume(d).map(|v| v.to_text().into_owned());
        assert_eq!(v3(b"\x03\x10\x80\0\x40\0\xff\xff\xff\xff").as_deref(), Some("+50.0% Right, +25.0% Left"));
        assert_eq!(
            v3(b"\0\x08\x10\x20\x30\x40\x50\x60\x70\x80\x90\xa0\xb0\xc0").as_deref(),
            Some("-6.3% Right, -12.5% Left, -31.4% Back-right, -37.6% Back-left, -56.5% Center, -69.0% Bass")
        );
        assert_eq!(v3(b"\0\0"), None);
        set_byte_order("MM");
        let v4 = |d: &[u8]| relative_volume2(&d.into()).to_text().into_owned();
        assert_eq!(v4(b"album\0\x01\xff\x00\0\x02\x01\0\x10\0\0"), "-5.6% Master, +5.9% Front-right (album)");
        assert_eq!(v4(b"0\0\x01\0\0\0"), "+0.0% Master");
        assert_eq!(v4(b""), "");
    }

    #[test]
    fn numbers() {
        assert_eq!(un_sync_safe(0x01020304), Some(0x208184));
        assert_eq!(un_sync_safe(0x80), None);
        assert_eq!(remove_sync(&b"\xff\0\0a\xff\xff\0\xff\0".into()), b"\xff\0a\xff\xff\xff");
    }
}
