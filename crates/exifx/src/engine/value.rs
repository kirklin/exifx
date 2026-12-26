// SPDX-License-Identifier: GPL-3.0-or-later
//! Converting the values of tags.

use super::{globals, Escape, ExifTool};
use super::convert::{decode_bits, is_int};
use super::info::split_group;
use super::tag::TagRef;
use crate::value::ToSize;
use crate::tables::Cx;
use crate::tables::def::Conv;
use crate::unicode::wide;
use crate::value::{take_failure, HashRef, Hv, LookUp, Str, Value, Values};
use crate::value::num::{forget_empty_text, warn_undef, warn_undef_var, with_copies};

/// Which form of a value [`ExifTool::get_value`] returns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ValueType {
    /// Converted for people to read ("1/125").
    PrintConv,
    /// Converted for calculations (0.008).
    ValueConv,
    /// List of the ValueConv and PrintConv values.
    Both,
    /// As stored in the file.
    Raw,
    /// Original binary value (requires the `SaveBin` option).
    Bin,
    /// Fractions of rational values.
    Rational,
}

/// One of the two conversions applied to a raw value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    ValueConv,
    PrintConv,
}

impl Stage {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Stage::ValueConv => "ValueConv",
            Stage::PrintConv => "PrintConv",
        }
    }
}

/// The keys of a structure in their original order if it was saved (in the element `_ordered_keys_`), or sorted.
pub fn ordered_keys(h: &Hv) -> Vec<Str> {
    if let Some(Value::Array(keys)) = h.get(&b"_ordered_keys_"[..]) {
        return keys.borrow().iter().map(Value::to_str).collect();
    }
    let mut keys: Vec<Str> = h.keys().cloned().collect();
    keys.sort();
    keys
}

impl ExifTool {
    /// Value of a tag. The tag is given by its key (as in the result of
    /// [`ExifTool::get_info`]) or by its name, with optional groups ("EXIF:Make"). The
    /// default type is `PrintConv`, or `ValueConv` if the `PrintConv` option is off. The
    /// result is undefined if the tag doesn't exist.
    ///
    /// The items of a list are joined with the separator of the `ListJoin` option
    /// (`", "` by default) unless this is undefined. Use [`ExifTool::get_values`] to get
    /// them separately. Binary data is returned as a scalar reference: use
    /// [`Value::data`] to get at the bytes.
    ///
    /// ```no_run
    /// use exifx::engine::value::ValueType;
    /// let mut et = exifx::ExifTool::new();
    /// et.image_info("photo.jpg", &[]);
    /// println!("Exposure time: {} seconds", et.get_value("ExposureTime", None).to_text());
    /// let seconds = et.get_value("ExposureTime", Some(ValueType::ValueConv)).to_num();
    /// ```
    pub fn get_value(&mut self, tag: impl Into<Str>, ty: Option<ValueType>) -> Value {
        let ty = self.value_type(ty);
        let tag = self.find_key(tag.into());
        if ty == ValueType::Both {
            return self.both_values(&tag).map_or(Value::Undef, |(v, p)| Value::list(vec![v, p]));
        }
        let v = self.value_as(&tag, ty);
        self.join_list(v, ty)
    }

    /// Same as [`ExifTool::get_value`], but returns the items of a list separately.
    pub fn get_values(&mut self, tag: impl Into<Str>, ty: Option<ValueType>) -> Vec<Value> {
        let ty = self.value_type(ty);
        let tag = self.find_key(tag.into());
        if ty == ValueType::Both {
            return self.both_values(&tag).map_or_else(Vec::new, |(v, p)| vec![v, p]);
        }
        match self.value_as(&tag, ty) {
            Value::Undef => Vec::new(),
            Value::Array(a) => match self.list_item(&a.borrow()) {
                Some(v) => vec![v],
                None => a.borrow().clone(),
            },
            v => vec![v],
        }
    }

    /// The value for calculations and the one that is easy to read, or `None` if the tag doesn't
    /// exist. The tag is given in the same way as for [`ExifTool::get_value`].
    pub fn get_both(&mut self, tag: impl Into<Str>) -> Option<(Value, Value)> {
        let key = self.find_key(tag.into());
        self.both_values(&key)
    }

