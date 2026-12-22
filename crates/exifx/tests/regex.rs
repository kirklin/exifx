// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares the results of regular expressions with those in ExifTool.
//!
//! ExifTool uses the regular expressions of Perl, so these have to find the same. The results for the cases in
//! `data/regex.txt`, and for those with characters in `data/regex_chars.txt`, were recorded. Another file can be given
//! with the environment variable `EXIFX_REGEX_CASES`.

use exifx::regex::{Captures, Regex};
use exifx::value::{Str, Value};

/// Undo the encoding of a string (`%0a`, `%{100}`, and `%u` before a string of characters).
fn decode(s: &str) -> Str {
    let mut chars = Vec::new();
    let mut rest = s.strip_prefix("%u").unwrap_or(s);
    while let Some(c) = rest.chars().next() {
        let (code, len) = match rest.strip_prefix('%') {
            Some(hex) if hex.starts_with('{') => {
                let end = hex.find('}').unwrap_or(hex.len());
                (u64::from_str_radix(&hex[1..end], 16).unwrap_or(0), end + 2)
            }
            Some(hex) => (u64::from_str_radix(&hex[..2], 16).unwrap_or(0), 3),
            None => (c.into(), 1),
        };
        chars.push(code);
        rest = &rest[len..];
    }
    if s.starts_with("%u") { Str::from_chars(chars) } else { chars.iter().map(|c| *c as u8).collect::<Vec<_>>().into() }
}

fn encode(s: &Str) -> String {
    let char = |c: u64| match u8::try_from(c) {
        Ok(b @ (b'%' | b',' | b'~' | 0..=0x20 | 0x7f..)) => format!("%{b:02x}"),
        Ok(b) => (b as char).to_string(),
        Err(_) => format!("%{{{c:x}}}"),
    };
    let start = if s.is_utf8() { "%u" } else { "" };
    std::iter::once(start.to_string()).chain(s.chars().map(char)).collect()
}

fn describe(text: &Str, m: Option<Captures<'_>>) -> String {
    let Some(m) = m else { return "no".into() };
    let position = |i| text.char_position(i);
    let group = |i| m.span(i).map_or("u".into(), |r| format!("{}-{}", position(r.start), position(r.end)));
    let groups: Vec<String> = (0..m.len()).map(group).collect();
    let value = |i: usize| m.get(i).filter(|_| i > 0).map_or("~".to_string(), |_| encode(&m.str(i)));
    format!("{} {}/{}", groups.join(" "), value(m.last_group()), value(m.last_closed_group()))
}

fn run(re: &Regex, kind: &str, text: &Str, arg: &str) -> String {
    let n: i64 = arg.parse().unwrap_or(0);
    let position = |i| text.char_position(i);
    match kind {
        "m" => describe(text, re.captures(text)),
        "p" => describe(text, re.captures_at(text, text.byte_position(n as usize))),
        "g" => {
            let all: Vec<String> = re
                .captures_iter(text)
                .take(50)
                .map(|m| format!("{}-{}", position(m.start()), position(m.end())))
                .collect();
            all.join(" ")
        }
        "r" => re.replace_all(text, |m| exifx::strcat!["<", m.str(0), ">"]).map_or("no".into(), |s| encode(&s)),
        "s" => {
            let field = |f: &Value| if f.is_undef() { "~".to_string() } else { encode(&f.to_str()) };
            re.split_values(text, n).iter().map(field).collect::<Vec<_>>().join(",")
        }
        _ => String::new(),
    }
}

fn check(cases: &str) -> (usize, Vec<String>) {
    let mut re: Option<Regex> = None;
    let mut count = 0;
    let mut failed = Vec::new();
    let mut name = "";
    for line in cases.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[..] {
            ["re", flags, src, expected] => {
                name = &line[3..];
                count += 1;
                let result = Regex::new(&decode(src), flags);
                let usual = exifx::strcat!["(?^", flags, ":", decode(src), ")"];
                let got = match result.as_ref().map(Regex::to_str) {
                    Ok(text) if text == usual => "ok".to_string(),
                    Ok(text) => format!("ok {}", encode(&text)),
                    Err(e) => format!("error {}", encode(e)),
                };
                if got != expected {
                    failed.push(format!("/{src}/{flags}\n  perl: {expected}\n  here: {got}"));
                }
                re = result.ok();
            }
            ["w", expected] => {
                if let Some(re) = &re {
                    count += 1;
                    let got: Vec<String> = re.warnings().iter().map(encode).collect();
                    if got.join(",") != expected {
                        failed.push(format!("{name}\n  perl warns: {expected}\n  here:       {}", got.join(",")));
                    }
                }
            }
            [kind, text, arg, expected] => {
                if let Some(re) = &re {
                    count += 1;
                    let got = run(re, kind, &decode(text), arg);
                    if got != expected {
                        failed.push(format!("{name}\n  {kind} {arg} {text}\n  perl: {expected}\n  here: {got}"));
                    }
                }
            }
            _ => {}
        }
    }
    (count, failed)
}

