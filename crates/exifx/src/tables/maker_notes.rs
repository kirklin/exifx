// SPDX-License-Identifier: GPL-3.0-or-later
//! Read and write EXIF maker notes.

use super::{
    apple, canon, casio, dji, flir, fujifilm, ge, google, hasselblad, hp, jvc, kodak, minolta, motorola, nikon,
    nintendo, olympus, panasonic, pentax, phase_one, reconyx, ricoh, samsung, sanyo, sigma, sony, unknown,
};
use super::def::{info, Base, Data, Info, Start, SubDir};
use super::def::Attr::*;
use crate::formats::maker_notes::{
    fix_leica_base, process_canon, process_ge2, process_kodak_patch, process_unknown, process_unknown_or_preview,
    write_unknown_or_preview,
};
use crate::formats::sanyo::fix_offset;
use crate::value::*;

pub static MAIN: &[Info] = &[
    info("MakerNoteApple", &[
        MakerNote,
        StartsWith(b"Apple iOS\0"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(14)),
            base: Some(Base::Start(-14)),
            byte_order: "Unknown",
            ..SubDir::of(&apple::MAIN)
        }),
    ]),
    info("MakerNoteNikon", &[
        MakerNote,
        StartsWith(b"Nikon\0\x02"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(18)),
            base: Some(Base::Start(-8)),
            byte_order: "Unknown",
            ..SubDir::of(&nikon::MAIN)
        }),
    ]),
    info("MakerNoteCanon", &[
        MakerNote,
        Condition(|cx| cx.make().starts_with("Canon")),
        SubDirectory(&SubDir { byte_order: "Unknown", process: Some(process_canon), ..SubDir::of(&canon::MAIN) }),
    ]),
    info("MakerNoteCasio", &[
        MakerNote,
        DataCondition(|cx| cx.make().starts_with("CASIO") && !re!(r"^(QVC|DCI)\x00").is_match(cx.data)),
        SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&casio::MAIN) }),
    ]),
    info("MakerNoteCasio2", &[
        MakerNote,
        DataCondition(|cx| re!(r"^(QVC|DCI)\x00").is_match(cx.data)),
        SubDirectory(&SubDir {
            start: Some(Start::Value(6)),
            byte_order: "Unknown",
            more: &[("FixBase", Data::Int(1))],
            ..SubDir::of(&casio::TYPE2)
        }),
    ]),
    info("MakerNoteDJIInfo", &[MakerNote, StartsWith(b"[ae_dbg_info:"), SubTable(&dji::INFO), NotIfd]),
    info("MakerNoteDJI", &[
        MakerNote,
        DataCondition(|cx| cx.make() == "DJI" && !re!("(?s)^(...@AMBA|DJI)").is_match(cx.data)),
        SubDirectory(&SubDir { start: Some(Start::Value(0)), byte_order: "Unknown", ..SubDir::of(&dji::MAIN) }),
    ]),
    info("MakerNoteFLIR", &[
        MakerNote,
        Condition(|cx| re!("^(FLIR Systems|Teledyne FLIR)").is_match(cx.make())),
        SubDirectory(&SubDir { start: Some(Start::Value(0)), byte_order: "Unknown", ..SubDir::of(&flir::MAIN) }),
    ]),
    info("MakerNoteFujiFilm", &[
        MakerNote,
        DataCondition(|cx| re!("^(FUJIFILM|GENERALE)").is_match(cx.data)),
        SubDirectory(&SubDir {
            base: Some(Base::Start(0)),
            byte_order: "LittleEndian",
            offset_pos: Some(8),
            ..SubDir::of(&fujifilm::MAIN)
        }),
    ]),
    info("MakerNoteGE", &[
        MakerNote,
        DataCondition(|cx| re!(r"^GE(\x00\x00|NIC\x00)").is_match(cx.data)),
        SubDirectory(&SubDir {
            start: Some(Start::Value(18)),
            byte_order: "Unknown",
            more: &[("AutoFix", Data::Int(1)), ("FixBase", Data::Int(1))],
            ..SubDir::of(&ge::MAIN)
        }),
    ]),
    info("MakerNoteGE2", &[
        MakerNote,
        StartsWith(b"GE\x0c\0\0\0\x16\0\0\0"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(12)),
            base: Some(Base::Start(-6)),
            byte_order: "LittleEndian",
            process: Some(process_ge2),
            fix_offset: Some(|o| Some(if o.tag >= 0x1303 { o.offset - 210 } else { o.offset })),
            ..SubDir::of(&fujifilm::MAIN)
        }),
    ]),
    info("MakerNoteGoogle", &[
        MakerNote,
        DataCondition(|cx| re!(r"^HDRP[\x02\x03]").is_match(cx.data)),
        SubTable(&google::HDR_PLUS_MAKER_NOTE),
        NotIfd,
    ]),
    info("MakerNoteHasselblad", &[
        MakerNote,
        Condition(|cx| cx.make() == "Hasselblad"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(0)),
            base: Some(Base::At(0)),
            byte_order: "Unknown",
            ..SubDir::of(&hasselblad::MAIN)
        }),
    ]),
    info("MakerNoteHP", &[
        MakerNote,
        DataCondition(|cx| re!("^(Hewlett-Packard|Vivitar)").is_match(cx.data)),
        SubDirectory(&SubDir { byte_order: "Unknown", process: Some(process_unknown), ..SubDir::of(&hp::MAIN) }),
    ]),
    info("MakerNoteHP2", &[
        MakerNote,
        DataCondition(|cx| re!(r"^610[\x00-\x04]").is_match(cx.data)),
        SubDirectory(&SubDir { start: Some(Start::Value(0)), byte_order: "LittleEndian", ..SubDir::of(&hp::TYPE2) }),
        NotIfd,
    ]),
    info("MakerNoteHP4", &[
        MakerNote,
        DataCondition(|cx| re!(r"^IIII[\x04|\x05]\x00").is_match(cx.data)),
        SubDirectory(&SubDir { start: Some(Start::Value(0)), byte_order: "LittleEndian", ..SubDir::of(&hp::TYPE4) }),
        NotIfd,
    ]),
    info("MakerNoteHP6", &[
        MakerNote,
        StartsWith(b"IIII\x06\0"),
        SubDirectory(&SubDir { start: Some(Start::Value(0)), byte_order: "LittleEndian", ..SubDir::of(&hp::TYPE6) }),
        NotIfd,
    ]),
    info("MakerNoteISL", &[
        MakerNote,
        StartsWith(b"ISLMAKERNOTE000\0"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(24)),
            base: Some(Base::Start(-8)),
            byte_order: "Unknown",
            ..SubDir::of(&unknown::MAIN)
        }),
    ]),
    info("MakerNoteJVC", &[
        MakerNote,
        StartsWith(b"JVC "),
        SubDirectory(&SubDir { start: Some(Start::Value(4)), byte_order: "Unknown", ..SubDir::of(&jvc::MAIN) }),
    ]),
    info("MakerNoteJVCText", &[
        MakerNote,
        DataCondition(|cx| re!("^(JVC|Victor)").is_match(cx.make()) && cx.data.starts_with("VER:")),
        SubTable(&jvc::TEXT),
        NotIfd,
    ]),
    info("MakerNoteKodak1a", &[
        MakerNote,
        DataCondition(|cx| cx.make().starts_with("EASTMAN KODAK") && cx.data.starts_with("KDK INFO")),
        SubDirectory(&SubDir { start: Some(Start::Value(8)), byte_order: "BigEndian", ..SubDir::of(&kodak::MAIN) }),
        NotIfd,
    ]),
    info("MakerNoteKodak1b", &[
        MakerNote,
        DataCondition(|cx| cx.make().starts_with("EASTMAN KODAK") && cx.data.starts_with("KDK")),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            byte_order: "LittleEndian",
            ..SubDir::of(&kodak::MAIN)
        }),
        NotIfd,
    ]),
    info("MakerNoteKodak2", &[
        MakerNote,
        DataCondition(|cx| {
            re!("(?s)^.{8}Eastman Kodak").is_match(cx.data)
                || re!(r"^\x01\x00[\x00\x01]\x00\x00\x00\x04\x00[a-zA-Z]{4}").is_match(cx.data)
        }),
        SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&kodak::TYPE2) }),
        NotIfd,
    ]),
    info("MakerNoteKodak3", &[
        MakerNote,
        DataCondition(|cx| {
            cx.make().starts_with("EASTMAN KODAK")
                && re!(r"(?s)^.{12}\x07").is_match(cx.data)
                && !re!("^(MM|II|AOC)").is_match(cx.data)
        }),
        SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&kodak::TYPE3) }),
        NotIfd,
    ]),
    info("MakerNoteKodak4", &[
        MakerNote,
        DataCondition(|cx| {
            cx.make().starts_with("Eastman Kodak")
                && re!("(?s)^.{41}JPG").is_match(cx.data)
                && !re!("^(MM|II|AOC)").is_match(cx.data)
        }),
        SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&kodak::TYPE4) }),
        NotIfd,
    ]),
    info("MakerNoteKodak5", &[
        MakerNote,
        DataCondition(|cx| {
            cx.make().starts_with("EASTMAN KODAK")
                && (re!("CX(4200|4230|4300|4310|6200|6230)").is_match(cx.model())
                    || re!(r"^\x00(\x1a\x18|\x3a\x08|\x59\xf8|\x14\x80)\x00").is_match(cx.data))
        }),
        SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&kodak::TYPE5) }),
        NotIfd,
    ]),
    info("MakerNoteKodak6a", &[
        MakerNote,
        Condition(|cx| cx.make().starts_with("EASTMAN KODAK") && cx.model().contains("DX3215")),
        SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&kodak::TYPE6) }),
        NotIfd,
    ]),
    info("MakerNoteKodak6b", &[
        MakerNote,
        Condition(|cx| cx.make().starts_with("EASTMAN KODAK") && cx.model().contains("DX3700")),
        SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&kodak::TYPE6) }),
        NotIfd,
    ]),
    info("MakerNoteKodak7", &[
        MakerNote,
        DataCondition(|cx| {
            re!("(?i)Kodak").is_match(cx.make())
                && re!(r"^[CK][A-Z\d]{3} ?[A-Z\d]{1,2}\d{2}[A-Z\d]\d{4}[ \x00]").is_match(cx.data)
        }),
        SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&kodak::TYPE7) }),
        NotIfd,
    ]),
    info("MakerNoteKodak8a", &[
        MakerNote,
        DataCondition(|cx| {
            re!("(?i)Kodak").is_match(cx.make())
                && (re!(r"(?s)^\x00[\x02-\x7f]..\x00[\x01-\x0c]\x00\x00").is_match(cx.data)
                    || re!(r"(?s)^[\x02-\x7f]\x00..[\x01-\x0c]\x00..\x00\x00").is_match(cx.data))
        }),
        SubDirectory(&SubDir { byte_order: "Unknown", process: Some(process_unknown), ..SubDir::of(&kodak::TYPE8) }),
    ]),
    info("MakerNoteKodak8b", &[
        MakerNote,
        DataCondition(|cx| {
            re!("(?i)Kodak").is_match(cx.make()) && re!(r"^MM\x00\x2a\x00\x00\x00\x08\x00.\x00\x00").is_match(cx.data)
        }),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::Start(-8)),
            byte_order: "BigEndian",
            process: Some(process_kodak_patch),
            ..SubDir::of(&kodak::TYPE8)
        }),
    ]),
    info("MakerNoteKodak8c", &[
        MakerNote,
        DataCondition(|cx| {
            re!("(?i)Kodak").is_match(cx.make())
                && re!(r"^(MM\x00\x2a\x00\x00\x00\x08|II\x2a\x00\x08\x00\x00\x00)").is_match(cx.data)
        }),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::Start(-8)),
            byte_order: "Unknown",
            process: Some(process_unknown),
            ..SubDir::of(&kodak::TYPE8)
        }),
    ]),
    info("MakerNoteKodak9", &[
        MakerNote,
        DataCondition(|cx| re!(r"(?s)^IIII[\x02\x03]\x00.{14}\d{4}/\d{2}/\d{2} ").is_match(cx.data)),
        SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&kodak::TYPE9) }),
        NotIfd,
    ]),
    info("MakerNoteKodak10", &[
        MakerNote,
        DataCondition(|cx| {
            re!("(?i)Kodak").is_match(cx.make()) && re!(r"^(MM\x00[\x02-\x7f]|II[\x02-\x7f]\x00)").is_match(cx.data)
        }),
        SubDirectory(&SubDir {
            start: Some(Start::Value(2)),
            byte_order: "Unknown",
            process: Some(process_unknown),
            ..SubDir::of(&kodak::TYPE10)
        }),
    ]),
    info("MakerNoteKodak11", &[
        MakerNote,
        DataCondition(|cx| {
            re!("(?i)(Kodak|PixPro)").is_match(cx.model())
                && re!(r"(?s)^II\x2a\x00\x08\x00\x00\x00.\x00\x00\x00").is_match(cx.data)
        }),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::Start(-8)),
            byte_order: "LittleEndian",
            process: Some(process_kodak_patch),
            ..SubDir::of(&kodak::TYPE11)
        }),
    ]),
    info("MakerNoteKodak12", &[
        MakerNote,
        DataCondition(|cx| {
            re!("(?i)(Kodak|PixPro)").is_match(cx.model())
                && re!(r"(?s)^MM\x00\x2a\x00\x00\x00\x08\x00\x00\x00.").is_match(cx.data)
        }),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::Start(-8)),
            byte_order: "BigEndian",
            process: Some(process_kodak_patch),
            ..SubDir::of(&kodak::TYPE11)
        }),
    ]),
    info("MakerNoteKodakUnknown", &[
        MakerNote,
        DataCondition(|cx| re!("(?i)Kodak").is_match(cx.make()) && !cx.data.starts_with("AOC\0")),
        SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&kodak::UNKNOWN) }),
        NotIfd,
    ]),
    info("MakerNoteKyocera", &[
        MakerNote,
        StartsWith(b"KYOCERA"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(22)),
            base: Some(Base::Start(2)),
            byte_order: "Unknown",
            more: &[("EntryBased", Data::Int(1))],
            ..SubDir::of(&unknown::MAIN)
        }),
    ]),
    info("MakerNoteMinolta", &[
        MakerNote,
        DataCondition(|cx| {
            re!("(?i)^(Konica Minolta|Minolta)").is_match(cx.make())
                && !re!(r"^(MINOL|CAMER|MLY0|KC|\+M\+M|\xd7)").is_match(cx.data)
        }),
        SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&minolta::MAIN) }),
    ]),
    info("MakerNoteMinolta2", &[
        MakerNote,
        DataCondition(|cx| re!(r"^(MINOL|CAMER)\x00").is_match(cx.data) && cx.keep("OlympusCAMER", 1).truthy()),
        SubDirectory(&SubDir { start: Some(Start::Value(8)), byte_order: "Unknown", ..SubDir::of(&olympus::MAIN) }),
    ]),
    info("MakerNoteMinolta3", &[
        MakerNote,
        Condition(|cx| re!("(?i)^(Konica Minolta|Minolta)").is_match(cx.make())),
        Binary,
    ]),
    info("MakerNoteMotorola", &[
        MakerNote,
        StartsWith(b"MOT\0"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::Start(-8)),
            byte_order: "Unknown",
            ..SubDir::of(&motorola::MAIN)
        }),
    ]),
    info("MakerNoteNikon2", &[
        MakerNote,
        StartsWith(b"Nikon\0\x01"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            byte_order: "LittleEndian",
            ..SubDir::of(&nikon::TYPE2)
        }),
    ]),
    info("MakerNoteNikon3", &[
        MakerNote,
        Condition(|cx| re!("(?i)^NIKON").is_match(cx.make())),
        SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&nikon::MAIN) }),
    ]),
    info("MakerNoteNintendo", &[
        MakerNote,
        Condition(|cx| cx.make() == "Nintendo"),
        SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&nintendo::MAIN) }),
    ]),
    info("MakerNoteOlympus", &[
        MakerNote,
        DataCondition(|cx| re!(r"^(OLYMP|EPSON)\x00").is_match(cx.data)),
        SubDirectory(&SubDir { start: Some(Start::Value(8)), byte_order: "Unknown", ..SubDir::of(&olympus::MAIN) }),
    ]),
    info("MakerNoteOlympus2", &[
        MakerNote,
        StartsWith(b"OLYMPUS\0"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(12)),
            base: Some(Base::Start(-12)),
            byte_order: "Unknown",
            ..SubDir::of(&olympus::MAIN)
        }),
    ]),
    info("MakerNoteOlympus3", &[
        MakerNote,
        StartsWith(b"OM SYSTEM\0"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(16)),
            base: Some(Base::Start(-16)),
            byte_order: "Unknown",
            ..SubDir::of(&olympus::MAIN)
        }),
    ]),
    info("MakerNoteLeica", &[
        MakerNote,
        Condition(|cx| cx.make() == "LEICA"),
        SubDirectory(&SubDir { start: Some(Start::Value(8)), byte_order: "Unknown", ..SubDir::of(&panasonic::MAIN) }),
    ]),
    info("MakerNoteLeica2", &[
        MakerNote,
        DataCondition(|cx| cx.make().starts_with("Leica Camera AG") && cx.data.starts_with("LEICA\0\0\0")),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::Start(0)),
            byte_order: "Unknown",
            process: Some(fix_leica_base),
            ..SubDir::of(&panasonic::LEICA2)
        }),
    ]),
    info("MakerNoteLeica3", &[
        MakerNote,
        DataCondition(|cx| {
            cx.make().starts_with("Leica Camera AG")
                && !cx.data.starts_with("LEICA")
                && cx.model() != "S2"
                && cx.model() != "LEICA M (Typ 240)"
        }),
        SubDirectory(&SubDir {
            start: Some(Start::Value(0)),
            byte_order: "Unknown",
            ..SubDir::of(&panasonic::LEICA3)
        }),
    ]),
    info("MakerNoteLeica4", &[
        MakerNote,
        DataCondition(|cx| cx.make().starts_with("Leica Camera AG") && cx.data.starts_with("LEICA0")),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::Start(-8)),
            byte_order: "Unknown",
            ..SubDir::of(&panasonic::LEICA4)
        }),
    ]),
    info("MakerNoteLeica5", &[
        MakerNote,
        DataCondition(|cx| re!(r"^LEICA\x00[\x01\x04\x05\x06\x07\x10\x1a]\x00").is_match(cx.data)),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::Start(-8)),
            byte_order: "Unknown",
            ..SubDir::of(&panasonic::LEICA5)
        }),
    ]),
    info("MakerNoteLeica6", &[
        MakerNote,
        Condition(|cx| {
            cx.make() == "Leica Camera AG"
                && (cx.model() == "S2" || cx.model() == "LEICA M (Typ 240)" || cx.model() == "LEICA S (Typ 006)")
        }),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            byte_order: "Unknown",
            ..SubDir::of(&panasonic::LEICA6)
        }),
        DataTag("LeicaTrailer"),
        LeicaTrailer,
    ]),
    info("MakerNoteLeica7", &[
        MakerNote,
        StartsWith(b"\x4c\x45\x49\x43\x41\x00\x02\xff"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::File),
            byte_order: "Unknown",
            ..SubDir::of(&panasonic::LEICA6)
        }),
        DataTag("LeicaTrailer"),
        LeicaTrailer,
    ]),
    info("MakerNoteLeica8", &[
        MakerNote,
        DataCondition(|cx| re!(r"^LEICA\x00[\x08\x09\x0a]\x00").is_match(cx.data)),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            byte_order: "Unknown",
            ..SubDir::of(&panasonic::LEICA5)
        }),
    ]),
    info("MakerNoteLeica9", &[
        MakerNote,
        DataCondition(|cx| cx.make().starts_with("Leica Camera AG") && cx.data.starts_with("LEICA\0\x02\0")),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            byte_order: "Unknown",
            ..SubDir::of(&panasonic::LEICA9)
        }),
    ]),
    info("MakerNoteLeica10", &[
        MakerNote,
        StartsWith(b"LEICA CAMERA AG\0"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(18)),
            byte_order: "Unknown",
            ..SubDir::of(&panasonic::MAIN)
        }),
    ]),
    info("MakerNotePanasonic", &[
        MakerNote,
        DataCondition(|cx| cx.data.starts_with("Panasonic") && cx.model() != "DC-FT7"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(12)),
            byte_order: "Unknown",
            ..SubDir::of(&panasonic::MAIN)
        }),
    ]),
    info("MakerNotePanasonic2", &[
        MakerNote,
        DataCondition(|cx| cx.make().starts_with("Panasonic") && cx.data.starts_with("MKE")),
        SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&panasonic::TYPE2) }),
    ]),
    info("MakerNotePanasonic3", &[
        MakerNote,
        StartsWith(b"Panasonic"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(12)),
            base: Some(Base::At(12)),
            byte_order: "Unknown",
            ..SubDir::of(&panasonic::MAIN)
        }),
    ]),
    info("MakerNotePentax", &[
        MakerNote,
        DataCondition(|cx| cx.data.starts_with("AOC\0") && !re!(r"^PENTAX Optio ?[34]30RS\s*$").is_match(cx.model())),
        SubDirectory(&SubDir {
            byte_order: "Unknown",
            process: Some(process_unknown),
            more: &[("FixBase", Data::Int(1))],
            ..SubDir::of(&pentax::MAIN)
        }),
    ]),
    info("MakerNotePentax2", &[
        MakerNote,
        DataCondition(|cx| cx.make().starts_with("Asahi") && !cx.data.starts_with("AOC\0")),
        SubDirectory(&SubDir {
            byte_order: "Unknown",
            process: Some(process_unknown),
            more: &[("FixBase", Data::Int(1))],
            ..SubDir::of(&pentax::TYPE2)
        }),
    ]),
    info("MakerNotePentax3", &[
        MakerNote,
        Condition(|cx| cx.make().starts_with("Asahi")),
        SubDirectory(&SubDir {
            byte_order: "Unknown",
            process: Some(process_unknown),
            more: &[("FixBase", Data::Int(1))],
            ..SubDir::of(&casio::TYPE2)
        }),
    ]),
    info("MakerNotePentax4", &[
        MakerNote,
        DataCondition(|cx| cx.make().starts_with("PENTAX") && re!(r"^\d{3}").is_match(cx.data)),
        SubDirectory(&SubDir {
            start: Some(Start::Value(0)),
            byte_order: "LittleEndian",
            ..SubDir::of(&pentax::TYPE4)
        }),
        NotIfd,
    ]),
    info("MakerNotePentax5", &[
        MakerNote,
        StartsWith(b"PENTAX \0"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(10)),
            base: Some(Base::Start(-10)),
            byte_order: "Unknown",
            ..SubDir::of(&pentax::MAIN)
        }),
    ]),
    info("MakerNotePentax6", &[
        MakerNote,
        DataCondition(|cx| re!(r"^S1\x00{6}\x0c\x00{3}").is_match(cx.data)),
        SubDirectory(&SubDir {
            start: Some(Start::Value(12)),
            base: Some(Base::Start(-12)),
            byte_order: "Unknown",
            ..SubDir::of(&pentax::S1)
        }),
    ]),
    info("MakerNotePhaseOne", &[
        MakerNote,
        DataCondition(|cx| {
            let is_found = re!(r"(?s)^(IIII.waR|MMMMRaw.)").is_match(cx.data);
            if is_found && num_gt(&cx.count, 1_000_000) {
                cx.tiff_type = "IIQ".into();
                cx.override_file_type("IIQ", None, None);
            }
            is_found
        }),
        SubTable(&phase_one::MAIN),
        IsPhaseOne,
        NotIfd,
        PutFirst,
    ]),
    info("MakerNoteReconyxHyperFire", &[
        MakerNote,
        DataCondition(|cx| {
            re!(r"^\x01\xf1([\x02\x03]\x00)?").captures(cx.data).is_some_and(|c| {
                c[1].truthy() || cx.make() == "RECONYX"
            })
        }),
        SubDirectory(&SubDir { byte_order: "Little-endian", ..SubDir::of(&reconyx::HYPER_FIRE) }),
    ]),
    info("MakerNoteReconyxUltraFire", &[
        MakerNote,
        StartsWith(b"RECONYXUF\0"),
        SubDirectory(&SubDir { byte_order: "Little-endian", ..SubDir::of(&reconyx::ULTRA_FIRE) }),
    ]),
    info("MakerNoteReconyxHyperFire2", &[
        MakerNote,
        StartsWith(b"RECONYXH2\0"),
        SubDirectory(&SubDir { byte_order: "Little-endian", ..SubDir::of(&reconyx::HYPER_FIRE2) }),
    ]),
    info("MakerNoteReconyxMicroFire", &[
        MakerNote,
        StartsWith(b"RECONYXMF\0"),
        SubDirectory(&SubDir { byte_order: "Little-endian", ..SubDir::of(&reconyx::MICRO_FIRE) }),
    ]),
    info("MakerNoteReconyxHyperFire4K", &[
        MakerNote,
        StartsWith(b"RECONYXHF4K\0"),
        SubDirectory(&SubDir { byte_order: "Little-endian", ..SubDir::of(&reconyx::HYPER_FIRE4K) }),
    ]),
    info("MakerNoteRicohPentax", &[
        MakerNote,
        DataCondition(|cx| re!(r"^RICOH\x00(II|MM)").is_match(cx.data)),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::Start(-8)),
            byte_order: "Unknown",
            ..SubDir::of(&pentax::MAIN)
        }),
    ]),
    info("MakerNoteRicoh", &[
        MakerNote,
        DataCondition(|cx| {
            re!("^(PENTAX )?RICOH").is_match(cx.make())
                && re!(r"(?i)^(Ricoh|      |MM\x00\x2a|II\x2a\x00)").is_match(cx.data)
                && !re!(r"(?s)^(MM\x00\x2a\x00\x00\x00\x08\x00.\x00\x00|II\x2a\x00\x08\x00\x00\x00.\x00\x00\x00)").is_match(cx.data)
                && cx.model() != "RICOH WG-M1"
        }),
        SubDirectory(&SubDir { start: Some(Start::Value(8)), byte_order: "Unknown", ..SubDir::of(&ricoh::MAIN) }),
    ]),
    info("MakerNoteRicoh2", &[
        MakerNote,
        DataCondition(|cx| {
            re!("^(PENTAX )?RICOH").is_match(cx.make())
                && (cx.model() == "RICOH WG-M1"
                    || re!(r"(?s)^(MM\x00\x2a\x00\x00\x00\x08\x00.\x00\x00|II\x2a\x00\x08\x00\x00\x00.\x00\x00\x00)").is_match(cx.data))
        }),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::Start(-8)),
            byte_order: "Unknown",
            process: Some(process_kodak_patch),
            ..SubDir::of(&ricoh::TYPE2)
        }),
    ]),
    info("MakerNoteRicohText", &[
        MakerNote,
        Condition(|cx| cx.make().starts_with("RICOH")),
        SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&ricoh::TEXT) }),
        NotIfd,
    ]),
    info("MakerNoteSamsung1a", &[
        MakerNote,
        DataCondition(|cx| re!(r"(?s)^STMN\d{3}.\x00{4}").is_match(cx.data)),
        Binary,
    ]),
    info("MakerNoteSamsung1b", &[
        MakerNote,
        DataCondition(|cx| re!(r"^STMN\d{3}").is_match(cx.data)),
        SubTable(&samsung::MAIN),
    ]),
    info("MakerNoteSamsung2", &[
        MakerNote,
        DataCondition(|cx| {
            cx.make().uc() == "SAMSUNG"
                && (cx.get("TIFF_TYPE") == "SRW"
                    || re!(r"(?s)^(\x00.\x00\x01\x00\x07\x00{3}\x04|.\x00\x01\x00\x07\x00\x04\x00{3})0100").is_match(cx.data))
        }),
        SubDirectory(&SubDir {
            byte_order: "Unknown",
            process: Some(process_unknown),
            more: &[("FixBase", Data::Int(1))],
            ..SubDir::of(&samsung::TYPE2)
        }),
    ]),
    info("MakerNoteSanyo", &[
        MakerNote,
        Condition(|cx| cx.make().starts_with("SANYO") && !re!(r"^(C4|J\d|S\d)\b").is_match(cx.model())),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            byte_order: "Unknown",
            validate: Some(|f| f.value.starts_with("SANYO")),
            ..SubDir::of(&sanyo::MAIN)
        }),
    ]),
    info("MakerNoteSanyoC4", &[
        MakerNote,
        Condition(|cx| cx.make().starts_with("SANYO") && re!(r"^C4\b").is_match(cx.model())),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            byte_order: "Unknown",
            validate: Some(|f| f.value.starts_with("SANYO")),
            more: &[("FixBase", Data::Int(1))],
            ..SubDir::of(&sanyo::MAIN)
        }),
    ]),
    info("MakerNoteSanyoPatch", &[
        MakerNote,
        Condition(|cx| cx.make().starts_with("SANYO")),
        SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            byte_order: "Unknown",
            validate: Some(|f| f.value.starts_with("SANYO")),
            fix_offset: Some(fix_offset),
            ..SubDir::of(&sanyo::MAIN)
        }),
    ]),
    info("MakerNoteSigma", &[
        MakerNote,
        DataCondition(|cx| {
            let Some(_c) = re!("(?i)^(SIGMA|FOVEON)").captures(cx.make()) else { return false; };
            cx.set("MakerNoteSigmaVer", if let Some(c) = re!(r"(?s)^SIGMA\x00\x00\x00.(.)").captures(cx.data) {
                c[1].ord()
            } else {
                (-1).into()
            });
            true
        }),
        SubDirectory(&SubDir {
            start: Some(Start::Value(10)),
            byte_order: "Unknown",
            validate: Some(|f| re!("^(SIGMA|FOVEON)").is_match(f.value)),
            ..SubDir::of(&sigma::MAIN)
        }),
    ]),
    info("MakerNoteSony", &[
        MakerNote,
        DataCondition(|cx| re!(r"^(SONY (DSC|CAM|MOBILE)|\x00\x00SONY PIC\x00|VHAB     \x00)").is_match(cx.data)),
        SubDirectory(&SubDir { start: Some(Start::Value(12)), byte_order: "Unknown", ..SubDir::of(&sony::MAIN) }),
    ]),
    info("MakerNoteSony2", &[
        MakerNote,
        DataCondition(|cx| cx.data.starts_with("SONY PI\0") && cx.keep("OlympusCAMER", 1).truthy()),
        SubDirectory(&SubDir { start: Some(Start::Value(12)), byte_order: "Unknown", ..SubDir::of(&olympus::MAIN) }),
    ]),
    info("MakerNoteSony3", &[
        MakerNote,
        DataCondition(|cx| re!(r"^(PREMI)\x00").is_match(cx.data) && cx.keep("OlympusCAMER", 1).truthy()),
        SubDirectory(&SubDir { start: Some(Start::Value(8)), byte_order: "Unknown", ..SubDir::of(&olympus::MAIN) }),
    ]),
    info("MakerNoteSony4", &[MakerNote, StartsWith(b"SONY PIC\0"), SubTable(&sony::PIC)]),
    info("MakerNoteSony5", &[
        MakerNote,
        DataCondition(|cx| {
            (cx.make().starts_with("SONY")
                || cx.make().starts_with("HASSELBLAD") && re!("^(HV|Stellar|Lusso|Lunar)").is_match(cx.model()))
                && !cx.data.starts_with("\x01\0")
        }),
        SubDirectory(&SubDir { start: Some(Start::Value(0)), byte_order: "Unknown", ..SubDir::of(&sony::MAIN) }),
    ]),
    info("MakerNoteSonyEricsson", &[
        MakerNote,
        StartsWith(b"SEMC MS\0"),
        SubDirectory(&SubDir {
            start: Some(Start::Value(20)),
            base: Some(Base::Start(-8)),
            byte_order: "Unknown",
            ..SubDir::of(&sony::ERICSSON)
        }),
    ]),
    info("MakerNoteSonySRF", &[
        MakerNote,
        Condition(|cx| cx.make().starts_with("SONY")),
        SubDirectory(&SubDir { start: Some(Start::Value(0)), byte_order: "Unknown", ..SubDir::of(&sony::SRF) }),
    ]),
    info("MakerNoteUnknownText", &[
        MakerNote,
        DataCondition(|cx| re!(r"^[\x09\x0d\x0a\x20-\x7e]+\x00*$").is_match(cx.data)),
        ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
        ValueConvInv(|v, _| v.clone()),
    ]),
    info("MakerNoteUnknownBinary", &[MakerNote, StartsWith(b"LSI1\0"), Binary]),
    info("MakerNoteUnknown", &[
        MakerNote,
        SubDirectory(&SubDir {
            byte_order: "Unknown",
            process: Some(process_unknown_or_preview),
            write: Some(write_unknown_or_preview),
            more: &[("FixBase", Data::Int(2))],
            ..SubDir::of(&unknown::MAIN)
        }),
        PossiblePreview,
    ]),
];
