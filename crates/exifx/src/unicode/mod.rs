// SPDX-License-Identifier: GPL-3.0-or-later
//! What is known about characters. The tables are those of Unicode 13.0, which ExifTool has with Perl 5.34. The numbers
//! in them are in base 16.

pub mod breaks;
pub mod cases;
mod lines;
pub mod names;
pub mod normalize;
pub mod properties;
pub mod utf8;
pub mod wide;

/// A number in base 16 from one of the tables, or 0 if it isn't valid.
fn hex(s: &str) -> u32 {
    u32::from_str_radix(s, 16).unwrap_or(0)
}
