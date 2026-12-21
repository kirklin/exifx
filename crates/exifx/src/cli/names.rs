// SPDX-License-Identifier: GPL-3.0-or-later
//! Names of output files: format codes like "%d%f.txt" (see the `-w` option), numbers to
//! make names unique, and file extensions for extracted data.

use super::bytes::{cat, is_word, number, split_digits};
use super::state::{Binary, Command};
use crate::engine::files::{forward_slashes, is_pc, real_path, windows_long_path};
use crate::engine::ExifTool;
use crate::perl::symtab::is_windows;
use crate::perl::{PStr, Sv};

/// Format codes for a part of the name of the source file or a tag.
const NAME_CODES: &[u8] = b"dDfFeEtgso";
/// Format codes for a number.
const NUMBER_CODES: &[u8] = b"cC";

/// One format code: "%-3.2uf".
struct Code {
    start: usize,
    end: usize,
    sign: Option<u8>,
    /// Numbers before and after the period or colon (`None` if missing).
    width: Option<i64>,
    dot: Option<u8>,
    skip: Option<i64>,
    modifier: Option<u8>,
    letter: u8,
}

/// Find the next format code: `/%([-+]?)(\d*)([.:]?)(\d*)([MODIFIERS]?)([LETTERS])/`
fn next_code(fmt: &[u8], mut pos: usize, modifiers: &[u8], letters: &[u8]) -> Option<Code> {
    fn take(s: &mut &[u8], set: &[u8]) -> Option<u8> {
        let c = s.first().copied().filter(|c| set.contains(c))?;
        *s = &s[1..];
        Some(c)
    }
    fn digits(s: &mut &[u8]) -> Option<i64> {
        let (d, rest) = split_digits(s);
        *s = rest;
        (!d.is_empty()).then(|| number(d))
    }
    loop {
        let start = pos + fmt.get(pos..)?.iter().position(|&b| b == b'%')?;
        let mut s = &fmt[start + 1..];
        let sign = take(&mut s, b"-+");
        let width = digits(&mut s);
        let dot = take(&mut s, b".:");
        let skip = digits(&mut s);
        let modifier = take(&mut s, modifiers);
        if let Some(letter) = take(&mut s, letters) {
            return Some(Code { start, end: fmt.len() - s.len(), sign, width, dot, skip, modifier, letter });
        }
        pos = start + 1;
    }
}

/// Does a file name contain format codes that depend on the source file?
pub fn has_name_codes(fmt: &[u8]) -> bool {
    next_code(fmt, 0, b"lu", NAME_CODES).is_some()
}

/// Does a file name contain any format codes?
pub fn has_codes(fmt: &[u8]) -> bool {
    next_code(fmt, 0, b"lun", &[NAME_CODES, NUMBER_CODES].concat()).is_some()
}

/// Does a file name contain format codes that depend on the tag?
pub fn has_tag_codes(fmt: &[u8]) -> bool {
    next_code(fmt, 0, b"lu", b"tgso").is_some()
}

/// Values for format codes other than those of the source file.
#[derive(Default)]
pub struct TagParts {
    /// %t: tag name
    pub tag: PStr,
    /// %g: group names by family
    pub groups: Vec<PStr>,
    /// %s: suggested extension
    pub ext: PStr,
    /// %o: original file name
    pub original: PStr,
}

/// The parts of a file name.
struct Parts<'a> {
    /// Directory with trailing slash.
    dir: &'a [u8],
    /// Name without extension.
    name: &'a [u8],
    /// Extension with leading period.
    ext: &'a [u8],
}

