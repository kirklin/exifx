// SPDX-License-Identifier: GPL-3.0-or-later
//! Compiles the text files under `data/` (written by `tools/extract.pl`) into
//! one compact binary that is embedded in the library. See `src/data.rs` for the
//! reader; the two must agree on the layout.
//!
//! The modules of Perl's library in `data/perl` (written by `tools/perl_modules.pl`), and those of exifx in
//! `src/perl/lib`, are packed into one archive. `src/perl/modules/archive.rs` reads it.

use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::{env, fs};

const UNDEF: u32 = 0;
const INT: u32 = 1;
const NUM: u32 = 2;
const STR: u32 = 3;
const LIST: u32 = 4;
const HASH: u32 = 5;
const CODE: u32 = 6;
const SUB: u32 = 7;
const SCALAR: u32 = 8;
const GLOB: u32 = 9;
const UINT: u32 = 10;

/// Perl data as read from the text files.
enum Data {
    Undef,
    Int(i64),
    /// Integer above `i64::MAX`
    Uint(u64),
    Num(f64),
    Str(Vec<u8>),
    List(Vec<Data>),
    Hash(Vec<(Vec<u8>, Data)>),
    Code(String),
    Sub(String),
    Scalar(Box<Data>),
    Glob(String),
    Ref(Vec<Vec<u8>>),
}

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("data");
    println!("cargo::rerun-if-changed={}", root.display());
    println!("cargo::rerun-if-changed=build.rs");

    let mut files = Vec::new();
    collect(&root, &mut files);
    files.sort();
    let mut roots: BTreeMap<Vec<u8>, Data> = BTreeMap::new();
    for f in &files {
        println!("cargo::rerun-if-changed={}", f.display());
        load(f, &mut roots);
    }
    let blob = Writer::new(&roots).finish();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("data.bin"), blob).unwrap();

    let own = root.with_file_name("src").join("perl/lib");
    println!("cargo::rerun-if-changed={}", own.display());
    fs::write(out.join("perl.bin"), archive(&root.join("perl"), &own)).unwrap();
}

/// Pack the modules written in Perl: the size of the index, the index with a line for each file (name, a tab and its
/// size), and the compressed contents of all files.
fn archive(library: &Path, own: &Path) -> Vec<u8> {
    // (some modules aren't UTF-8)
    let read = |p: PathBuf| {
        let mut data = fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        data.retain(|b| *b != b'\r');
        data
    };
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (dir, list) in [(own, read(own.join("order.txt"))), (library, read(library.join("order.txt")))] {
        let list = String::from_utf8(list).unwrap();
        files.extend(list.lines().map(|name| (name.to_string(), read(dir.join(name)))));
    }
    let index: String = files.iter().map(|(name, text)| format!("{name}\t{}\n", text.len())).collect();
    let text: Vec<u8> = files.into_iter().flat_map(|(_, text)| text).collect();
    let mut out = (index.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(index.as_bytes());
    let params = brotli::enc::BrotliEncoderParams { quality: 11, lgwin: 22, ..Default::default() };
    brotli::BrotliCompress(&mut text.as_slice(), &mut out, &params).unwrap();
    out
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let p = e.unwrap().path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "jsonl") {
            out.push(p);
        }
    }
}

fn load(path: &Path, roots: &mut BTreeMap<Vec<u8>, Data>) {
    let text = fs::read_to_string(path).unwrap();
    let mut name: Vec<u8> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let v: Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{}:{}: {e}", path.display(), i + 1));
        let mut add = |sigil: &str, n: &Value, d: Data| {
            name = format!("{sigil}{}", n.as_str().unwrap()).into_bytes();
            assert!(roots.insert(name.clone(), d).is_none(), "duplicate {n}");
        };
        match v {
            Value::Object(o) => {
                if let Some(n) = o.get("hash") {
                    add("", n, Data::Hash(Vec::new()));
                } else if let Some(n) = o.get("array") {
                    add("@", n, Data::List(Vec::new()));
                } else {
                    add("$", &o["scalar"], data(&o["value"]));
                }
            }
            Value::Array(a) => match roots.get_mut(&name).unwrap() {
                Data::Hash(h) => h.push((bytes(&a[0]), data(&a[1]))),
                Data::List(l) => l.push(data(&a[0])),
                _ => panic!("{}:{}: unexpected entry", path.display(), i + 1),
            },
            _ => panic!("{}:{}: unexpected value", path.display(), i + 1),
        }
    }
}

