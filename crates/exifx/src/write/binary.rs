// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing tables of values at fixed positions.

use super::state::{HiddenData, LOAD_PREVIEW, PreviewInfo};
use super::values::write_rounded_value;
use crate::value::ToSize;
use crate::engine::ExifTool;
use crate::engine::binary::{format_size, read_value_count};
use crate::engine::binary_data::split_count;
use crate::engine::composite::get_composite_tag_info;
use crate::engine::dirinfo::DirInfo;
use crate::engine::dirs::TagLookup;
use crate::engine::table::Table;
use crate::engine::tag::{same_tag, TagId, TagRef};
use crate::tables::Cx;
use crate::tables::def::Start;
use crate::value::{num, Str, Value, Values};
use crate::warnings::warn;
use crate::write::fixup::Fixup;

/// The new data of a directory.
struct NewData {
    table: Table,
    data: Vec<u8>,
    /// Original size (new values may extend the data).
    len: i64,
    /// Size of a value in the default format: the unit of the indices.
    increment: i64,
    default_format: Str,
    /// Positions after values of variable length: tag ID, bytes to add, and format.
    var_offsets: Vec<(f64, i64, Str)>,
}

/// Goes through [`NewData::var_offsets`] together with a sorted list of tags.
#[derive(Default)]
struct VarSize {
    next: usize,
    size: i64,
}

impl VarSize {
    /// Go to a tag, and get the number of bytes to add to its position.
    fn advance(&mut self, offsets: &[(f64, i64, Str)], id: f64) -> i64 {
        while let Some((i, size, _)) = offsets.get(self.next).filter(|o| o.0 < id) {
            debug_assert!(*i < id);
            self.size = *size; // get accumulated variable size
            self.next += 1;
        }
        self.size
    }

    /// The format of a tag if it was changed by its `Hook`.
    fn format<'a>(&self, offsets: &'a [(f64, i64, Str)], id: f64) -> Option<&'a Str> {
        offsets.get(self.next).filter(|o| o.0 == id).map(|o| &o.2)
    }
}

impl NewData {
    /// `ReadValue`
    fn read(&self, entry: i64, format: &[u8], count: Option<f64>) -> Value {
        // (negative positions are relative to the end)
        let pos = if entry < 0 { entry + self.data.len() as i64 } else { entry };
        if pos < 0 {
            return Value::Undef;
        }
        read_value_count(&self.data, pos, format, count, Some(self.len - entry))
    }

    /// Overwrite a part of the data: false if the position is outside of the
    /// data.
    fn replace(&mut self, entry: i64, len: usize, val: &[u8]) -> bool {
        let pos = if entry < 0 { entry + self.data.len() as i64 } else { entry };
        let Some(pos) = usize::try_from(pos).ok().filter(|&p| p <= self.data.len()) else { return false };
        let end = pos.saturating_add(len).min(self.data.len());
        self.data.splice(pos..end, val.iter().copied());
        true
    }

    /// Format of a tag for reading an offset.
    fn offset_format(&self, info: &TagRef) -> Str {
        let set = |f: Option<Str>| f.filter(Str::truthy);
        set(info.format()).or_else(|| set(self.table.format())).unwrap_or_else(|| "int32u".into())
    }
}

impl ExifTool {
    /// Write a table of values at fixed positions. The result is the new data, or `None` if
    /// there was an error.
    pub fn write_binary_data(&mut self, dir: &mut DirInfo, table: Table) -> Option<Str> {
        // get default format ('int8u' unless specified)
        let data = dir.data_pt.clone()?;
        let default_format = table.format().filter(Str::truthy).unwrap_or_else(|| "int8u".into());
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
        self.write_binary_sub_dirs(dir, &mut new);
        Some(new.data.into())
    }

