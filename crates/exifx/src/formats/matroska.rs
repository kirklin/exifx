// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Matroska.pm`: Matroska and WebM files (MKV, MKA, MKS, WEBM).

use crate::engine::binary::{get_double, get_float, set_byte_order};
use crate::engine::convert::convert_unix_time;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_lang_info, table, Table};
use crate::engine::tag::{TagInfo, TagRef};
use crate::engine::ExifTool;
use crate::perl::{num, Hv, PStr, Sv};
use crate::{psprintf, rx};
use std::cmp::Ordering;
use std::collections::HashMap;

crate::subs! { "Image::ExifTool::Matroska" =>
    Process ProcessMKV = |et, dir, _| process_mkv(et, dir);
}

/// ID of the SeekHead element.
const SEEK_HEAD: i64 = 0x14d9b74;

/// Operator in the warnings of Perl.
const CONCATENATION: &str = "concatenation (.) or string";

/// Size that stands for an unknown one.
const UNKNOWN_SIZE: Sv = Sv::Num(1e20);

/// Contents of a SimpleTag element.
#[derive(Default)]
struct SimpleTag {
    /// Values of the elements in it, by name.
    values: Hv,
    /// SimpleTag elements in it, by index in [`Reader::structs`].
    children: Vec<usize>,
}

/// Name of a tag that isn't in the table of standard tags: "ABC_DEF" -> "AbcDef".
fn standard_name(tag: &PStr) -> PStr {
    let mut name = tag.to_ascii_lowercase();
    if let Some(first) = name.first_mut() {
        first.make_ascii_uppercase();
    }
    name.retain(|b| b.is_ascii_alphanumeric() || *b == b'_');
    let name = PStr::from(name);
    let name = rx!(r"_([a-z])").replace_all(&name, |m| m.pstr(1).to_ascii_uppercase().into()).unwrap_or(name);
    if name.len() < 2 { [b"Tag_", &name[..]].concat().into() } else { name }
}

/// What applies to the tags in a SimpleTag structure: ID and name of the tag that contains it,
/// language and country.
#[derive(Clone, Default)]
struct Context {
    id: PStr,
    name: PStr,
    lang: PStr,
    country: PStr,
}

/// Handle MKV SimpleTag structure, and then those in it.
///
/// @perl Image::ExifTool::Matroska::HandleStruct
fn handle_struct(et: &mut ExifTool, structs: &[SimpleTag], root: usize) {
    let mut stack = vec![(root, Context::default())];
    while let Some((i, context)) = stack.pop() {
        let Some(simple_tag) = structs.get(i) else { continue };
        let context = handle_simple_tag(et, &simple_tag.values, context);
        // step into each contained structure
        stack.extend(simple_tag.children.iter().rev().map(|child| (*child, context.clone())));
    }
}

