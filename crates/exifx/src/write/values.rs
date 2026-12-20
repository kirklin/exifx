// SPDX-License-Identifier: GPL-3.0-or-later
//! Checking and encoding values (`CheckValue`, `WriteValue`...).

use crate::engine::globals;
use crate::engine::tag::TagRef;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};

/// `WriteValue($val, $format, $count)`: binary data for a value. `None` if the value
/// isn't valid for the format.
///
/// @perl Image::ExifTool::WriteValue
pub fn write_value(val: &Sv, format: &str, count: Option<i64>) -> Option<PStr> {
    let _ = (val, format, count);
    None // TODO(port)
}

/// `CheckValue(\$val, $format, $count)`: error message if a value isn't valid. The
/// value may be changed to make it valid.
///
/// @perl Image::ExifTool::CheckValue
pub fn check_value(val: &mut Sv, format: &str, count: Option<i64>) -> Option<PStr> {
    let _ = (val, format, count);
    None // TODO(port)
}

/// `ReverseLookup($val, \%conv)` in scalar context: see [`reverse_lookup_all`].
pub fn reverse_lookup(et: &mut ExifTool, val: &Sv, conv: &Sv) -> Sv {
    reverse_lookup_all(et, val, conv).0
}

/// `ReverseLookup($val, \%conv)`: the key for a value in the lookup table of a conversion.
/// The value may be shortened if this is unambiguous, and its case doesn't matter. Returns
/// undef if it isn't found, and whether the reason is that several values match.
///
/// @perl Image::ExifTool::ReverseLookup
pub fn reverse_lookup_all(et: &mut ExifTool, val: &Sv, conv: &Sv) -> (Sv, bool) {
    if val.is_undef() {
        return (Sv::Undef, false);
    }
    let text = val.to_pstr();
    if let Some(v) = unknown_value(&text) {
        return (v, false);
    }
    // values and their keys (the sort order matters only if several values match exactly)
    let mut entries: Vec<(PStr, PStr)> = Vec::new();
    let mut other = None;
    if let Some(h) = conv.as_hash() {
        for (k, v) in h.iter() {
            match &k[..] {
                b"OTHER" => other = Some(v.clone()),
                b"BITMASK" | b"Notes" => {} // (these are not values)
                _ => entries.push((k.clone(), v.to_pstr())),
            }
        }
    }
    entries.sort();
    let find = text.trim_ascii_end();
    let same = |v: &[u8]| v.eq_ignore_ascii_case(find);
    let tests: [(bool, &dyn Fn(&[u8]) -> bool); 4] = [
        (true, &|v| v == find),
        (true, &same),
        // beginning of string
        (false, &|v| v.get(..find.len()).is_some_and(same)),
        // substring
        (false, &|v| find.is_empty() || v.windows(find.len()).any(same)),
    ];
    let mut multi = false;
    for (exact, test) in tests {
        let mut found = entries.iter().filter(|(_, v)| test(v)).map(|(k, _)| k);
        let Some(first) = found.next() else { continue };
        // multiple matches are bad unless they were exact
        if exact || found.next().is_none() {
            return (first.into(), false);
        }
        multi = true;
        break;
    }
    // call OTHER conversion routine if available
    let val = match other {
        Some(Sv::Code(code)) => {
            globals::set_warning(None);
            let args = &mut [val.clone(), Sv::Int(1), conv.clone()];
            crate::perl::catch_warnings(|| et.call_code(&code, args)).unwrap_or_default()
        }
        _ => Sv::Undef,
    };
    (val, multi)
}

/// The raw value in "Unknown (5)" or "Unknown (0x5)".
fn unknown_value(val: &[u8]) -> Option<Sv> {
    let rest = val.get(7..).filter(|_| val[..7].eq_ignore_ascii_case(b"Unknown"))?;
    let inner = rest.trim_ascii_start().strip_prefix(b"(")?.strip_suffix(b")")?;
    Some(match inner.strip_prefix(b"0x") {
        Some(h) if !h.is_empty() && h.iter().all(u8::is_ascii_hexdigit) => {
            crate::perl::catch_warnings(|| crate::perl::num::hex(h))
        }
        _ => inner.into(),
    })
}

impl ExifTool {
    /// `CheckBinaryData($self, $tagInfo, $valPtr)`
    ///
    /// @perl Image::ExifTool::CheckBinaryData
    pub fn check_binary_data(&mut self, tag: &TagRef, val: &mut Sv) -> Option<PStr> {
        let _ = (tag, val);
        None // TODO(port)
    }
}

crate::subs! { "Image::ExifTool" =>
    Check CheckBinaryData = |et, tag, val| et.check_binary_data(tag, val);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_lookups() {
        let names = ["Off", "Auto", "Auto (red-eye)", "On", "On (red-eye)", "Night Scene", "off"];
        let conv = names.iter().enumerate().map(|(i, n)| (i.to_string().into(), (*n).into())).collect();
        let conv = Sv::hash(conv);
        let mut et = ExifTool::new();
        for (val, want) in [
            ("Off", "0"),
            ("off", "6"),
            ("OFF", "0"),
            ("AUTO", "1"),
            ("auto (red-eye) \n", "2"),
            ("night", "5"),
            ("Scene", "5"),
            ("Unknown (12)", "12"),
            ("unknown(0x1F)", "31"),
            ("Unknown (0xg)", "0xg"),
            ("nothing", ""),
        ] {
            assert_eq!(reverse_lookup(&mut et, &val.into(), &conv).to_text(), want, "{val}");
        }
        let (val, multi) = reverse_lookup_all(&mut et, &"red-eye".into(), &conv);
        assert!(val.is_undef() && multi);
    }
}
