// SPDX-License-Identifier: GPL-3.0-or-later
//! Dump a file as an HTML page (the `HtmlDump` option): its bytes in hexadecimal and as
//! characters, with a description of each part and more information in tool tips.
//!
//! Port of `HtmlDump.pm`.

crate::subs! { "Image::ExifTool::HtmlDump" =>
}

use super::html::escape_html;
use crate::engine::info::Info;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::pstr::substr;
use crate::perl::{PStr, Sv};
use std::collections::BTreeMap;

// Flags of a block:
/// Print at start of line.
const LINE_START: i64 = 0x01;
/// Print red address.
const RED: i64 = 0x02;
/// Maker notes data ("M"-class span).
const MAKER_NOTES: i64 = 0x04;
/// Limit block length.
const LIMIT: i64 = 0x08;
/// Allow double references.
const NESTED: i64 = 0x10;
/// The next block continues in the same line.
const CONTINUE: i64 = 0x100;

// Columns of the page:
const ADDRESS: usize = 0;
const HEX: usize = 1;
const TEXT: usize = 2;
const DESCRIPTION: usize = 3;

/// A block of the file.
#[derive(Clone)]
struct Block {
    size: i64,
    /// Description. The block is shown in the color of unused data if it begins with "[".
    msg: PStr,
    /// Text of the tool tip in HTML. It is empty if another block has already added it.
    tip: Vec<u8>,
    flags: i64,
    /// Number of the tool tip: all blocks with the same one are highlighted together.
    tip_num: Option<usize>,
    ifd: Option<String>,
}

/// `$$self{HTML_DUMP}`: blocks of the file with their descriptions.
// @perl Image::ExifTool::HtmlDump::new (not needed)
#[derive(Default)]
pub struct HtmlDump {
    /// `Error`: message to show instead of the dump.
    pub error: Option<PStr>,
    /// `Block`: blocks by their position in the file.
    blocks: BTreeMap<i64, Vec<Block>>,
    /// `TipNum`: number of the last tool tip.
    tip_num: usize,
}

impl HtmlDump {
    /// `$dump->Add($start, $size, $msg, $tip, $flags, $ifd)`: add a block to the dump.
    ///
    /// The tip "SAME" stands for the tip of the previous block. Flags: 1 begins a new line, 2
    /// prints the address in red, 4 marks maker notes data, 8 limits the length of the block,
    /// 0x10 allows double references.
    ///
    /// @perl Image::ExifTool::HtmlDump::Add
    pub fn add(&mut self, start: i64, size: i64, msg: &str, tip: Option<&str>, flags: i64, ifd: Option<&str>) {
        self.add_bytes(start, size, msg.as_bytes(), tip.map(str::as_bytes), flags, ifd);
    }

    /// Like [`add`](Self::add), for a message and a tip that may contain any bytes.
    pub fn add_bytes(
        &mut self,
        start: i64,
        size: i64,
        msg: &[u8],
        tip: Option<&[u8]>,
        flags: i64,
        ifd: Option<&str>,
    ) {
        let mut html = Vec::new();
        if tip != Some(b"SAME") {
            // use message as first line of tip, and make bold unless in brackets
            match msg.first() {
                Some(b'[' | b'(') => html.extend_from_slice(msg),
                _ => html.extend_from_slice(&[b"<b>", msg, b"</b>"].concat()),
            }
            if let Some(tip) = tip {
                html.extend_from_slice(b"<br>");
                for &b in escape_html(&tip.into()).iter() {
                    match b {
                        b'\n' => html.extend_from_slice(b"<br>"),
                        _ => html.push(b),
                    }
                }
            }
            // add size if not already done
            if !html.windows(9).any(|s| s == b"<br>Size:") {
                html.extend_from_slice(format!("<br>({size} bytes)").as_bytes());
            }
            self.tip_num += 1;
        }
        self.blocks.entry(start).or_default().push(Block {
            size,
            msg: msg.into(),
            tip: html,
            flags,
            tip_num: Some(self.tip_num),
            ifd: ifd.filter(|s| !s.is_empty() && *s != "0").map(str::to_string),
        });
    }

