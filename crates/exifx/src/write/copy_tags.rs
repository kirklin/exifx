// SPDX-License-Identifier: GPL-3.0-or-later
//! `SetNewValuesFromFile`: copy tags from another file.
//!
//! The tags of the file become new values. Without arguments, all of them are copied to tags with
//! the same name. Otherwise each argument selects some tags ("XMP:all", "GPS*"), excludes them
//! ("-Comment"), or copies them to other tags ("DST<SRC" or "SRC>DST"). The source may also be text
//! with the names of tags ("DST<$Make $Model").

use super::writer::{SetArg, SetOpts};
use crate::engine::convert::valid_tag_name;
use crate::engine::extract::Source;
use crate::engine::info::{get_tag_name, is_same_id, Info};
use crate::engine::insert::Missing;
use crate::engine::value::ValueType;
use crate::engine::{shortcuts, ExifTool, FxIndexMap};
use crate::perl::{PStr, Regex, Sv};
use crate::{pcat, rx};
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// Options that also apply to the file from which tags are copied. Others have a special value,
/// see [`ExifTool::new_source`].
#[rustfmt::skip]
const SOURCE_OPTIONS: &[&str] = &[
    "ByteUnit", "Charset", "CharsetEXIF", "CharsetFileName", "CharsetID3", "CharsetIPTC",
    "CharsetPhotoshop", "Composite", "DateFormat", "Debug", "Escape",
    "ExtendedXMP", "ExtractEmbedded", "FastScan", "Filter", "FixBase", "Geolocation",
    "GeolocAltNames", "GeolocFeature", "GeolocMinPop", "GeolocMaxDist",
    "GlobalTimeShift", "GPSQuadrant", "HexTagIDs", "IgnoreGroups", "IgnoreMinorErrors",
    "IgnoreTags", "ImageHashType", "KeepUTCTime", "Lang", "LargeFileSupport",
    "LigoGPSScale", "ListItem", "MDItemTags", "MissingTagValue", "NoPDFList",
    "NoWarning", "Password", "PrintConv", "QuickTimeUTC", "RequestTags", "SaveFormat",
    "SavePath", "ScanForXMP", "StructFormat", "SystemTags", "SystemTimeRes", "TimeZone",
    "Unknown", "UserParam", "Validate", "WindowsLongPath", "WindowsWideFile", "XAttrTags",
    "XMPAutoConv",
];

/// Separates the tags of the file from those of an alternate file.
const START_OF_ALTERNATE: &str = "Warning DUMMY";

/// The options of a call while its arguments are processed.
#[derive(Clone)]
struct CopyOpts {
    /// Options for the calls of SetNewValue
    set: SetOpts,
    /// `SrcType`: form of the values in the source file
    source_type: Option<ValueType>,
}

/// What a tag is copied from.
enum Origin {
    /// Text with the names of tags, which are replaced by their values
    Text(PStr),
    /// This value ("DST=VALUE")
    Value(Option<PStr>),
    /// All tags that match
    Tags(Selection),
}

/// Tags of the source file, selected by their names and groups in lower case.
struct Selection {
    /// Name of the tag, or "*" for all tags
    name: PStr,
    /// Regular expression for a name with wildcards
    pattern: Option<Arc<Regex>>,
    /// Name and family (if this was given) of the groups that the tag must be in
    groups: Vec<(Option<i64>, PStr)>,
    /// Are these tags of an alternate file (`GROUP8`)?
    is_alternate: bool,
}

impl Selection {
    fn uses_wildcards(&self) -> bool {
        self.name == "*" || self.pattern.is_some()
    }
}

/// One of the arguments.
struct Rule {
    origin: Origin,
    /// Groups and name of the tag to set, or `None` if the tags are excluded
    dest: Option<(PStr, PStr)>,
    opts: CopyOpts,
}

/// All arguments.
#[derive(Default)]
struct Rules {
    list: Vec<Rule>,
    /// Number of values that don't come from the file
    assigned: usize,
    /// Requested tags of alternate files by group ("File1")
    alternate: FxIndexMap<PStr, Vec<PStr>>,
}

