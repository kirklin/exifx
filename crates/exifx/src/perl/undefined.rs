// SPDX-License-Identifier: GPL-3.0-or-later
//! What the conversions of ExifTool do with an undefined value.
//!
//! ExifTool only converts values that exist. The code of users calls the same functions, for example with the
//! value of a tag that is only desired. Perl then gives a warning for each operation that needs the value.

use super::num::warn_undef_var;
use super::Sv;

struct Function {
    name: &'static str,
    /// Position of the value in the arguments
    index: usize,
    /// Its name in the function
    variable: &'static str,
    /// Result, which is undefined as well for most functions
    result: Option<&'static str>,
    /// The operations that need the value, separated by `|`. The variable isn't in the warning if there is
    /// a `!` before the operation.
    operations: &'static str,
}

const fn function(
    name: &'static str,
    index: usize,
    variable: &'static str,
    result: Option<&'static str>,
    operations: &'static str,
) -> Function {
    Function { name, index, variable, result, operations }
}

const MATCH: &str = "pattern match (m//)";

const FUNCTIONS: &[Function] = &[
    function("Exif::ConvertExifText", 1, "$val", None, "numeric lt (<)"),
    function("Exif::DecodeCFAPattern", 1, "$val", None, "pattern match (m//)|numeric ge (>=)"),
    function("Exif::ExifDate", 0, "$date", None, "substitution (s///)|substitution (s///)"),
    function(
        "Exif::ExifTime",
        0,
        "$time",
        None,
        "transliteration (tr///)|substitution (s///)|substitution (s///)|substitution (s///)",
    ),
    function("Exif::PrintCFAPattern", 0, "$val", Some("<truncated data>"), "split"),
    function("Exif::PrintLensInfo", 0, "$val", None, "split"),
    function("Exif::PrintParameter", 0, "$val", None, "numeric gt (>)"),
    function("Exif::PrintSFR", 0, "$val", None, "numeric gt (>)"),
    function(
        "FlashPix::ConvertDTTM",
        0,
        "$val",
        Some("0000:00:00 00:00:00"),
        "right bitshift (>>)|right bitshift (>>)|right bitshift (>>)|right bitshift (>>)|bitwise and (&)",
    ),
    function("GPS::ConvertTimeStamp", 0, "$val", Some("00:00:00"), "split"),
    function("GPS::PrintTimeStamp", 0, "$val", None, "substitution (s///)"),
    function("GPS::ToDegrees", 0, "$val", Some(""), "pattern match (m//)|pattern match (m//)"),
    function("HTML::EscapeHTML", 0, "$str", None, "substitution (s///)|pattern match (m//)"),
    function("HTML::UnescapeHTML", 0, "$str", None, "substitution (s///)"),
    function("ID3::ConvertTimeStamp", 0, "$val", None, "pattern match (m//)"),
    function(
        "ID3::PrintGenre",
        0,
        "$val",
        None,
        "pattern match (m//)|pattern match (m//)|substitution (s///)|substitution (s///)|substitution (s///)",
    ),
    function(
        "IPTC::PrintCodedCharset",
        0,
        "$val",
        None,
        "hash element|substitution (s///)|substitution (s///)|substitution (s///)",
    ),
    function(
        "LNK::DOSTime",
        0,
        "$val",
        Some("1980:00:00 00:00:00"),
        "right bitshift (>>)|right bitshift (>>)|right bitshift (>>)|right bitshift (>>)|right bitshift (>>)|\
         right bitshift (>>)",
    ),
    function("MXF::ConvLatLon", 0, "$val", Some(""), "pattern match (m//)|pattern match (m//)"),
    function(
        "PDF::ConvertPDFDate",
        0,
        "$date",
        Some("0000:01:01 00:00:00"),
        "substitution (s///)|!numeric lt (<)|!substr",
    ),
    function("PNG::ConvertPNGDate", 0, "$val", None, "pattern match (m//)"),
    function("PNG::InversePNGDate", 0, "$val", None, ""),
    function("Photoshop::ConvertPascalString", 1, "$len", Some(""), "numeric lt (<)"),
    function(
        "QuickTime::ConvertISO6709",
        0,
        "$val",
        None,
        "pattern match (m//)|pattern match (m//)|pattern match (m//)",
    ),
    function("QuickTime::ConvInvISO6709", 0, "$val", None, "split|pattern match (m//)"),
    function("QuickTime::PrintInvGPSCoordinates", 0, "$val", None, "split|pattern match (m//)|pattern match (m//)"),
    function("RIFF::ConvertRIFFDate", 0, "$val", None, "split|pattern match (m//)|pattern match (m//)"),
    function("RIFF::ConvertTimecode", 0, "$val", Some("0:00:00.00"), "division (/)"),
    function("RoundFloat", 0, "$val", Some("0"), "sprintf"),
    function(
        "Validate::ValidateExifDate",
        0,
        "$val",
        Some("Invalid date/time format"),
        "pattern match (m//)|string ne|string ne",
    ),
    function(
        "Validate::ValidateXMPDate",
        0,
        "$val",
        Some("Invalid date/time format"),
        "pattern match (m//)|pattern match (m//)|pattern match (m//)|pattern match (m//)|pattern match (m//)|\
         pattern match (m//)",
    ),
    function("XMP::ConvertXMPDate", 0, "$val", None, "pattern match (m//)|pattern match (m//)"),
    function("XMP::EscapeXML", 0, "$str", None, "substitution (s///)"),
    function(
        "XMP::FullEscapeXML",
        0,
        "$str",
        None,
        "substitution (s///)|substitution (s///)|pattern match (m//)|!scalar assignment|!pattern match (m//)",
    ),
    function("XMP::FullUnescapeXML", 0, "$str", None, "substitution (s///)|substitution (s///)"),
    function("XMP::StandardLangCase", 0, "$lang", Some(""), "pattern match (m//)|lc"),
    function("XMP::UnescapeXML", 0, "$str", None, "substitution (s///)"),
];

/// Give the warnings of a function of ExifTool for an undefined value, and return its result. `None` if the
/// function has to be called.
pub(super) fn call(name: &str, args: &[Sv]) -> Option<Sv> {
    let index = usize::from(matches!(args.first(), Some(Sv::Et | Sv::EtObj(_))));
    if args.get(index).is_some_and(Sv::is_defined) {
        return None;
    }
    let name = name.strip_prefix("Image::ExifTool::")?;
    let f = FUNCTIONS.iter().find(|f| f.name == name && f.index == index)?;
    let is_set = |i: usize| args.get(i).is_some_and(Sv::truthy);
    let mut operations: Vec<&str> = f.operations.split_terminator('|').collect();
    match name {
        // (a date without a time isn't looked for)
        "XMP::ConvertXMPDate" if is_set(1) => _ = operations.pop(),
        // (the direction is looked for)
        "GPS::ToDegrees" if is_set(2) => operations.push(MATCH),
        _ => {}
    }
    for op in operations {
        match op.strip_prefix('!') {
            Some(op) => warn_undef_var("", op),
            None => warn_undef_var(f.variable, op),
        }
    }
    Some(f.result.map_or(Sv::Undef, Sv::from))
}
