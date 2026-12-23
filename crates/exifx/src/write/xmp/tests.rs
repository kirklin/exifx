// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the functions that write XMP. The expected values are results of ExifTool.

use super::*;
use crate::formats::xmp::{add_flattened_tags, get_lang_info};

fn text(v: &Str) -> String {
    v.to_text().into_owned()
}

#[test]
fn dates() {
    let format = |s: &str| format_xmp_date(&s.into()).map(|d| text(&d));
    for (val, want) in [
        ("2020:01:02 03:04:05", "2020-01-02T03:04:05"),
        ("2020:01:02 03:04", "2020-01-02T03:04"),
        ("2020:01:02 03:04:05.678+08:00", "2020-01-02T03:04:05.678+08:00"),
        ("2020-01-02T03:04:05Z", "2020-01-02T03:04:05Z"),
        ("2020", "2020"),
        ("2020:01", "2020-01"),
        (" 2020:01:02 ", " 2020-01-02 "),
        ("03:04", "03:04"),
        ("03:04:05-05:00", "03:04:05-05:00"),
        ("x2020:01:02 03:04", "2020-01-02T03:04"),
        ("2020:01:02 03:04:05.", "2020-01-02T03:04:05."),
        ("0000:00:00 00:00:00", "0000-00-00T00:00:00"),
    ] {
        assert_eq!(format(val).as_deref(), Some(want), "{val}");
    }
    for val in [
        "2020:01:02 03:04:05 +08:00",
        "2020-01-02",
        " 03:04:05-05:00 ",
        "2020:01:02 03:04:05x",
        "2020:1:2",
        "",
        "2020:01:02 03",
    ] {
        assert_eq!(format(val), None, "{val}");
    }
}

/// Check a value for a tag with this format.
fn check(format: &str, val: &[u8], ty: ValueType) -> Result<String, String> {
    let mut et = ExifTool::new();
    let tag = TagInfo::new("X");
    if !format.is_empty() {
        tag.set("Writable", format);
    }
    let mut val = Value::Str(val.into());
    match check_xmp(&mut et, &tag.into_ref(), &mut val, Some(ty)) {
        Some(e) => Err(text(&e)),
        None => Ok(text(&val.to_str())),
    }
}

#[test]
fn values() {
    let ok = |format: &str, val: &[u8]| check(format, val, ValueType::PrintConv).unwrap();
    let err = |format: &str, val: &[u8]| check(format, val, ValueType::PrintConv).unwrap_err();
    for format in ["", "string", "lang-alt"] {
        assert_eq!(ok(format, b"a\x01b\xffc"), "a.b?c");
        assert_eq!(ok(format, b" 1\n\t"), " 1\n\t");
    }
    for (val, want) in [
        ("1/3", "1/3"),
        ("0.5", "1/2"),
        ("inf", "1/0"),
        ("undef", "0/0"),
        ("+3", "3/1"),
        ("-3.5e2", "-350/1"),
        ("1.0", "1/1"),
        ("0", "0/1"),
    ] {
        assert_eq!(ok("rational", val.as_bytes()), want, "{val}");
    }
    for val in ["0x1f", "abc", "", "2020:01:02"] {
        assert_eq!(err("rational", val.as_bytes()), "Not a floating point number", "{val}");
    }
    assert_eq!(ok("real", b"-3.5e2"), "-3.5e2");
    for val in ["1/3", "inf", "undef", ""] {
        assert_eq!(err("real", val.as_bytes()), "Not a floating point number", "{val}");
    }
    assert_eq!(["+3", "0x1f", "abc"].map(|v| ok("integer", v.as_bytes())), ["+3", "31", "2748"]);
    for val in ["1/3", "0.5", "1.0", "", "true"] {
        assert_eq!(err("integer", val.as_bytes()), "Not an integer", "{val}");
    }
    assert_eq!(ok("date", b"2020:01:02"), "2020-01-02");
    assert_eq!(err("date", b"3"), "Invalid date/time (use YYYY:mm:dd HH:MM:SS[.ss][+/-HH:MM|Z])");
    assert_eq!(err("other", b"3"), "Unknown XMP format: other");
    assert_eq!(err("1", b"3"), "Invalid XMP data");
}

