// SPDX-License-Identifier: GPL-3.0-or-later
//! Read timed metadata from Parrot drone videos.

use super::{print_date, Cx};
use super::def::{key, tag, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::exif::print_exposure_time;
use crate::formats::gps::{to_dms, DmsFormat};
use crate::formats::parrot::process_mett;
use crate::value::*;
use crate::write::shift::shift_time;

/// ARCore Accel data.
pub static AR_CORE_ACCEL: TableDef = TableDef {
    groups: ["", "", "Location"],
    first_entry: Some(0),
    tags: &[
        tag(4, "AccelerometerUnknown", &[
            Unknown,
            Format("undef[16]"),
            ValueConv(|v, _| unpack("Cx4Cx4Cx4C", v).join(" ")),
        ]),
        tag(5, "Accelerometer", &[
            Format("undef[14]"),
            RawConv(|v, _| cat![get_float(v, 0), " ", get_float(v, 5), " ", get_float(v, 10)]),
        ]),
    ],
    ..TableDef::binary("Parrot::ARCoreAccel")
};

/// ARCore Accel data.
pub static AR_CORE_ACCEL0: TableDef = TableDef {
    groups: ["", "", "Location"],
    first_entry: Some(0),
    tags: &[tag(9, "Accelerometer", &[
        Format("undef[14]"),
        RawConv(|v, _| cat![get_float(v, 0), " ", get_float(v, 5), " ", get_float(v, 10)]),
    ])],
    ..TableDef::binary("Parrot::ARCoreAccel0")
};

pub static AR_CORE_CUSTOM: TableDef = TableDef {
    first_entry: Some(0),
    tags: &[],
    ..TableDef::binary("Parrot::ARCoreCustom")
};

/// ARCore Gyro data.
pub static AR_CORE_GYRO: TableDef = TableDef {
    groups: ["", "", "Location"],
    first_entry: Some(0),
    tags: &[
        tag(4, "GyroscopeUnknown", &[
            Unknown,
            Format("undef[16]"),
            ValueConv(|v, _| unpack("Cx4Cx4Cx4C", v).join(" ")),
        ]),
        tag(5, "Gyroscope", &[
            Format("undef[14]"),
            RawConv(|v, _| cat![get_float(v, 0), " ", get_float(v, 5), " ", get_float(v, 10)]),
        ]),
    ],
    ..TableDef::binary("Parrot::ARCoreGyro")
};

/// ARCore Gyro data.
pub static AR_CORE_GYRO0: TableDef = TableDef {
    groups: ["", "", "Location"],
    first_entry: Some(0),
    tags: &[tag(9, "Gyroscope", &[
        Format("undef[14]"),
        RawConv(|v, _| cat![get_float(v, 0), " ", get_float(v, 5), " ", get_float(v, 10)]),
    ])],
    ..TableDef::binary("Parrot::ARCoreGyro0")
};

pub static AR_CORE_VIDEO: TableDef = TableDef {
    first_entry: Some(0),
    tags: &[],
    ..TableDef::binary("Parrot::ARCoreVideo")
};

/// Tags found in the Parrot 'mett' E3 automation timed metadata.
pub static AUTOMATION: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        tag(4, "GPSFramingLatitude", &[Format("int32s"), ValueConv(|v, _| v / 0x400000)]),
        tag(8, "GPSFramingLongitude", &[Format("int32s"), ValueConv(|v, _| v / 0x400000)]),
        tag(12, "GPSFramingAltitude", &[Format("int32s"), ValueConv(|v, _| v / 0x10000)]),
        tag(16, "GPSDestLatitude", &[Format("int32s"), ValueConv(|v, _| v / 0x400000)]),
        tag(20, "GPSDestLongitude", &[Format("int32s"), ValueConv(|v, _| v / 0x400000)]),
        tag(24, "GPSDestAltitude", &[Format("int32s"), ValueConv(|v, _| v / 0x10000)]),
        tag(28, "AutomationAnimation", &[
            Group2("Device"),
            PrintMap(&[
                (0, "None"),
                (1, "Orbit"),
                (2, "Boomerang"),
                (3, "Parabola"),
                (4, "Dolly Slide"),
                (5, "Dolly Zoom"),
                (6, "Reveal Vertical"),
                (7, "Reveal Horizontal"),
                (8, "Candle"),
                (9, "Flip Front"),
                (10, "Flip Back"),
                (11, "Flip Left"),
                (12, "Flip Right"),
                (13, "Twist Up"),
                (14, "Position Twist Up"),
            ]),
        ]),
        tag(29, "AutomationFlags", &[
            Group2("Device"),
            PrintBits(&[(0, "Follow-me enabled"), (1, "Look-at-me enabled"), (2, "Angle locked")]),
        ]),
    ],
    ..TableDef::binary("Parrot::Automation")
};

