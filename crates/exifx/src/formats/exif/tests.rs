// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the conversions. The expected values are from ExifTool.

use super::*;
use super::lens::*;
use crate::engine::binary::{set_order, Order};
use crate::tables::def::Conv;
use crate::value::{take_failure, Values};
use crate::warnings::collect_warnings;

/// Text of a value ("undef" if it isn't defined).
fn text(v: Value) -> String {
    if v.is_undef() { "undef".into() } else { v.to_text() }
}

/// Check a conversion with one argument for several values.
#[track_caller]
fn check(convert: impl Fn(&Value) -> Value, cases: &[(&str, &str)]) {
    for (val, expected) in cases {
        assert_eq!(text(convert(&Value::from(*val))), *expected, "value {val:?}");
    }
}

fn list(vals: &[&str]) -> Vec<Value> {
    vals.iter().map(|v| if *v == "undef" { Value::Undef } else { Value::from(*v) }).collect()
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
    assert!(print_fraction(&Value::Undef).is_undef());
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
fn light_value() {
    let lv = |a: &[&str]| text(calculate_lv(&mut list(a)));
    assert_eq!(lv(&["2.8", "0.01", "100"]), "9.61470984411521");
    assert_eq!(lv(&["f/8", "0.008 s", "200"]), "11.9657842846621");
    assert_eq!(lv(&["5.6", "0.5", "400"]), "3.97085365434048");
    assert_eq!((&lv(&["0", "1", "1"])[..], &lv(&["undef", "1", "100"])[..]), ("undef", "undef"));
    // products that are too small
    for (a, message) in [
        (["1e-200", "1", "1"], "Can't take log of 0"),
        (["1", "1e-200", "1e-200"], "Illegal division by zero"),
    ] {
        assert_eq!((&lv(&a)[..], take_failure()), ("undef", Some(message.into())));
    }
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
        let warning = et.value.get(&b"Warning"[..]).map_or(String::new(), Value::to_text);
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
    assert_eq!(text(print_sfr(&Value::from(&data[..]))), "a=0.5,3; b=0.25,2.5");
    assert_eq!(text(print_sfr(&Value::from(&data[..8]))), "\0\x02\0\x02a\0b\0");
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
        let mut lenses = lenses.iter().map(|l| Str::from(*l)).collect();
        match_lens_model(&mut lenses, model.as_bytes());
        join_or(&lenses).to_text()
    };
    assert_eq!(filter(&["EF 50mm f/1.8", "EF 50mm f/1.8 II"], "EF50mm f/1.8 II"), "EF 50mm f/1.8 II");
    assert_eq!(filter(&["A 10-20mm f/4", "B 10-20mm f/3.5"], "10-20mm f/3.5 EX DC"), "B 10-20mm f/3.5");
    // nothing is removed if no lens fits
    assert_eq!(filter(&["a", "b"], "50mm F1.8"), "a or b");
}

/// Result of a conversion with its last warning, which is the one that is shown.
fn warned(convert: impl FnOnce() -> Value) -> (String, String) {
    let (v, warnings) = collect_warnings(convert);
    let died = take_failure().map(|m| m.to_string());
    let last = warnings.last().map(|w| w.to_string()).unwrap_or_default();
    (text(v), died.unwrap_or(last).trim_end().replace("Argument ", "").replace(" isn't numeric in ", " in "))
}

/// Check the results and warnings of a conversion with one argument.
#[track_caller]
fn check_warnings(convert: impl Fn(&Value) -> Value, cases: &[(&str, &str, &str)]) {
    for (val, expected, warning) in cases {
        let (result, last) = warned(|| convert(&Value::from(*val)));
        assert_eq!((&result[..], &last[..]), (*expected, *warning), "value {val:?}");
    }
}

#[test]
fn values_that_are_no_numbers() {
    check_warnings(
        |v| print_parameter(v, false),
        &[
            ("65535x", "-1", "\"65535x\" in numeric gt (>)"),
            ("abc", "abc", "\"abc\" in numeric gt (>)"),
            ("5x", "+5x", "\"5x\" in numeric gt (>)"),
            ("inf", "Inf", ""),
            ("nan", "nan", ""),
            ("-0", "-0", ""),
        ],
    );
    check_warnings(
        print_fraction,
        &[
            ("", "0", "\"\" in multiplication (*)"),
            ("1x", "+1", "\"1x\" in multiplication (*)"),
            ("inf", "+Inf", ""),
            ("-inf", "-Inf", ""),
            ("nan", "NaN", ""),
        ],
    );
    check(convert_fraction, &[("1/0", "inf"), ("18446744073709551616/3", "6.14891469123652e+18"), ("00/5", "0")]);
    let times = [
        ("1e-400", "0"),
        ("inf", "inf"),
        ("1e20", "100000000000000000000"),
        ("1,5", "1.5"),
        ("0.25001", "0.3"),
        ("1e-10", "1/10000000000"),
        ("+0.5", "0.5"),
        ("4.95", "5"),
        ("1e3", "1000"),
    ];
    check(print_exposure_time, &times);
    check(print_f_number, &[("1,8", "1.8"), ("1e20", "100000000000000000000.0"), ("inf", "inf")]);
}

#[test]
fn negative_zero() {
    check(print_exposure_time, &[("-0", "-0"), ("-0.0", "-0")]);
    check(print_f_number, &[("-0", "-0")]);
}

