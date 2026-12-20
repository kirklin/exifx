// SPDX-License-Identifier: GPL-3.0-or-later
//! The objects of a PDF file, and the part of `PDF.pm` that parses them.

use crate::engine::{ExifTool, FxIndexMap};
use crate::perl::{num, Hv, PStr, Sv};
use rustc_hash::FxHashMap;
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::ops::Range;
use std::rc::Rc;

/// Limit for objects in objects. (ExifTool has none, but uses no stack for it.)
const MAX_DEPTH: u32 = 200;

/// An object of a PDF file. Copies of an array or dictionary refer to the same one.
#[derive(Clone, Default)]
pub enum Obj {
    /// There is no such object, or it can't be read.
    #[default]
    Undef,
    /// String, name, number, boolean or null, as it is written in the file.
    Plain(PStr),
    /// Reference to an object in the file: "12 0 R".
    Ref(PStr),
    /// An object that consists of nothing but a reference. ExifTool can't follow it, because
    /// it ends up with a reference that refers to itself.
    BadRef,
    Array(ArrayRef),
    Dict(DictRef),
}

/// A shared array.
pub type ArrayRef = Rc<RefCell<Vec<Obj>>>;

/// A dictionary, and the stream that follows it.
#[derive(Default)]
pub struct Dict {
    entries: FxIndexMap<PStr, Obj>,
    /// `_tags`: the keys in the order of the file. A key may be there twice.
    pub tags: Vec<PStr>,
    /// `_stream`: the data of the stream.
    pub stream: Option<PStr>,
    /// `_decrypted`: true if the stream was encrypted, and must be encrypted again when it is
    /// written. False if it isn't encrypted.
    pub decrypted: Option<bool>,
    /// `_filtered`: the filters have been applied to the stream.
    pub filtered: bool,
    /// `_needCrypt`: whether the strings in an entry must be encrypted before writing them.
    /// "*" stands for all other entries.
    pub need_crypt: Option<FxHashMap<PStr, bool>>,
    /// `_entry_size`: size of an entry in a cross-reference stream.
    pub entry_size: f64,
    /// `Index` of a cross-reference stream: the first number and the count of each group of objects.
    pub index: Vec<Number>,
    /// `_table`: numbers and offsets of the objects in an object stream.
    pub table: Vec<Number>,
    /// Entries that have been used as numbers, see [`DictRef::num`].
    numbers: Vec<&'static str>,
}

/// Text of the file that is used as a number. Perl gives a warning if it isn't one, but only when it is
/// used for the first time. (Copies that were made before give another one.)
#[derive(Clone)]
pub struct Number {
    text: Sv,
    is_used: Cell<bool>,
}

impl Number {
    pub fn new(text: impl Into<Sv>) -> Number {
        Number { text: text.into(), is_used: Cell::new(false) }
    }

    /// The number. `op` is the operation in the warning ("addition (+)").
    pub fn get(&self, op: &str) -> f64 {
        if !self.is_used.replace(true) {
            num::numify_warn(&self.text, op);
        }
        self.text.to_num()
    }

    pub fn truthy(&self) -> bool {
        self.text.truthy()
    }
}

/// A shared dictionary.
#[derive(Clone, Default)]
pub struct DictRef(Rc<RefCell<Dict>>);

impl Obj {
    pub fn plain(s: impl Into<PStr>) -> Obj {
        Obj::Plain(s.into())
    }

    pub fn array(items: Vec<Obj>) -> Obj {
        Obj::Array(Rc::new(RefCell::new(items)))
    }

    pub fn is_undef(&self) -> bool {
        matches!(self, Obj::Undef)
    }

    /// `if ($obj)`
    pub fn truthy(&self) -> bool {
        match self {
            Obj::Undef => false,
            Obj::Plain(s) => !matches!(&s[..], b"" | b"0"),
            _ => true,
        }
    }

    /// `Some(self)` if it is true.
    pub fn if_true(self) -> Option<Obj> {
        self.truthy().then_some(self)
    }

