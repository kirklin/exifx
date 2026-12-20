// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing tables of values at fixed positions.

use super::state::{HiddenData, PreviewInfo, LOAD_PREVIEW};
use super::values::write_rounded_value;
use crate::engine::binary::{format_size, read_value_count};
use crate::engine::binary_data::split_count;
use crate::engine::composite::get_composite_tag_info;
use crate::engine::dirinfo::DirInfo;
use crate::engine::dirs::TagLookup;
use crate::engine::table::{get_tag_table, Table};
use crate::engine::tag::{same_tag, TagId, TagRef};
use crate::engine::ExifTool;
use crate::perl::eval::Vars;
use crate::perl::{num, warn, PStr, Sv};
use crate::write::fixup::Fixup;

/// The new data of a directory.
struct NewData {
    table: Table,
    data: Vec<u8>,
    /// Original size (new values may extend the data).
    len: i64,
    /// Size of a value in the default format: the unit of the indices.
    increment: i64,
    default_format: PStr,
    /// Positions after values of variable length: tag ID, bytes to add, and format.
    var_offsets: Vec<(f64, i64, PStr)>,
}

/// Goes through [`NewData::var_offsets`] together with a sorted list of tags.
#[derive(Default)]
struct VarSize {
    next: usize,
    size: i64,
}

impl VarSize {
    /// Go to a tag, and get the number of bytes to add to its position.
    fn advance(&mut self, offsets: &[(f64, i64, PStr)], id: f64) -> i64 {
        while let Some((i, size, _)) = offsets.get(self.next).filter(|o| o.0 < id) {
            debug_assert!(*i < id);
            self.size = *size; // get accumulated variable size
            self.next += 1;
        }
        self.size
    }

    /// The format of a tag if it was changed by its `Hook`.
    fn format<'a>(&self, offsets: &'a [(f64, i64, PStr)], id: f64) -> Option<&'a PStr> {
        offsets.get(self.next).filter(|o| o.0 == id).map(|o| &o.2)
    }
}

impl NewData {
    /// `ReadValue($dataPt, $entry, $format, $count, $dirLen-$entry)`
    fn read(&self, entry: i64, format: &[u8], count: Option<f64>) -> Sv {
        // (negative positions are relative to the end)
        let pos = if entry < 0 { entry + self.data.len() as i64 } else { entry };
        if pos < 0 {
            return Sv::Undef;
        }
        read_value_count(&self.data, pos, format, count, Some(self.len - entry))
    }

    /// `substr($$dataPt, $entry, length $val) = $val`: false if the position is outside of the
    /// data.
    fn replace(&mut self, entry: i64, len: usize, val: &[u8]) -> bool {
        let pos = if entry < 0 { entry + self.data.len() as i64 } else { entry };
        let Some(pos) = usize::try_from(pos).ok().filter(|&p| p <= self.data.len()) else { return false };
        let end = pos.saturating_add(len).min(self.data.len());
        self.data.splice(pos..end, val.iter().copied());
        true
    }

    /// Format of a tag for reading an offset.
    fn offset_format(&self, info: &TagRef) -> PStr {
        let set = |f: Option<PStr>| f.filter(PStr::truthy);
        set(info.format()).or_else(|| set(self.table.format())).unwrap_or_else(|| "int32u".into())
    }
}

impl ExifTool {
    /// Write a table of values at fixed positions. The result is the new data, or `None` if
    /// there was an error.
    ///
    /// @perl Image::ExifTool::WriteBinaryData
    pub fn write_binary_data(&mut self, dir: &mut DirInfo, table: Table) -> Option<PStr> {
        // get default format ('int8u' unless specified)
        let data = dir.data_pt.clone()?;
        let default_format = table.format().filter(PStr::truthy).unwrap_or_else(|| "int8u".into());
        let increment = format_size(&default_format);
        if increment == 0 {
            warn(format!("Unknown format {default_format}\n"));
            return None;
        }
        let var_offsets = self.read_data_members(dir, table);
        let start = dir.start();
        let max_len = data.len() as i64 - start;
        if max_len < 0 {
            warn("substr outside of string"); // (possible in damaged PSD files)
        }
        let data = data.substr(start, dir.dir_len.filter(|n| *n <= max_len).unwrap_or(max_len));
        if !data.truthy() {
            return None;
        }
        let len = data.len() as i64;
        let mut new = NewData { table, data: data.into_vec(), len, increment, default_format, var_offsets };
        let mut tags = self.get_new_tag_info_list(Some(table));
        tags.sort_by(|a, b| a.id().num().total_cmp(&b.id().num()));
        let mut var = VarSize::default();
        for tag in &tags {
            self.write_binary_tag(dir, &mut new, &mut var, tag);
        }
        self.add_binary_fixups(dir, &new);
        self.write_binary_sub_dirs(&mut new);
        Some(new.data.into())
    }

