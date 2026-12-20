// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the test cases that tools/testing/tables.pl has made from the tag tables, and
//! compares the results with those of ExifTool. The format of the files is described there.
//!
//! The output has these lines, with fields separated by tabs:
//!
//! - `B LINE`: a table begins at this line of the file
//! - `F KIND STAGE CONVERSION TABLE TAG STATE INPUT EXPECTED GOT`: a case with a different result
//! - `E KIND STAGE CONVERSION COUNT`: number of such cases in the table
//! - `T TABLE KIND CASES FAILED`: totals for a table

use crate::progress::{catch, Progress};
use crate::value::{dec, esc, out as out_value, unesc};
use exifx::engine::binary::set_byte_order;
use exifx::engine::dirinfo::DirInfo;
use exifx::engine::dirs::TagLookup;
use exifx::engine::raf::Raf;
use exifx::engine::table::{get_tag_table, require, Table};
use exifx::engine::tag::{same_tag, Conv, TagId, TagRef};
use exifx::engine::value::ValueType;
use exifx::perl::Hv;
use exifx::{ExifTool, PStr, Sv};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufWriter, Write};
use std::rc::Rc;

/// Members and options for a case: name and value.
type State = Rc<Vec<(String, Sv)>>;

/// The five fields of a result, and the value without print conversion if that failed.
type Fields = [String; 6];

struct Runner {
    et: ExifTool,
    /// Content of the file that conversions can read from.
    file: PStr,
    /// Data for directories.
    data: PStr,
    /// Name of the file with this data.
    data_name: String,
    table: Option<Table>,
    table_name: String,
    tag_name: String,
    /// All definitions with the current ID, and the current one.
    list: Vec<TagRef>,
    id: TagId,
    tag: Option<TagRef>,
    states: HashMap<String, (String, State)>,
    sources: HashMap<String, Option<TagRef>>,
    last: State,
    /// Number of cases and failed cases in this table, by kind.
    count: BTreeMap<char, (u64, u64)>,
    /// Number of failed cases in this table by kind, stage and conversion.
    failed: BTreeMap<(char, String, String), u64>,
    /// Number of examples printed for a stage and conversion.
    shown: HashMap<(String, String), usize>,
    show: usize,
    out: BufWriter<std::io::Stdout>,
}

/// What was different.
struct Difference {
    stage: &'static str,
    conversion: String,
    expected: String,
    got: String,
}

pub fn main(args: &[String]) {
    let mut files = Vec::new();
    let (mut from, mut skip, mut show, mut only, mut kinds) = (0, HashSet::new(), 3, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut number = || it.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        match a.as_str() {
            "--from" => from = number(),
            "--skip" => _ = skip.insert(number()),
            "--show" => show = number() as usize,
            "--only" => only = it.next().map(|s| s.to_lowercase()),
            "--kinds" => kinds = it.next().cloned(),
            _ => files.push(a.as_str()),
        }
    }
    let [path, progress_path] = files[..] else { return eprintln!("wrong number of files") };
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return eprintln!("{path}: {e}"),
    };
    let mut progress = Progress::new(progress_path, 10).expect("can't write the progress file");
    require("Image::ExifTool");
    let mut r = Runner {
        et: ExifTool::new(),
        file: PStr::EMPTY,
        data: std::fs::read(std::path::Path::new(path).with_extension("bin")).unwrap_or_default().into(),
        data_name: path.rsplit('/').next().unwrap_or(path).replace(".txt", ".bin"),
        table: None,
        table_name: String::new(),
        tag_name: String::new(),
        list: Vec::new(),
        id: TagId::new("".into()),
        tag: None,
        states: HashMap::new(),
        sources: HashMap::new(),
        last: State::default(),
        count: BTreeMap::new(),
        failed: BTreeMap::new(),
        shown: HashMap::new(),
        show,
        out: BufWriter::new(std::io::stdout()),
    };
    load_modules(path);
    let mut wanted = true;
    for (i, line) in text.lines().enumerate() {
        let number = i as u64 + 1;
        let f: Vec<&str> = line.split('\t').collect();
        match f[..] {
            ["R", data] => r.file = unesc(data),
            ["T", name] => {
                r.end_table();
                r.table_name = name.into();
                if number >= from {
                    progress.start(0);
                    r.print(&["B", &number.to_string()]);
                    let _ = r.out.flush();
                }
                r.table = catch(|| get_tag_table(name)).unwrap_or(None);
            }
            ["S", n, text] => {
                let state = match dec(text) {
                    Sv::Hash(h) => h.borrow().iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
                    _ => Vec::new(),
                };
                r.states.insert(n.into(), (text.into(), Rc::new(state)));
            }
            ["D", n, table, id, index] => {
                let index: usize = index.parse().unwrap_or(0);
                let tag = get_tag_table(table).and_then(|t| t.info_list(unesc(id)).get(index).cloned());
                r.sources.insert(n.into(), tag);
            }
            ["G", id, index, name] => {
                r.set_tag(id, index.parse().unwrap_or(0), name);
                wanted = only.as_ref().is_none_or(|o| r.matches(o));
            }
            _ if number < from || !wanted || skip.contains(&number) => {}
            [kind, ..] if kinds.as_ref().is_some_and(|k| !k.contains(kind)) => {}
            _ => {
                progress.start(number);
                r.case(&f);
            }
        }
    }
    r.end_table();
}

