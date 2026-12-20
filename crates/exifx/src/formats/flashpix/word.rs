// SPDX-License-Identifier: GPL-3.0-or-later
//! Microsoft Word documents.
//!
//! The WordDocument stream begins with a File Information Block (FIB). It has the positions of
//! other information in one of two other streams, the "document tables".

use crate::engine::binary::{get16u, get32u};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::{num, PStr, Sv};

/// Convert Microsoft DTTM structure to date/time ("0000:00:00 00:00:00" for zero date/time).
///
/// @perl Image::ExifTool::FlashPix::ConvertDTTM
pub(super) fn convert_dttm(val: &Sv) -> String {
    num::check_number(val, "$val", "right bitshift (>>)");
    if val.is_undef() {
        num::warn_undef_var("$val", "bitwise and (&)");
    }
    let number = num::to_uv_again(val);
    let bits = |shift: u32, mask: u64| number >> shift & mask;
    let year = (num::to_uv(val) >> 20 & 0x1ff) + if val.truthy() { 1900 } else { 0 };
    let (month, day, hour, min) = (bits(16, 0x0f), bits(11, 0x1f), bits(6, 0x1f), bits(0, 0x3f));
    // ExifTool 12.48 dropped the "Z" on the time here because a test .doc
    // file written by Word 2011 on Mac certainly used local time here
    format!("{year:04}:{month:02}:{day:02} {hour:02}:{min:02}:00")
}

/// Process WordDocument stream of MSWord doc file (ref 6).
///
/// @perl Image::ExifTool::FlashPix::ProcessWordDocument
pub(super) fn process_word_document(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let Some(data) = dir.data_pt.clone() else { return 0 };
    // validate the FIB signature
    if data.len() <= 2 || get16u(&data, 0) != 0xa5ec {
        et.warn_minor("Invalid FIB signature", 1);
        return 0;
    }
    et.process_binary_data(dir, table); // process FIB
    i64::from(process_table_offsets(et, &data).is_some())
}

/// Continue parsing the WordDocument stream until we find the FibRgFcLcb, and save the positions
/// that are needed from it. `None` if it isn't there.
fn process_table_offsets(et: &mut ExifTool, data: &PStr) -> Option<()> {
    let len = data.len() as i64;
    let count = |pos: i64| (pos + 2 <= len).then(|| get16u(data, pos));
    let mut pos = 32;
    pos += 2 + count(pos)? * 2; // read csw and skip fibRgW
    pos += 2 + count(pos)? * 4; // read cslw and skip fibRgLw
    let size = count(pos)? * 8; // read cbRgFcLcb
    pos += 2; // point to start of fibRgFcLcbBlob
    if pos + size > len {
        return None;
    }
    // save necessary entries for later processing of document table
    // (DOP, CommentBy, LastSavedBy)
    let offsets = [0xf8, 0x120, 0x238].into_iter().take_while(|off| off + 8 <= size);
    let offsets = offsets.flat_map(|off| [off, off + 4]).map(|off| get32u(data, pos + off).into()).collect();
    let table = table("FlashPix::DocTable");
    // extract ModifyDate if it exists
    et.handle_tag_with(table, "ModifyDate", Sv::Undef, Parms::at(data, pos + 0x2b8, 8));
    et.handle_tag(table, "TableOffsets", Sv::list(offsets)); // save for later
    Some(())
}

/// Key of a copy of a tag.
fn copy_key(tag: &str, copy: usize) -> PStr {
    if copy == 0 { tag.into() } else { format!("{tag} ({copy})").into() }
}

/// Raw value of a tag for the document with a number.
fn value_for_doc(et: &ExifTool, tag: &str, doc: &PStr) -> Option<Sv> {
    let values = (0..).map(|n| copy_key(tag, n)).map_while(|k| Some((et.value.get(&k)?.clone().defined()?, k)));
    values.into_iter().find(|(_, key)| doc_number(et, key) == *doc).map(|(val, _)| val)
}

/// Document number of a tag (empty for the main document).
fn doc_number(et: &ExifTool, key: &PStr) -> PStr {
    et.tag_extra.get(key).and_then(|e| e.g3.clone()).filter(PStr::truthy).unwrap_or_default()
}

