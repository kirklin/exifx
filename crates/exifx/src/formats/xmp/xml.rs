// SPDX-License-Identifier: GPL-3.0-or-later
//! Escaping of text in XML, and base64.

use crate::engine::charset;
use crate::perl::{utf8, wide, PStr};

/// Finds the number of a character by the name used in a character reference.
pub type EntityLookup<'a> = &'a dyn Fn(&[u8]) -> Option<u32>;

/// `$charName{$ch}`: name of a character that must be escaped.
fn char_name(b: u8) -> Option<&'static str> {
    Some(match b {
        b'"' => "quot",
        b'&' => "amp",
        b'\'' => "#39",
        b'<' => "lt",
        b'>' => "gt",
        _ => return None,
    })
}

/// `$charNum{$name}`
fn char_num(name: &[u8]) -> Option<u32> {
    Some(match name {
        b"quot" => 34,
        b"amp" => 38,
        b"apos" => 39,
        b"lt" => 60,
        b"gt" => 62,
        _ => return None,
    })
}

/// `EscapeXML($str)`: escape the characters that have a special meaning in XML.
///
/// @perl Image::ExifTool::XMP::EscapeXML
pub fn escape_xml(s: &PStr) -> PStr {
    let Some(first) = s.iter().position(|&b| char_name(b).is_some()) else { return s.clone() };
    let mut out = Vec::with_capacity(s.len() + 16);
    out.extend_from_slice(&s[..first]);
    for &b in &s[first..] {
        push_escaped(&mut out, b);
    }
    if wide::is_wide(s) { wide::mark(out) } else { out.into() }
}

fn push_escaped(out: &mut Vec<u8>, b: u8) {
    match char_name(b) {
        Some(name) => {
            out.push(b'&');
            out.extend_from_slice(name.as_bytes());
            out.push(b';');
        }
        None => out.push(b),
    }
}

/// `UnescapeXML($str)`: replace character references by UTF-8 characters.
pub fn unescape_xml(s: &PStr) -> PStr {
    unescape_with(s, &char_num, None)
}

/// `UnescapeXML($str, \%conv, $enc)`: replace character references, with other names for
/// characters and for another character set.
///
/// @perl Image::ExifTool::XMP::UnescapeXML
pub fn unescape_with(s: &PStr, conv: EntityLookup<'_>, enc: Option<&str>) -> PStr {
    let Some(mut amp) = s.iter().position(|&b| b == b'&') else { return s.clone() };
    let mut out = Vec::with_capacity(s.len());
    let mut done = 0;
    loop {
        // (character reference: '#' if it is numerical, word characters, and a semicolon)
        let start = amp + 1;
        let digits = start + usize::from(s.get(start) == Some(&b'#'));
        let len = s[digits..].iter().take_while(|&&b| b.is_ascii_alphanumeric() || b == b'_').count();
        let end = digits + len;
        let mut next = start;
        if len > 0 && s.get(end) == Some(&b';') {
            out.extend_from_slice(&s[done..amp]);
            push_char(&mut out, &s[start..end], conv, enc);
            done = end + 1;
            next = done;
        }
        match s[next..].iter().position(|&b| b == b'&') {
            Some(i) => amp = next + i,
            None => break,
        }
    }
    out.extend_from_slice(&s[done..]);
    out.into()
}