#[test]
fn color_filter_array_of_other_values() {
    check_warnings(
        print_cfa_pattern,
        &[
            ("a b", "[Red]", "Use of uninitialized value $a[2] in array element"),
            ("2 2 a b c d", "[Red,Red][Red,Red]", "\"d\" in array element"),
            ("1 2 0 x", "[Red,Red]", "\"x\" in array element"),
            ("0.5 0.5 1 1", "[Green]", ""),
            ("2 0.5 1 2 3", "[Green]", ""),
            ("1 1 -1", "[White]", ""),
            ("1 1 7", "[Unknown]", ""),
            ("1.9 1.9 0 1 2 3", "[Red][Green][Blue][Cyan]", ""),
            ("-1 -1 1", "[Green]", ""),
            ("a 1 2", "[Blue]", "\"a\" in multiplication (*)"),
            ("1 -2 3", "[Cyan]", ""),
            ("2 1.5 0 1 2", "[Red][Green][Blue]", ""),
        ],
    );
}

#[test]
fn balance_of_other_values() {
    let undefined = |n: usize, op: &str| (n, format!("Use of uninitialized value in {op}"));
    let missing = |n: usize| (n, String::new());
    // (number of undefined levels before the given ones)
    for (blue, (skipped, warning), vals, expected) in [
        (false, missing(0), &["1 2 3"][..], "0.4"),
        (true, undefined(0, "division (/)"), &["1 2 3"], "0"),
        (true, undefined(1, "addition (+)"), &["1 2 3"], "3"),
        (false, (0, "\"b\" in addition (+)".into()), &["a b c d"], "undef"),
        (true, (8, "\"b\" in numeric lt (<)".into()), &["1 b"], "0"),
        (false, missing(8), &["1 b"], "1"),
        (false, (9, "Illegal division by zero".into()), &["a", "b"], "undef"),
        (false, (9, "Illegal division by zero".into()), &["5", "b"], "undef"),
        (false, missing(9), &["5", "2"], "2.5"),
        (false, missing(0), &["1 0 0 1", "3 2 1 1"], "2"),
        (true, missing(8), &["1 5"], "0.01953125"),
        (true, missing(8), &["1 500"], "1.953125"),
        (true, missing(0), &["0", "1 2 3 4"], "1"),
        (false, undefined(5, "addition (+)"), &["1 2 3"], "6"),
    ] {
        let mut args = vec![Value::Undef; skipped];
        args.extend(list(vals));
        assert_eq!(warned(|| red_blue_balance(blue, &args)), (expected.into(), warning), "{blue} {vals:?}");
    }
}

/// The lens that has been found: the name of the type is "p", others are the values after LensType.
fn lens_id(make: &str, spec: &str, lens_type: &str, others: &[&str]) -> (String, String) {
    const NAMES: Conv = Conv::Text(&[
        ("1", "Lens 28-70mm F2.8 or other"),
        ("1.1", "Lens A 28-70mm F2.8"),
        ("1.2", "Lens B 35-70mm F4"),
        ("2", "X"),
    ]);
    let values: Values = list(&[lens_type]).into_iter().chain(list(others)).collect();
    let mut et = ExifTool::new();
    et.set("Make", make);
    et.set("Model", "NEX-5");
    warned(|| print_lens_id(&mut et, &"p".into(), NAMES, &list(&[spec])[0], &values))
}

#[test]
fn lenses_with_other_values() {
    let (first, both) = ("Lens 28-70mm F2.8 or other", "Lens 28-70mm F2.8 or Lens A 28-70mm F2.8");
    for (others, expected, warning) in [
        (&["abc", "2.8"][..], first, "\"abc\" in numeric lt (<)"),
        (&["50", "abc"], first, "\"abc\" in numeric lt (<)"),
        (&["50 mm", "F2.8"], first, "\"F2.8\" in numeric lt (<)"),
        (&["50", "2.8x", "3"], both, "\"2.8x\" in numeric lt (<)"),
        (&["undef", "2.8"], both, ""),
        (&["", "4"], "Lens B 35-70mm F4", ""),
        (&["50", "2.8", "undef", "28 mm", "70 mm", "M"], both, "\"70 mm\" in subtraction (-)"),
    ] {
        assert_eq!(lens_id("", "undef", "1", others), (expected.into(), warning.into()), "{others:?}");
    }
    for (spec, lens_type, expected, warning) in [
        ("undef", "abc", "p", "\"abc\" in numeric ne (!=)"),
        ("undef", "1x", "p", "\"1x\" in numeric ne (!=)"),
        ("50mm F2.8", "61184", "p", ""),
        ("undef", "61185y", "Canon EF 50mm f/1.8", "\"61185y\" in numeric ne (!=)"),
        ("undef", "65280", "p", ""),
        ("undef", "-1", "p", ""),
        ("undef", "18689.5", "p", ""),
    ] {
        assert_eq!(lens_id("SONY", spec, lens_type, &["50", "2.8"]), (expected.into(), warning.into()), "{lens_type}");
    }
    let unknown = ("Unknown E-mount lens".into(), "\"x\" in numeric lt (<)".into());
    assert_eq!(lens_id("SONY", "undef", "65535", &["", "x"]), unknown);
}
