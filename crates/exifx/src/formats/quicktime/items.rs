// SPDX-License-Identifier: GPL-3.0-or-later
//! Items of HEIC and AVIF files: where they are, what they contain, and which properties
//! belong to them.
//!
//! The boxes with this information may come in any order. It is collected in `items` of the
//! [`State`](super::State), and [`handle_item_info`] extracts the metadata when the 'meta'
//! box has been read.

use super::convert::{get_string, get_var_int};
use crate::engine::binary::{be16, be32, get16u, get32u, get8u};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::zlib::{inflate, Wrap};
use crate::perl::{num, warn, CodeRef, PStr, Sv};
use crate::{pdata, psprintf, rx};
use std::collections::{BTreeMap, BTreeSet};

/// Items by their ID, in numerical order.
pub type Items = BTreeMap<i64, Item>;

/// ID of an item for which none was read (an undefined value in Perl).
pub const NO_ID: i64 = -1;

/// Information about an item (`$$et{ItemInfo}{$id}`).
#[derive(Clone, Debug, Default)]
pub struct Item {
    // from the 'iloc' box:
    /// `ConstructionMethod`: offset type: 0=file, 1=idat, 2=item
    pub construction: Option<i64>,
    /// `DataReferenceIndex`: 0 for "this file", otherwise index in dref box
    pub data_ref: i64,
    /// `BaseOffset`: base for file offsets
    pub base_offset: Option<i64>,
    /// `Extents`: where the data is in the file
    pub extents: Vec<Extent>,

    // from the 'infe' box:
    /// `ProtectionIndex`: index if item is protected (0 for unprotected)
    pub protection: i64,
    /// `Type`: four-character code
    pub kind: PStr,
    pub name: PStr,
    /// `ContentType`: mime type of item
    pub content_type: PStr,
    /// `ContentEncoding`
    pub encoding: PStr,
    /// `URI` of a 'uri '-type item
    pub uri: PStr,

    // from the 'ipma' box:
    /// `Association`: list of associated properties in the ipco container
    pub association: Option<Vec<i64>>,
    /// `Essential`: list of "essential" flags for the associated properties
    pub essential: Vec<bool>,

    // from the 'cdsc' box:
    /// `RefersTo`: IDs of the items that this one describes
    pub refers_to: BTreeSet<i64>,

    /// `DocNum`: exiftool document number for this item (0 if it has none)
    pub doc_num: i64,
}

/// Part of the data of an item.
#[derive(Clone, Debug, Default)]
pub struct Extent {
    /// `extent_index` (`None` if the version of the box doesn't have it)
    pub index: Option<i64>,
    /// `extent_offset`
    pub offset: Option<i64>,
    /// `extent_length`
    pub length: i64,
    /// Size in bytes of the word containing the length
    pub len_size: i64,
    /// Position of this word in the data of the 'iloc' box
    pub len_pos: i64,
}

impl Extent {
    /// Position in the file. (An offset that couldn't be read is taken as 0, with a warning of Perl.)
    pub fn pos(&self, base: i64) -> i64 {
        if self.offset.is_none() {
            num::warn_undef("addition (+)");
        }
        self.offset.unwrap_or(0).wrapping_add(base)
    }
}

/// The warning of Perl when the IDs of the items are sorted and one of them is undefined.
pub fn warn_unsorted(items: &Items) {
    if items.len() > 1 && items.contains_key(&NO_ID) {
        num::numify_warn(&"".into(), "sort");
    }
}

/// An item ID in a message.
fn id_text(id: i64) -> String {
    if id == NO_ID { String::new() } else { id.to_string() }
}

fn item(et: &mut ExifTool, id: i64) -> &mut Item {
    et.qt.items.get_or_insert_default().entry(id).or_default()
}

// ---- boxes with information about the items -------------------------------------------

