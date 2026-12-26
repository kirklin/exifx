// SPDX-License-Identifier: GPL-3.0-or-later
//! Additional checks of metadata, which are done if the `Validate` option is set.
//!
//! This is mainly about EXIF: tags are checked while they are extracted (they have the
//! standard format and count, and are in the right IFD), and after everything has been read
//! (required tags exist, and others don't).

use crate::value::ToSize;
use crate::{rx, strcat};
use crate::engine::{globals, ExifTool};
use crate::engine::dirs::TagLookup;
use crate::engine::filetype::{get_file_type, same_as};
use crate::engine::info::get_tag_name;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::{TagId, TagInfo, TagRef};
use crate::engine::value::ValueType;
use crate::formats::exif::ifd::OffsetInfo;
use crate::regex::{split_words, Regex};
use crate::tables::Cx;
use crate::tables::def::{info, Attr, Data, Info, Lookup};
use crate::tables::exif::{FORMAT_NUMBER, FORMAT_SIZE, INT_FORMAT};
use crate::tables::validate::{EXIF_SPEC, OTHER_SPEC, STD_FORMAT, STD_FORMAT_ANY_IFD, VER_CHECK};
use crate::value::{num_eq, pow, re, Hv, LookUp, Str, Value};
use crate::value::num::{warn_undef, warn_undef_var};
use crate::warnings::collect_warnings;
use crate::write::exif::validate_image_data;
use rustc_hash::FxHashMap;

/// The tag with the numbers of errors, warnings and minor warnings.
static RESULT: Info = info(
    "Validate",
    &[
        Attr::Group0("ExifTool"),
        Attr::Group1("ExifTool"),
        Attr::Group2("ExifTool"),
        Attr::Set("Hidden", Data::Int(0)),
        Attr::PrintLookup(&Lookup {
            texts: &[("0 0 0", "OK")],
            other: Some(|v, _, _| describe_result(&v.to_text()).into()),
            ..Lookup::EMPTY
        }),
    ],
);

/// Text for the numbers of errors, warnings and minor warnings.
fn describe_result(numbers: &str) -> String {
    let mut numbers = numbers.split_whitespace().map(|n| n.parse().unwrap_or(0));
    let [errors, warnings, minor]: [u64; 3] = std::array::from_fn(|_| numbers.next().unwrap_or(0));
    let count = |n: u64, what: &str| match n {
        0 => None,
        1 => Some(format!("1 {what}")),
        _ => Some(format!("{n} {what}s")),
    };
    let mut parts: Vec<String> = [count(errors, "Error"), count(warnings, "Warning")].into_iter().flatten().collect();
    if let Some(last) = parts.last_mut().filter(|_| minor > 0) {
        *last += &match minor {
            1 if warnings == 1 => " (minor)".to_string(),
            _ if warnings == minor => " (all minor)".to_string(),
            _ => format!(" ({minor} minor)"),
        };
    }
    parts.join(" and ")
}

/// Add the tag with the result to the ones that ExifTool generates. This is done when the module is loaded.
pub fn add_result_tag() {
    add_tag_to_table(table("Extra"), "Validate", TagInfo::of(&RESULT), true);
}

/// Names and ranges of the fields of a date and time after the year.
const DATE_FIELDS: [(&str, i64, i64); 7] = [
    ("Month", 1, 12),
    ("Day", 1, 31),
    ("Hour", 0, 23),
    ("Minutes", 0, 59),
    ("Seconds", 0, 59),
    ("TZhr", 0, 14),
    ("TZmin", 0, 59),
];

