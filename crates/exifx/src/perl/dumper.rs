// SPDX-License-Identifier: GPL-3.0-or-later
//! `Data::Dumper`: values as Perl code. (The rest of the module is its original source.)

use super::{modules, objects, symtab, CodeRef, PStr, Sv};
use crate::engine::ExifTool;
use rustc_hash::FxHashMap;

/// Settings of `Data::Dumper`: variables of that package, or members of an object.
struct Settings {
    indent: i64,
    terse: bool,
    use_qq: bool,
    quote_keys: bool,
    trailing_comma: bool,
    deep_copy: bool,
    max_depth: usize,
    pad: PStr,
    pair: PStr,
    var_name: PStr,
    sort: Sv,
}

impl Settings {
    /// `var` gives the value of a setting by its name.
    fn new(var: impl Fn(&str) -> Sv) -> Settings {
        let or = |name: &str, default: Sv| var(name).defined().unwrap_or(default);
        Settings {
            indent: or("Indent", 2.into()).to_int(),
            terse: var("Terse").truthy(),
            use_qq: var("Useqq").truthy(),
            quote_keys: or("Quotekeys", 1.into()).truthy(),
            trailing_comma: var("Trailingcomma").truthy(),
            deep_copy: var("Deepcopy").truthy(),
            max_depth: usize::try_from(var("Maxdepth").to_int()).unwrap_or(0),
            pad: or("Pad", "".into()).to_pstr(),
            pair: or("Pair", " => ".into()).to_pstr(),
            var_name: or("Varname", "VAR".into()).to_pstr(),
            sort: var("Sortkeys"),
        }
    }

    fn global() -> Settings {
        Settings::new(|name| symtab::glob(format!("Data::Dumper::{name}").as_bytes()).get())
    }

    fn separator(&self) -> &'static [u8] {
        if self.indent > 0 { b"\n" } else { b"" }
    }
}

/// `Data::Dumper->Dump(\@values, \@names)`: the texts of the values
pub fn dump(et: &mut ExifTool, values: Option<&Sv>, names: Option<&Sv>) -> Vec<Sv> {
    let list = |v: Option<&Sv>| v.and_then(|v| v.as_list().map(|l| l.clone())).unwrap_or_default();
    write_all(et, &Settings::global(), &list(values), &list(names)).into_iter().map(Sv::from).collect()
}

/// `$object->Dump`: the texts of the values. The object has the settings as members, and the values and their
/// names in `todump` and `names`.
pub fn dump_object(et: &mut ExifTool, object: &Sv) -> Vec<Sv> {
    let list = |name: &str| object.get(name).as_list().map(|l| l.clone()).unwrap_or_default();
    let set = Settings::new(|name| object.get(&name.to_lowercase()));
    write_all(et, &set, &list("todump"), &list("names")).into_iter().map(Sv::from).collect()
}

fn write_all(et: &mut ExifTool, set: &Settings, values: &[Sv], names: &[Sv]) -> Vec<Vec<u8>> {
    let mut dumper = Dumper { et, set, seen: FxHashMap::default(), out: Vec::new() };
    let mut all = Vec::new();
    for (i, v) in values.iter().enumerate() {
        let name = variable_name(set, v, names.get(i), i + 1);
        let column = if set.indent >= 2 && !set.terse { name.len() + 3 } else { 0 };
        dumper.value(v, &name, column, 0);
        let text = std::mem::take(&mut dumper.out);
        let text = if set.terse { text } else { [&name[..], b" = ", &text, b";"].concat() };
        all.push([&set.pad[..], &text, set.separator()].concat());
    }
    all
}

/// The name of a variable with its sigil: "$VAR1" or "@list". A name that starts with "*" gets the sigil for the
/// type of the value.
fn variable_name(set: &Settings, v: &Sv, name: Option<&Sv>, number: usize) -> Vec<u8> {
    match name.filter(|n| n.is_defined()).map(Sv::to_pstr) {
        Some(name) if name.first() == Some(&b'*') => {
            let sigil = match v {
                Sv::Array(_) => b'@',
                Sv::Hash(_) => b'%',
                Sv::Code(_) => b'*',
                _ => b'$',
            };
            [&[sigil], &name[1..]].concat()
        }
        Some(name) if name.first() == Some(&b'$') => name.to_vec(),
        Some(name) => [b"$", &name[..]].concat(),
        None => [b"$", &set.var_name[..], number.to_string().as_bytes()].concat(),
    }
}

