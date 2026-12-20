// SPDX-License-Identifier: GPL-3.0-or-later
//! Tables of values at fixed positions: the tag ID is the index of a value.

use super::binary::{format_size, get16u, get32u, get8u, read_value_count_rat};
use super::dirinfo::{DirInfo, Parms};
use super::table::{get_tag_table, Table};
use super::tag::{TagId, TagRef};
use super::{dirs::TagLookup, ExifTool};
use crate::pcat;
use crate::perl::eval::Vars;
use crate::perl::num::{numify_named, numify_warn, warn_undef_var};
use crate::perl::{warn, Hv, PStr, Sv};
use std::rc::Rc;

/// The directory being read.
struct BinaryDir {
    table: Table,
    data: PStr,
    /// Start of the directory in the data.
    start: i64,
    /// Size of the directory.
    size: i64,
    base: i64,
    data_pos: i64,
    default_format: PStr,
    /// Size of a value in the default format: the unit of the indices.
    increment: i64,
    /// The `Unknown` option.
    unknown: i64,
    verbose: i64,
    /// Number of indices if the entire data is scanned for unknown tags, otherwise 0.
    top_index: i64,
    /// Next index that isn't part of a value yet.
    next_index: f64,
    /// Bytes to add to all following positions due to values of variable length.
    var_size: i64,
    /// Values by tag ID, for the expressions in `Format`.
    vals: Vec<(TagId, Sv)>,
    /// `BinVal` of the last string of variable length.
    bin_val: Option<PStr>,
    /// `VarFormatData`: the caller wants to know the positions after values of variable
    /// length: `[ index, varSize, format ]`.
    var_data: Sv,
}

/// The value being read.
struct Item<'a> {
    id: &'a TagId,
    index: f64,
    /// Position in the directory.
    entry: i64,
    /// Number of bytes from there to the end of the directory.
    more: i64,
    format: PStr,
    /// Number of items in the value: `None` for all, and may have a fraction.
    count: Option<f64>,
    /// The count if it is a text, for verbose output.
    count_text: Option<PStr>,
    val: Sv,
    was_var: bool,
}

/// How to continue if there is nothing more to do for a tag.
enum Exit {
    /// `next`: continue with the next tag.
    Next,
    /// `last`: the end of the data was reached.
    Last,
}

impl BinaryDir {
    fn new(dir: &DirInfo, table: Table) -> BinaryDir {
        let data = dir.data();
        let start = dir.start();
        let max_len = data.len() as i64 - start;
        // get default format ('int8u' unless specified)
        let mut default_format = table.format().filter(|f| f.truthy()).unwrap_or(PStr::from_static(b"int8u"));
        let mut increment = format_size(&default_format);
        if increment == 0 {
            warn(format!("Unknown format {default_format}\n"));
            default_format = PStr::from_static(b"int8u");
            increment = 1;
        }
        BinaryDir {
            table,
            data,
            start,
            size: dir.dir_len.filter(|&s| s <= max_len).unwrap_or(max_len),
            base: dir.base(),
            data_pos: dir.pos(),
            default_format,
            increment,
            unknown: 0,
            verbose: 0,
            top_index: 0,
            next_index: 0.0,
            var_size: 0,
            vals: Vec::new(),
            bin_val: None,
            var_data: dir.get("VarFormatData"),
        }
    }

    /// Position of a value in the directory. Negative indices are relative to the end.
    /// `None` if it is before the start.
    fn position(&self, index: f64) -> Option<i64> {
        let mut entry = (index as i64).saturating_mul(self.increment).saturating_add(self.var_size);
        if entry < 0 {
            entry += self.size;
        }
        (entry >= 0).then_some(entry)
    }

