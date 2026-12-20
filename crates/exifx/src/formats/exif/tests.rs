// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the conversions. The expected values are from ExifTool.

use super::lens::*;
use super::*;
use crate::engine::binary::{set_order, Order};

/// Text of a value ("undef" if it isn't defined).
fn text(v: Sv) -> String {
    if v.is_undef() { "undef".into() } else { v.to_text() }
}

/// Check a conversion with one argument for several values.
#[track_caller]
fn check(convert: impl Fn(&Sv) -> Sv, cases: &[(&str, &str)]) {
    for (val, expected) in cases {
        assert_eq!(text(convert(&Sv::from(*val))), *expected, "value {val:?}");
    }
}

fn list(vals: &[&str]) -> Vec<Sv> {
    vals.iter().map(|v| if *v == "undef" { Sv::Undef } else { Sv::from(*v) }).collect()
}

#[test]
fn formats() {
    assert_eq!((format_name(5), format_bytes(5)), (Some("rational64u"), 8));
    assert_eq!((format_name(129), format_bytes(129)), (Some("utf8"), 1));
    assert_eq!((format_name(0), format_name(19), format_bytes(19)), (None, None, 0));
    assert_eq!((format_number(b"ifd64"), format_number(b""), format_number(b"int128u")), (Some(18), None, None));
    assert!(is_int_format(b"int8s") && is_int_format(b"ifd") && !is_int_format(b"float"));
}

#[test]
fn fractions() {
    let cases = [
        ("0", "0"),
        ("1", "+1"),
        ("-1", "-1"),
        ("0.5", "+1/2"),
        ("-0.5", "-1/2"),
        ("0.3333", "+0.333"),
        ("0.33333333", "+1/3"),
        ("-0.6666667", "-2/3"),
        ("1.5", "+3/2"),
        ("0.7", "+0.7"),
        ("1e-7", "+1e-07"),
        ("-3.99999", "-4"),
        ("abc", "0"),
    ];
    check(print_fraction, &cases);
    assert!(print_fraction(&Sv::Undef).is_undef());
    let cases = [
        ("1/3", "0.333333333333333"),
        ("5/0", "inf"),
        ("0/0", "undef"),
        ("+4/2", "2"),
        ("x-1/4", "-0.25"),
        ("0.5", "0.5"),
        ("abc", "abc"),
        ("", ""),
    ];
    check(convert_fraction, &cases);
}

#[test]
fn exposure() {
    let cases = [
        ("0", "0"),
        ("0.001", "1/1000"),
        ("0.01666667", "1/60"),
        ("0.25", "1/4"),
        ("0.250005", "1/4"),
        ("0.26", "0.3"),
        ("1", "1"),
        ("2.5", "2.5"),
        ("30", "30"),
        ("-0.01", "-0"),
        ("undef", "undef"),
        ("", ""),
    ];
    check(print_exposure_time, &cases);
    let cases = [("0", "0"), ("0.95", "0.95"), ("1.44", "1.4"), ("11", "11.0"), ("22.05", "22.1"), ("inf", "inf")];
    check(print_f_number, &cases);
}

#[test]
#[ignore = "needs to_float"]
fn light_value() {
    let lv = |a: &[&str]| text(calculate_lv(&mut list(a)));
    assert_eq!(lv(&["2.8", "0.01", "100"]), "9.61470984411521");
    assert_eq!(lv(&["f/8", "0.008 s", "200"]), "11.9657842846621");
    assert_eq!(lv(&["5.6", "0.5", "400"]), "3.97085365434048");
    assert_eq!((&lv(&["0", "1", "1"])[..], &lv(&["undef", "1", "100"])[..]), ("undef", "undef"));
}

#[test]
fn scale_factor() {
    let mut et = ExifTool::new();
    et.init();
    let mut factor = |a: &[&str]| text(calc_scale_factor_35efl(&mut et, &list(a)));
    assert_eq!(factor(&["50", "75"]), "1.5");
    assert_eq!(factor(&["undef", "undef", "undef", "22.3"]), "1.94020696437524");
    // without anything about the size of the sensor
    assert_eq!(factor(&["50", "undef", "1.6"]), "undef");
    // from the focal plane resolution and image size (the first size has a wrong aspect ratio)
    let mut a = ["undef"; 14];
    a[8..].copy_from_slice(&["3000", "3000", "160", "3000", "3000", "2000"]);
    assert_eq!(factor(&a), "1.41732283464567");
    a[7] = "cm";
    assert_eq!(factor(&a), "3.6");
}

