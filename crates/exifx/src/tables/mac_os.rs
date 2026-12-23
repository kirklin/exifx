// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write MacOS system tags.

use super::{print_date, rsrc, Cx};
use super::def::{key, tag, Data, Names, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::mac_os::{md_item_local_time, process_attr};
use crate::value::*;
use crate::write::dummy_write;

pub static DEL_XATTR: TextNames = &[
    ("XAttrMDItemWhereFroms", "com.apple.metadata:kMDItemWhereFroms"),
    ("XAttrQuarantine", "com.apple.quarantine"),
];

/// "mdls" tags.
pub static MD_ITEM: TableDef = TableDef {
    groups: ["File", "MacOS", "Other"],
    write: Some(dummy_write),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("MDItemAccountHandles", "", &[]),
        key("MDItemAccountIdentifier", "", &[]),
        key("MDItemAcquisitionMake", "", &[Group2("Camera")]),
        key("MDItemAcquisitionModel", "", &[Group2("Camera")]),
        key("MDItemAltitude", "", &[Group2("Location")]),
        key("MDItemAperture", "", &[Group2("Camera")]),
        key("MDItemAudioBitRate", "", &[Group2("Audio")]),
        key("MDItemAudioChannelCount", "", &[Group2("Audio")]),
        key("MDItemAuthorEmailAddresses", "", &[]),
        key("MDItemAuthors", "", &[Group2("Author")]),
        key("MDItemBitsPerSample", "", &[Group2("Image")]),
        key("MDItemBundleIdentifier", "", &[]),
        key("MDItemCity", "", &[Group2("Location")]),
        key("MDItemCodecs", "", &[]),
        key("MDItemColorSpace", "", &[Group2("Image")]),
        key("MDItemComment", "", &[]),
        key("MDItemContentCreationDate", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemContentCreationDateRanking", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemContentCreationDate_Ranking", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemContentModificationDate", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemContentType", "", &[]),
        key("MDItemContentTypeTree", "", &[]),
        key("MDItemContributors", "", &[]),
        key("MDItemCopyright", "", &[Group2("Author")]),
        key("MDItemCountry", "", &[Group2("Location")]),
        key("MDItemCreator", "", &[Group2("Document")]),
        key("MDItemDateAdded", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemDateAdded_Ranking", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemDescription", "", &[]),
        key("MDItemDisplayName", "", &[]),
        key("MDItemDownloadedDate", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemDurationSeconds", "", &[PrintConv(|v, _| duration(v))]),
        key("MDItemEXIFGPSVersion", "", &[Description("MD Item EXIF GPS Version"), Group2("Location")]),
        key("MDItemEXIFVersion", "", &[]),
        key("MDItemEmailConversationID", "", &[]),
        key("MDItemEncodingApplications", "", &[]),
        key("MDItemExposureMode", "", &[Group2("Camera")]),
        key("MDItemExposureProgram", "", &[Group2("Camera")]),
        key("MDItemExposureTimeSeconds", "", &[Group2("Camera")]),
        key("MDItemFNumber", "", &[Group2("Camera")]),
        key("MDItemFSContentChangeDate", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemFSCreationDate", "", &[
            Group2("Time"),
            Protected(1),
            IsWritable,
            Shift("Time"),
            WritePseudo,
            DelCheck(|_, _| "Can't delete".into()),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            ValueConvInv(|v, _| v.clone()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("MDItemFSCreatorCode", "", &[Group2("Author")]),
        key("MDItemFSFinderFlags", "", &[]),
        key("MDItemFSHasCustomIcon", "", &[]),
        key("MDItemFSInvisible", "", &[]),
        key("MDItemFSIsExtensionHidden", "", &[]),
        key("MDItemFSIsStationery", "", &[]),
        key("MDItemFSLabel", "", &[
            Protected(1),
            IsWritable,
            WritePseudo,
            WriteCheck(|v, _| unless(re!("^[0-7]$").is_match(v), "Not an integer in the range 0-7")),
            PrintMap(&[
                (0, "0 (none)"),
                (1, "1 (Gray)"),
                (2, "2 (Green)"),
                (3, "3 (Purple)"),
                (4, "4 (Blue)"),
                (5, "5 (Yellow)"),
                (6, "6 (Red)"),
                (7, "7 (Orange)"),
            ]),
        ]),
        key("MDItemFSName", "", &[]),
        key("MDItemFSNodeCount", "", &[]),
        key("MDItemFSOwnerGroupID", "", &[]),
        key("MDItemFSOwnerUserID", "", &[]),
        key("MDItemFSSize", "", &[]),
        key("MDItemFSTypeCode", "", &[]),
        key("MDItemFinderComment", "", &[Protected(1), IsWritable, WritePseudo]),
        key("MDItemFlashOnOff", "", &[Group2("Camera")]),
        key("MDItemFocalLength", "", &[Group2("Camera")]),
        key("MDItemGPSDateStamp", "", &[Group2("Time")]),
        key("MDItemGPSStatus", "", &[Group2("Location")]),
        key("MDItemGPSTrack", "", &[Group2("Location")]),
        key("MDItemHasAlphaChannel", "", &[Group2("Image")]),
        key("MDItemISOSpeed", "", &[Group2("Camera")]),
        key("MDItemIdentifier", "", &[]),
        key("MDItemImageDirection", "", &[Group2("Location")]),
        key("MDItemInterestingDateRanking", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemInterestingDate_Ranking", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemIsApplicationManaged", "", &[]),
        key("MDItemIsExistingThread", "", &[]),
        key("MDItemIsLikelyJunk", "", &[]),
        key("MDItemKeywords", "", &[]),
        key("MDItemKind", "", &[]),
        key("MDItemLastUsedDate", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemLastUsedDate_Ranking", "", &[]),
        key("MDItemLatitude", "", &[Group2("Location")]),
        key("MDItemLensModel", "", &[]),
        key("MDItemLogicalSize", "", &[]),
        key("MDItemLongitude", "", &[Group2("Location")]),
        key("MDItemMailDateReceived_Ranking", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemMailboxes", "", &[]),
        key("MDItemMediaTypes", "", &[]),
        key("MDItemNumberOfPages", "", &[]),
        key("MDItemOrientation", "", &[Group2("Image")]),
        key("MDItemOriginApplicationIdentifier", "", &[]),
        key("MDItemOriginMessageID", "", &[]),
        key("MDItemOriginSenderDisplayName", "", &[]),
        key("MDItemOriginSenderHandle", "", &[]),
        key("MDItemOriginSubject", "", &[]),
        key("MDItemPageHeight", "", &[Group2("Image")]),
        key("MDItemPageWidth", "", &[Group2("Image")]),
        key("MDItemPhysicalSize", "", &[Group2("Image")]),
        key("MDItemPixelCount", "", &[Group2("Image")]),
        key("MDItemPixelHeight", "", &[Group2("Image")]),
        key("MDItemPixelWidth", "", &[Group2("Image")]),
        key("MDItemPrimaryRecipientEmailAddresses", "", &[]),
        key("MDItemProfileName", "", &[Group2("Image")]),
        key("MDItemRecipients", "", &[]),
        key("MDItemRedEyeOnOff", "", &[Group2("Camera")]),
        key("MDItemResolutionHeightDPI", "", &[Group2("Image")]),
        key("MDItemResolutionWidthDPI", "", &[Group2("Image")]),
        key("MDItemSecurityMethod", "", &[]),
        key("MDItemSpeed", "", &[Group2("Location")]),
        key("MDItemStateOrProvince", "", &[Group2("Location")]),
        key("MDItemStreamable", "", &[]),
        key("MDItemSubject", "", &[]),
        key("MDItemTimestamp", "", &[Group2("Time")]),
        key("MDItemTitle", "", &[]),
        key("MDItemTotalBitRate", "", &[]),
        key("MDItemUseCount", "", &[]),
        key("MDItemUsedDates", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemUserDownloadedDate", "", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("MDItemUserDownloadedUserHandle", "", &[]),
        key("MDItemUserSharedReceivedDate", "", &[]),
        key("MDItemUserSharedReceivedRecipient", "", &[]),
        key("MDItemUserSharedReceivedRecipientHandle", "", &[]),
        key("MDItemUserSharedReceivedSender", "", &[]),
        key("MDItemUserSharedReceivedSenderHandle", "", &[]),
        key("MDItemUserSharedReceivedTransport", "", &[]),
        key("MDItemUserTags", "", &[Protected(1), IsList, IsWritable, WritePseudo]),
        key("MDItemVersion", "", &[]),
        key("MDItemVideoBitRate", "", &[Group2("Video")]),
        key("MDItemWhereFroms", "", &[]),
        key("MDItemWhiteBalance", "", &[Group2("Image")]),
        key("com_apple_mail_dateReceived", "AppleMailDateReceived", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("com_apple_mail_dateSent", "AppleMailDateSent", &[
            Group2("Time"),
            ValueConv(|v, _| md_item_local_time(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("com_apple_mail_flagged", "AppleMailFlagged", &[]),
        key("com_apple_mail_isRemoteAttachment", "AppleMailIsRemoteAttachment", &[]),
        key("com_apple_mail_messageID", "AppleMailMessageID", &[]),
        key("com_apple_mail_priority", "AppleMailPriority", &[]),
        key("com_apple_mail_read", "AppleMailRead", &[]),
        key("com_apple_mail_repliedTo", "AppleMailRepliedTo", &[]),
    ],
    ..TableDef::new("MacOS::MDItem")
};

/// Information decoded from Mac OS sidecar files.
pub static MAIN: TableDef = TableDef {
    groups: ["File", "MacOS", ""],
    tags: &[
        tag(0x0002, "RSRC", &[SubTable(&rsrc::MAIN)]),
        tag(0x0009, "ATTR", &[SubDirectory(&SubDir { process: Some(process_attr), ..SubDir::of(&XATTR) })]),
    ],
    ..TableDef::new("MacOS::Main")
};

/// "xattr" tags.
pub static XATTR: TableDef = TableDef {
    groups: ["File", "MacOS", "Other"],
    write: Some(dummy_write),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("com.apple.FinderInfo", "XAttrFinderInfo", &[
            ConvertBinary,
            ValueConv(|v, _| {
                let info = unpack("a4a4n3x10nx2N", v.target());
                info.map_some(&[0, 1], |code| cat!["'", code.tr("\0", "", "d"), "'"]).join(" ")
            }),
            PrintConv(finder_info),
        ]),
        key("com.apple.ResourceFork", "XAttrResourceFork", &[Binary]),
        key("com.apple.lastuseddate#PS", "XAttrLastUsedDate", &[
            Group2("Time"),
            RawConv(|v, _| unix_time(unpack1("V", v.target()), false)),
            PrintConv(print_date),
        ]),
        key("com.apple.metadata:com_apple_mail_dateReceived", "XAttrAppleMailDateReceived", &[Group2("Time")]),
        key("com.apple.metadata:com_apple_mail_dateSent", "XAttrAppleMailDateSent", &[Group2("Time")]),
        key("com.apple.metadata:com_apple_mail_isRemoteAttachment", "XAttrAppleMailIsRemoteAttachment", &[]),
        key("com.apple.metadata:kMDItemDownloadedDate", "XAttrMDItemDownloadedDate", &[Group2("Time")]),
        key("com.apple.metadata:kMDItemFinderComment", "XAttrMDItemFinderComment", &[]),
        key("com.apple.metadata:kMDItemWhereFroms", "XAttrMDItemWhereFroms", &[
            Protected(1),
            IsWritable,
            WritePseudo,
            WriteCheck(|_, _| "May only delete this tag".into()),
        ]),
        key("com.apple.metadata:kMDLabel", "XAttrMDLabel", &[Binary]),
        key("com.apple.quarantine", "XAttrQuarantine", &[
            Protected(1),
            IsWritable,
            WritePseudo,
            WriteCheck(|_, _| "May only delete this tag".into()),
            PrintConv(|v, _| {
                let mut a = v.split(";");
                a[0] = cat!["Flags=", a[0]];
                a[1] = cat!["set at ", unix_time(hex(&a[1]), false)];
                a[2] = cat!["by ", a[2]];
                a.join(" ")
            }),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::new("MacOS::XAttr")
};

/// "Type='JPEG' Creator='8BIM' Flags=Inited Label=0 Pos=(0,0)"
fn finder_info(v: &Value, _: &mut Cx<'_>) -> Value {
    // (the other bits that have names aren't used)
    const FLAGS: Names = &[
        (0, "OnDesk"),
        (6, "Shared"),
        (7, "HasNoInits"),
        (8, "Inited"),
        (10, "CustomIcon"),
        (11, "Stationery"),
        (12, "NameLocked"),
        (13, "HasBundle"),
        (14, "Invisible"),
        (15, "Alias"),
    ];
    let Some(c) = re!("(?s)^('.*?') ('.*?') ").captures(v) else { return v.clone() };
    let [flags, y, x, extended, put_away] = v.substr_from(c[0].len() as i64).words().array();
    let label = (&flags >> 1) & 0x07;
    let flags = bits(&(((extended << 16) | flags) & 0xfff1), FLAGS, 32);
    let text = cat!["Type=", c[1], " Creator=", c[2], " Flags=", flags, " Label=", label, " Pos=(", x, ",", y, ")"];
    if put_away.truthy() { cat![text, " Putaway=", put_away] } else { text }
}
