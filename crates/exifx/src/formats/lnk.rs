// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `LNK.pm`: Windows shortcuts (Shell Link files), and Internet shortcuts, which are
//! text files with the extension URL.

use crate::engine::binary::{get16u, get32u, get8u, le16, le32, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::{SubDir, TagId, TagInfo, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{num, PStr, Sv};
use crate::rx;

/// Get DOS date/time. The input is an integer value with the date in the low word, and the
/// result a string in EXIF format.
///
/// @perl Image::ExifTool::LNK::DOSTime
fn dos_time(val: &Sv) -> PStr {
    let val = num::numify_named(val, "$val", "right bitshift (>>)");
    // (the text "inf" is a number only at the second use)
    let (first, val) = (num::to_uv(&val), num::to_uv_again(&val));
    format!(
        "{:04}:{:02}:{:02} {:02}:{:02}:{:02}",
        ((first >> 9) & 0x7f) + 1980, // year
        (val >> 5) & 0x0f,          // month
        val & 0x1f,                 // day
        (val >> 27) & 0x1f,         // hour
        (val >> 21) & 0x3f,         // minute
        (val >> 15) & 0x3e          // second (2 sec resolution)
    )
    .into()
}

/// Extract null-terminated ASCII or Unicode string from data. Returns `None` if start
/// position is outside bounds.
///
/// @perl Image::ExifTool::LNK::GetString
fn get_string(data: &[u8], pos: i64, unicode: bool) -> Option<PStr> {
    let rest = data.get(usize::try_from(pos).ok()?..).filter(|r| !r.is_empty())?;
    let end = if unicode {
        rest.as_chunks().0.iter().position(|c| *c == [0, 0]).map(|i| 2 * i)
    } else {
        rest.iter().position(|&b| b == 0)
    };
    Some(PStr::copy_from(end.map_or(rest, |n| &rest[..n])))
}

/// Make sure that there is a definition for an item ID, and return its key in the table.
/// (If the data ends in front of the ID, it is undefined, which is an empty string as a key.)
fn define_item(table: Table, tag: Option<i64>) -> TagId {
    let undefined = |name: &str, ops: &[&str]| {
        if tag.is_none() {
            ops.iter().for_each(|op| num::warn_undef_var(name, op));
        }
    };
    let id = tag.map_or_else(|| TagId::from(""), TagId::from);
    undefined("$tag", &["hash element"]);
    if table.contains(id.clone()) {
        undefined("$tag", &["hash element"]);
        return id;
    }
    // 0x20-0x2f, 0x30-0x3f and 0x40-0x4f are ID ranges for the same tags
    // (keep bit 0 of MyComputer ID)
    undefined("$tag", &["bitwise and (&)"; 2]);
    let tag_num = tag.unwrap_or(0);
    let source = match (tag_num & 0x71, tag_num & 0x70) {
        (0x20, _) => Some(0x2e),
        (0x21, _) => Some(0x2f),
        (_, 0x30) => Some(0x31),
        (_, 0x40) => Some(0x40),
        _ => None,
    };
    let no_source = || {
        if source.is_none() {
            num::warn_undef_var("$srcTag", "hash element");
        }
    };
    no_source();
    // (without a source, this finds the definition for an undefined ID of an earlier file)
    if let Some(info) = table.info(source.map_or_else(|| TagId::from(""), TagId::from)) {
        // make a clone of the existing tag definition
        no_source();
        let clone = TagInfo::clone(&info);
        clone.set("TagID", tag_num);
        table.insert(id.clone(), clone.into_ref());
        return id;
    }
    undefined("$tag", &["hash element", "sprintf"]);
    let info = TagInfo::new(format!("Item_{tag_num:02x}"));
    info.set_sub_dir(Some(SubDir::table("Image::ExifTool::LNK::UnknownData")));
    undefined("$tagID", &["hash element"; 3]);
    add_tag_to_table(table, id.clone(), info, false);
    id
}

/// Process item ID data (ref 4).
///
/// @perl Image::ExifTool::LNK::ProcessItemID
fn process_item_id(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data().clone();
    let len = data.len() as i64;
    let mut pos = 0;
    et.verbose_dir("ItemID", None, Some(len));
    loop {
        if pos + 2 > len {
            et.warn("Missing item ID list terminator");
            break;
        }
        let mut size = get16u(&data, pos);
        if size == 0 {
            let more = len - pos - 2;
            if more != 0 {
                et.warn(format!("Unknown {more} bytes after item ID list"));
            }
            break;
        }
        if size < 4 {
            et.warn("Invalid item ID entry size");
            break;
        }
        let id = (pos + 2 < len).then(|| get8u(&data, pos + 2)); // get item ID
        let tag = id.unwrap_or(0);
        if pos + size > len {
            if id.is_none() {
                num::warn_undef_var("$tag", "sprintf");
            }
            et.warn(format!("Truncated item with ID 0x{tag:02x}"));
            size = len - pos;
        }
        let has_id = id.is_some();
        let id = define_item(table, id);
        let item = Item { data: &data, data_pos: dir.data_pos, pos, end: pos + size, tag };
        let ext = find_extension(et, &item);
        let end = ext.unwrap_or(item.end);
        if !has_id {
            ["hash element"; 2].iter().for_each(|op| num::warn_undef_var("$tagID", op));
        }
        et.handle_tag_with(table, id, Sv::Undef, Parms { no_id: !has_id, ..item.parms(pos, end - pos) });
        if let Some(ext) = ext {
            process_extensions(et, &item, ext, table);
        }
        pos += size;
    }
    1
}

/// An entry of the item ID list.
struct Item<'a> {
    /// Data of the whole list
    data: &'a PStr,
    data_pos: Option<i64>,
    pos: i64,
    end: i64,
    tag: i64,
}

impl Item<'_> {
    fn parms(&self, start: i64, size: i64) -> Parms {
        Parms { data_pos: self.data_pos, ..Parms::at(self.data, start, size) }
    }
}

