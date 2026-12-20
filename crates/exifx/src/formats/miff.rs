// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MIFF.pm`: images in the format of ImageMagick.
//!
//! The header is text with entries like `columns=12` or `comment={two words}`. The values of
//! entries that begin with "profile-" are the lengths of the profiles that follow.

use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::jpeg::XMP_HEADER;
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::{TagId, TagInfo};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::regex::split_words;
use crate::perl::{PStr, Sv};

crate::subs! { "Image::ExifTool::MIFF" =>
    Process ProcessMIFF = process_miff;
}

const EXIF_HEADER: &[u8] = b"Exif\0\0";

/// End of the text of new-type MIFF files (Colon+Ctrl-Z). Old MIFF files end with
/// Colon+Linefeed, so this will likely slurp those entire files, which will be slower, but will
/// work OK except that the profile information won't be decoded.
const END_OF_TEXT: &[u8] = b":\x1a";

/// Read a MIFF file.
///
/// @perl Image::ExifTool::MIFF::ProcessMIFF
fn process_miff(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // validate the MIFF file (note: MIFF files _may_ begin with other
    // characters, but this starting sequence is strongly suggested.)
    let Some(start) = raf.read_exact(14).filter(|s| *s == "id=ImageMagick") else { return 0 };
    et.set_file_type(); // set the FileType tag
    let Some(text) = raf.read_line_sep(END_OF_TEXT) else { return 1 };
    let mut words = split_words(text.strip_suffix(END_OF_TEXT).unwrap_or(&text));
    words.insert(0, start); // put the ID back in
    let mut profiles = Vec::new();
    let (entries, is_complete) = parse_entries(&words);
    for (tag, val) in entries {
        handle_entry(et, &tag, &val);
        if let Some(kind) = tag.strip_prefix(b"profile-") {
            profiles.push((PStr::from(kind), val));
        }
    }
    if !is_complete {
        et.warn("Unrecognized MIFF data");
    }
    // process profile information
    for (kind, len) in profiles {
        if len.is_empty() || !len.iter().all(u8::is_ascii_digit) {
            et.warn([b"Invalid length for ", &kind[..], b" profile"].concat());
            break; // don't try to read the rest
        }
        match raf.read_exact(Sv::from(&len).to_int()) {
            Some(data) => process_profile(et, &raf, &kind, data),
            None => {
                et.warn([b"Error reading ", &kind[..], b" profile (", &len, b" bytes)"].concat());
            }
        }
    }
    1
}

/// Split the text into names and values. A value in braces may have spaces, and there may be
/// comments in braces. The result is false if there was something that isn't known.
fn parse_entries(words: &[PStr]) -> (Vec<(PStr, PStr)>, bool) {
    enum Mode {
        Entry,
        Comment,
        Value,
    }
    let mut mode = Mode::Entry;
    let mut entries = Vec::new();
    let (mut tag, mut val) = (PStr::EMPTY, Vec::new());
    for word in words {
        let is_end = word.ends_with(b"}");
        match mode {
            Mode::Comment => {
                if is_end {
                    mode = Mode::Entry;
                }
                continue;
            }
            _ if word.starts_with(b"{") => {
                mode = Mode::Comment; // read to the end of the comment
                continue;
            }
            Mode::Value => {
                val.push(b' '); // join back together with a space
                val.extend_from_slice(word);
                if !is_end {
                    continue;
                }
                mode = Mode::Entry;
                val.pop(); // remove braces
                val.remove(0);
            }
            Mode::Entry => {
                let equals = (1..word.len().saturating_sub(1)).rev().find(|&i| word[i] == b'=');
                let Some(i) = equals else {
                    // a colon could be the end of an old-style MIFF file
                    // (otherwise this is something we don't recognize -- stop parsing here)
                    return (entries, word.starts_with(b":"));
                };
                (tag, val) = (word.slice(..i), word[i + 1..].to_vec());
                if val.starts_with(b"{") {
                    mode = Mode::Value; // read to the end of the value data
                    continue;
                }
            }
        }
        entries.push((tag.clone(), std::mem::take(&mut val).into()));
    }
    (entries, true)
}

