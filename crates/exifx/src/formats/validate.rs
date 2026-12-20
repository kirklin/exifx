// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Validate.pm`: additional checks of metadata, done if the `Validate` option is set.
//!
//! This is mainly about EXIF: tags are checked while they are extracted (they have the
//! standard format and count, and are in the right IFD), and after everything has been read
//! (required tags exist, and others don't).

use crate::data::{Kind, Node};
use crate::engine::dirs::TagLookup;
use crate::engine::filetype::get_file_type;
use crate::engine::info::get_tag_name;
use crate::engine::table::{add_tag_to_table, raw_table, table, Table};
use crate::engine::tag::{Conv, TagId, TagInfo, TagRef};
use crate::engine::value::ValueType;
use crate::engine::{globals, ExifTool};
use crate::formats::exif::ifd::OffsetInfo;
use crate::pcat;
use crate::perl::eval::Vars;
use crate::perl::num::{warn_undef, warn_undef_var};
use crate::perl::regex::split_words;
use crate::perl::{Hv, PStr, Regex, Sv};
use crate::write::exif::validate_image_data;
use crate::{pdata, rx};
use rustc_hash::FxHashMap;

crate::subs! { "Image::ExifTool::Validate" =>
    // (called from the Validate attribute of tags)
    Val ValidateExifDate = |_, a| validate_exif_date(&a[0].to_pstr()).into();
    Val ValidateXMPDate = |_, a| validate_xmp_date(&a[0].to_pstr()).into();
}

/// Add the Validate tag to the Extra table. This is done when the module is loaded.
pub fn on_load() {
    let info = TagInfo::from_sv(&pdata!("Validate.pm/validateInfo").to_sv());
    if let Some(extra) = raw_table("Image::ExifTool::Extra") {
        add_tag_to_table(extra, "Validate", info, true);
    }
}

// ---- values ------------------------------------------------------------------------

/// `ValidateRaw($self, $tag, $val)`: check the raw value of a tag, given by its key.
///
/// @perl Image::ExifTool::Validate::ValidateRaw
pub fn validate_raw(et: &mut ExifTool, key: &PStr, val: &Sv) {
    let Some(info) = et.tag_info.get(key).cloned() else { return };
    let name = get_tag_name(key);
    // evaluate Validate code if specified
    if let Some(code) = info.str("Validate").filter(|c| !c.is_empty()) {
        run_check(et, &info, &name, &code, val);
    }
    // check for unknown values in PrintConv lookup for all standard EXIF tags
    let mut problem = None;
    let is_lookup = matches!(info.print_conv(), Some(Conv::Hash(_)));
    if is_lookup && info.table().is_some_and(|t| t.short_name() == "GPS::Main" || is_exif(t) && in_exif_spec(info.id())) {
        let print = et.get_value(key, Some(ValueType::PrintConv));
        if print.to_pstr().starts_with(b"Unknown (") {
            problem = Some("Unknown value for");
        }
    }
    if val.is_undef() {
        warn_undef_var("$val", "string eq");
    } else if val.str_eq("undef") {
        problem = Some("Undefined value for");
    }
    if let Some(p) = problem {
        let dir = et.dir_name.clone().unwrap_or_else(|| {
            warn_undef("concatenation (.) or string"); // (not in a directory)
            PStr::EMPTY
        });
        et.warn_minor(format!("{p} {dir}:{name}"), 1);
    }
}

/// Run the `Validate` code of a tag, which returns a description of the problem if there
/// is one.
fn run_check(et: &mut ExifTool, info: &TagRef, name: &PStr, code: &PStr, val: &Sv) {
    let mut vars = Vars::val(val.clone());
    vars.set("self", Sv::Et);
    vars.set("tagInfo", info);
    let code = [b"package Image::ExifTool::Validate; ", &code[..]].concat().into();
    let (problem, error) = match et.eval_src(&code, &mut vars) {
        Ok(v) => (v, globals::get_warning()),
        Err(e) => (Sv::Undef, globals::get_warning().or(Some(e))),
    };
    let group = info.table().map(|t| t.group(0)).unwrap_or_default();
    if let Some(e) = error {
        et.warn_minor(format!("Validate {group}:{name}: {e}"), 1);
    }
    if problem.truthy() {
        et.warn_minor(format!("{} for {group}:{name}", problem.to_text()), 1);
    }
}

