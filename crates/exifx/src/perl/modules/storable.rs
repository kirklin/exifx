// SPDX-License-Identifier: GPL-3.0-or-later
//! `Storable`: data as a string of bytes or in a file, in the same format as with Perl.
//!
//! Every item starts with a code that says what it is. All of them are counted, so that an item that is referred to
//! again is only a number. References to the items of an array or a hash become copies here, because these have no
//! variables of their own.

use super::{arg, text};
use crate::pcat;
use crate::perl::interp::{result, Ctl, Interp, Out, Want, R};
use crate::perl::io::FileHandle;
use crate::perl::pstr::Part;
use crate::perl::{objects, overload, symtab, CodeRef, PStr, Sv};
use rustc_hash::FxHashMap;
use std::cell::Cell;
use std::rc::Rc;

const MAJOR: u8 = 2;
const MINOR: u8 = 11;
const FILE_MAGIC: &[u8] = b"pst0";
/// The sizes of int, long, a pointer and a floating point number.
const SIZES: [u8; 4] = [4, if cfg!(windows) { 4 } else { 8 }, 8, 8];
const BYTE_ORDER: &[u8] = if cfg!(target_endian = "little") { b"12345678" } else { b"87654321" };

/// The codes at the start of the items.
mod code {
    pub const OBJECT: u8 = 0;
    pub const LSCALAR: u8 = 1;
    pub const ARRAY: u8 = 2;
    pub const HASH: u8 = 3;
    pub const REF: u8 = 4;
    pub const UNDEF: u8 = 5;
    pub const INTEGER: u8 = 6;
    pub const DOUBLE: u8 = 7;
    pub const BYTE: u8 = 8;
    pub const NETINT: u8 = 9;
    pub const SCALAR: u8 = 10;
    pub const SV_UNDEF: u8 = 14;
    pub const SV_YES: u8 = 15;
    pub const SV_NO: u8 = 16;
    pub const BLESS: u8 = 17;
    pub const IX_BLESS: u8 = 18;
    pub const HOOK: u8 = 19;
    pub const OVERLOAD: u8 = 20;
    pub const UTF8STR: u8 = 23;
    pub const LUTF8STR: u8 = 24;
    pub const FLAG_HASH: u8 = 25;
    pub const CODE: u8 = 26;
    pub const WEAKREF: u8 = 27;
    pub const WEAKOVERLOAD: u8 = 28;
    pub const VSTRING: u8 = 29;
    pub const LVSTRING: u8 = 30;
    pub const SVUNDEF_ELEM: u8 = 31;
    pub const REGEXP: u8 = 32;
}

/// Bits of the byte after `HOOK`. The lowest two are the type of the object.
mod hook {
    pub const ARRAY: u8 = 1;
    pub const HASH: u8 = 2;
    pub const LONG_CLASS: u8 = 4;
    pub const LONG_TEXT: u8 = 8;
    pub const LONG_LIST: u8 = 0x10;
    /// The class is the number of one that was there before.
    pub const KNOWN_CLASS: u8 = 0x20;
    /// Another item follows, and after it a byte like this one.
    pub const MORE: u8 = 0x40;
    pub const HAS_LIST: u8 = 0x80;
}

