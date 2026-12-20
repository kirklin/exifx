//! Print the tags of some files by group with their descriptions, like `exiftool -g -u FILE...`: this is the
//! example in the documentation of ExifTool's `ImageInfo`.
//!
//! ```text
//! cargo run --example groups -- photo.jpg
//! ```

use exifx::ExifTool;

fn main() {
    let mut et = ExifTool::new();
    et.set_option("Unknown", 1);
    for file in std::env::args().skip(1) {
        println!("======== {file}");
        let info = et.image_info(&file[..], &[]);
        let mut last_group = String::new();
        for key in et.get_found_tags(Some("Group0"), None) {
            let Some(val) = info.get(&key) else { continue };
            let group = et.get_group(&key, 0).to_text().into_owned();
            if group != last_group {
                println!("---- {group} ----");
                last_group = group;
            }
            // (a reference is binary data, or only a text about it if it wasn't requested)
            let text = match val.is_ref() {
                true if val.data().starts_with(b"Binary data") => format!("({})", val.data()),
                true => format!("(Binary data {} bytes)", val.data().len()),
                false => val.to_text(),
            };
            println!("{:<32} : {text}", et.get_description(&key).to_text());
        }
    }
}