impl SetOpts {
    /// Replace those options that are set in `other`.
    fn update(&mut self, other: &SetOpts) {
        fn set<T: Clone>(old: &mut Option<T>, new: &Option<T>) {
            if new.is_some() {
                old.clone_from(new);
            }
        }
        for name in &other.unset {
            match *name {
                "Type" => self.ty = None,
                "AddValue" => self.add_value = 0,
                "DelValue" => self.del_value = 0,
                "Group" => self.group = None,
                "Replace" => self.replace = None,
                "Protected" => self.protected = 0,
                "EditOnly" => self.edit_only = false,
                "EditGroup" => self.edit_group = false,
                "Shift" => self.shift = None,
                "NoFlat" => self.no_flat = false,
                "NoShortcut" => self.no_shortcut = false,
                "ProtectSaved" => self.protect_saved = None,
                _ => self.ignore_permanent = false,
            }
        }
        set(&mut self.ty, &other.ty);
        set(&mut self.group, &other.group);
        set(&mut self.replace, &other.replace);
        set(&mut self.shift, &other.shift);
        set(&mut self.protect_saved, &other.protect_saved);
        set(&mut self.fixup, &other.fixup);
        for (old, new) in [
            (&mut self.add_value, other.add_value),
            (&mut self.del_value, other.del_value),
            (&mut self.protected, other.protected),
        ] {
            if new != 0 {
                *old = new;
            }
        }
        self.edit_only |= other.edit_only;
        self.edit_group |= other.edit_group;
        self.no_flat |= other.no_flat;
        self.no_shortcut |= other.no_shortcut;
        self.ignore_permanent |= other.ignore_permanent;
    }
}

/// `s/\s*([-+])$//`: remove a sign at the end of a name, and return it.
fn take_last_sign(tag: &mut PStr) -> Option<u8> {
    take_sign(tag, rx!(r"\s*([-+])$"))
}

/// `s/^([-+])\s*//`: remove a sign at the start of a name, and return it.
fn take_first_sign(tag: &mut PStr) -> Option<u8> {
    take_sign(tag, rx!(r"^([-+])\s*"))
}

fn take_sign(tag: &mut PStr, sign: &Regex) -> Option<u8> {
    let mut found = None;
    if let Some(rest) = sign.replace(tag, |m| {
        found = m[1].first().copied();
        PStr::EMPTY
    }) {
        *tag = rest;
    }
    found
}

/// Remove a prefix or suffix. Returns true if it was there.
fn strip(tag: &mut PStr, rest: impl FnOnce(&[u8]) -> Option<&[u8]>) -> bool {
    let rest = rest(tag).map(PStr::from);
    let found = rest.is_some();
    if let Some(rest) = rest {
        *tag = rest;
    }
    found
}

/// `NextFreeTagKey($info, $tag)`: a key that isn't used yet ("Warning", "Warning (1)"...).
///
/// @perl Image::ExifTool::NextFreeTagKey
fn next_free_key(info: &Info, tag: &str) -> PStr {
    let numbered = (1..).map(|i| PStr::from(format!("{tag} ({i})")));
    std::iter::once(tag.into()).chain(numbered).find(|k| !info.contains_key(k)).unwrap_or_default()
}

/// Add a warning to the others.
fn add_warning(info: &mut Info, warning: impl Into<Sv>) {
    let key = next_free_key(info, "Warning");
    info.insert(key, warning.into());
}

/// Is this the key of an error or warning (`/^(Error|Warning)( |$)/`)?
fn is_message(key: &[u8]) -> bool {
    [&b"Error"[..], b"Warning"].iter().any(|name| key.strip_prefix(*name).is_some_and(|r| matches!(r, [] | [b' ', ..])))
}

/// Is a message suppressed by the `NoWarning` option, with or without "[minor]" in front of it?
fn is_suppressed(et: &ExifTool, msg: &PStr) -> bool {
    let Some(pattern) = et.options.no_warning.clone().defined().filter(Sv::truthy) else { return false };
    let matches = |msg: &[u8]| Regex::cached(&pattern.to_pstr(), "").is_ok_and(|re| re.is_match(msg));
    matches(msg) || rx!(r"^\[minor\] "; "i").replace(msg, |_| PStr::EMPTY).is_some_and(|msg| matches(&msg))
}

