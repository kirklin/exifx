// SPDX-License-Identifier: GPL-3.0-or-later
//! Which warnings are enabled at some place in Perl code: `use warnings`, `no warnings`, `$^W`.
//!
//! Without one of these pragmas, the variable `$^W` decides at the time when the code runs. The
//! `exiftool` script sets it after ExifTool has been loaded, so there are no warnings while a
//! configuration file is read, but there are some when a function that it defines is called.

use super::symtab::Package;
use super::{symtab, PStr, Sv};
use crate::pcat;
use std::cell::RefCell;

/// Line of a statement, and the package and the warnings that are in effect there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Line {
    pub number: u32,
    pub warnings: Warnings,
    pub package: Package,
    /// `use strict 'refs'`
    pub strict_refs: bool,
    /// `use feature 'unicode_strings'`: the rules of Unicode are used for all strings.
    pub unicode_strings: bool,
    /// `use bytes`: functions see the bytes of strings.
    pub bytes: bool,
}

/// The effect of the pragmas.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Warnings {
    /// Categories of warnings that are enabled. All zero if `$^W` decides. (This also has the effect of
    /// `no overloading`, which has to be known where the warnings are.)
    bits: u64,
    /// Index of what is rarely needed.
    state: u16,
}

/// What Perl code can find out about the pragmas that are in effect at some place.
#[derive(Clone, Default)]
pub struct Pragmas {
    /// `${^WARNING_BITS}`: two bits for each category, "enabled" and "is an error". `None` if `$^W` decides.
    pub mask: Option<PStr>,
    /// `$^H`
    pub hints: u32,
    /// `%^H`, if there is something in it.
    pub hash: Vec<(PStr, Sv)>,
}

/// Names of the values of `${^OPEN}` in [`Pragmas::hash`].
pub const OPEN_INPUT: &str = "open<";
pub const OPEN_OUTPUT: &str = "open>";

/// The bit of `$^H` for `use locale`.
pub const HINT_LOCALE: u32 = 0x4;
/// The bit of `$^H` for `use bytes`.
pub const HINT_BYTES: u32 = 0x8;
/// The bit of `$^H` for `use utf8`.
pub const HINT_UTF8: u32 = 0x80_0000;

impl PartialEq for Pragmas {
    fn eq(&self, other: &Pragmas) -> bool {
        let same = |a: &Sv, b: &Sv| if a.is_ref() { a.addr() == b.addr() } else { !b.is_ref() && a.str_eq(b.to_pstr()) };
        self.hints == other.hints
            && self.mask == other.mask
            && self.hash.len() == other.hash.len()
            && self.hash.iter().zip(&other.hash).all(|(a, b)| a.0 == b.0 && same(&a.1, &b.1))
    }
}

impl Pragmas {
    /// The values of the variables that Perl code uses to look at the pragmas of the code that is being compiled, and
    /// to change them.
    pub fn current() -> Pragmas {
        let mask = symtab::glob(b"main::^WARNING_BITS").get().defined().map(|v| v.to_pstr());
        let hints = symtab::glob(b"main::^H").get().to_int() as u32;
        let hash = symtab::glob(b"main::^H").hash();
        let mut hash: Vec<(PStr, Sv)> =
            hash.as_hash().map_or_else(Vec::new, |h| h.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
        // (`use open`: the layers for reading and writing)
        if let Some(v) = symtab::glob(b"main::^OPEN").get().defined() {
            let v = v.to_pstr();
            let end = v.iter().position(|c| *c == 0).unwrap_or(v.len());
            hash.push((OPEN_INPUT.into(), v.slice(..end).into()));
            hash.push((OPEN_OUTPUT.into(), v.slice((end + 1).min(v.len())..).into()));
        }
        Pragmas { mask, hints, hash }
    }

    /// Set these variables.
    pub fn publish(self) {
        symtab::glob(b"main::^WARNING_BITS").set(self.mask.map_or(Sv::Undef, Sv::Str));
        let (open, hash): (Vec<_>, Vec<_>) =
            self.hash.into_iter().partition(|(k, _)| *k == OPEN_INPUT || *k == OPEN_OUTPUT);
        let layers = |name: &str| open.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_pstr()).unwrap_or_default();
        let is_set = !open.is_empty();
        let value = is_set.then(|| pcat![layers(OPEN_INPUT), [0u8], layers(OPEN_OUTPUT)].into());
        symtab::glob(b"main::^OPEN").set(value.unwrap_or(Sv::Undef));
        let var = symtab::glob(b"main::^H");
        var.set(i64::from(self.hints));
        if let Sv::Hash(h) = var.hash() {
            if !(h.borrow().is_empty() && hash.is_empty()) {
                *h.borrow_mut() = hash.into_iter().collect();
            }
        }
    }
}

