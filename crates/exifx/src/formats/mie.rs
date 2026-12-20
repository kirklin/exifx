// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MIE.pm`: MIE files and trailers.
//!
//! A MIE file is a tree of groups. The header of each element has a sync byte ("~"), the
//! format of the value, and the lengths of the tag name and the value. The name and the
//! value follow. An element without a name ends a group.

use crate::engine::binary::{
    byte_order, format_size, get16u, get32u, get64u, read_value_rat, set16, set32, set_order, Order, ValueRat,
};
use crate::engine::charset::{convert, is_utf8, push_utf8, TextOrder};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::globals;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::stack::{Level, TOO_DEEP};
use crate::engine::table::{add_tag_to_table, get_tag_table, is_special, table, Table};
use crate::engine::tag::{TagId, TagRef};
use crate::engine::{table as tables, ExifTool};
use crate::pcat;
use crate::perl::zlib::{deflate, inflate, Wrap};
use crate::perl::{warn, Hv, PStr, Regex, Sv};
use crate::write::values::{check_value, write_value};
use crate::write::writer::TagsById;
use crate::{pdata, rx, taginfo};
use rustc_hash::FxHashSet;
use std::cell::{OnceCell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

/// Bit of the format code that says that the value is compressed.
const COMPRESSED: u8 = 0x04;
/// Format code of unused space.
const FREE: u8 = 0x80;
/// Longest value that can be read or written.
const MAX_LEN: i64 = 0x7fff_ffff;

const UNEXPECTED_END: &str = "Unexpected end of file";

// ---- formats --------------------------------------------------------------------

/// `$mieFormat{$format & 0xfb} || 'undef'`
fn format_name(code: u8) -> &'static str {
    pdata!("MIE.pm/mieFormat").lookup_int((code & !COMPRESSED).into()).map_or("undef", |n| n.text())
}

/// `$mieCode{$format}`: format code by name.
fn format_code(name: &[u8]) -> Option<u8> {
    let (code, _) = pdata!("MIE.pm/mieFormat").iter().find(|(_, n)| n.bytes() == name)?;
    std::str::from_utf8(code).ok()?.parse().ok()
}

/// Format code of a group with the current byte order.
///
/// @perl Image::ExifTool::MIE::MIEGroupFormat
fn group_format() -> u8 {
    match byte_order() {
        Order::Big => 0x10,
        Order::Little => 0x18,
    }
}

/// Byte order in a group with this format.
fn group_order(format: u8) -> Order {
    if format & 0x08 != 0 { Order::Little } else { Order::Big }
}

/// Is this a format for text or for binary data, which is written without conversion?
fn is_raw_format(format: &[u8]) -> bool {
    rx!(r"^(utf|string|undef)").is_match(format)
}

/// `ReadValue` with support for UTF-8, UTF-16 and UTF-32. All text is converted to UTF-8.
///
/// @perl Image::ExifTool::MIE::ReadMIEValue
fn read_mie_value(data: &PStr, format: &str) -> ValueRat {
    let size = data.len() as i64;
    let base = format.trim_end_matches("_list");
    let text = match base {
        "utf8" | "string" => data.clone(), // (leave string values unconverted)
        "utf16" | "utf32" => {
            let mut out = Vec::with_capacity(data.len());
            if base == "utf16" {
                (0..data.len() / 2).for_each(|i| push_utf8(&mut out, get16u(data, i * 2) as u32));
            } else {
                (0..data.len() / 4).for_each(|i| push_utf8(&mut out, get32u(data, i * 4) as u32));
            }
            out.into()
        }
        "free" => return read_value_rat(data, 0, "undef", None, Some(size)),
        _ => return read_value_rat(data, 0, format, None, Some(size)),
    };
    // truncate at null unless this is a list
    let end = if base == format { text.iter().position(|&b| b == 0) } else { None };
    (Sv::Str(end.map_or(text.clone(), |n| text.slice(..n))), None)
}

/// `split "\0", $val`
fn split_list(val: &Sv) -> Vec<PStr> {
    rx!(r"\0").split(&val.to_pstr(), 0)
}

// ---- elements -------------------------------------------------------------------

/// An element without its value. The default is the end of a group.
#[derive(Default)]
struct Element {
    format: u8,
    /// Name without units
    tag: PStr,
    /// Name as it is in the file
    full_tag: PStr,
    /// Units, which are in parentheses after the name
    units: Option<PStr>,
    /// Length of the value. After decompression, this is the length of the result.
    val_len: i64,
    /// The header as it is in the file, with the name
    header: Vec<u8>,
}

impl Element {
    /// Is this the end of a group?
    fn is_end(&self) -> bool {
        self.full_tag.is_empty()
    }

    fn is_compressed(&self) -> bool {
        self.format & COMPRESSED != 0
    }

    fn is_group(&self) -> bool {
        format_name(self.format) == "MIE"
    }
}

/// Read the rest of the header of an element after its first four bytes. The error is the
/// message for the user. The `verb` says what is being done with the file.
fn read_header(et: &mut ExifTool, raf: &Raf, head: &[u8], last_tag: &[u8], verb: &str) -> Result<Element, PStr> {
    let &[sync, format, tag_len, val_len] = head else { return Err(UNEXPECTED_END.into()) };
    if sync != b'~' {
        return Err("Invalid sync byte".into());
    }
    let mut el = Element { format, header: head.to_vec(), val_len: val_len.into(), ..Element::default() };
    if tag_len > 0 {
        el.full_tag = raf.read_exact(tag_len.into()).ok_or(UNEXPECTED_END)?;
        el.tag = el.full_tag.clone();
        el.header.extend_from_slice(&el.full_tag);
        if el.full_tag[..] < *last_tag {
            et.warn(pcat!["MIE tag '", el.full_tag, "' out of sequence"]);
        }
        // separate units from tag name if they exist
        if let Some(m) = rx!(r"\((.*)\)$").captures(&el.full_tag) {
            el.units = Some(m.pstr(1));
            el.tag = [m.before(), m.after()].concat().into();
        }
    }
    // get multi-byte value length if necessary
    if val_len > 252 {
        let n = 1 << (256 - i64::from(val_len));
        let len = raf.read_exact(n).ok_or(UNEXPECTED_END)?;
        el.header.extend_from_slice(&len);
        el.val_len = match n {
            2 => get16u(&len, 0),
            4 => get32u(&len, 0),
            _ => get64u(&len, 0),
        };
        if !(0..=MAX_LEN).contains(&el.val_len) {
            return Err(format!("Can't {verb} {} (DataLength > 2GB not yet supported)", el.tag).into());
        }
    }
    Ok(el)
}

/// Header of an uncompressed group.
fn group_header(format: u8, tag: &[u8]) -> Vec<u8> {
    [&[b'~', format, tag.len() as u8, 0], tag].concat()
}

/// Table of a group in the file, and the name of the directory if its tag has one.
fn sub_group(info: Option<&TagRef>, parent: Table) -> (Table, Option<PStr>) {
    match info.and_then(|t| t.sub_dir()) {
        Some(sub) => {
            let name = sub.tag_table.as_ref().filter(|n| !n.is_empty());
            let t = name.map_or(Some(parent), get_tag_table);
            (t.unwrap_or(parent), sub.dir_name.clone())
        }
        None => (table("MIE::Unknown"), None),
    }
}

