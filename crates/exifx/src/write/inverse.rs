// SPDX-License-Identifier: GPL-3.0-or-later
//! Inverse conversions: from a value as people write it to the raw value that is stored.

use super::values::reverse_lookup_translated;
use crate::value::ToSize;
use crate::{rx, strcat};
use crate::engine::{globals, ExifTool};
use crate::engine::convert::is_int;
use crate::engine::tag::TagRef;
use crate::engine::value::{Stage, ValueType};
use crate::formats::{html, xmp};
use crate::regex::{split_words, Regex};
use crate::tables::Cx;
use crate::tables::def::{Conv, ConvFn};
use crate::value::{num, LookUp, Str, Value};
use crate::warnings::warn;
use std::cmp::Ordering;

/// The tag for which a value is converted.
struct Target<'a> {
    tag: &'a TagRef,
    /// Name of the tag and its group for messages.
    name: &'a Str,
    group: &'a Str,
    /// The requested groups ("" for a field of a structure).
    want_group: Option<&'a Str>,
}

impl ExifTool {
    /// `Sanitize`: resolve the character entities in a new value according to
    /// the `Escape` option.
    pub fn sanitize(&self, val: &Value) -> Value {
        let val = match val {
            Value::Ref(v) => v.borrow().clone(),
            v => v.clone(),
        };
        let val = match val {
            // (Perl's UTF-8 flag is turned off: from here on this is a string of bytes)
            Value::Str(s) if s.is_utf8() => s.with_utf8(false).into(),
            v => v,
        };
        match &self.options.escape.to_str()[..] {
            b"XML" => xmp::unescape_xml(&val.to_str()).into(),
            b"HTML" => html::unescape_html(&val.to_str()).into(),
            _ => val,
        }
    }

    /// `ConvInv`: apply the inverse
    /// conversions of a tag (or of a field of a structure), and check the raw value.
    ///
    /// The name of the tag and its family 1 group are for messages. The default type is the
    /// one of the current call of `SetNewValue`. `want_group` is the requested group, or "" for a
    /// field of a structure.
    ///
    /// Returns the raw value, and an error message if the value isn't valid. The message is
    /// empty if the tag shouldn't be written although that isn't an error.
    pub fn conv_inv(
        &mut self,
        val: Value,
        tag: &TagRef,
        name: &Str,
        group: &Str,
        ty: Option<ValueType>,
        want_group: Option<&Str>,
    ) -> (Value, Option<Str>) {
        let to = Target { tag, name, group, want_group };
        let ty = ty.or(self.w.conv_type).unwrap_or(ValueType::PrintConv);
        // conversion types other than 'ValueConv' and 'PrintConv' are treated as 'Raw'
        let stages: &[Stage] = match ty {
            ValueType::PrintConv => &[Stage::PrintConv, Stage::ValueConv],
            ValueType::ValueConv => &[Stage::ValueConv],
            _ => &[],
        };
        num::with_copies(|| {
            num::forget_empty_text();
            let mut result = self.split_list(val, &to);
            for stage in stages {
                result = result.and_then(|val| self.invert(*stage, val, &to));
            }
            match result {
                Ok(val) => self.check_raw(val, ty, &to),
                Err(err) => (Value::Undef, Some(err)),
            }
        })
    }

    /// Split the value of a list tag if the tag or the `ListSplit` option asks for it.
    fn split_list(&self, val: Value, to: &Target) -> Result<Value, Str> {
        let tag = to.tag;
        if !tag.is_list() || tag.is_struct() || val.is_ref() || to.want_group.is_some_and(|g| !g.truthy()) {
            return Ok(val);
        }
        let auto = tag.get("AutoSplit");
        let split = if auto.truthy() { auto.clone() } else { self.options.list_split.clone() };
        let Some(split) = split.defined() else { return Ok(val) };
        let pattern = if auto.str_eq("1") { r",?\s+".into() } else { split.to_str() };
        let mut parts = Regex::cached(&pattern, "")?.split(&val.to_str(), -1);
        Ok(match parts.len() {
            0 => "".into(),
            1 => parts.remove(0).into(),
            _ => Value::list(parts.into_iter().map(Value::from).collect()),
        })
    }