thread_local! {
    /// All combinations that have occurred. There are only a few.
    static PRAGMAS: RefCell<Vec<Pragmas>> = RefCell::new(vec![Pragmas::default()]);
}

/// One of the pragmas is in effect.
const SET: u64 = 1 << 63;
/// Warnings are errors.
const FATAL: u64 = 1 << 62;
/// `no overloading`: objects have no operators here.
const PLAIN_OBJECTS: u64 = 1 << 61;
/// The bit of `$^H` for this.
const NO_OVERLOADING: u32 = 0x0100_0000;
/// `use integer`: operators work with integers here.
const INTEGER: u64 = 1 << 60;

pub const UNINITIALIZED: u64 = 1;
pub const NUMERIC: u64 = 1 << 1;
pub const AMBIGUOUS: u64 = 1 << 2;
pub const MISC: u64 = 1 << 3;
const VOID: u64 = 1 << 4;
const SHADOW: u64 = 1 << 5;
const REDEFINE: u64 = 1 << 6;
const SUBSTR: u64 = 1 << 7;
const MISSING: u64 = 1 << 8;
const REDUNDANT: u64 = 1 << 9;
const UTF8: u64 = 1 << 10;
const PORTABLE: u64 = 1 << 11;
const OVERFLOW: u64 = 1 << 12;
const CLOSED: u64 = 1 << 13;
const UNOPENED: u64 = 1 << 14;
const OTHER_IO: u64 = 1 << 15;
const RECURSION: u64 = 1 << 16;
const EXITING: u64 = 1 << 17;
const REGEXP: u64 = 1 << 18;
const PACK: u64 = 1 << 19;
const UNPACK: u64 = 1 << 20;
const DIGIT: u64 = 1 << 21;
const PRINTF: u64 = 1 << 22;
const RESERVED: u64 = 1 << 23;
const SEMICOLON: u64 = 1 << 24;
const PARENTHESIS: u64 = 1 << 25;
const OTHER_SYNTAX: u64 = 1 << 26;
const PROTOTYPE: u64 = 1 << 27;
const NEWLINE: u64 = 1 << 28;
const SYSCALLS: u64 = 1 << 29;
/// `experimental::...`
const SMARTMATCH: u64 = 1 << 30;
const SIGNATURES: u64 = 1 << 31;
const REFALIASING: u64 = 1 << 32;
const DECLARED_REFS: u64 = 1 << 33;
const ISA: u64 = 1 << 34;
const TRY: u64 = 1 << 35;
const INPLACE: u64 = 1 << 36;


/// Names of categories in the order of their bits in `${^WARNING_BITS}`. (Those with 0 are for warnings that don't
/// exist here.)
#[rustfmt::skip]
const CATEGORIES: [(&str, u64); 75] = [
    ("all", 0), ("closure", 0), ("deprecated", 0), ("exiting", EXITING), ("glob", 0), ("io", OTHER_IO),
    ("closed", CLOSED), ("exec", 0), ("layer", 0), ("newline", NEWLINE), ("pipe", 0), ("unopened", UNOPENED),
    ("misc", MISC), ("numeric", NUMERIC), ("once", 0), ("overflow", OVERFLOW), ("pack", PACK), ("portable", PORTABLE),
    ("recursion", RECURSION), ("redefine", REDEFINE), ("regexp", REGEXP), ("severe", 0), ("debugging", 0),
    ("inplace", INPLACE), ("internal", 0), ("malloc", 0), ("signal", 0), ("substr", SUBSTR), ("syntax", OTHER_SYNTAX),
    ("ambiguous", AMBIGUOUS), ("bareword", 0), ("digit", DIGIT), ("parenthesis", PARENTHESIS), ("precedence", 0),
    ("printf", PRINTF), ("prototype", PROTOTYPE), ("qw", 0), ("reserved", RESERVED), ("semicolon", SEMICOLON),
    ("taint", 0), ("threads", 0), ("uninitialized", UNINITIALIZED), ("unpack", UNPACK), ("untie", 0), ("utf8", UTF8),
    ("void", VOID), ("imprecision", 0), ("illegalproto", 0), ("non_unicode", 0), ("nonchar", 0), ("surrogate", 0),
    ("experimental", 0), ("experimental::lexical_subs", 0), ("experimental::regex_sets", 0),
    ("experimental::smartmatch", SMARTMATCH), ("experimental::postderef", 0), ("experimental::signatures", SIGNATURES),
    ("syscalls", SYSCALLS), ("experimental::bitwise", 0), ("experimental::const_attr", 0),
    ("experimental::re_strict", 0), ("experimental::refaliasing", REFALIASING), ("experimental::win32_perlio", 0),
    ("locale", 0), ("missing", MISSING), ("redundant", REDUNDANT), ("experimental::declared_refs", DECLARED_REFS),
    ("experimental::alpha_assertions", 0), ("experimental::script_run", 0), ("shadow", SHADOW),
    ("experimental::private_use", 0), ("experimental::uniprop_wildcards", 0), ("experimental::vlb", 0),
    ("experimental::isa", ISA), ("experimental::try", TRY),
];

