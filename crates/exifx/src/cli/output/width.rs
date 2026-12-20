// SPDX-License-Identifier: GPL-3.0-or-later
//! Width of text on a terminal.
//!
//! ExifTool uses the module Unicode::GCString for this, if it is installed.

use super::width_tables::{COMBINING, WIDE};

/// Number of columns of a text. Most characters of Chinese, Japanese and Korean take two.
pub fn columns(text: &str) -> usize {
    text.chars().map(width).sum()
}

fn width(c: char) -> usize {
    match c as u32 {
        ..0x300 => 1,
        c if is_in(&WIDE, c) => 2,
        c if is_in(&COMBINING, c) => 0,
        _ => 1,
    }
}

fn is_in(ranges: &[(u32, u32)], c: u32) -> bool {
    let next = ranges.partition_point(|&(first, _)| first <= c);
    next > 0 && c <= ranges[next - 1].1
}

#[cfg(test)]
mod tests {
    use super::columns;

    #[test]
    fn widths() {
        assert_eq!(columns(""), 0);
        assert_eq!(columns("Größe\u{a0}(µm)"), 10);
        assert_eq!(columns("相机型号名称"), 12);
        assert_eq!(columns("カメラモデル名"), 14);
        assert_eq!(columns("ｶﾒﾗ"), 3);
        assert_eq!(columns("카메라"), 6);
        assert_eq!(columns("\u{110f}\u{1161}"), 2);
        assert_eq!(columns("e\u{301}"), 1);
        assert_eq!(columns("（ISO）"), 7);
        assert_eq!(columns("📷"), 2);
        assert_eq!(columns("\u{10ffff}"), 1);
    }
}
