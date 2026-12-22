// SPDX-License-Identifier: GPL-3.0-or-later
//! The source of modules that are written in Perl: those of Perl's library, and a few of exifx.
//!
//! All files are compressed together. They are unpacked up to the one that is needed, so those that are used
//! most often come first. See `archive` in `build.rs` for the format.

use crate::perl::PStr;
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::io::Read;
use std::sync::OnceLock;

static ARCHIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/perl.bin"));

/// The start and the end of each file in the unpacked data.
struct Index {
    files: FxHashMap<&'static str, (usize, usize)>,
    packed: &'static [u8],
}

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let (size, rest) = ARCHIVE.split_first_chunk().map_or((0, ARCHIVE), |(n, rest)| (u32::from_le_bytes(*n), rest));
        let (list, packed) = rest.split_at_checked(size as usize).unwrap_or_default();
        let mut start = 0;
        let files = std::str::from_utf8(list).unwrap_or_default().lines().filter_map(|line| {
            let (name, size) = line.split_once('\t')?;
            let first = start;
            start += size.parse::<usize>().ok()?;
            Some((name, (first, start)))
        });
        Index { files: files.collect(), packed }
    })
}

/// The data that has been unpacked so far.
struct Unpacked {
    text: Vec<u8>,
    rest: brotli::Decompressor<&'static [u8]>,
}

/// Is this one of the files that are different from those of Perl, or don't exist there?
pub fn is_own(name: &str) -> bool {
    include_str!("../lib/order.txt").lines().any(|line| line == name)
}

/// The contents of a file.
pub fn source(name: &str) -> Option<PStr> {
    thread_local! {
        static UNPACKED: RefCell<Option<Unpacked>> = const { RefCell::new(None) };
    }
    let (start, end) = *index().files.get(name)?;
    UNPACKED.with_borrow_mut(|u| {
        let new = || Unpacked { text: Vec::new(), rest: brotli::Decompressor::new(index().packed, 1 << 16) };
        let u = u.get_or_insert_with(new);
        let missing = end.saturating_sub(u.text.len());
        (&mut u.rest).take(missing as u64).read_to_end(&mut u.text).ok()?;
        u.text.get(start..end).map(PStr::from)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_can_be_unpacked() {
        assert!(source("Carp.pm").is_some() && source("Carp").is_none());
        let mut names: Vec<&str> = index().files.keys().copied().collect();
        names.sort_unstable();
        for name in names {
            let text = source(name).unwrap().to_text().into_owned();
            let package = name.trim_end_matches(".pm").rsplit('/').next().unwrap().to_string();
            assert!(text.contains(&package) || name.ends_with(".pl") || name == "unicore/Name.pm", "{name}");
        }
        assert!(source("NoSuchFile.pm").is_none());
    }
}