/// `ValidateExifDate($val)`: returns the problem if a date and time isn't valid.
///
/// @perl Image::ExifTool::Validate::ValidateExifDate
pub fn validate_exif_date(val: &[u8]) -> Option<PStr> {
    if let Some(c) = rx!(r"^\d{4}:(\d{2}):(\d{2}) (\d{2}):(\d{2}):(\d{2})$").captures(val) {
        return check_date_fields((1..=5).map_while(|i| c.get(i)));
    }
    // the EXIF specification allows blank fields or an entire blank value
    let blank = val == b"    :  :     :  :  " || val == b"                   ";
    if blank { None } else { Some("Invalid date/time format".into()) }
}

/// `ValidateXMPDate($val)`: returns the problem if a date and time from XMP isn't valid. It
/// has been converted to the EXIF format.
///
/// @perl Image::ExifTool::Validate::ValidateXMPDate
pub fn validate_xmp_date(val: &[u8]) -> Option<PStr> {
    let formats = [
        rx!(r"^\d{4}$"),
        rx!(r"^\d{4}:(\d{2})$"),
        rx!(r"^\d{4}:(\d{2}):(\d{2})$"),
        rx!(r"^\d{4}:(\d{2}):(\d{2}) (\d{2}):(\d{2})()(Z|[-+](\d{2}):(\d{2}))?$"),
        rx!(r"^\d{4}:(\d{2}):(\d{2}) (\d{2}):(\d{2}):(\d{2})\.?\d*(Z|[-+](\d{2}):(\d{2}))?$"),
    ];
    match formats.iter().find_map(|re| re.captures(val)) {
        Some(c) => check_date_fields([1, 2, 3, 4, 5, 7, 8].into_iter().map_while(|i| c.get(i))),
        None => Some("Invalid date/time format".into()),
    }
}

/// Check the range of the fields of a date and time after the year: month, day, hours,
/// minutes, seconds, and hours and minutes of the time zone.
fn check_date_fields<'a>(fields: impl Iterator<Item = &'a [u8]>) -> Option<PStr> {
    let mut bad = Vec::new();
    for (val, range) in fields.zip(pdata!("@Validate.pm/validDateField").items()) {
        let limit = |i| range.at(i).map_or(0, Node::to_int);
        if !val.is_empty() && !(limit(1)..=limit(2)).contains(&Sv::from(val).to_int()) {
            bad.push(range.at(0).map_or("", Node::text));
        }
    }
    (!bad.is_empty()).then(|| format!("{} out of range", bad.join("+")).into())
}

// ---- tags of an IFD ------------------------------------------------------------------

/// `$tagTablePtr eq \%Image::ExifTool::Exif::Main`
fn is_exif(t: Table) -> bool {
    t == table("Exif::Main")
}

/// `$exifSpec{$tagID}`: is this tag in the EXIF specification?
fn in_exif_spec(id: impl Into<TagId>) -> bool {
    pdata!("Image::ExifTool::Validate::exifSpec").contains(id.into().to_pstr())
}

/// `$stdFormat{$ifd}{$tag}`: regular expression for the standard format of a tag. It is empty
/// for tags that aren't part of the DNG specification, though their ID looks like it.
fn standard_format(ifd: &str, id: i64) -> Option<&'static str> {
    let formats = pdata!("Validate.pm/stdFormat");
    formats.lookup(ifd).or_else(|| formats.lookup("IFD"))?.lookup_int(id).map(Node::text)
}

/// Is a tag expected in this type of file, or are all tags accepted in it?
fn is_expected(file_type: &PStr, id: i64) -> bool {
    let spec = pdata!("Validate.pm/otherSpec").lookup(file_type);
    spec.is_some_and(|s| s.lookup_int(id).is_some() || s.contains("All"))
}

/// Size of an EXIF format by its name.
fn exif_format_size(format: Option<PStr>) -> Option<i64> {
    let number = pdata!("Image::ExifTool::Exif::formatNumber").lookup(format?)?.to_int();
    pdata!("@Image::ExifTool::Exif::formatSize").at(number as usize).map(Node::to_int)
}

