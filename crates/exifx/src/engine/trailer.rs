// SPDX-License-Identifier: GPL-3.0-or-later
//! Trailers: information added after the end of a file.

use super::binary::{byte_order, set_order};
use super::dirinfo::DirInfo;
use super::out::OutFile;
use super::raf::Raf;
use super::verbose::{hex_dump, DumpOpts};
use super::ExifTool;
use crate::perl::{PStr, Sv};
use crate::rx;
use std::collections::BTreeMap;

/// Subroutine that processes a type of trailer. Some are in a module with another name.
fn trailer_proc(name: &str) -> String {
    let module = match name {
        "Insta360" => "QuickTime",
        "NikonApp" => "Nikon",
        "Vivo" | "OnePlus" | "Google" => "Trailer",
        _ => name,
    };
    super::table::require(match name {
        "Insta360" => "Image/ExifTool/QuickTimeStream.pl",
        _ => module,
    });
    format!("Image::ExifTool::{module}::Process{name}")
}

impl ExifTool {
    /// `$self->IdentifyTrailer($raf, $offset)`: identify the trailer that ends at a
    /// distance from the end of the file. The file position doesn't change.
    ///
    /// @perl Image::ExifTool::IdentifyTrailer
    pub fn identify_trailer(&mut self, raf: &Raf, offset: i64) -> Option<DirInfo> {
        let pos = raf.tell();
        let name = self.trailer_name(raf, offset);
        raf.seek(pos, 0); // restore original file position
        let mut dir = DirInfo::from_raf(raf);
        dir.dir_name = Some(name?.into());
        Some(dir)
    }

