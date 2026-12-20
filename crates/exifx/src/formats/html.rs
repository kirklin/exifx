// SPDX-License-Identifier: GPL-3.0-or-later
//! Information in the header of HTML files, and escaping of text for HTML (`HTML.pm`).

use super::postscript::get_input_record_separator;
use super::xmp::{escape_xml, unescape_with, unescape_xml};
use crate::engine::charset::{self, push_utf8, unpack_utf8, TextOrder};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_tag_table, table, Table};
use crate::engine::ExifTool;
use crate::perl::{self, wide, PStr, Sv};
use crate::{groups, pdata, rx, taginfo};
use crate::pcat;
use rustc_hash::FxHashMap;
use std::sync::OnceLock;

crate::subs! { "Image::ExifTool::HTML" =>
    Process ProcessHTML = |et, dir, _| process_html(et, dir);
    Val SetHTMLCharset = set_html_charset;
    Val EscapeHTML = |_, a| escape_html_as(&text(a), charset(a).as_deref()).into();
    Val UnescapeHTML = |_, a| unescape_html_as(&text(a), charset(a).as_deref()).into();
}

/// First argument of a function: the text.
fn text(args: &[Sv]) -> PStr {
    args.first().map(Sv::to_pstr).unwrap_or_default()
}

/// Second argument of a function: the character set of the text, if it is given.
fn charset(args: &[Sv]) -> Option<String> {
    args.get(1).filter(|e| e.truthy()).map(|e| e.to_pstr().to_text().into_owned())
}

/// Set HTMLCharset member based on content type. Returns the original string.
///
/// @perl Image::ExifTool::HTML::SetHTMLCharset
fn set_html_charset(et: &mut ExifTool, args: &[Sv]) -> Sv {
    let val = args.first().cloned().unwrap_or_default();
    if let Some(m) = rx!(r#"charset=['"]?([-\w]+)"#).captures(&val.to_pstr()) {
        let name = pdata!("HTML.pm/htmlCharset").lookup(m[1].to_ascii_lowercase());
        et.set("HTMLCharset", name.map_or(Sv::Undef, |n| n.to_sv()));
    }
    val
}

/// `$entityName{$num}`: name of a character for a character reference.
fn entity_name(num: u32) -> Option<&'static str> {
    static NAMES: OnceLock<FxHashMap<i64, &'static str>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let names = pdata!("HTML.pm/entityNum").iter().filter_map(|(name, num)| {
            Some((num.to_int(), std::str::from_utf8(name).ok()?))
        });
        names.filter(|(num, _)| *num != 39).collect() // 'apos' is not valid HTML
    });
    names.get(&num.into()).copied()
}

/// `EscapeHTML($str)`: escape any special characters for HTML, which includes everything that
/// isn't ASCII.
pub fn escape_html(s: &PStr) -> PStr {
    escape_html_as(s, None)
}

/// `EscapeHTML($str, $enc)`: escape a string in the given character set (UTF-8 by default).
///
/// @perl Image::ExifTool::HTML::EscapeHTML
pub fn escape_html_as(s: &PStr, enc: Option<&str>) -> PStr {
    wide::map(s, |s| escape_bytes(&s, enc))
}

fn escape_bytes(s: &PStr, enc: Option<&str>) -> PStr {
    // escape XML characters
    let s = escape_xml(s);
    if s.is_ascii() {
        return s;
    }
    let Some(enc) = enc.filter(|e| *e != "UTF8") else { return escape_wide(&s) };
    let order = TextOrder::Current;
    let convert = || {
        let utf8 = charset::convert(&s, enc, order, "UTF8", order);
        charset::convert(&escape_wide(&utf8), "UTF8", order, enc, order)
    };
    perl::collect_warnings(convert).0
}

/// Escape any non-ASCII characters for HTML.
///
/// @perl Image::ExifTool::HTML::EscapeChar
fn escape_wide(s: &[u8]) -> PStr {
    let mut out = Vec::with_capacity(s.len() + 16);
    let mut rest = s;
    while let Some((&b, next)) = rest.split_first() {
        // (only the first character is used if there are too many continuation bytes)
        let extra = next.iter().take_while(|b| matches!(b, 0x80..=0xbf)).count();
        if !matches!(b, 0xc2..=0xf7) || extra == 0 {
            out.push(b);
            rest = next;
            continue;
        }
        let num = first_char(&rest[..=extra]);
        match entity_name(num) {
            Some(name) => out.extend_from_slice(format!("&{name};").as_bytes()),
            None => out.extend_from_slice(format!("&#x{num:x};").as_bytes()),
        }
        rest = &next[extra..];
    }
    out.into()
}