#[test]
fn parameters() {
    for (val, expected) in [
        ("0", "0"),
        ("5", "+5"),
        ("-2", "-2"),
        ("Normal", "Normal"),
        ("65520", "+65520"),
        ("65535", "-1"),
        ("4294967294", "4294901758"),
    ] {
        assert_eq!(text(print_parameter(&val.into(), false)), expected);
        assert_eq!(text(print_parameter(&val.into(), true)), val);
    }
    let cases = [
        ("Normal", "0"),
        ("n", "0"),
        ("0", "0"),
        ("Soft", "1"),
        ("low", "1"),
        ("-1", "1"),
        ("Hard", "2"),
        ("+2", "2"),
        ("abc", "undef"),
    ];
    check(convert_parameter, &cases);
}

#[test]
fn white_balance() {
    let balance = |blue: bool, a: &[&str]| text(red_blue_balance(blue, &list(a)));
    assert_eq!(balance(false, &["1 2 3"]), "0.4");
    assert_eq!(balance(false, &["undef", "undef", "undef", "400 200 200 300"]), "0.571428571428571");
    assert_eq!(balance(false, &["undef", "undef", "400 200 300"]), "2.66666666666667");
    assert_eq!(balance(true, &["undef", "undef", "400 200 300"]), "1.33333333333333");
    // values without green
    let mut a = ["undef"; 11];
    a[8] = "512 384";
    assert_eq!((&balance(false, &a)[..], &balance(true, &a)[..]), ("2", "1.5"));
    // red and green levels
    a[8..].copy_from_slice(&["undef", "300", "200"]);
    assert_eq!(balance(false, &a), "1.5");
    assert_eq!(balance(false, &[]), "undef");
}

#[test]
fn user_comment() {
    let convert = |order: Order, val: &[u8]| {
        let mut et = ExifTool::new();
        et.init();
        set_order(order);
        let text = convert_exif_text(&mut et, &val.into(), false, Some("Test"));
        let warning = et.value.get(&b"Warning"[..]).map_or(String::new(), Sv::to_text);
        (text.to_string(), warning)
    };
    for (order, val, expected) in [
        (Order::Big, &b"ASCII\0\0\0abc  "[..], "abc"),
        (Order::Big, b"ASCII\0\0\0abc\0\0def", "abc"),
        (Order::Big, b"ASCII   abc", "abc"),
        (Order::Big, b"        abc", "abc"),
        (Order::Big, b"\0\0\0\0\0\0\0\0abc", "abc"),
        (Order::Big, b"UNICODE\0\0a\0b", "ab"),
        (Order::Little, b"UNICODE\0\0a\0b", "ab"), // (in the wrong byte order)
        (Order::Little, b"UNICODE\0a\0b\0", "ab"),
        (Order::Big, b"JIS\0\0\0\0\0\x24\x33", "\u{3053}"),
        (Order::Big, b"abc", "abc"),
        (Order::Big, b"", ""),
    ] {
        assert_eq!(convert(order, val), (expected.to_string(), String::new()), "{val:?}");
    }
    let bad = convert(Order::Big, b"Unicode\0abc");
    assert_eq!(bad, ("Unicode\0abc".into(), "Invalid EXIF text encoding for Test".into()));
}

