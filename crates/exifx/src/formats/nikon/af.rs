// SPDX-License-Identifier: GPL-3.0-or-later
//! Conversions of autofocus points.
//!
//! The camera saves which points are active as one bit for each of them. ExifTool shows these bytes as hexadecimal numbers
//! with spaces, and the points either with a name from a list, or with a letter for the row and the number of the column.

use crate::value::ToSize;
use crate::unicode::utf8::push_char;
use crate::value::*;

/// Numbers of the bits that are set in a text with hexadecimal bytes.
fn active_bits(val: &Value) -> Vec<usize> {
    if val.is_undef() {
        warn_undefined(val, "transliteration (tr///)");
        warn_undefined(val, "pack");
    }
    // remove spaces from hex string
    let hex: Vec<u8> = val.to_str().iter().copied().filter(|&b| b != b' ').collect();
    let data = pack!("H*", Str::from(hex)).to_str();
    let bits = |(i, b): (usize, &u8)| {
        let b = *b;
        (0..8).filter(move |j| b >> j & 1 != 0).map(move |j| i * 8 + j)
    };
    data.iter().enumerate().flat_map(bits).collect()
}

/// Hexadecimal bytes with some bits set. Bits after the end are ignored.
fn hex_with_bits(size: usize, bits: impl Iterator<Item = i64>) -> Value {
    let mut data = vec![0u8; size];
    for bit in bits {
        if let Some(b) = usize::try_from(bit / 8).ok().and_then(|i| data.get_mut(i)) {
            *b |= 1 << (bit % 8);
        }
    }
    data.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ").into()
}

/// The names of points ("C6") in a text.
fn names_in(val: &Value) -> Vec<Value> {
    re!(r"[A-Za-z]\d+").find_all(val).to_vec()
}

fn join_names(names: &[Str]) -> Value {
    if names.is_empty() { "(none)".into() } else { names.join(&b","[..]).into() }
}

/// The names of the active points. The list has the name for each bit.
pub fn print_af_points(val: &Value, names: &[&str]) -> Value {
    let mut points: Vec<&str> = active_bits(val).into_iter().filter_map(|bit| names.get(bit).copied()).collect();
    // sort the points by letter and number
    points.sort_by_key(|name| match name.as_bytes() {
        [row, column] => vec![*row, b'0', *column],
        name => name.to_vec(),
    });
    join_names(&points.into_iter().map(Str::from).collect::<Vec<_>>())
}

/// The bytes for the names of points.
pub fn print_af_points_inv(val: &Value, names: &[&str]) -> Value {
    let bit = |name: Value| names.iter().rposition(|n| name.to_str().eq_ignore_ascii_case(n.as_bytes()));
    let bits = names_in(val).into_iter().filter_map(bit).map(|bit| bit as i64);
    hex_with_bits(names.len().div_ceil(8), bits)
}

/// Name of a point in a grid ("B12") by its number.
pub fn af_point_name(val: &Value, columns: i64) -> Value {
    let row = int(&((val + 0.5) / columns)) & 0xff;
    let column = val - &row * columns + 1;
    let mut name = Vec::new();
    push_char(&mut name, (65 + row.to_int()) as u64);
    cat![Str::from(name), column]
}

/// The number of a point by its name (undefined if it is invalid).
pub fn af_point_number(name: &Value, columns: i64) -> Value {
    let Some(c) = re!(r"(?i)^([A-J])(\d+)$").captures(name) else { return Undef };
    let row = c[1].uc().ord() - 65;
    row * columns + &c[2] - 1
}

/// The names of the active points in a grid.
pub fn print_af_points_grid(val: &Value, columns: i64) -> Value {
    let name = |bit: usize| af_point_name(&(bit as i64).into(), columns).to_str();
    join_names(&active_bits(val).into_iter().map(name).collect::<Vec<_>>())
}