impl ExifTool {
    /// `$self->SetNewValuesFromFile($file, @tags)`: copy tags from another file. Returns
    /// the information that was set, with an Error or Warning if something went wrong.
    ///
    /// ```no_run
    /// use exifx::write::writer::{Dest, SetArg};
    /// let mut et = exifx::ExifTool::new();
    /// // everything except for the thumbnail, and the name of the camera as the title
    /// let tags = ["all:all", "-ThumbnailImage", "XMP:Title<$Make $Model"].map(|t| SetArg::Tag(t.into()));
    /// et.set_new_values_from_file("photo.nef", &tags);
    /// et.write_info(Some("photo.jpg".into()), Dest::Overwrite, None);
    /// ```
    ///
    /// @perl Image::ExifTool::SetNewValuesFromFile
    pub fn set_new_values_from_file(&mut self, src: impl Into<Source>, tags: &[SetArg]) -> Info {
        crate::engine::binary::init_order();
        let (opts, tags) = split_options(tags);
        let mut print_conv = self.options.print_conv.clone();
        if let Some(ty) = opts.set.ty {
            // override PrintConv option with initial Type if given
            print_conv = Sv::Int((ty == ValueType::PrintConv).into());
        }
        // copy both structured and flattened tags by default (but flattened tags are "unsafe")
        // copy structures only if no tags specified (since flattened tags are "unsafe")
        let mut structs = self.struct_option();
        if structs.str_eq("2") && tags.is_empty() {
            structs = Sv::Int(1);
        }
        let mut source = self.new_source(&tags, &print_conv, &structs);
        // get all tags from source file (including MakerNotes block)
        let info = source.image_info(src, &[]);
        self.copy_tags(&mut source, info, opts, &tags, print_conv.truthy(), &structs)
    }

    /// `$self->SetNewValuesFromFile($exifTool, @tags)`: copy tags that were read with another
    /// object. Returns the same as [`ExifTool::set_new_values_from_file`].
    pub fn set_new_values_from(&mut self, source: &mut ExifTool, tags: &[SetArg]) -> Info {
        let (opts, tags) = split_options(tags);
        let mut print_conv = self.options.print_conv.clone();
        if let Some(ty) = opts.set.ty {
            print_conv = Sv::Int((ty == ValueType::PrintConv).into());
        }
        let info = source.with_options(&[("PrintConv", print_conv.clone())], |et| et.get_info_for::<&str>(&[]));
        let structs = self.struct_option();
        self.copy_tags(source, info, opts, &tags, print_conv.truthy(), &structs)
    }

    /// The `Struct` option. By default, structures are copied together with their fields.
    fn struct_option(&self) -> Sv {
        self.options.struct_.clone().defined().unwrap_or(Sv::Int(2))
    }

    /// The object that reads the file from which tags are copied.
    fn new_source(&mut self, tags: &[SetArg], print_conv: &Sv, structs: &Sv) -> ExifTool {
        let mut source = ExifTool::new();
        source.set_option("PrintConv", print_conv.clone());
        // set flag to indicate we are being called from inside SetNewValuesFromFile()
        source.set("TAGS_FROM_FILE", 1);
        // synchronize and increment the file sequence number
        source.file_sequence = self.file_sequence;
        self.file_sequence += 1;
        for name in SOURCE_OPTIONS {
            source.set_option(name, self.options.get(name).unwrap_or_default());
        }
        source.options.list_sep = self.options.list_sep.clone();
        let or = |v: &Sv, default: Sv| if v.truthy() { v.clone() } else { default };
        let is_fast = self.options.fast_scan.to_num() > 1.0;
        for (name, value) in [
            ("Binary", Sv::Int(1)),
            // copy coordinates at high resolution unless otherwise specified
            ("CoordFormat", or(&self.options.coord_format, "%d %d %.8f".into())),
            ("Duplicates", Sv::Int(1)),
            // (Exclude is set below)
            ("LimitLongValues", Sv::Int(10_000_000)), // (10 MB)
            ("ListJoin", Sv::Undef),
            ("MakerNotes", if is_fast { Sv::Undef } else { Sv::Int(1) }),
            // (must request all because the requested tags don't cover wildcards)
            ("RequestAll", or(&self.options.request_all, Sv::Int(1))),
            ("StrictDate", self.options.strict_date.clone().defined().unwrap_or(Sv::Int(1))),
            ("Struct", structs.clone()),
        ] {
            source.set_option(name, value);
        }
        let names = || tags.iter().filter_map(|t| if let SetArg::Tag(t) = t { Some(t) } else { None });
        // reset Geolocation option if we aren't copying any geolocation tags
        if self.options.geolocation.truthy() && !names().any(|t| rx!(r"\bGeolocation"; "i").is_match(t)) {
            self.vprint(0, "(resetting unnecessary Geolocation option)");
            source.options.geolocation = Sv::Undef;
        }
        source.global_time_offset = self.global_time_offset.clone();
        source.alt_exiftool = self.alt_exiftool.clone();
        let (mut excluded, mut requested) = (Vec::new(), Vec::new());
        for tag in names() {
            // avoid extracting tags that are excluded
            match rx!(r"^-(.*)").captures(tag) {
                Some(m) => excluded.push(m.pstr(1)),
                // add specified tags to list of requested tags
                None => request_source(tag, &mut requested),
            }
        }
        if !excluded.is_empty() {
            shortcuts::expand(&mut excluded, true);
            source.set_option("Exclude", list(excluded));
        }
        if !requested.is_empty() {
            source.set_option("RequestTags", list(requested));
        }
        source
    }

