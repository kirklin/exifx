// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Torrent.pm`: BitTorrent files, which contain a dictionary in the "bencode"
//! format. Items of lists are extracted as separate tags with an index in their name.

use crate::engine::charset::is_utf8;
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_tag_table, table, Table};
use crate::engine::tag::{TagInfo, TagRef};
use crate::engine::ExifTool;
use crate::perl::{num, Hv, PStr, Sv};
use crate::rx;
use std::collections::VecDeque;

/// Read this many bytes at once.
const CHUNK: i64 = 65536;
/// Longer strings are skipped.
const MAX_STRING: f64 = 10_000_000.0;
/// Nested deeper than this, a file is considered to be damaged. (ExifTool has no limit.)
const MAX_DEPTH: usize = 200;

/// Reader for bencoded values.
struct Reader<'a> {
    raf: &'a Raf,
    data: Vec<u8>,
    /// Position in the data (`pos($$dataPt)`), or `None` after something unexpected.
    pos: Option<usize>,
    /// `BencodeEOF`: the end of the file was reached.
    eof: bool,
    /// `BencodeError`
    error: Option<&'static str>,
    depth: usize,
}

impl Reader<'_> {
    /// Read 64kB more data into buffer.
    ///
    /// @perl Image::ExifTool::Torrent::ReadMore
    fn read_more(&mut self, pos: usize) {
        let more = self.raf.read(CHUNK);
        if more.len() as i64 != CHUNK {
            self.eof = true;
        }
        if !more.is_empty() {
            self.data.drain(..pos);
            self.data.extend_from_slice(&more);
            self.pos = Some(0);
        }
    }

    /// Read a bencoded value: a hash, a list, a string, or a reference to binary data. `None`
    /// is returned at the end of a list, a dictionary or the data, or if there is an error.
    ///
    /// @perl Image::ExifTool::Torrent::ReadBencode
    fn read(&mut self, et: &mut ExifTool) -> Option<Sv> {
        // read more if necessary (keep a minimum of 64 bytes in the buffer)
        let pos = self.pos?;
        if self.data.len() - pos < 64 && !self.eof {
            self.read_more(pos);
        }
        // read next token
        // (unless it is completely processed, nothing is read any more)
        let pos = self.pos.take()?;
        let token = *self.data.get(pos)?;
        let rest = &self.data[pos + 1..];
        match token {
            // integer
            b'i' => {
                let c = rx!(r"\G(-?\d+)e").captures(rest)?;
                let val = c.pstr(1);
                self.pos = Some(pos + 1 + c.end());
                Some(val.into())
            }
            // dictionary, list
            b'd' | b'l' => {
                self.pos = Some(pos + 1);
                if self.depth >= MAX_DEPTH {
                    self.pos = None;
                    self.error = Some("Bad format");
                    return None;
                }
                self.depth += 1;
                let val = if token == b'd' { self.read_dictionary(et) } else { self.read_list(et) };
                self.depth -= 1;
                Some(val)
            }
            // end of dictionary or list
            b'e' => {
                self.pos = Some(pos + 1);
                None
            }
            // byte string
            b'0'..=b'9' if rest.iter().find(|b| !b.is_ascii_digit()) == Some(&b':') => {
                let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
                let len = PStr::copy_from(&self.data[pos..pos + 1 + digits]);
                self.read_string(et, &len, pos + digits + 2)
            }
            _ => {
                // (the position is still valid if this isn't a digit)
                self.pos = (!token.is_ascii_digit()).then_some(pos + 1);
                self.error = Some("Bad format");
                None
            }
        }
    }

    fn read_dictionary(&mut self, et: &mut ExifTool) -> Sv {
        let mut dict = Hv::new();
        while let Some(key) = self.read(et) {
            // the key must be a byte string
            let key = match key {
                Sv::Ref(r) => r.borrow().to_pstr(),
                Sv::Hash(_) | Sv::Array(_) => {
                    self.error = Some("Bad dictionary key");
                    break;
                }
                k => k.to_pstr(),
            };
            let Some(val) = self.read(et) else { break };
            dict.insert(key, val);
        }
        Sv::hash(dict)
    }

    fn read_list(&mut self, et: &mut ExifTool) -> Sv {
        let mut list = Vec::new();
        while let Some(val) = self.read(et) {
            list.push(val);
        }
        Sv::list(list)
    }

    /// Read a string that starts at a position. `len` is its length as written in the file.
    fn read_string(&mut self, et: &mut ExifTool, len: &PStr, pos: usize) -> Option<Sv> {
        self.pos = Some(pos);
        let size = num::parse_num(len);
        let more = num::sub(&size, &Sv::from(self.data.len() - pos));
        let val = if more.to_num() <= 0.0 {
            let end = pos + size.to_int() as usize;
            self.pos = Some(end);
            PStr::copy_from(self.data.get(pos..end)?)
        } else if more.to_num() > MAX_STRING {
            // just skip over really long values
            // (What remains in the buffer is not skipped, so this ends with an error. Numbers above
            // the largest position become negative, which goes back in the file.)
            if self.raf.seek(num::to_iv(&more), 1) {
                return Some(Sv::bin([b"(Binary data ", &len[..], b" bytes)"].concat()));
            }
            self.error = Some("Truncated byte string");
            return None;
        } else {
            // need to read more from file
            let Some(more) = self.raf.read_exact(more.to_int()) else {
                self.error = Some("Truncated byte string");
                return None;
            };
            let val = [&self.data[pos..], &more[..]].concat();
            self.data.clear();
            self.pos = Some(0);
            val.into()
        };
        // return as binary data unless it is a reasonable-length ASCII string
        let is_text = val.iter().all(|b| matches!(b, b'\t' | 0x20..=0x7e));
        Some(if val.len() > 256 || (!is_text && is_utf8(&val, false) < 0) {
            Sv::bin(val)
        } else if is_text {
            val.into()
        } else {
            et.decode(&val, "UTF8").into()
        })
    }
}

