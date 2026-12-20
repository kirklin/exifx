// SPDX-License-Identifier: GPL-3.0-or-later
//! Changes of data in memory.
//!
//! ExifTool repairs some damaged maker notes in place, and everything that refers to the same data
//! sees the change: the EXIF block that can be extracted as a whole, the HTML dump, and maker notes
//! that are rebuilt. Data is never changed here, so the changes are kept in a list and applied
//! where they are visible in ExifTool.

use crate::perl::PStr;

/// All changes of the data of a file.
#[derive(Default)]
pub struct Patches {
    /// Changed copies, and the data from which they were made. (They are kept so that no other data
    /// can have the same address.)
    copies: Vec<(PStr, PStr)>,
    /// Addresses in the original data, with the new bytes
    changes: Vec<(usize, u8)>,
}

impl Patches {
    /// Address of data in memory, or of the original data if this is a changed copy.
    fn address(&self, data: &PStr) -> usize {
        let mut address = data.as_ptr() as usize;
        // (a copy may have been made from an older copy)
        for (copy, original) in self.copies.iter().rev() {
            let offset = address.checked_sub(copy.as_ptr() as usize);
            if let Some(n) = offset.filter(|n| *n < copy.len()) {
                address = original.as_ptr() as usize + n;
            }
        }
        address
    }

    /// Change some bytes of data, and return the changed copy.
    pub fn change(&mut self, data: &PStr, pos: usize, new: &[u8]) -> PStr {
        let start = self.address(data) + pos;
        let mut copy = data.to_vec();
        for (i, b) in new.iter().enumerate() {
            if let Some(place) = copy.get_mut(pos + i) {
                *place = *b;
                self.changes.push((start + i, *b));
            }
        }
        let copy = PStr::from(copy);
        self.copies.push((copy.clone(), data.clone()));
        copy
    }

    /// Get data with all changes that have been made to it.
    pub fn apply(&self, data: &PStr) -> PStr {
        let start = self.address(data);
        let mut copy: Option<Vec<u8>> = None;
        for (address, new) in &self.changes {
            if let Some(n) = address.checked_sub(start).filter(|n| *n < data.len()) {
                copy.get_or_insert_with(|| data.to_vec())[n] = *new;
            }
        }
        copy.map_or_else(|| data.clone(), PStr::from)
    }

    /// Number of changes, to find out if there are new ones.
    pub fn count(&self) -> usize {
        self.changes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_changes_are_seen_through_all_references() {
        let mut p = Patches::default();
        let block = PStr::from("0123456789");
        let part = block.substr(4, 4);
        assert_eq!(p.apply(&block), block);
        // a change of a part is seen in the whole block, and the other way round
        let changed = p.change(&part, 1, b"ab");
        assert_eq!(changed, "4ab7");
        assert_eq!(p.apply(&block), "01234ab789");
        assert_eq!(p.apply(&part), "4ab7");
        // so is a change of the changed copy
        assert_eq!(p.change(&changed.substr(2, 2), 0, b"X"), "X7");
        assert_eq!(p.apply(&block), "01234aX789");
        assert_eq!(p.apply(&changed), "4aX7");
        // data with the same content somewhere else doesn't change
        let other = PStr::from("0123456789");
        assert_eq!(p.apply(&other), "0123456789");
        // nothing is written after the end
        assert_eq!(p.change(&other, 9, b"YZ"), "012345678Y");
        assert_eq!(p.count(), 4);
    }
}
