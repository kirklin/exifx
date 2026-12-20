// SPDX-License-Identifier: GPL-3.0-or-later
//! Picture Licensing Universal System (PLUS.pm).

use crate::perl::{warn, Sv};

crate::subs! { "Image::ExifTool::PLUS" =>
    Val ValidateMediaSummary = |_, a| {
        i64::from(validate_media_summary(&a.first().unwrap_or(&Sv::Undef).to_pstr())).into()
    };
}

/// `ValidateMediaSummary($val)`: check a Media Summary Code, for example
/// `|PLUS|V0121|U001|1IAB1UNA2BOE|`. Issues a warning for each problem, and returns false for
/// severe ones.
///
/// (Some warnings say that the problem was fixed. ExifTool does this, but its result is lost
/// because it is assigned to an argument that was removed from the list.)
///
/// @perl Image::ExifTool::PLUS::ValidateMediaSummary
fn validate_media_summary(val: &[u8]) -> bool {
    let mut parts: Vec<&[u8]> = val.split(|b| *b == b'|').collect();
    // (empty strings at the end aren't returned by "split")
    while parts.last().is_some_and(|p| p.is_empty()) {
        parts.pop();
    }
    let failed = |msg: &str| {
        warn(msg);
        false
    };
    // the number after a letter
    let number = |s: &[u8], letter: u8| {
        let digits = s.strip_prefix(&[letter])?;
        let len = digits.iter().take_while(|b| b.is_ascii_digit()).count();
        (len > 0).then(|| digits[..len].iter().fold(0usize, |n, d| n.saturating_mul(10) + usize::from(d - b'0')))
    };
    let [b"", standard, version, count, usages @ ..] = &parts[..] else {
        return failed("Not a valid Media Summary Code\n");
    };
    if *standard != b"PLUS" {
        return failed("Unrecognized Media Usage standard\n");
    }
    if number(version, b'V').is_none() {
        warn("Unrecognized Media Usage version\n");
    }
    let Some(count) = number(count, b'U') else {
        return failed("Invalid Media Usage count\n");
    };
    if count != usages.len() {
        warn("Fixed incorrect number of Media Usages\n");
    }
    for (i, usage) in (1..).zip(usages) {
        let [b'1', b'I', a @ b'A'..=b'Z', b @ b'A'..=b'Z', ..] = usage else {
            return failed(&format!("Missing Media Usage {i} item count\n"));
        };
        if usage.len() % 4 != 0 {
            return failed(&format!("Incorrect Media Usage {i} length\n"));
        }
        let count = usize::from(a - b'A') * 26 + usize::from(b - b'A') + 1;
        if usage.len() != 4 * (count + 1) {
            warn(format!("Fixed incorrect Media Usage {i} item count\n"));
        }
        for item in usage.chunks(4).skip(1) {
            if !matches!(item, [b'0'..=b'9', b'A'..=b'Z', b'A'..=b'Z', b'A'..=b'Z']) {
                warn([b"Invalid item \"", item, format!("\" for Media Usage {i}\n").as_bytes()].concat());
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::globals;
    use crate::perl::catch_warnings;

    #[test]
    fn media_summary() {
        for (code, ok, warning) in [
            ("|PLUS|V0121|U001|1IAC1UNA2BOE3PXX|", true, ""),
            ("|PLUS|V0121|U001|1IAB1UNA2BOE|", true, ""),
            ("|PLUS|V0121|U001|1IAA1UNA2BOE|", true, "Fixed incorrect Media Usage 1 item count\n"),
            ("|PLUS|V0121|U003|1IAB1UNA2BOE|1IAA1UNB|", true, "Fixed incorrect number of Media Usages\n"),
            ("PLUS|V0121|U001|1IAB1UNA2BOE|", false, "Not a valid Media Summary Code\n"),
            ("|PLUS|V0121", false, "Not a valid Media Summary Code\n"),
            ("", false, "Not a valid Media Summary Code\n"),
            ("|PLOS|V0121|U001|1IAA1UNA|", false, "Unrecognized Media Usage standard\n"),
            ("|PLUS|0121|U001|1IAA1UNA|", true, "Unrecognized Media Usage version\n"),
            ("|PLUS|0121|001|1IAA1UNA|", false, "Invalid Media Usage count\n"),
            ("|PLUS|V0121|U000|", true, ""),
            ("|PLUS|V0121|U001|1IA|", false, "Missing Media Usage 1 item count\n"),
            ("|PLUS|V0121|U001|1IAA1UN|", false, "Incorrect Media Usage 1 length\n"),
            ("|PLUS|V0121|U001|1IAA1UNAX|", false, "Incorrect Media Usage 1 length\n"),
            ("|PLUS|V0121|U001|1IAA1UN1|", false, "Invalid item \"1UN1\" for Media Usage 1\n"),
            ("|PLUS|V0121|U001|1IAC1UNA2B1E3PXX", false, "Invalid item \"2B1E\" for Media Usage 1\n"),
            ("|PLUS|V0121|U001|1IZZ1UNA||||", true, "Fixed incorrect Media Usage 1 item count\n"),
            ("|PLUS|V0121|U002|1IAA1UNA||1IAA1UNA", false, "Missing Media Usage 2 item count\n"),
        ] {
            globals::set_warning(None);
            assert_eq!(catch_warnings(|| validate_media_summary(code.as_bytes())), ok, "{code}");
            assert_eq!(globals::get_warning().unwrap_or_default(), warning, "{code}");
        }
    }
}