    /// The value for calculations and the one that is easy to read, by the key of the tag. These are saved, because they
    /// are often needed again for various Composite tags.
    pub(crate) fn both_values(&mut self, key: &Str) -> Option<(Value, Value)> {
        let raw = self.value.get(key).filter(|v| v.is_defined()).cloned()?;
        let Some(info) = self.tag_info.get(key).cloned() else { return Some((raw.clone(), raw)) };
        if info.is_struct() && raw.is_ref() {
            use crate::formats::xmp_struct::convert_struct;
            // (these values must not be saved because they may have been escaped)
            let v = convert_struct(self, &info, &raw, ValueType::ValueConv);
            return Some((v, convert_struct(self, &info, &raw, ValueType::PrintConv)));
        }
        let (value_conv, mut print_conv) = match self.both.get(key) {
            Some(b) => b.clone(),
            None => {
                let b = self.convert(key, &info, raw, &[Stage::ValueConv, Stage::PrintConv])?;
                // save both (unescaped) values
                self.both.insert(key.clone(), b.clone());
                b
            }
        };
        // (there is no ValueConv value if there was no print conversion done)
        let mut value_conv = value_conv.defined();
        if let Some(e) = self.escape_proc {
            // escape values if necessary
            do_escape(&mut print_conv, e);
            if let Some(v) = &mut value_conv {
                do_escape(v, e);
            }
        }
        let value_conv = value_conv.unwrap_or_else(|| print_conv.clone());
        let filter = self.options.filter.clone();
        self.filter(&filter, &mut print_conv);
        Some((value_conv, print_conv))
    }

    /// Convert a value given a definition, for the fields of structures. The type can't be `Both`.
    pub fn convert_value(&mut self, tag: &TagRef, ty: ValueType, raw: Value) -> Value {
        let stages: &[Stage] = match ty {
            ValueType::Raw => &[],
            ValueType::ValueConv => &[Stage::ValueConv],
            _ => &[Stage::ValueConv, Stage::PrintConv],
        };
        let Some((_, v)) = self.convert(&tag.name(), tag, raw, stages) else { return Value::Undef };
        let v = self.escape_and_filter(v, ty);
        self.join_list(v, ty)
    }

    fn value_type(&self, ty: Option<ValueType>) -> ValueType {
        ty.unwrap_or(if self.options.print_conv.truthy() { ValueType::PrintConv } else { ValueType::ValueConv })
    }

    /// Find the key of a tag given by name, with optional groups.
    fn find_key(&self, tag: Str) -> Str {
        let exists = |k: &Str| self.value.get(k).is_some_and(Value::is_defined);
        let same_name = |name: &[u8]| self.first_key(|k| k.eq_ignore_ascii_case(name));
        // get specific tag key if tag has a group name
        if let Some((group, name)) = split_group(&tag) {
            let mut name = Str::from(name);
            if !exists(&name) {
                if let Some(k) = same_name(&name) {
                    name = k;
                }
            }
            return self.first_group_match(group, &self.keys_by_priority(&name)).unwrap_or(tag);
        }
        if !exists(&tag) && !tag.contains(&b' ') {
            // fix case of tag name
            return same_name(&tag).unwrap_or(tag);
        }
        tag
    }

    /// Keys of all tags with this name, in the order of priority (no index is top
    /// priority, otherwise higher index is higher priority).
    pub(crate) fn keys_by_priority(&self, name: &Str) -> Vec<Str> {
        let mut keys = Vec::new();
        let mut key = name.clone();
        let mut i = self.dupl_tag.get(name).copied().unwrap_or(0);
        loop {
            if self.value.get(&key).is_some_and(Value::is_defined) {
                keys.push(key);
            }
            if i <= 0 {
                return keys;
            }
            key = format!("{name} ({i})").into();
            i -= 1;
        }
    }

