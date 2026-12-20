// SPDX-License-Identifier: GPL-3.0-or-later
//! Conversions of autofocus information.

use crate::engine::binary::{get16s, get16u, get32s, get32u, get8u, set_order, Order};
use crate::perl::{num, PStr, Sv};

/// Names of the tracked parts in tracking records.
const TARGETS: [&str; 6] = ["n/a", "None", "Head", "Body", "Face", "Eye"];

/// `PrintAFPoints1D($val)`: the point used for focusing and all active points.
///
/// Focus point pattern:
///
/// ```text
///          A1  A2  A3  A4  A5  A6  A7
///    B1  B2  B3  B4  B5  B6  B7  B8  B9  B10
///  C1  C2  C3  C4  C5  C6  C7  C9  C9  C10  C11
///    D1  D2  D3  D4  D5  D6  D7  D8  D9  D10
///          E1  E2  E3  E4  E5  E6  E7
/// ```
///
/// @perl Image::ExifTool::Canon::PrintAFPoints1D
pub fn print_af_points_1d(val: &Sv) -> PStr {
    // focus point values for decoding the first byte of the 8-byte record.
    // they are the x/y positions of each bit in the AF point mask
    // (y is upper 3 bits / x is lower 5 bits)
    #[rustfmt::skip]
    const FOCUS_POINTS: [u8; 56] = [
        0, 0,
        0x04, 0x06, 0x08, 0x0a, 0x0c, 0x0e, 0x10, 0, 0,
        0x21, 0x23, 0x25, 0x27, 0x29, 0x2b, 0x2d, 0x2f, 0x31, 0x33,
        0x40, 0x42, 0x44, 0x46, 0x48, 0x4a, 0x4c, 0x4d, 0x50, 0x52, 0x54,
        0x61, 0x63, 0x65, 0x67, 0x69, 0x6b, 0x6d, 0x6f, 0x71, 0x73, 0, 0,
        0x84, 0x86, 0x88, 0x8a, 0x8c, 0x8e, 0x90, 0, 0, 0, 0, 0,
    ];
    const ROWS: &[u8; 56] = b"  AAAAAAA  BBBBBBBBBBCCCCCCCCCCCDDDDDDDDDD  EEEEEEE     ";
    if val.is_undef() {
        num::warn_undef_var("$val", "numeric eq (==)");
    }
    let val = val.to_pstr();
    let &[focus, ref mask @ ..] = &val[..] else { return "Unknown".into() };
    if mask.len() != 7 {
        return "Unknown".into();
    }
    let mut focusing = None;
    let mut points = Vec::new();
    let mut last_row = 0;
    let mut col = 0;
    for (i, (&point, &row)) in FOCUS_POINTS.iter().zip(ROWS).enumerate() {
        col = if row == last_row { col + 1 } else { 1 };
        last_row = row;
        let name = format!("{}{col}", row as char);
        if focus == point {
            focusing = Some(name.clone());
        }
        if mask[i / 8] >> (i % 8) & 1 != 0 {
            points.push(name);
        }
    }
    let focusing = focusing.unwrap_or_else(|| match focus {
        0xff => "Auto".into(),
        _ => format!("Unknown (0x{focus:02x})"),
    });
    format!("{focusing} ({})", points.join(",")).into()
}

/// Use little-endian byte order for the values of tracking records.
///
/// (ExifTool tries to restore the byte order afterwards, but uses the return value of
/// `SetByteOrder` for this, which isn't the old byte order. So it doesn't change back.)
fn set_little_endian() {
    set_order(Order::Little);
}

/// Name of a tracked part.
fn target(code: i64) -> String {
    match usize::try_from(code).ok().and_then(|i| TARGETS.get(i)) {
        Some(name) => name.to_string(),
        None => format!("Unknown ({code})"),
    }
}

/// Reference to a list with a string for each record, or undef if there are none.
fn record_list(list: Vec<String>) -> Sv {
    if list.is_empty() { Sv::Undef } else { Sv::list(list.into_iter().map(Sv::from).collect()) }
}

