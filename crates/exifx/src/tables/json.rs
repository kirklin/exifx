// SPDX-License-Identifier: GPL-3.0-or-later
//! Read JSON files.

use super::plist;
use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::formats::json::process_json;
use crate::formats::xmp::base64_data;

pub static MAIN: TableDef = TableDef {
    groups: ["JSON", "JSON", "Other"],
    process: Some(process_json),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("ON1_SettingsData", "", &[SubTable(&plist::MAIN), RawConv(|v, _| base64_data(v))]),
        key("ON1_SettingsMetadataCreated", "", &[Group2("Time")]),
        key("ON1_SettingsMetadataModified", "", &[Group2("Time")]),
        key("ON1_SettingsMetadataName", "", &[]),
        key("ON1_SettingsMetadataPluginID", "", &[]),
        key("ON1_SettingsMetadataTimestamp", "", &[Group2("Time")]),
        key("ON1_SettingsMetadataUsage", "", &[]),
        key("ON1_SettingsMetadataVisibleToUser", "", &[]),
        key(
            "adjustmentsSettingsStatisticsLightMap",
            "AdjustmentsSettingsStatisticsLightMap",
            &[ValueConv(|v, _| base64_data(v))],
        ),
    ],
    ..TableDef::new("JSON::Main")
};