    /// Extract data members first if necessary, and find out about values of variable length.
    fn read_data_members(&mut self, dir: &mut DirInfo, table: Table) -> Vec<(f64, i64, PStr)> {
        let members = table.get("DATAMEMBER");
        if !members.truthy() {
            return Vec::new();
        }
        let offsets = Sv::list(Vec::new());
        dir.set("DataMember", members);
        dir.set("VarFormatData", offsets.clone());
        self.process_binary_data(dir, table);
        dir.extra.retain(|(k, _)| *k != "DataMember" && *k != "VarFormatData");
        let list = offsets.as_list().map(|l| l.to_vec()).unwrap_or_default();
        list.iter().map(|o| (o.at(0).to_num(), o.at(1).to_int(), o.at(2).to_pstr())).collect()
    }

    /// Write the new value of one tag.
    fn write_binary_tag(&mut self, dir: &DirInfo, new: &mut NewData, var: &mut VarSize, tag: &TagRef) {
        let id = tag.id();
        // evaluate conditional tags now if necessary
        let is_list = new.table.entry(&id).is_some_and(|e| e.as_slice().len() > 1);
        if (is_list || tag.condition().is_some())
            && !self.get_tag_info(new.table, &id).is_some_and(|t| same_tag(&t, tag))
        {
            return;
        }
        // add offsets for variable-sized tags if necessary
        let var_size = var.advance(&new.var_offsets, id.num());
        // relative offset of this entry
        let entry = (id.num() as i64).saturating_mul(new.increment).saturating_add(var_size);
        let mut count = Some(1.0);
        let mut format = match tag.format().filter(PStr::truthy) {
            None => new.default_format.clone(),
            Some(f) => {
                if let Some((name, expr)) = split_count(&f) {
                    // evaluate count to allow count to be based on previous values
                    match self.write_count(expr, new.len) {
                        Ok(n) => count = n,
                        Err(e) => return warn(e),
                    }
                    name.into()
                } else {
                    if f == "string" {
                        // string with no specified count runs to end of block
                        count = Some((new.len - entry).max(0) as f64);
                    }
                    f
                }
            }
        };
        // read/write using variable format if changed in Hook
        if let Some(f) = var.format(&new.var_offsets, id.num()) {
            format = f.clone();
        }
        let val = new.read(entry, &format, count);
        if val.is_undef() {
            return;
        }
        let group = self.get("CUR_WRITE_GROUP").defined().map(|g| g.to_pstr());
        let Some(nv) = self.get_new_value_hash(tag, group.as_ref()) else { return };
        if self.is_overwriting(&nv, Some(&val)) <= 0 {
            return;
        }
        let Some(mut new_val) = self.get_new_value(&nv) else { return }; // can't delete from a binary table
        // update DataMember with new value if necessary
        if let Some(member) = tag.str("DataMember").filter(PStr::truthy) {
            self.set(&member, new_val.clone());
        }
        // only write masked bits if specified
        if let Some(mask) = tag.mask().filter(|m| *m != 0) {
            let mask = Sv::uint(mask as u64);
            let bits = num::bitop(b'&', &num::shl(&new_val, &Sv::Int(tag.bit_shift().unwrap_or(0))), &mask);
            new_val = num::bitop(b'|', &bits, &num::bitop(b'&', &val, &num::bitnot(&mask)));
        }
        // set the size
        if let Some(data_tag) = tag.data_tag().filter(|t| t.truthy() && !tag.flag("IsOffset")) {
            self.data_size(new, tag, &data_tag, &mut new_val);
        }
        let name = tag.name();
        let packed = write_counted(&mut new_val, &format, count);
        if packed.is_some_and(|p| new.replace(entry, p.len(), &p)) {
            let dir_name = dir.name();
            self.verbose_value(format!("- {dir_name}:{name}"), &val, "");
            self.verbose_value(format!("+ {dir_name}:{name}"), &new_val, "");
            self.w.changed += 1;
        } else {
            self.warn(format!("Error packing {name} value"));
        }
    }