/// Load the modules of all files next to this one. Some of them add tags to other tables.
fn load_modules(path: &str) {
    let dir = std::path::Path::new(path).parent().map(std::fs::read_dir);
    let mut names: Vec<String> =
        dir.into_iter().flatten().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.push("Validate-1.txt".into());
    names.sort();
    for name in names.iter().filter_map(|n| n.strip_suffix("-1.txt")).filter(|n| *n != "ExifTool") {
        // (a module that doesn't exist yet causes other failures)
        let _ = catch(|| require(&format!("Image::ExifTool::{name}")));
    }
}

impl Runner {
    fn print(&mut self, fields: &[&str]) {
        let _ = writeln!(self.out, "{}", fields.join("\t"));
    }

    /// Print the totals of the table that has been processed.
    fn end_table(&mut self) {
        for ((kind, stage, conv), n) in std::mem::take(&mut self.failed) {
            self.print(&["E", &kind.to_string(), &stage, &conv, &n.to_string()]);
        }
        for (kind, (n, failed)) in std::mem::take(&mut self.count) {
            let name = self.table_name.clone();
            self.print(&["T", &name, &kind.to_string(), &n.to_string(), &failed.to_string()]);
        }
        let _ = self.out.flush();
    }

    fn set_tag(&mut self, id: &str, index: usize, name: &str) {
        self.id = TagId::new(unesc(id));
        self.list = self.table.map(|t| t.info_list(&self.id)).unwrap_or_default();
        self.tag = self.list.get(index).cloned();
        self.tag_name = name.into();
    }

    /// Does the current tag, or one of its conversions, contain a text?
    fn matches(&self, text: &str) -> bool {
        let short = self.table_name.trim_start_matches("Image::ExifTool::");
        format!("{short}::{}", self.tag_name).to_lowercase().contains(text)
            || self.tag.as_ref().is_some_and(|t| {
                [t.raw_conv(), t.value_conv(), t.print_conv(), t.value_conv_inv(), t.print_conv_inv()]
                    .iter()
                    .any(|c| describe(c.as_ref()).to_lowercase().contains(text))
            })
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
        self.et.filename = Some(PStr::EMPTY);
        set_byte_order("MM");
        for (name, v) in state.iter() {
            match name.strip_prefix('!') {
                Some("order") => _ = set_byte_order(v.to_pstr()),
                // (this option can't be changed any more, but the script for ExifTool does it)
                Some("ListSep") => self.et.options.list_sep = v.to_pstr(),
                Some(option) => _ = self.et.set_option(option, v.clone()),
                None => self.et.set(name, v.clone()),
            }
        }
        self.et.raf = Some(Raf::from_data(self.file.clone()));
    }

