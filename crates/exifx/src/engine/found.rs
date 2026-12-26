// SPDX-License-Identifier: GPL-3.0-or-later
//! Storing the tags that are found, warnings and errors, and the file type.

use super::{addr, filetype, globals, ExifTool};
use super::binary::{byte_order, get16u, read_value_rat, set_byte_order, set_order, toggle_byte_order};
use super::dirinfo::{DirInfo, Parms};
use super::table::{add_tag_to_table, capitalize_words, get_tag_table, remove_illegal, Table};
use super::tag::{own_group, TagId, TagInfo, TagRef};
use crate::value::ToSize;
use crate::{groups, strcat};
use crate::tables::Cx;
use crate::tables::def::Conv;
use crate::tables::file_types::NORMAL_EXTENSIONS;
use crate::value::{LookUp, Str, Value, Values};
use crate::value::num::forget_empty_text;
use crate::warnings::warn;

/// What [`ExifTool::found_tag`] accepts: a definition, or the name of a tag.
pub enum TagArg<'a> {
    Info(&'a TagRef),
    Name(Str),
}

impl<'a> From<&'a TagRef> for TagArg<'a> {
    fn from(t: &'a TagRef) -> Self {
        TagArg::Info(t)
    }
}
impl From<&str> for TagArg<'_> {
    fn from(s: &str) -> Self {
        TagArg::Name(s.into())
    }
}
impl From<Str> for TagArg<'_> {
    fn from(s: Str) -> Self {
        TagArg::Name(s)
    }
}
impl From<&Str> for TagArg<'_> {
    fn from(s: &Str) -> Self {
        TagArg::Name(s.clone())
    }
}

