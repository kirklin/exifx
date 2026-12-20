// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing the information that follows the end of a file.

use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::ExifTool;
use crate::formats::canon_vrd::wrap_dr4;
use crate::perl::{PStr, Sv};

impl ExifTool {
    /// `$self->WriteTrailerBuffer($trailInfo, $outfile)`: write the trailers which
    /// [`ExifTool::process_trailers`] has collected. False if there was a write error.
    ///
    /// @perl Image::ExifTool::WriteTrailerBuffer
    pub fn write_trailer_buffer(&mut self, trailer: &DirInfo, out: &OutFile) -> bool {
        if self.w.deletes("Trailer") {
            self.vprint(0, format!("  Deleting trailer ({} bytes)\n", trailer.offset.unwrap_or(0)));
            self.w.changed += 1;
            return true;
        }
        let pos = out.tell();
        let Some(data) = &trailer.out_file else { return true };
        // apply fixup if necessary (AFCP requires this)
        if let Some(fixup) = &trailer.fixup {
            if pos > 0 {
                // shift offsets to final AFCP location and write it out
                fixup.add_shift(pos);
                data.with_mem(|d| fixup.apply(d));
            } else {
                self.error_minor("Can't get file position for trailer offset fixup", true);
            }
        }
        out.write(data.data())
    }

    /// `$self->AddNewTrailers($trailPt, @types)`: add trailers that are written as a block to
    /// some data ("CanonVRD", "CanonDR4"; all if no types are given). `None` if there is
    /// nothing to write.
    ///
    /// @perl Image::ExifTool::AddNewTrailers
    pub fn add_new_trailers(&mut self, data: Option<PStr>, types: &[&str]) -> Option<PStr> {
        let mut data = data;
        // add all possible trailers if none specified (currently only CanonVRD)
        let types = if types.is_empty() { &["CanonVRD", "CanonDR4"] } else { types };
        for &name in types {
            // add trailers as a block (if not done already)
            let done = if name == "CanonDR4" { "DidCanonDR4" } else { "DidCanonVRD" };
            if !self.has_new_extra(name) || self.flag(done) {
                continue;
            }
            let Some(val) = self.get_new_extra(name).0.filter(Sv::truthy) else { continue };
            let mut val = val.data();
            // DR4 record must be wrapped in VRD trailer package
            if name == "CanonDR4" {
                if self.flag("DidCanonVRD") {
                    continue; // (only allow one VRD trailer)
                }
                crate::engine::table::require("Image::ExifTool::CanonVRD");
                val = wrap_dr4(&val);
                self.set("DidCanonVRD", 1);
            }
            let verb = if data.is_some() { "Writing" } else { "Adding" };
            self.vprint(0, format!("  {verb} {name} as a block\n"));
            data = Some(match data {
                Some(d) => [&d[..], &val[..]].concat().into(),
                None => val,
            });
            self.set(done, 1);
            self.w.changed += 1;
        }
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write::fixup::Fixup;

    #[test]
    fn trailer_with_offsets() {
        let mut et = ExifTool::new();
        let data = OutFile::mem();
        data.write([0, 0, 0, 5, b'x']);
        let fixup = Fixup::new();
        fixup.add(0);
        let mut trailer = DirInfo { out_file: Some(data), fixup: Some(fixup), ..DirInfo::default() };
        let out = OutFile::mem();
        out.write("1234567");
        assert!(et.write_trailer_buffer(&trailer, &out));
        assert_eq!(out.data(), b"1234567\0\0\0\x0cx"[..]);
        // the offsets can't be corrected if nothing has been written
        assert!(et.write_trailer_buffer(&trailer, &OutFile::mem()));
        assert_eq!(et.raw_value("Error").to_text(), "[minor] Can't get file position for trailer offset fixup");
        // delete it
        trailer.offset = Some(5);
        et.w.del_group.insert("Trailer".into(), 1);
        assert!(et.write_trailer_buffer(&trailer, &out));
        assert_eq!((out.tell(), et.w.changed), (12, 1));
    }
}