    fn case(&mut self, f: &[&str]) {
        let kind = f[0].chars().next().unwrap_or('?');
        let (state_text, state) = f.get(1).and_then(|s| self.states.get(*s)).cloned().unwrap_or_default();
        if let ["B", _, order, start, len, raf, ref tags @ ..] = *f {
            return self.directory((&state_text, &state), order, start, len, raf == "1", tags);
        }
        let diff = match self.tag.clone() {
            None => Some(Difference {
                stage: "definition",
                conversion: "(tag doesn't exist)".into(),
                expected: f[3..].join(" "),
                got: String::new(),
            }),
            Some(tag) => {
                let result = catch(|| match *f {
                    ["C", _, format, count, data, index] => self.condition(&state, format, count, data, index),
                    ["V", _, raw, ref exp @ ..] => {
                        let got = self.convert(&state, &tag, raw);
                        compare(&tag, exp, &got, &state)
                    }
                    ["X", _, input, ref exp @ ..] => {
                        let got = self.composite(&state, &tag, input);
                        compare(&tag, exp, &got, &state)
                    }
                    ["P", _, ty, input, ref exp @ ..] => self.inverse(&state, &tag, ty, input, exp),
                    _ => Some(Difference {
                        stage: "definition",
                        conversion: "(unknown kind of test)".into(),
                        expected: f[3..].join(" "),
                        got: String::new(),
                    }),
                });
                result.unwrap_or_else(|msg| {
                    let expected = f[3..].join(" ");
                    Some(Difference { stage: "panic", conversion: msg, expected, got: String::new() })
                })
            }
        };
        let input = match kind {
            'C' => f[2..5].join(" "),
            'P' => f[2..4].join(" "),
            _ => f[2].to_string(),
        };
        let name = self.tag_name.clone();
        self.count(kind, diff, &name, &state_text, &input);
    }

    /// Count a case, and print it if there is a difference.
    fn count(&mut self, kind: char, diff: Option<Difference>, tag: &str, state: &str, input: &str) {
        let count = self.count.entry(kind).or_default();
        count.0 += 1;
        let Some(d) = diff else { return };
        count.1 += 1;
        let conv = d.conversion.split_whitespace().collect::<Vec<_>>().join(" ");
        *self.failed.entry((kind, d.stage.into(), conv.clone())).or_default() += 1;
        let shown = self.shown.entry((d.stage.into(), conv.clone())).or_default();
        if *shown >= self.show {
            return;
        }
        *shown += 1;
        let table = self.table_name.clone();
        self.print(&["F", &kind.to_string(), d.stage, &conv, &table, tag, state, input, &d.expected, &d.got]);
    }

