// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading a file: from the arguments of `ImageInfo` to the finished set of tags.

use super::info::Info;
use super::raf::Raf;
use super::{EtHandle, ExifTool};
use crate::perl::{PStr, Sv};

/// Source of the information to extract.
#[derive(Clone)]
pub enum Source {
    /// Name of a file ("-" for standard input, "cmd |" to read from a command).
    File(PStr),
    Raf(Raf),
}

impl From<&str> for Source {
    fn from(s: &str) -> Source {
        Source::File(s.into())
    }
}
impl From<PStr> for Source {
    fn from(s: PStr) -> Source {
        Source::File(s)
    }
}
impl From<&PStr> for Source {
    fn from(s: &PStr) -> Source {
        Source::File(s.clone())
    }
}
impl From<Raf> for Source {
    fn from(r: Raf) -> Source {
        Source::Raf(r)
    }
}

/// `ImageInfo($file)`: all information from a file.
pub fn image_info(src: impl Into<Source>) -> Info {
    ExifTool::new().image_info(src, &[])
}

impl ExifTool {
    /// `$self->ImageInfo($file, @tags)`: read a file and return the values of the
    /// requested tags (all if none are given). Tags may have groups, wildcards, a
    /// leading "-" to exclude them, or a trailing "#" for unconverted values.
    ///
    /// @perl Image::ExifTool::ImageInfo
    pub fn image_info(&mut self, src: impl Into<Source>, tags: &[&str]) -> Info {
        let saved = self.options.clone();
        self.set_source(src.into());
        self.parse_tag_args(tags);
        self.extract_info();
        let info = self.get_info();
        self.options = saved;
        info
    }

    fn set_source(&mut self, src: Source) {
        self.filename = None;
        self.raf = None;
        match src {
            Source::File(f) => self.filename = Some(f),
            Source::Raf(r) => self.raf = Some(r),
        }
    }

    /// The part of `ParseArguments` that handles tag names: sets the requested and
    /// excluded tags.
    ///
    /// @perl Image::ExifTool::ParseArguments
    pub fn parse_tag_args<T: AsRef<[u8]>>(&mut self, tags: &[T]) {
        let _ = tags; // TODO(port)
    }

    /// `$self->ExtractInfo()`: extract information from the current file. Returns
    /// false if the file couldn't be read or wasn't recognized.
    ///
    /// @perl Image::ExifTool::ExtractInfo
    pub fn extract_info(&mut self) -> bool {
        false // TODO(port)
    }

    /// `$self->ExtractInfo($raf, { ReEntry => 1 })`: process an embedded file with the
    /// state of the current one.
    pub fn extract_embedded(&mut self, raf: Raf) -> bool {
        let _ = raf;
        false // TODO(port)
    }

    /// `$self->DoneExtract()`: finish after reading: Composite tags, alternate files.
    ///
    /// @perl Image::ExifTool::DoneExtract
    pub fn done_extract(&mut self) {
        // TODO(port)
    }

    /// `$self->CopyAltInfo($group8, $tags)`: copy tags from an alternate file. The keys
    /// are changed to those used in this object.
    ///
    /// @perl Image::ExifTool::CopyAltInfo
    pub fn copy_alt_info(&mut self, g8: &PStr, tags: &mut Vec<PStr>) {
        let _ = (g8, tags); // TODO(port)
    }

    /// `$self->AddCleanup($sub)`: function to call before returning from ExtractInfo.
    pub fn add_cleanup(&mut self, f: fn(&mut ExifTool)) {
        let _ = f; // TODO(port)
    }

    /// `$self->ExtractBinary($offset, $length, $tag)`: read binary data from the file,
    /// or return a description of it if the tag wasn't requested. `None` on error.
    ///
    /// @perl Image::ExifTool::ExtractBinary
    pub fn extract_binary(&mut self, offset: i64, length: i64, tag: Option<&str>) -> Option<PStr> {
        let mut is_preview = false;
        if let Some(tag) = tag.filter(|t| !t.is_empty()) {
            if tag == "PreviewImage" {
                // save PreviewImage start/length in case we want to dump trailer
                self.set("PreviewImageStart", offset);
                self.set("PreviewImageLength", length);
                is_preview = true;
            }
            let lc = tag.to_ascii_lowercase();
            if (!self.options.binary.truthy() || self.excl_tag_lookup.contains(lc.as_bytes()))
                && !self.options.verbose.truthy()
                && !self.options.validate.truthy()
                && !self.req_tag_lookup.contains(lc.as_bytes())
            {
                return Some(format!("Binary data {length} bytes").into());
            }
        }
        let raf = self.raf();
        if raf.seek(offset, 0) {
            if let Some(d) = raf.read_exact(length) {
                return Some(d);
            }
        }
        if is_preview && !self.flag("BuildingComposite") {
            self.set("PreviewError", 1);
        } else {
            let tag = tag.filter(|t| !t.is_empty()).unwrap_or("binary data");
            self.warn_minor(format!("Error reading {tag} from file"), i64::from(is_preview));
        }
        None
    }

    /// The object for an alternate file ("File1"), if there is one.
    pub fn alt(&self, g8: &str) -> Option<EtHandle> {
        self.alt_exiftool.get(g8.as_bytes()).cloned()
    }

    /// `$$self{REQ_TAG_LOOKUP}{lc $tag}`: was this tag requested by name?
    pub fn is_requested(&self, tag: &str) -> bool {
        self.req_tag_lookup.contains(tag.to_ascii_lowercase().as_bytes())
    }

    /// Value of a tag that was stored ([`Sv::Undef`] if it doesn't exist).
    pub fn raw_value(&self, key: impl AsRef<[u8]>) -> Sv {
        self.value.get(key.as_ref()).cloned().unwrap_or_default()
    }
}