struct Dumper<'a> {
    et: &'a mut ExifTool,
    set: &'a Settings,
    /// What has been written, and its name.
    seen: FxHashMap<usize, Vec<u8>>,
    out: Vec<u8>,
}

impl Dumper<'_> {
    /// Start a line: `column` is where the outermost value starts, `level` counts the values around this one.
    fn new_line(&mut self, column: usize, level: usize) {
        self.out.extend_from_slice(self.set.separator());
        self.out.extend_from_slice(&self.set.pad);
        let indent = if self.set.indent > 0 { 2 * level } else { 0 };
        self.out.resize(self.out.len() + column + indent, b' ');
    }

    fn value(&mut self, v: &Sv, name: &[u8], column: usize, level: usize) {
        if !v.is_ref() {
            self.scalar(v);
            return;
        }
        if self.is_seen(v, name) {
            return;
        }
        if self.set.max_depth > 0 && level >= self.set.max_depth || level > 1000 {
            write_string(&objects::text(v), &mut self.out);
            return;
        }
        let class = objects::class_of(v).filter(|_| !matches!(v, Sv::Regex(_)));
        let mut column = column;
        if class.is_some() {
            self.out.extend_from_slice(b"bless( ");
            column += if self.set.indent >= 2 { 7 } else { 0 };
        }
        // (the content of a restricted hash is in another one)
        let v = &match v {
            Sv::Hash(h) => Sv::Hash(modules::restricted::content(h)),
            v => v.clone(),
        };
        match v {
            Sv::Array(a) => {
                let list = a.borrow().clone();
                self.array(&list, name, column, level);
            }
            Sv::Hash(_) => self.hash(v, name, column, level),
            Sv::Ref(r) => {
                let inner = r.borrow().clone();
                let is_object = class.is_some();
                self.out.extend_from_slice(if is_object { b"do{\\(my $o = " } else { b"\\" });
                self.value(&inner, &[b"${", name, b"}"].concat(), column, level + 1);
                self.out.extend_from_slice(if is_object { b")}" } else { b"" });
            }
            Sv::Code(_) => self.out.extend_from_slice(b"sub { \"DUMMY\" }"),
            Sv::Regex(r) => {
                let text = v.to_pstr();
                let flags = text.strip_prefix(b"(?^").and_then(|t| t.split(|&c| c == b':').next()).unwrap_or_default();
                self.out.extend([b"qr/", &r.source()[..], b"/", flags].concat());
            }
            v => write_string(&v.to_pstr(), &mut self.out),
        }
        if let Some(class) = class {
            self.out.extend_from_slice(b", ");
            write_string(&class, &mut self.out);
            self.out.extend_from_slice(b" )");
        }
        if self.set.deep_copy {
            self.seen.remove(&v.addr()); // (write it once more if it is in another place)
        }
    }

    /// Write the name of a value that has been written before. Otherwise its name is saved.
    fn is_seen(&mut self, v: &Sv, name: &[u8]) -> bool {
        let sigil = name.first().copied().filter(|s| matches!(s, b'@' | b'%'));
        if let Some(other) = self.seen.get(&v.addr()) {
            match sigil {
                Some(s) if other.starts_with(&[b'\\', s]) => self.out.extend_from_slice(&other[1..]),
                Some(s) => self.out.extend([&[s, b'{'], &other[..], b"}"].concat()),
                None => self.out.extend_from_slice(other),
            }
            return true;
        }
        let name = match (sigil, v) {
            (Some(_), _) => [b"\\", name].concat(),
            (None, Sv::Code(_)) if name.first() == Some(&b'*') => [b"\\&", &name[1..]].concat(),
            _ => name.to_vec(),
        };
        self.seen.insert(v.addr(), name);
        false
    }

    fn array(&mut self, list: &[Sv], name: &[u8], column: usize, level: usize) {
        let is_variable = name.first() == Some(&b'@');
        self.out.push(if is_variable { b'(' } else { b'[' });
        let name = element_prefix(name, b"[");
        for (i, item) in list.iter().enumerate() {
            if self.set.indent >= 3 {
                self.new_line(column, level + 1);
                self.out.extend(format!("#{i}").bytes());
            }
            self.new_line(column, level + 1);
            self.value(item, &[&name[..], format!("{i}]").as_bytes()].concat(), column, level + 1);
            self.comma(i + 1 == list.len());
        }
        if !list.is_empty() {
            self.new_line(column, level);
        }
        self.out.push(if is_variable { b')' } else { b']' });
    }

    fn hash(&mut self, v: &Sv, name: &[u8], column: usize, level: usize) {
        let is_variable = name.first() == Some(&b'%');
        self.out.push(if is_variable { b'(' } else { b'{' });
        let name = element_prefix(name, b"{");
        let keys = self.keys(v);
        for (i, key) in keys.iter().enumerate() {
            let mut text = Vec::new();
            if !self.set.quote_keys && !needs_quotes(key) {
                text.extend_from_slice(key);
            } else if self.set.use_qq {
                write_characters(key, true, &mut text);
            } else {
                write_string(key, &mut text);
            }
            self.new_line(column, level + 1);
            self.out.extend_from_slice(&text);
            self.out.extend_from_slice(&self.set.pair);
            let column = column + if self.set.indent >= 2 { text.len() + 4 } else { 0 };
            let item = v.as_hash().and_then(|h| h.get(key).cloned()).unwrap_or_default();
            self.value(&item, &[&name[..], &text, b"}"].concat(), column, level + 1);
            self.comma(i + 1 == keys.len());
        }
        if !keys.is_empty() {
            self.new_line(column, level);
        }
        self.out.push(if is_variable { b')' } else { b'}' });
    }

    fn comma(&mut self, is_last: bool) {
        if !is_last || self.set.trailing_comma && self.set.indent >= 1 {
            self.out.push(b',');
        }
    }

    /// The keys of a hash: `Sortkeys` can be a function that returns a list of them.
    fn keys(&mut self, v: &Sv) -> Vec<PStr> {
        if let Sv::Code(code @ CodeRef::Perl(_)) = &self.set.sort {
            let list = self.et.call_uncaught(code, &mut [v.clone()]).unwrap_or_default();
            return list.as_list().map(|l| l.iter().map(Sv::to_pstr).collect()).unwrap_or_default();
        }
        let mut keys: Vec<PStr> = v.as_hash().map(|h| h.keys().cloned().collect()).unwrap_or_default();
        if self.set.sort.truthy() {
            keys.sort();
        }
        keys
    }

    fn scalar(&mut self, v: &Sv) {
        let s = v.to_pstr();
        match v {
            Sv::Undef => self.out.extend_from_slice(b"undef"),
            Sv::Glob(g) => {
                let name = g.name.strip_prefix(b"main").filter(|n| n.starts_with(b"::")).unwrap_or(&g.name);
                self.out.extend([b"*", name].concat());
            }
            // (integers of up to 10 characters have no quotes, but strings do even if they look the same)
            Sv::Int(_) | Sv::Uint(_) if s.len() <= 10 => self.out.extend_from_slice(&s),
            _ if self.set.use_qq && is_decimal(&s) => self.out.extend_from_slice(&s),
            _ if self.set.use_qq => write_characters(&s, true, &mut self.out),
            _ => write_string(&s, &mut self.out),
        }
    }
}

