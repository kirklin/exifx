// SPDX-License-Identifier: GPL-3.0-or-later
//! Expressions given by the user: the conditions of the `-if` option, and changes of values such as
//! `${model;tr/ /_/}`.
//!
//! ExifTool uses Perl for these. Here they are a small language with the same syntax, which has everything that is
//! useful to compare and change values: variables and lists, operators, conditions, regular expressions, and functions
//! for texts, numbers and dates. An expression can't start programs, or read or change files.

mod eval;
mod parser;

use super::ExifTool;
use crate::value::{Hv, Str, Value};
use eval::Evaluator;
use parser::{Expr, Names};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;

/// What a condition can use and change.
pub struct Scope<'a> {
    /// The value `$_`.
    pub topic: Value,
    /// The values `$info{TAG}`.
    pub info: &'a Hv,
    /// Set by `End()`: no more files are processed.
    pub end: bool,
    /// Set by `EndDir()`: no more files of the current directory are processed.
    pub end_dir: bool,
}

/// The values that belong to the tag whose value is changed by an expression.
#[derive(Default)]
pub(super) struct TagValues {
    /// The key of the tag (`$tag`).
    pub key: Str,
    /// All items of a list (`@val`).
    pub items: Vec<Value>,
}

/// The number of expressions that are kept.
const CACHE_SIZE: usize = 200;

type Cache = FxHashMap<(Str, &'static str), Result<Rc<Expr>, Str>>;

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::default();
}

/// Parse an expression, unless this was done before. `kind` stands for the names that it can use.
fn parsed(source: &Str, kind: &'static str, names: Names<'_>) -> Result<Rc<Expr>, Str> {
    CACHE.with_borrow_mut(|cache| {
        if cache.len() >= CACHE_SIZE {
            cache.clear();
        }
        let key = (source.clone(), kind);
        cache.entry(key).or_insert_with(|| parser::parse(source, names).map(Rc::new)).clone()
    })
}

impl ExifTool {
    /// The value of a condition.
    pub fn evaluate(&mut self, source: &Str, scope: &mut Scope<'_>) -> Result<Value, Str> {
        let e = parsed(source, "condition", Names::default())?;
        let mut evaluator = Evaluator::new(self, std::mem::take(&mut scope.topic));
        evaluator.info = Some(scope.info);
        let result = evaluator.run(&e);
        scope.topic = evaluator.topic;
        scope.end |= evaluator.end;
        scope.end_dir |= evaluator.end_dir;
        result
    }

    /// The result of a formula with one variable, whose name may be in any case.
    pub(crate) fn calculate(&mut self, source: &Str, name: &'static str, value: Value) -> Result<Value, Str> {
        let lower = name.to_ascii_lowercase();
        let e = parsed(source, name, Names { values: &[name, &lower], lists: &[] })?;
        let mut evaluator = Evaluator::new(self, Value::Undef);
        for name in [name, &lower] {
            evaluator.vars.insert(name.into(), value.clone());
        }
        evaluator.run(&e)
    }

    /// Apply a change to a value. The result is undefined if the value was removed. There may be an error, too.
    pub(super) fn edit_value(&mut self, source: &Str, value: Value, tag: Option<TagValues>) -> (Value, Option<Str>) {
        let names = Names { values: &["tag"], lists: &["val"] };
        let e = match tag {
            Some(_) => parsed(source, "tag", names),
            None => parsed(source, "value", Names::default()),
        };
        let e = match e {
            Ok(e) => e,
            Err(message) => return (value, Some(message)),
        };
        let mut evaluator = Evaluator::new(self, value);
        if let Some(tag) = tag {
            evaluator.vars.insert("tag".into(), tag.key.into());
            evaluator.lists.insert("val".into(), tag.items);
        }
        let error = evaluator.run(&e).err();
        (evaluator.topic, error)
    }
}