    /// Is this the given word or name?
    pub fn is(&self, s: &str) -> bool {
        matches!(self, Obj::Plain(p) if *p == s)
    }

    /// The object as a value for the functions of ExifTool: a reference to a scalar for an
    /// indirect reference.
    pub fn to_sv(&self) -> Sv {
        match self {
            Obj::Undef => Sv::Undef,
            Obj::Plain(s) => Sv::Str(s.clone()),
            Obj::Ref(r) => Sv::bin(r),
            Obj::BadRef => Sv::new_ref(Sv::bin("")),
            Obj::Array(a) => Sv::list(a.borrow().iter().map(Obj::to_sv).collect()),
            Obj::Dict(d) => d.to_sv(),
        }
    }

    /// The object as a string ("SCALAR(0x...)" etc. for anything but a plain value).
    pub fn text(&self) -> PStr {
        self.to_sv().to_pstr()
    }

    /// The object as a number (a large one for anything but a plain value).
    pub fn int(&self) -> i64 {
        self.to_sv().to_int()
    }

    /// The object as a number, with the warning of Perl if it isn't one.
    pub fn num(&self, op: &str) -> f64 {
        num::numify_warn(&self.to_sv(), op).to_num()
    }

    pub fn as_dict(&self) -> Option<&DictRef> {
        match self {
            Obj::Dict(d) => Some(d),
            _ => None,
        }
    }

    /// Copy of the items of an array.
    pub fn items(&self) -> Option<Vec<Obj>> {
        match self {
            Obj::Array(a) => Some(a.borrow().clone()),
            _ => None,
        }
    }
}

impl DictRef {
    pub fn new() -> DictRef {
        DictRef::default()
    }

    pub fn borrow(&self) -> Ref<'_, Dict> {
        self.0.borrow()
    }

    pub fn borrow_mut(&self) -> RefMut<'_, Dict> {
        self.0.borrow_mut()
    }

    /// `$$dict{$key}`
    pub fn get(&self, key: impl AsRef<[u8]>) -> Obj {
        self.0.borrow().entries.get(key.as_ref()).cloned().unwrap_or_default()
    }

    /// An entry as a number. Perl gives a warning if it isn't one, but only when it is used for the
    /// first time. `op` is the operation in this warning ("addition (+)").
    pub fn num(&self, key: &'static str, op: &str) -> f64 {
        let val = self.get(key);
        let numbers = &mut self.borrow_mut().numbers;
        if numbers.contains(&key) {
            return val.to_sv().to_num();
        }
        numbers.push(key);
        val.num(op)
    }

    /// `if ($$dict{$key})`
    pub fn flag(&self, key: &str) -> bool {
        self.get(key).truthy()
    }

    /// `exists $$dict{$key}`
    pub fn contains(&self, key: &[u8]) -> bool {
        self.0.borrow().entries.contains_key(key)
    }

    /// `$$dict{$key} = $val`
    pub fn set(&self, key: impl Into<PStr>, val: Obj) {
        self.0.borrow_mut().entries.insert(key.into(), val);
    }

    /// `push @tags, $key; $$dict{$key} = $val`
    pub fn push(&self, key: PStr, val: Obj) {
        self.0.borrow_mut().tags.push(key.clone());
        self.set(key, val);
    }

    /// `delete $$dict{$key}`
    pub fn remove(&self, key: impl AsRef<[u8]>) {
        self.0.borrow_mut().entries.shift_remove(key.as_ref());
    }

    /// All keys, in no particular order.
    pub fn keys(&self) -> Vec<PStr> {
        self.0.borrow().entries.keys().cloned().collect()
    }

    /// `@{$$dict{_tags}}`
    pub fn tags(&self) -> Vec<PStr> {
        self.0.borrow().tags.clone()
    }

    /// The stream, if it has any data (`if ($$dict{_stream})`).
    pub fn stream(&self) -> Option<PStr> {
        self.0.borrow().stream.clone().filter(|s| !matches!(&s[..], b"" | b"0"))
    }

    pub fn set_stream(&self, data: impl Into<PStr>) {
        self.0.borrow_mut().stream = Some(data.into());
    }

    fn to_sv(&self) -> Sv {
        let d = self.0.borrow();
        let mut h: Hv = d.entries.iter().map(|(k, v)| (k.clone(), v.to_sv())).collect();
        h.insert("_tags".into(), Sv::list(d.tags.iter().map(Sv::from).collect()));
        if let Some(s) = &d.stream {
            h.insert("_stream".into(), s.into());
        }
        Sv::hash(h)
    }
}

