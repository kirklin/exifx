// SPDX-License-Identifier: GPL-3.0-or-later
//! Processing directories: finding tag definitions and reading binary tables.

use super::binary::{byte_order, format_size, get16u, get32u, get8u, read_value_rat, set_order};
use super::dirinfo::{DirInfo, Parms};
use super::table::{add_tag_to_table, get_tag_table, make_description, Table};
use super::tag::{Conv, TagId, TagInfo, TagRef};
use super::{globals, registry, ExifTool};
use crate::perl::eval::Vars;
use crate::perl::{warn, CodeRef, PStr, Sv};
use rustc_hash::FxHashMap;

/// Result of looking up a tag that may have a `Condition`.
#[derive(Clone)]
pub enum TagLookup {
    Found(TagRef),
    /// The condition depends on the value, which wasn't given.
    NeedValue,
    None,
}

impl TagLookup {
    pub fn found(self) -> Option<TagRef> {
        match self {
            TagLookup::Found(t) => Some(t),
            _ => None,
        }
    }
}

impl ExifTool {
    /// `$self->ProcessDirectory($dirInfo, $table)`: process a directory with the
    /// `PROCESS_PROC` of its table. Returns 1 on success.
    pub fn process_directory(&mut self, dir: &mut DirInfo, table: Table) -> i64 {
        self.process_directory_with(dir, table, None)
    }