library! {
    "Storable::init_perinterp" ("") |_, _, _| result::list(Vec::new());
    "Storable::BIN_MAJOR" ("") |_, _, _| result::value(i64::from(MAJOR));
    "Storable::BIN_MINOR" ("") |_, _, _| result::value(i64::from(MINOR));
    "Storable::BIN_WRITE_MINOR" ("") |_, _, _| result::value(i64::from(MINOR));
    "Storable::CAN_FLOCK" ("") |_, _, _| result::boolean(true);
    "Storable::pstore" ("f, obj") |it, a, _| store_file(it, a, false);
    "Storable::net_pstore" ("f, obj") |it, a, _| store_file(it, a, true);
    "Storable::mstore" ("obj") |it, a, _| Writer::store(it, &a[0], false, Purpose::Text).and_then(bytes);
    "Storable::net_mstore" ("obj") |it, a, _| Writer::store(it, &a[0], true, Purpose::Text).and_then(bytes);
    "Storable::dclone" ("sv") |it, a, _| {
        let data = Writer::store(it, &a[0], false, Purpose::Clone)?;
        Reader::retrieve(it, Input::Text(&data), true, &Sv::Undef)
    };
    "Storable::pretrieve" ("f, flag = 6") |it, a, _| {
        let Some(file) = it.open_file_argument(&a[0])? else { return result::value(Sv::Undef) };
        Reader::retrieve(it, Input::File(file), false, &arg(a, 1))
    };
    "Storable::mretrieve" ("frozen, flag = 6") |it, a, _| {
        let Some(data) = it.pv(&a[0])?.downgraded() else {
            return Err(it.error("Frozen string corrupt - contains characters outside 0-255"));
        };
        Reader::retrieve(it, Input::Text(&data), false, &arg(a, 1))
    };
    "Storable::last_op_in_netorder" ("") |_, _, _| result::boolean(IS_NET.get());
    "Storable::is_storing" ("") |_, _, _| result::boolean(OPERATION.get() == Some(Operation::Storing));
    "Storable::is_retrieving" ("") |_, _, _| result::boolean(OPERATION.get() == Some(Operation::Retrieving));
    // (these are the limits that were measured when Perl was built)
    "Storable::stack_depth" ("") |_, _, _| result::value(variable("Storable::recursion_limit"));
    "Storable::stack_depth_hash" ("") |_, _, _| result::value(variable("Storable::recursion_limit_hash"));
}

#[derive(Clone, Copy, PartialEq)]
enum Operation {
    Storing,
    Retrieving,
}

thread_local! {
    /// Was the last operation in network order?
    static IS_NET: Cell<bool> = const { Cell::new(false) };
    /// What is going on, for the methods of classes that are called.
    static OPERATION: Cell<Option<Operation>> = const { Cell::new(None) };
}

fn bytes(data: Vec<u8>) -> R<Out> {
    result::value(PStr::from(data))
}

fn store_file(it: &mut Interp, a: &[Sv], is_net: bool) -> R<Out> {
    let Some(file) = it.open_file_argument(&a[0])? else { return result::value(Sv::Undef) };
    let data = Writer::store(it, &a[1], is_net, Purpose::File)?;
    result::boolean(it.with_layers(&file, || file.write(&data))?)
}

fn variable(name: &str) -> Sv {
    symtab::glob(name.as_bytes()).get()
}

const TOO_DEEP: &str = "Max. recursion depth with nested structures exceeded";
/// Data can't be nested deeper than this in any case.
const MAX_DEPTH: i64 = 50_000;

/// The limit of a variable, where -1 means that there is none.
fn limit(name: &str) -> i64 {
    match variable(name).to_int() {
        -1 => MAX_DEPTH,
        n => n.min(MAX_DEPTH),
    }
}

/// What data is written for.
#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    File,
    Text,
    Clone,
}

struct Writer<'i, 'e> {
    it: &'i mut Interp<'e>,
    out: Vec<u8>,
    is_net: bool,
    is_sorted: bool,
    is_clone: bool,
    /// The numbers of what has been written.
    seen: FxHashMap<usize, u32>,
    count: u32,
    classes: Vec<PStr>,
    /// Classes whose method returned nothing: it isn't called again.
    without_hook: Vec<PStr>,
    depth: i64,
    /// The limits for arrays and references, and for hashes.
    limits: [i64; 2],
}