    /// Process a directory and compare all tags.
    fn directory(&mut self, state: (&str, &State), order: &str, start: &str, len: &str, raf: bool, tags: &[&str]) {
        let input = format!("{order}, {len} bytes at {start} of {}", self.data_name);
        let (start, len): (usize, usize) = (start.parse().unwrap_or(0), len.parse().unwrap_or(0));
        let Some(table) = self.table else {
            let (stage, conversion) = ("definition", "(table doesn't exist)".into());
            let diff = Difference { stage, conversion, expected: String::new(), got: String::new() };
            return self.count('B', Some(diff), "", state.0, &input);
        };
        let proc = table.process_proc().map_or(String::new(), |c| format!("\\&{}", c.name()));
        let data = self.data.slice(start..(start + len).min(self.data.len()));
        let found = catch(|| {
            self.begin(state.1);
            set_byte_order(order);
            let file = Raf::from_data(data.clone());
            self.et.raf = Some(file.clone());
            let mut dir = DirInfo::from_data(data);
            (dir.data_pos, dir.base) = (Some(0), Some(0));
            (dir.dir_name, dir.parent) = (Some("Test".into()), Some("Test".into()));
            dir.raf = raf.then_some(file);
            self.et.process_directory(&mut dir, table);
            self.found_tags()
        });
        let found = match found {
            Ok(f) => f,
            Err(msg) => {
                let expected = format!("{} tags", tags.len());
                let diff = Difference { stage: "panic", conversion: msg, expected, got: String::new() };
                return self.count('B', Some(diff), "", state.0, &input);
            }
        };
        // compare the values of each tag, then the order
        let expected: Vec<Vec<&str>> = tags.iter().map(|t| t.split('|').collect()).collect();
        let key = |t: &Vec<&str>| t[0].to_string();
        for exp in &expected {
            let name = key(exp);
            let diff = match found.iter().find(|(k, _, _)| *k == name) {
                None => Some(Difference {
                    stage: "missing tag",
                    conversion: proc.clone(),
                    expected: exp.get(1).unwrap_or(&"").to_string(),
                    got: String::new(),
                }),
                Some((_, tag, got)) => compare_directory(tag.as_ref(), &exp[1..], got),
            };
            self.count('B', diff, &name, state.0, &input);
        }
        for (name, tag, got) in &found {
            if !expected.iter().any(|e| e[0] == name) {
                let raw = tag.as_ref().and_then(|t| t.raw_conv());
                let conversion = if raw.is_some() { describe(raw.as_ref()) } else { proc.clone() };
                let diff = Difference { stage: "extra tag", conversion, expected: String::new(), got: got[0].clone() };
                self.count('B', Some(diff), name, state.0, &input);
            }
        }
        let known: Vec<&str> = found.iter().map(|(k, _, _)| k.as_str()).collect();
        let wanted: Vec<&str> = expected.iter().map(|e| e[0]).collect();
        let both = |list: &[&str], other: &[&str]| -> Vec<String> {
            list.iter().filter(|k| other.contains(k)).map(|k| k.to_string()).collect()
        };
        let (a, b) = (both(&wanted, &known), both(&known, &wanted));
        if a != b {
            let i = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
            let part = |l: &[String]| l[i.min(l.len())..].iter().take(5).cloned().collect::<Vec<_>>().join(" ");
            let diff = Difference { stage: "order", conversion: proc, expected: part(&a), got: part(&b) };
            self.count('B', Some(diff), "", state.0, &input);
        }
    }

    /// All tags in the order they were found, with their three values and groups.
    fn found_tags(&mut self) -> Vec<(String, Option<TagRef>, [String; 5])> {
        let mut keys: Vec<PStr> = self.et.value.keys().cloned().collect();
        let is_warning = |k: &PStr| k.starts_with(b"Warning") || k.starts_with(b"Error");
        let place = |et: &ExifTool, k: &PStr| et.file_order.get(k).copied().unwrap_or(0.0);
        keys.sort_by(|a, b| place(&self.et, a).total_cmp(&place(&self.et, b)));
        let mut out = Vec::new();
        for key in keys.iter().filter(|k| !is_warning(k)) {
            let raw = self.et.value.get(key).map_or("-".into(), out_value);
            let both = self.et.get_value(key, Some(ValueType::Both));
            let get = |i: usize| both.at(i).defined().map_or("-".into(), |v| out_value(&v));
            let mut value = String::new();
            if both.is_undef() {
                value = out_value(&self.et.get_value(key, Some(ValueType::ValueConv)));
            }
            let extra = self.et.tag_extra.get(key);
            let groups = [0, 1, 3].map(|f| Some(format!("G{f}={}", esc(extra?.group(f)?))));
            let tag = self.et.tag_info.get(key).cloned();
            out.push((esc(key), tag, [raw, get(0), get(1), join(groups.into_iter().flatten()), value]));
        }
        // (conversions may add warnings)
        let mut keys: Vec<PStr> = self.et.value.keys().filter(|k| is_warning(k)).cloned().collect();
        keys.sort_by(|a, b| place(&self.et, a).total_cmp(&place(&self.et, b)));
        for key in keys {
            let raw = self.et.value.get(&key).map_or("-".into(), out_value);
            out.push((esc(&key), None, [raw.clone(), raw.clone(), raw, "-".into(), String::new()]));
        }
        out
    }