/// Gives the next line of the file if an object isn't complete.
pub type NextLine<'a> = &'a mut dyn FnMut() -> Option<PStr>;

/// Take an object from the start of some data, and continue in the file if necessary. The
/// rest of the data isn't changed. (A stream after a dictionary isn't read by this function.)
///
/// @perl Image::ExifTool::PDF::ExtractObject
pub fn parse_object(et: &mut ExifTool, data: &mut PStr, next_line: NextLine) -> Obj {
    parse_nested(et, data, next_line, 0)
}

fn parse_nested(et: &mut ExifTool, data: &mut PStr, next_line: NextLine, depth: u32) -> Obj {
    if depth > MAX_DEPTH {
        return Obj::Undef;
    }
    loop {
        let start = skip_space(data, 0);
        match data.get(start) {
            Some(&c) if is_open(c) => {
                *data = data.slice(start..); // remove leading white space
                let Some(text) = read_to_nested(data, next_line) else { return Obj::Undef };
                return match c {
                    b'[' => parse_array(et, &text, depth),
                    b'<' if text.starts_with(b"<<") => parse_dict(et, text, next_line, depth),
                    // return literal string or hex string without parsing
                    _ => Obj::Plain(text),
                };
            }
            Some(_) => return parse_word(data, start),
            None => {
                let Some(line) = next_line() else { return Obj::Undef };
                *data = [&data[..], &line].concat().into();
            }
        }
    }
}

/// Boolean, number, name, null or indirect reference.
fn parse_word(data: &mut PStr, start: usize) -> Obj {
    let end = word_end(data, start);
    let word = data.slice(start..end);
    *data = data.slice(skip_space(data, end)..);
    // look for an indirect reference
    if word.iter().all(u8::is_ascii_digit) {
        let digits = skip_digits(data, 0);
        let r = skip_space(data, digits);
        if digits > 0 && r > digits && data.get(r) == Some(&b'R') {
            *data = data.slice(r + 1..);
            return Obj::BadRef;
        }
    }
    Obj::Plain(word)
}

/// Items of an array, which is given with its brackets.
fn parse_array(et: &mut ExifTool, text: &PStr, depth: u32) -> Obj {
    let d = text.slice(1..text.len() - 1);
    let mut list = Vec::new();
    let mut pos = 0;
    loop {
        let start = skip_space(&d, pos);
        let Some(&c) = d.get(start) else { break };
        list.push(if is_open(c) {
            // nested dict, array, literal string or hex string
            let Some(mut val) = read_to_nested(&mut d.slice(start..), &mut || None) else { break };
            pos = start + val.len();
            parse_nested(et, &mut val, &mut || None, depth + 1)
        } else {
            word_or_reference(&d, start..word_end(&d, start), &mut pos)
        });
    }
    Obj::array(list)
}

/// Entries of a dictionary, which is given with its brackets. They are not necessarily
/// separated by white space (doh!): "/Tag/Name", "/Tag(string)", "/Tag[array]" etc. are legal!
fn parse_dict(et: &mut ExifTool, text: PStr, next_line: NextLine, depth: u32) -> Obj {
    let dict = DictRef::new();
    let mut d = text;
    let mut pos = 0;
    while let Some((tag, val)) = next_entry(&d, pos) {
        let tag = d.slice(tag);
        let obj = if is_open(d[val.start]) {
            // nested dict, array, literal string or hex string
            d = d.slice(val.start..);
            pos = 0;
            let Some(mut val) = read_to_nested(&mut d, next_line) else { break };
            parse_nested(et, &mut val, &mut || None, depth + 1)
        } else {
            word_or_reference(&d, val, &mut pos)
        };
        if dict.get(&tag).truthy() {
            // duplicate dictionary entries are not allowed
            et.warn([b"Duplicate '", &tag[..], b"' entry in dictionary (ignored)"].concat());
        } else {
            dict.push(tag, obj);
        }
    }
    let empty = dict.borrow().tags.is_empty();
    if empty { Obj::Undef } else { Obj::Dict(dict) }
}