    /// Prepare the list of tags to extract.
    fn tags(&mut self, dir: &DirInfo) -> Rc<[TagId]> {
        if let (true, Some(first)) = (self.unknown > 1, self.table.first_entry()) {
            // scan through entire binary table
            // (but don't create a stupid number of tags if data is huge)
            self.top_index = self.size.min(65536) / self.increment;
            let mut tags: Vec<TagId> = (first..self.top_index).map(TagId::Int).collect();
            // add in floating point tag ID's if they exist
            let n = tags.len();
            tags.extend(self.table.keys().into_iter().filter(|k| matches!(k, TagId::Str(s) if s.contains(&b'.'))));
            if tags.len() > n {
                tags.sort_by(|a, b| a.num().total_cmp(&b.num()));
            }
            tags.into()
        } else if let Some(l) = dir.get("DataMember").as_list() {
            self.verbose = 0; // no verbose output of extracted values when writing
            l.iter().map(TagId::from).collect()
        } else if dir.flag("MixedTags") {
            // process sorted integer-ID tags only
            self.table.sorted_keys().into_iter().filter(TagId::is_digits).collect()
        } else {
            // extract known tags in numerical order
            let tags = self.table.binary_order();
            if tags.len() > 1 {
                // (one of the tables has a key that isn't a number because of a typing error)
                let names = tags.iter().filter(|id| matches!(id, TagId::Str(_)));
                names.for_each(|id| drop(numify_warn(&id.to_sv(), "numeric lt (<)")));
            }
            tags
        }
    }

    /// Save the variable size if it is required for writing. `replace` removes the
    /// previous entry for this tag.
    fn save_var_size(&self, item: &Item<'_>, replace: bool) {
        if let Sv::Array(a) = &self.var_data {
            let mut a = a.borrow_mut();
            if replace {
                a.pop();
            }
            let v = vec![item.id.to_sv(), Sv::Int(self.var_size), Sv::Str(item.format.clone())];
            a.push(Sv::list(v));
        }
    }

    /// Evaluate the format of a string of variable length, and extract it.
    fn var_string(&mut self, et: &mut ExifTool, item: &mut Item<'_>) -> Result<(), Exit> {
        let start = item.entry + self.start;
        let rest = usize::try_from(start).ok().and_then(|i| self.data.get(i..)).unwrap_or(&[]);
        let mut count = None;
        let mut start = start;
        let mut skip = |item: &mut Item<'_>, n: i64| {
            start += n;
            item.entry += n;
            item.more -= n;
        };
        match &item.format[..] {
            b"ustring" => {
                let end = rest.as_chunks::<2>().0.iter().position(|c| *c == [0, 0]);
                count = end.map(|i| i as i64 * 2 + 2);
                self.var_size -= 2; // (count includes base size of 2 bytes)
            }
            b"pstring" => {
                count = Some(get8u(rest, 0));
                skip(item, 1);
            }
            b"pstr32" | b"ustr32" => {
                if item.more < 4 {
                    return Err(Exit::Last);
                }
                count = Some(get32u(rest, 0) * if item.format == "ustr32" { 2 } else { 1 });
                skip(item, 4);
                self.next_index += 4.0 / self.increment as f64; // (increment next index for int32u)
            }
            b"int16u" => {
                // int16u size of binary data to follow
                if item.more < 2 {
                    return Err(Exit::Last);
                }
                count = Some(get16u(rest, 0) + 2);
                self.var_size -= 2; // (count includes size word)
                item.format = "undef".into();
            }
            b"ue7" => {
                let (v, n) = crate::formats::bpg::get_ue7(&self.data, start);
                if v.is_undef() {
                    return Err(Exit::Last);
                }
                item.val = v;
                count = Some(n);
                self.var_size -= 1; // (count includes base size of 1 byte)
            }
            _ => {
                if let Some(i) = rest.iter().position(|&b| b == 0) {
                    count = Some(i as i64 + 1);
                    self.var_size -= 1; // (count includes base size of 1 byte)
                }
            }
        }
        let count = count.filter(|&n| n <= item.more).unwrap_or(item.more);
        item.count = Some(count as f64);
        self.var_size += count; // shift subsequent indices
        let data = self.data.substr(start, count);
        if item.val.is_undef() {
            let mut v = data.clone();
            if item.format == "ustring" || item.format == "ustr32" {
                v = et.decode(&v, "UTF16");
            }
            if item.format != "undef" {
                // truncate at null
                let n = v.iter().position(|&b| b == 0).unwrap_or(v.len());
                v = v.slice(..n);
            }
            item.val = Sv::Str(v);
        }
        if et.options.save_bin.truthy() {
            self.bin_val = Some(data);
        }
        item.was_var = true;
        self.save_var_size(item, false);
        Ok(())
    }
}

