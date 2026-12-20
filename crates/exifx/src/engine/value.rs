// SPDX-License-Identifier: GPL-3.0-or-later
//! Converting raw values: `GetValue` and the evaluation of conversions.

use super::tag::{Conv, Expr, TagRef};
use super::{globals, Escape, ExifTool};
use crate::perl::eval::{self, Vars};
use crate::perl::{CodeRef, PStr, Sv};

/// Which form of a value [`ExifTool::get_value`] returns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ValueType {
    PrintConv,
    ValueConv,
    /// List of the ValueConv and PrintConv values.
    Both,
    Raw,
    /// Original binary value (requires the `SaveBin` option).
    Bin,
    /// Fractions of rational values.
    Rational,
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
        let prog = eval::compile_cached(src)?;
        crate::perl::catch_warnings(|| eval::run(self, &prog, vars))
    }

    /// Evaluate an expression that gives an offset (0 if there is an error).
    pub fn eval_int(&mut self, e: &Expr, vars: &mut Vars) -> i64 {
        self.eval_expr(e, vars).map_or(0, |v| v.to_int())
    }

    /// `&$conv($val, $self)`: call a conversion function.
    pub fn call_conv(&mut self, c: &CodeRef, val: Sv) -> Result<Sv, PStr> {
        globals::set_warning(None);
        crate::perl::catch_warnings(|| self.call_code(c, &mut [val, Sv::Et]))
    }

    /// `$self->GetValue($tag, $type)`: value of a tag by its key, or by name with
    /// optional groups. The default type depends on the `PrintConv` option.
    ///
    /// @perl Image::ExifTool::GetValue
    pub fn get_value(&mut self, tag: impl Into<PStr>, ty: Option<ValueType>) -> Sv {
        let _ = (tag.into(), ty);
        Sv::Undef // TODO(port)
    }

    /// Same as [`ExifTool::get_value`] in list context: all items of a list.
    pub fn get_values(&mut self, tag: impl Into<PStr>, ty: Option<ValueType>) -> Vec<Sv> {
        match self.get_value(tag, ty) {
            Sv::Undef => Vec::new(),
            Sv::Array(a) => a.borrow().clone(),
            v => vec![v],
        }
    }

    /// Convert a value given a definition, for the fields of structures
    /// (`$self->GetValue($tagInfo, $type, $rawValue)`).
    pub fn convert_value(&mut self, tag: &TagRef, ty: ValueType, raw: Sv) -> Sv {
        let _ = (tag, ty);
        raw // TODO(port)
    }

    /// Apply the `Filter` option to a value. False if the filter returned undef.
    ///
    /// @perl Image::ExifTool::Filter
    pub fn filter(&mut self, filter: &Sv, val: &mut Sv) -> bool {
        let _ = (filter, val);
        true // TODO(port)
    }
}

/// `DoEscape`: escape all strings in a value.
///
/// @perl Image::ExifTool::DoEscape
pub fn do_escape(val: &mut Sv, how: Escape) {
    let _ = (val, how); // TODO(port)
}

/// Apply an escape function to a string.
pub fn escape(s: &PStr, how: Escape) -> PStr {
    match how {
        Escape::Xml => crate::formats::xmp::escape_xml(s),
        Escape::Html => crate::formats::html::escape_html(s),
    }
}

/// Is this a lookup, list or code conversion that must be applied even if the value
/// is binary?
pub fn is_simple(conv: &Conv) -> bool {
    matches!(conv, Conv::Expr(_))
}