    /// Number of items in a value according to an expression.
    fn write_count(&mut self, expr: &[u8], size: i64) -> Result<Option<f64>, PStr> {
        // (NOTE: %val isn't available for writing)
        if expr.windows(5).any(|w| w == b"$val{") {
            return Err("Global symbol \"%val\" requires explicit package name".into());
        }
        let mut vars = Vars::new();
        vars.set("size", size);
        Ok(self.eval_src(&expr.into(), &mut vars)?.defined().map(|v| v.to_num()))
    }

    /// The value of a tag that contains the size of other data, such as a preview image.
    fn data_size(&mut self, new: &NewData, tag: &TagRef, data_tag: &PStr, val: &mut Sv) {
        if val.to_num() != 0xfeed_feed_u32 as f64 {
            warn("Internal error");
        }
        if let Some(data) = self.get_new_values(data_tag).into_iter().next().and_then(Sv::defined) {
            *val = Sv::Int(data.data().len() as i64);
        }
        if new.offset_format(tag).starts_with(b"int16") && val.to_num() > 65535.0 {
            self.error(format!("{data_tag} is too large (64 KiB max. for this file)"));
        }
    }

    /// Add necessary fixups for any offsets.
    fn add_binary_fixups(&mut self, dir: &DirInfo, new: &NewData) {
        let Some(fixup) = &dir.fixup else { return };
        let mut var = VarSize::default();
        for id in new.table.id_list("IS_OFFSET") {
            let Some(tag) = self.get_tag_info(new.table, &id) else { continue };
            // (no offset to the start of the directory for new data)
            let var_size = var.advance(&new.var_offsets, id.num());
            let position = |id: f64| (id * new.increment as f64) as i64 + var_size;
            let entry = position(id.num());
            if entry > new.len - 4 {
                continue;
            }
            // (Ricoh has 16-bit preview image offsets, so can't just assume int32u)
            let format = new.offset_format(&tag);
            let offset = new.read(entry, &format, Some(1.0));
            // ignore if offset is zero (eg. Ricoh DNG uses this to indicate no preview)
            if !offset.truthy() {
                continue;
            }
            let data_tag = tag.data_tag();
            if format != "int16u" && format != "int32u" {
                warn(format!("Bad Fixup pointer format {format}\n"));
            }
            fixup.add_pointer(entry, data_tag.clone(), format == "int16u");
            let (Some(data_tag), Some(pair)) = (data_tag.filter(PStr::truthy), tag.offset_pair()) else { continue };
            // NOTE: here we assume there are no var-sized tags between the
            // OffsetPair tags.  If this ever becomes possible we must recalculate
            // var_size for the OffsetPair tag here!
            let size = new.read(position(pair as f64), &format, Some(1.0));
            if size.is_undef() {
                continue;
            }
            let (offset, size) = (offset.to_int(), size.to_int());
            if data_tag == "HiddenData" {
                self.w.hidden_data = Some(HiddenData { offset, size, base: dir.base(), fixup: Fixup::new() });
            } else if data_tag == "PreviewImage" && self.file_type == "JPEG" {
                // handle the preview image now if this is a JPEG file
                self.binary_preview(dir, &tag, format == "int32u", offset, size);
            }
        }
    }

    /// Get the preview image which must be stored somewhere else in a JPEG file.
    fn binary_preview(&mut self, dir: &DirInfo, tag: &TagRef, is_long: bool, offset: i64, size: i64) {
        // get the value of the Composite::PreviewImage tag
        let nv = get_composite_tag_info("PreviewImage").and_then(|t| self.get_new_value_hash(&t, None));
        let data = match nv.and_then(|nv| self.get_new_value(&nv)) {
            Some(v) => v.data(),
            None if offset >= 0 && offset + size <= dir.data_len.unwrap_or(0) => dir.data().substr(offset, size),
            None => PStr::from_static(LOAD_PREVIEW), // flag to load preview later
        };
        let info = self.w.preview_info.get_or_insert_with(|| PreviewInfo::new(PStr::EMPTY));
        // set flag indicating we are using short pointers
        info.is_short |= !is_long;
        info.absolute |= tag.str("IsOffset").is_some_and(|o| o == "3");
        info.data = data;
    }