    /// Value of a tag by its key, before the items of a list are joined.
    fn value_as(&mut self, key: &Str, ty: ValueType) -> Value {
        match ty {
            ValueType::Rational => return self.tag_extra.get(key).and_then(|x| x.rational.clone()).into(),
            ValueType::Bin => return self.tag_extra.get(key).and_then(|x| x.bin_val.clone()).into(),
            _ => {}
        }
        let Some(raw) = self.value.get(key).filter(|v| v.is_defined()).cloned() else { return Value::Undef };
        let Some(info) = self.tag_info.get(key).cloned() else { return raw };
        if info.is_struct() && raw.is_ref() {
            // convert structure field values
            // (note: convert_struct handles the filtering and escaping too if necessary)
            return crate::formats::xmp_struct::convert_struct(self, &info, &raw, ty);
        }
        // use values we calculated already if we stored them
        let v = match (ty, self.both.get(key)) {
            (ValueType::Raw, _) => Some(raw),
            (ValueType::ValueConv, Some((v, p))) => Some(if v.is_defined() { v.clone() } else { p.clone() }),
            (_, Some((_, p))) => Some(p.clone()),
            (ValueType::ValueConv, None) => self.convert(key, &info, raw, &[Stage::ValueConv]).map(|b| b.1),
            (_, None) => self.convert(key, &info, raw, &[Stage::ValueConv, Stage::PrintConv]).map(|b| b.1),
        };
        v.map_or(Value::Undef, |v| self.escape_and_filter(v, ty))
    }

    fn escape_and_filter(&mut self, mut v: Value, ty: ValueType) -> Value {
        // escape value if necessary
        if let Some(e) = self.escape_proc {
            do_escape(&mut v, e);
        }
        // filter if necessary
        if ty == ValueType::PrintConv && self.options.filter.truthy() {
            let filter = self.options.filter.clone();
            self.filter(&filter, &mut v);
        }
        v
    }

    /// The item of a list selected by the `ListItem` option, if this is set.
    fn list_item(&self, list: &[Value]) -> Option<Value> {
        let i = self.options.list_item.clone().defined()?.to_int();
        let i = if i < 0 { i + list.len() as i64 } else { i };
        Some(usize::try_from(i).ok().and_then(|i| list.get(i)).cloned().unwrap_or_default())
    }

    /// Join the items of a list into a string if the options say so.
    fn join_list(&self, v: Value, ty: ValueType) -> Value {
        let Value::Array(list) = &v else { return v };
        let items = list.borrow();
        if let Some(item) = self.list_item(&items) {
            return item;
        }
        // join PrintConv values in delimited string if List option not used
        // and list contains simple scalars (otherwise return the list)
        if ty != ValueType::PrintConv || self.options.list == Some(true) || items.iter().any(Value::is_ref) {
            drop(items);
            return v;
        }
        items.iter().filter(|i| i.is_undef()).for_each(|_| warn_undef("join or string"));
        let items: Vec<Str> = items.iter().map(Value::to_str).collect();
        items.join(&self.options.list_sep[..]).into()
    }

    // ---- conversions --------------------------------------------------------------------------

    /// Apply conversions to a raw value. Returns the value before the print conversion (undefined if there was none) and
    /// the final value, or `None` if this is undefined.
    fn convert(&mut self, tag: &Str, info: &TagRef, raw: Value, stages: &[Stage]) -> Option<(Value, Value)> {
        with_copies(|| self.convert_stages(tag, info, raw, stages))
    }

    fn convert_stages(&mut self, tag: &Str, info: &TagRef, raw: Value, stages: &[Stage]) -> Option<(Value, Value)> {
        let mut value = raw;
        let mut value_conv = Value::Undef;
        if info.raw_conv().is_none() {
            forget_empty_text();
        }
        // (these are shared by both conversions)
        let mut sources = Sources::default();
        for &stage in stages {
            // don't convert binary data or a structure
            if value.is_scalar_ref() && !info.flag("ConvertBinary") {
                break;
            }
            let conv = match stage {
                Stage::ValueConv => info.value_conv(),
                // use the conversion of the table if the tag has none
                Stage::PrintConv if info.has_print_conv() => info.print_conv(),
                Stage::PrintConv => info.table().and_then(|t| t.print_conv()).map(Conv::Func),
            };
            // save the old value if we want both
            if stage == Stage::PrintConv && conv.is_some() {
                value_conv = value.clone();
            }
            value = match conv {
                Some(conv) => self.convert_stage(tag, info, stage, conv, value, &mut sources)?,
                // return a reference for binary values
                None if stage == Stage::ValueConv && info.binary() => match &value {
                    Value::Array(a) => Value::list(a.borrow().iter().cloned().map(Value::new_ref).collect()),
                    v => Value::new_ref(v.clone()),
                },
                None => continue,
            };
            // return undefined now if no value
            if value.is_undef() {
                return None;
            }
        }
        Some((value_conv, value))
    }

