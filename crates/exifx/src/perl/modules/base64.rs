// SPDX-License-Identifier: GPL-3.0-or-later
//! Binary data as text: `MIME::Base64` and `MIME::QuotedPrint`

use crate::perl::interp::{result, Interp, R};
use crate::perl::{PStr, Sv};

library! {
    "MIME::Base64::encode_base64" ("sv, ...") |it, a, _| {
        let (data, eol) = (it.pv_bytes(&a[0])?, line_end(it, a)?);
        result::value(encode_base64(&data, &eol))
    };
    "MIME::Base64::decode_base64" ("sv") |it, a, _| {
        let text = it.pv(&a[0])?;
        result::value(decode_base64(&text))
    };
    "MIME::Base64::encoded_base64_length" ("sv, ...") |it, a, _| {
        let (data, eol) = (it.pv_bytes(&a[0])?, line_end(it, a)?);
        let len = data.len().div_ceil(3) * 4;
        result::value((len + len.div_ceil(76) * eol.len()) as i64)
    };
    "MIME::Base64::decoded_base64_length" ("sv") |it, a, _| {
        let text = it.pv(&a[0])?;
        let digits = text.iter().take_while(|&&c| c != b'=').filter(|&&c| digit(c).is_some()).count();
        // (every digit after the first one of four completes a byte)
        result::value((digits - digits.div_ceil(4)) as i64)
    };
    "MIME::QuotedPrint::encode_qp" ("sv, ...") |it, a, _| {
        let text = it.pv(&a[0])?;
        let eol = line_end(it, a)?;
        result::value(encode_qp(&text, &eol, a.get(2).is_some_and(Sv::truthy)))
    };
    "MIME::QuotedPrint::decode_qp" ("sv") |it, a, _| {
        let text = it.pv(&a[0])?;
        result::value(decode_qp(&text))
    };
}

/// The second argument: how lines end.
fn line_end(it: &mut Interp, a: &[Sv]) -> R<PStr> {
    match a.get(1) {
        Some(eol) if eol.is_defined() => it.pv(eol),
        _ => Ok("\n".into()),
    }
}

/// Base64 with lines of 76 characters.
pub fn encode_base64(data: &[u8], eol: &[u8]) -> String {
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(data.len() * 4 / 3 + 4);
    for line in data.chunks(57) {
        for c in line.chunks(3) {
            let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
            for i in 0..4 {
                out.push(if i <= c.len() { CHARS[(n >> (18 - 6 * i)) as usize & 63] } else { b'=' });
            }
        }
        out.extend_from_slice(eol);
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The value of a character of Base64.
fn digit(c: u8) -> Option<u8> {
    Some(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    })
}

/// Decode Base64, ignoring other characters.
fn decode_base64(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut n, mut bits) = (0u32, 0);
    for &c in s {
        if c == b'=' {
            break;
        }
        let Some(v) = digit(c) else { continue };
        n = n << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    out
}

/// The longest line of quoted-printable text.
const MAX_LINE: usize = 76;

fn encode_qp(text: &[u8], eol: &[u8], is_binary: bool) -> Vec<u8> {
    let is_plain = |c: u8| c == b'\t' || matches!(c, b' '..=b'~') && c != b'=';
    let (mut out, mut column, mut pos) = (Vec::with_capacity(text.len() + text.len() / 8), 0, 0);
    loop {
        let start = pos;
        pos += text[pos..].iter().take_while(|&&c| is_plain(c)).count();
        if text.get(pos).is_none_or(|&c| c == b'\n') {
            // blanks at the end of a line are encoded
            let blanks = text[start..pos].iter().rev().take_while(|c| matches!(c, b' ' | b'\t')).count();
            pos -= blanks;
        }
        let mut plain = &text[start..pos];
        while !eol.is_empty() && plain.len() > MAX_LINE - 1 - column {
            let (part, rest) = plain.split_at(MAX_LINE - 1 - column);
            out.extend_from_slice(part);
            out.push(b'=');
            out.extend_from_slice(eol);
            (plain, column) = (rest, 0);
        }
        out.extend_from_slice(plain);
        column += plain.len();
        let Some(&c) = text.get(pos) else { break };
        if c == b'\n' && !eol.is_empty() && !is_binary {
            let end = out.len();
            if column == 1 && end > eol.len() + 1 && out[end - eol.len() - 2] == b'=' {
                // a soft line break isn't necessary for the last character of a line
                out[end - eol.len() - 2] = out[end - 1];
                out.pop();
            } else {
                out.extend_from_slice(eol);
            }
            column = 0;
        } else {
            let is_last = column == MAX_LINE - 3 && text.get(pos + 1) == Some(&b'\n') && !is_binary;
            if !eol.is_empty() && column > MAX_LINE - 4 && !is_last {
                out.push(b'=');
                out.extend_from_slice(eol);
                column = 0;
            }
            out.extend_from_slice(format!("={c:02X}").as_bytes());
            column += 3;
        }
        pos += 1;
    }
    if !out.is_empty() && !eol.is_empty() && out.last() != Some(&b'\n') {
        out.push(b'=');
        out.extend_from_slice(eol);
    }
    out
}

fn decode_qp(text: &[u8]) -> Vec<u8> {
    let (mut out, mut pos) = (Vec::with_capacity(text.len()), 0);
    let mut blanks = None;
    while let Some(&c) = text.get(pos) {
        match c {
            b' ' | b'\t' => {
                blanks.get_or_insert(pos);
                pos += 1;
            }
            b'\r' if text.get(pos + 1) == Some(&b'\n') => pos += 1,
            b'\n' => {
                // (blanks before the end of a line have been added by a mail program)
                blanks = None;
                out.push(c);
                pos += 1;
            }
            _ => {
                if let Some(start) = blanks.take() {
                    out.extend_from_slice(&text[start..pos]);
                }
                let rest = &text[pos + 1..];
                let byte = rest.get(..2).filter(|_| c == b'=').and_then(|d| {
                    let digit = |c: u8| (c as char).to_digit(16);
                    Some((digit(d[0])? << 4 | digit(d[1])?) as u8)
                });
                let after = rest.iter().take_while(|c| matches!(c, b' ' | b'\t')).count();
                match (byte, &rest[after..]) {
                    (Some(byte), _) => {
                        out.push(byte);
                        pos += 3;
                    }
                    // a soft line break
                    (None, [b'\n', ..]) if c == b'=' => pos += after + 2,
                    (None, [b'\r', b'\n', ..]) if c == b'=' => pos += after + 3,
                    _ => {
                        out.push(c);
                        pos += 1;
                    }
                }
            }
        }
    }
    if let Some(start) = blanks {
        out.extend_from_slice(&text[start..pos]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// perl -MMIME::QuotedPrint -e 'print encode_qp("caf\xe9 = \t\nx" . "y" x 80, "\n")'
    #[test]
    fn quoted_printable() {
        let text = [&b"caf\xe9 = \t\nx"[..], &[b'y'; 80]].concat();
        let encoded = encode_qp(&text, b"\n", false);
        let want = format!("caf=E9 =3D=20=09\nx{}=\nyyyyyy=\n", "y".repeat(74));
        assert_eq!(String::from_utf8_lossy(&encoded), want);
        assert_eq!(decode_qp(&encoded), text);
        assert_eq!(decode_qp(b"a=3D b \t\n=zz=\r\nc= \nd="), b"a= b\n=zzcd=");
    }

    #[test]
    fn base64() {
        assert_eq!(encode_base64(b"abcd", b"\n"), "YWJjZA==\n");
        assert_eq!(decode_base64(b"YW-Jj\nZA==YQ"), b"abcd");
    }
}
