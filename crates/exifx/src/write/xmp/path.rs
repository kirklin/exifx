// SPDX-License-Identifier: GPL-3.0-or-later
//! List indices in property paths, and paths with any index.
//!
//! The first digit of an index is the number of digits that follow.

use crate::perl::PStr;
use std::ops::Range;

/// `join '/', @props`
pub fn join(props: &[PStr]) -> PStr {
    props.iter().map(|p| &p[..]).collect::<Vec<_>>().join(&b'/').into()
}

/// `split '/', $path`
pub fn split(path: &PStr) -> Vec<PStr> {
    let mut props = Vec::new();
    let mut start = 0;
    for (i, _) in path.iter().enumerate().filter(|(_, b)| **b == b'/') {
        props.push(path.slice(start..i));
        start = i + 1;
    }
    props.push(path.slice(start..));
    props
}

fn count_digits(s: &[u8]) -> usize {
    s.iter().take_while(|b| b.is_ascii_digit()).count()
}

/// Value of the digits, or the largest number.
fn number(digits: &[u8]) -> u64 {
    digits.iter().fold(0, |n: u64, b| n.saturating_mul(10).saturating_add(u64::from(b.wrapping_sub(b'0'))))
}

/// Index of an item in a list: "10" for the first one (number 0).
pub fn index(n: u64) -> String {
    let n = n.to_string();
    format!("{}{n}", n.len())
}

/// Number of the item with an index.
pub fn index_number(index: &[u8]) -> u64 {
    number(index.get(1..).unwrap_or_default())
}

/// Position of the first index: `/ (\d+)/`.
pub fn first_index(path: &[u8]) -> Option<Range<usize>> {
    let start = path.windows(2).position(|w| w[0] == b' ' && w[1].is_ascii_digit())? + 1;
    Some(start..start + count_digits(&path[start..]))
}

/// Position of the last index: `/.* (\d+)/`.
pub fn last_index(path: &[u8]) -> Option<Range<usize>> {
    last_index_before(path, path.len())
}

fn last_index_before(path: &[u8], end: usize) -> Option<Range<usize>> {
    let is_index = |i: &usize| path[*i] == b' ' && path.get(i + 1).is_some_and(u8::is_ascii_digit);
    let start = (0..end).rev().find(is_index)? + 1;
    Some(start..start + count_digits(&path[start..]))
}

/// Position of the last index but one, which is the index of a list in a list:
/// `/.* (\d+)(.*? \d+)/`.
pub fn outer_index(path: &[u8]) -> Option<Range<usize>> {
    last_index_before(path, last_index(path)?.start - 1)
}

/// Replace an index in a path.
pub fn set_index(path: &PStr, at: &Range<usize>, index: &str) -> PStr {
    [&path[..at.start], index.as_bytes(), &path[at.end..]].concat().into()
}

/// Change the index at the end of a path to the next one. Returns false if there is none.
pub fn increment(path: &mut PStr) -> bool {
    match last_index(path) {
        Some(at) if at.end == path.len() && at.len() > 1 => {
            *path = set_index(path, &at, &index(index_number(&path[at.clone()]) + 1));
            true
        }
        _ => false,
    }
}

/// The path without the digits at its end. (All items of a list have this in common.)
pub fn without_index(path: &PStr) -> PStr {
    let n = path.iter().rev().take_while(|b| b.is_ascii_digit()).count();
    path.slice(..path.len() - n)
}

/// How property names are compared by [`match_start`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Names {
    Same,
    /// Ignore the case, and the type of lists.
    Similar,
}

/// `/^(Bag|Seq|Alt)$/i`
fn is_list_type(s: Option<&[u8]>) -> bool {
    s.is_some_and(|s| [b"Bag", b"Seq", b"Alt"].iter().any(|t| s.eq_ignore_ascii_case(*t)))
}