    /// Set new values from the tags of the source file. `print_conv` tells which kind of values
    /// `info` has.
    fn copy_tags(
        &mut self,
        source: &mut ExifTool,
        mut info: Info,
        opts: CopyOpts,
        args: &[SetArg],
        print_conv: bool,
        structs: &Sv,
    ) -> Info {
        // (go on after an error because there may be alternate files that have been read OK)
        source.value.remove(&b"Error"[..]); // delete so we can check this later
        let ty = if print_conv { ValueType::PrintConv } else { ValueType::ValueConv };
        // sort tags in file order with priority tags last
        let mut tags: Vec<PStr> = info.keys().cloned().collect();
        let order = |tag: &PStr| source.file_order.get(tag).copied().unwrap_or(0.0);
        tags.sort_by(|a, b| order(a).total_cmp(&order(b)));
        tags.sort_by_key(|tag| !tag.contains(&b' '));
        // simply transfer all tags from source image if no tags specified
        if args.is_empty() {
            self.copy_all(source, &mut info, opts, &tags, ty);
            return info;
        }
        // transfer specified tags in the proper order
        let rules = match self.parse_rules(source, opts, args) {
            Ok(rules) => rules,
            Err(message) => return Info::from_iter([("Error".into(), message.into())]),
        };
        // copy requested tags for each alternate file
        let mut alternate: Vec<_> = rules.alternate.iter().collect();
        alternate.sort_by_key(|(group, _)| *group);
        for (_, names) in alternate {
            // request specific alternate tags to load them from the other object
            let other = source.get_info_for(names);
            if !other.is_empty() {
                // add to tags list after dummy entry to signify start of tags for this file
                tags.push(START_OF_ALTERNATE.into());
                let mut keys: Vec<PStr> = other.keys().cloned().collect();
                keys.sort();
                tags.extend(keys.into_iter().rev());
                info.extend(other);
            }
        }
        // no need to search source tags if doing only assignments
        if rules.assigned == rules.list.len() {
            tags.clear();
        }
        let mut result = Info::new();
        let mut matches = find_matches(source, &info, &rules.list, &tags, &mut result);
        // loop through each argument in original order, setting new tag values
        for (i, rule) in rules.list.into_iter().enumerate() {
            let Some(dest) = rule.dest else { continue };
            match rule.origin {
                Origin::Text(text) => {
                    let val = match self.insert_source_tags(source, &text, &tags, &mut result) {
                        Some(val) => val,
                        None => continue,
                    };
                    self.copy_value(val, dest, rule.opts.set, &mut result);
                }
                Origin::Value(val) => self.copy_value(val.into(), dest, rule.opts.set, &mut result),
                Origin::Tags(selection) => {
                    let keys = matches.remove(&i).unwrap_or_default();
                    let mut copy = CopySelected { opts: rule.opts, dest, selection, ty, structs: structs.str_eq("2") };
                    for key in keys {
                        self.copy_selected_tag(source, &info, &key, &mut copy, &mut result);
                    }
                }
            }
        }
        result
    }