/// `++$$cnt{$grp}` for `$$et{MIE_COUNT}`
fn count_group(et: &mut ExifTool, grp: &str) -> i64 {
    let n = group_count(et, grp) + 1;
    if let Some(Sv::Hash(h)) = et.members.get(&b"MIE_COUNT"[..]) {
        h.borrow_mut().insert(grp.into(), n.into());
    }
    n
}

fn group_count(et: &ExifTool, grp: &str) -> i64 {
    et.get("MIE_COUNT").get(grp).to_int()
}

// ---- languages and user-defined groups --------------------------------------------

/// Definition of a tag for a language code like "en_CA", if this is allowed.
///
/// @perl Image::ExifTool::MIE::GetLangInfo
pub fn get_lang_info(tag: &TagRef, lang: &[u8]) -> Option<TagRef> {
    // check for properly formatted language code
    if !rx!(r"^[a-z]{2}[-_][A-Z]{2}$").is_match(lang) {
        return None;
    }
    // use '_' as a separator, but recognize '_' or '-'
    let lang: Vec<u8> = lang.iter().map(|&b| if b == b'-' { b'_' } else { b }).collect();
    // can only set locale on string types
    if tag.is_writable() && tag.writable().is_some_and(|w| w != "string") {
        return None;
    }
    tables::get_lang_info(tag, &lang)
}

/// `%mieMap` with the groups of user-defined tags: the parent of each directory.
fn mie_map() -> Rc<Hv> {
    thread_local!(static MAP: OnceCell<Rc<Hv>> = const { OnceCell::new() });
    MAP.with(|m| {
        let map = m.get_or_init(|| {
            let mut map: Hv = pdata!("MIE.pm/mieMap").iter().map(|(k, v)| (k.into(), v.to_sv())).collect();
            update_mie_map(&mut map);
            Rc::new(map)
        });
        map.clone()
    })
}

/// Add the groups of user-defined tags to the map of MIE directories.
///
/// @perl Image::ExifTool::MIE::UpdateMieMap
fn update_mie_map(map: &mut Hv) {
    let Some(user) = globals::with(|g| g.user_defined.clone()) else { return };
    // get list of top-level MIE tables with user-defined tags
    let mut todo: VecDeque<(PStr, Table, Vec<TagId>)> = VecDeque::new();
    let mut done: FxHashSet<PStr> = FxHashSet::default();
    let names: Vec<PStr> = user.borrow().keys().cloned().collect();
    for name in names {
        if !name.starts_with(b"Image::ExifTool::MIE::") {
            continue;
        }
        let Some(t) = get_tag_table(&name) else { continue };
        let tags = user.borrow().get(&name).cloned().unwrap_or_default();
        let ids = tags.as_hash().map_or_else(Vec::new, |h| {
            h.keys().filter(|k| !is_special(k)).map(TagId::from).collect()
        });
        done.insert(name.clone());
        todo.push_back((name, t, ids));
    }
    // recursively add all user-defined groups to MIE map
    while let Some((name, t, ids)) = todo.pop_front() {
        let Some(parent) = t.write_group().filter(|g| !g.is_empty()) else {
            warn(format!("No WRITE_GROUP for {name}\n"));
            continue;
        };
        if !map.contains_key(&parent) {
            warn(format!("{parent} is not in MIE map\n"));
            continue;
        }
        for id in ids {
            let Some(sub) = t.info(&id).and_then(|i| i.sub_dir()) else { continue };
            let sub_name = sub.tag_table.clone().unwrap_or_default();
            let Some(sub_table) = get_tag_table(&sub_name) else { continue };
            // only care about MIE tables
            if !sub_table.process_proc().is_some_and(|c| c.is("Image::ExifTool::MIE::ProcessMIE")) {
                continue;
            }
            let Some(group) = sub_table.write_group().filter(|g| !g.is_empty()) else {
                warn(format!("No WRITE_GROUP for {sub_name}\n"));
                continue;
            };
            if let Some(old) = map.get(&group).filter(|p| !p.str_eq(&parent)) {
                warn(format!("{group} already has different parent ({})\n", old.to_pstr()));
                continue;
            }
            map.insert(group, Sv::Str(parent.clone())); // add to map
            // process tables within this one too
            if done.insert(sub_name.clone()) {
                todo.push_back((sub_name, sub_table, sub_table.keys()));
            }
        }
    }
}

// ---- checking values --------------------------------------------------------------

/// `$$tagInfo{Writable} || $$table{WRITABLE}`
fn writable_format(tag: &TagRef, t: Option<Table>) -> Option<PStr> {
    if tag.is_writable() { tag.writable() } else { t?.writable() }
}

/// `$val =~ /(.*)\((.*)\)$/`: a value and its units.
fn split_units(val: &[u8]) -> Option<(PStr, PStr)> {
    rx!(r"(.*)\((.*)\)$").captures(val).map(|m| (m.pstr(1), m.pstr(2)))
}

/// Allowed units of a tag. The first ones are the default.
fn allowed_units(tag: &TagRef) -> Option<Vec<PStr>> {
    let units = tag.get("Units");
    let list = units.as_list()?;
    Some(list.iter().map(Sv::to_pstr).collect())
}

/// The units of a value, which are used as a regular expression. Perl warns about "deg{mag}" when
/// it compiles the expression, which it only does if the units aren't those of the last value.
fn units_pattern(units: &PStr) -> Option<Arc<Regex>> {
    thread_local!(static LAST: RefCell<PStr> = const { RefCell::new(PStr::EMPTY) });
    let pattern = pcat!["^", units, "$"];
    let re = Regex::cached(&pattern, "i").ok()?;
    if LAST.replace(pattern.clone()) != pattern {
        re.warnings().iter().for_each(warn);
    }
    Some(re)
}

/// Check a raw value for writing. The value may have units in parentheses.
///
/// @perl Image::ExifTool::MIE::CheckMIE
fn check_mie(et: &mut ExifTool, tag: &TagRef, val: &mut Sv) -> Option<PStr> {
    let format = writable_format(tag, tag.table()).filter(|f| !f.is_empty() && *f != "0" && *f != "1");
    let Some(format) = format else { return Some("No writable format".into()) };
    let name = format.to_text();
    // handle units if supported by this tag
    let allowed = allowed_units(tag);
    if let Some((units, (number, unit))) = allowed.zip(split_units(&val.to_pstr())) {
        let Some(unit) = units_pattern(&unit).and_then(|re| units.iter().find(|u| re.is_match(u))) else {
            let units: Vec<_> = units.iter().map(|u| u.to_text()).collect();
            return Some(format!("Allowed units: ({})", units.join("|")).into());
        };
        let mut number = Sv::Str(number);
        let err = check_value(&mut number, &name, tag.count());
        if err.is_none() {
            // add units back onto value
            *val = Sv::from([&number.to_pstr()[..], b"(", unit, b")"].concat());
        }
        return err;
    }
    if !is_raw_format(&format) && rx!(r"\)$").is_match(&val.to_pstr()) {
        return Some("Units not supported".into());
    }
    if format == "string" && !et.options.charset.str_eq("UTF8") && !val.to_pstr().is_ascii() {
        // convert from Charset to UTF-8
        *val = Sv::Str(et.encode(&val.to_pstr(), "UTF8", TextOrder::Current));
    }
    check_value(val, &name, tag.count())
}

