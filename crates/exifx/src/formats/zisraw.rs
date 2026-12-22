// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `ZISRAW.pm`: Zeiss Integrated Software RAW images (CZI).

use crate::engine::binary::{get32u, get64u, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::regex::Regex;
use crate::perl::PStr;

crate::subs! { "Image::ExifTool::ZISRAW" =>
    Process ProcessCZI = process_czi;
    Val ShortenTagNames = |_, a| shorten_tag_names(&a.first().map(|v| v.to_pstr()).unwrap_or_default()).into();
}

/// A substitution for part of a tag name: pattern, replacement (which may contain `$1`), and
/// whether to replace all matches.
pub(super) type Substitution = (&'static str, &'static str, bool);

/// Substitutions to shorten the very long tag names, in this order.
const SUBSTITUTIONS: &[Substitution] = &[
    ("^HardwareSetting", "", false),
    ("^DevicesDevice", "Device", false),
    ("LightPathNode", "", true),
    ("Successors", "", true),
    ("ExperimentExperiment", "Experiment", true),
    ("ObjectivesObjective", "Objective", false),
    ("ChannelsChannel", "Channel", false),
    ("TubeLensesTubeLens", "TubeLens", false),
    ("^ExperimentHardwareSettingsPoolHardwareSetting", "HardwareSetting", false),
    ("SharpnessMeasureSetSharpnessMeasure", "Sharpness", false),
    ("FocusSetupAutofocusSetup", "Autofocus", false),
    ("TracksTrack", "Track", false),
    ("ChannelRefsChannelRef", "ChannelRef", false),
    ("ChangerChanger", "Changer", false),
    ("ElementsChangerElement", "Changer", false),
    ("ChangerElements", "Changer", false),
    ("ContrastChangerContrast", "Contrast", false),
    ("KeyFunctionsKeyFunction", "KeyFunction", false),
    ("ManagerContrastManager(Contrast)?", "ManagerContrast", false),
    ("ObjectiveChangerObjective", "ObjectiveChanger", false),
    ("ManagerLightManager", "ManagerLight", false),
    ("WavelengthAreasWavelengthArea", "WavelengthArea", false),
    ("ReflectorChangerReflector", "ReflectorChanger", false),
    ("^StageStageAxesStageAxis", "StageAxis", false),
    ("ShutterChangerShutter", "ShutterChanger", false),
    ("OnOffChangerOnOff", "OnOffChanger", false),
    ("UnsharpMaskStateUnsharpMask", "UnsharpMask", false),
    ("Acquisition", "Acq", false),
    ("Continuous", "Cont", false),
    ("Resolution", "Res", false),
    ("Experiment", "Expt", true),
    ("Threshold", "Thresh", false),
    ("Reference", "Ref", false),
    ("Magnification", "Mag", false),
    ("Original", "Orig", false),
    ("FocusSetupFocusStrategySetup", "Focus", false),
    ("ParametersParameter", "Parameter", false),
    ("IntervalInfo", "Interval", false),
    ("ExptBlocksAcqBlock", "AcqBlock", false),
    ("MicroscopesMicroscope", "Microscope", false),
    ("TimeSeriesInterval", "TimeSeries", false),
    ("Interval(.*Interval)", "$1", false),
    ("SingleTileRegionsSingleTileRegion", "SingleTileRegion", false),
    ("AcquisitionMode", "", false),
    ("DetectorsDetector", "Detector", false),
    ("Setup", "", false),
    ("Setting", "", false),
    ("TrackTrack", "Track", false),
    ("AnalogOutMaximumsAnalogOutMaximum", "AnalogOutMaximum", false),
    ("AnalogOutMinimumsAnalogOutMinimum", "AnalogOutMinimum", false),
    ("DigitalOutLabelsDigitalOutLabelLabel", "DigitalOutLabelLabel", false),
    ("(VivaTomeOpticalSectionInformation)+VivaTomeOpticalSectionInformation", "VivaTomeOpticalSectionInformation", false),
    ("FocusDefiniteFocus", "FocusDefinite", false),
    ("ChangerChanger", "Changer", false),
    ("Calibration", "Cal", false),
    ("LightSwitchChangerRLTLSwitch", "LightSwitchChangerRLTL", false),
    ("Parameters", "", false),
    ("Fluorescence", "Fluor", false),
    ("CameraGeometryCameraGeometry", "CameraGeometry", false),
    ("CameraCamera", "Camera", false),
    ("DetectorsCamera", "Camera", false),
    ("FilterChangerLeftChangerEmissionFilter", "LeftChangerEmissionFilter", false),
    ("SwitchingStatesSwitchingState", "SwitchingState", false),
    ("Information", "Info", false),
    ("SubDimensions?", "", true),
    ("Setups?", "", false),
    ("Parameters?", "", false),
    ("Calculate", "Calc", false),
    ("Visibility", "Vis", false),
    ("Orientation", "Orient", false),
    ("ListItems", "Items", false),
    ("Increment", "Incr", false),
    ("Parameter", "Param", false),
    ("(ParfocalParcentralValues)+ParfocalParcentralValue", "Parcentral", false),
    ("ParcentralParcentral", "Parcentral", false),
    ("CorrFocusCorrection", "FocusCorr", false),
    ("(ApoTomeDepthInfo)+Element", "ApoTomeDepth", false),
    ("(ApoTomeClickStopInfo)+Element", "ApoTomeClickStop", false),
    ("DepthDepth", "Depth", false),
    ("(Devices?)+Device", "Device", false),
    ("(BeamPathNode)+", "BeamPathNode", false),
    ("BeamPathsBeamPath", "BeamPath", true),
    ("BeamPathBeamPath", "BeamPath", true),
    ("Configuration", "Config", false),
    ("StageAxesStageAxis", "StageAxis", false),
    ("RangesRange", "Range", false),
    ("DataGridDatasGridData(Grid)?", "DataGrid", false),
    ("DataMicroscopeDatasMicroscopeData(Microscope)?", "DataMicroscope", false),
    ("DataWegaDatasWegaData", "DataWega", false),
    ("ClickStopPositionsClickStopPosition", "ClickStopPosition", false),
    ("LightSourcess?LightSource(Settings)?(LightSource)?", "LightSource", false),
    ("FilterSetsFilterSet", "FilterSet", false),
    ("EmissionFiltersEmissionFilter", "EmissionFilter", false),
    ("ExcitationFiltersExcitationFilter", "ExcitationFilter", false),
    ("FiltersFilter", "Filter", false),
    ("DichroicsDichroic", "Dichronic", false),
    ("WavelengthsWavelength", "Wavelength", false),
    ("MultiTrackSetup", "MultiTrack", false),
    ("TrackTrack", "Track", false),
    ("DataGrabberSetup", "DataGrabber", false),
    ("CameraFrameSetup", "CameraFrame", false),
    ("TimeSeries(TimeSeries|Setups)", "TimeSeries", false),
    ("FocusFocus", "Focus", false),
    ("FocusAutofocus", "Autofocus", false),
    ("Focus(Hardware|Software)(Autofocus)+", "Autofocus$1", false),
    ("AutofocusAutofocus", "Autofocus", false),
];

/// Apply substitutions to a tag name.
pub(super) fn shorten(name: &PStr, substitutions: &[Substitution]) -> PStr {
    let mut name = name.clone();
    for (pattern, replacement, all) in substitutions {
        let Ok(re) = Regex::cached(pattern.as_bytes(), "") else { continue };
        let expand = |m: &crate::perl::regex::Captures<'_>| match replacement.split_once("$1") {
            Some((a, b)) => [a.as_bytes(), m.get(1).unwrap_or_default(), b.as_bytes()].concat().into(),
            None => PStr::from_static(replacement.as_bytes()),
        };
        let new = if *all { re.replace_all(&name, expand) } else { re.replace(&name, expand) };
        name = new.unwrap_or(name);
    }
    name
}

