// SPDX-License-Identifier: GPL-3.0-or-later
//! Converting raw values: `GetValue` and the evaluation of conversions.

use super::convert::{decode_bits, is_int};
use super::info::split_group;
use super::tag::{Conv, Expr, TagRef};
use super::{globals, Escape, ExifTool};
use crate::data::{Kind, Node};
use crate::perl::eval::{self, Vars};
use crate::perl::num::{warn_undef, warn_undef_var};
use crate::perl::{wide, CodeRef, HashRef, Hv, PStr, Sv};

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

    /// Name of the attribute with the inverse conversion.
    pub(crate) fn inverse_name(self) -> &'static str {
        match self {
            Stage::ValueConv => "ValueConvInv",
            Stage::PrintConv => "PrintConvInv",
        }
    }
}

/// `OrderedKeys($hash)`: keys of a structure in their original order if it was saved (in
/// the `_ordered_keys_` element), or sorted.
///
/// @perl Image::ExifTool::OrderedKeys
pub fn ordered_keys(h: &Hv) -> Vec<PStr> {
    if let Some(Sv::Array(keys)) = h.get(&b"_ordered_keys_"[..]) {
        return keys.borrow().iter().map(Sv::to_pstr).collect();
    }
    let mut keys: Vec<PStr> = h.keys().cloned().collect();
    keys.sort();
    keys
}

impl ExifTool {
    /// Evaluate an expression from a tag table. Warnings issued by the expression are
    /// available from [`globals::get_warning`] afterwards; an error is returned.
    pub fn eval_expr(&mut self, e: &Expr, vars: &mut Vars) -> Result<Sv, PStr> {
        globals::set_warning(None);
        let prog = e.program()?;
        crate::perl::catch_warnings(|| eval::run(self, &prog, vars))
    }

    /// Same as [`ExifTool::eval_expr`] for an expression that isn't a tag attribute.
    pub fn eval_src(&mut self, src: &PStr, vars: &mut Vars) -> Result<Sv, PStr> {
        globals::set_warning(None);
        let prog = eval::compile_scalar(src)?;
        crate::perl::catch_warnings(|| eval::run(self, &prog, vars))
    }

    /// Evaluate an expression that says where data is, or how to read it. ExifTool doesn't catch the
    /// warnings of these expressions, so they are printed (unless something else catches them).
    pub fn run_expr(&mut self, e: &Expr, vars: &mut Vars) -> Result<Sv, PStr> {
        let prog = e.program()?;
        eval::run(self, &prog, vars)
    }

    /// Same as [`ExifTool::run_expr`] for an expression that isn't a tag attribute.
    pub fn run_src(&mut self, src: &PStr, vars: &mut Vars) -> Result<Sv, PStr> {
        let prog = eval::compile_scalar(src)?;
        eval::run(self, &prog, vars)
    }

    /// [`ExifTool::run_expr`] for an offset (0 if there is an error).
    pub fn run_int(&mut self, e: &Expr, vars: &mut Vars) -> i64 {
        self.run_expr(e, vars).map_or(0, |v| v.to_int())
    }

    /// `&$conv($val, $self)`: call a conversion function.
    pub fn call_conv(&mut self, c: &CodeRef, val: Sv) -> Result<Sv, PStr> {
        globals::set_warning(None);
        crate::perl::catch_warnings(|| self.call_uncaught(c, &mut [val, Sv::Et]))
    }

    /// Value of a tag. The tag is given by its key (as in the result of
    /// [`ExifTool::get_info`]) or by its name, with optional groups ("EXIF:Make"). The
    /// default type is `PrintConv`, or `ValueConv` if the `PrintConv` option is off. The
    /// result is undefined if the tag doesn't exist.
    ///
    /// The items of a list are joined with the separator of the `ListJoin` option
    /// (`", "` by default) unless this is undefined. Use [`ExifTool::get_values`] to get
    /// them separately. Binary data is returned as a scalar reference: use
    /// [`Sv::data`] to get at the bytes.
    ///
    /// ```no_run
    /// use exifx::engine::value::ValueType;
    /// let mut et = exifx::ExifTool::new();
    /// et.image_info("photo.jpg", &[]);
    /// println!("Exposure time: {} seconds", et.get_value("ExposureTime", None).to_text());
    /// let seconds = et.get_value("ExposureTime", Some(ValueType::ValueConv)).to_num();
    /// ```
    ///
    /// @perl Image::ExifTool::GetValue
    pub fn get_value(&mut self, tag: impl Into<PStr>, ty: Option<ValueType>) -> Sv {
        let ty = self.value_type(ty);
        let tag = self.find_key(tag.into());
        if ty == ValueType::Both {
            return self.both_values(&tag).map_or(Sv::Undef, |(v, p)| Sv::list(vec![v, p]));
        }
        let v = self.value_as(&tag, ty);
        self.join_list(v, ty)
    }

