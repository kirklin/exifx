// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing: setting new values, and rewriting files with them.
//!
//! [`writer`] has the core (`Writer.pl`); the others correspond to the `Write*.pl`
//! file for each format. Functions that write a format whose Perl code is in the
//! same file as the reader are in [`crate::formats`].

pub mod binary;
pub mod canon_raw;
pub mod copy_tags;
pub mod directory;
pub mod exif;
pub mod files;
pub mod fixup;
pub mod image_data;
pub mod info;
mod internal;
pub mod inverse;
pub mod iptc;
pub mod jpeg;
pub(crate) mod methods;
pub mod new_value;
pub mod pdf;
pub mod photoshop;
pub mod png;
pub mod postscript;
pub mod quicktime;
pub mod riff;
pub mod set_value;
pub mod shift;
pub mod state;
pub mod tiff;
pub mod trailers;
pub mod values;
pub mod writer;
pub mod xmp;

/// Functions that can be called by their Perl name.
pub(crate) const SUBS: &[&[crate::engine::registry::SubDef]] = &[
    binary::SUBS,
    canon_raw::SUBS,
    exif::SUBS,
    files::SUBS,
    internal::SUBS,
    iptc::SUBS,
    jpeg::SUBS,
    methods::SUBS,
    pdf::SUBS,
    photoshop::SUBS,
    postscript::SUBS,
    quicktime::SUBS,
    riff::SUBS,
    shift::SUBS,
    tiff::SUBS,
    values::SUBS,
    xmp::SUBS,
];