/// `ValidateExif($et, $table, $tag, $tagInfo, $lastTag, $ifd, $count, $formatStr)`: check an
/// entry of an IFD. `lookup` is the result of `GetTagInfo` for it, and `last_id` the ID of the
/// tag before it (-1 for the first one).
///
/// @perl Image::ExifTool::Validate::ValidateExif
pub fn validate_exif(
    et: &mut ExifTool,
    table: Table,
    id: i64,
    lookup: &TagLookup,
    last_id: i64,
    ifd: &str,
    count: i64,
    format: &str,
) {
    if id <= last_id {
        et.warn(format!("Entries in {ifd} are out of order"));
    }
    let entry = table.entry(id);
    let info = match lookup {
        TagLookup::Found(t) => Some(t.clone()),
        // (get definition of unknown tags if Unknown option not used)
        TagLookup::None => entry.as_ref().and_then(|e| e.single().cloned()),
        TagLookup::NeedValue => None,
    };
    // (the last definition is used if the condition of a tag depends on its value)
    let need_value = matches!(lookup, TagLookup::NeedValue);
    let any = info.clone().or_else(|| entry.filter(|_| need_value)?.as_slice().last().cloned());
    let file_type = et.str("FileType");
    let is_other_ifd = pdata!("Validate.pm/otherSpec").contains(ifd);
    let Some(tag) = any else {
        if !is_expected(&file_type, id) && !is_other_ifd {
            et.warn_minor(format!("Unknown {ifd} tag 0x{id:04x}"), 1);
        }
        return;
    };
    let name = tag.name();
    let set = |s: Option<PStr>| s.filter(|s| !s.is_empty() && *s != "0");
    let write_group = set(tag.write_group()).or_else(|| set(table.write_group()));
    let has_group = tag.is_writable() || set(tag.write_group()).is_some();
    let wrong_group = |g: &PStr| format!("Wrong IFD for 0x{id:04x} {name} (should be {g} not {ifd})");
    let std_format = standard_format(ifd, id);
    let is_known = || {
        in_exif_spec(id)
            || std_format.is_some_and(|f| !f.is_empty())
            || (0xc612..=0xcd48).contains(&id) && std_format.is_none() // (DNG tags)
    };
    if is_exif(table) && is_known() || table.short_name() == "GPS::Main" {
        if let Some(g) = &write_group {
            if *g != ifd
                && *g != "All"
                && tag.offset_pair().unwrap_or(0) == 0
                && rx!(r"^(Sub|Profile)?IFD\d*$").is_match(ifd.as_bytes()) != rx!(r"^(Sub)?IFD\d*$").is_match(g)
                && has_group
                && !rx!(r"^SRF\d+$").is_match(ifd.as_bytes())
            {
                et.warn(wrong_group(g));
            }
        }
        let expected = std_format.filter(|f| !f.is_empty()).map(PStr::from).or_else(|| set(tag.writable()));
        if let Some(f) = expected {
            let matches = Regex::cached(&[b"^", &f[..], b"$"].concat(), "").is_ok_and(|r| r.is_match(format.as_bytes()));
            if !matches
                && (!info.as_ref().is_some_and(|t| t.flag("IsOffset"))
                    || pdata!("Image::ExifTool::Exif::intFormat").contains(format))
            {
                et.warn(format!("Non-standard format ({format}) for {ifd} 0x{id:04x} {name}"));
            }
        }
    } else if pdata!("Validate.pm/stdFormatAnyIFD").lookup_int(id).is_some_and(|f| !f.bytes().is_empty()) {
        if let Some(g) = write_group.filter(|g| has_group && *g != ifd) {
            et.warn(wrong_group(&g));
        }
    } else if !is_expected(&file_type, id) && !is_other_ifd && (is_exif(table) || tag.unknown() != 0) {
        et.warn_minor(format!("Non-standard {ifd} tag 0x{id:04x} {name}"), 1);
    }
    let mut expected = tag.count().unwrap_or(0);
    if expected != 0 {
        // change expected count from read Format to Writable size
        if let (Some(read), Some(write)) = (exif_format_size(tag.format()), exif_format_size(tag.writable())) {
            expected = expected * read / write.max(1);
        }
        if expected > 0 && count != expected {
            et.warn(format!("Non-standard count ({count}) for {ifd} 0x{id:04x} {name}"));
        }
    }
}