/// Find the next key and the start of its value (all of it if there is no delimiter).
fn next_entry(d: &[u8], mut pos: usize) -> Option<(Range<usize>, Range<usize>)> {
    loop {
        let start = pos + d.get(pos..)?.iter().position(|&b| b == b'/')? + 1;
        let is_key = |b: &u8| !is_space(*b) && !b"/[]()<>{}".contains(b);
        let mut end = start + d[start..].iter().take_while(|b| is_key(b)).count();
        let mut val = skip_space(d, end);
        if val == d.len() && end > start + 1 {
            // (the last character of the key if nothing else is left)
            end -= 1;
            val = end;
        }
        if end > start && val < d.len() {
            return Some((start..end, val..word_end(d, val)));
        }
        pos = start;
    }
}

/// A value without delimiters, or an indirect reference if two more words follow. `pos` is
/// set to its end.
fn word_or_reference(d: &PStr, word: Range<usize>, pos: &mut usize) -> Obj {
    *pos = word.end;
    if d[word.start].is_ascii_digit() {
        let num2 = skip_space(d, word.end);
        let num2_end = skip_digits(d, num2);
        let r = skip_space(d, num2_end);
        if num2 > word.end && num2_end > num2 && r > num2_end && d.get(r) == Some(&b'R') {
            *pos = r + 1;
            return Obj::Ref([&d[word], b" ", &d[num2..num2_end], b" R"].concat().into());
        }
    }
    Obj::Plain(d.slice(word))
}

/// White space in a regular expression (`\s`).
pub fn is_space(b: u8) -> bool {
    matches!(b, b'\t'..=b'\r' | b' ')
}

fn skip_space(d: &[u8], pos: usize) -> usize {
    pos + d[pos..].iter().take_while(|b| is_space(**b)).count()
}

fn skip_digits(d: &[u8], pos: usize) -> usize {
    pos + d[pos..].iter().take_while(|b| b.is_ascii_digit()).count()
}

/// End of a word that starts at a position (`\S[^[(/<>\s]*`).
fn word_end(d: &[u8], start: usize) -> usize {
    let more = |b: &&u8| !is_space(**b) && !b"[(/<>".contains(b);
    start + 1 + d[start + 1..].iter().take_while(more).count()
}