pub static COMPOSITE: TableDef = TableDef {
    tags: &[key("GPSDateTime", "", &[
        Description("GPS Date/Time"),
        Group2("Time"),
        Require(&[(0, "Parrot:GPSLatitude"), (1, "Main:CreateDate"), (2, "SampleTime")]),
        SubDoc,
        ValueConv(gps_date_time),
        PrintConv(print_date),
    ])],
    ..TableDef::new("Parrot::Composite")
};

/// Tags found in the Parrot 'mett' E2 follow-me timed metadata (untested).
pub static FOLLOW_ME: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        tag(4, "GPSTargetLatitude", &[Format("int32s"), ValueConv(|v, _| v / 0x400000)]),
        tag(8, "GPSTargetLongitude", &[Format("int32s"), ValueConv(|v, _| v / 0x400000)]),
        tag(12, "GPSTargetAltitude", &[Format("int32s"), ValueConv(|v, _| v / 0x10000)]),
        tag(16, "Follow-meMode", &[
            Group2("Device"),
            PrintBits(&[(0, "Follow-me enabled"), (1, "Follow-me"), (2, "Angle locked")]),
        ]),
        tag(17, "Follow-meAnimation", &[
            Group2("Device"),
            PrintMap(&[(0, "None"), (1, "Orbit"), (2, "Boomerang"), (3, "Parabola"), (4, "Zenith")]),
        ]),
    ],
    ..TableDef::binary("Parrot::FollowMe")
};

/// Tags found in the Parrot 'mett' E1 timestamp timed metadata.
pub static TIME_STAMP: TableDef = TableDef {
    groups: ["", "", "Time"],
    tags: &[tag(4, "TimeStamp", &[Format("int64u"), ValueConv(|v, _| v / 1e6)])],
    ..TableDef::binary("Parrot::TimeStamp")
};