impl ExifTool {
    /// Store the value of a tag. The tag is given by its definition, or by the name of a tag in the Extra table. Returns
    /// the tag key, or `None` if the tag was ignored.
    pub fn found_tag<'a>(&mut self, tag: impl Into<TagArg<'a>>, value: impl Into<Value>) -> Option<Str> {
        self.found_tag_in(tag, value, None, None)
    }

    /// Same as [`ExifTool::found_tag`], with group names for families 0 and 1.
    pub fn found_tag_in<'a>(
        &mut self,
        tag: impl Into<TagArg<'a>>,
        value: impl Into<Value>,
        g0: Option<Str>,
        g1: Option<Str>,
    ) -> Option<Str> {
        let mut value: Value = value.into();
        let (info, mut tag, table) = match tag.into() {
            TagArg::Info(t) => {
                let name = t.name();
                if !name.truthy() {
                    warn("No tag name\n");
                    return None;
                }
                (t.clone(), name, t.table())
            }
            TagArg::Name(name) => {
                // look for tag in Extra
                let table = get_tag_table("Extra")?;
                let info = self.get_tag_info(table, &name).unwrap_or_else(|| {
                    // make temporary definition if tag doesn't exist in Extra
                    // (not advised to do this since the tag won't show in list)
                    let t = TagInfo::new(&name);
                    t.set_groups(groups!(0 => own_group(), 1 => own_group(), 2 => own_group()));
                    t.into_ref()
                });
                if self.verbose() != 0 {
                    self.verbose_info(None, Some(&info), &Parms::value(value.clone()));
                }
                (info, name, Some(table))
            }
        };
        // get tag priority
        let mut priority = info.priority();
        if priority.is_none() {
            priority = table.and_then(|t| t.priority());
            if priority.is_none() && info.avoid() {
                priority = Some(0);
            }
        }
        let set = |g: Option<Str>| g.filter(Str::truthy);
        let mut grps = [
            set(g0).or_else(|| self.set_group0.clone()),
            set(g1).or_else(|| self.set_group1.clone()),
        ];
        if self.options.ignore_groups.truthy() {
            for (i, g) in grps.iter().enumerate() {
                let g = g.clone().or_else(|| set(info.groups()?.get(i))).or_else(|| Some(info.table()?.group(i)));
                let g = g.unwrap_or_default().to_ascii_lowercase();
                if self.is_ignored_group(&g) || self.is_ignored_group(&[i.to_string().as_bytes(), &g].concat()) {
                    return None;
                }
            }
        }
        if value.is_defined() && !value.is_ref() && value.to_str().is_empty() {
            forget_empty_text();
        }
        if let Some(Conv::Func(f)) = info.raw_conv() {
            // the values of the other tags for a Composite tag
            let mut items = Vec::new();
            if let (Some(h), true) = (value.as_hash(), info.is_composite()) {
                for (k, v) in h.iter() {
                    let i = Value::Str(k.clone()).to_int().to_size();
                    if items.len() <= i {
                        items.resize(i + 1, Value::Undef);
                    }
                    items[i] = self.value.get(&v.to_str()).cloned().unwrap_or_default();
                }
            }
            let mut cx = Cx { tag: tag.clone(), groups: grps, ..Cx::of(self, &info) };
            cx.val = Values::from(items).named("val");
            let result = cx.convert(f, value.or_missing("$val"));
            // (the formula may change these)
            grps = cx.groups.map(set);
            value = self.raw_conv_result(result, &tag)?;
        }
        // ignore specified tags (AFTER doing RawConv if necessary!)
        if self.options.ignore_tags.truthy() {
            let lc = tag.to_ascii_lowercase();
            if self.is_ignored_tag(b"all") {
                if !self.req_tag_lookup.contains(&lc[..]) {
                    return None;
                }
            } else if self.is_ignored_tag(&lc) {
                return None;
            }
        }
        let id = addr(&info);
        let mut no_list_del = false;
        // handle duplicate tag names
        if self.value.get(&tag).is_some_and(Value::is_defined) {
            // add to list if there is an active list for this tag
            if let Some(key) = self.list_tags.get(&id).cloned() {
                tag = key; // use key from previous list tag
                if self.no_list.is_some() {
                    // accumulate list in TAG_EXTRA "NoList" element
                    let old = self.value.get(&tag).cloned().unwrap_or_default();
                    let extra = self.tag_extra.entry(tag.clone()).or_default();
                    extra.no_list.get_or_insert_with(|| vec![old]).push(value.clone());
                    no_list_del = true; // set flag to delete this tag if re-listed
                } else {
                    let list = self.value.entry(tag.clone()).or_default();
                    if !list.is_array() {
                        *list = Value::list(vec![std::mem::take(list)]);
                    }
                    list.push(value);
                    return Some(tag); // return without creating a new entry
                }
            }
            // get next available tag key
            let n = self.dupl_tag.entry(tag.clone()).or_insert(0);
            *n += 1;
            let next = Str::from(format!("{tag} ({n})"));
            // take tag with highest priority:
            // promote existing 0-priority tag so it takes precedence over a new 0-tag
            // (unless old tag was a sub-document and new tag isn't. Also, never override
            //  a Warning tag because they may be added by ValueConv, which could be confusing)
            let old_doc = self.tag_extra.get(&tag).and_then(|x| x.g3.clone());
            let mut old_priority = self.priority.get(&tag).copied().unwrap_or(0);
            if old_priority == 0 && (self.doc_num.truthy() || tag == "Warning" || old_doc.is_none()) {
                old_priority = 1;
            }
            // set priority for this tag
            let dir = self.dir_name.clone().filter(|d| !d.is_empty());
            let p = match priority {
                // increase 0-priority tags if this is the priority directory
                Some(0) if dir.as_ref().is_some_and(|d| *d == self.priority_dir) => 1,
                Some(p) => p,
                None if self.low_priority_dir.contains(&b"*"[..])
                    || dir.is_some_and(|d| self.low_priority_dir.contains(&d)) =>
                {
                    0 // default is 0 for a LOW_PRIORITY_DIR
                }
                None => 1, // the normal default
            };
            let same_doc = !self.doc_num.truthy() || old_doc.is_some_and(|g| self.doc_num.str_eq(&g));
            if p >= old_priority && same_doc && !no_list_del {
                // move existing tag out of the way since this tag is higher priority
                self.move_tag(&tag, &next);
            } else {
                tag = next; // don't override the existing tag
            }
            self.priority.insert(tag.clone(), p);
            if no_list_del {
                self.tag_extra.entry(tag.clone()).or_default().no_list_del = true;
            }
        } else if let Some(p) = priority.filter(|p| *p != 0) {
            // set tag priority (only if exists and is non-zero)
            self.priority.insert(tag.clone(), p);
        }

        // save the raw value, file order, tag definition and group names
        let simple = !value.is_ref();
        let raw = if self.options.validate.truthy() && simple { Some(value.clone()) } else { None };
        self.value.insert(tag.clone(), value);
        self.num_found += 1;
        self.file_order.insert(tag.clone(), self.num_found as f64);
        self.tag_info.insert(tag.clone(), info.clone());
        let path = if self.options.save_path.truthy() { Some(self.metadata_path()) } else { None };
        let doc = self.doc_num.truthy().then(|| self.doc_num.to_str());
        let extra = self.tag_extra.entry(tag.clone()).or_default();
        // set dynamic groups 0, 1 and 3 if necessary
        let [g0, g1] = grps;
        if g0.is_some() {
            extra.g0 = g0;
        }
        if g1.is_some() {
            extra.g1 = g1;
        }
        // save path if requested
        if path.is_some() {
            extra.g5 = path;
        }
        if let Some(d) = doc {
            extra.g3 = Some(d.clone());
            // keep track of maximum 1st-level sub-document number
            let n = d.iter().take_while(|b| b.is_ascii_digit()).count();
            if n > 0 {
                self.doc_count = self.doc_count.max(Value::Str(d.slice(..n)).to_int());
            }
            self.has_doc.insert(d);
        }
        // remember this definition if we will be accumulating values in a list
        // (but don't override earlier list if this may be deleted by NoListDel flag)
        if info.is_list() && self.no_list != Some(true) && !no_list_del {
            self.list_tags.insert(id, tag.clone());
        }
        // validate tag if requested (but only for simple values, because this could
        // result in infinite recursion if called for a Composite tag)
        if let Some(v) = raw {
            crate::formats::validate::validate_raw(self, &tag, &v);
        }
        Some(tag)
    }

    /// Change the key of a tag, to make room for one with higher priority.
    fn move_tag(&mut self, from: &Str, to: &Str) {
        fn mv<V>(m: &mut rustc_hash::FxHashMap<Str, V>, from: &Str, to: &Str) {
            match m.remove(from) {
                Some(v) => m.insert(to.clone(), v),
                None => m.remove(to),
            };
        }
        // (NOTE: any new members added here must also be added to delete_tag())
        mv(&mut self.priority, from, to);
        mv(&mut self.value, from, to);
        mv(&mut self.file_order, from, to);
        mv(&mut self.tag_extra, from, to);
        self.both.remove(from);
        if let Some(info) = self.tag_info.remove(from) {
            // update tag key for list if necessary
            if let Some(k) = self.list_tags.get_mut(&addr(&info)) {
                *k = to.clone();
            }
            self.tag_info.insert(to.clone(), info);
        }
        // update this key if used in a Composite tag
        if let Some(refs) = self.comp_keys.remove(from) {
            for (h, k) in &refs {
                h.borrow_mut().insert(k.clone(), Value::Str(to.clone()));
            }
            self.comp_keys.insert(to.clone(), refs);
        }
    }

    /// `HandleTag`: look up a tag in a table and store
    /// its value, or process it if it is a directory.
    pub fn handle_tag(&mut self, table: Table, id: impl Into<TagId>, val: impl Into<Value>) -> Option<Str> {
        self.handle_tag_with(table, id, val, Parms::default())
    }

    /// Same as [`ExifTool::handle_tag`] with parameters. If the value is undef, it is
    /// read from the data in the parameters.
    pub fn handle_tag_with(
        &mut self,
        table: Table,
        id: impl Into<TagId>,
        val: impl Into<Value>,
        mut parms: Parms,
    ) -> Option<Str> {
        let id: TagId = id.into();
        let mut val: Value = val.into();
        let verbose = self.verbose();
        let has_verbose = self.options.verbose.truthy();
        let pfmt = parms.format.clone();
        let mut data_pt = parms.data_pt.clone();
        let mut found = match &parms.tag_info {
            Some(t) => super::dirs::TagLookup::Found(t.clone()),
            None => {
                let v = val.clone().defined();
                self.find_tag_info(table, &id, v.as_ref(), pfmt.as_ref(), parms.count)
            }
        };
        // get binary data for Condition if necessary
        if let (super::dirs::TagLookup::NeedValue, Some(d)) = (&found, &data_pt) {
            let start = parms.start.unwrap_or(0);
            let size = parms.size.unwrap_or(d.len() as i64 - start);
            if start + size > d.len() as i64 {
                return None;
            }
            // max 1024 bytes available for the Condition
            let dat = Value::Str(d.substr(start, size.min(1024)));
            found = self.find_tag_info(table, &id, Some(&dat), pfmt.as_ref(), parms.count);
        }
        let mut no_info = false;
        let info = match found.found() {
            Some(t) => t,
            None if parms.make_tag_info == 1
                || parms.make_tag_info != 0 && (has_verbose || self.options.unknown.truthy()) =>
            {
                if has_verbose && parms.make_tag_info == 1 {
                    self.vprint(0, strcat![self.indent, "[adding ", id.to_str(), "]\n"]);
                }
                let t = TagInfo::new(made_up_name(&id.to_str()));
                if parms.make_tag_info != 1 {
                    t.set_unknown(1);
                }
                add_tag_to_table(table, &id, t, false)
            }
            None => {
                if !has_verbose {
                    return None;
                }
                no_info = true;
                TagInfo::new(strcat!["tag ", id.to_str()]).into_ref() // create temporary definition
            }
        };
        let subdir = if no_info { None } else { info.sub_dir() };
        let mut format: Option<Str> = None;
        let mut rational = None;
        let mut bin_val = None;
        // read value if not done already (not necessary for subdir)
        if val.is_undef() && !(subdir.is_some() && !info.is_writable() && info.raw_conv().is_none()) {
            let start = parms.start.unwrap_or(0);
            let len = data_pt.as_ref().map_or(-1, |d| d.len() as i64);
            let size = parms.size.unwrap_or(len.max(0));
            // read from data in memory if possible
            if start < 0 || start + size > len {
                self.warn(format!("Error extracting value for {}", info.name()));
                return None;
            }
            let d = data_pt.clone().unwrap_or_default();
            let set = |f: Option<Str>| f.filter(Str::truthy);
            format = set(info.format()).or_else(|| set(table.format()));
            if format.is_none() {
                format = pfmt.clone().filter(|f| super::binary::format_size(f) != 0);
            }
            match &format {
                None => val = Value::Str(d.substr(start, size)),
                Some(f) => {
                    let old = byte_order();
                    if let Some(o) = set(info.str("ByteOrder")) {
                        set_byte_order(&o);
                    }
                    (val, rational) = read_value_rat(&d, start, f, info.count(), Some(size));
                    set_order(old);
                }
            }
            if self.options.save_bin.truthy() {
                bin_val = Some(d.substr(start, size));
            }
        }
        // do verbose print if necessary
        if has_verbose || verbose != 0 {
            let mut p = parms.clone();
            p.value = Some(match &rational {
                Some(r) => Value::from(format!("{} ({r})", val.to_text())),
                None => val.clone(),
            });
            p.table = Some(table);
            if let Some(f) = &format {
                let n = parms.size.unwrap_or(0) / super::binary::format_size(f).max(1);
                p.format = Some(format!("{f}[{n}]").into());
            }
            self.verbose_info((!p.no_id).then_some(&id), if no_info { None } else { Some(&info) }, &p);
        }
        if no_info {
            return None;
        }
        if let Some(sub) = subdir {
            if info.maker_notes().unwrap_or(0) != 0 && self.options.fast_scan.to_int() > 1 {
                return None; // don't process maker note directories when FastScan > 1
            }
            let mut start = parms.start; // (may be undefined)
            let mut len = parms.size;
            if let Some(conv) = info.raw_conv().filter(|_| !info.is_writable()) {
                val = self.raw_conv_value(&conv, val, &id.to_str(), &info)?;
                let d = val.data();
                start = Some(0);
                len = Some(d.len() as i64);
                data_pt = Some(d);
            } else if data_pt.is_none() {
                data_pt = Some(val.data());
            }
            if let Some(pos) = sub.start {
                let offset = pos.position(0, 0, 0);
                start = Some(start.unwrap_or(0) + offset);
                len = Some(len.unwrap_or(0) - offset);
            }
            // process subdirectory information
            let data = data_pt.unwrap_or_default();
            let mut dir = DirInfo {
                dir_name: sub.dir_name().or_else(|| info.name_opt()),
                data_len: Some(data.len() as i64),
                data_pt: Some(data.clone()),
                data_pos: parms.data_pos,
                dir_start: start,
                dir_len: len,
                dir_id: Some(id.to_value()),
                parent: parms.parent.take(),
                base: parms.base,
                multi: sub.more_int("Multi"),
                tag_info: Some(info.clone()),
                raf: parms.raf.take(),
                ..DirInfo::default()
            };
            // (some values are lists or hashes instead of binary data)
            if val.is_array() || val.is_hash() {
                dir.set("DataRef", val.clone());
            }
            if let Some(ignore) = sub.more("IgnoreProp") {
                dir.set("IgnoreProp", ignore.to_value());
            }
            let old = byte_order();
            match sub.byte_order {
                "" => {}
                // attempt to determine the byte ordering of an IFD-style subdirectory
                "Unknown" => {
                    if start.unwrap_or(0) + 2 <= len.unwrap_or(0) {
                        let num = get16u(&data, start.unwrap_or(0));
                        if num & 0xff00 != 0 && (num >> 8) > (num & 0xff) {
                            toggle_byte_order();
                        }
                    }
                }
                order => {
                    set_byte_order(order);
                }
            }
            let sub_table = sub.table().unwrap_or(table);
            self.process_directory_with(&mut dir, sub_table, sub.process.or(parms.process));
            set_order(old);
            // return now unless directory is writable as a block
            if !info.is_writable() {
                return None;
            }
        }
        let key = self.found_tag(&info, val)?;
        // save original components of rational numbers and original binary value
        if rational.is_some() || bin_val.is_some() {
            let x = self.tag_extra.entry(key.clone()).or_default();
            if rational.is_some() {
                x.rational = rational;
            }
            if bin_val.is_some() {
                x.bin_val = bin_val;
            }
        }
        Some(key)
    }

    /// Apply a `RawConv` before processing a directory. Problems are reported as warnings. `None` if there is no value.
    pub fn raw_conv_value(&mut self, conv: &Conv, val: Value, tag: &Str, info: &TagRef) -> Option<Value> {
        let Conv::Func(f) = conv else { return val.defined() };
        let result = Cx { tag: tag.clone(), ..Cx::of(self, info) }.convert(*f, val.or_missing("$val"));
        self.raw_conv_result(result, tag)
    }

    fn raw_conv_result(&mut self, result: Result<Value, Str>, tag: &Str) -> Option<Value> {
        let value = result.unwrap_or_else(|e| {
            globals::set_warning(Some(e));
            Value::Undef
        });
        if let Some(w) = globals::clean_warning(None) {
            self.warn(strcat!["RawConv ", tag, ": ", w]);
        }
        value.defined()
    }

    /// Make this the priority directory if there is none already.
    pub fn set_priority_dir(&mut self) {
        if self.priority_dir.is_empty() {
            self.priority_dir = self.dir_name.clone().unwrap_or_default();
        }
    }

    /// `SetGroup`: set the family 1 group name of a tag instance.
    pub fn set_group(&mut self, key: &Str, name: impl Into<Str>) {
        self.set_group_family(key, name, 1);
    }

    /// `SetGroup`
    pub fn set_group_family(&mut self, key: &Str, name: impl Into<Str>, family: i64) {
        self.tag_extra.entry(key.clone()).or_default().set_group(family, name.into());
    }

    /// `DeleteTag`
    pub fn delete_tag(&mut self, key: &Str) {
        self.value.remove(key);
        self.file_order.remove(key);
        self.tag_info.remove(key);
        self.tag_extra.remove(key);
        self.priority.remove(key);
        self.both.remove(key);
    }

    // ---- warnings and errors --------------------------------------------------------

    /// `Warn`: add a Warning tag.
    pub fn warn(&mut self, msg: impl Into<Str>) -> bool {
        self.warn_minor(msg, 0)
    }

    /// `Warn`: 1 = minor, 2 = minor with a change in
    /// behaviour when ignored, 3 = not issued with the Validate option. Add 4 to
    /// avoid counting repeated warnings. Returns true if the warning was added (so
    /// for a minor warning, false means to ignore the problem).
    pub fn warn_minor(&mut self, msg: impl Into<Str>, ignorable: i64) -> bool {
        let mut msg: Str = msg.into();
        let pattern = self.options.no_warning.clone().defined().map(|p| p.to_str());
        let suppressed = |m: &Str| {
            pattern.as_ref().is_some_and(|p| crate::regex::Regex::cached(p, "").is_ok_and(|r| r.is_match(m)))
        };
        let no_count = ignorable & 4 != 0;
        let minor = ignorable & 3;
        if minor != 0 {
            if self.options.ignore_minor_errors.truthy() || (minor == 3 && self.options.validate.truthy()) {
                return false;
            }
            if suppressed(&msg) {
                return true;
            }
            msg = strcat![if minor == 2 { "[Minor] " } else { "[minor] " }, msg];
        }
        if !suppressed(&msg) {
            // add each warning only once but count number of occurrences
            match self.was_warned.get_mut(&msg) {
                Some(n) => {
                    if !no_count {
                        *n += 1;
                    }
                }
                None => {
                    self.found_tag("Warning", &msg);
                    self.was_warned.insert(msg, 1);
                }
            }
        }
        true
    }

    /// `Error`: add an Error tag.
    pub fn error(&mut self, msg: impl Into<Str>) -> bool {
        self.error_minor(msg, false)
    }

    /// `Error`: returns false if the error was changed to a
    /// warning because minor errors are ignored.
    pub fn error_minor(&mut self, msg: impl Into<Str>, ignorable: bool) -> bool {
        let mut msg: Str = msg.into();
        if self.flag("DemoteErrors") {
            if self.warn([b"[error] ", &msg[..]].concat()) {
                let n = self.int("DemoteErrors");
                self.set("DemoteErrors", n + 1);
            }
            return true;
        }
        if ignorable {
            if self.options.ignore_minor_errors.truthy() {
                self.warn(msg);
                return false;
            }
            msg = [b"[minor] ", &msg[..]].concat().into();
        }
        self.found_tag("Error", msg);
        true
    }

    // ---- file type --------------------------------------------------------------------

    /// Store FileType and MIMEType for the current type.
    pub fn set_file_type(&mut self) {
        self.set_file_type_to(None, None, None);
    }

    /// The same for another type, MIME type or file name extension. Only the first call for the main document has an effect.
    pub fn set_file_type_to(&mut self, file_type: Option<&str>, mime: Option<&str>, ext: Option<&str>) {
        self.set_file_and_mime_type(file_type, mime.map(Str::from), ext);
    }

    /// Same as [`ExifTool::set_file_type_to`] for a MIME type that comes from the file, so it
    /// could be anything.
    pub fn set_file_and_mime_type(&mut self, file_type: Option<&str>, mime: Option<Str>, ext: Option<&str>) {
        let main = !self.doc_num.truthy();
        if main && self.flag("FileType") {
            return;
        }
        let base = self.file_type.to_text().into_owned();
        let mut ft = file_type.filter(|t| !t.is_empty()).map_or_else(|| base.clone(), str::to_string);
        // handle sub-types which are identified by extension
        if let (Some(e), true) = (&self.file_ext, main) {
            // (types that are in a list are never the same)
            let root = filetype::root_type;
            if let (Some(a), Some(b)) = (root(ft.as_bytes()), root(e)) {
                // make sure this was a root type and not another sub-type
                if *e != ft && a == b && (a == ft || !filetype::is_known(a.as_bytes())) {
                    ft = e.to_text().into_owned();
                }
            }
        }
        let mut mime = mime.filter(Str::truthy).or_else(|| filetype::mime_type(&ft).map(Str::from));
        // use base file type if necessary (except if 'TIFF', which is a special case)
        if mime.is_none() && base != "TIFF" {
            mime = filetype::mime_type(&base).map(Str::from);
        }
        let mime = mime.unwrap_or_else(|| "application/unknown".into());
        let ext = ext.map_or_else(|| normal_extension(&ft), str::to_string);
        if main {
            self.set("FileType", &ft[..]);
        }
        self.found_tag("FileType", ft);
        self.found_tag("FileTypeExtension", ext.to_ascii_uppercase());
        self.found_tag("MIMEType", mime);
    }

    /// Change the file type if it turns out that the file has a more specific one.
    pub fn override_file_type(&mut self, file_type: &str, mime: Option<&str>, ext: Option<&str>) {
        let old = self.value.get(&b"FileType"[..]).cloned().unwrap_or_default();
        if old.is_undef() || old.str_eq(file_type) {
            return;
        }
        self.set("FileType", file_type);
        self.value.insert("FileType".into(), file_type.into());
        let ext = ext.map_or_else(|| normal_extension(file_type), str::to_string).to_ascii_uppercase();
        self.value.insert("FileTypeExtension".into(), Value::str(&ext));
        let mime = mime.filter(|m| !m.is_empty()).or_else(|| filetype::mime_type(file_type));
        if let Some(m) = &mime {
            self.value.insert("MIMEType".into(), (*m).into());
        }
        if self.verbose() != 0 {
            let i = self.indent.clone();
            self.vprint(0, format!("{i}FileType [override] = {file_type}\n"));
            self.vprint(0, format!("{i}FileTypeExtension [override] = {ext}\n"));
            if let Some(m) = mime {
                self.vprint(0, format!("{i}MIMEType [override] = {m}\n"));
            }
        }
    }

    /// Combine a file or MIME type with the existing
    /// one: "a/b" and "c/d" give "c/b-d".
    pub fn modify_mime_type(&mut self, mime: &str) {
        let mime = if mime.contains('/') { Some(mime) } else { filetype::mime_type(mime) };
        let Some(mime) = mime else { return };
        let old = self.value.get(&b"MIMEType"[..]).cloned().unwrap_or_default();
        if old.is_undef() {
            self.found_tag("MIMEType", mime);
            return;
        }
        let part = |s: &str, i: usize| s.split('/').nth(i).unwrap_or("").to_string();
        let b = part(&old.to_text(), 1);
        let (c, d) = (part(mime, 0), part(mime, 1));
        let new = format!("{c}/{b}-{}", d.strip_prefix("x-").unwrap_or(&d));
        self.vprint(0, format!("  Modified MIMEType = {new}\n"));
        self.value.insert("MIMEType".into(), new.into());
    }
}

