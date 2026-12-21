// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a line can end (`\b{lb}`). The numbers are those of the rules in the standard (UAX 14).

use super::breaks::{sets, Place};
use super::properties::{self, Ranges};
use std::sync::LazyLock;

/// Kinds of characters (the property `Line_Break`)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Line {
    /// Letters, and everything that is treated like them
    AL,
    /// A character after which a line has to end
    BK,
    CR,
    LF,
    /// Marks that belong to the character before them
    CM,
    ZWJ,
    SP,
    ZW,
    WJ,
    GL,
    CL,
    CP,
    /// The same if it is wide (in the scripts of East Asia)
    WideCP,
    EX,
    IS,
    SY,
    OP,
    WideOP,
    QU,
    NS,
    B2,
    CB,
    BA,
    HY,
    BB,
    HL,
    IN,
    NU,
    ID,
    EB,
    EM,
    PR,
    PO,
    JL,
    JV,
    JT,
    H2,
    H3,
    RI,
    /// A picture that isn't assigned yet
    Picture,
}

fn line_kind(c: u32) -> Line {
    use Line::*;
    static WIDE: LazyLock<Vec<Ranges>> = LazyLock::new(|| {
        ["ea=f", "ea=w", "ea=h"].iter().filter_map(|n| properties::lookup(n.as_bytes(), false)).collect()
    });
    static MARKS: LazyLock<Vec<Ranges>> =
        LazyLock::new(|| ["gc=mn", "gc=mc"].iter().filter_map(|n| properties::lookup(n.as_bytes(), false)).collect());
    static PICTURES: LazyLock<Option<Ranges>> = LazyLock::new(|| properties::lookup(b"extpict=y", false));
    static UNASSIGNED: LazyLock<Option<Ranges>> = LazyLock::new(|| properties::lookup(b"gc=cn", false));
    static SETS: LazyLock<Vec<(Ranges, Option<Line>)>> = LazyLock::new(|| {
        let known = [
            ("al", AL), ("nu", NU), ("ba", BA), ("cm", CM), ("gl", GL), ("cl", CL), ("cp", CP), ("ex", EX), ("is", IS),
            ("sy", SY), ("op", OP), ("qu", QU), ("ns", NS), ("cj", NS), ("b2", B2), ("cb", CB), ("hy", HY), ("bb", BB),
            ("hl", HL), ("in", IN), ("id", ID), ("eb", EB), ("em", EM), ("pr", PR), ("po", PO), ("jl", JL), ("jv", JV),
            ("jt", JT), ("h2", H2), ("h3", H3), ("ri", RI), ("bk", BK), ("nl", BK), ("wj", WJ), ("zw", ZW),
        ];
        let known = known.map(|(name, kind)| (name, Some(kind)));
        // (the scripts of South East Asia would need a dictionary)
        sets("lb", &[&known[..], &[("sa", None)]].concat())
    });
    match c {
        0x20 => return SP,
        0x0d => return CR,
        0x0a => return LF,
        0x200d => return ZWJ,
        _ => {}
    }
    let is_in = |sets: &[Ranges]| sets.iter().any(|s| properties::contains(s, c));
    let kind = match SETS.iter().find(|(set, _)| properties::contains(set, c)) {
        Some((_, Some(kind))) => *kind,
        Some((_, None)) if is_in(&MARKS) => CM,
        _ => AL,
    };
    match kind {
        OP if is_in(&WIDE) => WideOP,
        CP if is_in(&WIDE) => WideCP,
        ID | AL if is_in(PICTURES.as_slice()) && is_in(UNASSIGNED.as_slice()) => Picture,
        kind => kind,
    }
}

/// The kind of the character before a position, without marks that belong to it (rules 9 and 10).
fn last_kind(mut at: Place<'_>) -> Option<(Line, Place<'_>)> {
    let first = line_kind(at.back()?.0);
    while let Some((c, place)) = at.back() {
        match line_kind(c) {
            Line::CM | Line::ZWJ => at = place,
            // (there is nothing that they could belong to)
            Line::BK | Line::CR | Line::LF | Line::SP | Line::ZW if matches!(first, Line::CM | Line::ZWJ) => break,
            kind => return Some((kind, place)),
        }
    }
    Some((Line::AL, at))
}