/// `ucfirst`
fn uc_first(s: &[u8]) -> Vec<u8> {
    let mut v = s.to_vec();
    if let Some(c) = v.first_mut() {
        c.make_ascii_uppercase();
    }
    v
}

/// Where the tags of a dictionary are stored.
#[derive(Clone)]
struct Target {
    table: Table,
    /// ID and name of the tag for the dictionary, if it is stored in the table of its parent.
    base: Option<(PStr, PStr)>,
}

/// Make a name for a tag that isn't in the table.
fn make_name(tag: &[u8], base: Option<&PStr>) -> PStr {
    // capitalize all words in tag name and remove illegal characters
    let first = uc_first(tag);
    let name = rx!(r"[^-_a-zA-Z0-9]+(.?)").replace_all(&first, |c| c[1].to_ascii_uppercase().into());
    let mut name = name.unwrap_or_else(|| first.into());
    if name.len() < 2 || !name[0].is_ascii_uppercase() {
        name = [b"Tag", &name[..]].concat().into();
    }
    // add base name if necessary
    base.map_or_else(|| name.clone(), |b| [&b[..], &name[..]].concat().into())
}

/// Make the name of a list item: indices replace each "1" in the name.
fn indexed_name(name: &[u8], index: &[i64]) -> PStr {
    let mut out: Vec<u8> = Vec::new();
    let mut used = 0;
    for &b in name {
        if b != b'1' {
            out.push(b);
            continue;
        }
        if let Some(i) = index.get(used).filter(|i| **i != 0) {
            out.extend(i.to_string().bytes());
        }
        used += 1;
    }
    // put remaining indices at end of tag name
    for i in index.iter().skip(used) {
        if out.last().is_some_and(u8::is_ascii_digit) {
            out.push(b'_');
        }
        out.extend(i.to_string().bytes());
    }
    out.into()
}

/// Extract tags from dictionary hash. `index` are the indices of the lists that contain it.
/// Returns the number of tags.
///
/// @perl Image::ExifTool::Torrent::ExtractTags
fn extract_tags(et: &mut ExifTool, dict: &Hv, target: &Target, index: &[i64]) -> i64 {
    let mut count = 0;
    let mut tags: Vec<&PStr> = dict.keys().collect();
    tags.sort();
    for tag in tags {
        count += extract_tag(et, tag, &dict[tag], target, index);
    }
    count
}