/// Parse item location (iloc) box (ref ISO 14496-12:2015 pg.79). Stops at the first problem.
///
/// (See also `handle_iloc` for writing.)
///
/// @perl Image::ExifTool::QuickTime::ParseItemLocation
pub fn parse_item_location(et: &mut ExifTool, val: &PStr) -> Option<()> {
    let verbose = !et.flag("IsWriting") && et.verbose() != 0;
    et.qt.items.get_or_insert_default();
    let len = val.len() as i64;
    let need = |pos: i64| (pos <= len).then_some(());
    need(8)?;
    let ver = get8u(val, 0);
    let siz = get16u(val, 4);
    let (noff, nlen, nbas, nind) = (siz >> 12, siz >> 8 & 0x0f, siz >> 4 & 0x0f, siz & 0x0f);
    let indent = et.indent.clone();
    et.vprint(1, format!("{indent}  Byte sizes: base={nbas}, offset={noff}, len={nlen}, idx={nind}\n"));
    let (num, mut pos) = if ver < 2 {
        (get16u(val, 6), 8)
    } else {
        need(10)?;
        (get32u(val, 6), 10)
    };
    let has_index = ver == 1 || ver == 2;
    let mut index = None;
    for _ in 0..num {
        let id = if ver < 2 {
            need(pos + 2)?;
            pos += 2;
            get16u(val, pos - 2)
        } else {
            need(pos + 4)?;
            pos += 4;
            get32u(val, pos - 4)
        };
        if has_index {
            need(pos + 2)?;
            item(et, id).construction = Some(get16u(val, pos) & 0x0f);
            pos += 2;
        }
        need(pos + 2)?;
        item(et, id).data_ref = get16u(val, pos);
        pos += 2;
        let base = get_var_int(val, &mut pos, nbas, 0);
        item(et, id).base_offset = base;
        need(pos + 2)?;
        let count = get16u(val, pos);
        pos += 2;
        let mut extents = Vec::new();
        for _ in 0..count {
            if has_index {
                index = get_var_int(val, &mut pos, nind, 1);
            }
            let offset = get_var_int(val, &mut pos, noff, 0);
            let length = get_var_int(val, &mut pos, nlen, 0)?;
            if verbose {
                let method = item(et, id).construction.map_or(String::new(), |m| m.to_string());
                let idx = index.map_or(String::new(), |i| format!(" idx=0x{i:x}"));
                if base.is_none() {
                    warn("Use of uninitialized value in sprintf\n");
                }
                if offset.is_none() {
                    warn("Use of uninitialized value $extent_offset in sprintf\n");
                }
                let (base, offset) = (base.unwrap_or(0), offset.unwrap_or(0));
                let place = format!("base=0x{base:x} offset=0x{offset:x} len=0x{length:x}{idx}");
                et.vprint(1, format!("{indent}  Item {id}: const_meth={method} {place}\n"));
            }
            extents.push(Extent { index, offset, length, len_size: nlen, len_pos: pos - nlen });
            if nlen == 0 {
                break; // can only be 1 item with the full extent
            }
        }
        // save item location information keyed on 1-based item ID:
        item(et, id).extents = extents;
    }
    Some(())
}

/// Item IDs in a box of references: the ID of the item, the number of items that it refers
/// to, and their IDs. `None` if the box is too short.
pub fn item_reference(val: &[u8], long: bool) -> Option<(i64, i64, Vec<i64>)> {
    if long {
        let to = val.get(6..)?.as_chunks::<4>().0.iter().map(|b| be32(b, 0)).collect();
        (val.len() >= 10).then(|| (be32(val, 0), be16(val, 4), to))
    } else {
        let to = val.get(4..)?.as_chunks::<2>().0.iter().map(|b| be16(b, 0)).collect();
        (val.len() >= 6).then(|| (be16(val, 0), be16(val, 2), to))
    }
}

/// Parse content describes entry (cdsc) box.
///
/// @perl Image::ExifTool::QuickTime::ParseContentDescribes
pub fn parse_content_describes(et: &mut ExifTool, val: &PStr) {
    let Some((id, count, mut to)) = item_reference(val, et.flag("ItemRefVersion")) else { return };
    let found = to.len() as i64;
    if count > found {
        let msg = "Missing values in ContentDescribes box";
        if et.flag("IsWriting") {
            et.error(msg);
        } else {
            et.warn(msg);
        }
    } else if count < found {
        et.warn_minor("Ignored extra values in ContentDescribes box", 1);
        // (this was meant to shorten the list, but it is replaced by the number of items)
        to = vec![count];
    }
    // add all referenced item ID's to a "RefersTo" lookup
    if !to.is_empty() {
        item(et, id).refers_to.extend(to);
    }
}

