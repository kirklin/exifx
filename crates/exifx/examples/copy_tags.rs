//! Copy tags from one file to another one: all of them to the same groups, or only those that are given.
//!
//! ```text
//! cargo run --example copy_tags -- photo.nef photo.jpg
//! cargo run --example copy_tags -- photo.nef photo.jpg EXIF:all -ThumbnailImage 'XMP:Title<$Make $Model'
//! ```

use exifx::{Dest, ExifTool, SetArg};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, dest, tags @ ..] = &args[..] else {
        eprintln!("Usage: copy_tags SOURCE DESTINATION [TAG...]");
        return ExitCode::FAILURE;
    };
    let mut tags: Vec<SetArg> = tags.iter().map(|tag| tag[..].into()).collect();
    if tags.is_empty() {
        tags.push("all:all".into());
    }

    let mut et = ExifTool::new();
    let copied = et.set_new_values_from_file(&source[..], &tags);
    if let Some(e) = copied.get("Error") {
        eprintln!("{source}: {e}");
        return ExitCode::FAILURE;
    }
    println!("{} tags to copy", et.count_new_values().0);
    if et.write_info(Some(dest[..].into()), Dest::Overwrite, None) == 0 {
        eprintln!("{dest}: {}", et.get_value("Error", None));
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
