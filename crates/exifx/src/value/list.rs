// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists of values.

use super::{Str, Value};
use super::warnings::{check_number, fail, missing_item, own, warn_undefined};
use crate::value::num;
use std::borrow::Cow;
use std::ops::{Index, IndexMut, RangeInclusive};

/// A list of values. An item that doesn't exist is undefined.
#[derive(Clone, Debug)]
pub struct Values {
    // (an undefined value is a borrowed one, which has a name for warnings)
    items: Vec<Cow<'static, Value>>,
    name: &'static str,
    /// The message if an item doesn't exist, in case this is an error.
    error: &'static str,
}

impl Default for Values {
    fn default() -> Values {
        Values { items: Vec::new(), name: "a", error: "" }
    }
}

impl Values {
    /// A list of values, whose missing ones have names already.
    pub(super) fn from_items(items: Vec<Cow<'static, Value>>) -> Values {
        Values { items, ..Values::default() }
    }

    /// A list that isn't available. It is an error to use one of its items.
    pub fn unavailable(error: &'static str) -> Values {
        Values { error, ..Values::default() }
    }

    /// Give the list another name, which is only used in warnings.
    pub fn named(self, name: &'static str) -> Values {
        let mut list = Values { items: Vec::with_capacity(self.items.len()), name, error: self.error };
        list.extend(self.items.into_iter().map(Cow::into_owned));
        list
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The item at a position, which counts from the end if it is negative.
    pub fn item(&self, i: i64) -> &Value {
        match usize::try_from(if i < 0 { i + self.len() as i64 } else { i }) {
            Ok(i) => &self[i],
            Err(_) => missing_item("", 0),
        }
    }

    /// The item at a position that is a value. `op` is the operation for warnings if this isn't a number.
    pub fn at(&self, position: &Value, op: &str) -> &Value {
        check_number(position, op);
        self.item(num::to_iv(position))
    }

    pub fn last_item(&self) -> &Value {
        self.item(-1)
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Value> + ExactSizeIterator {
        self.items.iter().map(|v| &**v)
    }

    pub fn push(&mut self, v: impl Into<Value>) {
        let v = match v.into() {
            Value::Undef => Cow::Borrowed(missing_item(self.name, self.len())),
            v => Cow::Owned(v),
        };
        self.items.push(v);
    }

    /// All items as one text.
    pub fn join(&self, separator: &str) -> Value {
        const OP: &str = "join or string";
        if let [item] = &self.items[..] {
            if let Value::Str(s) = &**item {
                return s.into();
            }
        }
        let mut out = Vec::new();
        for (i, v) in self.iter().enumerate() {
            if i > 0 {
                out.extend_from_slice(separator.as_bytes());
            }
            match v {
                Value::Str(s) => out.extend_from_slice(s),
                Value::Undef => warn_undefined(v, OP),
                v => v.append_to(&mut out),
            }
        }
        out.into()
    }

    /// Copies of all items.
    pub fn to_vec(&self) -> Vec<Value> {
        self.iter().cloned().collect()
    }

    /// The results of a function for all items.
    pub fn map<T: Into<Value>>(&self, f: impl FnMut(&Value) -> T) -> Values {
        self.iter().map(f).collect()
    }

    /// The list with some of the items changed.
    pub fn map_some(mut self, which: &[usize], mut f: impl FnMut(&Value) -> Value) -> Values {
        for &i in which {
            self[i] = f(&self[i]);
        }
        self
    }

    /// Some of the items.
    pub fn slice(&self, range: RangeInclusive<usize>) -> Values {
        Values::from_items(range.map(|i| own(&self[i])).collect())
    }

    /// The items in the opposite order.
    pub fn reversed(mut self) -> Values {
        self.items.reverse();
        self
    }

    /// The first items as an array.
    pub fn array<const N: usize>(&self) -> [Value; N] {
        std::array::from_fn(|i| self[i].clone())
    }
}

impl Index<usize> for Values {
    type Output = Value;

    fn index(&self, i: usize) -> &Value {
        match self.items.get(i) {
            Some(v) => v,
            None => {
                if !self.error.is_empty() {
                    fail(self.error);
                }
                missing_item(self.name, i)
            }
        }
    }
}

impl IndexMut<usize> for Values {
    fn index_mut(&mut self, i: usize) -> &mut Value {
        while self.items.len() <= i {
            self.push(Value::Undef);
        }
        self.items[i].to_mut()
    }
}

impl<T: Into<Value>> Extend<T> for Values {
    fn extend<I: IntoIterator<Item = T>>(&mut self, items: I) {
        items.into_iter().for_each(|v| self.push(v));
    }
}

impl<T: Into<Value>> FromIterator<T> for Values {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Values {
        let mut list = Values::default();
        list.extend(items);
        list
    }
}

impl From<Vec<Value>> for Values {
    fn from(items: Vec<Value>) -> Values {
        items.into_iter().collect()
    }
}

impl From<Values> for Value {
    fn from(list: Values) -> Value {
        Value::list(list.items.into_iter().map(Cow::into_owned).collect())
    }
}

/// What can be one of the arguments of a function that takes any number of them: a value, or a list of values.
pub trait Argument {
    /// Call a function for each value.
    fn for_each(&self, f: &mut dyn FnMut(&Value));
}

impl Argument for Value {
    fn for_each(&self, f: &mut dyn FnMut(&Value)) {
        f(self);
    }
}

impl Argument for Values {
    fn for_each(&self, f: &mut dyn FnMut(&Value)) {
        self.iter().for_each(f);
    }
}

impl Argument for [Value] {
    fn for_each(&self, f: &mut dyn FnMut(&Value)) {
        self.iter().for_each(f);
    }
}

impl<T: Argument + ?Sized> Argument for &T {
    fn for_each(&self, f: &mut dyn FnMut(&Value)) {
        (**self).for_each(f);
    }
}

macro_rules! plain_arguments {
    ($($type:ty),*) => { $(
        impl Argument for $type {
            fn for_each(&self, f: &mut dyn FnMut(&Value)) {
                f(&Value::from(self.clone()));
            }
        }
    )* };
}
plain_arguments!(i32, i64, usize, f64, Str, String);

impl Argument for str {
    fn for_each(&self, f: &mut dyn FnMut(&Value)) {
        f(&self.into());
    }
}

impl Argument for Option<Str> {
    fn for_each(&self, f: &mut dyn FnMut(&Value)) {
        f(&self.clone().into());
    }
}