/// Usual file name extension for a file type.
fn normal_extension(file_type: &str) -> String {
    NORMAL_EXTENSIONS.look_up(file_type).unwrap_or(file_type).to_string()
}

/// Name for a new tag made from its ID.
fn made_up_name(id: &[u8]) -> Str {
    let mut n = id.to_vec();
    // underline between acronyms: s/([A-Z]) ([A-Z][ A-Z])/${1}_$2/g
    let mut i = 0;
    while i + 3 < n.len() {
        let up = |b: u8| b.is_ascii_uppercase();
        if up(n[i]) && n[i + 1] == b' ' && up(n[i + 2]) && (up(n[i + 3]) || n[i + 3] == b' ') {
            n[i + 1] = b'_';
            i += 4;
        } else {
            i += 1;
        }
    }
    capitalize_words(&mut n);
    // remove unnecessary underlines: s/([a-z])_([A-Z])/$1$2/g
    let mut i = 1;
    while i + 1 < n.len() {
        if n[i] == b'_' && n[i - 1].is_ascii_lowercase() && n[i + 1].is_ascii_uppercase() {
            n.remove(i);
        }
        i += 1;
    }
    remove_illegal(&mut n);
    if n.len() < 2 || matches!(n[0], b'-' | b'0'..=b'9') {
        n.splice(0..0, *b"Tag");
    }
    Str::from(n).ucfirst()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_tags() {
        let mut et = ExifTool::new();
        et.init();
        let k = et.found_tag("CurrentIPTCDigest", "a").unwrap();
        assert_eq!(k, "CurrentIPTCDigest");
        let k = et.found_tag("CurrentIPTCDigest", "b").unwrap();
        assert_eq!(k, "CurrentIPTCDigest");
        assert_eq!(et.value[&Str::from("CurrentIPTCDigest (1)")].to_text(), "a");
        assert_eq!(et.file_order[&k], 2.0);
        et.warn("one");
        et.warn("one");
        et.warn("two");
        assert_eq!(et.value[&Str::from("Warning")].to_text(), "one");
        assert_eq!(et.value[&Str::from("Warning (1)")].to_text(), "two");
        assert_eq!(et.was_warned[&Str::from("one")], 2);
        assert!(et.warn_minor("x", 1));
        et.set_option("IgnoreMinorErrors", 1);
        assert!(!et.warn_minor("y", 1));
    }

    #[test]
    fn messages_that_are_not_text() {
        let mut et = ExifTool::new();
        et.init();
        et.warn_minor(&b"a \xff\xe4"[..], 2);
        et.error_minor(&b"b \xff"[..], true);
        assert_eq!(et.value[&Str::from("Warning")].to_str(), b"[Minor] a \xff\xe4"[..]);
        assert_eq!(et.value[&Str::from("Error")].to_str(), b"[minor] b \xff"[..]);
    }

    #[test]
    fn names_from_ids() {
        assert_eq!(made_up_name(b"some new tag"), "SomeNewTag");
        assert_eq!(made_up_name(b"ISO SPEED X"), "ISO_SPEEDX");
        assert_eq!(made_up_name(b"A B C D"), "A_BCD");
        assert_eq!(made_up_name(b"1"), "Tag1");
        assert_eq!(made_up_name(b"foo_Bar"), "FooBar");
    }
}