    /// Apply the inverse of one conversion, to each of the values if there are several.
    fn invert(&mut self, stage: Stage, val: Value, to: &Target) -> Result<Value, Str> {
        let (mut conv, mut inverse) = match stage {
            Stage::PrintConv => (to.tag.print_conv(), to.tag.print_conv_inv()),
            Stage::ValueConv => (to.tag.value_conv(), to.tag.value_conv_inv()),
        };
        // nothing to do at this level if no conversion defined
        if conv.is_none() && inverse.is_none() {
            return Ok(val);
        }
        let (mut convs, mut inverses) = (None, None);
        let mut vals = match (&val, conv, inverse) {
            // handle ValueConv of ListSplit and AutoSplit values
            (Value::Array(vals), ..) => vals.borrow().clone(),
            // handle conversion lists
            (_, Some(Conv::List(_)), _) | (_, _, Some(Conv::List(_))) => {
                for (one, list) in [(conv, &mut convs), (inverse, &mut inverses)] {
                    if let Some(Conv::List(l)) = one {
                        *list = Some(l);
                    }
                }
                let sep = if stage == Stage::PrintConv { rx!(r"; ?") } else { rx!(r" ") };
                sep.split(&val.to_str(), 0).into_iter().map(Value::from).collect()
            }
            _ => return self.invert_value(stage, conv, inverse, false, val, to),
        };
        let is_empty = vals.is_empty();
        if is_empty {
            vals.push(Value::Undef);
        }
        // loop through multiple values
        for (i, val) in vals.iter_mut().enumerate() {
            if let Some(list) = convs {
                conv = list.get(i).copied();
            }
            if let Some(list) = inverses {
                inverse = list.get(i).copied();
            }
            let old = std::mem::take(val);
            *val = self.invert_value(stage, conv, inverse, inverses.is_some(), old, to)?;
        }
        if is_empty {
            return Ok(vals.swap_remove(0));
        }
        // leave AutoSplit lists in ARRAY form, or join conversion lists
        Ok(if to.tag.is_list() { Value::list(vals) } else { Value::join(" ", &vals).into() })
    }

    /// Apply the inverse conversion, or look the value up if the conversion is a lookup table.
    fn invert_value(
        &mut self,
        stage: Stage,
        conv: Option<Conv>,
        inverse: Option<Conv>,
        is_inverse_list: bool,
        val: Value,
        to: &Target,
    ) -> Result<Value, Str> {
        if let Some(Conv::Func(inverse)) = inverse {
            return self.run_inverse(stage, inverse, val, to);
        }
        let has_inverse = match stage {
            Stage::PrintConv => to.tag.has_print_conv_inv(),
            Stage::ValueConv => to.tag.value_conv_inv().is_some(),
        };
        let kind = stage.name();
        match conv.filter(|conv| !matches!(conv, Conv::None)) {
            None => Ok(val),
            Some(conv) if conv.is_lookup() && (is_inverse_list || !has_inverse) => {
                self.look_up_inverse(stage, conv, val, to)
            }
            Some(_) if to.tag.write_also().is_some() => Ok(val),
            Some(_) => {
                Err(self.conversion_error(format!("Can't convert value for {}:{} (no {kind}Inv)", to.group, to.name)))
            }
        }
    }

    /// Print an error when verbose.
    fn conversion_error(&self, err: impl Into<Str>) -> Str {
        let err = err.into();
        self.vprint(2, &err);
        err
    }

