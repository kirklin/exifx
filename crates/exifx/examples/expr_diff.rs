// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare the results of all expressions and conversion functions in the tag tables with those
//! of Perl.
//!
//!     tools/expr_cases.pl $EXIFTOOL_DIR > /tmp/cases.txt
//!     cargo run --release --example expr_diff -- /tmp/cases.txt
//!
//! Options:
//!
//!     -l COUNT    show at most this number of differences for each expression (default 2)
//!     -o TEXT     only expressions or places that contain the text
//!     -m          only list functions that are missing, and how often they are needed
//!     -w          compare warnings that come from ExifTool's functions too
//!     -q          only show the summary

use exifx::engine::table::{self, Entry};
use exifx::perl::eval::{self, Program, Vars};
use exifx::perl::sv::Hv;
use exifx::perl::{catch_warnings, collect_warnings, CodeRef, PStr, Sv};
use exifx::ExifTool;
use std::collections::BTreeMap;
use std::rc::Rc;

// ---- values ----------------------------------------------------------------------------------

/// Bytes of an encoded string.
fn unescape(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = s.as_bytes();
    while let Some((&c, r)) = rest.split_first() {
        rest = r;
        let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16)).unwrap_or(0) as u8;
        if c == b'%' {
            out.push(hex(rest.first()) << 4 | hex(rest.get(1)));
            rest = rest.get(2..).unwrap_or_default();
        } else {
            out.push(c);
        }
    }
    out
}

fn escape(s: &[u8]) -> String {
    let mut out = String::new();
    for &c in s {
        match c {
            b'%' | b',' | b'(' | b')' | b'|' | 0..=0x1f | 0x7f.. => out.push_str(&format!("%{c:02x}")),
            c => out.push(c as char),
        }
    }
    out
}

