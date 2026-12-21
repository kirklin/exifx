// SPDX-License-Identifier: GPL-3.0-or-later
//! What Perl knows about characters: version 13.0 of Unicode, which Perl 5.34 uses.
//!
//! The tables are made by `tools/unicode.pl` from the data of Perl.

pub mod breaks;
pub mod cases;
mod lines;
pub mod names;
pub mod normalize;
pub mod properties;

/// A number in base 16 from one of the tables, or 0 if it isn't valid.
fn hex(s: &str) -> u32 {
    u32::from_str_radix(s, 16).unwrap_or(0)
}
