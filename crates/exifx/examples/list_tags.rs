//! Print all tags of some files with their group, like `exiftool -a -G1 -s FILE...`.
//!
//! ```text
//! cargo run --example list_tags -- photo.jpg
//! ```

use exifx::ExifTool;

fn main() {
    let mut et = ExifTool::new();
    for file in std::env::args().skip(1) {
        println!("======== {file}");
        let info = et.image_info(&file[..], &[]);
        for (key, val) in &info {
            let group = format!("[{}]", et.get_group(key, 1));
            // (binary data is returned as a reference)
            let text = match val.is_ref() {
                true => format!("(Binary data {} bytes)", val.data().len()),
                false => val.to_text(),
            };
            let name = exifx::engine::info::get_tag_name(key);
            println!("{group:<15} {:<31} : {text}", name.to_text());
        }
    }
}