    /// Extract data members first if necessary, and find out about values of variable length.
    fn read_data_members(&mut self, dir: &mut DirInfo, table: Table) -> Vec<(f64, i64, Str)> {
        let members = table.def().data_members;
        if members.is_empty() {
            return Vec::new();
        }
        let offsets = Value::list(Vec::new());
        dir.set("DataMember", Value::list(members.iter().map(|id| TagId::from(*id).to_value()).collect()));
        dir.set("VarFormatData", offsets.clone());
        self.process_binary_data(dir, table);
        dir.extra.retain(|(k, _)| *k != "DataMember" && *k != "VarFormatData");
        let list = offsets.as_list().map(|l| l.to_vec()).unwrap_or_default();
        list.iter().map(|o| (o.at(0).to_num(), o.at(1).to_int(), o.at(2).to_str())).collect()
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
        let mut format = match tag.format().filter(Str::truthy) {
            None => new.default_format.clone(),
            Some(f) => {
                if let Some(number) = tag.count_fn() {
                    let val = Values::unavailable("Global symbol \"%val\" requires explicit package name");
                    match (Cx { size: new.len, val, ..Cx::of(self, tag) }).count(number) {
                        Ok(n) => count = n.defined().map(|n| n.to_num()),
                        Err(e) => return warn(e),
                    }
                    f
                } else if let Some((name, number)) = split_count(&f) {
                    count = Some(num::parse_num(number).to_num());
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
        let group = self.get("CUR_WRITE_GROUP").defined().map(|g| g.to_str());
        let Some(nv) = self.get_new_value_hash(tag, group.as_ref()) else { return };
        if self.is_overwriting(&nv, Some(&val)) <= 0 {
            return;
        }
        let Some(mut new_val) = self.get_new_value(&nv) else { return }; // can't delete from a binary table
        // update DataMember with new value if necessary
        if let Some(member) = tag.str("DataMember").filter(Str::truthy) {
            self.set(&member, new_val.clone());
        }
        // only write masked bits if specified
        if let Some(mask) = tag.mask().filter(|m| *m != 0) {
            let mask = Value::uint(mask as u64);
            let bits = num::bitop(b'&', &num::shl(&new_val, &Value::Int(tag.bit_shift().unwrap_or(0))), &mask);
            new_val = num::bitop(b'|', &bits, &num::bitop(b'&', &val, &num::bitnot(&mask)));
        }
        // set the size
        if let Some(data_tag) = tag.data_tag().filter(|t| t.truthy() && !tag.is_offset()) {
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

    /// The value of a tag that contains the size of other data, such as a preview image.
    fn data_size(&mut self, new: &NewData, tag: &TagRef, data_tag: &Str, val: &mut Value) {
        if val.to_num() != 0xfeed_feed_u32 as f64 {
            warn("Internal error");
        }
        if let Some(data) = self.get_new_values(data_tag).into_iter().next().and_then(Value::defined) {
            *val = Value::Int(data.data().len() as i64);
        }
        if new.offset_format(tag).starts_with(b"int16") && val.to_num() > 65535.0 {
            self.error(format!("{data_tag} is too large (64 KiB max. for this file)"));
        }
    }

    /// Add necessary fixups for any offsets.
    fn add_binary_fixups(&mut self, dir: &DirInfo, new: &NewData) {
        let Some(fixup) = &dir.fixup else { return };
        let mut var = VarSize::default();
        for id in new.table.def().is_offset.iter().copied().map(TagId::from) {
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
            let (Some(data_tag), Some(pair)) = (data_tag.filter(Str::truthy), tag.offset_pair()) else { continue };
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
            None => Str::from_static(LOAD_PREVIEW), // flag to load preview later
        };
        let info = self.w.preview_info.get_or_insert_with(|| PreviewInfo::new(Str::EMPTY));
        // set flag indicating we are using short pointers
        info.is_short |= !is_long;
        info.absolute |= tag.int("IsOffset") == 3;
        info.data = data;
    }

    /// Write any necessary sub-directories.
    fn write_binary_sub_dirs(&mut self, parent: &DirInfo, new: &mut NewData) {
        let mut var = VarSize::default();
        for id in new.table.def().is_sub_dir.iter().copied().map(TagId::from) {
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
            match sub.start {
                None => {}
                Some(Start::At(position)) => (start, len) = (position, None),
                Some(position) => {
                    let format = tag.format().filter(Str::truthy).unwrap_or_else(|| new.default_format.clone());
                    let (format, count) = match split_count(&format) {
                        Some((f, n)) => (f.into(), num::parse_num(n).to_num()),
                        None => (format, 1.0),
                    };
                    let val = new.read(entry, &format, Some(count));
                    // ignore directories with a zero offset (ie. missing Nikon ShotInfo entries)
                    if !val.truthy() {
                        continue;
                    }
                    start = position.position(0, val.to_int(), 0);
                    if start < 0 || start > new.len {
                        continue;
                    }
                    len = Some(parent.sub_dir_len(&id, new.len - start));
                }
            }
            let mut dir = DirInfo {
                data_pt: Some(new.data.clone().into()),
                dir_start: Some(start),
                dir_len: len,
                tag_info: Some(tag.clone()),
                ..DirInfo::default()
            };
            let Some(table) = sub.table() else { continue };
            if let Some(data) = self.write_directory(&mut dir, table).filter(|d| !d.is_empty()) {
                new.replace(start, len.unwrap_or(0).max(0).to_size(), &data);
            }
        }
    }

    /// Definition of a tag with a condition that depends on the value.
    fn condition_value_tag(&mut self, new: &NewData, id: &TagId, entry: i64) -> Option<TagRef> {
        let start = usize::try_from(entry).ok()?;
        let end = start + (new.len - entry).min(128) as usize;
        let val = Value::Str(new.data.get(start..end.min(new.data.len()))?.into());
        self.find_tag_info(new.table, id, Some(&val), None, None).found()
    }
}

/// Convert a value to binary. A count with a fraction isn't possible for numbers.
fn write_counted(val: &mut Value, format: &Str, count: Option<f64>) -> Option<Str> {
    if count.is_some_and(|n| n.fract() != 0.0) && format != "string" && format != "undef" {
        return None;
    }
    write_rounded_value(val, &format.to_text(), count.map(|n| n as i64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::{set_order, Order};
    use crate::engine::table::define_table;
    use crate::tables::def::Attr::*;
    use crate::tables::def::{id, key, tag, TableDef};
    use crate::value::Value;
    use crate::write::new_value::NewValue;
    use std::rc::Rc;

    static TEST: TableDef = TableDef {
        groups: ["Test", "Test", "Other"],
        first_entry: Some(0),
        data_members: &[id(0), id(5)],
        tags: &[
            tag(-4, "LastLong", &[Format("int32s")]),
            tag(-1, "LastOne", &[Format("undef[1]")]),
            tag(0, "First", &[DataMember("FirstOne"), RawConv(|v, cx| cx.keep("FirstOne", v))]),
            tag(1, "Bits", &[Mask(0xf0), BitShift(4)]),
            tag(2, "Word", &[Format("int16u")]),
            tag(3, "Size16", &[Format("int16u"), DataTag("PreviewImage")]),
            tag(5, "Text", &[Format("var_string")]),
            tag(6, "AfterText", &[]),
            tag(7, "Two", &[FormatOf("int8u", |cx| Value::from(cx.size - 14))]),
            tag(8, "Str", &[Format("string")]),
            tag(9, "Big", &[Format("int32u[2]")]),
            tag(11, "Half", &[FormatOf("int16u", |cx| Value::from(cx.size) / 8)]),
            key("1.1", "MoreBits", &[Mask(0x0f), BitShift(0)]),
        ],
        ..TableDef::binary("Test::Main")
    };

    /// Write some new values, and return the new data with the number of changes.
    fn write(t: Table, data: &[u8], vals: &[(&str, Value)]) -> (Option<Str>, i64, String) {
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

    /// Compared with the same table and data in ExifTool.
    #[test]
    fn values_at_fixed_positions() {
        let t = define_table(TEST);
        let data = b"\x01\xab\x01\0\x09abc\0\x07\x08\x01\x02\x03\x04\x05\x06\x63";
        let check = |vals: &[(&str, Value)], expected: &str, changed: i64| {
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