/// Is this the start of an object that ends with a delimiter?
fn is_open(b: u8) -> bool {
    matches!(b, b'<' | b'[' | b'(')
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Delim {
    String,
    StringEnd,
    Array,
    ArrayEnd,
    Hex,
    HexEnd,
    Dict,
    DictEnd,
    Comment,
}

impl Delim {
    /// Delimiter at a position, and its length.
    fn at(d: &[u8], pos: usize) -> Option<(Delim, usize)> {
        let c = d[pos];
        let double = d.get(pos + 1) == Some(&c);
        Some(match c {
            b'(' => (Delim::String, 1),
            b')' => (Delim::StringEnd, 1),
            b'[' => (Delim::Array, 1),
            b']' => (Delim::ArrayEnd, 1),
            b'<' if double => (Delim::Dict, 2),
            b'<' => (Delim::Hex, 1),
            b'>' if double => (Delim::DictEnd, 2),
            b'>' => (Delim::HexEnd, 1),
            b'%' => (Delim::Comment, 1),
            _ => return None,
        })
    }

    /// The matching delimiter at the end.
    fn closing(self) -> Option<Delim> {
        Some(match self {
            Delim::String => Delim::StringEnd,
            Delim::Array => Delim::ArrayEnd,
            Delim::Hex => Delim::HexEnd,
            Delim::Dict => Delim::DictEnd,
            _ => return None,
        })
    }
}

/// Take everything up to and including the matching delimiter from the start of some data.
/// Comments are removed. `None` if there is no matching delimiter.
///
/// @perl Image::ExifTool::PDF::ReadToNested
fn read_to_nested(data: &mut PStr, next_line: NextLine) -> Option<PStr> {
    // copy of the data, if it had to be changed
    let mut copy: Option<Vec<u8>> = None;
    // closing delimiter list, most deeply nested last
    let mut open: Vec<Delim> = Vec::new();
    let mut start = 0; // where the search started
    let mut pos = 0;
    loop {
        let d = copy.as_deref().unwrap_or(data);
        if pos >= d.len() {
            // must read some more data
            let line = next_line()?;
            let v = copy.get_or_insert_with(|| data.to_vec());
            start = v.len();
            pos = start;
            v.extend_from_slice(&line);
            continue;
        }
        let Some((delim, len)) = Delim::at(d, pos) else {
            pos += 1;
            continue;
        };
        let escapes = d[start..pos].iter().rev().take_while(|b| **b == b'\\').count();
        let at = pos;
        pos += len;
        start = pos;
        // are we in a literal string?
        if open.last() == Some(&Delim::StringEnd) {
            // ignore escaped delimiters (preceded by odd number of \'s), and all delimiters
            // but unescaped round brackets
            if escapes % 2 == 1 || !matches!(delim, Delim::String | Delim::StringEnd) {
                continue;
            }
        } else if delim == Delim::Comment {
            // remove everything from '%' up to but not including newline
            let end = d[pos..].iter().position(|b| *b == b'\n').map_or(d.len(), |n| pos + n);
            copy.get_or_insert_with(|| data.to_vec()).drain(at..end);
            pos = at;
            start = at;
            continue;
        }
        if let Some(close) = delim.closing() {
            open.push(close);
            continue;
        }
        if open.last() != Some(&delim) {
            // handle the case where we find a ">>>" and interpret it
            // as ">> >" instead of "> >>"
            if delim != Delim::DictEnd || open.last() != Some(&Delim::HexEnd) {
                continue;
            }
            pos -= 1;
            start = pos;
        }
        open.pop();
        if open.is_empty() {
            if let Some(v) = copy {
                *data = v.into();
            }
            let text = data.slice(..pos);
            *data = data.slice(pos..);
            return Some(text);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Text for an object, to compare it.
    pub fn show(obj: &Obj) -> String {
        match obj {
            Obj::Undef => "undef".into(),
            Obj::Plain(s) => s.to_text().into_owned(),
            Obj::Ref(r) => format!("&{r}"),
            Obj::BadRef => "REF".into(),
            Obj::Array(a) => format!("[{}]", a.borrow().iter().map(show).collect::<Vec<_>>().join("|")),
            Obj::Dict(d) => {
                let item = |t: &PStr| format!("{t}={}", show(&d.get(t)));
                format!("{{{}}}", d.tags().iter().map(item).collect::<Vec<_>>().join("|"))
            }
        }
    }

    /// Lines as they are read from a file, the object, and what is left (made with Perl)
    #[rustfmt::skip]
    const OBJECTS: &[(&[&str], &str, &str)] = &[
        (&["  123 456 endobj\n"], "123", "456 endobj\n"),
        (&["12 0 R\n"], "REF", "\n"),
        (&["12\n0 R rest"], "REF", " rest"),
        (&["true>>\n"], "true", ">>\n"),
        (&["/Name/Next"], "/Name", "/Next"),
        (&["null"], "null", ""),
        (&["-1.5]"], "-1.5]", ""),
        (&["\n", "  \n", "(string) x\n"], "(string)", " x\n"),
        (&["(a(b)c\\)d\\\\)e"], "(a(b)c\\)d\\\\)", "e"),
        (&["(a\n", "b\n", "c)\n"], "(a\nb\nc)", "\n"),
        (&["(100% [of <it)."], "(100% [of <it)", "."),
        (&["<48 65\n6c>>>"], "<48 65\n6c>", ">>"),
        (&["[1 2 R 3 4 5 R (x)/N<41>[ 6 ]<</A 1>>true false]!"], "[&1 2 R|3|&4 5 R|(x)|/N|<41>|[6]|{A=1}|true|false]", "!"),
        (&["[ 0 0 612.0 792 ]"], "[0|0|612.0|792]", ""),
        (&["[]"], "[]", ""),
        (&["[12abc 0 R 7 0 RG >]"], "[&12abc 0 R|&7 0 R|G|>]", ""),
        (&["[ % comment ]\n 1 %another\n 2 ]"], "[1|2]", ""),
        (&["<< /A 1/B(x)/C[1 2]/D/E/F<</G 3 0 R>>/H 4 0 R /I true>>\nstream"], "{A=1|B=(x)|C=[1|2]|D=/E|F={G=&3 0 R}|H=&4 0 R|I=true}", "\nstream"),
        (&["<</A<41>>>"], "{A=<41>}", ""),
        (&["<</A 1 /A 2 /B 0 /B 3 /C () /C (x)>>"], "{A=1|B=3|B=3|C=()}", ""),
        (&["<</A /B>>"], "{A=/B}", ""),
        (&["<</A>>"], "{A=>}", ""),
        (&["<<>>"], "undef", ""),
        (&["<< 1 2 >>"], "undef", ""),
        (&["<<\n", "/A % comment\n", "(b % c)\n", ">>\n"], "{A=(b % c)}", "\n"),
        (&["<</A [ (x) >>\n", "] >>\n"], "{A=[(x)|>|>]}", "\n"),
        (&["<</A\\(b)/C d>>"], "{A\\=(b)|C=d}", ""),
        (&["<</A#20B {x}/C}y /D z>>"], "{A#20B={x}|C=}y|D=z}", ""),
        (&["<</Tag%comment\n/Value/X [%(\n1]>>"], "{Tag=/Value|X=[1]}", ""),
        (&["(unfinished"], "undef", ""),
        (&["(unfinished\n", "more\n"], "undef", ""),
        (&["<</A 1"], "undef", ""),
        (&["[(a) <41"], "undef", ""),
        (&[">>"], ">", ">"),
        (&["] x"], "]", "x"),
        (&[")"], ")", ""),
        (&["{ 1 }"], "{", "1 }"),
        (&["\x0b\x0c12\t0\r\nR"], "REF", ""),
        (&["<< /A 1 0 R/B 2 0  R/C 3 0/D 4 0 X >>"], "{A=&1 0 R|B=&2 0 R|C=3|D=4}", ""),
        (&["<</A(\\()/B(\\\\)/C(\\\\\\))>>"], "{A=(\\()|B=(\\\\)|C=(\\\\\\))}", ""),
        (&["% comment\n12"], "%", "comment\n12"),
        (&["<</A 1>> >>"], "{A=1}", " >>"),
        (&["<<//A 1/ B 2>>"], "{A=1}", ""),
        (&["[<</A 1>><</B[2 0 R]>>]"], "[{A=1}|{B=[&2 0 R]}]", ""),
        (&["<</A<</B<</C[[1][2 3]]>>>>>>"], "{A={B={C=[[1]|[2|3]]}}}", ""),
    ];

    #[test]
    fn objects() {
        let mut et = ExifTool::new();
        for (lines, expected, rest) in OBJECTS {
            let mut lines = lines.iter().map(|s| PStr::from(*s));
            let mut data = lines.next().unwrap_or_default();
            let obj = parse_object(&mut et, &mut data, &mut || lines.next());
            assert_eq!(show(&obj), *expected);
            if !obj.is_undef() {
                assert_eq!(data, *rest, "after {expected}");
            }
        }
    }

    #[test]
    fn deeply_nested() {
        let mut et = ExifTool::new();
        for (a, b) in [("[", "]"), ("<</A ", ">>")] {
            let mut data = PStr::from(a.repeat(2000) + &b.repeat(2000));
            parse_object(&mut et, &mut data, &mut || None);
            assert_eq!(data, "");
        }
    }
}