    /// `$dump->Print($raf, $dataPt, $dataPos, $outfile, $level, $title)`: write the page.
    /// `data` is a part of the file that is in memory, and `pos` its position: addresses are
    /// relative to it. The `level` (1 to 3) limits the size of the blocks. Returns false if there
    /// was nothing to dump. The error is what couldn't be read (`$$dump{ERROR}`).
    ///
    /// @perl Image::ExifTool::HtmlDump::Print
    pub fn print(
        &mut self,
        raf: &Raf,
        data: Option<PStr>,
        pos: i64,
        out: &OutFile,
        level: f64,
        title: &PStr,
    ) -> Result<bool, PStr> {
        let title = if title.is_empty() { "HtmlDump".into() } else { escape_html(title) };
        let tell = raf.tell();
        if !raf.seek(0, 2) {
            return Err("Seek error".into());
        }
        let data = data.unwrap_or_default();
        let source = Source { raf, data_end: pos + data.len() as i64, data, data_pos: pos, file_len: raf.tell() };
        // set dump size limits (limits are 4x smaller if bit 0x08 set in flags)
        let limit = if level <= 1.0 {
            1024
        } else if level <= 2.0 {
            16384
        } else {
            256 * 1024 * 1024 // never dump bigger than 256 MB
        };
        let mut page = Page { limit, ..Page::default() };
        // only do dump if we didn't have a serious error
        if self.error.is_none() {
            page.add_blocks(&self.blocks, &source);
        }
        page.close_all();
        raf.seek(tell, 0);

        // write output HTML file
        let mut html = Vec::new();
        html.extend_from_slice(pdata!("$HtmlDump.pm/htmlHeader1").text().as_bytes());
        html.extend_from_slice(&title);
        let done = !page.columns[ADDRESS].html.is_empty();
        if done {
            page.write(&mut html);
        } else {
            html.extend_from_slice(&title);
            html.extend_from_slice(b"</title></head><body>\n");
            match &self.error {
                Some(e) => html.extend_from_slice(e),
                None => html.extend_from_slice(b"No EXIF or TIFF information found in image"),
            }
            html.push(b'\n');
        }
        html.extend_from_slice(b"</body></html>\n");
        out.write(&html);
        match page.failed.filter(|msg| !msg.is_empty()) {
            Some(msg) => Err(msg.iter().copied().filter(|b| !matches!(b, b'(' | b')')).collect::<Vec<u8>>().into()),
            None => Ok(done),
        }
    }

    /// `$dump->FinishTiffDump($et, $size)`: add the image data to the dump of a TIFF
    /// file. `size` is the length of the file.
    ///
    /// @perl Image::ExifTool::HtmlDump::FinishTiffDump
    pub fn finish_tiff_dump(&mut self, et: &mut ExifTool, size: i64) {
        // add TIFF data to html dump
        for (tag, size_tag) in OFFSET_PAIRS {
            let info = et.get_info_for(&[tag]);
            if info.is_empty() {
                continue;
            }
            let hack = et.tag_info.get(tag.as_bytes()).is_some_and(|t| t.flag("PanasonicHack"));
            if tag == "StripOffsets" && hack && self.add_panasonic_data(et, &info) {
                continue;
            }
            // loop through all offsets tags
            for (key, offsets) in &info {
                let group = et.get_group(key, 1);
                // use same instance number as $tag
                let instance = key.iter().position(|&b| b == b' ').map_or(&b""[..], |i| &key[i..]);
                let sizes = et.with_options(&[("Group1", (&group).into())], |et| et.get_info_for(&[size_tag]));
                let Some(sizes) = sizes.get([size_tag.as_bytes(), instance].concat()).filter(|v| v.truthy()) else {
                    continue;
                };
                // ignore primary MPImage (this is the whole JPEG)
                if tag == "MPImageStart" && offsets.to_pstr() == "0" {
                    continue;
                }
                let msg = format!("{}:{tag}", group.to_text());
                self.add_data(&msg, integers(offsets), integers(sizes));
            }
        }
        // find offset of last dumped information, and dump any unknown trailer
        let ends = self.blocks.iter().flat_map(|(start, list)| list.iter().map(|b| start.saturating_add(b.size)));
        let last = ends.max().unwrap_or(0).max(0);
        let diff = size - last;
        if diff > 0 && (last != 0 || et.options.unknown.truthy()) {
            if diff > 1 || size & 1 != 0 {
                self.add(last, diff, "[unknown data]", Some(&format!("Size: {diff} bytes")), LIMIT, None);
            } else {
                self.add(last, diff, "[trailing pad byte]", None, LIMIT, None);
            }
        }
    }

    /// Panasonic hack: StripOffsets is not valid for Panasonic RW2 files, and StripRowBytes is
    /// not valid for some RAW images. Returns false if the position of the data isn't known.
    fn add_panasonic_data(&mut self, et: &mut ExifTool, info: &Info) -> bool {
        // use RawDataOffset instead if available since it is valid in RW2
        let raw = et.get_info_for(&["RawDataOffset"]);
        let info = if raw.is_empty() { info } else { &raw };
        let (Some((_, offset)), Some(raf)) = (info.iter().next(), et.raf.clone()) else { return false };
        let text = offset.to_pstr();
        // ignore StripByteCounts and assume raw data runs to the end of file
        if info.len() != 1 || text.is_empty() || !text.iter().all(u8::is_ascii_digit) {
            return false;
        }
        let offset = offset.to_int();
        let pos = raf.tell();
        raf.seek(0, 2); // seek to end
        let len = raf.tell() - offset;
        raf.seek(pos, 0);
        if len > 0 {
            self.add(offset, len, "(Panasonic raw data)", Some(&format!("Size: {len} bytes")), LIMIT, None);
        }
        len > 0
    }