/// Handle the values of a SimpleTag element. Returns the context for the elements in it.
fn handle_simple_tag(et: &mut ExifTool, values: &Hv, context: Context) -> Context {
    let tags = table("Matroska::StdTag");
    let get = |name: &str| values.get(name.as_bytes()).cloned().unwrap_or_default();
    let tag = get("TagName");
    // (the original goes on with an undefined value if there is no name)
    let is_undef = tag.is_undef();
    let warn = |name: &str, op: &str| {
        if is_undef {
            num::warn_undef_var(name, op);
        }
    };
    let tag = tag.to_pstr();
    warn("$tag", "hash element");
    // create tag if necessary
    let mut info = tags.info(&tag).unwrap_or_else(|| {
        let name = standard_name(&tag);
        warn("$tag", "lc");
        warn("$tag", CONCATENATION);
        warn("$tagID", "hash element");
        et.vprint(0, [b"  [adding ", &tag[..], b" = ", &name, b"]\n"].concat());
        add_tag_to_table(tags, &tag, TagInfo::new(name), false)
    });
    let Context { id: parent_id, name: parent_name, lang, country } = context;
    let (mut id, mut name) = (tag.clone(), info.name());
    let mut has_id = !is_undef;
    if parent_id.truthy() {
        warn("$tag", CONCATENATION);
        id = [&parent_id[..], b"/", &tag].concat().into();
        name = [&parent_name[..], b"/", &name].concat().into();
        if !tags.contains(&id) {
            let copy = TagInfo::clone(&info);
            copy.set_name(name.clone());
            et.vprint(0, [b"  [adding ", &id[..], b" = ", &name, b"]\n"].concat());
            info = add_tag_to_table(tags, &id, copy, false);
            has_id = true;
        }
    }
    // (TagBinary doesn't have a value, because it is extracted as binary data)
    let val = get("TagString").or(get("TagBinary"));
    if val.is_undef() {
        return Context { id, name, lang, country };
    }
    let lang = [get("TagLanguageBCP47"), get("TagLanguage")].iter().find(|v| v.truthy()).map_or(lang, Sv::to_pstr);
    // (Note: not currently handling TagDefault attribute)
    let mut code = lang.clone();
    if country.truthy() {
        let lang = if lang.truthy() { &lang[..] } else { b"eng" }; // ('eng' is default lang)
        code = [lang, b"-", &country].concat().into();
    }
    if code.truthy() {
        if !has_id {
            warn("", CONCATENATION);
        }
        if let Some(info) = get_lang_info(&info, &code) {
            et.handle_tag(tags, info.id(), val.clone());
        }
    } else {
        if !parent_id.truthy() {
            warn("$tagID", "hash element");
        }
        et.handle_tag(tags, &id, val.clone());
    }
    warn("$tag", "string eq");
    // COUNTRY is handled as an attribute for contained tags
    if tag == "COUNTRY" {
        return Context { id: parent_id, name: parent_name, lang, country: val.to_pstr() };
    }
    Context { id, name, lang, country }
}

/// Get variable-length Matroska integer, and step to the position after it. Returns -1 for an
/// unknown/reserved value, or `None` if there is no data left. (The number may be larger than
/// any integer in damaged files.)
///
/// @perl Image::ExifTool::Matroska::GetVInt
fn get_vint(data: &[u8], pos: &mut usize) -> Option<Sv> {
    let mut next = || {
        *pos += 1;
        data.get(*pos - 1).copied()
    };
    let mut first = next()?;
    let mut len = first.leading_zeros();
    if first == 0 {
        first = next().filter(|b| *b != 0)?; // can't be this large!
        len = 7 + first.leading_zeros(); // 7 more bytes to read (we just read one)
    }
    let mask = (0x7fu32 >> first.leading_zeros()) as u8;
    let mut is_unknown = first & mask == mask;
    let mut val = Sv::Int((first & mask).into());
    let rest = data.get(*pos..*pos + len as usize)?;
    *pos += rest.len();
    for b in rest {
        is_unknown &= *b == 0xff;
        val = num::add(&num::mul(&val, &256.into()), &i64::from(*b).into());
    }
    Some(if is_unknown { Sv::Int(-1) } else { val })
}

/// `$a < $b`
fn is_less(a: &Sv, b: &Sv) -> bool {
    num::cmp(a, b) == Some(Ordering::Less)
}

/// An element that contains other elements.
struct Master {
    /// Its end in the file.
    end: Sv,
    name: PStr,
    /// SimpleTag element that contains it.
    simple_tag: Option<usize>,
}

/// How to go on after an element.
enum Next {
    /// Go on at the current position.
    Element,
    /// Stop reading the file.
    Stop,
}

/// Reads the elements of a file.
struct Reader<'a> {
    et: &'a mut ExifTool,
    raf: Raf,
    main: Table,
    /// Part of the file, and the position of the next element in it.
    buff: PStr,
    pos: usize,
    /// Position of `buff` in the file. (Sizes in damaged files may be larger than any integer.)
    data_pos: Sv,
    /// 0 to stop at the first Cluster, 1 to skip Clusters, 2 to process the entire file
    process_all: i64,
    masters: Vec<Master>,
    structs: Vec<SimpleTag>,
    /// The current SimpleTag element.
    simple_tag: Option<usize>,
    /// The group 1 name is valid until we are back at this level.
    track_indent: Option<String>,
    /// Group 1 names by TrackUID.
    tracks: HashMap<PStr, PStr>,
    num_chapters: i64,
    /// Values of the current Seek element, and the positions from all of them by name.
    seek_info: Hv,
    seek: HashMap<PStr, Sv>,
}