    /// Set new values for all tags of the source. Those that can't be set are removed from `info`.
    fn copy_all(&mut self, source: &mut ExifTool, info: &mut Info, opts: CopyOpts, tags: &[PStr], ty: ValueType) {
        // transfer maker note information to this object
        self.w.maker_note_byte_order = source.w.maker_note_byte_order;
        for tag in tags {
            // don't try to set errors or warnings
            if rx!(r"^(Error|Warning)\b").is_match(tag) {
                continue;
            }
            // get appropriate value type if necessary
            if let Some(ty) = opts.source_type.filter(|t| *t != ty) {
                info.insert(tag.clone(), source.get_value(tag, Some(ty)));
            }
            let mut opts = opts.set.clone();
            if let Some(fixup) = source.tag_extra.get(tag).and_then(|x| x.fixup.clone()) {
                opts.fixup = Some(fixup);
            }
            // set value for this tag, and delete it if we couldn't set it
            let value = info.get(tag).cloned().unwrap_or_default();
            if self.set_new_value(tag, value, &opts).0 == 0 {
                info.shift_remove(tag);
            }
        }
    }

    // ---- arguments ---------------------------------------------------------------------------

    /// Process the arguments. An error means that no tags are copied.
    fn parse_rules(
        &mut self,
        source: &ExifTool,
        mut opts: CopyOpts,
        args: &[SetArg],
    ) -> Result<Rules, &'static str> {
        let mut rules = Rules::default();
        for arg in args {
            match arg {
                // update current options
                SetArg::Opts(new) => opts.set.update(new),
                SetArg::Tag(tag) => self.parse_rule(source, tag, opts.clone(), &mut rules)?,
            }
        }
        Ok(rules)
    }

    /// Process one of the arguments, and add it to the others.
    fn parse_rule(
        &mut self,
        source: &ExifTool,
        arg: &PStr,
        mut opts: CopyOpts,
        rules: &mut Rules,
    ) -> Result<(), &'static str> {
        let mut tag = PStr::from(arg.to_ascii_lowercase()); // change tag/group names to all lower case
        // handle redirection to another tag
        let Some(m) = rx!(r"(.+?)\s*(>|<|=)(\s*)(.*)").captures(&tag) else {
            if strip(&mut tag, |t| t.strip_prefix(b"+")) {
                opts.set.replace = Some(0);
            }
            let is_excluded = strip(&mut tag, |t| t.strip_prefix(b"-"));
            let (selection, groups, name) = select(source, tag, &mut opts, None, rules);
            let mut dest = None;
            if !is_excluded {
                // use same group name for dest
                dest = Some((groups, if selection.pattern.is_some() { "*".into() } else { name }));
            } else if rules.list.is_empty() {
                // implicitly assume '*' if first entry is an exclusion
                let all = Selection {
                    name: "*".into(),
                    pattern: None,
                    groups: Vec::new(),
                    is_alternate: selection.is_alternate,
                };
                let dest = Some((PStr::EMPTY, "*".into()));
                rules.list.push(Rule { origin: Origin::Tags(all), dest, opts: opts.clone() });
            }
            rules.list.push(Rule { origin: Origin::Tags(selection), dest, opts });
            return Ok(());
        };
        let (mut dest, mut from) = (m.pstr(1), m.pstr(4));
        let mut sign = None;
        let mut origin = None;
        match &m[2] {
            b">" => {
                (from, dest) = (dest, from);
                // flag add and delete (eg. '+<' and '-<') redirections
                sign = take_last_sign(&mut from).or_else(|| take_first_sign(&mut dest));
            }
            op => {
                sign = take_last_sign(&mut dest).or(sign);
                if op == b"=" {
                    // simple assignment
                    from = pcat![m[3], from];
                    let is_empty = strip(&mut dest, |d| d.strip_suffix(b"^"));
                    origin = Some(Origin::Value(Some(from.clone()).filter(|v| is_empty || !v.is_empty())));
                    rules.assigned += 1;
                } else if from.contains(&b'$') {
                    // handle expressions: restore original case
                    // and recover leading whitespace (except for initial single space)
                    let text = rx!(r"(.+?)\s*(>|<) ?").replace(arg, |_| PStr::EMPTY);
                    origin = Some(Origin::Text(text.unwrap_or_else(|| arg.clone())));
                } else {
                    // (this allows "<+" or "<-", which is an undocumented feature)
                    sign = take_first_sign(&mut from).or(sign);
                }
            }
        }
        if strip(&mut dest, |d| d.strip_prefix(b"+")) {
            opts.set.replace = Some(0);
        }
        // validate tag name(s)
        if origin.is_none() && !valid_tag_name(&from) {
            self.warn(pcat!["Invalid tag name '", from, "'. Use '=' not '<' to assign a tag value"]);
            return Ok(());
        }
        if !valid_tag_name(&dest) {
            self.warn(pcat!["Invalid tag name '", dest, "'"]);
            return Ok(());
        }
        // translate '+' and '-' to appropriate SetNewValue option
        if let Some(sign) = sign {
            if sign == b'+' {
                opts.set.add_value = 1;
            } else {
                opts.set.del_value = 1;
            }
            opts.set.shift = Some(0); // shift if shiftable
        }
        let mut dest_groups = PStr::EMPTY;
        if let Some(m) = rx!(r"(.*):(.+)").captures(&dest) {
            (dest_groups, dest) = (m.pstr(1), m.pstr(2));
        }
        // ValueConv may be specified separately on the destination with '#'
        if strip(&mut dest, |d| d.strip_suffix(b"#")) {
            opts.set.ty = Some(ValueType::ValueConv);
        }
        // replace tag name of 'all' with '*'
        if dest == "all" {
            dest = "*".into();
        }
        let origin = match origin {
            Some(origin) => origin,
            None => {
                if strip(&mut from, |t| t.strip_prefix(b"-")) {
                    return Err("Can't redirect excluded tag");
                }
                Origin::Tags(select(source, from, &mut opts, Some(&dest), rules).0)
            }
        };
        rules.list.push(Rule { origin, dest: Some((dest_groups, dest)), opts });
        Ok(())
    }

    // ---- values ------------------------------------------------------------------------------

    /// Replace the names of tags by their values. `None` if this isn't possible, with a warning
    /// in `result`.
    fn insert_source_tags(
        &mut self,
        source: &mut ExifTool,
        text: &PStr,
        tags: &[PStr],
        result: &mut Info,
    ) -> Option<Sv> {
        let val = source.insert_tag_values(text, Some(tags), Missing::Error, None, None);
        if let Some(err) = source.value.remove(&b"Error"[..]).filter(Sv::truthy) {
            // pass on any error as a warning unless it is suppressed
            if !is_suppressed(source, &err.to_pstr()) {
                add_warning(result, err);
            }
            val.as_ref()?;
        }
        Some(val.into())
    }

    /// Set the new value of a tag to a value that isn't copied from a single tag.
    fn copy_value(&mut self, val: Sv, (groups, name): (PStr, PStr), mut opts: SetOpts, result: &mut Info) {
        if name == "*" || !has_wildcards(&name) {
            opts.protected = 1;
        }
        if groups.truthy() {
            opts.group = Some(groups);
        }
        let (count, warning) = self.set_new_value(&name, val.clone(), &opts);
        if count != 0 {
            result.insert(name, val); // tag was set successfully
        }
        // return warning if any
        if let Some(warning) = warning.filter(PStr::truthy) {
            add_warning(result, warning);
        }
    }

    /// Copy one of the selected tags.
    fn copy_selected_tag(
        &mut self,
        source: &mut ExifTool,
        info: &Info,
        tag: &PStr,
        copy: &mut CopySelected,
        result: &mut Info,
    ) {
        let val = match copy.opts.source_type.filter(|t| *t != copy.ty) {
            Some(ty) => source.get_value(tag, Some(ty)),
            None => info.get(tag).cloned().unwrap_or_default(),
        };
        let opts = &mut copy.opts.set;
        let mut show_warning = true;
        opts.group = None;
        if copy.dest.0.truthy() {
            // destination group of '*' writes to same group as source tag
            // (family 1 unless otherwise specified)
            let groups = rx!(":").split(&copy.dest.0, 0).into_iter().map(|group| {
                let Some(m) = rx!(r"^(\d*)(all|\*)$"; "i").captures(&group) else { return group };
                show_warning = false; // don't warn on wildcard destinations
                let family = if m[1].is_empty() { 1 } else { m.int(1) };
                pcat![m[1], source.get_group(tag, family)]
            });
            opts.group = Some(groups.collect::<Vec<PStr>>().join(&b':').into());
        }
        let source_tag = source.tag_info.get(tag);
        // transfer maker note information if setting this tag
        if source_tag.is_some_and(|t| t.flag("MakerNotes")) {
            opts.fixup = source.tag_extra.get(tag).and_then(|x| x.fixup.clone());
            self.w.maker_note_byte_order = source.w.maker_note_byte_order;
        }
        let mut name = &copy.dest.1;
        if *name == "*" {
            name = tag;
            show_warning = false;
        }
        if copy.selection.uses_wildcards() {
            // don't copy from protected binary tags when using wildcards
            if source_tag.is_some_and(|t| t.protected() != 0 && t.binary()) {
                return;
            }
            // don't copy to protected tags when using wildcards
            opts.protected = 0;
            // don't copy flattened tags if copying structures too when copying all
            opts.no_flat = copy.structs;
        } else {
            // allow protected tags to be copied if specified explicitly
            if !has_wildcards(name) {
                opts.protected = 1;
            }
            opts.no_flat = false;
        }
        // set value(s) for this tag
        let (count, warning) = self.set_new_value(name, val.clone(), opts);
        if let Some(warning) = warning.filter(|w| show_warning && w.truthy()) {
            add_warning(result, warning);
        }
        opts.fixup = None;
        if count != 0 {
            result.insert(tag.clone(), val); // tag was set successfully
        }
    }
}