    /// Which definition is used for a value?
    fn condition(&mut self, state: &State, format: &str, count: &str, data: &str, index: &str) -> Option<Difference> {
        self.begin(state);
        let val = (data != "-").then(|| Sv::Str(unesc(data)));
        let format = (format != "-").then(|| PStr::from(format));
        let found = match self.table {
            Some(t) => self.et.find_tag_info(t, &self.id, val.as_ref(), format.as_ref(), count.parse().ok()),
            None => TagLookup::None,
        };
        let got = match found {
            TagLookup::Found(tag) => {
                self.list.iter().position(|t| same_tag(t, &tag)).map_or("*".into(), |i| i.to_string())
            }
            TagLookup::NeedValue => "?".into(),
            TagLookup::None => "-".into(),
        };
        if got == index {
            return None;
        }
        // the condition of the one that should have been used, or of the wrong one
        let src = |i: &str| -> Option<String> {
            Some(self.list.get(i.parse::<usize>().ok()?)?.condition()?.src.to_string())
        };
        let conversion = src(index).or_else(|| src(&got)).unwrap_or_else(|| "(no condition)".into());
        Some(Difference { stage: "Condition", conversion, expected: index.into(), got })
    }

    fn convert(&mut self, state: &State, tag: &TagRef, raw: &str) -> Fields {
        self.begin(state);
        let key = self.et.found_tag(tag, dec(raw));
        self.result(key, state, &[])
    }

    /// Convert a printed value (type "PrintConv") or an unprinted one to the raw value. The
    /// results are this value, the error message, and the warnings.
    fn inverse(
        &mut self,
        state: &State,
        tag: &TagRef,
        ty: &str,
        input: &str,
        expected: &[&str],
    ) -> Option<Difference> {
        self.begin(state);
        let printed = ty == "PrintConv";
        let ty = if printed { ValueType::PrintConv } else { ValueType::ValueConv };
        let (raw, err) = self.et.conv_inv(dec(input), tag, &tag.name(), &"Grp".into(), Some(ty), None);
        let mut others: Vec<(&PStr, &Sv)> = self.et.value.iter().collect();
        others.sort_by_key(|(k, _)| *k);
        let others = others.into_iter().map(|(k, v)| format!("{}={}", esc(k), out_value(v)));
        let got = [out_value(&raw), out_value(&err.map_or(Sv::Undef, Sv::Str)), join(others)];
        let i = (0..got.len()).find(|&i| expected.get(i).is_none_or(|e| *e != got[i]))?;
        let print_conv = || tag.print_conv_inv().or_else(|| tag.print_conv()).or_else(|| tag.table()?.print_conv());
        let value_conv = || tag.value_conv_inv().or_else(|| tag.value_conv());
        let conversion = match printed.then(print_conv).flatten() {
            Some(c) if value_conv().is_none() => describe(Some(&c)),
            Some(c) => format!("{}, then {}", describe(Some(&c)), describe(value_conv().as_ref())),
            None => describe(value_conv().as_ref()),
        };
        let stage = ["inverse", "inverse error", "inverse warning"][i];
        Some(Difference { stage, conversion, expected: expected.get(i..)?.join(" "), got: got[i..].join(" ") })
    }