    /// Add blocks of image data. `name` is the name of the tag for the offsets with its group.
    fn add_data(&mut self, name: &str, mut offsets: Vec<i64>, mut sizes: Vec<i64>) {
        let name = match ["Offsets", "Offset", "Start"].iter().find_map(|s| name.strip_suffix(s)) {
            Some(name) => format!("{name} "),
            None => name.to_string(),
        };
        let several = offsets.len() > 1;
        let count = offsets.len().min(sizes.len());
        let mut first = 0;
        let mut pad_bytes = 0;
        for i in 0..count {
            let (offset, size) = (offsets[i], sizes[i]);
            let mut end = offset.saturating_add(size);
            if i + 1 < count {
                let next = offsets[i + 1];
                // show data as contiguous if only normal pad bytes between blocks
                if end & 1 != 0 && end.saturating_add(1) == next {
                    end += 1;
                    pad_bytes += 1; // count them
                }
                if end == next {
                    // combine these two blocks
                    sizes[i + 1] = sizes[i + 1].saturating_add(next - offset);
                    offsets[i + 1] = offset;
                    continue;
                }
            }
            let mut msg = name.clone();
            if several {
                if first != i {
                    msg += &format!("{first}-");
                }
                msg += &format!("{i} ");
                first = i + 1;
            }
            let mut tip = format!("Size: {size} bytes");
            if pad_bytes != 0 {
                tip += &format!(", incl. {pad_bytes} pad bytes");
            }
            self.add(offset, size, &format!("({msg}data)"), Some(&tip), LIMIT, None);
        }
    }
}

/// All indirectly referenced TIFF data tags: offset and length.
const OFFSET_PAIRS: [(&str, &str); 13] = [
    ("StripOffsets", "StripByteCounts"),
    ("TileOffsets", "TileByteCounts"),
    ("FreeOffsets", "FreeByteCounts"),
    ("ThumbnailOffset", "ThumbnailLength"),
    ("PreviewImageStart", "PreviewImageLength"),
    ("JpgFromRawStart", "JpgFromRawLength"),
    ("OtherImageStart", "OtherImageLength"),
    ("PreviewJXLStart", "PreviewJXLLength"),
    ("ImageOffset", "ImageByteCount"),
    ("AlphaOffset", "AlphaByteCount"),
    ("MPImageStart", "MPImageLength"),
    ("IDCPreviewStart", "IDCPreviewLength"),
    ("SamsungRawPointersOffset", "SamsungRawPointersLength"),
];

/// The numbers in a list (long lists may be SCALAR references). Offsets that are too large are
/// limited, but stay after all others.
fn integers(list: &Sv) -> Vec<i64> {
    const MAX: i64 = 1 << 62;
    let text = if list.is_ref() { list.data() } else { list.to_pstr() };
    let number = |s: &[u8]| {
        let n = Sv::from(s).numify();
        if n.to_num() > MAX as f64 { MAX } else { n.to_int() }
    };
    text.split(|b| b.is_ascii_whitespace()).filter(|s| !s.is_empty()).map(number).collect()
}

/// The file, of which a part may be in memory.
struct Source<'a> {
    raf: &'a Raf,
    data: PStr,
    data_pos: i64,
    data_end: i64,
    file_len: i64,
}

/// Data of a block. If the block is long, this is only its start and its end.
struct Loaded {
    data: Vec<u8>,
    /// Size of the block, which is changed if it isn't completely in the file.
    len: i64,
    /// Position where the block should end.
    end: i64,
    /// Number of bytes available, for each error.
    errors: Vec<i64>,
}

impl Source<'_> {
    fn load(&self, start: i64, len: i64, limit: i64) -> Loaded {
        let mut block = Loaded { data: Vec::new(), len, end: 0, errors: Vec::new() };
        // loop until we read the value properly
        for _ in 0..2 {
            block.end = start.saturating_add(block.len);
            let len = block.len;
            // only load as much of the block as we are going to dump
            // (read 32 more bytes than necessary just in case there
            // is only one skipped line that we decide to print)
            let size = if len > limit + 32 { limit / 2 + 16 } else { len };
            if start >= self.data_pos && block.end <= self.data_end {
                let pos = start - self.data_pos;
                block.data = substr(&self.data, pos, size).to_vec();
                if len != size {
                    block.data.extend_from_slice(substr(&self.data, pos + len - size, size));
                }
                break;
            }
            block.data = self.read(start, size);
            if block.data.len() as i64 != size {
                block.len = block.data.len() as i64;
                block.errors.push(block.len);
                break;
            }
            if len == size {
                break;
            }
            // read end of block
            let rest = self.read(start + len - size, size);
            if rest.len() as i64 == size {
                block.data.extend_from_slice(&rest);
                break;
            }
            // reset length to the actual length of available data
            block.len = self.file_len - start;
            block.errors.push(block.len);
        }
        block
    }

    /// Read from the file. The result is shorter if there is less data.
    fn read(&self, pos: i64, size: i64) -> Vec<u8> {
        match self.raf.seek(pos, 0) {
            true => self.raf.read(size).to_vec(),
            false => Vec::new(),
        }
    }
}