/// An argument that copies the selected tags.
struct CopySelected {
    opts: CopyOpts,
    dest: (PStr, PStr),
    selection: Selection,
    /// Kind of the values that have been read already
    ty: ValueType,
    /// Are structures copied together with their fields?
    structs: bool,
}

fn has_wildcards(name: &[u8]) -> bool {
    name.iter().any(|b| matches!(b, b'?' | b'*'))
}

fn list(tags: Vec<PStr>) -> Sv {
    Sv::list(tags.into_iter().map(Sv::Str).collect())
}

/// Separate the options at the start of the arguments, and expand shortcuts in the names of tags.
fn split_options(args: &[SetArg]) -> (CopyOpts, Vec<SetArg>) {
    let mut opts = SetOpts { replace: Some(1), ..SetOpts::default() }; // replace existing list items by default
    let mut args = args.iter().peekable();
    while let Some(SetArg::Opts(new)) = args.next_if(|a| matches!(a, SetArg::Opts(_))) {
        opts.update(new);
    }
    let mut tags = Vec::new();
    for arg in args {
        match arg {
            SetArg::Tag(tag) => {
                let mut expanded = vec![tag.clone()];
                shortcuts::expand(&mut expanded, false);
                tags.extend(expanded.into_iter().map(SetArg::Tag));
            }
            opts => tags.push(opts.clone()),
        }
    }
    // save source type separately because it may be different than dst Type
    let source_type = opts.ty;
    (CopyOpts { set: opts, source_type }, tags)
}

