// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `HtmlDump.pm`.

crate::subs! { "Image::ExifTool::HtmlDump" =>
}

use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::ExifTool;
use crate::perl::PStr;

/// `$$self{HTML_DUMP}`: blocks of the file with their descriptions.
#[derive(Default)]
pub struct HtmlDump {}

impl HtmlDump {
    /// `$dump->Add($start, $size, $msg, $tip, $flags, $ifd)`
    ///
    /// @perl Image::ExifTool::HtmlDump::Add
    pub fn add(&mut self, start: i64, size: i64, msg: &str, tip: Option<&str>, flags: i64, ifd: Option<&str>) {
        let _ = (start, size, msg, tip, flags, ifd); // TODO(port)
    }

    /// `$dump->FinishTiffDump($et, $size)`: add the image data to the dump of a TIFF
    /// file. `size` is the length of the file.
    ///
    /// @perl Image::ExifTool::HtmlDump::FinishTiffDump
    pub fn finish_tiff_dump(&mut self, et: &mut ExifTool, size: i64) {
        let _ = (et, size); // TODO(port)
    }

    /// `$dump->Print($raf, $dataPt, $dataPos, $outfile, $level, $title)`: write the page.
    /// `data` is a part of the file that is in memory, and `pos` its position. The error is
    /// what couldn't be read (`$$dump{ERROR}`).
    ///
    /// @perl Image::ExifTool::HtmlDump::Print
    pub fn print(
        &mut self,
        raf: &Raf,
        data: Option<PStr>,
        pos: i64,
        out: &OutFile,
        level: i64,
        title: &PStr,
    ) -> Result<bool, PStr> {
        let _ = (raf, data, pos, out, level, title);
        Ok(false) // TODO(port)
    }
}
