// SPDX-License-Identifier: GPL-3.0-or-later
//! Inverse conversions: from a value as people write it to the raw value that is stored.

use super::values::reverse_lookup_all;
use crate::engine::convert::is_int;
use crate::engine::tag::{Conv, TagRef};
use crate::engine::value::{Stage, ValueType};
use crate::engine::{globals, ExifTool};
use crate::formats::{html, xmp};
use crate::perl::eval::Vars;
use crate::perl::regex::split_words;
use crate::perl::{num, warn, wide, HashRef, Hv, PStr, Regex, Sv};
use crate::{pcat, rx};
use std::cmp::Ordering;

/// The tag for which a value is converted.
struct Target<'a> {
    tag: &'a TagRef,
    /// Name of the tag and its group for messages.
    name: &'a PStr,
    group: &'a PStr,
    /// The requested groups ("" for a field of a structure).
    want_group: Option<&'a PStr>,
}

impl ExifTool {
    /// `$self->Sanitize(\$val)`: resolve the character entities in a new value according to
    /// the `Escape` option.
    ///
    /// @perl Image::ExifTool::Sanitize
    pub fn sanitize(&self, val: &Sv) -> Sv {
        let val = match val {
            Sv::Ref(v) => v.borrow().clone(),
            v => v.clone(),
        };
        let val = match val {
            // (Perl's UTF-8 flag is turned off: from here on this is a string of bytes)
            Sv::Str(s) if wide::is_wide(&s) => s.to_vec().into(),
            v => v,
        };
        match &self.options.escape.to_pstr()[..] {
            b"XML" => xmp::unescape_xml(&val.to_pstr()).into(),
            b"HTML" => html::unescape_html(&val.to_pstr()).into(),
            _ => val,
        }
    }

    /// `$self->ConvInv($val, $tagInfo, $tag, $wgrp1, $convType, $wantGroup)`: apply the inverse
    /// conversions of a tag (or of a field of a structure), and check the raw value.
    ///
    /// The name of the tag and its family 1 group are for messages. The default type is the
    /// one of the current call of `SetNewValue`. `want_group` is the requested group, or "" for a
    /// field of a structure.
    ///
    /// Returns the raw value, and an error message if the value isn't valid. The message is
    /// empty if the tag shouldn't be written although that isn't an error.
    ///
    /// @perl Image::ExifTool::ConvInv
    pub fn conv_inv(
        &mut self,
        val: Sv,
        tag: &TagRef,
        name: &PStr,
        group: &PStr,
        ty: Option<ValueType>,
        want_group: Option<&PStr>,
    ) -> (Sv, Option<PStr>) {
        let to = Target { tag, name, group, want_group };
        let ty = ty.or(self.w.conv_type).unwrap_or(ValueType::PrintConv);
        // conversion types other than 'ValueConv' and 'PrintConv' are treated as 'Raw'
        let stages: &[Stage] = match ty {
            ValueType::PrintConv => &[Stage::PrintConv, Stage::ValueConv],
            ValueType::ValueConv => &[Stage::ValueConv],
            _ => &[],
        };
        let mut result = self.split_list(val, &to);
        for stage in stages {
            result = result.and_then(|val| self.invert(*stage, val, &to));
        }
        match result {
            Ok(val) => self.check_raw(val, ty, &to),
            Err(err) => (Sv::Undef, Some(err)),
        }
    }

    /// Split the value of a list tag if the tag or the `ListSplit` option asks for it.
    fn split_list(&self, val: Sv, to: &Target) -> Result<Sv, PStr> {
        let tag = to.tag;
        if !tag.is_list() || tag.has("Struct") || val.is_ref() || to.want_group.is_some_and(|g| !g.truthy()) {
            return Ok(val);
        }
        let auto = tag.get("AutoSplit");
        let split = if auto.truthy() { auto.clone() } else { self.options.list_split.clone() };
        let Some(split) = split.defined() else { return Ok(val) };
        let pattern = if auto.str_eq("1") { r",?\s+".into() } else { split.to_pstr() };
        let mut parts = Regex::cached(&pattern, "")?.split(&val.to_pstr(), -1);
        Ok(match parts.len() {
            0 => "".into(),
            1 => parts.remove(0).into(),
            _ => Sv::list(parts.into_iter().map(Sv::from).collect()),
        })
    }

