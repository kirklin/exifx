// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `HtmlDump.pm`.

crate::subs! { "Image::ExifTool::HtmlDump" =>
}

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
}