impl Writer<'_, '_> {
    fn store(it: &mut Interp, v: &Sv, is_net: bool, purpose: Purpose) -> R<Vec<u8>> {
        if !v.is_ref() {
            return Err(it.error("Not a reference"));
        }
        let mut out = Vec::new();
        if purpose == Purpose::File {
            out.extend_from_slice(FILE_MAGIC);
        }
        out.extend([MAJOR << 1 | u8::from(is_net), MINOR]);
        if !is_net {
            out.push(BYTE_ORDER.len() as u8);
            out.extend_from_slice(BYTE_ORDER);
            out.extend(SIZES);
        }
        let mut writer = Writer {
            it,
            out,
            is_net,
            is_sorted: variable("Storable::canonical").truthy(),
            is_clone: purpose == Purpose::Clone,
            seen: FxHashMap::default(),
            count: 0,
            classes: Vec::new(),
            without_hook: Vec::new(),
            depth: 0,
            limits: ["Storable::recursion_limit", "Storable::recursion_limit_hash"].map(limit),
        };
        IS_NET.set(is_net);
        let outer = OPERATION.replace(Some(Operation::Storing));
        let r = writer.target(v);
        OPERATION.set(outer);
        let out = std::mem::take(&mut writer.out);
        r.map(|()| out)
    }

    fn number(&mut self, n: usize) {
        let n = n as u32;
        self.out.extend(if self.is_net { n.to_be_bytes() } else { n.to_ne_bytes() });
    }

    fn size(&mut self, n: usize, is_long: bool) {
        if is_long { self.number(n) } else { self.out.push(n as u8) }
    }

    /// A string with one of two codes, depending on its length.
    fn string(&mut self, s: &PStr, codes: [u8; 2]) {
        let is_long = s.len() > 0xff;
        self.out.push(codes[usize::from(is_long)]);
        self.size(s.len(), is_long);
        self.out.extend_from_slice(s);
    }

    /// What a reference refers to.
    fn target(&mut self, v: &Sv) -> R<()> {
        if let Some(n) = self.seen.get(&v.addr()) {
            self.out.push(code::OBJECT);
            self.out.extend(n.to_be_bytes());
            return Ok(());
        }
        let is_nested = !matches!(v, Sv::Ref(r) if !r.borrow().is_ref());
        self.depth += i64::from(is_nested);
        if self.depth > self.limits[usize::from(matches!(v, Sv::Hash(_)))] {
            return Err(self.it.error(TOO_DEEP));
        }
        self.seen.insert(v.addr(), self.count);
        self.count += 1;
        let class = objects::class_of(v);
        let is_done = match &class {
            Some(class) => self.hook(v, class)?,
            None => false,
        };
        if !is_done {
            if let Some(class) = &class {
                self.class(class);
            }
            self.content(v)?;
        }
        self.depth -= i64::from(is_nested);
        Ok(())
    }

    fn content(&mut self, v: &Sv) -> R<()> {
        match v {
            Sv::Ref(r) if matches!(&*r.borrow(), Sv::Glob(_)) => self.refuse(v, "GLOB")?,
            Sv::Ref(r) => {
                let value = r.borrow().clone();
                // (a reference to `undef` itself)
                if value.is_undef() { self.out.push(code::SV_UNDEF) } else { self.value(&value)? }
            }
            Sv::Array(a) => {
                let items = a.borrow().clone();
                self.out.push(code::ARRAY);
                self.number(items.len());
                for item in &items {
                    self.count += 1;
                    self.value(item)?;
                }
            }
            Sv::Hash(h) => {
                let mut entries: Vec<(PStr, Sv)> = h.borrow().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                if self.is_sorted {
                    entries.sort_by(|a, b| a.0.cmp(&b.0));
                }
                let has_flags = entries.iter().any(|(k, _)| k.is_utf8());
                self.out.push(if has_flags { code::FLAG_HASH } else { code::HASH });
                if has_flags {
                    self.out.push(0);
                }
                self.number(entries.len());
                for (key, v) in &entries {
                    self.count += 1;
                    self.value(v)?;
                    if has_flags {
                        self.out.push(u8::from(key.is_utf8()));
                    }
                    self.number(key.len());
                    self.out.extend_from_slice(key);
                }
            }
            Sv::Regex(_) => self.pattern(v)?,
            v => self.refuse(v, objects::base_type(v))?,
        }
        Ok(())
    }

