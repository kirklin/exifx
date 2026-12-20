// SPDX-License-Identifier: GPL-3.0-or-later
//! Characteristics of TXT and CSV files (`Text.pm`).

use crate::engine::charset::is_utf8;
use crate::engine::dirinfo::DirInfo;
use crate::engine::filetype::TEST_LEN;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::{PStr, Regex};
use crate::rx;

crate::subs! { "Image::ExifTool::Text" =>
    Process ProcessTXT = |et, dir, _| process_txt(et, dir);
}

/// What the start of a file tells about its text.
struct Encoding {
    name: &'static str,
    /// Newline sequence, or empty if there is none.
    newline: PStr,
    /// Is there a byte order mark? (`None` if that makes no sense for the encoding.)
    bom: Option<bool>,
    /// Result of `IsUTF8`. `None` for UTF-16 and UTF-32.
    utf8: Option<i64>,
}

/// Make our best guess at the character encoding (EBCDIC is not supported). `None` if this is
/// probably not a text file.
fn guess_encoding(data: &[u8]) -> Option<Encoding> {
    let newline = |re: &Regex| -> PStr {
        // (remove nulls from newline sequence)
        let nl = re.captures(data).map_or(&b""[..], |c| c.get(1).unwrap_or_default());
        nl.iter().copied().filter(|&b| b != 0).collect::<Vec<u8>>().into()
    };
    let is_control = |b: &u8| matches!(b, 0..=6 | 0x0e..=0x1a | 0x1c..=0x1f | 0x7f);
    if data.iter().any(is_control) {
        // file contains weird control characters, could be multi-byte Unicode
        let (name, newline) = if data.starts_with(b"\xff\xfe\0\0") {
            ("utf-32le", newline(rx!(r"(\r\0\0\0\n|\r|\n)\0\0\0")))
        } else if data.starts_with(b"\0\0\xfe\xff") {
            ("utf-32be", newline(rx!(r"\0\0\0(\r\0\0\0\n|\r|\n)")))
        } else if data.starts_with(b"\xff\xfe") {
            ("utf-16le", newline(rx!(r"(\r\0\n|\r|\n)\0")))
        } else if data.starts_with(b"\xfe\xff") {
            ("utf-16be", newline(rx!(r"\0(\r\0\n|\r|\n)")))
        } else {
            return None; // probably not a text file
        };
        // (we don't recognize UTF-16/UTF-32 without a byte order mark)
        return Some(Encoding { name, newline, bom: Some(true), utf8: None });
    }
    let utf8 = is_utf8(data, true);
    Some(Encoding {
        name: match utf8 {
            0 => "us-ascii",
            1.. => "utf-8",
            _ => encoding_8bit(data),
        },
        newline: newline(rx!(r"(\r\n|\r|\n)")),
        bom: (utf8 > 0).then(|| data.starts_with(b"\xef\xbb\xbf")),
        utf8: Some(utf8),
    })
}

/// Encoding of a text that is neither ASCII nor UTF-8.
fn encoding_8bit(data: &[u8]) -> &'static str {
    if data.iter().any(|b| matches!(b, 0x80..=0x9f)) {
        "unknown-8bit"
    } else {
        "iso-8859-1"
    }
}

/// Extract some stats from a text file. Returns 1 on success, 0 if this wasn't a text file.
///
/// @perl Image::ExifTool::Text::ProcessTXT
fn process_txt(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let fast = et.options.fast_scan.to_num();
    let mut data = dir.get("TestBuff").data();
    if data.is_empty() {
        return 0; // can't call it a text file if it has no text
    }
    // read more from the file if necessary
    if fast < 3.0 && data.len() as i64 == TEST_LEN {
        data = raf.read(65536);
        if data.is_empty() {
            return 0;
        }
    }
    let Some(enc) = guess_encoding(&data) else { return 0 };
    let table = table("Text::Main");

    et.set_file_type();
    et.handle_tag(table, "MIMEEncoding", enc.name);

    if fast == 3.0 || !raf.seek(0, 0) {
        return 1;
    }
    if let Some(bom) = enc.bom {
        et.handle_tag(table, "ByteOrderMark", i64::from(bom));
    }
    et.handle_tag(table, "Newlines", &enc.newline);

    let Some(utf8) = enc.utf8.filter(|_| fast == 0.0) else { return 1 };
    if et.get("FileType").str_eq("CSV") {
        csv_stats(et, &raf, table);
        return 1;
    }
    let size = et.raw_value("FileSize");
    if size.truthy()
        && size.to_num() > 20_000_000.0
        && et.warn_minor("Not counting lines/words in text file larger than 20 MB", 2)
    {
        return 1;
    }
    text_stats(et, &raf, table, enc.name, enc.newline, utf8);
    1
}