#[test]
fn boolean_values() {
    for (val, want) in [
        ("a", "True"),
        ("0x1f", "True"),
        ("", "False"),
        ("0", "False"),
        ("TRUE", "True"),
        ("no", "False"),
        ("No\n", "False"),
        ("none", "True"),
        ("falsehood", "False"),
    ] {
        for ty in [ValueType::PrintConv, ValueType::ValueConv] {
            assert_eq!(check("boolean", val.as_bytes(), ty).unwrap(), want, "{val}");
        }
    }
    // (lower case is allowed only if this isn't a value for people)
    assert_eq!(check("boolean", b"true", ValueType::PrintConv).unwrap(), "True");
    assert_eq!(check("boolean", b"true", ValueType::ValueConv).unwrap(), "true");
    assert_eq!(check("boolean", b"false", ValueType::Raw).unwrap(), "false");
}

#[test]
fn packets() {
    let validate = |xmp: &str, mode: char| {
        let mut data = Str::from(xmp);
        validate_xmp(&mut data, mode).then(|| text(&data))
    };
    let packet = |xmp: &str, mode: char| {
        Some(format!("<?xpacket begin='\u{feff}' id='W5M0MpCehiHzreSzNTczkc9d'?>\n{xmp}<?xpacket end='{mode}'?>"))
    };
    assert_eq!(validate("<x:xmpmeta/>", 'w'), packet("<x:xmpmeta/>", 'w'));
    assert_eq!(validate("  <!-- c -->\n<x:xapmeta>", 'r'), packet("<x:xapmeta>", 'r'));
    let existing = |mode: &str| format!("<?xpacket begin='' id='x'?><x/><?xpacket end={mode}?>  ");
    assert_eq!(validate(&existing("\"r\""), 'w'), Some(existing("\"w\"")));
    assert_eq!(validate(&existing("'w'"), 'w'), Some(existing("'w'")));
    assert_eq!(validate("<?xpacket begin=''?>", 'w'), None);
    assert_eq!(validate("text", 'w'), None);
}

#[test]
fn property_paths() {
    for (name, id, want) in [
        ("XMP::dc", "title", "dc:title/rdf:Alt/rdf:li 10"),
        ("XMP::dc", "subject", "dc:subject/rdf:Bag/rdf:li 10"),
        (
            "XMP::iptcCore",
            "CreatorContactInfoCiAdrCity",
            "Iptc4xmpCore:CreatorContactInfo/Iptc4xmpCore:CiAdrCity",
        ),
        ("XMP::xmpMM", "HistoryAction", "xmpMM:History/rdf:Seq/rdf:li 10/stEvt:action"),
        ("XMP::xmpMM", "History", "xmpMM:History/rdf:Seq/rdf:li 10"),
        (
            "XMP::iptcExt",
            "ArtworkOrObjectAOTitle",
            "Iptc4xmpExt:ArtworkOrObject/rdf:Bag/rdf:li 10/Iptc4xmpExt:AOTitle/rdf:Alt/rdf:li 10",
        ),
        ("PLUS::XMP", "Custom1", "plus:Custom1/rdf:Bag/rdf:li 10/rdf:Alt/rdf:li 10"),
        ("XMP::exif", "FlashFired", "exif:Flash/exif:Fired"),
        (
            "XMP::crs",
            "GradientBasedCorrectionsCorrectionMasksWhat",
            "crs:GradientBasedCorrections/rdf:Seq/rdf:li 10/crs:CorrectionMasks/rdf:Seq/rdf:li 10/crs:What",
        ),
        ("XMP::xmp", "ThumbnailsImage", "xmp:Thumbnails/rdf:Alt/rdf:li 10/xmpGImg:image"),
        ("PLUS::XMP", "LicensorLicensorID", "plus:Licensor/rdf:Seq/rdf:li 10/plus:LicensorID"),
        ("XMP::x", "xmptk", "x:xmptk"),
        ("XMP::rdf", "about", "rdf:about"),
    ] {
        let table = table(name);
        add_flattened_tags(table, None, false, false);
        let tag = table.info(id).unwrap_or_else(|| panic!("{name} {id}"));
        assert_eq!(get_property_path(&tag).map(|p| text(&p)).as_deref(), Some(want));
    }
    // other languages have the same path
    let title = table("XMP::dc").info("title").unwrap();
    let french = get_lang_info(&mut ExifTool::new(), &title, b"fr").unwrap();
    assert_eq!(get_property_path(&french).unwrap(), "dc:title/rdf:Alt/rdf:li 10");
}

