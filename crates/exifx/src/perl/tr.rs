// SPDX-License-Identifier: GPL-3.0-or-later
//! `tr///`: transliteration of byte strings.

/// `$text =~ tr/from/to/flags`: replace bytes in place. Ranges ("a-z") and the flags
/// c, d, s and r are supported. Returns the number of bytes that matched.
pub fn tr(text: &mut Vec<u8>, from: &[u8], to: &[u8], flags: &str) -> usize {
    let _ = (text, from, to, flags);
    0 // TODO(port)
}

/// `$text =~ tr/chars//dc`: keep only the bytes listed.
pub fn keep(text: &[u8], chars: &[u8]) -> super::PStr {
    let mut v = text.to_vec();
    tr(&mut v, chars, b"", "dc");
    v.into()
}