    /// Something that can't be stored: this is an error, unless the user wants to have only a warning.
    fn refuse(&mut self, v: &Sv, what: &str) -> R<()> {
        if !variable("Storable::forgive_me").truthy() {
            return Err(self.it.error(format!("Can't store {what} items")));
        }
        self.it.warning(format!("Can't store item {what}(0x{:x})", v.addr()))?;
        let lost = format!("You lost {what}(0x{:x})\0", v.addr());
        self.string(&lost.into(), [code::SCALAR, code::LSCALAR]);
        Ok(())
    }

    fn class(&mut self, class: &PStr) {
        let known = self.classes.iter().position(|c| c == class);
        self.out.push(if known.is_some() { code::IX_BLESS } else { code::BLESS });
        match known.unwrap_or(class.len()) {
            n @ 0..=0x7f => self.out.push(n as u8),
            n => {
                self.out.push(0x80);
                self.number(n);
            }
        }
        if known.is_none() {
            self.out.extend_from_slice(class);
            self.classes.push(class.clone());
        }
    }

    /// The value of a scalar. (It has been counted already.)
    fn value(&mut self, v: &Sv) -> R<()> {
        match v {
            Sv::Undef => self.out.push(code::UNDEF),
            Sv::Int(i) => self.integer(*i),
            Sv::Num(n) if n.fract() == 0.0 && n.abs() < (1u64 << 53) as f64 => self.integer(*n as i64),
            Sv::Num(n) if !self.is_net => {
                self.out.push(code::DOUBLE);
                self.out.extend(n.to_ne_bytes());
            }
            Sv::Str(s) if s.is_utf8() => self.string(s, [code::UTF8STR, code::LUTF8STR]),
            Sv::Str(_) | Sv::Num(_) | Sv::Uint(_) => self.string(&v.to_pstr(), [code::SCALAR, code::LSCALAR]),
            v => {
                let is_overloaded = overload::class_of(v).is_some();
                self.out.push(if is_overloaded { code::OVERLOAD } else { code::REF });
                return self.target(v);
            }
        }
        Ok(())
    }

    fn integer(&mut self, i: i64) {
        if let Ok(small) = i8::try_from(i) {
            self.out.extend([code::BYTE, (small as u8).wrapping_add(128)]);
        } else if !self.is_net {
            self.out.push(code::INTEGER);
            self.out.extend(i.to_ne_bytes());
        } else if let Ok(n) = i32::try_from(i) {
            self.out.push(code::NETINT);
            self.out.extend(n.to_be_bytes());
        } else {
            self.string(&i.to_string().into(), [code::SCALAR, code::LSCALAR]);
        }
    }

    /// `qr/.../`
    fn pattern(&mut self, v: &Sv) -> R<()> {
        let f = CodeRef::Missing(Rc::new("re::regexp_pattern".into()));
        let parts = self.it.call_sub(&f, vec![v.clone()], Want::List)?.into_list();
        let (pattern, flags) = (text(&parts, 0), text(&parts, 1));
        let is_long = pattern.len() > 0xff;
        self.out.extend([code::REGEXP, u8::from(is_long)]);
        self.size(pattern.len(), is_long);
        self.out.extend_from_slice(&pattern);
        self.out.push(flags.len() as u8);
        self.out.extend_from_slice(&flags);
        Ok(())
    }