/// `/^(.*?)([^\/]*?)(\.[^.\/]*)?$/`: this doesn't match if there is a newline in the name of the
/// directory.
fn split_name(file: &[u8]) -> Option<Parts<'_>> {
    let n = file.iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1);
    let (dir, file) = file.split_at(n);
    if dir.contains(&b'\n') {
        return None;
    }
    let e = file.iter().rposition(|&b| b == b'.').unwrap_or(file.len());
    let (name, ext) = file.split_at(e);
    // (without extension, a newline at the end is ignored)
    let name = if ext.is_empty() { name.strip_suffix(b"\n").unwrap_or(name) } else { name };
    Some(Parts { dir, name, ext })
}

/// Replace the format codes in a file name by parts of the name of a source file. `None` if this
/// name can't be split into its parts.
///
/// @perl main::FilenameSPrintf
pub fn filename_sprintf(fmt: &PStr, file: &PStr, extra: &TagParts) -> Option<PStr> {
    // return the format string right away if there are no codes
    if !has_name_codes(fmt) {
        return Some(fmt.clone());
    }
    let file = clean_filename(file.clone()); // make sure we are using forward slashes
    let p = split_name(&file)?;
    // (a "." at the end isn't an extension)
    let ext_only = p.ext.get(1..).unwrap_or(&[]);
    let mut out: Vec<u8> = Vec::new();
    let mut pos = 0;
    while let Some(code) = next_code(fmt, pos, b"lu", NAME_CODES) {
        out.extend_from_slice(&fmt[pos..code.start]);
        pos = code.end;
        let value: Vec<u8> = match code.letter {
            b'd' => p.dir.to_vec(),
            b'D' => {
                let n = p.dir.iter().rposition(|&b| b != b'/').map_or(0, |i| i + 1);
                p.dir[..n].to_vec()
            }
            b'f' => p.name.to_vec(),
            b'F' => [p.name, p.ext].concat(),
            b'e' => ext_only.to_vec(),
            b'E' => p.ext.to_vec(),
            b't' => extra.tag.to_vec(),
            b'g' => {
                // look for %g1, %g2, etc.
                let family = fmt.get(pos).filter(|b| b.is_ascii_digit()).map(|b| usize::from(b - b'0'));
                pos += usize::from(family.is_some());
                extra.groups.get(family.unwrap_or(0)).map_or(Vec::new(), |g| g.to_vec())
            }
            b's' => extra.ext.to_vec(),
            // remove the directory if there is one
            _ => {
                let o = &extra.original;
                o[o.iter().rposition(|&b| b == b'/' || b == b'\\').map_or(0, |i| i + 1)..].to_vec()
            }
        };
        // the field width applies to directory levels instead of characters with ":"
        let levels: Option<Vec<&[u8]>> = (code.dot == Some(b':') && code.letter.eq_ignore_ascii_case(&b'd'))
            .then(|| split_levels(&value));
        let len = levels.as_ref().map_or(value.len(), Vec::len) as i64;
        let mut skip = code.skip.unwrap_or(0);
        if skip >= len {
            continue;
        }
        let width = match code.width {
            Some(w) if w + skip <= len => w,
            _ => len - skip,
        };
        if code.sign == Some(b'-') {
            skip = len - width - skip;
        }
        let range = skip as usize..(skip + width) as usize;
        let mut part = match &levels {
            Some(l) => {
                let mut part = l[range].join(&b'/');
                if code.letter != b'D' {
                    part.push(b'/');
                }
                part
            }
            None => value[range].to_vec(),
        };
        match code.modifier {
            Some(b'u') => part.make_ascii_uppercase(),
            Some(_) => part.make_ascii_lowercase(),
            None => {}
        }
        out.extend_from_slice(&part);
    }
    out.extend_from_slice(&fmt[pos..]); // add rest of file name
    Some(remove_double_slashes(out))
}

/// `split '/', $dir`: trailing empty levels are dropped.
fn split_levels(dir: &[u8]) -> Vec<&[u8]> {
    let mut l: Vec<&[u8]> = dir.split(|&b| b == b'/').collect();
    while l.last().is_some_and(|s| s.is_empty()) {
        l.pop();
    }
    l
}

