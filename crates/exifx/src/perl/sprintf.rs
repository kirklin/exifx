// SPDX-License-Identifier: GPL-3.0-or-later
//! Perl's `sprintf`.

use super::{PStr, Sv};

/// `sprintf($format, @args)`
pub fn sprintf(format: &[u8], args: &[Sv]) -> PStr {
    let _ = args;
    format.into() // TODO(port)
}

/// `sprintf` with arguments of any type: `psprintf!("%.2f mm", x)`.
#[macro_export]
macro_rules! psprintf {
    ($fmt:expr $(, $arg:expr)* $(,)?) => {
        $crate::perl::sprintf(::std::convert::AsRef::<[u8]>::as_ref($fmt), &[$($crate::perl::Sv::from($arg)),*])
    };
}
