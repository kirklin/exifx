// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Google.pm`.

use super::protobuf::process_protobuf;
use super::xmp::decode_base64;
use crate::rx;
use crate::codec::zlib::gunzip;
use crate::engine::ExifTool;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{table, Table};
use crate::engine::verbose::DumpOpts;
use crate::value::{Str, Value};

/// Read an HDRP text-format maker note (version 2).
fn process_hdrp_maker_note(et: &mut ExifTool, data: &Str) {
    let tags = table("Google::HDRPMakerNote");
    // tag with a value in the lines that follow
    let mut tag: Option<Str> = None;
    let mut pos = 0;
    loop {
        let line = rx!(r"^ ?([A-Z].*)$"; "m").captures_at(data, pos).and_then(|m| Some((m.str(1), m.span(1)?)));
        let end = line.as_ref().map_or(data.len(), |(_, span)| span.start);
        if let Some(tag) = tag.take() {
            let val = data.get(pos + 1..end).unwrap_or_default();
            if val.is_empty() {
                break; // (just to be safe)
            }
            et.handle_tag_with(tags, &tag, Str::from(val), Parms { make_tag_info: 1, ..Parms::default() });
        }
        let Some((line, span)) = line else { break };
        pos = span.end;
        if !line.contains(&b':') && !rx!(r"^\w+$").is_match(&line) {
            et.handle_tag(tags, "ProcessingNotes", line);
            continue;
        }
        let Some(m) = rx!(r"( \(base64\))?: ?(.*)").captures(&line) else {
            tag = Some(line);
            continue;
        };
        let name = Str::from([m.before(), m.after()].concat());
        if !Value::from(m.str(2)).truthy() {
            tag = Some(name);
            continue;
        }
        let val = if m.get(1).is_some() { Value::bin(decode_base64(&m[2])) } else { m.str(2).into() };
        et.handle_tag_with(tags, &name, val, Parms { make_tag_info: 1, ..Parms::default() });
    }
}

/// Decrypt data in place. Its length is a multiple of 8.
///
/// (ref https://github.com/jakiki6/ruminant/blob/master/ruminant/modules/images.py)
fn decrypt(data: &mut [u8]) {
    let mut key: u64 = 0x2515_606b_4a77_91cd;
    for word in data.as_chunks_mut::<8>().0 {
        // rotate the key for each new 64-bit word
        key ^= key >> 12;
        key ^= key << 25;
        key ^= key >> 27;
        key = key.wrapping_mul(0x2545_f491_4f6c_dd1d);
        // apply the key to this 64-bit word
        *word = (u64::from_le_bytes(*word) ^ key).to_le_bytes();
    }
}

/// Decode HDRP maker notes: decode base64, decrypt and decompress them. (Information in
/// Protobuf format is extracted as separate tags.)
pub fn process_hdrp(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    if et.options.fast_scan.to_num() > 1.0 {
        return 0;
    }
    let name = dir.tag_info.as_ref().map_or(Str::EMPTY, |t| t.name());
    let dump = et.verbose() > 2;
    let show = |et: &mut ExifTool, step: &str, data: &Str| {
        if dump {
            et.verbose_dir(format!("{step} {name}"), None, Some(data.len() as i64));
            et.verbose_dump(data, DumpOpts::default());
        }
    };
    let mut data = dir.data();
    if dir.start() != 0 {
        data = data.substr(dir.start(), dir.len());
    }
    let is_hdrp = |d: &Str| matches!(d[..], [b'H', b'D', b'R', b'P', 2 | 3, ..]);
    if !is_hdrp(&data) {
        et.verbose_dir(&name[..], None, Some(data.len() as i64));
        if dump {
            et.verbose_dump(&data, DumpOpts::default());
        }
        data = decode_base64(&data);
        show(et, "Base64-decoded", &data);
    }
    if !is_hdrp(&data) {
        et.warn("Unrecognized HDRP format");
        return 0;
    }
    let (version, len) = (data[4], data.len() - 5);
    let mut data = data[5..].to_vec();
    data.resize(len.next_multiple_of(8), 0); // pad to an even 8 bytes
    decrypt(&mut data);
    data.truncate(len); // remove padding
    show(et, "Decrypted", &data[..].into());
    let data = match gunzip(&data) {
        Ok(d) => Str::from(d),
        Err(e) => {
            et.warn(format!("Error inflating stream: {e}"));
            return 0;
        }
    };
    show(et, "Gunzipped", &data);
    if version == 3 || dir.tag_info.as_ref().is_some_and(|t| t.flag("IsProtobuf")) {
        let mut d = DirInfo { data_pt: Some(data), dir_name: Some(name), ..DirInfo::default() };
        process_protobuf(et, &mut d, tags);
    } else {
        process_hdrp_maker_note(et, &data);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decryption() {
        let mut data = *b"some text of 24 bytes...";
        decrypt(&mut data);
        let hex: String = data.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "838050087e047b549c3ccf8c1d29c73d1a7be79f7d404502");
    }
}
