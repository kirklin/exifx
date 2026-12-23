// SPDX-License-Identifier: GPL-3.0-or-later
//! Read information from ISO 9660 disk images.

use super::{print_date, print_file_size, Cx};
use super::def::{key, tag, Names, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// Lookup for volume descriptor types.
pub static VOLUME_DESCRIPTOR_TYPE: Names = &[
    (0, "Boot Record"),
    (1, "Primary Volume"),
    (2, "Supplementary Volume"),
    (3, "Volume Partition"),
    (255, "Terminator"),
];

pub static BOOT_RECORD: TableDef = TableDef {
    groups: ["", "", "Other"],
    tags: &[
        tag(7, "BootSystem", &[Format("string[32]"), ValueConv(|v, _| re!(" +$").replace(v, ""))]),
        tag(39, "BootIdentifier", &[Format("string[32]"), RawConv(text)]),
    ],
    ..TableDef::binary("ISO::BootRecord")
};

/// ISO Composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Other"],
    tags: &[key("VolumeSize", "", &[
        Require(&[(0, "ISO:VolumeBlockCount"), (1, "ISO:VolumeBlockSize")]),
        ValueConv(|_, cx| &cx.val[0] * &cx.val[1]),
        PrintConv(print_file_size),
    ])],
    ..TableDef::new("ISO::Composite")
};

/// ISO tags.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Other"],
    tags: &[
        tag(0x0000, "BootRecord", &[SubTable(&BOOT_RECORD)]),
        tag(0x0001, "PrimaryVolume", &[SubTable(&PRIMARY_VOLUME)]),
    ],
    ..TableDef::new("ISO::Main")
};

pub static PRIMARY_VOLUME: TableDef = TableDef {
    groups: ["", "", "Other"],
    tags: &[
        tag(8, "System", &[Format("string[32]"), RawConv(text)]),
        tag(40, "VolumeName", &[Format("string[32]"), RawConv(text)]),
        tag(80, "VolumeBlockCount", &[Format("int32u")]),
        tag(120, "VolumeSetDiskCount", &[Unknown, Format("int16u")]),
        tag(124, "VolumeSetDiskNumber", &[Unknown, Format("int16u")]),
        tag(128, "VolumeBlockSize", &[Format("int16u")]),
        tag(132, "PathTableSize", &[Unknown, Format("int32u")]),
        tag(140, "PathTableLocation", &[Unknown, Format("int32u")]),
        tag(174, "RootDirectoryCreateDate", &[
            Group2("Time"),
            Format("undef[7]"),
            ValueConv(|v, _| {
                let mut a = unpack("C6c", v);
                a[0] = &a[0] + 1900;
                a[6] = time_zone(&a[6] * 15);
                sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d%s", a)
            }),
            PrintConv(print_date),
        ]),
        tag(190, "VolumeSetName", &[Format("string[128]"), RawConv(text)]),
        tag(318, "Publisher", &[Format("string[128]"), RawConv(text)]),
        tag(446, "DataPreparer", &[Format("string[128]"), RawConv(text)]),
        tag(574, "Software", &[Format("string[128]"), RawConv(text)]),
        tag(702, "CopyrightFileName", &[Format("string[38]"), RawConv(text)]),
        tag(740, "AbstractFileName", &[Format("string[36]"), RawConv(text)]),
        tag(776, "BibligraphicFileName", &[Format("string[37]"), RawConv(text)]),
        tag(813, "VolumeCreateDate", &[
            Group2("Time"),
            Format("undef[17]"),
            ValueConv(date_time),
            PrintConv(print_date),
        ]),
        tag(830, "VolumeModifyDate", &[
            Group2("Time"),
            Format("undef[17]"),
            ValueConv(date_time),
            PrintConv(print_date),
        ]),
        tag(847, "VolumeExpirationDate", &[
            Group2("Time"),
            Format("undef[17]"),
            ValueConv(date_time),
            PrintConv(print_date),
        ]),
        tag(864, "VolumeEffectiveDate", &[
            Group2("Time"),
            Format("undef[17]"),
            ValueConv(date_time),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::binary("ISO::PrimaryVolume")
};

/// A text without the spaces at its end.
fn text(v: &Value, _: &mut Cx<'_>) -> Value {
    let text = re!(" +$").replace(v, "");
    when(text.len() > 0, text)
}

/// The digits of a date and time, and a byte with the time zone.
fn date_time(v: &Value, _: &mut Cx<'_>) -> Value {
    if !re!(r"[^0\x00 ]").is_match(v) {
        return Undef; // it is empty
    }
    let digits = re!(r"(?s)(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(.)");
    let Some(c) = digits.captures(v) else { return v.clone() };
    cat![digits.replace(v, "$1:$2:$3 $4:$5:$6.$7"), time_zone(unpack1("c", &c[8]) * 15)]
}