/// Look for 0xbeef extension blocks, and return the position of the first one.
///
/// (don't know what the first 2 bytes are, but I've seen 0x0003, 0x0007, 0x0008
///  and 0x0009 for 0xbeef0004, and 0x0000 for 0xbeef0014 and 0xbeef0025)
/// List of observed 0xbeef blocks (0xbeef ID - ItemID):
///  0xbeef0003 - 0xb1
///  0xbeef0004 - 0x31,0x32
///  0xbeef0014 - 0x61
///  0xbeef0025 - 0x2e
///  0xbeef0026 - 0x1f,0x2e
fn find_extension(et: &mut ExifTool, item: &Item) -> Option<i64> {
    let data = item.data.substr(item.pos, item.end - item.pos);
    let offset = rx!(r".{5}\0\xef\xbe"; "s").captures(&data)?.end() as i64 - 8;
    if offset != get16u(&data, data.len() as i64 - 2) {
        et.warn("Unexpected 0xbeef extension offset");
        return None;
    }
    Some(item.pos + offset).filter(|&start| start != 0)
}

/// Process the 0xbeef extension blocks of an item.
fn process_extensions(et: &mut ExifTool, item: &Item, mut start: i64, table: Table) {
    if et.verbose() > 1 {
        let len = item.end - start;
        et.vprint(1, format!("{}- Tag 0x{:04x} Extension ({len} bytes)\n", et.indent, item.tag));
        let data_pos = item.data_pos.unwrap_or(0);
        et.verbose_dump(item.data, DumpOpts { start, len: Some(len), data_pos, ..DumpOpts::default() });
    }
    loop {
        if start + 8 > item.end {
            if start != item.end {
                et.warn("Garbage data in 0xbeef extension");
            }
            break;
        }
        let len = get16u(item.data, start);
        let id = get32u(item.data, start + 4);
        if id & 0xffff_0000 != 0xbeef_0000 {
            et.warn("Invalid 0xbeef extension");
            break;
        }
        if start + len > item.end {
            et.warn("Truncated 0xbeef extension");
            break;
        }
        if !table.contains(id) {
            let info = TagInfo::new(format!("Unknown_beef{:04x}", id & 0xffff));
            info.set("Binary", 1);
            add_tag_to_table(table, id, info, false);
        }
        et.handle_tag_with(table, id, Sv::Undef, item.parms(start, len));
        if len == 0 {
            break; // (ExifTool would continue forever)
        }
        start += len + (len & 0x01); // step to next extension block (they start on 2-byte boundaries, NC)
    }
}

