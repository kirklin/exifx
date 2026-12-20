// SPDX-License-Identifier: GPL-3.0-or-later
//! JSON files, and JSON data in other files (`JSON.pm`).

use super::import;
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{self, add_tag_to_table, capitalize_words, make_tag_name, Table};
use crate::engine::tag::TagInfo;
use crate::engine::value::ordered_keys;
use crate::engine::ExifTool;
use crate::perl::{self, Hv, PStr, Sv};
use crate::{rx, taginfo};

crate::subs! { "Image::ExifTool::JSON" =>
    Process ProcessJSON = process_json;
}

/// Properties of the definitions for tags that aren't in a table.
#[derive(Clone, Copy, Default)]
struct Flags {
    is_struct: bool,
    /// Made from a field of a structure.
    flat: bool,
    list: bool,
}

/// `FoundTag($et, $table, $tag, $val, %flags)`: store a tag value.
///
/// @perl Image::ExifTool::JSON::FoundTag
fn found_tag(et: &mut ExifTool, table: Table, tag: &PStr, val: &Sv, flags: Flags) {
    let mut tag = tag.clone();
    // special case to reformat ON1 tag names
    let on1 = rx!(r"^settings\w{8}-\w{4}-\w{4}-\w{4}-\w{12}(Data|Metadata.+)$");
    if let Some(name) = on1.replace(&tag, |c| [b"ON1_Settings", &c[1]].concat().into()) {
        tag = name;
        if et.file_type == "JSON" {
            et.override_file_type("ONP", Some("application/on1"), None);
        }
    }
    // avoid conflict with special table entries
    if table::is_special(&tag) {
        tag = [&tag[..], b"!"].concat().into();
    }
    if !table.contains(&tag) {
        et.vprint(0, [et.indent.as_bytes(), b"[adding ", &tag, b"]\n"].concat());
        add_tag_to_table(table, &tag, new_tag(&tag, flags), false);
    }
    et.handle_tag(table, &tag, val.clone());
}

/// Definition for a tag which isn't in the table.
fn new_tag(tag: &PStr, flags: Flags) -> TagInfo {
    // use underlines in place of colons in tag name
    let mut name: Vec<u8> = tag.iter().map(|&b| if b == b':' { b'_' } else { b }).collect();
    if name.get(..4).is_some_and(|s| s.eq_ignore_ascii_case(b"c2pa")) {
        name[..4].make_ascii_uppercase(); // hack to fix "C2PA" case
    }
    let name = make_tag_name(&name);
    let mut desc = table::make_description(&name, None);
    if let Some(rest) = desc.strip_prefix(b"C2 PA") {
        desc = [b"C2PA", rest].concat().into(); // hack to get "C2PA" correct
    }
    let info = taginfo! { "Name" => name, "Description" => desc, "Temporary" => 1 };
    for (key, on) in [("Struct", flags.is_struct), ("Flat", flags.flat), ("List", flags.list)] {
        if on {
            info.set(key, 1);
        }
    }
    info
}

/// `ProcessTag($et, $table, $tag, $val, %flags)`: process a JSON tag. Expands structures into
/// flattened tags as required.
///
/// @perl Image::ExifTool::JSON::ProcessTag
pub fn process_tag(et: &mut ExifTool, table: Table, tag: &PStr, val: &Sv) {
    process_value(et, table, tag, val, Flags::default());
}

fn process_value(et: &mut ExifTool, table: Table, tag: &PStr, val: &Sv, flags: Flags) {
    let _call = perl::enter("Image::ExifTool::JSON::ProcessTag");
    if val.is_hash() {
        if et.options.struct_.truthy() {
            found_tag(et, table, tag, val, Flags { is_struct: true, ..flags });
            if et.options.struct_.to_num() <= 1.0 {
                return;
            }
        }
        for (key, field) in ordered_fields(val) {
            process_value(et, table, &flat_name(tag, &key), &field, Flags { flat: true, ..flags });
        }
    } else if let Some(items) = val.as_list().map(|l| l.clone()) {
        for item in items {
            process_value(et, table, tag, &item, Flags { list: true, ..flags });
        }
    } else if val.is_defined() {
        found_tag(et, table, tag, val, flags);
    }
}

/// Keys and values of a hash (support hashes with ordered keys).
fn ordered_fields(val: &Sv) -> Vec<(PStr, Sv)> {
    let Some(h) = val.as_hash() else { return Vec::new() };
    let value = |k: &PStr| h.get(k).cloned().unwrap_or_default();
    ordered_keys(&h).into_iter().map(|k| (k.clone(), value(&k))).collect()
}

/// ID of the tag for a field of a structure.
fn flat_name(tag: &PStr, field: &PStr) -> PStr {
    let is_digit = |b: Option<&u8>| b.is_some_and(u8::is_ascii_digit);
    let between = is_digit(field.first()) && is_digit(tag.strip_suffix(b"\n").unwrap_or(tag).last());
    let mut name = [&tag[..], if between { b"_" } else { b"" }, &field.ucfirst()].concat();
    capitalize_words(&mut name);
    name.into()
}

