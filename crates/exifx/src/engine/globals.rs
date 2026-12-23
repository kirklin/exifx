// SPDX-License-Identifier: GPL-3.0-or-later
//! State that is shared by all ExifTool objects and lives as long as the process (here: the thread).
//!
//! Keep borrows short: take what is needed out of [`with`] before calling anything that may use the globals again.

use super::table::Table;
use super::tag::{TagId, TagRef};
use crate::value::{HashRef, Str, Value};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;

#[derive(Default)]
pub struct Globals {
    /// Tables that have been used, by the address of their constant definition.
    pub tables: FxHashMap<usize, Table>,
    /// The same tables by their names, if they were found by their name.
    pub named: FxHashMap<&'static str, Table>,
    /// The tables in the order in which they were loaded.
    pub table_order: Vec<Table>,
    /// Structures that have been used, by the address of their constant definition.
    pub struct_tables: FxHashMap<usize, Table>,
    /// Modules loaded so far.
    pub loaded: FxHashSet<Box<str>>,
    /// IDs in the table of all composite tags for each original tag ID.
    pub composite_id: FxHashMap<TagId, Vec<TagId>>,
    /// Temporary tags are kept in this list if the flag is set.
    pub purge_flag: i64,
    pub purge_tags: Vec<TagRef>,
    /// Options needed by functions that have no object.
    pub keep_utc_time: Value,
    pub system_time_res: i64,
    /// Other descriptions of file types, by file extension.
    pub file_descriptions: FxHashMap<Str, &'static str>,
    /// Default value of the `UserParam` option, which all objects share.
    pub user_param: HashRef,
    /// See [`Table::none`].
    pub no_table: Option<Table>,
}

thread_local! {
    static GLOBALS: RefCell<Globals> = RefCell::default();
    /// The last warning of a conversion.
    static WARNING: RefCell<Option<Str>> = const { RefCell::new(None) };
}

/// Access the global state.
pub fn with<R>(f: impl FnOnce(&mut Globals) -> R) -> R {
    GLOBALS.with(|g| f(&mut g.borrow_mut()))
}

/// Remember a warning of a conversion, or forget the last one.
pub fn set_warning(msg: Option<Str>) {
    WARNING.set(msg);
}

/// The last warning of a conversion.
pub fn get_warning() -> Option<Str> {
    WARNING.with_borrow(Option::clone)
}

/// A warning without " at FILE line N." and trailing space. Uses the last warning of a conversion if none is given.
pub fn clean_warning(msg: Option<&[u8]>) -> Option<Str> {
    let s = match msg {
        Some(m) => Str::from(m),
        None => get_warning()?,
    };
    let end = s.windows(4).position(|w| w == b" at ").unwrap_or(s.len());
    let space = |b: &u8| matches!(b, b' ' | b'\t'..=b'\r');
    let len = s[..end].iter().rposition(|b| !space(b)).map_or(0, |i| i + 1);
    Some(s.slice(..len))
}
