// SPDX-License-Identifier: GPL-3.0-or-later
//! Perl's `pack` and `unpack`.

use super::{PStr, Sv};

/// `pack($template, @args)`
pub fn pack(template: impl AsRef<[u8]>, args: &[Sv]) -> PStr {
    let _ = (template.as_ref(), args);
    PStr::EMPTY // TODO(port)
}

/// `unpack($template, $data)` in list context.
pub fn unpack(template: impl AsRef<[u8]>, data: &[u8]) -> Vec<Sv> {
    let _ = (template.as_ref(), data);
    Vec::new() // TODO(port)
}

/// `unpack($template, $data)` in scalar context: the first value.
pub fn unpack1(template: impl AsRef<[u8]>, data: &[u8]) -> Sv {
    unpack(template, data).into_iter().next().unwrap_or_default()
}