/// Match the beginning of a path with another path, in which the list indices stand for any
/// index. Returns the length of the matching part.
///
/// In ExifTool, this is a regular expression made with `s/ \d+/ \\d+/g`.
pub fn match_start(path: &[u8], pattern: &[u8], names: Names) -> Option<usize> {
    const RDF: &[u8] = b"/rdf:";
    let (mut i, mut p) = (0, 0);
    while let Some(&c) = pattern.get(p) {
        let b = *path.get(i)?;
        let is_same = b == c || (names == Names::Similar && b.eq_ignore_ascii_case(&c));
        if !is_same {
            return None;
        }
        i += 1;
        p += 1;
        if c == b' ' {
            let n = count_digits(&pattern[p..]);
            if n > 0 {
                let m = count_digits(&path[i..]);
                if m == 0 {
                    return None;
                }
                p += n;
                i += m;
            }
        } else if names == Names::Similar
            && c == b':'
            && pattern[..p].ends_with(RDF)
            && pattern.get(p + 3) == Some(&b'/')
            && is_list_type(pattern.get(p..p + 3))
        {
            if !is_list_type(path.get(i..i + 3)) {
                return None;
            }
            p += 3;
            i += 3;
        }
    }
    Some(i)
}

/// Is the path the same as another one except for the list indices?
pub fn matches(path: &[u8], pattern: &[u8]) -> bool {
    match_start(path, pattern, Names::Same) == Some(path.len())
}

/// Does the property belong to the structure with this path (with any list indices)? Returns
/// the length of the path of the structure.
pub fn match_structure(path: &[u8], pattern: &[u8]) -> Option<usize> {
    match_start(path, pattern, Names::Same).filter(|n| matches!(path.get(*n), None | Some(b'/')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_indices() {
        assert_eq!([0, 9, 10, 123].map(index), ["10", "19", "210", "3123"]);
        assert_eq!([&b"10"[..], b"19", b"210", b"3123", b"1", b""].map(index_number), [0, 9, 10, 123, 0, 0]);
        let path = PStr::from("plus:Custom/rdf:Bag/rdf:li 19/rdf:Alt/rdf:li 210");
        let (last, outer) = (last_index(&path).unwrap(), outer_index(&path).unwrap());
        assert_eq!((&path[last.clone()], &path[outer.clone()]), (&b"210"[..], &b"19"[..]));
        assert_eq!(set_index(&path, &outer, "210"), "plus:Custom/rdf:Bag/rdf:li 210/rdf:Alt/rdf:li 210");
        assert_eq!(first_index(&path), Some(outer));
        assert_eq!(outer_index(b"dc:title/rdf:Alt/rdf:li 10"), None);
        assert_eq!(last_index(b"dc:format"), None);
        assert_eq!(without_index(&path), "plus:Custom/rdf:Bag/rdf:li 19/rdf:Alt/rdf:li ");
        let next = |s: &str| {
            let mut path = s.into();
            increment(&mut path).then_some(path.to_text().into_owned())
        };
        assert_eq!(next("dc:subject/rdf:Bag/rdf:li 19").unwrap(), "dc:subject/rdf:Bag/rdf:li 210");
        assert_eq!(next("dc:subject/rdf:Bag/rdf:li 1"), None);
        assert_eq!(next("a/rdf:li 19/b"), None);
    }

    #[test]
    fn paths_with_any_index() {
        let pattern = b"a:b/rdf:Bag/rdf:li 10/c:D";
        assert!(matches(b"a:b/rdf:Bag/rdf:li 213/c:D", pattern));
        assert!(!matches(b"a:b/rdf:Bag/rdf:li 213/c:d", pattern));
        assert!(!matches(b"a:b/rdf:Bag/rdf:li/c:D", pattern));
        assert!(!matches(b"a:b/rdf:Bag/rdf:li 10/c:D/e", pattern));
        assert_eq!(match_structure(b"a:b/rdf:Bag/rdf:li 213/c:D/e", pattern), Some(26));
        assert_eq!(match_structure(b"a:b/rdf:Bag/rdf:li 213/c:Dx", pattern), None);
        assert_eq!(match_start(b"A:B/RDF:seq/rdf:LI 5/C:d", pattern, Names::Similar), Some(24));
        assert_eq!(match_start(b"a:b/rdf:Sex/rdf:li 5/c:D", pattern, Names::Similar), None);
        // (the type of a list matters if it is the last element)
        assert_eq!(match_start(b"a:b/rdf:Seq", b"a:b/rdf:Bag", Names::Similar), None);
    }
}
