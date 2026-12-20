// SPDX-License-Identifier: GPL-3.0-or-later
//! exifx reads, writes and edits meta information in a wide variety of files. It is
//! a Rust implementation of [ExifTool](https://exiftool.org/) by Phil Harvey, with
//! the same tags, options and output.
//!
//! ```no_run
//! let info = exifx::image_info("photo.jpg");
//! for (tag, val) in &info {
//!     println!("{tag}: {val}");
//! }
//! ```
//!
//! The functions have the names of those of `Image::ExifTool`, so the
//! [documentation of the Perl library](https://exiftool.org/ExifTool.html) applies to this one,
//! too. The names of the tags are listed [here](https://exiftool.org/TagNames/).
//!
//! # Reading
//!
//! [`image_info`] is all that is needed for a file with the default options. An [`ExifTool`]
//! object has options, and it remembers everything about the last file. [`ExifTool::image_info`]
//! reads a file and returns the values of some tags or of all tags. It can be used for many
//! files, one after the other.
//!
//! ```no_run
//! use exifx::ExifTool;
//!
//! let mut et = ExifTool::new();
//! et.set_option("DateFormat", "%Y-%m-%d");
//! for file in ["a.jpg", "b.mov"] {
//!     let info = et.image_info(file, &["CreateDate", "GPS:all"]);
//!     println!("{file}: {}", info.text("CreateDate"));
//! }
//! ```
//!
//! The result is an [`Info`]: values by the names of the tags, in a defined order. Everything
//! that went wrong is there, too: a file that can't be read has the tag "Error".
//!
//! # Values
//!
//! A value is an [`Sv`], which corresponds to a scalar variable in Perl. It has methods to
//! convert it to a string or number, and it may be a list, a structure, or a reference to
//! binary data.
//!
//! ```
//! use exifx::Sv;
//!
//! fn describe(val: &Sv) -> String {
//!     match val {
//!         Sv::Array(_) => format!("a list: {val}"),
//!         Sv::Hash(_) => format!("a structure: {val}"),
//!         Sv::Ref(_) => format!("{} bytes", val.data().len()),
//!         _ => val.to_text(),
//!     }
//! }
//! # assert_eq!(describe(&Sv::list(vec![1.into(), "b".into()])), "a list: 1, b");
//! # assert_eq!(describe(&Sv::bin("xyz")), "3 bytes");
//! ```
//!
//! There are several forms of each value. By default it is the one that is easy to read, such as
//! "1/60", "Rotate 90 CW" or "5.8 MB". The value for calculations is returned for tag names
//! with a "#", or for all tags if the option "PrintConv" is 0. [`ExifTool::get_value`] can
//! return each form after the file was read:
//!
//! ```no_run
//! use exifx::{ExifTool, ValueType};
//!
//! let mut et = ExifTool::new();
//! et.extract_file("photo.jpg", &[]);
//! let time = et.get_value("ExposureTime", None); // "1/60"
//! let seconds = et.get_value("ExposureTime", Some(ValueType::ValueConv)).to_num(); // 0.0166...
//! let (seconds, time) = et.get_both("ExposureTime").unwrap_or_default();
//! ```
//!
//! # Groups and duplicates
//!
//! The same tag may be in several places. Unless the option "Duplicates" is 0, all of them
//! are returned. The others have a number in their key, like "ModifyDate (1)".
//! [`ExifTool::get_group`] tells where a tag is from: family 0 is the general type of
//! information, family 1 the location in the file, and family 2 a category.
//!
//! ```no_run
//! use exifx::ExifTool;
//!
//! let mut et = ExifTool::new();
//! for (key, val) in et.image_info("photo.jpg", &["time:all"]) {
//!     let name = exifx::engine::info::get_tag_name(&key);
//!     println!("{}:{name} = {val}", et.get_group(&key, 1));
//! }
//! ```
//!
//! Options like "Group0" select groups, and [`ExifTool::with_options`] is for options that are
//! needed only once. The names of tags may have groups, too: "EXIF:ModifyDate".
//!
//! # Data in memory and streams
//!
//! Everything that is a [`Source`] can be read: the name of a file, an open
//! [`File`](std::fs::File), or the contents of a file as a vector.
//!
//! ```no_run
//! let gif = b"GIF89a\x01\0\x02\0\x80\0\0\0\0\0\xff\xff\xff;".to_vec();
//! let info = exifx::image_info(gif);
//! assert_eq!(info.text("FileType"), "GIF");
//! ```

/// The examples in the README have to work, too.
#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
struct Readme;

pub mod build_geolocation;
pub mod cli;
pub mod data;
pub mod engine;
pub mod formats;
pub mod perl;
pub mod write;

pub use engine::extract::{image_info, Source};
pub use engine::info::Info;
pub use engine::raf::Raf;
pub use engine::stack::set_stack_size;
pub use engine::value::ValueType;
pub use engine::ExifTool;
pub use perl::{PStr, Sv};

/// Version of ExifTool that this corresponds to.
pub const EXIFTOOL_VERSION: &str = "13.69";

/// Tables of all functions that can be called by their Perl name.
pub(crate) fn all_subs() -> impl Iterator<Item = &'static &'static [engine::registry::SubDef]> {
    const ENGINE: &[&[engine::registry::SubDef]] = &[
        engine::convert::SUBS,
        engine::geolocate::SUBS,
        engine::jpeg::SUBS,
        engine::methods::SUBS,
        engine::raf::SUBS,
        engine::tiff::SUBS,
        perl::modules::SUBS,
        perl::time::SUBS,
        cli::condition::SUBS,
    ];
    [formats::SUBS, write::SUBS, ENGINE].into_iter().flatten()
}
