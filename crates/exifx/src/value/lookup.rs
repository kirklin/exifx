// SPDX-License-Identifier: GPL-3.0-or-later
//! Constant lists whose items are found by a number or a text.

use super::{Str, Value};
use std::borrow::Cow;

/// What an item is looked up by.
pub trait Key {
    /// The key as a whole number. A text is one only if it is written like one: "12", but not "012" or "12.0".
    fn number(&self) -> Option<i64>;
    /// The key as a text.
    fn bytes(&self) -> Cow<'_, [u8]>;
}

impl Key for i64 {
    fn number(&self) -> Option<i64> {
        Some(*self)
    }

    fn bytes(&self) -> Cow<'_, [u8]> {
        self.to_string().into_bytes().into()
    }
}

impl Key for [u8] {
    fn number(&self) -> Option<i64> {
        let digits = self.strip_prefix(b"-").unwrap_or(self);
        let is_number = match digits {
            [b'0'] => digits.len() == self.len(),
            [b'1'..=b'9', rest @ ..] => rest.iter().all(u8::is_ascii_digit),
            _ => false,
        };
        std::str::from_utf8(self).ok().filter(|_| is_number)?.parse().ok()
    }

    fn bytes(&self) -> Cow<'_, [u8]> {
        self.into()
    }
}

impl Key for str {
    fn number(&self) -> Option<i64> {
        self.as_bytes().number()
    }

    fn bytes(&self) -> Cow<'_, [u8]> {
        self.as_bytes().into()
    }
}

impl Key for Str {
    fn number(&self) -> Option<i64> {
        self[..].number()
    }

    fn bytes(&self) -> Cow<'_, [u8]> {
        self[..].into()
    }
}

impl Key for Value {
    fn number(&self) -> Option<i64> {
        match self {
            Value::Int(n) => Some(*n),
            Value::Str(s) => s.number(),
            Value::Undef => None,
            v => v.to_str().number(),
        }
    }

    fn bytes(&self) -> Cow<'_, [u8]> {
        match self {
            Value::Str(s) => s[..].into(),
            v => v.to_str().to_vec().into(),
        }
    }
}

impl<T: Key + ?Sized> Key for &T {
    fn number(&self) -> Option<i64> {
        (**self).number()
    }

    fn bytes(&self) -> Cow<'_, [u8]> {
        (**self).bytes()
    }
}

/// A list whose items are in the order of their keys, which are the first part of each item: numbers, or texts in the
/// order of their bytes.
pub trait LookUp {
    type Item;

    /// What belongs to a key.
    fn look_up(&self, key: impl Key) -> Option<Self::Item>;

    /// Is there an item with this key?
    fn has(&self, key: impl Key) -> bool {
        self.look_up(key).is_some()
    }
}

impl<T: Copy> LookUp for [(i64, T)] {
    type Item = T;

    fn look_up(&self, key: impl Key) -> Option<T> {
        let n = key.number()?;
        self.binary_search_by_key(&n, |item| item.0).ok().map(|i| self[i].1)
    }
}

impl<T: Copy> LookUp for [(&str, T)] {
    type Item = T;

    fn look_up(&self, key: impl Key) -> Option<T> {
        let key = key.bytes();
        self.binary_search_by(|item| item.0.as_bytes().cmp(&key)).ok().map(|i| self[i].1)
    }
}

/// A list of keys without anything else.
impl LookUp for [i64] {
    type Item = i64;

    fn look_up(&self, key: impl Key) -> Option<i64> {
        self.binary_search(&key.number()?).ok().map(|i| self[i])
    }
}

impl LookUp for [&'static str] {
    type Item = &'static str;

    fn look_up(&self, key: impl Key) -> Option<&'static str> {
        let key = key.bytes();
        self.binary_search_by(|item| item.as_bytes().cmp(&key)).ok().map(|i| self[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        let names = [(-1, "none"), (0, "zero"), (12, "twelve")];
        assert_eq!(names.look_up(12), Some("twelve"));
        assert_eq!(names.look_up(Value::from("12")), Some("twelve"));
        assert_eq!(names.look_up(Value::from(12.0)), Some("twelve"));
        assert_eq!(names.look_up("-1"), Some("none"));
        for other in ["012", "12.0", " 12", "-0", "", "-", "+12", "99999999999999999999"] {
            assert_eq!(names.look_up(other), None, "{other}");
        }
        assert_eq!(names.look_up(Value::Undef), None);
        assert_eq!(names.look_up(Value::from(12.5)), None);
    }

    #[test]
    fn texts() {
        let numbers = [("", 0), ("0", 1), ("AB", 2), ("a", 3)];
        assert_eq!(numbers.look_up("AB"), Some(2));
        assert_eq!(numbers.look_up(0), Some(1));
        assert_eq!(numbers.look_up(Value::Undef), Some(0));
        assert!(numbers.has(Str::from("a")) && !numbers.has("b"));
        assert!(["a", "b"].has("b") && ![1, 3].has(2));
    }
}