/// Categories that contain others. (Those that start with "experimental::" belong to "experimental".)
const GROUPS: [(&str, &[&str]); 4] = [
    ("io", &["closed", "exec", "layer", "newline", "pipe", "unopened", "syscalls"]),
    ("severe", &["debugging", "inplace", "internal", "malloc"]),
    (
        "syntax",
        &[
            "ambiguous", "bareword", "digit", "parenthesis", "precedence", "printf", "prototype", "qw", "reserved",
            "semicolon", "illegalproto",
        ],
    ),
    ("utf8", &["non_unicode", "nonchar", "surrogate"]),
];

/// The warnings that Perl gives without any pragma: "deprecated", "glob", "experimental"...
const DEFAULT: [u8; 19] = *b"\x10\x01\0\0\0\x50\x04\0\0\0\0\0\0\x55\x51\x55\x50\x51\x15";

/// Numbers of the categories that a word stands for.
fn members(word: &[u8]) -> Option<Vec<usize>> {
    let known = CATEGORIES.iter().any(|(name, _)| name.as_bytes() == word);
    let group = GROUPS.iter().find(|(name, _)| name.as_bytes() == word).map_or(&[][..], |(_, list)| *list);
    let is_member = |name: &str| {
        name.as_bytes() == word
            || group.contains(&name)
            || word == b"experimental" && name.starts_with("experimental::")
    };
    let numbers = CATEGORIES.iter().enumerate().filter(|(_, (name, _))| is_member(name)).map(|(i, _)| i);
    known.then(|| numbers.collect())
}

