// SPDX-License-Identifier: GPL-3.0-or-later
//! Decoding of the streams in PDF files.

use super::crypt::KeyExt;
use super::object::{is_space, DictRef, Obj};
use super::Pdf;
use crate::engine::ExifTool;
use crate::perl::symtab::warnings_enabled;
use crate::perl::zlib::inflate_or_rest;
use crate::perl::{num, warn, PStr};

/// Filters that are supported. Images aren't decoded.
const SUPPORTED: [&str; 8] = [
    "/FlateDecode",
    "/Crypt",
    "/Identity",  // (not filtered)
    "/DCTDecode", // (JPEG image - not filtered)
    "/JPXDecode", // (Jpeg2000 image - not filtered)
    "/LZWDecode", // (usually a bitmapped image)
    "/ASCIIHexDecode",
    "/ASCII85Decode",
    // other standard filters that ExifTool doesn't support:
    // JBIG2Decode, CCITTFaxDecode, RunLengthDecode
];

impl Pdf {
    /// Decrypt the stream of a dictionary, and apply the filters to it. False if that isn't
    /// possible.
    ///
    /// @perl Image::ExifTool::PDF::DecodeStream
    pub(super) fn decode_stream(&mut self, et: &mut ExifTool, dict: &DictRef) -> bool {
        if dict.stream().is_none() {
            return false; // no stream to decode
        }
        // get list of filters
        let filter = dict.get("Filter");
        let filters = filter.items().unwrap_or_else(|| if filter.is_undef() { vec![] } else { vec![filter.clone()] });
        // be sure we can process all the filters before we take the time to do the decryption
        if let Some(f) = filters.iter().find(|f| !SUPPORTED.iter().any(|s| f.is(s))) {
            et.warn([b"Unsupported Filter ", &f.text()[..]].concat());
            return false;
        }
        // apply decryption first if required (and if the default encryption
        // has not been overridden by a Crypt filter. Note: the Crypt filter
        // must be first in the Filter array: ref 3, page 38)
        if dict.borrow().decrypted.is_none() && !filters.first().is_some_and(|f| f.is("/Crypt")) {
            self.crypt.crypt_stream(dict, self.last_fetched.as_ref());
        }
        if !filter.truthy() {
            return true; // Filter entry is mandatory
        }
        // set flag to prevent double-filtering
        if std::mem::replace(&mut dict.borrow_mut().filtered, true) {
            return false;
        }
        // get array of DecodeParms dictionaries
        let parms = dict.get("DecodeParms");
        let parms = parms.items().unwrap_or_else(|| vec![parms]);
        for (i, filter) in filters.iter().enumerate() {
            let parms = parms.get(i).and_then(Obj::as_dict);
            let data = dict.borrow().stream.clone().unwrap_or_default();
            let decoded = match &filter.text()[..] {
                b"/FlateDecode" => {
                    let Some(data) = inflate(et, dict, &data, parms) else { return false };
                    Some(data)
                }
                b"/Crypt" => match self.crypt_filter(dict, data, parms) {
                    Ok(data) => data,
                    Err(e) => {
                        et.warn(e);
                        return false;
                    }
                },
                b"/LZWDecode" => {
                    let Some(data) = lzw_decode(et, &data, parms) else { return false };
                    Some(data)
                }
                b"/ASCIIHexDecode" => Some(ascii_hex_decode(&data)),
                b"/ASCII85Decode" => {
                    let (data, err) = ascii85_decode(&data);
                    if err != 0 {
                        et.warn(format!("ASCII85Decode error {err}"));
                    }
                    Some(data)
                }
                _ => None,
            };
            if let Some(d) = decoded {
                dict.set_stream(d);
            }
        }
        true
    }

    /// Decrypt a stream with a filter that overrides the default encryption. `None` if
    /// nothing is to be done.
    fn crypt_filter(&mut self, dict: &DictRef, data: PStr, parms: Option<&DictRef>) -> Result<Option<Vec<u8>>, PStr> {
        // (we shouldn't have to check the decrypted flag since we
        //  already checked the filtered flag, but what the heck...)
        if dict.borrow().decrypted.is_some() {
            return Ok(None);
        }
        // assume Identity filter (the default) if DecodeParms are missing
        let Some(parms) = parms else { return Ok(None) };
        let name = parms.get("Name");
        if name.is_undef() {
            num::warn_undef_var("$name", "string eq");
            return Ok(None);
        }
        // (names start with a slash here, so this is always the case)
        if !name.is("StdCF") {
            return Err([b"Unsupported Crypt Filter ", &name.text()[..]].concat().into());
        }
        if !self.crypt.is_active() {
            return Err("Missing Encrypt StdCF entry".into());
        }
        // decrypt the stream manually because we want to:
        // 1) ignore the default for streams (StmF)
        // 2) ignore EncryptMetadata setting (I can't find mention of how to
        //    reconcile this in the spec., but this would make sense)
        // 3) avoid adding the crypt key extension (ref 3, page 58, Algorithm 1b)
        // 4) set decrypted flag so we will recrypt according to StmF when
        //    writing (since we don't yet write Filter'd streams)
        let data = self.crypt.crypt(data, KeyExt::None, false);
        dict.borrow_mut().decrypted = Some(self.crypt.streams);
        Ok(Some(data.into_vec()))
    }
}

