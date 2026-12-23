// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the functions of the library with the test images. The expected results are those of the methods
//! of Image::ExifTool with the same arguments.

use exifx::engine::out::OutFile;
use exifx::write::writer::{Dest, SetOpts};
use exifx::{ExifTool, Info, Str, Raf, Value};

/// Path of a test image.
fn image(name: &str) -> String {
    format!("{}/../../tests/images/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn join(keys: &[Str]) -> String {
    keys.iter().map(Str::to_text).collect::<Vec<_>>().join("|")
}

/// All tags as "key=value".
fn show(info: &Info) -> String {
    info.iter().map(|(key, val)| format!("{key}={val}")).collect::<Vec<_>>().join("|")
}

#[test]
fn tags_on_request() {
    let mut et = ExifTool::new();
    let canon = image("Canon.jpg");
    let found = |et: &ExifTool| ["BaseName", "Make", "Now"].map(|tag| et.value.contains_key(tag.as_bytes()));
    // the tags given in this call are only requested for the next one
    assert!(et.extract_file(&canon[..], &["BaseName", "Now"]));
    assert_eq!(found(&et), [false, true, false]);
    assert!(et.extract_file(&canon[..], &["BaseName", "Now"]));
    assert_eq!(found(&et), [true, true, true]);
    assert_eq!(show(&et.image_info(&canon[..], &["BaseName"])), "BaseName=Canon");
}

#[test]
fn lists_of_tags() {
    let mut et = ExifTool::new();
    let canon = image("Canon.jpg");
    let (info, keys) = et.image_info_list(&canon[..], &["ISO", "Missing", "Make", "EXIF:Orientation", "Orientation#"]);
    assert_eq!(join(&keys), "ISO|ISO (1)|Missing (0)|Make|Orientation|Orientation #");
    assert_eq!(
        show(&info),
        "ISO=100|ISO (1)=100|Make=Canon|Orientation=Horizontal (normal)|Orientation #=1"
    );
    let options = [("Duplicates", 0.into()), ("Sort", "Alpha".into())];
    let (_, keys) = et.with_options(&options, |et| et.image_info_list(&canon[..], &["ISO", "Missing", "Make"]));
    assert_eq!(join(&keys), "ISO|Make|Missing (0)");
}

#[test]
fn group_options_replace_others() {
    let mut et = ExifTool::new();
    et.set_option("Group0", "EXIF");
    et.set_option("Group2", "Image");
    assert!(et.extract_file(&image("Canon.jpg")[..], &[]));
    let mut info = et.with_options(&[("Group1", "InteropIFD".into())], ExifTool::get_info);
    info.sort_keys();
    let expected = "InteropIndex=THM - DCF thumbnail file|InteropVersion=0100|RelatedImageHeight=2048|\
                    RelatedImageWidth=3072";
    assert_eq!(show(&info), expected);
    assert_eq!(et.get_info().len(), 88);
}

#[test]
fn recipe_in_memory() {
    let data = std::fs::read(image("CanonVRD.vrd")).expect("a test image");
    let write = |tag: &str, value: Value| {
        let mut et = ExifTool::new();
        et.set_new_value(tag, value, &SetOpts::default());
        let out = OutFile::mem();
        let result = et.write_info(Some(Raf::from_data(data.clone()).into()), Dest::Out(out.clone()), None);
        let error = et.value.get(&b"Error"[..]).map(|e| e.to_str().to_string());
        (result, out.take(), error.unwrap_or_default())
    };
    // there is an error, but the data is returned
    for tag in ["CanonVRD:*", "all"] {
        let error = "Can't delete all CanonVRD information from a VRD file";
        assert_eq!(write(tag, Value::Undef), (0, data.clone().into(), error.to_string()), "{tag}");
    }
    let (result, new, error) = write("CanonVRD:Rotation", 90.into());
    assert_eq!((result, new.len(), &error[..]), (1, data.len(), ""));
    assert_ne!(new[..], data[..]);
}
