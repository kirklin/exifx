//! Move photos to directories with the year and month in their name, and use the date and time as the names of the
//! files, like `exiftool -d %Y-%m/%d_%H%M%S%%-c.%%e '-FileName<CreateDate' FILE...`. Only the new names are shown with
//! "-n".
//!
//! ```text
//! cargo run --example rename -- -n *.jpg
//! ```

use exifx::ExifTool;

fn main() {
    let mut files: Vec<String> = std::env::args().skip(1).collect();
    let is_test = files.first().is_some_and(|a| a == "-n");
    if is_test {
        files.remove(0);
    }
    let mut et = ExifTool::new();
    et.set_option("DateFormat", "%Y-%m/%d_%H%M%S");
    // (no value at all is better than a name that isn't a date)
    et.set_option("StrictDate", 1);
    for file in &files {
        let info = et.image_info(&file[..], &["CreateDate", "FileTypeExtension"]);
        let (Some(date), Some(ext)) = (info.get("CreateDate"), info.get("FileTypeExtension")) else {
            eprintln!("{file}: no date");
            continue;
        };
        if date.is_undef() {
            eprintln!("{file}: no date");
            continue;
        }
        // existing files are never replaced, so try other names
        for number in 0.. {
            let number = if number == 0 { String::new() } else { format!("-{number}") };
            let name = format!("{date}{number}.{ext}");
            if std::path::Path::new(&name).exists() {
                continue;
            }
            let option = is_test.then_some("Test"); // (this prints the names)
            match et.set_file_name(&file[..].into(), Some(&name[..].into()), option, None) {
                1 if !is_test => println!("{file} -> {name}"),
                1 => {}
                _ => eprintln!("{file}: {}", et.get_value("Warning", None)),
            }
            break;
        }
    }
}
