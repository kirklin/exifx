// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands that set and copy new values, with the output of ExifTool.
//!
//! The commands in `data/new_values.txt` and `data/copied_values.txt` are lines that start with "> ", each followed by
//! its output. Every part that starts with a line "## title" uses a new object with the `Verbose` option set to 3. The
//! words of a command are separated by spaces. Words in double quotes may contain spaces and the escapes `\n`, `\\`, `\"`
//! and `\xNN`. The commands are:
//!
//! - `set [-OPTION[=N]]... TAG [VALUE]...`: `set_new_value`: more than one value is a list
//! - `option NAME [VALUE]`: `set_option`
//! - `groups [NAME]...`: `set_new_groups`
//! - `clear`, `save`, `restore`, `count`: functions for all new values
//! - `get TAG`: a new value
//! - `file NAME FILE [TAG]...`: `set_new_values_from_file`
//! - `dirs TYPE [PREFERRED [ALTERNATE]]`: directories that have to be changed or made
//! - `compare TAG VALUE [GROUP]`: is an existing value overwritten?
//! - `members`: names of the groups to delete, and more
//!
//! All new values are listed at the end of each part, and by the command `list`. Long values are replaced by their
//! checksum.
//!
//! To run the commands in another file: `EXIFX_NEW_VALUES=FILE cargo test --test new_values new_values`.
//! The output is written to `FILE.out`, which can be compared with the file.

use exifx::engine::out::OutFile;
use exifx::engine::table::table;
use exifx::engine::value::ValueType;
use exifx::value::{Str, Value};
use exifx::write::new_value::{chain, NvRef};
use exifx::write::writer::{SetArg, SetOpts};
use exifx::ExifTool;
use md5::{Digest, Md5};

/// The time zone for all tests.
const TIME_ZONE: &str = "EST5EDT";

/// Copy of the directory `t/images` of ExifTool.
const IMAGES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/images");

/// Split a command into words. Those in double quotes may contain spaces and escapes.
fn words(line: &str) -> Vec<Str> {
    let mut words = Vec::new();
    let mut rest = line.trim_start();
    while !rest.is_empty() {
        let Some(text) = rest.strip_prefix('"') else {
            let (word, more) = rest.split_at(rest.find(' ').unwrap_or(rest.len()));
            words.push(word.into());
            rest = more.trim_start();
            continue;
        };
        let (mut word, mut chars) = (Vec::new(), text.char_indices());
        rest = "";
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    rest = text[i + 1..].trim_start();
                    break;
                }
                '\\' => match chars.next() {
                    Some((_, 'n')) => word.push(b'\n'),
                    Some((i, 'x')) => {
                        word.push(u8::from_str_radix(&text[i + 1..i + 3], 16).expect("two digits"));
                        chars.nth(1);
                    }
                    other => word.extend(other.map(|(_, c)| c as u8)),
                },
                c => word.extend_from_slice(c.to_string().as_bytes()),
            }
        }
        words.push(word.into());
    }
    words
}

/// Write a value so that it can be read.
fn quote(v: &Value) -> String {
    match v {
        Value::Undef => return "undef".into(),
        Value::Ref(v) => return format!("&{}", quote(&v.borrow())),
        Value::Array(items) => return format!("[{}]", items.borrow().iter().map(quote).collect::<Vec<_>>().join(" ")),
        Value::Hash(h) => {
            let mut items: Vec<String> = h.borrow().iter().map(|(k, v)| format!("{k}={}", quote(v))).collect();
            items.sort();
            return format!("{{{}}}", items.join(" "));
        }
        _ => {}
    }
    let text = v.to_str();
    let is_plain = |b: &u8| b.is_ascii_alphanumeric() || b"_.:/+*#-".contains(b);
    if !text.is_empty() && text.iter().all(is_plain) {
        return text.to_string();
    }
    if text.len() > 400 {
        return format!("<{} bytes, MD5 {:x}>", text.len(), Md5::digest(&text[..]));
    }
    let escape = |&b: &u8| match b {
        b'\\' | b'"' => format!("\\{}", b as char),
        b'\n' => "\\n".into(),
        0x20..=0x7e => (b as char).to_string(),
        _ => format!("\\x{b:02x}"),
    };
    format!("\"{}\"", text.iter().map(escape).collect::<String>())
}

