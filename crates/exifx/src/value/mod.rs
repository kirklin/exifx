// SPDX-License-Identifier: GPL-3.0-or-later
//! Values of tags, and what the formulas in the tag tables do with them.
//!
//! The value of a tag is a number, a text, some bytes or a list, and nearly every formula accepts all of them: `v / 32`
//! works with the number 64 as well as with the text "64". What isn't a number counts as the number at its start, or
//! zero, with a warning. The results and the warnings are the same as in ExifTool.
//!
//! ```
//! use exifx::value::*;
//! let v = Value::from("64");
//! assert_eq!((&v / 32).to_text(), "2");
//! assert_eq!(cat![&v * 2, " mm"].to_text(), "128 mm");
//! ```

mod functions;
mod list;
mod lookup;
pub mod num;
mod ops;
pub mod pack;
mod pattern;
pub mod scalar;
pub mod sprintf;
pub mod string;
mod text;
pub mod tr;
mod warnings;

pub use crate::{cat, list, pack, re, sprintf};
pub use functions::*;
pub use list::{Argument, Values};
pub use lookup::{Key, LookUp};
pub use num::ToSize;
pub use ops::{num_eq, num_ge, num_gt, num_le, num_lt, num_ne, text_eq, text_ge, text_gt, text_le, text_lt, text_ne};
pub use ops::{pow, Operand};
pub use pattern::{Groups, Re, Replacement};
pub use scalar::{ArrayRef, HashRef, Hv, ScalarRef, Value};
pub use sprintf::sprintf;
pub use string::Str;
pub use text::{cat, repeat, Text};
pub use warnings::{check_float, check_number, fail, has_failed, missing, missing_item, not_a_reference};
pub use warnings::{take_failure, warn, warn_undefined};
pub use Value::Undef;

/// The natural logarithms of 2 and 10.
pub use std::f64::consts::{LN_10, LN_2};