/// What a tag must be like in a type of file.
enum Rule {
    /// The tag isn't allowed.
    Absent,
    /// The value is valid if this returns true. The other values in the group are known, too.
    Check(fn(&Value, &Hv) -> bool),
    /// Same as `Check`, but this returns the start of the message if the value isn't valid. It is empty for the usual one.
    Describe(fn(&Value, &Hv) -> Option<&'static str>),
}

use Rule::{Absent, Check, Describe};

const EXISTS: Rule = Check(|v, _| v.is_defined());
const COLOR_SPACE: Rule = Check(|v, _| num_eq(v, 1) || num_eq(v, 0xffff));
const GPS_VERSION: Rule = Check(|v, _| v.is_defined() && re!(r"^\d \d \d \d$").is_match(v));

/// Rules for the tags in each group of a type of file.
static RULES: [(&str, &[(&str, &[(i64, Rule)])]); 2] = [
    ("JPEG", &[
        ("ExifIFD", &[
            (0x9000, Check(|v, _| v.is_defined() && re!(r"^\d{4}$").is_match(v))), // ExifVersion
            (0x9101, EXISTS), // ComponentsConfiguration
            (0xa001, COLOR_SPACE), // ColorSpace
            (0xa002, EXISTS), // PixelXDimension
            (0xa003, EXISTS), // PixelYDimension
        ]),
        ("GPS", &[
            (0x0000, GPS_VERSION), // GPSVersionID
            // GPSProcessingMethod
            (0x001b, Check(|v, _| v.is_undef() || re!("^(GPS|CELLID|WLAN|MANUAL)$").is_match(v))),
        ]),
        ("IFD0", &[
            (0x0100, Absent), // ImageWidth
            (0x0101, Absent), // ImageLength
            (0x0102, Absent), // BitsPerSample
            (0x0103, Absent), // Compression
            (0x0106, Absent), // PhotometricInterpretation
            (0x0111, Absent), // StripOffsets
            (0x0115, Absent), // SamplesPerPixel
            (0x0116, Absent), // RowsPerStrip
            (0x0117, Absent), // StripByteCounts
            (0x011c, Absent), // PlanarConfiguration
            (0x0201, Absent), // JPEGInterchangeFormat
            (0x0202, Absent), // JPEGInterchangeFormatLength
            (0x0212, Absent), // YCbCrSubSampling
            (0x0213, Check(|v, _| re!("^[12]$").is_match(v))), // YCbCrPositioning
        ]),
        ("IFD1", &[
            (0x0100, Absent),
            (0x0101, Absent),
            (0x0102, Absent),
            (0x0103, Check(|v, _| num_eq(v, 6))),
            (0x0106, Absent),
            (0x0111, Absent),
            (0x0115, Absent),
            (0x0116, Absent),
            (0x0117, Absent),
            (0x011a, EXISTS), // XResolution
            (0x011b, EXISTS), // YResolution
            (0x011c, Absent),
            (0x0128, Check(|v, _| re!("^[123]$").is_match(v))), // ResolutionUnit
            (0x0201, EXISTS),
            (0x0202, EXISTS),
            (0x0212, Absent),
        ]),
        ("InteropIFD", &[]),
    ]),
    ("TIFF", &[
        ("ExifIFD", &[
            (0x9000, EXISTS), // ExifVersion
            (0x9101, Absent), // ComponentsConfiguration
            (0x9102, Absent), // CompressedBitsPerPixel
            (0xa000, EXISTS), // FlashpixVersion
            (0xa001, COLOR_SPACE),
            (0xa002, Absent),
            (0xa003, Absent),
        ]),
        ("GPS", &[(0x0000, GPS_VERSION), (0x001b, Check(|v, _| re!("^(GPS|CELLID|WLAN|MANUAL)$").is_match(v)))]),
        ("IFD0", &[
            (0x0100, EXISTS),
            (0x0101, EXISTS),
            (0x0103, Check(|v, vals| {
                let bits = other(vals, 0x102);
                v.is_undef()
                    || re!("^(1|5|6|32773)$").is_match(v)
                    || num_eq(v, 2) && (bits.is_undef() || num_eq(&bits, 1))
            })),
            (0x0106, Check(|v, _| re!("^[0123]$").is_match(v))),
            (0x0111, EXISTS),
            (0x0115, Check(|v, vals| {
                let interpretation = other(vals, 0x106).truthy_or(0);
                let extra_samples = other(vals, 0x152);
                let extra = if extra_samples.truthy() { split_words(&extra_samples.to_str()).len() as i64 } else { 0 };
                if num_eq(&interpretation, 2) || num_eq(&interpretation, 6) {
                    num_eq(v, 3 + extra)
                } else if num_eq(&interpretation, 5) {
                    num_eq(v, 4 + extra)
                } else {
                    true
                }
            })),
            (0x0116, EXISTS),
            (0x0117, EXISTS),
            (0x011a, EXISTS),
            (0x011b, EXISTS),
            (0x0128, Check(|v, _| v.is_undef() || re!("^[123]$").is_match(v))),
            (0x0140, Describe(|v, vals| { // ColorMap
                let interpretation = other(vals, 0x106);
                if (interpretation.is_defined() && num_eq(&interpretation, 3)) != v.is_defined() {
                    return Some("");
                }
                let is_valid = v.is_undef() || num_eq(6 * pow(2, other(vals, 0x102).truthy_or(0)), v.len() as i64);
                (!is_valid).then_some("Invalid count for")
            })),
            (0x0201, Absent),
            (0x0202, Absent),
        ]),
        ("InteropIFD", &[(0x0001, Absent)]),
    ]),
];

/// The value of another tag in the group.
fn other(vals: &Hv, id: i64) -> Value {
    vals.get(id.to_string().as_bytes()).cloned().unwrap_or_default()
}

// ---- values ------------------------------------------------------------------------

/// Check the raw value of a tag, given by its key.
pub fn validate_raw(et: &mut ExifTool, key: &Str, val: &Value) {
    let Some(info) = et.tag_info.get(key).cloned() else { return };
    let name = get_tag_name(key);
    run_check(et, &info, &name, val);
    // check for unknown values in PrintConv lookup for all standard EXIF tags
    let mut problem = None;
    let is_lookup = info.print_conv().is_some_and(|conv| conv.is_lookup());
    if is_lookup && info.table().is_some_and(|t| t.name() == "GPS::Main" || is_exif(t) && in_exif_spec(info.id())) {
        let print = et.get_value(key, Some(ValueType::PrintConv));
        if print.to_str().starts_with(b"Unknown (") {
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
            Str::EMPTY
        });
        et.warn_minor(format!("{p} {dir}:{name}"), 1);
    }
}