    /// Apply the inverse of one conversion, to each of the values if there are several.
    fn invert(&mut self, stage: Stage, val: Sv, to: &Target) -> Result<Sv, PStr> {
        let (mut conv, mut inverse) = match stage {
            Stage::PrintConv => (to.tag.print_conv(), to.tag.print_conv_inv()),
            Stage::ValueConv => (to.tag.value_conv(), to.tag.value_conv_inv()),
        };
        // nothing to do at this level if no conversion defined
        if conv.is_none() && inverse.is_none() {
            return Ok(val);
        }
        let (mut convs, mut inverses) = (None, None);
        let mut vals = match (&val, &conv, &inverse) {
            // handle ValueConv of ListSplit and AutoSplit values
            (Sv::Array(vals), ..) => vals.borrow().clone(),
            // handle conversion lists
            (_, Some(Conv::List(_)), _) | (_, _, Some(Conv::List(_))) => {
                for (one, list) in [(&mut conv, &mut convs), (&mut inverse, &mut inverses)] {
                    if let Some(Conv::List(l)) = one {
                        *list = Some(l.clone());
                    }
                }
                let sep = if stage == Stage::PrintConv { rx!(r"; ?") } else { rx!(r" ") };
                sep.split(&val.to_pstr(), 0).into_iter().map(Sv::from).collect()
            }
            _ => return self.invert_value(stage, conv.as_ref(), inverse.as_ref(), false, val, to),
        };
        let is_empty = vals.is_empty();
        if is_empty {
            vals.push(Sv::Undef);
        }
        // loop through multiple values
        for (i, val) in vals.iter_mut().enumerate() {
            if let Some(list) = &convs {
                conv = list.get(i).cloned().flatten();
            }
            if let Some(list) = &inverses {
                inverse = list.get(i).cloned().flatten();
            }
            let old = std::mem::take(val);
            *val = self.invert_value(stage, conv.as_ref(), inverse.as_ref(), inverses.is_some(), old, to)?;
        }
        if is_empty {
            return Ok(vals.swap_remove(0));
        }
        // leave AutoSplit lists in ARRAY form, or join conversion lists
        Ok(if to.tag.is_list() { Sv::list(vals) } else { Sv::join(" ", &vals).into() })
    }

    /// Apply the inverse conversion, or look the value up if the conversion is a lookup table.
    fn invert_value(
        &mut self,
        stage: Stage,
        conv: Option<&Conv>,
        inverse: Option<&Conv>,
        is_inverse_list: bool,
        val: Sv,
        to: &Target,
    ) -> Result<Sv, PStr> {
        let is_true = |c: &&Conv| c.src().is_none_or(PStr::truthy);
        if let Some(inverse) = inverse.filter(is_true) {
            return self.run_inverse(stage, inverse, val, to);
        }
        let kind = stage.name();
        match conv.filter(is_true) {
            None => Ok(val),
            Some(Conv::Hash(h)) if is_inverse_list || !to.tag.exists(stage.inverse_name()) => {
                self.look_up_inverse(stage, h, val, to)
            }
            Some(_) if to.tag.flag("WriteAlso") => Ok(val),
            Some(_) => {
                Err(self.conversion_error(format!("Can't convert value for {}:{} (no {kind}Inv)", to.group, to.name)))
            }
        }
    }

    /// Print an error when verbose.
    fn conversion_error(&self, err: impl Into<PStr>) -> PStr {
        let err = err.into();
        self.vprint(2, &err);
        err
    }

    /// Run the code of an inverse conversion. Any warning is an error.
    fn run_inverse(&mut self, stage: Stage, inverse: &Conv, val: Sv, to: &Target) -> Result<Sv, PStr> {
        let result = match inverse {
            Conv::Code(c) => self.call_conv(c, val),
            Conv::Expr(e) => {
                let mut vars = to.vars(val);
                self.eval_expr(e, &mut vars)
            }
            // (this doesn't make sense)
            _ => Err(format!("Invalid {}", stage.inverse_name()).into()),
        };
        let warning = result.as_ref().err().cloned().or_else(globals::get_warning).filter(PStr::truthy);
        let (name, group, inv) = (to.name, to.group, stage.inverse_name());
        match (warning, result.unwrap_or_default()) {
            // an empty warning ("\n") ignores tag with no error
            (Some(warning), _) if warning == "\n" => Err(PStr::EMPTY),
            (Some(warning), _) => {
                let warning = globals::clean_warning(Some(&warning)).unwrap_or_default();
                Err(self.conversion_error(pcat![warning, " in ", group, ":", name, " (", inv, ")"]))
            }
            (None, Sv::Undef) => {
                Err(self.conversion_error(format!("Error converting value for {group}:{name} ({inv})")))
            }
            (None, val) => Ok(val),
        }
    }