/// The start of the name of an element: "$VAR1->[", "$VAR1->[0]{" or "$list[".
fn element_prefix(name: &[u8], bracket: &[u8]) -> Vec<u8> {
    if let [b'@' | b'%', rest @ ..] = name {
        return [b"$", rest, bracket].concat();
    }
    let is_element = matches!(name.last(), Some(b']' | b'}'));
    let is_dereferenced = name.len() > 4 && (name[1] == b'{' || name[0] == b'\\' && name[2] == b'{');
    let arrow: &[u8] = if !is_element || is_dereferenced { b"->" } else { b"" };
    [name, arrow, bracket].concat()
}

/// An integer that has the same value on all computers.
fn is_decimal(s: &[u8]) -> bool {
    let digits = s.strip_prefix(b"-").unwrap_or(s);
    s == b"0" || matches!(digits, [b'1'..=b'9', rest @ ..] if rest.len() < 9 && rest.iter().all(u8::is_ascii_digit))
}

/// Does this key of a hash need quotes if `Quotekeys` is off?
fn needs_quotes(key: &[u8]) -> bool {
    let is_word = key.first().is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        && key.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_');
    !is_word && !is_decimal(key)
}

/// A string in single quotes, or in double quotes if it has characters that aren't bytes.
fn write_string(s: &PStr, out: &mut Vec<u8>) {
    if s.is_utf8() && !s.is_ascii() {
        return write_characters(s, false, out);
    }
    out.push(b'\'');
    for &c in s.iter() {
        if matches!(c, b'\'' | b'\\') {
            out.push(b'\\');
        }
        out.push(c);
    }
    out.push(b'\'');
}