/// Read the options of a command: "-NAME=VALUE"
fn options(args: &mut Vec<Str>) -> SetOpts {
    let mut opts = SetOpts::default();
    while let Some((name, value)) = args.first().and_then(|a| a.to_text().strip_prefix('-')?.split_once('=').map(
        |(name, value)| (name.to_string(), value.to_string()),
    )) {
        let number = || value.parse().expect("a number");
        match &name[..] {
            "Type" => opts.ty = Some(if value == "Raw" { ValueType::Raw } else { ValueType::ValueConv }),
            "AddValue" => opts.add_value = number(),
            "DelValue" => opts.del_value = number(),
            "Group" => opts.group = Some(value.into()),
            "Replace" => opts.replace = Some(number()),
            "Protected" => opts.protected = number(),
            "EditOnly" => opts.edit_only = value != "0",
            "EditGroup" => opts.edit_group = value != "0",
            "ProtectSaved" => opts.protect_saved = Some(number()),
            "NoShortcut" => opts.no_shortcut = value != "0",
            "IgnorePermanent" => opts.ignore_permanent = value != "0",
            _ => panic!("unknown option {name}"),
        }
        args.remove(0);
    }
    opts
}

/// The new values of a tag as a line of text for each.
fn entries(first: &NvRef, what: &str) -> Vec<(i64, String)> {
    let mut all = Vec::new();
    for (n, nv) in chain(Some(first.clone())).enumerate() {
        let table = nv.tag.table().map(|t| t.name()).unwrap_or_default();
        let mut line = format!("{what}{table} {}:", nv.tag.name());
        if n > 0 {
            line += &format!(" #{}", n + 1);
        }
        let list = |v: &Option<Vec<Value>>| v.clone().map_or(Value::Undef, Value::list);
        let flag = |b: bool| if b { Value::Int(1) } else { Value::Undef };
        let is_created = !nv.create_groups.borrow().borrow().is_empty();
        let attributes = [
            ("WriteGroup", nv.write_group().into()),
            ("WantGroup", nv.want_group.borrow().clone().into()),
            ("Value", list(&nv.value.borrow())),
            ("DelValue", list(&nv.del_value.borrow())),
            ("Shift", nv.shift.borrow().clone()),
            ("ShiftOffset", nv.shift_offset.borrow().clone()),
            ("IsCreating", nv.is_creating.get().into()),
            ("EditOnly", flag(nv.edit_only.get())),
            ("CreateOnly", flag(nv.create_only.get())),
            ("NoReplace", flag(nv.no_replace.get())),
            ("AddBefore", nv.add_before.get().map(|n| n as i64).into()),
            ("Save", Some(nv.save.get()).filter(|n| *n != 0).into()),
        ];
        for (name, value) in attributes {
            if value.is_defined() {
                line += &format!(" {name}={}", quote(&value));
            }
        }
        if is_created {
            let mut groups: Vec<String> = nv.create_groups.borrow().borrow().iter().map(Str::to_string).collect();
            groups.sort();
            line += &format!(" CreateGroups={}", groups.join(","));
        }
        all.push((nv.order.get(), line));
    }
    all
}

struct Session {
    et: ExifTool,
    messages: OutFile,
    out: Vec<String>,
}

impl Session {
    fn new() -> Session {
        let messages = OutFile::mem();
        let mut et = ExifTool::new();
        et.set_option("Verbose", 3);
        et.options.text_out = messages.clone();
        Session { et, messages, out: Vec::new() }
    }

    fn result(&mut self, words: impl IntoIterator<Item = String>) {
        self.out.push(words.into_iter().collect::<Vec<_>>().join(" "));
    }