/// Shorten the very long tag names.
///
/// @perl Image::ExifTool::ZISRAW::ShortenTagNames
fn shorten_tag_names(name: &PStr) -> PStr {
    shorten(name, SUBSTITUTIONS)
}

/// Extract metadata from a ZISRAW (CZI) image.
///
/// @perl Image::ExifTool::ZISRAW::ProcessCZI
fn process_czi(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid CZI file
    let Some(header) = raf.read_exact(100).filter(|b| b.starts_with(b"ZISRAWFILE\0\0\0\0\0\0")) else { return 0 };
    et.set_file_type();
    set_order(Order::Little);
    let mut dir = DirInfo::from_data(&header);
    et.process_directory(&mut dir, table("ZISRAW::Main"));

    // read the metadata section
    let pos = get64u(&header, 92);
    if pos == 0 {
        return 1;
    }
    let mut problem = |msg: &str| {
        et.warn(msg);
        0
    };
    if !raf.seek(pos, 0) {
        return problem("Error seeking to metadata");
    }
    let Some(header) = raf.read_exact(288) else { return problem("Error reading metadata header") };
    if !header.starts_with(b"ZISRAWMETADATA\0\0") {
        return problem("Invalid metadata header");
    }
    let len = get32u(&header, 32);
    if len >= 200_000_000 {
        return problem("Metadata section too large. Ignoring");
    }
    let xml = raf.read(len);
    if xml.is_empty() {
        return problem("Error reading XML metadata");
    }
    et.found_tag("XML", &xml); // extract as a block
    // shorten tag names somewhat by removing 'ImageDocumentMetadata' prefix from all
    let xmp = et.xmp();
    xmp.ignore_props = ["ImageDocument", "Metadata", "Information"].map(PStr::from).to_vec();
    xmp.shorten_tags = Some(shorten_tag_names);
    // (the directory keeps the name that it got from the first table)
    let mut dir = DirInfo { dir_name: dir.dir_name, ..DirInfo::from_data(xml) };
    et.process_directory(&mut dir, table("XMP::XML"));
    1
}