/// `UnescapeChar($ch, \%conv, $enc)`: add the character for a character reference without its
/// '&' and ';' ("quot", "#34", "#x22"), or the reference itself if it isn't valid.
///
/// @perl Image::ExifTool::XMP::UnescapeChar
fn push_char(out: &mut Vec<u8>, ch: &[u8], conv: EntityLookup<'_>, enc: Option<&str>) {
    let number = |digits: &[u8], radix: u32| {
        digits.iter().try_fold(0u64, |n, &b| {
            Some(n.saturating_mul(radix.into()).saturating_add((b as char).to_digit(radix)?.into()))
        })
    };
    let val = conv(ch).map(u64::from).or_else(|| match ch {
        [b'#', b'x', hex @ ..] if !hex.is_empty() => number(hex, 16).inspect(|_| {
            if hex.len() > 8 {
                crate::perl::num::hex(hex); // (for the warnings about large numbers)
            }
        }),
        [b'#', dec @ ..] if !dec.is_empty() => number(dec, 10),
        _ => None,
    });
    // (Perl terminates the program if a number is larger)
    match (val.filter(|c| *c <= utf8::MAX_CHAR), enc) {
        (None, _) => {
            out.push(b'&');
            out.extend_from_slice(ch);
            out.push(b';');
        }
        (Some(c), Some(enc)) if c >= 0x80 && enc != "UTF8" => {
            let mut text = Vec::new();
            utf8::push_char(&mut text, c);
            let order = charset::TextOrder::Current;
            out.extend_from_slice(&charset::convert(&text.into(), "UTF8", order, enc, order));
        }
        (Some(c), _) => utf8::push_char(out, c),
    }
}

/// `FullEscapeXML($str)`: escape a string so that it is valid XML and UTF-8 whatever it
/// contains.
///
/// @perl Image::ExifTool::XMP::FullEscapeXML
pub fn full_escape_xml(s: &PStr) -> PStr {
    let mut out = Vec::with_capacity(s.len());
    for &b in s.iter() {
        match b {
            b'\\' => out.extend_from_slice(b"&#92;"), // escape backslashes too
            _ => push_escaped(&mut out, b),
        }
    }
    // then use C-escape sequences for invalid characters
    if out.iter().any(|&b| b < 0x20) || charset::is_utf8(&out, false) < 0 {
        let mut esc = Vec::with_capacity(out.len() + 16);
        for b in out {
            if !(0x20..=0x7e).contains(&b) {
                esc.extend_from_slice(format!("\\x{b:02x}").as_bytes());
            } else {
                esc.push(b);
            }
        }
        return esc.into();
    }
    out.into()
}

/// `FullUnescapeXML($str)`: the reverse of [`full_escape_xml`].
///
/// @perl Image::ExifTool::XMP::FullUnescapeXML
pub fn full_unescape_xml(s: &PStr) -> PStr {
    // unescape C escape sequences first
    let digit = |i: usize| match s.get(i) {
        Some(b @ (b'0'..=b'9' | b'a'..=b'f')) => (*b as char).to_digit(16).map(|d| d as u8),
        _ => None,
    };
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while let Some(&b) = s.get(i) {
        if b == b'\\' && s.get(i + 1) == Some(&b'x') {
            if let (Some(h), Some(l)) = (digit(i + 2), digit(i + 3)) {
                out.push(h << 4 | l);
                i += 4;
                continue;
            }
        }
        out.push(b);
        i += 1;
    }
    unescape_xml(&out.into())
}

/// `${DecodeBase64($str)}`: decode base64 text up to the first character that isn't allowed.
/// White space and padding are ignored wherever they are.
///
/// @perl Image::ExifTool::XMP::DecodeBase64
pub fn decode_base64(s: &[u8]) -> PStr {
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 3);
    let mut acc = 0u32;
    let mut bits = 0;
    let mut count = 0usize;
    let mut last = 0;
    for &b in s {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' => continue,
            _ => break,
        };
        last = v;
        count += 1;
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    // Perl decodes this as uuencoded lines of 60 characters. If there is one character too many
    // in the last line, it is taken for the length of another line, which has no data.
    if count % 60 > 1 && count % 4 == 1 {
        out.resize(out.len() + usize::from(last), 0);
    }
    out.into()
}

