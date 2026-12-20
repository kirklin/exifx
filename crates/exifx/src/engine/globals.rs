// SPDX-License-Identifier: GPL-3.0-or-later
//! State that ExifTool keeps in package variables: it is shared by all ExifTool
//! objects and lives as long as the process (here: the thread).
//!
//! Keep borrows short: take what is needed out of [`with`] before calling
//! anything that may use the globals again.

use super::tag::{GroupsRef, SubDir, TagId, TagRef};
use super::table::Table;
use crate::data::Node;
use crate::perl::symtab::{self, Glob};
use crate::perl::{wide, HashRef, PStr, Sv};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
pub struct Globals {
    /// `%allTables`: tables returned by `GetTagTable`.
    pub tables: FxHashMap<PStr, Table>,
    /// The same tables by their names without "Image::ExifTool::", for [`super::table::table`].
    pub short_names: FxHashMap<PStr, Table>,
    /// `@tableOrder`: names in the order the tables were loaded.
    pub table_order: Vec<PStr>,
    /// Tables that haven't been through `GetTagTable`.
    /// Lists of definitions that Perl code has got from tables.
    pub shared_lists: Vec<super::table::SharedList>,
    pub raw_tables: FxHashMap<PStr, Table>,
    /// The composite tags of each module of a configuration file when they were added last time.
    pub user_composites: FxHashMap<PStr, Vec<Sv>>,
    pub struct_tables: FxHashMap<Node, Table>,
    /// Structures defined by Perl code, with the hash that each one was made from.
    pub user_structs: Vec<(HashRef, Table)>,
    pub shared_groups: FxHashMap<Node, GroupsRef>,
    pub shared_sub_dirs: FxHashMap<Node, Rc<SubDir>>,
    /// Modules loaded so far, by file name ("Canon.pm").
    pub loaded: FxHashSet<String>,
    /// `%compositeID`: IDs in the Composite table for each original tag ID.
    pub composite_id: FxHashMap<TagId, Vec<TagId>>,
    /// `$purgeFlag` and `@purgeTags`
    pub purge_flag: i64,
    pub purge_tags: Vec<TagRef>,
    /// `%static_vars`: options needed by functions that have no object.
    pub keep_utc_time: Sv,
    pub system_time_res: i64,
    /// `$static_vars{OverrideFileDescription}`: descriptions by file extension.
    pub file_descriptions: FxHashMap<PStr, &'static str>,
    /// `%Image::ExifTool::UserDefined`: table name => tag definitions.
    pub user_defined: Option<HashRef>,
    /// `%Image::ExifTool::UserDefined::FileTypes`
    pub user_types: Option<Rc<super::filetype::UserTypes>>,
    /// `@Image::ExifTool::pluginTags`: names of tables with writable tags that aren't in the
    /// lookup of `TagLookup.pm`, each with the name of the table that the tags were added to.
    pub plugin_tags: Vec<(PStr, PStr)>,
    /// Default value of the `UserParam` option, which all objects share.
    pub user_param: HashRef,
    /// `%Image::ExifTool::UserDefined::Options`
    pub user_options: Option<HashRef>,
    /// `$$compTable{VARS}{LOADED_USERDEFINED}`
    pub loaded_user_composite: bool,
    /// Shortcut tags, once they are loaded.
    pub shortcuts: Option<Rc<super::shortcuts::Shortcuts>>,
    /// See [`Table::none`].
    pub no_table: Option<Table>,
}

thread_local! {
    static GLOBALS: RefCell<Globals> = RefCell::default();
    /// `$Image::ExifTool::evalWarning`, which may also be set by the code of a tag table.
    static EVAL_WARNING: Rc<Glob> = symtab::glob(b"Image::ExifTool::evalWarning");
}

/// Access the global state.
pub fn with<R>(f: impl FnOnce(&mut Globals) -> R) -> R {
    GLOBALS.with(|g| f(&mut g.borrow_mut()))
}

/// `SetWarning`: remember a warning issued while evaluating an expression.
pub fn set_warning(msg: Option<PStr>) {
    EVAL_WARNING.with(|w| w.set(msg));
}

/// `GetWarning`
pub fn get_warning() -> Option<PStr> {
    EVAL_WARNING.with(|w| w.get()).defined().map(|v| v.to_pstr())
}

/// `CleanWarning`: a warning without " at FILE line N." and trailing space. Uses
/// the saved evaluation warning if none is given.
pub fn clean_warning(msg: Option<&[u8]>) -> Option<PStr> {
    let s = match msg {
        Some(m) => PStr::from(m),
        None => get_warning()?,
    };
    let end = s.windows(4).position(|w| w == b" at ").unwrap_or(s.len());
    let space = |b: &u8| matches!(b, b' ' | b'\t'..=b'\r');
    let len = s[..end].iter().rposition(|b| !space(b)).map_or(0, |i| i + 1);
    Some(if wide::is_wide(&s) { wide::mark(s.slice(..len)) } else { s.slice(..len) })
}