    fn composite(&mut self, state: &State, tag: &TagRef, input: &str) -> Fields {
        self.begin(state);
        let mut values: Vec<(PStr, PStr, Sv)> = Vec::new();
        if let Sv::Hash(h) = dec(input) {
            values.extend(h.borrow().iter().map(|(i, v)| (i.clone(), v.at(0).to_pstr(), v.at(1))));
        }
        values.sort_by_key(|(i, _, _)| i.parse_index());
        let mut order: Vec<(i64, PStr)> = Vec::new();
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
                keys.insert(index.clone(), Sv::Str(key.clone()));
            }
        }
        // (ExifTool stops at the first number that isn't used)
        let used = [tag.require(), tag.desire(), tag.inhibit()];
        let is_used = |i: usize| used.iter().flatten().any(|l| l.iter().any(|(n, _)| *n == i));
        let end = (0..).find(|&i| !is_used(i)).unwrap_or(0);
        for (i, name) in tag.desire().iter().flat_map(|d| d.iter()).filter(|(i, _)| *i < end) {
            let index = PStr::from(i.to_string());
            if !keys.contains_key(&index) {
                let name = name.to_string();
                let name = name.rsplit(':').next().unwrap_or("");
                keys.insert(index, Sv::Str(format!("{name} (0)").into()));
            }
        }
        // (the key of a source changes if it has the same name as the Composite tag)
        let keys = Rc::new(RefCell::new(keys));
        for (index, key) in keys.borrow().iter() {
            self.et.comp_keys.entry(key.to_pstr()).or_default().push((keys.clone(), index.clone()));
        }
        let key = self.et.found_tag(tag, Sv::Hash(keys.clone()));
        let known: Vec<PStr> = keys.borrow().values().map(Sv::to_pstr).collect();
        self.result(key, state, &known)
    }

    /// Get all results of a conversion.
    fn result(&mut self, key: Option<PStr>, state: &State, known: &[PStr]) -> Fields {
        let mut f: Fields = ["-", "-", "-", "", "", ""].map(String::from);
        let mut others: Vec<String> = Vec::new();
        if let Some(key) = &key {
            f[0] = self.et.value.get(key).map_or("-".into(), out_value);
            let both = self.et.get_value(key, Some(ValueType::Both));
            let get = |i: usize| both.at(i).defined().map_or("-".into(), |v| out_value(&v));
            (f[1], f[2]) = (get(0), get(1));
            if both.is_undef() {
                f[5] = out_value(&self.et.get_value(key, Some(ValueType::ValueConv)));
            }
            for family in [0, 1, 3, 5, 6] {
                let extra = self.et.tag_extra.get(key);
                if let Some(g) = extra.and_then(|e| e.group(family)) {
                    others.push(format!("*G{family}=s{}", esc(g)));
                }
            }
        }
        let is_known = |k: &PStr| Some(k) == key.as_ref() || known.contains(k);
        let mut found: Vec<(&PStr, &Sv)> = self.et.value.iter().filter(|(k, _)| !is_known(k)).collect();
        found.sort_by_key(|(k, _)| *k);
        let found = found.into_iter().map(|(k, v)| format!("{}={}", esc(k), out_value(v)));
        f[3] = join(found.chain(others));
        let mut members: Vec<(&PStr, &Sv)> = self.et.members.iter().collect();
        members.sort_by_key(|(k, _)| *k);
        let changed = members.into_iter().filter_map(|(k, v)| {
            let new = out_value(v);
            let old = state.iter().find(|(n, _)| *k == n.as_str()).map(|(_, v)| out_value(v));
            let initial = matches!(&k[..], b"Make" | b"Model" | b"CameraType" | b"FileType") && new == "s";
            let same = old.map_or(initial, |o| o == new);
            (!same && k.iter().any(u8::is_ascii_lowercase)).then(|| format!("{k}={new}"))
        });
        let is_member = |n: &str| !n.starts_with('!') && n.bytes().any(|b| b.is_ascii_lowercase());
        let is_gone = |n: &&String| is_member(n) && !self.et.members.contains_key(n.as_bytes());
        let gone = state.iter().map(|(n, _)| n).filter(is_gone).map(|n| format!("{n}=u"));
        let mut changed: Vec<String> = changed.chain(gone).collect();
        changed.sort_unstable();
        f[4] = join(changed.into_iter());
        f
    }
}

trait ParseIndex {
    fn parse_index(&self) -> usize;
}

impl ParseIndex for PStr {
    fn parse_index(&self) -> usize {
        self.to_text().parse().unwrap_or(usize::MAX)
    }
}

fn join(items: impl Iterator<Item = String>) -> String {
    let s = items.collect::<Vec<_>>().join(",");
    if s.is_empty() { "-".into() } else { s }
}

/// Compare the values of a tag in a directory.
fn compare_directory(tag: Option<&TagRef>, expected: &[&str], got: &[String; 5]) -> Option<Difference> {
    let mut exp: Vec<&str> = expected.to_vec();
    exp.resize(4, "-");
    for i in 1..3 {
        if exp[i] == "=" {
            exp[i] = exp[i - 1];
        }
    }
    let i = (0..4).find(|&i| exp[i] != got[i])?;
    let print_conv = |t: &TagRef| t.print_conv().or_else(|| t.table()?.print_conv());
    let (stage, conv) = match i {
        0 => ("value", tag.and_then(|t| t.raw_conv())),
        1 if got[4] == exp[1] => ("PrintConv", tag.and_then(print_conv)),
        1 => ("ValueConv", tag.and_then(|t| t.value_conv())),
        2 => ("PrintConv", tag.and_then(print_conv)),
        _ => ("groups", None),
    };
    let format = || {
        let f = tag.and_then(|t| t.format().or_else(|| t.table()?.format()));
        f.map_or("(default format)".into(), |f| format!("format {f}"))
    };
    let conversion = if i == 0 && conv.is_none() { format() } else { describe(conv.as_ref()) };
    Some(Difference { stage, conversion, expected: exp[i].into(), got: got[i].clone() })
}

