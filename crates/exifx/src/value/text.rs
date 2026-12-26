// SPDX-License-Identifier: GPL-3.0-or-later
//! Values as texts.

use super::{Argument, Str, Value, Values};
use super::warnings::{check_float, check_number, fail, missing, not_a_reference, warn, warn_undefined};
use crate::value::string;
use crate::value::tr::Tr;
use std::borrow::Cow;

/// What can be used as a text.
pub trait Text {
    /// The bytes of the text. `op` says what it is used for if there is a warning because it is undefined.
    fn text(&self, op: &str) -> Cow<'_, Str>;
}

impl Text for Value {
    fn text(&self, op: &str) -> Cow<'_, Str> {
        match self {
            Value::Str(s) => Cow::Borrowed(s),
            Value::Undef => {
                warn_undefined(self, op);
                Cow::Owned(Str::EMPTY)
            }
            v => Cow::Owned(v.to_str()),
        }
    }
}

impl Text for Str {
    fn text(&self, _: &str) -> Cow<'_, Str> {
        Cow::Borrowed(self)
    }
}

impl Text for str {
    fn text(&self, _: &str) -> Cow<'_, Str> {
        Cow::Owned(self.into())
    }
}

impl Text for [u8] {
    fn text(&self, _: &str) -> Cow<'_, Str> {
        Cow::Owned(self.into())
    }
}

impl<const N: usize> Text for [u8; N] {
    fn text(&self, _: &str) -> Cow<'_, Str> {
        Cow::Owned(self.into())
    }
}

impl<T: Text + ?Sized> Text for &T {
    fn text(&self, op: &str) -> Cow<'_, Str> {
        (**self).text(op)
    }
}

/// Join the parts of a text: `cat![v, " mm"]`.
#[macro_export]
macro_rules! cat {
    ($($part:expr),+ $(,)?) => {
        $crate::value::cat(&[ $( &$part ),+ ])
    };
}

/// Join values, see [`cat!`]. All of them exist before the first one is used, so that is when the warnings come.
pub fn cat(parts: &[&dyn Argument]) -> Value {
    let op = if parts.len() == 1 { "string" } else { "concatenation (.) or string" };
    let mut out = Vec::with_capacity(32);
    for part in parts {
        part.for_each(&mut |v| match v {
            Value::Str(s) => out.extend_from_slice(s),
            Value::Undef => warn_undefined(v, op),
            v => v.append_to(&mut out),
        });
    }
    out.into()
}

/// `n` copies of a text.
pub fn repeat(text: impl Text, n: impl super::Operand) -> Value {
    const OP: &str = "repeat (x)";
    let n = n.with(|n| {
        check_number(n, OP);
        match n.numify() {
            Value::Num(n) if !n.is_finite() => {
                warn("Non-finite repeat count does nothing");
                0
            }
            n => n.to_int(),
        }
    });
    if n < 0 {
        warn("Negative repeat count does nothing");
    }
    let text = text.text(OP);
    match text.len().checked_mul(usize::try_from(n).unwrap_or(0)) {
        Some(size) if (size as u64) < 1 << 40 && isize::try_from(size).is_ok() => text.repeat(n.max(0) as usize).into(),
        _ => fail("Out of memory in perl:repeat"),
    }
}

impl Value {
    /// Number of bytes. An undefined value has none.
    #[expect(clippy::len_without_is_empty, reason = "a formula compares the length, or uses the value as a condition")]
    pub fn len(&self) -> usize {
        match self {
            Value::Str(s) => s.len(),
            Value::Undef => 0,
            v => v.to_str().len(),
        }
    }

    /// `n` bytes from position `start` on. A negative position counts from the end, and a negative number of bytes
    /// says how many to leave at the end. The result is undefined if the start is outside of the text.
    pub fn substr(&self, start: i64, n: i64) -> Value {
        self.text("substr").try_substr(start, Some(n)).into()
    }

    /// The text from position `start` on.
    pub fn substr_from(&self, start: i64) -> Value {
        self.text("substr").try_substr(start, None).into()
    }

    /// The first byte as a number, 0 for an empty text.
    pub fn ord(&self) -> Value {
        self.text("ord").first().copied().unwrap_or(0).into()
    }

    /// The text in lower case.
    pub fn lc(&self) -> Value {
        self.text("lc").lc().into()
    }

    /// The text in upper case.
    pub fn uc(&self) -> Value {
        self.text("uc").uc().into()
    }

    /// The text with an upper case letter at the start.
    pub fn ucfirst(&self) -> Value {
        self.text("ucfirst").ucfirst().into()
    }

    /// The bytes in the opposite order.
    pub fn reversed(&self) -> Value {
        self.text("reverse").reversed().into()
    }

    /// Does the text start with this?
    pub fn starts_with(&self, start: impl AsRef<[u8]>) -> bool {
        self.text("pattern match (m//)").starts_with(start.as_ref())
    }

