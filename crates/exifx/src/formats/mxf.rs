// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MXF.pm`: Material Exchange Format.
//!
//! The metadata is a tree of objects. Each one is stored in a local set, which has a unique ID
//! (UID) and refers to other objects by theirs. Tag IDs are universal labels (ULs).
//!
//! The support for alternate languages depends on the order of the objects: UIDs must come
//! before any text in an alternate language set, and these sets must come after the language
//! definitions.

use crate::engine::binary::{be16, be32, get16u, get32u, get64u_sv, get8u, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::registry::find_code;
use crate::engine::table::{add_tag_to_table, get_lang_info, table, Table};
use crate::engine::tag::{SubDir, TagInfo, TagRef};
use crate::engine::ExifTool;
use crate::perl::pstr::index;
use crate::perl::{self, num, CodeRef, Hv, PStr, Sv};
use crate::{pdata, psprintf, rx};
use std::collections::{HashMap, HashSet};

crate::subs! { "Image::ExifTool::MXF" =>
    Val UL = |_, a| ul(&a.first().map(Sv::to_pstr).unwrap_or_default()).into();
    Val ConvLatLon = |_, a| a.first().map(|v| conv_lat_lon(&v.to_pstr())).into();
    Process ProcessPrimer = process_primer;
    Process ProcessLocalSet = process_local_set;
    Process ProcessMXF = |et, dir, _| process_mxf(et, dir);
}

/// Universal label of the Duration tag.
const DURATION: &str = "060e2b34.0101.0102.07020201.01030000";

/// Entry in the extra information of a tag: number of the local set that contains it.
const LOCAL_SET: &str = "MXFLocalSet";

/// An object of the header metadata.
#[derive(Default)]
struct Object {
    name: PStr,
    /// UIDs of the objects below this one.
    strong_ref: Vec<PStr>,
    track_id: Option<PStr>,
    edit_rate: Option<Sv>,
    lang_code: Option<PStr>,
    /// Whether the group names have been set.
    did_groups: bool,
    /// Names of its tags in the groups 1 and 5.
    g1: Option<PStr>,
    g5: Option<PStr>,
}

/// What we need to remember until the whole file has been read.
#[derive(Default)]
struct State {
    /// Universal labels of the local tag IDs.
    primer: HashMap<i64, PStr>,
    /// Objects by UID.
    objects: HashMap<PStr, Object>,
    /// UID of the object for each local set. (An object may be in more than one local set.)
    local_sets: Vec<Option<PStr>>,
    /// UIDs of all Preface objects, which are the roots of the tree.
    prefaces: Vec<PStr>,
    /// Group 1 names by track ID.
    tracks: HashMap<PStr, PStr>,
    /// Edit rates by group 1 name.
    edit_rates: HashMap<PStr, Sv>,
    /// Keys of the durations that must be converted to seconds.
    durations: HashSet<PStr>,
    /// UIDs of the last timecode component in a source package, and in any other object.
    source_timecode: Option<PStr>,
    other_timecode: Option<PStr>,
}

/// Hexadecimal digits of some bytes, starting at a position.
fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// Hexadecimal digits of binary data in groups with the given numbers of bytes. (There are fewer
/// digits, or none, if there is too little data.)
fn hex_groups(data: &[u8], sizes: &[usize], separator: &str) -> String {
    let mut rest = data;
    let mut group = |n: &usize| {
        let (group, tail) = rest.split_at((*n).min(rest.len()));
        rest = tail;
        hex(group)
    };
    sizes.iter().map(&mut group).collect::<Vec<_>>().join(separator)
}

/// Compact GUID format of 16 bytes.
fn guid(data: &[u8]) -> String {
    hex_groups(data, &[4, 2, 2, 2, 6], "-")
}

/// Convert 16 bytes to UL format.
///
/// @perl Image::ExifTool::MXF::UL
fn ul(data: &[u8]) -> String {
    hex_groups(data, &[4, 2, 2, 4, 4], ".")
}

/// Convert latitude and/or longitude in `[d]ddmmss(N|S|E|W)` format.
///
/// @perl Image::ExifTool::MXF::ConvLatLon
fn conv_lat_lon(val: &PStr) -> PStr {
    let lat = rx!(r"(\d{2,3})(\d{2})(\d{2})([NS])").captures(val);
    let lon = rx!(r"(\d{2,3})(\d{2})(\d{2})([EW])").captures(val);
    let mut values = Vec::new();
    for m in [lat, lon].into_iter().flatten() {
        let [degrees, minutes, seconds] = [1, 2, 3].map(|i| m.int(i) as f64);
        let sign = if matches!(m.get(4), Some(b"N" | b"E")) { 1.0 } else { -1.0 };
        // (the sign isn't applied to the degrees in ExifTool either)
        values.push(Sv::Num(degrees + (minutes + seconds / 60.0) / 60.0 * sign).to_pstr());
    }
    values.join(&b' ').into()
}

/// Is this a type that [`read_mxf_value`] can read?
fn is_known_type(kind: &Option<PStr>) -> bool {
    kind.as_ref().is_some_and(|t| pdata!("MXF.pm/knownType").contains(t))
}

/// Read a value of one of the known types.
///
/// @perl Image::ExifTool::MXF::ReadMXFValue
fn read_mxf_value(et: &mut ExifTool, val: &PStr, kind: &[u8]) -> Sv {
    let len = val.len();
    match kind {
        b"UTF-16" => return et.decode(val, "UTF16").into(),
        b"ProductVersion" => {
            let number = |i| be16(val, 2 * i);
            let release = match number(4) {
                0 => "unknown",
                1 => "released",
                2 => "debug",
                3 => "patched",
                4 => "beta",
                5 => "private build",
                n => &format!("unknown {n}"),
            };
            return format!("{}.{}.{}.{} {release}", number(0), number(1), number(2), number(3)).into();
        }
        b"VersionType" => return val.iter().map(u8::to_string).collect::<Vec<_>>().join(".").into(),
        b"Timestamp" => return read_timestamp(val).into(),
        // (the lower half of an incomplete value is undefined, which makes the sum a floating point number)
        b"Position" | b"Length" if len < 8 => {
            num::warn_undef_var("$lo", "addition (+)");
            return (be32(val, 0) as f64 * 4294967296.0).into();
        }
        b"Position" | b"Length" => return get64u_sv(val, 0),
        b"Boolean" => return if *val == "\0" { "False" } else { "True" }.into(),
        b"Alt" | b"Lat" | b"Lon" if len == 4 => {
            // split into nibbles after swapping byte order (see reference 8b)
            let digits = hex(&[val[3], val[2], val[1], val[0]]);
            return read_position(&digits, kind).into();
        }
        _ => {}
    }
    let is_list = [&b"Array"[..], b"Batch"].iter().any(|what| index(kind, what, 0).is_some());
    if is_list && len > 16 {
        return read_list(et, val, kind);
    }
    match (len, kind) {
        // 32-byte types include UMID, PackageID
        (32, _) => {
            let label = hex_groups(val, &[4, 2, 2, 4], ".");
            let instance = hex_groups(&val[12..], &[1, 3], " ");
            format!("{label} {instance} {}", guid(&val[16..])).into()
        }
        // convert remaining 16-byte known types as GUID or UL
        // - this covers all UID's, UL, Label, WeakReference, StrongReference
        (16, b"UL" | b"WeakReference") => {
            // reverse high/low word if a reversed GUID is stored in a UL type
            // (see ref 8b, section 5.5.8)
            // - a GUID will have high bit of byte 8 set (reversed, this is in byte 0)
            if val[0] & 0x80 == 0 {
                return ul(val).into();
            }
            guid(&[&val[8..], &val[..8]].concat()).into()
        }
        (16, _) => guid(val).into(),
        // Note: a 64-byte extended UMID contains date/time, GPS coordinates, etc,
        // which would could be decoded here (ref 8b, section 5)...
        _ => hex(val).into(),
    }
}

/// Read a date and time.
fn read_timestamp(val: &PStr) -> PStr {
    let limits = [3000, 12, 31, 24, 59, 59, 249];
    let fields: Vec<i64> = std::iter::once(be16(val, 0)).chain((2..8).map(|i| get8u(val, i))).collect();
    if val.len() < 8 || fields.iter().zip(limits).any(|(field, limit)| *field > limit) {
        return format!("Invalid (0x{})", hex(val)).into();
    }
    // (the original has the bytes after the time in the same list)
    if val.len() > 8 {
        perl::warn("Redundant argument in sprintf\n");
    }
    let (f, milliseconds) = (&fields, fields[6] * 4);
    psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d.%.3d", f[0], f[1], f[2], f[3], f[4], f[5], milliseconds)
}

/// Convert an altitude, latitude or longitude, given as 8 hexadecimal digits.
fn read_position(digits: &str, kind: &[u8]) -> String {
    let first = digits.as_bytes().first();
    if kind == b"Alt" {
        // drop satellite information and only support altitudes up to +/-99999 m
        return match first {
            Some(b'a'..=b'c') => digits[3..].into(),
            Some(b'd'..=b'f') => format!("-{}", &digits[3..]),
            _ => format!("{digits} (from earth centre)"),
        };
    }
    // insert decimal point after 3rd character
    let val = format!("{}.{}", &digits[..3], &digits[3..]);
    match (first, kind) {
        (Some(b'f'), b"Lat") => format!("-{}", &val[1..]), // south with first digit = 0
        (Some(b'e'), b"Lon") => format!("-{}", &val[1..]), // east with first digit = 0
        (Some(b'f'), b"Lon") => format!("-1{}", &val[1..]), // east with first digit = 1
        _ => val,
    }
}

/// Read an array or a batch.
fn read_list(et: &mut ExifTool, val: &PStr, kind: &[u8]) -> Sv {
    let len = val.len() as i64;
    let (count, size) = (be32(val, 0), be32(val, 4));
    // validate data length
    if len != 8 + count * size {
        et.warn("Bad array or batch size");
    }
    // (there is no end to a list of empty items if the count is wrong)
    let count = if size == 0 { count.min(65536) } else { count.min((len - 8) / size) };
    let mut items = Vec::new();
    for i in 0..count {
        let item = val.substr(8 + i * size, size);
        items.push(if kind.starts_with(b"StrongReference") {
            guid(&item).into()
        } else if kind == b"BatchOfUL" || kind.starts_with(b"WeakReference") {
            read_mxf_value(et, &item, b"UL")
        } else {
            item.into()
        });
    }
    Sv::list(items)
}

/// Process an MXF primer (to build a lookup for translating local tag IDs).
///
/// @perl Image::ExifTool::MXF::ProcessPrimer
fn process_primer(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let data = dir.data();
    let end = dir.len();
    if end <= 8 {
        return 0;
    }
    let count = get32u(&data, 0);
    let size = get32u(&data, 4);
    if size < 18 {
        return 0;
    }
    et.verbose_dir("MXF Primer", Some(count), None);
    let verbose = et.verbose() != 0;
    let mut pos = 8;
    for i in 0..count {
        if pos + size > end {
            break;
        }
        let local = get16u(&data, pos);
        let global = ul(&data.substr(pos + 2, 16));
        pos += size;
        // print lookup details in verbose mode
        if verbose {
            et.vprint(0, format!("  | {:<3} 0x{local:04x} => '{global}'\n", format!("{i})")));
        }
        // save this entry in the primer lookup table
        et.state::<State>().primer.insert(local, global.into());
    }
    1
}

/// Mark tags of unknown format as binary data, so they are extracted with the Unknown option.
fn set_binary(tag: &TagRef, has_known_type: bool) {
    if tag.unknown() != 0 && !tag.has("Binary") {
        let has_format = tag.format().is_some_and(|f| f.truthy());
        tag.set("Binary", Sv::bool(!(has_format || has_known_type)));
    }
}

/// Information about a local set from its tags.
#[derive(Default)]
struct LocalSet {
    /// Number of this local set.
    number: i64,
    instance: Option<PStr>,
    strong_ref: Vec<PStr>,
    edit_rate: Option<Sv>,
    track_id: Option<PStr>,
    /// Language that is defined by this object.
    lang_code: Option<PStr>,
    /// Language of the text in this object.
    text_lang: Option<PStr>,
}

/// Read tags from an MXF local set.
///
/// @perl Image::ExifTool::MXF::ProcessLocalSet
fn process_local_set(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let end = dir.len();
    et.verbose_dir("MXF LocalSet", None, Some(end));
    let local_sets = &mut et.state::<State>().local_sets;
    let mut set = LocalSet { number: local_sets.len() as i64, ..LocalSet::default() };
    local_sets.push(None);
    // loop through all tags in this local set
    let mut pos = 0;
    while pos + 4 < end {
        let local = get16u(&data, pos); // get key (local tag ID)
        let len = get16u(&data, pos + 2); // get length
        pos += 4;
        if pos + len > end {
            break;
        }
        let parms = Parms { data_pos: dir.data_pos, ..Parms::at(&data, pos, len) };
        process_local_tag(et, table, local, &mut set, parms);
        pos += len;
    }
    save_object(et, set);
    1
}

/// Process a tag of a local set.
fn process_local_tag(et: &mut ExifTool, table: Table, local: i64, set: &mut LocalSet, parms: Parms) {
    let global = et.state::<State>().primer.get(&local).filter(|id| table.contains(*id)).cloned();
    let (id, extra) = match global {
        Some(id) => (Sv::from(id), format!(", Local 0x{local:04x}")),
        None => (Sv::from(local), ", NOT IN PRIMER!".into()),
    };
    let mut val = Sv::Undef;
    let mut lang_info = None;
    let mut has_known_type = false;
    // handle our MXF-specific format types
    if let Some(tag) = table.info(&id) {
        let kind = tag.str("Type");
        has_known_type = is_known_type(&kind);
        if let Some(kind) = kind.filter(|_| has_known_type) {
            let data = parms.data_pt.clone().unwrap_or_default().substr(parms.start.unwrap_or(0), parms.size.unwrap_or(0));
            val = read_mxf_value(et, &data, &kind);
            if kind.starts_with(b"StrongReference") {
                match &val {
                    Sv::Array(items) => set.strong_ref.extend(items.borrow().iter().map(Sv::to_pstr)),
                    val => set.strong_ref.push(val.to_pstr()),
                }
            }
            // remember instance UID of this local set
            if tag.name() == "InstanceUID" {
                let instance = val.to_pstr();
                // set language code for text
                // (only works if InstanceUID comes before text)
                if let Some(object) = et.state::<State>().objects.get(&instance) {
                    set.text_lang = object.lang_code.clone();
                }
                set.instance = Some(instance);
            } else if kind == "UTF-16" {
                lang_info = set.text_lang.as_ref().filter(|l| l.truthy()).and_then(|l| get_lang_info(&tag, l));
            }
        }
    }
    // get the definition the standard way to handle Unknown tags
    let tag = lang_info.or_else(|| et.get_tag_info(table, &id));
    if let Some(tag) = &tag {
        set_binary(tag, has_known_type);
    }
    let parms = Parms {
        extra: Some(extra.into()),
        tag_info: tag.clone(),
        process_proc: Some(local_set_proc()),
        ..parms
    };
    let Some(key) = et.handle_tag_with(table, &id, val, parms) else { return };
    // save information to allow later fixup of durations and group1 names
    // (necessary because we don't have all the information we need
    //  to do this on the fly when the file is parsed linearly)
    if let Some(extra) = et.tag_extra.get_mut(&key) {
        extra.set(LOCAL_SET, set.number);
    }
    let Some(tag) = tag else { return };
    let name = tag.name();
    let val = et.value.get(&key).cloned().unwrap_or_default();
    if tag.flag("IsDuration") {
        et.state::<State>().durations.insert(key);
    } else if tag.flag("LanguageCode") {
        set.lang_code = Some(val.to_pstr());
    } else if name == "EditRate" {
        set.edit_rate = Some(val);
    } else if name.ends_with(b"TrackID") {
        // save lookup to convert TrackID to our group 1 name
        let track_id = val.to_pstr();
        let tracks = &mut et.state::<State>().tracks;
        let group: PStr = format!("Track{}", tracks.len() + 1).into();
        tracks.entry(track_id.clone()).or_insert(group);
        set.track_id = Some(track_id);
    }
}

/// `\&ProcessLocalSet`
fn local_set_proc() -> CodeRef {
    find_code("Image::ExifTool::MXF::ProcessLocalSet")
}

/// Save object information now that we know the instance UID.
fn save_object(et: &mut ExifTool, set: LocalSet) {
    let Some(instance) = set.instance.filter(|i| i.truthy()) else { return };
    let name = et.dir_name.clone().unwrap_or_default();
    let state = et.state::<State>();
    // (this is used to remove duplicates later)
    if let Some(uid) = state.local_sets.get_mut(set.number as usize) {
        *uid = Some(instance.clone());
    }
    // save instance UID's of Preface's
    if name == "Preface" {
        state.prefaces.push(instance.clone());
    }
    let object = state.objects.entry(instance).or_default();
    object.strong_ref.extend(set.strong_ref);
    object.name = name;
    if set.track_id.is_some() {
        object.track_id = set.track_id;
    }
    if let Some(rate) = set.edit_rate.filter(Sv::truthy) {
        object.edit_rate = Some(rate);
    }
    if let Some(lang) = set.lang_code.filter(|l| l.truthy()) {
        object.lang_code = Some(lang);
    }
    let Some(lang) = object.lang_code.clone() else { return };
    // pre-set language code in all children
    for uid in object.strong_ref.clone() {
        let new = || Object { name: "XXX".into(), ..Object::default() };
        state.objects.entry(uid).or_insert_with(new).lang_code = Some(lang.clone());
    }
}

/// Number of objects of each name.
type NameCount = HashMap<PStr, i64>;

/// Position in the tree of objects.
struct Level {
    children: std::vec::IntoIter<PStr>,
    track_id: Option<PStr>,
    /// Is this a source package?
    is_source: bool,
    /// Names of the objects at the same level.
    name_count: NameCount,
}

/// Walks the tree of objects to set their group names.
struct Walker<'a> {
    state: &'a mut State,
    /// Names of the objects from the root, if the path is wanted.
    path: Option<Vec<PStr>>,
    name_count: NameCount,
    /// Are we in a source package?
    in_source: bool,
}