/// Find the first difference between the fields of two results.
fn compare(tag: &TagRef, expected: &[&str], got: &Fields, state: &State) -> Option<Difference> {
    let mut exp: Vec<&str> = expected.to_vec();
    exp.resize(5, "-");
    // "=" means that a value is the same as before
    for i in 1..3 {
        if exp[i] == "=" {
            exp[i] = exp[i - 1];
        }
    }
    // (members that are undefined or empty lists don't exist in exifx, and ExifTool doesn't show deleted ones)
    let is_known = |name: &str| state.iter().any(|(n, _)| n == name);
    let was_set = |m: &&str| m.strip_suffix("=u").is_none_or(is_known) && !m.ends_with("={}");
    let members = join(exp[4].split(',').filter(was_set).map(String::from));
    let is_deleted = |m: &&str| m.ends_with("=u") && !members.split(',').any(|e| e == *m);
    let got_members = join(got[4].split(',').filter(|m| !is_deleted(m) && !m.ends_with("={}")).map(String::from));
    exp[4] = &members;
    let is_same = |i: usize| match i {
        3 if tag.is_composite() => sort_warnings(exp[3]) == sort_warnings(&got[3]),
        4 => *exp[4] == got_members,
        i => exp[i] == got[i],
    };
    let i = (0..5).find(|&i| !is_same(i))?;
    let print_conv = || tag.print_conv().or_else(|| tag.table()?.print_conv());
    let (stage, conv) = match i {
        0 => ("RawConv", tag.raw_conv()),
        // (GetValue returns nothing if the second conversion fails)
        1 if got[5] == exp[1] => ("PrintConv", print_conv()),
        1 => ("ValueConv", tag.value_conv()),
        2 => ("PrintConv", print_conv()),
        // the text of a warning says where it comes from
        3 if [exp[3], &got[3]].iter().any(|s| s.contains("PrintConv ")) => ("PrintConv", print_conv()),
        3 if [exp[3], &got[3]].iter().any(|s| s.contains("ValueConv ")) => ("ValueConv", tag.value_conv()),
        3 => ("other tags", tag.raw_conv().or_else(|| tag.value_conv()).or_else(print_conv)),
        _ => ("members", tag.raw_conv().or_else(|| tag.value_conv()).or_else(print_conv)),
    };
    Some(Difference { stage, conversion: describe(conv.as_ref()), expected: exp[i].into(), got: got[i].clone() })
}

/// The other tags of a Composite tag with their warnings in alphabetical order: ExifTool converts
/// the values that it needs in random order.
fn sort_warnings(tags: &str) -> Vec<&str> {
    let text = |tag| if str::starts_with(tag, "Warning") { tag.split_once('=').map_or(tag, |(_, v)| v) } else { tag };
    let mut list: Vec<&str> = tags.split(',').map(text).collect();
    list.sort_unstable();
    list
}

/// Name for a conversion in the report.
fn describe(conv: Option<&Conv>) -> String {
    match conv {
        None => "(none)".into(),
        Some(Conv::Expr(e)) => e.src.to_string(),
        Some(Conv::Code(c)) if c.name().is_empty() => "(anonymous subroutine)".into(),
        Some(Conv::Code(c)) => format!("\\&{}", c.name()),
        Some(Conv::Hash(h)) => {
            let h = h.borrow();
            let special = ["BITMASK", "OTHER"].into_iter().filter(|k| h.contains_key(k.as_bytes()));
            format!("{{lookup{}}}", special.map(|k| format!(" with {k}")).collect::<String>())
        }
        Some(Conv::List(l)) => {
            let items: Vec<String> = l.iter().map(|c| describe(c.as_ref())).collect();
            format!("[{}]", items.join("; "))
        }
    }
}