/// The bytes for the names of points in a grid.
pub fn print_af_points_grid_inv(val: &Value, columns: i64, size: i64) -> Value {
    // (the number is large if there are many digits, and "A0" has a negative one)
    let numbers = names_in(val).into_iter().map(|name| af_point_number(&name, columns)).filter(Value::is_defined);
    hex_with_bits(size.max(0).to_size(), numbers.map(|n| n.to_int()).filter(|n| *n >= 0))
}

/// The position of a point relative to the center: "2L of Center".
pub fn af_point_left_right(column: &Value, columns: i64) -> Value {
    relative_point(column, columns, "L of Center", "R of Center")
}

/// The same for the row: "2U from Center".
pub fn af_point_up_down(row: &Value, rows: i64) -> Value {
    relative_point(row, rows, "U from Center", "D from Center")
}

fn relative_point(pos: &Value, count: i64, before: &str, after: &str) -> Value {
    let center = Value::from(count + 1) / 2;
    if num_eq(pos, 0) {
        "n/a".into() // out of focus
    } else if num_eq(pos, &center) {
        "C".into()
    } else if num_lt(pos, &center) {
        cat![sprintf!("%d", center - pos), before]
    } else if num_gt(pos, &center) {
        cat![sprintf!("%d", pos - center), after]
    } else {
        "".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::nikon::{AF_POINTS39, AF_POINTS51};

    // (all expected values are from ExifTool)

    #[test]
    fn points_of_a_lookup() {
        let raw = "01 80 00 00 03 10 07";
        for (points, names, inverse, other) in [
            (AF_POINTS51, "B1,B2,C1,C4,C6,C8,D1,D11", raw, "01 00 00 00 00 20 00"),
            (AF_POINTS39, "C2,C6,C8,D3", "01 80 00 00 03", "01 10 00 00 00"),
        ] {
            assert_eq!(print_af_points(&raw.into(), points).to_text(), names);
            assert_eq!(print_af_points_inv(&names.into(), points).to_text(), inverse);
            assert_eq!(print_af_points_inv(&"c6,A1,Z9".into(), points).to_text(), other);
        }
        assert_eq!(print_af_points(&"00 00".into(), AF_POINTS51).to_text(), "(none)");
    }

    #[test]
    fn points_of_a_grid() {
        let name = |n: f64| af_point_name(&n.into(), 15).to_text();
        assert_eq!(
            [0.0, 14.0, 15.0, 149.0, 7.5, -1.0, 300.0].map(name),
            ["A1", "A15", "B1", "J15", "A8.5", "A0", "U1"]
        );
        let number = |name: &str, columns: i64| af_point_number(&name.into(), columns).defined().map(|n| n.to_text());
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
        let print = |v: &str, columns: i64| print_af_points_grid(&v.into(), columns).to_text();
        assert_eq!(print("01 00 80 00", 15), "A1,B9");
        assert_eq!(print("00 00", 21), "(none)");
        assert_eq!(print("ff 03", 7), "A1,A2,A3,A4,A5,A6,A7,B1,B2,B3");
        let raw = |v: &str, size: i64| print_af_points_grid_inv(&v.into(), 15, size).to_text();
        assert_eq!(raw("A1,B8", 4), "01 00 40 00");
        assert_eq!(raw("(none)", 3), "00 00 00");
        assert_eq!(raw("A0,A25,A33", 4), "00 00 00 01");
        assert_eq!(raw("K1,A2", 2), "02 00");
    }

    #[test]
    fn points_relative_to_the_center() {
        let print = |pos: i64, count: i64| af_point_left_right(&pos.into(), count).to_text();
        assert_eq!(
            [(0, 29), (15, 29), (1, 29), (29, 29), (3, 8)].map(|(p, n)| print(p, n)),
            ["n/a", "C", "14L of Center", "14R of Center", "1L of Center"]
        );
        assert_eq!(af_point_up_down(&4.into(), 11).to_text(), "2U from Center");
    }
}
