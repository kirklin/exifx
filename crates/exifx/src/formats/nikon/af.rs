// SPDX-License-Identifier: GPL-3.0-or-later
//! Conversions of autofocus points.

use crate::perl::utf8::push_char;
use crate::perl::{num, pack, PStr, Sv};
use crate::rx;

/// Numbers of the bits that are set in a string of hex bytes.
fn active_bits(val: &Sv) -> Vec<usize> {
    // remove spaces from hex string
    let hex: Vec<u8> = val.to_pstr().iter().copied().filter(|&b| b != b' ').collect();
    let data = pack("H*", &[hex.into()]);
    let bits = |(i, b): (usize, &u8)| {
        let b = *b;
        (0..8).filter(move |j| b >> j & 1 != 0).map(move |j| i * 8 + j)
    };
    data.iter().enumerate().flat_map(bits).collect()
}

/// A string of hex bytes with some bits set. Bits after the end are ignored.
fn hex_with_bits(size: usize, bits: impl Iterator<Item = i64>) -> PStr {
    let mut data = vec![0u8; size];
    for bit in bits {
        if let Some(b) = usize::try_from(bit / 8).ok().and_then(|i| data.get_mut(i)) {
            *b |= 1 << (bit % 8);
        }
    }
    data.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ").into()
}

/// Names of AF points ("C6") in a string.
fn point_names(val: &Sv) -> Vec<PStr> {
    rx!(r"[A-Za-z]\d+").captures_iter(&val.to_pstr()).map(|c| c.pstr(0)).collect()
}

/// Join the names of points.
fn join_points(points: &[PStr]) -> PStr {
    if points.is_empty() { "(none)".into() } else { points.join(&b","[..]).into() }
}

/// `PrintAFPoints($val, \%points)`: names of the active AF points in a string of hex bytes.
/// The lookup has their names by the number of the bit starting at 1, or it is a list.
///
/// @perl Image::ExifTool::Nikon::PrintAFPoints
pub fn print_af_points(val: &Sv, names: &Sv) -> PStr {
    let name = |bit: usize| match names {
        Sv::Hash(_) => names.get(&(bit + 1).to_string()),
        _ => names.at(bit),
    };
    let mut points: Vec<PStr> =
        active_bits(val).into_iter().filter_map(|bit| name(bit).defined()).map(|v| v.to_pstr()).collect();
    // sort the points by letter and number
    points.sort_by_key(|p| match p[..] {
        [row, col] => vec![row, b'0', col],
        _ => p.to_vec(),
    });
    join_points(&points)
}

/// `PrintAFPointsInv($val, \%points)`: AF point data as a string of hex bytes.
///
/// @perl Image::ExifTool::Nikon::PrintAFPointsInv
pub fn print_af_points_inv(val: &Sv, names: &Sv) -> PStr {
    let (count, bit): (usize, Box<dyn Fn(&[u8]) -> Option<i64>>) = match names {
        Sv::Hash(h) => {
            let h = h.borrow();
            let lookup: Vec<(PStr, i64)> = h.iter().map(|(k, v)| (v.to_pstr(), Sv::from(k).to_int() - 1)).collect();
            (h.len(), Box::new(move |name| lookup.iter().find(|(n, _)| **n == *name).map(|(_, i)| *i)))
        }
        _ => {
            let list: Vec<PStr> = names.as_list().map(|l| l.iter().map(Sv::to_pstr).collect()).unwrap_or_default();
            (list.len(), Box::new(move |name| list.iter().rposition(|n| **n == *name).map(|i| i as i64)))
        }
    };
    let points = point_names(val);
    hex_with_bits(count.div_ceil(8), points.iter().filter_map(|p| bit(&p.to_ascii_uppercase())))
}

/// `GetAFPointGrid($val, $ncol)`: name of a point in a grid ("B12") by its number.
///
/// @perl Image::ExifTool::Nikon::GetAFPointGrid
pub fn af_point_name(val: &Sv, columns: i64) -> PStr {
    let row = ((num::numify_warn(val, "addition (+)").to_num() + 0.5) / columns as f64) as i64 & 0xff;
    let col = num::sub(val, &Sv::Int(columns * row - 1));
    let mut name = Vec::new();
    match u8::try_from(65 + row) {
        Ok(letter) => name.push(letter),
        Err(_) => push_char(&mut name, 65 + row as u64),
    }
    name.extend_from_slice(&col.to_pstr());
    name.into()
}

/// The inverse of [`af_point_name`]: number of a point by its name (undef if it is invalid).
pub fn af_point_number(name: &[u8], columns: i64) -> Option<i64> {
    let c = rx!(r"^([A-J])(\d+)$"; "i").captures(name)?;
    Some(i64::from(c[1][0].to_ascii_uppercase() - b'A') * columns + c.int(2) - 1)
}