/// Items of a list in parentheses.
fn split_items(s: &str) -> Vec<&str> {
    let (mut list, mut depth, mut start) = (Vec::new(), 0, 0);
    for (i, c) in s.bytes().enumerate() {
        match c {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b',' if depth == 0 => {
                list.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if !s.is_empty() {
        list.push(&s[start..]);
    }
    list
}

fn decode(s: &str) -> Sv {
    let (kind, rest) = s.split_at(s.len().min(1));
    let inner = || rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')).unwrap_or("");
    match kind {
        "s" => Sv::from(unescape(rest)),
        "i" => rest.parse::<i64>().map_or_else(|_| Sv::from(rest), Sv::Int),
        "n" => Sv::Num(rest.parse().unwrap_or(0.0)),
        "r" => Sv::new_ref(decode(inner())),
        "a" => Sv::list(split_items(inner()).into_iter().map(decode).collect()),
        "h" => {
            let mut h = Hv::new();
            for pair in split_items(inner()).chunks(2) {
                h.insert(unescape(pair[0]).into(), pair.get(1).map_or(Sv::Undef, |v| decode(v)));
            }
            Sv::hash(h)
        }
        _ => Sv::Undef,
    }
}

/// Same as `encode` of the Perl program.
fn encode(v: &Sv, depth: usize) -> String {
    match v {
        Sv::Undef => "u".into(),
        Sv::Int(_) | Sv::Uint(_) | Sv::Num(_) | Sv::Str(_) | Sv::Glob(_) => format!("s{}", escape(&v.to_pstr())),
        _ if depth > 5 => "...".into(),
        Sv::Ref(r) => format!("r({})", encode(&r.borrow(), depth + 1)),
        Sv::Array(a) => {
            let items: Vec<String> = a.borrow().iter().map(|v| encode(v, depth + 1)).collect();
            format!("a({})", items.join(","))
        }
        Sv::Hash(h) => {
            let h = h.borrow();
            let mut keys: Vec<&PStr> = h.keys().collect();
            keys.sort();
            let items: Vec<String> = keys.iter().map(|k| format!("{},{}", escape(k), encode(&h[*k], depth + 1))).collect();
            format!("h({})", items.join(","))
        }
        Sv::Code(_) => "c".into(),
        Sv::Tag(t) => format!("t({})", t.name()),
        Sv::Table(_) => "t(table)".into(),
        v => format!("o({})", v.ref_type()),
    }
}

/// Replace what is different each time: numbers of strings that are evaluated, addresses, and
/// where the message was issued in ExifTool.
fn message(s: &[u8]) -> String {
    let s = replace(s, br" at (?:\S+/)?([^/\s]+?\.p[ml]) line \d+", b" at $1");
    let s = replace(&s, br"\(eval \d+\)", b"(eval)");
    let s = replace(&s, br"\(\@INC contains: [^)]*\)", b"(@INC)");
    escape(&replace(&s, br"0x[0-9a-f]{6,}", b"0xADDR"))
}

fn replace(s: &[u8], re: &'static [u8], with: &[u8]) -> Vec<u8> {
    let Ok(re) = exifx::perl::regex::Regex::cached(re, "") else { return s.to_vec() };
    let mut out = Vec::new();
    let mut last = 0;
    for m in re.captures_iter(s) {
        out.extend_from_slice(&s[last..m.start()]);
        let group = m.get(1).unwrap_or_default().to_vec();
        out.extend_from_slice(&with.iter().copied().take_while(|c| *c != b'$').collect::<Vec<u8>>());
        if with.contains(&b'$') {
            out.extend_from_slice(&group);
        }
        last = m.end();
    }
    out.extend_from_slice(&s[last..]);
    out
}

// ---- cases -----------------------------------------------------------------------------------

/// What is tested.
enum Subject {
    Expr(Result<Rc<Program>, PStr>),
    Func(CodeRef),
    Missing(String),
}

#[derive(Default)]
struct Item<'a> {
    kind: &'a str,
    title: String,
    places: &'a str,
    members: Vec<&'a str>,
    cases: Vec<Case<'a>>,
}

#[derive(Default)]
struct Case<'a> {
    setup: &'a str,
    args: &'a str,
    result: &'a str,
    warnings: Vec<&'a str>,
    state: Option<&'a str>,
}

/// Find a function by its place in the tables.
fn find_function(place: &str) -> Option<Sv> {
    let mut parts = place.split('|');
    let table = table::get_tag_table(format!("Image::ExifTool::{}", parts.next()?))?;
    let id = unescape(parts.next()?);
    let index: usize = parts.next()?.parse().ok()?;
    let attr = parts.next()?;
    let mut v = if id.is_empty() {
        table.get(attr)
    } else {
        match table.entry(PStr::from(id))? {
            Entry::One(t) => t.get(attr),
            Entry::List(l) => l.get(index)?.get(attr),
        }
    };
    for key in parts {
        v = match key.parse() {
            Ok(i) if v.is_array() => v.at(i),
            _ => v.get(key),
        };
    }
    v.defined()
}

fn state_of(et: &mut ExifTool, members: &[&str]) -> String {
    let mut run = |code: &str| {
        let prog = eval::compile_cached(&code.into());
        prog.and_then(|p| eval::run_list(et, &p, &mut Vars::new())).unwrap_or_default()
    };
    let mut state = Vec::new();
    for m in members {
        if let [v] = &run(&format!("exists $$self{{{m}}} ? $$self{{{m}}} : ()"))[..] {
            state.push(format!("{m}={}", encode(v, 0)));
        }
    }
    for pair in run("map { $_, $$self{VALUE}{$_} } sort keys %{$$self{VALUE}}").chunks(2) {
        let [k, v] = pair else { continue };
        if !matches!(&k.to_pstr()[..], b"FileModifyDate" | b"Now") {
            state.push(format!("VALUE {k}={}", encode(v, 0)));
        }
    }
    state.push(format!("ORDER={}", run("GetByteOrder()").first().cloned().unwrap_or_default()));
    state.join(" ")
}

/// Result of a case in exifx, in the same format.
struct Outcome {
    result: String,
    warnings: Vec<String>,
    state: Option<String>,
}

fn run_case(item: &Item, subject: &Subject, names: &[&'static str], case: &Case) -> Outcome {
    exifx::perl::time::set_tz("America/New_York");
    let mut et = ExifTool::new();
    let mut vars = Vars::new();
    let setup = PStr::from(unescape(case.setup));
    let start = PStr::from([b"$$self{FILENAME} = ''; SetByteOrder('MM'); ", &setup[..]].concat());
    let r = eval::compile_cached(&start).and_then(|p| eval::run(&mut et, &p, &mut vars));
    if let Err(e) = r {
        return Outcome { result: format!("SETUP {}", e.to_text()), warnings: Vec::new(), state: None };
    }
    let before = state_of(&mut et, &item.members);
    let mut args: Vec<Sv> = case.args.split('|').map(decode).collect();
    let mut old: Vec<String> = args.iter().map(|v| encode(v, 0)).collect();
    let (result, warnings) = collect_warnings(|| match subject {
        Subject::Missing(_) => Ok(Sv::Undef),
        Subject::Func(code) => {
            let mut a = vec![args[0].clone()];
            if item.kind == "other" {
                a.extend([args.last().cloned().unwrap_or_default(), Sv::hash(Hv::new())]);
            } else {
                a.push(Sv::Et);
            }
            et.call_code(code, &mut a)
        }
        Subject::Expr(Err(e)) => Err(e.clone()),
        Subject::Expr(Ok(prog)) => {
            let mut vars = Vars::new();
            vars.set("_", "");
            for (name, v) in names.iter().zip(&args) {
                match (name.split_at(1), v) {
                    (("@", n), Sv::Array(a)) => vars.set_list(n, a.borrow().clone()),
                    (("%", n), Sv::Array(a)) => {
                        let mut h = Hv::new();
                        for (i, v) in a.borrow().iter().enumerate() {
                            h.insert(i.to_string().into(), v.clone());
                        }
                        vars.set_hash(n, h);
                    }
                    ((_, n), v) => vars.set(n, v.clone()),
                }
            }
            match item.kind {
                "composite" => {
                    let first = args[0].at(0);
                    vars.set("val", first);
                }
                "raw" => vars.set_list("grps", Vec::new()),
                "start" => vars.set("valuePtr", args[0].clone()),
                "offset" => vars.set("et", Sv::Et),
                "also" => vars.set_hash("opts", Default::default()),
                "validate" => {
                    vars.set("val", args[0].clone());
                    vars.set("dirData", Sv::new_ref(args[0].clone()));
                    let mut h = Hv::new();
                    h.insert("DataPt".into(), Sv::new_ref(args[0].clone()));
                    h.insert("DirStart".into(), args[1].clone());
                    h.insert("DirLen".into(), args[2].clone());
                    vars.set_hash("subdirInfo", h);
                }
                _ => {}
            }
            let r = catch_errors(|| eval::run(&mut et, prog, &mut vars));
            // changed variables
            let changes: &[usize] = match item.kind {
                "conv" => &[0],
                "raw" => &[3],
                "hook" => &[0, 1],
                _ => &[],
            };
            for &i in changes {
                args[i] = vars.get(&names[i][1..]);
            }
            if item.kind == "raw" {
                old.push("a()".into());
                args.push(Sv::list(vars.list("grps").to_vec()));
            }
            r
        }
    });
    let result = match result {
        Ok(v) => {
            format!("={}", encode(&v, 0))
        }
        Err(e) => format!("!{}", message(&e)),
    };
    let mut state = state_of(&mut et, &item.members);
    let new: Vec<String> = args.iter().map(|v| encode(v, 0)).collect();
    let changed = new != old;
    let state = (changed || state != before).then(|| {
        if changed {
            state.push_str(&format!(" ARGS={}", new.join("|")));
        }
        state
    });
    Outcome { result, warnings: warnings.iter().map(|w| message(w)).collect(), state }
}

/// Are these results the same? Errors in ExifTool's own functions have no position in exifx.
fn same_result(got: &str, want: &str) -> bool {
    let text = |s: &str| s[..s.rfind(" at ").unwrap_or(s.len())].trim_end_matches("%0a").to_string();
    got == want || want.starts_with('!') && !want.contains("%28eval%29") && text(got) == text(want)
}

/// Members without those that are undefined: exifx doesn't distinguish them from missing ones.
fn defined_members(state: Option<&str>) -> Option<String> {
    let known = |s: &&str| !s.ends_with("=u") && !s.starts_with("ORDER=");
    state.map(|s| s.split(' ').filter(known).collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty())
}

/// (a panic is a bug that shouldn't hide the others)
fn catch_errors(f: impl FnOnce() -> Result<Sv, PStr>) -> Result<Sv, PStr> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("PANIC".into()))
}