/// Process Microsoft Word Document Table.
///
/// @perl Image::ExifTool::FlashPix::ProcessDocumentTable
pub(super) fn process_document_table(et: &mut ExifTool) {
    // loop through TableOffsets for each sub-document
    for i in 0.. {
        let key = copy_key("TableOffsets", i);
        let Some(offsets) = et.value.get(&key).cloned().and_then(Sv::defined) else { break };
        let doc = doc_number(et, &key);
        // get DocFlags for this sub-document
        let Some(flags) = value_for_doc(et, "DocFlags", &doc) else { continue };
        // get table for this sub-document
        let name = if flags.to_int() & 0x200 != 0 { "Table1" } else { "Table0" };
        let Some(data) = value_for_doc(et, name, &doc).map(|v| v.to_pstr()) else { continue };
        // extract DOP and LastSavedBy information from document table
        et.doc_num = Sv::Str(doc); // use same document number
        let table = table("FlashPix::DocTable");
        for (n, tag) in ["DOP", "CommentByBlock", "LastSavedByBlock"].into_iter().enumerate() {
            let (start, len) = (offsets.at(2 * n).to_int(), offsets.at(2 * n + 1).to_int());
            if len != 0 && start + len <= data.len() as i64 {
                et.handle_tag_with(table, tag, Sv::Undef, Parms::at(&data, start, len));
            }
        }
        et.doc_num = Sv::Undef;
    }
    // delete intermediate tags
    for tag in ["TableOffsets", "Table0", "Table1"] {
        for key in (0..).map(|n| copy_key(tag, n)) {
            if !et.value.get(&key).is_some_and(Sv::is_defined) {
                break;
            }
            et.delete_tag(&key);
        }
    }
}

/// Reads the texts in a block of the document table.
struct Texts {
    data: PStr,
    pos: i64,
    end: i64,
}

impl Texts {
    /// Read UTF-16 text after its length.
    fn read(&mut self, et: &mut ExifTool) -> Option<PStr> {
        if self.pos + 2 > self.end {
            return None;
        }
        let len = get16u(&self.data, self.pos) * 2;
        self.pos += 2;
        if self.pos + len > self.end {
            return None;
        }
        let text = et.decode(&self.data.substr(self.pos, len), "UTF16");
        self.pos += len;
        Some(text)
    }
}

/// Extract names of comment authors (ref 6).
///
/// @perl Image::ExifTool::FlashPix::ProcessCommentBy
pub(super) fn process_comment_by(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let mut texts = Texts { data: dir.data(), pos: dir.start(), end: dir.start() + dir.len() };
    et.verbose_dir(dir.name(), None, None);
    while texts.pos + 2 < texts.end {
        let Some(author) = texts.read(et) else { break };
        et.handle_tag(table, "CommentBy", author);
    }
    1
}

/// Extract last-saved-by names (ref 5).
///
/// @perl Image::ExifTool::FlashPix::ProcessLastSavedBy
pub(super) fn process_last_saved_by(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let mut texts = Texts { data: dir.data(), pos: dir.start(), end: dir.start() + dir.len() };
    if texts.pos + 6 > texts.end {
        return 0;
    }
    et.verbose_dir(dir.name(), None, None);
    let num = get16u(&texts.data, texts.pos + 2);
    texts.pos += 6;
    for _ in 0..num / 2 {
        let Some(author) = texts.read(et) else { break };
        let Some(path) = texts.read(et) else { break };
        et.handle_tag(table, "LastSavedBy", PStr::from([&author[..], b" (", &path, b")"].concat()));
    }
    1
}

#[cfg(test)]
mod tests {
    use crate::perl::Sv;

    #[test]
    fn convert_dttm() {
        // (from Perl)
        for (val, date) in [
            (0, "0000:00:00 00:00:00"),
            (1, "1900:00:00 00:01:00"),
            (0x6b8f_1a5d, "2084:15:03 09:29:00"),
            (0xffff_ffff, "2411:15:31 31:63:00"),
            (0x0123_4567, "1918:03:08 21:39:00"),
        ] {
            assert_eq!(super::convert_dttm(&Sv::Int(val)), date);
        }
    }
}