/// Store the value of an entry. Any name is allowed.
fn handle_entry(et: &mut ExifTool, tag: &PStr, val: &PStr) {
    let main = table("MIFF::Main");
    let info = match et.get_tag_info(main, tag) {
        Some(t) => t,
        None => add_tag_to_table(main, tag, TagInfo::new(tag), false),
    };
    if et.options.verbose.truthy() {
        let parms = Parms { table: Some(main), data_pt: Some(val.clone()), ..Parms::default() };
        et.verbose_info(Some(&TagId::from(tag)), Some(&info), &parms);
    }
    // (handle profile tags specially)
    if !tag.starts_with(b"profile-") {
        et.found_tag(&info, val);
    }
}

/// Read a profile after the text.
fn process_profile(et: &mut ExifTool, raf: &Raf, kind: &PStr, data: PStr) {
    let len = data.len() as i64;
    let mut dir = DirInfo {
        parent: Some("PNG".into()),
        data_pos: Some(raf.tell() - len),
        data_len: Some(len),
        ..DirInfo::from_data(data.clone())
    };
    let mut skip = |header: &[u8]| {
        dir.dir_start = Some(header.len() as i64);
        dir.dir_len = Some(len - header.len() as i64);
    };
    let processed = match kind.as_bytes() {
        // ICC Profile information
        b"icc" => et.process_directory(&mut dir, table("ICC_Profile::Main")),
        // Photoshop information
        b"iptc" if data.starts_with(b"8BIM") => et.process_directory(&mut dir, table("Photoshop::Main")),
        // I haven't seen 'exif' or 'xmp' profile types yet, but I have seen them
        // in newer PNG files so presumably they are possible here as well - PH
        b"APP1" | b"exif" | b"xmp" if data.starts_with(EXIF_HEADER) => {
            // APP1 EXIF
            skip(EXIF_HEADER);
            // use the usual position for EXIF data: 12 bytes from start of file
            // (this may be wrong, but I can't see where the PNG stores this information)
            dir.base = Some(12); // this is the usual value
            et.process_tiff(&mut dir, None)
        }
        b"APP1" | b"exif" | b"xmp" if data.starts_with(XMP_HEADER) => {
            // APP1 XMP
            skip(XMP_HEADER);
            et.process_directory(&mut dir, table("XMP::Main"))
        }
        _ => 0,
    };
    if processed == 0 {
        et.warn([b"Unknown MIFF ", &kind[..], b" profile data"].concat());
        if et.options.verbose.truthy() {
            et.verbose_dir(kind, Some(0), Some(len));
            et.verbose_dump(&data, DumpOpts::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(text: &str) -> (Vec<String>, bool) {
        let words: Vec<PStr> = text.split_ascii_whitespace().map(PStr::from).collect();
        let (entries, ok) = parse_entries(&words);
        (entries.iter().map(|(k, v)| format!("{k}:{v}")).collect(), ok)
    }

    #[test]
    fn header() {
        // (values from Perl)
        assert_eq!(entries("a=1 b==2 c=3= :"), (["a:1", "b=:2", "c:3="].map(String::from).to_vec(), true));
        assert_eq!(entries("{x y} a={b c }} d=e"), (["a:b c }", "d:e"].map(String::from).to_vec(), true));
        assert_eq!(entries("{x} y} a={b} c} d"), (["a:b} c".into()].to_vec(), false));
        assert_eq!(entries("=a b=c"), (vec![], false));
        assert_eq!(entries("a={b {c} d} e=f"), (["e:f".into()].to_vec(), true));
        assert_eq!(entries("a=b} c={d}"), (["a:b}".into()].to_vec(), true));
    }
}