/// Parse item information entry (infe) box (ref ISO 14496-12:2015 pg.82).
///
/// @perl Image::ExifTool::QuickTime::ParseItemInfoEntry
pub fn parse_item_info_entry(et: &mut ExifTool, val: &PStr) -> Option<()> {
    let verbose = if et.flag("IsWriting") { 0 } else { et.verbose() };
    et.qt.items.get_or_insert_default();
    let len = val.len() as i64;
    if len < 8 {
        return None;
    }
    let ver = get8u(val, 0);
    let mut pos = 4;
    let mut id = NO_ID;
    if ver == 0 || ver == 1 {
        id = get16u(val, pos);
        let protection = get16u(val, pos + 2);
        pos += 4;
        let [name, content_type, encoding] = std::array::from_fn(|_| get_string(val, &mut pos));
        let item = item(et, id);
        item.protection = protection;
        item.name = name;
        item.content_type = content_type;
        item.encoding = encoding;
    } else {
        if ver == 2 {
            id = get16u(val, pos);
            pos += 2;
        } else if ver == 3 {
            id = get32u(val, pos);
            pos += 4;
        }
        if pos + 6 > len {
            return None;
        }
        let item = item(et, id);
        item.protection = get16u(val, pos);
        item.kind = val.substr(pos + 2, 4);
        pos += 6;
        item.name = get_string(val, &mut pos);
        if item.kind == "mime" {
            item.content_type = get_string(val, &mut pos);
            item.encoding = get_string(val, &mut pos);
        } else if item.kind == "uri " {
            item.uri = get_string(val, &mut pos);
        }
    }
    let primary = et.int("PrimaryItem");
    if verbose > 1 {
        let text = |s: &PStr| if s.truthy() { s.clone() } else { PStr::EMPTY };
        let item = item(et, id);
        let (kind, name, mime) = (text(&item.kind), text(&item.name), text(&item.content_type));
        let primary = if primary != 0 && primary == id { " (PrimaryItem)" } else { "" };
        let start = format!("{}  Item {}: Type=", et.indent, id_text(id));
        et.vprint(1, psprintf!("%s%s Name=%s ContentType=%s%s\n", start, kind, name, mime, primary));
    }
    // (entries of an unknown version have no ID, and the messages of Perl about this are shown)
    if !et.get("LastItemID").is_defined() {
        num::warn_undef("numeric gt (>)");
    }
    if id == NO_ID {
        num::warn_undef_var("$id", "numeric gt (>)");
    }
    if id.max(0) <= et.int("LastItemID") {
        et.warn("Item info entries are out of order");
    }
    et.set("LastItemID", if id == NO_ID { Sv::Undef } else { Sv::Int(id) });
    Some(())
}

/// Parse item property association (ipma) box
/// (ref <https://github.com/gpac/gpac/blob/master/src/isomedia/iff.c>).
///
/// @perl Image::ExifTool::QuickTime::ParseItemPropAssoc
pub fn parse_item_prop_assoc(et: &mut ExifTool, val: &PStr) -> Option<()> {
    let verbose = if et.flag("IsWriting") { 0 } else { et.verbose() };
    et.qt.items.get_or_insert_default();
    let len = val.len() as i64;
    let need = |pos: i64| (pos <= len).then_some(());
    need(8)?;
    let ver = get8u(val, 0);
    let flags = get32u(val, 0);
    let mut pos = 8;
    let mut last_id = -1;
    for _ in 0..get32u(val, 4) {
        let id = if ver == 0 {
            need(pos + 3)?;
            pos += 2;
            get16u(val, pos - 2)
        } else {
            need(pos + 5)?;
            pos += 4;
            get32u(val, pos - 4)
        };
        let n = get8u(val, pos);
        pos += 1;
        // (the high bit tells if a property is essential)
        let (size, mask) = if flags & 0x01 != 0 { (2, 0x7fff) } else { (1, 0x7f) };
        need(pos + n * size)?;
        let props = (0..n).map(|j| if size == 2 { get16u(val, pos + j * 2) } else { get8u(val, pos + j) });
        let (association, essential): (Vec<i64>, Vec<bool>) = props.map(|p| (p & mask, p > mask)).unzip();
        pos += n * size;
        if verbose > 1 {
            let list: Vec<String> = association.iter().map(i64::to_string).collect();
            et.vprint(1, format!("{}  Item {id} properties: {}\n", et.indent, list.join(" ")));
        }
        let item = item(et, id);
        item.association = Some(association);
        item.essential = essential;
        // (according to ISO/IEC 23008-12, these entries must be sorted by item ID)
        if id <= last_id {
            et.warn("Item property association entries are out of order");
        }
        last_id = id;
    }
    Some(())
}