/// Name of the function if the error says that it doesn't exist.
fn missing_function(result: &str) -> Option<String> {
    let text = String::from_utf8_lossy(&unescape(result)).into_owned();
    let find = |start: &str, end: &str| {
        let rest = &text[text.find(start)? + start.len()..];
        Some(rest[..rest.find(end)?].to_string())
    };
    let clean = |s: String| s.trim_start_matches('&').trim_start_matches("Image::ExifTool::").to_string();
    find("Undefined subroutine ", " called")
        .or_else(|| find("Can't locate object method \"", "\"").map(|m| format!("->{m}")))
        .map(clean)
        .or_else(|| find("Can't call ", " from an expression"))
}

fn parse(text: &str) -> (BTreeMap<&str, Vec<&'static str>>, Vec<Item<'_>>) {
    let mut kinds: BTreeMap<&str, Vec<&'static str>> = BTreeMap::new();
    let mut items: Vec<Item> = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let field = |i: usize| fields.get(i).copied().unwrap_or("");
        let item = items.last_mut();
        match field(0) {
            "k" => {
                let names = fields[2..].iter().map(|n| &*Box::leak(n.to_string().into_boxed_str())).collect();
                kinds.insert(field(1), names);
            }
            "x" => {
                let title = String::from_utf8_lossy(&unescape(field(2))).into_owned();
                items.push(Item { kind: field(1), title, places: field(3), ..Item::default() });
            }
            "f" => items.push(Item { kind: field(1), title: String::new(), places: field(2), ..Item::default() }),
            "m" => {
                if let Some(i) = item {
                    i.members = fields[1..].to_vec();
                }
            }
            "c" => {
                if let Some(i) = item {
                    i.cases.push(Case { setup: field(1), args: field(2), result: field(3), ..Case::default() });
                }
            }
            kind @ ("w" | "s") => {
                if let Some(c) = item.and_then(|i| i.cases.last_mut()) {
                    if kind == "w" { c.warnings = fields[1..].to_vec() } else { c.state = Some(field(1)) }
                }
            }
            _ => {}
        }
    }
    (kinds, items)
}