/// Elements in the columns: color of the address, background for a range of the file, and an
/// anchor for each block.
#[derive(Clone, Copy, PartialEq)]
enum Element {
    Foreground,
    Background,
    Anchor,
}

/// A column of the page.
#[derive(Default)]
struct Column {
    html: Vec<u8>,
    /// `Open`: the open elements with their start tags.
    open: Vec<(Element, String)>,
    /// `Closed`: elements that were only closed because an element around them ends. They are
    /// opened again when another element is opened or closed.
    closed: Vec<(Element, String)>,
}

impl Column {
    /// `Open($id, $element)`: open an element, or only close the one that is open if the start
    /// tag is empty.
    ///
    /// @perl Image::ExifTool::HtmlDump::Open
    fn set(&mut self, id: Element, tag: &str) {
        match self.open.iter().find(|(e, _)| *e == id) {
            Some((_, old)) if old == tag => return, // already open
            Some(_) => self.close_to(id),
            // already closed and nothing to reopen
            None if tag.is_empty() && self.closed.is_empty() => return,
            None => self.closed.retain(|(e, _)| *e != id),
        }
        // re-open temporarily closed elements
        while let Some((id, tag)) = self.closed.pop() {
            self.push(id, tag);
        }
        if !tag.is_empty() {
            self.push(id, tag.to_string());
        }
    }

    /// `Open($id, 0)`: close an element without reopening the temporarily closed ones.
    fn close(&mut self, id: Element) {
        if self.open.iter().any(|(e, _)| *e == id) {
            self.close_to(id);
        }
    }

    fn push(&mut self, id: Element, tag: String) {
        self.html.extend_from_slice(tag.as_bytes());
        self.open.push((id, tag));
    }

    /// Close everything down to this element.
    fn close_to(&mut self, id: Element) {
        while let Some((e, tag)) = self.open.pop() {
            self.end_tag(&tag);
            if e == id {
                break;
            }
            // add this to the temporarily closed list
            // (because we really didn't want to close it)
            self.closed.push((e, tag));
        }
    }

    fn end_tag(&mut self, tag: &str) {
        let name = tag.trim_start_matches('<').split_ascii_whitespace().next().unwrap_or_default();
        self.html.extend_from_slice(format!("</{name}>").as_bytes());
    }
}

/// A range of the file with an own background.
struct Span {
    class: String,
    /// Position relative to the data in memory.
    start: i64,
    end: i64,
}

/// Background at a position of the file.
#[derive(Default)]
struct Background {
    /// Start tag (empty if there is no background).
    tag: String,
    /// Position where the first of the ranges ends.
    end: i64,
    /// Start tag for the ranges that continue there.
    rest: String,
    /// All of this is valid up to this position.
    until: i64,
}

/// The page while it is being made.
#[derive(Default)]
struct Page {
    /// `Cols`
    columns: [Column; 4],
    /// `Limit`: maximum size of a block.
    limit: i64,
    /// `@bkgSpan`, `$bkgStart`, `$bkgEnd`: ranges that have a background.
    spans: Vec<Span>,
    span_start: i64,
    span_end: i64,
    /// `MSpanList`: tool tips of these ranges.
    span_tips: Vec<usize>,
    /// Index of the tool tip in the page by the number of the tip.
    names: Vec<Option<usize>>,
    /// Number of indexes used.
    count: usize,
    /// `TipList`: tool tips by index.
    tips: BTreeMap<usize, Vec<u8>>,
    /// `A`: the last block had the first of two colors.
    alternate: bool,
    /// `Cont`: the last line continues.
    unfinished: bool,
    /// `Msg`: this line already has a description.
    has_msg: bool,
    /// Description of the last block that couldn't be read.
    failed: Option<PStr>,
}

impl Page {
    /// Add all blocks, and what is between them.
    fn add_blocks(&mut self, blocks: &BTreeMap<i64, Vec<Block>>, source: &Source) {
        let list: Vec<(i64, &Vec<Block>)> = blocks.iter().map(|(pos, list)| (*pos, list)).collect();
        let mut pos = 0;
        let mut was_unused = None;
        let mut next = 0;
        while next <= list.len() {
            let (start, parts) = match list.get(next) {
                Some(&(start, parts)) => (start, Some(parts)),
                // finish last bkg block
                None if self.span_end != 0 && pos < self.span_end && was_unused.is_none() => (self.span_end, None),
                None => break,
            };
            let start = start.min(source.file_len); // handle case of bad start offset
            let len = start.saturating_sub(pos);
            if len > 0 && was_unused != Some(true) {
                // we have a unused bytes before this data block
                // (dump the data block next time around)
                // split unused data into 2 blocks if it spans end of a bkg block
                let end = match was_unused {
                    None => self.next_span_end(pos, len, source.data_pos),
                    Some(_) => None,
                };
                // avoid re-dumping unused bytes if we get a read error
                was_unused = Some(end.is_none());
                let len = end.map_or(len, |end| end - pos);
                let msg = if len > 1 { format!("[unused {len} bytes]").into() } else { "[pad byte]".into() };
                let flags = CONTINUE | LIMIT;
                let unused = Block { size: len, msg, tip: Vec::new(), flags, tip_num: None, ifd: None };
                let following = list.get(next);
                self.add_block(&unused, pos, &mut pos, true, following.copied(), source);
                continue;
            }
            was_unused = None;
            next += 1;
            for (i, block) in parts.into_iter().flatten().enumerate() {
                let last = parts.is_some_and(|p| i + 1 == p.len());
                self.add_block(block, start, &mut pos, last, list.get(next).copied(), source);
            }
        }
    }

