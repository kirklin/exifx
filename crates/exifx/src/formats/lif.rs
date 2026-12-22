// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `LIF.pm`: Leica Image Format files.

use super::zisraw::{shorten, Substitution};
use crate::engine::binary::{get32u, set_order, Order};
use crate::engine::charset::TextOrder;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::PStr;

crate::subs! { "Image::ExifTool::LIF" =>
    Process ProcessLIF = process_lif;
    Val ShortenTagNames = |_, a| shorten_tag_names(&a.first().map(|v| v.to_pstr()).unwrap_or_default()).into();
}

/// Substitutions to shorten the very long tag names, in this order.
const SUBSTITUTIONS: &[Substitution] = &[
    ("DescriptionDimensionsDimensionDescription", "Dimensions", false),
    ("DescriptionChannelsChannelDescription", "Channel", false),
    ("ShutterListShutter", "Shutter", false),
    ("SettingDefinition", "Setting", false),
    ("AdditionalZPositionListAdditionalZPosition", "AdditionalZPosition", false),
    ("LMSDataContainerHeader", "", true),
    ("FilterWheelWheel", "FilterWheel", false),
    ("FilterWheelFilter", "FilterWheel", false),
    ("DetectorListDetector", "Detector", false),
    ("OnlineDyeSeparationOnlineDyeSeparation", "OnlineDyeSeparation", false),
    ("AotfListAotf", "Aotf", false),
    ("SettingAotfLaserLineSetting", "SettingAotfLaser", false),
    ("DataROISetROISet", "DataROISet", false),
    ("AdditionalZPosition", "AddZPos", false),
    ("FRAPplusBlock_FRAPBlock_FRAP_PrePost_Info", "FRAP_", false),
    ("FRAPplusBlock_FRAPBlock_FRAP_(Master)?", "FRAP_", false),
    ("LDM_Block_SequentialLDM_Block_Sequential_", "LDM_", false),
    ("ATLConfocalSetting", "ATLConfocal", false),
    ("LaserArrayLaser", "Laser", false),
    ("LDM_Master", "LDM_", false),
    ("(List)?ATLConfocal", "ATL_", false),
    ("Separation", "Sep", false),
    ("BleachPointsElement", "BleachPoint", false),
    ("BeamPositionBeamPosition", "BeamPosition", false),
    ("DataROISetPossible(ROI)?", "DataROISet", false),
    ("RoiElementChildrenElementDataROISingle(Roi)?", "Roi", false),
    ("InfoLaserLineSettingArrayLaserLineSetting", "LastLineSetting", false),
    ("FilterWheelWheelNameFilterName", "FilterWheelFilterName", false),
    ("LUT_ListLut", "Lut", false),
    ("ROI_ListRoiRoidata", "ROI_", false),
    ("LaserLineSettingArrayLaserLineSetting", "LaserLineSetting", false),
];

/// Shorten the very long tag names.
///
/// @perl Image::ExifTool::LIF::ShortenTagNames
fn shorten_tag_names(name: &PStr) -> PStr {
    shorten(name, SUBSTITUTIONS)
}

/// Extract metadata from a LIF image.
///
/// @perl Image::ExifTool::LIF::ProcessLIF
fn process_lif(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid LIF file
    let is_lif = |b: &[u8]| matches!(b, [0x70, 0, 0, 0, _, _, _, _, 0x2a, _, _, _, _, b'<', 0]);
    let Some(header) = raf.read_exact(15).filter(|b| is_lif(b)) else { return 0 };
    et.set_file_type();
    set_order(Order::Little);

    let size = get32u(&header, 4); // XML chunk size
    let len = get32u(&header, 9) * 2; // XML data length
    if size < len {
        et.error("Corrupted LIF XML block");
        return 1;
    }
    if size > 100_000_000 {
        et.error("LIF XML block too large");
        return 1;
    }
    let Some(data) = raf.read_at(raf.tell() - 2, len) else {
        et.error("Truncated LIF XML block");
        return 1;
    };
    // convert from UTF16 to UTF8
    let xml = et.decode_to(&data, Some("UTF16"), Order::Little, Some("UTF8"), TextOrder::Current);

    let xmp = et.xmp();
    xmp.ignore_props =
        ["LMSDataContainerHeader", "Element", "Children", "Data", "Image", "Attachment"].map(PStr::from).to_vec();
    xmp.shorten_tags = Some(shorten_tag_names);

    et.process_directory(&mut DirInfo { data_pt: Some(xml), ..DirInfo::default() }, table("LIF::Main"));
    1
}
