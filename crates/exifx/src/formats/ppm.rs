// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PPM.pm`: PPM, PGM and PBM images. They have a header in text form, which may
//! contain comments.

use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::{psprintf, rx};

crate::subs! { "Image::ExifTool::PPM" =>
    Process ProcessPPM = process_ppm;
}

/// Contents of the header.
#[derive(Debug, Default, PartialEq)]
struct Header {
    /// Number of the format (1-6).
    number: PStr,
    file_type: &'static str,
    width: PStr,
    height: PStr,
    /// Maximum for the values of pixels (not in PBM images).
    max_val: Option<PStr>,
    comment: Option<PStr>,
    /// Size of the header.
    len: usize,
}

/// Result of parsing the data that has been read so far.
enum Parsed {
    Header(Box<Header>),
    NeedMore,
    Invalid,
}

/// Read the lines of a comment, after the first "#". Returns the new position.
fn comment_lines(data: &[u8], pos: usize) -> Option<(PStr, usize)> {
    let m = rx!(r"\G ?(.*[\n\r]+(#.*[\n\r]+)*)\s*").captures_at(data, pos)?;
    Some((m.pstr(1), m.end()))
}

fn parse_header(data: &[u8]) -> Parsed {
    // verify this is a valid PPM file
    let Some(m) = rx!(r"^P([1-6])\s+").captures(data) else { return Parsed::Invalid };
    let mut header = Header { number: m.pstr(1), ..Header::default() };
    let mut pos = m.end();
    // note: may contain comments starting with '#'
    if data.get(pos) == Some(&b'#') {
        // must read more if we are in the middle of a comment
        let Some((comment, end)) = comment_lines(data, pos + 1) else { return Parsed::NeedMore };
        header.comment = Some(comment);
        if data.get(end) == Some(&b'#') {
            return Parsed::NeedMore;
        }
        pos = end;
    }
    let Some(m) = rx!(r"\G(\S+)\s+(\S+)\s+").captures_at(data, pos) else { return Parsed::NeedMore };
    header.width = m.pstr(1);
    header.height = m.pstr(2);
    header.file_type = match &header.number[..] {
        b"1" | b"4" => "PBM",
        b"2" | b"5" => "PGM",
        _ => "PPM",
    };
    header.len = m.end();
    if header.file_type == "PBM" {
        return Parsed::Header(header.into()); // (no MaxVal for PBM images)
    }
    if let Some(m) = rx!(r"\G\s*#").captures_at(data, header.len) {
        let Some((comment, end)) = comment_lines(data, m.end()) else { return Parsed::NeedMore };
        header.comment = Some([&header.comment.unwrap_or_default()[..], &comment].concat().into());
        if data.get(end) == Some(&b'#') {
            return Parsed::NeedMore;
        }
        header.len = end;
    }
    let Some(m) = rx!(r"\G(\S+)\s").captures_at(data, header.len) else { return Parsed::NeedMore };
    header.max_val = Some(m.pstr(1));
    header.len = m.end();
    Parsed::Header(header.into())
}

/// Read or write information in a PPM/PGM/PBM image. Returns 0 if this isn't a valid PPM file, or
/// -1 on write error.
///
/// @perl Image::ExifTool::PPM::ProcessPPM
fn process_ppm(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // read as much of the image as necessary to extract the header and comments
    let mut data = Vec::new();
    let mut header = loop {
        let more = raf.read(1024);
        if more.is_empty() {
            return 0;
        }
        data.extend_from_slice(&more);
        match parse_header(&data) {
            Parsed::Header(h) => break *h,
            Parsed::NeedMore => {}
            Parsed::Invalid => return 0,
        }
    };
    // validate numerical values
    let is_number = |n: &PStr| n.iter().all(u8::is_ascii_digit);
    if !is_number(&header.width) || !is_number(&header.height) || !header.max_val.as_ref().is_none_or(is_number) {
        return 0;
    }
    if let Some(comment) = &mut header.comment {
        *comment = clean_comment(comment);
    }
    let is_seal = header.comment.as_ref().is_some_and(|c| c.starts_with(b"<seal seal="));
    et.set_file_type_to(Some(header.file_type), None, None);
    // rewrite the file if requested
    if let Some(out) = &dir.out_file {
        return if rewrite(et, &raf, out, &header, &data[header.len..], is_seal) { 1 } else { -1 };
    }
    // save extracted information
    if et.verbose() > 2 {
        et.vprint(0, format!("{} header ({} bytes):\n", header.file_type, header.len));
        et.verbose_dump(&data, DumpOpts { len: Some(header.len as i64), ..DumpOpts::default() });
    }
    if is_seal {
        let mut dir = DirInfo { data_pt: header.comment.take(), ..DirInfo::default() };
        et.process_directory(&mut dir, table("XMP::SEAL"));
    }
    let values = [
        ("Comment", header.comment),
        ("ImageWidth", Some(header.width)),
        ("ImageHeight", Some(header.height)),
        ("MaxVal", header.max_val),
    ];
    for (tag, val) in values {
        if let Some(val) = val {
            et.found_tag(tag, val);
        }
    }
    1
}

