// SPDX-License-Identifier: GPL-3.0-or-later
//! exifx reads, writes and edits meta information in a wide variety of files. It is
//! a Rust implementation of [ExifTool](https://exiftool.org/) by Phil Harvey, with
//! the same tags, options and output.
//!
//! ```no_run
//! let info = exifx::image_info("photo.jpg");
//! for (tag, val) in &info {
//!     println!("{tag}: {}", val.to_text());
//! }
//! ```

pub mod cli;
pub mod data;
pub mod engine;
pub mod formats;
pub mod perl;
pub mod write;

pub use engine::extract::image_info;
pub use engine::ExifTool;
pub use perl::{PStr, Sv};

/// Version of ExifTool that this corresponds to.
pub const EXIFTOOL_VERSION: &str = "13.69";

/// Tables of all functions that can be called by their Perl name.
pub(crate) fn all_subs() -> impl Iterator<Item = &'static &'static [engine::registry::SubDef]> {
    const ENGINE: &[&[engine::registry::SubDef]] = &[engine::convert::SUBS, engine::jpeg::SUBS, engine::tiff::SUBS];
    [formats::SUBS, write::SUBS, ENGINE].into_iter().flatten()
}
