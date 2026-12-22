// SPDX-License-Identifier: GPL-3.0-or-later
//! Regular expressions for formulas.
//!
//! These are the ones of [`crate::regex`], for values of all kinds. Groups that didn't match are missing values, so
//! there is a warning if they are used.

use super::{missing, Str, Text, Value, Values};
use super::warnings::warn_undefined;
use crate::regex::{Captures, Pattern};
use crate::value::string::Joined;
use std::borrow::Cow;
use std::ops::Index;

/// A regular expression, see [`re!`](crate::re).
pub struct Re(Pattern);

/// A regular expression, which is only compiled when it is used for the first time: `re!(r"^\d+").is_match(v)`.
#[macro_export]
macro_rules! re {
    ($pattern:expr) => {{
        static PATTERN: $crate::value::Re = $crate::value::Re::new($pattern);
        &PATTERN
    }};
}

impl Re {
    pub const fn new(pattern: &'static str) -> Re {
        Re(Pattern::new(pattern.as_bytes(), ""))
    }

    /// Does the pattern match anywhere in the text?
    pub fn is_match(&self, text: impl Text) -> bool {
        self.is_in(&text.text("pattern match (m//)"))
    }

    fn is_in(&self, text: &Str) -> bool {
        self.0.get().is_match(text)
    }

    /// The groups of the first match.
    pub fn captures(&self, text: impl Text) -> Option<Groups> {
        self.first_match(&text.text("pattern match (m//)"))
    }

    fn first_match(&self, text: &Str) -> Option<Groups> {
        self.0.get().captures(text).map(|c| Groups::new(&c))
    }

    /// The text of a group in the first match, which is undefined if there is none.
    pub fn find(&self, text: impl Text, group: usize) -> Value {
        self.captures(text).map_or(Value::Undef, |groups| groups[group].clone())
    }

    /// The texts of all groups in the first match. The list is empty if there is none.
    pub fn groups(&self, text: impl Text) -> Values {
        self.captures(text).map_or_else(Values::default, |mut groups| Values::from_items(groups.0.split_off(1)))
    }

    /// The first group of each match, or the whole match if there are no groups.
    pub fn find_all(&self, text: impl Text) -> Values {
        self.all_matches(&text.text("pattern match (m//)"))
    }

    fn all_matches(&self, text: &Str) -> Values {
        let mut found = Values::default();
        for c in self.0.get().captures_iter(text) {
            match c.len() {
                1 => found.push(c.value(0)),
                n => found.extend((1..n).map(|i| c.value(i))),
            }
        }
        found
    }

    /// The text with the first match replaced. In the new text, `$1` stands for the first group.
    pub fn replace(&self, text: impl Text + Into<Value>, new: impl Replacement) -> Value {
        self.changed(&text, new).unwrap_or_else(|| text.into())
    }

    /// The text with all matches replaced.
    pub fn replace_all(&self, text: impl Text + Into<Value>, new: impl Replacement) -> Value {
        self.replaced(&text, true, &new).unwrap_or_else(|| text.into())
    }

    /// The text with the first match replaced, or `None` if there is none.
    pub fn changed(&self, text: impl Text, new: impl Replacement) -> Option<Value> {
        self.replaced(&text, false, &new)
    }

    fn replaced(&self, text: &dyn Text, all: bool, new: &dyn Replacement) -> Option<Value> {
        const OP: &str = "substitution (s///)";
        let original = text.text(OP);
        let replacement = |c: &Captures<'_>| new.new_text(&Groups::new(c));
        let result = match all {
            true => self.0.get().replace_all(&*original, replacement),
            false => self.0.get().replace(&*original, replacement),
        }?;
        text.text(OP); // (there are two warnings if the text is missing)
        Some(result.into())
    }

    /// The parts of a text between the matches. Empty parts at the end aren't there.
    pub fn split(&self, text: impl Text) -> Values {
        self.parts(&text.text("split"), 0)
    }

    /// At most `n` parts of a text. The last one has everything that is left.
    pub fn splitn(&self, text: impl Text, n: usize) -> Values {
        self.parts(&text.text("split"), n as i64)
    }

    fn parts(&self, text: &Str, limit: i64) -> Values {
        self.0.get().split_values(text, limit).into()
    }
}

/// The texts that the groups of a pattern have matched: `c[1]` is the first group, and `c[0]` is everything.
#[derive(Clone, Default)]
pub struct Groups(Vec<Cow<'static, Value>>);

impl Groups {
    fn new(c: &Captures<'_>) -> Groups {
        const NAMES: [&str; 10] = ["$&", "$1", "$2", "$3", "$4", "$5", "$6", "$7", "$8", "$9"];
        let group = |i: usize| match c.value(i) {
            Value::Undef => Cow::Borrowed(missing(NAMES.get(i).copied().unwrap_or(""))),
            v => Cow::Owned(v),
        };
        Groups((0..c.len()).map(group).collect())
    }
}

impl Index<usize> for Groups {
    type Output = Value;

    fn index(&self, i: usize) -> &Value {
        self.0.get(i).map_or_else(|| missing(""), |v| v)
    }
}

/// What a match is replaced by: a text in which `$1` stands for a group, or a function.
pub trait Replacement {
    fn new_text(&self, groups: &Groups) -> Str;
}

impl Replacement for &str {
    fn new_text(&self, groups: &Groups) -> Str {
        self.as_bytes().new_text(groups)
    }
}

impl<const N: usize> Replacement for &[u8; N] {
    fn new_text(&self, groups: &Groups) -> Str {
        self[..].new_text(groups)
    }
}

impl Replacement for [u8] {
    fn new_text(&self, groups: &Groups) -> Str {
        let mut out = Joined::default();
        let mut rest = self;
        while let Some(at) = memchr::memchr(b'$', rest) {
            out.push_bytes(&rest[..at]);
            rest = &rest[at + 1..];
            match rest {
                [n @ b'0'..=b'9', after @ ..] => {
                    out.push(&used(&groups[usize::from(n - b'0')]));
                    rest = after;
                }
                [b'$', after @ ..] => {
                    out.push_bytes(b"$");
                    rest = after;
                }
                _ => out.push_bytes(b"$"),
            }
        }
        out.push_bytes(rest);
        out.finish()
    }
}

impl<F: Fn(&Groups) -> Value> Replacement for F {
    fn new_text(&self, groups: &Groups) -> Str {
        used(&self(groups))
    }
}

/// The text of a value, with a warning if it is missing.
fn used(v: &Value) -> Str {
    if let Value::Undef = v {
        warn_undefined(v, "substitution iterator");
    }
    v.to_str()
}
