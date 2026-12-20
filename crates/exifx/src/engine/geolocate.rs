// SPDX-License-Identifier: GPL-3.0-or-later
//! Geolocation tags: the city for the position or place names in a file (from
//! `DoneExtract`), and the tags to write for a place.

use super::out::OutFile;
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

/// Tags of a place in each group. (The more general groups XMP and QuickTime are not in this
/// lookup.)
const TAG_GROUPS: &[(&str, &[&str])] = &[
    (
        "xmp-iptcext",
        &[
            "LocationShownCity",
            "LocationShownProvinceState",
            "LocationShownCountryCode",
            "LocationShownCountryName",
            "LocationShownGPSLatitude",
            "LocationShownGPSLongitude",
        ],
    ),
    ("xmp-photoshop", &["City", "State", "Country"]),
    ("xmp-iptccore", &["CountryCode"]),
    ("iptc", &["City", "Province-State", "Country-PrimaryLocationCode", "Country-PrimaryLocationName"]),
    ("gps", &["GPSLatitude", "GPSLongitude", "GPSLatitudeRef", "GPSLongitudeRef"]),
    ("xmp-exif", &["GPSLatitude", "GPSLongitude"]),
    ("itemlist", &["GPSCoordinates"]),
    ("userdata", &["GPSCoordinates"]),
];

/// Get a list of tags to write when setting `Geolocate`. `want_group` has the groups to write,
/// separated by colons. `write_gps` says whether to write the position (true) or the names of
/// the place (false); all tags are returned if it is `None` (to delete them).
///
/// @perl Image::ExifTool::GetGeolocateTags
pub fn geolocate_tags(want_group: &[u8], write_gps: Option<bool>) -> Vec<String> {
    let has_group = !want_group.is_empty() && want_group != b"0";
    let mut groups: Vec<String> = Vec::new();
    if has_group {
        let names = want_group.split(|&b| b == b':');
        groups.extend(names.map(|g| String::from_utf8_lossy(g).to_ascii_lowercase()));
    }
    let is_wanted = |groups: &[String], name: &str| groups.iter().any(|g| g == name);
    if is_wanted(&groups, "exif") && !is_wanted(&groups, "gps") {
        groups.push("gps".into());
    }
    let has = |name: &str| is_wanted(&groups, name);
    // set specific City and GPS tags
    let mut tags: Vec<String> = Vec::new();
    for group in &groups {
        if let Some((_, names)) = TAG_GROUPS.iter().find(|(g, _)| g == group) {
            tags.extend(names.iter().map(|name| format!("{group}:{name}")));
        }
    }
    // set default XMP City tags if necessary
    if write_gps != Some(true) {
        if has("keys") {
            tags.push("Keys:LocationName".into());
        }
        if has("xmp") || (tags.is_empty() && !has("quicktime")) {
            let names = ["XMP:City", "XMP:State", "XMP:CountryCode", "XMP:Country", "Keys:LocationName"];
            tags.extend(names.map(String::from));
        }
    }
    let write_gps = write_gps.unwrap_or(true); // (delete both City and GPS)
    if write_gps && has("keys") {
        tags.push("Keys:GPSCoordinates".into());
    }
    // set default QuickTime tag if necessary
    let did_qt = tags.iter().any(|t| t.ends_with("GPSCoordinates"));
    if (has("quicktime") && !did_qt) || (write_gps && tags.is_empty() && !has("xmp")) {
        tags.push("QuickTime:GPSCoordinates".into());
    }
    // set default GPS tags if necessary
    if write_gps {
        if has("xmp") && !has("xmp-exif") {
            tags.extend(["XMP:GPSLatitude", "XMP:GPSLongitude"].map(String::from));
        }
        if !has_group {
            tags.extend(["GPSLatitude", "GPSLongitude", "GPSLatitudeRef", "GPSLongitudeRef"].map(String::from));
        }
    }
    tags
}