impl Walker<'_> {
    /// Set the group names of an object and all those below it. This also generates a lookup
    /// table for the edit rate based on group 1 name, and finds the timecode component with the
    /// preferred Duration value.
    ///
    /// @perl Image::ExifTool::MXF::SetGroups
    fn set_groups(&mut self, root: &PStr) {
        let mut levels = Vec::from_iter(self.enter(root, None));
        while let Some(level) = levels.last_mut() {
            // walk through remaining objects in tree
            if let Some(uid) = level.children.next() {
                let track_id = level.track_id.clone();
                levels.extend(self.enter(&uid, track_id));
                continue;
            }
            if let Some(path) = &mut self.path {
                path.pop();
                self.name_count = std::mem::take(&mut level.name_count);
            }
            if level.is_source {
                self.in_source = false;
            }
            levels.pop();
        }
    }

    /// Set the group names of an object, unless this has been done already.
    fn enter(&mut self, uid: &PStr, track_id: Option<PStr>) -> Option<Level> {
        let object = self.state.objects.get_mut(uid).filter(|o| !o.did_groups)?;
        object.did_groups = true; // avoid reprocessing this object
        object.track_id = object.track_id.take().or(track_id);
        // generate group 1 name for different tracks
        if let Some(g1) = object.track_id.as_ref().and_then(|id| self.state.tracks.get(id)) {
            object.g1 = Some(g1.clone());
            // build a lookup to determine edit rates based on group 1 name
            if let Some(rate) = &object.edit_rate {
                self.state.edit_rates.insert(g1.clone(), rate.clone());
            }
            // save the TimeCodeComponent instance UID (for determining Duration later)
            if object.name == "TimecodeComponent" {
                if self.in_source {
                    self.state.source_timecode = Some(uid.clone());
                } else {
                    self.state.other_timecode = Some(uid.clone());
                }
            }
        }
        // set flag if we are in the SourcePackage (contains our preferred TimecodeComponent)
        let is_source = object.name == "SourcePackage";
        self.in_source |= is_source;
        // generate group 5 path names if requested
        if let Some(path) = &mut self.path {
            let count = self.name_count.entry(object.name.clone()).or_default();
            *count += 1;
            path.push([&object.name[..], count.to_string().as_bytes()].concat().into());
            object.g5 = Some(path.join(&b'-').into());
        }
        Some(Level {
            children: object.strong_ref.clone().into_iter(),
            track_id: object.track_id.clone(),
            is_source,
            name_count: std::mem::take(&mut self.name_count), // use new name count for child objects
        })
    }
}