/// Add the names of tags that are used as the source of an argument.
fn request_source(arg: &PStr, requested: &mut Vec<PStr>) {
    let mut tag = arg.clone();
    if let Some(m) = rx!(r"(.+?)\s*(>|<)\s*(.+)").captures(arg) {
        tag = m.pstr(if &m[2] == b">" { 1 } else { 3 });
        if &m[2] == b"<" && tag.contains(&b'$') {
            let names = rx!(r"\$\{?(?:[-\w]+:)*([-\w?*]+)").captures_iter(&tag).map(|m| m.pstr(1));
            requested.extend(names);
            return;
        }
    }
    if let Some(m) = rx!(r"(^|:)([-\w?*]+)#?$").captures(&tag) {
        requested.push(m.pstr(2));
    }
}

/// Parse the name of a source tag, which may have groups. Returns the selected tags, and the groups
/// and name to use for the destination if there is no other.
fn select(
    source: &ExifTool,
    mut tag: PStr,
    opts: &mut CopyOpts,
    dest: Option<&PStr>,
    rules: &mut Rules,
) -> (Selection, PStr, PStr) {
    let mut selection = Selection { name: PStr::EMPTY, pattern: None, groups: Vec::new(), is_alternate: false };
    let mut groups = PStr::EMPTY;
    if let Some(m) = rx!(r"(.*):(.+)").captures(&tag.clone()) {
        (groups, tag) = (m.pstr(1), m.pstr(2));
        // save family/groups in list (ignoring 'all' and '*')
        for group in groups.split(|&b| b == b':').filter(|g| !g.is_empty()) {
            let Some(m) = rx!(r"^(\d+)?(.*)").captures(group) else { continue };
            let mut family = m.get(1).map(|_| m.int(1));
            let mut name = m.pstr(2);
            if matches!(family, None | Some(0 | 7)) && strip(&mut name, |n| n.strip_prefix(b"id-")) {
                family = Some(7);
            }
            if matches!(family, None | Some(0 | 8)) && rx!(r"^file\d+$").is_match(&name) {
                family = Some(8);
                let file = name.ucfirst();
                if source.alt_exiftool.contains_key(&file) {
                    selection.is_alternate = true;
                    // save list of requested tags for this alternate file
                    rules.alternate.entry(file).or_default().push(pcat![groups, ":", tag]);
                }
            }
            if name != "*" && name != "all" {
                selection.groups.push((family, name));
            }
        }
    }
    // allow ValueConv to be specified by a '#' on the tag name
    if strip(&mut tag, |t| t.strip_suffix(b"#")) {
        opts.source_type = Some(ValueType::ValueConv);
        if dest.is_none() {
            opts.set.ty = Some(ValueType::ValueConv);
        }
    }
    // replace 'all' with '*' in tag and group names
    if tag == "all" {
        tag = "*".into();
    }
    // allow wildcards in tag names (handle differently from all tags: '*')
    if tag != "*" && has_wildcards(&tag) {
        let mut pattern = vec![b'^'];
        for &b in tag.iter() {
            match b {
                b'*' => pattern.extend_from_slice(br"[-\w]*"),
                b'?' => pattern.extend_from_slice(br"[-\w]"),
                b => pattern.push(b),
            }
        }
        pattern.push(b'$');
        selection.pattern = Regex::cached(&pattern, "").ok();
    }
    selection.name = tag.clone();
    (selection, groups, tag)
}

