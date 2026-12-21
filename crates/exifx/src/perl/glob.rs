// SPDX-License-Identifier: GPL-3.0-or-later
//! Names of files that match a pattern, as in the module `File::Glob` of Perl.

use super::symtab::is_windows;
use super::objects;
use super::system::{self, UserKey};
use super::PStr;
use crate::engine::files::{path, path_bytes};

/// `glob($patterns)`: the names for each pattern. White space separates them, except in quotes.
pub fn glob(patterns: &[u8]) -> Vec<PStr> {
    split_patterns(patterns).iter().flat_map(|p| bsd_glob(p)).collect()
}

/// `File::Glob::bsd_glob($pattern)`: names of the files that match a pattern with "*", "?", "[...]", "{...}" and "~".
/// They are sorted for each alternative in braces. If there are no wildcards, the name doesn't have to exist.
pub fn bsd_glob(pattern: &[u8]) -> Vec<PStr> {
    let mut files = Vec::new();
    if !pattern.contains(&0) {
        let dos = is_windows();
        expand_braces(&unquote(pattern, dos), dos, &mut files);
    }
    files
}

/// The words of a list of patterns.
fn split_patterns(s: &[u8]) -> Vec<Vec<u8>> {
    let is_space = |c: &u8| c.is_ascii_whitespace() || *c == 0x0b;
    let mut words = Vec::new();
    let mut word: Option<Vec<u8>> = None;
    let mut rest = s;
    while let Some((&c, after)) = rest.split_first() {
        rest = after;
        match c {
            b'\'' | b'"' => {
                let word = word.get_or_insert_default();
                loop {
                    match rest {
                        [] => {
                            // a quote without an end: everything is used as one more pattern
                            let start = s.iter().take_while(|c| is_space(c)).count();
                            let end = s.iter().rposition(|c| !is_space(c)).map_or(start, |i| i + 1);
                            words.push(s[start..end].to_vec());
                            return words;
                        }
                        [b'\\', q, after @ ..] => {
                            if *q != c {
                                word.push(b'\\');
                            }
                            word.push(*q);
                            rest = after;
                        }
                        [q, after @ ..] => {
                            rest = after;
                            if *q == c {
                                break;
                            }
                            word.push(*q);
                        }
                    }
                }
            }
            b'\\' => {
                let word = word.get_or_insert_default();
                match rest.split_first() {
                    Some((q, after)) => {
                        if !matches!(q, b'\'' | b'"') {
                            word.push(c);
                        }
                        word.push(*q);
                        rest = after;
                    }
                    None => word.push(c),
                }
            }
            c if is_space(&c) => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// A character of a pattern, with this bit if it isn't special (after a backslash).
type Char = u16;
const QUOTED: Char = 0x4000;

/// The character itself.
fn plain(c: Char) -> u8 {
    c as u8
}

/// Find a special character.
fn find(pattern: &[Char], c: u8) -> Option<usize> {
    pattern.iter().position(|x| *x == Char::from(c))
}

/// Mark the characters after a backslash. On Windows it also separates the parts of a path, so only special
/// characters can be quoted.
fn unquote(pattern: &[u8], dos: bool) -> Vec<Char> {
    let mut out = Vec::with_capacity(pattern.len() + 2);
    let mut rest = pattern;
    if let ([drive, b':', after @ ..], true) = (pattern, dos) {
        // "C:*" belongs to the current directory of the drive
        if drive.is_ascii_alphabetic() && !matches!(after, [b'/' | b'\\', ..]) {
            out.extend([*drive, b':', b'.', b'/'].map(Char::from));
            rest = after;
        }
    }
    while let Some((&c, after)) = rest.split_first() {
        match after.first() {
            Some(&q) if c == b'\\' && (!dos || b"[]{}-~\\".contains(&q)) => {
                out.push(Char::from(q) | QUOTED);
                rest = &after[1..];
            }
            None if c == b'\\' => {
                out.push(Char::from(c) | QUOTED);
                break;
            }
            _ => {
                out.push(c.into());
                rest = after;
            }
        }
    }
    out
}

/// Find the files for each of the alternatives in braces.
fn expand_braces(pattern: &[Char], dos: bool, files: &mut Vec<PStr>) {
    let is = |i: usize, c: u8| pattern.get(i) == Some(&Char::from(c));
    let open = find(pattern, b'{').filter(|_| !(pattern.len() == 2 && is(0, b'{') && is(1, b'}')));
    let Some(open) = open else { return find_files(pattern, dos, files) };
    let after_set = |i: usize| find(&pattern[i..], b']').map_or(i, |n| i + n);
    // the brace that belongs to it, and the ends of the alternatives
    let (mut depth, mut ends) = (0, Vec::new());
    let mut i = open + 1;
    loop {
        if i >= pattern.len() {
            // the braces don't match: the rest is ignored
            return find_files(&pattern[..open], dos, files);
        }
        if is(i, b'[') {
            i = after_set(i);
        } else if is(i, b'{') {
            depth += 1;
        } else if is(i, b',') && depth == 0 {
            ends.push(i);
        } else if is(i, b'}') {
            if depth == 0 {
                break;
            }
            depth -= 1;
        }
        i += 1;
    }
    ends.push(i);
    let mut start = open + 1;
    for end in ends {
        expand_braces(&[&pattern[..open], &pattern[start..end], &pattern[i + 1..]].concat(), dos, files);
        start = end + 1;
    }
}

/// A part of a pattern without alternatives.
enum Item {
    Char(u8),
    /// `*`
    All,
    /// `?`
    One,
    /// `[...]`: the ranges, and whether the character must not be in them.
    Set(Vec<(u8, u8)>, bool),
}

/// Find the files for a pattern without alternatives.
fn find_files(pattern: &[Char], dos: bool, files: &mut Vec<PStr>) {
    let is_separator = |c: &Char| plain(*c) == b'/' || (dos && plain(*c) == b'\\');
    let pattern = expand_home(pattern);
    let mut items = Vec::with_capacity(pattern.len());
    let mut i = 0;
    while let Some(&c) = pattern.get(i) {
        i += 1;
        items.push(match u8::try_from(c) {
            Ok(b'[') => {
                let negate = pattern.get(i) == Some(&b'!'.into());
                let start = i + usize::from(negate);
                // ("]" as the first character is part of the set)
                let end = pattern.get(start + 1..).and_then(|rest| find(rest, b']'));
                match end {
                    // (the end of the set isn't found if it belongs to the next part of the path)
                    Some(n) if pattern[start..start + n + 1].iter().any(is_separator) => return,
                    Some(n) => {
                        i = start + n + 2;
                        Item::Set(ranges(&pattern[start..i - 1]), negate)
                    }
                    None => Item::Char(b'['),
                }
            }
            Ok(b'?') => Item::One,
            Ok(b'*') => match items.last() {
                Some(Item::All) => continue,
                _ => Item::All,
            },
            _ => Item::Char(plain(c)),
        });
    }
    let mut found = Vec::new();
    if !items.is_empty() {
        find_in(Vec::new(), &items, dos, &mut found);
    }
    if found.is_empty() && items.iter().all(|i| matches!(i, Item::Char(_))) {
        found.push(pattern.iter().map(|c| plain(*c)).collect());
    }
    // (sorted without regard to case, and characters that aren't ASCII are negative numbers)
    let key = |f: &Vec<u8>| f.iter().chain([&0]).map(|c| c.to_ascii_lowercase() as i8).collect::<Vec<i8>>();
    found.sort_by_cached_key(|f| (key(f), f.clone()));
    files.extend(found.into_iter().map(PStr::from));
}

/// The ranges of characters in a set like "a-z_".
fn ranges(mut set: &[Char]) -> Vec<(u8, u8)> {
    let mut out = Vec::new();
    while let Some((&from, rest)) = set.split_first() {
        // (a "-" at the end isn't special)
        let to = if rest.first() == Some(&b'-'.into()) { rest.get(1) } else { None };
        out.push((plain(from), plain(*to.unwrap_or(&from))));
        set = if to.is_some() { &rest[2..] } else { rest };
    }
    out
}

/// Add the files that match the rest of a pattern. The start of the path has no wildcards any more.
fn find_in(mut name: Vec<u8>, mut items: &[Item], dos: bool, files: &mut Vec<Vec<u8>>) {
    let is_separator = |i: &Item| matches!(i, Item::Char(b'/')) || (dos && matches!(i, Item::Char(b'\\')));
    while !items.is_empty() {
        let end = items.iter().position(is_separator).unwrap_or(items.len());
        let (part, rest) = items.split_at(end);
        if part.iter().all(|i| matches!(i, Item::Char(_))) {
            // no expansion
            let end = end + rest.iter().take_while(|i| is_separator(i)).count();
            name.extend(items[..end].iter().map(|i| if let Item::Char(c) = i { *c } else { 0 }));
            items = &items[end..];
            continue;
        }
        let read = std::fs::read_dir(if name.is_empty() { ".".into() } else { path(&name) });
        let Ok(read) = read else { return };
        let entries = read.flatten().map(|e| path_bytes(e.file_name().as_ref()));
        for file in [PStr::from("."), "..".into()].into_iter().chain(entries) {
            // (a dot at the start must be matched literally)
            if (!file.starts_with(b".") || matches!(part, [Item::Char(b'.'), ..])) && matches(part, &file, dos) {
                find_in([&name[..], &file].concat(), rest, dos, files);
            }
        }
        return;
    }
    if path(&name).symlink_metadata().is_ok() {
        files.push(name);
    }
}

/// Does the name of a file match a part of a pattern?
fn matches(pattern: &[Item], name: &[u8], ignore_case: bool) -> bool {
    let fold = |c: u8| if ignore_case { c.to_ascii_lowercase() } else { c };
    let (mut i, mut j) = (0, 0);
    // where to go on if there is no match after the last "*"
    let mut back = None;
    loop {
        let ok = match (pattern.get(i), name.get(j)) {
            (Some(Item::All), _) => {
                i += 1;
                back = Some((i, j));
                continue;
            }
            (None, None) => return true,
            (_, None) => return false,
            (None, Some(_)) => false,
            (Some(Item::One), Some(_)) => true,
            (Some(Item::Char(p)), Some(c)) => fold(*p) == fold(*c),
            (Some(Item::Set(ranges, negate)), Some(c)) => {
                ranges.iter().any(|(from, to)| (fold(*from)..=fold(*to)).contains(&fold(*c))) != *negate
            }
        };
        if ok {
            (i, j) = (i + 1, j + 1);
        } else if let Some((after, start)) = back {
            (i, j) = (after, start + 1);
            back = Some((after, start + 1));
        } else {
            return false;
        }
    }
}

/// Replace "~" or "~user" at the start by the home directory.
fn expand_home(pattern: &[Char]) -> Vec<Char> {
    let home = || {
        let rest = pattern.strip_prefix(&[b'~'.into()])?;
        let end = rest.iter().position(|c| *c == b'/'.into()).unwrap_or(rest.len());
        let user: Vec<u8> = rest[..end].iter().map(|c| plain(*c)).collect();
        let home = if user.is_empty() {
            let home = objects::env("HOME").defined();
            home.or_else(|| objects::env("USERPROFILE").defined().filter(|_| is_windows())).map(|h| h.to_pstr())
        } else {
            system::user(&UserKey::Name(user)).get(7).map(|dir| dir.to_pstr())
        };
        Some(home?.iter().map(|c| Char::from(*c)).chain(rest[end..].iter().copied()).collect())
    };
    home().unwrap_or_else(|| pattern.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::files::temporary;

    fn words(s: &str) -> Vec<String> {
        split_patterns(s.as_bytes()).into_iter().map(|w| String::from_utf8(w).unwrap()).collect()
    }

    #[test]
    fn lists_of_patterns() {
        assert_eq!(words(" a  b\n"), ["a", "b"]);
        assert_eq!(words(r#"'a b' "c d"x e\ f"#), ["a b", "c dx", r"e\ f"]);
        assert_eq!(words(r#"'a\'b' \"c a\b"#), ["a'b", "\"c", r"a\b"]);
        assert_eq!(words(" a 'b c "), ["a", "a 'b c"]); // (no end of the quote)
        assert_eq!(words("  "), [""; 0]);
    }

    /// The expected results are from Perl.
    #[test]
    fn patterns() {
        let dir = temporary("glob");
        std::fs::create_dir_all(format!("{dir}/dir")).unwrap();
        for name in ["a.exe", "Canon.jpg", "Nikon.jpg", "dir/a.txt", "a b", ".hidden", "Aa", "ab", "x[1]", "b.txt", "a\u{4e2d}"] {
            std::fs::write(format!("{dir}/{name}"), "").unwrap();
        }
        let found = |pattern: &str| -> Vec<String> {
            let files = bsd_glob(format!("{dir}/{pattern}").as_bytes());
            files.iter().map(|f| f.to_text().strip_prefix(&format!("{dir}/")).unwrap().to_string()).collect()
        };
        for (pattern, expected) in [
            ("a*", &["a\u{4e2d}", "a b", "a.exe", "ab"][..]),
            ("*", &["a\u{4e2d}", "a b", "a.exe", "Aa", "ab", "b.txt", "Canon.jpg", "dir", "Nikon.jpg", "x[1]"]),
            ("{*.exe,nosuch,b*}", &["a.exe", "nosuch", "b.txt"]),
            ("{a,{b,c}d}e", &["ae", "bde", "cde"]),
            ("{[,]x,y}", &["y"]),
            ("{}x", &["x"]),
            ("x{a,b", &["x"]),
            ("a{b}", &["ab"]),
            ("{x\\,y,z}", &["x,y", "z"]),
            ("\\{a,b\\}", &["{a,b}"]),
            ("a\\*", &["a*"]),
            ("a\\", &["a\\"]),
            ("nosuch*", &[]),
            ("nosuch/*", &[]),
            ("[a", &["[a"]),
            ("[!]*", &[]),
            ("[!]a]*", &["Aa", "b.txt", "Canon.jpg", "dir", "Nikon.jpg", "x[1]"]),
            ("[^a]?", &["ab"]),
            ("[a-]b", &["ab"]),
            ("[a-a-b]*", &["a\u{4e2d}", "a b", "a.exe", "ab", "b.txt"]),
            ("x[[]1]", &["x[1]"]),
            ("x\\[1\\]", &["x[1]"]),
            ("[!d/]*", &[]),
            (".h*n", &[".hidden"]),
            (".*", &[".", "..", ".hidden"]),
            ("?hidden", &[]),
            ("*/*", &["dir/a.txt"]),
            ("dir//a*", &["dir//a.txt"]),
            ("d?r/../*.exe", &["dir/../a.exe"]),
            ("*/", &["dir/"]),
            ("*[xX]*", &["a.exe", "b.txt", "x[1]"]),
        ] {
            if !cfg!(windows) || !pattern.contains(['[', '\\', '*']) {
                assert_eq!(found(pattern), expected, "{pattern}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(bsd_glob(b"{}"), ["{}"]);
        assert_eq!(bsd_glob(b"{a,b}c"), ["ac", "bc"]);
        assert_eq!(bsd_glob(b""), [""]);
        assert_eq!(bsd_glob(b"~no such user/x"), ["~no such user/x"]);
    }

    /// With the rules of Windows
    #[test]
    fn dos_patterns() {
        let text = |s: &str| -> String { unquote(s.as_bytes(), true).iter().map(|c| char::from(plain(*c))).collect() };
        assert_eq!(text(r"a\b\[c\\d"), r"a\b[c\d");
        assert_eq!(text("C:*"), "C:./*");
        assert_eq!(text("C:/*"), "C:/*");
        assert!(matches(&[Item::Char(b'a'), Item::All, Item::Char(b'G')], b"AbcG", true));
        assert!(!matches(&[Item::Char(b'a'), Item::All, Item::Char(b'G')], b"AbcG", false));
    }
}
