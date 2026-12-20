// SPDX-License-Identifier: GPL-3.0-or-later
//! Pointers that must be changed when a block of data is moved (`Fixup.pm`).
//!
//! 1. Create a [`Fixup`] for each block of data that contains pointers.
//! 2. Call [`Fixup::add`] with the offset of each pointer in the block, and
//!    [`Fixup::add_fixup`] for blocks that it contains.
//! 3. Add the necessary pointer offset to `shift`.
//! 4. Add the data size to `start` if data is added before the block (this also
//!    shifts the pointers by the same amount).
//! 5. Call [`Fixup::apply`] to change all pointers.

use crate::engine::binary::{byte_order, get16s, get16u, get32s, get32u, put16, put32, set16, set32, set_order, Order};
use crate::perl::PStr;
use std::cell::{Cell, RefCell};
use std::fmt::Write;
use std::rc::Rc;

pub type FixupRef = Rc<Fixup>;

/// Kind of pointer: the key of the `Pointers` hash.
#[derive(Clone, PartialEq)]
struct Kind {
    order: Order,
    /// 16-bit pointer (instead of 32-bit).
    short: bool,
    marker: Option<PStr>,
}

#[derive(Default)]
pub struct Fixup {
    /// Position in the data where a zero pointer points to.
    pub start: Cell<i64>,
    /// Amount to shift offsets (relative to `start`).
    pub shift: Cell<i64>,
    pointers: RefCell<Vec<(Kind, Vec<i64>)>>,
    /// `exists $$fixup{Pointers}`: a pointer has been added, or contained fixups were applied.
    has_pointers: Cell<bool>,
    fixups: RefCell<Vec<FixupRef>>,
}

impl Fixup {
    pub fn new() -> FixupRef {
        Rc::new(Fixup::default())
    }

    /// Independent copy, including contained fixups.
    ///
    /// @perl Image::ExifTool::Fixup::Clone
    pub fn deep_clone(&self) -> FixupRef {
        Rc::new(Fixup {
            start: self.start.clone(),
            shift: self.shift.clone(),
            pointers: self.pointers.clone(),
            has_pointers: self.has_pointers.clone(),
            fixups: RefCell::new(self.fixups.borrow().iter().map(|f| f.deep_clone()).collect()),
        })
    }

    /// `$$fixup{Start} += $n`
    pub fn add_start(&self, n: i64) {
        self.start.set(self.start.get() + n);
    }

    /// `$$fixup{Shift} += $n`
    pub fn add_shift(&self, n: i64) {
        self.shift.set(self.shift.get() + n);
    }

    /// Add a 32-bit pointer in the current byte order.
    pub fn add(&self, pointer: i64) {
        self.add_pointer(pointer, None, false);
    }

    /// Add a 32-bit pointer that can be found by a marker name.
    pub fn add_marked(&self, pointer: i64, marker: impl Into<PStr>) {
        self.add_pointer(pointer, Some(marker.into()), false);
    }

    /// Add a pointer with optional marker and format ("int16u" or "int32u").
    ///
    /// @perl Image::ExifTool::Fixup::AddFixup
    pub fn add_pointer(&self, pointer: i64, marker: Option<PStr>, short: bool) {
        self.push(Kind { order: byte_order(), short, marker }, &[pointer]);
    }

