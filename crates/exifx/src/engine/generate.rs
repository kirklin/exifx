// SPDX-License-Identifier: GPL-3.0-or-later
//! Values that are generated instead of read from a file: the current time and unique
//! IDs (from `Writer.pl`).

use super::convert::local_time_zone;
use super::ExifTool;
use crate::perl::{time, Sv};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::atomic::{AtomicU8, Ordering};

/// 64 random bits.
fn random() -> u64 {
    // (each hasher has different random keys)
    RandomState::new().build_hasher().finish()
}

/// `NewGUID()`: a new, random GUID.
///
/// @perl Image::ExifTool::NewGUID
pub fn new_guid() -> String {
    static COUNT: AtomicU8 = AtomicU8::new(0);
    super::binary::init_order();
    let t = time::localtime(time::now() as i64);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id() & 0xffff;
    let r = random() & 0xffff_ffff_ffff;
    format!(
        "{:04}{:02}{:02}{:02}{:02}{:02}{count:02X}{pid:04X}{r:012X}",
        t.year + 1900,
        t.mon + 1,
        t.mday,
        t.hour,
        t.min,
        t.sec
    )
}

/// `NewUUID()`: a version 4 ("random"), variant 1 UUID (RFC 9562, Section 5.4).
///
/// @perl Image::ExifTool::NewUUID
pub fn new_uuid() -> String {
    super::binary::init_order();
    let high = random() & !0xf000 | 0x4000;
    let low = random() & !(3 << 62) | 2 << 62;
    format!("{high:016X}{low:016X}")
}

impl ExifTool {
    /// `$self->TimeNow($tzFlag)`: current time in EXIF format, with or without time zone.
    /// The value is the same for everything that is done with one file.
    ///
    /// @perl Image::ExifTool::TimeNow
    pub fn time_now(&mut self, with_zone: bool) -> String {
        super::binary::init_order();
        let mut now = self.get("Now");
        if !now.truthy() {
            let time = time::now() as i64;
            let t = time::localtime(time);
            let text = format!(
                "{:4}:{:02}:{:02} {:02}:{:02}:{:02}",
                t.year + 1900,
                t.mon + 1,
                t.mday,
                t.hour,
                t.min,
                t.sec
            );
            now = Sv::list(vec![text.into(), local_time_zone(time).into()]);
            self.set("Now", now.clone());
        }
        let text = now.at(0).to_text();
        if with_zone { text + &now.at(1).to_text() } else { text }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_ids() {
        let (a, b) = (new_guid(), new_guid());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
        let (a, b) = (new_uuid(), new_uuid());
        assert_eq!(a.len(), 32);
        assert_eq!(&a[12..13], "4");
        assert!("89AB".contains(&a[16..17]));
        assert_ne!(a, b);
    }
}
