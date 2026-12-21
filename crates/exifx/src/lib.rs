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
//!
//! A [`Raf`] reads a file at any position, and also makes this possible for streams such as a
//! network connection ([`Raf::from_reader`]). It keeps what has been read, so the same object can be
//! used to read the file again afterwards.
//!
//! # Writing
//!
//! [`ExifTool::set_new_value`] sets a new value, and [`ExifTool::write_info`] writes all of them to a
//! file. They stay set, so the same changes can be made to many files, until
//! [`ExifTool::clear_new_values`] is called. It isn't necessary to read the file before.
//!
//! ```no_run
//! use exifx::{Dest, ExifTool, SetOpts, Sv};
//!
//! let mut et = ExifTool::new();
//! let opts = SetOpts::default();
//! et.set_new_value("Artist", "Ada Lovelace", &opts); // in the usual place, which is EXIF
//! et.set_new_value("XMP:Creator", "Ada Lovelace", &opts); // in this group
//! et.set_new_value("Orientation", "Rotate 90 CW", &opts);
//! et.set_new_value("Orientation#", 6, &opts); // the same as a number
//! et.set_new_value("Keywords", Sv::list(vec!["sea".into(), "sky".into()]), &opts); // a list
//! et.set_new_value("Comment", Sv::Undef, &opts); // delete this tag
//! et.set_new_value("GPS:all", Sv::Undef, &opts); // delete all tags of this group
//!
//! match et.write_info(Some("a.jpg".into()), "b.jpg".into(), None) {
//!     0 => eprintln!("Error: {}", et.get_value("Error", None)),
//!     1 => println!("written"),
//!     _ => println!("nothing was changed"),
//! }
//! // replace the file itself
//! et.write_info(Some("c.jpg".into()), Dest::Overwrite, None);
//! ```
//!
//! [`ExifTool::edit_data`] and [`ExifTool::edit_file`] change data in memory and open files, and an
//! [`OutFile`] is the destination for everything else.
//!
//! [`SetOpts`] has the options of `SetNewValue`: add an item to a list or remove one, change a tag
//! only if it exists or has a certain value, and shift dates.
//!
//! ```
//! use exifx::{ExifTool, SetOpts};
//!
//! let mut et = ExifTool::new();
//! let add = SetOpts { add_value: 1, ..SetOpts::default() };
//! et.set_new_value("Keywords", "snow", &add);
//! let remove = SetOpts { del_value: 1, ..SetOpts::default() };
//! et.set_new_value("Keywords", "sea", &remove);
//! // two and a half hours earlier
//! let back = SetOpts { shift: Some(-1), ..SetOpts::default() };
//! et.set_new_value("DateTimeOriginal", "2:30", &back);
//! // replace the title only if it is "Untitled"
//! et.set_new_value("Title", "Untitled", &remove);
//! et.set_new_value("Title", "Winter", &SetOpts::default());
//! // the result is the number of tags, and a message if something is wrong
//! let (count, message) = et.set_new_value("Orientation", "sideways", &SetOpts::default());
//! assert_eq!(count, 0);
//! assert_eq!(message.unwrap(), "Can't convert IFD0:Orientation (not in PrintConv)");
//! ```
//!
//! Tags that are only written if their name is given explicitly ("unsafe") need `protected: 1` in some
//! cases, such as FileModifyDate and FileName. Structures of XMP are an [`Sv::Hash`], or a string like
//! "{Mode=on,Fired=true}".
//!
//! # Copying tags
//!
//! [`ExifTool::set_new_values_from_file`] sets new values from the tags of another file. Without a
//! list of tags it copies all of them to the usual groups, and "all:all" keeps their groups. The
//! [arguments](SetArg) may have other names for the tags, and make a value from several ones:
//!
//! ```no_run
//! use exifx::{Dest, ExifTool};
//!
//! let mut et = ExifTool::new();
//! let tags = ["EXIF:all", "-Orientation", "XMP:Title<$Make $Model", "Subject+<Keywords", "FileModifyDate<CreateDate"];
//! let info = et.set_new_values_from_file("a.nef", &tags.map(Into::into));
//! println!("{} tags have been read", info.len());
//! et.write_info(Some("a.jpg".into()), Dest::Overwrite, None);
//! ```
//!
//! [`ExifTool::set_new_values_from`] copies from an object that has read a file already.
//! (An object can't copy from itself, because it can't be borrowed twice. Use a second one.)
//! [`ExifTool::save_new_values`] and [`ExifTool::restore_new_values`] are useful if some values are the
//! same for all files.
//!
//! # Names and dates of files
//!
//! The tags FileName, Directory, FileModifyDate, FilePermissions, HardLink and some others are
//! about the file itself. [`ExifTool::write_info`] changes them, too, and
//! [`ExifTool::set_file_name`], [`ExifTool::set_file_modify_date`] and
//! [`ExifTool::set_system_tags`] do this without reading the file.
//!
//! # Options
//!
//! [`Options`](engine::options::Options) lists all options with their values.
//! [`ExifTool::set_option`] changes them, and [`ExifTool::clear_options`] restores the defaults.
//!
//! # Errors and warnings
//!
//! No function panics because of a file that is damaged. Messages about a file are the values of the
//! tags "Error" and "Warning", and each is returned once, in the order in which they were found:
//!
//! ```
//! use exifx::ExifTool;
//!
//! let mut et = ExifTool::new();
//! et.extract_file(b"\xff\xd8\xff\xe1\0\x10Exif\0\0MM\0*\0\0\0\x08\xff\xd9".to_vec(), &[]);
//! for (_, message) in &et.get_info_for(&["Error", "Warning"]) {
//!     println!("{message}");
//! }
//! ```
//!
//! Warnings of Perl, for example about code in a configuration file, are printed to the standard error
//! output. [`collect_warnings`](perl::collect_warnings) returns them instead.
//!
//! # Configuration files
//!
//! ExifTool reads the file `.ExifTool_config` of the user when the library is loaded. A program that uses
//! exifx has to ask for this: [`cli::load_config`] without names finds the file in the same places
//! (`EXIFTOOL_HOME`, the home directory and the directory of the program). [`load`](engine::config::load)
//! reads a certain file, and [`run`](engine::config::run) runs a text. It may define tags, shortcuts, types
//! of files and default options, as in ExifTool:
//!
//! ```
//! let mut et = exifx::ExifTool::new();
//! let config = br#"%Image::ExifTool::UserDefined = (
//!     'Image::ExifTool::Composite' => {
//!         Center => { Require => { 0 => 'ImageWidth', 1 => 'ImageHeight' }, ValueConv => '$val[0] / 2 . "," . $val[1] / 2' },
//!     },
//! );"#;
//! exifx::engine::config::run(&mut et, "my.config", config).unwrap();
//! let gif = b"GIF89a\x01\0\x02\0\x80\0\0\0\0\0\xff\xff\xff;".to_vec();
//! assert_eq!(et.image_info(gif, &["Center"]).text("Center"), "0.5,1");
//! ```
//!
//! # Several threads
//!
//! An [`ExifTool`] object belongs to its thread. Each thread that needs one makes its own, and
//! has its own definitions of tags: a configuration file must be loaded in each of them, and the option
//! "UserParam" and some others that ExifTool has only once for all objects are separate. Threads
//! that read files with many nested structures need a stack of a few megabytes, see
//! [`set_stack_size`].
//!
//! # The functions of the Perl library
//!
//! | ExifTool | exifx |
//! |---|---|
//! | `new` | [`ExifTool::new`] |
//! | `ImageInfo` | [`image_info`], [`ExifTool::image_info`], [`ExifTool::image_info_list`] (with a list of keys) |
//! | `Options` | [`ExifTool::option`], [`ExifTool::set_option`]; [`ExifTool::with_options`] for a hash of options in the arguments |
//! | `ClearOptions` | [`ExifTool::clear_options`] |
//! | `ExtractInfo` | [`ExifTool::extract_file`] |
//! | `GetInfo` | [`ExifTool::get_info`], [`ExifTool::get_info_for`]; [`ExifTool::get_info_list`] and [`ExifTool::get_info_list_for`] with a list of keys |
//! | `CombineInfo` | [`ExifTool::combine_info`] |
//! | `GetTagList`, `GetFoundTags`, `GetRequestedTags` | [`ExifTool::get_tag_list`], [`ExifTool::get_found_tags`], [`ExifTool::get_requested_tags`] |
//! | `GetValue` | [`ExifTool::get_value`], [`ExifTool::get_both`] for the type "Both" |
//! | `SetNewValue` | [`ExifTool::set_new_value`]; [`ExifTool::clear_new_values`] without arguments |
//! | `GetNewValue` | [`ExifTool::get_new_values`] |
//! | `SetNewValuesFromFile` | [`ExifTool::set_new_values_from_file`], [`ExifTool::set_new_values_from`] |
//! | `CountNewValues` | [`ExifTool::count_new_values`] |
//! | `SaveNewValues`, `RestoreNewValues` | [`ExifTool::save_new_values`], [`ExifTool::restore_new_values`] |
//! | `WriteInfo` | [`ExifTool::write_info`]; [`ExifTool::edit_data`] and [`ExifTool::edit_file`] without a destination |
//! | `SetAlternateFile` | [`ExifTool::set_alternate_file`] |
//! | `SetFileModifyDate`, `SetFileName` | [`ExifTool::set_file_modify_date`], [`ExifTool::set_file_name`] |
//! | `SetNewGroups`, `GetNewGroups` | [`ExifTool::set_new_groups`], [`ExifTool::get_new_groups`] |
//! | `GetTagID`, `GetDescription` | [`ExifTool::get_tag_id`], [`ExifTool::get_description`] |
//! | `GetGroup` | [`ExifTool::get_group`], [`ExifTool::get_group_spec`] for "3:1:2", [`ExifTool::get_all_groups_of`] in list context |
//! | `GetGroups` | [`ExifTool::get_groups`] |
//! | `BuildCompositeTags` | [`ExifTool::build_composite_tags`] |
//! | `AvailableOptions` | [`available_options`](engine::options::available_options) |
//! | `GetTagName` | [`get_tag_name`](engine::info::get_tag_name) |
//! | `GetShortcuts` | [`shortcuts::names`](engine::shortcuts::names) |
//! | `GetAllTags`, `GetWritableTags` | [`get_all_tags`](engine::lists::get_all_tags), [`get_writable_tags`](engine::lists::get_writable_tags) |
//! | `GetAllGroups`, `GetDeleteGroups` | [`get_all_groups`](engine::lists::get_all_groups), [`get_delete_groups`](engine::lists::get_delete_groups) |
//! | `GetFileType` | [`get_file_type`](engine::filetype::get_file_type), [`get_file_types`](engine::filetype::get_file_types) in list context, [`get_file_description`](engine::filetype::get_file_description), [`supported_extensions`](engine::filetype::supported_extensions) without a name |
//! | `CanWrite`, `CanCreate` | [`can_write`](engine::filetype::can_write), [`can_create`](engine::filetype::can_create) |
//! | `AddUserDefinedTags` | [`add_user_defined_tags`](engine::lookup::add_user_defined_tags) |
//! | `OrderedKeys` | [`ordered_keys`](engine::value::ordered_keys) |
//!
//! The example programs in `crates/exifx/examples` show how to use many of them: `list_tags`,
//! `groups`, `set_tags`, `copy_tags`, `rename`, `own_tags` and `tag_lists`.