/// `EncodeBase64($data, $noNewLines)`: encode data in base64, in lines of 60 characters
/// (unless `one_line` is set).
///
/// @perl Image::ExifTool::XMP::EncodeBase64
pub fn encode_base64(data: &[u8], one_line: bool) -> PStr {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(data.len().div_ceil(3) * 4 + data.len() / 45 + 1);
    for line in data.chunks(45) {
        for c in line.chunks(3) {
            let byte = |i: usize| u32::from(c.get(i).copied().unwrap_or(0));
            let n = byte(0) << 16 | byte(1) << 8 | byte(2);
            for i in 0..4 {
                // (each byte of the data fills one digit and a part of the next)
                out.push(if i > c.len() { b'=' } else { DIGITS[(n >> (18 - 6 * i) & 0x3f) as usize] });
            }
        }
        if !one_line {
            out.push(b'\n');
        }
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape() {
        assert_eq!(escape_xml(&"a<b>&\"'c".into()), "a&lt;b&gt;&amp;&quot;&#39;c");
        assert_eq!(escape_xml(&"plain".into()), "plain");
        assert_eq!(full_escape_xml(&"a\\b<\u{e9}>".into()), "a&#92;b&lt;\u{e9}&gt;");
        assert_eq!(full_escape_xml(&"a\n\u{e9}\x7f".into()), "a\\x0a\\xc3\\xa9\\x7f");
        assert_eq!(full_escape_xml(&PStr::from_static(b"\xe9\\")), "\\xe9&#92;");
        assert_eq!(full_unescape_xml(&"a\\x0a\\xc3\\xa9&#92;\\xZ&lt;".into()), "a\n\u{e9}\\\\xZ<");
    }

    #[test]
    fn unescape() {
        for (s, want) in [
            ("no reference", "no reference"),
            ("a &amp; b&lt;&gt;&quot;&apos;&#39;", "a & b<>\"''"),
            ("&#x41;&#66;&#233;&#x20AC;&#x1F600;", "AB\u{e9}\u{20ac}\u{1f600}"),
            ("&unknown; &; &# &#; &#x; &#xg; &a b; &&lt;", "&unknown; &; &# &#; &#x; &#xg; &a b; &<"),
            ("&amp;lt;", "&lt;"),
        ] {
            assert_eq!(unescape_xml(&s.into()), want, "{s}");
        }
        assert_eq!(unescape_with(&"&#xe9;&#x41;".into(), &char_num, Some("Latin")), b"\xe9A");
        for (s, want) in [
            ("&#xd800;", &b"\xed\xa0\x80"[..]),
            ("&#x7fffffff;", b"\xfd\xbf\xbf\xbf\xbf\xbf"),
            ("&#99999999999;", b"\xff\x80\x80\x80\x80\x80\x81\x9d\x88\x9d\xae\x9f\xbf"),
        ] {
            assert_eq!(unescape_xml(&s.into()), want, "{s}");
        }
    }

    #[test]
    fn base64() {
        for (d, s) in [("", ""), ("a", "YQ==\n"), ("ab", "YWI=\n"), ("abc", "YWJj\n"), ("abcd", "YWJjZA==\n")] {
            assert_eq!(encode_base64(d.as_bytes(), false), s);
            assert_eq!(encode_base64(d.as_bytes(), true), s.trim_end());
            assert_eq!(decode_base64(s.as_bytes()), d);
        }
        let long: Vec<u8> = (0..100).collect();
        let enc = encode_base64(&long, false);
        assert_eq!(enc.split(|&b| b == b'\n').map(<[u8]>::len).collect::<Vec<_>>(), [60, 60, 16, 0]);
        assert_eq!(decode_base64(&enc), long[..]);
        // white space and padding anywhere, invalid characters, incomplete groups
        assert_eq!(decode_base64(b" Y W\tJ=j\r\nZA"), "abcd");
        assert_eq!(decode_base64(b"YWJj-ZA=="), "abc");
        assert_eq!(decode_base64(b"YWJjZ"), format!("abc{}", "\0".repeat(25)));
        assert_eq!(decode_base64(b"YWJjA"), "abc");
        assert_eq!(decode_base64(b"Z"), "");
        assert_eq!(decode_base64(b"YWJjZGU"), "abcde");
        assert_eq!(decode_base64(b"aGVs\nbG8 h\0abc"), "hello!");
        assert_eq!(decode_base64(b"=="), "");
        assert_eq!(decode_base64(&[b'/'; 61]), [0xff; 45][..]);
        assert_eq!(decode_base64(b"////D"), b"\xff\xff\xff\0\0\0");
        assert_eq!(decode_base64(b"////A"), b"\xff\xff\xff");
    }
}
