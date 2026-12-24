// SPDX-License-Identifier: GPL-3.0-or-later
//! Converts values of all tags in all tag tables, and compares the results with those of ExifTool, which were recorded.
//!
//! The environment variable `EXIFX_TEST` selects the tags whose name contains this text, such as
//! "Canon::ShotInfo::AutoISO". With `EXIFX_TEST_SAVE`, a file `formulas.txt` with the new results is written into this
//! directory.
//!
//! # Format of `tests/formulas.z`
//!
//! The file is compressed. It begins with the length of the text (8 bytes, little endian). The text has lines with
//! fields that are separated by tabs. After it, there is binary data for the tests of type `B`. The text form of values
//! is described in `common/value.rs`.
//!
//! - the first line: contents of the file that is being read
//! - `F NAME`: the following tests don't depend on those before
//! - `T TABLE`: the tag table for the following tests
//! - `S NUMBER VALUES`: what is known about the file, and the options, whose names begin with `!`
//! - `D NUMBER TABLE ID INDEX`: a tag that is used by a Composite tag
//! - `G ID INDEX NAME`: the tag for the following tests. There may be several definitions with the same ID
//! - `C STATE FORMAT COUNT DATA INDEX`: which definition is used for this data (`-`: none, `?`: the value is needed)?
//! - `V STATE VALUE RESULT...`: a value is found. The results are: the raw value, the value for `-n`, the printed value,
//!   other tags (or groups of this tag), and what is known about the file after this. `=` is the same as the one before
//! - `X STATE VALUES RESULT...`: a Composite tag, with the values of the tags that it uses
//! - `P STATE TYPE VALUE RESULT...`: a value is written. The results are: the raw value, the error, and the warnings
//! - `B STATE ORDER START SIZE FILE TAG|RESULT|...`: this part of the binary data is read as a directory

mod common;

use common::value::{dec, esc, out, unesc};
use common::{is_wanted, parallel, report, tests_dir};
use exifx::codec::zlib::{inflate, Wrap};
use exifx::engine::binary::set_byte_order;
use exifx::engine::dirinfo::DirInfo;
use exifx::engine::dirs::TagLookup;
use exifx::engine::modules::require;
use exifx::engine::raf::Raf;
use exifx::engine::table::{get_tag_table, Table};
use exifx::engine::tag::{same_tag, TagId, TagRef};
use exifx::engine::value::ValueType;
use exifx::value::Hv;
use exifx::{ExifTool, Str, Value};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::rc::Rc;

/// Does the system know the time zone "America/Toronto" of the recorded results? Windows has other names for them.
const HAS_TIME_ZONES: bool = !cfg!(windows);

/// What is known about the file, and options.
type State = Rc<Vec<(String, Value)>>;

struct Runner<'a> {
    et: ExifTool,
    /// Contents of the file that conversions can read from
    file: Str,
    /// Data for directories
    data: &'a Str,
    table: Option<Table>,
    table_name: String,
    tag_name: String,
    /// All definitions with the current ID, and the current one
    list: Vec<TagRef>,
    id: TagId,
    tag: Option<TagRef>,
    states: HashMap<String, State>,
    sources: HashMap<String, Option<TagRef>>,
    last: State,
}