/// Process URI 0xbeef0014 extension (ref 4).
///
/// @perl Image::ExifTool::LNK::ProcessURI
fn process_uri(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data().clone();
    let mut pos = dir.start();
    let len = dir.len();
    let end = pos + len;
    if len < 56 {
        return 0;
    }
    et.verbose_dir("URI", None, Some(len));
    // offset 8 - GUID df2fce13-25ec-45bb-9d4c-cecd47c2430c
    let num = get32u(&data, pos + 52);
    pos += 56;
    for _ in 0..num {
        if pos + 8 > end {
            et.warn("Truncated URI extension");
            break;
        }
        let tag = get32u(&data, pos);
        let size = get32u(&data, pos + 4);
        pos += 8;
        if size == 0 {
            continue;
        }
        if pos + size > end {
            et.warn("Truncated URI string");
            break;
        }
        // (many tags are untested -- some may not be Unicode strings?)
        let val = et.decode(&data.substr(pos, size), "UTF16");
        let parms = Parms { data_pos: dir.data_pos, ..Parms::at(&data, pos, size) };
        et.handle_tag_with(table, tag, val, parms);
        pos += size;
    }
    1
}

/// The link information data.
struct LinkInfo<'a> {
    data: &'a PStr,
    data_pos: Option<i64>,
    table: Table,
}

impl LinkInfo<'_> {
    fn handle(&self, et: &mut ExifTool, tag: &str, val: impl Into<Sv>, start: i64, size: i64) {
        let parms = Parms { data_pos: self.data_pos, ..Parms::at(self.data, start, size) };
        et.handle_tag_with(self.table, tag, val, parms);
    }

    /// Extract a string at a position from the start of the data. `start` is the position
    /// for the verbose output.
    fn handle_string(&self, et: &mut ExifTool, tag: &str, pos: i64, start: i64, unicode: bool) {
        if let Some(val) = get_string(self.data, pos, unicode) {
            let size = val.len() as i64;
            let val = if unicode { et.decode(&val, "UTF16") } else { val };
            self.handle(et, tag, val, start, size);
        }
    }

    /// Extract the volume ID and the local path.
    fn volume(&self, et: &mut ExifTool, header_len: i64) {
        let data = self.data;
        // read Volume ID
        let off = le32(data, 0x0c);
        if off != 0 && off + 0x20 <= data.len() as i64 {
            self.handle(et, "DriveType", Sv::Undef, off + 4, 4);
            self.handle(et, "DriveSerialNumber", Sv::Undef, off + 8, 4);
            let mut pos = get32u(data, off + 0x0c);
            let unicode = pos == 0x14;
            if unicode {
                // use VolumeLabelOffsetUnicode instead
                pos = get32u(data, off + 0x10);
            }
            self.handle_string(et, "VolumeLabel", pos + off, pos + off, unicode);
        }
        // read local base path
        let unicode = header_len >= 0x24;
        let pos = le32(data, if unicode { 0x1c } else { 0x10 });
        self.handle_string(et, "LocalBasePath", pos, pos, unicode);
    }

    /// Extract the common network relative link. Returns false if it is truncated.
    ///
    /// (the start positions of the strings are missing the offset)
    fn network(&self, et: &mut ExifTool) -> bool {
        let data = self.data;
        let off = le32(data, 0x14);
        if off == 0 || off + 0x14 > data.len() as i64 {
            return true;
        }
        let size = get32u(data, off);
        if off + size > data.len() as i64 {
            return false;
        }
        // position of a string, or of the Unicode version if there is one
        let find = |pos: i64, unicode_pos: i64| {
            let p = get32u(data, off + pos);
            if p > 0x14 && size >= unicode_pos + 4 { (get32u(data, off + unicode_pos), true) } else { (p, false) }
        };
        let (pos, unicode) = find(0x08, 0x14);
        self.handle_string(et, "NetName", off + pos, pos, unicode);
        let flags = get32u(data, off + 0x04);
        if flags & 0x01 != 0 {
            let (pos, unicode) = find(0x0c, 0x18);
            self.handle_string(et, "DeviceName", off + pos, pos, unicode);
        }
        if flags & 0x02 != 0 {
            self.handle(et, "NetProviderType", get32u(data, off + 0x10), off + 0x10, 4);
        }
        true
    }

    /// Extract the end of the path from the position at `pos`.
    fn suffix(&self, et: &mut ExifTool, tag: &str, pos: usize, unicode: bool) {
        let off = le32(self.data, pos);
        if off == 0 {
            return;
        }
        if let Some(val) = get_string(self.data, off, unicode) {
            let size = val.len() as i64 + 1;
            self.handle(et, tag, val, off, size);
        }
    }
}