// ---- reading ----------------------------------------------------------------------

/// A group being read: the entries of `$dirInfo`, and names used by all of its elements.
struct GroupReader {
    table: Table,
    raf: Raf,
    name: PStr,
    parent: Option<PStr>,
    /// Was this element, or one before it, compressed?
    was_compressed: bool,
    /// Name in family 1 (like "MIE1-Doc1")
    grp1: String,
    /// Value of the tag with the type of the file
    mime: Option<Sv>,
}

/// Read a group, starting after its header. Returns a message if there was a problem.
///
/// @perl Image::ExifTool::MIE::ProcessMIEGroup
fn process_mie_group(et: &mut ExifTool, mut group: GroupReader) -> Option<PStr> {
    let Some(_level) = Level::enter() else { return Some(TOO_DEEP.into()) };
    // get the name with numbers if there is more than one (like "MIE2-Doc3")
    let mut grp1 = group.table.group(1).to_text().into_owned();
    let is_main = grp1 == "MIE-Main";
    let n = if is_main { count_group(et, "MIE-Main") } else { group_count(et, "MIE-Main") };
    if n > 1 {
        grp1 = grp1.replacen("MIE-", &format!("MIE{n}-"), 1);
    }
    if !is_main {
        let m = count_group(et, &grp1);
        if m > 1 {
            grp1 += &m.to_string();
        }
    }
    // set group1 name for all tags extracted from this group
    et.set_group1 = Some(grp1.as_str().into());

    let old_indent = et.indent.clone();
    if et.verbose() > 0 {
        et.indent += "| ";
        et.verbose_dir(&grp1, None, None);
    }
    group.grp1 = grp1;
    let msg = group.read(et).err();
    // modify MIME type if necessary
    if let (Some(mime), None) = (group.mime.filter(Sv::truthy), group.parent.filter(|p| !p.is_empty())) {
        et.modify_mime_type(&mime.to_text());
    }
    et.indent = old_indent;
    msg
}

impl GroupReader {
    /// Process all elements of the group.
    fn read(&mut self, et: &mut ExifTool) -> Result<(), PStr> {
        let mut last_tag = PStr::EMPTY;
        loop {
            let head = self.raf.read_exact(4).ok_or(UNEXPECTED_END)?;
            let mut el = read_header(et, &self.raf, &head, &last_tag, "read")?;
            // all done if we reached the group terminator
            if el.is_end() {
                // skip over terminator data block
                if el.val_len != 0 && !self.raf.seek(el.val_len, 1) {
                    return Err(UNEXPECTED_END.into());
                }
                return Ok(());
            }
            last_tag = el.full_tag.clone();
            self.element(et, &mut el)?;
        }
    }

    fn element(&mut self, et: &mut ExifTool, el: &mut Element) -> Result<(), PStr> {
        // get tag information hash unless this is free space
        let info = if el.format == FREE { None } else { self.find_tag(et, &el.tag) };
        // read value and uncompress if necessary
        let mut value = PStr::EMPTY;
        if info.is_some() || (el.is_group() && el.is_compressed()) {
            value = self.raf.read_exact(el.val_len).ok_or(UNEXPECTED_END)?;
            if el.is_compressed() {
                et.vprint(0, pcat![et.indent, "[Tag '", el.tag, format!("' {} bytes compressed]\n", el.val_len)]);
                let Some(data) = inflate(&value, Wrap::Zlib) else {
                    et.warn(pcat!["Error inflating ", el.tag]);
                    return Ok(());
                };
                value = data.into();
                el.val_len = value.len() as i64;
                self.was_compressed = true;
            }
        }
        if el.is_group() {
            return self.sub_group(et, el, info.as_ref(), value);
        }
        match info {
            Some(t) => self.value(et, el, &t, value),
            None => {
                // skip over unknown information or free bytes
                if !self.raf.seek(el.val_len, 1) {
                    return Err("Seek error".into());
                }
                if et.verbose() > 0 {
                    let parms = Parms { size: Some(el.val_len), ..Parms::default() };
                    et.verbose_info(Some(&TagId::from(&el.tag)), None, &parms);
                }
            }
        }
        Ok(())
    }

    /// Definition of a tag. Unknown tags are added to the table, except if they don't have
    /// a valid name.
    fn find_tag(&self, et: &mut ExifTool, tag: &PStr) -> Option<TagRef> {
        if let Some(t) = et.get_tag_info(self.table, tag) {
            return Some(t);
        }
        if rx!(r"\W").is_match(tag) {
            // extract tags with locale code
            let Some(m) = rx!(r"^(\w+)-([a-z]{2}_[A-Z]{2})$").captures(tag) else {
                et.warn("Invalid MIE tag name");
                return None;
            };
            let base = et.get_tag_info(self.table, m.pstr(1));
            if let Some(t) = base.and_then(|t| get_lang_info(&t, &m[2])) {
                return Some(t);
            }
        }
        // extract unknown tags if specified
        let info = taginfo! {
            "Name" => tag,
            "Writable" => 0,
            "PrintConv" => Sv::Code(find_code("Image::ExifTool::LimitLongValues")),
        };
        Some(add_tag_to_table(self.table, tag, info, false))
    }

    /// Process a group inside this one.
    fn sub_group(
        &self,
        et: &mut ExifTool,
        el: &Element,
        info: Option<&TagRef>,
        value: PStr,
    ) -> Result<(), PStr> {
        let (sub_table, dir_name) = sub_group(info, self.table);
        if et.verbose() > 0 {
            let order = format!(", byte order {}", byte_order().name());
            let parms = Parms { size: Some(el.val_len), extra: Some(order.into()), ..Parms::default() };
            et.verbose_info(Some(&TagId::from(&el.tag)), info, &parms);
        }
        let group = GroupReader {
            table: sub_table,
            // read from uncompressed data instead if necessary
            raf: if el.val_len != 0 { Raf::from_data(value) } else { self.raf.clone() },
            name: dir_name.filter(|n| !n.is_empty()).unwrap_or_else(|| el.tag.clone()),
            parent: Some(self.name.clone()),
            was_compressed: self.was_compressed,
            grp1: String::new(),
            mime: None,
        };
        let old_order = set_order(group_order(el.format));
        let msg = process_mie_group(et, group);
        set_order(old_order);
        et.set_group1 = Some(self.grp1.as_str().into()); // restore this group1 name
        msg.map_or(Ok(()), Err)
    }