/// Convert all duration values to seconds.
///
/// @perl Image::ExifTool::MXF::ConvertDurations
fn convert_durations(et: &mut ExifTool, state: &State) {
    for first in &state.durations {
        // loop through all instances of this tag name
        let mut key = first.clone();
        for i in 1.. {
            let Some(tag) = et.tag_info.get(&key) else { break };
            // test IsDuration flag to be sure
            let g1 = et.tag_extra.get(&key).filter(|_| tag.flag("IsDuration")).and_then(|x| x.g1.as_ref());
            let rate = g1.and_then(|g1| state.edit_rates.get(g1));
            if let (Some(rate), Some(val)) = (rate, et.value.get_mut(&key)) {
                // (values that aren't numbers, such as "undef", are fatal in ExifTool)
                *val = num::div(val, rate).unwrap_or_else(|| val.clone());
            }
            key = [&first[..], format!(" ({i})").as_bytes()].concat().into();
        }
    }
}

/// Read information in an MXF file.
///
/// @perl Image::ExifTool::MXF::ProcessMXF
fn process_mxf(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // read enough to allow skipping over run-in if it exists
    let head = raf.read(65547);
    let Some(start) = index(&head, b"\x06\x0e\x2b\x34\x02\x05\x01\x01\x0d\x01\x02", 0) else { return 0 };
    et.set_file_type();
    set_byte_order("MM");
    if !raf.seek(start as i64, 0) {
        et.warn("Seek error");
        return 1;
    }
    // (the tags of the partition header add their values to this)
    et.set("MXFInfo", Sv::hash(Hv::new()));
    *et.state::<State>() = State::default();
    // set group 1 name for all tags (so we can overwrite with track number later)
    et.set_group1 = Some("MXF".into());
    let main = table("MXF::Main");
    read_items(et, dir, main, start as i64);
    let mut state = std::mem::take(et.state::<State>());
    // walk entire MXF object tree to fix family 1 group names
    let path = et.options.save_path.truthy().then(|| vec!["MXF".into()]);
    let prefaces = std::mem::take(&mut state.prefaces);
    let mut walker = Walker { state: &mut state, path, name_count: NameCount::new(), in_source: false };
    prefaces.iter().for_each(|uid| walker.set_groups(uid));
    for extra in et.tag_extra.values_mut() {
        let set = extra.get(LOCAL_SET).defined().and_then(|n| state.local_sets.get(n.to_int() as usize));
        if let Some(object) = set.and_then(|uid| state.objects.get(uid.as_ref()?)) {
            extra.g1 = object.g1.clone().or(extra.g1.take());
            extra.g5 = object.g5.clone().or(extra.g5.take());
        }
    }
    // convert Duration values to seconds based on the appropriate EditRate
    convert_durations(et, &state);
    remove_duplicates(et, main, &state);
    // clean up and return
    et.set_group1 = None;
    et.delete("MXFInfo");
    1
}

