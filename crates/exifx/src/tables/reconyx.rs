// SPDX-License-Identifier: GPL-3.0-or-later
//! Reconyx maker notes tags.

use super::{print_date, Cx};
use super::def::{tag, Names, TableDef};
use super::def::Attr::*;
use crate::value::*;

pub static MOON_PHASE: Names = &[
    (0, "New"),
    (1, "New Crescent"),
    (2, "First Quarter"),
    (3, "Waxing Gibbous"),
    (4, "Full"),
    (5, "Waning Gibbous"),
    (6, "Last Quarter"),
    (7, "Old Crescent"),
];

/// Maker notes for Reconyx HyperFire cameras.
pub static HYPER_FIRE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tag_prefix: Some("Reconyx"),
    tags: &[
        tag(0, "MakerNoteVersion", &[
            NotWritable,
            PrintConv(|v, _| sprintf!("0x%.4x", v)),
            PrintConvInv(|v, _| hex(v)),
        ]),
        tag(1, "FirmwareVersion", &[Format("int16u[3]"), NotWritable, PrintConv(|v, _| v.tr(" ", ".", ""))]),
        tag(4, "FirmwareDate", &[
            Format("int16u[2]"),
            ValueConv(|v, _| {
                let v = v.words();
                sprintf!("%.4x:%.2x:%.2x", v[0], &v[1] >> 8, &v[1] & 0xff)
            }),
            ValueConvInv(|v, _| {
                let v = v.split(":");
                cat![hex(&v[0]), " ", hex(cat![v[1], v[2]])]
            }),
        ]),
        tag(6, "TriggerMode", &[
            Format("string[2]"),
            PrintText(&[
                ("C", "CodeLoc Not Entered"),
                ("E", "External Sensor"),
                ("M", "Motion Detection"),
                ("T", "Time Lapse"),
            ]),
        ]),
        tag(7, "Sequence", &[
            Format("int16u[2]"),
            PrintConv(|v, _| re!(" ").replace(v, " of ")),
            PrintConvInv(|v, _| re!(r"\d+").find_all(v).join(" ")),
        ]),
        tag(9, "EventNumber", &[
            Format("int16u[2]"),
            ValueConv(|v, _| {
                let v = v.words();
                (&v[0] << 16) + &v[1]
            }),
            ValueConvInv(|v, _| cat![v >> 16, " ", v & 0xffff]),
        ]),
        tag(11, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Priority(0),
            Format("int16u[6]"),
            Shift("Time"),
            ValueConv(|v, _| {
                let mut a = v.words();
                if (&a[0] & 0xff00).truthy() && !(&a[0] & 0xff).truthy() {
                    a = a.map(|t| t >> 8 | (t & 0xff) << 8);
                }
                sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", list![a[5], a[3], a[4], a[2], a[1], a[0]])
            }),
            ValueConvInv(|v, _| {
                let a = re!(r"\d+").find_all(v);
                if a.len() < 6 {
                    return Undef;
                }
                list![a[5], a[4], a[3], a[1], a[2], a[0]].join(" ")
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(18, "MoonPhase", &[Group2("Time"), PrintMap(MOON_PHASE)]),
        tag(19, "AmbientTemperatureFahrenheit", &[
            Format("int16s"),
            PrintConv(|v, _| cat![v, " F"]),
            PrintConvInv(ambient_temperature_fahrenheit_print_inv),
        ]),
        tag(20, "AmbientTemperature", &[
            Format("int16s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(ambient_temperature_fahrenheit_print_inv),
        ]),
        tag(21, "SerialNumber", &[
            Format("unicode[15]"),
            ValueConv(|v, cx| cx.decode_order(v, "UTF16", "II")),
            ValueConvInv(|v, cx| cx.encode_order(v, "UTF16", "II")),
        ]),
        tag(36, "Contrast", &[]),
        tag(37, "Brightness", &[]),
        tag(38, "Sharpness", &[]),
        tag(39, "Saturation", &[]),
        tag(40, "InfraredIlluminator", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(41, "MotionSensitivity", &[]),
        tag(42, "BatteryVoltage", &[
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| cat![v, " V"]),
            PrintConvInv(|v, _| re!(" ?V$").replace(v, "")),
        ]),
        tag(43, "UserLabel", &[Format("string[22]")]),
    ],
    ..TableDef::binary_rw("Reconyx::HyperFire")
};

pub static SUNDAY0: Names = &[
    (0, "Sunday"),
    (1, "Monday"),
    (2, "Tuesday"),
    (3, "Wednesday"),
    (4, "Thursday"),
    (5, "Friday"),
    (6, "Saturday"),
];

/// Maker notes for Reconyx HF2 PRO cameras.
pub static HYPER_FIRE2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tag_prefix: Some("Reconyx"),
    tags: &[
        tag(16, "FileNumber", &[Format("int16u")]),
        tag(18, "DirectoryNumber", &[Format("int16u")]),
        tag(20, "DirectoryCreateDate", &[
            Group2("Time"),
            Format("int16u[2]"),
            Shift("Time"),
            ValueConv(|v, _| {
                let a = v.split(" ");
                sprintf!(
                    "%.4d:%.2d:%.2d %.2d:%.2d:%.2d",
                    (&a[0] >> 9) + 1980,
                    &a[0] >> 5 & 0x0f,
                    &a[0] & 0x1f,
                    &a[1] >> 11 & 0x1f,
                    &a[1] >> 5 & 0x3f,
                    (&a[1] & 0x1f) * 2,
                )
            }),
            ValueConvInv(|v, _| {
                let a = re!(r"\d+").find_all(v);
                sprintf!("%d %d", (&a[0] - 1980) << 9 | &a[1] << 5 | &a[2], &a[3] << 11 | &a[4] << 5 | int(&a[5] / 2))
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(42, "FirmwareVersion", &[
            Format("int16u[3]"),
            ValueConv(firmware_version_value),
            ValueConvInv(firmware_version_value_inv),
        ]),
        tag(48, "FirmwareDate", &[
            Format("int16u[2]"),
            ValueConv(|v, _| {
                let [y, d] = v.first_words();
                sprintf!("%.4x:%.2x:%.2x", y, &d >> 8, &d & 0xff)
            }),
            ValueConvInv(|v, _| {
                let a = v.split(":");
                cat![hex(&a[0]), " ", hex(cat![a[1], a[2]])]
            }),
        ]),
        tag(52, "TriggerMode", &[
            Format("string[2]"),
            PrintText(&[("M", "Motion Detection"), ("P", "Point and Shoot"), ("T", "Time Lapse")]),
        ]),
        tag(54, "Sequence", &[
            Format("int16u[2]"),
            PrintConv(|v, _| re!(" ").replace(v, " of ")),
            PrintConvInv(|v, _| re!(r"\d+").find_all(v).join(" ")),
        ]),
        tag(58, "EventNumber", &[
            Format("int16u[2]"),
            ValueConv(|v, _| {
                let a = v.words();
                (&a[0] << 16) + &a[1]
            }),
            ValueConvInv(|v, _| cat![v >> 16, " ", v & 0xffff]),
        ]),
        tag(62, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Priority(0),
            Format("int16u[6]"),
            Shift("Time"),
            ValueConv(|v, _| {
                let a = v.words();
                sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", a.reversed())
            }),
            ValueConvInv(|v, _| {
                let a = re!(r"\d+").find_all(v);
                if a.len() < 6 {
                    return Undef;
                }
                list![a[5], a[4], a[3], a[2], a[1], a[0]].join(" ")
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(74, "DayOfWeek", &[Group2("Time"), Format("int16u"), PrintMap(SUNDAY0)]),
        tag(76, "MoonPhase", &[Group2("Time"), Format("int16u"), PrintMap(MOON_PHASE)]),
        tag(78, "AmbientTemperatureFahrenheit", &[
            Format("int16s"),
            PrintConv(|v, _| cat![v, " F"]),
            PrintConvInv(ambient_temperature_fahrenheit_print_inv),
        ]),
        tag(80, "AmbientTemperature", &[
            Format("int16s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(ambient_temperature_fahrenheit_print_inv),
        ]),
        tag(82, "Contrast", &[Format("int16u")]),
        tag(84, "Brightness", &[Format("int16u")]),
        tag(86, "Sharpness", &[Format("int16u")]),
        tag(88, "Saturation", &[Format("int16u")]),
        tag(90, "Flash", &[Format("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(92, "AmbientInfrared", &[Format("int16u")]),
        tag(94, "AmbientLight", &[Format("int16u")]),
        tag(96, "MotionSensitivity", &[Format("int16u")]),
        tag(98, "BatteryVoltage", &[Format("int16u")]),
        tag(100, "BatteryVoltageAvg", &[Format("int16u")]),
        tag(102, "BatteryType", &[Format("int16u")]),
        tag(104, "UserLabel", &[Format("string[22]")]),
        tag(126, "SerialNumber", &[
            Format("unicode[15]"),
            ValueConv(|v, cx| cx.decode_order(v, "UTF16", "II")),
            ValueConvInv(|v, cx| cx.encode_order(v, "UTF16", "II")),
        ]),
    ],
    ..TableDef::binary_rw("Reconyx::HyperFire2")
};

pub static SUNDAY1: Names = &[
    (1, "Sunday"),
    (2, "Monday"),
    (3, "Tuesday"),
    (4, "Wednesday"),
    (5, "Thursday"),
    (6, "Friday"),
    (7, "Saturday"),
];

/// Maker notes for Reconyx HyperFire 4K.
pub static HYPER_FIRE4K: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tag_prefix: Some("Reconyx"),
    tags: &[
        tag(26, "FirmwareVersion", &[
            Format("undef[7]"),
            ValueConv(|v, _| sprintf!("%.2x.%.2x %.4x:%.2x:%.2x Rev.%s", unpack("CCvCCa", v))),
            ValueConvInv(|v, _| {
                let pattern = re!(r"(?i)^([0-9a-f]+)\.([0-9a-f]+) (\d{4}):(\d{2}):(\d{2})\s*Rev\.(\w)");
                let parts = pattern.groups(v);
                if parts.is_empty() {
                    return Undef;
                }
                pack!("CCvCCa", parts.slice(0..=4).map(|n| hex(n)), parts[5])
            }),
        ]),
        tag(33, "UIBFirmwareVersion", &[
            Format("undef[7]"),
            ValueConv(|v, _| sprintf!("%.2x.%.2x %.4x:%.2x:%.2x Rev.%s", unpack("CCvCCa", v))),
            ValueConvInv(|v, _| {
                let pattern = re!(r"(?i)^([0-9a-f]+)\.([0-9a-f]+) (\d{4}):(\d{2}):(\d{2})\s*Rev\.(\w)");
                let parts = pattern.groups(v);
                if parts.is_empty() {
                    return Undef;
                }
                pack!("CCvCCa", parts.slice(0..=4).map(|n| hex(n)), parts[5])
            }),
        ]),
        tag(40, "TriggerMode", &[
            Format("undef[1]"),
            PrintText(&[
                ("C", "CodeLoc Not Entered"),
                ("E", "External Sensor"),
                ("L", "Cell Live View"),
                ("M", "Motion Sensor"),
                ("S", "Cell Status"),
                ("T", "Time Lapse"),
            ]),
        ]),
        tag(41, "Sequence", &[
            Format("int8u[2]"),
            PrintConv(|v, _| re!(" ").replace(v, " of ")),
            PrintConvInv(|v, _| re!(r"\d+").find_all(v).join(" ")),
        ]),
        tag(43, "EventNumber", &[Format("int32u")]),
        tag(47, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Priority(0),
            Format("undef[7]"),
            Shift("Time"),
            ValueConv(|v, _| sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", unpack("C5v", v).reversed())),
            ValueConvInv(|v, _| {
                let a = re!(r"\d+").find_all(v);
                if a.len() < 6 {
                    return Undef;
                }
                pack!("C5v", list![a[5], a[4], a[3], a[2], a[1], a[0]])
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(54, "DayOfWeek", &[Group2("Time"), PrintMap(SUNDAY1)]),
        tag(55, "MoonPhase", &[Group2("Time"), PrintMap(MOON_PHASE)]),
        tag(56, "AmbientTemperatureFahrenheit", &[
            Format("int16s"),
            PrintConv(|v, _| cat![v, " F"]),
            PrintConvInv(ambient_temperature_fahrenheit_print_inv),
        ]),
        tag(58, "AmbientTemperature", &[
            Format("int16s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(ambient_temperature_fahrenheit_print_inv),
        ]),
        tag(60, "Contrast", &[Format("int16u")]),
        tag(62, "Brightness", &[Format("int16u")]),
        tag(64, "Sharpness", &[Format("int16u")]),
        tag(66, "Saturation", &[Format("int16u")]),
        tag(68, "Flash", &[Format("int8u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(69, "AmbientLight", &[Format("int32u")]),
        tag(73, "MotionSensitivity", &[Format("int16u")]),
        tag(75, "BatteryVoltage", &[Format("int16u"), ValueConv(|v, _| v / 1000), ValueConvInv(|v, _| v * 1000)]),
        tag(77, "BatteryVoltageAvg", &[Format("int16u"), ValueConv(|v, _| v / 1000), ValueConvInv(|v, _| v * 1000)]),
        tag(79, "BatteryType", &[
            Format("int16u"),
            PrintMap(&[(1, "NiMH"), (2, "Lithium"), (3, "External"), (4, "SC10 Solar")]),
        ]),
        tag(81, "UserLabel", &[Format("string[51]")]),
        tag(132, "SerialNumber", &[Format("string[15]")]),
        tag(147, "DirectoryNumber", &[Format("int16u")]),
        tag(149, "FileNumber", &[Format("int16u")]),
    ],
    ..TableDef::binary_rw("Reconyx::HyperFire4K")
};

/// Maker notes for Reconyx MicroFire cameras (no samples for testing)
pub static MICRO_FIRE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tag_prefix: Some("Reconyx"),
    tags: &[
        tag(16, "FileNumber", &[Format("int16u")]),
        tag(18, "DirectoryNumber", &[Format("int16u")]),
        tag(20, "DirectoryCreateDate", &[
            Group2("Time"),
            Format("int16u[2]"),
            Shift("Time"),
            ValueConv(|v, _| {
                let a = v.split(" ");
                sprintf!(
                    "%.4d:%.2d:%.2d %.2d:%.2d:%.2d",
                    (&a[0] >> 9) + 1980,
                    &a[0] >> 5 & 0x0f,
                    &a[0] & 0x1f,
                    &a[1] >> 11 & 0x1f,
                    &a[1] >> 5 & 0x3f,
                    (&a[1] & 0x1f) * 2,
                )
            }),
            ValueConvInv(|v, _| {
                let a = re!(r"\d+").find_all(v);
                sprintf!("%d %d", (&a[0] - 1980) << 9 | &a[1] << 5 | &a[2], &a[3] << 11 | &a[4] << 5 | int(&a[5] / 2))
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(24, "SDCardID", &[
            Format("int16u[8]"),
            PrintConv(|v, _| v.split(" ").map(|t| sprintf!("%.4x", t)).join("-")),
        ]),
        tag(42, "FirmwareVersion", &[
            Format("int16u[3]"),
            ValueConv(firmware_version_value),
            ValueConvInv(firmware_version_value_inv),
        ]),
        tag(48, "FirmwareDate", &[
            Format("int16u[2]"),
            ValueConv(|v, _| {
                let [y, d] = v.first_words();
                sprintf!("%.4x:%.2x:%.2x", y, &d >> 8, &d & 0xff)
            }),
            ValueConvInv(|v, _| {
                let a = v.split(":");
                cat![hex(&a[0]), " ", hex(cat![a[1], a[2]])]
            }),
        ]),
        tag(52, "BluetoothFirmwareVersion", &[
            Format("int16u[3]"),
            ValueConv(firmware_version_value),
            ValueConvInv(firmware_version_value_inv),
        ]),
        tag(58, "BluetoothFirmwareDate", &[
            Format("int16u"),
            ValueConv(|v, _| sprintf!("%.4d:%.2d:%.2d", (v >> 9) + 1980, v >> 5 & 0x0f, v & 0x1f)),
            ValueConvInv(|v, _| {
                let a = re!(r"\d+").find_all(v);
                (&a[0] - 1980) << 9 | &a[1] << 5 | &a[2]
            }),
        ]),
        tag(60, "WifiFirmwareVersion", &[
            Format("int16u[3]"),
            ValueConv(firmware_version_value),
            ValueConvInv(firmware_version_value_inv),
        ]),
        tag(66, "WifiFirmwareDate", &[
            Format("int16u"),
            ValueConv(|v, _| sprintf!("%.4d:%.2d:%.2d", (v >> 9) + 1980, v >> 5 & 0x0f, v & 0x1f)),
            ValueConvInv(|v, _| {
                let a = re!(r"\d+").find_all(v);
                (&a[0] - 1980) << 9 | &a[1] << 5 | &a[2]
            }),
        ]),
        tag(68, "TriggerMode", &[
            Format("string[2]"),
            PrintText(&[
                ("C", "CodeLoc Not Entered"),
                ("E", "External Sensor"),
                ("M", "Motion Sensor"),
                ("T", "Time Lapse"),
            ]),
        ]),
        tag(70, "Sequence", &[
            Format("int16u[2]"),
            PrintConv(|v, _| re!(" ").replace(v, " of ")),
            PrintConvInv(|v, _| re!(r"\d+").find_all(v).join(" ")),
        ]),
        tag(74, "EventNumber", &[
            Format("int16u[2]"),
            ValueConv(|v, _| {
                let a = v.words();
                (&a[0] << 16) + &a[1]
            }),
            ValueConvInv(|v, _| cat![v >> 16, " ", v & 0xffff]),
        ]),
        tag(78, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Priority(0),
            Format("int16u[6]"),
            Shift("Time"),
            ValueConv(|v, _| {
                let a = v.words();
                sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", list![a[5], a[3], a[4], a[2], a[1], a[0]])
            }),
            ValueConvInv(|v, _| {
                let a = re!(r"\d+").find_all(v);
                if a.len() < 6 {
                    return Undef;
                }
                list![a[5], a[4], a[3], a[1], a[2], a[0]].join(" ")
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(90, "DayOfWeek", &[Group2("Time"), Format("int16u"), PrintMap(SUNDAY1)]),
        tag(92, "MoonPhase", &[Group2("Time"), Format("int16u"), PrintMap(MOON_PHASE)]),
        tag(94, "AmbientTemperatureFahrenheit", &[
            Format("int16s"),
            PrintConv(|v, _| cat![v, " F"]),
            PrintConvInv(ambient_temperature_fahrenheit_print_inv),
        ]),
        tag(96, "AmbientTemperature", &[
            Format("int16s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(ambient_temperature_fahrenheit_print_inv),
        ]),
        tag(98, "Contrast", &[Format("int16u")]),
        tag(100, "Brightness", &[Format("int16u")]),
        tag(102, "Sharpness", &[Format("int16u")]),
        tag(104, "Saturation", &[Format("int16u")]),
        tag(106, "Flash", &[Format("int8u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(108, "AmbientInfrared", &[Format("int16u")]),
        tag(110, "AmbientLight", &[Format("int16u")]),
        tag(112, "MotionSensitivity", &[Format("int16u")]),
        tag(114, "BatteryVoltage", &[Format("int16u"), ValueConv(|v, _| v / 1000), ValueConvInv(|v, _| v * 1000)]),
        tag(116, "BatteryType", &[
            Format("int16u"),
            PrintMap(&[(0, "Lithium"), (1, "NiMH"), (2, "Alkaline"), (3, "Lead Acid")]),
        ]),
        tag(118, "UserLabel", &[Format("string[22]")]),
        tag(140, "SerialNumber", &[
            Format("unicode[15]"),
            ValueConv(|v, cx| cx.decode_order(v, "UTF16", "II")),
            ValueConvInv(|v, cx| cx.encode_order(v, "UTF16", "II")),
        ]),
    ],
    ..TableDef::binary_rw("Reconyx::MicroFire")
};

/// Maker notes for Reconyx UltraFire cameras.
pub static ULTRA_FIRE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tag_prefix: Some("Reconyx"),
    tags: &[
        tag(24, "FirmwareVersion", &[
            Format("undef[7]"),
            ValueConv(|v, _| sprintf!("%.2x.%.2x %.4x:%.2x:%.2x Rev.%s", unpack("CCvCCa", v))),
            ValueConvInv(|v, _| {
                let pattern = re!(r"(?i)^([0-9a-f]+)\.([0-9a-f]+) (\d{4}):(\d{2}):(\d{2})\s*Rev\.(\w)");
                let parts = pattern.groups(v);
                if parts.is_empty() {
                    return Undef;
                }
                pack!("CCvCCa", parts.slice(0..=4).map(|n| hex(n)), parts[5])
            }),
        ]),
        tag(31, "Micro1Version", &[
            Format("undef[7]"),
            ValueConv(|v, _| sprintf!("%.2x.%.2x %.4x:%.2x:%.2x Rev.%s", unpack("CCvCCa", v))),
            ValueConvInv(|v, _| {
                let pattern = re!(r"(?i)^([0-9a-f]+)\.([0-9a-f]+) (\d{4}):(\d{2}):(\d{2})\s*Rev\.(\w)");
                let parts = pattern.groups(v);
                if parts.is_empty() {
                    return Undef;
                }
                pack!("CCvCCa", parts.slice(0..=4).map(|n| hex(n)), parts[5])
            }),
        ]),
        tag(38, "BootLoaderVersion", &[
            Format("undef[7]"),
            ValueConv(|v, _| sprintf!("%.2x.%.2x %.4x:%.2x:%.2x Rev.%s", unpack("CCvCCa", v))),
            ValueConvInv(|v, _| {
                let pattern = re!(r"(?i)^([0-9a-f]+)\.([0-9a-f]+) (\d{4}):(\d{2}):(\d{2})\s*Rev\.(\w)");
                let parts = pattern.groups(v);
                if parts.is_empty() {
                    return Undef;
                }
                pack!("CCvCCa", parts.slice(0..=4).map(|n| hex(n)), parts[5])
            }),
        ]),
        tag(45, "Micro2Version", &[
            Format("undef[7]"),
            ValueConv(|v, _| sprintf!("%.2x.%.2x %.4x:%.2x:%.2x Rev.%s", unpack("CCvCCa", v))),
            ValueConvInv(|v, _| {
                let pattern = re!(r"(?i)^([0-9a-f]+)\.([0-9a-f]+) (\d{4}):(\d{2}):(\d{2})\s*Rev\.(\w)");
                let parts = pattern.groups(v);
                if parts.is_empty() {
                    return Undef;
                }
                pack!("CCvCCa", parts.slice(0..=4).map(|n| hex(n)), parts[5])
            }),
        ]),
        tag(52, "TriggerMode", &[
            Format("undef[1]"),
            PrintText(&[("M", "Motion Detection"), ("P", "Point and Shoot"), ("T", "Time Lapse")]),
        ]),
        tag(53, "Sequence", &[
            Format("int8u[2]"),
            PrintConv(|v, _| re!(" ").replace(v, " of ")),
            PrintConvInv(|v, _| re!(r"\d+").find_all(v).join(" ")),
        ]),
        tag(55, "EventNumber", &[Format("int32u")]),
        tag(59, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Priority(0),
            Format("int8u[7]"),
            Shift("Time"),
            ValueConv(|v, _| sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", unpack("C5v", v).reversed())),
            ValueConvInv(|v, _| {
                let a = re!(r"\d+").find_all(v);
                if a.len() < 6 {
                    return Undef;
                }
                pack!("C5v", list![a[5], a[4], a[3], a[2], a[1], a[0]])
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(66, "DayOfWeek", &[Group2("Time"), PrintMap(SUNDAY0)]),
        tag(67, "MoonPhase", &[Group2("Time"), PrintMap(MOON_PHASE)]),
        tag(68, "AmbientTemperatureFahrenheit", &[
            Format("int16s"),
            PrintConv(|v, _| cat![v, " F"]),
            PrintConvInv(ambient_temperature_fahrenheit_print_inv),
        ]),
        tag(70, "AmbientTemperature", &[
            Format("int16s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(ambient_temperature_fahrenheit_print_inv),
        ]),
        tag(72, "Illumination", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(73, "BatteryVoltage", &[
            Format("int16u"),
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| cat![v, " V"]),
            PrintConvInv(|v, _| re!(" ?V$").replace(v, "")),
        ]),
        tag(75, "SerialNumber", &[Format("string[15]")]),
        tag(90, "UserLabel", &[Format("string[21]")]),
    ],
    ..TableDef::binary_rw("Reconyx::UltraFire")
};

fn ambient_temperature_fahrenheit_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if let Some(c) = re!(r"(-?\d+)").captures(v) { c[1].clone() } else { v.clone() }
}

fn firmware_version_value(v: &Value, _: &mut Cx<'_>) -> Value {
    let a = v.words();
    sprintf!("%d.%d%c", a)
}

fn firmware_version_value_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if let Some(c) = re!(r"(\d+)\.(\d+)([a-zA-Z])").captures(v) {
        cat![c[1], " ", c[2], " ", c[3].ord()]
    } else {
        Undef
    }
}