impl ExifTool {
    /// Read a table of values at fixed positions.
    ///
    /// `$dirInfo` may contain `VarFormatData` (reference to an empty list) to return details
    /// about any variable-length-format tags in the table (used when writing).
    ///
    /// @perl Image::ExifTool::ProcessBinaryData
    pub fn process_binary_data(&mut self, dir: &mut DirInfo, table: Table) -> i64 {
        let mut b = BinaryDir::new(dir, table);
        b.unknown = self.unknown();
        b.verbose = self.verbose();
        let tags = b.tags(dir);
        if b.verbose != 0 {
            self.verbose_dir_order("BinaryData", None, Some(b.size));
        }
        // avoid creating unknown tags for tags that fail condition if Unknown is 1
        if b.unknown < 2 {
            self.no_unknown = true;
        }
        for id in tags.iter() {
            if let Err(Exit::Last) = self.binary_tag(&mut b, id) {
                break;
            }
        }
        self.no_unknown = false;
        1
    }

    /// Process one tag of a binary table.
    fn binary_tag(&mut self, b: &mut BinaryDir, id: &TagId) -> Result<(), Exit> {
        let index = id.num();
        let info = self.binary_tag_info(b, id, index).ok_or(Exit::Next)?;
        // get relative offset of this entry
        let entry = b.position(index).ok_or(Exit::Next)?;
        let more = b.size - entry;
        if more <= 0 {
            return Err(Exit::Last); // all done if we have reached the end of data
        }
        let format = b.default_format.clone();
        let (count, count_text) = (Some(1.0), None);
        let mut item = Item { id, index, entry, more, format, count, count_text, val: Sv::Undef, was_var: false };
        self.binary_format(b, &info, &mut item)?;
        let off_adj = self.binary_hook(b, &info, &mut item);
        let mut save_next = None;
        if b.unknown > 1 && !info.flag("LookAhead") {
            // calculate next valid index for unknown tag
            let mut ni = index.trunc();
            if !item.was_var {
                ni += item.len() / b.increment as f64;
            }
            save_next = Some(b.next_index);
            if b.next_index <= ni {
                b.next_index = ni;
            }
        }
        // allow large tags to be excluded from extraction
        // (provides a work-around for some tight memory situations)
        if info.flag("LargeTag") && self.excl_tag_lookup.contains(&info.name().to_ascii_lowercase()[..]) {
            return Err(Exit::Next);
        }
        // read value now if necessary
        let mut mask = 0;
        let mut rational = None;
        if item.val.is_undef() || info.is_sub_dir() {
            (item.val, rational) =
                read_value_count_rat(&b.data, item.entry + b.start, &item.format, item.count, Some(item.more));
            if item.val.is_undef() {
                return Err(Exit::Next);
            }
            mask = info.mask().unwrap_or(0) as u64;
            if mask != 0 {
                let bits = crate::perl::num::to_uv(&item.val) & mask;
                item.val = Sv::uint(bits.checked_shr(info.bit_shift().unwrap_or(0) as u32).unwrap_or(0));
            }
        }
        if b.verbose != 0 && info.hidden().unwrap_or(0) == 0 {
            self.binary_verbose(b, &info, &item, mask);
        }
        if let Some(m) = off_adj {
            self.vprint(2, m);
        }
        // parse nested BinaryData directories
        if info.is_sub_dir() {
            self.binary_sub_dir(b, &info, &item);
            return Ok(());
        }
        let mut val = item.val;
        if let Some(e) = info.str("IsOffset").filter(|e| e.truthy() && *e != "3") {
            let mut vars = Vars::new();
            vars.set("val", val.clone());
            vars.set("et", Sv::Et);
            if self.run_src(&e, &mut vars).is_ok_and(|r| r.truthy()) {
                val = crate::perl::num::add(&val, &Sv::Int(b.base + self.base));
            }
        }
        b.vals.push((id.clone(), val.clone()));
        let old_base = self.base;
        if info.flag("SetBase") {
            self.base += b.base;
        }
        let key = self.found_tag(&info, val);
        self.base = old_base;
        match key {
            Some(k) => {
                if rational.is_some() || b.bin_val.is_some() {
                    let x = self.tag_extra.entry(k).or_default();
                    if rational.is_some() {
                        x.rational = rational;
                    }
                    if b.bin_val.is_some() {
                        x.bin_val.clone_from(&b.bin_val);
                    }
                }
            }
            // don't increment nextIndex if we didn't extract a tag
            None => b.next_index = save_next.unwrap_or(b.next_index),
        }
        Ok(())
    }

