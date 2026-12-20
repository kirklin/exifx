// SPDX-License-Identifier: GPL-3.0-or-later
//! Geolocation tags: the city for the position or place names in a file (from
//! `DoneExtract`).

use super::{globals, ExifTool};
use crate::formats::geolocation::{db_info, geolocate, get_entry};
use crate::perl::{catch_warnings, PStr, Sv};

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

/// What was found out about the place.
#[derive(Default)]
struct Place {
    /// Latitude and longitude, and their hemispheres.
    coord: [Option<Sv>; 2],
    hemisphere: [Option<Sv>; 2],
    /// City, region, country... of the first city found.
    city: Vec<PStr>,
    city_done: bool,
}

impl Place {
    fn add(&mut self, tag: &PStr, val: Sv) {
        let has = |s: &[u8]| tag.windows(s.len()).any(|w| w == s);
        if has(b"Coordinates") {
            if self.coord.iter().any(Option::is_none) {
                let mut words = crate::perl::regex::split_words(&val.to_pstr()).into_iter();
                self.coord = [words.next().map(Sv::Str), words.next().map(Sv::Str)];
            }
            return;
        }
        let axis = if has(b"Latitude") {
            Some(0)
        } else if has(b"Longitude") {
            Some(1)
        } else {
            None
        };
        if let Some(i) = axis {
            let is_ref = tag.ends_with(b"Ref");
            let slot = if is_ref { &mut self.hemisphere[i] } else { &mut self.coord[i] };
            if slot.as_ref().is_none_or(|v| is_ref && !v.truthy()) {
                *slot = Some(val);
            }
            return;
        }
        // handle city tags (save info for first city found)
        if has(b"City") {
            if self.city.is_empty() {
                self.city.push(val.to_pstr());
            } else {
                self.city_done = true;
            }
        } else if !self.city.is_empty() && !self.city_done {
            self.city.push(val.to_pstr());
        }
    }

    /// Argument for the search.
    fn search(self) -> Option<PStr> {
        if let [Some(lat), Some(lon)] = &self.coord {
            let signed = |v: &Sv, i: usize, negative: &str| {
                let is_negative = self.hemisphere[i].as_ref().is_some_and(|r| r.str_eq(negative));
                if is_negative && v.to_num() > 0.0 { crate::perl::num::neg(v).to_pstr() } else { v.to_pstr() }
            };
            return Some([&signed(lat, 0, "S")[..], b",", &signed(lon, 1, "W")].concat().into());
        }
        (!self.city.is_empty()).then(|| self.city.join(&b',').into())
    }
}

impl ExifTool {
    /// Generate geolocation tags as specified by the `Geolocation` option.
    pub(super) fn geolocation_tags(&mut self) {
        let option = self.options.geolocation.to_pstr();
        let mut both = false;
        let mut defaults: Vec<PStr> = Vec::new();
        let mut tags: Vec<PStr> = Vec::new();
        for arg in option.split(|&b| b == b',').map(|a| PStr::from(a.trim_ascii())) {
            if arg.eq_ignore_ascii_case(b"both") {
                both = true;
            } else if let Some(tag) = arg.strip_prefix(b"$") {
                tags.push(tag.into()); // argument is a tag name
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
            if arg == b"1" { PStr::EMPTY } else { arg.into() }
        });
        if arg.is_empty() || arg == "0" {
            return;
        }
        if both {
            arg = [&arg[..], b",both"].concat().into();
        }
        let arg = self.encode(&arg, "UTF8", None);
        self.find_cities(&arg);
    }

    /// Search the database and add tags for the cities found.
    fn find_cities(&mut self, arg: &PStr) {
        if self.verbose() != 0 {
            match db_info() {
                Some(i) => println!("Loaded {i}"),
                None => println!("Error loading Geolocation.dat"),
            }
        }
        globals::set_warning(None);
        self.vprint(0, [b"Geolocation arguments: '", &arg[..], b"'\n"].concat());
        let duplicates = self.options.duplicates.truthy();
        let cities = catch_warnings(|| geolocate(arg, &self.options, duplicates));
        let by_distance = cities.first().is_some_and(|c| c.distance.is_some());
        let ok = match cities.len() {
            0 => false,
            1 => true,
            _ => by_distance || !self.warn_minor("Multiple Geolocation cities are possible", 2),
        };
        if !ok {
            if let Some(w) = globals::clean_warning(None) {
                self.warn(w);
            }
            return;
        }
        if cities.len() > 1 {
            self.found_tag("GeolocationWarning", format!("Search matched {} cities", cities.len()));
        }
        let lang = self.options.lang.to_text();
        for (i, city) in cities.iter().enumerate() {
            if i > 0 {
                self.next_doc();
            }
            let geo = get_entry(city.entry, &lang);
            let get = |i: usize| geo.get(i).cloned().unwrap_or_default();
            for (tag, i, is_optional) in [
                ("GeolocationCity", 0, false),
                ("GeolocationRegion", 1, true),
                ("GeolocationSubregion", 2, true),
                ("GeolocationCountryCode", 3, false),
                ("GeolocationCountry", 4, true),
                ("GeolocationTimeZone", 5, true),
                ("GeolocationFeatureCode", 6, false),
                ("GeolocationFeatureType", 10, true),
                ("GeolocationPopulation", 7, false),
            ] {
                if !is_optional || get(i).truthy() {
                    self.found_tag(tag, get(i));
                }
            }
            self.found_tag("GeolocationPosition", [&get(8).to_pstr()[..], b" ", &get(9).to_pstr()].concat());
            if let Some((distance, bearing)) = &city.distance {
                self.found_tag("GeolocationDistance", distance.clone());
                self.found_tag("GeolocationBearing", bearing.clone());
            }
            if !duplicates {
                break;
            }
        }
        self.doc_num = Sv::Undef;
    }
}