/// Do the check that belongs to a tag, if there is one. It returns a description of the problem.
fn run_check(et: &mut ExifTool, info: &TagRef, name: &Str, val: &Value) {
    let Some(check) = info.validate() else { return };
    let val = val.or_missing("$val").clone();
    let (problem, error) = match Cx::of(et, info).convert(check, &val) {
        Ok(v) => (v, globals::get_warning()),
        Err(e) => (Value::Undef, globals::get_warning().or(Some(e))),
    };
    let group = info.table().map(|t| t.group(0)).unwrap_or_default();
    if let Some(e) = error {
        et.warn_minor(format!("Validate {group}:{name}: {e}"), 1);
    }
    if problem.truthy() {
        et.warn_minor(format!("{} for {group}:{name}", problem.to_text()), 1);
    }
}

/// Returns the problem if a date and time isn't valid.
pub fn validate_exif_date(val: &[u8]) -> Option<Str> {
    if let Some(c) = rx!(r"^\d{4}:(\d{2}):(\d{2}) (\d{2}):(\d{2}):(\d{2})$").captures(val) {
        return check_date_fields((1..=5).map_while(|i| c.get(i)));
    }
    // the EXIF specification allows blank fields or an entire blank value
    let blank = val == b"    :  :     :  :  " || val == b"                   ";
    if blank { None } else { Some("Invalid date/time format".into()) }
}

/// Returns the problem if a date and time from XMP isn't valid. It
/// has been converted to the EXIF format.
pub fn validate_xmp_date(val: &[u8]) -> Option<Str> {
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
fn check_date_fields<'a>(fields: impl Iterator<Item = &'a [u8]>) -> Option<Str> {
    let mut bad = Vec::new();
    for (val, (name, min, max)) in fields.zip(DATE_FIELDS) {
        if !val.is_empty() && !(min..=max).contains(&Value::from(val).to_int()) {
            bad.push(name);
        }
    }
    (!bad.is_empty()).then(|| format!("{} out of range", bad.join("+")).into())
}

// ---- tags of an IFD ------------------------------------------------------------------

fn is_exif(t: Table) -> bool {
    t == table("Exif::Main")
}

/// Is this tag in the EXIF specification?
fn in_exif_spec(id: impl Into<TagId>) -> bool {
    EXIF_SPEC.has(id.into().to_str())
}

/// Regular expression for the standard format of a tag. It is empty
/// for tags that aren't part of the DNG specification, though their ID looks like it.
fn standard_format(ifd: &str, id: i64) -> Option<&'static str> {
    STD_FORMAT.look_up(ifd).or_else(|| STD_FORMAT.look_up("IFD"))?.look_up(id)
}

/// Is a tag expected in this type of file, or are all tags accepted in it?
fn is_expected(file_type: &Str, id: i64) -> bool {
    OTHER_SPEC.look_up(file_type).is_some_and(|ids| ids.is_none_or(|ids| ids.has(id)))
}

/// Size of an EXIF format by its name.
fn exif_format_size(format: Option<Str>) -> Option<i64> {
    let number = FORMAT_NUMBER.look_up(format?)?;
    FORMAT_SIZE.get(number.to_size()).copied().flatten()
}

