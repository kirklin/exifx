// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Olympus.pm`.

use crate::rx;
use crate::engine::ExifTool;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::table;
use crate::regex::split_words;
use crate::value::{fail, Value};
use crate::value::num::{check_operands, hex, warn_undef_var};
use crate::value::pack::try_pack;

/// `ExtenderStatus`: determine if the extender
/// (EX-25/EC-14) was really attached (ref 9): 0 = not attached, 1 = attached, 2 = could have
/// been removed.
///
/// Olympus has a bug in the in-camera firmware which results in the extender information
/// being cached and written into the EXIF data even after the extender has been removed.
/// You must power cycle the camera to prevent it from writing the cached extender
/// information into the EXIF data.
pub fn extender_status(extender: &Value, lens_type: &Value, max_aperture: &Value) -> i64 {
    if extender.is_undef() {
        warn_undef_var("$extender", "split");
    }
    // validate that extender identifier is reasonable
    let words = split_words(&extender.to_str());
    let [first, second, ..] = &words[..] else { return 0 };
    if !hex(second).truthy() {
        return 0;
    }
    // if it's not an EC-14 (id '0 04') then assume it was really attached
    // (other extenders don't seem to affect the reported max aperture)
    if *first != "0" || *second != "04" {
        return 1;
    }
    // get the maximum aperture for this lens
    if lens_type.is_undef() {
        warn_undef_var("$lensType", "pattern match (m//)");
    }
    let lens = lens_type.to_str();
    let Some(m) = rx!(r" F(\d+(\.\d+)?)").captures(&lens) else { return 1 };
    // If the maximum aperture at the maximum focal length is greater than the
    // known max/max aperture of the lens, then the extender must be attached
    let lens_aperture = Value::from(m.str(1));
    check_operands((max_aperture, "$maxAperture"), (&lens_aperture, "$1"), "subtraction (-)");
    if max_aperture.to_num() - lens_aperture.to_num() > 0.2 { 1 } else { 2 }
}

/// Print AF points, which are given as a list of integers.
///
/// I'm just guessing that the 2nd and 4th bytes are the Y coordinates, and that more AF
/// points will show up in the future (derived from E-1 images, and the E-1 uses just one of 3
/// possible AF points, all centered in Y) - PH
pub fn print_af_areas(val: &Value) -> Value {
    if val.is_undef() {
        warn_undef_var("$val", "split");
    }
    let mut out = Vec::new();
    for point in split_words(&val.to_str()).iter().filter(|p| p.truthy()) {
        let name = match &point[..] {
            b"913916549" => "Left ",
            b"2038007173" => "Center ",
            b"3178875269" => "Right ",
            _ => "",
        };
        let area = match try_pack("N", &[point.into()]) {
            Ok(area) => area,
            Err(e) => return fail(e),
        };
        if let [x1, y1, x2, y2] = area[..] {
            out.push(format!("{name}({x1},{y1})-({x2},{y2})"));
        }
    }
    if out.is_empty() { "none".into() } else { out.join(", ").into() }
}

/// Extract information from a DSS/DS2 voice recorder audio file or ID3 XOLY frame.
pub fn process_dss(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let table = table("Olympus::DSS");
    // allow this to be called with either RAF or DataPt
    let Some(raf) = &dir.raf else { return et.process_binary_data(dir, table) };
    let data = raf.read(898);
    let file_type = match data.get(..4) {
        Some(b"\x02dss") => "DSS",
        Some(b"\x03ds2") => "DS2",
        _ => return 0,
    };
    if data.len() <= 68 {
        return 0;
    }
    et.set_file_type_to(Some(file_type), None, None);
    et.process_binary_data(&mut DirInfo { data_pt: Some(data), ..DirInfo::default() }, table)
}

/// Process an ORF file. Returns 0 if it isn't a valid one.
pub fn process_orf(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    et.process_tiff(dir, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn af_areas() {
        for (val, want) in [
            ("0 0", "none"),
            ("913916549 0 5", "Left (54,121)-(66,133), (0,0)-(0,5)"),
            ("2038007173 3178875269", "Center (121,121)-(133,133), Right (189,121)-(201,133)"),
        ] {
            assert_eq!(print_af_areas(&val.into()).to_text(), want);
        }
    }

    #[test]
    fn extenders() {
        let lens = "Olympus Zuiko Digital ED 50-200mm F2.8-3.5";
        for (extender, aperture, want) in [("0 00", 4.0, 0), ("0", 4.0, 0), ("0 10", 4.0, 1)] {
            assert_eq!(extender_status(&extender.into(), &lens.into(), &aperture.into()), want);
        }
    }
}