    /// Find the definition for an index of a binary table, if the tag should be extracted.
    fn binary_tag_info(&mut self, b: &BinaryDir, id: &TagId, index: f64) -> Option<TagRef> {
        if b.table.is_true(id) {
            let info = match self.find_tag_info(b.table, id, None, None, None) {
                TagLookup::Found(t) => t,
                TagLookup::None => return None,
                TagLookup::NeedValue => {
                    // the condition depends on the value
                    let entry = b.position(index).filter(|&e| e < b.size)?;
                    let v = b.data.substr(entry + b.start, (b.size - entry).min(128));
                    self.find_tag_info(b.table, id, Some(&Sv::Str(v)), None, None).found()?
                }
            };
            let unknown = info.unknown();
            return (unknown == 0 || (unknown <= b.unknown && index >= b.next_index)).then_some(info);
        }
        if let (true, TagId::Int(i)) = (b.top_index != 0, id) {
            // (tags at negative indices are relative to the end)
            let from_end = TagId::Int(i - b.top_index);
            if b.table.is_true(&from_end) {
                return self.get_tag_info(b.table, from_end);
            }
        }
        // don't generate unknown tags in binary tables unless Unknown > 1
        if b.unknown <= 1 || index < b.next_index {
            return None; // (skip if data already used)
        }
        let info = self.get_tag_info(b.table, id)?;
        info.set_unknown(2); // set unknown to 2 for binary unknowns
        Some(info)
    }