/// Generate stats for CSV files.
fn csv_stats(et: &mut ExifTool, raf: &Raf, table: Table) {
    let mut format: Option<(&str, i64)> = None; // (delimiter and number of columns)
    let mut quote: Option<PStr> = None;
    let mut rows = 0;
    while let Some(line) = raf.read_line() {
        if let Some((delim, _)) = format {
            if quote.is_none() {
                quote = quoted(delim).captures(&line).map(|c| c.pstr(2));
            }
        } else {
            format = Some(csv_format(&line, &mut quote));
        }
        rows += 1;
        if rows == 1000 && et.warn_minor("Not counting rows past 1000", 2) {
            rows = 0;
            break;
        }
    }
    let (delim, columns) = format.map_or(("", None), |(d, n)| (d, Some(n)));
    et.handle_tag(table, "Delimiter", delim);
    et.handle_tag(table, "Quoting", quote.unwrap_or_default());
    et.handle_tag(table, "ColumnCount", columns);
    if rows != 0 {
        et.handle_tag(table, "RowCount", rows);
    }
}

/// Matches a field in quotes: `/(^|$delim)(["'])(.*?)\2(?=$delim|$)/s`
fn quoted(delim: &str) -> &'static Regex {
    match delim {
        "," => rx!(r#"(^|,)(["'])(.*?)\2(?=,|$)"#; "s"),
        ";" => rx!(r#"(^|;)(["'])(.*?)\2(?=;|$)"#; "s"),
        "\t" => rx!(r#"(^|\t)(["'])(.*?)\2(?=\t|$)"#; "s"),
        _ => rx!(r#"(^|)(["'])(.*?)\2(?=|$)"#; "s"),
    }
}

/// Delimiter and number of columns in the first line of a CSV file.
fn csv_format(line: &[u8], quote: &mut Option<PStr>) -> (&'static str, i64) {
    let count = |text: &[u8], delim: u8| text.iter().filter(|&&b| b == delim).count() as i64;
    let (comma, semicolon, tab) = (count(line, b','), count(line, b';'), count(line, b'\t'));
    let (delim, mut n) = if comma > semicolon && comma > tab {
        (",", comma)
    } else if semicolon > tab {
        (";", semicolon)
    } else if tab != 0 {
        ("\t", tab)
    } else {
        return ("", 1);
    };
    // account for delimiters in quotes (simplistically)
    for c in quoted(delim).captures_iter(line) {
        *quote = Some(c.pstr(2));
        n -= count(&c[3], delim.as_bytes()[0]);
    }
    (delim, n + 1)
}

/// Count lines/words and check encoding of the rest of the file.
fn text_stats(et: &mut ExifTool, raf: &Raf, table: Table, encoding: &'static str, mut newline: PStr, mut utf8: i64) {
    let mut enc = encoding;
    let (mut lines, mut words) = (0, 0);
    let sep = if newline.is_empty() { PStr::from("\n") } else { newline.clone() };
    while let Some(line) = raf.read_line_sep(&sep) {
        lines += 1;
        words += line.split(|b| matches!(b, b' ' | b'\t'..=b'\r')).filter(|w| !w.is_empty()).count() as i64;
        if newline.is_empty() {
            if let Some(c) = rx!(r"(\r\n|\r|\n)$").captures(&line) {
                // (the first line must have been longer than 64 kB)
                newline = c.pstr(1);
                et.value.insert("Newlines".into(), (&newline).into());
            }
        }
        if raf.tell() < 65536 {
            continue;
        }
        // continue to check encoding after the first 64 kB
        if utf8 >= 0 {
            // (if ascii or utf8)
            utf8 = is_utf8(&line, false);
            if utf8 > 0 {
                enc = "utf-8";
            } else if utf8 < 0 {
                enc = encoding_8bit(&line);
            }
        } else if enc == "iso-8859-1" {
            enc = encoding_8bit(&line);
        }
    }
    // (MIMEEncoding may not exist if it was ignored)
    let old = et.raw_value("MIMEEncoding");
    if old.is_defined() && !old.str_eq(enc) {
        et.value.insert("MIMEEncoding".into(), enc.into());
        et.vprint(0, format!("  MIMEEncoding [override] = {enc}\n"));
    }
    et.handle_tag(table, "LineCount", lines);
    et.handle_tag(table, "WordCount", words);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::testing::read;

    /// Values of the tags for a file with this extension, without the names.
    fn text(data: &[u8], ext: &str, fast: i64) -> String {
        let mut et = ExifTool::new();
        et.set("FILE_TYPE", "TXT");
        et.set("FILE_EXT", ext);
        et.set_option("FastScan", fast);
        let tags = read(&mut et, process_txt, data);
        tags.iter().map(|t| t.split_once('=').map_or("", |t| t.1)).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn encodings() {
        // encoding, byte order mark (if there can be one), newline, lines, words
        assert_eq!(text(b"abc def\nx", "TXT", 0), "us-ascii \\x0a 2 3");
        assert_eq!(text(b"a\r\nb\r\n", "TXT", 0), "us-ascii \\x0d\\x0a 2 2");
        assert_eq!(text(b"a\rb", "TXT", 0), "us-ascii \\x0d 2 2");
        assert_eq!(text(b"no newline", "TXT", 0), "us-ascii  1 2");
        assert_eq!(text(b"  spaces  and\ttabs \n words\n", "TXT", 0), "us-ascii \\x0a 2 4");
        assert_eq!(text(b"a\x1b[0m\n", "TXT", 0), "us-ascii \\x0a 1 1");
        assert_eq!(text(b"\xef\xbb\xbfa\n", "TXT", 0), "utf-8 1 \\x0a 1 1");
        assert_eq!(text("\u{e9}t\u{e9}\n\n".as_bytes(), "TXT", 0), "utf-8 0 \\x0a 2 1");
        assert_eq!(text(b"\xe9t\xe9\n", "TXT", 0), "iso-8859-1 \\x0a 1 1");
        assert_eq!(text(b"\x93a\x94\n", "TXT", 0), "unknown-8bit \\x0a 1 1");
        assert_eq!(text(b"\xff\xfea\0\r\0\n\0b\0 \0c\0", "TXT", 0), "utf-16le 1 \\x0d\\x0a");
        assert_eq!(text(b"\xfe\xff\0a\0\n", "TXT", 0), "utf-16be 1 \\x0a");
        assert_eq!(text(b"\xff\xfe\0\0a\0\0\0\n\0\0\0", "TXT", 0), "utf-32le 1 \\x0a");
        assert_eq!(text(b"\0\0\xfe\xff\0\0\0a\0\0\0\r", "TXT", 0), "utf-32be 1 \\x0d");
        assert!(guess_encoding(b"a\0b").is_none());
        assert_eq!(text(b"\xef\xbb\xbfa\n", "TXT", 1), "utf-8 1 \\x0a");
        assert_eq!(text(b"\xef\xbb\xbfa\n", "TXT", 3), "utf-8");
    }

    #[test]
    fn csv() {
        // encoding, newline, delimiter, quotes, columns, rows
        assert_eq!(text(b"a,b;c\n\"x,y\",2;3\n", "CSV", 0), "us-ascii \\x0a ;  2 2");
        assert_eq!(text(b"a\tb\n1\t2\n3\t4\n", "CSV", 0), "us-ascii \\x0a \\x09  2 3");
        assert_eq!(text(b"'a','b'\n", "CSV", 0), "us-ascii \\x0a , ' 2 1");
        assert_eq!(text(b"a;b\n", "CSV", 0), "us-ascii \\x0a ;  2 1");
        assert_eq!(text(b"abc", "CSV", 0), "us-ascii    1 1");
        assert_eq!(text(b"a;b\n", "CSV", 1), "us-ascii \\x0a");
    }
}