/// Extract one entry of a dictionary, or all items if it is a list.
fn extract_tag(et: &mut ExifTool, tag: &PStr, val: &Sv, target: &Target, index: &[i64]) -> i64 {
    let table = target.table;
    let mut count = 0;
    let mut index = index.to_vec();
    let mut item = None; // number of the list item
    let mut more: VecDeque<Sv> = VecDeque::from([val.clone()]);
    while let Some(mut val) = more.pop_front() {
        let mut id = match &target.base {
            Some((base, _)) => [&base[..], b"/", &tag[..]].concat().into(),
            None => tag.clone(),
        };
        if !table.contains(&id) {
            let name = make_name(tag, target.base.as_ref().map(|(_, name)| name));
            add_tag_to_table(table, &id, TagInfo::new(name.clone()), false);
            et.vprint(0, [b"  [adding ", &id[..], b" '", &name, b"']\n"].concat());
        }
        let Some(mut info) = et.get_tag_info(table, &id) else { continue };
        let items = val.as_list().map(|l| l.to_vec());
        if let Some(items) = items {
            if info.flag("JoinPath") {
                let names = items.iter().map(|v| if v.is_ref() { "(Binary data)".into() } else { v.to_pstr() });
                val = names.collect::<Vec<PStr>>().join(&b'/').into();
            } else {
                if items.is_empty() {
                    continue; // ignore empty arrays
                }
                more.extend(items);
                // continue expanding nested lists
                if more.front().is_some_and(Sv::is_array) {
                    continue;
                }
                val = more.pop_front().unwrap_or_default();
                if item.is_none() {
                    item = Some(0);
                    index.push(0);
                }
            }
        }
        if let (Some(i), Some(last)) = (&mut item, index.last_mut()) {
            *i += 1;
            *last = *i;
        }
        if !index.is_empty() {
            // add instance number(s) to tag ID
            let list = index.iter().map(i64::to_string).collect::<Vec<_>>().join("_");
            id = [&id[..], list.as_bytes()].concat().into();
            if !table.contains(&id) {
                add_tag_to_table(table, &id, renamed(&info, indexed_name(&info.name(), &index)), false);
            }
            let Some(i) = et.get_tag_info(table, &id) else { continue };
            info = i;
        }
        count += store(et, target, &id, &info, val, &index);
    }
    count
}

/// A copy of a tag definition with another name.
fn renamed(info: &TagRef, name: PStr) -> TagInfo {
    let copy = TagInfo::clone(info);
    copy.set("Name", name);
    copy
}

/// Store a value, or extract the tags of a dictionary. Returns the number of tags.
fn store(et: &mut ExifTool, target: &Target, id: &PStr, info: &TagRef, val: Sv, index: &[i64]) -> i64 {
    let Some(dict) = val.as_hash().map(|h| h.clone()) else {
        // handle this simple tag value
        et.handle_tag(target.table, id, val);
        return 1;
    };
    if et.options.struct_.truthy() && info.name() == "Info" {
        et.found_tag(info, val);
        return 1;
    }
    // extract tags from this dictionary
    let sub = info.sub_dir().and_then(|s| get_tag_table(s.tag_table.as_ref()?));
    let target = match sub {
        Some(table) => Target { table, base: None },
        // use hash ID and Name as base for contained tags to avoid conflicts
        None => Target { table: target.table, base: Some((id.clone(), info.name())) },
    };
    extract_tags(et, &dict, &target, index)
}

/// Process a BitTorrent file.
///
/// @perl Image::ExifTool::Torrent::ProcessTorrent
fn process_torrent(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let mut reader = Reader { raf: &raf, data: Vec::new(), pos: Some(0), eof: false, error: None, depth: 0 };
    let dict = reader.read(et).unwrap_or_default();
    if let Some(err) = reader.error {
        et.warn(format!("Bencode error: {err}"));
    }
    let Some(dict) = dict.as_hash().map(|h| h.clone()) else { return 0 };
    let has = |key: &[u8]| dict.get(key).is_some_and(Sv::truthy);
    if !has(b"announce") && !has(b"created by") && !has(b"info") {
        return 0;
    }
    et.set_file_type();
    let target = Target { table: table("Torrent::Main"), base: None };
    (extract_tags(et, &dict, &target, &[]) != 0).into()
}

crate::subs! { "Image::ExifTool::Torrent" =>
    Process ProcessTorrent = process_torrent;
}
