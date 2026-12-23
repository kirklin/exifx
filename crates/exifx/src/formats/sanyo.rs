// SPDX-License-Identifier: GPL-3.0-or-later
//! Maker notes of Sanyo cameras.

use crate::tables::def::WrongOffset;

/// Correct wrong offsets in the maker notes of J1, J2, J4, S1, S3 and S4: they are ignored, because the values follow
/// each other.
pub fn fix_offset(o: &mut WrongOffset) -> Option<i64> {
    if o.tag == 0x100 {
        // just ignore the thumbnail when writing (its offset is garbage)
        return (!o.is_writing).then_some(o.offset);
    }
    let start = o.end;
    o.end += o.size + (o.size & 1);
    Some(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets() {
        let mut o = WrongOffset { tag: 0x200, offset: 5000, size: 7, end: 200, is_writing: false };
        assert_eq!((fix_offset(&mut o), o.end), (Some(200), 208));
        o.tag = 0x100;
        assert_eq!((fix_offset(&mut o), o.end), (Some(5000), 208));
        o.is_writing = true;
        assert_eq!(fix_offset(&mut o), None);
    }
}