/// Remove tags to keep only the one from the most recent instance of the object, and extract
/// the best duration.
fn remove_duplicates(et: &mut ExifTool, main: Table, state: &State) {
    // determine our best Duration value
    let best = state.source_timecode.as_ref().or(state.other_timecode.as_ref());
    // process tags in reverse order to preserve the last found of each identical tag
    let order = |key: &PStr| et.file_order.get(key).copied().unwrap_or(0.0);
    let mut keys: Vec<(f64, PStr)> = et.tag_extra.keys().map(|key| (order(key), key.clone())).collect();
    keys.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut seen = HashSet::new();
    for (_, key) in keys {
        // (tags may have a different key now)
        let Some(extra) = et.tag_extra.get_mut(&key) else { continue };
        let Some(i) = extra.other.iter().position(|(k, _)| *k == LOCAL_SET) else { continue };
        let set = extra.other.remove(i).1.to_int(); // (no longer needed)
        let Some(Some(uid)) = state.local_sets.get(set as usize) else { continue };
        // get tag name without index number
        let name = key.split(|b| *b == b' ').next().unwrap_or(&key);
        if !seen.insert((PStr::from(name), uid)) {
            et.delete_tag(&key); // delete the duplicate
        } else if name == b"Duration" && Some(uid) == best {
            // save best duration value
            let val = et.value.get(&key).cloned().unwrap_or_default();
            et.handle_tag(main, DURATION, val);
        }
    }
}

