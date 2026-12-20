//! Define tags in the language of the configuration files of ExifTool, and use them: one that is stored in EXIF
//! information, one in an own XMP namespace, and one that is calculated from others.
//!
//! ```text
//! cargo run --example own_tags -- photo.jpg copy.jpg
//! ```

use exifx::engine::config;
use exifx::{ExifTool, SetOpts};
use std::process::ExitCode;

const CONFIG: &str = r#"
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Exif::Main' => {
        0xd000 => { Name => 'Mood', Writable => 'string', WriteGroup => 'IFD0' },
    },
    'Image::ExifTool::XMP::Main' => {
        trip => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::trip' } },
    },
    'Image::ExifTool::Composite' => {
        Camera => {
            Require => { 0 => 'Make', 1 => 'Model' },
            ValueConv => '"$val[1] by $val[0]"',
        },
    },
);
%Image::ExifTool::UserDefined::trip = (
    GROUPS => { 0 => 'XMP', 1 => 'XMP-trip', 2 => 'Other' },
    NAMESPACE => { trip => 'http://ns.example.com/trip/1.0/' },
    WRITABLE => 'string',
    Destination => { },
    Day => { Writable => 'integer' },
);
"#;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, dest] = &args[..] else {
        eprintln!("Usage: own_tags SOURCE NEW_FILE");
        return ExitCode::FAILURE;
    };
    let mut et = ExifTool::new();
    if let Err(message) = config::run(&mut et, "own_tags.config", CONFIG.as_bytes()) {
        eprintln!("{message}");
        return ExitCode::FAILURE;
    }
    for (tag, value) in [("Mood", "happy"), ("XMP-trip:Destination", "Iceland"), ("XMP-trip:Day", "3")] {
        if let (_, Some(message)) = et.set_new_value(tag, value, &SetOpts::default()) {
            eprintln!("{message}");
        }
    }
    if et.write_info(Some(source[..].into()), dest[..].into(), None) == 0 {
        eprintln!("{}", et.get_value("Error", None));
        return ExitCode::FAILURE;
    }
    for (tag, value) in &et.image_info(&dest[..], &["Mood", "XMP-trip:all", "Camera"]) {
        println!("{tag}: {value}");
    }
    ExitCode::SUCCESS
}