    /// Apply one conversion to a value, or to each item of a list.
    fn convert_stage(
        &mut self,
        tag: &Str,
        info: &TagRef,
        stage: Stage,
        conv: Conv,
        value: Value,
        sources: &mut Sources,
    ) -> Option<Value> {
        // split into a list if there are several conversions
        let mut list = match conv {
            Conv::List(l) => Some(l),
            _ => None,
        };
        let mut conv = conv;
        let mut value = value;
        if let Some(l) = list {
            conv = l.first().copied().unwrap_or(Conv::None);
            let items = split_for_list(info, &value);
            if items.is_empty() {
                return None;
            }
            value = Value::list(items);
        }
        // iterate over values in list
        let items = match &value {
            Value::Array(a) if info.has("RawJoin") => {
                let items: Vec<Str> = a.borrow().iter().map(Value::to_str).collect();
                value = items.join(&b' ').into();
                None
            }
            Value::Array(a) => Some(a.borrow().clone()),
            _ => None,
        };
        let Some(items) = items else {
            return self.convert_item(tag, info, stage, conv, value, sources);
        };
        let mut out = Vec::with_capacity(items.len());
        // (Perl also converts the undefined first item of an empty list)
        // (ExifTool also converts the undefined first item of an empty list)
        let n = items.len().max(1);
        for i in 0..n {
            let item = items.get(i).cloned().unwrap_or_default();
            match self.convert_item(tag, info, stage, conv, item, sources)? {
                Value::Undef => {}
                // must store a separate copy of each binary data value in the list
                Value::Ref(r) => out.push(Value::new_ref(r.borrow().clone())),
                v => out.push(v),
            }
            // (the original leaves the loop before this after the last value)
            if let Some(l) = list.filter(|_| i + 1 < n) {
                match l.get(i + 1).copied().unwrap_or(Conv::None) {
                    Conv::Repeat => list = None,
                    next => conv = next,
                }
            }
        }
        if out.is_empty() {
            return None;
        }
        if list.is_none() {
            return Some(Value::list(out));
        }
        // join back into single value if split for conversion list
        let sep: &[u8] = if stage == Stage::PrintConv { b"; " } else { b" " };
        Some(out.iter().map(Value::to_str).collect::<Vec<_>>().join(sep).into())
    }

    /// Apply a conversion to a single value. `None` means that the tag has no value because one of those it requires is
    /// missing.
    fn convert_item(
        &mut self,
        tag: &Str,
        info: &TagRef,
        stage: Stage,
        conv: Conv,
        val: Value,
        sources: &mut Sources,
    ) -> Option<Value> {
        let mut val = val;
        // get values of required tags if this is a Composite tag
        if let (Value::Hash(keys), true, true) = (&val, sources.val.is_empty(), info.is_composite()) {
            *sources = self.source_values(info, &keys.clone())?;
            val = sources.val.item(0).clone();
        }
        let f = match conv {
            Conv::None => return Some(val),
            Conv::Func(f) => f,
            _ => return Some(self.look_up(tag, info, stage, conv, &val)),
        };
        let mut cx = Cx { tag: tag.clone(), ..Cx::of(self, info) };
        (cx.val, cx.prt, cx.raw) = (sources.val.clone(), sources.prt.clone(), sources.raw.clone());
        let result = cx.convert(f, val.or_missing("$val"));
        // (the print conversion sees changes made by the value conversion)
        *sources = Sources { val: cx.val, prt: cx.prt, raw: cx.raw };
        Some(self.conv_result(result, tag, stage))
    }

    /// The result of a conversion. If there was an error, this is undefined. Reports the warning of the conversion.
    fn conv_result(&mut self, result: Result<Value, Str>, tag: &Str, stage: Stage) -> Value {
        let value = result.unwrap_or_else(|e| {
            globals::set_warning(Some(e));
            Value::Undef
        });
        if let Some(w) = globals::clean_warning(None) {
            self.warn(wide::concat(&[crate::strcat![stage.name(), " ", tag, ": "], w]));
        }
        value
    }