    /// Set the format and count of a value from the `Format` of its tag. Strings of variable
    /// length are also extracted.
    fn binary_format(&mut self, b: &mut BinaryDir, info: &TagRef, item: &mut Item<'_>) -> Result<(), Exit> {
        let Some(format) = info.format().filter(|f| f.truthy()) else { return Ok(()) };
        item.format = format;
        if item.format == "string" {
            // string with no specified count runs to end of block
            item.count = Some(item.more as f64);
        } else if item.format == "pstring" {
            item.format = "string".into();
            item.count = Some(get8u(&b.data, item.entry + b.start) as f64);
            item.entry += 1;
            item.more -= 1;
        } else if format_size(&item.format) == 0 {
            if let Some((format, count)) = split_count(&item.format) {
                // handle format count field
                // evaluate count to allow count to be based on previous values
                let mut vars = Vars::new();
                if count.windows(4).any(|w| w == b"$val") {
                    let vals: Hv = b.vals.iter().map(|(k, v)| (k.to_pstr(), v.clone())).collect();
                    vars.set_hash("val", vals);
                }
                vars.set("size", b.size);
                vars.set("varSize", b.var_size);
                let count = match self.run_src(&count.into(), &mut vars) {
                    Ok(count) => count,
                    Err(e) => {
                        warn(format!("Format {}: {e}", info.name()));
                        return Err(Exit::Next);
                    }
                };
                let number = numify_named(&count, "$count", "numeric lt (<)").to_num();
                if number < 0.0 {
                    return Err(Exit::Next);
                }
                item.count = count.is_defined().then_some(number);
                item.count_text = matches!(count, Sv::Str(_)).then(|| count.to_pstr());
                // allow a variable-length value of any format
                // (note: the next incremental index points to data immediately after
                //  this value, regardless of the size of this value, even if it is zero)
                if let Some(f) = format.strip_prefix(b"var_") {
                    item.format = f.into();
                    b.var_size += item.len() as i64 - b.increment;
                    item.was_var = true;
                    b.save_var_size(item, false);
                    // don't extract value if large and we wanted it just to get
                    // the variable-format information when writing
                    if info.flag("LargeTag") && b.var_data.is_array() {
                        return Err(Exit::Next);
                    }
                } else {
                    item.format = format.into();
                }
            } else if let Some(f) = item.format.strip_prefix(b"var_") {
                // handle variable-length string formats
                item.format = f.into();
                return b.var_string(self, item);
            }
        }
        Ok(())
    }

    /// Run the `Hook` of a tag, which sets the format etc. dynamically. Returns a message for
    /// verbose output if the offsets have changed.
    fn binary_hook(&mut self, b: &mut BinaryDir, info: &TagRef, item: &mut Item<'_>) -> Option<String> {
        let hook = info.str("Hook")?;
        let old_size = b.var_size;
        let mut vars = Vars::new();
        vars.set("format", &item.format);
        vars.set("varSize", b.var_size);
        vars.set("size", b.size);
        vars.set_ref("dataPt", Sv::Str(b.data.clone()));
        vars.set("pos", item.entry + b.start);
        let _ = self.run_src(&hook, &mut vars);
        item.format = vars.get("format").to_pstr();
        let var_size = vars.get("varSize");
        b.var_size = var_size.to_int();
        // save variable size data if required for writing (in case changed by Hook)
        if b.var_data.is_array() {
            b.save_var_size(item, item.was_var);
            return None;
        }
        numify_named(&var_size, "$varSize", "numeric ne (!=)");
        if b.var_size != old_size && b.verbose > 2 {
            return Some(format!(
                "{}[offsets adjusted by {}0x{:04x} after 0x{:04x} {}]\n",
                self.indent,
                if b.var_size < 0 { '-' } else { '+' },
                b.var_size.unsigned_abs(),
                item.index as i64,
                info.name()
            ));
        }
        None
    }

    fn binary_verbose(&mut self, b: &BinaryDir, info: &TagRef, item: &Item<'_>, mask: u64) {
        let size = if info.is_sub_dir() && info.format().is_none_or(|f| !f.truthy()) {
            item.more
        } else {
            item.len().min(item.more as f64) as i64
        };
        let mut extra = if mask != 0 { format!(", mask 0x{mask:02x}") } else { String::new() };
        if item.index != item.entry as f64 {
            extra += &format!(", offset 0x{:04x}", item.entry);
        }
        let start = item.entry + b.start;
        // (the count is a fraction if the size doesn't fit a format such as "int32u[$size/4]")
        let (format, count) = match (&item.count_text, item.count) {
            (Some(text), _) if text.is_empty() || *text == "0" => (item.format.clone(), None),
            (Some(text), _) => (pcat![item.format, "[", text, "]"], None),
            (None, Some(n)) if n.fract() != 0.0 => (pcat![item.format, "[", Sv::Num(n).to_pstr(), "]"], None),
            (None, n) => (item.format.clone(), n.map(|n| n as i64)),
        };
        let parms = Parms {
            table: Some(b.table),
            value: Some(item.val.clone()),
            data_pt: Some(b.data.clone()),
            size: Some(size),
            start: Some(start),
            addr: Some(start + b.base + b.data_pos),
            format: Some(format),
            count,
            extra: Some(extra.into()),
            ..Parms::default()
        };
        self.verbose_info(Some(item.id), Some(info), &parms);
    }