/// Process link information data.
///
/// @perl Image::ExifTool::LNK::ProcessLinkInfo
fn process_link_info(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data().clone();
    if data.len() < 0x24 {
        return 0;
    }
    let header_len = le32(&data, 4);
    let flags = le32(&data, 8); // link info flags
    et.verbose_dir("LinkInfo", None, Some(data.len() as i64));
    let link = LinkInfo { data: &data, data_pos: dir.data_pos, table };
    if flags & 0x01 != 0 {
        link.volume(et, header_len);
    }
    if flags & 0x02 != 0 && !link.network(et) {
        return 0;
    }
    link.suffix(et, "CommonPathSuffix", 0x18, false);
    if header_len >= 0x24 {
        link.suffix(et, "CommonPathSuffixUnicode", 0x20, true);
    }
    1
}

/// Extract information from a INI-format file.
///
/// @perl Image::ExifTool::LNK::ProcessINI
fn process_ini(et: &mut ExifTool, raf: &Raf) -> i64 {
    let table = table("LNK::INI");
    while let Some(line) = raf.read_line_sep(b"\r\n") {
        if let Some(c) = rx!(r"^\[(.*?)\]").captures(&line) {
            et.vprint(0, [&c[1], b" section:\n"].concat());
        } else if let Some(c) = rx!(r"^\s*(\w+)=(.*)\x0d\x0a$").captures(&line) {
            et.handle_tag_with(table, c.pstr(1), c.pstr(2), Parms { make_tag_info: 1, ..Parms::default() });
        }
    }
    1
}

/// Extract information from a MS Shell Link (Windows shortcut) file.
///
/// @perl Image::ExifTool::LNK::ProcessLNK
fn process_lnk(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // read LNK file header
    let Some(mut head) = raf.read_exact(0x4c) else { return 0 };
    if !rx!(r"^.{4}\x01\x14\x02\0{5}\xc0\0{6}\x46"; "s").is_match(&head) {
        // check for INI-format LNK file (eg. .URL file)
        // (because of a mistake, this only checks the first two characters)
        if !rx!(r"^\[[InternetShortcut\][\x0d\x0a]").is_match(&head) || !raf.seek(0, 0) {
            return 0;
        }
        et.set_file_type_to(Some("URL"), Some("application/x-mswinurl"), None);
        return process_ini(et, &raf);
    }
    let len = le32(&head, 0);
    if len < 0x4c {
        return 0;
    }
    if len > 0x4c {
        let Some(more) = raf.read_exact(len - 0x4c) else { return 0 };
        head = [&head[..], &more[..]].concat().into();
    }
    et.set_file_type();
    set_order(Order::Little);

    let table = table("LNK::Main");
    let mut dir = DirInfo { data_pos: Some(0), dir_start: None, ..DirInfo::from_data(head.clone()) };
    et.process_directory(&mut dir, table);

    let flags = le32(&head, 0x14);
    if read_id_list(et, &raf, flags, table).is_some()
        && read_link_info(et, &raf, flags, table).is_some()
        && read_strings(et, &raf, flags, table).is_some()
    {
        read_extra_data(et, &raf, table);
        check_overlay(et, &raf);
    }
    1
}

/// Read link target ID list. Like the following functions, this returns `None` if the rest
/// of the file can't be read.
fn read_id_list(et: &mut ExifTool, raf: &Raf, flags: i64, table: Table) -> Option<()> {
    if flags & 0x01 == 0 {
        return Some(());
    }
    let Some(head) = raf.read_exact(2) else {
        et.warn("Missing target ID list");
        return None;
    };
    let mut len = le16(&head, 0);
    let data = raf.read(len);
    if data.len() as i64 != len {
        et.warn("Truncated target ID list");
        len = data.len() as i64;
    }
    let parms = Parms { data_pos: Some(raf.tell() - len), ..Parms::first(&data, Some(len)) };
    et.handle_tag_with(table, 0x10000, Sv::Undef, parms);
    Some(())
}

/// Read link information.
fn read_link_info(et: &mut ExifTool, raf: &Raf, flags: i64, table: Table) -> Option<()> {
    if flags & 0x02 == 0 {
        return Some(());
    }
    let Some(head) = raf.read_exact(4) else {
        et.warn("Missing link information");
        return None;
    };
    let mut len = le32(&head, 0);
    if len < 4 {
        et.warn("Invalid link information");
        return None;
    }
    let rest = raf.read(len - 4);
    if rest.len() as i64 != len - 4 {
        et.warn("Truncated link information");
        len = rest.len() as i64; // (this doesn't include the first 4 bytes)
    }
    let data = [&head[..], &rest[..]].concat().into();
    let parms = Parms { data_pos: Some(raf.tell() - len), ..Parms::first(&data, Some(len)) };
    et.handle_tag_with(table, 0x20000, Sv::Undef, parms);
    Some(())
}