/// `ValidateOffsetInfo($et, $offsetInfo, $dirName, $minor)`: check the offsets and sizes of image
/// data in an IFD. They are removed from the list. `minor` makes all problems minor.
///
/// @perl Image::ExifTool::Validate::ValidateOffsetInfo
pub fn validate_offset_info(et: &mut ExifTool, info: &mut OffsetInfo, dir_name: &str, minor: bool) {
    let file_size = et.value.get(&b"FileSize"[..]).map_or(0.0, Sv::to_num);
    if file_size == 0.0
        // (don't test RWZ files and some other file types)
        || et.flag("DontValidateImageData")
        // (Minolta A200 uses wrong byte order for these)
        || et.tiff_type == "MRW" && dir_name == "IFD0" && et.str("Model").starts_with(b"DiMAGE A200")
        // (don't test 3FR, RWL or RW2 files)
        || matches!(&et.tiff_type[..], b"3FR" | b"RWL" | b"RW2")
    {
        return;
    }
    validate_image_data(et, info, dir_name, false);
    // loop through all offsets
    for id in info.ids() {
        let Some((tag, val)) = info.pair(id) else { continue };
        info.remove(id);
        let pair = tag.offset_pair();
        let Some((other, other_val)) = pair.and_then(|i| info.pair(i)) else {
            if !tag.flag("NotRealPair") && pair != Some(-1) && !minor {
                let missing = if tag.flag("IsOffset") { "size" } else { "offset" };
                et.warn(format!("{dir_name}:{} is missing the corresponding {missing} tag", tag.name()));
            }
            continue;
        };
        info.remove(pair.unwrap_or_default());
        if other.flag("IsOffset") {
            check_offsets(et, (&other, &other_val), (&tag, &val), file_size, dir_name, minor);
        } else {
            check_offsets(et, (&tag, &val), (&other, &other_val), file_size, dir_name, minor);
        }
    }
}

/// Check that blocks of data are inside the file. Only the last problem is reported.
fn check_offsets(
    et: &mut ExifTool,
    (offset_tag, offsets): (&TagRef, &Sv),
    (size_tag, sizes): (&TagRef, &Sv),
    file_size: f64,
    dir_name: &str,
    minor: bool,
) {
    let numbers = |v: &Sv| -> Vec<f64> {
        split_words(&v.to_pstr()).into_iter().map(|n| Sv::from(n).to_num()).collect()
    };
    let (offsets, sizes) = (numbers(offsets), numbers(sizes));
    let mut warn = |msg: String| et.warn_minor(msg, i64::from(minor));
    let (offset_name, size_name) = (offset_tag.name(), size_tag.name());
    if offsets.len() != sizes.len() {
        let id = offset_tag.id().to_sv().to_int();
        warn(format!("Wrong number of values in {dir_name} 0x{id:04x} {offset_name}"));
        return;
    }
    for (start, size) in offsets.into_iter().zip(sizes).rev() {
        let end = start + size;
        if start == 0.0 {
            warn(format!("{dir_name}:{offset_name} is zero"));
        }
        if start == end {
            warn(format!("{dir_name}:{size_name} is zero"));
        }
        if end <= file_size {
            continue;
        }
        warn(if start < file_size {
            format!("{dir_name}:{offset_name}+{size_name} runs past end of file")
        } else if start == f64::from(u32::MAX) {
            format!("{dir_name}:{offset_name} is invalid (0xffffffff)")
        } else {
            format!("{dir_name}:{offset_name} is past end of file")
        });
        break;
    }
}

// ---- the complete file ----------------------------------------------------------------

/// `FinishValidate($et, $mkTag)`: finish the checks after everything has been read. `make_tag`
/// is set if the Validate tag was requested.
///
/// @perl Image::ExifTool::Validate::FinishValidate
pub fn finish_validate(et: &mut ExifTool, make_tag: bool) {
    let mut file_type = et.file_type.clone();
    if file_type == "TIFF" {
        file_type = et.tiff_type.clone();
    }
    if let Some(groups) = pdata!("Validate.pm/validValue").lookup(&file_type) {
        let mut groups: Vec<(&str, Node)> =
            groups.iter().map(|(g, rules)| (std::str::from_utf8(g).unwrap_or(""), rules)).collect();
        groups.sort_unstable_by_key(|g| g.0);
        for (group, rules) in groups {
            if et.found_dir.contains(group.as_bytes()) {
                validate_group(et, &file_type.to_text(), group, rules);
            }
        }
    }
    validate_extension(et, &file_type);
    // issue warning if FastScan option used
    if et.options.fast_scan.truthy() {
        et.warn("Validation incomplete because FastScan option used");
    }
    // generate Validate tag if necessary
    if make_tag {
        let count = |tag: &str| {
            let duplicates = || et.dupl_tag.get(tag.as_bytes()).copied().unwrap_or(0);
            if et.raw_value(tag).truthy() { duplicates() + 1 } else { 0 }
        };
        let (errors, warnings) = (count("Error"), count("Warning"));
        let mut minor = 0;
        let mut key = Some(PStr::from("Warning"));
        while let Some(k) = key {
            if rx!(r"^\[minor\]"; "i").is_match(&et.raw_value(&k).to_pstr()) {
                minor += 1;
            }
            key = et.next_tag_key(&k);
        }
        et.found_tag("Validate", format!("{errors} {warnings} {minor}"));
    }
}