/// Check an entry of an IFD. `lookup` is the definition of the tag, and `last_id` the ID of the tag before it (-1 for the
/// first one).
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
    let is_other_ifd = OTHER_SPEC.has(ifd);
    let Some(tag) = any else {
        if !is_expected(&file_type, id) && !is_other_ifd {
            et.warn_minor(format!("Unknown {ifd} tag 0x{id:04x}"), 1);
        }
        return;
    };
    let name = tag.name();
    let set = |s: Option<Str>| s.filter(|s| !s.is_empty() && *s != "0");
    let write_group = set(tag.write_group()).or_else(|| set(table.write_group()));
    let has_group = tag.is_writable() || set(tag.write_group()).is_some();
    let wrong_group = |g: &Str| format!("Wrong IFD for 0x{id:04x} {name} (should be {g} not {ifd})");
    let std_format = standard_format(ifd, id);
    let is_known = || {
        in_exif_spec(id)
            || std_format.is_some_and(|f| !f.is_empty())
            || (0xc612..=0xcd48).contains(&id) && std_format.is_none() // (DNG tags)
    };
    if is_exif(table) && is_known() || table.name() == "GPS::Main" {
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
        let expected = std_format.filter(|f| !f.is_empty()).map(Str::from).or_else(|| set(tag.writable()));
        if let Some(f) = expected {
            let matches = Regex::cached(&[b"^", &f[..], b"$"].concat(), "").is_ok_and(|r| r.is_match(format.as_bytes()));
            if !matches
                && (!info.as_ref().is_some_and(|t| t.is_offset())
                    || INT_FORMAT.has(format))
            {
                et.warn(format!("Non-standard format ({format}) for {ifd} 0x{id:04x} {name}"));
            }
        }
    } else if STD_FORMAT_ANY_IFD.look_up(id).is_some_and(|f| !f.is_empty()) {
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

/// Check the offsets and sizes of image
/// data in an IFD. They are removed from the list. `minor` makes all problems minor.
pub fn validate_offset_info(et: &mut ExifTool, info: &mut OffsetInfo, dir_name: &str, minor: bool) {
    let file_size = et.value.get(&b"FileSize"[..]).map_or(0.0, Value::to_num);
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
                let missing = if tag.is_offset() { "size" } else { "offset" };
                et.warn(format!("{dir_name}:{} is missing the corresponding {missing} tag", tag.name()));
            }
            continue;
        };
        info.remove(pair.unwrap_or_default());
        if other.is_offset() {
            check_offsets(et, (&other, &other_val), (&tag, &val), file_size, dir_name, minor);
        } else {
            check_offsets(et, (&tag, &val), (&other, &other_val), file_size, dir_name, minor);
        }
    }
}

