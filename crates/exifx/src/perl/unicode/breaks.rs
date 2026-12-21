// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a text can be divided: between characters as people see them (`\X`).

use super::properties::{self, Ranges};
use std::sync::LazyLock;

/// Kinds of characters (the property `Grapheme_Cluster_Break`), and pictures.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cluster {
    Other,
    Cr,
    Lf,
    Control,
    Extend,
    Joiner,
    Regional,
    Prepend,
    SpacingMark,
    L,
    V,
    T,
    Lv,
    Lvt,
    Picture,
}

/// Sets of characters with a value of a property, for all values that matter
fn sets<T: Copy>(property: &str, values: &[(&str, T)]) -> Vec<(Ranges, T)> {
    let row = |(value, kind): &(&str, T)| {
        let name = if value.contains('=') { value.to_string() } else { format!("{property}={value}") };
        Some((properties::lookup(name.as_bytes(), false)?, *kind))
    };
    values.iter().filter_map(row).collect()
}

fn cluster_kind(c: u32) -> Cluster {
    static SETS: LazyLock<Vec<(Ranges, Cluster)>> = LazyLock::new(|| {
        sets("gcb", &[
            ("ex", Cluster::Extend),
            ("sm", Cluster::SpacingMark),
            ("cn", Cluster::Control),
            ("pp", Cluster::Prepend),
            ("ri", Cluster::Regional),
            ("l", Cluster::L),
            ("v", Cluster::V),
            ("t", Cluster::T),
            ("lv", Cluster::Lv),
            ("lvt", Cluster::Lvt),
            ("extpict=y", Cluster::Picture),
        ])
    });
    match c {
        0x0d => Cluster::Cr,
        0x0a => Cluster::Lf,
        0x20..=0x7e => Cluster::Other,
        0x200d => Cluster::Joiner,
        _ => SETS.iter().find(|(set, _)| properties::contains(set, c)).map_or(Cluster::Other, |s| s.1),
    }
}

/// Number of characters that belong to the first one of a text, which people see as one. (The text must not be
/// empty.)
pub fn cluster_len(chars: impl Iterator<Item = u32>) -> usize {
    use Cluster::*;
    let mut len = 0;
    let mut last = Other;
    // flags of countries consist of two characters, and pictures can be joined
    let mut regional = 0;
    let mut in_picture = false;
    for c in chars {
        let kind = cluster_kind(c);
        let joined = match (last, kind) {
            _ if len == 0 => true,
            (Cr, Lf) => true,
            (Cr | Lf | Control, _) | (_, Cr | Lf | Control) => false,
            (L, L | V | Lv | Lvt) | (Lv | V, V | T) | (Lvt | T, T) => true,
            (_, Extend | Joiner | SpacingMark) | (Prepend, _) => true,
            (Joiner, Picture) => in_picture,
            (Regional, Regional) => regional % 2 == 1,
            _ => false,
        };
        if !joined {
            break;
        }
        regional = if kind == Regional { regional + 1 } else { 0 };
        in_picture = kind == Picture || (in_picture && matches!(kind, Extend | Joiner));
        last = kind;
        len += 1;
    }
    len
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lengths of `\X` in Perl.
    #[test]
    fn clusters() {
        for (text, want) in [
            ("ab", 1),
            ("\r\n\n", 2),
            ("\n\r", 1),
            ("e\u{301}\u{323}x", 3),
            ("\u{1f1e9}\u{1f1ea}\u{1f1eb}", 2),
            ("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}!", 5),
            ("\u{1f44d}\u{1f3fd}\u{1f44d}", 2),
            ("a\u{200d}\u{1f467}", 2),
            ("\u{1100}\u{1161}\u{11a8}\u{1100}", 3),
            ("\u{ac00}\u{11a8}x", 2),
            ("\u{600}1", 2),
            ("\u{301}\u{301}a", 2),
            ("\u{915}\u{93e}", 2),
        ] {
            assert_eq!(cluster_len(text.chars().map(u32::from)), want, "{text:?}");
        }
    }
}
