// SPDX-License-Identifier: GPL-3.0-or-later
//! Trailers of JPEG images written by phones of Vivo, OnePlus and Google (`Trailer.pm`).

crate::subs! { "Image::ExifTool::Trailer" =>
    Process ProcessVivo = |et, dir, _| process_vivo(et, dir);
    Process ProcessOnePlus = |et, dir, _| process_one_plus(et, dir);
    Process ProcessGoogle = |et, dir, _| process_google(et, dir);
}

use super::import::read_json_object;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, make_tag_name, table};
use crate::engine::ExifTool;
use crate::perl::{num, PStr, Regex, ScalarRef, Sv};
use crate::{groups, pcat, rx, taginfo};

/// Process Vivo trailer. Returns 1 on success, 0 on failure, -1 if we must scan for the
/// start of the trailer to set the `TrailerStart` member, or when writing. Takes `offset`
/// from the end of the trailer to the end of the file, and sets `data_pos` and `dir_len`.
///
/// @perl Image::ExifTool::Trailer::ProcessVivo
fn process_vivo(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    // return now unless we are at a position to scan for the trailer
    // (must scan because the trailer footer doesn't indicate the trailer length)
    if !dir.flag("ScanForTrailer") {
        return -1;
    }
    let Some(raf) = dir.raf.clone() else { return 0 };
    let mut pos = et.int("TrailerStart");
    let mut len = et.int("FileEnd") - pos - dir.offset.unwrap_or(0);
    if pos == 0 || !raf.seek(pos, 0) || len <= 0 || len >= 10_000_000 {
        return 0;
    }
    let Some(mut buff) = raf.read_exact(len) else { return 0 };
    // validate footer
    if !rx!(r"\xff{4}\x1b\*9HWfu\x84\x93\xa2\xb1$").is_match(&buff) {
        return 0;
    }
    // find start
    let Some(start) = rx!(r#"(streamdata|vivo\{")"#).captures(&buff).map(|c| c.start()) else { return 0 };
    pos += start as i64;
    len -= start as i64;
    buff = buff.slice(start..);
    // set trailer position and length
    dir.data_pos = Some(pos);
    dir.dir_len = Some(len);

    // let ProcessTrailers copy or delete this trailer
    if dir.out_file.is_some() {
        return -1;
    }
    if et.verbose() != 0 || et.is_dump() {
        et.dump_trailer(dir);
    }
    let tbl = table("Trailer::Vivo");
    let mut next = 0; // start search at the beginning of the buffer
    if buff.starts_with(b"streamdata\xff\xd8\xff") {
        if let Some(c) = rx!(r"\xff\xd9stream(info|coun)").captures(&buff) {
            next = c.end();
            et.handle_tag(tbl, "HDRImage", buff.slice(10..next - 10));
        }
    }
    // continue looking for Vivo JSON data
    if let Some(c) = rx!(r#"vivo\{""#).captures_at(&buff, next) {
        let start = c.end() - 2;
        if let Some(c) = rx!(r"\}\0").captures_at(&buff, c.end()) {
            et.handle_tag(tbl, "JSONInfo", buff.slice(start..c.end() - 1));
        }
    }
    1
}

/// Process OnePlus trailer. See [`process_vivo`] for the parameters and the result.
///
/// @perl Image::ExifTool::Trailer::ProcessOnePlus
fn process_one_plus(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    // return now unless we are at a position to scan for the trailer
    // (must scan because the trailer footer doesn't indicate the entire trailer length)
    // return -1 to let ProcessTrailers copy or delete the entire trailer
    if !dir.flag("ScanForTrailer") || dir.out_file.is_some() {
        return -1;
    }
    let Some(raf) = dir.raf.clone() else { return 0 };
    let start = et.int("TrailerStart");
    if start == 0 || !raf.seek(-8 - dir.offset.unwrap_or(0), 2) {
        return 0;
    }
    let Some(footer) = raf.read_exact(8) else { return 0 };
    let end = raf.tell(); // (same as FileEnd - Offset)

    let mut trail_len = 0;
    if rx!(r"^jxrs...\0$").is_match(&footer) {
        let json_len = i64::from(u32::from_le_bytes([footer[4], footer[5], footer[6], footer[7]]));
        if json_len < end - start && json_len > 8 && raf.seek(end - json_len, 0) {
            if let Some(json) = raf.read_exact(json_len - 8) {
                trail_len = one_plus_items(et, &raf, &json, end, json_len);
            }
        }
    }
    dir.data_pos = Some(end - trail_len);
    dir.dir_len = Some(trail_len);
    1
}

/// Extract the JSON information of a OnePlus trailer, and the items that it lists. The JSON
/// is `json_len` bytes before the end of the trailer. Returns the length of the trailer.
fn one_plus_items(et: &mut ExifTool, raf: &Raf, json: &PStr, end: i64, json_len: i64) -> i64 {
    let tbl = table("Trailer::OnePlus");
    let json = rx!(r"\0+$").replace(json, |_| PStr::EMPTY).unwrap_or_else(|| json.clone()); // remove trailing null(s)
    let list = match read_json_object(&json) {
        Some(Sv::Array(a)) => a.borrow().clone(),
        _ => {
            et.handle_tag(tbl, "JSONInfo", json);
            et.warn("Error parsing OnePlus JSON information");
            return 0;
        }
    };
    let mut max_offset = 0.0;
    for offset in list.iter().map(|item| item.get("offset")).filter(Sv::truthy) {
        let offset = num::use_as_number(&offset, "", "numeric gt (>)");
        if offset > max_offset {
            max_offset = offset;
        }
    }
    let trail_len = max_offset as i64 + json_len;
    if et.verbose() != 0 || et.is_dump() {
        et.dump_trailer(&DirInfo {
            dir_name: Some("OnePlus".into()),
            data_pos: Some(end - trail_len),
            dir_len: Some(trail_len),
            ..DirInfo::from_raf(raf)
        });
    }
    et.handle_tag(tbl, "JSONInfo", json);
    for item in &list {
        let (offset, name, len) = (item.get("offset"), item.get("name"), item.get("length"));
        if !offset.truthy() || !name.truthy() || !len.truthy() {
            continue;
        }
        let pos = ((end - json_len) as f64 - offset.to_num()) as i64;
        if !raf.seek(pos, 0) {
            continue;
        }
        // (the length may be any text)
        num::numify_warn(&len, "bitwise and (&)");
        let data = raf.read(len.to_int());
        if data.len() as f64 == num::numify_warn(&len, "numeric eq (==)").to_num() {
            let parms = Parms { data_pos: Some(pos), data_pt: Some(data.clone()), ..Parms::default() };
            et.handle_tag_with(tbl, name.to_pstr(), data, parms);
        }
    }
    trail_len
}

/// Process Google trailer. See [`process_vivo`] for the parameters and the result. This
/// trailer won't be identified when writing because XMP isn't extracted then.
///
/// @perl Image::ExifTool::Trailer::ProcessGoogle
fn process_google(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let value = |et: &ExifTool, tag: &str| et.raw_value(tag);
    let mut tags = value(et, "DirectoryItemSemantic");
    let mut mimes = value(et, "DirectoryItemMime");
    let mut lens = value(et, "DirectoryItemLength");
    let mut padding = value(et, "DirectoryItemPadding");
    if !tags.is_array() || !mimes.is_array() {
        padding = Sv::Undef;
        tags = value(et, "ContainerDirectoryItemDataURI");
        mimes = value(et, "ContainerDirectoryItemMime");
        lens = value(et, "ContainerDirectoryItemLength");
        if !tags.is_array() || !mimes.is_array() {
            et.delete("ProcessGoogleTrailer");
            return 0;
        }
    }
    // we need to know TrailerStart to be able to read/write this trailer
    if !dir.flag("ScanForTrailer") {
        return -1;
    }
    et.delete("ProcessGoogleTrailer"); // reset flag to process the Google trailer
    if dir.out_file.is_some() {
        return -1; // let caller handle the writing
    }
    // sometimes DirectoryItemLength is missing the Primary entry
    // (this also changes the value of the tag)
    let Sv::Array(lens) = (if lens.is_array() { lens } else { Sv::list(vec![lens]) }) else { return 0 };
    let num = mimes.as_list().map_or(0, |m| m.len());
    let missing = num.saturating_sub(lens.borrow().len());
    lens.borrow_mut().splice(0..0, std::iter::repeat_n(Sv::Int(0), missing));

    let start = et.int("TrailerStart");
    if start == 0 {
        return 0;
    }
    let end = et.int("FileEnd"); // (ignore Offset for now because some entries may run into other trailers)
    let buff = ScalarRef::default();
    let mut pos = 0.0; // (lengths may be fractions)
    let mut i = 1; // (ignore first entry: "Primary" or "primary_image")
    while mimes.at(i).is_defined() {
        let len = lens.borrow().get(i).cloned().unwrap_or_default();
        if (end - start) as f64 - pos < 16.0 {
            break;
        }
        if len.truthy() && tags.at(i).is_defined() {
            let len = num::numify_warn(&len, "numeric gt (>)").to_num();
            let item = GoogleItem { tag: tags.at(i).to_pstr(), mime: mimes.at(i).to_pstr(), len };
            match google_item(et, &raf, &item, &buff, start, &mut pos, end) {
                // (no file with padding is known, but this is probably how it works)
                ItemResult::Next => {
                    let padding = padding.at(i);
                    let used = padding.truthy();
                    pos += len + if used { num::numify_warn(&padding, "addition (+)").to_num() } else { 0.0 };
                }
                ItemResult::Skip => {}
                ItemResult::Stop => break,
            }
        }
        i += 1;
    }
    if tags.at(i).is_defined() && mimes.at(i).is_defined() {
        let (tag, mime) = (tags.at(i).to_pstr(), mimes.at(i).to_pstr());
        et.warn_minor(pcat!["Error reading ", tag, " ", mime, " from trailer"], 1);
    }
    if pos == 0.0 {
        return 0;
    }
    dir.data_pos = Some(start);
    dir.dir_len = Some(pos as i64);
    1
}

/// An entry of the directory of a Google trailer.
struct GoogleItem {
    tag: PStr,
    mime: PStr,
    len: f64,
}

enum ItemResult {
    /// The item was extracted.
    Next,
    Skip,
    Stop,
}

/// Extract an item of a Google trailer. `pos` is its position after the start of the trailer. If
/// there is something unknown before the first item, it is changed to the real position.
///
/// In ExifTool the values of all items are references to the same buffer, so when the next item
/// is read they become the data of that one. `buff` is used in the same way.
fn google_item(
    et: &mut ExifTool,
    raf: &Raf,
    item: &GoogleItem,
    buff: &ScalarRef,
    start: i64,
    pos: &mut f64,
    end: i64,
) -> ItemResult {
    let GoogleItem { tag, mime, len } = item;
    let more = (end - start) as f64 - *pos;
    let addr = (start as f64 + *pos) as i64;
    if *len > more || !raf.seek(addr, 0) {
        return ItemResult::Stop;
    }
    let read = |size: f64| {
        if size < 0.0 {
            return None; // (the buffer doesn't change)
        }
        let data = raf.read(size as i64);
        *buff.borrow_mut() = data.clone().into();
        (data.len() as f64 == size).then_some(data)
    };
    let Some(head) = read(16.0) else { return ItemResult::Stop };
    raf.seek(addr, 0);
    let is_image = *mime == "image/jpeg";
    let re: &Regex = if is_image {
        rx!(r"\xff\xd8\xff[\xdb\xe0\xe1]"; "s")
    } else if *mime == "video/mp4" {
        rx!(r"\0\0\0.ftyp(mp42|isom)"; "s")
    } else {
        et.warn(pcat!["Google trailer ", tag, " ", mime, " not handled"]);
        return ItemResult::Skip;
    };
    let data = if re.captures(&head).is_some_and(|c| c.start() == 0) {
        read(*len)
    } else if *pos != 0.0 {
        None // don't skip unknown information again
    } else {
        read(more).and_then(|data| {
            let start = re.captures(&data)?.start() as i64;
            *pos = start as f64;
            (*len <= more - *pos).then(|| data.substr(start, *len as i64))
        })
    };
    let Some(data) = data else { return ItemResult::Stop };
    let tbl = table("Trailer::Google");
    if !tbl.contains(tag) {
        let name = make_tag_name(tag);
        let (kind, group) = if is_image { ("Image", "Preview") } else { ("Video", "Video") };
        et.vprint(0, format!("{}[adding Google:{name}]\n", et.indent));
        let info = taginfo! { "Name" => format!("{name}{kind}"), "Groups" => groups!(2 => group) };
        add_tag_to_table(tbl, tag, info, false);
    }
    let addr = (start as f64 + *pos) as i64;
    if *len as i64 == 0 {
        // (a length like "abc" isn't a missing one)
        if !et.is_dump() {
            et.vprint(0, pcat![et.indent, tag, format!(" trailer (0 bytes at offset 0x{addr:04x}):\n")]);
        }
    } else if et.verbose() != 0 || et.is_dump() {
        et.dump_trailer(&DirInfo {
            dir_name: Some(tag.clone()),
            data_pos: Some(addr),
            dir_len: Some(*len as i64),
            ..DirInfo::from_raf(raf)
        });
    }
    *buff.borrow_mut() = data.clone().into();
    let parms = Parms { data_pos: Some(addr), data_pt: Some(data), ..Parms::default() };
    et.handle_tag_with(tbl, tag, Sv::Ref(buff.clone()), parms);
    ItemResult::Next
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::testing::{read, tags};

    /// Tags in a trailer after some other data.
    fn trailer(et: &mut ExifTool, process: fn(&mut ExifTool, &mut DirInfo) -> i64, data: &[u8]) -> Vec<String> {
        et.set("TrailerStart", 6);
        et.set("FileEnd", data.len() as i64 + 6);
        read(et, process, [b"before", data].concat())
    }

    fn vivo(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
        dir.set("ScanForTrailer", 1);
        process_vivo(et, dir)
    }

    fn one_plus(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
        dir.set("ScanForTrailer", 1);
        process_one_plus(et, dir)
    }

    #[test]
    fn vivo_trailer() {
        let read = |data: &[u8]| {
            let end = b"\xff\xff\xff\xff\x1b*9HWfu\x84\x93\xa2\xb1";
            trailer(&mut ExifTool::new(), vivo, &[data, end].concat())
        };
        assert_eq!(
            read(b"streamdata\xff\xd8\xff123\xff\xd9streaminfo__vivo{\"a\":{\"b\":1}}\0.."),
            [r"Vivo:HDRImage=\xff\xd8\xff123\xff\xd9", r#"Vivo:JSONInfo={"a":{"b":1}}"#]
        );
        assert_eq!(read(b"??vivo{\"a\":2}\0"), [r#"Vivo:JSONInfo={"a":2}"#]);
    }

    #[test]
    fn one_plus_trailer() {
        let json = r#"[{"name":"watermark.device","length":3,"offset":8,"version":1},{"name":"other","length":3,"offset":3}]"#;
        let read = |json: &str| {
            let len = json.len() as u32 + 9;
            let data = [&b"dev\0\0xyz"[..], json.as_bytes(), b"\0jxrs", &len.to_le_bytes()].concat();
            trailer(&mut ExifTool::new(), one_plus, &data)
        };
        assert_eq!(read(json), [&format!("OnePlus:JSONInfo={json}"), "OnePlus:Device=dev"]);
        assert_eq!(read("[1]}{"), ["OnePlus:JSONInfo=[1]}{"]);
    }

    #[test]
    fn google_trailer() {
        const JPG: &[u8] = b"\xff\xd8\xff\xdbjjjjjjjjjjjjjjjj";
        const MP4: &[u8] = b"\0\0\0\x18ftypmp42mmmmmmmmmm";
        let list = |items: &[&str]| Sv::list(items.iter().map(|&i| Sv::str(i)).collect());
        // result, position, length and tags
        let read = |data: &[&[u8]], tags_: &[&str], mimes: &[&str], lens: Sv, padding: Sv| {
            let mut et = ExifTool::new();
            for (tag, val) in [("Semantic", list(tags_)), ("Mime", list(mimes)), ("Length", lens), ("Padding", padding)] {
                et.value.insert(format!("DirectoryItem{tag}").into(), val);
            }
            let data = [b"before", &data.concat()[..]].concat();
            et.set("TrailerStart", 6);
            et.set("FileEnd", data.len() as i64);
            let mut dir = DirInfo::from_raf(&Raf::from_data(data));
            dir.set("ScanForTrailer", 1);
            let result = process_google(&mut et, &mut dir);
            (result, dir.dir_len.unwrap_or(0), tags(&et).join("; "))
        };
        let nums = |n: &[i64]| Sv::list(n.iter().map(|&n| Sv::Int(n)).collect());
        let (image, video) = ("image/jpeg", "video/mp4");
        let mp4 = r"\x00\x00\x00\x18ftypmp42mmmmmmmmmm";
        // (all values refer to the same data)
        let names = ["Primary", "GainMap", "MotionPhoto"];
        assert_eq!(
            read(&[b"??", JPG, MP4], &names, &[image, image, video], nums(&[20, 22]), Sv::Undef),
            (1, 44, format!("Google:GainMapImage=REF<{mp4}>; Google:MotionPhotoVideo=REF<{mp4}>"))
        );
        assert_eq!(
            read(&[JPG, b"..", MP4], &["", "my-map", "b"], &[image, image, video], nums(&[0, 20, 22]), nums(&[0, 2])),
            (1, 44, format!("Google:My-mapImage=REF<{mp4}>; Google:TagBVideo=REF<{mp4}>"))
        );
        assert_eq!(
            read(&[JPG], &names, &[image, image, video], nums(&[0, 20, 22]), Sv::Undef).2,
            r"Google:GainMapImage=REF<\xff\xd8\xff\xdbjjjjjjjjjjjjjjjj>; ExifTool:Warning=[minor] Error reading MotionPhoto video/mp4 from trailer"
        );
        // unusual lengths
        let names = ["Primary", "GainMap", "Clip"];
        let read_odd = |first: &str, second: &str| {
            read(&[JPG, MP4], &names, &[image, image, video], list(&["0", first, second]), Sv::Undef)
        };
        let cut = r"\x00\x00\x00\x18ftypmp42mmmmm";
        assert_eq!(
            read_odd("abc", "-5"),
            (1, 15, format!("Google:GainMapImage=REF<{cut}>; Google:ClipVideo=REF<{cut}>"))
        );
        assert!(read_odd("20", "-3").2.starts_with(r"Google:GainMapImage=REF<\x00\x00\x00\x18ftypmp42mmmm>; ExifTool:W"));
        assert_eq!(read_odd("inf", "4").0, 0);
        let error = "ExifTool:Warning=[minor] Error reading GainMap image/jpeg from trailer";
        assert_eq!(read(&[JPG], &names, &[image, image], 21.into(), Sv::Undef), (0, 0, error.into()));
    }
}
