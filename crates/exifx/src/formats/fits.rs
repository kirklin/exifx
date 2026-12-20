// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `FITS.pm`: Flexible Image Transport System files.

use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{add_tag_to_table, is_special, table, Table};
use crate::engine::ExifTool;
use crate::perl::PStr;
use crate::{rx, taginfo};

crate::subs! { "Image::ExifTool::FITS" =>
    Process ProcessFITS = process_fits;
}

/// `s/ +$//`
fn trim_end(s: &PStr) -> PStr {
    rx!(r" +$").replace(s, |_| PStr::EMPTY).unwrap_or_else(|| s.clone())
}

/// Read information in a FITS document.
///
/// @perl Image::ExifTool::FITS::ProcessFITS
fn process_fits(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    if !raf.read_exact(80).is_some_and(|b| rx!(r"^SIMPLE  = {20}T").is_match(&b)) {
        return 0;
    }
    et.set_file_type();
    let table = table("FITS::Main");
    let mut tag = PStr::EMPTY;
    // value that may be continued on the next line
    let mut continued: Option<PStr> = None;

    loop {
        let Some(line) = raf.read_exact(80) else {
            et.warn("Truncated FITS header");
            break;
        };
        let key = trim_end(&line.slice(..8));
        if key == "CONTINUE" {
            if continued.is_none() {
                et.warn("Unexpected FITS CONTINUE keyword");
                continue;
            }
        } else {
            if let Some(val) = continued.take() {
                // the previous value wasn't continued, so store with the trailing '&'
                et.handle_tag(table, &tag, [&val[..], b"&"].concat());
            }
            if key == "END" {
                break;
            }
            // make sure the key is valid
            if !rx!(r"^[-_A-Z0-9]*$").is_match(&key) {
                et.warn("Format error in FITS header");
                break;
            }
            if key == "COMMENT" || key == "HISTORY" {
                et.handle_tag(table, &key, trim_end(&line.slice(8..))); // comments start in column 9
                continue;
            }
            // ignore other lines that aren't tags
            if line.substr(8, 2) != "= " {
                continue;
            }
            // save tag name (avoiding potential conflict with ExifTool variables)
            tag = if is_special(&key) { [b"_", &key[..]].concat().into() } else { key };
            // add to tag table if necessary
            if !table.contains(&tag) {
                add_tag_to_table(table, &tag, taginfo! { "Name" => tag_name(&tag) }, false);
            }
        }
        let text = line.slice(10..);
        let val = if let Some(val) = parse_quoted(&text) {
            let val = match continued.take() {
                Some(start) => [&start[..], &val].concat().into(),
                None => val,
            };
            // check for possible continuation, removing trailing '&'
            if let Some(start) = rx!(r"\&$").replace(&val, |_| PStr::EMPTY) {
                continued = Some(start);
                continue;
            }
            val
        } else if continued.is_some() {
            et.warn("Invalid FITS CONTINUE value");
            continue;
        } else {
            // remove trailing spaces and comment
            let val = rx!(r" *(\/.*)?$").replace(&text, |_| PStr::EMPTY).unwrap_or(text);
            if val.is_empty() {
                continue; // ignore undefined values
            }
            // remove leading spaces
            let val = val.slice(val.iter().take_while(|&&b| b == b' ').count()..);
            // re-format floating-point values to use 'e'
            if rx!(r"^[+-]?(?=\d|\.\d)\d*(\.\d*)?([ED]([+-]?\d+))?$").is_match(&val) {
                val.iter().map(|&b| if matches!(b, b'D' | b'E') { b'e' } else { b }).collect::<Vec<_>>().into()
            } else {
                val
            }
        };
        et.handle_tag(table, &tag, val);
    }
    1
}

/// Name for an unknown keyword: "DATE_OBS" becomes "DateObs".
fn tag_name(tag: &PStr) -> PStr {
    // make tag name lower case with leading capital
    let name = PStr::from(tag.to_ascii_lowercase()).ucfirst();
    // remove all '_' and capitalize subsequent letter
    rx!(r"_(.)").replace_all(&name, |m| m[1].to_ascii_uppercase().into()).unwrap_or(name)
}

/// Value of a string in single quotes, without trailing spaces.
fn parse_quoted(text: &PStr) -> Option<PStr> {
    let m = rx!(r"^'(.*?)'(.*)").captures(text)?;
    let mut val = m[1].to_vec();
    let mut rest = m.pstr(2);
    // handle escaped quotes
    while let Some(m) = rx!(r"^('.*?)'(.*)").captures(&rest) {
        val.extend_from_slice(&m[1]);
        let r = m.pstr(2);
        rest = r;
    }
    Some(trim_end(&val.into()))
}
