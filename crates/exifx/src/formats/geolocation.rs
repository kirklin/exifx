// SPDX-License-Identifier: GPL-3.0-or-later
// (being ported by "geo")
//! Port of `Geolocation.pm`.

crate::subs! { "Image::ExifTool::Geolocation" =>
}

/// `$geoDir`: directory of the geolocation database.
pub fn set_geo_dir(dir: crate::perl::Sv) {
    let _ = dir; // TODO(port)
}

/// A city that was found.
pub struct Match {
    /// Index of the database entry.
    pub entry: usize,
    /// Distance in kilometers and bearing in degrees, if a position was given.
    pub distance: Option<(crate::perl::Sv, crate::perl::Sv)>,
}

/// `$dbInfo`: description of the loaded database, or `None` if there was a problem.
pub fn db_info() -> Option<String> {
    None // TODO(port)
}

/// `Geolocate($arg, $opts)`: find cities by position ("lat,lon") or name
/// ("city,region,country"). Finds all that match if `multi` is set.
///
/// @perl Image::ExifTool::Geolocation::Geolocate
pub fn geolocate(arg: &crate::perl::PStr, opts: &crate::engine::options::Options, multi: bool) -> Vec<Match> {
    let _ = (arg, opts, multi);
    Vec::new() // TODO(port)
}

/// `GetEntry($entry, $lang)`: city, region, subregion, country code, country, time zone,
/// feature code, population, latitude, longitude and feature type.
///
/// @perl Image::ExifTool::Geolocation::GetEntry
pub fn get_entry(entry: usize, lang: &str) -> Vec<crate::perl::Sv> {
    let _ = (entry, lang);
    Vec::new() // TODO(port)
}
