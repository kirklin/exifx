// SPDX-License-Identifier: GPL-3.0-or-later
// (all expected values are results of ExifTool)

use super::*;
use crate::engine::value::ordered_keys;

const START: &str = "<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF \
                     xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description rdf:about=''>";
const END: &str = "</rdf:Description></rdf:RDF></x:xmpmeta>";

fn show(v: &Value) -> String {
    match v {
        Value::Array(a) => format!("[{}]", a.borrow().iter().map(show).collect::<Vec<_>>().join(",")),
        Value::Hash(h) => {
            let h = h.borrow();
            let fields: Vec<_> = ordered_keys(&h).iter().map(|k| format!("{k}={}", show(&h[k]))).collect();
            format!("{{{}}}", fields.join(","))
        }
        Value::Ref(_) => format!("REF<{}>", v.data()),
        v => v.to_text(),
    }
}

/// All tags in a block of XMP.
fn extract(xmp: &str, structs: i64) -> String {
    let mut et = ExifTool::new();
    et.set_option("Struct", structs);
    let mut dir = DirInfo::from_data(xmp);
    process_xmp(&mut et, &mut dir, Table::none());
    let mut keys: Vec<_> = et.file_order.iter().map(|(k, n)| (*n, k.clone())).collect();
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let tags = keys.iter().map(|(_, k)| format!("{}:{k}={}", et.get_group(k, 1), show(&et.value[k])));
    tags.collect::<Vec<_>>().join("; ")
}

fn extract_property(xmp: &str) -> String {
    extract(&format!("{START}{xmp}{END}"), 0)
}

#[test]
fn languages() {
    let title = "<dc:title xmlns:dc='http://purl.org/dc/elements/1.1/'><rdf:Alt>\
                 <rdf:li xml:lang='x-default'>a&amp;b</rdf:li><rdf:li xml:lang='FR-ca'>c&#233;</rdf:li>\
                 </rdf:Alt></dc:title>";
    assert_eq!(extract_property(title), "XMP-dc:Title=a&b; XMP-dc:Title-fr-CA=c\u{e9}");
    for (code, lang) in [
        ("EN-us", "en-US"),
        ("en-USA", "en-usa"),
        ("X-DEFAULT", "x-default"),
        ("x-de-CH", "x-DE-ch"),
        ("zh-Hans-CN", "zh-hans-cn"),
        ("deu-de", "deu-DE"),
        ("abcd-us", "abcd-us"),
        ("en-us-x", "en-US-x"),
        ("en-us_x", "en-us_x"),
    ] {
        assert_eq!(standard_lang_case(code.as_bytes()), lang);
    }
}

#[test]
fn structures() {
    let xmp = "<foo:Bar xmlns:foo='http://foo/' foo:x='1'><foo:b>4/2</foo:b>\
               <foo:DATE>2001-02-03T04:05</foo:DATE></foo:Bar>";
    assert_eq!(extract_property(xmp), "XMP-foo:BarX=1; XMP-foo:BarB=2; XMP-foo:BarDate=2001:02:03 04:05");
    let xmp = format!("{START}{xmp}{END}");
    assert_eq!(extract(&xmp, 1), "XMP-foo:Bar={B=2,Date=2001:02:03 04:05,X=1}");
    // lists of lists
    let list = "<a:l xmlns:a='http://a/'><rdf:Bag>\
                <rdf:li><rdf:Seq><rdf:li>1</rdf:li><rdf:li>2</rdf:li></rdf:Seq></rdf:li>\
                <rdf:li><rdf:Seq><rdf:li>3</rdf:li></rdf:Seq></rdf:li></rdf:Bag></a:l>";
    assert_eq!(extract(&format!("{START}{list}{END}"), 1), "XMP-a:TagL=[[1,2],[3]]");
}

#[test]
fn namespaces() {
    let xmp = "<e:PixelXDimension xmlns:e='http://ns.adobe.com/exif/1.1/'>5</e:PixelXDimension>\
               <exif:x xmlns:exif='http://other/'>6</exif:x>";
    assert_eq!(extract_property(xmp), "XMP-exif:ExifImageWidth=5; XMP-tmp0:TagX=6");
}