    /// Same as [`ExifTool::process_directory`] with a specific processing function.
    ///
    /// @perl Image::ExifTool::ProcessDirectory
    pub fn process_directory_with(&mut self, dir: &mut DirInfo, table: Table, proc: Option<&CodeRef>) -> i64 {
        // use default proc from tag table or EXIF proc as fallback if no proc specified
        let proc = proc
            .cloned()
            .or_else(|| table.process_proc())
            .unwrap_or_else(|| registry::find_code("Image::ExifTool::Exif::ProcessExif"));
        // set directory name from default group0 name if not done already
        let name = match dir.dir_name.clone().filter(|n| !n.is_empty()) {
            Some(n) => n,
            None => {
                let g0 = table.group(0);
                // (use specific APP name)
                let app = g0.strip_prefix(b"APP").is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit));
                let n = if app { table.group(1) } else { g0 };
                dir.dir_name = Some(n.clone());
                n
            }
        };
        // guard against cyclical recursion into the same directory
        // (directories don't overlap if the length is zero)
        if let (Some(start), Some(pos), true) = (dir.dir_start, dir.data_pos, dir.dir_len != Some(0)) {
            let addr = start + pos + dir.base() + self.base;
            if let Some(prev) = self.processed.get(&addr).cloned() {
                if !dir.flag("NotDup") {
                    self.warn(format!("{name} pointer references previous {prev} directory"));
                    // patch for bug in Windows phone 7.5 O/S that writes incorrect InteropIFD pointer
                    if !(name == "GPS" && prev == "InteropIFD") {
                        return 0;
                    }
                }
            }
            if !table.var("ALLOW_REPROCESS").truthy() {
                self.processed.insert(addr, name.clone());
            }
        }
        let old_order = byte_order();
        let indent = self.indent.clone();
        let dir_name = self.dir_name.take();
        let compression = self.get("Compression");
        let subfile = self.get("SubfileType");
        self.list_tags.clear(); // don't build lists across different directories
        self.indent.push_str("| ");
        self.dir_name = Some(name.clone());
        self.path.push(name.clone());
        self.found_dir.insert(name);

        // process the directory
        let rtn = self.call_process(&proc, dir, table);

        self.path.pop();
        self.indent = indent;
        self.dir_name = dir_name;
        self.set("Compression", compression);
        self.set("SubfileType", subfile);
        set_order(old_order);
        rtn
    }

    /// `MetadataPath`: names of the directories being processed, joined with "-".
    pub fn metadata_path(&self) -> PStr {
        self.path.iter().map(|p| p.as_bytes()).collect::<Vec<_>>().join(&b'-').into()
    }

    /// `$self->GetTagInfo($table, $tagID)`: the definition of a tag. `None` if there
    /// is none, or if its condition depends on the value.
    pub fn get_tag_info(&mut self, table: Table, id: impl Into<TagId>) -> Option<TagRef> {
        self.find_tag_info(table, &id.into(), None, None, None).found()
    }

    /// `$self->GetTagInfo($table, $tagID, $valPt, $format, $count)`: the definition
    /// of a tag, evaluating the conditions of conditional tags. The value is binary
    /// data (or something else, depending on the kind of information).
    ///
    /// @perl Image::ExifTool::GetTagInfo
    pub fn find_tag_info(
        &mut self,
        table: Table,
        id: &TagId,
        val: Option<&Sv>,
        format: Option<&PStr>,
        count: Option<i64>,
    ) -> TagLookup {
        let entry = table.entry(id);
        for info in entry.iter().flat_map(|e| e.iter()) {
            if let Some(cond) = info.condition() {
                if val.is_none() && uses_value(&cond.src) {
                    return TagLookup::NeedValue;
                }
                let mut vars = Vars::new();
                if let Some(v) = val {
                    vars.set_ref("valPt", v.clone());
                }
                vars.set("format", format);
                vars.set("count", count);
                vars.set("tagID", id.to_sv());
                let r = self.eval_expr(&cond, &mut vars).unwrap_or_else(|e| {
                    globals::set_warning(Some(e));
                    Sv::Undef
                });
                if !r.truthy() {
                    if let Some(w) = globals::clean_warning(None) {
                        self.warn(format!("Condition {}: {w}", info.name()));
                    }
                    continue;
                }
            }
            // don't return Unknown tags unless that option is set or we are writing
            if info.unknown() != 0
                && !self.options.unknown.truthy()
                && (!self.flag("IsWriting") || info.added_unknown())
                && !(self.options.verbose.truthy()
                    || self.html_dump.is_some()
                    || (self.options.validate.truthy() && !info.added_unknown()))
            {
                return TagLookup::None;
            }
            return TagLookup::Found(info.clone());
        }
        // generate information for unknown tags (numerical only) if required
        // (Note: nothing is generated if there is a definition with a false condition,
        //  since $tagInfo is still set to the last one in that case)
        let known = entry.is_some_and(|e| !e.as_slice().is_empty());
        if let (false, TagId::Int(n @ 0..), false) = (known, id, self.no_unknown) {
            if self.options.unknown.truthy() || self.options.verbose.truthy() || self.html_dump.is_some() {
                let conv = table.print_conv().or_else(|| {
                    // limit length of printout (can be very long)
                    Some(Conv::Code(registry::find_code("Image::ExifTool::LimitLongValues")))
                });
                let hex = format!("0x{n:04x}");
                let prefix = table.tag_prefix();
                let t = TagInfo::new(format!("{prefix}_{hex}"));
                t.set_description(make_description(&prefix, Some(hex.as_bytes())));
                t.set_unknown(1);
                t.set_writable("0"); // can't write unknown tags
                t.set_print_conv(conv);
                t.set_added_unknown(1);
                // add tag information to table
                return TagLookup::Found(add_tag_to_table(table, id, t, false));
            }
        }
        TagLookup::None
    }

    /// Read a table of values at fixed positions.
    ///
    /// @perl Image::ExifTool::ProcessBinaryData
    pub fn process_binary_data(&mut self, dir: &mut DirInfo, table: Table) -> i64 {
        let data = dir.data();
        let data_len = data.len() as i64;
        let dir_start = dir.start();
        let max_len = data_len - dir_start;
        let base = dir.base();
        let data_pos = dir.pos();
        let mut verbose = self.verbose();
        let unknown = self.unknown();
        let size = dir.dir_len.filter(|&s| s <= max_len).unwrap_or(max_len);
        // get default format ('int8u' unless specified)
        let mut default_format = table.format().filter(|f| !f.is_empty()).unwrap_or(PStr::from_static(b"int8u"));
        let mut increment = format_size(&default_format);
        if increment == 0 {
            warn(format!("Unknown format {default_format}\n"));
            default_format = PStr::from_static(b"int8u");
            increment = 1;
        }
        // prepare list of tag numbers to extract
        let mut top_index = 0;
        let tags: Vec<TagId> = if let (true, Some(first)) = (unknown > 1, table.first_entry()) {
            // scan through entire binary table
            // (but don't create a stupid number of tags if data is huge)
            top_index = size.min(65536) / increment;
            let mut tags: Vec<TagId> = (first..top_index).map(TagId::Int).collect();
            // add in floating point tag ID's if they exist
            let frac: Vec<TagId> = table.keys().into_iter().filter(|k| k.to_pstr().contains(&b'.')).collect();
            if !frac.is_empty() {
                tags.extend(frac);
                tags.sort_by(|a, b| a.num().total_cmp(&b.num()));
            }
            tags
        } else if let Some(l) = dir.get("DataMember").as_list() {
            verbose = 0; // no verbose output of extracted values when writing
            l.iter().map(TagId::from).collect()
        } else if dir.flag("MixedTags") {
            // process sorted integer-ID tags only
            table.sorted_keys().into_iter().filter(|k| matches!(k, TagId::Int(0..))).collect()
        } else {
            // extract known tags in numerical order
            let mut tags = table.keys();
            let order = |k: &TagId| if k.num() < 0.0 { k.num() + 1e9 } else { k.num() };
            tags.sort_by(|a, b| order(a).total_cmp(&order(b)));
            tags
        };
        if verbose != 0 {
            self.verbose_dir_order("BinaryData", None, Some(size));
        }
        // avoid creating unknown tags for tags that fail condition if Unknown is 1
        self.no_unknown = unknown < 2;
        let mut vals: FxHashMap<TagId, Sv> = FxHashMap::default();
        let mut next_index = 0f64;
        let mut var_size = 0i64;
        let want_var = dir.get("VarFormatData");
        let save_bin = self.options.save_bin.truthy();
        for id in tags {
            let index = id.num();
            let mut save_next = None;
            let mut was_var = false;
            let mut rational = None;
            let mut bin_val = None;
            let mut val = Sv::Undef;
            let info = if table.contains(&id) {
                let info = match self.find_tag_info(table, &id, None, None, None) {
                    TagLookup::Found(t) => t,
                    TagLookup::None => continue,
                    TagLookup::NeedValue => {
                        // offset of value relative to directory start (or ignore if negative)
                        let mut entry = index.trunc() as i64 * increment + var_size;
                        if entry < 0 {
                            entry += size;
                        }
                        if entry < 0 || entry >= size {
                            continue;
                        }
                        let v = Sv::Str(data.substr(entry + dir_start, (size - entry).min(128)));
                        match self.find_tag_info(table, &id, Some(&v), None, None).found() {
                            Some(t) => t,
                            None => continue,
                        }
                    }
                };
                if info.unknown() != 0 && (info.unknown() > unknown || index < next_index) {
                    continue;
                }
                info
            } else if let (true, TagId::Int(i)) = (top_index != 0, &id) {
                // (tags at negative indices are relative to the end)
                let i = *i;
                if table.contains(i - top_index) {
                    match self.get_tag_info(table, i - top_index) {
                        Some(t) => t,
                        None => continue,
                    }
                } else {
                    // don't generate unknown tags in binary tables unless Unknown > 1
                    if unknown <= 1 || index < next_index {
                        continue; // (skip if data already used)
                    }
                    match self.get_tag_info(table, i) {
                        Some(t) => {
                            t.set_unknown(2); // set unknown to 2 for binary unknowns
                            t
                        }
                        None => continue,
                    }
                }
            } else {
                continue;
            };
            // get relative offset of this entry
            let mut entry = index.trunc() as i64 * increment + var_size;
            // allow negative indices to represent bytes relative to end
            if entry < 0 {
                entry += size;
                if entry < 0 {
                    continue;
                }
            }
            let mut more = size - entry;
            if more <= 0 {
                break; // all done if we have reached the end of data
            }
            let mut count = 1i64;
            let mut format = match info.format().filter(|f| !f.is_empty()) {
                None => default_format.clone(),
                Some(f) if f == "string" => {
                    // string with no specified count runs to end of block
                    count = more;
                    f
                }
                Some(f) if f == "pstring" => {
                    count = get8u(&data, entry + dir_start);
                    entry += 1;
                    more -= 1;
                    "string".into()
                }
                Some(f) => f,
            };
            if format_size(&format) == 0 {
                if let Some((f, expr)) = split_count(&format) {
                    // handle format count field
                    let expr = PStr::from(expr);
                    let mut vars = Vars::new();
                    vars.set_hash("val", vals.iter().map(|(k, v)| (k.to_pstr(), v.clone())).collect());
                    vars.set("size", size);
                    vars.set("varSize", var_size);
                    format = PStr::from(f);
                    match self.eval_src(&expr, &mut vars) {
                        Ok(v) => count = v.to_int(),
                        Err(e) => {
                            warn(format!("Format {}: {e}", info.name()));
                            continue;
                        }
                    }
                    if count < 0 {
                        continue;
                    }
                    // allow a variable-length value of any format
                    // (note: the next incremental index points to data immediately after
                    //  this value, regardless of the size of this value, even if it is zero)
                    if let Some(f) = format.strip_prefix(b"var_") {
                        format = PStr::from(f);
                        var_size += count * format_size(&format).max(1) - increment;
                        was_var = true;
                        // save variable size data if required for writing
                        save_var(&want_var, &id, var_size, &format, false);
                        // don't extract value if large and we wanted it just to get
                        // the variable-format information when writing
                        if info.flag("LargeTag") && want_var.is_array() {
                            continue;
                        }
                    }
                } else if let Some(f) = format.clone().strip_prefix(b"var_") {
                    // handle variable-length string formats
                    format = PStr::from(f);
                    let mut n: Option<i64> = None;
                    let at = |e: i64| data.get((e + dir_start).max(0) as usize..).unwrap_or(&[]);
                    match f {
                        b"ustring" => {
                            n = at(entry).as_chunks::<2>().0.iter().position(|c| *c == [0, 0]).map(|i| i as i64 * 2 + 2);
                            var_size -= 2; // (count includes base size of 2 bytes)
                        }
                        b"pstring" => {
                            n = Some(get8u(&data, entry + dir_start));
                            entry += 1;
                            more -= 1;
                        }
                        b"pstr32" | b"ustr32" => {
                            if more < 4 {
                                break;
                            }
                            let c = get32u(&data, entry + dir_start);
                            n = Some(if f == b"ustr32" { c * 2 } else { c });
                            entry += 4;
                            more -= 4;
                            next_index += 4.0 / increment as f64; // (increment next index for int32u)
                        }
                        b"int16u" => {
                            // int16u size of binary data to follow
                            if more < 2 {
                                break;
                            }
                            n = Some(get16u(&data, entry + dir_start) + 2);
                            var_size -= 2; // (count includes size word)
                            format = "undef".into();
                        }
                        b"ue7" => {
                            let (v, c) = crate::formats::bpg::get_ue7(&data, entry + dir_start);
                            if v.is_undef() {
                                break;
                            }
                            val = v;
                            n = Some(c);
                            var_size -= 1; // (count includes base size of 1 byte)
                        }
                        _ => {
                            if let Some(i) = at(entry).iter().position(|&b| b == 0) {
                                n = Some(i as i64 + 1);
                                var_size -= 1; // (count includes base size of 1 byte)
                            }
                        }
                    }
                    count = n.filter(|&n| n <= more).unwrap_or(more);
                    var_size += count; // shift subsequent indices
                    if val.is_undef() {
                        let mut v = data.substr(entry + dir_start, count);
                        if f == b"ustring" || f == b"ustr32" {
                            v = self.decode(&v, "UTF16");
                        }
                        if format != "undef" {
                            // truncate at null
                            let n = v.iter().position(|&b| b == 0).unwrap_or(v.len());
                            v = v.slice(..n);
                        }
                        val = Sv::Str(v);
                    }
                    if save_bin {
                        bin_val = Some(data.substr(entry + dir_start, count));
                    }
                    was_var = true;
                    // save variable size data if required for writing
                    save_var(&want_var, &id, var_size, &format, false);
                }
            }
            // hook to allow format, etc to be set dynamically
            let mut off_adj = None;
            if let Some(hook) = info.str("Hook") {
                let old_var = var_size;
                let mut vars = Vars::new();
                vars.set("format", &format);
                vars.set("varSize", var_size);
                vars.set("size", size);
                vars.set_ref("dataPt", Sv::Str(data.clone()));
                vars.set("pos", entry + dir_start);
                let _ = self.eval_src(&hook, &mut vars);
                format = vars.get("format").to_pstr();
                var_size = vars.get("varSize").to_int();
                // save variable size data if required for writing (in case changed by Hook)
                if want_var.is_array() {
                    save_var(&want_var, &id, var_size, &format, was_var); // (removes previous entry)
                } else if var_size != old_var && verbose > 2 {
                    let sign = if var_size < 0 { '-' } else { '+' };
                    off_adj = Some(format!(
                        "{}[offsets adjusted by {sign}0x{:04x} after 0x{:04x} {}]\n",
                        self.indent,
                        var_size.abs(),
                        index as i64,
                        info.name()
                    ));
                }
            }
            if unknown > 1 && !info.flag("LookAhead") {
                // calculate next valid index for unknown tag
                let mut ni = index.trunc();
                if !was_var {
                    ni += (format_size(&format).max(1) * count) as f64 / increment as f64;
                }
                save_next = Some(next_index);
                if next_index <= ni {
                    next_index = ni;
                }
            }
            // allow large tags to be excluded from extraction
            // (provides a work-around for some tight memory situations)
            if info.flag("LargeTag") && self.excl_tag_lookup.contains(&info.name().to_ascii_lowercase()[..]) {
                continue;
            }
            // read value now if necessary
            let subdir = info.sub_dir();
            let mut mask = 0;
            if val.is_undef() || subdir.is_some() {
                (val, rational) = read_value_rat(&data, entry + dir_start, &format, Some(count), Some(more));
                if val.is_undef() {
                    continue;
                }
                mask = info.mask().unwrap_or(0);
                if mask != 0 {
                    val = Sv::Int((val.to_int() & mask) >> info.bit_shift().unwrap_or(0));
                }
            }
            if verbose != 0 && info.hidden().unwrap_or(0) == 0 {
                let len = if subdir.is_none() || info.format().is_some() {
                    (count * format_size(&format).max(1)).min(more)
                } else {
                    more
                };
                let mut extra = if mask != 0 { format!(", mask 0x{mask:02x}") } else { String::new() };
                if index != entry as f64 {
                    extra += &format!(", offset 0x{entry:04x}");
                }
                let p = Parms {
                    table: Some(table),
                    value: Some(val.clone()),
                    data_pt: Some(data.clone()),
                    size: Some(len),
                    start: entry + dir_start,
                    addr: Some(entry + dir_start + base + data_pos),
                    format: Some(format.clone()),
                    count: Some(count),
                    extra: Some(extra.into()),
                    ..Parms::default()
                };
                self.verbose_info(Some(&id), Some(&info), &p);
            }
            if let Some(m) = off_adj {
                self.vprint(2, m);
            }
            // parse nested BinaryData directories
            if let Some(sub) = subdir {
                let Some(sub_table) = sub.tag_table.as_ref().and_then(get_tag_table) else { continue };
                let mut len;
                // use specified subdirectory length if given
                if info.format().is_some() && format_size(&format) != 0 {
                    len = (count * format_size(&format)).min(more);
                } else {
                    len = more; // directory size is all of remaining data
                    if sub_table.process_proc().is_some_and(|p| p.is("Image::ExifTool::ProcessBinaryData")) {
                        // the rest of the data will be printed in the subdirectory
                        next_index = size as f64 / increment as f64;
                    }
                }
                let mut sub_base = base;
                if let Some(e) = &sub.base {
                    let mut vars = Vars::new();
                    vars.set("start", entry + dir_start + data_pos);
                    vars.set("base", base);
                    sub_base = self.eval_int(e, &mut vars) + base;
                }
                let mut start;
                let mut not_dup = false;
                match &sub.start {
                    Some(e) if e.src.contains(&b'$') => {
                        // ignore directories with a zero offset (ie. missing Nikon ShotInfo entries)
                        if !val.truthy() {
                            continue;
                        }
                        let mut vars = Vars::new();
                        vars.set("val", val.clone());
                        vars.set("dirStart", dir_start);
                        start = self.eval_int(e, &mut vars);
                        if start < dir_start || start > data_len {
                            continue;
                        }
                        len = sub.get("DirLen").to_int();
                        if len == 0 || len > data_len - start {
                            len = data_len - start;
                        }
                    }
                    e => {
                        start = e.as_ref().map_or(0, |e| Sv::Str(e.src.clone()).to_int());
                        start += dir_start + entry;
                        not_dup = true;
                    }
                }
                let mut d = DirInfo {
                    data_pt: Some(data.clone()),
                    data_pos: Some(data_pos),
                    data_len: Some(data_len),
                    dir_start: Some(start),
                    dir_len: Some(len),
                    base: Some(sub_base),
                    ..DirInfo::default()
                };
                if not_dup {
                    d.set("NotDup", 1);
                }
                self.no_unknown = false;
                self.process_directory_with(&mut d, sub_table, sub.process_proc.as_ref());
                self.no_unknown = unknown < 2;
                continue;
            }
            if let Some(e) = info.str("IsOffset").filter(|e| *e != "3" && *e != "0") {
                let mut vars = Vars::new();
                vars.set("val", val.clone());
                vars.set("et", Sv::Et);
                if self.eval_src(&e, &mut vars).is_ok_and(|r| r.truthy()) {
                    val = crate::perl::num::add(&val, &Sv::Int(base + self.base));
                }
            }
            vals.insert(id.clone(), val.clone());
            let old_base = self.base;
            if info.flag("SetBase") {
                self.base += base;
            }
            let key = self.found_tag(&info, val);
            self.base = old_base;
            match key {
                Some(k) => {
                    if rational.is_some() || bin_val.is_some() {
                        let x = self.tag_extra.entry(k).or_default();
                        if rational.is_some() {
                            x.rational = rational;
                        }
                        if bin_val.is_some() {
                            x.bin_val = bin_val;
                        }
                    }
                }
                // don't increment nextIndex if we didn't extract a tag
                None => next_index = save_next.unwrap_or(next_index),
            }
        }
        self.no_unknown = false;
        1
    }
}