fn main() {
    let (mut file, mut limit, mut only, mut missing_only, mut all_warnings, mut quiet) =
        (None, 2, None, false, false, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match &a[..] {
            "-l" => limit = args.next().and_then(|n| n.parse().ok()).unwrap_or(limit),
            "-o" => only = args.next(),
            "-m" => missing_only = true,
            "-w" => all_warnings = true,
            "-q" => quiet = true,
            _ => file = Some(a),
        }
    }
    let Some(file) = file else {
        eprintln!("Usage: expr_diff FILE [-l COUNT] [-o TEXT] [-m] [-w] [-q]");
        return;
    };
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{file}: {e}");
            return;
        }
    };
    std::panic::set_hook(Box::new(|p| eprintln!("PANIC at {:?}", p.location().map(|l| l.to_string()))));
    let (kinds, items) = parse(&text);
    // (Composite tags are only known when the module that defines them is loaded)
    exifx::engine::lists::load_all_tables();
    let (mut same, mut different, mut skipped, mut good, mut bad) = (0, 0, 0, 0, 0);
    let mut missing: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for item in &items {
        if only.as_ref().is_some_and(|t| !item.title.contains(t) && !item.places.contains(t)) {
            continue;
        }
        let subject = if !item.title.is_empty() {
            Subject::Expr(eval::compile(item.title.as_bytes()))
        } else {
            match find_function(item.places) {
                Some(Sv::Code(CodeRef::Missing(n))) => Subject::Missing(n.to_text().into_owned()),
                Some(Sv::Code(c)) => Subject::Func(c),
                _ => Subject::Missing(format!("(not found: {})", item.places)),
            }
        };
        let names = kinds.get(item.kind).map_or(&[][..], |n| n);
        let (mut shown, mut differences, mut skips) = (0, 0, 0);
        let mut needs: Vec<String> = Vec::new();
        for case in &item.cases {
            if let Subject::Missing(n) = &subject {
                skips += 1;
                needs.push(n.trim_start_matches("Image::ExifTool::").into());
                continue;
            }
            let got = catch_warnings(|| run_case(item, &subject, names, case));
            let same_value = same_result(&got.result, case.result);
            if !same_value {
                // (an error may be caught by the expression, and be seen in a warning)
                let texts = std::iter::once(&got.result).chain(&got.warnings);
                if let Some(n) = texts.filter_map(|t| missing_function(t)).next() {
                    skips += 1;
                    needs.push(n);
                    continue;
                }
            }
            let of_expr = |w: &&str| all_warnings || w.contains("%28eval%29");
            // (arguments like those of substr are evaluated by the function that uses them)
            let in_function = |w: &&str| {
                let text = w.split(" at ").next().unwrap_or("");
                text.starts_with("substr outside") && case.warnings.iter().any(|o| !of_expr(o) && o.starts_with(text))
            };
            let want: Vec<&str> = case.warnings.iter().copied().filter(of_expr).collect();
            let warnings: Vec<&str> =
                got.warnings.iter().map(|w| &w[..]).filter(of_expr).filter(|w| !in_function(w)).collect();
            let state = got.state.as_deref();
            let same_state = state == case.state || defined_members(state) == defined_members(case.state);
            let ok = [same_value, want == warnings, same_state];
            if ok == [true; 3] {
                same += 1;
                continue;
            }
            differences += 1;
            if missing_only || quiet || shown >= limit {
                continue;
            }
            let show = |s: &str| {
                let s = s.replace("%0a", "\\n").replace("%28", "(").replace("%29", ")").replace("%2c", ",");
                if s.len() > 700 { format!("{}...", s.chars().take(700).collect::<String>()) } else { s }
            };
            if shown == 0 {
                println!("\n==== {} {}\n{}", item.kind, item.places, item.title);
            }
            shown += 1;
            println!("  -- {}    {}", show(case.args), show(case.setup));
            if !ok[0] {
                println!("     want {}\n     got  {}", show(case.result), show(&got.result));
            }
            if !ok[1] {
                println!("     want warnings {}\n     got  warnings {}", show(&want.join(" ")), show(&warnings.join(" ")));
            }
            if !ok[2] {
                println!("     want state {}\n     got  state {}", show(case.state.unwrap_or("-")), show(got.state.as_deref().unwrap_or("-")));
            }
        }
        different += differences;
        skipped += skips;
        if differences > 0 { bad += 1 } else if skips == 0 { good += 1 }
        needs.sort();
        needs.dedup();
        for n in needs {
            let m = missing.entry(n).or_default();
            m.0 += 1;
            m.1 += skips;
        }
    }
    if !missing.is_empty() {
        println!("\nMissing functions (expressions, cases):");
        let mut list: Vec<_> = missing.into_iter().collect();
        list.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        for (name, (exprs, cases)) in list {
            println!("{exprs:5} {cases:6}  {name}");
        }
    }
    println!(
        "\n{good} of {} expressions and functions give the same results, {bad} don't\n\
         {same} cases are the same, {different} are different, {skipped} skipped because a function is missing",
        items.len()
    );
}