/// Remove double slashes, except at the beginning to allow Windows UNC paths
/// (`s{(?!^)//}{/}g`).
fn remove_double_slashes(name: Vec<u8>) -> PStr {
    let mut out: Vec<u8> = Vec::with_capacity(name.len());
    let mut i = 0;
    while i < name.len() {
        out.push(name[i]);
        i += if i > 0 && name[i..].starts_with(b"//") { 2 } else { 1 };
    }
    out.into()
}

/// Index as letters: a, b, c, ... z, aa, ab...
///
/// @perl main::Num2Alpha
fn num_to_alpha(mut num: i64) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, char::from(b'a' + num.rem_euclid(26) as u8));
        if num < 26 {
            return s;
        }
        num = num / 26 - 1;
    }
}

/// `sprintf("%.${width}d", $num)`
fn padded(num: i64, width: i64) -> String {
    let digits = format!("{:0width$}", num.unsigned_abs(), width = width.clamp(0, 1000) as usize);
    if num < 0 { format!("-{digits}") } else { digits }
}

/// Does a path have wildcards?
///
/// @perl main::HasWildcards
pub fn has_wildcards(path: &[u8]) -> bool {
    // (they aren't supported for Windows paths with the prefix for long paths)
    if is_windows() && path.len() > 3 && matches!(path[..4], [b'\\' | b'/', b'\\' | b'/', b'?', b'\\' | b'/']) {
        return false;
    }
    path.iter().any(|b| b"*?".contains(b))
}

/// Use forward slashes in a file name on Windows.
///
/// @perl main::CleanFilename
pub fn clean_filename(name: PStr) -> PStr {
    if name.contains(&b'\\') && is_pc() { forward_slashes(&name) } else { name }
}

/// Absolute path of a file, or `None` if it can't be determined. As with Perl's
/// `Cwd::abs_path`, only the directory of the file must exist. `long_path` is the value of the
/// option for long paths on Windows.
///
/// @perl main::AbsPath
pub fn abs_path(file: &PStr, long_path: &Sv) -> Option<PStr> {
    if *file == "*" {
        return None; // (this name stands for all files in a database)
    }
    let full = if is_windows() && long_path.truthy() { Some(windows_long_path(file)) } else { real_path(file) };
    full.map(clean_filename)
}

impl Command {
    /// Make a file name from a format and the name of the source file. `None`, after a warning, if
    /// this isn't possible.
    pub fn format_name(&self, fmt: &PStr, file: &PStr, extra: &TagParts) -> Option<PStr> {
        let name = filename_sprintf(fmt, file, extra);
        if name.is_none() {
            self.warn(cat!["Error: Bad pattern match for file ", file, "\n"]);
        }
        name
    }

    /// Same as [`Command::format_name`] for a format without codes for tags. An empty name if this
    /// isn't possible.
    pub fn name_for(&self, fmt: &PStr, file: &PStr) -> PStr {
        self.format_name(fmt, file, &TagParts::default()).unwrap_or_default()
    }

    /// Replace the codes %c and %C by a number so that the file doesn't exist yet. A name
    /// equal to `ok_file` can be used even if the file exists.
    ///
    /// @perl main::NextUnusedFilename
    pub fn next_unused_filename(&mut self, fmt: PStr, ok_file: Option<&PStr>) -> PStr {
        if next_code(&fmt, 0, b"lun", NUMBER_CODES).is_none() {
            return fmt;
        }
        let ok_id = ok_file.and_then(super::files::file_id);
        let mut last_file = None;
        for copy in 0.. {
            let name = self.numbered_name(&fmt, copy);
            // return now with this name unless the file exists
            let in_use = match self.w.used_names.get(&name) {
                Some(used) => *used,
                None => super::files::output_exists(&name),
            };
            if !in_use {
                return name;
            }
            if let Some(ok_file) = ok_file {
                if name == *ok_file {
                    return name;
                }
                // (absolute paths take much longer, and thousands of names may be in use)
                let id = ok_id.and_then(|_| super::files::file_id(&name));
                let is_other = id.is_some() && id != ok_id;
                let full = |name: &PStr| abs_path(name, &Sv::Int(1));
                if !is_other && full(&name).is_some_and(|p| full(ok_file) == Some(p)) {
                    return ok_file.clone();
                }
            }
            if last_file.as_ref() == Some(&name) {
                return name;
            }
            last_file = Some(name);
        }
        fmt
    }