/// `ProcessJSON($et, $dirInfo, $table)`: extract meta information from a JSON file, or from
/// the data in `dir`. Returns 1 on success, 0 if this wasn't recognized as JSON.
///
/// @perl Image::ExifTool::JSON::ProcessJSON
pub fn process_json(et: &mut ExifTool, dir: &mut DirInfo, mut table: Table) -> i64 {
    let is_file = dir.raf.is_some();
    let raf = match dir.raf.clone() {
        Some(raf) => raf,
        None => {
            let mut data = dir.data();
            if dir.start() != 0 || dir.dir_len.is_some_and(|n| n != 0 && n != data.len() as i64) {
                data = data.substr(dir.start(), dir.dir_len.unwrap_or(0));
            }
            // extract as a block if requested
            if let Some(info) = dir.block_info().filter(|t| et.wants_block(&t.name())) {
                et.found_tag(&info, data.clone());
                if et.option("BlockExtract").to_num() > 1.0 {
                    return 1;
                }
            }
            et.verbose_dir("JSON", None, None);
            Raf::from_data(data)
        }
    };

    // read information from JSON file into database structure
    let mut database = Hv::new();
    let missing = et.options.missing_tag_value.clone().defined().map(|v| v.to_pstr());
    let charset = et.options.charset.to_text();
    if import::read_json(&raf, &mut database, missing.as_deref(), Some(&charset)).is_err() || database.is_empty() {
        return 0;
    }
    if is_file {
        et.set_file_type();
    }
    if table.is_none() {
        table = table::table("JSON::Main");
    }
    // remove any old tag definitions in case they change flags
    for key in table.keys() {
        if table.info(&key).is_some_and(|t| t.flag("Temporary")) {
            table.remove(&key);
        }
    }
    // extract tags from JSON database
    let mut files: Vec<_> = database.iter().collect();
    files.sort_by(|a, b| a.0.cmp(b.0));
    for (_, tags) in files {
        for (tag, val) in ordered_fields(tags) {
            // (ignore SourceFile if generated automatically by ReadJSON)
            if tag == "SourceFile" && val.str_eq("*") {
                continue;
            }
            process_tag(et, table, &tag, &val);
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_fields() {
        assert_eq!(flat_name(&"a1".into(), &"2b_c".into()), "a1_2B_C");
        assert_eq!(flat_name(&"exif".into(), &"imageWidth".into()), "exifImageWidth");
        let name = |s: &str| {
            let t = new_tag(&s.into(), Flags::default());
            (t.name().to_text().into_owned(), t.description().unwrap().to_text().into_owned())
        };
        assert_eq!(name("c2pa.actions"), ("C2PAactions".into(), "C2P Aactions".into()));
        assert_eq!(name("c2paFooBar"), ("C2PAFooBar".into(), "C2PA Foo Bar".into()));
        assert_eq!(name("dc:title"), ("Dc_title".into(), "Dc title".into()));
    }

    use crate::formats::testing::read;

    fn json(data: &str, structs: i64) -> Vec<String> {
        let mut et = ExifTool::new();
        et.set_option("Struct", structs);
        read(&mut et, |et, dir| process_json(et, dir, Table::none()), data)
    }

    #[test]
    fn files() {
        let data = r#"{"adjustmentVersion":1,"XMP":{"title":"x"},"base64":"base64:AAEC"}"#;
        assert_eq!(json(data, 0), ["JSON:AdjustmentVersion=1", "JSON:XMPTitle=x", r"JSON:Base64=\x00\x01\x02"]);
        // (there is only one object without the name of a file)
        assert_eq!(json(r#"[{"a":1},{"a":"\u00e9\n"}]"#, 0), [r"JSON:TagA=\xc3\xa9\x0a"]);
    }

    #[test]
    fn structures() {
        let data = r#"{"a":1,"b c":[1,2.5,"x"],"d":{"e":"f","g":{"h":null}},"i":[{"j":1},{"j":2}],
                      "ON1Presets":{"x":true},"m":[],"n":{}}"#;
        let plain = [
            "JSON:TagA=1",
            "JSON:Bc=[1,2.5,x]",
            "JSON:DE=f",
            "JSON:DGH=null",
            "JSON:IJ=[1,2]",
            "JSON:ON1PresetsX=true",
        ];
        assert_eq!(json(data, 0), plain);
        let structs = [
            "JSON:TagA=1",
            "JSON:Bc=[1,2.5,x]",
            "JSON:TagD={e=f,g={h=null}}",
            "JSON:TagI=[{j=1},{j=2}]",
            "JSON:ON1Presets={x=true}",
            "JSON:TagN={}",
        ];
        assert_eq!(json(data, 1), structs);
        let mut both = structs.to_vec();
        both.splice(3..3, ["JSON:DE=f", "JSON:DG={h=null}", "JSON:DGH=null"]);
        both.insert(7, "JSON:IJ=[1,2]");
        both.insert(9, "JSON:ON1PresetsX=true");
        assert_eq!(json(data, 2), both);
    }
}
