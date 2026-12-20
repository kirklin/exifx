// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Sanyo.pm`.

use crate::perl::Sv;

/// Patch incorrect offsets in J1, J2, J4, S1, S3 and S4 maker notes: `$valuePtr` and
/// `$valEnd` (end of previous value) are changed. The other arguments are the value size, the
/// tag ID and a write flag. Returns the value that was changed last.
///
/// @perl Image::ExifTool::Sanyo::FixOffsets
fn fix_offsets(args: &mut [Sv]) -> Sv {
    let [value_ptr, val_end, size, id, rest @ ..] = args else { return Sv::Undef };
    // ignore existing offsets and calculate reasonable values instead
    if id.to_int() == 0x100 {
        // just ignore the SanyoThumbnail when writing (pointer is garbage)
        let flag = rest.first().cloned().unwrap_or_default();
        if !flag.truthy() {
            return flag;
        }
        *value_ptr = Sv::Undef;
        Sv::Undef
    } else {
        *value_ptr = val_end.clone(); // set value pointer to next logical location
        let size = size.to_int();
        // update end-of-value pointer
        *val_end = (val_end.to_int() + size + (size & 1)).into();
        val_end.clone()
    }
}

crate::subs! { "Image::ExifTool::Sanyo" =>
    Mut FixOffsets = |_, a| fix_offsets(a);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets() {
        let mut args = [5000, 200, 7, 0x200, 0].map(Sv::from);
        fix_offsets(&mut args);
        assert_eq!([args[0].to_int(), args[1].to_int()], [200, 208]);
        args[3] = 0x100.into();
        fix_offsets(&mut args);
        assert_eq!([args[0].to_int(), args[1].to_int()], [200, 208]);
        args[4] = 1.into();
        fix_offsets(&mut args);
        assert!(args[0].is_undef());
    }
}