/// Parts of messages that tell the category.
const MESSAGES: &[(&str, u64)] = &[
    ("Use of uninitialized value", UNINITIALIZED),
    ("isn't numeric in", NUMERIC),
    ("repeat count does nothing", NUMERIC),
    ("masks earlier declaration", SHADOW),
    (" redeclared", SHADOW),
    ("Useless use of \\E", MISC),
    ("Useless use of", VOID),
    (" redefined", REDEFINE),
    ("Prototype mismatch", PROTOTYPE),
    ("substr outside of string", SUBSTR),
    ("Possible unintended interpolation", AMBIGUOUS),
    ("Ambiguous call resolved as", AMBIGUOUS),
    ("Ambiguous use of", AMBIGUOUS),
    ("is ambiguous", AMBIGUOUS),
    ("Operator or semicolon missing", AMBIGUOUS),
    ("Missing argument in", MISSING),
    ("Redundant argument in", REDUNDANT),
    ("Invalid conversion", PRINTF),
    ("Invalid negative number", UTF8),
    ("Wide character in", UTF8),
    (" does not map to Unicode", UTF8),
    ("Unicode non-character", UTF8),
    ("Unicode surrogate", UTF8),
    ("Code point 0x", UTF8),
    ("Strings with code points over 0xFF", UTF8),
    ("Cannot find encoding", OTHER_IO),
    ("Unknown PerlIO layer", OTHER_IO),
    ("digit '", DIGIT),
    ("Non-hex character", DIGIT),
    ("Non-octal character", MISC),
    ("non-portable", PORTABLE),
    ("Integer overflow in", OVERFLOW),
    (" on closed ", CLOSED),
    (" on unopened ", UNOPENED),
    (" opened only for ", OTHER_IO),
    ("Deep recursion on", RECURSION),
    ("Exiting ", EXITING),
    ("in regex; marked by", REGEXP),
    ("in pack", PACK),
    ("in unpack", UNPACK),
    ("on filename containing newline", NEWLINE),
    ("Use of -l on filehandle", OTHER_IO),
    ("lstat() on filehandle", OTHER_IO),
    ("character in pathname for", SYSCALLS),
    ("may clash with future reserved word", RESERVED),
    ("Semicolon seems to be missing", SEMICOLON),
    ("Parentheses missing around", PARENTHESIS),
    ("interpreted as function", OTHER_SYNTAX),
    ("better written as", OTHER_SYNTAX),
    ("Found = in conditional", OTHER_SYNTAX),
    ("found where operator expected", OTHER_SYNTAX),
    ("\t(", OTHER_SYNTAX),
    ("Old package separator", OTHER_SYNTAX),
    (" operator", OTHER_SYNTAX),
    ("Can't open ", INPLACE),
    ("page overflow", OTHER_IO),
    ("Not enough format arguments", OTHER_SYNTAX),
    ("given is experimental", SMARTMATCH),
    ("when is experimental", SMARTMATCH),
    ("Smartmatch is experimental", SMARTMATCH),
    ("signatures feature is experimental", SIGNATURES),
    ("Aliasing via reference is experimental", REFALIASING),
    ("isa is experimental", ISA),
    ("Declaring references is experimental", DECLARED_REFS),
    ("try/catch is experimental", TRY),
    ("Too late to run", VOID),
];

/// Parts of messages that Perl gives even if warnings haven't been enabled.
const SEVERE: &[&str] = &[
    "Can't open ",
    "Wide character in",
    "Malformed UTF-8 character",
    "Integer overflow in",
    "Prototype mismatch",
    "Constant subroutine",
    "found where operator expected",
    "Semicolon seems to be missing",
    "Operator or semicolon missing before",
    "resolved as operator",
    "\t(",
    " is experimental",
];

/// Does the text contain one of these parts?
fn contains_any(text: &[u8], parts: &[&str]) -> bool {
    parts.iter().any(|part| memchr::memmem::find(text, part.as_bytes()).is_some())
}

/// Category of a warning by its text.
fn category(text: &[u8]) -> u64 {
    MESSAGES.iter().find(|(part, _)| contains_any(text, &[part])).map_or(MISC, |(_, c)| *c)
}

/// Is one of the two bits of a category set?
fn is_set(mask: &[u8], category: usize, bit: usize) -> bool {
    mask.get(category / 4).is_some_and(|b| b >> (category % 4 * 2 + bit) & 1 != 0)
}

fn set(mask: &mut [u8], category: usize, bit: usize, on: bool) {
    let Some(b) = mask.get_mut(category / 4) else { return };
    let flag = 1 << (category % 4 * 2 + bit);
    if on { *b |= flag } else { *b &= !flag }
}

impl Warnings {
    /// The pragmas are changed by Perl code.
    pub fn new(pragmas: Pragmas) -> Warnings {
        let bits = match &pragmas.mask {
            Some(mask) => {
                let enabled = CATEGORIES.iter().enumerate().filter(|(i, _)| is_set(mask, *i, 0));
                let fatal = if mask.iter().any(|b| b & 0xaa != 0) { FATAL } else { 0 };
                enabled.fold(SET | fatal, |bits, (_, (_, bit))| bits | bit)
            }
            None => 0,
        };
        let bits = if pragmas.hints & NO_OVERLOADING != 0 { bits | PLAIN_OBJECTS } else { bits };
        let bits = if pragmas.hints & 1 != 0 { bits | INTEGER } else { bits };
        let state = PRAGMAS.with_borrow_mut(|all| {
            let i = all.iter().position(|p| *p == pragmas).unwrap_or_else(|| {
                all.push(pragmas);
                all.len() - 1
            });
            // (nobody has so many different combinations)
            u16::try_from(i).unwrap_or(0)
        });
        Warnings { bits, state }
    }

    /// The effect of the pragmas as Perl code sees it.
    pub fn pragmas(self) -> Pragmas {
        PRAGMAS.with_borrow(|all| all.get(usize::from(self.state)).cloned().unwrap_or_default())
    }