/// Parse alternatives (altr) box for verbose output.
///
/// @perl Image::ExifTool::QuickTime::ParseAlternatives
pub fn parse_alternatives(et: &mut ExifTool, val: &PStr) {
    if et.verbose() == 0 || val.len() <= 12 {
        return;
    }
    let num = get32u(val, 8);
    if 12 + 4 * num > val.len() as i64 {
        return;
    }
    let id = get32u(val, 4);
    let alt: Vec<String> = (0..num).map(|i| get32u(val, 12 + 4 * i).to_string()).collect();
    et.vprint(1, format!("{}  Group {id} alternatives: {}\n", et.indent, alt.join(" ")));
}

// ---- processing the items ---------------------------------------------------------------

/// Process item information now: extract the metadata of all items, then the properties.
///
/// @perl Image::ExifTool::QuickTime::HandleItemInfo
pub fn handle_item_info(et: &mut ExifTool) {
    // extract information from EXIF/XMP metadata items
    let ids: Option<Vec<i64>> = et.qt.items.as_ref().map(|items| items.keys().copied().collect());
    if let (Some(ids), Some(raf)) = (ids, et.raf.clone()) {
        et.path.push("ItemInformation".into());
        let cur_pos = raf.tell();
        et.verbose_dir("Processing items from ItemInformation", Some(ids.len() as i64), None);
        et.qt.items.iter().for_each(warn_unsorted);
        for id in ids {
            let Some(item) = et.qt.items.as_ref().and_then(|m| m.get(&id)).cloned() else { continue };
            process_item(et, &raf, id, &item);
        }
        if !raf.seek(cur_pos, 0) {
            et.warn("Seek error"); // seek back to original position
        }
        et.path.pop();
    }
    // process the item properties now that we should know their associations and document numbers
    if let Some((mut dir, table, proc)) = et.qt.item_properties.take() {
        et.qt.is_item_property = true; // set item property flag
        et.process_directory_with(&mut dir, table, proc.as_ref());
        et.qt.is_item_property = false;
        et.doc_num = Sv::Undef;
    }
    et.qt.items = None;
    et.qt.media_data = None;
}

/// Read data of an item, up to a maximum length. Also gives the total length of the extents.
/// The data is `None` if nothing was read.
///
/// (If there is an error, the last part that could be read may be repeated at the end.)
fn read_extents(raf: &Raf, extents: &[Extent], base: i64, max: Option<i64>) -> (Option<PStr>, i64) {
    let mut val = Vec::new();
    let mut buff: Option<PStr> = None;
    let mut len: i64 = 0;
    for e in extents {
        let mut n = e.length;
        if let Some(max) = max {
            if len >= max || n == 0 {
                len = len.saturating_add(n);
                continue;
            }
            n = n.min(max - len);
        }
        if let Some(b) = &buff {
            val.extend_from_slice(b);
        }
        if !raf.seek(e.pos(base), 0) {
            break;
        }
        let part = raf.read(n);
        let done = part.is_empty();
        buff = Some(part);
        if done {
            break;
        }
        len = len.saturating_add(e.length);
    }
    let data = buff.map(|b| if val.is_empty() { b } else { [&val[..], &b].concat().into() });
    (data, len)
}

/// How to process the metadata of an item.
struct Contents {
    table: Table,
    proc: Option<CodeRef>,
    /// Start of the directory in the data
    start: i64,
    /// The data starts with a JPEG segment instead of the EXIF header
    /// (see https://source.android.com/docs/core/camera/heif)
    jpeg: bool,
}

