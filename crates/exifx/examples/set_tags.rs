//! Change tags of files in place. A tag without a value is deleted, "+=" adds an item to a list or a time to a date, and
//! "-=" removes it.
//!
//! ```text
//! cargo run --example set_tags -- Artist=Ada Keywords+=sea Comment= DateTimeOriginal-=1:00 -- a.jpg b.jpg
//! ```

use exifx::{Dest, ExifTool, SetOpts, Value};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut parts = args.split(|a| a == "--");
    let (Some(tags), Some(files)) = (parts.next(), parts.next()) else {
        eprintln!("Usage: set_tags TAG=VALUE... -- FILE...");
        return ExitCode::FAILURE;
    };
    let mut et = ExifTool::new();
    for tag in tags {
        if let Err(message) = set_tag(&mut et, tag) {
            eprintln!("{tag}: {message}");
            return ExitCode::FAILURE;
        }
    }
    let mut result = ExitCode::SUCCESS;
    for file in files {
        match et.write_info(Some(file[..].into()), Dest::Overwrite, None) {
            0 => {
                eprintln!("{file}: {}", et.get_value("Error", None));
                result = ExitCode::FAILURE;
            }
            1 => println!("{file}: changed"),
            _ => println!("{file}: nothing to change"),
        }
        let warning = et.get_value("Warning", None);
        if warning.is_defined() {
            eprintln!("{file}: Warning: {warning}");
        }
    }
    result
}

/// Set a new value from "TAG=VALUE", "TAG+=VALUE" or "TAG-=VALUE".
fn set_tag(et: &mut ExifTool, arg: &str) -> Result<(), String> {
    let (name, value) = arg.split_once('=').ok_or("there is no \"=\"")?;
    let mut opts = SetOpts::default();
    let name = match (name.strip_suffix('+'), name.strip_suffix('-')) {
        (Some(name), _) => {
            opts.add_value = 1;
            opts.shift = Some(0); // add to a date
            name
        }
        (_, Some(name)) => {
            opts.del_value = 1;
            opts.shift = Some(0);
            name
        }
        _ => name,
    };
    let value = if value.is_empty() { Value::Undef } else { value.into() };
    match et.set_new_value(name, value, &opts) {
        (_, Some(message)) => Err(message.to_text().into_owned()),
        _ => Ok(()),
    }
}
