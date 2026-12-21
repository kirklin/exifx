// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares the functions in `exifx::perl` with real Perl, and functions that are called from tag
//! tables with those of ExifTool.
//!
//! The cases are made by `tools/perl_cases.pl`, which describes the format of the files. They
//! are read from the directory given by the environment variable EXIFX_PERL_CASES if it is
//! set.

use exifx::engine::binary::set_byte_order;
use exifx::engine::{globals, registry};
use exifx::perl::{self, PStr, Sv};
use exifx::ExifTool;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// Results of a test, or the message of an error.
type Outcome = Result<Vec<Sv>, PStr>;

fn decode(field: &[u8]) -> Sv {
    let mut rest = field;
    let v = decode_item(&mut rest);
    assert!(rest.is_empty(), "text after a value: {}", field.escape_ascii());
    v
}

/// Decode a value, and remove it from the text.
fn decode_item(field: &mut &[u8]) -> Sv {
    let (kind, rest) = field.split_at(1.min(field.len()));
    if let (b"a" | b"h", Some(items)) = (kind, rest.strip_prefix(br"\(")) {
        *field = items;
        let mut list = Vec::new();
        while !field.starts_with(br"\)") {
            list.push(decode_item(field));
            *field = field.strip_prefix(br"\,").unwrap_or(field);
        }
        *field = &field[2..];
        if kind == b"a" {
            return Sv::list(list);
        }
        return Sv::hash(list.chunks(2).map(|pair| (pair[0].to_pstr(), pair[1].clone())).collect());
    }
    if kind == b"r" {
        *field = rest;
        return Sv::new_ref(decode_item(field));
    }
    // (a backslash that isn't followed by x is the end of the value)
    let end = rest.windows(2).position(|w| w[0] == b'\\' && w[1] != b'x').unwrap_or(rest.len());
    let text = &rest[..end];
    *field = &rest[end..];
    let ascii = || std::str::from_utf8(text).expect("number");
    match kind {
        b"u" => Sv::Undef,
        b"o" => Sv::Et,
        b"i" => ascii().parse().map(Sv::Int).unwrap_or_else(|_| Sv::Uint(ascii().parse().expect("integer"))),
        b"n" => Sv::Num(f64::from_bits(u64::from_str_radix(ascii(), 16).expect("float"))),
        b"s" => Sv::from(unescape(text)),
        _ => panic!("unknown value: {}", kind.escape_ascii()),
    }
}

