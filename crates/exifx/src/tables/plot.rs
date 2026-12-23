// SPDX-License-Identifier: GPL-3.0-or-later
//! Tag tables.

use super::def::TextNames;

pub static MARKER_DATA: TextNames = &[
    ("circle", r#"<circle cx="4" cy="4" r="2.667""#),
    ("diamond", "<path d=\"M4 1 l3 3 -3 3 -3 -3 z\""),
    ("down", "<path d=\"M4 7.2 l2.667 -5.333 -5.333 0 z\""),
    ("left", "<path d=\"M0.8 4 l5.333 2.667 0 -5.333 z\""),
    ("pentagon", "<path d=\"M4 1 L6.853 3.073 5.763 6.427 2.237 6.427 1.147 3.073 z\""),
    ("plus", "<path d=\"M2.75 1 l2.5 0 0 1.75 1.75 0 0 2.5 -1.75 0 0 1.75 -2.5 0 0 -1.75 -1.75 0 0 -2.5 1.75 0 z\""),
    ("right", "<path d=\"M7.2 4 l-5.333 2.667 0 -5.333 z\""),
    ("square", "<path d=\"M1.667 1.667 l4.667 0 0 4.667 -4.667 0 z\""),
    (
        "star",
        "<path d=\"M4 0.8 L5 2.625 7.043 3.011 5.617 4.525 5.881 6.589 4 5.7 2.119 6.589 2.383 4.525 0.957 3.011 3 2.625 z\"",
    ),
    ("triangle", "<path d=\"M4 0.8 l2.667 5.333 -5.333 0 z\""),
];
