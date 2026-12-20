// SPDX-License-Identifier: GPL-3.0-or-later
//! Conversions of autofocus points.

use crate::perl::utf8::push_char;
use crate::perl::{num, pack, PStr, Sv};
use crate::{psprintf, rx};
use std::cmp::Ordering;

/// Numbers of the bits that are set in a string of hex bytes.
fn active_bits(val: &Sv) -> Vec<usize> {
    if val.is_undef() {
        num::warn_undef_var("$val", "transliteration (tr///)");
        num::warn_undef_var("$val", "pack");
    }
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
    if val.is_undef() {
        num::warn_undef_var("$val", "pattern match (m//)");
    }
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
    let points = point_names(val);
    let (count, bit): (usize, Box<dyn Fn(&[u8]) -> Option<i64>>) = match names {
        Sv::Hash(h) => {
            let h = h.borrow();
            let lookup: Vec<(PStr, i64)> = h.iter().map(|(k, v)| (v.to_pstr(), Sv::from(k).to_int() - 1)).collect();
            (h.len(), Box::new(move |name| lookup.iter().find(|(n, _)| **n == *name).map(|(_, i)| *i)))
        }
        _ => {
            let name = |v: &Sv| {
                if v.is_undef() && !points.is_empty() {
                    num::warn_undef("hash element");
                }
                v.to_pstr()
            };
            let list: Vec<PStr> = names.as_list().map(|l| l.iter().map(name).collect()).unwrap_or_default();
            (list.len(), Box::new(move |name| list.iter().rposition(|n| **n == *name).map(|i| i as i64)))
        }
    };
    let bits = points.iter().filter_map(|p| bit(&p.to_ascii_uppercase()));
    hex_with_bits(count.div_ceil(8), bits.filter(|&n| n >= 0))
}

/// `GetAFPointGrid($val, $ncol)`: name of a point in a grid ("B12") by its number.
///
/// @perl Image::ExifTool::Nikon::GetAFPointGrid
pub fn af_point_name(val: &Sv, columns: i64) -> PStr {
    num::check_number(val, "$val", "addition (+)");
    let row = num::int(&Sv::Num((val.to_num() + 0.5) / columns as f64));
    let row = num::bitop(b'&', &row, &Sv::Int(0xff)).to_int();
    if val.is_undef() {
        num::warn_undef_var("$val", "subtraction (-)");
    }
    let col = num::add(&num::sub(val, &Sv::Int(columns * row)), &Sv::Int(1));
    let mut name = Vec::new();
    match u8::try_from(65 + row) {
        Ok(letter) => name.push(letter),
        Err(_) => push_char(&mut name, 65 + row as u64),
    }
    name.extend_from_slice(&col.to_pstr());
    name.into()
}

/// The inverse of [`af_point_name`]: number of a point by its name (`None` if it is invalid).
pub fn af_point_number(name: &Sv, columns: i64) -> Option<Sv> {
    if name.is_undef() {
        num::warn_undef_var("$val", "pattern match (m//)");
    }
    let name = name.to_pstr();
    let c = rx!(r"^([A-J])(\d+)$"; "i").captures(&name)?;
    let row = i64::from(c[1][0].to_ascii_uppercase() - b'A');
    Some(num::sub(&num::add(&Sv::Int(row * columns), &c.pstr(2).into()), &Sv::Int(1)))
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
    // (the number is large if there are many digits, and "A0" has a negative one)
    let numbers = points.iter().filter_map(|p| af_point_number(&p.into(), columns)).map(|n| n.to_int()).filter(|&n| n >= 0);
    hex_with_bits(size.max(0) as usize, numbers)
}

/// `PrintAFPointsLeftRight($col, $ncol)`, `PrintAFPointsUpDown($row, $nrow)`: position of a
/// point relative to the center ("2L of Center"). `name` is the name of the first argument in the
/// original, and `sides` is the text after the number for points before and after the center.
///
/// @perl Image::ExifTool::Nikon::PrintAFPointsLeftRight, Image::ExifTool::Nikon::PrintAFPointsUpDown
pub fn print_relative_af_point(pos: &Sv, name: &str, count: &Sv, sides: [&str; 2]) -> Sv {
    num::check_number(pos, name, "numeric eq (==)");
    let center = num::div(&num::add(count, &Sv::Int(1)), &Sv::Int(2)).unwrap_or_default();
    let distance = |a: &Sv, b: &Sv, side: &str| psprintf!("%d%s", num::sub(a, b), side).into();
    if pos.num_eq(&Sv::Int(0)) {
        return "n/a".into(); // out of focus
    }
    match num::cmp(pos, &center) {
        Some(Ordering::Equal) => "C".into(),
        Some(Ordering::Less) => distance(&center, pos, sides[0]),
        Some(Ordering::Greater) => distance(pos, &center, sides[1]),
        None => Sv::bool(false),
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
        let number = |name: &str, columns: i64| af_point_number(&name.into(), columns).map(|n| n.to_text());
        for (name, columns, n) in [
            ("B12", 15, Some("26")),
            ("a1", 21, Some("0")),
            ("A0", 15, Some("-1")),
            ("a99999999999999999999", 15, Some("1e+20")),
            ("K1", 15, None),
            ("J15x", 15, None),
        ] {
            assert_eq!(number(name, columns).as_deref(), n, "{name}");
        }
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
            print_relative_af_point(&pos.into(), "$col", &count.into(), ["L of Center", "R of Center"]).to_text()
        };
        assert_eq!(
            [(0, 29), (15, 29), (1, 29), (29, 29), (3, 8)].map(|(p, n)| print(p, n)),
            ["n/a", "C", "14L of Center", "14R of Center", "1L of Center"]
        );
    }
}