    /// Replace the codes %c and %C for the n-th try to find an unused name.
    fn numbered_name(&mut self, fmt: &[u8], copy: i64) -> PStr {
        let mut out: Vec<u8> = Vec::new();
        let mut pos = 0;
        while let Some(code) = next_code(fmt, pos, b"lun", NUMBER_CODES) {
            out.extend_from_slice(&fmt[pos..code.start]);
            pos = code.end;
            let (width, width2) = (code.width.unwrap_or(0), code.skip.unwrap_or(0));
            let (num, width) = if code.letter == b'C' {
                let in_dir = code.sign == Some(b'-');
                let seq = if in_dir { &mut self.seq_dir } else { &mut self.seq_num };
                // increment the sequence number for %C if the name is in use and ':' is used
                if copy > 0 && code.dot == Some(b':') {
                    *seq += 1;
                }
                (width + *seq - 1, width2)
            } else {
                if code.dot.is_none() && copy == 0 {
                    continue;
                }
                // add dash or underline separator if '-' or '+' was specified
                match code.sign {
                    Some(b'-') => out.push(b'-'),
                    Some(_) => out.push(b'_'),
                    None => {}
                }
                (copy, width.max(width2))
            };
            match code.modifier {
                Some(m @ (b'l' | b'u')) => {
                    let alpha = num_to_alpha(num);
                    let mut s = "a".repeat((width - alpha.len() as i64).clamp(0, 1000) as usize) + &alpha;
                    if m == b'u' {
                        s.make_ascii_uppercase();
                    }
                    out.extend_from_slice(s.as_bytes());
                }
                m => {
                    let num = num + i64::from(m.is_some());
                    out.extend_from_slice(padded(num, width).as_bytes());
                }
            }
        }
        out.extend_from_slice(&fmt[pos..]); // add rest of file name
        out.into()
    }

    /// File extension for the value of a tag.
    ///
    /// @perl main::SuggestedExtension
    pub fn suggested_extension(&self, et: &mut ExifTool, val: &[u8], tag: &[u8]) -> PStr {
        if self.binary != Binary::Raw {
            return "txt".into();
        }
        let at = |pos: usize, s: &[u8]| val.get(pos..).is_some_and(|v| v.starts_with(s));
        let ext = if at(0, b"\xff\xd8\xff") {
            "jpg"
        } else if is_jpeg2000(val) {
            "jp2"
        } else if [&b"\x89P"[..], b"\x8aM", b"\x8bJ"].iter().any(|s| at(0, s)) && at(2, b"NG\r\n\x1a\n") {
            "png"
        } else if at(0, b"GIF87a") || at(0, b"GIF89a") {
            "gif"
        } else if at(0, b"<?xpacket") || tag == b"XMP" {
            "xmp"
        } else if at(0, b"<?xml") || tag == b"XML" {
            "xml"
        } else if at(0, b"RIFF") && at(8, b"WAVE") {
            "wav"
        } else if tag == b"OriginalRawImage" {
            match et.get_value("OriginalRawFileName", None).defined() {
                Some(name) => return raw_extension(&name.to_pstr()),
                None => data_extension(val, tag),
            }
        } else {
            data_extension(val, tag)
        };
        ext.into()
    }
}