    fn run(&mut self, line: &str) {
        let mut args = words(line);
        let command = args.remove(0).to_string();
        let et = &mut self.et;
        match &command[..] {
            "set" => {
                let opts = options(&mut args);
                let tag = args.remove(0);
                let value = match args.len() {
                    0 => Value::Undef,
                    1 => args.remove(0).into(),
                    _ => Value::list(args.into_iter().map(Value::from).collect()),
                };
                let (n, err) = et.set_new_value(&tag, value, &opts);
                self.result(["=".into(), n.to_string()].into_iter().chain(err.map(|e| quote(&e.into()))));
            }
            "option" => {
                et.set_option(&args[0].to_text(), args.get(1).cloned());
            }
            "groups" => {
                let groups: Vec<String> = args.iter().map(Str::to_string).collect();
                et.set_new_groups(&groups.iter().map(String::as_str).collect::<Vec<_>>());
            }
            "clear" => et.clear_new_values(),
            "save" => {
                let n = et.save_new_values();
                self.result(["=".into(), n.to_string()]);
            }
            "restore" => et.restore_new_values(),
            "count" => {
                let (n, pseudo) = et.count_new_values();
                self.result(["=".into(), n.to_string(), pseudo.to_string()]);
            }
            "get" => {
                let values = et.get_new_values(&args[0]);
                self.result(["=".to_string()].into_iter().chain(values.iter().map(quote)));
            }
            "file" => {
                let file = args.remove(0).to_text().replacen("t/images", IMAGES, 1);
                let tags: Vec<SetArg> = args.into_iter().map(SetArg::Tag).collect();
                let info = et.set_new_values_from_file(&*file, &tags);
                let mut values: Vec<_> = info.iter().collect();
                values.sort_by_key(|(k, _)| *k);
                self.out.extend(values.into_iter().map(|(k, v)| format!("{k} = {}", quote(v))));
            }
            "dirs" => {
                let args: Vec<String> = args.iter().map(Str::to_string).collect();
                et.init_write_dirs(&args[0], args.get(1).map(String::as_str), args.get(2).map(String::as_str));
                for (name, dirs) in [("EDIT_DIRS", &et.w.edit_dirs), ("ADD_DIRS", &et.w.add_dirs)] {
                    let parent = |p: &Option<Str>| p.as_ref().map_or("undef".into(), Str::to_string);
                    let mut dirs: Vec<(String, String)> =
                        dirs.iter().map(|(name, p)| (name.to_string(), parent(p))).collect();
                    dirs.sort();
                    let dirs = dirs.into_iter().map(|(name, parent)| format!("{name}={parent}"));
                    self.out.push([format!("{name}:")].into_iter().chain(dirs).collect::<Vec<_>>().join(" "));
                }
                let mut force: Vec<String> = et.w.force_write.iter().map(Str::to_string).collect();
                force.sort();
                if !force.is_empty() {
                    self.result(["FORCE_WRITE:".to_string()].into_iter().chain(force));
                }
            }
            "compare" => {
                let mut nv = et.find_new_value(&args[0]);
                if let (Some(first), Some(group)) = (&nv, args.get(2)) {
                    nv = et.get_new_value_hash(&first.tag, Some(group));
                }
                let value = args.get(1).map(Value::from);
                let result = nv.map_or("none".into(), |nv| et.is_overwriting(&nv, value.as_ref()).to_string());
                self.result(["=".into(), result]);
            }
            "members" => {
                let w = &et.w;
                let mut groups: Vec<_> = w.del_group.iter().collect();
                groups.sort();
                let groups: Vec<String> = groups.into_iter().map(|(k, v)| format!("{k}={v}")).collect();
                let warning = w.check_warn.clone().map(|w| format!("CHECK_WARN: {}", quote(&w.into())));
                let counts = [format!("NV_COUNT: {}", w.nv_count), format!("SAVE_COUNT: {}", w.save_count)];
                self.result(["DEL_GROUP:".to_string()].into_iter().chain(groups));
                self.out.extend(counts.into_iter().chain(warning));
            }
            "list" => return self.list(),
            _ => panic!("unknown command {command}"),
        }
        let text = self.messages.take();
        let text = text.to_text();
        let mut lines: Vec<&str> = text.lines().collect();
        // ExifTool removes new values in random order
        for run in lines.chunk_by_mut(|a, b| [a, b].iter().all(|l| l.starts_with("Removed new value"))) {
            run.sort();
        }
        self.out.extend(lines.into_iter().map(|line| format!("| {line}")));
    }