    /// An object whose class has a method for this. Returns false if there is none, or if it returned nothing.
    fn hook(&mut self, v: &Sv, class: &PStr) -> R<bool> {
        if self.without_hook.contains(class) {
            return Ok(false);
        }
        let Some(method) = objects::find_method(class, b"STORABLE_freeze") else { return Ok(false) };
        let args = vec![v.clone(), Sv::Int(i64::from(self.is_clone))];
        let parts = self.it.call_sub(&method, args, Want::List)?.into_list();
        let Some((frozen, others)) = parts.split_first() else {
            self.without_hook.push(class.clone());
            return Ok(false);
        };
        let frozen = frozen.to_pstr();
        let mut flags = match objects::base_type(v) {
            "ARRAY" => hook::ARRAY,
            "HASH" => hook::HASH,
            _ => 0,
        };
        self.out.push(code::HOOK);
        // the items to which it refers are written first, unless this has been done
        let mut numbers = Vec::new();
        for (i, other) in others.iter().enumerate() {
            if !other.is_ref() {
                let message = format!("Item #{} returned by STORABLE_freeze for {class} is not a reference", i + 1);
                return Err(self.it.error(message));
            }
            if !self.seen.contains_key(&other.addr()) {
                self.out.push(flags | hook::MORE);
                self.target(other)?;
            }
            numbers.push(self.seen.get(&other.addr()).copied().unwrap_or_default());
        }
        let known = self.classes.iter().position(|c| c == class);
        let size = known.unwrap_or(class.len());
        for (bit, is_on) in [
            (hook::KNOWN_CLASS, known.is_some()),
            (hook::LONG_CLASS, size > 0xff),
            (hook::LONG_TEXT, frozen.len() > 0xff),
            (hook::HAS_LIST, !numbers.is_empty()),
            (hook::LONG_LIST, numbers.len() > 0xff),
        ] {
            flags |= if is_on { bit } else { 0 };
        }
        self.out.push(flags);
        self.size(size, size > 0xff);
        if known.is_none() {
            self.out.extend_from_slice(class);
            self.classes.push(class.clone());
        }
        self.size(frozen.len(), frozen.len() > 0xff);
        self.out.extend_from_slice(&frozen);
        if !numbers.is_empty() {
            self.size(numbers.len(), numbers.len() > 0xff);
            numbers.iter().for_each(|n| self.out.extend(n.to_be_bytes()));
        }
        Ok(true)
    }
}

/// Reading stops with an error of the interpreter, or without one if there is no more data.
enum Stop {
    End,
    Died(Box<Ctl>),
}

impl From<Box<Ctl>> for Stop {
    fn from(c: Box<Ctl>) -> Stop {
        Stop::Died(c)
    }
}

type Read<T> = Result<T, Stop>;

/// Where data comes from.
enum Input<'d> {
    Text(&'d [u8]),
    File(Rc<FileHandle>),
}

struct Reader<'i, 'e, 'd> {
    it: &'i mut Interp<'e>,
    input: Input<'d>,
    is_net: bool,
    is_clone: bool,
    version: (u8, u8),
    /// References to all items.
    seen: Vec<Sv>,
    classes: Vec<PStr>,
    /// May references become objects?
    can_bless: bool,
    depth: i64,
}