    /// Position in the file of the first background block that ends within unused data.
    fn next_span_end(&self, pos: i64, len: i64, data_pos: i64) -> Option<i64> {
        if self.span_end == 0 {
            return None;
        }
        let inside = |s: &&Span| pos < s.end + data_pos && pos + len > s.end + data_pos;
        // (the end is relative to the data, and it isn't used if this happens to be 0)
        let mut end = 0;
        for span in self.spans.iter().filter(inside) {
            if end == 0 || end >= span.end {
                end = span.end;
            }
        }
        (end != 0).then_some(end + data_pos)
    }

    /// Dump a block that begins at `start`. `pos` is the end of what was already dumped, and
    /// `next` are the blocks at the next position. `is_last` tells if this is the last block
    /// at its position.
    fn add_block(
        &mut self,
        block: &Block,
        start: i64,
        pos: &mut i64,
        is_last: bool,
        next: Option<(i64, &Vec<Block>)>,
        source: &Source,
    ) {
        if block.size <= 0 {
            return;
        }
        let index = self.tip_index(block.tip_num);
        let rel = start.saturating_sub(source.data_pos);
        if block.flags & (MAKER_NOTES | NESTED) != 0 {
            self.add_span(block, index, rel);
            return;
        }
        let loaded = source.load(start, block.size, self.limit);
        if !loaded.errors.is_empty() {
            self.failed = Some(block.msg.clone());
        }
        if !block.tip.is_empty() {
            let mut tip = block.tip.clone();
            for n in &loaded.errors {
                tip.extend_from_slice(format!("<br>Error: Only {n} bytes available!").as_bytes());
            }
            self.tips.insert(index, tip);
        }
        if loaded.data.is_empty() {
            return;
        }
        // set flag to continue this line if next block is contiguous
        let mut flags = block.flags;
        if let Some((next_start, list)) = next.filter(|_| is_last) {
            if loaded.end == next_start || (loaded.end < next_start && loaded.end >= *pos) {
                let next_flags = list.first().map_or(0, |b| b.flags);
                if (flags | next_flags) & LINE_START == 0 {
                    flags |= CONTINUE;
                }
            }
        }
        self.dump_table(Part {
            pos: rel,
            data: &loaded.data,
            msg: &block.msg,
            index,
            flags,
            len: loaded.len,
            end_pos: *pos - source.data_pos,
            ifd: block.ifd.as_deref(),
        });
        *pos = loaded.end.max(*pos);
    }

    /// Generate same name for all blocks indexed by this tooltip.
    fn tip_index(&mut self, tip_num: Option<usize>) -> usize {
        if let Some(i) = tip_num.and_then(|n| *self.names.get(n)?) {
            return i;
        }
        let index = self.count;
        self.count += 1;
        if let Some(n) = tip_num {
            if self.names.len() <= n {
                self.names.resize(n + 1, None);
            }
            self.names[n] = Some(index);
        }
        index
    }

    /// Set the background of a block that contains other blocks.
    fn add_span(&mut self, block: &Block, index: usize, start: i64) {
        let mut class = format!("t{index}");
        if block.flags & MAKER_NOTES != 0 {
            class += " M";
        }
        if let Some(ifd) = &block.ifd {
            class = format!("{class} {ifd}");
        }
        let end = start.saturating_add(block.size);
        self.spans.push(Span { class, start, end });
        if self.span_start == 0 || self.span_start >= start {
            self.span_start = start;
        }
        if self.span_end == 0 || self.span_end <= end {
            self.span_end = end;
        }
        self.span_tips.push(index);
    }

    /// Get the background at a position.
    fn background(&self, pos: i64) -> Background {
        let mut b = Background { end: i64::MAX, until: i64::MAX, ..Background::default() };
        let mut classes: Vec<&Span> = Vec::new();
        if (self.span_start..self.span_end).contains(&pos) {
            b.until = self.span_end;
            for span in &self.spans {
                if (span.start..span.end).contains(&pos) {
                    b.end = b.end.min(span.end);
                    classes.push(span);
                } else if span.start > pos {
                    b.until = b.until.min(span.start);
                }
            }
            b.until = b.until.min(b.end);
        } else if pos < self.span_start {
            b.until = self.span_start;
        }
        let tag = |list: Vec<&str>| match list.is_empty() {
            true => String::new(),
            false => format!("<span class='{}'>", list.join(" ")),
        };
        b.tag = tag(classes.iter().map(|s| &s.class[..]).collect());
        b.rest = tag(classes.iter().filter(|s| s.end != b.end).map(|s| &s.class[..]).collect());
        b
    }