    /// Write any necessary sub-directories.
    fn write_binary_sub_dirs(&mut self, new: &mut NewData) {
        let mut var = VarSize::default();
        for id in new.table.id_list("IS_SUBDIR") {
            let lookup = self.find_tag_info(new.table, &id, None, None, None);
            if matches!(lookup, TagLookup::None) {
                continue;
            }
            let var_size = var.advance(&new.var_offsets, id.num());
            let entry = (id.num() as i64).saturating_mul(new.increment).saturating_add(var_size);
            if entry >= new.len {
                break;
            }
            let tag = match lookup {
                TagLookup::Found(t) => t,
                // get value for Condition if necessary
                _ => match self.condition_value_tag(new, &id, entry) {
                    Some(t) => t,
                    None => continue,
                },
            };
            let Some(sub) = tag.sub_dir() else { continue };
            let (mut start, mut len) = (entry, Some(new.len - entry));
            if let Some(e) = sub.start.as_ref().filter(|e| e.src.truthy()) {
                if e.src.contains(&b'$') {
                    let format = tag.format().filter(PStr::truthy).unwrap_or_else(|| new.default_format.clone());
                    let (format, count) = match split_count(&format) {
                        Some((f, n)) => (f.into(), num::parse_num(n).to_num()),
                        None => (format, 1.0),
                    };
                    let val = new.read(entry, &format, Some(count));
                    // ignore directories with a zero offset (ie. missing Nikon ShotInfo entries)
                    if !val.truthy() {
                        continue;
                    }
                    let mut vars = Vars::new();
                    vars.set("val", val);
                    vars.set("dirStart", 0);
                    start = self.eval_int(e, &mut vars);
                    if start < 0 || start > new.len {
                        continue;
                    }
                    let rest = new.len - start;
                    len = Some(sub.get("DirLen").to_int()).filter(|n| *n != 0 && *n <= rest).or(Some(rest));
                } else {
                    start = num::parse_num(&e.src).to_int();
                    len = None;
                }
            }
            let mut dir = DirInfo {
                data_pt: Some(new.data.clone().into()),
                dir_start: Some(start),
                dir_len: len,
                tag_info: Some(tag.clone()),
                ..DirInfo::default()
            };
            let Some(table) = sub.tag_table.as_ref().and_then(get_tag_table) else { continue };
            if let Some(data) = self.write_directory(&mut dir, table).filter(|d| !d.is_empty()) {
                new.replace(start, len.unwrap_or(0).max(0) as usize, &data);
            }
        }
    }

    /// Definition of a tag with a condition that depends on the value.
    fn condition_value_tag(&mut self, new: &NewData, id: &TagId, entry: i64) -> Option<TagRef> {
        let start = usize::try_from(entry).ok()?;
        let end = start + (new.len - entry).min(128) as usize;
        let val = Sv::Str(new.data.get(start..end.min(new.data.len()))?.into());
        self.find_tag_info(new.table, id, Some(&val), None, None).found()
    }
}

/// Convert a value to binary. A count with a fraction isn't possible for numbers.
fn write_counted(val: &mut Sv, format: &PStr, count: Option<f64>) -> Option<PStr> {
    if count.is_some_and(|n| n.fract() != 0.0) && format != "string" && format != "undef" {
        return None;
    }
    write_rounded_value(val, &format.to_text(), count.map(|n| n as i64))
}

