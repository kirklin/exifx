// SPDX-License-Identifier: GPL-3.0-or-later
//! Read TNEF meta information.

use super::{microsoft, print_date};
use super::def::{key, tag, Data, Names, TableDef};
use super::def::Attr::*;
use crate::engine::charset::charset_name;
use crate::formats::tnef::{decompress_rtf, process_props};
use crate::value::*;

/// Byte count for non-integer fixed-size formats.
pub static FMT_SIZE: &[(&str, i64)] = &[("GUID", 16), ("double", 8), ("float", 4), ("null", 0)];

/// TNEF property types.
pub static PROP_TYPE: Names = &[
    (1, "null"),
    (2, "int16s"),
    (3, "int32s"),
    (4, "float"),
    (5, "double"),
    (6, "int64s"),
    (7, "double"),
    (10, "int32s"),
    (11, "int16s"),
    (13, "undef"),
    (20, "int64s"),
    (30, "string"),
    (31, "Unicode"),
    (64, "int64u"),
    (72, "GUID"),
    (258, "undef"),
];

pub static ATTACH_INFO: TableDef = TableDef {
    groups: ["File", "File", "Other"],
    process: Some(process_props),
    tag_prefix: Some("Attach"),
    tags: &[
        tag(0x0e20, "AttachSize", &[]),
        tag(0x0e21, "AttachNum", &[]),
        tag(0x0ff8, "MappingSignature", &[Unknown]),
        tag(0x3001, "AttachFileName", &[]),
        tag(0x3701, "AttachBinary", &[]),
        tag(0x3703, "AttachFileExtension", &[]),
        tag(0x3705, "AttachMethod", &[PrintMap(&[
            (0, "Attachment Created"),
            (1, "AttachData"),
            (2, "AttachLongPathName (recipients with access)"),
            (4, "AttachLongPathName"),
            (5, "Embedded Message"),
            (6, "AttachBinary (object)"),
            (7, "AttachLongPathName (using AttachmentProviderType)"),
        ])]),
        tag(0x3707, "AttachLongFileName", &[]),
        tag(0x3708, "AttachPathName", &[]),
        tag(0x370d, "AttachLongPathName", &[]),
        tag(0x370e, "AttachMIMEType", &[]),
        tag(0x7ffb, "ExceptionStartTime", &[
            Group2("Time"),
            Unknown,
            Format("date"),
            PrintConv(print_date),
        ]),
        tag(0x7ffc, "ExceptionEndTime", &[
            Group2("Time"),
            Unknown,
            Format("date"),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("TNEF::AttachInfo")
};

pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Other"],
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0x8000, "From", &[]),
        tag(0x18004, "Subject", &[]),
        tag(0x18009, "MessageID", &[]),
        tag(0x18010, "AttachTitle", &[]),
        tag(0x2800c, "MessageBody", &[]),
        tag(0x30006, "StartDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x30007, "EndDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x38005, "SentDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x38006, "ReceivedDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x38012, "AttachCreateDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x38013, "AttachModifyDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x38020, "MessageModifyDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x40009, "ResponseRequested", &[]),
        tag(0x4800d, "Priority", &[Format("int16u"), PrintMap(&[(0, "Low"), (1, "Normal"), (2, "High")])]),
        tag(0x50008, "OwnerAppointmentID", &[]),
        tag(0x60000, "Owner", &[]),
        tag(0x60001, "SentFor", &[]),
        tag(0x60002, "Delegate", &[]),
        tag(0x68007, "MessageStatus", &[]),
        tag(0x6800f, "AttachData", &[Binary]),
        tag(0x68011, "AttachMetaFile", &[Binary]),
        tag(0x69001, "AttachTransportFilename", &[]),
        tag(0x69002, "AttachRenderingData", &[Binary]),
        tag(0x69003, "MessageProps", &[SubTable(&MSG_PROPS)]),
        tag(0x69004, "RecipientTable", &[]),
        tag(0x69005, "AttachInfo", &[SubTable(&ATTACH_INFO)]),
        tag(0x69007, "CodePage", &[
            Format("int32u"),
            RawConv(|v, cx| {
                let v = re!(" .*").replace(v, "");
                cx.set("Charset", charset_name(cat!["cp", v].to_str()));
                v
            }),
            PrintMap(microsoft::CODE_PAGE),
        ]),
        tag(0x70600, "OriginalMessageClass", &[]),
        tag(0x78008, "MessageClass", &[]),
        tag(0x89006, "TNEFVersion", &[
            Format("int8u"),
            ValueConv(|v, _| v.words().reversed().join(" ")),
            PrintConv(|v, _| v.tr(" ", ".", "")),
        ]),
    ],
    ..TableDef::new("TNEF::Main")
};

pub static MSG_PROPS: TableDef = TableDef {
    groups: ["File", "File", "Other"],
    process: Some(process_props),
    tag_prefix: Some("MsgProps"),
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0x0002, "AlternateRecipientAllowed", &[]),
        tag(0x0039, "ClientSubmitTime", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x0040, "ReceivedByName", &[]),
        tag(0x0044, "ReceivedRepresentingName", &[]),
        tag(0x004d, "OriginalAuthorName", &[Group2("Author")]),
        tag(0x0055, "OriginalDeliveryTime", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x0070, "Subject", &[]),
        tag(0x0075, "ReceivedByAddressType", &[]),
        tag(0x0076, "ReceivedByEmailAddress", &[]),
        tag(0x0077, "ReceivedRepresentingAddressType", &[]),
        tag(0x0078, "ReceivedRepresentingEmailAddress", &[]),
        tag(0x007f, "CorrelationKey", &[RawConv(|v, _| v.target())]),
        tag(0x0c1a, "SenderName", &[]),
        tag(0x0c1d, "SenderSearchKey", &[RawConv(|v, _| if v.is_ref() { v.target() } else { v.clone() })]),
        tag(0x0e06, "MessageDeliveryTime", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x0e1d, "NormalizedSubject", &[]),
        tag(0x0e28, "PrimarySendAccount", &[]),
        tag(0x0e29, "NextSendAccount", &[]),
        tag(0x0f02, "DeliveryOrRenewTime", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x1000, "MessageBodyText", &[Binary]),
        tag(0x1007, "SyncBodyCount", &[]),
        tag(0x1008, "SyncBodyData", &[]),
        tag(0x1009, "MessageBodyRTF", &[
            RawConv(|v, _| v.target()),
            ValueConv(|v, cx| {
                let dat = Value::from(decompress_rtf(cx, &v.to_str()));
                binary(dat)
            }),
        ]),
        tag(0x1013, "MessageBodyHTML", &[Binary]),
        tag(0x1035, "InternetMessageID", &[]),
        tag(0x10f4, "Hidden", &[]),
        tag(0x10f6, "ReadOnly", &[]),
        tag(0x3007, "CreateDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x3008, "ModifyDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        tag(0x3fde, "InternetCodePage", &[]),
        tag(0x3ff1, "LocalUserID", &[]),
        tag(0x3ff8, "CreatorName", &[Group2("Author")]),
        tag(0x3ffa, "LastModifierName", &[]),
        tag(0x3ffd, "MessageCodePage", &[]),
        tag(0x4076, "SpamConfidenceLevel", &[]),
        key("00020329_Author", "Author", &[Group2("Author")]),
        key("00020329_LastAuthor", "LastAuthor", &[Group2("Author")]),
        key("00062004_0000801A", "HomeAddress", &[]),
        key("00062004_000080DA", "HomeAddressCountryCode", &[]),
        key("00062008_00008554", "AppVersion", &[]),
    ],
    ..TableDef::new("TNEF::MsgProps")
};
