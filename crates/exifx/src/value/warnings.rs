// SPDX-License-Identifier: GPL-3.0-or-later
//! Warnings and errors of formulas.

use super::{Str, Value};
use crate::value::num;
use rustc_hash::FxHashMap;
use std::borrow::Cow;
use std::cell::RefCell;

/// Values of a list after this one have no name in warnings.
const LAST_NAMED: usize = 1000;

/// The values that stand for missing ones. An operator recognizes them by their address, so that a warning can say
/// which value is missing: "Use of uninitialized value $val[1] in addition (+)".
#[derive(Default)]
struct Missing {
    values: FxHashMap<(&'static str, usize), &'static Value>,
    names: FxHashMap<usize, (&'static str, usize)>,
}

thread_local! {
    static MISSING: RefCell<Missing> = RefCell::default();
    static FAILURE: RefCell<Option<Str>> = const { RefCell::new(None) };
}

/// The undefined value of a variable with this name, such as "$val".
pub fn missing(name: &'static str) -> &'static Value {
    missing_item(name, usize::MAX)
}

/// The undefined value at a position of the list with this name.
pub fn missing_item(name: &'static str, index: usize) -> &'static Value {
    static NO_NAME: &str = "";
    let key = if name.is_empty() || (LAST_NAMED + 1..usize::MAX).contains(&index) { (NO_NAME, 0) } else { (name, index) };
    MISSING.with_borrow_mut(|m| {
        *m.values.entry(key).or_insert_with(|| {
            // (there are only a few names, so this memory is never needed for anything else)
            let v: &'static Value = Box::leak(Box::new(Value::Undef));
            m.names.insert(std::ptr::from_ref(v).addr(), key);
            v
        })
    })
}

/// A copy of a value. An undefined one keeps its name.
pub(super) fn own(v: &Value) -> Cow<'static, Value> {
    if v.is_defined() {
        return Cow::Owned(v.clone());
    }
    let key = MISSING.with_borrow(|m| m.names.get(&std::ptr::from_ref(v).addr()).copied()).unwrap_or(("", 0));
    Cow::Borrowed(missing_item(key.0, key.1))
}

/// The name of a missing value, or "" if it isn't known.
fn name_of(v: &Value) -> String {
    match MISSING.with_borrow(|m| m.names.get(&std::ptr::from_ref(v).addr()).copied()) {
        None | Some(("", _)) => String::new(),
        Some((name, usize::MAX)) => name.into(),
        Some((name, i)) => match name.strip_suffix("{}") {
            Some(name) => format!("${name}{{\"{i}\"}}"),
            None => format!("${name}[{i}]"),
        },
    }
}

/// Give a warning, unless the formula has failed already.
pub fn warn(message: impl Into<Str>) {
    if !has_failed() {
        crate::warnings::warn(message);
    }
}

/// Stop a formula because of an error. Its result isn't used then, whatever the rest of the formula does.
pub fn fail(message: impl Into<Str>) -> Value {
    FAILURE.with_borrow_mut(|f| {
        f.get_or_insert_with(|| message.into());
    });
    Value::Undef
}

/// The error for a value that should refer to something else, such as "an ARRAY", but doesn't.
pub fn not_a_reference(v: &Value, what: &str) -> Str {
    match v {
        Value::Undef => format!("Can't use an undefined value as {what} reference").into(),
        v if v.is_ref() => format!("Not {what} reference").into(),
        v => {
            let text = v.to_str();
            let (text, dots) = if text.len() > 32 { (text.slice(..32), "...") } else { (text, "") };
            crate::strcat!["Can't use string (\"", text, "\"", dots, ") as ", what, " ref while \"strict refs\" in use"]
        }
    }
}

/// The error of the formula that has just been used.
pub fn take_failure() -> Option<Str> {
    FAILURE.take()
}

/// Has the current formula failed?
pub fn has_failed() -> bool {
    FAILURE.with_borrow(Option::is_some)
}

/// The warning for the use of an undefined value. `op` is what it was used for: "addition (+)".
#[cold]
pub fn warn_undefined(v: &Value, op: &str) {
    if !has_failed() {
        num::warn_undef_var(&name_of(v), op);
    }
}

/// Warn if a value isn't a number. There is only one warning for a text, however often it is used.
#[inline]
pub fn check_number(v: &Value, op: &str) {
    if !matches!(v, Value::Int(_) | Value::Num(_)) {
        check_other(v, op);
    }
}

fn check_other(v: &Value, op: &str) {
    match v {
        Value::Undef => warn_undefined(v, op),
        Value::Str(s) if !num::looks_like_number(s) && !has_failed() => num::warn_not_a_number(s, op),
        _ => {}
    }
}

/// The same for a function that needs a floating point number, which doesn't mind if something follows "inf" or "nan".
pub fn check_float(v: &Value, op: &str) {
    if !matches!(v, Value::Str(s) if num::looks_like_float(s)) {
        check_number(v, op);
    }
}
