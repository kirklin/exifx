// SPDX-License-Identifier: GPL-3.0-or-later
//! Geolocation tags: the city for the position or place names in a file (from
//! `DoneExtract`).

use super::{globals, ExifTool};
use crate::formats::geolocation::{self, SearchOptions};
use crate::perl::{catch_warnings, num, regex, PStr, Sv};
use crate::rx;

/// Tags to read if none are specified.
const DEFAULT_TAGS: &[&str] = &[
    "GPSLatitude",
    "GPSLongitude",
    "GPSLatitudeRef",
    "GPSLongitudeRef",
    "GPSCoordinates",
    "LocationShownGPSLatitude",
    "LocationShownGPSLongitude",
    "XMP:City",
    "State",
    "CountryCode",
    "Country",
    "IPTC:City",
    "Province-State",
    "Country-PrimaryLocationCode",
    "Country-PrimaryLocationName",
    "LocationShownCity",
    "LocationShownProvinceState",
    "LocationShownCountryCode",
    "LocationShownCountryName",
];

/// What the tags of the file say about the place.
#[derive(Default)]
struct Place {
    /// Latitude, longitude, and perhaps more.
    coord: Vec<Option<Sv>>,
    /// The hemispheres (N or S, E or W).
    coord_ref: [Sv; 2],
    /// City, region, country... of the first city found.
    city: Vec<PStr>,
    /// Another city was found: ignore the tags that follow.
    city_done: bool,
}

impl Place {
    fn has_position(&self) -> bool {
        self.coord.len() > 1 && self.coord[..2].iter().all(Option::is_some)
    }

    fn add(&mut self, tag: &PStr, val: Sv) {
        let has = |s: &[u8]| tag.windows(s.len()).any(|w| w == s);
        if has(b"Coordinates") {
            if !self.has_position() {
                self.coord = regex::split_words(&val.to_pstr()).into_iter().map(|w| Some(Sv::Str(w))).collect();
            }
        } else if has(b"Latitude") || has(b"Longitude") {
            let i = usize::from(!has(b"Latitude"));
            if tag.ends_with(b"Ref") {
                if !self.coord_ref[i].truthy() {
                    self.coord_ref[i] = val;
                }
            } else {
                if self.coord.len() <= i {
                    self.coord.resize(i + 1, None);
                }
                self.coord[i].get_or_insert(val);
            }
        } else if has(b"City") {
            // handle city tags (save info for first city found)
            if self.city.is_empty() {
                self.city.push(val.to_pstr());
            } else {
                self.city_done = true;
            }
        } else if !self.city.is_empty() && !self.city_done {
            self.city.push(val.to_pstr());
        }
    }

    /// Argument for the search, or `None` if there is no information.
    fn search(mut self) -> Option<Vec<u8>> {
        if self.has_position() {
            for (i, negative) in ["S", "W"].into_iter().enumerate() {
                if let Some(v) = &mut self.coord[i] {
                    if self.coord_ref[i].str_eq(negative) && v.to_num() > 0.0 {
                        *v = num::neg(v);
                    }
                }
            }
            let coord: Vec<PStr> = self.coord.into_iter().map(|c| c.unwrap_or_default().to_pstr()).collect();
            return Some(coord.join(&b','));
        }
        (!self.city.is_empty()).then(|| self.city.join(&b','))
    }
}

impl ExifTool {
    /// Generate geolocation tags as specified by the `Geolocation` option.
    pub(super) fn geolocation_tags(&mut self) {
        let mut both = false;
        let mut defaults: Vec<PStr> = Vec::new();
        let mut tags: Vec<PStr> = Vec::new();
        for arg in rx!(r"\s*,\s*").split(&self.options.geolocation.to_pstr(), 0) {
            if arg.eq_ignore_ascii_case(b"both") {
                both = true;
            } else if arg.starts_with(b"$") {
                tags.push(arg.slice(1..)); // argument is a tag name
            } else {
                defaults.push(arg);
            }
        }
        if tags.is_empty() {
            tags = DEFAULT_TAGS.iter().map(|t| PStr::from(*t)).collect();
        }
        // get information for specified tags
        let saved = (self.options.print_conv.clone(), self.options.duplicates.clone());
        self.options.print_conv = Sv::Int(0);
        self.options.duplicates = Sv::Int(0);
        let (info, tags) = self.get_info_list_for(&tags); // (returns tags in proper case)
        (self.options.print_conv, self.options.duplicates) = saved;
        let mut place = Place::default();
        for tag in tags {
            if let Some(val) = info.get(&tag) {
                self.vprint(0, [b"Found ", &tag[..], b" (", &val.to_pstr(), b")\n"].concat());
                place.add(&tag, val.clone());
            }
        }
        let mut arg = place.search().unwrap_or_else(|| {
            // use specified default values if no tags found
            both = true; // use 'both' GPS and place names if provided
            let arg = defaults.join(&b',');
            if arg == b"1" { Vec::new() } else { arg }
        });
        if arg.is_empty() || arg == b"0" {
            return;
        }
        if both {
            arg.extend_from_slice(b",both");
        }
        let arg = self.encode(&arg.into(), "UTF8", None);
        self.find_cities(&arg);
    }

    /// Search the database and add tags for the cities found.
    fn find_cities(&mut self, arg: &PStr) {
        geolocation::load();
        if self.options.verbose.truthy() {
            // (this is always printed on the standard output)
            self.options.text_out.flush();
            match geolocation::db_info() {
                Some(i) => println!("Loaded {i}"),
                None => println!("Error loading Geolocation.dat"),
            }
        }
        globals::set_warning(None);
        self.vprint(0, [b"Geolocation arguments: '", &arg[..], b"'\n"].concat());
        let options = SearchOptions::from(&self.options);
        let found = catch_warnings(|| geolocation::geolocate(arg, &options)).filter(|f| {
            f.cities.len() < 2
                || f.distances.is_some()
                || !self.warn_minor("Multiple Geolocation cities are possible", 2)
        });
        let Some(found) = found else {
            if let Some(w) = globals::clean_warning(None) {
                self.warn(w);
            }
            return;
        };
        if found.cities.len() > 1 {
            self.found_tag("GeolocationWarning", format!("Search matched {} cities", found.cities.len()));
        }
        let lang = self.options.lang.to_pstr();
        for (i, &city) in found.cities.iter().enumerate() {
            if i > 0 {
                self.next_doc();
            }
            let geo = geolocation::get_entry(city, &lang, false).unwrap_or_default();
            let feature_type = geo.feature_type.unwrap_or_default();
            for (tag, val, is_optional) in [
                ("GeolocationCity", geo.city, false),
                ("GeolocationRegion", geo.region, true),
                ("GeolocationSubregion", geo.subregion, true),
                ("GeolocationCountryCode", geo.country_code, false),
                ("GeolocationCountry", geo.country, true),
                ("GeolocationTimeZone", geo.time_zone, true),
                ("GeolocationFeatureCode", geo.feature_code, false),
                ("GeolocationFeatureType", feature_type, true),
            ] {
                if !is_optional || Sv::from(&val).truthy() {
                    self.found_tag(tag, val);
                }
            }
            self.found_tag("GeolocationPopulation", geo.population);
            self.found_tag("GeolocationPosition", [&geo.latitude[..], b" ", &geo.longitude].concat());
            if let Some((distance, bearing)) = found.distances.as_ref().and_then(|d| d.get(i)) {
                self.found_tag("GeolocationDistance", distance);
                self.found_tag("GeolocationBearing", *bearing);
            }
            if !self.options.duplicates.truthy() {
                break;
            }
        }
        self.doc_num = Sv::Undef;
    }
}
