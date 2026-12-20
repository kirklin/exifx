// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Shift.pl`.

use super::new_value::NvRef;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};

/// `CheckShift($type, $shift)`: is this a valid shift for a "Time" or "Number"? The shift starts
/// with its direction ("+" or "-").
pub fn check_shift(kind: &str, shift: &[u8]) -> Result<(), PStr> {
    let _ = (kind, shift);
    Ok(()) // TODO(port)
}

impl ExifTool {
    /// `$self->ApplyShift($func, $shift, $val, $nvHash)`: shift the raw value of a tag, and store
    /// the result as its new value. `kind` is "Time" or "Number".
    pub fn apply_shift(&mut self, kind: &str, shift: &PStr, val: &Sv, nv: &NvRef) -> Result<(), PStr> {
        let _ = (kind, shift, val, nv);
        Err("Shifting isn't implemented yet".into()) // TODO(port)
    }
}

crate::subs! { "Image::ExifTool" =>
}