/// Can a line end at this position? (It isn't at the start or end of the text.)
pub(super) fn is_line_break(at: Place<'_>) -> bool {
    use Line::*;
    let (Some((c, _)), Some((d, after))) = (at.back(), at.next()) else { return true };
    let (raw, next) = (line_kind(c), line_kind(d));
    match (raw, next) {
        (CR, LF) => return false,                       // 5
        (BK | CR | LF, _) => return true,               // 4, 5
        (_, BK | CR | LF | SP | ZW) => return false,    // 6, 7
        _ => {}
    }
    // the last character that isn't a space
    let mut start = at;
    let mut has_spaces = false;
    while let Some((c, place)) = start.back().filter(|(c, _)| line_kind(*c) == SP) {
        debug_assert_eq!(c, 0x20);
        has_spaces = true;
        start = place;
    }
    let before_spaces = last_kind(start);
    if before_spaces.is_some_and(|(k, _)| k == ZW) {
        return true; // 8
    }
    if raw == ZWJ {
        return false; // 8a
    }
    if matches!(next, CM | ZWJ) && raw != SP {
        return false; // 9
    }
    let next = if matches!(next, CM | ZWJ) { AL } else { next };
    let (last, rest) = match before_spaces {
        Some((kind, rest)) if !has_spaces => (kind, rest),
        _ => (SP, start),
    };
    if next == WJ || last == WJ || last == GL {
        return false; // 11, 12
    }
    if next == GL && !matches!(last, SP | BA | HY) {
        return false; // 12a
    }
    if matches!(next, CL | CP | WideCP | EX | IS | SY) {
        return false; // 13
    }
    match (before_spaces.map(|x| x.0), next) {
        (Some(OP | WideOP), _) => return false,                     // 14
        (Some(QU), OP | WideOP) => return false,                    // 15
        (Some(CL | CP | WideCP), NS) | (Some(B2), B2) => return false, // 16, 17
        _ => {}
    }
    if last == SP {
        return true; // 18
    }
    let is_letter = |k| matches!(k, AL | HL);
    let is_korean = |k| matches!(k, JL | JV | JT | H2 | H3);
    match (last, next) {
        (_, QU) | (QU, _) => false,                                 // 19
        (_, CB) | (CB, _) => true,                                  // 20
        (_, BA | HY | NS) | (BB, _) => false,                       // 21
        (HY | BA, _) if last_kind(rest).is_some_and(|x| x.0 == HL) => false, // 21a
        (SY, HL) => false,                                          // 21b
        (_, IN) => false,                                           // 22
        (AL | HL, NU) | (NU, AL | HL) => false,                     // 23
        (PR, ID | EB | EM) | (ID | EB | EM, PO) => false,           // 23a
        (PR | PO, AL | HL) | (AL | HL, PR | PO) => false,           // 24
        // 25
        (CL | CP | WideCP, PO | PR) => is_after_number(rest),
        (NU, PO | PR | NU) | (HY | PO | PR, NU) => false,
        (IS | SY, NU | PO | PR) => is_after_number(rest),
        (PO | PR, OP | WideOP) => !after.next().is_some_and(|(c, _)| line_kind(c) == NU),
        (JL, JL | JV | H2 | H3) | (JV | H2, JV | JT) | (JT | H3, JT) => false, // 26
        (PR, k) if is_korean(k) => false,                           // 27
        (k, PO) if is_korean(k) => false,
        (a, b) if is_letter(a) && is_letter(b) => false,            // 28
        (IS, AL | HL) => false,                                     // 29
        (AL | HL | NU, OP) | (CP, AL | HL | NU) => false,           // 30
        (RI, RI) => {
            // 30a
            let mut count = 0;
            let mut place = at;
            while let Some((RI, p)) = last_kind(place) {
                count += 1;
                place = p;
            }
            count % 2 == 0
        }
        (EB | Picture, EM) => false,                                // 30b
        _ => true,
    }
}

/// Isn't there a number before a position?
fn is_after_number(mut at: Place<'_>) -> bool {
    while let Some((kind, place)) = last_kind(at) {
        match kind {
            Line::NU => return false,
            Line::IS | Line::SY => at = place,
            _ => break,
        }
    }
    true
}