    /// Open or close an element in two columns.
    fn set(&mut self, id: Element, tag: &str) {
        self.columns[HEX].set(id, tag);
        self.columns[TEXT].set(id, tag);
    }

    /// Add text to a column.
    fn put(&mut self, column: usize, text: impl AsRef<[u8]>) {
        self.columns[column].html.extend_from_slice(text.as_ref());
    }

    fn new_line(&mut self) {
        for c in &mut self.columns {
            c.html.push(b'\n');
        }
    }

    fn close_all(&mut self) {
        for c in &mut self.columns {
            while let Some((_, tag)) = c.open.pop() {
                c.end_tag(&tag);
            }
            c.closed.clear();
        }
    }

    /// Dump a block of data in HTML table form.
    ///
    /// @perl Image::ExifTool::HtmlDump::DumpTable
    fn dump_table(&mut self, part: Part) {
        let Part { pos, len, flags, .. } = part;
        // display double-reference addresses in red
        let mut double = part.end_pos != 0 && pos < part.end_pos;
        let mut color = if double || flags & RED != 0 { "<span class=V>" } else { "" };
        let mut id = self.block_class(part.msg, double);
        let anchor = |id: char| match part.ifd {
            Some(ifd) => format!("<a name=t{} class='{id} {ifd}'>", part.index),
            None => format!("<a name=t{} class={id}>", part.index),
        };
        let mut name = anchor(id);
        let mut msg = match part.msg {
            b"" => Vec::new(),
            msg => [name.as_bytes(), msg, b"</a>"].concat(),
        };
        // use base-relative offsets from now on
        let mut cols = 0;
        let mut p = pos;
        if self.unfinished {
            cols = pos & 0x0f;
            self.put(HEX, if cols == 8 { "  " } else { " " });
        } else {
            self.columns[ADDRESS].set(Element::Foreground, color);
            self.columns[DESCRIPTION].set(Element::Foreground, "");
            self.put(ADDRESS, address(pos));
            if flags & LINE_START == 0 && pos & 0x0f != 0 {
                self.set(Element::Background, ""); // don't underline white space
                cols = pos & 0x0f;
                let width = 3 * cols + i64::from(cols > 7);
                self.put(HEX, " ".repeat(width as usize));
                self.put(TEXT, " ".repeat(cols as usize));
            }
        }
        let mut skipped = 0;
        let mut back = self.background(p);
        // loop through each column of hex numbers
        loop {
            if p >= back.until {
                back = self.background(p);
            }
            self.set(Element::Background, &back.tag);
            self.set(Element::Anchor, &name);
            self.put_byte(substr(part.data, p - pos - skipped, 1).first().copied());
            p += 1;
            cols += 1;
            let done = p - pos >= len;
            // close necessary elements
            if p == back.end {
                if done {
                    // close without reopening if closing anchor later
                    self.columns[HEX].close(Element::Background);
                    self.columns[TEXT].close(Element::Background);
                } else {
                    self.set(Element::Background, &back.rest);
                }
            }
            if double && p >= part.end_pos {
                double = false;
                id = next_class(id);
                // (ExifTool doesn't change it if there is the name of an IFD)
                if part.ifd.is_none() {
                    name = anchor(id);
                }
                color = "";
                self.columns[ADDRESS].set(Element::Foreground, color);
            }
            if done {
                self.set(Element::Anchor, ""); // close our anchor
                break;
            }
            if cols < 16 {
                self.put(HEX, if cols == 8 { "  " } else { " " });
                continue;
            } else if flags & LINE_START != 0 && cols < len {
                self.put(HEX, " ");
                continue; // put it all on one line
            }
            if !self.has_msg {
                self.put(DESCRIPTION, std::mem::take(&mut msg));
            }
            self.new_line();
            self.has_msg = false;
            // limit data length if specified
            let lines = self.lines_to_skip(flags, p - pos, len);
            if lines > 1 {
                self.snip(lines);
                p += lines * 16;
                skipped += len - part.data.len() as i64;
            }
            self.put(ADDRESS, address(p));
            cols = 0;
        }
        if !msg.is_empty() {
            if self.has_msg {
                self.put(DESCRIPTION, " ");
            }
            self.put(DESCRIPTION, &msg);
        }
        // continue on same line?
        self.unfinished = flags & CONTINUE != 0 && cols < 16;
        if self.unfinished {
            self.has_msg |= !msg.is_empty();
        } else {
            self.new_line();
            self.has_msg = false;
        }
    }