/// Read the items of the file: each one has a universal label, a length and a value.
fn read_items(et: &mut ExifTool, dir: &DirInfo, main: Table, mut start: i64) -> Option<()> {
    let raf = dir.raf.as_ref()?;
    let verbose = et.verbose() != 0;
    let unknown = et.unknown() != 0;
    let mut header_end: Option<Sv> = None;
    let mut footer_pos = Sv::Undef;
    loop {
        let mut pos = raf.tell();
        let info = et.get("MXFInfo");
        // did we just finish parsing the header partition?
        if header_end.take_if(|end| pos as f64 >= end.to_num()).is_some() {
            // (only test this once)
            // all done if it was a closed and complete header
            if info.get("HeaderType").str_eq("ClosedCompleteHeader") && !verbose {
                return None;
            }
            // skip directly to footer if possible
            if footer_pos.to_num() > pos as f64 && !(verbose && unknown) {
                et.vprint(0, "[Skipping to footer. Use Unknown option to parse body partitions]\n");
                pos = num::to_iv(&footer_pos);
                raf.seek(pos, 0).then_some(())?;
            }
        }
        // read the next KLV Key and first byte of Value
        let head = raf.read_exact(17)?;
        let key = head.slice(..16); // get KLV Key (global tag ID)
        let mut len = Sv::Int(get8u(&head, 16)); // get KLV Length
        let mut len_size = 0;
        if len.to_int() >= 0x80 {
            len_size = len.to_int() & 0x7f;
            let bytes = raf.read_exact(len_size)?;
            // (more than an integer can hold if the file is damaged)
            len = bytes.iter().fold(Sv::Int(0), |n, b| num::add(&num::mul(&n, &256.into()), &i64::from(*b).into()));
        }
        // convert tag ID to ASCII UL notation
        let id = PStr::from(ul(&key));
        let mut tag = main.info(&id);
        if tag.is_none() {
            // generate some unknown set tags automatically
            let name = match id.strip_prefix(b"060e2b34.0253.0101.") {
                Some([b'0', b'd', ..]) => Some("UserOrganizationPublicUse"),
                Some([b'0', b'f', ..]) if verbose || unknown => Some("Experimental"),
                _ => None,
            };
            if let Some(name) = name {
                let new = TagInfo::new(name);
                new.set_sub_dir(Some(SubDir::table("Image::ExifTool::MXF::Main")));
                tag = Some(add_tag_to_table(main, &id, new, false));
            }
        }
        let is_unknown = tag.as_ref().is_some_and(|t| t.unknown() != 0);
        let mut val = Sv::Undef;
        let data;
        match &tag {
            Some(t) if !is_unknown && len.to_num() < 10000000.0 => {
                // save information about header/footer positions for skipping over body partitions
                let header_size = info.get("HeaderSize");
                if t.name() == "Primer" && header_size.truthy() {
                    // footer position relative to header start and only valid if non-zero
                    let footer = info.get("FooterPos");
                    if footer.truthy() {
                        footer_pos = num::add(&start.into(), &footer);
                    }
                    // header length is relative to start of Primer
                    header_end = Some(num::add(&pos.into(), &header_size));
                } else if t.flag("IsHeader") {
                    // save position of header start to allow calculation of footer position
                    start = pos;
                }
                data = raf.read_exact(len.to_int())?; // get KLV Value
                if let Some(kind) = t.str("Type").filter(|k| is_known_type(&Some(k.clone()))) {
                    val = read_mxf_value(et, &data, &kind);
                }
            }
            _ if verbose || tag.is_some() && (!is_unknown || unknown) => {
                match &tag {
                    // set Binary flag to extract all unknown-format tags as Binary data
                    Some(t) => set_binary(t, is_known_type(&t.str("Type"))),
                    None => {
                        // note: don't add unknown tags to table because we don't
                        // want them to be extracted with the Unknown option
                        let new = TagInfo::new(format!("MXF_{}", hex(&key)));
                        new.set("Description", format!("MXF {}", hex(&key)));
                        tag = Some(new.into_ref());
                    }
                }
                // read the first 64kB max
                let n = len.to_num().min(65536.0) as i64;
                data = raf.read_exact(n)?;
                val = data.clone().into();
                let more = num::sub(&len, &n.into());
                if more.truthy() {
                    raf.seek(num::to_iv(&more), 1).then_some(())?;
                }
            }
            _ => {
                raf.seek(num::to_iv(&len), 1).then_some(())?; // skip this value
                continue;
            }
        }
        let parms = Parms {
            tag_info: tag,
            data_pt: Some(data),
            data_pos: Some(pos + 17 + len_size),
            size: Some(num::to_iv(&len)),
            process_proc: Some(local_set_proc()),
            ..Parms::default()
        };
        et.handle_tag_with(main, &id, val, parms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions() {
        // (values from ExifTool)
        assert_eq!(read_position("a1234567", b"Alt"), "34567");
        assert_eq!(read_position("d1200567", b"Alt"), "-00567");
        assert_eq!(read_position("12345678", b"Alt"), "12345678 (from earth centre)");
        assert_eq!(read_position("04512345", b"Lat"), "045.12345");
        assert_eq!(read_position("f4512345", b"Lat"), "-45.12345");
        assert_eq!(read_position("e4512345", b"Lon"), "-45.12345");
        assert_eq!(read_position("f2012345", b"Lon"), "-120.12345");
    }

    #[test]
    fn labels() {
        let data: Vec<u8> = (0..32).collect();
        assert_eq!(ul(&data), "00010203.0405.0607.08090a0b.0c0d0e0f");
        assert_eq!(guid(&data[..7]), "00010203-0405-06--");
        let mut et = ExifTool::new();
        let mut read = |len: usize, kind: &str| read_mxf_value(&mut et, &data[..len].into(), kind.as_bytes()).to_text();
        let umid = "00010203.0405.0607.08090a0b 0c 0d0e0f 10111213-1415-1617-1819-1a1b1c1d1e1f";
        assert_eq!(read(32, "UMID"), umid);
        assert_eq!(read(16, "UL"), "00010203.0405.0607.08090a0b.0c0d0e0f");
        assert_eq!(read(16, "Label"), "00010203-0405-0607-0809-0a0b0c0d0e0f");
        assert_eq!(read(10, "ProductVersion"), "1.515.1029.1543 unknown 2057");
        assert_eq!(read(4, "ProductVersion"), "1.515.0.0 unknown");
        assert_eq!(read(2, "VersionType"), "0.1");
        assert_eq!(read(8, "Timestamp"), "0001:02:03 04:05:06.028");
        assert_eq!(read(7, "Timestamp"), "Invalid (0x00010203040506)");
        assert_eq!(read(1, "Boolean"), "False");
        assert_eq!(read(3, "UID"), "000102");
    }
}