    /// Run an inverse conversion. Any warning is an error.
    fn run_inverse(&mut self, stage: Stage, inverse: ConvFn, val: Value, to: &Target) -> Result<Value, Str> {
        let result = to.context(self).convert(inverse, &val);
        let warning = result.as_ref().err().cloned().or_else(globals::get_warning).filter(Str::truthy);
        let (name, group, kind) = (to.name, to.group, stage.name());
        match (warning, result.unwrap_or_default()) {
            // an empty warning ("\n") ignores tag with no error
            (Some(warning), _) if warning == "\n" => Err(Str::EMPTY),
            (Some(warning), _) => {
                let warning = globals::clean_warning(Some(&warning)).unwrap_or_default();
                Err(self.conversion_error(strcat![warning, " in ", group, ":", name, " (", kind, "Inv)"]))
            }
            (None, Value::Undef) => {
                Err(self.conversion_error(format!("Error converting value for {group}:{name} ({kind}Inv)")))
            }
            (None, val) => Ok(val),
        }
    }

    /// Find the raw value for a name in the lists of a conversion.
    fn look_up_inverse(&mut self, stage: Stage, conv: Conv, val: Value, to: &Target) -> Result<Value, Str> {
        // insert alternate language print conversions if required
        let language = self.cur_lang.filter(|_| stage == Stage::PrintConv);
        let words = language.and_then(|l| l.look_up(to.name)).map_or(&[][..], |t| t.values);
        let words: Vec<(&str, Str)> = words.iter().map(|(name, w)| (*name, self.decode(&(*w).into(), "UTF8"))).collect();
        let translate = |name: Str| match words.binary_search_by(|w| w.0.as_bytes().cmp(&name)) {
            Ok(i) => words[i].1.clone(),
            Err(_) => name,
        };
        let (name, group, kind) = (to.name, to.group, stage.name());
        globals::set_warning(None);
        let (found, is_ambiguous) = match conv.bits() {
            Some(bits) => {
                let bits = Conv::Map(bits);
                let bit = |name: &Str| reverse_lookup_translated(&name.into(), bits, translate).0;
                match encode_bits(&val, Some(&bit), to.tag.int("BitsPerWord"), to.tag.int("BitsTotal")) {
                    Ok(mask) => (mask.into(), false),
                    Err(None) => reverse_lookup_translated(&val, conv, translate),
                    Err(Some(err)) => match reverse_lookup_translated(&val, conv, translate) {
                        (Value::Undef, _) => {
                            return Err(self.conversion_error(strcat!["Can't encode ", group, ":", name, " (", err, ")"]));
                        }
                        found => found, // ok, the text of a value in the table
                    },
                }
            }
            None => reverse_lookup_translated(&val, conv, translate),
        };
        let warning = globals::get_warning().filter(Str::truthy).and_then(|w| globals::clean_warning(Some(&w)));
        if found.is_undef() {
            let problem = match warning {
                Some(w) => w.lcfirst(),
                None if is_ambiguous => format!("matches more than one {kind}").into(),
                None => format!("not in {kind}").into(),
            };
            return Err(self.conversion_error(strcat!["Can't convert ", group, ":", name, " (", problem, ")"]));
        }
        if let Some(warning) = warning {
            self.vprint(2, strcat![warning, " for ", group, ":", name]);
        }
        Ok(found)
    }