/// Tags found in the Parrot 'mett' V1 timed metadata (untested).
pub static V1: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        tag(4, "DroneYaw", &[Format("int16s"), ValueConv(|v, _| v / 0x1000 * 180 / 3.14159)]),
        tag(6, "DronePitch", &[Format("int16s"), ValueConv(|v, _| v / 0x1000 * 180 / 3.14159)]),
        tag(8, "DroneRoll", &[Format("int16s"), ValueConv(|v, _| v / 0x1000 * 180 / 3.14159)]),
        tag(10, "CameraPan", &[Format("int16s"), ValueConv(|v, _| v / 0x1000 * 180 / 3.14159)]),
        tag(12, "CameraTilt", &[Format("int16s"), ValueConv(|v, _| v / 0x1000 * 180 / 3.14159)]),
        tag(14, "FrameView", &[Format("int16s[4]"), ValueConv(|v, _| v.words().map(|t| t / 0x1000).join(" "))]),
        tag(22, "ExposureTime", &[
            Group2("Camera"),
            Format("int16s"),
            ValueConv(|v, _| v / 0x100 / 1000),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(24, "ISO", &[Group2("Camera"), Format("int16s")]),
        tag(26, "WifiRSSI", &[Group2("Device"), Format("int8s"), PrintConv(|v, _| cat![v, " dBm"])]),
        tag(27, "Battery", &[Group2("Device"), PrintConv(|v, _| cat![v, " %"])]),
        tag(28, "GPSLatitude", &[
            Format("int32s"),
            ValueConv(|v, _| v / 0x100000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(32, "GPSLongitude", &[
            Format("int32s"),
            ValueConv(|v, _| v / 0x100000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(36, "GPSAltitude", &[
            Format("int32s"),
            Mask(0xffffff00),
            ValueConv(|v, _| v / 0x100),
            PrintConv(|v, _| sprintf!("%.3f m", v)),
        ]),
        tag(40, "AltitudeFromTakeOff", &[
            Format("int32s"),
            ValueConv(|v, _| v / 0x10000),
            PrintConv(|v, _| sprintf!("%.3f m", v)),
        ]),
        tag(44, "DistanceFromHome", &[Format("int32u"), ValueConv(|v, _| v / 0x10000)]),
        tag(48, "SpeedX", &[Format("int16s"), ValueConv(|v, _| v / 0x100)]),
        tag(50, "SpeedY", &[Format("int16s"), ValueConv(|v, _| v / 0x100)]),
        tag(52, "SpeedZ", &[Format("int16s"), ValueConv(|v, _| v / 0x100)]),
        tag(54, "Binning", &[Group2("Device"), Mask(0x80)]),
        tag(55, "Animation", &[Group2("Device"), Mask(0x80)]),
        key("36.1", "GPSSatellites", &[Format("int32s"), Mask(0xff)]),
        key("54.1", "FlyingState", &[
            Group2("Device"),
            Mask(0x7f),
            PrintMap(&[
                (0, "Landed"),
                (1, "Taking Off"),
                (2, "Hovering"),
                (3, "Flying"),
                (4, "Landing"),
                (5, "Emergency"),
            ]),
        ]),
        key("55.1", "PilotingMode", &[
            Group2("Device"),
            Mask(0x7f),
            PrintMap(&[(0, "Manual"), (1, "Return Home"), (2, "Flight Plan"), (3, "Follow Me")]),
        ]),
    ],
    ..TableDef::binary("Parrot::V1")
};

/// Tags found in the Parrot 'mett' V2 timed metadata (untested).
pub static V2: TableDef = TableDef {
    tags: &[
        tag(4, "Elevation", &[
            Format("int32s"),
            ValueConv(|v, _| v / 0x10000),
            PrintConv(|v, _| sprintf!("%.3f m", v)),
        ]),
        tag(8, "GPSLatitude", &[
            Format("int32s"),
            ValueConv(|v, _| v / 0x400000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(12, "GPSLongitude", &[
            Format("int32s"),
            ValueConv(|v, _| v / 0x400000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(16, "GPSAltitude", &[
            Format("int32s"),
            Mask(0xffffff00),
            ValueConv(|v, _| v / 0x100),
            PrintConv(|v, _| sprintf!("%.3f m", v)),
        ]),
        tag(20, "GPSVelocityNorth", &[Format("int16s"), ValueConv(|v, _| v / 0x100)]),
        tag(22, "GPSVelocityEast", &[Format("int16s"), ValueConv(|v, _| v / 0x100)]),
        tag(24, "GPSVelocityDown", &[Format("int16s"), ValueConv(|v, _| v / 0x100)]),
        tag(26, "AirSpeed", &[Format("int16s"), RawConv(|v, _| unless(v < 0, v)), ValueConv(|v, _| v / 0x100)]),
        tag(28, "DroneQuaternion", &[Format("int16s[4]"), ValueConv(|v, _| v.words().map(|t| t / 0x4000).join(" "))]),
        tag(36, "FrameView", &[Format("int16s[4]"), ValueConv(|v, _| v.words().map(|t| t / 0x4000).join(" "))]),
        tag(44, "CameraPan", &[Format("int16s"), ValueConv(|v, _| v / 0x1000 * 180 / 3.14159)]),
        tag(46, "CameraTilt", &[Format("int16s"), ValueConv(|v, _| v / 0x1000 * 180 / 3.14159)]),
        tag(48, "ExposureTime", &[
            Group2("Camera"),
            Format("int16u"),
            ValueConv(|v, _| v / 0x100 / 1000),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(50, "ISO", &[Group2("Camera"), Format("int16u")]),
        tag(52, "Binning", &[Group2("Device"), Mask(0x80)]),
        tag(53, "Animation", &[Group2("Device"), Mask(0x80)]),
        tag(54, "WifiRSSI", &[Group2("Device"), Format("int8s"), PrintConv(|v, _| cat![v, " dBm"])]),
        tag(55, "Battery", &[Group2("Device"), PrintConv(|v, _| cat![v, " %"])]),
        key("16.1", "GPSSatellites", &[Format("int32s"), Mask(0xff)]),
        key("52.1", "FlyingState", &[
            Group2("Device"),
            Mask(0x7f),
            PrintMap(&[
                (0, "Landed"),
                (1, "Taking Off"),
                (2, "Hovering"),
                (3, "Flying"),
                (4, "Landing"),
                (5, "Emergency"),
                (6, "User Takeoff"),
                (7, "Motor Ramping"),
                (8, "Emergency Landing"),
            ]),
        ]),
        key("53.1", "PilotingMode", &[
            Group2("Device"),
            Mask(0x7f),
            PrintMap(&[
                (0, "Manual"),
                (1, "Return Home"),
                (2, "Flight Plan"),
                (3, "Follow Me / Tracking"),
                (4, "Magic Carpet"),
                (5, "Move To"),
            ]),
        ]),
        key("Groups", "", &[]),
    ],
    ..TableDef::binary("Parrot::V2")
};

/// Tags found in the Parrot 'mett' V3 timed metadata.
pub static V3: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        tag(4, "Elevation", &[
            Format("int32s"),
            ValueConv(|v, _| v / 0x10000),
            PrintConv(|v, _| sprintf!("%.3f m", v)),
        ]),
        tag(8, "GPSLatitude", &[
            Format("int32s"),
            ValueConv(|v, _| v / 0x400000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(12, "GPSLongitude", &[
            Format("int32s"),
            ValueConv(|v, _| v / 0x400000),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(16, "GPSAltitude", &[
            Format("int32s"),
            Mask(0xffffff00),
            ValueConv(|v, _| v / 0x100),
            PrintConv(|v, _| sprintf!("%.3f m", v)),
        ]),
        tag(20, "GPSVelocityNorth", &[Format("int16s"), ValueConv(|v, _| v / 0x100)]),
        tag(22, "GPSVelocityEast", &[Format("int16s"), ValueConv(|v, _| v / 0x100)]),
        tag(24, "GPSVelocityDown", &[Format("int16s"), ValueConv(|v, _| v / 0x100)]),
        tag(26, "AirSpeed", &[Format("int16s"), RawConv(|v, _| unless(v < 0, v)), ValueConv(|v, _| v / 0x100)]),
        tag(28, "DroneQuaternion", &[Format("int16s[4]"), ValueConv(|v, _| v.words().map(|t| t / 0x4000).join(" "))]),
        tag(36, "FrameBaseView", &[Format("int16s[4]"), ValueConv(|v, _| v.words().map(|t| t / 0x4000).join(" "))]),
        tag(44, "FrameView", &[Format("int16s[4]"), ValueConv(|v, _| v.words().map(|t| t / 0x4000).join(" "))]),
        tag(52, "ExposureTime", &[
            Group2("Camera"),
            Format("int16u"),
            ValueConv(|v, _| v / 0x100 / 1000),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(54, "ISO", &[Group2("Camera"), Format("int16u")]),
        tag(56, "RedBalance", &[Group2("Camera"), Format("int16u"), ValueConv(|v, _| v / 0x4000)]),
        tag(58, "BlueBalance", &[Group2("Camera"), Format("int16u"), ValueConv(|v, _| v / 0x4000)]),
        tag(60, "FOV", &[
            Description("Field Of View"),
            Group2("Image"),
            Format("int16u[2]"),
            ValueConv(|v, _| v.words().map(|t| t / 0x100).join(" ")),
        ]),
        tag(64, "LinkGoodput", &[
            Group2("Device"),
            Format("int32u"),
            Mask(0xffffff00),
            PrintConv(|v, _| cat![v, " kbit/s"]),
        ]),
        tag(68, "WifiRSSI", &[Group2("Device"), Format("int8s"), PrintConv(|v, _| cat![v, " dBm"])]),
        tag(69, "Battery", &[Group2("Device"), PrintConv(|v, _| cat![v, " %"])]),
        tag(70, "Binning", &[Group2("Device"), Mask(0x80)]),
        tag(71, "Animation", &[Group2("Device"), Mask(0x80)]),
        key("16.1", "GPSSatellites", &[Format("int32s"), Mask(0xff)]),
        key("64.1", "LinkQuality", &[Group2("Device"), Format("int32u"), Mask(0xff)]),
        key("70.1", "FlyingState", &[
            Group2("Device"),
            Mask(0x7f),
            PrintMap(&[
                (0, "Landed"),
                (1, "Taking Off"),
                (2, "Hovering"),
                (3, "Flying"),
                (4, "Landing"),
                (5, "Emergency"),
                (6, "User Takeoff"),
                (7, "Motor Ramping"),
                (8, "Emergency Landing"),
            ]),
        ]),
        key("71.1", "PilotingMode", &[
            Group2("Device"),
            Mask(0x7f),
            PrintMap(&[
                (0, "Manual"),
                (1, "Return Home"),
                (2, "Flight Plan"),
                (3, "Follow Me / Tracking"),
                (4, "Magic Carpet"),
                (5, "Move To"),
            ]),
        ]),
    ],
    ..TableDef::binary("Parrot::V3")
};

/// Tags found in Parrot 'mett' timed metadata.
pub static METT: TableDef = TableDef {
    process: Some(process_mett),
    tags: &[
        key("E1", "ParrotTimeStamp", &[SubTable(&TIME_STAMP)]),
        key("E2", "ParrotFollowMe", &[SubTable(&FOLLOW_ME)]),
        key("E3", "ParrotAutomation", &[SubTable(&AUTOMATION)]),
        key("P1", "ParrotV1", &[SubTable(&V1)]),
        key("P2", "ParrotV2", &[SubTable(&V2)]),
        key("P3", "ParrotV3", &[SubTable(&V3)]),
        key("application/arcore-accel", "ARCoreAccel", &[SubDirectory(&SubDir {
            byte_order: "II",
            ..SubDir::of(&AR_CORE_ACCEL)
        })]),
        key("application/arcore-accel-0", "ARCoreAccel0", &[SubDirectory(&SubDir {
            byte_order: "II",
            ..SubDir::of(&AR_CORE_ACCEL0)
        })]),
        key("application/arcore-custom-event", "ARCoreCustom", &[SubDirectory(&SubDir {
            byte_order: "II",
            ..SubDir::of(&AR_CORE_CUSTOM)
        })]),
        key("application/arcore-gyro", "ARCoreGyro", &[SubDirectory(&SubDir {
            byte_order: "II",
            ..SubDir::of(&AR_CORE_GYRO)
        })]),
        key("application/arcore-gyro-0", "ARCoreGyro0", &[SubDirectory(&SubDir {
            byte_order: "II",
            ..SubDir::of(&AR_CORE_GYRO0)
        })]),
        key("application/arcore-video-0", "ARCoreVideo", &[SubDirectory(&SubDir {
            byte_order: "II",
            ..SubDir::of(&AR_CORE_VIDEO)
        })]),
    ],
    ..TableDef::new("Parrot::mett")
};

/// The time of a sample, from the creation date of the file and the time since then.
fn gps_date_time(_: &Value, cx: &mut Cx<'_>) -> Value {
    let (mut time, mut seconds) = (cx.val[1].clone(), cx.val[2].clone());
    // handle time zone and shift to UTC
    let zone = re!(r"([-+])(\d{1,2}):?(\d{2})$");
    if let Some(c) = zone.captures(&time) {
        let offset = (&c[2] * 60 + &c[3]) * 60;
        seconds = if c[1] == "+" { seconds - offset } else { seconds + offset };
        time = zone.replace(&time, "");
    } else if let Some(utc) = re!("Z$").changed(&time, "") {
        time = utc;
    } else {
        // shift from local time
        seconds += get_unix_time(&time, true) - get_unix_time(&time, false);
    }
    let shift = re!("^(-?)").replace(&seconds, |sign: &Groups| cat![sign[1], "0:0:"]);
    let mut time = cat![time, ".000"].to_str(); // add decimal seconds
    let _ = shift_time(&mut time, &shift.to_str(), 0, None);
    cat![time, "Z"]
}