/// `AFTrackingHistory($val)`: decode the ring of AF tracking records (12 of 168 bytes) in the
/// EOS R1, R5 Mark II, R6 Mark III and R8 Mark II CameraInfo.
///
/// @perl Image::ExifTool::Canon::AFTrackingHistory
pub fn tracking_history(data: &[u8]) -> Sv {
    const EYES: [&str; 4] = ["", "; Left eye", "; Right eye", "; Unresolved eye"];
    const PARTS: [&str; 5] = ["Head", "Body", "Face", "Eye", "Both Eyes"];
    set_little_endian();
    let mut first = None;
    let mut list = Vec::new();
    for rec in data.as_chunks::<168>().0 {
        // (same test as for the newest record)
        if !matches!(rec, [0x15, 0 | 1, ..]) || rec[0x57] != 0 || rec[0x78] != 0 {
            continue;
        }
        let time = get32s(rec, 8);
        let first = *first.get_or_insert(time);
        let target = target(get8u(rec, 0x8f) & 0x0f);
        let mask = (get16u(rec, 0x92) & 0x7c) >> 2;
        let parts: Vec<&str> =
            PARTS.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, p)| *p).collect();
        let parts = if parts.is_empty() { "none".into() } else { parts.join("+") };
        let [x, y, w, h] = [0x94, 0x96, 0x98, 0x9a].map(|p: i64| get16u(rec, p));
        let eye = EYES[usize::from(rec[0x9d] & 0x03)];
        // (not fully decoded) signed centre relative to the image centre, in the
        // same units as the area.  It follows the centre of the area one to one
        // when the area moves (slope 0.9 to 1.05, correlation 0.75 to 0.97) with
        // a scatter of 100 to 140 px that does not depend on the stabilizer (it
        // does not move when the stabilizer shifts the image by 300 px), so it
        // looks like the unsmoothed centre of which the area is the smoothed
        // version; when the area hardly moves the fitted slope is much lower
        let (raw_x, raw_y) = (get16s(rec, 0x70), get16s(rec, 0x72));
        // (not fully decoded) distance step in mm and the lens position, see
        // AFFocusDistance and AFFocusPosition
        let distance = match get16u(rec, 0x58) {
            0 => "n/a".into(),
            65500.. => "inf".into(),
            mm => format!("{mm} mm"),
        };
        let position = get16s(rec, 0x0e);
        // (not fully decoded) three signed focus error samples that move with
        // the focus position (correlation 0.6 to 0.9 within a burst, about 10
        // times its scale); the position looks like their smoothed sum
        let [e1, e2, e3] = [0x60, 0x62, 0x68].map(|p: i64| get16s(rec, p));
        // (not fully decoded) two millisecond counters (65535 = saturated).  The
        // first runs on the clock of the time stamp, apparently from the start of
        // AF; the second steps once per frame, apparently from the shutter release
        // (it keeps its last value until the first frame of the next burst)
        let (timer1, timer2) = (get16u(rec, 0x6e), get16u(rec, 0x6c));
        list.push(format!(
            "{:+.1} ms: {target} {w}x{h} at ({x} {y}){eye}; parts {parts}; raw centre {raw_x:+} {raw_y:+}; \
             focus {distance} {position:+}; samples {e1:+} {e2:+} {e3:+}; timers {timer1} {timer2} ms",
            (time - first) as f64 / 1000.0,
        ));
    }
    record_list(list)
}