crate::subs! { "Image::ExifTool" =>
    Write WriteBinaryData = |et, dir, table| et.write_binary_data(dir, table);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::{set_order, Order};
    use crate::engine::tag::TagInfo;
    use crate::taginfo;
    use crate::write::new_value::NewValue;
    use std::rc::Rc;

    fn test_table() -> Table {
        let t = Table::new("Image::ExifTool::Test::Main");
        t.set("GROUPS", crate::groups!(0 => "Test", 1 => "Test", 2 => "Other"));
        t.set("PROCESS_PROC", "Image::ExifTool::ProcessBinaryData");
        t.set("DATAMEMBER", Sv::list(vec![0.into(), 5.into()]));
        t.set("FIRST_ENTRY", 0);
        let tags: Vec<(TagId, TagInfo)> = vec![
            (0.into(), taginfo! { "Name" => "First", "DataMember" => "FirstOne", "RawConv" => "$$self{FirstOne} = $val" }),
            (1.into(), taginfo! { "Name" => "Bits", "Mask" => 0xf0, "BitShift" => 4 }),
            ("1.1".into(), taginfo! { "Name" => "MoreBits", "Mask" => 0x0f, "BitShift" => 0 }),
            (2.into(), taginfo! { "Name" => "Word", "Format" => "int16u" }),
            (3.into(), taginfo! { "Name" => "Size16", "Format" => "int16u", "DataTag" => "PreviewImage" }),
            (5.into(), taginfo! { "Name" => "Text", "Format" => "var_string" }),
            (6.into(), taginfo! { "Name" => "AfterText" }),
            (7.into(), taginfo! { "Name" => "Two", "Format" => "int8u[$size-14]" }),
            (8.into(), taginfo! { "Name" => "Str", "Format" => "string" }),
            (9.into(), taginfo! { "Name" => "Big", "Format" => "int32u[2]" }),
            (11.into(), taginfo! { "Name" => "Half", "Format" => "int16u[$size/8]" }),
            (TagId::Int(-1), taginfo! { "Name" => "LastOne", "Format" => "undef[1]" }),
            (TagId::Int(-4), taginfo! { "Name" => "LastLong", "Format" => "int32s" }),
        ];
        for (id, tag) in tags {
            tag.set_table(t);
            tag.set_id(id.clone());
            t.insert(id, tag.into_ref());
        }
        t
    }

    /// Write some new values, and return the new data with the number of changes.
    fn write(t: Table, data: &[u8], vals: &[(&str, Sv)]) -> (Option<PStr>, i64, String) {
        let mut et = ExifTool::new();
        set_order(Order::Big);
        for (name, val) in vals {
            let tag = t.keys().into_iter().filter_map(|k| t.info(k)).find(|i| i.name() == *name).unwrap();
            let nv = NewValue::new(&tag, "Test".into(), 1);
            *nv.value.borrow_mut() = Some(vec![val.clone()]);
            et.w.new_value.insert(crate::engine::addr(&tag), Rc::new(nv));
        }
        let out = et.write_binary_data(&mut DirInfo::from_data(data).with("Test", 1), t);
        (out, et.w.changed, et.raw_value("Warning").to_text())
    }

    /// Compared with the same table and data in Perl.
    #[test]
    fn values_at_fixed_positions() {
        let t = test_table();
        let data = b"\x01\xab\x01\0\x09abc\0\x07\x08\x01\x02\x03\x04\x05\x06\x63";
        let check = |vals: &[(&str, Sv)], expected: &str, changed: i64| {
            let (out, n, warning) = write(t, data, vals);
            let hex: String = out.unwrap().iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!((&hex[..], n), (expected, changed), "{:?}", vals[0].0);
            assert_eq!(warning.is_empty(), changed > 0);
        };
        check(&[("First", 77.into())], "4dab01000961626300070801020304050663", 1);
        check(&[("Bits", 3.into()), ("MoreBits", 4.into())], "013401000961626300070801020304050663", 2);
        check(&[("Word", 0x1234.into()), ("AfterText", 99.into())], "01ab12340961626300630801020304050663", 2);
        check(&[("LastOne", "1".into())], "01ab01000961626300070801020304050631", 1);
        check(&[("LastLong", 0x11223344.into())], "01ab01000961626300070801020311223344", 1);
        check(&[("Str", "hello".into())], "01ab01000961626300070868656c6c6f0000", 1);
        check(&[("Str", "hello world".into())], "01ab01000961626300070868656c6c6f2000", 1);
        check(&[("Two", "9 8 7 6".into())], "01ab01000961626300070908070604050663", 1);
        check(&[("Two", "9 8".into())], "01ab01000961626300070801020304050663", 0);
        // (the value extends the data)
        check(&[("Big", "1 2".into())], "01ab010009616263000708010000000100000002", 1);
        check(&[("Half", "5 6 7".into())], "01ab01000961626300070801020304050663", 0);
        assert_eq!(write(t, b"0", &[("First", 48.into())]).0, None);
        assert_eq!(write(t, b"1", &[("First", 50.into()), ("Word", 3.into())]).0.unwrap(), "2");
    }
}
