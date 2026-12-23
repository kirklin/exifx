// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Office Open XML+ZIP files.

use super::print_date;
use super::def::{key, Data, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::xmp::process_xmp;
use crate::value::*;

pub static FILE_TYPE: TextNames = &[
    ("application/vnd.ms-excel.addin.macroEnabled.12", "XLAM"),
    ("application/vnd.ms-excel.sheet.binary.macroEnabled.12", "XLSB"),
    ("application/vnd.ms-excel.sheet.macroEnabled.12", "XLSM"),
    ("application/vnd.ms-excel.template.macroEnabled.12", "XLTM"),
    ("application/vnd.ms-officetheme", "THMX"),
    ("application/vnd.ms-powerpoint.addin.macroEnabled.12", "PPAM"),
    ("application/vnd.ms-powerpoint.presentation.macroEnabled.12", "PPTM"),
    ("application/vnd.ms-powerpoint.slideshow.macroEnabled.12", "PPSM"),
    ("application/vnd.ms-powerpoint.template.macroEnabled.12", "POTM"),
    ("application/vnd.ms-visio.drawing", "VSDX"),
    ("application/vnd.ms-word.document.macroEnabled.12", "DOCM"),
    ("application/vnd.ms-word.template.macroEnabledTemplate", "DOTM"),
    ("application/vnd.openxmlformats-officedocument.presentationml.addin", "PPAX"),
    ("application/vnd.openxmlformats-officedocument.presentationml.presentation", "PPTX"),
    ("application/vnd.openxmlformats-officedocument.presentationml.slideshow", "PPSX"),
    ("application/vnd.openxmlformats-officedocument.presentationml.template", "POTX"),
    ("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "XLSX"),
    ("application/vnd.openxmlformats-officedocument.spreadsheetml.template", "XLTX"),
    ("application/vnd.openxmlformats-officedocument.wordprocessingml.document", "DOCX"),
    ("application/vnd.openxmlformats-officedocument.wordprocessingml.template", "DOTX"),
];

/// Test for recognized OOXML document extensions.
pub static IS_OOXML: &[&str] = &[
    "DOCM", "DOCX", "DOTM", "DOTX", "POTM", "POTX", "PPAM", "PPAX", "PPSM", "PPSX", "PPTM", "PPTX",
    "THMX", "VSDX", "XLAM", "XLSB", "XLSM", "XLSX", "XLTM", "XLTX",
];

pub static QUEUE_ATTRS: &[&str] = &["fmtid", "name", "pid"];

/// Office Open XML tags.
pub static MAIN: TableDef = TableDef {
    groups: ["XML", "XML", "Document"],
    process: Some(process_xmp),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("AppVersion", "", &[]),
        key("Application", "", &[]),
        key("Characters", "", &[]),
        key("CharactersWithSpaces", "", &[]),
        key("CheckedBy", "", &[]),
        key("Client", "", &[]),
        key("Company", "", &[]),
        key("DateCompleted", "", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        key("Department", "", &[]),
        key("Destination", "", &[]),
        key("Disposition", "", &[]),
        key("Division", "", &[]),
        key("DocSecurity", "", &[PrintMap(&[
            (0, "None"),
            (1, "Password protected"),
            (2, "Read-only recommended"),
            (4, "Read-only enforced"),
            (8, "Locked for annotations"),
        ])]),
        key("DocumentNumber", "", &[]),
        key("Editor", "", &[Group2("Author")]),
        key("ForwardTo", "", &[]),
        key("Group", "", &[]),
        key("HeadingPairs", "", &[]),
        key("HiddenSlides", "", &[]),
        key("HyperlinkBase", "", &[]),
        key("HyperlinksChanged", "", &[PrintText(&[("false", "No"), ("true", "Yes")])]),
        key("Language", "", &[]),
        key("Lines", "", &[]),
        key("LinksUpToDate", "", &[PrintText(&[("false", "No"), ("true", "Yes")])]),
        key("MMClips", "", &[]),
        key("Mailstop", "", &[]),
        key("Manager", "", &[]),
        key("Matter", "", &[]),
        key("Notes", "", &[]),
        key("Office", "", &[]),
        key("Owner", "", &[Group2("Author")]),
        key("Pages", "", &[]),
        key("Paragraphs", "", &[]),
        key("PresentationFormat", "", &[]),
        key("Project", "", &[]),
        key("Publisher", "", &[]),
        key("Purpose", "", &[]),
        key("ReceivedFrom", "", &[]),
        key("RecordedBy", "", &[]),
        key("RecordedDate", "", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        key("Reference", "", &[]),
        key("ScaleCrop", "", &[PrintText(&[("false", "No"), ("true", "Yes")])]),
        key("SharedDoc", "", &[PrintText(&[("false", "No"), ("true", "Yes")])]),
        key("Slides", "", &[]),
        key("Source", "", &[]),
        key("Status", "", &[]),
        key("TelephoneNumber", "", &[]),
        key("Template", "", &[]),
        key("TitlesOfParts", "", &[]),
        key("TotalTime", "TotalEditTime", &[PrintConv(|v, _| time_span(v, Some(60.0)))]),
        key("Typist", "", &[]),
        key("Words", "", &[]),
        key("category", "", &[]),
        key("created", "CreateDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        key("createdType", "", &[Hidden, RawConv(|_, _| Undef)]),
        key("keywords", "", &[]),
        key("lastModifiedBy", "", &[Group2("Author")]),
        key("lastPrinted", "", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        key("modified", "ModifyDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        key("modifiedType", "", &[Hidden, RawConv(|_, _| Undef)]),
        key("revision", "RevisionNumber", &[]),
    ],
    ..TableDef::new("OOXML::Main")
};
