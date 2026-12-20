// SPDX-License-Identifier: GPL-3.0-or-later
//! Wildcards in file names, as in `File::Glob::bsd_glob` and as on Windows.

use super::bytes::cat;
use super::names::has_wildcards;
use crate::engine::files::{path, path_bytes};
use crate::perl::PStr;

/// Names of the files that match a pattern with "*", "?", "[...]", "{...}" and "~". If the
/// pattern has none of these, it is returned as it is.
pub fn glob(pattern: &[u8]) -> Vec<PStr> {
    let mut files = Vec::new();
    for pattern in expand_braces(pattern) {
        let pattern = expand_home(pattern);
        let mut found = Vec::new();
        let start = usize::from(pattern.starts_with(b"/"));
        find(&pattern[..start], &pattern[start..], &mut found);
        // (sorted without regard to case, like bsd_glob with GLOB_ALPHASORT)
        found.sort_by_cached_key(|f| (f.to_ascii_lowercase(), f.clone()));
        files.extend(found);
    }
    if files.is_empty() && !pattern.iter().any(|b| b"*?[".contains(b)) {
        files.push(pattern.into());
    }
    files
}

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

/// Add the files in `dir` that match the rest of the pattern.
fn find(dir: &[u8], pattern: &[u8], files: &mut Vec<PStr>) {
    let n = pattern.iter().position(|&b| b == b'/').unwrap_or(pattern.len());
    let (name, rest) = pattern.split_at(n);
    let add = |name: &[u8], files: &mut Vec<PStr>| {
        let full = cat![dir, name];
        if rest.is_empty() {
            files.push(full.into());
        } else if path(&full).is_dir() {
            let slashes = rest.iter().take_while(|&&b| b == b'/').count();
            find(&cat![full, "/"], &rest[slashes..], files);
        }
    };
    if !name.iter().any(|b| b"*?[".contains(b)) {
        let name = unquote(name);
        if path(&cat![dir, name]).symlink_metadata().is_ok() {
            add(&name, files);
        }
        return;
    }
    let read = std::fs::read_dir(if dir.is_empty() { ".".into() } else { path(dir) });
    for entry in read.into_iter().flatten().flatten() {
        let file = path_bytes(entry.file_name().as_ref());
        // (hidden files must be matched explicitly)
        if (!file.starts_with(b".") || name.starts_with(b".")) && matches(name, &file) {
            add(&file, files);
        }
    }
}

/// Remove backslashes that quote special characters.
fn unquote(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut it = s.iter();
    while let Some(&b) = it.next() {
        out.push(if b == b'\\' { it.next().copied().unwrap_or(b) } else { b });
    }
    out
}

/// Does a file name match a pattern?
fn matches(pattern: &[u8], name: &[u8]) -> bool {
    let starts_with = |c: u8| name.first() == Some(&c);
    let Some((&p, rest)) = pattern.split_first() else { return name.is_empty() };
    match p {
        b'*' => (0..=name.len()).any(|i| matches(rest, &name[i..])),
        b'?' => !name.is_empty() && matches(rest, &name[1..]),
        b'[' => {
            // ("]" as the first character is part of the set)
            let Some(end) = rest.iter().skip(1).position(|&b| b == b']').map(|n| n + 1) else {
                return starts_with(b'[') && matches(rest, &name[1..]);
            };
            let Some((&c, tail)) = name.split_first() else { return false };
            in_set(&rest[..end], c) && matches(&rest[end + 1..], tail)
        }
        b'\\' if !rest.is_empty() => starts_with(rest[0]) && matches(&rest[1..], &name[1..]),
        c => starts_with(c) && matches(rest, &name[1..]),
    }
}

/// Is a character in a set like "a-z_" or "!0-9"?
fn in_set(set: &[u8], c: u8) -> bool {
    let (negate, mut set) = match set.split_first() {
        Some((b'!', rest)) if !rest.is_empty() => (true, rest),
        _ => (false, set),
    };
    let mut found = false;
    while let Some((&a, rest)) = set.split_first() {
        match rest {
            [b'-', b, more @ ..] => {
                found |= (a..=*b).contains(&c);
                set = more;
            }
            _ => {
                found |= a == c;
                set = rest;
            }
        }
    }
    found != negate
}

/// Replace "{a,b}" by its alternatives. ("{}" is left alone.)
fn expand_braces(pattern: &[u8]) -> Vec<Vec<u8>> {
    let open = (0..pattern.len()).find(|&i| pattern[i] == b'{' && pattern.get(i + 1) != Some(&b'}'));
    let Some(open) = open else { return vec![pattern.to_vec()] };
    let mut depth = 0;
    let mut start = open + 1;
    let mut parts = Vec::new();
    for i in open..pattern.len() {
        match pattern[i] {
            b'{' => depth += 1,
            b',' if depth == 1 => {
                parts.push(&pattern[start..i]);
                start = i + 1;
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    parts.push(&pattern[start..i]);
                    let alternatives = parts.iter().map(|p| [&pattern[..open], p, &pattern[i + 1..]].concat());
                    return alternatives.flat_map(|p| expand_braces(&p)).collect();
                }
            }
            _ => {}
        }
    }
    vec![pattern.to_vec()] // (the braces don't match)
}

/// Replace "~" at the start by the home directory.
fn expand_home(pattern: Vec<u8>) -> Vec<u8> {
    match (pattern.strip_prefix(b"~"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(b"/") => {
            cat![path_bytes(home.as_ref()), rest]
        }
        _ => pattern,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert!(matches(b"*.jpg", b"a.jpg"));
        assert!(!matches(b"*.jpg", b"a.jpg_original"));
        assert!(matches(b"a?c*", b"abc"));
        assert!(matches(b"[a-c]x[!0-9]", b"bxy"));
        assert!(!matches(b"[a-c]x[!0-9]", b"bx1"));
        assert!(matches(b"\\*x", b"*x"));
        assert_eq!(expand_braces(b"a{b,c{d,e}}f"), [&b"abf"[..], b"acdf", b"acef"]);
        assert_eq!(expand_braces(b"a{}{b"), [b"a{}{b"]);
        assert_eq!(glob(b"/no/such/file"), ["/no/such/file"]);
        assert_eq!(glob(b"/no/such/file*"), [""; 0]);
    }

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