    fn trailer_name(&self, raf: &Raf, offset: i64) -> Option<&'static str> {
        if !raf.seek(-offset, 2) || raf.tell() <= 0 {
            return None;
        }
        // read up to 64 bytes before specified offset from end of file
        let len = raf.tell().min(64);
        raf.seek(-len, 1);
        let buff = raf.read_exact(len)?;
        let found = |re: &crate::perl::Regex| re.is_match(&buff);
        Some(if found(rx!(r"AXS(!|\*).{8}$"; "s")) {
            "AFCP"
        } else if found(rx!(r"\xa1\xb2\xc3\xd4$")) {
            "FotoStation"
        } else if found(rx!(r"cbipcbbl$")) {
            "PhotoMechanic"
        } else if found(rx!(r"^CANON OPTIONAL DATA\0")) {
            "CanonVRD"
        } else if found(rx!(r"~\0\x04\0zmie~\0\0\x06.{4}[\x10\x18]\x04$"; "s"))
            || found(rx!(r"~\0\x04\0zmie~\0\0\x0a.{8}[\x10\x18]\x08$"; "s"))
        {
            "MIE"
        } else if found(rx!(r"\0\0(QDIOBS|SEFT)$")) {
            "Samsung"
        } else if found(rx!(r"8db42d694ccc418790edff439fe026bf$"; "s")) {
            "Insta360"
        } else if found(rx!(r"\0{6}/NIKON APP$")) {
            "NikonApp"
        } else if found(rx!(r"\xff{4}\x1b\*9HWfu\x84\x93\xa2\xb1$")) {
            "Vivo"
        } else if found(rx!(r"jxrs...\0$"; "s")) {
            "OnePlus"
        } else if self.flag("ProcessGoogleTrailer") {
            // check for Google trailer information if specific XMP tags exist
            "Google"
        } else {
            return None;
        })
    }

    /// `$self->ProcessTrailers($dirInfo)`: read or rewrite trailer information (including
    /// multiple trailers). `dir` has `raf`, `dir_name`, and `out_file` (in memory) for
    /// writing. Trailers are searched from the current position in the file if the
    /// "ScanForTrailer" entry is set (it is just after the EOI marker of a JPEG image).
    ///
    /// Returns 1 if the trailer was processed or couldn't be processed (or written OK), 0 if
    /// it was recognized but offsets need fixing (or there was a write error). The entries
    /// `dir_name`, `dir_len`, `data_pos`, `offset`, `fixup` and `out_file` are updated. The
    /// file position and byte order don't change.
    ///
    /// The functions that process a trailer get these entries:
    ///
    /// - `dir_name`: name of this trailer
    /// - `offset`: distance from the end of this trailer to the end of the file
    /// - `out_file`: empty output buffer when writing
    /// - "Trailer": flag set so they know that they are processing a trailer
    /// - "ScanForTrailer": set if they should now scan for the start of the trailer. For JPEG
    ///   images the "TrailerStart" member is also set, but for TIFF images it is only set when
    ///   writing, so they should scan from the current file position when reading.
    ///
    /// They return 1 for success (when writing, they updated `out_file` with the trailer to
    /// write, or left it empty to delete it), 0 if there was an error, and -1 if they must
    /// scan from TrailerStart since the length can't be determined (they are called again
    /// when it is known), or when writing if the trailer is to be copied or deleted as it
    /// is. They set `data_pos` (start of the trailer), `dir_len` (its length: more trailers
    /// are only processed if this is set) and `fixup` (for pointers that need adjusting).
    ///
    /// @perl Image::ExifTool::ProcessTrailers
    pub fn process_trailers(&mut self, dir: &mut DirInfo) -> i64 {
        let Some(raf) = dir.raf.clone() else { return 0 };
        let outfile = dir.out_file.clone();
        let mut offset = dir.offset.unwrap_or(0);
        let mut fixup = dir.fixup.clone();
        let pos = raf.tell();
        let order = byte_order();
        let mut success = 1;

        // get position of end of file
        raf.seek(0, 2);
        self.set("FileEnd", raf.tell());

        // loop through all trailers
        loop {
            raf.seek(pos, 0);
            let name = dir.name();
            let proc = trailer_proc(&name.to_text());
            let mut buffer = None;
            if let Some(out) = &outfile {
                // write to local buffer so we can add trailer in proper order later
                if !out.data().is_empty() {
                    let b = OutFile::mem();
                    buffer = Some(b.clone());
                    dir.out_file = Some(b);
                }
                // must generate new fixup if necessary so we can shift
                // the old fixup separately after we prepend this trailer
                dir.fixup = None;
            }
            dir.dir_len = None; // reset trailer length
            dir.offset = Some(offset); // set offset from end of file
            dir.set("Trailer", 1); // set Trailer flag in case proc cares
            // add trailer and DirName to SubDirectory PATH
            self.path.extend(["Trailer".into(), name.clone()]);
            // read or write this trailer
            let mut result = self.call_process_sub(&proc, dir);
            // restore PATH (pop last 2 items)
            self.path.truncate(self.path.len().saturating_sub(2));

            let data_pos = dir.data_pos.unwrap_or(0);
            let dir_len = dir.dir_len.unwrap_or(0);
            if let Some(out) = &outfile {
                if result < 0 {
                    // copy or delete the trailer ourself
                    result = self.copy_trailer(&raf, dir, offset);
                }
                if result <= 0 {
                    if self.error_minor(format!("Error rewriting {name} trailer"), true) {
                        success = 0;
                    }
                    break;
                }
                if let Some(b) = buffer.map(|b| b.take()).filter(|b| !b.is_empty()) {
                    // write trailers to OutFile in original order
                    out.with_mem(|o| o.splice(0..0, b.iter().copied()).count());
                    // must adjust old fixup start if it exists
                    if let Some(f) = &fixup {
                        f.add_start(b.len() as i64);
                    }
                }
                if let Some(new) = &dir.fixup {
                    if let Some(old) = fixup {
                        // add fixup for subsequent trailers to the fixup for this trailer
                        // (but first we must adjust for the new start position)
                        old.add_shift(new.start.get());
                        old.add_start(-new.start.get());
                        new.add_fixup(&old);
                    }
                    fixup = Some(new.clone()); // save fixup
                }
            } else if result < 0 {
                // can't continue if we must scan for this trailer
                success = 0;
                break;
            }
            if result <= 0 || dir_len == 0 {
                break;
            }
            offset += dir_len;
            let start = self.int("TrailerStart");
            if data_pos != 0 && start != 0 && data_pos <= start {
                break;
            }
            // look for next trailer
            dir.dir_name = match self.identify_trailer(&raf, offset) {
                Some(next) => next.dir_name,
                // process Google trailer after all others if necessary and not done already
                None if self.flag("ProcessGoogleTrailer") => Some("Google".into()),
                None => break,
            };
        }
        set_order(order); // restore original byte order
        raf.seek(pos, 0); // restore original file position
        dir.out_file = outfile; // restore original outfile
        dir.offset = Some(offset); // return offset from EOF to start of first trailer
        dir.fixup = fixup; // return fixup information
        success
    }

    /// The part of `ProcessTrailers` that copies or deletes a trailer as it is. Returns 0 if
    /// that isn't possible.
    fn copy_trailer(&mut self, raf: &Raf, dir: &DirInfo, offset: i64) -> i64 {
        let name = dir.name();
        let mut data_pos = dir.data_pos.unwrap_or(0);
        let mut dir_len = dir.dir_len.unwrap_or(0);
        let start = self.int("TrailerStart");
        if start != 0 {
            if data_pos == 0 {
                data_pos = start;
            }
            if dir_len == 0 {
                dir_len = self.int("FileEnd") - offset - data_pos;
            }
        }
        let deleting = |g: &[u8]| self.w.del_group.get(g).is_some_and(|n| *n != 0);
        if deleting(b"Trailer") || deleting(&name) {
            let bytes = if dir_len != 0 { format!(" ({dir_len} bytes)") } else { String::new() };
            self.vprint(0, format!("Deleting {name} trailer{bytes}\n"));
            self.w.changed += 1;
            return 1;
        }
        if data_pos == 0 || dir_len == 0 {
            return 0;
        }
        self.vprint(0, format!("Copying {name} trailer ({dir_len} bytes)\n"));
        let Some(out) = dir.out_file.as_ref().filter(|_| raf.seek(data_pos, 0)) else { return 0 };
        let data = raf.read(dir_len);
        // (this replaces what the procedure has written before it failed)
        out.with_mem(|o| *o = data.to_vec());
        i64::from(data.len() as i64 == dir_len)
    }

    /// `$self->DumpTrailer($dirInfo)`: show a trailer in verbose output or in the HTML
    /// dump. `dir` has `raf`, `dir_name`, `data_pos` (the current position by default) and
    /// `dir_len` (up to the end of the file by default). The file position doesn't change.
    ///
    /// @perl Image::ExifTool::DumpTrailer
    pub fn dump_trailer(&mut self, dir: &DirInfo) {
        let Some(raf) = &dir.raf else { return };
        let current = raf.tell();
        if self.dump_trailer_data(raf, dir, dir.data_pos.unwrap_or(current)).is_some() {
            raf.seek(current, 0);
        }
    }

    /// Returns `None` if there was an error (then the position isn't restored).
    fn dump_trailer_data(&mut self, raf: &Raf, dir: &DirInfo, pos: i64) -> Option<()> {
        let name = dir.dir_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "Unknown".into());
        let mut size = dir.dir_len.unwrap_or(0);
        // get full trailer size if not specified
        if size == 0 {
            raf.seek(0, 2);
            size = raf.tell() - pos;
            if size == 0 {
                return Some(());
            }
        }
        if !raf.seek(pos, 0) {
            return Some(());
        }
        if self.is_dump() {
            let num = raf.read(size).len() as i64;
            if num == 0 {
                return None;
            }
            let desc = if name == "Unknown" { "[Unknown trailer]".into() } else { format!("{name} trailer") };
            self.hdump(pos, num, &desc, None, 0x08, None);
            return Some(());
        }
        let verbose = self.verbose();
        let out = self.options.text_out.clone();
        let indent = self.indent.clone();
        out.write(format!("{indent}{name} trailer ({size} bytes at offset 0x{pos:04x}):\n"));
        if verbose <= 2 {
            return Some(());
        }
        // limit size if not very verbose
        let num = match verbose {
            3 => size.min(96),
            4 => size.min(512),
            _ => size,
        };
        let mut buff = raf.read_exact(num)?;
        // read the end of the trailer too if not done already
        let mut end = None;
        if size > 2 * num {
            raf.seek(pos + size - num, 0);
            end = Some(raf.read(num));
        } else if size > num {
            raf.seek(pos + num, 0);
            buff = [&buff[..], &raf.read(size - num)].concat().into();
        }
        let dump = |data: &PStr, addr: i64| {
            hex_dump(data, &DumpOpts { addr: Some(addr), prefix: indent.clone(), ..DumpOpts::default() }, &out);
        };
        dump(&buff, pos);
        if let Some(end) = end {
            out.write(format!("{indent}    [snip {} bytes]\n", size - num * 2));
            dump(&end, pos + size - num);
        }
        Some(())
    }

    /// `$self->DumpUnknownTrailer($dirInfo)`: dump the data after the image, which may have
    /// previews and MPF images. `dir` has `raf`, `data_pos` and `dir_len`.
    ///
    /// @perl Image::ExifTool::DumpUnknownTrailer
    pub fn dump_unknown_trailer(&mut self, mut dir: DirInfo) {
        let mut pos = dir.pos();
        let end = pos + dir.dir_len.unwrap_or(0);
        let mut images: BTreeMap<i64, (String, i64)> = BTreeMap::new();
        // add HiddenData to list of known trailer blocks
        let hidden = (self.raw_value("HiddenDataOffset").to_int(), self.raw_value("HiddenDataLength").to_int());
        if let ((1.., 1..), Some(raf)) = (hidden, self.raf.clone()) {
            // validate hidden data and fix offset if necessary
            if let Some((_, start)) = self.read_hidden_data(&raf, hidden.0, hidden.1) {
                images.insert(start, ("HiddenData".into(), hidden.1));
            }
        }
        let mut add = |tag: String, start: i64, len: i64| {
            // add to Preview block list if valid and in the trailer
            if start != 0 && len != 0 && start + len > pos {
                images.insert(start, (tag, len));
            }
        };
        // account for preview/MPF image trailer
        let member = |et: &ExifTool, tag: &str| {
            Some(et.raw_value(tag)).filter(Sv::truthy).unwrap_or_else(|| et.get(tag)).to_int()
        };
        add("PreviewImage".into(), member(self, "PreviewImageStart"), member(self, "PreviewImageLength"));
        // look for MPF images (in the proper order)
        for num in 1.. {
            let value = |tag: &str| self.raw_value(format!("{tag} ({num})"));
            let start = value("MPImageStart");
            if start.is_undef() {
                let value = |tag: &str| self.raw_value(tag).to_int();
                add(format!("MPImage{num}"), value("MPImageStart"), value("MPImageLength"));
                break; // checked all images
            }
            add(format!("MPImage{num}"), start.to_int(), value("MPImageLength").to_int());
        }
        // dump trailer sections in order
        images.insert(end, (String::new(), 0)); // add terminator "image"
        for (start, (tag, len)) in images {
            if pos < start {
                // dump unknown trailer data
                dir.dir_name = Some("Unknown".into());
                dir.data_pos = Some(pos);
                dir.dir_len = Some(start - pos);
                self.dump_trailer(&dir);
            }
            if len == 0 {
                break;
            }
            // dump image if verbose (it is htmlDump'd by ExtractImage)
            if self.verbose() != 0 {
                dir.dir_name = Some(tag.into());
                dir.data_pos = Some(start);
                dir.dir_len = Some(len);
                self.dump_trailer(&dir);
            }
            pos = start + len;
        }
    }

    /// `ReadHiddenData($et, $offset, $length)`: read the HiddenData of Sony from the trailer
    /// of a JPEG image. Also returns its position, since the offset may be wrong.
    ///
    /// @perl Image::ExifTool::Sony::ReadHiddenData
    pub fn read_hidden_data(&mut self, raf: &Raf, offset: i64, len: i64) -> Option<(PStr, i64)> {
        const MAGIC: &[u8] = b"\x55\x26\x11\x05\0";
        let read = |pos: i64| if raf.seek(pos, 0) { raf.read_exact(len) } else { None };
        if let Some(d) = read(offset).filter(|d| d.starts_with(MAGIC)) {
            return Some((d, offset));
        }
        // search the first 4096 bytes of the trailer to find the HiddenData
        let start = self.int("TrailerStart");
        let mut found = None;
        if start != 0 && raf.seek(start, 0) {
            let buff = raf.read(4096);
            if let Some(i) = buff.windows(MAGIC.len()).position(|w| w == MAGIC) {
                let pos = start + i as i64;
                found = read(pos).map(|d| (d, pos));
            }
        }
        if found.is_none() {
            self.warn_minor("Error reading HiddenData", 1);
        } else if self.options.validate.truthy() || self.flag("IsWriting") {
            self.warn_minor("Fixed incorrect HiddenDataOffset", 1);
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dump(verbose: i64, data: &[u8], pos: Option<i64>, len: Option<i64>) -> String {
        let mut et = ExifTool::new();
        et.options.verbose = verbose.into();
        et.options.text_out = OutFile::mem();
        et.indent = "| ".into();
        let raf = Raf::from_data(data);
        raf.seek(1, 0);
        let dir = DirInfo { data_pos: pos, dir_len: len, ..DirInfo::from_raf(&raf) };
        et.dump_trailer(&dir);
        assert_eq!(raf.tell(), 1);
        et.options.text_out.data().to_text().into_owned()
    }

    #[test]
    fn dump_trailers() {
        let data: Vec<u8> = (0..=255).cycle().take(1000).collect();
        assert_eq!(dump(1, &data, None, None), "| Unknown trailer (999 bytes at offset 0x0001):\n");
        assert_eq!(
            dump(3, &data[..20], Some(4), Some(5)),
            "| Unknown trailer (5 bytes at offset 0x0004):\n\
             |     0004: 04 05 06 07 08                                  [.....]\n"
        );
        let long = dump(3, &data, Some(100), Some(200));
        let lines: Vec<&str> = long.lines().collect();
        assert_eq!(lines.len(), 14);
        assert_eq!(lines[7], "|     [snip 8 bytes]");
        assert_eq!(lines[8], "|     00cc: cc cd ce cf d0 d1 d2 d3 d4 d5 d6 d7 d8 d9 da db [................]");
        assert_eq!(dump(3, &data, Some(100), Some(192)).lines().count(), 13);
    }

    #[test]
    fn identify_trailers() {
        let mie = b"~\0\x04\0zmie~\0\0\x06\0\0\x01\x02\x10\x04";
        let canon = [&b"CANON OPTIONAL DATA\0"[..], &[1; 44]].concat();
        for (data, name) in [
            (&b"AXS!\n2345678"[..], Some("AFCP")),
            (b"AXS*12345678", Some("AFCP")),
            (b"AXS*123456", None),
            (b"\xa1\xb2\xc3\xd4", Some("FotoStation")),
            (b"cbipcbbl", Some("PhotoMechanic")),
            (&canon, Some("CanonVRD")),
            (mie, Some("MIE")),
            (b"\0\0SEFT", Some("Samsung")),
            (b"\0\0QDIOBS", Some("Samsung")),
            (b"8db42d694ccc418790edff439fe026bf", Some("Insta360")),
            (b"\0\0\0\0\0\0/NIKON APP", Some("NikonApp")),
            (b"\xff\xff\xff\xff\x1b*9HWfu\x84\x93\xa2\xb1", Some("Vivo")),
            (b"jxrs\n\n\n\0", Some("OnePlus")),
            (b"", None),
        ] {
            let mut et = ExifTool::new();
            let mut identify = |file: Vec<u8>, offset: i64| {
                let raf = Raf::from_data(file);
                raf.seek(1, 0);
                let dir = et.identify_trailer(&raf, offset);
                assert_eq!(raf.tell(), 1);
                dir.and_then(|d| d.dir_name).map(|n| n.to_text().into_owned())
            };
            // (the name of CanonVRD must be at the start of the last 64 bytes)
            let start = &[b'.'; 80][..];
            assert_eq!(identify([start, data].concat(), 0).as_deref(), name);
            assert_eq!(identify([start, data, b"12345"].concat(), 5).as_deref(), name);
            assert_eq!(identify([start, data, b"123456"].concat(), 5), None);
        }
        let mut et = ExifTool::new();
        et.set("ProcessGoogleTrailer", 1);
        let dir = et.identify_trailer(&Raf::from_data("abc"), 0);
        assert_eq!(dir.and_then(|d| d.dir_name), Some("Google".into()));
    }
}