/// Check the tags of a group against the rules for this type of file: each tag has an
/// expression that is true if its value is valid, or undef if it isn't allowed.
fn validate_group(et: &mut ExifTool, file_type: &str, group: &str, rules: Node) {
    let version = Version::new(et, group);
    let mut vals = Hv::new();
    let mut infos: FxHashMap<TagId, TagRef> = FxHashMap::default();
    // get all tags in this group
    let mut keys: Vec<PStr> = et.value.keys().cloned().collect();
    keys.sort_unstable();
    for key in keys {
        // (ignore sub-documents)
        if et.get_group(&key, 1) != group || et.tag_extra.get(&key).is_some_and(|x| x.g3.is_some()) {
            continue;
        }
        let Some(info) = et.tag_info.get(&key).cloned() else { continue };
        // remember values based on tag ID
        vals.insert(info.id().to_pstr(), et.raw_value(&key));
        if let Some(needed) = version.as_ref().and_then(|v| v.is_too_old(&info.id())) {
            let id = info.id().num() as i64;
            et.warn(format!("{group} tag 0x{id:04x} {} requires {needed} or higher", info.name()));
        }
        infos.insert(info.id(), info);
    }
    let mut ids: Vec<(i64, Node)> = rules.iter().map(|(id, rule)| (Sv::from(id).to_int(), rule)).collect();
    ids.sort_unstable_by_key(|r| r.0);
    let mut vars = Vars::new();
    vars.set_hash("val", vals.clone());
    // (once this is set it applies to all other tags of the group)
    let mut minor = 0;
    for (id, rule) in ids {
        let val = vals.get(id.to_string().as_bytes()).cloned().unwrap_or_default();
        let (mut before, mut after) = (PStr::EMPTY, String::new());
        if rule.kind() == Kind::Undef {
            if val.is_undef() {
                continue;
            }
            after = format!(" is not allowed in {file_type}");
            minor = 1;
        } else {
            vars.set("val", val.clone());
            before = match et.eval_src(&rule.to_pstr(), &mut vars) {
                Ok(r) if r.str_eq("1") => continue,
                Err(_) | Ok(Sv::Undef) => "Internal error validating".into(),
                Ok(r) if !r.str_eq("") => r.to_pstr(),
                _ if val.is_defined() => "Invalid value for".into(),
                _ => format!("Missing required {file_type}").into(),
            };
            before = format!("{before} ").into();
        }
        let info = infos.get(&TagId::Int(id)).cloned().or_else(|| {
            let main = if group == "GPS" { table("GPS::Main") } else { table("Exif::Main") };
            main.info_list(id).into_iter().next()
        });
        let name = info.map_or_else(|| "<unknown>".into(), |t| t.name());
        // (there is a warning already if the format was wrong)
        if et.get("WrongFormat").get(&format!("{group}:{name}")).truthy() {
            continue;
        }
        et.warn_minor(format!("{before}{group} tag 0x{id:04x} {name}{after}"), minor);
    }
}

/// Version of the specification that a group conforms to.
struct Version {
    /// Tag with the version: ExifVersion or GPSVersionID
    tag: &'static str,
    /// Its value, without any other characters than digits
    number: i64,
    /// Version in which each tag was introduced (1 if it isn't known)
    since: Node,
}

impl Version {
    /// `None` if there is no version for this group, or it is missing or not valid.
    fn new(et: &ExifTool, group: &str) -> Option<Version> {
        let (tag, since) = pdata!("Validate.pm/verCheck").lookup(group)?.iter().next()?;
        let tag = std::str::from_utf8(tag).ok()?;
        let digits: PStr =
            et.raw_value(tag).to_pstr().iter().copied().filter(u8::is_ascii_digit).collect::<Vec<u8>>().into();
        // (already warned if invalid version)
        (digits.len() == 4).then(|| Version { tag, number: Sv::Str(digits).to_int(), since })
    }

