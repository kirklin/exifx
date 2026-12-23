//! Lists of what is known: options, groups, tags and types of files.
//!
//! ```text
//! cargo run --example tag_lists -- options
//! cargo run --example tag_lists -- groups 1
//! cargo run --example tag_lists -- tags EXIF:Author
//! cargo run --example tag_lists -- writable XMP-dc
//! cargo run --example tag_lists -- types
//! cargo run --example tag_lists -- type photo.nef
//! ```

use exifx::engine::filetype::{can_create, can_write, get_file_description, get_file_types, supported_extensions};
use exifx::engine::lists::{get_all_groups, get_all_tags, get_delete_groups, get_writable_tags};
use exifx::engine::options::available_options;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = args.get(1).map(String::as_bytes);
    match args.first().map_or("", String::as_str) {
        "options" => {
            for o in available_options() {
                println!("{:<20} {} ({})", o.name, o.description, o.default);
            }
        }
        "groups" => print(get_all_groups(args.get(1).map_or("0", String::as_str), false)),
        "deletable" => print(get_delete_groups()),
        "tags" => print(get_all_tags(arg)),
        "writable" => print(get_writable_tags(arg)),
        "shortcuts" => print(exifx::engine::shortcuts::names()),
        "types" => print(supported_extensions(false)),
        "type" => {
            let file = arg.unwrap_or_default();
            println!("Description: {}", get_file_description(file));
            println!("Based on: {}", join(get_file_types(file, false), ", "));
            println!("Writable: {}", can_write(file) == Some(true));
            println!("Can be created: {}", can_create(file) == Some(true));
        }
        _ => eprintln!("Usage: tag_lists options|groups|deletable|tags|writable|shortcuts|types|type [NAME]"),
    }
}

fn print(names: impl IntoIterator<Item = impl ToString>) {
    names.into_iter().for_each(|name| println!("{}", name.to_string()));
}

fn join(names: &[impl ToString], separator: &str) -> String {
    names.iter().map(ToString::to_string).collect::<Vec<_>>().join(separator)
}