/// Check that blocks of data are inside the file. Only the last problem is reported.
fn check_offsets(
    et: &mut ExifTool,
    (offset_tag, offsets): (&TagRef, &Value),
    (size_tag, sizes): (&TagRef, &Value),
    file_size: f64,
    dir_name: &str,
    minor: bool,
) {
    let numbers = |v: &Value| -> Vec<f64> {
        split_words(&v.to_str()).into_iter().map(|n| Value::from(n).to_num()).collect()
    };
    let (offsets, sizes) = (numbers(offsets), numbers(sizes));
    let mut warn = |msg: String| et.warn_minor(msg, i64::from(minor));
    let (offset_name, size_name) = (offset_tag.name(), size_tag.name());
    if offsets.len() != sizes.len() {
        let id = offset_tag.id().to_value().to_int();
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

/// Finish the checks after everything has been read. `make_tag`
/// is set if the Validate tag was requested.
pub fn finish_validate(et: &mut ExifTool, make_tag: bool) {
    let mut file_type = et.file_type.clone();
    if file_type == "TIFF" {
        file_type = et.tiff_type.clone();
    }
    if let Some((_, groups)) = RULES.iter().find(|(name, _)| file_type == *name) {
        for (group, rules) in groups.iter().filter(|(group, _)| et.found_dir.contains(group.as_bytes())).collect::<Vec<_>>() {
            validate_group(et, &file_type.to_text(), group, rules);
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
        let mut key = Some(Str::from("Warning"));
        while let Some(k) = key {
            if rx!(r"^\[minor\]"; "i").is_match(&et.raw_value(&k).to_str()) {
                minor += 1;
            }
            key = et.next_tag_key(&k);
        }
        et.found_tag("Validate", format!("{errors} {warnings} {minor}"));
    }
}

/// Check the tags of a group against the rules for this type of file.
fn validate_group(et: &mut ExifTool, file_type: &str, group: &str, rules: &[(i64, Rule)]) {
    let version = Version::new(et, group);
    let mut vals = Hv::new();
    let mut infos: FxHashMap<TagId, TagRef> = FxHashMap::default();
    // get all tags in this group
    let mut keys: Vec<Str> = et.value.keys().cloned().collect();
    keys.sort_unstable();
    for key in keys {
        // (ignore sub-documents)
        if et.get_group(&key, 1) != group || et.tag_extra.get(&key).is_some_and(|x| x.g3.is_some()) {
            continue;
        }
        let Some(info) = et.tag_info.get(&key).cloned() else { continue };
        // remember values based on tag ID
        vals.insert(info.id().to_str(), et.raw_value(&key));
        if let Some(needed) = version.as_ref().and_then(|v| v.is_too_old(&info.id())) {
            let id = info.id().num() as i64;
            et.warn(format!("{group} tag 0x{id:04x} {} requires {needed} or higher", info.name()));
        }
        infos.insert(info.id(), info);
    }
    // (once this is set it applies to all other tags of the group)
    let mut minor = 0;
    for (id, rule) in rules {
        let id = *id;
        let val = other(&vals, id);
        // (warnings about missing values don't matter here)
        let (problem, _) = collect_warnings(|| match rule {
            Absent => val.is_defined().then_some(""),
            Check(is_valid) => (!is_valid(&val, &vals)).then_some(""),
            Describe(check) => check(&val, &vals),
        });
        let Some(problem) = problem else { continue };
        let (mut before, mut after) = (String::new(), String::new());
        if matches!(rule, Absent) {
            after = format!(" is not allowed in {file_type}");
            minor = 1;
        } else if !problem.is_empty() {
            before = format!("{problem} ");
        } else if val.is_defined() {
            before = "Invalid value for ".into();
        } else {
            before = format!("Missing required {file_type} ");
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
    since: &'static [(i64, i64)],
}

impl Version {
    /// `None` if there is no version for this group, or it is missing or not valid.
    fn new(et: &ExifTool, group: &str) -> Option<Version> {
        let (tag, since) = VER_CHECK.look_up(group)?.first().copied()?;
        let digits: Str =
            et.raw_value(tag).to_str().iter().copied().filter(u8::is_ascii_digit).collect::<Vec<u8>>().into();
        // (already warned if invalid version)
        (digits.len() == 4).then(|| Version { tag, number: Value::Str(digits).to_int(), since })
    }

    /// The name and number of the version that is necessary for a tag, unless it is this one.
    fn is_too_old(&self, id: &TagId) -> Option<String> {
        let since = self.since.look_up(id.to_str())?;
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
fn validate_extension(et: &mut ExifTool, file_type: &Str) {
    let Some(name) = et.filename.clone().filter(|n| !n.is_empty()) else { return };
    let ext = rx!(r"^.*\.([^.]+)$"; "s").captures(&name).map(|c| c[1].to_ascii_uppercase()).unwrap_or_default();
    if get_file_type(&ext).is_none_or(|t| t.is_empty() || t == *file_type) {
        return;
    }
    let normal = et.raw_value("FileTypeExtension").to_str();
    if normal.is_empty() || normal == ext[..] {
        return;
    }
    // (it may also be an alias for the normal extension)
    if same_as(&ext).is_none_or(|e| normal != e) {
        let ext = Str::from(ext);
        et.warn(strcat!["File has wrong extension (should be ", normal, ", not ", ext, ")"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::modules::require;

    #[test]
    fn validate_tag() {
        require("Validate");
        let t = table("Extra").info("Validate").unwrap();
        assert_eq!(t.name(), "Validate");
        assert_eq!(t.groups().unwrap().name(0), "ExifTool");
        assert_eq!(t.hidden(), Some(0));
        assert!(t.print_conv().is_some_and(|conv| conv.is_lookup()));
        for (numbers, text) in [
            ("1 0 0", "1 Error"),
            ("0 1 1", "1 Warning (minor)"),
            ("0 3 3", "3 Warnings (all minor)"),
            ("2 3 1", "2 Errors and 3 Warnings (1 minor)"),
        ] {
            assert_eq!(describe_result(numbers), text);
        }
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