    /// Find the raw value in the lookup table of a conversion.
    fn look_up_inverse(&mut self, stage: Stage, conv: &HashRef, val: Sv, to: &Target) -> Result<Sv, PStr> {
        // insert alternate language print conversions if required
        let conv = &match self.cur_lang.and_then(|l| l.lookup(to.name)?.lookup("PrintConv")) {
            Some(words) if stage == Stage::PrintConv => {
                let word = |v: &Sv| words.lookup(v.to_pstr()).map(|w| w.to_pstr());
                HashRef::new(self.translate_conv(&conv.borrow(), &word).into())
            }
            _ => conv.clone(),
        };
        let (name, group, kind) = (to.name, to.group, stage.name());
        globals::set_warning(None);
        let table = Sv::Hash(conv.clone());
        let bits = conv.borrow().get(&b"BITMASK"[..]).cloned().filter(Sv::truthy);
        let (found, is_ambiguous) = match bits {
            Some(bits) => {
                let bits = match bits {
                    Sv::Hash(h) => h,
                    _ => HashRef::default(),
                };
                let (width, total) = (to.tag.int("BitsPerWord"), to.tag.int("BitsTotal"));
                match encode_bits(self, &val, Some(&bits), width, total) {
                    Ok(mask) => (mask.into(), false),
                    Err(None) => reverse_lookup_all(self, &val, &table),
                    Err(Some(err)) => match reverse_lookup_all(self, &val, &table) {
                        (Sv::Undef, _) => {
                            return Err(self.conversion_error(pcat!["Can't encode ", group, ":", name, " (", err, ")"]));
                        }
                        found => found, // ok, the text of a value in the table
                    },
                }
            }
            None => reverse_lookup_all(self, &val, &table),
        };
        let warning = globals::get_warning().filter(PStr::truthy).and_then(|w| globals::clean_warning(Some(&w)));
        if found.is_undef() {
            let problem = match warning {
                Some(w) => w.lcfirst(),
                None if is_ambiguous => format!("matches more than one {kind}").into(),
                None => format!("not in {kind}").into(),
            };
            return Err(self.conversion_error(pcat!["Can't convert ", group, ":", name, " (", problem, ")"]));
        }
        if let Some(warning) = warning {
            self.vprint(2, pcat![warning, " for ", group, ":", name]);
        }
        Ok(found)
    }

    /// Translate the values of a lookup table, and the names of its bits. As in ExifTool, the names of the bits stay
    /// translated in the table of the tag until the program ends.
    fn translate_conv(&mut self, conv: &Hv, word: &dyn Fn(&Sv) -> Option<PStr>) -> Hv {
        let mut translate = |v: &Sv| match word(v) {
            Some(w) => self.decode(&w, "UTF8").into(),
            None => v.clone(),
        };
        let mut out = Hv::new();
        for (k, v) in conv {
            let new = match v {
                Sv::Hash(bits) if *k == "BITMASK" => {
                    bits.borrow_mut().values_mut().for_each(|name| *name = translate(name));
                    v.clone()
                }
                v => translate(v),
            };
            out.insert(k.clone(), new);
        }
        out
    }