/// Remove "# " at the start of each line, and the trailing newline.
fn clean_comment(comment: &PStr) -> PStr {
    let text = rx!("^# ?"; "m").replace_all(comment, |_| PStr::EMPTY).unwrap_or_else(|| comment.clone());
    let end = text.iter().rposition(|b| !matches!(b, b'\n' | b'\r')).map_or(0, |i| i + 1);
    text.slice(..end)
}

/// Write the file with a new comment. Returns true on success.
fn rewrite(et: &mut ExifTool, raf: &Raf, out: &OutFile, header: &Header, image: &[u8], is_seal: bool) -> bool {
    let (new, nv) = et.get_new_extra("Comment");
    let old = header.comment.clone();
    let mut comment = new.map(|c| c.data());
    let old_value = old.clone().map(Sv::Str);
    if nv.is_some_and(|nv| et.is_overwriting(&nv, old_value.as_ref()) != 0) {
        et.w.changed += 1;
        if let Some(old) = &old_value {
            et.verbose_value("- Comment", old, "");
        }
        if let Some(new) = &comment {
            et.verbose_value("+ Comment", &Sv::from(new), "");
        }
    } else if is_seal && et.w.deletes("SEAL") {
        // delete SEAL comment
        et.verbose_value("- Comment", &old.into(), "");
        et.w.changed += 1;
    } else {
        comment = old; // use existing comment
    }
    let mut text = psprintf!("P%s\n", &header.number).into_vec();
    if let Some(comment) = comment {
        let lines: Vec<&[u8]> = comment.split(|b| *b == b'\n').collect();
        text.extend([b"# ", &lines.join(&b"\n# "[..])[..], b"\n"].concat());
    }
    text.extend([&header.width[..], b" ", &header.height, b"\n"].concat());
    if let Some(max) = &header.max_val {
        text.extend([&max[..], b"\n"].concat());
    }
    // write header and start of image
    if !out.write(text) || !out.write(image) {
        return false;
    }
    // copy over the rest of the image
    loop {
        let data = raf.read(0x10000);
        if data.is_empty() {
            return true;
        }
        if !out.write(&data) {
            return false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(data: &str) -> Option<(String, String, Option<String>, usize)> {
        match parse_header(data.as_bytes()) {
            Parsed::Header(h) => {
                let size = format!("{} {}x{} {}", h.file_type, h.width, h.height, h.max_val.unwrap_or_default());
                Some((size, h.number.to_string(), h.comment.map(|c| clean_comment(&c).to_string()), h.len))
            }
            _ => None,
        }
    }

    #[test]
    fn headers() {
        let expect = |size: &str, number: &str, comment: Option<&str>, len| {
            Some((size.to_string(), number.to_string(), comment.map(str::to_string), len))
        };
        assert_eq!(parse("P6 2 3 255\nabc"), expect("PPM 2x3 255", "6", None, 11));
        assert_eq!(parse("P4\n16 7\nabc"), expect("PBM 16x7 ", "4", None, 8));
        assert_eq!(parse("P2\n# one\n#two\n\n1 2\n9 0"), expect("PGM 1x2 9", "2", Some("one\ntwo"), 21));
        assert_eq!(parse("P5\n1 2\n# a\n255\n0"), expect("PGM 1x2 255", "5", Some("a"), 15));
        assert_eq!(parse("P5\n#x\n1 2\n# a\n255\n0"), expect("PGM 1x2 255", "5", Some("x\na"), 18));
        assert_eq!(parse("P5\n#x"), None);
        assert_eq!(parse("P5\n1 2\n25"), None);
    }
}
