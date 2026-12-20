// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `GIF.pm`: GIF images.
//!
//! The images and their descriptions are followed by extension blocks, whose data is divided into
//! sub-blocks of up to 255 bytes. Comments have a type of their own. XMP, ICC profiles and
//! others are stored in "application extensions".

use crate::engine::binary::{get16u, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{get_tag_table, table, Table};
use crate::engine::tag::{TagId, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::regex::Regex;
use crate::perl::{PStr, Sv};
use crate::write::new_value::NvRef;
use crate::write::writer::TagsById;
use crate::{pdata, psprintf};
use rustc_hash::FxHashMap;

crate::subs! { "Image::ExifTool::GIF" =>
    Process ProcessGIF = process_gif;
}

/// State while going through the blocks of a file.
struct Gif {
    raf: Raf,
    out: Option<OutFile>,
    write_error: bool,
    /// The file is good.
    ok: bool,
    main: Table,
    extensions: Table,
    /// Extensions that may be created, in this order.
    writable: Vec<PStr>,
    new_comment: Option<PStr>,
    /// Change or delete comments.
    set_comment: bool,
    comment_value: Option<NvRef>,
    /// New values for the extensions themselves.
    new_extensions: TagsById,
    /// Directories which have been written (2 if they were created).
    done: FxHashMap<PStr, i64>,
    frame_count: i64,
    delay_time: i64,
}

/// Read/write meta information in GIF image. Returns 0 if this isn't a valid GIF file, or -1 if
/// there was a write error.
///
/// @perl Image::ExifTool::GIF::ProcessGIF
fn process_gif(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid GIF file
    let Some(mut header) = raf.read_exact(6).filter(|h| *h == "GIF87a" || *h == "GIF89a") else { return 0 };
    let Some(screen) = raf.read_exact(7) else { return 0 };
    let version = header.slice(3..);
    set_order(Order::Little);
    let mut gif = Gif {
        raf,
        out: dir.out_file.clone(),
        write_error: false,
        ok: false,
        main: table("GIF::Main"),
        extensions: table("GIF::Extensions"),
        writable: pdata!("@GIF.pm/appExtensions").items().map(|e| e.to_pstr()).collect(),
        new_comment: None,
        set_comment: false,
        comment_value: None,
        new_extensions: TagsById::default(),
        done: FxHashMap::default(),
        frame_count: 0,
        delay_time: 0,
    };
    if gif.out.is_some() {
        gif.init_writing(et);
        // change to GIF 89a if adding comment, XMP or ICC_Profile
        if !et.w.add_dirs.is_empty() || gif.new_comment.is_some() {
            header = "GIF89a".into();
        }
        gif.write(&[&header, &screen]);
    } else {
        et.set_file_type(); // set file type
        et.handle_tag(gif.main, "GIFVersion", version);
        et.handle_tag(gif.main, "ScreenDescriptor", &screen);
    }
    let flags = screen[4];
    if flags & 0x80 != 0 {
        // this image contains a color table: calculate its size and skip it
        let Some(colors) = gif.raf.read_exact(color_table_size(flags)) else { return 0 };
        gif.write(&[&colors]);
    }
    // loop through GIF blocks
    while gif.next_block(et).is_some() {}
    if gif.out.is_none() {
        if gif.frame_count > 1 {
            et.handle_tag(gif.main, "FrameCount", gif.frame_count);
        }
        if gif.delay_time != 0 {
            et.handle_tag(gif.main, "Duration", gif.delay_time as f64 / 100.0);
        }
    }
    // set return value to -1 if we only had a write error
    match gif.ok {
        true if gif.write_error => -1,
        ok => ok as i64,
    }
}

fn color_table_size(flags: u8) -> i64 {
    3 * (2 << (flags & 7))
}

/// Landing zone after data that contains its length bytes: whatever is taken as a length leads
/// to the null at the end.
fn landing_zone() -> Vec<u8> {
    std::iter::once(1).chain((0..=255).rev()).collect()
}

/// End of the last sub-block, if the data contains the length bytes.
fn end_of_blocks(data: &[u8]) -> usize {
    let mut pos = 0;
    while let Some(n) = data.get(pos) {
        pos += *n as usize + 1;
    }
    pos
}

impl Gif {
    fn write(&mut self, data: &[&[u8]]) {
        if let Some(out) = &self.out {
            if !data.iter().all(|d| out.write(d)) {
                self.write_error = true;
            }
        }
    }

    /// Write data as sub-blocks of up to 255 bytes, each beginning with a length byte.
    fn write_blocks(&mut self, data: &[u8]) {
        for block in data.chunks(255) {
            self.write(&[&[block.len() as u8], block]);
        }
    }

    fn print(&self, et: &ExifTool, text: impl AsRef<[u8]>) {
        et.vprint(0, text);
    }

    fn init_writing(&mut self, et: &mut ExifTool) {
        let mut map = pdata!("GIF.pm/gifMap").to_sv().as_hash().map(|h| h.clone()).unwrap_or_default();
        // add any user-defined writable app extensions to the list
        let mut ids = self.extensions.keys();
        ids.sort_by_key(TagId::to_pstr);
        for id in ids {
            let Some(info) = self.extensions.info(&id) else { continue };
            let name = info.name();
            if info.is_sub_dir() && info.writable().is_some_and(|w| w.truthy()) && !map.contains_key(&name) {
                map.insert(name, "GIF".into());
                self.writable.push(id.to_pstr());
            }
        }
        et.init_write_dirs_map(&map, Some("XMP"), None); // make XMP the preferred group for GIF
        // determine if we are editing the File:Comment tag
        let (comment, nv) = et.get_new_extra("Comment");
        self.new_comment = comment.map(|c| c.data());
        self.set_comment = nv.is_some() || et.w.deletes("File");
        self.comment_value = nv;
        self.new_extensions = et.get_new_tag_info_hash(&[self.extensions]);
    }

    /// Process one block. Returns `None` at the end of the file or if there is an error.
    fn next_block(&mut self, et: &mut ExifTool) -> Option<()> {
        let kind = *self.raf.read(1).first()?;
        // write out any new metadata now if this isn't an extension block
        if self.out.is_some() && kind != 0x21 {
            self.add_metadata(et);
        }
        match kind {
            0x2c => self.image(et),
            0x21 => self.extension(et),
            _ => {
                // (normal end of GIF marker is 0x3b)
                if self.out.is_some() {
                    self.write(&[&[kind]]);
                    // copy the rest of the file
                    loop {
                        let data = self.raf.read(65536);
                        if data.is_empty() {
                            break;
                        }
                        self.write(&[&data]);
                    }
                }
                self.ok = true;
                None
            }
        }
    }

    /// Write new comments and application extensions.
    fn add_metadata(&mut self, et: &mut ExifTool) {
        // write the comment first if necessary
        if self.comment_value.as_ref().is_some_and(|nv| nv.is_creating.get() != 0) {
            if let Some(comment) = self.new_comment.take() {
                // write comment marker
                self.write(&[b"\x21\xfe"]);
                self.print(et, psprintf!("  + Comment = %s\n", &comment));
                // write out the comment in 255-byte chunks
                self.write_blocks(&comment);
                self.write(&[b"\0"]); // empty chunk as terminator
                self.comment_value = None; // delete any other extraneous comments
                et.w.changed += 1; // increment file changed flag
            }
        }
        // add application extensions if necessary
        let mut new: Vec<PStr> = self.new_extensions.keys().map(TagId::to_pstr).collect();
        new.sort();
        for ext in self.writable.clone().into_iter().chain(new) {
            let Some(info) = self.extensions.info(&ext) else { continue };
            let name = info.name();
            let data = if self.new_extensions.shift_remove(&TagId::from(&ext)).is_some() {
                self.done.insert(name.clone(), 1); // (we wrote this as a block instead)
                let nv = et.get_new_value_hash(&info, None);
                let val = nv.and_then(|nv| et.get_new_value(&nv));
                et.verbose_value(&format!("+ GIF:{name}"), &val.clone().unwrap_or_default(), "");
                val.map(|v| v.data())
            } else if et.w.add_dirs.contains_key(&name) && !self.done.contains_key(&name) {
                self.done.insert(name.clone(), 1);
                self.print(et, format!("Creating {name} application extension block:\n"));
                let table = info.sub_dir().and_then(|s| get_tag_table(s.tag_table.clone()?));
                table.and_then(|t| et.write_directory(&mut DirInfo { parent: Some("GIF".into()), ..DirInfo::default() }, t))
            } else {
                continue;
            };
            match data.filter(|d| !d.is_empty()) {
                Some(data) => {
                    et.w.changed += 1;
                    self.write(&[b"\x21\xff\x0b", &ext.substr(0, 8), &ext.substr(9, 3)]);
                    match info.int("IncludeLengthBytes") {
                        0 => {
                            self.write_blocks(&data);
                            self.write(&[b"\0"]); // write null terminator
                        }
                        // write data, null padding and terminator
                        1 => self.write(&[&data, &vec![0; end_of_blocks(&data) - data.len() + 1]]),
                        // write data, landing zone and null terminator
                        _ => self.write(&[&data, &landing_zone(), b"\0"]),
                    }
                    *self.done.entry(name).or_default() += 1; // set to 2 to indicate we added it
                }
                None => self.print(et, format!("  -> no {name} to add\n")),
            }
        }
    }

    /// Image descriptor and image data.
    fn image(&mut self, et: &mut ExifTool) -> Option<()> {
        self.frame_count += 1;
        self.write(&[b"\x2c"]);
        let position = self.raf.read_exact(8)?;
        let flags = *self.raf.read(1).first()?;
        self.write(&[&position, &[flags]]);
        if self.out.is_none() {
            self.print_size(et, "Image", &position);
        }
        if flags & 0x80 != 0 {
            // color table exists: skip it
            let colors = self.raf.read_exact(color_table_size(flags))?;
            self.write(&[&colors]);
        }
        // skip "LZW Minimum Code Size" byte
        let code_size = Some(self.raf.read(1)).filter(|c| !c.is_empty())?;
        self.write(&[&code_size]);
        // skip image blocks
        while let Some(&len) = self.raf.read(1).first() {
            self.write(&[&[len]]);
            if len == 0 {
                break;
            }
            let data = self.raf.read(len as i64);
            if data.is_empty() {
                break;
            }
            self.write(&[&data]);
        }
        Some(()) // continue with next field
    }

    fn print_size(&self, et: &ExifTool, what: &str, data: &[u8]) {
        let n = |i| get16u(data, i);
        self.print(et, format!("{what}: left={} top={} width={} height={}\n", n(0), n(2), n(4), n(6)));
    }

    fn extension(&mut self, et: &mut ExifTool) -> Option<()> {
        // get extension block type/size
        let head = self.raf.read_exact(2)?;
        let (kind, mut len) = (head[0], head[1] as i64);
        match (kind, len) {
            (0xfe, _) => return self.comment(et, len),
            (0xff, 0x0b) => return self.application(et, &head),
            (0xf9, 4) => {
                // graphic control extension
                let data = self.raf.read_exact(len)?;
                // sum the individual delay times
                let delay = get16u(&data, 1);
                self.delay_time += delay;
                self.print(et, psprintf!("Graphic Control: delay=%.2f\n", delay as f64 / 100.0));
                // get transparent colour
                if data[0] & 1 != 0 {
                    et.handle_tag(self.main, "TransparentColor", data[3]);
                }
                if !self.raf.seek(-len, 1) {
                    return None;
                }
            }
            (0x01, 12) => {
                // plain text extension
                let data = self.raf.read_exact(len)?;
                self.write(&[b"\x21", &head, &data]);
                if self.out.is_none() {
                    self.print_size(et, "Text", &data);
                }
                let mut text = Vec::new();
                while let Some(&n) = self.raf.read(1).first().filter(|n| **n != 0) {
                    let Some(data) = self.raf.read_exact(n as i64) else { break };
                    self.write(&[&[n], &data]); // write block
                    text.extend_from_slice(&data);
                }
                self.write(&[b"\0"]); // write terminator block
                et.handle_tag(self.main, "Text", PStr::from(text));
                return Some(());
            }
            _ => {}
        }
        self.write(&[b"\x21", &head]);
        // skip the block
        while len != 0 {
            let Some(data) = self.raf.read_exact(len) else { break };
            self.write(&[&data]);
            let Some(&next) = self.raf.read(1).first() else { break }; // read next block header
            self.write(&[&[next]]);
            len = next as i64; // get next block size
        }
        Some(())
    }

    /// Comment extension.
    fn comment(&mut self, et: &mut ExifTool, mut len: i64) -> Option<()> {
        let mut comment = Vec::new();
        while len != 0 {
            let data = self.raf.read_exact(len)?;
            if self.out.is_none() {
                et.verbose_dump(&data, DumpOpts::default());
            }
            // add buffer to comment string
            comment.extend_from_slice(&data);
            // read next block header, and get next block size
            // (a read error if there is none)
            len = *self.raf.read(1).first()? as i64;
        }
        let comment = PStr::from(comment);
        if self.out.is_none() {
            self.ok = true;
            if comment.truthy() {
                et.found_tag("Comment", comment);
            }
            // assume no more than one comment in FastScan mode
            return (!et.options.fast_scan.truthy()).then_some(());
        }
        let mut comment = Some(comment);
        let mut overwriting = false;
        if self.set_comment {
            // (always for group delete, or deleting additional comments after writing one)
            overwriting = true;
            if let Some(nv) = self.comment_value.clone() {
                overwriting = et.is_overwriting(&nv, Some(&Sv::from(comment.clone()))) != 0;
                // get new comment again (may have been shifted)
                if self.new_comment.is_some() {
                    self.new_comment = et.get_new_value(&nv).map(|c| c.data());
                }
            }
        }
        if overwriting {
            et.w.changed += 1; // increment file changed flag
            et.verbose_value("- GIF:Comment", &comment.into(), "");
            comment = self.new_comment.clone();
            if let Some(comment) = &comment {
                et.verbose_value("+ GIF:Comment", &comment.into(), "");
            }
            self.comment_value = None; // just delete remaining comments
        } else {
            self.set_comment = false; // leave remaining comments alone
        }
        if let Some(comment) = comment {
            // write comment marker
            self.write(&[b"\x21\xfe"]);
            // write out the comment in 255-byte chunks
            self.write_blocks(&comment);
            self.write(&[b"\0"]); // empty chunk as terminator
        }
        self.new_comment = None; // don't write the new comment again
        Some(())
    }

    // ---- application extensions -------------------------------------------------------

    fn application(&mut self, et: &mut ExifTool, head: &PStr) -> Option<()> {
        let id = self.raf.read_exact(11)?;
        let header: PStr = [b"\x21", &head[..], &id].concat().into();
        // add "/" for readability
        let mut tag = [&id[..8], b"/", &id[8..]].concat();
        tag.retain(|b| *b > 0x1f); // remove nulls and control characters
        let tag = PStr::from(tag);
        self.print(et, psprintf!("Application Extension: %s\n", &tag));

        let info = self.extensions.info(&tag);
        let mut as_block = false; // write the data itself instead of a directory
        let mut copy = false;
        let mut delete = false;
        if let Some(info) = info.as_ref().filter(|_| self.out.is_some()) {
            // (don't create again)
            as_block = self.new_extensions.shift_remove(&info.id()).is_some();
            // rewrite as-is unless this is a writable
            if info.int("Deletable") != 0 && et.w.deletes(info.name()) {
                delete = true; // delete this
            } else {
                copy = !info.writable().is_some_and(|w| w.truthy());
            }
        } else if self.out.is_some() {
            copy = true;
        }
        if copy {
            self.write(&[&header]);
        }
        let include_len = info.as_ref().map_or(0, |t| t.int("IncludeLengthBytes"));
        // read the extension data
        let mut data = Vec::new();
        loop {
            let n = *self.raf.read(1).first()?; // read next block header
            if n == 0 {
                break; // get next block size
            }
            let block = self.raf.read_exact(n as i64)?;
            if copy {
                self.write(&[&[n], &block]);
            }
            if include_len != 0 {
                data.push(n);
            }
            data.extend_from_slice(&block);
        }
        if copy {
            self.write(&[b"\0"]);
            return Some(());
        }
        let Some(info) = info else {
            et.handle_tag(self.extensions, &tag, PStr::from(data));
            return Some(());
        };
        if delete {
            et.vprint(0, format!("  Deleting {}\n", info.name()));
            et.w.changed += 1;
            return Some(()); // we're deleting this extension
        }
        if include_len != 0 {
            // remove landing zone or padding
            let terminator = info.str("Terminator");
            let end = terminator.filter(PStr::truthy).and_then(|t| Regex::cached(&t, "").ok());
            if let Some(m) = end.and_then(|r| r.captures(&data).map(|m| m.end())) {
                data.truncate(m);
            } else if let Some(i) = data.iter().position(|b| *b == 0) {
                data.truncate(i);
            }
        }
        if let Some(data) = self.extension_data(et, &info, data.into(), as_block) {
            self.write_extension(et, &header, &info.name(), include_len, data);
        }
        Some(())
    }

    /// Process the data of a known extension. Returns the data to write.
    fn extension_data(&mut self, et: &mut ExifTool, info: &TagRef, data: PStr, as_block: bool) -> Option<PStr> {
        let name = info.name();
        if let Some(sub) = info.sub_dir().filter(|_| !as_block) {
            let mut dir = DirInfo {
                dir_start: None,
                dir_name: Some(name.clone()),
                parent: Some("GIF".into()),
                ..DirInfo::from_data(data.clone())
            };
            let table = get_tag_table(sub.tag_table.clone()?)?;
            if self.out.is_none() {
                et.process_directory(&mut dir, table);
                return None;
            }
            if self.done.get(&name).is_some_and(|n| *n > 1) {
                et.warn(format!("Duplicate {name} block created"));
            }
            let new = et.write_directory(&mut dir, table);
            if new.as_ref().is_some_and(|d| d.is_empty()) {
                return None; // delete this extension if length is zero
            }
            self.done.insert(name, 1);
            return Some(new.unwrap_or(data));
        }
        if self.out.is_none() {
            et.handle_tag(self.extensions, info.id(), data);
            return None;
        }
        let Some(nv) = et.get_new_value_hash(info, None) else { return Some(data) };
        let old = Sv::Str(data.clone());
        if et.is_overwriting(&nv, Some(&old)) == 0 {
            return Some(data);
        }
        et.w.changed += 1;
        let val = et.get_new_value(&nv);
        et.verbose_value(&format!("- GIF:{name}"), &old, "");
        let val = val.map(|v| v.data()).filter(|v| !v.is_empty())?;
        et.verbose_value(&format!("+ GIF:{name}"), &Sv::from(&val), "");
        self.done.insert(name, 1); // (possibly wrote dir as a block)
        Some(val)
    }

    fn write_extension(&mut self, et: &mut ExifTool, header: &PStr, name: &PStr, include_len: i64, data: PStr) {
        self.write(&[header]); // write extension header
        if include_len != 0 {
            // check for null just to be safe
            if data.contains(&0) {
                et.error(format!("{name} contained NULL character"));
            }
            if include_len > 1 {
                // add landing zone (without terminator, which will be added later)
                self.write(&[&data, &landing_zone()]);
            } else {
                // pad with nulls as required
                self.write(&[&data, &vec![0; end_of_blocks(&data) - data.len()]]);
            }
        } else {
            // write as sub-blocks
            self.write_blocks(&data);
        }
        self.write(&[b"\0"]); // write null terminator
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_bytes() {
        assert_eq!(end_of_blocks(b""), 0);
        assert_eq!(end_of_blocks(b"\x02ab\x01c"), 5);
        assert_eq!(end_of_blocks(b"\x05ab"), 6);
        let zone = landing_zone();
        assert_eq!((zone.len(), &zone[..3], zone[256]), (257, &[1, 255, 254][..], 0));
        // each position leads to the last byte
        for i in 0..zone.len() {
            let mut pos = i;
            while zone.get(pos).is_some_and(|n| *n != 0) {
                pos += zone[pos] as usize + 1;
            }
            assert!(pos == 256 || pos == 257, "{i}: {pos}");
        }
    }
}