    /// Get the values of the tags from which a Composite tag is calculated. `None` if a required tag has no value.
    fn source_values(&mut self, info: &TagRef, keys: &HashRef) -> Option<Sources> {
        // disable escape of source values so we don't double escape them,
        // and temporarily delete filter so it isn't applied to the Require'd values
        // and temporarily delete filter so it isn't applied to the values
        let escape = self.escape_proc.take();
        let filter = std::mem::take(&mut self.options.filter);
        let require = info.require().unwrap_or_default();
        let keys: Vec<(usize, Str)> = keys
            .borrow()
            .iter()
            .filter(|(_, v)| v.is_defined() && !v.is_ref())
            .map(|(k, v)| (Value::Str(k.clone()).to_int().to_size(), v.to_str()))
            .collect();
        let count = keys.iter().map(|(i, _)| i + 1).max().unwrap_or(0);
        let [mut val, mut prt, mut raw] = [(); 3].map(|()| vec![Value::Undef; count]);
        let mut is_missing = false;
        for (i, key) in keys {
            raw[i] = self.value.get(&key).cloned().unwrap_or_default();
            // (a tag that wasn't found may still exist with a name in other case)
            let key = self.find_key(key);
            (val[i], prt[i]) = self.both_values(&key).unwrap_or_default();
            if val[i].is_undef() && require.iter().any(|(n, _)| *n == i) {
                is_missing = true;
                break;
            }
        }
        self.options.filter = filter;
        self.escape_proc = escape;
        let list = |items: Vec<Value>, name| Values::from(items).named(name);
        (!is_missing).then(|| Sources { val: list(val, "val"), prt: list(prt, "prt"), raw: list(raw, "raw") })
    }

    /// Find the name of a value.
    fn look_up(&mut self, tag: &Str, info: &TagRef, stage: Stage, conv: Conv, val: &Value) -> Value {
        let found = conv.look_up(val);
        let bits = conv.bits().filter(|_| found.is_none());
        if val.is_undef() {
            // (an item of a list which was too short for its format)
            warn_undef_var("$val", "hash element");
            if bits.is_some() {
                warn_undef_var("$vals", "split");
            }
        }
        let value = match (found, bits) {
            (Some(v), _) => v,
            (None, Some(names)) => decode_bits(val, Some(names), info.int("BitsPerWord")).into(),
            (None, None) => {
                // use alternate conversion routine if available
                let v = conv.other().map_or(Value::Undef, |(other, lookup)| {
                    globals::set_warning(None);
                    let result = crate::warnings::catch_warnings(|| other(val, false, lookup));
                    self.conv_result(take_failure().map_or(Ok(result), Err), tag, stage)
                });
                if v.is_undef() { unknown_value(info, stage, val) } else { v }
            }
        };
        if stage == Stage::PrintConv { self.localized(info, value, bits.is_some()) } else { value }
    }

    /// The name of a value in the current language, if there is a translation. For a bit mask these are several names.
    pub fn localized(&mut self, info: &TagRef, name: Value, is_mask: bool) -> Value {
        // (no need to check for tag names with a language -- they don't have a list of names)
        match self.cur_lang.and_then(|l| l.look_up(info.name())) {
            Some(t) => self.translate(t.values, name, is_mask),
            None => name,
        }
    }