/// Read string data.
fn read_strings(et: &mut ExifTool, raf: &Raf, flags: i64, table: Table) -> Option<()> {
    let names = ["Description", "RelativePath", "WorkingDirectory", "CommandLineArguments", "IconFileName"];
    let is_unicode = flags & 0x80 != 0;
    // characters are 2 bytes if Unicode flag is set
    let width = if is_unicode { 2 } else { 1 };
    for (i, name) in names.into_iter().enumerate() {
        let mask = 0x04 << i;
        if flags & mask == 0 {
            continue;
        }
        let Some(head) = raf.read_exact(2) else {
            et.warn(format!("Invalid {name} string"));
            return None;
        };
        let pos = raf.tell();
        let mut len = le16(&head, 0);
        if len == 0 {
            continue;
        }
        // Windows doesn't follow their own specification and limits the length
        // for most of these strings (ref 3)
        let limit = i != 3 && len >= 260;
        if limit && len > 260 {
            len = 260;
            et.warn("LNK string data overrun! Possible security issue");
        }
        len *= width;
        let mut data = raf.read(len);
        if data.is_empty() {
            et.warn(format!("Truncated {name} string"));
            return None;
        }
        // remove last character if string is at length limit (Windows treats this as a null)
        if limit {
            len -= width;
            data = data.substr(0, len);
        }
        let val = if is_unicode { et.decode(&data, "UTF16").into() } else { Sv::Undef };
        let parms = Parms { data_pos: Some(pos), ..Parms::first(&data, Some(len)) };
        et.handle_tag_with(table, 0x30000 | mask, val, parms);
    }
    Some(())
}

/// Read extra data.
fn read_extra_data(et: &mut ExifTool, raf: &Raf, table: Table) {
    while let Some(head) = raf.read_exact(4) {
        let len = le32(&head, 0) - 4;
        if len < 0 {
            break;
        }
        let Some(rest) = raf.read_exact(len) else {
            et.warn("Truncated extra data");
            break;
        };
        if len <= 4 {
            continue;
        }
        let data: PStr = [&head[..], &rest[..]].concat().into();
        let tag = le32(&data, 4);
        let has_sub_dir = |info: &TagRef| info.is_sub_dir();
        let info = table.info(tag).filter(has_sub_dir).or_else(|| table.info(0xa000_0000_i64));
        let parms = Parms {
            data_pt: Some(data),
            data_pos: Some(raf.tell() - len - 4),
            tag_info: info,
            ..Parms::default()
        };
        et.handle_tag_with(table, TagId::Int(tag), Sv::Undef, parms);
    }
}

/// Check for an overlay.
fn check_overlay(et: &mut ExifTool, raf: &Raf) {
    let pos = raf.tell();
    let mut len = 0;
    let mut bad = false;
    loop {
        let data = raf.read(65536);
        if data.is_empty() {
            break;
        }
        len += data.len();
        bad = bad || data.iter().any(|&b| b != 0);
    }
    if bad {
        et.warn(format!("Unknown {len}-byte overlay at offset 0x{pos:x}"));
    } else if len != 0 {
        et.warn(format!("{len} bytes of null padding at end of file"));
    }
}

crate::subs! { "Image::ExifTool::LNK" =>
    Process ProcessLNK = process_lnk;
    Process ProcessItemID = process_item_id;
    Process ProcessURI = process_uri;
    Process ProcessLinkInfo = process_link_info;
    Val DOSTime = |_, a| dos_time(a.first().unwrap_or(&Sv::Undef)).into();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings() {
        assert_eq!(get_string(b"abc\0def", 1, false), Some("bc".into()));
        assert_eq!(get_string(b"abc\0def", 4, false), Some("def".into()));
        assert_eq!(get_string(b"a\0b\0\0\0", 0, true), Some(b"a\0b\0".into()));
        assert_eq!(get_string(b"a\0b\0\0", 0, true), Some(b"a\0b\0\0".into()));
        assert_eq!(get_string(b"abc", 3, false), None);
    }

    #[test]
    fn dates() {
        // perl -MImage::ExifTool::LNK -e 'print Image::ExifTool::LNK::DOSTime(0x5b2d3a6f)'
        assert_eq!(dos_time(&0x5b2d_3a6f.into()), "2009:03:15 11:25:26");
        assert_eq!(dos_time(&"abc".into()), "1980:00:00 00:00:00");
    }
}
