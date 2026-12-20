// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares the functions in `exifx::perl` with real Perl.
//!
//! The cases are made by `tools/perl_cases.pl`, which describes the format of the files. They
//! are read from the directory given by the environment variable EXIFX_PERL_CASES if it is
//! set.

use exifx::engine::globals;
use exifx::perl::{self, PStr, Sv};
use std::path::PathBuf;

/// Results of a test, or the message of an error.
type Outcome = Result<Vec<Sv>, PStr>;

fn decode(field: &[u8]) -> Sv {
    let (kind, text) = field.split_at(1.min(field.len()));
    let ascii = || std::str::from_utf8(text).expect("number");
    match kind {
        b"u" => Sv::Undef,
        b"i" => ascii().parse().map(Sv::Int).unwrap_or_else(|_| Sv::Uint(ascii().parse().expect("integer"))),
        b"n" => Sv::Num(f64::from_bits(u64::from_str_radix(ascii(), 16).expect("float"))),
        b"s" => Sv::from(unescape(text)),
        _ => panic!("unknown value: {}", field.escape_ascii()),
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
        other => format!("\"{}\"", other.to_pstr().escape_ascii()),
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

/// Run all cases of a file.
fn check(name: &str, f: impl Fn(&[Sv]) -> Outcome) {
    let dir = std::env::var_os("EXIFX_PERL_CASES")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data"), PathBuf::from);
    let path = dir.join(format!("{name}.txt"));
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(e) => panic!("{}: {e}", path.display()),
    };
    let (mut total, mut failed) = (0, 0);
    for (n, line) in data.split(|&b| b == b'\n').enumerate().filter(|(_, l)| !l.is_empty()) {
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
            None => Ok(results.iter().map(|f| decode(f)).collect()),
        };
        globals::set_warning(None);
        let got = perl::catch_warnings(|| f(&args));
        let (got, want) = (show_outcome(&got, globals::get_warning().as_ref()), show_outcome(&want, warning.as_ref()));
        total += 1;
        if got != want {
            failed += 1;
            if failed <= 40 {
                let args = args.iter().map(show).collect::<Vec<_>>().join(", ");
                println!("{name}.txt:{}: {name}({args})\n     got {got}\n    want {want}", n + 1);
            }
        }
    }
    assert!(failed == 0, "{failed} of {total} cases of {name} failed");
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

#[test]
fn time() {
    use perl::time;
    let list = |tm: Option<time::Tm>| {
        // (Perl returns the year as a floating point number)
        let to_sv = |(i, v)| if i == 5 { Sv::Num(v as f64) } else { Sv::Int(v) };
        tm.map_or(vec![], |tm| tm.to_array().into_iter().enumerate().map(to_sv).collect())
    };
    let six = |a: &[Sv]| std::array::from_fn::<Sv, 6, _>(|i| a[i].clone());
    // SAFETY: no other test uses the locale
    unsafe { std::env::set_var("LC_ALL", "C") };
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
