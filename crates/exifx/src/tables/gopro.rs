// SPDX-License-Identifier: GPL-3.0-or-later
//! Read information from GoPro videos.

use super::print_date;
use super::def::{key, tag, Data, Names, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::exif::print_exposure_time;
use crate::formats::gopro::{add_units, convert_system_time, process_gopro, process_string};
use crate::formats::gps::{to_dms, DmsFormat};
use crate::value::*;

/// GoPro data types that have ExifTool equivalents.
pub static GOPRO_FORMAT: Names = &[
    (63, "undef"),
    (66, "int8u"),
    (70, "undef"),
    (71, "undef"),
    (74, "int64u"),
    (76, "int32u"),
    (81, "fixed64s"),
    (83, "int16u"),
    (85, "undef"),
    (98, "int8s"),
    (99, "string"),
    (100, "double"),
    (102, "float"),
    (106, "int64s"),
    (108, "int32s"),
    (113, "fixed32s"),
    (115, "int16s"),
];

/// Sizes of format codes if different than what FormatSize() would return.
pub static GOPRO_SIZE: &[(i64, i64)] = &[(70, 4), (71, 16), (85, 16)];

/// GoPro GLPI tags (Karma)
pub static GLPI: TableDef = TableDef {
    groups: ["", "GoPro", "Location"],
    process: Some(process_string),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec"))]))],
    tags: &[
        tag(0, "GPSDateTime", &[
            Group2("Time"),
            ValueConv(|v, cx| convert_system_time(cx, v)),
            PrintConv(print_date),
        ]),
        tag(1, "GPSLatitude", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N")))]),
        tag(2, "GPSLongitude", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E")))]),
        tag(3, "GPSAltitude", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(4, "GLPI_Unknown4", &[Unknown, Hidden, PrintConv(|v, _| cat![v, " m"])]),
        tag(5, "GPSSpeedX", &[PrintConv(|v, _| cat![v, " m/s"])]),
        tag(6, "GPSSpeedY", &[PrintConv(|v, _| cat![v, " m/s"])]),
        tag(7, "GPSSpeedZ", &[PrintConv(|v, _| cat![v, " m/s"])]),
        tag(8, "GPSTrack", &[]),
    ],
    ..TableDef::new("GoPro::GLPI")
};

pub static NO_YES: TextNames = &[("N", "No"), ("Y", "Yes")];

/// Tags found in the GPMF box of Hero6 mp4 videos, and the gpmd-format timed metadata of Hero5 and Hero6 videos.
pub static GPMF: TableDef = TableDef {
    groups: ["", "", "Camera"],
    process: Some(process_gopro),
    tags: &[
        key("AALP", "AudioLevel", &[]),
        key("ABSC", "AutoBoostScore", &[]),
        key("ACCL", "Accelerometer", &[Binary]),
        key("ALLD", "AutoLowLightDuration", &[]),
        key("APTO", "AudioProtuneOption", &[]),
        key("ARUW", "AspectRatioUnwarped", &[]),
        key("ARWA", "AspectRatioWarped", &[]),
        key("ATTD", "Attitude", &[Binary]),
        key("ATTR", "AttitudeTarget", &[Binary]),
        key("AUBT", "AudioBlueTooth", &[PrintText(NO_YES)]),
        key("AUDO", "AudioSetting", &[]),
        key("AUPT", "AutoProtune", &[PrintText(NO_YES)]),
        key("BITR", "BitrateSetting", &[]),
        key("BPOS", "Controller", &[Unknown, AddUnits, PrintConv(|v, cx| add_units(cx, v, &cx.tag))]),
        key("CASN", "CameraSerialNumber", &[]),
        key("CDAT", "CreationDate", &[
            Group2("Time"),
            RawConv(|v, _| unix_time(v, false)),
            PrintConv(print_date),
        ]),
        key("CDTM", "CaptureDelayTimer", &[]),
        key("CLDP", "ClassificationDataPresent", &[PrintText(NO_YES)]),
        key("CORI", "CameraOrientation", &[Binary]),
        key("CPIN", "ChapterNumber", &[]),
        key("CSEN", "CoyoteSense", &[Binary]),
        key("CTRL", "ControlLevel", &[]),
        key("CYTS", "CoyoteStatus", &[Binary]),
        key("DEVC", "DeviceContainer", &[SubTable(&GPMF)]),
        key("DUST", "DurationSetting", &[]),
        key("DVID", "DeviceID", &[Unknown]),
        key("DVNM", "DeviceName", &[]),
        key("DZMX", "DigitalZoomAmount", &[]),
        key("DZOM", "DigitalZoomOn", &[PrintText(NO_YES)]),
        key("DZST", "DigitalZoom", &[]),
        key("EISA", "ElectronicImageStabilization", &[]),
        key("EISE", "ElectronicStabilizationOn", &[PrintText(NO_YES)]),
        key("EMPT", "Empty", &[Unknown]),
        key("ESCS", "EscapeStatus", &[Unknown, AddUnits, PrintConv(|v, cx| add_units(cx, v, &cx.tag))]),
        key("EXPT", "ExposureType", &[]),
        key("FACE", "FaceDetected", &[]),
        key("FCNM", "FaceNumbers", &[]),
        key("FMWR", "FirmwareVersion", &[]),
        key("FWVS", "OtherFirmware", &[]),
        key("GLPI", "GPSPos", &[SubTable(&GLPI), RawConv(|v, _| v.clone())]),
        key("GPRI", "GPSRaw", &[Unknown, SubTable(&GPRI), RawConv(|v, _| v.clone())]),
        key("GPS5", "GPSInfo", &[SubTable(&GPS5), RawConv(|v, _| v.clone())]),
        key("GPS9", "GPSInfo9", &[SubTable(&GPS9), RawConv(|v, _| v.clone())]),
        key("GPSA", "GPSAltitudeSystem", &[]),
        key("GPSF", "GPSMeasureMode", &[PrintMap(&[
            (2, "2-Dimensional Measurement"),
            (3, "3-Dimensional Measurement"),
        ])]),
        key("GPSP", "GPSHPositioningError", &[
            Description("GPS Horizontal Positioning Error"),
            ValueConv(|v, _| v / 100),
        ]),
        key("GPSU", "GPSDateTime", &[
            Group2("Time"),
            ValueConv(|v, _| re!(r"^(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})").replace(v, "20$1:$2:$3 $4:$5:")),
            PrintConv(print_date),
        ]),
        key("GRAV", "GravityVector", &[Binary]),
        key("GYRO", "Gyroscope", &[Binary]),
        key("HCTL", "HorizonControl", &[]),
        key("HDRV", "HDRVideo", &[PrintText(NO_YES)]),
        key("HSGT", "HindsightSettings", &[]),
        key("HUES", "PredominantHue", &[]),
        key("IORI", "ImageOrientation", &[Binary]),
        key("ISOE", "ISOSpeeds", &[]),
        key("ISOG", "ImageSensorGain", &[Binary]),
        key("KBAT", "BatteryStatus", &[SubTable(&KBAT), RawConv(|v, _| v.clone())]),
        key("LNED", "LocalPositionNED", &[Binary]),
        key("LOGS", "HealthLogs", &[]),
        key("MAGN", "Magnetometer", &[]),
        key("MAPX", "MappingXCoefficients", &[]),
        key("MAPY", "MappingYCoefficients", &[]),
        key("MINF", "Model", &[Description("Camera Model Name"), Group2("Camera")]),
        key("MMOD", "MediaMode", &[]),
        key("MTRX", "AccelerometerMatrix", &[]),
        key("MUID", "MediaUniqueID", &[PrintConv(|v, _| v.words().map(|t| sprintf!("%.8x", t)).join(""))]),
        key("MWET", "MicrophoneWet", &[]),
        key("MXCF", "MappingXMode", &[]),
        key("MYCF", "MappingYMode", &[]),
        key("ORDP", "OrientationDataPresent", &[PrintText(NO_YES)]),
        key("OREN", "AutoRotation", &[PrintText(&[("A", "Auto"), ("D", "Down"), ("U", "Up")])]),
        key("ORIN", "InputOrientation", &[]),
        key("ORIO", "OutputOrientation", &[]),
        key("PHDR", "HDRSetting", &[]),
        key("PIMD", "ProtuneISOMode", &[]),
        key("PIMN", "AutoISOMin", &[]),
        key("PIMX", "AutoISOMax", &[]),
        key("POLY", "PolynomialCoefficients", &[]),
        key("PRES", "PhotoResolution", &[]),
        key("PRJT", "LensProjection", &[]),
        key("PRTN", "Protune", &[PrintText(&[("N", "Off"), ("Y", "On")])]),
        key("PTCL", "ColorMode", &[]),
        key("PTEV", "ExposureCompensation", &[]),
        key("PTSH", "Sharpness", &[]),
        key("PTWB", "WhiteBalance", &[]),
        key("PWPR", "PowerProfile", &[]),
        key("PYCF", "PolynomialPower", &[]),
        key("RAMP", "SpeedRampSetting", &[]),
        key("RATE", "Rate", &[]),
        key("RMRK", "Comments", &[ValueConv(|v, cx| cx.decode_text(v, "Latin"))]),
        key("SCAL", "ScaleFactor", &[Unknown]),
        key("SCAP", "ScheduleCapture", &[PrintText(NO_YES)]),
        key("SCEN", "SceneClassification", &[]),
        key("SCPR", "ScaledPressure", &[AddUnits, PrintConv(|v, cx| add_units(cx, v, &cx.tag))]),
        key("SCTM", "ScheduleCaptureTime", &[]),
        key("SHUT", "ExposureTimes", &[PrintConv(|v, _| v.words().map(print_exposure_time).join(" "))]),
        key("SIMU", "ScaledIMU", &[AddUnits, PrintConv(|v, cx| add_units(cx, v, &cx.tag))]),
        key("SIUN", "SIUnits", &[Unknown, ValueConv(|v, cx| cx.decode_text(v, "Latin"))]),
        key("SMTR", "SpotMeter", &[PrintText(NO_YES)]),
        key("SROT", "SensorReadoutTime", &[]),
        key("STMP", "TimeStamp", &[ValueConv(|v, _| v / 1e6)]),
        key("STNM", "StreamName", &[Unknown, ValueConv(|v, cx| cx.decode_text(v, "Latin"))]),
        key("STRM", "NestedSignalStream", &[SubTable(&GPMF)]),
        key("SYST", "SystemTime", &[RawConv(|v, cx| {
            // remember these times to find the dates for others
            let times = v.words();
            if times.len() == 2 {
                cx.push("SystemTimeList", times);
            }
            v.clone()
        })]),
        key("TIMO", "TimeOffset", &[]),
        key("TMPC", "CameraTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        key("TSMP", "TotalSamples", &[Unknown]),
        key("TYPE", "StructureType", &[Unknown]),
        key("TZON", "TimeZone", &[PrintConv(|v, _| time_zone(v))]),
        key("UNIF", "InputUniformity", &[]),
        key("UNIT", "Units", &[Unknown, ValueConv(|v, cx| cx.decode_text(v, "Latin"))]),
        key("VERS", "MetadataVersion", &[PrintConv(|v, _| v.tr(" ", ".", ""))]),
        key("VFOV", "FieldOfView", &[PrintText(&[("L", "Linear"), ("S", "Super View"), ("W", "Wide")])]),
        key("VFPS", "VideoFrameRate", &[PrintConv(|v, _| re!(" ").replace(v, "/"))]),
        key("VFRH", "VisualFlightRulesHUD", &[]),
        key("VRES", "VideoFrameSize", &[PrintConv(|v, _| re!(" ").replace(v, "x"))]),
        key("WBAL", "ColorTemperatures", &[]),
        key("WNDM", "WindProcessing", &[]),
        key("WRGB", "WhiteBalanceRGB", &[Binary]),
        key("YAVG", "LumaAverage", &[]),
        key("ZFOV", "DiagonalFieldOfView", &[]),
        key("ZMPL", "ZoomScaleNormalization", &[]),
    ],
    ..TableDef::new("GoPro::GPMF")
};

/// GoPro GPRI tags (Karma)
pub static GPRI: TableDef = TableDef {
    groups: ["", "GoPro", "Location"],
    process: Some(process_string),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec"))]))],
    tags: &[
        tag(0, "GPSDateTimeRaw", &[
            Group2("Time"),
            ValueConv(|v, cx| convert_system_time(cx, v)),
            PrintConv(print_date),
        ]),
        tag(1, "GPSLatitudeRaw", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N")))]),
        tag(2, "GPSLongitudeRaw", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E")))]),
        tag(3, "GPSAltitudeRaw", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(4, "GPRI_Unknown4", &[Unknown, Hidden, PrintConv(|v, _| cat![v, " m"])]),
        tag(5, "GPRI_Unknown5", &[Unknown, Hidden, PrintConv(|v, _| cat![v, " m"])]),
        tag(6, "GPSSpeedRaw", &[]),
        tag(7, "GPSTrackRaw", &[]),
        tag(8, "GPRI_Unknown8", &[Unknown, Hidden]),
        tag(9, "GPRI_Unknown9", &[Unknown, Hidden]),
    ],
    ..TableDef::new("GoPro::GPRI")
};

/// GoPro GPS5 tags (Hero5,Hero6,Hero9)
pub static GPS5: TableDef = TableDef {
    groups: ["", "GoPro", "Location"],
    process: Some(process_string),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec"))]))],
    tags: &[
        tag(0, "GPSLatitude", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N")))]),
        tag(1, "GPSLongitude", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E")))]),
        tag(2, "GPSAltitude", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(3, "GPSSpeed", &[ValueConv(|v, _| v * 3.6)]),
        tag(4, "GPSSpeed3D", &[ValueConv(|v, _| v * 3.6)]),
    ],
    ..TableDef::new("GoPro::GPS5")
};

/// GoPro GPS9 tags (Hero13)
pub static GPS9: TableDef = TableDef {
    groups: ["", "GoPro", "Location"],
    process: Some(process_string),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec"))]))],
    tags: &[
        tag(0, "GPSLatitude", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N")))]),
        tag(1, "GPSLongitude", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E")))]),
        tag(2, "GPSAltitude", &[PrintConv(|v, _| cat![v, " m"])]),
        tag(3, "GPSSpeed", &[ValueConv(|v, _| v * 3.6)]),
        tag(4, "GPSSpeed3D", &[ValueConv(|v, _| v * 3.6)]),
        tag(5, "GPSDays", &[
            Hidden,
            RawConv(|v, cx| {
                cx.set("GPSDays", v);
                Undef
            }),
        ]),
        tag(6, "GPSDateTime", &[
            Group2("Time"),
            RawConv(|v, cx| unix_time_digits((cx.get("GPSDays") + 10957) * 24 * 3600 + v, false, 3)),
            PrintConv(print_date),
        ]),
        tag(7, "GPSDOP", &[]),
        tag(8, "GPSMeasureMode", &[PrintMap(&[(2, "2-Dimensional Measurement"), (3, "3-Dimensional Measurement")])]),
    ],
    ..TableDef::new("GoPro::GPS9")
};

/// GoPro KBAT tags.
pub static KBAT: TableDef = TableDef {
    groups: ["", "GoPro", "Camera"],
    process: Some(process_string),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec"))]))],
    tags: &[
        tag(0, "BatteryCurrent", &[PrintConv(|v, _| cat![v, " A"])]),
        tag(1, "BatteryCapacity", &[PrintConv(|v, _| cat![v, " Ah"])]),
        tag(2, "KBAT_Unknown2", &[Unknown, Hidden, PrintConv(|v, _| cat![v, " J"])]),
        tag(3, "BatteryTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        tag(4, "BatteryVoltage1", &[PrintConv(|v, _| cat![v, " V"])]),
        tag(5, "BatteryVoltage2", &[PrintConv(|v, _| cat![v, " V"])]),
        tag(6, "BatteryVoltage3", &[PrintConv(|v, _| cat![v, " V"])]),
        tag(7, "BatteryVoltage4", &[PrintConv(|v, _| cat![v, " V"])]),
        tag(8, "BatteryTime", &[PrintConv(|v, _| duration(int(v + 0.5)))]),
        tag(9, "KBAT_Unknown9", &[Unknown, Hidden, PrintConv(|v, _| cat![v, " %"])]),
        tag(10, "KBAT_Unknown10", &[Unknown, Hidden]),
        tag(11, "KBAT_Unknown11", &[Unknown, Hidden]),
        tag(12, "KBAT_Unknown12", &[Unknown, Hidden]),
        tag(13, "KBAT_Unknown13", &[Unknown, Hidden]),
        tag(14, "BatteryLevel", &[PrintConv(|v, _| cat![v, " %"])]),
    ],
    ..TableDef::new("GoPro::KBAT")
};

/// GoPro fdsc tags written by the Hero5 and Hero6.
pub static FDSC: TableDef = TableDef {
    groups: ["", "", "Camera"],
    tags: &[
        tag(8, "FirmwareVersion", &[Format("string[15]")]),
        tag(23, "SerialNumber", &[Format("string[16]")]),
        tag(87, "OtherSerialNumber", &[Format("string[15]")]),
        tag(102, "Model", &[Description("Camera Model Name"), Format("string[16]")]),
    ],
    ..TableDef::binary("GoPro::fdsc")
};
