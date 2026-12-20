// SPDX-License-Identifier: GPL-3.0-or-later
//! `Data::Dumper`

use super::{objects, symtab, PStr, Sv};

/// Settings of `Data::Dumper`: variables of that package.
struct Settings {
    indent: i64,
    terse: bool,
    sort: bool,
}

impl Settings {
    fn get() -> Settings {
        let var = |n: &str| symtab::glob(format!("Data::Dumper::{n}").as_bytes()).get();
        Settings {
            indent: var("Indent").defined().map_or(2, |v| v.to_int()),
            terse: var("Terse").truthy(),
            sort: var("Sortkeys").truthy(),
        }
    }
}

/// `Dumper(@values)`
pub fn dump(values: &[Sv]) -> Sv {
    let set = Settings::get();
    let mut out = Vec::new();
    for (i, v) in values.iter().enumerate() {
        let name = if set.terse { String::new() } else { format!("$VAR{} = ", i + 1) };
        out.extend_from_slice(name.as_bytes());
        let column = if set.indent >= 2 { name.len() } else { 0 };
        write_value(v, &set, column, &mut Vec::new(), &mut out);
        out.extend_from_slice(if set.terse { b"\n" } else { b";\n" });
    }
    out.into()
}

fn new_line(set: &Settings, column: usize, out: &mut Vec<u8>) {
    if set.indent > 0 {
        out.push(b'\n');
        out.resize(out.len() + column, b' ');
    }
}

fn write_value(v: &Sv, set: &Settings, column: usize, seen: &mut Vec<usize>, out: &mut Vec<u8>) {
    if !v.is_ref() {
        write_scalar(v, out);
        return;
    }
    if seen.contains(&v.addr()) || seen.len() > 200 {
        out.extend_from_slice(b"$VAR1");
        return;
    }
    let class = objects::class_of(v).filter(|_| !matches!(v, Sv::Regex(_)));
    let mut column = column;
    if class.is_some() {
        out.extend_from_slice(b"bless( ");
        column += if set.indent >= 2 { 7 } else { 0 };
    }
    seen.push(v.addr());
    match v {
        Sv::Array(a) => {
            let a = a.borrow();
            out.push(b'[');
            for (i, item) in a.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                new_line(set, column + 2, out);
                write_value(item, set, column + 2, seen, out);
            }
            if !a.is_empty() {
                new_line(set, column, out);
            }
            out.push(b']');
        }
        Sv::Hash(h) => {
            let h = h.borrow();
            let mut keys: Vec<&PStr> = h.keys().collect();
            if set.sort {
                keys.sort();
            }
            out.push(b'{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                new_line(set, column + 2, out);
                let start = out.len();
                write_string(k, out);
                out.extend_from_slice(b" => ");
                let width = if set.indent >= 2 { out.len() - start } else { 0 };
                write_value(h.get(*k).unwrap_or(&Sv::Undef), set, column + 2 + width, seen, out);
            }
            if !h.is_empty() {
                new_line(set, column, out);
            }
            out.push(b'}');
        }
        Sv::Ref(r) => {
            out.push(b'\\');
            write_value(&r.borrow(), set, column + 2, seen, out);
        }
        Sv::Code(_) => out.extend_from_slice(b"sub { \"DUMMY\" }"),
        Sv::Regex(r) => {
            out.extend_from_slice(b"qr/");
            out.extend_from_slice(r.source());
            out.push(b'/');
        }
        v => write_string(&v.to_pstr(), out),
    }
    seen.pop();
    if let Some(c) = class {
        out.extend_from_slice(b", ");
        write_string(&c, out);
        out.extend_from_slice(b" )");
    }
}

fn write_scalar(v: &Sv, out: &mut Vec<u8>) {
    match v {
        Sv::Undef => out.extend_from_slice(b"undef"),
        v => {
            let s = v.to_pstr();
            // (integers of up to 10 characters have no quotes)
            let digits = s.strip_prefix(b"-").unwrap_or(&s);
            let plain = matches!(digits, [b'1'..=b'9', rest @ ..] if rest.len() < 9 && rest.iter().all(u8::is_ascii_digit));
            if plain || s == "0" { out.extend_from_slice(&s) } else { write_string(&s, out) }
        }
    }
}

fn write_string(s: &[u8], out: &mut Vec<u8>) {
    out.push(b'\'');
    for &c in s {
        if matches!(c, b'\'' | b'\\') {
            out.push(b'\\');
        }
        out.push(c);
    }
    out.push(b'\'');
}

#[cfg(test)]
mod tests {
    use super::*;

    /// perl -MData::Dumper -e 'print Dumper({a=>[1,"b"]}, -5, "05")'
    #[test]
    fn nested_data() {
        let mut h = super::super::Hv::new();
        h.insert("a".into(), Sv::list(vec![Sv::Int(1), Sv::str("b")]));
        let got = dump(&[Sv::hash(h), Sv::Int(-5), Sv::str("05")]).to_text();
        let want = "$VAR1 = {\n          'a' => [\n                   1,\n                   'b'\n                 ]\n        };\n\
                    $VAR2 = -5;\n$VAR3 = '05';\n";
        assert_eq!(got, want);
    }
}