/// A byte string: JSON text, or `{"$bin": ...}` with one character per byte.
fn bytes(v: &Value) -> Vec<u8> {
    match v {
        Value::String(s) => s.clone().into_bytes(),
        Value::Object(o) => latin1(&o["$bin"]),
        _ => panic!("bad string {v}"),
    }
}

fn latin1(v: &Value) -> Vec<u8> {
    v.as_str().unwrap().chars().map(|c| u8::try_from(u32::from(c)).unwrap()).collect()
}

fn data(v: &Value) -> Data {
    match v {
        Value::Null => Data::Undef,
        Value::Bool(_) => panic!("unexpected boolean"),
        Value::Number(n) => match (n.as_i64(), n.as_u64()) {
            (Some(i), _) => Data::Int(i),
            (_, Some(u)) => Data::Uint(u),
            _ => Data::Num(n.as_f64().unwrap()),
        },
        Value::String(s) => Data::Str(s.clone().into_bytes()),
        Value::Array(a) => Data::List(a.iter().map(data).collect()),
        Value::Object(o) => {
            if o.len() == 1 {
                let (k, x) = o.iter().next().unwrap();
                let text = || x.as_str().unwrap().to_string();
                match k.as_str() {
                    "$code" => return Data::Code(text()),
                    "$sub" => return Data::Sub(text()),
                    "$glob" => return Data::Glob(text()),
                    "$scalar" => return Data::Scalar(Box::new(data(x))),
                    "$bin" => return Data::Str(latin1(x)),
                    "$ref" => return Data::Ref(x.as_array().unwrap().iter().map(bytes).collect()),
                    "$hash" => {
                        let pairs = x.as_array().unwrap();
                        return Data::Hash(pairs.iter().map(|p| (bytes(&p[0]), data(&p[1]))).collect());
                    }
                    k if k.starts_with('$') => panic!("unknown marker {k}"),
                    _ => {}
                }
            }
            Data::Hash(o.iter().map(|(k, x)| (k.clone().into_bytes(), data(x))).collect())
        }
    }
}

struct Writer<'a> {
    roots: &'a BTreeMap<Vec<u8>, Data>,
    out: Vec<u8>,
    strings: HashMap<Vec<u8>, u32>,
    scalars: HashMap<(u32, u64), u32>,
    /// Offsets of containers already written, by address of the source data.
    done: HashMap<*const Data, u32>,
}