fn process_item(et: &mut ExifTool, raf: &Raf, id: i64, item: &Item) {
    let verbose = et.verbose();
    let indent = et.indent.clone();
    let Some(kind) = [&item.content_type, &item.kind].into_iter().find(|s| s.truthy()) else { return };
    if verbose != 0 {
        // add up total length of this item for the verbose output
        let len = item.extents.iter().fold(0i64, |n, e| n.saturating_add(e.length));
        let enc = if item.encoding.truthy() { psprintf!(", %s encoded", &item.encoding) } else { PStr::EMPTY };
        et.vprint(0, psprintf!("%sItem %s) '%s' (%d bytes%s)\n", &indent, id_text(id), kind, len, enc));
    }
    // get ExifTool name for this item
    let name = match &kind[..] {
        b"Exif" => "EXIF",
        b"application/rdf+xml" => "XMP",
        b"jpeg" => "PreviewImage",
        b"uri " => "PLIST",
        _ => "",
    };
    let not_extracted = |et: &mut ExifTool, why: &PStr| {
        if verbose > 2 {
            et.vprint(0, psprintf!("%s    [not extracted]  (%s)\n", &indent, why));
        }
    };
    if let Some(why) = extraction_problem(et, item, kind, !name.is_empty()) {
        return not_extracted(et, &why);
    }
    let offset = if item.construction.unwrap_or(0) != 0 { et.qt.media_data.map_or(0, |m| m.0) } else { 0 };
    let base = item.base_offset.unwrap_or(0).wrapping_add(offset);
    let first_pos = || item.extents.first().map_or(base, |e| e.pos(base));
    if verbose > 2 {
        // do verbose hex dump
        let max = if verbose > 3 { 2048 } else { 96 };
        if let (Some(buff), len) = read_extents(raf, &item.extents, base, Some(max)) {
            et.verbose_dump(&buff, DumpOpts { data_pos: first_pos(), ..DumpOpts::default() });
            let snip = len - buff.len() as i64;
            if snip != 0 {
                et.vprint(0, format!("{indent}    [snip {snip} bytes]\n"));
            }
        }
    }
    // do hash of AVIF "av01" and HEIC image data
    if et.image_hash.is_some() && pdata!("QuickTime.pm/isImageData").contains(kind) {
        let kind = kind.to_text(); // (these are all ASCII)
        let mut tot = 0;
        for e in &item.extents {
            if !raf.seek(e.pos(base), 0) {
                et.warn(format!("Seek error in {kind} image data"));
                break;
            }
            tot += et.image_data_hash(raf, Some(e.length), Some(&format!("{kind} image")), true);
        }
        if tot != 0 {
            et.vprint(0, format!("{indent}(ImageDataHash: {tot} bytes of {kind} data)\n"));
        }
    }
    if name.is_empty() {
        return;
    }
    // assemble the data for this item
    let Some(mut buff) = read_extents(raf, &item.extents, base, None).0.filter(|b| !b.is_empty()) else {
        return; // ignore empty directories
    };
    if item.encoding.truthy() {
        match inflate(&buff, Wrap::Zlib) {
            Some(data) => {
                buff = data.into();
                let id = id_text(id);
                et.vprint(0, psprintf!("%sInflated Item %s) '%s' (%d bytes)\n", &indent, id, kind, buff.len()));
                et.verbose_dump(&buff, DumpOpts::default());
            }
            None => {
                let why = PStr::from(format!("Error inflating {name} metadata"));
                et.warn(&why);
                return not_extracted(et, &why);
            }
        }
    }
    let pos = first_pos();
    let contents = match name {
        "EXIF" if buff.len() >= 4 => match exif_contents(et, &buff, pos) {
            Some(c) => c,
            None => return,
        },
        "PreviewImage" => {
            et.found_tag(preview_name(&buff), buff);
            return;
        }
        // extract PLIST information from 'uri ' if available
        "PLIST" if !buff.starts_with(b"bplist00") => return,
        "PLIST" => Contents { table: table("PLIST::Main"), proc: None, start: 0, jpeg: false },
        _ => Contents { table: table("XMP::Main"), proc: None, start: 0, jpeg: false },
    };
    let len = buff.len() as i64;
    let mut dir = DirInfo {
        data_pt: Some(buff),
        data_len: Some(len),
        dir_start: Some(contents.start),
        dir_len: Some(len - contents.start),
        data_pos: Some(pos),
        base: Some(pos + contents.start), // (needed for HtmlDump and IsOffset tags in binary data)
        ..DirInfo::default()
    };
    if contents.jpeg {
        dir.set("XiaomiMess", 1);
    }
    // handle processing of metadata for sub-documents
    let primary = et.get("PrimaryItem").defined().map(|v| v.to_int());
    if let (Some(primary), Some(&lowest)) = (primary, item.refers_to.first()) {
        if !item.refers_to.contains(&primary) {
            // set document number if this doesn't refer to the primary document
            et.next_doc();
            // associate this document number with the lowest item index
            self::item(et, lowest).doc_num = et.doc_count;
        }
    }
    let old_base = et.base;
    et.base += pos;
    et.process_directory_with(&mut dir, contents.table, contents.proc.as_ref());
    et.base = old_base;
    et.doc_num = Sv::Undef;
}