    fn push(&self, kind: Kind, list: &[i64]) {
        self.has_pointers.set(true);
        let mut p = self.pointers.borrow_mut();
        match p.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, l)) => l.extend_from_slice(list),
            None => p.push((kind, list.to_vec())),
        }
    }

    /// Add the fixup of a block contained in this one.
    pub fn add_fixup(&self, f: &FixupRef) {
        self.fixups.borrow_mut().push(f.clone());
    }

    /// Change all pointers in the data. Contained fixups are merged into this one,
    /// and `start` and `shift` are reset to zero. A pointer that isn't completely in the data
    /// makes it longer.
    ///
    /// @perl Image::ExifTool::Fixup::ApplyFixup
    pub fn apply(&self, data: &mut Vec<u8>) {
        let start = self.start.get();
        let shift = self.shift.get() + start; // make shift relative to start
        if start != 0 || shift != 0 {
            let save = byte_order();
            for (kind, list) in self.pointers.borrow_mut().iter_mut() {
                set_order(kind.order);
                for p in list {
                    *p += start; // update pointer to new start location
                    if shift == 0 {
                        continue;
                    }
                    // (must get as signed integer in case it was negative before)
                    if kind.short {
                        put(&set16(get16s(data, *p) + shift), data, *p);
                    } else {
                        put(&set32(get32s(data, *p) + shift), data, *p);
                    }
                }
            }
            set_order(save);
        }
        // recurse into contained fixups
        let fixups = self.fixups.take();
        if !fixups.is_empty() {
            self.has_pointers.set(true);
        }
        for f in fixups {
            // adjust the subfixup start and shift
            f.add_start(start);
            f.add_shift(shift - start);
            f.apply(data);
            // add all pointers to our collapsed lists
            for (kind, list) in f.pointers.take() {
                self.push(kind, &list);
            }
            f.has_pointers.set(false);
        }
        self.start.set(0);
        self.shift.set(0);
    }

    /// True if there are no pointers (contained fixups aren't considered).
    ///
    /// @perl Image::ExifTool::Fixup::IsEmpty
    pub fn is_empty(&self) -> bool {
        self.pointers.borrow().iter().all(|(_, l)| l.is_empty())
    }

    /// Is there a pointer with this marker? (As in ExifTool, contained fixups are only
    /// considered if this one has pointers too.)
    ///
    /// @perl Image::ExifTool::Fixup::HasMarker
    pub fn has_marker(&self, marker: &str) -> bool {
        self.has_pointers.get()
            && (self.pointers.borrow().iter().any(|(k, _)| is_marker(k, marker))
                || self.fixups.borrow().iter().any(|f| f.has_marker(marker)))
    }

    /// Set all pointers with a marker to a value. `offset` is the start of the data
    /// covered by this fixup.
    ///
    /// @perl Image::ExifTool::Fixup::SetMarkerPointers
    pub fn set_marker_pointers(&self, data: &mut [u8], marker: &str, value: i64, offset: i64) {
        let start = self.start.get() + offset;
        let save = byte_order();
        for (kind, list) in self.pointers.borrow().iter() {
            if kind.marker.as_ref().is_none_or(|m| *m != marker) {
                continue;
            }
            set_order(kind.order);
            for p in list {
                if kind.short { put16(value, data, p + start) } else { put32(value, data, p + start) }
            }
        }
        set_order(save);
        for f in self.fixups.borrow().iter() {
            f.set_marker_pointers(data, marker, value, start);
        }
    }

    /// Values of the pointers with a marker.
    ///
    /// @perl Image::ExifTool::Fixup::GetMarkerPointers
    pub fn marker_pointers(&self, data: &[u8], marker: &str, offset: i64) -> Vec<i64> {
        let start = self.start.get() + offset;
        let mut out = Vec::new();
        let save = byte_order();
        for (kind, list) in self.pointers.borrow().iter().filter(|(k, _)| is_marker(k, marker)) {
            set_order(kind.order);
            out.extend(list.iter().map(|p| if kind.short { get16u(data, p + start) } else { get32u(data, p + start) }));
        }
        set_order(save);
        for f in self.fixups.borrow().iter() {
            out.extend(f.marker_pointers(data, marker, start));
        }
        out
    }

    /// Remove all pointers except those with a marker. (This doesn't change contained
    /// fixups.)
    pub fn retain_marker(&self, marker: &str) {
        self.pointers.borrow_mut().retain(|(k, _)| is_marker(k, marker));
    }

    /// Description for debugging.
    ///
    /// @perl Image::ExifTool::Fixup::Dump
    pub fn dump(&self, indent: &str) -> String {
        let mut s = format!("{indent}Fixup start=0x{:x} shift=0x{:x}\n", self.start.get(), self.shift.get());
        for (k, l) in self.pointers.borrow().iter() {
            let list: Vec<String> = l.iter().map(i64::to_string).collect();
            let m = k.marker.as_ref().map(|m| format!("_{m}")).unwrap_or_default();
            let _ = writeln!(s, "{indent}  {}{}{m}: {}", k.order.name(), if k.short { "2" } else { "" }, list.join(" "));
        }
        for f in self.fixups.borrow().iter() {
            s += &f.dump(&format!("{indent}  "));
        }
        s
    }
}