/// Replace "\xNN".
fn unescape(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'\\' {
            let hex = std::str::from_utf8(&s[i + 2..i + 4]).expect("escape");
            out.push(u8::from_str_radix(hex, 16).expect("escape"));
            i += 4;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

/// Exact text of a value, to compare it.
fn show(v: &Sv) -> String {
    match v {
        Sv::Undef => "undef".into(),
        Sv::Int(i) => i.to_string(),
        Sv::Uint(u) => u.to_string(),
        Sv::Num(n) if n.is_nan() => "float NaN".into(),
        Sv::Num(n) => format!("float {n:?}"),
        Sv::Et => "$self".into(),
        Sv::Ref(r) => format!("\\{}", show(&r.borrow())),
        Sv::Array(a) => format!("[{}]", a.borrow().iter().map(show).collect::<Vec<_>>().join(", ")),
        Sv::Hash(h) => {
            let mut items: Vec<_> = h.borrow().iter().map(|(k, v)| format!("{k} => {}", show(v))).collect();
            items.sort();
            format!("{{{}}}", items.join(", "))
        }
        other => format!("\"{}\"", other.to_pstr().escape_ascii()),
    }
}

/// Integers and floating point numbers with the same value aren't distinguished, unless they
/// are printed in a different way.
fn same_numbers(v: &Sv) -> Sv {
    match v {
        Sv::Num(n) if n.trunc() == *n && n.abs() < 1e15 => Sv::Int(*n as i64),
        _ => v.clone(),
    }
}

/// The value with all numbers changed to strings.
fn as_text(v: &Sv) -> Sv {
    match v {
        Sv::Int(_) | Sv::Uint(_) | Sv::Num(_) => Sv::Str(v.to_pstr()),
        Sv::Ref(r) => Sv::new_ref(as_text(&r.borrow())),
        Sv::Array(a) => Sv::list(a.borrow().iter().map(as_text).collect()),
        Sv::Hash(h) => Sv::hash(h.borrow().iter().map(|(k, v)| (k.clone(), as_text(v))).collect()),
        _ => v.clone(),
    }
}

fn show_outcome(r: &Outcome, warning: Option<&PStr>) -> String {
    let mut s = match r {
        Ok(l) => format!("({})", l.iter().map(show).collect::<Vec<_>>().join(", ")),
        Err(e) => format!("error: {e}"),
    };
    if let Some(w) = warning {
        s.push_str(&format!(" with warning: {}", w.trim_ascii_end().escape_ascii()));
    }
    s
}

/// Can this system give the same result for a case? Perl uses the C library for times, and the results in
/// `tests/data` are those of macOS. (`tools/perl_cases.pl` makes cases for the system that it runs on.)
fn is_possible(name: &str, line: &[u8]) -> bool {
    let count = |text: &str| line.windows(text.len()).filter(|w| *w == text.as_bytes()).count();
    let has = |text: &str| count(text) > 0;
    // time zones have other names and rules on Windows
    let zones = ["America/", "Asia/", "Australia/", "Europe/", "EST5EDT", "NZST", "XYZ", "<+07>"];
    if cfg!(windows) && zones.into_iter().any(has) {
        return false;
    }
    if cfg!(target_os = "macos") || std::env::var_os("EXIFX_PERL_CASES").is_some() {
        return true;
    }
    match name {
        // names of time zones, summer time in winter, and rules for summer time in a distant future
        "time" => !has("sstrftime\t") && !(has("stext\t") && has(",M")),
        // conversions that the library doesn't know (ExifTool replaces only the first %f)
        "date" => {
            let fractions = line.split(|b| *b == b'%').skip(1).filter(|c| is_fraction(c)).count();
            !has("%-%") && count("%:z") < 2 && fractions < 2 && !(cfg!(windows) && count("%z") > 1)
        }
        _ => true,
    }
}

/// Does a conversion like "%.3f" start here?
fn is_fraction(text: &[u8]) -> bool {
    text.trim_ascii_start().iter().find(|b| !b"-.0123456789".contains(b)) == Some(&b'f')
}

/// Run all cases of a file.
fn check(name: &str, f: impl Fn(&[Sv]) -> Outcome) {
    check_as(name, Sv::clone, f);
}

/// Same as [`check`], comparing something made from the values.
fn check_as(name: &str, view: fn(&Sv) -> Sv, f: impl Fn(&[Sv]) -> Outcome) {
    let dir = std::env::var_os("EXIFX_PERL_CASES")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data"), PathBuf::from);
    let path = dir.join(format!("{name}.txt"));
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(e) => panic!("{}: {e}", path.display()),
    };
    let (mut total, mut failed) = (0, 0);
    let mut shown = HashMap::new();
    for (n, line) in data.split(|&b| b == b'\n').enumerate().filter(|(_, l)| !l.is_empty() && is_possible(name, l)) {
        let fields: Vec<&[u8]> = line.split(|&b| b == b'\t').collect();
        let sep = fields.iter().position(|f| *f == b"=").expect("separator");
        let args: Vec<Sv> = fields[..sep].iter().map(|f| decode(f)).collect();
        let mut results = &fields[sep + 1..];
        let mut warning = None;
        if let Some((last, rest)) = results.split_last() {
            if let Some(w) = last.strip_prefix(b"w") {
                warning = Some(decode(w).to_pstr());
                results = rest;
            }
        }
        let want: Outcome = match results.first().and_then(|f| f.strip_prefix(b"!")) {
            Some(e) => Err(unescape(e).into()),
            None => Ok(results.iter().map(|f| if *f == b"~" { Sv::from("~") } else { view(&decode(f)) }).collect()),
        };
        globals::set_warning(None);
        let got = perl::catch_warnings(|| f(&args)).map(|l| l.iter().map(view).collect());
        let (got, want) = (show_outcome(&got, globals::get_warning().as_ref()), show_outcome(&want, warning.as_ref()));
        total += 1;
        if got != want {
            failed += 1;
            // show some for each function
            let count = shown.entry(args.first().map(Sv::to_pstr)).or_insert(0);
            *count += 1;
            if failed <= 40 || *count <= 10 {
                let args = args.iter().map(show).collect::<Vec<_>>().join(", ");
                println!("{name}.txt:{}: {name}({args})\n     got {got}\n    want {want}", n + 1);
            }
        }
    }
    assert!(failed == 0, "{failed} of {total} cases of {name} failed");
}

/// Perl's name of an operator, as in warnings.
fn operation(op: &str) -> &str {
    match op {
        "+" => "addition (+)",
        "-" => "subtraction (-)",
        "*" => "multiplication (*)",
        "/" => "division (/)",
        "%" => "modulus (%)",
        "**" => "exponentiation (**)",
        "<<" => "left bitshift (<<)",
        ">>" => "right bitshift (>>)",
        "&" => "bitwise and (&)",
        "|" => "bitwise or (|)",
        "^" => "bitwise xor (^)",
        "num" => "addition (+)",
        "==" => "numeric eq (==)",
        "!=" => "numeric ne (!=)",
        "<" => "numeric lt (<)",
        ">" => "numeric gt (>)",
        "<=" => "numeric le (<=)",
        ">=" => "numeric ge (>=)",
        "<=>" => "numeric comparison (<=>)",
        _ => op,
    }
}

#[test]
fn num() {
    use perl::num;
    use std::cmp::Ordering::{Equal, Greater, Less};
    check_as("num", same_numbers, |a| {
        let op = &*a[0].to_text();
        let x = &a[1];
        // the operators themselves don't give warnings
        let is_number = |v: &Sv| matches!(v, Sv::Int(_) | Sv::Uint(_) | Sv::Num(_));
        let as_strings = match op {
            "hex" | "oct" => true,
            "&" | "|" | "^" => !a[1..].iter().any(is_number),
            _ => false,
        };
        if !matches!(op, "str" | "is_number" | "neg" | "not" | "inc" | "dec") {
            for v in a[1..].iter().rev().filter(|v| !as_strings || v.is_undef()) {
                num::numify_warn(v, operation(op));
            }
        }
        let Some(y) = a.get(2) else {
            return Ok(vec![match op {
                "neg" => num::neg(x),
                "not" => num::bitnot(x),
                "int" => num::int(x),
                "abs" => num::abs(x),
                "hex" => num::hex(&x.to_pstr()),
                "oct" => num::oct(&x.to_pstr()),
                "inc" => num::inc(x),
                "dec" => num::dec(x),
                "num" => num::add(&Sv::Int(0), x),
                "is_number" => i64::from(x.is_defined() && num::looks_like_number(&x.to_pstr())).into(),
                _ => x.to_pstr().into(),
            }]);
        };
        let order = num::cmp(x, y);
        Ok(vec![match op {
            "+" => num::add(x, y),
            "-" => num::sub(x, y),
            "*" => num::mul(x, y),
            "/" => num::div(x, y).ok_or("Illegal division by zero")?,
            "%" => num::rem(x, y).ok_or("Illegal modulus zero")?,
            "**" => num::pow(x, y),
            "<<" => num::shl(x, y),
            ">>" => num::shr(x, y),
            "&" | "|" | "^" => num::bitop(op.as_bytes()[0], x, y),
            "==" => Sv::bool(order == Some(Equal)),
            "!=" => Sv::bool(order != Some(Equal)),
            "<" => Sv::bool(order == Some(Less)),
            ">" => Sv::bool(order == Some(Greater)),
            "<=" => Sv::bool(matches!(order, Some(Less | Equal))),
            ">=" => Sv::bool(matches!(order, Some(Greater | Equal))),
            _ => order.map_or(Sv::Undef, |o| Sv::Int(o as i64)),
        }])
    });
}

#[test]
fn sprintf() {
    check("sprintf", |a| {
        let (format, args) = a.split_first().expect("format");
        perl::sprintf::try_sprintf(&format.to_pstr(), args).map(|s| vec![Sv::Str(s)])
    });
}

#[test]
fn pack() {
    check("pack", |a| {
        let (template, args) = a.split_first().expect("template");
        perl::pack::try_pack(template.to_pstr(), args).map(|s| vec![Sv::Str(s)])
    });
}

#[test]
fn unpack() {
    check("unpack", |a| {
        let (template, data) = (a[0].to_pstr(), a[1].to_pstr());
        if a.get(2).is_some_and(Sv::truthy) {
            perl::pack::try_unpack1(template, &data).map(|v| vec![v])
        } else {
            perl::pack::try_unpack(template, &data)
        }
    });
}

/// Only one test at a time can use the time zone. At first it is UTC, as for the results of Perl.
fn lock_time_zone() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: no other test uses the environment
    unsafe { std::env::set_var("LC_ALL", "C") };
    perl::time::set_tz("UTC");
    guard
}