/// Decompress a stream, and undo the prediction. `None` if that isn't possible.
fn inflate(et: &mut ExifTool, dict: &DictRef, data: &[u8], parms: Option<&DictRef>) -> Option<Vec<u8>> {
    // make sure we support the predictor (if used) before decoding
    let predictor = parms.and_then(|p| p.get("Predictor").if_true());
    if let Some(p) = predictor.as_ref().filter(|p| !p.is("1") && !p.is("12")) {
        et.warn([b"FlateDecode Predictor ", &p.text()[..], b" currently not supported"].concat());
        return None;
    }
    let out = match inflate_or_rest(data) {
        Ok(out) => out,
        Err(rest) => {
            dict.set_stream(rest);
            et.warn("Error inflating stream");
            return None;
        }
    };
    if !predictor.is_some_and(|p| p.is("12")) {
        return Some(out);
    }
    // apply anti-predictor (12 = 'up' prediction)
    let Some(cols) = parms.and_then(|p| p.get("Columns").if_true()) else {
        // currently only support 'up' prediction
        dict.set_stream(out);
        et.warn("No Columns for decoding stream");
        return None;
    };
    let decoded = undo_prediction(&out, repeat_count(cols.num("repeat (x)")));
    dict.set_stream(out);
    decoded.map_err(|e| et.warn(e)).ok()
}

/// The number of repetitions of a list, with the warnings that Perl gives if it isn't possible.
fn repeat_count(n: f64) -> i64 {
    let problem = if !n.is_finite() {
        "Non-finite"
    } else if n <= -1.0 {
        "Negative"
    } else {
        return n as i64;
    };
    if warnings_enabled() {
        warn(format!("{problem} repeat count does nothing\n"));
    }
    0
}

/// Undo the "up" prediction of PNG images: each row contains the differences to the
/// previous one, after a byte for the type of the filter.
fn undo_prediction(data: &[u8], cols: i64) -> Result<Vec<u8>, String> {
    let Some(cols) = usize::try_from(cols).ok().filter(|n| *n > 0) else {
        // (without columns, all bytes are types of filters)
        let filter = data.iter().find(|b| **b != 2).map_or(String::new(), u8::to_string);
        return Err(format!("Unsupported PNG filter {filter}"));
    };
    let mut out = Vec::with_capacity(data.len());
    let mut row = vec![0u8; cols.min(data.len())];
    for line in data.chunks_exact(cols.saturating_add(1)) {
        let [filter, line @ ..] = line else { break };
        if *filter != 2 {
            return Err(format!("Unsupported PNG filter {filter}")); // (yes, PNG)
        }
        for (r, d) in row.iter_mut().zip(line) {
            *r = r.wrapping_add(*d);
        }
        out.extend_from_slice(&row);
    }
    Ok(out)
}

fn lzw_decode(et: &mut ExifTool, data: &[u8], parms: Option<&DictRef>) -> Option<Vec<u8>> {
    // make sure we don't have any unsupported decoding parameters
    if let Some(p) = parms {
        if let Some(n) = p.get("Predictor").if_true() {
            et.warn([b"LZWDecode Predictor ", &n.text()[..], b" currently not supported"].concat());
            return None;
        }
        if p.flag("EarlyChange") {
            et.warn("LZWDecode EarlyChange currently not supported");
            return None;
        }
    }
    let out = decode_lzw(data);
    if out.is_none() {
        et.warn("LZW decompress error");
    }
    out
}

/// Codes of LZW-encoded data: "clear table" and "end of data"
const LZW_CLEAR: usize = 256;
const LZW_END: usize = 257;