    /// Class of the anchors for a block: "U" for unused data, otherwise two colors alternate
    /// ("V" and "X" for data that was already dumped, "W" and "Y" for others).
    fn block_class(&mut self, msg: &[u8], double: bool) -> char {
        if msg.starts_with(b"[") {
            return 'U';
        }
        self.alternate = !self.alternate;
        let id = if self.alternate { 'V' } else { 'X' };
        if double {
            id
        } else {
            next_class(id)
        }
    }

    fn put_byte(&mut self, byte: Option<u8>) {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let b = byte.unwrap_or(0);
        let hex = [DIGITS[usize::from(b >> 4)], DIGITS[usize::from(b & 0x0f)]];
        self.columns[HEX].html.extend_from_slice(&hex);
        // make the character HTML-friendly
        let text = &mut self.columns[TEXT].html;
        match byte {
            Some(b'&') => text.extend_from_slice(b"&amp;"),
            Some(b'>') => text.extend_from_slice(b"&gt;"),
            Some(b'<') => text.extend_from_slice(b"&lt;"),
            Some(b @ 0x20..=0x7e) => text.push(b),
            Some(_) => text.push(b'.'),
            None => (),
        }
    }

    /// Number of lines that aren't shown at a position in a block of `len` bytes. (It is no use
    /// just cutting out one line.)
    fn lines_to_skip(&self, flags: i64, pos: i64, len: i64) -> i64 {
        let div = if flags & LIMIT != 0 { 4 } else { 1 };
        let limit = self.limit / (2 * div) - 16;
        match pos > limit && len - pos > limit {
            true => (len - pos - limit) / 16,
            false => 0,
        }
    }

    /// Add a line for lines that aren't shown.
    fn snip(&mut self, lines: i64) {
        self.set(Element::Background, ""); // no underline
        let note = format!("[snip {lines} lines]");
        let indent = (48usize.saturating_sub(note.len())) / 2;
        let note = format!("{}{note}", " ".repeat(indent));
        self.put(ADDRESS, "  ...\n");
        self.put(HEX, format!("{note:<48}\n"));
        self.put(TEXT, "     [snip]     \n");
        self.put(DESCRIPTION, "\n");
    }

    /// Write the rest of the page after its title.
    ///
    /// @perl Image::ExifTool::HtmlDump::Write
    fn write(&self, out: &mut Vec<u8>) {
        let mut put = |s: &[u8]| out.extend_from_slice(s);
        put(pdata!("$HtmlDump.pm/htmlHeader2").text().as_bytes());
        for (i, tip) in self.span_tips.iter().enumerate() {
            put(format!("mspan[{i}] = \"t{tip}\";\n").as_bytes());
        }
        put(pdata!("$HtmlDump.pm/htmlHeader3").text().as_bytes());
        put(&self.columns[ADDRESS].html);
        for (column, attr) in [(HEX, ""), (TEXT, " class=c2"), (DESCRIPTION, "")] {
            put(format!("</pre></td><td{attr} valign=\"top\">").as_bytes());
            put(pdata!("$HtmlDump.pm/preMouse").text().as_bytes());
            put(&self.columns[column].html);
        }
        put(b"</pre></td></tr></table>\n<div id=tb class=tb> </div>\n");
        for (i, tip) in &self.tips {
            put(format!("<div id=p{i} class=tt>").as_bytes());
            put(tip);
            put(b"</div>\n");
        }
    }
}

/// A block of data for the table.
struct Part<'a> {
    /// Position relative to the data in memory.
    pos: i64,
    data: &'a [u8],
    msg: &'a [u8],
    /// Index of the tool tip.
    index: usize,
    flags: i64,
    /// Full block length (actual data may be shorter).
    len: i64,
    /// End of the data that was already dumped.
    end_pos: i64,
    ifd: Option<&'a str>,
}

/// `++$id` for the class of an anchor.
fn next_class(id: char) -> char {
    char::from(id as u8 + 1)
}