    /// Split the raw value of a list if necessary, and do our value check.
    fn check_raw(&mut self, mut val: Sv, ty: ValueType, to: &Target) -> (Sv, Option<PStr>) {
        let tag = to.tag;
        if tag.is_list() && !val.is_ref() && tag.flag("RawJoin") {
            let vals = split_words(&val.to_pstr());
            if vals.len() > 1 {
                val = Sv::list(vals.into_iter().map(Sv::from).collect());
            }
        }
        let mut err = None;
        if let Some(check) = tag.get("WriteCheck").defined().filter(Sv::truthy) {
            let mut vars = to.vars(val);
            err = self.eval_check(&check.to_pstr(), &mut vars, "WriteCheck");
            val = vars.get("val");
        }
        if err.is_none() && tag.raw_conv_inv().is_none() {
            if let Some(check) = tag.table().and_then(|t| t.check_proc()) {
                self.w.check_type = Some(ty);
                if let Sv::Array(vals) = &val {
                    // loop through array values
                    let mut items = vals.borrow().clone();
                    for item in &mut items {
                        err = self.call_check(&check, tag, item);
                        if err.as_ref().is_some_and(PStr::truthy) {
                            break;
                        }
                    }
                    *vals.borrow_mut() = items;
                } else {
                    err = self.call_check(&check, tag, &mut val);
                }
                self.w.check_type = None;
            }
        }
        match err {
            Some(err) if err.truthy() => {
                // value was invalid
                (Sv::Undef, Some(self.conversion_error(pcat![err, " for ", to.group, ":", to.name])))
            }
            err => (val, err), // empty error (quietly don't write tag)
        }
    }

    /// Evaluate the `WriteCheck` or `DelCheck` of a tag. Returns the error.
    pub(super) fn eval_check(&mut self, src: &PStr, vars: &mut Vars, what: &str) -> Option<PStr> {
        // (warnings aren't errors here)
        match self.run_src(src, vars) {
            Ok(err) => err.defined().map(|e| e.to_pstr()),
            Err(err) => {
                warn(err);
                Some(format!("Error evaluating {what}").into())
            }
        }
    }
}

impl Target<'_> {
    /// Variables for the expressions of a tag.
    fn vars(&self, val: Sv) -> Vars {
        let mut vars = Vars::val(val);
        vars.set("tagInfo", self.tag);
        vars.set("tag", self.name);
        vars.set("wantGroup", self.want_group.cloned());
        vars
    }
}

/// `EncodeBits($val, \%lookup, $bitsPerWord, $bitsTotal)`: the number (or several, separated by
/// spaces) for a list of bits, which are given by their names, or by numbers if there is no
/// lookup. The default for both sizes is 32. The error is `None` if the only bit in the list
/// is unknown.
///
/// @perl Image::ExifTool::EncodeBits
pub fn encode_bits(
    et: &mut ExifTool,
    val: &Sv,
    lookup: Option<&HashRef>,
    width: i64,
    total: i64,
) -> Result<PStr, Option<PStr>> {
    crate::engine::binary::init_order();
    let width = if width == 0 { 32 } else { width };
    let total = if total == 0 { width } else { total };
    let mut words = vec![0u64; ((total + width - 1) / width).max(0) as usize];
    if val.is_undef() {
        num::warn_undef_var("$val", "string ne");
        num::warn_undef_var("$val", "split");
    }
    let val = val.to_pstr();
    let names = if val == "(none)" { Vec::new() } else { rx!(r"\s*,\s*").split(&val, 0) };
    for name in &names {
        let bit = match lookup {
            None => name.clone(),
            Some(lookup) => match super::values::reverse_lookup(et, &name.into(), &Sv::Hash(lookup.clone())) {
                // (Note: may get non-numerical $bit values from Unknown() tags)
                Sv::Undef => match rx!(r"\[(\d+)\]").captures(name) {
                    Some(m) => m.pstr(1), // numerical bit specification
                    // don't return error string unless more than one value
                    None if names.len() > 1 => return Err(Some(pcat!["no match for '", name, "'"])),
                    None => return Err(None),
                },
                bit => bit.to_pstr(),
            },
        };
        if !is_int(&bit) {
            return Err(Some("not an integer".into()));
        }
        let bit = Sv::from(bit);
        if num::cmp(&bit, &Sv::Int(total)) != Some(Ordering::Less) {
            return Err(Some("bit number too high".into()));
        }
        let bit = bit.to_int();
        // (negative numbers count the words from the end, but only multiples of the width set a bit)
        let word = bit / width + if bit <= -width { words.len() as i64 } else { 0 };
        if let (Some(word), Ok(shift)) = (words.get_mut(word as usize), u32::try_from(bit % width)) {
            *word |= 1u64.checked_shl(shift).unwrap_or(0);
        }
    }
    let words: Vec<String> = words.iter().map(u64::to_string).collect();
    Ok(words.join(" ").into())
}