#[test]
fn formulas() {
    // SAFETY: there are no other threads yet
    unsafe { std::env::set_var("TZ", if HAS_TIME_ZONES { "America/Toronto" } else { "UTC" }) };
    let all = inflate(&fs::read(tests_dir().join("formulas.z")).unwrap(), Wrap::Zlib).unwrap();
    let size = u64::from_le_bytes(all[..8].try_into().unwrap()) as usize;
    let text = std::str::from_utf8(&all[8..8 + size]).unwrap();
    let data = &all[8 + size..];
    let mut parts = text.split("\nF\t");
    let file = unesc(parts.next().unwrap());
    let parts: Vec<&str> = parts.collect();
    // (some modules add tags to tables of others)
    let mut modules: BTreeSet<&str> = parts.iter().filter_map(|p| p.split('-').next()).collect();
    modules.extend(["QuickTimeStream", "Validate"]);
    modules.remove("ExifTool");
    let file: Vec<u8> = file.to_vec();
    let results = parallel(parts.len(), |i| {
        modules.iter().for_each(|m| require(m));
        run(parts[i], &file.clone().into(), &data.into())
    });
    if let Some(dir) = std::env::var_os("EXIFX_TEST_SAVE") {
        let text = text.lines().next().unwrap().to_string() + &results.iter().map(|r| r.2.trim_end_matches('\n')).collect::<String>() + "\n";
        fs::write(Path::new(&dir).join("formulas.txt"), text).unwrap();
    }
    let count = results.iter().map(|r| r.1).sum();
    let failures: Vec<String> = results.into_iter().flat_map(|r| r.0).collect();
    report(&failures, count);
}

/// Do the results depend on the names of users and groups in this system? They were recorded on macOS, where for example
/// the group 0 is "wheel", but it is "root" on Linux.
fn depends_on_system(name: &str) -> bool {
    !cfg!(target_os = "macos") && matches!(name, "Extra::FileUserID" | "Extra::FileGroupID")
}

/// Do these recorded results depend on the time zone? They have the difference to UTC, or seconds since 1970.
fn depends_on_time_zone(state: Option<&State>, results: &[&str]) -> bool {
    let zones = ["-05:00", "-04:00", "-05:18", "-0500", "-0400", "-0517"];
    results.iter().any(|r| zones.iter().any(|z| r.contains(z)))
        || state.is_some_and(|s| s.iter().any(|(name, v)| name == "!DateFormat" && out(v) == "s%s"))
}

/// Run a part of the tests: descriptions of the failures, the number of tests, and the text with the new results.
fn run(part: &str, file: &Str, data: &Str) -> (Vec<String>, usize, String) {
    let mut r = Runner {
        et: ExifTool::new(),
        file: file.clone(),
        data,
        table: None,
        table_name: String::new(),
        tag_name: String::new(),
        list: Vec::new(),
        id: TagId::new("".into()),
        tag: None,
        states: HashMap::new(),
        sources: HashMap::new(),
        last: State::default(),
    };
    let (mut failures, mut count, mut text) = (Vec::new(), 0, String::from("\nF\t"));
    for line in part.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        // the number of fields that describe the test
        let inputs = match f[0] {
            "C" => 5,
            "V" | "X" => 3,
            "P" => 4,
            "B" => 6,
            _ => {
                r.prepare(&f);
                let _ = writeln!(text, "{line}");
                continue;
            }
        };
        let name = if f[0] == "B" { r.table_name.clone() } else { r.full_name() };
        if !is_wanted(&name) || depends_on_system(&name) {
            continue;
        }
        if !HAS_TIME_ZONES && depends_on_time_zone(r.states.get(f[1]), &f[inputs..]) {
            continue;
        }
        count += 1;
        let result = catch_unwind(AssertUnwindSafe(|| r.result(&f[..inputs])));
        let mut result = result.unwrap_or_else(|_| vec!["(panic)".into()]);
        if matches!(f[0], "V" | "X") {
            shorten(&mut result);
        }
        let fields = f[..inputs].iter().copied().chain(result.iter().map(String::as_str));
        let _ = writeln!(text, "{}", fields.collect::<Vec<_>>().join("\t"));
        if result != f[inputs..] {
            let state = r.states.get(f[1]).map_or(String::new(), |s| {
                s.iter().map(|(n, v)| format!(" {n}={}", out(v))).collect()
            });
            let mut message = format!("{name} {} with{state}: {}", f[0], f[2..inputs].join(" "));
            for i in 0..result.len().max(f.len() - inputs) {
                let (old, new) = (f.get(inputs + i).unwrap_or(&""), result.get(i).map_or("", String::as_str));
                if *old != new {
                    let _ = write!(message, "\n  - {old}\n  + {new}");
                }
            }
            failures.push(message);
        }
    }
    (failures, count, text)
}