#[test]
fn prefixes_of_the_file() {
    let used = [
        ("pur", "http://purl.org/dc/elements/1.1/"),
        ("xmp", "http://ns.adobe.com/xap/1.0/"),
        ("exif", "other"),
    ];
    let used: NsMap = used.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
    for (path, want) in [
        ("dc:title/rdf:Alt/rdf:li 10", "pur:title/rdf:Alt/rdf:li 10"),
        ("xmp:Rating", "xmp:Rating"),
        ("exif:Flash/exif:Fired", "exif:Flash/exif:Fired"),
        ("xmpMM:History/rdf:Seq/rdf:li 10/stEvt:action", "xmpMM:History/rdf:Seq/rdf:li 10/stEvt:action"),
        ("plain/dc:format", "plain/pur:format"),
    ] {
        assert_eq!(text(&conform_path(&used, &path.into())), want);
    }
    let path = crate::warnings::catch_warnings(|| conform_path(&used, &"nonsense:x/dc:format".into()));
    assert_eq!(text(&path), "nonsense:x/pur:format");
    let warning = crate::engine::globals::get_warning();
    assert_eq!(warning.unwrap(), "No URI for namespace prefix nonsense!\n");
}

#[test]
fn captured_properties() {
    let mut et = ExifTool::new();
    et.xmp().capture = Some(Capture::new());
    let mut capture = |props: &[&str], val: &str| {
        let mut props: Vec<Str> = props.iter().map(|p| (*p).into()).collect();
        capture_xmp(&mut et, &mut props, &val.into(), Attrs::default());
        let state = et.xmp();
        (state.no_xmpmeta, state.error.take().map(|e| text(&e)))
    };
    let start = ["x:xmpmeta", "rdf:RDF", "rdf:Description"];
    let path = |more: &[&'static str]| [&start[..], more].concat();
    assert_eq!(capture(&start, ""), (false, None));
    assert_eq!(capture(&path(&["dc:format"]), "a"), (false, None));
    let error = |s: &str| Some(s.to_string());
    assert_eq!(capture(&path(&["dc:format"]), "b"), (false, error("Duplicate XMP property: dc:format")));
    assert_eq!(capture(&path(&["dc:subject", "rdf:Bag"]), ""), (false, None)); // (with a warning)
    let msg = "Improperly enclosed XMP property: x:xmpmeta/a:b/c:d";
    assert_eq!(capture(&["x:xmpmeta", "a:b", "c:d"], ""), (false, error(msg)));
    assert_eq!(capture(&["rdf:RDF", "rdf:Description #1", "x:y"], "z"), (true, None));
    let found: Vec<(String, String)> =
        et.xmp().capture.take().unwrap().iter().map(|(k, (v, _))| (text(k), text(v))).collect();
    assert_eq!(found, [("dc:format".into(), "a".into()), ("x:y".into(), "z".into())]);
    assert!(et.was_warned.contains_key(&b"[minor] Ignored empty rdf:Bag list for dc:subject"[..]));
}
