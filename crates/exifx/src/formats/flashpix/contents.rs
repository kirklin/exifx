// SPDX-License-Identifier: GPL-3.0-or-later
//! The Contents stream of Flash and Scene7 vignette files.

use super::State;
use crate::engine::binary::le32;
use crate::engine::dirinfo::DirInfo;
use crate::engine::filetype::set_file_description;
use crate::engine::registry::find_code;
use crate::engine::table::Table;
use crate::engine::ExifTool;
use crate::perl::PStr;

/// Position and type of an image in a vignette file.
#[derive(Default)]
pub(super) struct ImagePosition {
    /// The rectangle
    pub(super) rect: String,
    /// "Cache", "Mask"...
    pub(super) class: Option<PStr>,
}

/// Scan for XMP in FLA Contents (ref PH).
///
/// Notes: FLA format is proprietary and I couldn't find any documentation, so this routine is
/// entirely based on observations from sample files.
///
/// @perl Image::ExifTool::FlashPix::ProcessContents
pub(super) fn process_contents(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    // all of my FLA samples contain "Contents" data, and no other FPX-like samples have
    // this (except Scene7 VNT viles), but check the data for a familiar pattern to be
    // sure this is FLA
    let mut is_fla = is_flash(&data);
    if !is_fla {
        read_vignette(et, &data, table);
    }
    // do a brute-force scan of the "Contents" for UTF-16 XMP
    if let Some((start, end)) = find_xmp(&data) {
        dir.dir_start = Some(start);
        if let Some(end) = end {
            dir.dir_len = Some(end - start);
            if start < 0 {
                // (big-endian text without its first null: a negative position is from the end)
                dir.data_pt = Some(data.slice(data.len() - 1..));
                dir.dir_start = Some(0);
            }
            et.call_process(&find_code("Image::ExifTool::XMP::ProcessXMP"), dir, table);
            // override format if not already FLA but XMP-dc:Format indicates it is
            let format = et.value.get(&b"Format"[..]);
            is_fla |= et.file_type != "FLA" && format.is_some_and(|f| f.str_eq("application/vnd.adobe.fla"));
        }
    }
    if is_fla {
        et.override_file_type("FLA", None, None);
    }
    1
}

/// Is this from a Flash file? The Contents of all of my FLA samples start with two bytes
/// (0x29,0x38,0x3f,0x43 or 0x47, then 0x01) followed by a number of zero bytes
/// (from 0x18 to 0x26 of them, related somehow to the value of the first byte),
/// followed by the string "DocumentPage".
fn is_flash(data: &[u8]) -> bool {
    let rest = data.get(2..).unwrap_or_default();
    let zeros = rest.iter().take_while(|&&b| b == 0).count();
    zeros > 0 && rest[zeros..].starts_with(b"\xff\xff\x01\0\x0d\0CDocumentPage")
}

/// Read the information from a Scene7 vignette (VNT) file. Nothing is done if this isn't one.
fn read_vignette(et: &mut ExifTool, data: &PStr, table: Table) {
    const END: &[u8] = b"\x60\xa1\x3f\x22\0\0\0\0\0";
    if !data.starts_with(b"\0\0\0\0") {
        return;
    }
    // the file name, then the image size
    let ends = |&n: &usize| data.get(5 + n..).is_some_and(|d| d.starts_with(END) && d.len() >= END.len() + 8);
    let Some(len) = (1..=255).rev().find(ends) else { return };
    let name = data.slice(5..5 + len);
    let size = data.slice(5 + len + END.len()..);
    // this looks like a VNT file
    et.override_file_type("VNT", Some("image/x-vignette"), None);
    // hack to set proper file description (extension is the same for V-Note files)
    set_file_description("VNT", "Scene7 Vignette");
    et.found_tag("ImageWidth", le32(&size, 0));
    et.found_tag("ImageHeight", le32(&size, 4));
    et.handle_tag(table, "OriginalFileName", name);
    let mut rest = size.slice(8..);
    if !rest.starts_with(b"\x01\0\0\0\0") || rest.len() < 17 {
        return;
    }
    // (first 4 bytes seem to be number of objects, next 4 bytes are zero, then ICC size)
    let size = le32(&rest, 13) as usize;
    rest = rest.slice(17..);
    if size != 0 && size < rest.len() {
        et.found_tag("ICC_Profile", rest.slice(..size));
        rest = rest.slice(size..);
    }
    let images = &mut et.state::<State>().images;
    images.clear();
    let duplicates = find_images(&rest, images);
    for _ in 0..duplicates {
        et.warn("Duplicate image index");
    }
}