// (the documentation of a module is also for those who change it, and names its private parts)
#![allow(rustdoc::private_intra_doc_links)]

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
pub use engine::out::OutFile;
pub use engine::raf::Raf;
pub use engine::stack::set_stack_size;
pub use engine::value::ValueType;
pub use engine::ExifTool;
pub use perl::{PStr, Sv};
pub use write::writer::{Dest, SetArg, SetOpts};

/// Version of ExifTool that this corresponds to.
pub const EXIFTOOL_VERSION: &str = "13.69";

/// Tables of all functions that can be called by their Perl name.
pub(crate) fn all_subs() -> impl Iterator<Item = &'static &'static [engine::registry::SubDef]> {
    const ENGINE: &[&[engine::registry::SubDef]] = &[
        engine::charset::SUBS,
        engine::convert::SUBS,
        engine::geolocate::SUBS,
        engine::jpeg::SUBS,
        engine::methods::SUBS,
        engine::raf::SUBS,
        engine::tiff::SUBS,
        perl::file_names::FILE_BASENAME,
        perl::file_names::FILE_SPEC,
        perl::modules::SUBS,
        perl::time::SUBS,
        cli::condition::SUBS,
    ];
    [formats::SUBS, write::SUBS, ENGINE].into_iter().flatten()
}