    /// Process a directory inside the binary data.
    fn binary_sub_dir(&mut self, b: &mut BinaryDir, info: &TagRef, item: &Item<'_>) {
        let Some(sub) = info.sub_dir() else { return };
        let Some(table) = sub.tag_table.as_ref().and_then(get_tag_table) else { return };
        let data_len = b.data.len() as i64;
        // use specified subdirectory length if given
        let mut len = item.more; // (or all of the remaining data)
        let size = format_size(&item.format);
        if info.format().is_some_and(|f| f.truthy()) && size != 0 {
            len = item.len().min(item.more as f64) as i64;
        } else if table.process_proc().is_some_and(|p| p.is("Image::ExifTool::ProcessBinaryData")) {
            // the rest of the data will be printed in the subdirectory
            b.next_index = b.size as f64 / b.increment as f64;
        }
        let mut base = b.base;
        if let Some(e) = &sub.base {
            let mut vars = Vars::new();
            vars.set("start", item.entry + b.start + b.data_pos);
            vars.set("base", b.base);
            base += self.run_int(e, &mut vars);
        }
        let mut dir = DirInfo {
            data_pt: Some(b.data.clone()),
            data_pos: Some(b.data_pos),
            data_len: Some(data_len),
            base: Some(base),
            ..DirInfo::default()
        };
        match &sub.start {
            Some(e) if e.src.contains(&b'$') => {
                // ignore directories with a zero offset (ie. missing Nikon ShotInfo entries)
                if !item.val.truthy() {
                    return;
                }
                let mut vars = Vars::new();
                vars.set("val", item.val.clone());
                vars.set("dirStart", b.start);
                let start = self.run_int(e, &mut vars);
                if start < b.start || start > data_len {
                    return;
                }
                dir.dir_start = Some(start);
                len = sub.get("DirLen").to_int();
                if len == 0 || len > data_len - start {
                    len = data_len - start;
                }
            }
            start => {
                let start = start.as_ref().map_or(0, |e| Sv::Str(e.src.clone()).to_int());
                dir.dir_start = Some(start + b.start + item.entry);
                dir.set("NotDup", 1);
            }
        }
        dir.dir_len = Some(len);
        self.no_unknown = false;
        self.process_directory_with(&mut dir, table, sub.process_proc.as_ref());
        if b.unknown < 2 {
            self.no_unknown = true;
        }
    }
}

impl Item<'_> {
    /// Length of the value in bytes.
    fn len(&self) -> f64 {
        if self.count.is_none() {
            warn_undef_var("$count", "multiplication (*)");
        }
        self.count.unwrap_or(0.0) * format_size(&self.format).max(1) as f64
    }
}