/// Find the positions of all images. Returns how many have the same number as another.
fn find_images(data: &[u8], images: &mut rustc_hash::FxHashMap<i64, ImagePosition>) -> usize {
    const ROLE: &[u8] = b"\x0bTargetRole1";
    let mut duplicates = 0;
    let mut pos = 0;
    while let Some(i) = data[pos..].windows(ROLE.len()).position(|w| w == ROLE) {
        let start = pos + i + ROLE.len();
        let Some((class, position)) = image_position(&data[start..]) else {
            pos += i + 1;
            continue;
        };
        let coords = &data[start + position..][..24];
        pos = start + position + 24;
        let index = le32(coords, 0);
        if index == 0xffff_ffff {
            continue;
        }
        duplicates += usize::from(images.contains_key(&index));
        let image = images.entry(index).or_default();
        image.rect = [8, 12, 16, 20].map(|n| le32(coords, n).to_string()).join(" ");
        if let Some(class) = class.map(PStr::from).filter(PStr::truthy) {
            image.class = Some(class);
        }
    }
    duplicates
}

/// Class and position of the image data in the text after "TargetRole1":
/// `/^(?:.\x80|\xff\xff.\0.\0Vn(\w+))\0\0\x01.{4}(.{24})/s`
///
/// - the byte before \x80 is 0x0d, 0x11 or 0x1f for separate images in my samples,
///   and 0x1c or 0x23 for inline masks
/// - the byte after \xff\xff is 0x3b in my samples for classes 'Mask' or 'Cache'
fn image_position(data: &[u8]) -> Option<(Option<&[u8]>, usize)> {
    let position = |start: usize| {
        let rest = data.get(start..)?;
        (rest.starts_with(b"\0\0\x01") && rest.len() >= 7 + 24).then_some(start + 7)
    };
    if let (Some(0x80), Some(pos)) = (data.get(1), position(2)) {
        return Some((None, pos));
    }
    match data {
        [0xff, 0xff, _, 0, _, 0, b'V', b'n', rest @ ..] => {
            let len = rest.iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'_').count();
            let pos = position(8 + len)?;
            (len > 0).then_some((Some(&rest[..len]), pos))
        }
        _ => None,
    }
}

/// Find UTF-16 XMP. Returns its start, and its end if there is one.
/// (this may always be little-endian, but allow for either endianness)
fn find_xmp(data: &[u8]) -> Option<(i64, Option<i64>)> {
    let begin = utf16("<?xpacket begin=");
    let end = utf16("<?xpacket end=");
    let quote = |d: Option<&[u8]>| matches!(d, Some([0, b'\'' | b'"']));
    // a match of the text at a position, and where it ends
    let matches = |text: &[u8], pos: usize| {
        let after = pos + text.len();
        (data[pos..].starts_with(text) && quote(data.get(after..after + 2))).then_some(after + 2)
    };
    let (mut pos, bom) = (0..data.len()).find_map(|i| {
        let pos = matches(&begin, i)?;
        let rest = &data[pos..];
        let bom = if rest.starts_with(b"\0\xff\xfe") { 3 } else { 2 };
        (bom == 3 || rest.starts_with(b"\xfe\xff")).then_some((pos, bom))
    })?;
    pos += bom;
    let end = (pos..data.len()).find_map(|i| {
        let pos = matches(&end, i)?;
        let len = match data.get(pos..)? {
            [0, b'w' | b'r', 0, b'\'' | b'"', 0, b'?', 0, b'>', 0, ..] => 9,
            [0, b'w' | b'r', 0, b'\'' | b'"', 0, b'?', 0, b'>', ..] => 8,
            _ => return None,
        };
        Some((pos + len) as i64)
    });
    Some((pos as i64 - 36, end))
}

/// Text with a null between the characters, but not before the first or after the last.
fn utf16(text: &str) -> Vec<u8> {
    let mut v: Vec<u8> = text.bytes().flat_map(|c| [c, 0]).collect();
    v.pop();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions() {
        let coords = |n: u8| {
            let mut d = b"\0\0\x01abcd".to_vec();
            d.extend([n, 0, 0, 0, 9, 9, 9, 9]);
            d.extend([1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 1, 0, 0]);
            d
        };
        let role = b"\x0bTargetRole1";
        let data = [
            &role[..], b"\x0d\x80", &coords(5), &role[..], &role[..], b"\xff\xff\x3b\0x\0VnMask", &coords(6), &role[..],
            b"\xff\xff\x3b\0x\0Vn", &coords(7), &role[..], b"\x0d\x80", &coords(6),
        ];
        let mut images = Default::default();
        assert_eq!(find_images(&data.concat(), &mut images), 1);
        assert_eq!(images.len(), 2);
        assert_eq!((images[&5].rect.as_str(), &images[&5].class), ("1 2 3 260", &None));
        assert_eq!(images[&6].class, Some("Mask".into()));
    }

    #[test]
    fn xmp() {
        let le = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let be = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<_>>();
        let text = "ab<?xpacket begin='\u{feff}' id='x'?>...<?xpacket end=\"w\"?>";
        let len = text.encode_utf16().count() as i64 * 2;
        assert_eq!(find_xmp(&le(text)), Some((4, Some(len))));
        assert_eq!(find_xmp(&be(text)), Some((4, Some(len))));
        assert_eq!(find_xmp(&le(&text[..22])), Some((4, None)));
        assert_eq!(find_xmp(b"<?xpacket begin='"), None);
    }
}
