// SPDX-License-Identifier: GPL-3.0-or-later
// (being ported by "geo")
//! Port of `Geolocation.pm`.

crate::subs! { "Image::ExifTool::Geolocation" =>
}

/// `$geoDir`: directory of the geolocation database.
pub fn set_geo_dir(dir: crate::perl::Sv) {
    let _ = dir; // TODO(port)
}
