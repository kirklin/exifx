// SPDX-License-Identifier: GPL-3.0-or-later
//! Wildcards in file names on Windows, where the shell doesn't replace them.

use super::bytes::cat;
use super::names::has_wildcards;
use crate::engine::files::{path, path_bytes};
use crate::perl::PStr;

/// Names of the files that match a pattern with "*" and "?" in the last part of the path, without
/// regard to case. This is used on Windows, where the shell doesn't replace wildcards. `None` if
/// there are wildcards in the directory.
///
/// @perl main::FindFileWindows
pub fn find_file_windows(pattern: &[u8]) -> Option<Vec<PStr>> {
    let end = pattern.iter().rposition(|b| b":/".contains(b)).map_or(0, |i| i + 1);
    let (dir, name) = pattern.split_at(end);
    if has_wildcards(dir) {
        return None;
    }
    // (letters in upper case, so that names can be compared and sorted)
    let upper = |s: &[u8]| -> Vec<char> { String::from_utf8_lossy(s).to_uppercase().chars().collect() };
    let pattern = upper(name);
    let read = std::fs::read_dir(if dir.is_empty() { ".".into() } else { path(dir) });
    let names = read.into_iter().flatten().flatten().map(|e| path_bytes(e.file_name().as_ref()));
    let mut found: Vec<_> = names.map(|n| (upper(&n), n)).filter(|(n, _)| matches_simple(&pattern, n)).collect();
    found.sort();
    Some(found.into_iter().map(|(_, n)| cat![dir, n].into()).collect())
}

/// Does a name match a pattern where only "*" and "?" are special?
fn matches_simple(pattern: &[char], name: &[char]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some(('*', rest)) => (0..=name.len()).any(|i| matches_simple(rest, &name[i..])),
        Some((p, rest)) => name.split_first().is_some_and(|(c, n)| (*p == '?' || p == c) && matches_simple(rest, n)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows() {
        let dir = std::env::temp_dir().join(format!("exifx-glob-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["b.jpg", "A.JPG", "c.jpg_original", "\u{e9}.jpg", "[x].jpg"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        let dir_name = format!("{}/", dir.to_str().unwrap());
        let found = |pattern: &str| -> Vec<String> {
            let files = find_file_windows(format!("{dir_name}{pattern}").as_bytes()).unwrap();
            files.iter().map(|f| f.to_text().strip_prefix(&dir_name).unwrap().to_string()).collect()
        };
        assert_eq!(found("?.jpg").len(), 3);
        assert_eq!(found("?.jpg")[..2], ["A.JPG", "b.jpg"]);
        assert_eq!(found("[X].*"), ["[x].jpg"]);
        assert_eq!(found("*.jpg").len(), 4);
        assert_eq!(find_file_windows(b"a*/b.jpg"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