#[test]
fn color_filter_array() {
    let cases = [
        ("2 2 0 1 1 2", "[Red,Green][Green,Blue]"),
        ("3 1 0 1 9", "[Red][Green][Unknown]"),
        ("2 2 0 1 1", "<invalid pattern size>"),
        ("0 0", "<zero pattern size>"),
        ("2", "<truncated data>"),
    ];
    check(print_cfa_pattern, &cases);
    let mut et = ExifTool::new();
    et.init();
    let mut decode = |order: Order, val: &[u8]| {
        set_order(order);
        decode_cfa_pattern(&mut et, &val.into()).to_string()
    };
    assert_eq!(decode(Order::Big, b"\0\x02\0\x02\0\x01\x01\x02"), "2 2 0 1 1 2");
    assert_eq!(decode(Order::Big, b"\x02\0\x02\0\0\x01\x01\x02"), "2 2 0 1 1 2");
    assert_eq!(decode(Order::Little, b"\x02\0\x02\0\0\x01\x01\x02"), "2 2 0 1 1 2");
    assert_eq!(decode(Order::Big, b"\0\x02\0\x02\0\x01\x01"), "2 2 0 1 1"); // (with a warning)
    assert_eq!(decode(Order::Big, b"\0\x02"), "\0\x02");
}

#[test]
fn spatial_frequency_response() {
    set_order(Order::Big);
    let mut data = b"\0\x02\0\x02a\0b\0".to_vec();
    for n in [1u32, 2, 1, 4, 3, 1, 5, 2] {
        data.extend_from_slice(&n.to_be_bytes());
    }
    assert_eq!(text(print_sfr(&Sv::from(&data[..]))), "a=0.5,3; b=0.25,2.5");
    assert_eq!(text(print_sfr(&Sv::from(&data[..8]))), "\0\x02\0\x02a\0b\0");
}

#[test]
fn dates() {
    for (val, expected) in [
        ("2003-12-04", "2003:12:04"),
        ("20031204", "2003:12:04"),
        ("2003:12:04\0", "2003:12:04"),
        ("2003:1:4", "2003:1:4"),
        ("2003", "2003"),
    ] {
        assert_eq!(exif_date(&val.into()), expected);
    }
    for (val, expected) in [
        ("064652", "06:46:52"),
        ("06 46 52", "06:46:52"),
        ("064652-0500", "06:46:52-05:00"),
        ("06:46:52.5\0", "06:46:52.5"),
        ("06:46:52+01:00", "06:46:52+01:00"),
    ] {
        assert_eq!(exif_time(&val.into()), expected);
    }
}

#[test]
fn lens_info() {
    let cases = [
        ("12 20 3.8 4.5", "12-20mm f/3.8-4.5"),
        ("50 50 1.4 1.4", "50mm f/1.4"),
        ("24 undef 2.8 undef", "24-?mm f/2.8-?"),
        ("inf inf inf inf", "?mm f/?"),
        ("8.5 0 1.9 1.9", "8.5mm f/1.9"),
        ("a b c d", "a b c d"),
        ("1 2 3", "1 2 3"),
    ];
    check(print_lens_info, &cases);
    let info = |lens: &str, unknown| get_lens_info(lens.as_bytes(), unknown).map(|i| i.map(|v| v.to_string()).join(" "));
    assert_eq!(info("Canon EF 24-70mm f/2.8L", false).unwrap(), "24 70 2.8 2.8");
    assert_eq!(info("Minolta 100-300mm F4.5-5.6 (APO)", false).unwrap(), "100 300 4.5 5.6");
    assert_eq!(info("EF 50mm f/1.4", false).unwrap(), "50 50 1.4 1.4");
    assert_eq!(info("12-?mm f/?", true).unwrap(), "12 undef undef undef");
    assert_eq!((info("12-?mm f/?", false), info("abc", true)), (None, None));
}

#[test]
fn lens_model() {
    let filter = |lenses: &[&str], model: &str| {
        let mut lenses = lenses.iter().map(|l| PStr::from(*l)).collect();
        match_lens_model(&mut lenses, model.as_bytes());
        join_or(&lenses).to_text()
    };
    assert_eq!(filter(&["EF 50mm f/1.8", "EF 50mm f/1.8 II"], "EF50mm f/1.8 II"), "EF 50mm f/1.8 II");
    assert_eq!(filter(&["A 10-20mm f/4", "B 10-20mm f/3.5"], "10-20mm f/3.5 EX DC"), "B 10-20mm f/3.5");
    // nothing is removed if no lens fits
    assert_eq!(filter(&["a", "b"], "50mm F1.8"), "a or b");
}