    /// Same as [`ExifTool::get_value`], but returns the items of a list separately.
    pub fn get_values(&mut self, tag: impl Into<PStr>, ty: Option<ValueType>) -> Vec<Sv> {
        let ty = self.value_type(ty);
        let tag = self.find_key(tag.into());
        if ty == ValueType::Both {
            return self.both_values(&tag).map_or_else(Vec::new, |(v, p)| vec![v, p]);
        }
        match self.value_as(&tag, ty) {
            Sv::Undef => Vec::new(),
            Sv::Array(a) => match self.list_item(&a.borrow()) {
                Some(v) => vec![v],
                None => a.borrow().clone(),
            },
            v => vec![v],
        }
    }

    /// The value for calculations and the one that is easy to read, or `None` if the tag doesn't
    /// exist. The tag is given in the same way as for [`ExifTool::get_value`].
    pub fn get_both(&mut self, tag: impl Into<PStr>) -> Option<(Sv, Sv)> {
        let key = self.find_key(tag.into());
        self.both_values(&key)
    }

    /// `$self->GetValue($key, 'Both')`: the ValueConv and PrintConv values of a tag. These are
    /// saved, because they are often needed again for various Composite tags.
    pub(crate) fn both_values(&mut self, key: &PStr) -> Option<(Sv, Sv)> {
        let raw = self.value.get(key).filter(|v| v.is_defined()).cloned()?;
        let Some(info) = self.tag_info.get(key).cloned() else { return Some((raw.clone(), raw)) };
        if is_struct(&info) && raw.is_ref() {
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

    /// Convert a value given a definition, for the fields of structures
    /// (`$self->GetValue($tagInfo, $type, $rawValue)`). The type can't be `Both`.
    pub fn convert_value(&mut self, tag: &TagRef, ty: ValueType, raw: Sv) -> Sv {
        let stages: &[Stage] = match ty {
            ValueType::Raw => &[],
            ValueType::ValueConv => &[Stage::ValueConv],
            _ => &[Stage::ValueConv, Stage::PrintConv],
        };
        let Some((_, v)) = self.convert(&tag.name(), tag, raw, stages) else { return Sv::Undef };
        let v = self.escape_and_filter(v, ty);
        self.join_list(v, ty)
    }

    fn value_type(&self, ty: Option<ValueType>) -> ValueType {
        ty.unwrap_or(if self.options.print_conv.truthy() { ValueType::PrintConv } else { ValueType::ValueConv })
    }

    /// Find the key of a tag given by name, with optional groups.
    fn find_key(&self, tag: PStr) -> PStr {
        let exists = |k: &PStr| self.value.get(k).is_some_and(Sv::is_defined);
        let same_name = |name: &[u8]| self.first_key(|k| k.eq_ignore_ascii_case(name));
        // get specific tag key if tag has a group name
        if let Some((group, name)) = split_group(&tag) {
            let mut name = PStr::from(name);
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
    pub(crate) fn keys_by_priority(&self, name: &PStr) -> Vec<PStr> {
        let mut keys = Vec::new();
        let mut key = name.clone();
        let mut i = self.dupl_tag.get(name).copied().unwrap_or(0);
        loop {
            if self.value.get(&key).is_some_and(Sv::is_defined) {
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
    fn value_as(&mut self, key: &PStr, ty: ValueType) -> Sv {
        match ty {
            ValueType::Rational => return self.tag_extra.get(key).and_then(|x| x.rational.clone()).into(),
            ValueType::Bin => return self.tag_extra.get(key).and_then(|x| x.bin_val.clone()).into(),
            _ => {}
        }
        let Some(raw) = self.value.get(key).filter(|v| v.is_defined()).cloned() else { return Sv::Undef };
        let Some(info) = self.tag_info.get(key).cloned() else { return raw };
        if is_struct(&info) && raw.is_ref() {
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
        v.map_or(Sv::Undef, |v| self.escape_and_filter(v, ty))
    }

    fn escape_and_filter(&mut self, mut v: Sv, ty: ValueType) -> Sv {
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
    fn list_item(&self, list: &[Sv]) -> Option<Sv> {
        let i = self.options.list_item.clone().defined()?.to_int();
        let i = if i < 0 { i + list.len() as i64 } else { i };
        Some(usize::try_from(i).ok().and_then(|i| list.get(i)).cloned().unwrap_or_default())
    }

    /// Join the items of a list into a string if the options say so.
    fn join_list(&self, v: Sv, ty: ValueType) -> Sv {
        let Sv::Array(list) = &v else { return v };
        let items = list.borrow();
        if let Some(item) = self.list_item(&items) {
            return item;
        }
        // join PrintConv values in delimited string if List option not used
        // and list contains simple scalars (otherwise return the list)
        if ty != ValueType::PrintConv || self.options.list == Some(true) || items.iter().any(Sv::is_ref) {
            drop(items);
            return v;
        }
        items.iter().filter(|i| i.is_undef()).for_each(|_| warn_undef("join or string"));
        let items: Vec<PStr> = items.iter().map(Sv::to_pstr).collect();
        items.join(&self.options.list_sep[..]).into()
    }

    // ---- conversions --------------------------------------------------------------------------

    /// Apply conversions to a raw value. Returns the value before the PrintConv (undef if
    /// there was none) and the final value, or `None` if this is undefined.
    fn convert(&mut self, tag: &PStr, info: &TagRef, raw: Sv, stages: &[Stage]) -> Option<(Sv, Sv)> {
        let mut value = raw;
        let mut value_conv = Sv::Undef;
        // (variables are shared by both conversions)
        let mut vars = ConvVars::default();
        for &stage in stages {
            // don't convert a scalar reference or structure
            if value.is_scalar_ref() && !info.flag("ConvertBinary") {
                break;
            }
            let conv = match stage {
                Stage::ValueConv => info.value_conv(),
                // use PRINT_CONV from tag table if PrintConv doesn't exist
                Stage::PrintConv if info.exists("PrintConv") => info.print_conv(),
                Stage::PrintConv => info.table().and_then(|t| t.print_conv()),
            };
            let (conv, binary) = match conv {
                Some(c) => (Some(c), false),
                // return scalar reference for binary values
                None if stage == Stage::ValueConv && info.binary() => (None, true),
                None => continue,
            };
            // save old ValueConv value if we want Both
            if stage == Stage::PrintConv {
                value_conv = value.clone();
            }
            value = if binary {
                match &value {
                    Sv::Array(a) => Sv::list(a.borrow().iter().cloned().map(Sv::new_ref).collect()),
                    v => Sv::new_ref(v.clone()),
                }
            } else {
                self.convert_stage(tag, info, stage, conv?, value, &mut vars)?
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
        tag: &PStr,
        info: &TagRef,
        stage: Stage,
        conv: Conv,
        value: Sv,
        vars: &mut ConvVars,
    ) -> Option<Sv> {
        // split into list if conversion is an array
        let mut list = match &conv {
            Conv::List(l) => Some(l.clone()),
            _ => None,
        };
        let mut conv = Some(conv);
        let mut value = value;
        if let Some(l) = &list {
            conv = l.first().cloned().flatten();
            let items = split_for_list(info, &value);
            if items.is_empty() {
                return None;
            }
            value = Sv::list(items);
        }
        // iterate over values in list
        let items = match &value {
            Sv::Array(a) if info.has("RawJoin") => {
                let items: Vec<PStr> = a.borrow().iter().map(Sv::to_pstr).collect();
                value = items.join(&b' ').into();
                None
            }
            Sv::Array(a) => Some(a.borrow().clone()),
            _ => None,
        };
        let Some(items) = items else {
            return self.convert_item(tag, info, stage, conv.as_ref(), value, vars);
        };
        let mut out = Vec::with_capacity(items.len());
        // (Perl also converts the undefined first item of an empty list)
        let n = items.len().max(1);
        for i in 0..n {
            let item = items.get(i).cloned().unwrap_or_default();
            match self.convert_item(tag, info, stage, conv.as_ref(), item, vars)? {
                Sv::Undef => {}
                // must store a separate copy of each binary data value in the list
                Sv::Ref(r) => out.push(Sv::new_ref(r.borrow().clone())),
                v => out.push(v),
            }
            // (the original leaves the loop before this after the last value)
            if let Some(l) = list.as_ref().filter(|_| i + 1 < n) {
                match l.get(i + 1).cloned().flatten() {
                    Some(c) if c.src().is_some_and(|s| *s == "REPEAT") => list = None,
                    next => conv = next,
                }
            }
        }
        if out.is_empty() {
            return None;
        }
        if list.is_none() {
            return Some(Sv::list(out));
        }
        // join back into single value if split for conversion list
        let sep: &[u8] = if stage == Stage::PrintConv { b"; " } else { b" " };
        Some(out.iter().map(Sv::to_pstr).collect::<Vec<_>>().join(sep).into())
    }

    /// Apply a conversion to a single value. `None` means that the tag has no value because
    /// one of those it requires is missing.
    fn convert_item(
        &mut self,
        tag: &PStr,
        info: &TagRef,
        stage: Stage,
        conv: Option<&Conv>,
        val: Sv,
        vars: &mut ConvVars,
    ) -> Option<Sv> {
        let Some(conv) = conv else { return Some(val) };
        let mut val = val;
        // get values of required tags if this is a Composite tag
        if let (Sv::Hash(keys), true, true) = (&val, vars.val.is_empty(), info.is_composite()) {
            let keys = keys.clone();
            self.source_values(info, &keys, vars)?;
            // set $val to $val[0], or \@val for a CODE ref conversion
            val = match conv {
                Conv::Code(_) => Sv::list(vars.val.clone()),
                _ => vars.val.first().cloned().unwrap_or_default(),
            };
        }
        let result = match conv {
            Conv::Hash(h) => return Some(self.look_up(tag, info, stage, h, &val)),
            // call subroutine or do eval to convert value
            Conv::Code(c) => self.call_conv(c, val),
            Conv::Expr(e) => {
                let mut v = Vars::new();
                v.set("val", val);
                v.set("tag", tag);
                v.set("tagInfo", info);
                if info.is_composite() {
                    v.set_list("val", std::mem::take(&mut vars.val));
                    v.set_list("prt", std::mem::take(&mut vars.prt));
                    v.set_list("raw", std::mem::take(&mut vars.raw));
                }
                let r = self.eval_expr(e, &mut v);
                if info.is_composite() {
                    // (the PrintConv sees changes made by the ValueConv)
                    vars.val = v.list("val").to_vec();
                    vars.prt = v.list("prt").to_vec();
                    vars.raw = v.list("raw").to_vec();
                }
                r
            }
            Conv::List(_) => Ok(val),
        };
        let result = result.unwrap_or_else(|e| {
            globals::set_warning(Some(e));
            Sv::Undef
        });
        self.conv_warning(tag, stage);
        Some(result)
    }

    /// Report a warning issued by a conversion.
    fn conv_warning(&mut self, tag: &PStr, stage: Stage) {
        if let Some(w) = globals::clean_warning(None) {
            self.warn(wide::concat(&[crate::pcat![stage.name(), " ", tag, ": "], w]));
        }
    }

    /// Get the values of the tags from which a Composite tag is calculated. `None` if a
    /// required tag has no value.
    fn source_values(&mut self, info: &TagRef, keys: &HashRef, vars: &mut ConvVars) -> Option<()> {
        // disable escape of source values so we don't double escape them,
        // and temporarily delete filter so it isn't applied to the Require'd values
        let escape = self.escape_proc.take();
        let filter = std::mem::take(&mut self.options.filter);
        let require = info.require();
        let mut ok = Some(());
        let keys: Vec<(usize, PStr)> = keys
            .borrow()
            .iter()
            .filter(|(_, v)| v.is_defined() && !v.is_ref())
            .map(|(k, v)| (Sv::Str(k.clone()).to_int() as usize, v.to_pstr()))
            .collect();
        let put = |list: &mut Vec<Sv>, i: usize, v: Sv| {
            if list.len() <= i {
                list.resize(i + 1, Sv::Undef);
            }
            list[i] = v;
        };
        for (i, key) in keys {
            put(&mut vars.raw, i, self.value.get(&key).cloned().unwrap_or_default());
            // (a tag that wasn't found may still exist with a name in other case)
            let key = self.find_key(key);
            let (v, p) = self.both_values(&key).unwrap_or_default();
            let missing = v.is_undef();
            put(&mut vars.val, i, v);
            put(&mut vars.prt, i, p);
            if missing && require.as_ref().is_some_and(|r| r.iter().any(|(n, name)| *n == i && !name.is_empty())) {
                ok = None;
                break;
            }
        }
        self.options.filter = filter;
        self.escape_proc = escape;
        ok
    }

    /// Look up converted value in hash.
    fn look_up(&mut self, tag: &PStr, info: &TagRef, stage: Stage, conv: &HashRef, val: &Sv) -> Sv {
        let get = |k: &[u8]| conv.borrow().get(k).filter(|v| v.is_defined()).cloned();
        let mask = || get(b"BITMASK").filter(Sv::truthy);
        let found = get(&val.to_pstr());
        let is_mask = found.is_none() && mask().is_some();
        if val.is_undef() {
            // (an item of a list which was too short for its format)
            warn_undef_var("$val", "hash element");
            if is_mask {
                warn_undef_var("$vals", "split");
            }
        }
        let mut value = match found {
            Some(v) => v,
            None => match (mask(), get(b"OTHER")) {
                (Some(Sv::Hash(m)), _) => decode_bits(val, Some(&m), info.int("BitsPerWord")).into(),
                (Some(_), _) => decode_bits(val, None, info.int("BitsPerWord")).into(),
                (None, other) => {
                    // use alternate conversion routine if available
                    let mut v = match other {
                        Some(Sv::Code(c)) => {
                            globals::set_warning(None);
                            let args = &mut [val.clone(), Sv::Undef, Sv::Hash(conv.clone())];
                            let v = crate::perl::catch_warnings(|| self.call_uncaught(&c, args));
                            let v = v.unwrap_or_else(|e| {
                                globals::set_warning(Some(e));
                                Sv::Undef
                            });
                            self.conv_warning(tag, stage);
                            v
                        }
                        _ => Sv::Undef,
                    };
                    if v.is_undef() {
                        v = unknown_value(info, stage, val);
                    }
                    v
                }
            },
        };
        // override with our localized language PrintConv if available
        // (no need to check for lang-alt tag names -- they won't have a PrintConv)
        if stage == Stage::PrintConv {
            if let Some(tr) = self.cur_lang.and_then(|l| translations(l, info)) {
                value = self.translate(tr, value, is_mask);
            }
        }
        value
    }

    /// Translate the result of a lookup, or each of the bits that are set.
    fn translate(&mut self, tr: Node, value: Sv, is_mask: bool) -> Sv {
        let text = value.to_pstr();
        if is_mask {
            let mut out: Vec<PStr> = Vec::new();
            for part in split_str(&text, b", ") {
                out.push(tr.lookup(&part).filter(|n| n.kind() != Kind::Undef).map_or(part, Node::to_pstr));
            }
            return out.join(&b", "[..]).into();
        }
        match tr.lookup(&text).filter(|n| n.kind() != Kind::Undef) {
            Some(n) => self.decode(&n.to_pstr(), "UTF8").into(),
            None => value,
        }
    }

    // ---- filter -----------------------------------------------------------------------------------

    /// Apply the `Filter` option to a value: an expression that changes `$_`. False if the
    /// filter made it undefined, in which case the value is unchanged.
    ///
    /// @perl Image::ExifTool::Filter
    pub fn filter(&mut self, filter: &Sv, val: &mut Sv) -> bool {
        if filter.is_undef() || val.is_undef() {
            return true;
        }
        // (lists etc. are copied to avoid filtering twice)
        let is_binary = val.is_scalar_ref();
        match val {
            Sv::Ref(r) if is_binary => {
                let mut v = r.borrow().clone();
                let ok = self.filter(filter, &mut v);
                *val = Sv::new_ref(v);
                ok
            }
            Sv::Array(a) => {
                let mut items = a.borrow().clone();
                let mut ok = false;
                for v in &mut items {
                    ok |= self.filter(filter, v);
                }
                *val = Sv::list(items);
                ok
            }
            Sv::Hash(h) => {
                let mut items = h.borrow().clone();
                let mut ok = false;
                for v in items.values_mut() {
                    ok |= self.filter(filter, v);
                }
                *val = Sv::hash(items);
                ok
            }
            v if v.is_ref() => true,
            _ => {
                let mut vars = Vars::new();
                vars.set("_", val.clone());
                if let Ok(prog) = eval::compile_cached(&filter.to_pstr()) {
                    let _ = eval::run(self, &prog, &mut vars);
                }
                match vars.get("_") {
                    Sv::Undef => false,
                    v => {
                        *val = v;
                        true
                    }
                }
            }
        }
    }
}

/// Is this the definition of a structure? (`if ($$tagInfo{Struct})`)
fn is_struct(info: &TagRef) -> bool {
    info.struct_table().is_some() || info.flag("Struct")
}

/// Values of the tags from which a Composite tag is calculated (`@val`, `@prt`, `@raw`).
#[derive(Default)]
struct ConvVars {
    val: Vec<Sv>,
    prt: Vec<Sv>,
    raw: Vec<Sv>,
}

/// Split a value for a list of conversions, and reorganize the list if specified by
/// `Relist`. (Note: The writer currently doesn't relist values, so they may be grouped but
/// the order must not change.)
fn split_for_list(info: &TagRef, value: &Sv) -> Vec<Sv> {
    let items: Vec<Sv> = match value {
        Sv::Array(a) => a.borrow().clone(),
        v => crate::perl::regex::split_words(&v.to_pstr()).into_iter().map(Sv::Str).collect(),
    };
    let relist = info.get("Relist");
    let Some(relist) = relist.as_list() else { return items };
    let get = |i: &Sv| items.get(i.to_int() as usize).filter(|v| v.is_defined());
    relist
        .iter()
        .filter_map(|old| match old {
            Sv::Array(group) => {
                let parts: Vec<PStr> = group.borrow().iter().filter_map(get).map(Sv::to_pstr).collect();
                (!parts.is_empty()).then(|| parts.join(&b' ').into())
            }
            i => get(i).cloned(),
        })
        .collect()
}

/// `split /\Q$sep\E/, $str`: parts of a string, without empty ones at the end. An empty
/// separator gives single characters.
pub(crate) fn split_str(s: &PStr, sep: &[u8]) -> Vec<PStr> {
    if sep.is_empty() {
        return s.iter().map(|&b| PStr::from([b].as_slice())).collect();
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

/// Result of a lookup for a value that isn't in the hash.
fn unknown_value(info: &TagRef, stage: Stage, val: &Sv) -> Sv {
    if stage == Stage::PrintConv && info.print_hex().unwrap_or(0) != 0 && val.is_defined() && is_int(&val.to_pstr()) {
        return format!("Unknown (0x{:x})", val.to_int()).into();
    }
    if val.is_undef() {
        warn_undef_var("$val", "concatenation (.) or string");
    }
    [b"Unknown (", &val.to_pstr()[..], b")"].concat().into()
}

/// Translations of the PrintConv values of a tag.
fn translations(lang: Node, info: &TagRef) -> Option<Node> {
    lang.lookup(info.name())?.lookup("PrintConv")
}

/// `DoEscape`: escape all strings in a value. As in ExifTool, the items of lists and
/// structures are changed in place.
///
/// @perl Image::ExifTool::DoEscape
pub fn do_escape(val: &mut Sv, how: Escape) {
    match val {
        Sv::Str(s) => *s = escape(s, how),
        Sv::Array(a) => a.borrow_mut().iter_mut().for_each(|v| do_escape(v, how)),
        Sv::Hash(h) => h.borrow_mut().values_mut().for_each(|v| do_escape(v, how)),
        Sv::Undef => {
            warn_undef_var("$str", "substitution (s///)");
            if matches!(how, Escape::Html) {
                warn_undef_var("$str", "pattern match (m//)");
            }
        }
        _ => {} // (numbers don't have any characters to escape)
    }
}

/// Apply an escape function to a string.
pub fn escape(s: &PStr, how: Escape) -> PStr {
    match how {
        Escape::Xml => crate::formats::xmp::escape_xml(s),
        Escape::Html => crate::formats::html::escape_html(s),
    }
}