/// Loop through all tags in source image and save the tags for each argument. Errors and warnings are
/// added to `result`.
fn find_matches(
    source: &ExifTool,
    info: &Info,
    rules: &[Rule],
    tags: &[PStr],
    result: &mut Info,
) -> FxHashMap<usize, Vec<PStr>> {
    let mut matches: FxHashMap<usize, Vec<PStr>> = FxHashMap::default();
    let mut is_alternate = false;
    for tag in tags {
        // don't try to set errors or warnings
        if is_message(tag) {
            if *tag == START_OF_ALTERNATE {
                is_alternate = true; // start of the tags of alternate files
            } else if let Some(message) = info.get(tag) {
                result.insert(tag.clone(), message.clone());
            }
            continue;
        }
        // only set specified tags
        let name = PStr::from(get_tag_name(tag).to_ascii_lowercase());
        let mut groups = None;
        // (in reverse order so we don't set tags before an exclude)
        for (i, rule) in rules.iter().enumerate().rev() {
            let Origin::Tags(selection) = &rule.origin else { continue };
            if selection.is_alternate != is_alternate {
                continue;
            }
            // check first for matching tag
            let is_name = selection.name == name || selection.name == "*";
            if !is_name && !selection.pattern.as_ref().is_some_and(|re| re.is_match(&name)) {
                continue;
            }
            // then check for matching group
            if !selection.groups.is_empty() {
                // get lower case group names if not done already
                let groups = groups.get_or_insert_with(|| {
                    let groups = source.get_all_groups_of(tag, false).into_iter();
                    groups.map(|g| PStr::from(g.to_ascii_lowercase())).collect::<Vec<PStr>>()
                });
                let is_in = |(family, group): &(Option<i64>, PStr)| match family {
                    None => groups.contains(group),
                    Some(7) => source.get_tag_id(tag).0.is_some_and(|id| is_same_id(&id.to_pstr(), group)),
                    Some(f) => usize::try_from(*f).is_ok_and(|f| groups.get(f) == Some(group)),
                };
                if !selection.groups.iter().all(is_in) {
                    continue;
                }
            }
            if rule.dest.is_none() {
                break; // all done if we hit an exclude
            }
            // add to the list of tags matching this argument
            matches.entry(i).or_default().push(tag.clone());
        }
    }
    matches
}