    /// Extract the value of a tag, or process the directory in it.
    fn value(&mut self, et: &mut ExifTool, el: &Element, info: &TagRef, value: PStr) {
        let format = format_name(el.format);
        let (mut val, rational) = read_mie_value(&value, format);
        if val.is_undef() {
            et.warn(pcat!["Error reading ", el.tag, " value"]);
            val = "<err>".into();
        }
        // save type or mime type
        if el.tag == "0Type" || el.tag == "2MIME" {
            self.mime = Some(val.clone());
        }
        let file_pos = self.raf.tell() - el.val_len;
        if et.verbose() > 0 {
            let mut parms = Parms {
                data_pt: Some(value.clone()),
                data_pos: (!self.was_compressed).then_some(file_pos),
                size: Some(el.val_len),
                format: Some(format.into()),
                value: Some(val.clone()),
                ..Parms::default()
            };
            let size = format_size(format);
            if size != 0 && !is_raw_format(format.as_bytes()) {
                if el.val_len % size == 0 {
                    parms.count = Some(el.val_len / size);
                } else {
                    let count = Sv::Num(el.val_len as f64 / size as f64).to_pstr();
                    parms.format = Some(format!("{format}[{count}]").into());
                }
            }
            et.verbose_info(Some(&TagId::from(&el.full_tag)), Some(info), &parms);
        }
        if let Some(sub) = info.sub_dir() {
            let Some(sub_table) = sub.tag_table.as_ref().and_then(get_tag_table) else { return };
            let mut dir = DirInfo {
                dir_name: Some(info.name()),
                parent: Some(self.name.clone()),
                ..DirInfo::from_data(value)
            };
            // set DataPos and Base for uncompressed information only
            if !self.was_compressed {
                dir.data_pos = Some(0); // (relative to Base)
                dir.base = Some(file_pos);
            }
            // reset PROCESSED lookup for each MIE directory
            // (there is no possibility of double-processing a MIE directory)
            et.processed.clear();
            et.set_group1 = None;
            et.no_list = None;
            et.process_directory_with(&mut dir, sub_table, sub.process_proc.as_ref());
            et.set_group1 = Some(self.grp1.as_str().into());
            et.no_list = Some(true);
            return;
        }
        let is_text = format.starts_with("utf") || format.starts_with("string");
        // convert to specified character set if necessary
        if is_text && !et.options.charset.str_eq("UTF8") {
            val = Sv::Str(et.decode(&val.to_pstr(), "UTF8"));
        }
        // split list value into separate strings
        let list = format.ends_with("_list").then(|| split_list(&val));
        if let Some(units) = &el.units {
            // convert string list to number list, and add units to value if specified
            let text = list.map_or_else(|| val.to_pstr(), |l| l.join(&b' ').into());
            val = Sv::from([&text[..], b"(", units, b")"].concat());
        } else if let Some(l) = list {
            val = Sv::list(l.into_iter().map(Sv::Str).collect());
        }
        let Some(key) = et.found_tag(info, val) else { return };
        let save_bin = et.options.save_bin.truthy();
        let save_format = et.options.save_format.truthy();
        if rational.is_some() || save_bin || save_format {
            let ex = et.tag_extra.entry(key).or_default();
            ex.rational = rational.or(ex.rational.take());
            if save_bin {
                ex.bin_val = Some(value);
            }
            if save_format {
                ex.g6 = Some(format.into());
            }
        }
    }
}

// ---- writing ----------------------------------------------------------------------

/// A group to be written: the entries of `$dirInfo`.
struct OutGroup {
    table: Table,
    name: PStr,
    /// Name of the parent. The main group has none, and gets a longer end mark.
    parent: Option<PStr>,
    /// Existing data, unless the group is created
    raf: Option<Raf>,
    out: OutFile,
    /// Headers of this group and those around it, which are only written when there is an
    /// element for the group
    to_write: Vec<u8>,
    is_compressed: bool,
    /// Start of the main group in the file
    out_pos: i64,
}

/// A new or changed element to be written.
struct NewElement {
    info: TagRef,
    /// Format name for writing
    writable: PStr,
    format: u8,
    value: Sv,
    compress: bool,
    /// Has the value of the old element been read?
    read_old: bool,
}

/// Where to go on when a new element isn't written.
enum Exit {
    /// `next`: with the next new tag.
    NextTag,
    /// `last`: leave the existing element as it is.
    KeepOld,
    /// `next MieElement`: with the next element of the file.
    NextElement,
    /// `last MieElement`: not at all. There is a message unless the file is too short.
    Stop,
}

struct GroupWriter<'a> {
    et: &'a mut ExifTool,
    dir: OutGroup,
    /// Compress option
    compress: bool,
    /// Name in family 1 with all numbers (like "MIE1-Doc2")
    grp1: String,
    /// All names for this group
    names: FxHashSet<PStr>,
    delete: bool,
    new_tags: TagsById,
    add_dirs: TagsById,
    edit_dirs: TagsById,
    /// Sorted names of new tags and directories that aren't written yet
    todo: VecDeque<PStr>,
    /// Name of the last tag that was deleted
    deleted: PStr,
    /// Was an element found?
    started: bool,
    msg: Option<PStr>,
    write_error: bool,
}

/// Rewrite or create a group. Returns false if there was nothing to write, and the message
/// if there was an error.
///
/// @perl Image::ExifTool::MIE::WriteMIEGroup
fn write_mie_group(et: &mut ExifTool, dir: OutGroup) -> Result<bool, PStr> {
    let _level = Level::enter().ok_or("Nesting of groups too deep")?;
    let mut w = GroupWriter::new(et, dir);
    let complete = w.run();
    if w.write_error {
        return Err("Error writing file".into());
    }
    if let Some(msg) = w.msg {
        return Err(msg);
    }
    if !complete {
        return Err(UNEXPECTED_END.into());
    }
    if !w.dir.to_write.is_empty() {
        w.et.vprint(0, format!("Deleted {} (empty)\n", w.grp1));
        return Ok(false);
    }
    Ok(true)
}