/// `PrintAFPointsGrid($val, $ncol)`: names of the active points in a grid, from a string of
/// hex bytes.
///
/// @perl Image::ExifTool::Nikon::PrintAFPointsGrid
pub fn print_af_points_grid(val: &Sv, columns: i64) -> PStr {
    let points: Vec<PStr> =
        active_bits(val).into_iter().map(|bit| af_point_name(&Sv::Int(bit as i64), columns)).collect();
    join_points(&points)
}

/// `PrintAFPointsGridInv($val, $ncol, $size)`: AF point data of the given size as a string of
/// hex bytes.
///
/// @perl Image::ExifTool::Nikon::PrintAFPointsGridInv
pub fn print_af_points_grid_inv(val: &Sv, columns: i64, size: i64) -> PStr {
    let points = point_names(val);
    let numbers = points.iter().filter_map(|p| af_point_number(p, columns)).filter(|&n| n >= 0);
    hex_with_bits(size.max(0) as usize, numbers)
}

/// `PrintAFPointsLeftRight($col, $ncol)`, `PrintAFPointsUpDown($row, $nrow)`: position of a
/// point relative to the center ("2L of Center"). `sides` is the text after the number for
/// points before and after the center.
///
/// @perl Image::ExifTool::Nikon::PrintAFPointsLeftRight, Image::ExifTool::Nikon::PrintAFPointsUpDown
pub fn print_relative_af_point(pos: &Sv, count: &Sv, sides: [&str; 2]) -> PStr {
    let pos = pos.to_num();
    let center = (count.to_num() + 1.0) / 2.0;
    if pos == 0.0 {
        "n/a".into() // out of focus
    } else if pos == center {
        "C".into()
    } else if pos < center {
        format!("{}{}", (center - pos) as i64, sides[0]).into()
    } else {
        format!("{}{}", (pos - center) as i64, sides[1]).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdata;

    // (all expected values are from Perl)

    #[test]
    fn points_of_a_lookup() {
        let points = [pdata!("Nikon.pm/afPoints51"), pdata!("Nikon.pm/afPoints39")].map(|p| p.to_sv());
        let raw = "01 80 00 00 03 10 07";
        for (points, names, inverse, other) in [
            (&points[0], "B1,B2,C1,C4,C6,C8,D1,D11", raw, "01 00 00 00 00 20 00"),
            (&points[1], "C2,C6,C8,D3", "01 80 00 00 03", "01 10 00 00 00"),
        ] {
            assert_eq!(print_af_points(&raw.into(), points), names);
            assert_eq!(print_af_points_inv(&names.into(), points), inverse);
            assert_eq!(print_af_points_inv(&"c6,A1,Z9".into(), points), other);
        }
        assert_eq!(print_af_points(&"00 00".into(), &points[0]), "(none)");
    }

    #[test]
    fn points_of_a_grid() {
        let name = |n: f64| af_point_name(&n.into(), 15);
        assert_eq!(
            [0.0, 14.0, 15.0, 149.0, 7.5, -1.0, 300.0].map(name),
            ["A1", "A15", "B1", "J15", "A8.5", "A0", "U1"]
        );
        assert_eq!(af_point_number(b"B12", 15), Some(26));
        assert_eq!(af_point_number(b"a1", 21), Some(0));
        assert_eq!(af_point_number(b"A0", 15), Some(-1));
        assert_eq!([&b"K1"[..], b"J15x"].map(|n| af_point_number(n, 15)), [None, None]);
        let print = |v: &str, columns: i64| print_af_points_grid(&v.into(), columns);
        assert_eq!(print("01 00 80 00", 15), "A1,B9");
        assert_eq!(print("00 00", 21), "(none)");
        assert_eq!(print("ff 03", 7), "A1,A2,A3,A4,A5,A6,A7,B1,B2,B3");
        let raw = |v: &str, size: i64| print_af_points_grid_inv(&v.into(), 15, size);
        assert_eq!(raw("A1,B8", 4), "01 00 40 00");
        assert_eq!(raw("(none)", 3), "00 00 00");
        assert_eq!(raw("A0,A25,A33", 4), "00 00 00 01");
        assert_eq!(raw("K1,A2", 2), "02 00");
    }

    #[test]
    fn points_relative_to_the_center() {
        let print = |pos: i64, count: i64| {
            print_relative_af_point(&pos.into(), &count.into(), ["L of Center", "R of Center"])
        };
        assert_eq!(
            [(0, 29), (15, 29), (1, 29), (29, 29), (3, 8)].map(|(p, n)| print(p, n)),
            ["n/a", "C", "14L of Center", "14R of Center", "1L of Center"]
        );
    }
}