impl std::fmt::Debug for Fixup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.dump(""))
    }
}

/// `/_$marker$/`: the marker may also be the last part of a longer name.
/// Overwrite bytes like an assignment to `substr` in Perl: the data can end in or before them.
fn put(bytes: &[u8], data: &mut Vec<u8>, pos: i64) {
    let Some(start) = usize::try_from(pos).ok().filter(|p| *p <= data.len()) else { return };
    let end = data.len().min(start + bytes.len());
    data.splice(start..end, bytes.iter().copied());
}

fn is_marker(k: &Kind, marker: &str) -> bool {
    k.marker.as_ref().is_some_and(|m| {
        m.strip_suffix(marker.as_bytes()).is_some_and(|rest| rest.is_empty() || rest.ends_with(b"_"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_fixups() {
        set_order(Order::Big);
        let mut data = vec![0u8; 24];
        put32(8, &mut data, 4);
        put32(2, &mut data, 16);
        let f = Fixup::new();
        f.add(4);
        let sub = Fixup::new();
        sub.add_marked(4, "Preview");
        sub.add_start(12);
        f.add_fixup(&sub);
        assert!(f.has_marker("Preview"));
        assert_eq!(f.marker_pointers(&data, "Preview", 0), [2]);
        f.add_shift(100);
        f.apply(&mut data);
        assert_eq!(get32u(&data, 4), 108);
        assert_eq!(get32u(&data, 16), 114);
        assert_eq!(f.marker_pointers(&data, "Preview", 0), [114]);
        f.retain_marker("Preview");
        assert!(!f.is_empty());
        f.retain_marker("Other");
        assert!(f.is_empty());
    }

    /// `HasMarker` returns 0 for a fixup without pointers of its own.
    /// Maker notes of Sony cameras can have such pointers, because ExifTool expects two numbers in
    /// `HiddenInfo`: one number is stored in the entry of the directory.
    #[test]
    fn pointers_at_the_end_of_the_data() {
        set_order(Order::Little);
        for (pointer, expected) in [
            (4, &[1, 2, 3, 4, 9, 0, 0, 0][..]),
            (2, &[1, 2, 9, 0, 0, 0]),
            (0, &[10, 2, 3, 4]),
            (5, &[1, 2, 3, 4]),
        ] {
            let f = Fixup::new();
            f.add(pointer);
            f.add_shift(9);
            let mut data = vec![1, 2, 3, 4];
            f.apply(&mut data);
            assert_eq!(data, expected, "pointer at {pointer}");
        }
    }

    #[test]
    fn markers_of_contained_fixups() {
        set_order(Order::Little);
        let (f, sub) = (Fixup::new(), Fixup::new());
        sub.add_marked(0, "Some_Image");
        f.add_fixup(&sub);
        assert!(sub.has_marker("Image") && sub.has_marker("Some_Image") && !sub.has_marker("mage"));
        assert!(!f.has_marker("Image") && !f.deep_clone().has_marker("Image"));
        f.apply(&mut vec![0; 4]);
        assert!(f.has_marker("Image") && f.deep_clone().has_marker("Image") && !sub.has_marker("Image"));
    }
}