fn address(pos: i64) -> String {
    match pos {
        ..0 => format!("-{:04x}", pos.unsigned_abs()),
        _ => format!("{:>5}", format!("{pos:04x}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // (the expected text is the output of ExifTool)
    #[test]
    fn columns() {
        let data: Vec<u8> = (0x20..0x80).collect();
        let mut dump = HtmlDump::default();
        dump.add(0, 8, "TIFF header", Some("Byte order: Little endian"), 0, None);
        let tip = "Tag ID: 0x010f\nSize: 5 bytes";
        dump.add(10, 12, "IFD0-00 <span class=H>Make</span>", Some(tip), 1, Some("ifd0"));
        dump.add(24, 20, "Maker notes", None, 4, None);
        dump.add(26, 4, "IFD", Some("a<b"), 0, None);
        dump.add(40, 24, "(MPF data)", Some("Size: 24 bytes"), 8, None);
        dump.add(60, 4, "again", None, 0, None);
        dump.add(90, 10, "Make value", Some("SAME"), 0, None);
        let out = OutFile::mem();
        // (the last block isn't completely in the file)
        assert_eq!(dump.print(&Raf::from_data(data), None, 0, &out, 1.0, &"Test".into()).unwrap_err(), "Make value");
        let html = out.data().to_text().replace(pdata!("$HtmlDump.pm/preMouse").text(), "<pre>");
        assert!(html.contains("\nmspan[0] = \"t4\";\n\n// End --->"));
        assert_eq!(html.split_once("<tr>").unwrap().1, COLUMNS);
    }

    const COLUMNS: &str = r##"<td valign='top'><pre> 0000
 0008
 0010
 0016
 0020
 0030
<span class=V> 003c</span>
 0040
 0050
</pre></td><td valign="top"><pre><a name=t0 class=W>20 21 22 23 24 25 26 27</a>
                         <a name=t1 class=U>28 29</a> <a name=t2 class='Y ifd0'>2a 2b 2c 2d 2e 2f
30 31 32 33 34 35</a>
                  <a name=t3 class=U>36 37</a>  <span class='t4 M'><a name=t5 class=U>38 39</a> <a name=t6 class=W>3a 3b 3c 3d</a> <a name=t7 class=U>3e 3f
40 41 42 43 44 45 46 47</a>  <a name=t8 class=Y>48 49 4a 4b</a></span><a name=t8 class=Y> 4c 4d 4e 4f
50 51 52 53 54 55 56 57  58 59 5a 5b 5c 5d 5e 5f</a>
                                     <a name=t9 class=V>5c 5d 5e 5f</a>
<a name=t10 class=U>60 61 62 63 64 65 66 67  68 69 6a 6b 6c 6d 6e 6f
70 71 72 73 74 75 76 77  78 79</a> <a name=t9 class=Y>7a 7b 7c 7d 7e 7f</a>
</pre></td><td class=c2 valign="top"><pre><a name=t0 class=W> !"#$%&amp;'</a>
        <a name=t1 class=U>()</a><a name=t2 class='Y ifd0'>*+,-./
012345</a>
      <a name=t3 class=U>67</a><span class='t4 M'><a name=t5 class=U>89</a><a name=t6 class=W>:;&lt;=</a><a name=t7 class=U>&gt;?
@ABCDEFG</a><a name=t8 class=Y>HIJK</a></span><a name=t8 class=Y>LMNO
PQRSTUVWXYZ[\]^_</a>
            <a name=t9 class=V>\]^_</a>
<a name=t10 class=U>`abcdefghijklmno
pqrstuvwxy</a><a name=t9 class=Y>z{|}~.</a>
</pre></td><td valign="top"><pre><a name=t0 class=W>TIFF header</a>
<a name=t1 class=U>[unused 2 bytes]</a>
<a name=t2 class='Y ifd0'>IFD0-00 <span class=H>Make</span></a>
<a name=t3 class=U>[unused 2 bytes]</a> <a name=t5 class=U>[unused 2 bytes]</a> <a name=t6 class=W>IFD</a>
<a name=t7 class=U>[unused 10 bytes]</a>
<a name=t8 class=Y>(MPF data)</a>
<a name=t9 class=V>again</a>
<a name=t10 class=U>[unused 26 bytes]</a>
<a name=t9 class=Y>Make value</a>
</pre></td></tr></table>
<div id=tb class=tb> </div>
<div id=p0 class=tt><b>TIFF header</b><br>Byte order: Little endian<br>(8 bytes)</div>
<div id=p2 class=tt><b>IFD0-00 <span class=H>Make</span></b><br>Tag ID: 0x010f<br>Size: 5 bytes</div>
<div id=p6 class=tt><b>IFD</b><br>a&lt;b<br>(4 bytes)</div>
<div id=p8 class=tt>(MPF data)<br>Size: 24 bytes</div>
<div id=p9 class=tt><b>again</b><br>(4 bytes)</div>
</body></html>
"##;

    #[test]
    fn image_data() {
        let list = |offsets: &[i64], sizes: &[i64]| {
            let mut dump = HtmlDump::default();
            dump.add_data("IFD0:StripOffsets", offsets.to_vec(), sizes.to_vec());
            let text = |b: &Block| format!("{} {} {}", b.size, b.msg, String::from_utf8_lossy(&b.tip));
            dump.blocks.iter().flat_map(|(pos, l)| l.iter().map(move |b| format!("{pos}: {}", text(b)))).collect::<Vec<_>>()
        };
        assert_eq!(list(&[10], &[5]), ["10: 5 (IFD0:Strip data) (IFD0:Strip data)<br>Size: 5 bytes"]);
        // contiguous strips are combined, also if there are pad bytes between them
        assert_eq!(
            list(&[10, 16, 20, 40, 60], &[5, 4, 4, 4]),
            [
                "10: 14 (IFD0:Strip 0-2 data) (IFD0:Strip 0-2 data)<br>Size: 14 bytes, incl. 1 pad bytes",
                "40: 4 (IFD0:Strip 3 data) (IFD0:Strip 3 data)<br>Size: 4 bytes, incl. 1 pad bytes",
            ]
        );
    }
}