impl<'a> GroupWriter<'a> {
    fn new(et: &'a mut ExifTool, dir: OutGroup) -> GroupWriter<'a> {
        // count each MIE directory found and make name for this specific instance
        let grp = dir.table.group(1).to_text().into_owned();
        let is_main = grp == "MIE-Main";
        let n = if is_main { count_group(et, &grp) } else { group_count(et, "MIE-Main") };
        let mut grp1 = grp.replacen("MIE-", &format!("MIE{n}-"), 1);
        // build lookup for all valid group names for this MIE group
        let mut names: FxHashSet<PStr> = FxHashSet::default();
        if !is_main {
            let m = count_group(et, &grp1);
            names.insert(format!("{grp}{m}").into()); // eg. 'MIE-Doc2'
            names.insert(grp1.as_str().into()); // eg. 'MIE1-Doc'
            grp1 += &m.to_string();
        }
        let main = PStr::from(format!("MIE{n}"));
        names.insert(grp.as_str().into()); // eg. 'MIE-Doc'
        names.insert(grp1.as_str().into()); // eg. 'MIE1-Doc2'
        names.insert(main.clone()); // eg. 'MIE1'

        // determine if we are deleting this group
        let del = |g: &[u8]| et.w.del_group.get(g).is_some_and(|n| *n != 0);
        let delete = del(b"MIE") || del(grp.as_bytes()) || del(grp1.as_bytes()) || del(&main);

        // prepare lookups and lists for writing
        let new_tags = et.get_new_tag_info_hash(&[dir.table]);
        let (add_dirs, edit_dirs) = et.get_add_dir_hash(dir.table, Some(&dir.name));
        let mut todo: Vec<PStr> = new_tags.keys().chain(edit_dirs.keys()).map(TagId::to_pstr).collect();
        todo.sort();
        et.vprint(0, format!("{} {grp1}:\n", if dir.raf.is_some() { "Writing" } else { "Creating" }));
        GroupWriter {
            compress: et.options.compress.truthy(),
            et,
            dir,
            grp1,
            names,
            delete,
            new_tags,
            add_dirs,
            edit_dirs,
            todo: todo.into(),
            deleted: PStr::EMPTY,
            started: false,
            msg: None,
            write_error: false,
        }
    }

    /// Loop through the elements of the group. Returns false if the end wasn't reached.
    fn run(&mut self) -> bool {
        let mut tag = PStr::EMPTY;
        'element: loop {
            let last_tag = tag;
            let mut el = match self.next_element(&last_tag) {
                Ok(el) => el,
                Err(msg) => {
                    self.msg = msg.or(self.msg.take());
                    return false;
                }
            };
            tag = el.tag.clone();
            // don't rewrite free bytes or information in deleted groups
            if el.format == FREE || (self.delete && !el.is_end() && el.format & 0xf0 != 0x10) {
                if !self.skip(&el) {
                    return false;
                }
                continue;
            }
            // write necessary new tags and process directories
            while let Some(new_tag) = self.todo.pop_front() {
                if !el.is_end() && new_tag > el.tag {
                    self.todo.push_front(new_tag);
                    break;
                }
                // we are writing the new tag now
                match self.new_tag(&new_tag, &mut el, &last_tag) {
                    Ok(()) | Err(Exit::NextTag) => {}
                    Err(Exit::KeepOld) => break,
                    Err(Exit::NextElement) => continue 'element,
                    Err(Exit::Stop) => return false,
                }
            }
            // all done this MIE group if we reached the terminator element
            if el.is_end() {
                // skip over existing terminator data (if any)
                if let (Some(raf), 1..) = (&self.dir.raf, el.val_len) {
                    if !raf.seek(el.val_len, 1) {
                        return false;
                    }
                }
                self.write_terminator();
                return true;
            }
            // descend into existing uncompressed MIE group, or just copy existing element
            let ok = if matches!(el.format, 0x10 | 0x18) { self.sub_group(&el) } else { self.copy(&el) };
            if !ok {
                return false;
            }
        }
    }

    /// Read the header of the next element. When there are no more elements, this gives the
    /// same as at the end of a group.
    fn next_element(&mut self, last_tag: &PStr) -> Result<Element, Option<PStr>> {
        let Some(raf) = self.dir.raf.clone() else { return Ok(Element::default()) };
        let head = raf.read(4);
        if head.len() == 4 {
            self.started = true;
            return read_header(self.et, &raf, &head, last_tag, "write").map_err(|m| (m != UNEXPECTED_END).then_some(m));
        }
        if !head.is_empty() || self.started {
            return Err(None);
        }
        self.dir.raf = None; // all done reading
        Ok(Element::default())
    }

    /// Skip free bytes or a deleted element.
    fn skip(&mut self, el: &Element) -> bool {
        if !self.seek(el.val_len) {
            self.msg = Some("Seek error".into());
            return false;
        }
        let free = if el.format == FREE { " free" } else { "" };
        let size = format!(" ({}{free} bytes)\n", el.val_len);
        self.et.vprint(1, pcat!["    - ", self.grp1, ":", el.tag, size]);
        if self.delete {
            self.et.w.changed += 1;
        }
        true
    }

    /// Skip a number of bytes in the existing file.
    fn seek(&self, n: i64) -> bool {
        self.dir.raf.as_ref().is_some_and(|r| r.seek(n, 1))
    }

    /// Read the value of an existing element as it is in the file.
    fn read_old(&self, el: &Element) -> Result<PStr, Exit> {
        self.dir.raf.as_ref().and_then(|r| r.read_exact(el.val_len)).ok_or(Exit::Stop)
    }

    /// Decompress the value of an existing element.
    fn inflate_old(&mut self, data: &[u8], el: &mut Element) -> Result<PStr, Exit> {
        let Some(data) = inflate(data, Wrap::Zlib) else {
            self.msg = Some(pcat!["Error inflating ", el.tag]);
            return Err(Exit::Stop);
        };
        el.val_len = data.len() as i64;
        Ok(data.into())
    }

    /// Write data, after the headers of the groups around it if they aren't written yet.
    fn write(&mut self, parts: &[&[u8]]) {
        let mut data = std::mem::take(&mut self.dir.to_write);
        parts.iter().for_each(|p| data.extend_from_slice(p));
        if !self.dir.out.write(data) {
            self.write_error = true;
        }
    }

    /// Write the element for a new tag or a directory.
    fn new_tag(&mut self, new_tag: &PStr, el: &mut Element, last_tag: &PStr) -> Result<(), Exit> {
        if new_tag.len() > 255 {
            self.et.warn("Tag name too long"); // (just to be safe)
            return Err(Exit::NextTag);
        }
        let id = TagId::from(new_tag);
        let mut new = match self.edit_dirs.get(&id).cloned() {
            Some(info) => self.edit_dir(new_tag, info, el)?,
            None => self.edit_value(new_tag, el, last_tag)?,
        };
        self.write_element(new_tag, &mut new);
        if new.read_old { Err(Exit::NextElement) } else { Ok(()) }
    }

    /// Create a new sub-directory or rewrite an existing one. Existing MIE groups are
    /// rewritten later unless they are compressed.
    fn edit_dir(&mut self, new_tag: &PStr, info: TagRef, el: &mut Element) -> Result<NewElement, Exit> {
        let sub = info.sub_dir().unwrap_or_default();
        let Some(sub_table) = sub.tag_table.as_ref().and_then(get_tag_table) else {
            self.et.warn(format!("No tag table for {new_tag} {}", info.name()));
            return Err(Exit::NextTag);
        };
        let is_group = sub_table.write_proc().is_some_and(|c| c.is("Image::ExifTool::MIE::ProcessMIE"));
        let exists = *new_tag == el.tag;
        let mut compress = false;
        let mut old_val = None;
        if exists {
            // make sure that either both or neither old and new tags are MIE groups
            if is_group != (el.format & 0xf3 == 0x10) {
                self.et.warn(format!("Tag '{}' not expected type", el.tag));
                return Err(Exit::NextTag); // don't write our new tag
            }
            // uncompress existing directory since we are editing it
            if el.is_compressed() {
                let data = self.read_old(el)?;
                old_val = Some(self.inflate_old(&data, el)?);
                compress = true;
            }
        } else if !self.add_dirs.contains_key(&id_of(new_tag)) {
            return Err(Exit::NextTag); // don't create this directory unless necessary
        }
        // what to do if there is nothing to write: delete or don't create the directory
        let nothing = || if exists { Exit::NextElement } else { Exit::NextTag };

        if is_group {
            if exists && !compress {
                return Err(Exit::KeepOld);
            }
            // write to memory if we compress the new MIE group
            compress |= self.compress && !self.dir.is_compressed;
            let mem = OutFile::mem();
            let mut to_write = Vec::new();
            if !compress {
                to_write = [&self.dir.to_write[..], &group_header(group_format(), new_tag)].concat();
            }
            let group = OutGroup {
                table: sub_table,
                name: sub.dir_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| new_tag.clone()),
                parent: Some(self.dir.name.clone()),
                raf: old_val.map(Raf::from_data),
                out: if compress { mem.clone() } else { self.dir.out.clone() },
                to_write,
                // don't compress elements of an already compressed group
                is_compressed: self.dir.is_compressed || compress,
                out_pos: 0,
            };
            if !self.write_sub_group(group).map_err(|()| Exit::Stop)? {
                return Err(Exit::NextTag); // not a problem if nothing was written
            }
            if !compress {
                // group was written already
                self.dir.to_write.clear();
                return Err(Exit::NextTag);
            }
            let value = mem.take();
            if value.len() <= 4 {
                // terminator only
                self.et.vprint(0, format!("Deleted compressed {} (empty)\n", self.grp1));
                return Err(nothing());
            }
            let format = group_format();
            return Ok(NewElement {
                info,
                writable: "undef".into(),
                format,
                value: Sv::str(value),
                compress,
                read_old: exists,
            });
        }