    /// Is a bit of `$^H` set?
    pub fn has_hint(self, bit: u32) -> bool {
        PRAGMAS.with_borrow(|all| all.get(usize::from(self.state)).is_some_and(|p| p.hints & bit != 0))
    }

    /// A value of `%^H`.
    pub fn hint_value(self, name: &str) -> Option<Sv> {
        PRAGMAS.with_borrow(|all| {
            let pragmas = all.get(usize::from(self.state))?;
            pragmas.hash.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone())
        })
    }

    /// `$^H`
    pub fn set_hints(&mut self, hints: u32) {
        *self = Warnings::new(Pragmas { hints, ..self.pragmas() });
    }

    /// `use warnings LIST` if `on` is set, otherwise `no warnings LIST`. The error is the name of
    /// a category that doesn't exist.
    pub fn change(&mut self, on: bool, list: &[Sv]) -> Result<(), PStr> {
        let mut pragmas = self.pragmas();
        let mut mask = pragmas.mask.take().map_or_else(default_mask, PStr::into_vec);
        let mut words: Vec<PStr> = list.iter().map(Sv::to_pstr).collect();
        if words.is_empty() || matches!(&words[..], [w] if w == "FATAL" || on && w == "NONFATAL") {
            words.push("all".into());
        }
        let mut fatal = None;
        for word in &words {
            let (word, on) = match &word[..] {
                b"FATAL" | b"NONFATAL" if on => {
                    fatal = Some(*word == "FATAL");
                    continue;
                }
                b"FATAL" => continue,
                [b'-', name @ ..] if on => (name, false),
                name => (name, on),
            };
            if word == b"all" {
                // (this includes bits that don't have a meaning yet)
                let fatal = if on { fatal } else { Some(false) };
                let bits = |old: u8| if on { old | 0x55 } else { old & !0x55 };
                let errors = |old: u8| fatal.map_or(old, |f| if f { old | 0xaa } else { old & !0xaa });
                mask.iter_mut().for_each(|b| *b = errors(bits(*b)));
                continue;
            }
            for i in members(word).ok_or_else(|| PStr::from(word))? {
                set(&mut mask, i, 0, on);
                if let Some(fatal) = if on { fatal } else { Some(false) } {
                    set(&mut mask, i, 1, fatal);
                }
            }
        }
        *self = Warnings::new(Pragmas { mask: Some(mask.into()), ..pragmas });
        Ok(())
    }

    /// Is the category with this name enabled at this moment?
    pub fn allow_name(self, name: &str) -> bool {
        let Some((i, (_, bit))) = CATEGORIES.iter().enumerate().find(|(_, c)| c.0 == name) else { return false };
        if *bit != 0 { self.allow(*bit) } else { self.pragmas().mask.is_some_and(|mask| is_set(&mask, i, 0)) }
    }

    /// `use integer`
    pub fn uses_integer(self) -> bool {
        self.bits & INTEGER != 0
    }

    /// Have objects the operators of their classes here?
    pub fn has_operators(self) -> bool {
        self.bits & PLAIN_OBJECTS == 0
    }

    /// Are the warnings in a category enabled at this moment?
    pub fn allow(self, category: u64) -> bool {
        self.fixed(category).unwrap_or_else(symtab::warnings_enabled)
    }

    /// Is a warning with this text enabled at this moment?
    pub fn allow_text(self, text: &[u8]) -> bool {
        self.fixed_for_text(text).unwrap_or_else(symtab::warnings_enabled)
    }

    /// Is a warning with this text enabled? `None` if `$^W` decides when the code runs.
    pub fn fixed_for_text(self, text: &[u8]) -> Option<bool> {
        // (Perl doesn't look at the pragma here)
        if text.starts_with(b"Semicolon seems to be missing") {
            return Some(true);
        }
        self.fixed(category(text)).or_else(|| contains_any(text, SEVERE).then_some(true))
    }

    fn fixed(self, category: u64) -> Option<bool> {
        (self.bits & SET != 0).then_some(self.bits & category != 0)
    }

    /// Is a warning with this text an error (`use warnings FATAL => 'all'`)?
    pub fn is_fatal(self, text: &[u8]) -> bool {
        self.bits & FATAL != 0 && {
            let bit = category(text);
            let number = CATEGORIES.iter().position(|(_, b)| *b == bit).unwrap_or(0);
            self.pragmas().mask.is_some_and(|mask| is_set(&mask, number, 1))
        }
    }
}

