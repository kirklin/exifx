// SPDX-License-Identifier: GPL-3.0-or-later
//! Tag tables.

use super::def::TextNames;

/// XML tags that we recognize (keys are forced to lower case)
pub static XML_TAG: TextNames = &[
    ("accuracy_horizontal", "err"),
    ("alt", "alt"),
    ("altitude", "alt"),
    ("altitudemeters", "alt"),
    ("atemp", "atemp"),
    ("begin", "begin"),
    ("coord", "coords"),
    ("coordinates", "coords"),
    ("course", "dir"),
    ("ele", "alt"),
    ("elevation", "alt"),
    ("end", "time"),
    ("fix", "fixtype"),
    ("hdop", "hdop"),
    ("lat", "lat"),
    ("latitude", "lat"),
    ("latitudedegrees", "lat"),
    ("lon", "lon"),
    ("longitude", "lon"),
    ("longitudedegrees", "lon"),
    ("pdop", "pdop"),
    ("pitch", "pitch"),
    ("placemark", ""),
    ("roll", "roll"),
    ("rtept", ""),
    ("sat", "nsats"),
    ("speed", "speed"),
    ("time", "time"),
    ("trackpoint", ""),
    ("trkpt", ""),
    ("vdop", "vdop"),
    ("when", "time"),
    ("wpt", ""),
];
