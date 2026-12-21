// SPDX-License-Identifier: GPL-3.0-or-later
//! Which warnings are enabled at some place in Perl code: `use warnings`, `no warnings`, `$^W`.
//!
//! Without one of these pragmas, the variable `$^W` decides at the time when the code runs. The
//! `exiftool` script sets it after ExifTool has been loaded, so there are no warnings while a
//! configuration file is read, but there are some when a function that it defines is called.

use super::symtab::Package;
use super::{symtab, PStr, Sv};

/// Line of a statement, and the package and the warnings that are in effect there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Line {
    pub number: u32,
    pub warnings: Warnings,
    pub package: Package,
    /// `use strict 'refs'`
    pub strict_refs: bool,
}

/// The effect of the pragmas: categories of warnings that are enabled. All zero if `$^W` decides. (This also has
/// the effect of `no overloading`, which has to be known where the warnings are.)
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Warnings(u64);

/// One of the pragmas is in effect.
const SET: u64 = 1 << 63;
/// Warnings are errors.
const FATAL: u64 = 1 << 62;
/// `no overloading`: objects have no operators here.
const PLAIN_OBJECTS: u64 = 1 << 61;
const ALL: u64 = PLAIN_OBJECTS - 1;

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
const SMARTMATCH: u64 = 1 << 30;
const SIGNATURES: u64 = 1 << 31;
const REFALIASING: u64 = 1 << 32;
const OTHER_EXPERIMENTAL: u64 = 1 << 33;
const EXPERIMENTAL: u64 = SMARTMATCH | SIGNATURES | REFALIASING | OTHER_EXPERIMENTAL;
const IO: u64 = CLOSED | UNOPENED | OTHER_IO | NEWLINE | SYSCALLS;
const SYNTAX: u64 = AMBIGUOUS | DIGIT | PRINTF | RESERVED | SEMICOLON | PARENTHESIS | PROTOTYPE | OTHER_SYNTAX;

/// Names of categories. (Those with 0 are for warnings that don't exist here.)
#[rustfmt::skip]
const CATEGORIES: &[(&str, u64)] = &[
    ("all", ALL), ("ambiguous", AMBIGUOUS), ("bareword", 0), ("closed", CLOSED), ("closure", 0), ("debugging", 0),
    ("deprecated", 0), ("digit", DIGIT), ("exec", 0), ("exiting", EXITING), ("experimental", EXPERIMENTAL), ("glob", 0),
    ("illegalproto", 0), ("imprecision", 0), ("inplace", 0), ("internal", 0), ("io", IO), ("layer", 0), ("locale", 0),
    ("malloc", 0), ("misc", MISC), ("missing", MISSING), ("newline", NEWLINE), ("non_unicode", 0), ("nonchar", 0),
    ("numeric", NUMERIC), ("once", 0), ("overflow", OVERFLOW), ("pack", PACK), ("parenthesis", PARENTHESIS),
    ("pipe", 0), ("portable", PORTABLE), ("precedence", 0), ("printf", PRINTF), ("prototype", PROTOTYPE), ("qw", 0),
    ("recursion", RECURSION), ("redefine", REDEFINE), ("redundant", REDUNDANT), ("regexp", REGEXP),
    ("reserved", RESERVED), ("semicolon", SEMICOLON), ("severe", 0), ("shadow", SHADOW), ("signal", 0),
    ("substr", SUBSTR), ("surrogate", 0), ("syntax", SYNTAX), ("syscalls", SYSCALLS), ("taint", 0), ("threads", 0),
    ("uninitialized", UNINITIALIZED), ("unopened", UNOPENED), ("unpack", UNPACK), ("untie", 0), ("utf8", UTF8),
    ("void", VOID),
];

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
    ("Ambiguous use of", AMBIGUOUS),
    ("is ambiguous", AMBIGUOUS),
    ("Operator or semicolon missing", AMBIGUOUS),
    ("Missing argument in", MISSING),
    ("Redundant argument in", REDUNDANT),
    ("Invalid conversion", PRINTF),
    ("Invalid negative number", UTF8),
    ("Wide character in", UTF8),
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
    ("given is experimental", SMARTMATCH),
    ("when is experimental", SMARTMATCH),
    ("Smartmatch is experimental", SMARTMATCH),
    ("signatures feature is experimental", SIGNATURES),
    ("Aliasing via reference is experimental", REFALIASING),
    (" is experimental", OTHER_EXPERIMENTAL),
    ("Too late to run", VOID),
];

/// Parts of messages that Perl gives even if warnings haven't been enabled.
const SEVERE: &[&str] = &[
    "Wide character in",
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

impl Warnings {
    /// `use warnings LIST` if `on` is set, otherwise `no warnings LIST`. The error is the name of
    /// a category that doesn't exist.
    pub fn change(&mut self, on: bool, list: &[Sv]) -> Result<(), PStr> {
        let mut bits = self.0;
        if bits & SET == 0 {
            bits |= SET | if symtab::warnings_enabled() { ALL } else { EXPERIMENTAL };
        }
        let mut categories = 0;
        let mut only_flags = true;
        for name in list.iter().map(Sv::to_pstr) {
            match &name[..] {
                b"FATAL" => bits |= FATAL,
                b"NONFATAL" => bits &= !FATAL,
                _ if name.starts_with(b"experimental::") => {
                    only_flags = false;
                    categories |= match &name[14..] {
                        b"smartmatch" => SMARTMATCH,
                        b"signatures" => SIGNATURES,
                        b"refaliasing" => REFALIASING,
                        _ => OTHER_EXPERIMENTAL,
                    };
                }
                _ => {
                    only_flags = false;
                    let known = CATEGORIES.iter().find(|(n, _)| n.as_bytes() == &name[..]);
                    categories |= known.ok_or_else(|| name.clone())?.1;
                }
            }
        }
        if only_flags {
            categories = ALL;
        }
        self.0 = match (on, categories) {
            (true, _) => bits | categories,
            (false, ALL) => SET | bits & PLAIN_OBJECTS,
            (false, _) => bits & !categories,
        };
        Ok(())
    }

    /// `no overloading` and `use overloading`
    pub fn use_operators(&mut self, on: bool) {
        self.0 = if on { self.0 & !PLAIN_OBJECTS } else { self.0 | PLAIN_OBJECTS };
    }

    /// Have objects the operators of their classes here?
    pub fn has_operators(self) -> bool {
        self.0 & PLAIN_OBJECTS == 0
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
        (self.0 & SET != 0).then_some(self.0 & category != 0)
    }

    /// Are warnings errors (`use warnings FATAL => 'all'`)?
    pub fn are_fatal(self) -> bool {
        self.0 & FATAL != 0
    }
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
        assert!(after(&[(true, &["FATAL", "all"])]).are_fatal());
        assert!(!after(&[(true, &["FATAL", "all"]), (false, &[])]).are_fatal());
        assert_eq!(Warnings::default().change(true, &[Sv::str("nosuch")]), Err("nosuch".into()));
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