fn find_table(name: &str) -> Option<Table> {
    get_tag_table(name.strip_prefix("Image::ExifTool::").unwrap_or(name))
}

impl Runner<'_> {
    /// Remember what is needed for the following tests.
    fn prepare(&mut self, f: &[&str]) {
        match *f {
            ["T", name] => {
                self.table = find_table(name);
                self.table_name = name.trim_start_matches("Image::ExifTool::").into();
                self.tag_name.clear();
            }
            ["S", number, text] => {
                let state = match dec(text) {
                    Value::Hash(h) => h.borrow().iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
                    _ => Vec::new(),
                };
                self.states.insert(number.into(), Rc::new(state));
            }
            ["D", number, table, id, index] => {
                let index: usize = index.parse().unwrap();
                let tag = find_table(table).and_then(|t| t.info_list(unesc(id)).get(index).cloned());
                self.sources.insert(number.into(), tag);
            }
            ["G", id, index, name] => {
                self.id = TagId::new(unesc(id));
                self.list = self.table.map(|t| t.info_list(&self.id)).unwrap_or_default();
                self.tag = self.list.get(index.parse::<usize>().unwrap()).cloned();
                self.tag_name = name.into();
            }
            _ => {}
        }
    }

    fn full_name(&self) -> String {
        format!("{}::{}", self.table_name, self.tag_name)
    }

    fn result(&mut self, f: &[&str]) -> Vec<String> {
        let state = self.states.get(f[1]).cloned().unwrap_or_default();
        self.begin(&state);
        if let ["B", _, order, start, size, file] = *f {
            return self.directory(order, start.parse().unwrap(), size.parse().unwrap(), file == "1");
        }
        let Some(tag) = self.tag.clone() else { return vec!["(tag doesn't exist)".into()] };
        match *f {
            ["C", _, format, count, data] => vec![self.condition(format, count, data)],
            ["V", _, raw] => {
                let key = self.et.found_tag(&tag, dec(raw));
                self.values(key, &state, &[])
            }
            ["X", _, input] => self.composite(&state, &tag, input),
            ["P", _, ty, input] => self.inverse(&tag, ty, input),
            _ => Vec::new(),
        }
    }

    /// Prepare the ExifTool object.
    fn begin(&mut self, state: &State) {
        let last = std::mem::replace(&mut self.last, state.clone());
        for (name, _) in last.iter().filter(|(n, _)| !n.starts_with('!')) {
            self.et.delete(name);
        }
        if last.iter().any(|(n, _)| n.starts_with('!')) {
            self.et.clear_options();
        }
        self.et.init();
        // (always defined while a file is read. An empty type would be undefined here)
        self.et.file_type = " ".into();
        self.et.filename = Some(Str::EMPTY);
        set_byte_order("MM");
        for (name, v) in state.iter() {
            match name.strip_prefix('!') {
                Some("order") => _ = set_byte_order(v.to_str()),
                Some("ListSep") => self.et.options.list_sep = v.to_str(),
                Some(option) => _ = self.et.set_option(option, v.clone()),
                None => self.et.set(name, v.clone()),
            }
        }
        self.et.raf = Some(Raf::from_data(self.file.clone()));
    }

    /// Which definition is used for a value?
    fn condition(&mut self, format: &str, count: &str, data: &str) -> String {
        let val = (data != "-").then(|| Value::Str(unesc(data)));
        let format = (format != "-").then(|| Str::from(format));
        let table = self.table.unwrap();
        match self.et.find_tag_info(table, &self.id, val.as_ref(), format.as_ref(), count.parse().ok()) {
            TagLookup::Found(tag) => {
                self.list.iter().position(|t| same_tag(t, &tag)).map_or("*".into(), |i| i.to_string())
            }
            TagLookup::NeedValue => "?".into(),
            TagLookup::None => "-".into(),
        }
    }

    /// Convert a printed value (type "PrintConv") or an unprinted one to the raw value.
    fn inverse(&mut self, tag: &TagRef, ty: &str, input: &str) -> Vec<String> {
        let ty = if ty == "PrintConv" { ValueType::PrintConv } else { ValueType::ValueConv };
        let (raw, err) = self.et.conv_inv(dec(input), tag, &tag.name(), &"Grp".into(), Some(ty), None);
        let mut others: Vec<(&Str, &Value)> = self.et.value.iter().collect();
        others.sort_by_key(|(k, _)| *k);
        let others = others.into_iter().map(|(k, v)| format!("{}={}", esc(k), out(v)));
        vec![out(&raw), out(&err.map_or(Value::Undef, Value::Str)), join(others)]
    }

    fn composite(&mut self, state: &State, tag: &TagRef, input: &str) -> Vec<String> {
        let mut values: Vec<(usize, Str, Value)> = Vec::new();
        if let Value::Hash(h) = dec(input) {
            values.extend(h.borrow().iter().map(|(i, v)| (index(i), v.at(0).to_str(), v.at(1))));
        }
        values.sort_by_key(|(i, _, _)| *i);
        let mut order: Vec<(i64, usize)> = Vec::new();
        for (index, source, raw) in values {
            let Some(src) = self.sources.get(&source.to_string()).cloned().flatten() else { continue };
            if self.et.found_tag(&src, raw).is_some() {
                order.push((self.et.num_found, index));
            }
        }
        // the keys change when another tag with the same name is found
        let mut keys = Hv::new();
        for (key, place) in &self.et.file_order {
            if let Some((_, index)) = order.iter().find(|(o, _)| *o as f64 == *place) {
                keys.insert(index.to_string().into(), Value::Str(key.clone()));
            }
        }
        // (ExifTool stops at the first number that isn't used)
        let used = [tag.require(), tag.desire(), tag.inhibit()];
        let is_used = |i: usize| used.iter().flatten().any(|l| l.iter().any(|(n, _)| *n == i));
        let end = (0..).find(|&i| !is_used(i)).unwrap_or(0);
        for (i, name) in tag.desire().iter().flat_map(|d| d.iter()).filter(|(i, _)| *i < end) {
            let index = Str::from(i.to_string());
            if !keys.contains_key(&index) {
                let name = name.to_string();
                let name = name.rsplit(':').next().unwrap_or("");
                keys.insert(index, Value::Str(format!("{name} (0)").into()));
            }
        }
        // (the key of a source changes if it has the same name as the Composite tag)
        let keys = Rc::new(RefCell::new(keys));
        for (index, key) in keys.borrow().iter() {
            self.et.comp_keys.entry(key.to_str()).or_default().push((keys.clone(), index.clone()));
        }
        let key = self.et.found_tag(tag, Value::Hash(keys.clone()));
        let known: Vec<Str> = keys.borrow().values().map(Value::to_str).collect();
        self.values(key, state, &known)
    }

    /// All results after a tag was found: its values, other tags except for the known ones, and what has changed.
    fn values(&mut self, key: Option<Str>, state: &State, known: &[Str]) -> Vec<String> {
        let mut f: Vec<String> = vec!["-".into(); 3];
        let mut others: Vec<String> = Vec::new();
        if let Some(key) = &key {
            f[0] = self.et.value.get(key).map_or("-".into(), out);
            let both = self.et.get_value(key, Some(ValueType::Both));
            for i in 0..2 {
                f[i + 1] = both.at(i).defined().map_or("-".into(), |v| out(&v));
            }
            for family in [0, 1, 3, 5, 6] {
                let extra = self.et.tag_extra.get(key);
                if let Some(g) = extra.and_then(|e| e.group(family)) {
                    others.push(format!("*G{family}=s{}", esc(g)));
                }
            }
        }
        let is_known = |k: &Str| Some(k) == key.as_ref() || known.contains(k);
        let mut found: Vec<(&Str, &Value)> = self.et.value.iter().filter(|(k, _)| !is_known(k)).collect();
        found.sort_by_key(|(k, _)| *k);
        f.push(join(found.into_iter().map(|(k, v)| format!("{}={}", esc(k), out(v))).chain(others)));
        let mut members: Vec<(&Str, &Value)> = self.et.members.iter().collect();
        members.sort_by_key(|(k, _)| *k);
        let changed = members.into_iter().filter_map(|(k, v)| {
            let new = out(v);
            let old = state.iter().find(|(n, _)| *k == n.as_str()).map(|(_, v)| out(v));
            let initial = matches!(&k[..], b"Make" | b"Model" | b"CameraType" | b"FileType") && new == "s";
            let same = old.map_or(initial, |o| o == new);
            (!same && k.iter().any(u8::is_ascii_lowercase)).then(|| format!("{k}={new}"))
        });
        let is_member = |n: &str| !n.starts_with('!') && n.bytes().any(|b| b.is_ascii_lowercase());
        let is_gone = |n: &&String| is_member(n) && !self.et.members.contains_key(n.as_bytes());
        let gone = state.iter().map(|(n, _)| n).filter(is_gone).map(|n| format!("{n}=u"));
        let mut changed: Vec<String> = changed.chain(gone).collect();
        changed.sort_unstable();
        f.push(join(changed.into_iter()));
        f
    }

    /// Process a directory: all tags in the order they were found, with their three values and groups.
    fn directory(&mut self, order: &str, start: usize, size: usize, is_file: bool) -> Vec<String> {
        set_byte_order(order);
        let data = self.data.slice(start..start + size);
        let file = Raf::from_data(data.clone());
        self.et.raf = Some(file.clone());
        let mut dir = DirInfo::from_data(data);
        (dir.data_pos, dir.base) = (Some(0), Some(0));
        (dir.dir_name, dir.parent) = (Some("Test".into()), Some("Test".into()));
        dir.raf = is_file.then_some(file);
        self.et.process_directory(&mut dir, self.table.unwrap());

        let is_warning = |k: &Str| k.starts_with(b"Warning") || k.starts_with(b"Error");
        let mut keys = self.keys();
        keys.retain(|k| !is_warning(k));
        let mut results = Vec::new();
        for key in keys {
            let mut list = vec![self.et.value.get(&key).map_or("-".into(), out)];
            let both = self.et.get_value(&key, Some(ValueType::Both));
            list.extend([0, 1].map(|i| both.at(i).defined().map_or("-".into(), |v| out(&v))));
            shorten(&mut list);
            let extra = self.et.tag_extra.get(&key);
            let groups = [0, 1, 3].map(|f| Some(format!("G{f}={}", esc(extra?.group(f)?))));
            results.push(format!("{}|{}|{}", esc(&key), list.join("|"), join(groups.into_iter().flatten())));
        }
        // (conversions may add warnings)
        for key in self.keys().iter().filter(|k| is_warning(k)) {
            results.push(format!("{}|{}", esc(key), self.et.value.get(key).map_or("-".into(), out)));
        }
        results
    }

    /// The keys of all tags in the order they were found.
    fn keys(&self) -> Vec<Str> {
        let mut keys: Vec<Str> = self.et.value.keys().cloned().collect();
        let place = |k: &Str| self.et.file_order.get(k).copied().unwrap_or(0.0);
        keys.sort_by(|a, b| place(a).total_cmp(&place(b)));
        keys
    }
}

/// Write "=" for a value that is the same as the one before: the second and the third result may be.
fn shorten(results: &mut [String]) {
    for i in (1..results.len().min(3)).rev() {
        if results[i] == results[i - 1] {
            results[i] = "=".into();
        }
    }
}

fn index(text: &Str) -> usize {
    text.to_text().parse().unwrap()
}

fn join(items: impl Iterator<Item = String>) -> String {
    let s = items.collect::<Vec<_>>().join(",");
    if s.is_empty() { "-".into() } else { s }
}