/// A string in double quotes, for the `Useqq` option or because it has characters that aren't bytes. Those are written
/// as numbers. Control characters only have names with `Useqq`.
fn write_characters(s: &PStr, use_qq: bool, out: &mut Vec<u8>) {
    out.push(b'"');
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        let c = match u8::try_from(c) {
            Ok(c) if c.is_ascii() || !s.is_utf8() => c,
            _ => {
                out.extend(format!("\\x{{{c:x}}}").bytes());
                continue;
            }
        };
        match c {
            b'\\' | b'"' | b'$' | b'@' => out.extend([b'\\', c]),
            _ if !use_qq => out.push(c),
            b'\n' => out.extend(b"\\n"),
            b'\r' => out.extend(b"\\r"),
            b'\t' => out.extend(b"\\t"),
            b'\x08' => out.extend(b"\\b"),
            b'\x07' => out.extend(b"\\a"),
            b'\x0c' => out.extend(b"\\f"),
            b'\x1b' => out.extend(b"\\e"),
            b' '..=b'~' => out.push(c),
            // (all digits if a digit follows)
            _ if chars.peek().is_some_and(|c| (0x30..=0x39).contains(c)) => out.extend(format!("\\{c:03o}").bytes()),
            _ => out.extend(format!("\\{c:o}").bytes()),
        }
    }
    out.push(b'"');
}

#[cfg(test)]
mod tests {
    use super::*;

    /// perl -MData::Dumper -e 'print Dumper({a=>[1,"b"]}, -5, "05", "5")'
    #[test]
    fn nested_data() {
        let mut h = super::super::Hv::new();
        h.insert("a".into(), Sv::list(vec![Sv::Int(1), Sv::str("b")]));
        let et = &mut ExifTool::without_tables();
        let values = Sv::list(vec![Sv::hash(h), Sv::Int(-5), Sv::str("05"), Sv::str("5")]);
        let got = Sv::join("", &dump(et, Some(&values), None)).to_text().into_owned();
        let want = "$VAR1 = {\n          'a' => [\n                   1,\n                   'b'\n                 ]\n\
                    \x20       };\n$VAR2 = -5;\n$VAR3 = '05';\n$VAR4 = '5';\n";
        assert_eq!(got, want);
    }

    /// The expected texts are those of the C code of Data::Dumper.
    #[test]
    fn strings_of_characters() {
        let write = |s: &str, is_utf8: bool, use_qq: bool| {
            let mut out = Vec::new();
            let s = PStr::from(s).with_utf8(is_utf8);
            if use_qq { write_characters(&s, true, &mut out) } else { write_string(&s, &mut out) }
            String::from_utf8(out).unwrap()
        };
        assert_eq!(write("a'b\\", false, false), r"'a\'b\\'");
        assert_eq!(write("a'b\\", true, false), r"'a\'b\\'");
        assert_eq!(write("\u{e9}$'\u{263a}\n", true, false), "\"\\x{e9}\\$'\\x{263a}\n\"");
        assert_eq!(write("\u{100}\n\u{1}2", true, true), r#""\x{100}\n\0012""#);
        assert_eq!(write("\u{e9}", false, true), r#""\303\251""#);
    }

    #[test]
    fn names_of_elements() {
        let prefix = |name: &str| String::from_utf8_lossy(&element_prefix(name.as_bytes(), b"[")).into_owned();
        assert_eq!(prefix("$VAR1"), "$VAR1->[");
        assert_eq!(prefix("$VAR1->[0]"), "$VAR1->[0][");
        assert_eq!(prefix("@list"), "$list[");
        assert_eq!(prefix("${$VAR1}"), "${$VAR1}->[");
    }
}