    /// Split the raw value of a list if necessary, and do our value check.
    fn check_raw(&mut self, mut val: Value, ty: ValueType, to: &Target) -> (Value, Option<Str>) {
        let tag = to.tag;
        if tag.is_list() && !val.is_ref() && tag.flag("RawJoin") {
            let vals = split_words(&val.to_str());
            if vals.len() > 1 {
                val = Value::list(vals.into_iter().map(Value::from).collect());
            }
        }
        let mut err = None;
        if let Some(check) = tag.write_check() {
            let mut cx = to.context(self);
            err = run_check(&mut cx, check, &val, "WriteCheck");
            val = cx.new_value.take().unwrap_or(val);
        }
        if err.is_none() && tag.raw_conv_inv().is_none() {
            if let Some(check) = tag.table().and_then(|t| t.check()) {
                self.w.check_type = Some(ty);
                if let Value::Array(vals) = &val {
                    // loop through array values
                    let mut items = vals.borrow().clone();
                    for item in &mut items {
                        err = check(self, tag, item);
                        if err.as_ref().is_some_and(Str::truthy) {
                            break;
                        }
                    }
                    *vals.borrow_mut() = items;
                } else {
                    err = check(self, tag, &mut val);
                }
                self.w.check_type = None;
            }
        }
        match err {
            Some(err) if err.truthy() => {
                // value was invalid
                (Value::Undef, Some(self.conversion_error(strcat![err, " for ", to.group, ":", to.name])))
            }
            err => (val, err), // empty error (quietly don't write tag)
        }
    }
}

/// Check a new value, or whether a tag can be deleted. Returns the error.
pub(super) fn run_check(cx: &mut Cx<'_>, check: ConvFn, val: &Value, what: &str) -> Option<Str> {
    // (warnings aren't errors here)
    match cx.run(check, val) {
        Ok(err) => err.defined().map(|e| e.to_str()),
        Err(err) => {
            warn(err);
            Some(format!("Error evaluating {what}").into())
        }
    }
}

impl Target<'_> {
    /// The context of the formulas of the tag.
    fn context<'a>(&'a self, et: &'a mut ExifTool) -> Cx<'a> {
        Cx { tag: self.name.clone(), want_group: self.want_group.cloned(), ..Cx::of(et, self.tag) }
    }
}

/// The number (or several, separated by spaces) for a list of bits, which are given by their names, or by numbers if
/// there is no function that finds the bit with a name. The default for both sizes is 32. The error is `None` if the only
/// bit in the list is unknown.
pub fn encode_bits(
    val: &Value,
    find_bit: Option<&dyn Fn(&Str) -> Value>,
    width: i64,
    total: i64,
) -> Result<Str, Option<Str>> {
    crate::engine::binary::init_order();
    let width = if width == 0 { 32 } else { width };
    let total = if total == 0 { width } else { total };
    let mut words = vec![0u64; ((total + width - 1) / width).max(0) as usize];
    if val.is_undef() {
        num::warn_undef_var("$val", "string ne");
        num::warn_undef_var("$val", "split");
    }
    let val = val.to_str();
    let names = if val == "(none)" { Vec::new() } else { rx!(r"\s*,\s*").split(&val, 0) };
    for name in &names {
        let bit = match find_bit {
            None => name.clone(),
            Some(find) => match find(name) {
                // (Note: may get non-numerical $bit values from Unknown() tags)
                Value::Undef => match rx!(r"\[(\d+)\]").captures(name) {
                    Some(m) => m.str(1), // numerical bit specification
                    // don't return error string unless more than one value
                    None if names.len() > 1 => return Err(Some(strcat!["no match for '", name, "'"])),
                    None => return Err(None),
                },
                bit => bit.to_str(),
            },
        };
        if !is_int(&bit) {
            return Err(Some("not an integer".into()));
        }
        let bit = Value::from(bit);
        if num::cmp(&bit, &Value::Int(total)) != Some(Ordering::Less) {
            return Err(Some("bit number too high".into()));
        }
        let bit = bit.to_int();
        // (negative numbers count the words from the end, but only multiples of the width set a bit)
        let word = bit / width + if bit <= -width { words.len() as i64 } else { 0 };
        if let (Some(word), Ok(shift)) = (words.get_mut(word.to_size()), u32::try_from(bit % width)) {
            *word |= 1u64.checked_shl(shift).unwrap_or(0);
        }
    }
    let words: Vec<String> = words.iter().map(u64::to_string).collect();
    Ok(words.join(" ").into())
}