/// Read information from a Matroska multimedia file (MKV, MKA, MKS).
///
/// @perl Image::ExifTool::Matroska::ProcessMKV
fn process_mkv(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    if raf.read(4) != b"\x1a\x45\xdf\xa3"[..] {
        return 0;
    }
    // read in 64kB blocks (already read 4 bytes)
    let buff = raf.read(65532);
    // verify header length
    let mut pos = 0;
    let Some(header_len) = get_vint(&buff, &mut pos).map(|n| n.to_num()).filter(|n| *n > 0.0) else { return 0 };
    if pos as f64 + header_len > buff.len() as f64 {
        et.warn("Truncated Matroska header");
        return 1;
    }
    et.set_file_type();
    set_byte_order("MM");
    // set flag to process entire file (otherwise we stop at the first Cluster)
    let mut process_all = if et.verbose() != 0 || et.unknown() > 1 { 2 } else { 0 };
    if et.options.extract_embedded.truthy() {
        process_all += 1;
    }
    let track_types = Sv::hash(Hv::new());
    et.set("TrackTypes", track_types.clone()); // store Track types reference
    et.set("SeekHeadOffset", 0);
    let old_indent = et.indent.clone();
    let mut reader = Reader {
        raf,
        main: table("Matroska::Main"),
        buff,
        pos,
        data_pos: Sv::Int(4),
        process_all,
        masters: Vec::new(),
        structs: Vec::new(),
        simple_tag: None,
        track_indent: None,
        tracks: HashMap::new(),
        num_chapters: 0,
        seek_info: Hv::new(),
        seek: HashMap::new(),
        et,
    };
    // loop over all Matroska elements
    while let Some(Next::Element) = reader.read_element() {}
    et.indent = old_indent;
    et.set_group1 = None;
    // override file type if necessary based on existing track types
    let has_type = |n: &str| track_types.get(n).truthy();
    // video or complex?
    if !has_type("1") && !has_type("3") {
        if has_type("2") {
            et.override_file_type("MKA", None, None); // audio
        } else if has_type("17") {
            et.override_file_type("MKS", None, None); // subtitle
        }
    }
    1
}