        let mut dir = DirInfo::default();
        if exists {
            // read and edit existing directory
            let data = match &old_val {
                Some(d) => d.clone(),
                None => self.read_old(el)?,
            };
            old_val = Some(data.clone());
            dir = DirInfo { dir_name: Some(info.name()), ..DirInfo::from_data(data) };
            if let (Some(raf), false) = (&self.dir.raf, self.dir.is_compressed) {
                dir.data_pos = Some(raf.tell() - el.val_len);
            }
            // write Compact subdirectories if we will compress the data
            if compress || self.compress || self.dir.is_compressed {
                dir.set("Compact", 1);
                dir.set("ReadOnly", 1); // because XMP is not writable in place
            }
        }
        dir.parent = Some(self.dir.name.clone());
        // reset processed lookup to avoid errors in case of multiple EXIF blocks
        self.et.processed.clear();
        let value = match self.et.write_directory_with(&mut dir, sub_table, sub.write_proc.as_ref()) {
            Some(v) if v.is_empty() => return Err(nothing()),
            Some(v) => v,
            // just copy over the old directory
            None => old_val.ok_or(Exit::NextTag)?,
        };
        // all other directories are 'undef' format
        let writable = "undef".into();
        Ok(NewElement { info, writable, format: 0, value: Sv::str(value), compress, read_old: exists })
    }

    /// Get the new value of a tag, and find out if it should be written now. If the tag
    /// exists, the old element is copied or skipped.
    fn edit_value(&mut self, new_tag: &PStr, el: &mut Element, last_tag: &PStr) -> Result<NewElement, Exit> {
        let info = self.new_tags.get(&id_of(new_tag)).cloned().ok_or(Exit::NextTag)?;
        let nv = self.et.get_new_value_hash(&info, None).ok_or(Exit::KeepOld)?;
        // write information only to specified group
        if !self.names.contains(&nv.write_group()) {
            return Err(Exit::KeepOld);
        }
        let mut vals: Vec<Sv> = Vec::new();
        let exists = *new_tag == el.tag;
        // if tag existed, must decide if we want to overwrite the value
        if exists {
            let is_list = info.is_list();
            // (list elements are always processed individually)
            let overwrite = match is_list {
                true if nv.create_only.get() => 0,
                true => -1,
                false => self.et.is_overwriting(&nv, None),
            };
            if overwrite == 0 {
                return Err(Exit::KeepOld);
            }
            vals = self.replace_old(&nv, &info, overwrite, el)?;
            if vals.is_empty() {
                // put back the new tag info to write it later
                self.todo.push_front(new_tag.clone());
                return Err(Exit::NextElement); // get next element from file
            }
        } else if !nv.is_creating() {
            // write new value if creating, or if List and list existed, or
            // if tag was previously deleted
            if new_tag != last_tag || !(info.is_list() || self.deleted == *last_tag) {
                return Err(Exit::NextTag);
            }
        }
        // get the new value to write (nothing to delete)
        vals.extend(self.et.get_new_value_list(&nv));
        let first = vals.first().cloned().ok_or(Exit::NextTag)?;
        let mut writable = writable_format(&info, Some(self.dir.table)).unwrap_or_default();
        let mut value = first;
        if writable == "string" {
            let (format, text) = encode_text(&vals);
            writable = format.into();
            value = Sv::str(text);
        }
        let Some(format) = format_code(&writable) else {
            self.msg = Some(format!("Bad format '{writable}' for {}", info.name()).into());
            return Err(Exit::NextElement);
        };
        Ok(NewElement { info, writable, format, value, compress: false, read_old: exists })
    }

    /// Skip the old value of a tag, or copy it if it shouldn't be changed. Returns the items
    /// of a list that are kept.
    fn replace_old(
        &mut self,
        nv: &crate::write::new_value::NvRef,
        info: &TagRef,
        mut overwrite: i64,
        el: &mut Element,
    ) -> Result<Vec<Sv>, Exit> {
        let verbose = self.et.verbose() > 1;
        let mut keep = Vec::new();
        let mut val = Sv::Undef;
        let mut original = None; // the old value as it is in the file
        if overwrite < 0 || verbose {
            // read the old value
            let mut data = self.read_old(el)?;
            original = Some(data.clone());
            // uncompress if necessary
            if el.is_compressed() {
                data = self.inflate_old(&data, el)?;
            }
            // convert according to specified format
            let format = format_name(el.format);
            val = read_mie_value(&data, format).0;
            if overwrite < 0 && val.is_defined() {
                if info.is_list() {
                    // handle list values individually
                    let items = if format.ends_with("_list") {
                        split_list(&val).into_iter().map(Sv::Str).collect()
                    } else {
                        vec![val.clone()]
                    };
                    // keep any list items that we aren't overwriting
                    keep = items.into_iter().filter(|v| self.et.is_overwriting(nv, Some(v)) == 0).collect();
                } else {
                    // test to see if we really want to overwrite the value
                    overwrite = self.et.is_overwriting(nv, Some(&val));
                }
            }
        }
        if overwrite == 0 {
            // write the old value now
            let data = original.map_or_else(|| self.read_old(el), Ok)?;
            self.write(&[&el.header, &data]);
            return Err(Exit::NextElement);
        }
        // skip the old value if we didn't read it already
        if original.is_none() && !self.seek(el.val_len) {
            self.msg = Some("Seek error".into());
        }
        if verbose {
            if let Some(units) = &el.units {
                val = Sv::from([&val.to_pstr()[..], b"(", units, b")"].concat());
            }
            self.et.verbose_value(format!("- {}:{}", self.grp1, info.name()), &val, "");
        }
        self.deleted = el.tag.clone(); // remember that we deleted this tag
        self.et.w.changed += 1; // we deleted the old value
        Ok(keep)
    }

    /// Write a new or edited element.
    fn write_element(&mut self, tag: &PStr, new: &mut NewElement) {
        let mut tag = tag.clone();
        let mut value = new.value.clone();
        // remove units from value and add to tag name if supported by this tag
        if let Some(units) = allowed_units(&new.info) {
            let text = value.to_pstr();
            let unit = match split_units(&text) {
                Some((number, unit)) => {
                    value = Sv::Str(number);
                    [b"(", &unit[..], b")"].concat()
                }
                None => {
                    // add default units
                    let unit = [b"(", &units.first().cloned().unwrap_or_default()[..], b")"].concat();
                    new.value = Sv::from([&text[..], &unit].concat());
                    unit
                }
            };
            tag = [&tag[..], &unit].concat().into();
        }
        // convert value if necessary
        let mut data = value.to_pstr();
        if !is_raw_format(&new.writable) {
            let Some(d) = write_value(&value, &new.writable.to_text(), new.info.count()) else {
                self.et.warn(format!("Error writing {tag}"));
                return;
            };
            data = d;
        }
        // compress value before writing if required
        if (new.compress || self.compress) && !self.dir.is_compressed {
            let packed = deflate(&data);
            let saved = data.len() as i64 - packed.len() as i64;
            // only use compressed data if it is smaller
            if saved > 0 {
                self.et.vprint(0, format!("  [{tag} compression saved {saved} bytes]\n"));
                new.format |= COMPRESSED;
                data = packed.into();
            } else {
                let text = format!("  [{tag} compression saved {saved} bytes -- written uncompressed]\n");
                self.et.vprint(0, text);
            }
        }
        // calculate the DataLength code
        let len = data.len() as i64;
        let (code, extended) = match len {
            0..=252 => (len as u8, Vec::new()),
            253..=0xffff => (255, set16(len).to_vec()),
            0x1_0000..=MAX_LEN => (254, set32(len).to_vec()),
            _ => {
                self.et.warn(format!("Can't write {tag} (DataLength > 2GB not yet supported)"));
                return; // don't write this tag
            }
        };
        // write this element (with leading MIE group element if not done already)
        self.write(&[&[b'~', new.format, tag.len() as u8, code], &tag, &extended, &data]);
        // we changed a tag unless just editing a subdirectory
        if !self.edit_dirs.contains_key(&id_of(&tag)) {
            self.et.verbose_value(format!("+ {}:{}", self.grp1, new.info.name()), &new.value, "");
            self.et.w.changed += 1;
        }
    }

    /// Write the end of the group, unless it is empty.
    fn write_terminator(&mut self) {
        if !self.dir.to_write.is_empty() {
            return;
        }
        let mut term = b"~\0\0\0".to_vec();
        if self.dir.parent.as_ref().is_none_or(|p| p.is_empty()) {
            // write extended terminator for file-level group
            // (include length of terminator itself minus original position)
            let len = self.dir.out.tell() + 10 - self.dir.out_pos;
            if len != 0 && len <= MAX_LEN {
                term = [b"~\0\0\x06", &set32(len)[..], &[group_format(), 4]].concat();
            }
        }
        self.write(&[&term]);
    }

    /// Write a group inside this one. False if nothing was written.
    fn write_sub_group(&mut self, group: OutGroup) -> Result<bool, ()> {
        self.msg = None;
        write_mie_group(self.et, group).map_err(|m| self.msg = Some(m))
    }

    /// Rewrite an existing group which isn't compressed.
    fn sub_group(&mut self, el: &Element) -> bool {
        let info = self.et.get_tag_info(self.dir.table, &el.tag);
        let (sub_table, dir_name) = sub_group(info.as_ref(), self.dir.table);
        let group = OutGroup {
            table: sub_table,
            name: dir_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| el.tag.clone()),
            // (this is the name of the group itself: groups without one get a longer end mark)
            parent: dir_name,
            raf: self.dir.raf.clone(),
            out: self.dir.out.clone(),
            to_write: [&self.dir.to_write[..], &group_header(el.format, &el.tag)].concat(),
            is_compressed: self.dir.is_compressed,
            out_pos: 0,
        };
        let old_order = set_order(group_order(el.format));
        let result = self.write_sub_group(group);
        set_order(old_order);
        if result == Ok(true) {
            self.dir.to_write.clear();
        }
        result.is_ok() // no problem if nothing written
    }

    /// Copy an existing element.
    fn copy(&mut self, el: &Element) -> bool {
        let Ok(data) = self.read_old(el) else { return false };
        self.write(&[&el.header, &data]);
        true
    }
}