/// `AFTrackingHistory128($val, $layout)`: decode the ring of AF tracking records of the bodies
/// with 128-byte records.
///
/// Layouts: 0 = EOS R3 (128-byte records with a fixed first byte), 1 = EOS R5 and R6 (128
/// bytes, no fixed first byte), 2 = EOS R10 (64 bytes, no tracked area).
///
/// @perl Image::ExifTool::Canon::AFTrackingHistory128
pub fn tracking_history_128(data: &[u8], layout: i64) -> Sv {
    set_little_endian();
    let mut first = None;
    let mut previous = None;
    let mut list = Vec::new();
    for rec in data.chunks_exact(if layout == 2 { 64 } else { 128 }) {
        if layout == 0 && !matches!(rec[0], 0x05 | 0x0d) {
            break;
        }
        let time = get32u(rec, if layout == 1 { 0x0c } else { 8 });
        // (the ring is newest first, so the time must not increase)
        if previous.is_some_and(|p| time > p || p - time > 1_000_000) {
            break;
        }
        if layout == 2 {
            let (x, y) = (get16s(rec, 0x30), get16s(rec, 0x32));
            if x.abs() > 4000 || y.abs() > 4000 {
                continue;
            }
            previous = Some(time);
            let ms = (time - *first.get_or_insert(time)) as f64 / 1000.0;
            list.push(format!("{ms:+.1} ms: raw centre {x:+} {y:+}"));
            continue;
        }
        // (the area is in pixels of the AF image, the smoothed version of the raw centre)
        let start = if layout != 0 { 0x46 } else { 0x4e };
        let area = [0, 2, 4, 6].map(|p: i64| get16u(rec, start + p));
        let [x, y, w, h] = area;
        // (some records of the R50 and R8 have another layout, with 0xcccc in the
        // place of the height; skip anything that cannot be an area of the image)
        if area.iter().any(|&v| v >= 8192) || w == 0 || h == 0 {
            continue;
        }
        previous = Some(time);
        let ms = (time - *first.get_or_insert(time)) as f64 / 1000.0;
        list.push(if layout != 0 {
            format!("{ms:+.1} ms: {w}x{h} at ({x} {y})")
        } else {
            // (not fully decoded) the values 0 to 5 are those of the 168-byte records
            let target = target(get8u(rec, 0x42));
            let (raw_x, raw_y) = (get16s(rec, 0x70), get16s(rec, 0x72));
            format!("{ms:+.1} ms: {target} {w}x{h} at ({x} {y}); raw centre {raw_x:+} {raw_y:+}")
        });
    }
    record_list(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn af_points_1d() {
        for (val, want) in [
            ([0; 8], " 5 ()"),
            (
                [0x48, 255, 255, 255, 255, 255, 255, 255],
                "C5 ( 1, 2,A1,A2,A3,A4,A5,A6,A7, 1, 2,B1,B2,B3,B4,B5,B6,B7,B8,B9,B10,C1,C2,C3,C4,C5,C6,C7,C8,C9,\
                 C10,C11,D1,D2,D3,D4,D5,D6,D7,D8,D9,D10, 1, 2,E1,E2,E3,E4,E5,E6,E7, 1, 2, 3, 4, 5)",
            ),
            ([0xff, 0, 0, 0, 0, 0, 0, 1], "Auto (E5)"),
            ([4, 0, 0, 0, 1, 0, 0, 0], "A1 (C4)"),
            ([5, 0, 2, 0, 0, 0x40, 0, 0x80], "Unknown (0x05) ( 1,D7, 5)"),
        ] {
            assert_eq!(print_af_points_1d(&Sv::from(val.to_vec())), want);
        }
        assert_eq!(print_af_points_1d(&"\0".into()), "Unknown");
    }

    /// A record with byte `i` of record `n` = `i * 7 + n * 13`, except for the given changes.
    fn record(len: usize, n: usize, changes: &[(usize, &[u8])]) -> Vec<u8> {
        let mut r: Vec<u8> = (0..len).map(|i| (i * 7 + n * 13) as u8).collect();
        for (pos, bytes) in changes {
            r[*pos..*pos + bytes.len()].copy_from_slice(bytes);
        }
        r
    }

    fn lines(list: Sv) -> Vec<String> {
        list.as_list().map(|l| l.iter().map(Sv::to_text).collect()).unwrap_or_default()
    }

    fn area(vals: [u16; 4]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn tracking_records_of_168_bytes() {
        let zero: &[(usize, &[u8])] = &[(0x57, b"\0"), (0x78, b"\0")];
        let rec = |n: usize, time: i32, changes: &[(usize, &[u8])]| {
            record(168, n, &[zero, &[(8, &time.to_le_bytes())], changes].concat())
        };
        let data = [
            rec(0, 5_000_000, &[(0, b"\x15\0"), (0x8f, b"\x15"), (0x92, b"\0\0"), (0x9d, b"\0"), (0x58, b"\0\0")]),
            rec(1, 4_966_700, &[(0, b"\x15\x01"), (0x8f, b"\x09"), (0x92, b"\x14\0"), (0x9d, b"\x02"), (0x58, b"\xdc\xff")]),
            rec(2, 4_900_000, &[(0, b"\x15\x02")]),
            rec(3, -100, &[(0, b"\x15\x01"), (0x92, b"\xff\xff"), (0x9d, b"\x03"), (0x58, b"\xd2\x04")]),
            record(100, 4, &[(0, b"\x15\x01")]),
        ];
        assert_eq!(
            lines(tracking_history(&data.concat())),
            [
                "+0.0 ms: Eye 12072x15670 at (4876 8474); parts none; raw centre +5904 +9502; focus n/a +26978; \
                 samples -22624 -19026 -8232; timers 2306 64500 ms",
                "-33.3 ms: Unknown (9) 15413x19011 at (8217 11815); Right eye; parts Head+Face; \
                 raw centre +9245 +12843; focus inf +30319; samples -19283 -15685 -4891; timers 5647 2049 ms",
                "-5000.1 ms: n/a 22095x25693 at (14899 18497); Unresolved eye; parts Head+Body+Face+Eye+Both Eyes; \
                 raw centre +15927 +19525; focus 1234 mm -28535; samples -12601 -9003 +1791; timers 12329 8731 ms",
            ]
        );
        assert!(tracking_history(b"").is_undef());
    }

    #[test]
    fn tracking_records_of_128_bytes() {
        let r3 = |n: usize, start: &[u8], time: u32, a: [u16; 4], target: &[u8]| {
            record(128, n, &[(0, start), (8, &time.to_le_bytes()), (0x4e, &area(a)), (0x42, target)])
        };
        let data = [
            r3(0, b"\x05", 3_000_000, [1, 2, 300, 400], b"\x04"),
            r3(1, b"\x0d", 2_999_950, [1, 2, 300, 8192], b"\x04"),
            r3(2, b"\x0d", 2_999_949, [5, 6, 7, 0], b"\x04"),
            r3(3, b"\x0d", 2_999_940, [5, 6, 7, 8], b"\x06"),
            r3(4, b"\x0d", 2_999_941, [5, 6, 7, 8], b"\x06"),
        ];
        assert_eq!(
            lines(tracking_history_128(&data.concat(), 0)),
            [
                "+0.0 ms: Face 300x400 at (1 2); raw centre +5904 +9502",
                "-0.1 ms: Unknown (6) 7x8 at (5 6); raw centre +15927 +19525",
            ]
        );
        let r6 = |n: usize, time: u32, a: [u16; 4]| {
            record(128, n, &[(0x0c, &time.to_le_bytes()), (0x46, &area(a))])
        };
        let data = [
            r6(0, 3_000_000, [1, 2, 300, 400]),
            r6(1, 2_000_000, [11, 12, 30, 40]),
            r6(2, 999_999, [11, 12, 30, 40]),
        ];
        assert_eq!(
            lines(tracking_history_128(&data.concat(), 1)),
            ["+0.0 ms: 300x400 at (1 2)", "-1000.0 ms: 30x40 at (11 12)"]
        );
        let r10 = |n: usize, time: u32, x: i16, y: i16| {
            record(64, n, &[(8, &time.to_le_bytes()), (0x30, &x.to_le_bytes()), (0x32, &y.to_le_bytes())])
        };
        let data = [r10(0, 3_000_000, 4001, 2), r10(1, 3_000_001, -4000, 4000), r10(2, 2_000_001, 0, -1)];
        assert_eq!(
            lines(tracking_history_128(&data.concat(), 2)),
            ["+0.0 ms: raw centre -4000 +4000", "-1000.0 ms: raw centre +0 -1"]
        );
    }
}
