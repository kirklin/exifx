// SPDX-License-Identifier: GPL-3.0-or-later
// (being ported by "geo")
//! Port of `Plot.pm`.

use crate::engine::info::Info;
use crate::engine::out::OutFile;
use crate::perl::{PStr, Sv};

crate::subs! { "Image::ExifTool::Plot" =>
}

/// A plot of the values of tags.
#[derive(Default)]
pub struct Plot {
    /// Why the plot couldn't be drawn.
    pub error: Option<&'static str>,
    /// A problem that didn't prevent this.
    pub warning: Option<&'static str>,
    /// Sub-document number of the tags in the information for [`Plot::add_points`].
    pub doc_num: rustc_hash::FxHashMap<PStr, i64>,
    /// Plot tags of sub-documents too (ExtractEmbedded option).
    pub extract_embedded: bool,
}

impl Plot {
    /// `$plot->Settings($str)`: set the options given as "NAME=VALUE,...".
    ///
    /// @perl Image::ExifTool::Plot::Settings
    pub fn settings(&mut self, options: &Sv) {
        let _ = options; // TODO(port)
    }

    /// `$plot->AddPoints($info, \@tags)`: add the values of the tags of one file.
    ///
    /// @perl Image::ExifTool::Plot::AddPoints
    pub fn add_points(&mut self, info: &Info, tags: &[PStr]) {
        let _ = (info, tags); // TODO(port)
    }

    /// `$plot->Draw($fp)`: write the SVG file.
    ///
    /// @perl Image::ExifTool::Plot::Draw
    pub fn draw(&mut self, out: &OutFile) {
        let _ = out; // TODO(port)
    }
}