fn id_of(tag: &PStr) -> TagId {
    TagId::from(tag)
}

/// Join strings, and encode them in the shortest way: the name of the format and the data.
fn encode_text(vals: &[Sv]) -> (String, PStr) {
    // join multiple values into a single string
    let items: Vec<PStr> = vals.iter().map(Sv::to_pstr).collect();
    let mut text = PStr::from(items.join(&0));
    let mut format = String::from("string");
    // write string as UTF-8,16 or 32 if value contains valid UTF-8 codes
    let kind = is_utf8(&text, false);
    if kind > 0 {
        format = "utf8".into();
        // write UTF-16 or UTF-32 if it is more compact
        let (set, wide) = if kind > 1 { ("UCS4", "utf32") } else { ("UTF16", "utf16") };
        let other = convert(&text, "UTF8", TextOrder::Current, set, TextOrder::Current);
        if other.len() < text.len() {
            text = other;
            format = wide.into();
        }
    }
    // write as a list if we have multiple values
    if vals.len() > 1 {
        format += "_list";
    }
    (format, text)
}

// ---- files and trailers -------------------------------------------------------------

/// Read or write a MIE file, or a trailer if the directory has the `Trailer` flag. Returns
/// 1 on success, 0 if this isn't a valid MIE file, or -1 on write error.
///
/// @perl Image::ExifTool::MIE::ProcessMIE
pub fn process_mie(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let is_trailer = dir.flag("Trailer");
    if is_trailer {
        // process as a trailer (from end of file)
        let Some((pos, end)) = find_trailer(&raf, dir.offset.unwrap_or(0)) else { return 0 };
        // seek to start of first MIE group
        if !raf.seek(pos, 0) {
            return 0;
        }
        // update DataPos and DirLen for ProcessTrailers()
        dir.data_pos = Some(pos);
        dir.dir_len = Some(end - pos);
        if dir.out_file.is_some() && et.w.del_group.get(&b"MIE"[..]).is_some_and(|n| *n != 0) {
            // delete the trailer
            et.vprint(0, "  Deleting MIE trailer\n");
            et.w.changed += 1;
            return 1;
        }
        if et.verbose() > 0 || et.is_dump() {
            et.dump_trailer(dir);
        }
    }
    let result = process_documents(et, &raf, dir.out_file.as_ref(), is_trailer);
    if let Ok(()) | Err(-1) = result {
        et.no_list = None;
        et.delete("MIE_COUNT");
        et.set_group1 = None;
    }
    result.map_or_else(|status| status, |()| 1)
}

/// Same as [`process_mie`] when used as the function for writing.
fn write_mie(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    Some(process_mie(et, dir, table).to_string().into())
}