impl<'a> Writer<'a> {
    fn new(roots: &'a BTreeMap<Vec<u8>, Data>) -> Writer<'a> {
        Writer {
            roots,
            out: vec![0; 16],
            strings: HashMap::new(),
            scalars: HashMap::new(),
            done: HashMap::new(),
        }
    }

    fn finish(mut self) -> Vec<u8> {
        let mut index = Vec::new();
        for (name, d) in self.roots {
            index.push((self.string(name), self.node(d)));
        }
        let start = self.out.len() as u32;
        for (s, n) in &index {
            self.word(*s);
            self.word(*n);
        }
        self.put(0, u32::from_le_bytes(*b"EXD1"));
        self.put(4, index.len() as u32);
        self.put(8, start);
        self.out
    }

    fn word(&mut self, w: u32) {
        self.out.extend_from_slice(&w.to_le_bytes());
    }

    fn put(&mut self, at: usize, w: u32) {
        self.out[at..at + 4].copy_from_slice(&w.to_le_bytes());
    }

    fn string(&mut self, s: &[u8]) -> u32 {
        if let Some(&o) = self.strings.get(s) {
            return o;
        }
        let o = self.out.len() as u32;
        self.word(s.len() as u32);
        self.out.extend_from_slice(s);
        while !self.out.len().is_multiple_of(4) {
            self.out.push(0);
        }
        self.strings.insert(s.to_vec(), o);
        o
    }

    fn scalar(&mut self, kind: u32, v: u64, words: usize) -> u32 {
        if let Some(&o) = self.scalars.get(&(kind, v)) {
            return o;
        }
        let o = self.out.len() as u32;
        self.word(kind);
        if words > 0 {
            self.word(v as u32);
        }
        if words > 1 {
            self.word((v >> 32) as u32);
        }
        self.scalars.insert((kind, v), o);
        o
    }

    fn named(&mut self, kind: u32, s: &[u8]) -> u32 {
        let o = self.string(s);
        self.scalar(kind, u64::from(o), 1)
    }

    fn node(&mut self, d: &'a Data) -> u32 {
        match d {
            Data::Undef => self.scalar(UNDEF, 0, 0),
            Data::Int(i) => self.scalar(INT, *i as u64, 2),
            Data::Uint(u) => self.scalar(UINT, *u, 2),
            Data::Num(n) => self.scalar(NUM, n.to_bits(), 2),
            Data::Str(s) => self.named(STR, s),
            Data::Code(s) => self.named(CODE, s.as_bytes()),
            Data::Sub(s) => self.named(SUB, s.as_bytes()),
            Data::Glob(s) => self.named(GLOB, s.as_bytes()),
            Data::Ref(path) => self.node(self.resolve(path)),
            Data::Scalar(x) => self.container(d, SCALAR, &[&**x], None),
            Data::List(l) => self.container(d, LIST, &l.iter().collect::<Vec<_>>(), None),
            Data::Hash(h) => self.container(d, HASH, &h.iter().map(|x| &x.1).collect::<Vec<_>>(), Some(h)),
        }
    }

    /// Write a container. Its space is reserved before the contents are written
    /// so that data may refer back to itself.
    fn container(&mut self, d: &'a Data, kind: u32, items: &[&'a Data], keys: Option<&'a [(Vec<u8>, Data)]>) -> u32 {
        if let Some(&o) = self.done.get(&(d as *const Data)) {
            return o;
        }
        let n = items.len();
        let at = self.out.len();
        self.done.insert(d, at as u32);
        self.word(kind | (n as u32) << 4);
        let words = if keys.is_some() { n * 3 } else { n };
        self.out.resize(at + 4 + words * 4, 0);
        for (i, x) in items.iter().enumerate() {
            let v = self.node(x);
            match keys {
                None => self.put(at + 4 + i * 4, v),
                Some(k) => {
                    let s = self.string(&k[i].0);
                    self.put(at + 4 + i * 8, s);
                    self.put(at + 8 + i * 8, v);
                }
            }
        }
        if let Some(k) = keys {
            // index of the entries in order of their keys, for look-ups
            let mut order: Vec<usize> = (0..n).collect();
            order.sort_by(|&a, &b| k[a].0.cmp(&k[b].0));
            for (i, o) in order.iter().enumerate() {
                self.put(at + 4 + n * 8 + i * 4, *o as u32);
            }
        }
        at as u32
    }

    fn resolve(&self, path: &[Vec<u8>]) -> &'a Data {
        let show = || path.iter().map(|p| String::from_utf8_lossy(p).into_owned()).collect::<Vec<_>>().join(" ");
        let mut d = self.roots.get(&path[0]).unwrap_or_else(|| panic!("no data for {}", show()));
        for k in &path[1..] {
            while let Data::Ref(p) = d {
                d = self.resolve(p);
            }
            d = match d {
                // (the value of a scalar variable is stored directly)
                other if k == b"$" && !matches!(other, Data::Scalar(_)) => other,
                Data::Hash(h) => &h.iter().find(|x| x.0 == *k).unwrap_or_else(|| panic!("no {}", show())).1,
                Data::List(l) => &l[std::str::from_utf8(k).unwrap().parse::<usize>().unwrap()],
                Data::Scalar(x) => x,
                _ => panic!("bad path {}", show()),
            };
        }
        while let Data::Ref(p) = d {
            d = self.resolve(p);
        }
        d
    }
}