impl Reader<'_, '_, '_> {
    fn retrieve(it: &mut Interp, input: Input, is_clone: bool, flags: &Sv) -> R<Out> {
        let mut reader = Reader {
            it,
            input,
            is_net: false,
            is_clone,
            version: (0, 0),
            seen: Vec::new(),
            classes: Vec::new(),
            can_bless: flags.is_undef() || flags.to_int() & 2 != 0,
            depth: 0,
        };
        let outer = OPERATION.replace(Some(Operation::Retrieving));
        let r = reader.header().and_then(|()| reader.item(None));
        OPERATION.set(outer);
        match r {
            Ok(v) => result::value(v),
            Err(Stop::End) => result::value(Sv::Undef),
            Err(Stop::Died(c)) => Err(c),
        }
    }

    fn died<T>(&self, message: impl Part) -> Read<T> {
        Err(Stop::Died(self.it.error(message)))
    }

    fn bytes(&mut self, n: usize) -> Read<PStr> {
        match &mut self.input {
            Input::Text(data) => {
                let (part, rest) = data.split_at_checked(n).ok_or(Stop::End)?;
                *data = rest;
                Ok(part.into())
            }
            Input::File(_) if n == 0 => Ok(PStr::EMPTY),
            Input::File(file) => {
                let data = self.it.with_layers(file, || file.read_bytes(n)).map_err(Stop::Died)?;
                data.filter(|data| data.len() == n).ok_or(Stop::End)
            }
        }
    }

    fn array<const N: usize>(&mut self) -> Read<[u8; N]> {
        self.bytes(N)?[..].try_into().map_err(|_| Stop::End)
    }

    fn byte(&mut self) -> Read<u8> {
        self.array().map(|[b]| b)
    }

    fn number(&mut self) -> Read<usize> {
        let b = self.array()?;
        Ok(if self.is_net { u32::from_be_bytes(b) } else { u32::from_ne_bytes(b) } as usize)
    }

    fn size(&mut self, is_long: bool) -> Read<usize> {
        if is_long { self.number() } else { self.byte().map(usize::from) }
    }

    /// The part before the first item.
    fn header(&mut self) -> Read<()> {
        if matches!(self.input, Input::File(_)) && self.bytes(FILE_MAGIC.len())?[..] != *FILE_MAGIC {
            return self.died("File is not a perl storable");
        }
        let first = self.byte()?;
        let major = first >> 1;
        let minor = if major > 1 { self.byte()? } else { 0 };
        self.version = (major, minor);
        let is_newer = major == MAJOR && minor > MINOR && !variable("Storable::accept_future_minor").truthy();
        if major > MAJOR || is_newer {
            let text = format!("Storable binary image v{major}.{minor} more recent than I am (v{MAJOR}.{MINOR})");
            return self.died(text);
        }
        self.is_net = first & 1 != 0;
        IS_NET.set(self.is_net);
        if self.is_net {
            return Ok(());
        }
        let len = usize::from(self.byte()?);
        let has_number_size = major >= 2 && minor >= 2;
        let info = self.bytes(len + 3 + usize::from(has_number_size))?;
        let (order, sizes) = info.split_at(len);
        if order != BYTE_ORDER {
            return self.died("Byte order is not compatible");
        }
        let names = ["Integer", "Long integer", "Pointer", "Double"];
        match sizes.iter().zip(SIZES).zip(names).find(|((a, b), _)| **a != *b) {
            Some((_, name)) => self.died(format!("{name} size is not compatible")),
            None => Ok(()),
        }
    }

    /// Remember an item under its number, and make it an object if it has a class.
    fn note(&mut self, v: Sv, class: Option<&PStr>) -> Sv {
        self.seen.push(v.clone());
        if let Some(class) = class.filter(|_| self.can_bless) {
            objects::bless(&v, class.clone());
        }
        v
    }

    fn scalar(&mut self, v: Sv, class: Option<&PStr>) -> Sv {
        self.note(Sv::new_ref(v), class)
    }

    fn string(&mut self, is_long: bool, is_utf8: bool, class: Option<&PStr>) -> Read<Sv> {
        let len = self.size(is_long)?;
        let s = self.bytes(len)?;
        Ok(self.scalar(Sv::Str(if is_utf8 { s.with_utf8(true) } else { s }), class))
    }

    /// An item that has been read before.
    fn known(&mut self) -> Read<Sv> {
        let n = u32::from_be_bytes(self.array()?);
        match self.seen.get(n as usize) {
            Some(v) => Ok(v.clone()),
            None => self.died(format!("Object #{n} should have been retrieved already")),
        }
    }

    /// Read an item as the value of a scalar.
    fn value(&mut self) -> Read<Sv> {
        Ok(match self.item(None)? {
            Sv::Ref(r) => r.borrow().clone(),
            v => v,
        })
    }

    /// Read an item. The result is a reference to it.
    fn item(&mut self, class: Option<&PStr>) -> Read<Sv> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.died(TOO_DEEP);
        }
        let v = self.item_with_code(class)?;
        self.depth -= 1;
        Ok(v)
    }

    fn item_with_code(&mut self, class: Option<&PStr>) -> Read<Sv> {
        let code = self.byte()?;
        Ok(match code {
            code::OBJECT => self.known()?,
            code::SCALAR | code::LSCALAR => self.string(code == code::LSCALAR, false, class)?,
            code::UTF8STR | code::LUTF8STR => self.string(code == code::LUTF8STR, true, class)?,
            code::VSTRING | code::LVSTRING => {
                // (the text of a version literal comes before its value)
                let len = self.size(code == code::LVSTRING)?;
                self.bytes(len)?;
                self.item(class)?
            }
            code::ARRAY => {
                let len = self.number()?;
                let array = self.note(Sv::list(Vec::new()), class);
                for _ in 0..len {
                    let v = self.value()?;
                    if let Sv::Array(a) = &array {
                        a.borrow_mut().push(v);
                    }
                }
                array
            }
            code::HASH | code::FLAG_HASH => self.hash(code == code::FLAG_HASH, class)?,
            code::REF | code::OVERLOAD | code::WEAKREF | code::WEAKOVERLOAD => {
                let v = self.scalar(Sv::Undef, class);
                let target = self.item(None)?;
                if matches!(code, code::OVERLOAD | code::WEAKOVERLOAD) {
                    self.load_operators(&target)?;
                }
                if let Sv::Ref(r) = &v {
                    *r.borrow_mut() = target;
                }
                v
            }
            code::UNDEF | code::SV_UNDEF | code::SVUNDEF_ELEM => self.scalar(Sv::Undef, class),
            code::SV_YES => self.scalar(Sv::bool(true), class),
            code::SV_NO => self.scalar(Sv::bool(false), class),
            code::INTEGER => {
                let i = i64::from_ne_bytes(self.array()?);
                self.scalar(Sv::Int(i), class)
            }
            code::NETINT => {
                let i = i32::from_be_bytes(self.array()?);
                self.scalar(Sv::Int(i.into()), class)
            }
            code::DOUBLE => {
                let n = f64::from_ne_bytes(self.array()?);
                self.scalar(Sv::Num(n), class)
            }
            code::BYTE => {
                let i = i64::from(self.byte()?) - 128;
                self.scalar(Sv::Int(i), class)
            }
            code::BLESS | code::IX_BLESS => {
                let first = self.byte()?;
                let n = if first & 0x80 != 0 { self.number()? } else { first.into() };
                let class = self.class_name(n, code == code::IX_BLESS)?;
                self.item(Some(&class))?
            }
            code::HOOK => self.hook()?,
            code::REGEXP => {
                let flags = self.byte()?;
                let len = self.size(flags & 1 != 0)?;
                let pattern = self.bytes(len)?;
                let len = usize::from(self.byte()?);
                let flags = self.bytes(len)?;
                let f = CodeRef::Missing(Rc::new("Storable::_make_re".into()));
                let made = self.it.call_sub(&f, vec![pattern.into(), flags.into()], Want::Scalar)?.into_scalar();
                self.note(made, class.filter(|c| **c != "Regexp"))
            }
            code::CODE => return self.died("Can't eval, please set $Storable::Eval to a true value"),
            _ => {
                let what = if matches!(self.input, Input::File(_)) { "file" } else { "string" };
                let (major, minor) = self.version;
                let mut text = format!("Corrupted storable {what} (binary v{major}.{minor})");
                if major != MAJOR && minor != MINOR {
                    text += &format!(", current is v{MAJOR}.{MINOR}");
                }
                return self.died(text);
            }
        })
    }

    fn hash(&mut self, has_flags: bool, class: Option<&PStr>) -> Read<Sv> {
        if has_flags {
            self.byte()?;
        }
        let len = self.number()?;
        let hash = self.note(Sv::hash(Default::default()), class);
        for _ in 0..len {
            let v = self.value()?;
            let is_utf8 = has_flags && self.byte()? & 1 != 0;
            let size = self.number()?;
            let key = self.bytes(size)?;
            if let Sv::Hash(h) = &hash {
                h.borrow_mut().insert(if is_utf8 { key.with_utf8(true) } else { key }, v);
            }
        }
        Ok(hash)
    }

    /// The name of a class, or the number of one that was there before.
    fn class_name(&mut self, n: usize, is_number: bool) -> Read<PStr> {
        if is_number {
            return match self.classes.get(n) {
                Some(class) => Ok(class.clone()),
                None => self.died(format!("Class name #{n} should have been seen already")),
            };
        }
        let class = self.bytes(n)?;
        self.classes.push(class.clone());
        Ok(class)
    }

    fn load(&mut self, class: &PStr) -> Read<()> {
        let file = class.to_text().replace("::", "/") + ".pm";
        self.it.require(&Sv::from(file))?;
        Ok(())
    }

    /// The operators of an object work only if its class has been loaded.
    fn load_operators(&mut self, object: &Sv) -> Read<()> {
        let Some(class) = objects::class_of(object).filter(|_| overload::class_of(object).is_none()) else {
            return Ok(());
        };
        self.load(&class)?;
        if overload::class_of(object).is_some() {
            return Ok(());
        }
        let (what, address) = (objects::base_type(object), object.addr());
        self.died(format!(
            "Cannot restore overloading on {what}(0x{address:x}) (package {class}) (even after a \"require {class};\")"
        ))
    }

    /// An object whose class has its own methods for this.
    fn hook(&mut self) -> Read<Sv> {
        let mut flags = self.byte()?;
        let object = match flags & 3 {
            hook::ARRAY => Sv::list(Vec::new()),
            hook::HASH => Sv::hash(Default::default()),
            0 => Sv::new_ref(Sv::Undef),
            _ => return self.died("Unknown type of an object with a method STORABLE_thaw"),
        };
        self.seen.push(object.clone());
        while flags & hook::MORE != 0 {
            self.item(None)?;
            flags = self.byte()?;
        }
        let n = self.size(flags & hook::LONG_CLASS != 0)?;
        let class = self.class_name(n, flags & hook::KNOWN_CLASS != 0)?;
        let len = self.size(flags & hook::LONG_TEXT != 0)?;
        let frozen = Sv::Str(self.bytes(len)?);
        let mut others = Vec::new();
        if flags & hook::HAS_LIST != 0 {
            for _ in 0..self.size(flags & hook::LONG_LIST != 0)? {
                others.push(self.known()?);
            }
        }
        let is_clone = Sv::Int(i64::from(self.is_clone));
        if let Some(attach) = objects::find_method(&class, b"STORABLE_attach") {
            if !others.is_empty() {
                return self.died("STORABLE_attach called with unexpected references");
            }
            let args = vec![Sv::Str(class.clone()), is_clone, frozen];
            let v = self.it.call_sub(&attach, args, Want::Scalar)?.into_scalar();
            if objects::class_of(&v).is_some_and(|c| objects::is_a(&c, &class)) {
                return Ok(v);
            }
            return self.died(format!("STORABLE_attach did not return a {class} object"));
        }
        objects::bless(&object, class.clone());
        let mut method = objects::find_method(&class, b"STORABLE_thaw");
        if method.is_none() {
            // (the module may not be loaded yet)
            self.load(&class)?;
            method = objects::find_method(&class, b"STORABLE_thaw");
        }
        let Some(thaw) = method else {
            let start = "No STORABLE_thaw defined for objects of class ";
            return self.died(pcat![start, class, " (even after a \"require ", class, ";\")"]);
        };
        let args = [object.clone(), is_clone, frozen].into_iter().chain(others).collect();
        self.it.call_sub(&thaw, args, Want::Void)?;
        Ok(object)
    }
}
