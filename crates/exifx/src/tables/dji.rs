// SPDX-License-Identifier: GPL-3.0-or-later
//! DJI Phantom maker notes tags.

use super::{print_date, Cx};
use super::def::{key, tag, Data, Namespace, TableDef};
use super::def::Attr::*;
use crate::formats::dji::{process_dji_info, process_settings};
use crate::formats::exif::{print_exposure_time, print_f_number};
use crate::formats::gps::{to_degrees, to_dms, Coord, DmsFormat};
use crate::formats::protobuf::process_protobuf;
use crate::formats::xmp::get_lang_info;
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};
use crate::write::xmp::{check_xmp_value, write_xmp};

pub static KNOWN_PROTOCOL: &[&str] = &[
    "dvtm_AVATA2.proto",
    "dvtm_Air3.proto",
    "dvtm_Air3s.proto",
    "dvtm_Lito_X1.proto",
    "dvtm_Mavic4.proto",
    "dvtm_Mini4_Pro.proto",
    "dvtm_Mini5Pro.proto",
    "dvtm_NEO2.proto",
    "dvtm_PP-101.proto",
    "dvtm_ac203.proto",
    "dvtm_ac204.proto",
    "dvtm_ac206.proto",
    "dvtm_dji_neo.proto",
    "dvtm_oq101.proto",
    "dvtm_pm320.proto",
    "dvtm_wa345e.proto",
    "dvtm_wm260.proto",
    "dvtm_wm261.proto",
    "dvtm_wm265e.proto",
];

pub static DRONE_INFO: TableDef = TableDef {
    groups: ["Protobuf", "DJI", "Camera"],
    process: Some(process_protobuf),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec"))]))],
    tags: &[
        tag(1, "DroneRoll", &[Format("int64s"), ValueConv(|v, _| v / 10)]),
        tag(2, "DronePitch", &[Format("int64s"), ValueConv(|v, _| v / 10)]),
        tag(3, "DroneYaw", &[Format("int64s"), ValueConv(|v, _| v / 10)]),
    ],
    ..TableDef::new("DJI::DroneInfo")
};

pub static FRAME_INFO: TableDef = TableDef {
    groups: ["Protobuf", "DJI", "Video"],
    process: Some(process_protobuf),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec"))]))],
    tags: &[
        tag(1, "FrameWidth", &[Format("unsigned")]),
        tag(2, "FrameHeight", &[Format("unsigned")]),
        tag(3, "FrameRate", &[Format("float")]),
    ],
    ..TableDef::new("DJI::FrameInfo")
};