/// `unpack('C0U', $ch)`: number of a UTF-8 character. The result is 0 if it is malformed.
fn first_char(s: &[u8]) -> u32 {
    let (len, min) = match s[0] {
        ..0xe0 => (2, 0x80),
        0xe0..0xf0 => (3, 0x800),
        0xf0.. => (4, 0x10000),
    };
    match s.get(..len).map(unpack_utf8).as_deref() {
        Some(&[num]) if num >= min => num,
        _ => 0,
    }
}

/// `UnescapeHTML($str)`: convert character references to UTF-8.
pub fn unescape_html(s: &PStr) -> PStr {
    unescape_html_as(s, None)
}

/// `UnescapeHTML($str, $enc)`: convert character references to the given character set.
///
/// @perl Image::ExifTool::HTML::UnescapeHTML
pub fn unescape_html_as(s: &PStr, enc: Option<&str>) -> PStr {
    let entities = pdata!("HTML.pm/entityNum");
    unescape_with(s, &|name| entities.lookup(name).and_then(|n| u32::try_from(n.to_int()).ok()), enc)
}

/// Read the start of an HTML file up to the end of its header. The result begins after
/// "<head".
fn read_header(raf: &Raf, newline: &[u8]) -> Option<Vec<u8>> {
    let mut doc: Option<Vec<u8>> = None;
    while let Some(line) = raf.read_line_sep(newline) {
        let Some(doc) = &mut doc else {
            // look for 'head' element
            doc = rx!(r"<head\b"; "i").captures(&line).map(|m| m.after().to_vec());
            continue;
        };
        doc.extend_from_slice(&line);
        if rx!("</head>"; "i").is_match(&line) {
            break;
        }
    }
    doc
}

/// Extract information from a HTML file.
///
/// @perl Image::ExifTool::HTML::ProcessHTML
fn process_html(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // validate HTML or XHTML file
    let buff = raf.read(256);
    let start = rx!(r"^(\xef\xbb\xbf)?\s*<(!DOCTYPE\s+HTML|HTML|\?xml)"; "i").captures(&buff);
    let Some(start) = start else { return 0 };
    if &start[2] == b"?xml" && !rx!(r"<(!DOCTYPE\s+)?HTML"; "i").is_match(&buff) {
        return 0;
    }
    et.set_file_type();
    if !raf.seek(0, 0) {
        et.warn("Seek error");
        return 1;
    }
    let Some(newline) = get_input_record_separator(&raf) else {
        et.warn("Invalid HTML data");
        return 1;
    };
    // extract header information
    let Some(doc) = read_header(&raf, newline) else { return 1 };

    // process all elements in header
    let mut pos = 0;
    while let Some(m) = rx!(r"<([\w:.-]+)(.*?)>"; "s").captures_at(&doc, pos) {
        let (name, attrs) = (&m[1], &m[2]);
        let tag = name.to_ascii_lowercase();
        pos = m.end();
        let mut val = PStr::EMPTY;
        if !rx!("/$").is_match(attrs) { // self-contained XHTML tags end in '/>'
            // look for element close
            match find_end_tag(&doc[pos..], name) {
                Some(len) => {
                    val = doc[pos..pos + len].into();
                    pos += len + name.len() + 3;
                }
                None if tag != b"meta" => continue, // META tags don't need to be closed
                None => (),
            }
        }
        match &tag[..] {
            b"meta" => process_meta(et, attrs, val, newline),
            b"xml" => process_xml(et, &val),
            // the only other element we process is TITLE
            b"title" => found_html(et, table("HTML::Main"), None, &tag.into(), &name.into(), &val, newline),
            _ => (),
        }
    }
    1
}

/// Position of the next end tag. (The name is used as a regular expression in ExifTool, so a dot
/// matches any character.)
fn find_end_tag(doc: &[u8], name: &[u8]) -> Option<usize> {
    let end = [b"</", name, b">"].concat();
    let same = |(a, b): (&u8, &u8)| a == b || *b == b'.';
    doc.windows(end.len()).position(|s| s.iter().zip(&end).all(same))
}