/// Extension of an original raw file.
fn raw_extension(name: &[u8]) -> PStr {
    let ext = name.iter().rposition(|&b| b == b'.').map_or(name, |i| &name[i + 1..]);
    if ext.is_empty() || ext == b"0" { "raw".into() } else { ext.to_ascii_lowercase().into() }
}

fn is_jpeg2000(val: &[u8]) -> bool {
    val.starts_with(b"\xff\x4f\xff\x51\0")
        || (val.starts_with(b"\0\0\0\x0cjP")
            && (val[6..].starts_with(b"  \x0d\x0a\x87\x0a") || val[6..].starts_with(b"\x1a\x1a\x0d\x0a\x87\x0a")))
}

/// The second part of the tests for [`Command::suggested_extension`].
fn data_extension(val: &[u8], tag: &[u8]) -> &'static str {
    let at = |pos: usize, s: &[u8]| val.get(pos..).is_some_and(|v| v.starts_with(s));
    match tag {
        b"EXIF" => return "exif",
        b"ICC_Profile" => return "icc",
        _ => {}
    }
    if at(0, b"MM\0\x2a") || at(0, b"II\x2a\0") {
        return "tiff";
    }
    if at(4, b"ftyp") {
        match val.get(8..12) {
            Some(b"qt  ") => return "mov",
            _ if at(8, b"3gp") => return "3gp",
            _ if at(8, b"mp4") => return "mp4",
            _ if at(8, b"f4v") => return "f4v",
            _ => {}
        }
    }
    let starts_nocase = |s: &[u8]| val.len() >= s.len() && val[..s.len()].eq_ignore_ascii_case(s);
    if starts_nocase(b"<html") || starts_nocase(b"<!DOCTYPE html") {
        return "html";
    }
    if is_rtf(val) {
        return "rtf";
    }
    if !val[..val.len().min(4097)].contains(&0) {
        return "txt";
    }
    if at(0, b"BM") && val.get(17) == Some(&0) {
        "bmp"
    } else if at(0, b"CANON OPTIONAL DATA\0") {
        "vrd"
    } else if at(0, b"IIII\x04\0\x04\0") {
        "dr4"
    } else if [10, 522].iter().any(|&n| at(n, b"\x11\x01") || at(n, b"\0\x11")) {
        "pict"
    } else if at(0, b"\xff\x0a") || is_jxl(val) {
        "jxl"
    } else if at(4, b"jumb\0") && at(12, b"jumdc2pa") {
        "c2pa"
    } else if tag == b"JUMBF" {
        "jumbf"
    } else {
        "dat"
    }
}

/// `/^[\n\r]*\{[\n\r]*\\rtf/`
fn is_rtf(val: &[u8]) -> bool {
    let skip = |s: &[u8]| s.iter().take_while(|b| b"\n\r".contains(b)).count();
    let val = &val[skip(val)..];
    match val.strip_prefix(b"{") {
        Some(v) => v[skip(v)..].starts_with(b"\\rtf"),
        None => false,
    }
}

/// `/\0\0\0\x0cJXL \x0d\x0a......ftypjxl/s` (anywhere in the data)
fn is_jxl(val: &[u8]) -> bool {
    val.windows(23).any(|w| w.starts_with(b"\0\0\0\x0cJXL \x0d\x0a") && &w[16..] == b"ftypjxl")
}

/// Is this a valid module name?
pub fn is_module_name(name: &[u8]) -> bool {
    name.iter().all(|&b| is_word(b) || b == b':')
}