pub static GPS_INFO: TableDef = TableDef {
    groups: ["Protobuf", "DJI", "Location"],
    process: Some(process_protobuf),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec"))]))],
    tags: &[
        tag(1, "CoordinateUnits", &[
            Format("unsigned"),
            RawConv(|v, cx| {
                cx.set("CoordUnits", v);
                Undef
            }),
        ]),
        tag(2, "GPSLatitude", &[
            Format("double"),
            RawConv(|v, cx| cx.keep("GPSLatitude", if cx.get("CoordUnits").truthy() {
                v.clone()
            } else {
                v * 180 / 3.141592653589793
            })),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(3, "GPSLongitude", &[
            Format("double"),
            RawConv(|v, cx| cx.keep("GPSLongitude", if cx.get("CoordUnits").truthy() {
                v.clone()
            } else {
                v * 180 / 3.141592653589793
            })),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
    ],
    ..TableDef::new("DJI::GPSInfo")
};

pub static GIMBAL_INFO: TableDef = TableDef {
    groups: ["Protobuf", "DJI", "Camera"],
    process: Some(process_protobuf),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec"))]))],
    tags: &[
        tag(1, "GimbalPitch", &[Format("int64s"), ValueConv(|v, _| v / 10)]),
        tag(2, "GimbalRoll", &[Format("int64s"), ValueConv(|v, _| v / 10)]),
        tag(3, "GimbalYaw", &[Format("int64s"), ValueConv(|v, _| v / 10)]),
    ],
    ..TableDef::new("DJI::GimbalInfo")
};

pub static GLAMOUR: TableDef = TableDef {
    groups: ["QuickTime", "DJI", "Image"],
    process: Some(process_settings),
    tags: &[
        key("acne_spot_removal", "AcneSpotRemoval", &[]),
        key("beauty_enable", "BeautyEnable", &[]),
        key("blush", "Blush", &[]),
        key("dark_circle", "DarkCircle", &[]),
        key("eye_enlarge", "EyeEnlarge", &[]),
        key("eyebrows", "Eyebrows", &[]),
        key("face_slimming", "FaceSlimming", &[]),
        key("head_shrinking", "HeadShrinking", &[]),
        key("leg_longer", "LegLonger", &[]),
        key("lipstick", "Lipstick", &[]),
        key("mouth_beautify", "MouthModify", &[]),
        key("nose_slimming", "NoseSlimming", &[]),
        key("smoother", "Smoother", &[]),
        key("teeth_whitening", "TeethWhitening", &[]),
        key("whitening", "Whitening", &[]),
    ],
    ..TableDef::new("DJI::Glamour")
};

/// DJI debug maker notes.
pub static INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_dji_info),
    tags: &[
        key("FlightDegree(Y,P,R)", "FlightDegree", &[]),
        key("FlightSpeed(X,Y,Z)", "FlightSpeed", &[]),
        key("GimbalDegree(Y,P,R)", "GimbalDegree", &[]),
        key("adj_dbg_info", "ADJDebugInfo", &[]),
        key("ae_dbg_info", "AEDebugInfo", &[]),
        key("ae_histogram_info", "AEHistogramInfo", &[]),
        key("ae_liveview_histogram_info", "AELiveViewHistogramInfo", &[]),
        key("ae_liveview_local_histogram", "AELiveViewLocalHistogram", &[]),
        key("ae_local_histogram", "AELocalHistogram", &[]),
        key("af_dbg_info", "AFDebugInfo", &[]),
        key("awb_dbg_info", "AWBDebugInfo", &[]),
        key("hiso", "Histogram", &[]),
        key("hyperlapse_dbg_info", "HyperlapsDebugInfo", &[]),
        key("sensor_id", "SensorID", &[]),
        key("xidiri", "Xidiri", &[]),
    ],
    ..TableDef::new("DJI::Info")
};

/// DJI maker notes.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[
        tag(0x0001, "Make", &[Writable("string")]),
        tag(0x0003, "SpeedX", &[
            Writable("float"),
            PrintConv(|v, _| sprintf!("%+.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0004, "SpeedY", &[
            Writable("float"),
            PrintConv(|v, _| sprintf!("%+.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0005, "SpeedZ", &[
            Writable("float"),
            PrintConv(|v, _| sprintf!("%+.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0006, "Pitch", &[
            Writable("float"),
            PrintConv(|v, _| sprintf!("%+.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0007, "Yaw", &[
            Writable("float"),
            PrintConv(|v, _| sprintf!("%+.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0008, "Roll", &[
            Writable("float"),
            PrintConv(|v, _| sprintf!("%+.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0009, "CameraPitch", &[
            Writable("float"),
            PrintConv(|v, _| sprintf!("%+.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x000a, "CameraYaw", &[
            Writable("float"),
            PrintConv(|v, _| sprintf!("%+.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x000b, "CameraRoll", &[
            Writable("float"),
            PrintConv(|v, _| sprintf!("%+.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::new("DJI::Main")
};

/// Metadata in protobuf format (djmd and dbgi meta types, ref.
pub static PROTOBUF: TableDef = TableDef {
    groups: ["Protobuf", "DJI", "Camera"],
    process: Some(process_protobuf),
    tag_prefix: Some(""),
    tags: &[
        key("Protocol", "", &[RawConv(protocol)]),
        key("dvtm_AVATA2_1-1-10", "Model", &[]),
        key("dvtm_AVATA2_1-1-5", "SerialNumber", &[]),
        key("dvtm_AVATA2_2-2-3-1", "SerialNumber2", &[]),
        key("dvtm_AVATA2_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_AVATA2_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_AVATA2_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_AVATA2_3-2-10-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_AVATA2_3-2-2-1", "ISO", &[Format("float")]),
        key("dvtm_AVATA2_3-2-4-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_AVATA2_3-2-6-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_AVATA2_3-4-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_AVATA2_3-4-4-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_AVATA2_3-4-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_AVATA2_3-4-5-1", "RelativeAltitude", &[Format("float"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_Air3_1-1-5", "SerialNumber", &[]),
        key("dvtm_Air3_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_Air3_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_Air3_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_Air3_3-2-10-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_Air3_3-2-11-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_Air3_3-2-32-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_Air3_3-2-7-1", "ISO", &[Format("float")]),
        key("dvtm_Air3_3-3-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_Air3_3-3-4-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_Air3_3-3-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_Air3_3-3-5-1", "RelativeAltitude", &[Format("float"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_Air3_3-4-3", "GimbalInfo", &[SubTable(&GIMBAL_INFO)]),
        key("dvtm_Air3s_1-1-5", "SerialNumber", &[]),
        key("dvtm_Air3s_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_Air3s_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_Air3s_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_Air3s_3-2-10-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_Air3s_3-2-11-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_Air3s_3-2-32-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_Air3s_3-2-7-1", "ISO", &[Format("float")]),
        key("dvtm_Air3s_3-3-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_Air3s_3-3-4-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_Air3s_3-3-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_Air3s_3-3-5-1", "RelativeAltitude", &[Format("float"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_Air3s_3-4-3", "GimbalInfo", &[SubTable(&GIMBAL_INFO)]),
        key("dvtm_Lito_X1_1-1-10", "Model", &[]),
        key("dvtm_Lito_X1_1-1-5", "SerialNumber", &[]),
        key("dvtm_Lito_X1_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_Lito_X1_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_Lito_X1_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_Lito_X1_3-2-10-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_Lito_X1_3-2-11-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_Lito_X1_3-2-32-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_Lito_X1_3-2-7-1", "ISO", &[Format("float")]),
        key("dvtm_Lito_X1_3-3-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_Lito_X1_3-3-4-1", "GPSInfo", &[Condition(gps_info_condition), SubTable(&GPS_INFO)]),
        key("dvtm_Lito_X1_3-3-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_Lito_X1_3-3-5-1", "RelativeAltitude", &[Format("float"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_Lito_X1_3-4-3", "GimbalInfo", &[SubTable(&GIMBAL_INFO)]),
        key("dvtm_Mavic4_1-1-10", "Model", &[]),
        key("dvtm_Mavic4_1-1-5", "SerialNumber", &[]),
        key("dvtm_Mavic4_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_Mavic4_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_Mavic4_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_Mavic4_3-2-10-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_Mavic4_3-2-24-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_Mavic4_3-2-37-1", "Temperature", &[Format("float")]),
        key("dvtm_Mavic4_3-2-9-1", "ISO", &[Format("float")]),
        key("dvtm_Mavic4_3-3-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_Mavic4_3-3-4-1", "GPSInfo", &[Condition(gps_info_condition), SubTable(&GPS_INFO)]),
        key("dvtm_Mavic4_3-3-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_Mavic4_3-3-5-1", "RelativeAltitude", &[Format("float"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_Mini4_Pro_1-1-10", "Model", &[]),
        key("dvtm_Mini4_Pro_1-1-5", "SerialNumber", &[]),
        key("dvtm_Mini4_Pro_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_Mini4_Pro_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_Mini4_Pro_3-2-10-1", "ShutterSpeed", &[
            Format("rational"),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        key("dvtm_Mini4_Pro_3-2-11-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_Mini4_Pro_3-2-32-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_Mini4_Pro_3-2-37-1", "Temperature", &[Format("float")]),
        key("dvtm_Mini4_Pro_3-2-7-1", "ISO", &[Format("float")]),
        key("dvtm_Mini4_Pro_3-3-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_Mini4_Pro_3-3-4-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_Mini4_Pro_3-3-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_Mini4_Pro_3-3-5-1", "RelativeAltitude", &[Format("float"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_Mini4_Pro_3-4-3", "GimbalInfo", &[SubTable(&GIMBAL_INFO)]),
        key("dvtm_Mini5Pro_1-1-10", "Model", &[]),
        key("dvtm_Mini5Pro_1-1-5", "SerialNumber", &[]),
        key("dvtm_Mini5Pro_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_Mini5Pro_3-2-37-1", "Temperature", &[Format("float")]),
        key("dvtm_Mini5Pro_3-3-4-1", "GPSInfo", &[Condition(gps_info_condition), SubTable(&GPS_INFO)]),
        key("dvtm_Mini5Pro_3-3-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_NEO2_1-1-10", "Model", &[]),
        key("dvtm_NEO2_1-1-5", "SerialNumber", &[]),
        key("dvtm_NEO2_2-2-3-1", "SerialNumber2", &[]),
        key("dvtm_NEO2_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_NEO2_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_NEO2_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_NEO2_3-2-10-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_NEO2_3-2-2-1", "ISO", &[Format("float")]),
        key("dvtm_NEO2_3-2-4-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_NEO2_3-2-6-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_NEO2_3-4-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_NEO2_3-4-4-1", "GPSInfo", &[Condition(gps_info_condition), SubTable(&GPS_INFO)]),
        key("dvtm_NEO2_3-4-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_PP-101_1-1-10", "Model", &[]),
        key("dvtm_PP-101_1-1-5", "SerialNumber", &[]),
        key("dvtm_PP-101_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_PP-101_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_PP-101_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_PP-101_3-2-10-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_PP-101_3-2-24-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_PP-101_3-2-9-1", "ISO", &[Format("float")]),
        key("dvtm_ac203_1-1-10", "Model", &[]),
        key("dvtm_ac203_1-1-5", "SerialNumber", &[]),
        key("dvtm_ac203_1-1-6", "FirmwareVersion", &[]),
        key("dvtm_ac203_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_ac203_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_ac203_3-2-10-2", "AccelerometerX", &[Format("float")]),
        key("dvtm_ac203_3-2-10-3", "AccelerometerY", &[Format("float")]),
        key("dvtm_ac203_3-2-10-4", "AccelerometerZ", &[Format("float")]),
        key("dvtm_ac203_3-2-11-1", "Sharpness", &[Format("float")]),
        key("dvtm_ac203_3-2-12-1", "NoiseReduction", &[Format("float")]),
        key("dvtm_ac203_3-2-3-1", "ISO", &[Format("float")]),
        key("dvtm_ac203_3-2-4-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_ac203_3-2-5-1", "Zoom", &[Format("float")]),
        key("dvtm_ac203_3-2-6-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_ac203_3-2-9-1", "Quaternion1", &[Format("float")]),
        key("dvtm_ac203_3-2-9-2", "Quaternion2", &[Format("float")]),
        key("dvtm_ac203_3-2-9-3", "Quaternion3", &[Format("float")]),
        key("dvtm_ac203_3-2-9-4", "Quaternion4", &[Format("float")]),
        key("dvtm_ac203_3-4-2-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_ac203_3-4-2-2", "GPSAltitude", &[
            Group2("Location"),
            Format("unsigned"),
            ValueConv(|v, _| v / 1000),
        ]),
        key("dvtm_ac203_3-4-2-6-1", "GPSDateTime", &[
            Group2("Time"),
            Format("string"),
            RawConv(|v, cx| cx.keep("GPSDateTime", v)),
            ValueConv(|v, _| v.tr("-", ":", "")),
            PrintConv(print_date),
        ]),
        key("dvtm_ac204_1-1-10", "Model", &[]),
        key("dvtm_ac204_1-1-5", "SerialNumber", &[]),
        key("dvtm_ac204_1-1-6", "FirmwareVersion", &[]),
        key("dvtm_ac204_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_ac204_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_ac204_3-2-10-2", "AccelerometerX", &[Format("float")]),
        key("dvtm_ac204_3-2-10-3", "AccelerometerY", &[Format("float")]),
        key("dvtm_ac204_3-2-10-4", "AccelerometerZ", &[Format("float")]),
        key("dvtm_ac204_3-2-11-1", "Sharpness", &[Format("float")]),
        key("dvtm_ac204_3-2-12-1", "NoiseReduction", &[Format("float")]),
        key("dvtm_ac204_3-2-3-1", "ISO", &[Format("float")]),
        key("dvtm_ac204_3-2-4-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_ac204_3-2-5-1", "Zoom", &[Format("float")]),
        key("dvtm_ac204_3-2-6-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_ac204_3-2-9-1", "Quaternion1", &[Format("float")]),
        key("dvtm_ac204_3-2-9-2", "Quaternion2", &[Format("float")]),
        key("dvtm_ac204_3-2-9-3", "Quaternion3", &[Format("float")]),
        key("dvtm_ac204_3-2-9-4", "Quaternion4", &[Format("float")]),
        key("dvtm_ac204_3-4-2-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_ac204_3-4-2-2", "GPSAltitude", &[
            Group2("Location"),
            Format("unsigned"),
            ValueConv(|v, _| v / 1000),
        ]),
        key("dvtm_ac204_3-4-2-6-1", "GPSDateTime", &[
            Group2("Time"),
            Format("string"),
            RawConv(|v, cx| cx.keep("GPSDateTime", v)),
            ValueConv(|v, _| v.tr("-", ":", "")),
            PrintConv(print_date),
        ]),
        key("dvtm_ac206_1-1-10", "Model", &[]),
        key("dvtm_ac206_1-1-5", "SerialNumber", &[]),
        key("dvtm_ac206_1-1-6", "FirmwareVersion", &[]),
        key("dvtm_ac206_1-10-1", "IMUSamplingRate", &[Format("unsigned")]),
        key("dvtm_ac206_1-11-1", "SensorFrameRate", &[Format("float")]),
        key("dvtm_ac206_1-15-1", "FilmToneColorFilter", &[
            Format("unsigned"),
            PrintMap(&[
                (1, "WT - Warm Tone"),
                (2, "FE - Film Emulation"),
                (3, "TR - True Color"),
                (4, "NV - Neutral Vintage"),
                (5, "NC - Neutral Color"),
                (6, "CC - Classic Chrome"),
                (7, "Urban Glow"),
                (8, "Classic Mono"),
            ]),
        ]),
        key("dvtm_ac206_1-9-1", "EIS", &[
            Format("unsigned"),
            PrintMap(&[(1, "Rock Steady"), (2, "Horizon Steady"), (4, "Rock Steady Plus"), (5, "Horizon Balancing")]),
        ]),
        key("dvtm_ac206_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_ac206_2-4-1", "ColorMode", &[Format("unsigned"), PrintMap(&[(19, "D-Log M")])]),
        key("dvtm_ac206_2-5-1", "FOV", &[
            Format("unsigned"),
            PrintMap(&[(1, "Wide"), (2, "Standard Dewarp"), (3, "Ultra Wide"), (6, "Natural Wide"), (7, "Flat")]),
        ]),
        key("dvtm_ac206_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_ac206_3-2-10-2", "AccelerometerX", &[Format("float")]),
        key("dvtm_ac206_3-2-10-3", "AccelerometerY", &[Format("float")]),
        key("dvtm_ac206_3-2-10-4", "AccelerometerZ", &[Format("float")]),
        key("dvtm_ac206_3-2-11-1", "Sharpness", &[Format("float")]),
        key("dvtm_ac206_3-2-12-1", "NoiseReduction", &[Format("float")]),
        key("dvtm_ac206_3-2-13-3", "Barometer", &[Format("unsigned"), PrintConv(|v, _| cat![v, " hPa"])]),
        key("dvtm_ac206_3-2-14-1", "FocalLength", &[Format("rational"), PrintConv(|v, _| sprintf!("%.1f mm", v))]),
        key("dvtm_ac206_3-2-15-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_ac206_3-2-3-1", "ISO", &[Format("float")]),
        key("dvtm_ac206_3-2-4-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_ac206_3-2-5-1", "Zoom", &[Format("float")]),
        key("dvtm_ac206_3-2-6-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_ac206_3-2-9-1", "Quaternion1", &[Format("float")]),
        key("dvtm_ac206_3-2-9-2", "Quaternion2", &[Format("float")]),
        key("dvtm_ac206_3-2-9-3", "Quaternion3", &[Format("float")]),
        key("dvtm_ac206_3-2-9-4", "Quaternion4", &[Format("float")]),
        key("dvtm_ac206_3-4-2-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_ac206_3-4-2-2", "GPSAltitude", &[
            Group2("Location"),
            Format("unsigned"),
            ValueConv(|v, _| v / 1000),
        ]),
        key("dvtm_ac206_3-4-2-6-1", "GPSDateTime", &[
            Group2("Time"),
            Format("string"),
            RawConv(|v, cx| cx.keep("GPSDateTime", v)),
            ValueConv(|v, _| v.tr("-", ":", "")),
            PrintConv(print_date),
        ]),
        key("dvtm_dji_neo_1-1-10", "Model", &[]),
        key("dvtm_dji_neo_1-1-5", "SerialNumber", &[]),
        key("dvtm_dji_neo_2-2-3-1", "SerialNumber2", &[]),
        key("dvtm_dji_neo_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_dji_neo_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_dji_neo_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_dji_neo_3-2-10-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_dji_neo_3-2-2-1", "ISO", &[Format("float")]),
        key("dvtm_dji_neo_3-2-4-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_dji_neo_3-2-6-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_dji_neo_3-4-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_dji_neo_3-4-4-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_dji_neo_3-4-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_oq101_1-1-10", "Model", &[]),
        key("dvtm_oq101_1-1-5", "SerialNumber", &[]),
        key("dvtm_oq101_1-14-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_oq101_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_oq101_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_oq101_3-2-10-2", "AccelerometerX", &[Format("float")]),
        key("dvtm_oq101_3-2-10-3", "AccelerometerY", &[Format("float")]),
        key("dvtm_oq101_3-2-10-4", "AccelerometerZ", &[Format("float")]),
        key("dvtm_oq101_3-2-3-1", "ISO", &[Format("float")]),
        key("dvtm_oq101_3-2-4-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_oq101_3-2-6-1", "ColorTemperature", &[Format("unsigned")]),
        key("dvtm_oq101_3-4-2-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_oq101_3-4-2-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_oq101_3-4-2-6-1", "GPSDateTime", &[
            Group2("Time"),
            Format("string"),
            RawConv(|v, cx| cx.keep("GPSDateTime", v)),
            ValueConv(|v, _| v.tr("-", ":", "")),
            PrintConv(print_date),
        ]),
        key("dvtm_pm320_1-1-10", "Model", &[]),
        key("dvtm_pm320_1-1-5", "SerialNumber", &[]),
        key("dvtm_pm320_2-2", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_pm320_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_pm320_3-2-2-1", "ISO", &[Format("float")]),
        key("dvtm_pm320_3-2-3-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_pm320_3-2-4-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_pm320_3-2-6-1", "DigitalZoom", &[Format("float")]),
        key("dvtm_pm320_3-3-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_pm320_3-3-4-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_pm320_3-3-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_pm320_3-3-5-1", "RelativeAltitude", &[Format("float"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_pm320_3-4-3", "GimbalInfo", &[SubTable(&GIMBAL_INFO)]),
        key("dvtm_wa345e_1-1-10", "Model", &[]),
        key("dvtm_wa345e_1-1-5", "SerialNumber", &[]),
        key("dvtm_wa345e_2-2", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_wa345e_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_wa345e_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_wa345e_3-3-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_wa345e_3-3-4-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_wa345e_3-3-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_wa345e_3-3-4-6-1", "GPSDateTime", &[
            Group2("Time"),
            Format("string"),
            RawConv(|v, cx| cx.keep("GPSDateTime", v)),
            ValueConv(|v, _| v.tr("-", ":", "")),
            PrintConv(print_date),
        ]),
        key("dvtm_wa345e_3-3-5-1", "RelativeAltitude", &[Format("float"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_wa345e_3-4-3", "GimbalInfo", &[SubTable(&GIMBAL_INFO)]),
        key("dvtm_wm260_1-1-10", "Model", &[]),
        key("dvtm_wm260_1-1-5", "SerialNumber", &[]),
        key("dvtm_wm260_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_wm260_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_wm260_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_wm260_3-2-10-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_wm260_3-2-11-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_wm260_3-2-9-1", "ISO", &[Format("float")]),
        key("dvtm_wm260_3-3-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_wm260_3-3-4-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_wm260_3-3-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_wm260_3-3-4-6-1", "GPSDateTime", &[
            Group2("Time"),
            Format("string"),
            RawConv(|v, cx| cx.keep("GPSDateTime", v)),
            ValueConv(|v, _| v.tr("-", ":", "")),
            PrintConv(print_date),
        ]),
        key("dvtm_wm260_3-3-5-1", "RelativeAltitude", &[Format("float"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_wm260_3-4-3", "GimbalInfo", &[SubTable(&GIMBAL_INFO)]),
        key("dvtm_wm261_1-1-10", "Model", &[]),
        key("dvtm_wm261_1-1-5", "SerialNumber", &[]),
        key("dvtm_wm261_2-3", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_wm261_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_wm261_3-1-2", "TimeStamp", &[Group2("Time"), Format("unsigned"), ValueConv(|v, _| v / 1e6)]),
        key("dvtm_wm261_3-2-10-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_wm261_3-2-11-1", "FNumber", &[Format("rational"), PrintConv(|v, _| print_f_number(v))]),
        key("dvtm_wm261_3-2-9-1", "ISO", &[Format("float")]),
        key("dvtm_wm261_3-3-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_wm261_3-3-4-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_wm261_3-3-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_wm261_3-3-4-6-1", "GPSDateTime", &[
            Group2("Time"),
            Format("string"),
            RawConv(|v, cx| cx.keep("GPSDateTime", v)),
            ValueConv(|v, _| v.tr("-", ":", "")),
            PrintConv(print_date),
        ]),
        key("dvtm_wm261_3-3-5-1", "RelativeAltitude", &[Format("float"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_wm261_3-4-3", "GimbalInfo", &[SubTable(&GIMBAL_INFO)]),
        key("dvtm_wm265e_1-1-10", "Model", &[]),
        key("dvtm_wm265e_1-1-5", "SerialNumber", &[]),
        key("dvtm_wm265e_2-2", "FrameInfo", &[SubTable(&FRAME_INFO)]),
        key("dvtm_wm265e_3-1-1", "FrameNumber", &[Format("unsigned")]),
        key("dvtm_wm265e_3-2-2-1", "ISO", &[Format("float")]),
        key("dvtm_wm265e_3-2-3-1", "ShutterSpeed", &[Format("rational"), PrintConv(|v, _| print_exposure_time(v))]),
        key("dvtm_wm265e_3-2-6-1", "DigitalZoom", &[Format("float")]),
        key("dvtm_wm265e_3-3-3", "DroneInfo", &[SubTable(&DRONE_INFO)]),
        key("dvtm_wm265e_3-3-4-1", "GPSInfo", &[SubTable(&GPS_INFO)]),
        key("dvtm_wm265e_3-3-4-2", "AbsoluteAltitude", &[Format("int64s"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_wm265e_3-3-5-1", "RelativeAltitude", &[Format("float"), ValueConv(|v, _| v / 1000)]),
        key("dvtm_wm265e_3-4-3", "GimbalInfo", &[SubTable(&GIMBAL_INFO)]),
    ],
    ..TableDef::new("DJI::Protobuf")
};

/// Thermal parameters in APP4 of DJI ZH20T images.
pub static THERMAL_PARAMS: TableDef = TableDef {
    groups: ["APP4", "", "Image"],
    tags: &[
        tag(36, "K1", &[Format("float")]),
        tag(40, "K2", &[Format("float")]),
        tag(44, "K3", &[Format("float")]),
        tag(48, "K4", &[Format("float")]),
        tag(52, "KF", &[Format("float")]),
        tag(56, "B1", &[Format("float")]),
        tag(60, "B2", &[Format("float")]),
        tag(68, "ObjectDistance", &[Format("int16u")]),
        tag(70, "RelativeHumidity", &[Format("int16u")]),
        tag(72, "Emissivity", &[Format("int16u")]),
        tag(74, "Reflection", &[Format("int16u")]),
        tag(76, "AmbientTemperature", &[Format("int16u")]),
        tag(80, "D2", &[Format("int32s")]),
        tag(84, "KJ", &[Format("int16u")]),
        tag(86, "DB", &[Format("int16u")]),
        tag(88, "KK", &[Format("int16u")]),
    ],
    ..TableDef::binary("DJI::ThermalParams")
};

/// Thermal parameters in APP4 of DJI M3T, H20N, M2EA and some M30T images.
pub static THERMAL_PARAMS2: TableDef = TableDef {
    groups: ["APP4", "", "Image"],
    tags: &[
        tag(0, "AmbientTemperature", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f C", v))]),
        tag(4, "ObjectDistance", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f m", v))]),
        tag(8, "Emissivity", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(12, "RelativeHumidity", &[Format("float"), PrintConv(|v, _| sprintf!("%g %%", v * 100))]),
        tag(16, "ReflectedTemperature", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f C", v))]),
        tag(101, "IDString", &[Format("string[16]")]),
    ],
    ..TableDef::binary("DJI::ThermalParams2")
};

/// Thermal parameters in APP4 of some DJI M30T images.
pub static THERMAL_PARAMS3: TableDef = TableDef {
    groups: ["APP4", "", "Image"],
    tags: &[
        tag(4, "RelativeHumidity", &[Format("int16u")]),
        tag(6, "ObjectDistance", &[Format("int16u"), ValueConv(|v, _| v / 10)]),
        tag(8, "Emissivity", &[Format("int16u"), ValueConv(|v, _| v / 100)]),
        tag(10, "ReflectedTemperature", &[Format("int16u"), ValueConv(|v, _| v / 10)]),
    ],
    ..TableDef::binary("DJI::ThermalParams3")
};

pub static XMP: TableDef = TableDef {
    groups: ["XMP", "XMP-drone-dji", "Location"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("drone-dji"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP DJI")), ("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("AbsoluteAltitude", "", &[Writable("real")]),
        key("CalibratedFocalLength", "", &[Group2("Image"), Writable("real")]),
        key("CalibratedOpticalCenterX", "", &[Group2("Image"), Writable("real")]),
        key("CalibratedOpticalCenterY", "", &[Group2("Image"), Writable("real")]),
        key("CamReverse", "", &[]),
        key("DewarpData", "", &[Group2("Image")]),
        key("DewarpFlag", "", &[Group2("Image")]),
        key("FlightPitchDegree", "", &[Writable("real")]),
        key("FlightRollDegree", "", &[Writable("real")]),
        key("FlightXSpeed", "", &[Writable("real")]),
        key("FlightYSpeed", "", &[Writable("real")]),
        key("FlightYawDegree", "", &[Writable("real")]),
        key("FlightZSpeed", "", &[Writable("real")]),
        key("GimbalPitchDegree", "", &[Writable("real")]),
        key("GimbalReverse", "", &[]),
        key("GimbalRollDegree", "", &[Writable("real")]),
        key("GimbalYawDegree", "", &[Writable("real")]),
        key("GpsLatitude", "GPSLatitude", &[
            Avoid,
            Writable("real"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lat))),
        ]),
        key("GpsLongitude", "GPSLongitude", &[
            Avoid,
            Writable("real"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lon))),
        ]),
        key("GpsLongtitude", "GPSLongtitude", &[
            Avoid,
            Writable("real"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lon))),
        ]),
        key("Latitude", "Latitude", &[
            Writable("real"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lat))),
        ]),
        key("Longitude", "Longitude", &[
            Writable("real"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lon))),
        ]),
        key("RelativeAltitude", "", &[Writable("real")]),
        key("RtkFlag", "", &[]),
        key("RtkStdHgt", "", &[Writable("real")]),
        key("RtkStdLat", "", &[Writable("real")]),
        key("RtkStdLon", "", &[Writable("real")]),
        key("SelfData", "", &[Group2("Image")]),
    ],
    ..TableDef::new("DJI::XMP")
};

fn gps_info_condition(cx: &mut Cx<'_>) -> bool {
    cx.set("CoordUnits", 1);
    true
}

/// Warn if the names of the tags may be wrong because the version of the data isn't known.
fn protocol(v: &Value, cx: &mut Cx<'_>) -> Value {
    if !KNOWN_PROTOCOL.has(v) && !v.starts_with("dbginfo") {
        cx.warn(cat!["Unknown protocol ", v, " (please submit sample for testing)"]);
    }
    v.clone()
}