crate::subs! { "Image::ExifTool" =>
    List GetGeolocateTags = |_, a| {
        let group = a.get(1).map(Sv::to_pstr).unwrap_or_default();
        let write_gps = a.get(2).filter(|v| v.is_defined()).map(Sv::truthy);
        geolocate_tags(&group, write_gps).into_iter().map(Sv::from).collect()
    };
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
        self.set("GeolocationRead", 1);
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
            OutFile::stdout().write(match geolocation::db_info() {
                Some(info) => [b"Loaded ", &info[..], b"\n"].concat(),
                None => b"Error loading Geolocation.dat\n".to_vec(),
            });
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
            self.found_tag("GeolocationCity", geo.city);
            self.found_optional("GeolocationRegion", geo.region);
            self.found_optional("GeolocationSubregion", geo.subregion);
            self.found_tag("GeolocationCountryCode", geo.country_code);
            self.found_optional("GeolocationCountry", geo.country);
            self.found_optional("GeolocationTimeZone", geo.time_zone);
            self.found_tag("GeolocationFeatureCode", geo.feature_code);
            self.found_optional("GeolocationFeatureType", geo.feature_type);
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

    /// Add a tag, unless the name is missing or empty.
    fn found_optional(&mut self, tag: &str, name: Option<PStr>) {
        if let Some(name) = name.map(Sv::Str).filter(Sv::truthy) {
            self.found_tag(tag, name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (All values are from ExifTool.)
    #[test]
    fn tags_to_write() {
        for (group, write_gps, tags) in [
            (
                "",
                None,
                "XMP:City XMP:State XMP:CountryCode XMP:Country Keys:LocationName GPSLatitude GPSLongitude \
                    GPSLatitudeRef GPSLongitudeRef",
            ),
            ("0", Some(false), "XMP:City XMP:State XMP:CountryCode XMP:Country Keys:LocationName"),
            ("", Some(true), "QuickTime:GPSCoordinates GPSLatitude GPSLongitude GPSLatitudeRef GPSLongitudeRef"),
            ("EXIF", Some(true), "gps:GPSLatitude gps:GPSLongitude gps:GPSLatitudeRef gps:GPSLongitudeRef"),
            (
                "XMP",
                None,
                "XMP:City XMP:State XMP:CountryCode XMP:Country Keys:LocationName XMP:GPSLatitude \
                    XMP:GPSLongitude",
            ),
            ("XMP", Some(true), "XMP:GPSLatitude XMP:GPSLongitude"),
            (
                "xmp:xmp-exif",
                Some(false),
                "xmp-exif:GPSLatitude xmp-exif:GPSLongitude XMP:City XMP:State XMP:CountryCode XMP:Country \
                    Keys:LocationName",
            ),
            (
                "xmp-photoshop:xmp-iptcCore",
                Some(false),
                "xmp-photoshop:City xmp-photoshop:State xmp-photoshop:Country xmp-iptccore:CountryCode",
            ),
            (
                "IPTC",
                Some(false),
                "iptc:City iptc:Province-State iptc:Country-PrimaryLocationCode \
                    iptc:Country-PrimaryLocationName",
            ),
            ("QuickTime", Some(false), "QuickTime:GPSCoordinates"),
            ("ItemList:QuickTime", Some(true), "itemlist:GPSCoordinates"),
            ("Keys", None, "Keys:LocationName Keys:GPSCoordinates"),
            (
                "Keys:XMP",
                Some(false),
                "Keys:LocationName XMP:City XMP:State XMP:CountryCode XMP:Country Keys:LocationName",
            ),
            (
                "UserData:EXIF:IPTC",
                Some(true),
                "userdata:GPSCoordinates iptc:City iptc:Province-State iptc:Country-PrimaryLocationCode \
                    iptc:Country-PrimaryLocationName gps:GPSLatitude gps:GPSLongitude gps:GPSLatitudeRef \
                    gps:GPSLongitudeRef",
            ),
            ("QuickTime:XMP", Some(true), "QuickTime:GPSCoordinates XMP:GPSLatitude XMP:GPSLongitude"),
            ("Other", Some(true), "QuickTime:GPSCoordinates"),
            ("quicktime:keys", Some(false), "Keys:LocationName QuickTime:GPSCoordinates"),
            (
                "xmp-iptcExt",
                Some(true),
                "xmp-iptcext:LocationShownCity xmp-iptcext:LocationShownProvinceState \
                    xmp-iptcext:LocationShownCountryCode xmp-iptcext:LocationShownCountryName \
                    xmp-iptcext:LocationShownGPSLatitude xmp-iptcext:LocationShownGPSLongitude",
            ),
        ] {
            assert_eq!(geolocate_tags(group.as_bytes(), write_gps).join(" "), tags, "{group}, {write_gps:?}");
        }
    }
}