/// Directory name of a file, for a message.
pub fn parent_dir(file: &[u8]) -> &[u8] {
    match file.iter().rposition(|&b| b == b'/') {
        Some(i) => &file[..i],
        None => file,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format(fmt: &str, file: &str) -> String {
        let extra = TagParts {
            tag: "ThumbnailImage".into(),
            groups: vec!["EXIF".into(), "IFD1".into(), "Preview".into()],
            ext: "jpg".into(),
            original: "raw/DSC_1.NEF".into(),
        };
        filename_sprintf(&fmt.into(), &file.into(), &extra).map_or("undef".into(), |n| n.to_text().into_owned())
    }

    #[test]
    fn name_formats() {
        // (all results are from the Perl version)
        let f = "a/bcd/Test.File.JPG";
        assert_eq!(format("plain.txt", f), "plain.txt");
        assert_eq!(format("%d%f.txt", f), "a/bcd/Test.File.txt");
        assert_eq!(format("%d%f.txt", "x"), "x.txt");
        assert_eq!(format("%D|%F|%e|%E", f), "a/bcd|Test.File.JPG|JPG|.JPG");
        assert_eq!(format("%le%uf", f), "jpgTEST.FILE");
        assert_eq!(format("%3f", f), "Tes");
        assert_eq!(format("%-3f", f), "ile");
        assert_eq!(format("%.3f", f), "t.File");
        assert_eq!(format("%2.3f", f), "t.");
        assert_eq!(format("%-2.3f", f), ".F");
        assert_eq!(format("%.99f|", f), "|");
        assert_eq!(format("%1:d", f), "a/");
        assert_eq!(format("%-1:d", f), "bcd/");
        assert_eq!(format("%:1d", f), "bcd/");
        assert_eq!(format("%1:D", f), "a");
        assert_eq!(format("%d/x", f), "a/bcd/x");
        assert_eq!(format("%t_%g.%s", f), "ThumbnailImage_EXIF.jpg");
        assert_eq!(format("%t_%lg1.%s", f), "ThumbnailImage_ifd1.jpg");
        assert_eq!(format("%o", f), "DSC_1.NEF");
        assert_eq!(format("%%f %q", f), "%Test.File %q");
        assert_eq!(format("%c%f", f), "%cTest.File");
        assert_eq!(format("%f.txt", "a\n"), "a.txt");
        assert_eq!(format("%F.txt", "a/b\nc.d\n"), "b\nc.d\n.txt");
        assert_eq!(format("%f.txt", "a\n/b.c"), "undef");
        assert_eq!(format("x.txt", "a\n/b.c"), "x.txt");
        // (the Perl version dies if there is more than one group)
        assert_eq!(format("%t_%g_%g1_%g2.%s", f), "ThumbnailImage_EXIF_IFD1_Preview.jpg");
    }

    #[test]
    fn alpha_index() {
        assert_eq!(num_to_alpha(0), "a");
        assert_eq!(num_to_alpha(25), "z");
        assert_eq!(num_to_alpha(26), "aa");
        assert_eq!(num_to_alpha(27), "ab");
        assert_eq!(num_to_alpha(701), "zz");
        assert_eq!(num_to_alpha(702), "aaa");
        assert_eq!(padded(7, 3), "007");
        assert_eq!(padded(7, 0), "7");
    }

    #[test]
    fn numbered_names() {
        let mut cmd = Command { seq_num: 3, seq_dir: 2, ..Command::default() };
        let mut name = |fmt: &str, copy| cmd.numbered_name(fmt.as_bytes(), copy).to_text().into_owned();
        assert_eq!(name("a%c.txt", 0), "a.txt");
        assert_eq!(name("a%c.txt", 2), "a2.txt");
        assert_eq!(name("a%-c.txt", 2), "a-2.txt");
        assert_eq!(name("a%+.3nc.txt", 0), "a_001.txt");
        assert_eq!(name("a%.2c.txt", 0), "a00.txt");
        assert_eq!(name("a%-uc.txt", 1), "a-B.txt");
        assert_eq!(name("a%C", 0), "a2");
        assert_eq!(name("a%10.4C", 0), "a0012");
        assert_eq!(name("a%-nC", 0), "a2");
        assert_eq!(name("a%-.3nC", 0), "a002");
        assert_eq!(name("a%-.3C", 0), "a001");
        assert_eq!(name("a%2C", 0), "a4");
    }
}