/// Decode LZW-encoded data (ref 1). `None` if it is damaged.
///
/// @perl Image::ExifTool::PDF::DecodeLZW
fn decode_lzw(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 4 {
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    // sequences in the output for all codes from 258
    let mut table: Vec<std::ops::Range<usize>> = Vec::new();
    let mut last: Option<std::ops::Range<usize>> = None;
    let mut bits = 9;
    let mut pos = 0;
    // (the data is read in 16-bit words, and the first two are always there)
    let total = data.len().div_ceil(2) * 16;
    loop {
        if pos + bits > total {
            return None; // missing EOD marker
        }
        // bits are packed MSB first in PDF LZW (the PDF spec doesn't mention this)
        let word = (0..3).fold(0, |w, i| w << 8 | usize::from(data.get(pos / 8 + i).copied().unwrap_or(0)));
        let code = word >> (24 - pos % 8 - bits) & ((1 << bits) - 1);
        pos += bits;
        let start = out.len();
        match code {
            LZW_CLEAR => {
                table.clear();
                bits = 9;
                last = None;
                continue;
            }
            LZW_END => return Some(out),
            0..LZW_CLEAR => out.push(code as u8),
            _ => match table.get(code - LZW_END - 1) {
                Some(r) => out.extend_from_within(r.clone()),
                // we are using the code that we are about to generate, so the last
                // character in the new sequence must be the same as the first
                // character in the previous sequence (makes sense if you think about it)
                None if code == table.len() + LZW_END + 1 => {
                    let r = last.clone()?;
                    let first = out[r.start];
                    out.extend_from_within(r);
                    out.push(first);
                }
                None => return None,
            },
        }
        // store new code as previous sequence plus 1st char of new sequence
        if let Some(r) = last {
            table.push(r.start..r.end + 1);
        }
        // we added a new entry to the LZW table, so we must increase
        // the bit width if necessary, up to a maximum of 12
        if table.len() + LZW_END + 1 >= (1 << bits) - 1 && bits < 12 {
            bits += 1;
        }
        last = Some(start..out.len());
    }
}

/// ExifTool removes the digits here instead of all other characters, so that the result
/// isn't useful.
fn ascii_hex_decode(data: &[u8]) -> Vec<u8> {
    let mut d = data.to_vec();
    if let Some(end) = d.iter().position(|b| *b == b'>') {
        // truncate at '>' (end of data mark)
        let line = d[end..].iter().position(|b| *b == b'\n').map_or(d.len(), |n| end + n);
        d.drain(end..line);
    }
    d.retain(|b| !b.is_ascii_alphanumeric());
    d.chunks(2).map(|c| c[0] << 4 | c.get(1).map_or(0, |b| b & 0x0f)).collect()
}

/// Decode ASCII base-85 data. Also returns the number of an error, or 0.
fn ascii85_decode(data: &[u8]) -> (Vec<u8>, i32) {
    let mut out = Vec::new();
    let mut err = 0;
    let (mut n, mut val) = (0, 0u64);
    for &c in data {
        match c {
            b'!'..=b'u' => {
                val = 85 * val + u64::from(c - b'!');
                n += 1;
                if n < 5 {
                    continue;
                }
            }
            b'~' => {
                if n == 1 {
                    err = 1; // error to have a single char in the last group of 5
                }
                val *= 85u64.pow(5 - n);
            }
            b'z' if n != 0 => return (out, 2), // error if 'z' isn't the first char
            b'z' => n = 5,
            _ if is_space(c) => continue, // ignore white space
            _ => return (out, 3),         // any other character is an error
        }
        out.extend_from_slice(&(val as u32).to_be_bytes()[..(n.max(1) - 1) as usize]);
        if c == b'~' {
            break;
        }
        (n, val) = (0, 0);
    }
    (out, err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::raf::Raf;

    /// Decode a stream. Returns the new data and the warning.
    fn decode(filter: &str, data: &[u8], parms: &[(&str, &str)]) -> (bool, PStr, String) {
        let mut et = ExifTool::new();
        let mut pdf = Pdf::new(Raf::from_data(""), false);
        let dict = DictRef::new();
        dict.set("Filter", Obj::plain(["/", filter].concat()));
        if !parms.is_empty() {
            let p = DictRef::new();
            for (k, v) in parms {
                p.set(*k, Obj::plain(*v));
            }
            dict.set("DecodeParms", Obj::Dict(p));
        }
        dict.set_stream(data);
        let ok = pdf.decode_stream(&mut et, &dict);
        let data = dict.borrow().stream.clone().unwrap_or_default();
        (ok, data, et.raw_value("Warning").to_text())
    }

    fn check(filter: &str, data: &[u8], parms: &[(&str, &str)], ok: bool, expected: &[u8], warning: &str) {
        let (r, d, w) = decode(filter, data, parms);
        assert_eq!((r, &d[..], &w[..]), (ok, expected, warning), "{filter} {:?}", PStr::from(data));
    }

    // (all expected values were made with ExifTool)

    #[test]
    fn lzw() {
        let ok = |data: &[u8], expected: &[u8]| check("LZWDecode", data, &[], true, expected, "");
        ok(b"\x80\x0b`P\"\x0c\x0c\x85\x01", b"-----A---B");
        ok(b"\x80\x18LF8\x14\x12\x07\x05\x84A\xe1Pc\x18*\x02", b"abcabcabcabcabcabcabcabcabc\n");
        let err = |parms, msg| check("LZWDecode", b"garbage", parms, false, b"garbage", msg);
        err(&[], "LZW decompress error");
        err(&[("Predictor", "2")], "LZWDecode Predictor 2 currently not supported");
        err(&[("EarlyChange", "1")], "LZWDecode EarlyChange currently not supported");
        assert_eq!(decode_lzw(b"\x80@@"), None);
    }

    /// Codes with up to 12 bits
    #[test]
    fn long_lzw() {
        // the codes for all pairs of bytes are new, so each character is a code of its own
        let text: Vec<u8> = (0..60u8).flat_map(|a| (100..160).flat_map(move |b| [a, b])).collect();
        let mut bits: Vec<bool> = Vec::new();
        let (mut width, mut size) = (9, 257);
        let mut push = |code: usize, width: usize| bits.extend((0..width).rev().map(|i| code >> i & 1 == 1));
        for (i, b) in text.iter().enumerate() {
            if i % 3600 == 0 {
                push(LZW_CLEAR, width);
                (width, size) = (9, 257);
            }
            push((*b).into(), width);
            size += 1;
            if size >= (1 << width) - 1 && width < 12 {
                width += 1;
            }
        }
        push(LZW_END, width);
        let data: Vec<u8> = bits.chunks(8).map(|c| c.iter().rev().fold(0, |b, bit| b >> 1 | u8::from(*bit) << 7)).collect();
        assert!(decode_lzw(&data).is_some_and(|d| d == text));
    }

    #[test]
    fn ascii85() {
        let ok = |data: &[u8], expected: &[u8], w: &str| check("ASCII85Decode", data, &[], true, expected, w);
        ok(b"87cURD]i,\"Ebo80~>", b"Hello World!", "");
        ok(b"87cU\nRD]i,\"E bo80~>rest", b"Hello World!", "");
        ok(b"87cURD]i,\"Ebo8", b"Hello Wo", "");
        ok(b"zz87cU~", b"\0\0\0\0\0\0\0\0Hel", "");
        ok(b"uuuuu~", b"\x08x\x0e\xc4", "");
        ok(b"87~", b"H", "");
        ok(b"~", b"", "");
        ok(b"<~87cURD]i,\"Ebo80~>", b"", "ASCII85Decode error 1");
        ok(b"8z", b"", "ASCII85Decode error 2");
        ok(b"8{7", b"", "ASCII85Decode error 3");
    }

    #[test]
    fn ascii_hex() {
        let ok = |data: &[u8], expected: &[u8]| check("ASCIIHexDecode", data, &[], true, expected, "");
        ok(b"\x81\x92#>abc", b"\x120");
        ok(b"4865 6c6c 6f>", b"\0");
        ok(b"!@#$%>x\n[]", b"\x104Z\xbd");
    }

    #[test]
    fn flate() {
        let z = b"x\x9ccbdd\xfa\xcf\xc4\x04\"\x98\x81\x04\x00\x12\xa7\x03\x13";
        let rows = b"\x02\x01\x01\x02\xff\x02\x02\x01\x02\xff\x02\x03\x01\x02\xff";
        let test = |parms: &[(&str, &str)], ok, expected: &[u8], w| check("FlateDecode", z, parms, ok, expected, w);
        test(&[], true, rows, "");
        test(&[("Predictor", "1")], true, rows, "");
        let up = |cols| [("Predictor", "12"), ("Columns", cols)];
        test(&up("4"), true, b"\x01\x01\x02\xff\x03\x02\x04\xfe\x06\x03\x06\xfd", "");
        test(&up("5"), true, b"\x01\x01\x02\xff\x02\x02\x03\x01\x01\x05", "");
        test(&up("1000000000"), true, b"", "");
        test(&up("-1"), false, rows, "Unsupported PNG filter 1");
        test(&[("Predictor", "12")], false, rows, "No Columns for decoding stream");
        test(&[("Predictor", "2")], false, z, "FlateDecode Predictor 2 currently not supported");
        check("FlateDecode", &z[..10], &[], false, b"", "Error inflating stream");
        check("FlateDecode", b"garbage", &[], false, b"rbage", "Error inflating stream");
        check("RunLengthDecode", b"garbage", &[], false, b"garbage", "Unsupported Filter /RunLengthDecode");
        check("FlateDecode", b"", &[], false, b"", "");
    }
}