/// Tell why the data of an item can't be used, and issue a warning if it is `needed`.
fn extraction_problem(et: &mut ExifTool, item: &Item, kind: &PStr, needed: bool) -> Option<PStr> {
    let mut problem = None;
    if item.encoding.truthy() && item.encoding != "deflate" {
        // (other possible values are 'gzip' and 'compress', but I don't have samples of these)
        problem = Some(psprintf!("Can't currently decode %s encoded %s metadata", &item.encoding, kind));
    }
    if item.protection != 0 {
        problem = Some(psprintf!("Can't currently decode protected %s metadata", kind));
    }
    // Note: In HEIC's, these seem to indicate data in 'idat' instead of 'mdat'
    let method = item.construction.unwrap_or(0);
    if method > 1 {
        problem = Some(psprintf!("Can't currently extract %s with construction method %d", kind, method));
    }
    if method == 1 && et.qt.media_data.is_none() {
        problem = Some(psprintf!("No 'idat' for %s object with construction method 1", kind));
    }
    if let Some(p) = problem.as_ref().filter(|_| needed) {
        et.warn(p);
    }
    if item.data_ref != 0 {
        problem = Some("Not this file".into()); // (can only extract from "this file")
    }
    if item.extents.is_empty() && problem.is_none() {
        let p = psprintf!("No Extents for %s item", kind);
        if needed {
            et.warn(&p);
        }
        problem = Some(p);
    }
    problem
}

/// Find the start of the TIFF data in an EXIF item. `None` if it can't be processed.
fn exif_contents(et: &mut ExifTool, buff: &PStr, pos: i64) -> Option<Contents> {
    let mut start = 0;
    let mut jpeg = false;
    if buff.starts_with(b"MM\0\x2a") || buff.starts_with(b"II\x2a\0") {
        et.warn("Missing Exif header");
    } else if buff.starts_with(b"Exif\0\0") {
        // (haven't seen this yet, but it is just a matter of time
        //  until someone screws it up like this)
        et.warn("Missing Exif header size");
        start = 6;
    } else if buff.len() > 4 {
        let n = be32(buff, 0);
        start = 4 + n; // skip "Exif\0\0" header if it exists
        if start > buff.len() as i64 {
            et.warn("Invalid EXIF header");
            return None;
        }
        if n == 10 && buff[4..].starts_with(b"\xff\xe1") {
            jpeg = true;
            start = 4; // start of JPEG-like data
        }
        if et.is_dump() {
            et.hdump(pos, 4, "Exif header length", Some(&format!("Value: {n}")), 0, None);
            if n != 0 && !jpeg {
                et.hdump(pos + 4, start - 4, "Exif header", None, 0, None);
            }
        }
    }
    let proc = if jpeg { "Image::ExifTool::ProcessJPEG" } else { "Image::ExifTool::ProcessTIFF" };
    // (the table isn't necessary for ProcessJPEG)
    Some(Contents { table: table("Exif::Main"), proc: Some(find_code(proc)), start, jpeg })
}

/// Name of the tag for a JPEG image.
fn preview_name(buff: &PStr) -> &'static str {
    // take a quick stab at determining the size of the image
    // (based on JPEG previews found in Fuji X-H2S HIF images)
    let Some(c) = rx!(r"^\xff\xc0\0\x11.(.{4})"; "s").captures(buff.get(556..).unwrap_or(&[])) else {
        return "PreviewImage";
    };
    let (h, w) = (be16(&c[1], 0), be16(&c[1], 2));
    // (not sure if $h is ever the long dimension, but test it just in case)
    if w == 160 || h == 160 {
        "ThumbnailImage"
    } else if w == 1920 || h == 1920 {
        "OtherImage" // (large preview)
    } else {
        "PreviewImage" // (PreviewImage is 640x480)
    }
}
