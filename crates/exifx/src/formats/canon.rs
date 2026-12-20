// SPDX-License-Identifier: GPL-3.0-or-later
// (being ported by "canikon")
//! Port of `Canon.pm`.

crate::subs! { "Image::ExifTool::Canon" =>
}

use super::exif::lens::LensNames;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};

/// `CalcSensorDiag($xres, $yres)`: diagonal of the sensor in mm, from the focal plane
/// resolution of images of the camera. `None` if it can't be calculated.
///
/// @perl Image::ExifTool::Canon::CalcSensorDiag
pub fn calc_sensor_diag(et: &mut ExifTool) -> Option<f64> {
    let _ = et;
    None // TODO(port)
}

/// `PrintLensID($printConv, $lensType, $shortFocal, $longFocal, $maxAperture, $lensModel)`: name
/// of a lens, from the properties of all lenses with the same type.
///
/// @perl Image::ExifTool::Canon::PrintLensID
pub fn print_lens_id(
    names: &LensNames,
    lens_type: &Sv,
    short: f64,
    long: f64,
    max_aperture: Option<f64>,
    model: &PStr,
) -> PStr {
    let _ = (names, short, long, max_aperture, model);
    lens_type.to_pstr() // TODO(port)
}