    /// The name and number of the version that is necessary for a tag, unless it is this one.
    fn is_too_old(&self, id: &TagId) -> Option<String> {
        let since = self.since.lookup(id.to_pstr())?.to_int();
        if since == 1 || self.number >= since {
            return None;
        }
        Some(if self.tag == "GPSVersionID" {
            let digits: Vec<String> = since.to_string().chars().map(String::from).collect();
            format!("{} {}", self.tag, digits.join("."))
        } else {
            format!("{} {since:04}", self.tag)
        })
    }
}

/// Check that the extension of the file is right for its type.
fn validate_extension(et: &mut ExifTool, file_type: &PStr) {
    let Some(name) = et.filename.clone().filter(|n| !n.is_empty()) else { return };
    let ext = rx!(r"^.*\.([^.]+)$"; "s").captures(&name).map(|c| c[1].to_ascii_uppercase()).unwrap_or_default();
    if get_file_type(&ext).is_none_or(|t| t.is_empty() || t == *file_type) {
        return;
    }
    let normal = et.raw_value("FileTypeExtension").to_pstr();
    if normal.is_empty() || normal == ext[..] {
        return;
    }
    // (it may also be an alias for the normal extension)
    let entry = pdata!("Image::ExifTool::fileTypeLookup").lookup(&ext);
    if entry.is_none_or(|e| e.kind() == Kind::List || normal != e.bytes()) {
        let ext = PStr::from(ext);
        et.warn(pcat!["File has wrong extension (should be ", normal, ", not ", ext, ")"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::table::require;

    #[test]
    fn validate_tag() {
        require("Image::ExifTool::Validate");
        let t = table("Extra").info("Validate").unwrap();
        assert_eq!(t.name(), "Validate");
        assert_eq!(t.groups().unwrap().name(0), "ExifTool");
        assert_eq!(t.hidden(), Some(0));
        assert!(matches!(t.print_conv(), Some(Conv::Hash(_))));
    }

    #[test]
    fn dates() {
        // (values from Perl)
        let bad = "Invalid date/time format";
        for (val, want) in [
            ("2020:12:31 23:59:59", ""),
            ("2020:13:00 24:60:60", "Month+Day+Hour+Minutes+Seconds out of range"),
            ("2020:12:31 23:59:59\n", ""),
            ("    :  :     :  :  ", ""),
            ("                   ", ""),
            ("2020:12:31", bad),
            ("2020-12-31 23:59:59", bad),
            ("", bad),
        ] {
            assert_eq!(validate_exif_date(val.as_bytes()).unwrap_or_default(), want, "{val}");
        }
        for (val, want) in [
            ("2020", ""),
            ("2020:00", "Month out of range"),
            ("2020:12:32", "Day out of range"),
            ("2020:12:31 24:00", "Hour out of range"),
            ("2020:12:31 23:59Z", ""),
            ("2020:12:31 23:59+15:60", "TZhr+TZmin out of range"),
            ("2020:12:31 23:59:60.123-01:00", "Seconds out of range"),
            ("2020:12:31 23:59:59.", ""),
            ("2020:12:31 23:59:59.5 Z", bad),
            ("20201231", bad),
        ] {
            assert_eq!(validate_xmp_date(val.as_bytes()).unwrap_or_default(), want, "{val}");
        }
    }

    #[test]
    fn formats() {
        assert_eq!(standard_format("ExifIFD", 0xa002), Some("int(16|32)u"));
        assert_eq!(standard_format("IFD1", 0x201), Some("int32u"));
        assert_eq!(standard_format("IFD0", 0xc640), Some(""));
        assert_eq!(standard_format("IFD0", 0xc621), None);
        assert_eq!(exif_format_size(Some("rational64s".into())), Some(8));
        assert_eq!(exif_format_size(Some("utf8".into())), Some(1));
        assert_eq!(exif_format_size(Some("1".into())), None);
        assert!(is_expected(&"NEF".into(), 0x9216) && !is_expected(&"NEF".into(), 0x9215));
        assert!(is_expected(&"RW2".into(), 1) && !is_expected(&"JPEG".into(), 1));
        assert!(in_exif_spec(0x100) && !in_exif_spec(0x105));
    }
}