/// Start and end of the MIE groups at the end of a file, or at a distance from it.
fn find_trailer(raf: &Raf, offset: i64) -> Option<(i64, i64)> {
    if !raf.seek(-10 - offset, 2) {
        return None;
    }
    let mut found: Option<(i64, i64)> = None;
    // read and validate last 10 bytes
    while let Some(buff) = raf.read_exact(10) {
        let m = rx!(r"~\0\0\x06.{4}(\x10|\x18)(\x04)$"; "s").captures(&buff);
        let Some(m) = m.or_else(|| rx!(r"(\x10|\x18)(\x08)$"; "s").captures(&buff)) else { break };
        set_order(if m[1] == *b"\x10" { Order::Big } else { Order::Little });
        let is_short = m[2] == *b"\x04";
        let len = if is_short { get32u(&buff, 4) } else { get64u(&buff, 0) };
        let cur_pos = raf.tell();
        if len < 12 || len > cur_pos {
            break;
        }
        // validate element header if 8-byte offset was used
        if !is_short {
            if len < 14 || !raf.seek(cur_pos - 14, 0) || raf.read(4) != b"~\0\0\x0a" {
                break;
            }
        }
        // looks like a good group, so remember start position
        let pos = cur_pos - len;
        found = Some((pos, found.map_or(cur_pos, |f| f.1)));
        // seek to 10 bytes from end of previous group
        if !raf.seek(pos - 10, 0) {
            break;
        }
    }
    found
}

/// Loop through all documents in a MIE file. The error is the value to return: 0 if this
/// isn't a MIE file, or -1 if it couldn't be written.
fn process_documents(et: &mut ExifTool, raf: &Raf, out: Option<&OutFile>, is_trailer: bool) -> Result<(), i64> {
    let mut num_docs = 0;
    loop {
        // look for "0MIE" group element
        let buff = raf.read(8);
        let mut is_creating = false;
        let mut msg = None;
        if buff.len() == 8 {
            // verify file identifier
            if let Some(m) = rx!(r"^~(\x10|\x18)\x04(.)0MIE"; "s").captures(&buff) {
                set_order(if m[1] == *b"\x10" { Order::Big } else { Order::Little });
                let len = i64::from(m[2][0]);
                // skip extended DataLength if it exists
                if len > 252 && !raf.seek(1 << (256 - len), 1) {
                    break;
                }
            } else if num_docs == 0 {
                return Err(0); // not a MIE file
            } else if buff.starts_with(b"~") {
                msg = Some("Non-standard file-level MIE element");
            } else {
                msg = Some("Invalid MIE file-level data");
            }
        } else if num_docs > 0 {
            if buff.is_empty() {
                break; // OK, all done with file
            }
            msg = Some("Truncated MIE element header");
        } else {
            if !buff.is_empty() || out.is_none() {
                return Err(0);
            }
            // we have the ability to create a MIE file from scratch
            // set byte order according to preferences
            et.set_preferred_byte_order(None);
            is_creating = true;
        }
        if let Some(m) = msg {
            // allow other trailers after MIE
            if !is_trailer {
                if out.is_some() { et.error(m) } else { et.warn(m) };
            }
            break;
        }
        // this is a new MIE document -- increment document count
        if num_docs == 0 {
            // this is a valid MIE file (unless a trailer on another file)
            et.set_file_type();
            et.no_list = Some(true); // handle lists ourself
            et.set("MIE_COUNT", Sv::hash(Hv::new()));
        }
        num_docs += 1;

        // process the MIE groups recursively, beginning with the main MIE group
        // (without Parent, so that an extended terminator is written)
        let main = table("MIE::Main");
        if let Some(out) = out {
            // initialize write directories, with MIE tags taking priority
            // (note that this may re-initialize directories when writing trailer
            //  to another type of image, but this is OK because we are done writing
            //  the other format by the time we start writing the trailer)
            et.init_write_dirs_map(&mie_map(), Some("MIE"), None);
            let group = OutGroup {
                table: main,
                name: "MIE".into(),
                parent: None,
                raf: Some(raf.clone()),
                out: out.clone(),
                to_write: [b"~", &[group_format()][..], b"\x04\xfe0MIE\0\0\0\0"].concat(),
                is_compressed: false,
                out_pos: out.tell(), // start position in output file
            };
            match write_mie_group(et, group) {
                Ok(false) if is_creating => break,
                Ok(_) => {}
                Err(m) => {
                    et.error(m);
                    return Err(-1);
                }
            }
        } else {
            let group = GroupReader {
                table: main,
                raf: raf.clone(),
                name: "MIE".into(),
                parent: None,
                was_compressed: false,
                grp1: String::new(),
                mime: None,
            };
            if let Some(m) = process_mie_group(et, group) {
                et.warn(m);
                break;
            }
        }
    }
    Ok(())
}

// @perl Image::ExifTool::MIE::HasZlib (not needed)

crate::subs! { "Image::ExifTool::MIE" =>
    Both ProcessMIE = (process_mie, write_mie);
    Check CheckMIE = check_mie;
    Lang GetLangInfo = |_, tag, lang| get_lang_info(tag, lang);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(format_name(0x18), "MIE");
        assert_eq!(format_name(0x1c), "MIE");
        assert_eq!(format_name(0x24), "string");
        assert_eq!(format_name(0x01), "undef");
        assert_eq!(format_code(b"utf16_list"), Some(0x39));
        assert_eq!(format_code(b"free"), Some(0x80));
        assert_eq!(format_code(b"int8"), None);
    }

    #[test]
    fn text_values() {
        set_order(Order::Big);
        let read = |d: &[u8], f: &str| read_mie_value(&d.into(), f).0;
        assert!(read(b"abc\0def", "string").str_eq("abc"));
        assert!(read(b"abc\0def", "utf8_list").str_eq("abc\0def"));
        assert!(read(b"\x00\xe9\x20\xac\x00", "utf16").str_eq("\u{e9}\u{20ac}"));
        // surrogates aren't combined
        assert!(read(b"\xd8\x3d\xde\x00", "utf16").str_eq(b"\xed\xa0\xbd\xed\xb8\x80"));
        assert!(read(b"\x00\x01\xf6\x00\x00\x00\x00\x00", "utf32").str_eq("\u{1f600}"));
        assert!(read(b"\x00\x01\x00\x02", "int16u").str_eq("1 2"));
        assert!(read(b"\x00", "int16u").str_eq(""));
        assert!(read(b"a\0b", "free").str_eq("a\0b"));
    }

    #[test]
    fn encoded_text() {
        set_order(Order::Little);
        let encode = |v: &[&str]| {
            let vals: Vec<Sv> = v.iter().map(|s| Sv::from(*s)).collect();
            encode_text(&vals)
        };
        assert_eq!(encode(&["abc"]), ("string".into(), "abc".into()));
        assert_eq!(encode(&["a", "b"]), ("string_list".into(), "a\0b".into()));
        assert_eq!(encode(&["caf\u{e9}"]), ("utf8".into(), "caf\u{e9}".into()));
        assert_eq!(encode(&["\u{4e2d}\u{6587}"]), ("utf16".into(), b"\x2d\x4e\x87\x65".into()));
        assert_eq!(encode(&["\u{1f600}"]).0, "utf8");
    }
}