/// Split "int8u[$val{3}]" into the format and count expression.
pub(crate) fn split_count(format: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = format.iter().rposition(|&b| b == b']')?;
    let start = format[..end].iter().rposition(|&b| b == b'[')?;
    Some((&format[..start], &format[start + 1..end]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::{set_order, Order};
    use crate::engine::tag::TagInfo;
    use crate::taginfo;

    #[test]
    fn format_counts() {
        assert_eq!(split_count(b"int8u[$val{3}]"), Some((&b"int8u"[..], &b"$val{3}"[..])));
        assert_eq!(split_count(b"string[$size-4]"), Some((&b"string"[..], &b"$size-4"[..])));
        assert_eq!(split_count(b"int16u"), None);
    }

    fn read(et: &mut ExifTool, table: Table, data: &[u8]) -> Vec<(String, String)> {
        et.init();
        set_order(Order::Big);
        et.process_directory(&mut DirInfo::from_data(data), table);
        let mut keys: Vec<_> = et.value.keys().cloned().collect();
        keys.sort_by(|a, b| et.file_order[a].total_cmp(&et.file_order[b]));
        keys.iter().map(|k| (k.to_string(), et.value[k].to_text())).collect()
    }

    fn table(tags: Vec<(TagId, TagInfo)>) -> Table {
        let t = Table::new("Image::ExifTool::Test::Main");
        t.set("GROUPS", crate::groups!(0 => "Test", 1 => "Test", 2 => "Other"));
        t.set("PROCESS_PROC", "Image::ExifTool::ProcessBinaryData");
        t.set("TAG_PREFIX", "Test");
        t.set("FIRST_ENTRY", 0);
        for (id, tag) in tags {
            tag.set_table(t);
            tag.set_id(id.clone());
            t.insert(id, tag.into_ref());
        }
        t
    }

    /// The count of a format such as "int32u[$size/4]" may be a fraction. (Expected output from
    /// ExifTool.)
    #[test]
    fn fractional_count() {
        let mut et = ExifTool::new();
        et.init();
        et.options.verbose = 2.into();
        et.options.unknown = 1.into();
        et.options.text_out = crate::engine::out::OutFile::mem();
        et.indent.clear();
        set_order(Order::Big);
        let table = crate::engine::table::table("Pentax::FaceInfoK3III");
        et.process_directory(&mut DirInfo::from_data(&b"\0\0\0\x03\0\0\0\0\0\x62"[..]), table);
        let expected = "\
+ [BinaryData directory, 10 bytes]
| FaceImageSize = 3 0
| - Tag 0x0000 (8 bytes, int32u[2])
| FaceInfoK3III = 3 0
| - Tag '0.1', offset 0x0000 (10 bytes, int32u[2.5])
";
        assert_eq!(et.options.text_out.take().to_text(), expected);
    }

    /// Compared with the same table and data in Perl.
    #[test]
    fn values_at_fixed_positions() {
        let t = table(vec![
            (0.into(), taginfo! { "Name" => "First" }),
            (1.into(), taginfo! { "Name" => "Bits", "Mask" => 0xf0, "BitShift" => 4 }),
            ("1.1".into(), taginfo! { "Name" => "MoreBits", "Mask" => 0x0f, "BitShift" => 0 }),
            (2.into(), taginfo! { "Name" => "Word", "Format" => "int16u" }),
            (4.into(), taginfo! { "Name" => "Hidden1", "Unknown" => 1 }),
            (5.into(), taginfo! { "Name" => "Text", "Format" => "var_string" }),
            (6.into(), taginfo! { "Name" => "AfterText" }),
            (TagId::Int(-1), taginfo! { "Name" => "LastOne" }),
        ]);
        let mut et = ExifTool::new();
        let data = b"\x01\xab\x01\x00\x09abc\0\x07\x08\x63";
        let vals = read(&mut et, t, data);
        let pairs = |l: &[(&str, &str)]| -> Vec<(String, String)> {
            l.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
        };
        let known = [("First", "1"), ("Bits", "10"), ("MoreBits", "11"), ("Word", "256")];
        let mut want = known.to_vec();
        want.extend([("Text", "abc"), ("AfterText", "7"), ("LastOne", "1")]);
        assert_eq!(vals, pairs(&want));
        et.options.unknown = Sv::Int(2);
        let vals = read(&mut et, t, data);
        let mut want = known.to_vec();
        want.extend([("Hidden1", "9"), ("Text", "abc"), ("AfterText", "7"), ("Test_0x0007", "8"), ("Test_0x0008", "99")]);
        assert_eq!(vals, pairs(&want));
    }
}