    /// Does the text have this somewhere?
    pub fn contains(&self, what: impl AsRef<[u8]>) -> bool {
        string::index(&self.text("pattern match (m//)"), what.as_ref(), 0).is_some()
    }

    /// The first position from `start` on where the text has this.
    pub fn position(&self, what: impl AsRef<[u8]>, start: usize) -> Option<i64> {
        string::index(&self.text("index"), what.as_ref(), start).map(|i| i as i64)
    }

    /// Replace each character of `from` by the one at the same position of `to`, or the last one if there are fewer:
    /// `v.tr("a-z", "A-Z", "")`. With the flag "d" those without a replacement are removed, with "c" the other
    /// characters are replaced, and with "s" the same character is only put once.
    pub fn tr(&self, from: impl AsRef<[u8]>, to: impl AsRef<[u8]>, flags: &str) -> Value {
        let text = self.text("transliteration (tr///)");
        match Tr::new(&from.as_ref().into(), &to.as_ref().into(), flags) {
            Ok(tr) => tr.apply_to(&text).0.into(),
            Err(error) => fail(error),
        }
    }

    /// How many characters of the text are among these?
    pub fn count(&self, chars: impl AsRef<[u8]>) -> Value {
        let text = self.text("transliteration (tr///)");
        Tr::new(&chars.as_ref().into(), &Str::EMPTY, "").map_or(Value::Undef, |tr| tr.count(&text).into())
    }

    /// The parts of a text that are separated by white space.
    pub fn words(&self) -> Values {
        let text = self.text("split");
        text.split(|c| string::is_space(*c)).filter(|w| !w.is_empty()).map(|w| part_of(&text, w)).collect()
    }

    /// The first `N` words. If a space follows the last word, then an empty one comes after it.
    pub fn first_words<const N: usize>(&self) -> [Value; N] {
        self.words_limit(N + 1).array()
    }

    /// The same as [`words`](Self::words), but the last one of `n` parts has everything that is left.
    pub fn words_limit(&self, n: usize) -> Values {
        let text = self.text("split");
        let mut parts = Vec::new();
        let mut rest = &text[text.iter().position(|c| !string::is_space(*c)).unwrap_or(text.len())..];
        while !rest.is_empty() {
            let end = rest.iter().position(|c| string::is_space(*c)).filter(|_| parts.len() + 1 < n).unwrap_or(rest.len());
            parts.push(part_of(&text, &rest[..end]));
            let next = rest[end..].iter().position(|c| !string::is_space(*c));
            if next.is_none() && end < rest.len() {
                parts.push(Value::from(""));
            }
            rest = next.map_or(&[], |i| &rest[end + i..]);
        }
        parts.into()
    }

    /// The parts of a text between these separators. Empty ones at the end aren't there.
    pub fn split(&self, separator: &str) -> Values {
        let text = self.text("split");
        let mut parts = Vec::new();
        let mut start = 0;
        while let Some(end) = string::index(&text, separator.as_bytes(), start) {
            parts.push(text.slice(start..end));
            start = end + separator.len();
        }
        parts.push(text.slice(start..));
        while parts.last().is_some_and(|p| p.is_empty()) {
            parts.pop();
        }
        parts.into_iter().map(Value::from).collect()
    }

    /// The bytes as separate texts.
    pub fn chars(&self) -> Values {
        let text = self.text("split");
        (0..text.len()).map(|i| Value::from(text.slice(i..=i))).collect()
    }

    /// `self`, or something else if this isn't true.
    pub fn truthy_or(&self, other: impl Into<Value>) -> Value {
        if self.truthy() { self.clone() } else { other.into() }
    }

    /// `self`, or a missing value with a name for warnings: `v.or_missing("$val")`.
    pub fn or_missing(&self, name: &'static str) -> &Value {
        if self.is_undef() { missing(name) } else { self }
    }

    /// The items of a list. It is an error if this isn't one.
    pub fn items(&self) -> Values {
        match self {
            Value::Array(items) => items.borrow().iter().cloned().collect(),
            v => {
                fail(not_a_reference(v, "an ARRAY"));
                Values::default()
            }
        }
    }

    /// The data that this value refers to. It is an error if this isn't a reference.
    pub fn target(&self) -> Value {
        match self {
            Value::Ref(r) => r.borrow().clone(),
            v => fail(not_a_reference(v, "a SCALAR")),
        }
    }
}

/// A part of a text that shares its memory.
fn part_of(text: &Str, part: &[u8]) -> Value {
    let start = part.as_ptr().addr() - text.as_ptr().addr();
    text.slice(start..start + part.len()).into()
}

/// The value as a number, for functions that need a floating point number.
pub(super) fn float_for(v: &Value, op: &str) -> f64 {
    check_float(v, op);
    v.to_num()
}