/// The warnings that are enabled before the first pragma.
fn default_mask() -> Vec<u8> {
    if !symtab::warnings_enabled() {
        return DEFAULT.to_vec();
    }
    vec![0x55; DEFAULT.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(changes: &[(bool, &[&str])]) -> Warnings {
        let mut w = Warnings::default();
        for (on, list) in changes {
            w.change(*on, &list.iter().map(|n| Sv::str(*n)).collect::<Vec<_>>()).unwrap();
        }
        w
    }

    /// Tested in Perl with code like this, for both values of `$^W`:
    /// perl -e '$^W = 0; eval q{no warnings "once"; my $u; my $s = "a$u"; $s = "abc" + 1}'
    #[test]
    fn pragmas() {
        let show = |w: Warnings| [w.allow(UNINITIALIZED), w.allow(NUMERIC), w.allow(VOID)];
        for (global, once) in [(false, [false; 3]), (true, [true; 3])] {
            let old = symtab::enable_warnings(global);
            assert_eq!(show(Warnings::default()), [global; 3]);
            assert_eq!(show(after(&[(true, &[])])), [true; 3]);
            assert_eq!(show(after(&[(false, &[])])), [false; 3]);
            assert_eq!(show(after(&[(false, &["once"])])), once);
            assert_eq!(show(after(&[(true, &["numeric"])])), [global, true, global]);
            assert_eq!(show(after(&[(true, &[]), (false, &["uninitialized", "void"])])), [false, true, false]);
            symtab::enable_warnings(old);
        }
        // the variable has no influence after one of them
        let old = symtab::enable_warnings(true);
        let w = after(&[(false, &["once"])]);
        symtab::enable_warnings(false);
        assert_eq!(show(w), [true; 3]);
        symtab::enable_warnings(old);
        let text = b"Use of uninitialized value in join";
        assert!(after(&[(true, &["FATAL", "all"])]).is_fatal(text));
        assert!(after(&[(true, &["void", "FATAL", "uninitialized"])]).is_fatal(text));
        assert!(!after(&[(true, &["FATAL", "void"])]).is_fatal(text));
        assert!(!after(&[(true, &["FATAL", "all"]), (false, &[])]).is_fatal(text));
        assert_eq!(Warnings::default().change(true, &[Sv::str("nosuch")]), Err("nosuch".into()));
    }

    /// perl -Mwarnings -e 'for (["io"], ["syntax"], ["all", "-experimental"]) {
    ///     ${^WARNING_BITS} = ""; warnings->import(@$_); print unpack("H*", ${^WARNING_BITS}), "\n" }'
    #[test]
    fn bits_of_categories() {
        let mask = |list: &[&str]| {
            let mut w = Warnings::new(Pragmas { mask: Some(vec![0; 19].into()), ..Pragmas::default() });
            w.change(true, &list.iter().map(|n| Sv::str(*n)).collect::<Vec<_>>()).unwrap();
            w.pragmas().mask.unwrap().iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        assert_eq!(mask(&["io"]), "00545500000000000000000000000400000000");
        assert_eq!(mask(&["syntax"]), "00000000000000555515004000000000000000");
        assert_eq!(mask(&["all", "-experimental"]), "55555555555555555555555515000440050440");
        assert_eq!(mask(&["FATAL", "utf8"]), "0000000000000000000000033f000000000000");
    }

    #[test]
    fn categories() {
        assert_eq!(category(b"Argument \"a\" isn't numeric in addition (+)"), NUMERIC);
        assert_eq!(category(b"Negative repeat count does nothing"), NUMERIC);
        assert_eq!(category(b"Illegal hexadecimal digit 'y' ignored"), DIGIT);
        assert_eq!(category(b"Odd number of elements in hash assignment"), MISC);
        assert_eq!(category(b"Scalar value @x[0] better written as $x[0]"), OTHER_SYNTAX);
        assert!(after(&[(true, &[]), (false, &["syntax"])]).allow_text(b"Useless use of a constant (5) in void context"));
        assert!(!after(&[(true, &[]), (false, &["syntax"])]).allow_text(b"Ambiguous use of -x resolved as -&x()"));
    }
}