/// `$condition =~ /\$(valPt|format|count)\b/`
fn uses_value(src: &[u8]) -> bool {
    src.iter().enumerate().filter(|(_, b)| **b == b'$').any(|(i, _)| {
        ["valPt", "format", "count"].iter().any(|n| {
            src[i + 1..]
                .strip_prefix(n.as_bytes())
                .is_some_and(|r| !r.first().is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_'))
        })
    })
}

/// Split "int8u[$val{3}]" into the format and count expression.
pub(crate) fn split_count(format: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = format.iter().rposition(|&b| b == b']')?;
    let start = format[..end].iter().rposition(|&b| b == b'[')?;
    Some((&format[..start], &format[start + 1..end]))
}

/// Add an entry to the `VarFormatData` list of `$dirInfo`, optionally replacing the
/// last one.
fn save_var(list: &Sv, id: &TagId, size: i64, format: &PStr, replace: bool) {
    if let Sv::Array(a) = list {
        let mut a = a.borrow_mut();
        if replace {
            a.pop();
        }
        a.push(Sv::list(vec![id.to_sv(), Sv::Int(size), Sv::Str(format.clone())]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condition_variables() {
        assert!(uses_value(b"$$valPt =~ /^x/"));
        assert!(uses_value(b"$count == 3"));
        assert!(!uses_value(b"$$self{Model} =~ /x/ and $counter"));
        assert_eq!(split_count(b"int8u[$val{3}]"), Some((&b"int8u"[..], &b"$val{3}"[..])));
        assert_eq!(split_count(b"string[$size-4]"), Some((&b"string"[..], &b"$size-4"[..])));
        assert_eq!(split_count(b"int16u"), None);
    }
}