impl Reader<'_> {
    /// Position of the next element in the file.
    fn file_pos(&self) -> Sv {
        num::add(&(self.pos as i64).into(), &self.data_pos)
    }

    /// Continue at another position of the file.
    fn jump_to(&mut self, pos: Sv) {
        self.buff = PStr::EMPTY;
        self.data_pos = pos;
        self.pos = 0;
    }

    /// Read more data after the current position. Returns false if there is none.
    fn read_more(&mut self, size: i64) -> bool {
        let more = self.raf.read(size);
        if more.is_empty() {
            return false;
        }
        self.buff = [self.buff.get(self.pos..).unwrap_or(&[]), &more].concat().into();
        self.data_pos = self.file_pos();
        self.pos = 0;
        true
    }

    /// Finish all master elements that end here.
    fn close_masters(&mut self) {
        let pos = self.file_pos();
        while let Some(master) = self.masters.pop_if(|m| !is_less(&pos, &m.end)) {
            if master.name == "Seek" {
                self.save_seek_info();
            }
            if let Some(simple_tag) = self.simple_tag {
                if let Some(parent) = self.masters.last().and_then(|m| m.simple_tag) {
                    // save this nested structure
                    // (a structure can't be part of itself, where ExifTool would never finish)
                    if parent != simple_tag {
                        self.structs[parent].children.push(simple_tag);
                    }
                    self.simple_tag = Some(parent);
                } else {
                    // handle completed structures now
                    handle_struct(self.et, &self.structs, simple_tag);
                    self.structs.clear();
                    self.simple_tag = None;
                }
            }
            // use INDENT to decide whether or not we are done this Track element
            if self.track_indent.as_ref().is_some_and(|i| *i == self.et.indent) {
                self.et.set_group1 = None;
            }
            self.et.indent.truncate(self.et.indent.len().saturating_sub(2));
            self.et.path.pop();
        }
    }

    /// Save the position from a Seek element.
    fn save_seek_info(&mut self) {
        let info = std::mem::take(&mut self.seek_info);
        let get = |key: &str| info.get(key.as_bytes()).filter(|v| v.is_defined());
        let (Some(id), Some(pos)) = (get("ID"), get("Position")) else { return };
        if let Some(tag) = self.main.info(id) {
            self.seek.insert(tag.name(), num::add(pos, &self.et.get("SeekHeadOffset")));
        }
    }

    /// Process the next element. Returns `None` at the end of the file.
    fn read_element(&mut self) -> Option<Next> {
        self.close_masters();
        // read more if we are getting close to the end of our buffer
        // (24 more bytes should be enough to read this element header)
        if self.pos + 24 > self.buff.len() {
            self.read_more(65536);
        }
        let id = get_vint(&self.buff, &mut self.pos).filter(|id| id.to_num() >= 0.0)?;
        if id.to_int() == SEEK_HEAD {
            self.et.set("SeekHeadOffset", self.pos as i64); // save offset of seek head
        }
        let mut size = get_vint(&self.buff, &mut self.pos)?;
        let is_unknown_size = size.to_num() < 0.0;
        if is_unknown_size {
            size = UNKNOWN_SIZE;
        }
        let end = num::add(&self.file_pos(), &size);
        if let Some(master) = self.masters.last().filter(|m| is_less(&m.end, &end)) {
            self.et.warn([b"Invalid or corrupted ", &master.name[..], b" master element"].concat());
            let pos = num::sub(&master.end, &self.data_pos);
            if let Some(pos) = usize::try_from(pos.to_int()).ok().filter(|p| *p <= self.buff.len()) {
                self.pos = pos;
            } else {
                self.jump_to(num::add(&self.data_pos, &pos));
                self.raf.seek(num::to_iv(&self.data_pos), 0).then_some(())?;
            }
            return Some(Next::Element);
        }
        let mut tag = self.et.get_tag_info(self.main, &id);
        let mut is_seek_info_only = false;
        if tag.is_none() {
            // (we need this information even if the tags aren't extracted)
            tag = self.main.info(&id).filter(|t| t.flag("SeekInfo"));
            is_seek_info_only = tag.is_some();
        }
        if let Some(t) = &tag {
            if t.is_sub_dir() && !t.flag("NotEBML") {
                // stop processing at first cluster unless we are using -v -U or -ee
                // or there are Tags after this
                if t.name() == "Cluster" && self.process_all < 2 {
                    if self.process_all == 0 {
                        return Some(if self.jump_to_tags() { Next::Element } else { Next::Stop });
                    }
                    tag = None; // just skip the Cluster when -ee is used
                } else {
                    // just fall through into the contained EBML elements
                    self.open_master(t.name(), end, &size);
                    return Some(Next::Element);
                }
            }
        } else if self.et.verbose() != 0 {
            let text = psprintf!("- Tag 0x%x (Unknown, %d bytes)\n", id.clone(), size.clone());
            self.et.vprint(0, [self.et.indent.as_bytes(), &text].concat());
        }
        if is_unknown_size {
            return None;
        }
        let missing = num::sub(&num::add(&(self.pos as i64).into(), &size), &(self.buff.len() as i64).into());
        if missing.to_num() > 0.0 {
            // just skip unknown and large data blocks
            if tag.is_none() || missing.to_num() > 10000000.0 {
                return self.skip_large_block(&missing);
            }
            // read data in multiples of 64kB
            self.read_more((missing.to_int() / 65536 + 1) * 65536);
        }
        let size = size.to_int();
        let next = self.pos + size as usize;
        if next > self.buff.len() {
            return None;
        }
        // (ignore the element if there is no tag)
        if let Some(tag) = tag {
            self.process_tag(&id, &tag, size, is_seek_info_only);
        }
        self.pos = next; // step to next element
        Some(Next::Element)
    }

    /// Jump to the Tags after the first Cluster if possible.
    fn jump_to_tags(&mut self) -> bool {
        let pos = self.seek.get(&b"Tags"[..]).filter(|pos| is_less(&self.file_pos(), pos)).cloned();
        let Some(pos) = pos.filter(|pos| self.raf.seek(num::to_iv(pos), 0)) else { return false };
        self.jump_to(pos);
        true
    }

    /// Start to process the elements in a master element.
    fn open_master(&mut self, name: PStr, end: Sv, size: &Sv) {
        self.et.indent += "| ";
        self.et.verbose_dir_num(&name, Sv::Undef, size);
        self.et.path.push(name.clone());
        self.masters.push(Master { end, name: name.clone(), simple_tag: self.simple_tag });
        if name == "SimpleTag" {
            // keep track of SimpleTag elements
            self.simple_tag = Some(self.structs.len());
            self.structs.push(SimpleTag::default());
        }
        // set Chapter# and Info family 1 group names
        let group = if name == "ChapterAtom" {
            self.num_chapters += 1;
            format!("Chapter{}", self.num_chapters)
        } else if name == "Info" && self.et.set_group1.as_ref().is_none_or(|g| !g.truthy()) {
            "Info".into()
        } else {
            return;
        };
        self.et.set_group1 = Some(group.into());
        self.track_indent = Some(self.et.indent.clone());
    }

    /// Skip a block when only part of it is in the buffer. `missing` is the number of bytes after
    /// the buffer.
    fn skip_large_block(&mut self, missing: &Sv) -> Option<Next> {
        // don't try to skip very large blocks unless LargeFileSupport is enabled
        if missing.to_num() >= f64::from(0x80000000u32) {
            let support = &self.et.options.large_file_support;
            support.truthy().then_some(())?;
            if support.str_eq("2") {
                self.et.warn("Processing large block (LargeFileSupport is 2)");
            }
        }
        self.raf.seek(num::to_iv(missing), 1).then_some(())?;
        self.jump_to(num::add(&self.data_pos, &num::add(&(self.buff.len() as i64).into(), missing)));
        Some(Next::Element)
    }

    /// Decode and extract the value of an element at the current position.
    fn process_tag(&mut self, id: &Sv, tag: &TagRef, size: i64, is_seek_info_only: bool) {
        let name = tag.name();
        let mut val = Sv::Undef;
        if let Some(format) = tag.format().filter(|f| f.truthy()) {
            val = self.read_value(&format, size);
            self.set_track_group(&name, &val);
        }
        let parms = Parms { data_pos: Some(self.data_pos.to_int()), ..Parms::at(&self.buff, self.pos as i64, size) };
        if let Some(simple_tag) = self.simple_tag.and_then(|i| self.structs.get_mut(i)) {
            simple_tag.values.insert(name, val.clone());
            self.print_info(id, tag, val, parms);
        } else if tag.flag("NoSave") {
            self.print_info(id, tag, val, parms);
        } else if let Some(key) = tag.str("SeekInfo") {
            if val.is_undef() {
                val = get_vint(&self.buff, &mut { self.pos }).into();
            }
            self.seek_info.insert(key, val.clone());
            if !is_seek_info_only {
                self.et.handle_tag_with(self.main, id, val, parms);
            }
        } else {
            self.et.handle_tag_with(self.main, id, val, parms);
        }
    }

    /// Print a value that isn't extracted (yet).
    fn print_info(&mut self, id: &Sv, tag: &TagRef, val: Sv, parms: Parms) {
        if self.et.verbose() != 0 {
            self.et.verbose_info(Some(&id.into()), Some(tag), &Parms { value: Some(val), ..parms });
        }
    }

    /// Read a value.
    fn read_value(&mut self, format: &[u8], size: i64) -> Sv {
        let data = self.buff.substr(self.pos as i64, size);
        match format {
            b"string" => data.before_null().into(),
            b"utf8" => self.et.decode(&data.before_null(), "UTF8").into(),
            b"float" => match size {
                4 => get_float(&data, 0).into(),
                8 => get_double(&data, 0).into(),
                _ => {
                    self.et.warn(format!("Illegal float size ({size})"));
                    Sv::Undef
                }
            },
            _ => {
                let append = |n: Sv, b: &u8| num::add(&num::mul(&n, &256.into()), &i64::from(*b).into());
                let mut val = data.iter().fold(Sv::Int(0), append);
                let is_date = format == b"date";
                if data.is_empty() && (is_date || format == b"signed") {
                    num::warn_undef_var("$vals[0]", "bitwise and (&)");
                }
                if (is_date || format == b"signed") && data.first().is_some_and(|b| b & 0x80 != 0) {
                    // interpret negative numbers
                    let over = data.iter().fold(Sv::Int(1), |n, _| num::mul(&n, &256.into()));
                    val = num::sub(&val, &over);
                }
                if is_date {
                    // convert dates (nanoseconds since 2001:01:01)
                    let time = num::div(&val, &Sv::Num(1e9)).unwrap_or_default();
                    // (8 leap days between 1970 and 2001)
                    let time = num::add(&time, &(((2001 - 1970) * 365 + 8) * 24 * 3600).into());
                    return [&convert_unix_time(&time, false, Some(-9))[..], b"Z"].concat().into();
                }
                val
            }
        }
    }

    /// Set the family 1 group name of tags that belong to a track.
    fn set_track_group(&mut self, name: &PStr, val: &Sv) {
        let val = val.to_pstr();
        let group = self.et.set_group1.clone().filter(|g| g.truthy());
        if name == "TrackNumber" {
            // set Track# family 1 group name for tags directly in the track
            self.et.set_group1 = Some([b"Track", &val[..]].concat().into());
            self.track_indent = Some(self.et.indent.clone());
        } else if let Some(group) = group.filter(|_| name == "TrackUID") {
            // save the Track# group associated with this TrackUID
            self.tracks.insert(val, group);
        } else if let Some(group) = self.tracks.get(&val).filter(|_| name == "TagTrackUID") {
            // set Track# group for associated SimpleTags tags
            self.et.set_group1 = Some(group.clone());
            // we're already one deeper than the level where we want to
            // reset the group name, so trigger at one indent level higher
            let indent = &self.et.indent;
            self.track_indent = Some(indent[..indent.len().saturating_sub(2)].into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_length_integers() {
        // (values and positions from ExifTool)
        let tests: &[(&[u8], &str, usize)] = &[
            (b"\x81", "1", 1),
            (b"\xff", "-1", 1),
            (b"\x40\x02", "2", 2),
            (b"\x7f\xff", "-1", 2),
            (b"\x7f\xfe", "16382", 2),
            (b"\x1a\x45\xdf\xa3", "172351395", 4),
            (b"\x01\xff\xff\xff\xff\xff\xff\xff", "-1", 8),
            (b"\x01\0\0\0\0\0\x01\x02", "258", 8),
            (b"\0\x80\0\0\0\0\0\x01\x02", "258", 9),
            (b"\0\x01\x01\0\0\0\0\0\0\0\0\0\0\0\0\0", "2.02824096036517e+31", 16),
        ];
        for (data, expected, end) in tests {
            let mut pos = 0;
            assert_eq!(get_vint(data, &mut pos).unwrap_or_default().to_text(), *expected, "{data:?}");
            assert_eq!(pos, *end, "{data:?}");
        }
        for data in [&b""[..], b"\0", b"\0\0", b"\x40", b"\0\x80\0\0"] {
            assert!(get_vint(data, &mut 0).is_none(), "{data:?}");
        }
    }

    #[test]
    fn standard_names() {
        // (names from ExifTool)
        let tests = [("ABC_DEF", "AbcDef"), ("_ABC", "Abc"), ("1_2_A", "1_2A"), ("A__B", "A_B"), ("-ab", "ab")];
        let short = [("x", "Tag_X"), ("", "Tag_"), ("_", "Tag__"), ("__a", "_A"), ("a_B", "AB"), ("A B_c", "AbC")];
        for (tag, name) in tests.into_iter().chain(short) {
            assert_eq!(standard_name(&tag.into()), name);
        }
    }
}