#[test]
fn text() {
    let xmp = "<a:l xmlns:a='http://a/'><![CDATA[x<y&lt;]]>&lt;</a:l><a:c><!-- c -->z<!---->";
    let error = "ExifTool:Warning=XMP format error (no closing tag for a:c)";
    assert_eq!(extract_property(xmp), format!("XMP-a:TagL=x<y&lt;<; {error}"));
    assert_eq!(extract_property(&format!("{xmp}</a:c>")), "XMP-a:TagL=x<y&lt;<; XMP-a:TagC=z");
    let xmp = "<a:r xmlns:a='http://a/' rdf:resource='xyz'/><a:e/><a:f>  </a:f>";
    assert_eq!(extract_property(xmp), "XMP-a:TagR=xyz; XMP-a:TagE=; XMP-a:TagF=  ");
    let xmp = "<a:b xmlns:a='http://a/' rdf:datatype='base64'>aGVsbG8=</a:b><a:c rdf:datatype='base64'>AAEC</a:c>";
    assert_eq!(extract_property(xmp), "XMP-a:TagB=hello; XMP-a:TagC=REF<\0\x01\x02>");
}

#[test]
fn deep_nesting() {
    let nested = |n: usize| extract(&format!("{START}{}1{}{END}", "<a:b>".repeat(n), "</a:b>".repeat(n)), 1);
    assert!(nested(500).starts_with("XMP-a:TagB={B={B={"));
    // too many for structures
    assert!(nested(3000).starts_with("XMP-a:BBB"));
}

#[test]
fn dates() {
    for (date, unsure, result, is_date) in [
        ("2005-06-09T20:09:27+02:00", false, "2005:06:09 20:09:27+02:00", true),
        ("2005-06-09 20:09", false, "2005:06:09 20:09", true),
        ("2005-06-09T20:09:27.5Z", false, "2005:06:09 20:09:27.5Z", true),
        ("2005-06-09T20:09:27  Z", false, "2005:06:09 20:09:27Z", true),
        ("2005-06-09T20:09 Z ", false, "2005:06:09T20:09 Z ", false),
        ("2005-06-09", false, "2005:06:09", false),
        ("2005-06-09", true, "2005-06-09", false),
        ("abc-d", false, "abc-d", false),
    ] {
        assert_eq!(convert_xmp_date(&date.into(), unsure), (result.into(), is_date));
    }
}

#[test]
fn rationals() {
    for (val, result) in [
        ("1/2", "0.5"),
        ("-3/3", "-1"),
        ("+5/2", "2.5"),
        ("0/0", "undef"),
        ("1/0", "inf"),
        ("00/0", "inf"),
        ("1/-4", "-0.25"),
        ("+-6/4", "-1.5"),
        ("1/3", "0.333333333333333"),
        ("4/2\n", "2"),
    ] {
        assert_eq!(convert_rational(val.as_bytes()).unwrap_or_default().to_str(), result);
    }
    assert!(convert_rational(b"1/2/3").is_none());
    assert!(convert_rational(b"a/1").is_none());
    let list = |s: &str| convert_rational_list(&s.into());
    assert_eq!(list("18/1 55/1 35/10 0/0"), "18 55 3.5 undef");
    assert_eq!(list("1/2 3"), "1/2 3");
    assert_eq!(list("18/1 55/1 35/10 x"), "18/1 55/1 35/10 x");
}

#[test]
fn tag_ids() {
    let id = |path: &str| {
        let props: Vec<Str> = path.split('/').map(Str::from).collect();
        let (mut list, mut ns_list) = (Vec::new(), Vec::new());
        let (id, ns) = get_xmp_tag_id(&props, Some(&mut list), Some(&mut ns_list));
        let join = |p: &[Str]| p.iter().map(|s| s.to_text()).collect::<Vec<_>>().join(" ");
        let list: Vec<_> = list.iter().zip(&ns_list).map(|(p, n)| format!("{n}:{}", join(p))).collect();
        format!("{} {ns} {}", id.unwrap_or_default(), list.join("/"))
    };
    let start = "x:xmpmeta/rdf:RDF/rdf:Description";
    assert_eq!(id(&format!("{start}/dc:subject/rdf:Bag/rdf:li 10")), "subject dc dc:subject 10");
    let history = format!("{start}/xmpMM:History/rdf:Seq/rdf:li 12/stEvt:when");
    assert_eq!(id(&history), "HistoryWhen xmpMM xmpMM:History 12/stEvt:when");
    assert_eq!(id("rdf:_1"), " rdf ");
    assert_eq!(id("a:b/rdf:_12/c:d"), "b_12D a a:b/c:d");
    assert_eq!(id("A:FOO_BAR_1"), "fooBar_1 A A:fooBar_1");
    assert_eq!(id("tiff:Make #n1/FOO"), "MakeFoo tiff tiff:Make/:foo");
    assert_eq!(id("et:val"), "  ");
}
