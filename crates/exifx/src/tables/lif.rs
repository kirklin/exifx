// SPDX-License-Identifier: GPL-3.0-or-later
//! Read LIF (Leica Image File) files.

use super::Cx;
use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::formats::xmp::process_xmp;
use crate::value::*;

pub static MAIN: TableDef = TableDef {
    groups: ["XML", "XML", "Image"],
    process: Some(process_xmp),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[key("TimeStampList", "", &[Group2("Time"), ValueConv(date_times)])],
    ..TableDef::new("LIF::Main")
};

/// The dates and times are hex numbers: the 0.1 microseconds since January 1, 1601.
fn date_times(v: &Value, _: &mut Cx<'_>) -> Value {
    let seconds = |time: &Value| {
        if re!("(?i)[^0-9a-f]").is_match(time) {
            return Value::from("0000:00:00 00:00:00");
        }
        let split = time.len().saturating_sub(8) as i64;
        let high = if split > 0 { hex(time.substr(0, split)) } else { 0.into() };
        (high * 4_294_967_296 + hex(time.substr_from(split))) * 1e-7
    };
    v.words().map(|time| unix_time(seconds(time) - 134_774 * 24 * 3600, false)).into()
}
