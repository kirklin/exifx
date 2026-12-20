// SPDX-License-Identifier: GPL-3.0-or-later
//! Image data and previews that IFDs refer to, and the final position of the new data.

use super::ifd::{split_name, IfdWriter, Res, FAIL};
use super::offsets::{patch_raw_data_offset, OffsetEntry, Offsets};
use super::value::{non_empty, DATA_PLACEHOLDER};
use crate::engine::binary::{
    byte_order, get16u, get32u, put32, put_bytes, read_value, set_byte_order, set_order,
};
use crate::engine::tag::TagRef;
use crate::formats::exif::{format_bytes, format_name};
use crate::formats::sony;
use crate::perl::eval::Vars;
use crate::perl::{num, warn, PStr, Sv};
use crate::rx;
use crate::write::fixup::{Fixup, FixupRef};
use crate::write::image_data::{ImageBlock, ImageData};
use crate::write::state::{PreviewInfo, LOAD_PREVIEW};
use crate::write::values::write_value;

/// Offsets of image data and the sizes that belong to them.
struct OffsetPair {
    offsets: OffsetEntry,
    sizes: OffsetEntry,
}

/// Where a block of image data comes from, and where it goes.
struct Source {
    /// Position in our data (`None` if this is new data).
    offset: Option<i64>,
    size: i64,
    /// The size as it is in the file, which may have the format "float".
    exact_size: f64,
    /// Is there a size? (If its format is wrong, it may also be a text, which is 0 as a number.)
    has_size: bool,
    /// End of the block in the original file (without base).
    end: Option<i64>,
    /// Base for positions in the file, and position of our data relative to it.
    base: i64,
    data_pos: i64,
}

impl Source {
    /// `$offset`, which is 0 if it isn't defined.
    fn start(&self) -> i64 {
        self.offset.unwrap_or(0)
    }

    /// Position in the file.
    fn file_pos(&self) -> i64 {
        self.start() + self.base + self.data_pos
    }

    /// Is all of the block in our data?
    fn is_contained(&self, data_len: i64) -> bool {
        self.start() >= 0 && self.start() as f64 + self.exact_size <= data_len as f64
    }

    /// Can this block be read from a file? (Not if the size isn't a whole number.)
    fn is_readable(&self) -> bool {
        self.exact_size.fract() == 0.0
    }
}

/// State while image data is written.
#[derive(Default)]
struct ImageWriter {
    /// `$blockSize`: total size of the blocks to copy later.
    block_size: i64,
    /// `$ttwLen`: length of the TTW segment of an MRW file.
    ttw_len: Option<i64>,
}

/// A copied block: the data for the new directory (`None` if it is copied later), and the new
/// offset.
struct Copied {
    data: Option<PStr>,
    offset: i64,
    /// Size of data that is copied later.
    size: i64,
}