    /// List all new values in the order they were created.
    fn list(&mut self) {
        let saved = self.et.w.save_new_value.iter().flat_map(|s| s.values()).flat_map(|nv| entries(nv, "saved "));
        let mut all: Vec<_> = self.et.w.new_value.values().flat_map(|nv| entries(nv, "")).chain(saved).collect();
        all.sort();
        self.out.extend(all.into_iter().map(|(_, line)| line));
    }
}

#[test]
fn new_values() {
    check("new_values", &std::env::var("EXIFX_NEW_VALUES").unwrap_or_else(|_| "tests/data/new_values.txt".into()));
}

#[test]
fn copied_values() {
    check("copied_values", "tests/data/copied_values.txt");
}

/// Does this system give the same result for a line of the output? The output of ExifTool is that of macOS, where files
/// have no FileCreateDate by default. There is no FileInodeChangeDate on Windows.
fn is_portable(line: &str) -> bool {
    (cfg!(target_os = "macos") || !line.contains("FileCreateDate is unsafe for writing"))
        && (cfg!(not(windows)) || !line.contains("FileInodeChangeDate"))
}

/// Run the commands in a file, and compare the output. `test` is the name of the test.
fn check(test: &str, file: &str) {
    // the results for local times must not depend on the computer, and ExifTool doesn't have the tag ExifxVersion
    let is_set = |name: &str, value: &str| std::env::var(name).as_deref() == Ok(value);
    if !is_set("TZ", TIME_ZONE) || !is_set("EXIFX_LIKE_EXIFTOOL", "1") {
        let program = std::env::current_exe().expect("the path of this program");
        let args = ["--nocapture", "--exact", test];
        let mut command = std::process::Command::new(program);
        let status = command.env("TZ", TIME_ZONE).env("EXIFX_LIKE_EXIFTOOL", "1").args(args).status();
        assert!(status.is_ok_and(|s| s.success()), "other results than ExifTool (see above)");
        return;
    }
    let _ = table("Extra");
    let text = String::from_utf8_lossy(&std::fs::read(file).expect("file with commands")).into_owned();
    let mut failed = 0;
    let mut output = String::new();
    for part in text.split("\n\n").filter(|p| p.contains("\n> ")) {
        let mut session = Session::new();
        let mut last = "";
        let mut expected: Vec<&str> = Vec::new();
        let title = part.lines().find_map(|l| l.strip_prefix("## ")).unwrap_or("");
        let mut check = |session: &mut Session, command: &str, expected: &mut Vec<&str>| {
            let mut found = std::mem::take(&mut session.out);
            found.retain(|l| is_portable(l));
            let first = if command.is_empty() { format!("## {title}") } else { format!("> {command}") };
            output += &[first].iter().chain(&found).map(|l| format!("{l}\n")).collect::<String>();
            if found != *expected {
                failed += 1;
                println!("\n{title}\n> {command}");
                for line in expected.iter().filter(|l| !found.iter().any(|f| f == *l)) {
                    println!("  - {line}");
                }
                for line in found.iter().filter(|l| !expected.iter().any(|e| e == l)) {
                    println!("  + {line}");
                }
            }
            expected.clear();
        };
        for line in part.lines() {
            if let Some(command) = line.strip_prefix("> ") {
                check(&mut session, last, &mut expected);
                last = command;
                session.run(command);
            } else if !line.starts_with('#') && is_portable(line) {
                expected.push(line);
            }
        }
        session.list();
        check(&mut session, last, &mut expected);
    }
    if std::env::var_os("EXIFX_NEW_VALUES").is_some() {
        let _ = std::fs::write(format!("{file}.out"), output);
    }
    assert_eq!(failed, 0, "commands with other output than ExifTool");
}
