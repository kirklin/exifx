// SPDX-License-Identifier: GPL-3.0-or-later
//! Read GM PDR metadata from automobile videos.

use super::print_date;
use super::def::{choice, info, key, tag, text_id, Data, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::gm::{process_marl, process_mrld, process_mrlv};
use crate::formats::gps::{to_dms, DmsFormat};
use crate::value::*;

/// Channel parameters extracted from marl dictionary.
pub static CHANNEL: &[&str] = &[
    "ID", "Type", "Num", "Units", "Flags", "Interval", "Min", "Max", "DispMin", "DispMax",
    "Multiplier", "Offset", "Name", "Description",
];

/// Offsets and scaling factors to convert to reasonable units.
pub static CHANGE_OFFSET: &[(&str, f64)] = &[("C", -273.15)];

pub static CHANGE_SCALE: &[(&str, f64)] = &[
    ("%", 100.0),
    ("G", 0.10197162129779283),
    ("L", 1000.0),
    ("deg", 57.29577951308232),
    ("deg/sec", 57.29577951308232),
    ("kPa", 0.001),
    ("km", 0.001),
    ("kph", 3.6),
    ("mm", 1000.0),
    ("rpm", 10.0),
];

/// Rename some units strings.
pub static CONVERT_UNITS: TextNames = &[("ltr", "L"), ("°", "deg"), ("°/sec", "deg/sec"), ("°C", "C")];

/// Default print conversions for various types of units.
pub static PRINT_CONV: TextNames = &[
    ("%", "%.2f %%"),
    ("G", "%.3f G"),
    ("deg", "%.2f deg"),
    ("deg/sec", "%.2f deg/sec"),
    ("kPa", "%.2f kPa"),
    ("km", "%.3f km"),
    ("kph", "%.2f km/h"),
    ("rpm", "%.2f rpm"),
];

pub static CHANNEL_STRUCT: TableDef = TableDef {
    tags: &[
        key("Description", "", &[NotWritable]),
        key("DispMax", "", &[NotWritable]),
        key("DispMin", "", &[NotWritable]),
        key("Flags", "", &[NotWritable]),
        key("ID", "", &[NotWritable]),
        key("Interval", "", &[NotWritable, ValueConv(|v, _| v / 1e7), PrintConv(|v, _| cat![v, " s"])]),
        key("Max", "", &[NotWritable]),
        key("Min", "", &[NotWritable]),
        key("Multiplier", "", &[NotWritable]),
        key("Name", "", &[NotWritable]),
        key("Num", "", &[NotWritable]),
        key("Offset", "", &[NotWritable]),
        choice(text_id("SORT_ORDER"), &[
            info("ID", &[]),
            info("Type", &[]),
            info("Num", &[]),
            info("Units", &[]),
            info("Flags", &[]),
            info("Interval", &[]),
            info("Min", &[]),
            info("Max", &[]),
            info("DispMin", &[]),
            info("DispMax", &[]),
            info("Multiplier", &[]),
            info("Offset", &[]),
            info("Name", &[]),
            info("Description", &[]),
        ]),
        key("Type", "", &[NotWritable]),
        key("Units", "", &[NotWritable]),
    ],
    ..TableDef::new("GM Channel")
};

/// Tags found in 'marl' ctbx timed metadata.
pub static MARL: TableDef = TableDef {
    groups: ["", "", "Other"],
    process: Some(process_marl),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none")), ("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        key("ABSActive", "", &[]),
        key("AccelPos", "", &[]),
        key("Altitude", "GPSAltitude", &[Description("GPS Altitude"), Group2("Location")]),
        key("BatteryVoltage", "", &[]),
        key("Beacon", "", &[]),
        key("BoostPressureInd", "", &[]),
        key("BrakePos", "", &[]),
        key("CPUFree", "", &[]),
        key("CPUIO", "", &[]),
        key("CPUIRQ", "", &[]),
        key("CPUSystem", "", &[]),
        key("CPUUser", "", &[]),
        key("ClutchPos", "", &[]),
        key("CoolantTemp", "", &[]),
        key("CornerExitSetting", "", &[]),
        key("DiskReadOperations", "", &[]),
        key("DiskReadRate", "", &[]),
        key("DiskReadTime", "", &[]),
        key("DiskWriteOperations", "", &[]),
        key("DiskWriteRate", "", &[]),
        key("DiskWriteTime", "", &[]),
        key("Distance", "", &[]),
        key("DriverPerformanceMode", "", &[]),
        key("EngineSpeedRequest", "", &[]),
        key("EngineTorqureReq", "", &[]),
        key("FuelCapacity", "", &[]),
        key("FuelLevel", "", &[]),
        key("GPSDateTime", "", &[
            Group2("Time"),
            RawConv(|v, cx| when(cx.get("GMStartTime").truthy(), v)),
            ValueConv(|v, cx| cat![unix_time(v / 1e7 + cx.get("GMStartTime"), false), "Z"]),
            PrintConv(print_date),
        ]),
        key("GPSFix", "", &[]),
        key("Gear", "", &[
            Set("CSVConv", Data::IntMap(&[(13, Data::Int(-1)), (14, Data::Int(-100))])),
            PrintMap(&[(1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5"), (6, "6"), (13, "N"), (14, "R")]),
        ]),
        key("Heading", "GPSTrack", &[
            Description("GPS Track"),
            Group2("Location"),
            PrintConv(|v, _| if v > 360 { "n/a".into() } else { sprintf!("%.2f", v) }),
        ]),
        key("InfotainOpMode", "", &[]),
        key("IntakeAirTemperature", "", &[]),
        key("IntakeBoostPressure", "", &[]),
        key("LFTyrePressure", "", &[]),
        key("LFTyreTemp", "", &[]),
        key("LRTyrePressure", "", &[]),
        key("LRTyreTemp", "", &[]),
        key("LateralAcceleration", "", &[]),
        key("Latitude", "GPSLatitude", &[
            Description("GPS Latitude"),
            Group2("Location"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        key("Longitude", "GPSLongitude", &[
            Description("GPS Longitude"),
            Group2("Location"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        key("LongitudinalAcceleration", "", &[]),
        key("OilPressure", "", &[]),
        key("OilTemp", "", &[]),
        key("OutsideAirTemperature", "", &[]),
        key("RFTyrePressure", "", &[]),
        key("RFTyreTemp", "", &[]),
        key("RPM", "", &[]),
        key("RRTyrePressure", "", &[]),
        key("RRTyreTemp", "", &[]),
        key("RecordingEventOdometer", "", &[]),
        key("Speed", "", &[Group2("Location")]),
        key("SpeedControlResponse", "", &[]),
        key("SpeedRequestIntervention", "", &[]),
        key("Steering1Switch", "", &[]),
        key("Steering2Switch", "", &[]),
        key("SteeringAngle", "", &[]),
        key("SuspensionDisplacementLeftFront", "", &[]),
        key("SuspensionDisplacementLeftRear", "", &[]),
        key("SuspensionDisplacementRightFront", "", &[]),
        key("SuspensionDisplacementRightRear", "", &[]),
        key("SystemBackupPowerEnabled", "", &[]),
        key("SystemBackupPowerMode", "", &[]),
        key("SystemPowerMode", "", &[]),
        key("TimeStamp", "", &[
            Group2("Time"),
            ValueConv(|v, _| v / 1e7),
            PrintConv(|v, cx| {
                if !cx.get("GMStartTime").truthy() {
                    return cat![v, " s"];
                }
                cx.date_time(&unix_time_digits(v + cx.get("GMStartTime"), false, 6))
            }),
        ]),
        key("TractionControlActive", "", &[]),
        key("TransOilTemp", "", &[]),
        key("TransportStorageMode", "", &[]),
        key("ValetMode", "", &[]),
        key("VehicleStabilityActive", "", &[]),
        key("VerticalAcceleration", "", &[]),
        key("WheelspeedLeftDriven", "", &[]),
        key("WheelspeedLeftNon-Driven", "", &[]),
        key("WheelspeedRightDriven", "", &[]),
        key("WheelspeedRightNon-Driven", "", &[]),
        key("YawRate", "", &[]),
    ],
    ..TableDef::new("GM::marl")
};

/// Tags found in the 'mrld' (Marlin dictionary) atom.
pub static MRLD: TableDef = TableDef {
    process: Some(process_mrld),
    writable: "0",
    more: &[("VARS", Data::Map(&[("ADD_FLATTENED", Data::Int(1))]))],
    tags: &[key("Channel01", "", &[Struct(&CHANNEL_STRUCT)])],
    ..TableDef::new("GM::mrld")
};

/// Tags found in the 'mrlh' (marl header) atom.
pub static MRLH: TableDef = TableDef {
    tags: &[tag(0, "MarlinDataVersion", &[Format("int16u[2]"), PrintConv(|v, _| v.tr(" ", ".", ""))])],
    ..TableDef::binary("GM::mrlh")
};

/// Tags found in the 'mrlv' (Marlin values) atom.
pub static MRLV: TableDef = TableDef {
    process: Some(process_mrlv),
    format: "string",
    tags: &[
        key("date", "Date1", &[Group2("Time"), ValueConv(|v, _| v.tr("-", ":", ""))]),
        key("lang", "Language", &[]),
        key("ldat", "Date2", &[Group2("Time"), ValueConv(|v, _| v.tr("-", ":", ""))]),
        key("ltim", "Time2", &[Group2("Time"), ValueConv(|v, _| v.tr("-", ":", ""))]),
        key("swvs", "SoftwareVersion", &[]),
        key("time", "Time1", &[Group2("Time"), ValueConv(|v, _| v.tr("-", ":", ""))]),
        key("tstm", "StartTime", &[
            Group2("Time"),
            Format("int64u"),
            RawConv(|v, cx| cx.keep("GMStartTime", v / 1e7)),
            ValueConv(|v, _| unix_time_digits(v, false, 6)),
            PrintConv(print_date),
        ]),
        key("unit", "Units", &[PrintText(&[("usim", "U.S. Imperial")])]),
        key("zone", "TimeZone", &[Group2("Time")]),
    ],
    ..TableDef::new("GM::mrlv")
};