impl IfdWriter<'_> {
    /// Add the image data of all IFDs, and shift the offsets to the final position.
    pub fn write_images(&mut self) -> Res {
        let is_top = self.dir().fixup.is_none();
        self.write_hidden_data(is_top);
        // save this so we scan only existing blocks later
        let num_blocks = self.blocks.len();
        // determine total block size for deferred data
        let block_size = self.blocks.iter().map(|b| b.total()).sum();
        let mut writer = ImageWriter { block_size, ttw_len: None };
        if !self.offsets.is_empty() {
            self.write_all_images(&mut writer)?;
            // verify that nothing else got written after determining TTW length
            if writer.ttw_len.is_some_and(|n| n != self.out.len() as i64) {
                self.et.error("Internal error writing MRW TTW");
            }
        }
        let block_size = self.set_block_offsets(num_blocks);
        // apply final shift to new data position if this is the top level IFD
        if is_top {
            self.shift_to_final_position(block_size);
        }
        Ok(())
    }

    /// Write Sony HiddenData now if this is an ARW file.
    fn write_hidden_data(&mut self, is_top: bool) {
        let Some(hidden) = self.et.w.hidden_data.clone() else { return };
        if !is_top || self.et.file_type != "TIFF" {
            return;
        }
        let pos = self.out.len() as i64;
        self.fixup.set_marker_pointers(&mut self.out, "HiddenData", pos, 0);
        let data = self.raf.as_ref().filter(|r| r.seek(hidden.offset, 0)).and_then(|r| r.read_exact(hidden.size));
        match data.filter(|d| d.starts_with(b"\x55\x26\x11\x05\0")) {
            Some(data) => self.out.extend_from_slice(&data),
            None => {
                self.et.error_minor("Error copying hidden data", true);
            }
        }
    }

    // ---- which data -----------------------------------------------------------------------

    /// Copy over image data for IFDs, starting with the last IFD first.
    fn write_all_images(&mut self, writer: &mut ImageWriter) -> Res {
        let first_name = match self.dir().name() {
            n if n.truthy() => n.to_text().into_owned(),
            _ => "unknown".to_string(),
        };
        let mut later = Vec::new(); // write image data last
        for (number, mut offsets) in std::mem::take(&mut self.offsets).into_iter().enumerate().rev() {
            if offsets.is_empty() {
                continue;
            }
            let name = match number {
                0 => first_name.clone(),
                n => format!("{}{n}", split_name(&first_name).0),
            };
            self.fix_raw_offsets(&mut offsets, number, &name);
            let mut now = Vec::new();
            // loop through all tags in reverse numerical order so we save thumbnail
            // data before main image data if both exist in the same IFD
            for (id, entry) in offsets.iter().rev() {
                // handle byte counts with offsets
                let Some(tag) = entry.tag.as_ref().filter(|t| t.flag("IsOffset")) else { continue };
                let Some(sizes) = tag.offset_pair().and_then(|id| offsets.get(&id)) else {
                    self.et.error(format!("No size tag for {name}:{}", tag.name()));
                    continue;
                };
                let pair = OffsetPair { offsets: entry.clone(), sizes: sizes.clone() };
                // write TIFF image data (strips or tiles) later if requested
                if self.is_written_later(*id, tag, sizes) { later.push(pair) } else { now.push(pair) }
            }
            for pair in now {
                self.write_image(writer, pair, Some(number))?;
            }
        }
        // finally, copy all deferred data
        for pair in later {
            self.write_image(writer, pair, None)?;
        }
        Ok(())
    }

    /// Correct the offsets of some raw files.
    fn fix_raw_offsets(&mut self, offsets: &mut Offsets, number: usize, name: &str) {
        if offsets.contains_key(&0x111) && offsets.contains_key(&0x144) {
            // SubIFD may contain double-referenced data as both strips and tiles
            // for Sony ARW files when SonyRawFileType is "Lossless Compressed RAW 2"
            // (must be a single strip or the tile offsets could get out of sync)
            let first = |id: i64| offsets.get(&id).and_then(|e| e.old.first()).map_or(0.0, Sv::to_num);
            let is_same = first(0x111) == first(0x144);
            if name == "SubIFD"
                && self.et.tiff_type == "ARW"
                && offsets.contains_key(&0x117)
                && offsets.contains_key(&0x145)
                && offsets.get(&0x111).is_some_and(|e| e.count == 1)
            {
                // check the start offsets to see if they are the same
                if is_same {
                    // some Sony ARW images contain double-referenced raw data stored as both strips
                    // and tiles.  Copy the data using only the strip tags, but store the TileOffets
                    // information for updating later
                    // (delete tile information because we will copy as strips)
                    let tiles = offsets.remove(&0x144).map(Box::new);
                    offsets.remove(&0x145);
                    if let Some(strips) = offsets.get_mut(&0x111) {
                        strips.tiles = tiles;
                    }
                }
            } else {
                self.et.error(format!("TIFF {name} contains both strip and tile data"));
            }
        }
        // patch Panasonic RAW/RW2 StripOffsets/StripByteCounts if necessary
        let is_panasonic = |id: i64| {
            offsets.get(&id).and_then(|e| e.tag.as_ref()).is_some_and(|t| t.flag("PanasonicHack"))
        };
        if is_panasonic(0x111) || is_panasonic(0x118) {
            if let Err(msg) = patch_raw_data_offset(offsets, self.raf.as_ref(), number) {
                self.et.error(msg);
            }
        }
    }

    /// Should this image data be copied by the caller?
    fn is_written_later(&self, id: i64, tag: &TagRef, sizes: &OffsetEntry) -> bool {
        // also defer writing of other big data such as JpgFromRaw in NEF
        // (calculate approximate combined size of all blocks)
        let is_big = || sizes.old.first().is_some_and(|n| n.to_num() * sizes.old.len() as f64 > 1_000_000.0);
        self.raf.is_some()
            && self.can_defer
            && (matches!(id, 0x111 | 0x144) || is_big())
            // but don't defer writing if replacing with new value
            && !tag.data_tag().is_some_and(|t| self.offset_data.contains_key(&t))
    }

    // ---- copying ---------------------------------------------------------------------------

    /// Write the data that a tag refers to. `ifd` is `None` for data that is copied later.
    fn write_image(&mut self, writer: &mut ImageWriter, pair: OffsetPair, ifd: Option<usize>) -> Res {
        let OffsetPair { offsets, sizes } = &pair;
        let Some(tag) = offsets.tag.clone() else { return Ok(()) };
        let count = offsets.count;
        // must be the same number of offset and byte count values
        if count != sizes.count {
            self.et.error(format!("Offsets/ByteCounts disagree on count for {}", tag.name()));
            return Err(FAIL);
        }
        // follow pointer to value data if necessary
        let offsets_pos = if count > 1 { get32u(&self.out, offsets.pos) } else { offsets.pos };
        let item_size = format_bytes(sizes.format);
        let len = count * item_size;
        let sizes_pos = if len > 4 { get32u(&self.out, sizes.pos) } else { sizes.pos };
        if sizes_pos < 0 || sizes_pos + len > self.out.len() as i64 {
            self.et.error(format!("Error reading {} byte counts", tag.name()));
            return Err(FAIL);
        }
        // get offset base and data pos (abnormal for some preview images)
        let (mut base, mut data_pos) = (self.base, self.data_pos);
        if tag.str("IsOffset").is_some_and(|v| v == "2") {
            base = self.first_base;
            data_pos += self.base - self.first_base;
        }
        // use different base if necessary for some offsets (Minolta A200)
        let mut wrong_base = 0;
        if let Some(code) = non_empty(tag.str("WrongBase")) {
            let mut vars = Vars::et();
            vars.set("self", Sv::Et);
            wrong_base = self.et.run_src(&code, &mut vars).unwrap_or_default().to_int();
            base += wrong_base;
            data_pos -= wrong_base;
        }
        let order = byte_order();
        // use different byte order for values of this offset pair if required (Minolta A200)
        if let Some(order) = non_empty(tag.str("ByteOrder")) {
            set_byte_order(&order);
        }
        let mut image = Image { tag, pair: &pair, offsets_pos, sizes_pos, item_size, wrong_base, fixup: None };
        // transfer the data referenced by all offsets of this tag
        let mut result = Ok(());
        for n in 0..count {
            result = self.write_block(writer, &mut image, n, ifd, base, data_pos);
            if result.is_err() {
                break;
            }
        }
        set_order(order);
        result
    }

    /// Write one strip or tile, or another block.
    fn write_block(
        &mut self,
        writer: &mut ImageWriter,
        image: &mut Image,
        n: i64,
        ifd: Option<usize>,
        base: i64,
        data_pos: i64,
    ) -> Res {
        let (old_offsets, old_sizes) = (&image.pair.offsets.old, &image.pair.sizes.old);
        let old_val = |list: &[Sv]| list.get(n as usize).cloned().unwrap_or_default();
        let mut end = None;
        if !old_offsets.is_empty() && !old_sizes.is_empty() {
            // calculate end offset of this block
            let e = num::add(&old_val(old_offsets), &old_val(old_sizes));
            // update TIFF_END as if we read this data from file
            self.update_tiff_end(num::add(&e, &base.into()));
            end = Some(e.to_int());
        }
        let size_val = if image.tag.flag("PanasonicHack") {
            // use actual raw data length (may be different than StripByteCounts!)
            old_val(old_sizes)
        } else {
            // use size of new data
            let format = format_name(image.pair.sizes.format).unwrap_or("");
            read_value(&self.out, image.size_pos(n), format, Some(1), Some(4))
        };
        let size = size_val.to_int();
        let offset = old_val(old_offsets).defined().map(|o| o.to_int() - data_pos);
        let has_size = size_val.truthy();
        let source = Source { offset, size, exact_size: size_val.to_num(), has_size, end, base, data_pos };
        if source.offset.is_none() && size != DATA_PLACEHOLDER {
            self.et.error("Internal error (no offset)");
            return Err(FAIL);
        }
        // look for 'feed' code to use our new data
        let mut block = if size == DATA_PLACEHOLDER {
            self.new_data_for(image)?
        } else if ifd.is_none() {
            self.defer_block(writer, image, n, &source)
        } else {
            self.read_block(writer, image, n, &source)?
        };
        if image.tag.name() == "PreviewImageStart" && !self.hold_preview(image, &source, &mut block) {
            return Ok(());
        }
        self.set_offsets(image, n, block.offset);
        match block.data {
            Some(data) if ifd.is_some() => {
                self.out.extend_from_slice(&data); // add this strip to the data
                if data.len() & 1 != 0 {
                    self.out.push(0); // length must be even
                }
            }
            _ => writer.block_size += block.size, // keep track of total size
        }
        Ok(())
    }

    /// Current end of the new data as an offset.
    fn end_offset(&self, image: &Image) -> i64 {
        self.out.len() as i64 - image.wrong_base
    }

    /// Get the new data for a tag, and set its size.
    fn new_data_for(&mut self, image: &Image) -> Res<Copied> {
        let name = image.tag.name();
        let error = match image.tag.data_tag() {
            None => format!("No DataTag defined for {name}"),
            Some(data_tag) => match self.offset_data.get(&data_tag).cloned() {
                None => format!("Internal error (no {data_tag})"),
                Some(_) if image.pair.offsets.count > 1 => {
                    format!("Can't modify {name} with count {}", image.pair.offsets.count)
                }
                Some(_) if image.item_size != 4 => {
                    let name = image.pair.sizes.tag.as_ref().map(|t| t.name()).unwrap_or_default();
                    format!("{name} is not int32")
                }
                Some(data) => {
                    let size = data.len() as i64;
                    let offset = self.end_offset(image);
                    // set the data size
                    put32(size, &mut self.out, image.sizes_pos);
                    return Ok(Copied { data: Some(data), offset, size });
                }
            },
        };
        self.et.error(error);
        Err(FAIL)
    }

    /// Add a block to the list of data that is copied later.
    fn defer_block(&mut self, writer: &ImageWriter, image: &mut Image, n: i64, source: &Source) -> Copied {
        let mut offset = self.end_offset(image);
        let count = image.pair.offsets.count;
        // hack for fixed-offset data (Panasonic GH6)
        if image.pair.offsets.fixed {
            if count > 1 {
                self.et.error("Can't handle fixed offsets with count > 1");
            } else {
                let fixed = get32u(&self.out, image.offsets_pos);
                let mut pad = fixed - (offset + source.data_pos);
                // account for blocks that come before this (Pansonic DC-S1RM2, forum17319)
                pad -= self.blocks.iter().map(|b| b.total()).sum::<i64>();
                if pad < 0 {
                    self.et.error("Metadata too large to fit before fixed-offset image data");
                } else {
                    // add necessary padding before raw data
                    self.blocks.push(ImageBlock::new(source.file_pos(), 0, pad));
                    offset += pad;
                    let msg = format!("Adding {pad} bytes of padding before fixed-offset image data");
                    self.et.warn_minor(msg, 1);
                }
            }
        }
        let next = image.pair.offsets.old.get(n as usize + 1).map_or(0, Sv::to_int);
        let is_last = n + 1 >= count;
        let end = source.end.filter(|e| *e != 0);
        // pad if necessary (but don't pad contiguous image blocks)
        let mut pad = 0;
        if (writer.block_size + source.size) & 1 != 0 && (is_last || end != Some(next)) {
            pad = 1;
        }
        // preserve original image padding if specified
        if let Some(end) = end.filter(|end| !is_last && next > *end) {
            if self.orig.flag("PreserveImagePadding") {
                pad = next - end;
            }
        }
        // copy data later
        let block = if source.is_readable() || source.exact_size.is_nan() {
            ImageBlock::new(source.file_pos(), source.size, pad)
        } else {
            ImageBlock::unreadable(source.file_pos(), source.size, pad)
        };
        offset += writer.block_size; // data comes after other deferred data
        // create fixup for SubIFD ImageData
        if matches!(self.image_flag, ImageData::SubIfd) && image.fixup.is_none() {
            let fixup = Fixup::new();
            image.fixup = Some(fixup.clone());
            block.fixup.replace(Some(fixup));
        }
        self.blocks.push(block);
        Copied { data: None, offset, size: source.size + pad } // account for pad byte if necessary
    }

    /// Get a block from the original file.
    fn read_block(&mut self, writer: &mut ImageWriter, image: &Image, n: i64, source: &Source) -> Res<Copied> {
        let name = image.tag.name();
        let mut offset = self.end_offset(image);
        let mut size = source.size;
        let is_mrw = self.et.tiff_type == "MRW";
        let data = if source.is_contained(self.data_len) {
            // take data from old dir data buffer
            self.data.substr(source.start(), size)
        } else if is_mrw {
            // TTW segment must be an even 4 bytes long, so pad now if necessary
            let len = self.out.len() as i64;
            size = (4 - (len & 3)) & 3;
            // data exists after MRW TTW segment
            let ttw_len = *writer.ttw_len.get_or_insert(len + size);
            offset = source.start() + source.data_pos + ttw_len - self.data_len;
            vec![0; size as usize].into()
        } else if let Some(data) = self.read_file(source.file_pos(), size).filter(|_| source.is_readable()) {
            // (data was read OK)
            self.fix_a100_thumbnail(data, &name, source.file_pos(), size)
        } else if name == "ThumbnailOffset" && (0..self.data_len).contains(&source.start()) {
            // Grrr.  The Canon 350D writes the thumbnail with an incorrect byte count
            let excess = source.start() + size - self.data_len;
            let msg = format!("ThumbnailImage runs outside EXIF data by {excess} bytes (truncated)");
            self.et.warn_minor(msg, 1);
            // set the size to the available data
            size -= excess;
            let format = format_name(image.pair.sizes.format).unwrap_or("");
            match write_value(&size.into(), format, Some(1)) {
                Some(value) => put_bytes(&mut self.out, image.size_pos(n), &value),
                None => warn("Internal error writing thumbnail size"),
            }
            // get the truncated image
            self.data.substr(source.start(), size)
        } else if name == "PreviewImageStart" && self.et.file_type == "JPEG" {
            // set flag if we must load PreviewImage
            self.read_preview(source)?.unwrap_or(PStr::from_static(LOAD_PREVIEW))
        } else {
            let data_name = non_empty(image.tag.data_tag()).unwrap_or(name);
            let msg = format!("Error reading {data_name} data in {}", self.name);
            if self.et.error_minor(msg, self.in_maker_notes) {
                return Err(FAIL);
            }
            PStr::EMPTY
        };
        Ok(Copied { data: Some(data), offset, size })
    }

    /// Read data from the file if we are allowed to do so.
    fn read_file(&self, pos: i64, size: i64) -> Option<PStr> {
        self.raf.as_ref().filter(|r| r.seek(pos, 0)).and_then(|r| r.read_exact(size))
    }

    /// Patch incorrect ThumbnailOffset in Sony A100 1.00 ARW images.
    fn fix_a100_thumbnail(&mut self, data: PStr, name: &PStr, pos: i64, size: i64) -> PStr {
        let is_jpeg = |d: &PStr| d.starts_with(b"\xff\xd8\xff");
        if self.et.tiff_type != "ARW" || *name != "ThumbnailOffset" || !self.is_a100() || is_jpeg(&data) {
            return data;
        }
        let other = if pos < 0x10000 { self.read_file(pos + 0x10000, size).filter(is_jpeg) } else { None };
        match other {
            Some(other) => {
                self.et.warn_minor("Adjusted incorrect A100 ThumbnailOffset", 1);
                other
            }
            None => {
                self.et.error("Invalid ThumbnailImage");
                data
            }
        }
    }

    fn is_a100(&self) -> bool {
        self.et.str("Model") == "DSLR-A100"
    }

    /// Update an offset, and add a pointer to fix up this value (marked with DataTag name).
    fn set_offset(&mut self, image: &Image, pos: i64, offset: i64) {
        put32(offset, &mut self.out, pos);
        self.fixup.add_pointer(pos, image.tag.data_tag(), false);
    }

    /// Update the offsets that refer to a block.
    fn set_offsets(&mut self, image: &Image, n: i64, offset: i64) {
        let mut all = vec![(image.offsets_pos + n * 4, offset)];
        let entry = &image.pair.offsets;
        if let Some(tiles) = &entry.tiles {
            // the image data was copied as one large strip, and is double-referenced
            // as tile data, so all we need to do now is properly update the tile offsets
            let old_start = entry.old.first().map_or(0, Sv::to_int);
            // point to offsets in value data if more than one pointer
            let pos = if tiles.count > 1 { get32u(&self.out, tiles.pos) } else { tiles.pos };
            all.extend((0..tiles.count).map(|i| {
                let old = tiles.old.get(i as usize).map_or(0, Sv::to_int);
                (pos + 4 * i, offset + old - old_start)
            }));
        }
        for (pos, offset) in all {
            self.set_offset(image, pos, offset);
            // also add to the fixup of data that is copied later if necessary
            if let Some(fixup) = &image.fixup {
                fixup.add_pointer(pos, image.tag.data_tag(), false);
            }
        }
        // must also (sometimes) update StripOffsets in Panasonic RW2 images
        if let Some(pos) = entry.other_pos.filter(|p| *p != 0 && image.tag.flag("PanasonicHack")) {
            self.set_offset(image, pos, offset);
        }
    }

    // ---- previews ----------------------------------------------------------------------------

    /// Try to load the preview image using the specified offset.
    fn read_preview(&mut self, source: &Source) -> Res<Option<PStr>> {
        let Some(raf) = self.et.raf.clone().filter(|_| self.raf.is_none()) else { return Ok(None) };
        let pos = raf.tell();
        // read and validate
        let is_there = raf.seek(source.start() + self.base + self.data_pos, 0);
        let data = is_there.then(|| raf.read_exact(source.size)).flatten().filter(|_| source.is_readable());
        let data = data.filter(|d| rx!(r"^.\xd8\xff[\xc4\xdb\xe0-\xef]"; "s").is_match(d));
        if !raf.seek(pos, 0) {
            self.et.error("Seek error");
            return Err(FAIL);
        }
        Ok(data)
    }

    /// Hold onto the PreviewImage until we can determine if it fits. Returns false if the offset
    /// shouldn't be changed.
    fn hold_preview(&mut self, image: &Image, source: &Source, block: &mut Copied) -> bool {
        if self.et.file_type == "JPEG" && !image.tag.flag("MakerPreview") {
            let is_new = source.size == DATA_PLACEHOLDER;
            if (is_new && block.size != 0) || (!is_new && source.has_size) {
                let data = block.data.clone().unwrap_or_default();
                let info = self.et.w.preview_info.get_or_insert_with(|| PreviewInfo::new(data));
                info.no_base_shift |= image.tag.str("IsOffset").is_some_and(|v| v == "2");
                // set flag indicating this preview wasn't in a trailer
                info.was_contained |= source.start() >= 0 && source.start() + block.size <= self.data_len;
            }
            block.data = Some(PStr::EMPTY);
        } else if self.et.tiff_type == "ARW" && self.is_a100() {
            // the A100 double-references the same preview, so ignore the
            // second one (the offset and size will be patched later)
            if self.et.flag("A100PreviewLength") {
                return false;
            }
            if let Some(data) = &block.data {
                self.et.set("A100PreviewLength", data.len() as i64);
            }
        }
        true
    }

    // ---- final positions ---------------------------------------------------------------------

    /// Set offsets and generate fixups for tag values which were too large for memory. Returns
    /// the size of all blocks.
    fn set_block_offsets(&mut self, num_blocks: usize) -> i64 {
        let mut block_size = 0;
        for (i, block) in self.blocks.iter().enumerate() {
            let end = self.out.len() as i64 + block_size;
            let old_fixup = block.fixup.borrow().clone();
            let expected = block.expected.take();
            // must reset entry pointer so we don't use it again in a parent IFD!
            if let Some(entry) = block.entry.take() {
                let format = get16u(&self.out, entry + 2);
                if !(1..=13).contains(&format) {
                    self.et.error("Internal error copying huge value");
                    break;
                }
                // set count and offset in directory entry
                put32(block.size / format_bytes(format), &mut self.out, entry + 4);
                put32(end, &mut self.out, entry + 8);
                self.fixup.add(entry + 8);
                // create special fixup for SubIFD data
                if matches!(self.image_flag, ImageData::SubIfd) {
                    let fixup = Fixup::new();
                    fixup.add(entry + 8);
                    // save fixup in imageData list
                    block.fixup.replace(Some(fixup));
                }
            }
            // apply additional shift required for contained SubIFD image data offsets
            if let (Some(fixup), Some(expected), true) = (old_fixup, expected, i < num_blocks) {
                // our offset expects the data at the end of the SubIFD block (BlockLen + Start),
                // but it will actually be at the end of our data and the blocks before this one.
                // So adjust accordingly (and subtract an extra Start because this shift is
                // applied later)
                fixup.add_shift(end - expected - 2 * fixup.start.get());
                fixup.apply(&mut self.out);
            }
            block_size += block.total();
        }
        block_size
    }

    /// Apply the final shift to the new data position, and add the preview image.
    fn shift_to_final_position(&mut self, block_size: i64) {
        let new_pos = match &self.dir().header {
            Some(header) => header.borrow().len() as i64,
            None => self.dir().get("NewDataPos").to_int(),
        };
        // adjust CanonVRD offset to point to end of regular TIFF if necessary
        // (NOTE: This will be incorrect if multiple trailers exist,
        //  but it is unlikely that it could ever be correct in this case anyway.
        //  Also, this doesn't work for JPEG images (but CanonDPP doesn't set
        //  this when editing JPEG images anyway))
        let end = self.out.len() as i64 + block_size;
        self.fixup.set_marker_pointers(&mut self.out, "CanonVRD", end, 0);
        if new_pos != 0 {
            self.fixup.add_shift(new_pos);
            self.fixup.apply(&mut self.out);
        }
        // save fixup for adjusting Leica trailer and Sony HiddenData offsets if necessary
        if let Some(trailer) = &self.et.w.leica_trailer {
            trailer.fixup.add_fixup(&self.fixup);
        }
        if let Some(hidden) = &self.et.w.hidden_data {
            hidden.fixup.add_fixup(&self.fixup);
        }
        // save fixup for PreviewImage in JPEG file if necessary
        if let Some(info) = self.et.w.preview_info.take() {
            self.place_preview(info, new_pos);
        } else if self.delete_all.is_some_and(|n| n != 0) {
            self.out.clear(); // delete both IFD0 and IFD1 since only mandatory tags remain
        } else if self.et.flag("A100PreviewLength") {
            // save preview image start for patching A100 quirks later
            let start = self.fixup.marker_pointers(&self.out, "PreviewImage", 0).first().copied();
            self.et.set("A100PreviewStart", start);
        }
        // save location of last IFD for use in Canon RAW header
        if new_pos == 16 {
            let last = self.fixup.marker_pointers(&self.out, "NextIFD", 0).last().copied();
            self.orig.set("LastIFD", last);
        }
        self.recrypt_sr2();
    }

    /// Add the preview image to the EXIF data if it fits, or save the pointers to it.
    fn place_preview(&mut self, info: PreviewInfo, new_pos: i64) {
        // now that we know the size of the EXIF data, first test to see if our new image fits
        // inside the EXIF segment (remember about the TIFF and EXIF headers: 8+6 bytes)
        let fits = info.data != LOAD_PREVIEW && info.data.len() + self.out.len() + 14 <= 0xfffd && !info.is_trailer;
        // (must fit in this segment if using short pointers)
        if !fits && !info.is_short {
            // Doesn't fit, or we still don't know, so save fixup information
            // and put the preview at the end of the file
            info.fixup.add_fixup(&self.fixup);
            self.et.w.preview_info = Some(info);
            return;
        }
        // It fits! (or must exist in EXIF segment), so fixup the
        // PreviewImage pointers and stuff the preview image in here
        let mut pos = self.out.len() as i64 + new_pos + info.base_shift;
        if info.relative {
            // calculate our base by looking at how far the pointer got shifted
            pos -= self.fixup.marker_pointers(&self.out, "PreviewImage", 0).first().copied().unwrap_or(0);
        }
        self.fixup.set_marker_pointers(&mut self.out, "PreviewImage", pos, 0);
        self.out.extend_from_slice(&info.data);
        // set flag to delete old preview unless it was contained in the EXIF
        if !info.was_contained {
            self.et.w.del_preview = true;
        }
    }

    /// Recrypt SR2 SubIFD data if necessary.
    fn recrypt_sr2(&mut self) {
        let key = self.et.get("SR2SubIFDKey");
        if !key.truthy() {
            return;
        }
        let start = self.fixup.marker_pointers(&self.out, "SR2SubIFDOffset", 0).first().copied().unwrap_or(0);
        let len = self.et.int("SR2SubIFDLength");
        // (must subtract 8 for size of TIFF header)
        if start != 0 && start - 8 + len <= self.out.len() as i64 {
            sony::decrypt(&mut self.out, start - 8, len, key.to_int());
        }
    }
}

/// Data referenced by a tag, which may have several blocks.
struct Image<'a> {
    tag: TagRef,
    pair: &'a OffsetPair,
    /// Position of the offsets and sizes in the new data.
    offsets_pos: i64,
    sizes_pos: i64,
    /// Size in bytes of the format of the sizes.
    item_size: i64,
    /// Added to the offsets in the file.
    wrong_base: i64,
    /// Offsets of data in a sub-IFD that is copied later.
    fixup: Option<FixupRef>,
}

impl Image<'_> {
    /// Position of the size of a block.
    fn size_pos(&self, n: i64) -> i64 {
        self.sizes_pos + n * self.item_size
    }
}