    /// Translate the result of a lookup, or each of the bits that are set.
    fn translate(&mut self, translations: &[(&str, &'static str)], value: Value, is_mask: bool) -> Value {
        let text = value.to_str();
        if is_mask {
            let parts = split_str(&text, b", ").into_iter();
            let parts: Vec<Str> = parts.map(|part| translations.look_up(&part).map_or(part, Str::from)).collect();
            return parts.join(&b", "[..]).into();
        }
        match translations.look_up(&text) {
            Some(t) => self.decode(&t.into(), "UTF8").into(),
            None => value,
        }
    }

    // ---- filter -----------------------------------------------------------------------------------

    /// Apply the `Filter` option to a value: this is a list of changes, such as "s/a/b/". False if the filter made the
    /// value undefined. Then it is unchanged.
    pub fn filter(&mut self, filter: &Value, val: &mut Value) -> bool {
        if filter.is_undef() || val.is_undef() {
            return true;
        }
        // (lists etc. are copied to avoid filtering twice)
        let is_binary = val.is_scalar_ref();
        match val {
            Value::Ref(r) if is_binary => {
                let mut v = r.borrow().clone();
                let ok = self.filter(filter, &mut v);
                *val = Value::new_ref(v);
                ok
            }
            Value::Array(a) => {
                let mut items = a.borrow().clone();
                let mut ok = false;
                for v in &mut items {
                    ok |= self.filter(filter, v);
                }
                *val = Value::list(items);
                ok
            }
            Value::Hash(h) => {
                let mut items = h.borrow().clone();
                let mut ok = false;
                for v in items.values_mut() {
                    ok |= self.filter(filter, v);
                }
                *val = Value::hash(items);
                ok
            }
            v if v.is_ref() => true,
            // (errors are ignored)
            v => match self.edit_value(&filter.to_str(), v.clone(), None).0 {
                Value::Undef => false,
                new => {
                    *v = new;
                    true
                }
            },
        }
    }
}

/// Values of the tags from which a Composite tag is calculated: for calculations, easy to read, and as in the file.
#[derive(Default)]
struct Sources {
    val: Values,
    prt: Values,
    raw: Values,
}

/// Split a value for a list of conversions, and reorganize the list if specified by `Relist`. (Note: The writer currently
/// doesn't relist values, so they may be grouped but the order must not change.)
fn split_for_list(info: &TagRef, value: &Value) -> Vec<Value> {
    let items: Vec<Value> = match value {
        Value::Array(a) => a.borrow().clone(),
        v => crate::regex::split_words(&v.to_str()).into_iter().map(Value::Str).collect(),
    };
    let relist = info.get("Relist");
    let Some(relist) = relist.as_list() else { return items };
    let get = |i: &Value| items.get(i.to_int().to_size()).filter(|v| v.is_defined());
    relist
        .iter()
        .filter_map(|old| match old {
            Value::Array(group) => {
                let parts: Vec<Str> = group.borrow().iter().filter_map(get).map(Value::to_str).collect();
                (!parts.is_empty()).then(|| parts.join(&b' ').into())
            }
            i => get(i).cloned(),
        })
        .collect()
}

/// The parts of a string, without empty ones at the end. An empty separator gives single characters.
pub(crate) fn split_str(s: &Str, sep: &[u8]) -> Vec<Str> {
    if sep.is_empty() {
        return s.iter().map(|&b| Str::from([b].as_slice())).collect();
    }
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i + sep.len() <= s.len() {
        if s[i..].starts_with(sep) {
            out.push(s.slice(start..i));
            i += sep.len();
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(s.slice(start..));
    while out.last().is_some_and(|p| p.is_empty()) {
        out.pop();
    }
    out
}

/// Result of a lookup for a value that isn't in the list.
fn unknown_value(info: &TagRef, stage: Stage, val: &Value) -> Value {
    if stage == Stage::PrintConv && info.print_hex().unwrap_or(0) != 0 && val.is_defined() && is_int(&val.to_str()) {
        return format!("Unknown (0x{:x})", val.to_int()).into();
    }
    if val.is_undef() {
        warn_undef_var("$val", "concatenation (.) or string");
    }
    [b"Unknown (", &val.to_str()[..], b")"].concat().into()
}

/// Escape all strings in a value. As in ExifTool, the items of lists and structures are changed in place.
pub fn do_escape(val: &mut Value, how: Escape) {
    match val {
        Value::Str(s) => *s = escape(s, how),
        Value::Array(a) => a.borrow_mut().iter_mut().for_each(|v| do_escape(v, how)),
        Value::Hash(h) => h.borrow_mut().values_mut().for_each(|v| do_escape(v, how)),
        Value::Undef => {
            warn_undef_var("$str", "substitution (s///)");
            if matches!(how, Escape::Html) {
                warn_undef_var("$str", "pattern match (m//)");
            }
        }
        _ => {} // (numbers don't have any characters to escape)
    }
}

/// Apply an escape function to a string.
pub fn escape(s: &Str, how: Escape) -> Str {
    match how {
        Escape::Xml => crate::formats::xmp::escape_xml(s),
        Escape::Html => crate::formats::html::escape_html(s),
    }
}