#[test]
fn same_as_perl() {
    let mut cases = [include_str!("data/regex.txt"), include_str!("data/regex_chars.txt")].concat();
    if let Ok(file) = std::env::var("EXIFX_REGEX_CASES") {
        cases = std::fs::read_to_string(file).unwrap_or_default();
    }
    // (some patterns are deeply nested, and the threads of tests have a small stack)
    let thread = std::thread::Builder::new().stack_size(64 << 20).spawn(move || check(&cases));
    let (count, failed) = thread.expect("a thread").join().expect("the results");
    assert!(count > 0, "no cases");
    let hide = std::env::var("EXIFX_REGEX_HIDE").unwrap_or_default();
    let failed: Vec<String> = failed.into_iter().filter(|f| hide.is_empty() || !f.contains(&hide)).collect();
    let shown = failed.iter().take(40).cloned().collect::<Vec<_>>().join("\n");
    assert!(failed.is_empty(), "{} of {count} cases differ:\n{shown}", failed.len());
    println!("{count} cases");
}

/// Time for a match that must not take longer than it takes to look at the text a few times.
fn fast(src: &str, flags: &str, text: &[u8]) -> Option<(usize, usize)> {
    let re = Regex::new(src.as_bytes(), flags).unwrap();
    let start = std::time::Instant::now();
    let m = re.captures(text).map(|m| (m.start(), m.end()));
    // (a debug build on a computer that is busy needs a lot of time)
    assert!(start.elapsed().as_secs() < 20, "/{src}/{flags} takes too long");
    m
}

#[test]
fn nested_loops_are_not_exponential() {
    let text = "a".repeat(3_000);
    for src in [
        "(a+)+[bc]", "(a|aa)+[bc]", "(a|a?)+[bc]", "(?:a*)*[bc]", "^(([a-z])+.)+[A-Z]([a-z])+$", "(?:a+|b)*?[cd]",
        "(?:(?:a*)*|b)*[cd]", "((a*)*)*[bc]", "(?=(?:a|aa)*[bc])a", "(?>(?:a|aa)*[bc])", "(?:a|ab?)*(?:b[cd]|c)",
    ] {
        assert_eq!(fast(src, "", text.as_bytes()), None);
    }
    let words = "some words ".repeat(5_000);
    assert_eq!(fast(r"^(\w+\s?)*[;:]$", "", words.as_bytes()), None);
    assert_eq!(fast(r"^(\w+\s?)*$", "", words.as_bytes()), Some((0, 55_000)));
}

#[test]
fn long_texts() {
    let mut text = vec![0; 3_000_000];
    text[2_999_999] = b'x';
    let len = text.len();
    for (src, end) in [
        (r"\0*", len - 1), (r"\0*x", len), (r"\0*?x", len), (r"(\0)*x", len), (r"(\0)*?x", len), (r"(?:\0|a)*x", len),
        (r"(?:\0\0|\0)*x", len), (r"(?:\0\0?)*x", len), (r"(\0|\1)*x", len), (r"(?:\0\0)*", len - 2), (r"(?:\0\0\0)*?\0\0x", len),
        (r".*x", len), (r".*?x", len), (r"[^x]+x", len), (r"(?>\0+)x", len), (r"(?:\0{2,3})*x", len), (r"(?=\0*x)\0", 1),
        (r"(?:(\0)|a)*x", len), (r"(?:\0(?=\0))*", len - 2), (r"(?:\0*|a)*x", len),
    ] {
        assert_eq!(fast(src, "s", &text), Some((0, end)), "{src}");
    }
    // without a match, and at the end of the text only
    for src in [r"\0+$", r"\0*y", r"\0*\n", r"(\0+)[ab]", r"\0\0a", r"(?:\0|a)+[bc]", r"^.*?\0\0\x01"] {
        assert_eq!(fast(src, "s", &text), None, "{src}");
    }
    assert_eq!(fast(r"[^\0]", "", &text), Some((len - 1, len)));
    assert_eq!(fast(r"\0x", "", &text), Some((len - 2, len)));
    assert_eq!(fast(r"\0\0+x$", "", &text), Some((0, len)));
}

/// Every pattern in the source code has to be valid, although it is compiled only when it is used.
#[test]
fn patterns_of_the_source() {
    fn files(dir: &std::path::Path, all: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => files(&path, all),
                false if path.extension().is_some_and(|e| e == "rs") => all.push(std::fs::read_to_string(path).unwrap()),
                false => {}
            }
        }
    }
    let mut all = Vec::new();
    files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
    let find = Regex::new(r##"\b(?:re|rx)!\(\s*(?:r#"(.*?)"#|r"([^"]*)"|"((?:[^"\\]|\\.)*)")\s*(?:;\s*"(\w*)"\s*)?\)"##, "s").unwrap();
    let escaped = Regex::new(r"\\(.)", "s").unwrap();
    let mut count = 0;
    for m in all.iter().flat_map(|text| find.captures_iter(text)) {
        let pattern = match m.get(3) {
            // (other escapes mean the same in the pattern)
            Some(text) => escaped.replace_all(text, |c| if c[1] == *b"\\" { "\\".into() } else { c.str(0) }),
            None => None,
        };
        let pattern = pattern.unwrap_or_else(|| (1..=3).find_map(|i| m.get(i)).unwrap_or_default().into());
        match Regex::new(&pattern, &m.text(4)) {
            Ok(re) => assert_eq!(re.warnings(), [""; 0], "{}", pattern.to_text()),
            Err(e) => panic!("{}: {}", pattern.to_text(), e.to_text()),
        }
        count += 1;
    }
    assert!(count > 2000, "{count}");
}