/// Parse HTML META element.
fn process_meta(et: &mut ExifTool, attrs: &[u8], val: PStr, newline: &[u8]) {
    // tag name is in NAME or HTTP-EQUIV attribute
    let name: PStr = if let Some(m) = rx!(r#"\bname\s*=\s*['"]?([\w:.-]+)"#; "si").captures(attrs) {
        m.pstr(1)
    } else if let Some(m) = rx!(r#"\bhttp-equiv\s*=\s*['"]?([\w:.-]+)"#; "si").captures(attrs) {
        [b"HTTP-equiv.", &m[1]].concat().into()
    } else {
        return; // no name
    };
    let mut tag: PStr = name.to_ascii_lowercase().into();
    if tag == "0" {
        return;
    }
    // tag value is in CONTENT attribute
    let content = rx!(r#"\bcontent\s*=\s*(['"])(.*?)\1"#; "si").captures(attrs);
    let content = content.or_else(|| rx!(r#"\bcontent\s*=\s*(['"]?)([\w:.-]+)"#; "si").captures(attrs));
    let val = match content {
        Some(m) => m.pstr(2),
        None if val.is_empty() => return,
        None => val,
    };
    // isolate group name (separator is '.' in HTML, but ':' in ref 2)
    let mut table = table("HTML::Main");
    let mut group = None;
    if let Some(m) = rx!(r"^([\w-]+)[:.]([\w-]+)").captures(&tag.clone()) {
        match sub_table(et, table, &m[1]) {
            Some(t) => {
                table = t;
                tag = m.pstr(2);
            }
            None => tag = [&m[1], b".", &m[2]].concat().into(),
        }
        group = Some(m.pstr(1));
    }
    found_html(et, table, group, &tag, &name, &val, newline);
}

/// Table for the tags of a group.
fn sub_table(et: &mut ExifTool, main: Table, group: &[u8]) -> Option<Table> {
    let info = et.get_tag_info(main, group)?;
    get_tag_table(info.sub_dir()?.tag_table.as_ref()?)
}

/// Extract a tag, which is added to the table if it isn't there. `name` is the original name.
fn found_html(
    et: &mut ExifTool,
    table: Table,
    group: Option<PStr>,
    tag: &PStr,
    name: &PStr,
    val: &PStr,
    newline: &[u8],
) {
    if !table.contains(tag) {
        let new = rx!(r"\W+(\w)"; "s").replace_all(name, |m| m[1].to_ascii_uppercase().into());
        let info = taginfo! { "Name" => new.as_ref().unwrap_or(name) };
        info.set_groups(match group.filter(|g| *g != "0") {
            Some(g) if g == "http-equiv" => groups!(0 => "HTML", 1 => "HTTP-equiv"),
            Some(g) => groups!(0 => "HTML", 1 => PStr::from([b"HTML-", &g[..]].concat())),
            None => groups!(0 => "HTML"),
        });
        add_tag_to_table(table, tag, info, false);
        et.vprint(0, [b"  [adding ", &tag[..], b" '", name, b"']\n"].concat());
    }
    // recode if necessary
    let val = decode(et, val);
    // replace linefeeds and indenting spaces
    let val = join_lines(&val, newline);
    et.handle_tag(table, tag, unescape_html(&val)); // unescape HTML character references
}

/// Recode a value if the character set of the file is known.
fn decode(et: &mut ExifTool, val: &PStr) -> PStr {
    match et.get("HTMLCharset") {
        set if set.truthy() => et.decode(val, &set.to_text()),
        _ => val.clone(),
    }
}

/// Replace white space that contains line breaks by single spaces: `s{\s*$/\s*}{ }sg`
fn join_lines(val: &[u8], newline: &[u8]) -> PStr {
    let is_space = |b: &u8| b.is_ascii_whitespace() || *b == b'\x0b';
    let mut out = Vec::with_capacity(val.len());
    let mut rest = val;
    while let Some(first) = rest.first() {
        let len = rest.iter().take_while(|b| is_space(b) == is_space(first)).count();
        let (part, next) = rest.split_at(len);
        match is_space(first) && part.windows(newline.len()).any(|s| s == newline) {
            true => out.push(b' '),
            false => out.extend_from_slice(part),
        }
        rest = next;
    }
    out.into()
}

/// Parse XML tags (quick-and-dirty) of Microsoft Office.
fn process_xml(et: &mut ExifTool, xml: &PStr) {
    et.vprint(0, "Parsing XML\n");
    for m in rx!(r"<([\w-]+):([\w-]+)(\s.*?)?>([^<]*?)</\1:\2>").captures_iter(xml) {
        let Some(table) = sub_table(et, table("HTML::Main"), &m[1]) else { continue };
        let tag = m.pstr(2);
        if !table.contains(&tag) {
            let name = xml_tag_name(&tag.ucfirst());
            et.vprint(0, pcat!["  [adding ", tag, " '", name, "']\n"]);
            add_tag_to_table(table, &tag, taginfo! { "Name" => name }, false);
        }
        let val = decode(et, &m.pstr(4));
        et.handle_tag(table, &tag, unescape_xml(&val));
    }
}

/// Tag name for an XML element of Microsoft Office: "My_x0020_name" => "MyName".
fn xml_tag_name(tag: &PStr) -> PStr {
    // convert hex codes
    let mut wide = false;
    let name = rx!("_x([0-9a-f]{4})_"; "i").replace_all(tag, |m| {
        let num = u32::from_str_radix(&m.text(1), 16).unwrap_or(0);
        wide |= num > 0xff;
        let mut c = Vec::new();
        push_utf8(&mut c, num);
        c.into()
    });
    let name = name.as_ref().unwrap_or(tag);
    // capitalize all words in tag name
    // (Perl knows characters that aren't ASCII only if one of them is above U+00FF)
    let name = name.to_text();
    let mut chars = name.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if !(c.is_ascii_whitespace() || c == '\x0b' || (wide && c.is_whitespace())) {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(c) if wide => out.extend(c.to_uppercase()),
            Some(c) => out.push(c.to_ascii_uppercase()),
            None => (),
        }
    }
    // remove illegal characters (also hex code wide chars)
    out.retain(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::testing::read;

    // (expected values are those of ExifTool)
    #[test]
    fn escape() {
        for (s, want) in [
            (&b"a<b>&\"'c"[..], &b"a&lt;b&gt;&amp;&quot;&#39;c"[..]),
            (b"\xc3\xa9 \xe2\x82\xac \xf0\x9f\x98\x80 \xc2\xa0\xc2\x80", b"&eacute; &euro; &#x1f600; &nbsp;&#x80;"),
            // bytes that aren't UTF-8 are only escaped if they look like it
            (b"\xff\xe9\xc3 \xc0\x80", b"\xff\xe9\xc3 \xc0\x80"),
            (b"\xe2\x82A\xe0\x80\x80\xf0\x80\x80\x80", b"&#x0;A&#x0;&#x0;"),
            (b"\xe2\x82\xac\x80\x81x\xe2\x82\xe2\x82\xac", b"&euro;x&#x0;&euro;"),
            (b"\xed\xa0\x80\xf4\x90\x80\x80\xf7\xbf\xbf\xbf", b"&#xd800;&#x110000;&#x1fffff;"),
        ] {
            assert_eq!(escape_html(&s.into()), want, "{}", String::from_utf8_lossy(s));
        }
    }

    #[test]
    fn unescape() {
        let s = "&eacute;&hearts;&#x20ac;&#233;&apos;&foo;&AMP;&amp;lt;&Eacute;".into();
        assert_eq!(unescape_html(&s), "\u{e9}\u{2665}\u{20ac}\u{e9}'&foo;&AMP;&lt;\u{c9}");
        assert_eq!(unescape_html_as(&s, Some("Latin")), b"\xe9?\x80\xe9'&foo;&AMP;&lt;\xc9");
    }

    #[test]
    fn end_tags() {
        assert_eq!(find_end_tag(b"text</b></a>", b"a"), Some(8));
        assert_eq!(find_end_tag(b"text</b></A>", b"a"), None);
        assert_eq!(find_end_tag(b"text</o:p></oxp>", b"o.p"), Some(4));
    }

    #[test]
    fn line_breaks() {
        assert_eq!(join_lines(b"a \n\t b\n\nc  d\n", b"\n"), "a b c  d ");
        assert_eq!(join_lines(b"a \r\n b\n c\r", b"\r\n"), "a b\n c\r");
    }

    #[test]
    fn names_of_xml_elements() {
        for (tag, name) in [
            ("My_x0020_own_x00e9_tag", "MyOwntag"),
            ("Wide_x3000_space_x0131_", "WideSpace"),
            ("A_x00A0_b", "Ab"),
            ("A_x00a0_b_x3000_", "AB"),
            ("A.b-c", "Ab-c"),
        ] {
            assert_eq!(xml_tag_name(&tag.into()), name, "{tag}");
        }
    }

    #[test]
    fn head() {
        let html = "<!DOCTYPE html>\n<html><head><title>A &amp; <b>B</b>\n title</title>\n\
            <meta name=\"Author\" content=\"Phil &eacute;\">\n\
            <META NAME='dc.Creator' content='x'><meta name=keywords content=\"a, b\">\n\
            <meta http-equiv=\"Content-Type\" content=\"text/html; charset=iso-8859-1\">\n\
            <meta http-equiv=\"refresh\" content=\"5\">\n\
            <meta name=\"My-Tag\" content=\"1\"><meta property=\"og:title\" content=\"og\">\n\
            <!-- <meta name=\"hidden\" content=\"x\"> -->\n\
            <xml><o:DocumentProperties><o:Author>Me</o:Author><o:LastAuthor>&lt;x&gt;</o:LastAuthor>\
            </o:DocumentProperties></xml>\n</head><body><meta name=\"late\" content=\"y\"></body></html>\n";
        let tags = [
            "HTML:Title=A & <b>B</b> title",
            r"HTML:Author (1)=Phil \xc3\xa9",
            "HTML-dc:Creator=x",
            "HTML:Keywords=a, b",
            "HTTP-equiv:ContentType=text/html; charset=iso-8859-1",
            "HTTP-equiv:Refresh=5",
            "HTML:MyTag=1",
            "HTML:Hidden=x",
            "HTML-office:Author=Me",
            "HTML-office:LastAuthor=<x>",
        ];
        assert_eq!(read(&mut ExifTool::new(), process_html, html), tags);
    }
}