#[test]
fn time() {
    use perl::time;
    let _guard = lock_time_zone();
    let list = |tm: Option<time::Tm>| {
        // (Perl returns the year as a floating point number)
        let to_sv = |(i, v)| if i == 5 { Sv::Num(v as f64) } else { Sv::Int(v) };
        tm.map_or(vec![], |tm| tm.to_array().into_iter().enumerate().map(to_sv).collect())
    };
    let six = |a: &[Sv]| std::array::from_fn::<Sv, 6, _>(|i| a[i].clone());
    check("time", |a| {
        let name = a[0].to_text();
        time::set_tz(&a[1].to_text());
        let a = &a[2..];
        Ok(match &*name {
            "gmtime" => list(time::gmtime_sv(a.first())),
            "localtime" => list(time::localtime_sv(a.first())),
            "text" => vec![time::localtime_sv(a.first()).map_or(Sv::Undef, |tm| tm.to_text().into())],
            "timegm" => vec![time::timegm(six(a))?],
            "timelocal" => vec![time::timelocal(six(a))?],
            _ => vec![time::strftime_sv(a)?.into()],
        })
    });
}

/// Run cases for functions of ExifTool. The arguments start with the name of the function ("@"
/// before it stands for list context), and a hash with options. It doesn't matter if a result is a
/// string or a number.
fn check_functions(name: &str) {
    let find = |name: &str| registry::find_code(&format!("Image::ExifTool::{name}"));
    check_as(name, as_text, |a| {
        let mut et = ExifTool::new();
        et.set_option("KeepUTCTime", Sv::Undef);
        et.set_option("SystemTimeRes", 0);
        if let Some(options) = a[1].as_hash() {
            for (name, value) in options.iter() {
                et.set_option(&name.to_text(), value.clone());
                if name == "ByteOrder" {
                    set_byte_order(value.to_text());
                }
            }
        }
        globals::set_warning(None);
        let mut args: Vec<Sv> = a[2..].to_vec();
        let before: Vec<String> = args.iter().map(|v| show(&as_text(v))).collect();
        let mut out = match &*a[0].to_text() {
            // the second date uses the offset from the first one
            "ConvertDateTime2" => vec![et.convert_date_time(&args[1])?, et.convert_date_time(&args[2])?],
            name => match name.strip_prefix('@') {
                Some(name) => et.call_code_list(&find(name), &mut args)?,
                None => vec![et.call_code(&find(name), &mut args)?],
            },
        };
        if let Some(e) = perl::take_die() {
            return Err(e);
        }
        // (it isn't a change if a number is an integer now because it was used as one)
        let is_number = |i: usize| matches!(a[i + 2], Sv::Int(_) | Sv::Uint(_) | Sv::Num(_));
        let is_same = |i: usize, v: &Sv| {
            show(&as_text(v)) == before[i] || is_number(i) && v.is_defined() && v.to_num() == a[i + 2].to_num()
        };
        if !args.iter().enumerate().all(|(i, v)| is_same(i, v)) {
            out.push("~".into());
            out.extend(args);
        }
        Ok(out)
    });
}

#[test]
fn convert() {
    check_functions("convert");
}

#[test]
fn date() {
    let _guard = lock_time_zone();
    check_functions("date");
}

#[test]
fn shift() {
    check_functions("shift");
}

#[test]
fn strptime() {
    let _guard = lock_time_zone();
    check("strptime", |a| {
        let t = perl::strptime::strptime(&a[0].to_pstr(), &a[1].to_pstr())?;
        Ok([t.sec, t.min, t.hour, t.mday, t.mon, t.year].map(Sv::from).to_vec())
    });
}

#[test]
fn inverse() {
    let _guard = lock_time_zone();
    check_functions("inverse");
}

#[test]
fn makers() {
    check_functions("makers");
}

#[test]
fn cameras() {
    check_functions("cameras");
}

#[test]
fn values() {
    check_functions("values");
}
