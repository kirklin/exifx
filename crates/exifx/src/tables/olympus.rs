// SPDX-License-Identifier: GPL-3.0-or-later
//! Olympus/Epson EXIF maker notes tags.

use super::{minolta, print_date, print_im, Cx};
use super::def::{choice, id, info, key, tag, Base, Conv, Data, Lookup, Names, Start, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::app12::process_app12;
use crate::formats::exif::{convert_fraction, print_exposure_time, print_f_number, print_fraction};
use crate::formats::olympus::{extender_status, print_af_areas};
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// AF information.
pub static AF_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[tag(1580, "CAFSensitivity", &[Format("int8s")])],
    ..TableDef::binary("Olympus::AFInfo")
};

pub static AF_TARGET_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "AFFrameSize", &[Format("int16u[2]")]),
        tag(2, "AFFocusArea", &[Format("int16u[4]")]),
        tag(6, "AFSelectedArea", &[Format("int16u[4]")]),
    ],
    ..TableDef::binary_rw("Olympus::AFTargetInfo")
};

/// Lookup for Olympus camera types.
pub static OLYMPUS_CAMERA_TYPES: TextNames = &[
    ("D4028", "X-2,C-50Z"),
    ("D4029", "E-20,E-20N,E-20P"),
    ("D4034", "C720UZ"),
    ("D4040", "E-1"),
    ("D4041", "E-300"),
    ("D4083", "C2Z,D520Z,C220Z"),
    ("D4106", "u20D,S400D,u400D"),
    ("D4120", "X-1"),
    ("D4122", "u10D,S300D,u300D"),
    ("D4125", "AZ-1"),
    ("D4141", "C150,D390"),
    ("D4193", "C-5000Z"),
    ("D4194", "X-3,C-60Z"),
    ("D4199", "u30D,S410D,u410D"),
    ("D4205", "X450,D535Z,C370Z"),
    ("D4210", "C160,D395"),
    ("D4211", "C725UZ"),
    ("D4213", "FerrariMODEL2003"),
    ("D4216", "u15D"),
    ("D4217", "u25D"),
    ("D4220", "u-miniD,Stylus V"),
    ("D4221", "u40D,S500,uD500"),
    ("D4231", "FerrariMODEL2004"),
    ("D4240", "X500,D590Z,C470Z"),
    ("D4244", "uD800,S800"),
    ("D4256", "u720SW,S720SW"),
    ("D4261", "X600,D630,FE5500"),
    ("D4262", "uD600,S600"),
    ("D4301", "u810/S810"),
    ("D4302", "u710,S710"),
    ("D4303", "u700,S700"),
    ("D4304", "FE100,X710"),
    ("D4305", "FE110,X705"),
    ("D4310", "FE-130,X-720"),
    ("D4311", "FE-140,X-725"),
    ("D4312", "FE150,X730"),
    ("D4313", "FE160,X735"),
    ("D4314", "u740,S740"),
    ("D4315", "u750,S750"),
    ("D4316", "u730/S730"),
    ("D4317", "FE115,X715"),
    ("D4321", "SP550UZ"),
    ("D4322", "SP510UZ"),
    ("D4324", "FE170,X760"),
    ("D4326", "FE200"),
    ("D4327", "FE190/X750"),
    ("D4328", "u760,S760"),
    ("D4330", "FE180/X745"),
    ("D4331", "u1000/S1000"),
    ("D4332", "u770SW,S770SW"),
    ("D4333", "FE240/X795"),
    ("D4334", "FE210,X775"),
    ("D4336", "FE230/X790"),
    ("D4337", "FE220,X785"),
    ("D4338", "u725SW,S725SW"),
    ("D4339", "FE250/X800"),
    ("D4341", "u780,S780"),
    ("D4343", "u790SW,S790SW"),
    ("D4344", "u1020,S1020"),
    ("D4346", "FE15,X10"),
    ("D4348", "FE280,X820,C520"),
    ("D4349", "FE300,X830"),
    ("D4350", "u820,S820"),
    ("D4351", "u1200,S1200"),
    ("D4352", "FE270,X815,C510"),
    ("D4353", "u795SW,S795SW"),
    ("D4354", "u1030SW,S1030SW"),
    ("D4355", "SP560UZ"),
    ("D4356", "u1010,S1010"),
    ("D4357", "u830,S830"),
    ("D4359", "u840,S840"),
    ("D4360", "FE350WIDE,X865"),
    ("D4361", "u850SW,S850SW"),
    ("D4362", "FE340,X855,C560"),
    ("D4363", "FE320,X835,C540"),
    ("D4364", "SP570UZ"),
    ("D4366", "FE330,X845,C550"),
    ("D4368", "FE310,X840,C530"),
    ("D4370", "u1050SW,S1050SW"),
    ("D4371", "u1060,S1060"),
    ("D4372", "FE370,X880,C575"),
    ("D4374", "SP565UZ"),
    ("D4377", "u1040,S1040"),
    ("D4378", "FE360,X875,C570"),
    ("D4379", "FE20,X15,C25"),
    ("D4380", "uT6000,ST6000"),
    ("D4381", "uT8000,ST8000"),
    ("D4382", "u9000,S9000"),
    ("D4384", "SP590UZ"),
    ("D4385", "FE3010,X895"),
    ("D4386", "FE3000,X890"),
    ("D4387", "FE35,X30"),
    ("D4388", "u550WP,S550WP"),
    ("D4390", "FE5000,X905"),
    ("D4391", "u5000"),
    ("D4392", "u7000,S7000"),
    ("D4396", "FE5010,X915"),
    ("D4397", "FE25,X20"),
    ("D4398", "FE45,X40"),
    ("D4401", "XZ-1"),
    ("D4402", "uT6010,ST6010"),
    ("D4406", "u7010,S7010 / u7020,S7020"),
    ("D4407", "FE4010,X930"),
    ("D4408", "X560WP"),
    ("D4409", "FE26,X21"),
    ("D4410", "FE4000,X920,X925"),
    ("D4411", "FE46,X41,X42"),
    ("D4412", "FE5020,X935"),
    ("D4413", "uTough-3000"),
    ("D4414", "StylusTough-6020"),
    ("D4415", "StylusTough-8010"),
    ("D4417", "u5010,S5010"),
    ("D4418", "u7040,S7040"),
    ("D4419", "u9010,S9010"),
    ("D4423", "FE4040"),
    ("D4424", "FE47,X43"),
    ("D4426", "FE4030,X950"),
    ("D4428", "FE5030,X965,X960"),
    ("D4430", "u7030,S7030"),
    ("D4432", "SP600UZ"),
    ("D4434", "SP800UZ"),
    ("D4439", "FE4020,X940"),
    ("D4442", "FE5035"),
    ("D4448", "FE4050,X970"),
    ("D4450", "FE5050,X985"),
    ("D4454", "u-7050"),
    ("D4464", "T10,X27"),
    ("D4470", "FE5040,X980"),
    ("D4472", "TG-310"),
    ("D4474", "TG-610"),
    ("D4476", "TG-810"),
    ("D4478", "VG145,VG140,D715"),
    ("D4479", "VG130,D710"),
    ("D4480", "VG120,D705"),
    ("D4482", "VR310,D720"),
    ("D4484", "VR320,D725"),
    ("D4486", "VR330,D730"),
    ("D4488", "VG110,D700"),
    ("D4490", "SP-610UZ"),
    ("D4492", "SZ-10"),
    ("D4494", "SZ-20"),
    ("D4496", "SZ-30MR"),
    ("D4498", "SP-810UZ"),
    ("D4500", "SZ-11"),
    ("D4504", "TG-615"),
    ("D4508", "TG-620"),
    ("D4510", "TG-820"),
    ("D4512", "TG-1"),
    ("D4516", "SH-21"),
    ("D4519", "SZ-14"),
    ("D4520", "SZ-31MR"),
    ("D4521", "SH-25MR"),
    ("D4523", "SP-720UZ"),
    ("D4529", "VG170"),
    ("D4530", "VH210"),
    ("D4531", "XZ-2"),
    ("D4535", "SP-620UZ"),
    ("D4536", "TG-320"),
    ("D4537", "VR340,D750"),
    ("D4538", "VG160,X990,D745"),
    ("D4541", "SZ-12"),
    ("D4545", "VH410"),
    ("D4546", "XZ-10"),
    ("D4547", "TG-2"),
    ("D4548", "TG-830"),
    ("D4549", "TG-630"),
    ("D4550", "SH-50"),
    ("D4553", "SZ-16,DZ-105"),
    ("D4562", "SP-820UZ"),
    ("D4566", "SZ-15"),
    ("D4572", "STYLUS1"),
    ("D4574", "TG-3"),
    ("D4575", "TG-850"),
    ("D4579", "SP-100EE"),
    ("D4580", "SH-60"),
    ("D4581", "SH-1"),
    ("D4582", "TG-835"),
    ("D4585", "SH-2 / SH-3"),
    ("D4586", "TG-4"),
    ("D4587", "TG-860"),
    ("D4590", "TG-TRACKER"),
    ("D4591", "TG-870"),
    ("D4593", "TG-5"),
    ("D4603", "TG-6"),
    ("D4605", "TG-7"),
    ("D4809", "C2500L"),
    ("D4842", "E-10"),
    ("D4856", "C-1"),
    ("D4857", "C-1Z,D-150Z"),
    ("DCHC", "D500L"),
    ("DCHT", "D600L / D620L"),
    ("K0055", "AIR-A01"),
    ("S0003", "E-330"),
    ("S0004", "E-500"),
    ("S0009", "E-400"),
    ("S0010", "E-510"),
    ("S0011", "E-3"),
    ("S0013", "E-410"),
    ("S0016", "E-420"),
    ("S0017", "E-30"),
    ("S0018", "E-520"),
    ("S0019", "E-P1"),
    ("S0023", "E-620"),
    ("S0026", "E-P2"),
    ("S0027", "E-PL1"),
    ("S0029", "E-450"),
    ("S0030", "E-600"),
    ("S0032", "E-P3"),
    ("S0033", "E-5"),
    ("S0034", "E-PL2"),
    ("S0036", "E-M5"),
    ("S0038", "E-PL3"),
    ("S0039", "E-PM1"),
    ("S0040", "E-PL1s"),
    ("S0042", "E-PL5"),
    ("S0043", "E-PM2"),
    ("S0044", "E-P5"),
    ("S0045", "E-PL6"),
    ("S0046", "E-PL7"),
    ("S0047", "E-M1"),
    ("S0051", "E-M10"),
    ("S0052", "E-M5MarkII"),
    ("S0059", "E-M10MarkII"),
    ("S0061", "PEN-F"),
    ("S0065", "E-PL8"),
    ("S0067", "E-M1MarkII"),
    ("S0068", "E-M10MarkIII"),
    ("S0076", "E-PL9"),
    ("S0080", "E-M1X"),
    ("S0085", "E-PL10"),
    ("S0088", "E-M10MarkIV"),
    ("S0089", "E-M5MarkIII"),
    ("S0092", "E-M1MarkIII"),
    ("S0093", "E-P7"),
    ("S0094", "E-M10MarkIIIS"),
    ("S0095", "OM-1"),
    ("S0101", "OM-5"),
    ("S0121", "OM-1MarkII"),
    ("S0123", "OM-3"),
    ("S0130", "OM-5MarkII"),
    ("S0131", "PEN"),
    ("SR45", "D220"),
    ("SR55", "D320L"),
    ("SR83", "D340L"),
    ("SR85", "C830L,D340R"),
    ("SR852", "C860L,D360L"),
    ("SR872", "C900Z,D400Z"),
    ("SR874", "C960Z,D460Z"),
    ("SR951", "C2000Z"),
    ("SR952", "C21"),
    ("SR953", "C21T.commu"),
    ("SR954", "C2020Z"),
    ("SR955", "C990Z,D490Z"),
    ("SR956", "C211Z"),
    ("SR959", "C990ZS,D490Z"),
    ("SR95A", "C2100UZ"),
    ("SR971", "C100,D370"),
    ("SR973", "C2,D230"),
    ("SX151", "E100RS"),
    ("SX351", "C3000Z / C3030Z"),
    ("SX354", "C3040Z"),
    ("SX355", "C2040Z"),
    ("SX357", "C700UZ"),
    ("SX358", "C200Z,D510Z"),
    ("SX374", "C3100Z,C3020Z"),
    ("SX552", "C4040Z"),
    ("SX553", "C40Z,D40Z"),
    ("SX556", "C730UZ"),
    ("SX558", "C5050Z"),
    ("SX571", "C120,D380"),
    ("SX574", "C300Z,D550Z"),
    ("SX575", "C4100Z,C4000Z"),
    ("SX751", "X200,D560Z,C350Z"),
    ("SX752", "X300,D565Z,C450Z"),
    ("SX753", "C750UZ"),
    ("SX754", "C740UZ"),
    ("SX755", "C755UZ"),
    ("SX756", "C5060WZ"),
    ("SX757", "C8080WZ"),
    ("SX758", "X350,D575Z,C360Z"),
    ("SX759", "X400,D580Z,C460Z"),
    ("SX75A", "AZ-2ZOOM"),
    ("SX75B", "D595Z,C500Z"),
    ("SX75C", "X550,D545Z,C480Z"),
    ("SX75D", "IR-300"),
    ("SX75F", "C55Z,C5500Z"),
    ("SX75G", "C170,D425"),
    ("SX75J", "C180,D435"),
    ("SX771", "C760UZ"),
    ("SX772", "C770UZ"),
    ("SX773", "C745UZ"),
    ("SX774", "X250,D560Z,C350Z"),
    ("SX775", "X100,D540Z,C310Z"),
    ("SX776", "C460ZdelSol"),
    ("SX777", "C765UZ"),
    ("SX77A", "D555Z,C315Z"),
    ("SX851", "C7070WZ"),
    ("SX852", "C70Z,C7000Z"),
    ("SX853", "SP500UZ"),
    ("SX854", "SP310"),
    ("SX855", "SP350"),
    ("SX873", "SP320"),
    ("SX875", "FE180/X745"),
    ("SX876", "FE190/X750"),
];

/// Tags in Olympus AVI videos (very similar to Pentax::Junk2 tags)
pub static AVI: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(18, "Make", &[Format("string[24]")]),
        tag(44, "Model", &[Description("Camera Model Name"), Format("string[24]"), PrintText(OLYMPUS_CAMERA_TYPES)]),
        tag(94, "FNumber", &[Format("rational64u"), PrintConv(|v, _| print_f_number(v))]),
        tag(131, "DateTime1", &[Group2("Time"), Format("string[24]")]),
        tag(157, "DateTime2", &[Group2("Time"), Format("string[24]")]),
        tag(297, "ThumbInfo", &[SubTable(&THMB2)]),
    ],
    ..TableDef::binary("Olympus::AVI")
};

pub static OFF_ON: Names = &[(0, "Off"), (1, "On")];

/// ArtFilter, ArtFilterEffect and MagicFilter values.
pub static FILTERS: Names = &[
    (0, "Off"),
    (1, "Soft Focus"),
    (2, "Pop Art"),
    (3, "Pale & Light Color"),
    (4, "Light Tone"),
    (5, "Pin Hole"),
    (6, "Grainy Film"),
    (8, "Underwater"),
    (9, "Diorama"),
    (10, "Cross Process"),
    (12, "Fish Eye"),
    (13, "Drawing"),
    (14, "Gentle Sepia"),
    (15, "Pale & Light Color II"),
    (16, "Pop Art II"),
    (17, "Pin Hole II"),
    (18, "Pin Hole III"),
    (19, "Grainy Film II"),
    (20, "Dramatic Tone"),
    (21, "Punk"),
    (22, "Soft Focus 2"),
    (23, "Sparkle"),
    (24, "Watercolor"),
    (25, "Key Line"),
    (26, "Key Line II"),
    (27, "Miniature"),
    (28, "Reflection"),
    (29, "Fragmented"),
    (31, "Cross Process II"),
    (32, "Dramatic Tone II"),
    (33, "Watercolor I"),
    (34, "Watercolor II"),
    (35, "Diorama II"),
    (36, "Vintage"),
    (37, "Vintage II"),
    (38, "Vintage III"),
    (39, "Partial Color"),
    (40, "Partial Color II"),
    (41, "Partial Color III"),
    (42, "Bleach Bypass"),
    (43, "Bleach Bypass II"),
    (44, "Instant Film"),
];

pub static TONE_LEVEL_TYPE: Names = &[(-31999, "Highlights"), (-31998, "Shadows"), (-31997, "Midtones"), (0, "0")];

/// Olympus camera settings IFD.
pub static CAMERA_SETTINGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0000, "CameraSettingsVersion", &[
            Count(4),
            Writable("undef"),
            RawConv(|v, _| re!(r"\x00+$").replace(v, "")),
        ]),
        tag(0x0100, "PreviewImageValid", &[Writable("int32u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0101, "PreviewImageStart", &[
            Protected(2),
            Writable("int32u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(258),
            IsOffset,
        ]),
        tag(0x0102, "PreviewImageLength", &[
            Protected(2),
            Writable("int32u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(257),
        ]),
        tag(0x0200, "ExposureMode", &[
            Writable("int16u"),
            PrintMap(&[
                (1, "Manual"),
                (2, "Program"),
                (3, "Aperture-priority AE"),
                (4, "Shutter speed priority AE"),
                (5, "Program-shift"),
            ]),
        ]),
        tag(0x0201, "AELock", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x0202, "MeteringMode", &[
            Writable("int16u"),
            PrintMap(&[
                (2, "Center-weighted average"),
                (3, "Spot"),
                (5, "ESP"),
                (261, "Pattern+AF"),
                (515, "Spot+Highlight control"),
                (1027, "Spot+Shadow control"),
            ]),
        ]),
        tag(0x0203, "ExposureShift", &[Writable("rational64s")]),
        tag(0x0204, "NDFilter", &[PrintMap(OFF_ON)]),
        tag(0x0300, "MacroMode", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On"), (2, "Super Macro")])]),
        tag(0x0301, "FocusMode", &[
            Count(-1),
            Writable("int16u"),
            PrintConvs(&[
                Conv::Map(&[
                    (0, "Single AF"),
                    (1, "Sequential shooting AF"),
                    (2, "Continuous AF"),
                    (3, "Multi AF"),
                    (4, "Face Detect"),
                    (10, "MF"),
                ]),
                Conv::Lookup(&Lookup {
                    numbers: &[(0, "(none)")],
                    bits: Some(&[
                        (0, "S-AF"),
                        (2, "C-AF"),
                        (4, "MF"),
                        (5, "Face Detect"),
                        (6, "Imager AF"),
                        (7, "Live View Magnification Frame"),
                        (8, "AF sensor"),
                        (9, "Starry Sky AF"),
                    ]),
                    ..Lookup::EMPTY
                }),
            ]),
        ]),
        tag(0x0302, "FocusProcess", &[
            Count(-1),
            Writable("int16u"),
            PrintConvs(&[Conv::Map(&[(0, "AF Not Used"), (1, "AF Used")])]),
        ]),
        tag(0x0303, "AFSearch", &[Writable("int16u"), PrintMap(&[(0, "Not Ready"), (1, "Ready")])]),
        tag(0x0304, "AFAreas", &[Count(64), Writable("int32u"), PrintConv(|v, _| print_af_areas(v))]),
        tag(0x0305, "AFPointSelected", &[
            Count(5),
            Writable("rational64s"),
            ValueConv(|v, _| re!(r"\S* ").replace(v, "")),
            ValueConvInv(|v, _| cat!["undef ", v]),
            PrintConv(|v, _| {
                if v.contains("undef") {
                    return "n/a".into();
                }
                sprintf!("(%d%%,%d%%) (%d%%,%d%%)", v.words().map(|t| t * 100))
            }),
            PrintConvInv(|v, _| {
                if v == "n/a" {
                    return "undef undef undef undef".into();
                }
                let nums = re!(r"\d+(?:\.\d+)?").find_all(v);
                if nums.len() != 4 {
                    return Undef;
                }
                nums.map(|t| t / 100).join(" ")
            }),
        ]),
        tag(0x0306, "AFFineTune", &[Writable("int8u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x0307, "AFFineTuneAdj", &[Count(3), Writable("int16s")]),
        tag(0x0308, "FocusBracketStepSize", &[Writable("int8u")]),
        tag(0x0309, "AISubjectTrackingMode", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (256, "Motorsports; Object Not Found"),
                (257, "Motorsports; Racing Car Found"),
                (258, "Motorsports; Car Found"),
                (259, "Motorsports; Motorcyle Found"),
                (512, "Airplanes; Object Not Found"),
                (513, "Airplanes; Passenger/Transport Plane Found"),
                (514, "Airplanes; Small Plane/Fighter Jet Found"),
                (515, "Airplanes; Helicopter Found"),
                (768, "Trains; Object Not Found"),
                (769, "Trains; Object Found"),
                (1024, "Birds; Object Not Found"),
                (1025, "Birds; Object Found"),
                (1280, "Dogs & Cats; Object Not Found"),
                (1281, "Dogs & Cats; Object Found"),
                (1536, "Human; Object Not Found"),
                (1537, "Human; Object Found"),
            ]),
        ]),
        tag(0x030a, "AFTargetInfo", &[Format("undef"), Count(10), Writable("int16u"), SubTable(&AF_TARGET_INFO)]),
        tag(0x030b, "SubjectDetectInfo", &[
            Format("undef"),
            Count(11),
            Writable("int16u"),
            SubTable(&SUBJECT_DETECT_INFO),
        ]),
        tag(0x0400, "FlashMode", &[
            Writable("int16u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "Off")],
                bits: Some(&[
                    (0, "On"),
                    (1, "Fill-in"),
                    (2, "Red-eye"),
                    (3, "Slow-sync"),
                    (4, "Forced On"),
                    (5, "2nd Curtain"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x0401, "FlashExposureComp", &[Writable("rational64s")]),
        tag(0x0403, "FlashRemoteControl", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "Off"),
                (1, "Channel 1, Low"),
                (2, "Channel 2, Low"),
                (3, "Channel 3, Low"),
                (4, "Channel 4, Low"),
                (9, "Channel 1, Mid"),
                (0xa, "Channel 2, Mid"),
                (0xb, "Channel 3, Mid"),
                (0xc, "Channel 4, Mid"),
                (0x11, "Channel 1, High"),
                (0x12, "Channel 2, High"),
                (0x13, "Channel 3, High"),
                (0x14, "Channel 4, High"),
            ]),
        ]),
        tag(0x0404, "FlashControlMode", &[
            Count(-1),
            Writable("int16u"),
            PrintConvs(&[Conv::Map(&[(0, "Off"), (3, "TTL"), (4, "Auto"), (5, "Manual")])]),
        ]),
        tag(0x0405, "FlashIntensity", &[
            Count(-1),
            Writable("rational64s"),
            PrintLookup(&Lookup {
                texts: &[("undef undef undef", "n/a"), ("undef undef undef undef", "n/a (x4)")],
                other: Some(|v, _, _| v.clone()),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x0406, "ManualFlashStrength", &[
            Count(-1),
            Writable("rational64s"),
            PrintLookup(&Lookup {
                texts: &[("undef undef undef", "n/a"), ("undef undef undef undef", "n/a (x4)")],
                other: Some(|v, _, _| v.clone()),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x0500, "WhiteBalance2", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Auto"),
                (1, "Auto (Keep Warm Color Off)"),
                (16, "7500K (Fine Weather with Shade)"),
                (17, "6000K (Cloudy)"),
                (18, "5300K (Fine Weather)"),
                (20, "3000K (Tungsten light)"),
                (21, "3600K (Tungsten light-like)"),
                (22, "Auto Setup"),
                (23, "5500K (Flash)"),
                (33, "6600K (Daylight fluorescent)"),
                (34, "4500K (Neutral white fluorescent)"),
                (35, "4000K (Cool white fluorescent)"),
                (36, "White Fluorescent"),
                (48, "3600K (Tungsten light-like)"),
                (67, "Underwater"),
                (256, "One Touch WB 1"),
                (257, "One Touch WB 2"),
                (258, "One Touch WB 3"),
                (259, "One Touch WB 4"),
                (512, "Custom WB 1"),
                (513, "Custom WB 2"),
                (514, "Custom WB 3"),
                (515, "Custom WB 4"),
            ]),
        ]),
        tag(0x0501, "WhiteBalanceTemperature", &[
            Writable("int16u"),
            PrintConv(|v, _| v.truthy_or("Auto")),
            PrintConvInv(|v, _| if re!(r"^\d+$").is_match(v) { v.clone() } else { 0.into() }),
        ]),
        choice(id(0x0502), &[
            info("WhiteBalanceBracket", &[DataCondition(|cx| cx.count == "1"), Writable("int16s")]),
            info("WhiteBalanceFineTune", &[Count(2), Writable("int16s")]),
        ]),
        tag(0x0503, "CustomSaturation", &[
            Count(3),
            Writable("int16s"),
            PrintConv(|v, cx| {
                let [mut a, b, mut c] = v.first_words();
                if re!(r"^E-1\b").is_match(cx.model()) {
                    a -= &b;
                    c -= &b;
                    cat!["CS", a, " (min CS0, max CS", c, ")"]
                } else {
                    cat![a, " (min ", b, ", max ", c, ")"]
                }
            }),
        ]),
        tag(0x0504, "ModifiedSaturation", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "CM1 (Red Enhance)"),
                (2, "CM2 (Green Enhance)"),
                (3, "CM3 (Blue Enhance)"),
                (4, "CM4 (Skin Tones)"),
            ]),
        ]),
        tag(0x0505, "ContrastSetting", &[
            Count(3),
            Writable("int16s"),
            PrintConv(contrast_setting_print),
            PrintConvInv(|v, _| v.tr("-0-9 ", "", "dc")),
        ]),
        tag(0x0506, "SharpnessSetting", &[
            Count(3),
            Writable("int16s"),
            PrintConv(contrast_setting_print),
            PrintConvInv(|v, _| v.tr("-0-9 ", "", "dc")),
        ]),
        tag(0x0507, "ColorSpace", &[
            Writable("int16u"),
            PrintMap(&[(0, "sRGB"), (1, "Adobe RGB"), (2, "Pro Photo RGB")]),
        ]),
        tag(0x0509, "SceneMode", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Standard"),
                (6, "Auto"),
                (7, "Sport"),
                (8, "Portrait"),
                (9, "Landscape+Portrait"),
                (10, "Landscape"),
                (11, "Night Scene"),
                (12, "Self Portrait"),
                (13, "Panorama"),
                (14, "2 in 1"),
                (15, "Movie"),
                (16, "Landscape+Portrait"),
                (17, "Night+Portrait"),
                (18, "Indoor"),
                (19, "Fireworks"),
                (20, "Sunset"),
                (21, "Beauty Skin"),
                (22, "Macro"),
                (23, "Super Macro"),
                (24, "Food"),
                (25, "Documents"),
                (26, "Museum"),
                (27, "Shoot & Select"),
                (28, "Beach & Snow"),
                (29, "Self Protrait+Timer"),
                (30, "Candle"),
                (31, "Available Light"),
                (32, "Behind Glass"),
                (33, "My Mode"),
                (34, "Pet"),
                (35, "Underwater Wide1"),
                (36, "Underwater Macro"),
                (37, "Shoot & Select1"),
                (38, "Shoot & Select2"),
                (39, "High Key"),
                (40, "Digital Image Stabilization"),
                (41, "Auction"),
                (42, "Beach"),
                (43, "Snow"),
                (44, "Underwater Wide2"),
                (45, "Low Key"),
                (46, "Children"),
                (47, "Vivid"),
                (48, "Nature Macro"),
                (49, "Underwater Snapshot"),
                (50, "Shooting Guide"),
                (54, "Face Portrait"),
                (57, "Bulb"),
                (59, "Smile Shot"),
                (60, "Quick Shutter"),
                (63, "Slow Shutter"),
                (64, "Bird Watching"),
                (65, "Multiple Exposure"),
                (66, "e-Portrait"),
                (67, "Soft Background Shot"),
                (142, "Hand-held Starlight"),
                (154, "HDR"),
                (197, "Panning"),
                (203, "Light Trails"),
                (204, "Backlight HDR"),
                (205, "Silent"),
                (206, "Multi Focus Shot"),
            ]),
        ]),
        tag(0x050a, "NoiseReduction", &[
            Writable("int16u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "(none)")],
                bits: Some(&[
                    (0, "Noise Reduction"),
                    (1, "Noise Filter"),
                    (2, "Noise Filter (ISO Boost)"),
                    (3, "Auto"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x050b, "DistortionCorrection", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x050c, "ShadingCompensation", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x050d, "CompressionFactor", &[Writable("rational64u")]),
        tag(0x050f, "Gradation", &[
            Count(-1),
            Writable("int16s"),
            Set("Relist", Data::Items(&[Data::Items(&[Data::Int(0), Data::Int(1), Data::Int(2)]), Data::Int(3)])),
            PrintConvs(&[
                Conv::Text(&[("-1 -1 1", "Low Key"), ("0 -1 1", "Normal"), ("0 0 0", "n/a"), ("1 -1 1", "High Key")]),
                Conv::Map(&[(0, "User-Selected"), (1, "Auto-Override")]),
            ]),
        ]),
        tag(0x0520, "PictureMode", &[
            Count(-1),
            Writable("int16u"),
            PrintConvs(&[Conv::Map(&[
                (1, "Vivid"),
                (2, "Natural"),
                (3, "Muted"),
                (4, "Portrait"),
                (5, "i-Enhance"),
                (6, "e-Portrait"),
                (7, "Color Creator"),
                (8, "Underwater"),
                (9, "Color Profile 1"),
                (10, "Color Profile 2"),
                (11, "Color Profile 3"),
                (12, "Monochrome Profile 1"),
                (13, "Monochrome Profile 2"),
                (14, "Monochrome Profile 3"),
                (17, "Art Mode"),
                (18, "Monochrome Profile 4"),
                (256, "Monotone"),
                (512, "Sepia"),
            ])]),
        ]),
        tag(0x0521, "PictureModeSaturation", &[
            Count(3),
            Writable("int16s"),
            PrintConv(contrast_setting_print),
            PrintConvInv(|v, _| v.tr("-0-9 ", "", "dc")),
        ]),
        tag(0x0522, "PictureModeHue", &[Unknown, Writable("int16s")]),
        tag(0x0523, "PictureModeContrast", &[
            Count(3),
            Writable("int16s"),
            PrintConv(contrast_setting_print),
            PrintConvInv(|v, _| v.tr("-0-9 ", "", "dc")),
        ]),
        tag(0x0524, "PictureModeSharpness", &[
            Count(3),
            Writable("int16s"),
            PrintConv(contrast_setting_print),
            PrintConvInv(|v, _| v.tr("-0-9 ", "", "dc")),
        ]),
        tag(0x0525, "PictureModeBWFilter", &[
            Writable("int16s"),
            PrintMap(&[(0, "n/a"), (1, "Neutral"), (2, "Yellow"), (3, "Orange"), (4, "Red"), (5, "Green")]),
        ]),
        tag(0x0526, "PictureModeTone", &[
            Writable("int16s"),
            PrintMap(&[(0, "n/a"), (1, "Neutral"), (2, "Sepia"), (3, "Blue"), (4, "Purple"), (5, "Green")]),
        ]),
        tag(0x0527, "NoiseFilter", &[
            Count(3),
            Writable("int16s"),
            PrintText(&[
                ("-1 -2 1", "Low"),
                ("-2 -2 1", "Off"),
                ("0 -2 1", "Standard"),
                ("0 0 0", "n/a"),
                ("1 -2 1", "High"),
            ]),
        ]),
        tag(0x0529, "ArtFilter", &[Count(4), Writable("int16u"), PrintConvs(&[Conv::Map(FILTERS)])]),
        tag(0x052c, "MagicFilter", &[Count(4), Writable("int16u"), PrintConvs(&[Conv::Map(FILTERS)])]),
        tag(0x052d, "PictureModeEffect", &[
            Count(3),
            Writable("int16s"),
            PrintText(&[("-1 -1 1", "Low"), ("0 -1 1", "Standard"), ("0 0 0", "n/a"), ("1 -1 1", "High")]),
        ]),
        tag(0x052e, "ToneLevel", &[PrintConvs(&[
            Conv::Map(TONE_LEVEL_TYPE),
            Conv::None,
            Conv::None,
            Conv::None,
            Conv::Map(TONE_LEVEL_TYPE),
            Conv::None,
            Conv::None,
            Conv::None,
            Conv::Map(TONE_LEVEL_TYPE),
            Conv::None,
            Conv::None,
            Conv::None,
            Conv::Map(TONE_LEVEL_TYPE),
            Conv::None,
            Conv::None,
            Conv::None,
            Conv::Map(TONE_LEVEL_TYPE),
            Conv::None,
            Conv::None,
            Conv::None,
            Conv::Map(TONE_LEVEL_TYPE),
            Conv::None,
            Conv::None,
            Conv::None,
            Conv::Map(TONE_LEVEL_TYPE),
            Conv::None,
            Conv::None,
            Conv::None,
        ])]),
        tag(0x052f, "ArtFilterEffect", &[
            Count(20),
            Writable("int16u"),
            PrintHex,
            PrintConvs(&[
                Conv::Map(FILTERS),
                Conv::None,
                Conv::None,
                Conv::Func(|v, _| cat!["Partial Color ", v]),
                Conv::Map(&[
                    (0, "No Effect"),
                    (0x8010, "Star Light"),
                    (0x8020, "Pin Hole"),
                    (0x8030, "Frame"),
                    (0x8040, "Soft Focus"),
                    (0x8050, "White Edge"),
                    (0x8060, "B&W"),
                    (0x8080, "Blur Top and Bottom"),
                    (0x8081, "Blur Left and Right"),
                ]),
                Conv::None,
                Conv::Map(&[
                    (0, "No Color Filter"),
                    (1, "Yellow Color Filter"),
                    (2, "Orange Color Filter"),
                    (3, "Red Color Filter"),
                    (4, "Green Color Filter"),
                ]),
            ]),
        ]),
        tag(0x0532, "ColorCreatorEffect", &[
            Count(6),
            Writable("int16s"),
            PrintConvs(&[
                Conv::Func(|v, _| cat!["Color ", v]),
                Conv::None,
                Conv::None,
                Conv::Func(|v, _| cat!["Strength ", v]),
                Conv::None,
                Conv::None,
            ]),
        ]),
        tag(0x0537, "MonochromeProfileSettings", &[
            Count(6),
            Writable("int16s"),
            PrintConvs(&[
                Conv::Map(&[
                    (0, "No Filter"),
                    (1, "Yellow Filter"),
                    (2, "Orange Filter"),
                    (3, "Red Filter"),
                    (4, "Magenta Filter"),
                    (5, "Blue Filter"),
                    (6, "Cyan Filter"),
                    (7, "Green Filter"),
                    (8, "Yellow-green Filter"),
                ]),
                Conv::None,
                Conv::None,
                Conv::Func(|v, _| cat!["Strength ", v]),
                Conv::None,
                Conv::None,
            ]),
        ]),
        tag(0x0538, "FilmGrainEffect", &[
            Writable("int16s"),
            PrintMap(&[(0, "Off"), (1, "Low"), (2, "Medium"), (3, "High")]),
        ]),
        tag(0x0539, "ColorProfileSettings", &[
            Count(14),
            Writable("int16s"),
            PrintConvs(&[
                Conv::Func(|v, _| cat!["Min ", v]),
                Conv::Func(|v, _| cat!["Max ", v]),
                Conv::Func(|v, _| cat!["Yellow ", v]),
                Conv::Func(|v, _| cat!["Orange ", v]),
                Conv::Func(|v, _| cat!["Orange-red ", v]),
                Conv::Func(|v, _| cat!["Red ", v]),
                Conv::Func(|v, _| cat!["Magenta ", v]),
                Conv::Func(|v, _| cat!["Violet ", v]),
                Conv::Func(|v, _| cat!["Blue ", v]),
                Conv::Func(|v, _| cat!["Blue-cyan ", v]),
                Conv::Func(|v, _| cat!["Cyan ", v]),
                Conv::Func(|v, _| cat!["Green-cyan ", v]),
                Conv::Func(|v, _| cat!["Green ", v]),
                Conv::Func(|v, _| cat!["Yellow-green ", v]),
            ]),
        ]),
        tag(0x053a, "MonochromeVignetting", &[Writable("int16s")]),
        tag(0x053b, "MonochromeColor", &[
            Writable("int16s"),
            PrintMap(&[(0, "(none)"), (1, "Normal"), (2, "Sepia"), (3, "Blue"), (4, "Purple"), (5, "Green")]),
        ]),
        tag(0x0600, "DriveMode", &[Count(-1), Writable("int16u"), PrintConv(drive_mode)]),
        tag(0x0601, "PanoramaMode", &[
            Writable("int16u"),
            PrintConv(|v, _| {
                let directions = [(1, "Left to Right"), (2, "Right to Left"), (3, "Bottom to Top"), (4, "Top to Bottom")];
                let [direction, shot] = v.first_words();
                if direction.truthy() { cat![name_or_unknown(&directions, &direction), ", Shot ", shot] } else { "Off".into() }
            }),
        ]),
        tag(0x0603, "ImageQuality2", &[
            Writable("int16u"),
            PrintMap(&[(1, "SQ"), (2, "HQ"), (3, "SHQ"), (4, "RAW"), (5, "SQ (5)")]),
        ]),
        tag(0x0604, "ImageStabilization", &[
            Writable("int32u"),
            DataMember("ImageStabilization"),
            RawConv(|v, cx| cx.keep("ImageStabilization", v)),
            PrintMap(&[
                (0, "Off"),
                (1, "On, S-IS1 (All Direction Shake IS)"),
                (2, "On, S-IS2 (Vertical Shake IS)"),
                (3, "On, S-IS3 (Horizontal Shake IS)"),
                (4, "On, S-IS Auto"),
            ]),
        ]),
        tag(0x0804, "StackedImage", &[
            Count(2),
            Writable("int32u"),
            PrintLookup(&Lookup {
                texts: &[
                    ("0 0", "No"),
                    ("1 *", "Live Composite (* images)"),
                    ("11 12", "Hand-held high resolution (11 12)"),
                    ("11 16", "Hand-held high resolution (11 16)"),
                    ("13 2", "GND2 (1EV)"),
                    ("13 4", "GND4 (2EV)"),
                    ("13 8", "GND8 (3EV)"),
                    ("3 16", "ND16 (4EV)"),
                    ("3 2", "ND2 (1EV)"),
                    ("3 32", "ND32 (5EV)"),
                    ("3 4", "ND4 (2EV)"),
                    ("3 64", "ND64 (6EV)"),
                    ("3 8", "ND8 (3EV)"),
                    ("4 *", "Live Time/Bulb (* images)"),
                    ("5 4", "HDR1"),
                    ("6 4", "HDR2"),
                    ("8 8", "Tripod high resolution"),
                    ("9 *", "Focus-stacked (* images)"),
                ],
                other: Some(stacked_image),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x0821, "ISOAutoSettings", &[
            Count(2),
            Writable("int16u"),
            PrintConvs(&[
                Conv::Map(&[
                    (0, "n/a"),
                    (1536, "200"),
                    (1621, "250"),
                    (1706, "320"),
                    (1792, "400"),
                    (1877, "500"),
                    (1962, "640"),
                    (2048, "800"),
                    (2133, "1000"),
                    (2218, "1250"),
                    (2304, "1600"),
                    (2389, "2000"),
                    (2474, "2500"),
                    (2560, "3200"),
                    (2645, "4000"),
                    (2730, "5000"),
                    (2816, "6400"),
                    (2901, "8000"),
                    (2986, "10000"),
                    (3072, "12800"),
                    (3157, "16000"),
                    (3242, "20000"),
                    (3328, "25600"),
                    (3413, "32000"),
                    (3498, "40000"),
                    (3584, "51200"),
                    (3669, "64000"),
                    (3754, "80000"),
                    (3840, "102400"),
                ]),
                Conv::Map(&[
                    (0, "n/a"),
                    (1536, "200"),
                    (1621, "250"),
                    (1706, "320"),
                    (1792, "400"),
                    (1877, "500"),
                    (1962, "640"),
                    (2048, "800"),
                    (2133, "1000"),
                    (2218, "1250"),
                    (2304, "1600"),
                    (2389, "2000"),
                    (2474, "2500"),
                    (2560, "3200"),
                    (2645, "4000"),
                    (2730, "5000"),
                    (2816, "6400"),
                    (2901, "8000"),
                    (2986, "10000"),
                    (3072, "12800"),
                    (3157, "16000"),
                    (3242, "20000"),
                    (3328, "25600"),
                    (3413, "32000"),
                    (3498, "40000"),
                    (3584, "51200"),
                    (3669, "64000"),
                    (3754, "80000"),
                    (3840, "102400"),
                ]),
            ]),
        ]),
        tag(0x0900, "ManometerPressure", &[
            Writable("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| cat![v, " kPa"]),
            PrintConvInv(|v, _| re!("(?i) ?kPa").replace(v, "")),
        ]),
        tag(0x0901, "ManometerReading", &[
            Count(2),
            Writable("int32s"),
            ValueConv(|v, _| v.words().map(|t| t / 10).join(" ")),
            ValueConvInv(|v, _| v.words().map(|t| t * 10).join(" ")),
            PrintConv(|v, _| re!(r"(\S+) (\S+)").replace(v, "$1 m, $2 ft")),
            PrintConvInv(|v, _| re!("(?i) ?(m|ft)").replace_all(v, "")),
        ]),
        tag(0x0902, "ExtendedWBDetect", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x0903, "RollAngle", &[
            Count(2),
            Writable("int16s"),
            ValueConv(|v, _| if let Some(v) = re!(" 1$").changed(v, "") { -v / 10 } else { "n/a".into() }),
            ValueConvInv(|v, _| if let Some(v) = float(v) { sprintf!("%.0f 1", -v * 10) } else { "0 0".into() }),
        ]),
        tag(0x0904, "PitchAngle", &[
            Count(2),
            Writable("int16s"),
            ValueConv(|v, _| if let Some(v) = re!(" 1$").changed(v, "") { v / 10 } else { "n/a".into() }),
            ValueConvInv(|v, _| if let Some(v) = float(v) { sprintf!("%.0f 1", v * 10) } else { "0 0".into() }),
        ]),
        tag(0x0908, "DateTimeUTC", &[
            Group2("Time"),
            Writable("string"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
    ],
    ..TableDef::new("Olympus::CameraSettings")
};

/// Lookup for Olympus LensType values (as of ExifTool 9.15, this was the complete list of chipped lenses at
/// www.four-thirds.org)
pub static OLYMPUS_LENS_TYPES: TextNames = &[
    ("0 00 00", "None"),
    ("0 01 00", "Olympus Zuiko Digital ED 50mm F2.0 Macro"),
    ("0 01 01", "Olympus Zuiko Digital 40-150mm F3.5-4.5"),
    ("0 01 10", "Olympus M.Zuiko Digital ED 14-42mm F3.5-5.6"),
    ("0 02 00", "Olympus Zuiko Digital ED 150mm F2.0"),
    ("0 02 10", "Olympus M.Zuiko Digital 17mm F2.8 Pancake"),
    ("0 03 00", "Olympus Zuiko Digital ED 300mm F2.8"),
    ("0 03 10", "Olympus M.Zuiko Digital ED 14-150mm F4.0-5.6 [II]"),
    ("0 04 10", "Olympus M.Zuiko Digital ED 9-18mm F4.0-5.6"),
    ("0 05 00", "Olympus Zuiko Digital 14-54mm F2.8-3.5"),
    ("0 05 01", "Olympus Zuiko Digital Pro ED 90-250mm F2.8"),
    ("0 05 10", "Olympus M.Zuiko Digital ED 14-42mm F3.5-5.6 L"),
    ("0 06 00", "Olympus Zuiko Digital ED 50-200mm F2.8-3.5"),
    ("0 06 01", "Olympus Zuiko Digital ED 8mm F3.5 Fisheye"),
    ("0 06 10", "Olympus M.Zuiko Digital ED 40-150mm F4.0-5.6"),
    ("0 07 00", "Olympus Zuiko Digital 11-22mm F2.8-3.5"),
    ("0 07 01", "Olympus Zuiko Digital 18-180mm F3.5-6.3"),
    ("0 07 10", "Olympus M.Zuiko Digital ED 12mm F2.0"),
    ("0 08 01", "Olympus Zuiko Digital 70-300mm F4.0-5.6"),
    ("0 08 10", "Olympus M.Zuiko Digital ED 75-300mm F4.8-6.7"),
    ("0 09 10", "Olympus M.Zuiko Digital 14-42mm F3.5-5.6 II"),
    ("0 10 01", "Kenko Tokina Reflex 300mm F6.3 MF Macro"),
    ("0 10 10", "Olympus M.Zuiko Digital ED 12-50mm F3.5-6.3 EZ"),
    ("0 11 10", "Olympus M.Zuiko Digital 45mm F1.8"),
    ("0 12 10", "Olympus M.Zuiko Digital ED 60mm F2.8 Macro"),
    ("0 13 10", "Olympus M.Zuiko Digital 14-42mm F3.5-5.6 II R"),
    ("0 14 10", "Olympus M.Zuiko Digital ED 40-150mm F4.0-5.6 R"),
    ("0 15 00", "Olympus Zuiko Digital ED 7-14mm F4.0"),
    ("0 15 10", "Olympus M.Zuiko Digital ED 75mm F1.8"),
    ("0 16 10", "Olympus M.Zuiko Digital 17mm F1.8"),
    ("0 17 00", "Olympus Zuiko Digital Pro ED 35-100mm F2.0"),
    ("0 18 00", "Olympus Zuiko Digital 14-45mm F3.5-5.6"),
    ("0 18 10", "Olympus M.Zuiko Digital ED 75-300mm F4.8-6.7 II"),
    ("0 19 10", "Olympus M.Zuiko Digital ED 12-40mm F2.8 Pro"),
    ("0 20 00", "Olympus Zuiko Digital 35mm F3.5 Macro"),
    ("0 20 10", "Olympus M.Zuiko Digital ED 40-150mm F2.8 Pro"),
    ("0 21 10", "Olympus M.Zuiko Digital ED 14-42mm F3.5-5.6 EZ"),
    ("0 22 00", "Olympus Zuiko Digital 17.5-45mm F3.5-5.6"),
    ("0 22 10", "Olympus M.Zuiko Digital 25mm F1.8"),
    ("0 23 00", "Olympus Zuiko Digital ED 14-42mm F3.5-5.6"),
    ("0 23 10", "Olympus M.Zuiko Digital ED 7-14mm F2.8 Pro"),
    ("0 24 00", "Olympus Zuiko Digital ED 40-150mm F4.0-5.6"),
    ("0 24 10", "Olympus M.Zuiko Digital ED 300mm F4.0 IS Pro"),
    ("0 25 10", "Olympus M.Zuiko Digital ED 8mm F1.8 Fisheye Pro"),
    ("0 26 10", "Olympus M.Zuiko Digital ED 12-100mm F4.0 IS Pro"),
    ("0 27 10", "Olympus M.Zuiko Digital ED 30mm F3.5 Macro"),
    ("0 28 10", "Olympus M.Zuiko Digital ED 25mm F1.2 Pro"),
    ("0 29 10", "Olympus M.Zuiko Digital ED 17mm F1.2 Pro"),
    ("0 30 00", "Olympus Zuiko Digital ED 50-200mm F2.8-3.5 SWD"),
    ("0 30 10", "Olympus M.Zuiko Digital ED 45mm F1.2 Pro"),
    ("0 31 00", "Olympus Zuiko Digital ED 12-60mm F2.8-4.0 SWD"),
    ("0 32 00", "Olympus Zuiko Digital ED 14-35mm F2.0 SWD"),
    ("0 32 10", "Olympus M.Zuiko Digital ED 12-200mm F3.5-6.3"),
    ("0 33 00", "Olympus Zuiko Digital 25mm F2.8"),
    ("0 33 10", "Olympus M.Zuiko Digital 150-400mm F4.5 TC1.25x IS Pro"),
    ("0 34 00", "Olympus Zuiko Digital ED 9-18mm F4.0-5.6"),
    ("0 34 10", "Olympus M.Zuiko Digital ED 12-45mm F4.0 Pro"),
    ("0 35 00", "Olympus Zuiko Digital 14-54mm F2.8-3.5 II"),
    ("0 35 10", "Olympus M.Zuiko 100-400mm F5.0-6.3"),
    ("0 36 10", "Olympus M.Zuiko Digital ED 8-25mm F4 Pro"),
    ("0 37 10", "Olympus M.Zuiko Digital ED 40-150mm F4.0 Pro"),
    ("0 38 10", "Olympus M.Zuiko Digital ED 20mm F1.4 Pro"),
    ("0 39 10", "Olympus M.Zuiko Digital ED 90mm F3.5 Macro IS Pro"),
    ("0 40 10", "Olympus M.Zuiko Digital ED 150-600mm F5.0-6.3"),
    ("0 41 10", "OM System M.Zuiko Digital ED 50-200mm F2.8 IS Pro"),
    ("1 01 00", "Sigma 18-50mm F3.5-5.6 DC"),
    ("1 01 10", "Sigma 30mm F2.8 EX DN"),
    ("1 02 00", "Sigma 55-200mm F4.0-5.6 DC"),
    ("1 02 10", "Sigma 19mm F2.8 EX DN"),
    ("1 03 00", "Sigma 18-125mm F3.5-5.6 DC"),
    ("1 03 10", "Sigma 30mm F2.8 DN | A"),
    ("1 04 00", "Sigma 18-125mm F3.5-5.6 DC"),
    ("1 04 10", "Sigma 19mm F2.8 DN | A"),
    ("1 05 00", "Sigma 30mm F1.4 EX DC HSM"),
    ("1 05 10", "Sigma 60mm F2.8 DN | A"),
    ("1 06 00", "Sigma APO 50-500mm F4.0-6.3 EX DG HSM"),
    ("1 06 10", "Sigma 30mm F1.4 DC DN | C"),
    ("1 07 00", "Sigma Macro 105mm F2.8 EX DG"),
    ("1 07 10", "Sigma 16mm F1.4 DC DN | C (017)"),
    ("1 08 00", "Sigma APO Macro 150mm F2.8 EX DG HSM"),
    ("1 09 00", "Sigma 18-50mm F2.8 EX DC Macro"),
    ("1 10 00", "Sigma 24mm F1.8 EX DG Aspherical Macro"),
    ("1 11 00", "Sigma APO 135-400mm F4.5-5.6 DG"),
    ("1 12 00", "Sigma APO 300-800mm F5.6 EX DG HSM"),
    ("1 13 00", "Sigma 30mm F1.4 EX DC HSM"),
    ("1 14 00", "Sigma APO 50-500mm F4.0-6.3 EX DG HSM"),
    ("1 15 00", "Sigma 10-20mm F4.0-5.6 EX DC HSM"),
    ("1 16 00", "Sigma APO 70-200mm F2.8 II EX DG Macro HSM"),
    ("1 17 00", "Sigma 50mm F1.4 EX DG HSM"),
    ("2 01 00", "Leica D Vario Elmarit 14-50mm F2.8-3.5 Asph."),
    ("2 01 10", "Lumix G Vario 14-45mm F3.5-5.6 Asph. Mega OIS"),
    ("2 02 00", "Leica D Summilux 25mm F1.4 Asph."),
    ("2 02 10", "Lumix G Vario 45-200mm F4.0-5.6 Mega OIS"),
    ("2 03 00", "Leica D Vario Elmar 14-50mm F3.8-5.6 Asph. Mega OIS"),
    ("2 03 01", "Leica D Vario Elmar 14-50mm F3.8-5.6 Asph."),
    ("2 03 10", "Lumix G Vario HD 14-140mm F4.0-5.8 Asph. Mega OIS"),
    ("2 04 00", "Leica D Vario Elmar 14-150mm F3.5-5.6"),
    ("2 04 10", "Lumix G Vario 7-14mm F4.0 Asph."),
    ("2 05 10", "Lumix G 20mm F1.7 Asph."),
    ("2 06 10", "Leica DG Macro-Elmarit 45mm F2.8 Asph. Mega OIS"),
    ("2 07 10", "Lumix G Vario 14-42mm F3.5-5.6 Asph. Mega OIS"),
    ("2 08 10", "Lumix G Fisheye 8mm F3.5"),
    ("2 09 10", "Lumix G Vario 100-300mm F4.0-5.6 Mega OIS"),
    ("2 10 10", "Lumix G 14mm F2.5 Asph."),
    ("2 11 10", "Lumix G 12.5mm F12 3D"),
    ("2 12 10", "Leica DG Summilux 25mm F1.4 Asph."),
    ("2 13 10", "Lumix G X Vario PZ 45-175mm F4.0-5.6 Asph. Power OIS"),
    ("2 14 10", "Lumix G X Vario PZ 14-42mm F3.5-5.6 Asph. Power OIS"),
    ("2 15 10", "Lumix G X Vario 12-35mm F2.8 Asph. Power OIS"),
    ("2 16 10", "Lumix G Vario 45-150mm F4.0-5.6 Asph. Mega OIS"),
    ("2 17 10", "Lumix G X Vario 35-100mm F2.8 Power OIS"),
    ("2 18 10", "Lumix G Vario 14-42mm F3.5-5.6 II Asph. Mega OIS"),
    ("2 19 10", "Lumix G Vario 14-140mm F3.5-5.6 Asph. Power OIS"),
    ("2 20 10", "Lumix G Vario 12-32mm F3.5-5.6 Asph. Mega OIS"),
    ("2 21 10", "Leica DG Nocticron 42.5mm F1.2 Asph. Power OIS"),
    ("2 22 10", "Leica DG Summilux 15mm F1.7 Asph."),
    ("2 23 10", "Lumix G Vario 35-100mm F4.0-5.6 Asph. Mega OIS"),
    ("2 24 10", "Lumix G Macro 30mm F2.8 Asph. Mega OIS"),
    ("2 25 10", "Lumix G 42.5mm F1.7 Asph. Power OIS"),
    ("2 26 10", "Lumix G 25mm F1.7 Asph."),
    ("2 27 10", "Leica DG Vario-Elmar 100-400mm F4.0-6.3 Asph. Power OIS"),
    ("2 28 10", "Lumix G Vario 12-60mm F3.5-5.6 Asph. Power OIS"),
    ("2 29 10", "Leica DG Summilux 12mm F1.4 Asph."),
    ("2 30 10", "Leica DG Vario-Elmarit 12-60mm F2.8-4 Asph. Power OIS"),
    ("2 31 10", "Lumix G Vario 45-200mm F4.0-5.6 II"),
    ("2 32 10", "Lumix G Vario 100-300mm F4.0-5.6 II"),
    ("2 33 10", "Lumix G X Vario 12-35mm F2.8 II Asph. Power OIS"),
    ("2 34 10", "Lumix G Vario 35-100mm F2.8 II"),
    ("2 35 10", "Leica DG Vario-Elmarit 8-18mm F2.8-4 Asph."),
    ("2 36 10", "Leica DG Elmarit 200mm F2.8 Power OIS"),
    ("2 37 10", "Leica DG Vario-Elmarit 50-200mm F2.8-4 Asph. Power OIS"),
    ("2 38 10", "Leica DG Vario-Summilux 10-25mm F1.7 Asph."),
    ("2 39 10", "Leica DG Summilux 25mm F1.4 II Asph."),
    ("2 40 10", "Leica DG Vario-Summilux 25-50mm F1.7 Asph."),
    ("2 41 10", "Leica DG Summilux 9mm F1.7 Asph."),
    ("24 01 10", "Venus Optics Laowa 50mm F2.8 2x Macro"),
    ("247 03 10", "LAOWA C&D-Dreamer MFT 7.5mm F2.0"),
    ("247 10 10", "LAOWA C&D-Dreamer MFT 6.0mm F2.0"),
    ("3 01 00", "Leica D Vario Elmarit 14-50mm F2.8-3.5 Asph."),
    ("3 02 00", "Leica D Summilux 25mm F1.4 Asph."),
    ("5 01 10", "Tamron 14-150mm F3.5-5.8 Di III"),
    ("65522 02 10", "Xiaoyi 42.5mm F1.8"),
];

/// Olympus composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Camera"],
    tags: &[
        key("ExtenderStatus", "", &[
            Require(&[(0, "Olympus:Extender"), (1, "Olympus:LensType"), (2, "MaxApertureValue")]),
            ValueConv(|_, cx| extender_status(&cx.val[0], &cx.prt[1], &cx.val[2]).into()),
            PrintMap(&[(0, "Not attached"), (1, "Attached"), (2, "Removed")]),
        ]),
        key("LensType", "", &[
            Require(&[(0, "LensTypeMake"), (1, "LensTypeModel")]),
            ValueConv(|_, cx| cat![cx.val[0], " ", cx.val[1]]),
            PrintText(OLYMPUS_LENS_TYPES),
        ]),
        key("ZoomedPreviewImage", "", &[
            Group2("Preview"),
            Require(&[(0, "ZoomedPreviewStart"), (1, "ZoomedPreviewLength")]),
            RawConv(|v, cx| cx.image(v, "ZoomedPreviewImage")),
        ]),
    ],
    ..TableDef::new("Olympus::Composite")
};

/// DSS information written by Olympus voice recorders.
pub static DSS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Audio"],
    first_entry: Some(0),
    tags: &[
        tag(12, "Model", &[Format("string[16]")]),
        tag(38, "StartTime", &[
            Group2("Time"),
            Format("string[12]"),
            ValueConv(|v, _| re!(r"(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})").replace(v, "20$1:$2:$3 $4:$5:$6")),
            PrintConv(print_date),
        ]),
        tag(50, "EndTime", &[
            Group2("Time"),
            Format("string[12]"),
            ValueConv(|v, _| re!(r"(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})").replace(v, "20$1:$2:$3 $4:$5:$6")),
            PrintConv(print_date),
        ]),
        tag(62, "Duration", &[
            Format("string[6]"),
            ValueConv(|v, _| {
                if let Some(c) = re!(r"(\d{2})(\d{2})(\d{2})").captures(v) {
                    (&c[1] * 60 + &c[2]) * 60 + &c[3]
                } else {
                    Undef
                }
            }),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(798, "Comment", &[Format("string[100]")]),
    ],
    ..TableDef::binary("Olympus::DSS")
};

/// Olympus Equipment IFD.
pub static EQUIPMENT: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0000, "EquipmentVersion", &[
            Count(4),
            Writable("undef"),
            RawConv(|v, _| re!(r"\x00+$").replace(v, "")),
        ]),
        tag(0x0100, "CameraType2", &[Count(6), Writable("string"), PrintText(OLYMPUS_CAMERA_TYPES)]),
        tag(0x0101, "SerialNumber", &[
            Count(32),
            Writable("string"),
            PrintConv(|v, _| re!(r"\s+$").replace(v, "")),
            PrintConvInv(|v, _| pack!("A31", v)),
        ]),
        tag(0x0102, "InternalSerialNumber", &[Count(32), Writable("string")]),
        tag(0x0103, "FocalPlaneDiagonal", &[
            Writable("rational64u"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(0x0104, "BodyFirmwareVersion", &[
            Writable("int32u"),
            PrintConv(body_firmware_version_print),
            PrintConvInv(body_firmware_version_print_inv),
        ]),
        tag(0x0201, "LensType", &[
            Count(6),
            Writable("int8u"),
            ValueConv(|v, _| {
                let a = v.words();
                sprintf!("%x %.2x %.2x", list![a[0], a[2], a[3]])
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![hex(&a[0]), " 0 ", hex(&a[1]), " ", hex(&a[2]), " 0 0"]
            }),
            PrintText(OLYMPUS_LENS_TYPES),
        ]),
        tag(0x0202, "LensSerialNumber", &[
            Count(32),
            Writable("string"),
            PrintConv(|v, _| re!(r"\s+$").replace(v, "")),
            PrintConvInv(|v, _| pack!("A31", v)),
        ]),
        tag(0x0203, "LensModel", &[Writable("string")]),
        tag(0x0204, "LensFirmwareVersion", &[
            Writable("int32u"),
            PrintConv(body_firmware_version_print),
            PrintConvInv(body_firmware_version_print_inv),
        ]),
        tag(0x0205, "MaxApertureAtMinFocal", &[
            Writable("int16u"),
            ValueConv(|v, _| if v.truthy() { pow(sqrt(2), v / 256) } else { 0.into() }),
            ValueConvInv(|v, _| if v > 0 { int(512 * ln(v) / LN_2 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0206, "MaxApertureAtMaxFocal", &[
            Writable("int16u"),
            ValueConv(|v, _| if v.truthy() { pow(sqrt(2), v / 256) } else { 0.into() }),
            ValueConvInv(|v, _| if v > 0 { int(512 * ln(v) / LN_2 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0207, "MinFocalLength", &[Writable("int16u")]),
        tag(0x0208, "MaxFocalLength", &[Writable("int16u")]),
        tag(0x020a, "MaxAperture", &[
            Writable("int16u"),
            ValueConv(|v, _| if v.truthy() { pow(sqrt(2), v / 256) } else { 0.into() }),
            ValueConvInv(|v, _| if v > 0 { int(512 * ln(v) / LN_2 + 0.5) } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x020b, "LensProperties", &[
            Writable("int16u"),
            PrintConv(|v, _| sprintf!("0x%x", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0301, "Extender", &[
            Count(6),
            Writable("int8u"),
            ValueConv(|v, _| {
                let a = v.words();
                sprintf!("%x %.2x", list![a[0], a[2]])
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![hex(&a[0]), " 0 ", hex(&a[1]), " 0 0 0"]
            }),
            PrintText(&[
                ("0 00", "None"),
                ("0 04", "Olympus Zuiko Digital EC-14 1.4x Teleconverter"),
                ("0 08", "Olympus EX-25 Extension Tube"),
                ("0 10", "Olympus Zuiko Digital EC-20 2.0x Teleconverter"),
            ]),
        ]),
        tag(0x0302, "ExtenderSerialNumber", &[Count(32), Writable("string")]),
        tag(0x0303, "ExtenderModel", &[Writable("string")]),
        tag(0x0304, "ExtenderFirmwareVersion", &[
            Writable("int32u"),
            PrintConv(body_firmware_version_print),
            PrintConvInv(body_firmware_version_print_inv),
        ]),
        tag(0x0403, "ConversionLens", &[Writable("string")]),
        tag(0x1000, "FlashType", &[
            Writable("int16u"),
            PrintMap(&[(0, "None"), (2, "Simple E-System"), (3, "E-System"), (4, "E-System (body powered)")]),
        ]),
        tag(0x1001, "FlashModel", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "None"),
                (1, "FL-20"),
                (2, "FL-50"),
                (3, "RF-11"),
                (4, "TF-22"),
                (5, "FL-36"),
                (6, "FL-50R"),
                (7, "FL-36R"),
                (9, "FL-14"),
                (11, "FL-600R"),
                (13, "FL-LM3"),
                (15, "FL-900R"),
            ]),
        ]),
        tag(0x1002, "FlashFirmwareVersion", &[
            Writable("int32u"),
            PrintConv(body_firmware_version_print),
            PrintConvInv(body_firmware_version_print_inv),
        ]),
        tag(0x1003, "FlashSerialNumber", &[Count(32), Writable("string")]),
    ],
    ..TableDef::new("Olympus::Equipment")
};

/// Tags found only in some FE models.
pub static FE_TAGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[tag(0x0100, "BodyFirmwareVersion", &[Writable("string")])],
    ..TableDef::new("Olympus::FETags")
};

/// Olympus Focus Info IFD.
pub static FOCUS_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0000, "FocusInfoVersion", &[
            Count(4),
            Writable("undef"),
            RawConv(|v, _| re!(r"\x00+$").replace(v, "")),
        ]),
        tag(0x0209, "AutoFocus", &[Unknown, Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x0210, "SceneDetect", &[Writable("int16u")]),
        tag(0x0211, "SceneArea", &[Unknown, Count(8), Writable("int32u")]),
        tag(0x0212, "SceneDetectData", &[Unknown, Binary, Count(720), Writable("int32u")]),
        tag(0x0300, "ZoomStepCount", &[Writable("int16u")]),
        tag(0x0301, "FocusStepCount", &[Writable("int16u")]),
        tag(0x0303, "FocusStepInfinity", &[Writable("int16u")]),
        tag(0x0304, "FocusStepNear", &[Writable("int16u")]),
        tag(0x0305, "FocusDistance", &[
            Format("int32u"),
            Count(2),
            Writable("rational64u"),
            ValueConv(|v, _| {
                let [a, _b] = v.first_words();
                if a == 0xffffffff {
                    return 0.into();
                }
                a / 1000
            }),
            ValueConvInv(|v, _| {
                if !v.truthy() {
                    return "4294967295 1".into();
                }
                let v = int(v * 1000 + 0.5);
                cat![v, " 1"]
            }),
            PrintConv(|v, _| if v.truthy() { cat![v, " m"] } else { "inf".into() }),
            PrintConvInv(|v, _| {
                let mut v = v.clone();
                if v == "inf" {} else {
                    v = re!(r"\s*m$").replace(&v, "");
                }
                v
            }),
        ]),
        choice(id(0x0308), &[
            info("AFPoint", &[
                Condition(|cx| re!(r"E-(3|5|30)\b").is_match(cx.model())),
                Writable("int16u"),
                ValueConv(|v, _| cat![v & 0x1f, " ", v & 0xffe0]),
                ValueConvInv(|v, _| {
                    let items = v.words();
                    if items.len() == 2 { &items[0] + &items[1] } else { v.clone() }
                }),
                PrintHex,
                PrintConvs(&[
                    Conv::Map(&[
                        (0, "(none)"),
                        (1, "Top-left (horizontal)"),
                        (2, "Top-center (horizontal)"),
                        (3, "Top-right (horizontal)"),
                        (4, "Left (horizontal)"),
                        (5, "Mid-left (horizontal)"),
                        (6, "Center (horizontal)"),
                        (7, "Mid-right (horizontal)"),
                        (8, "Right (horizontal)"),
                        (9, "Bottom-left (horizontal)"),
                        (0xa, "Bottom-center (horizontal)"),
                        (0xb, "Bottom-right (horizontal)"),
                        (0xc, "Top-left (vertical)"),
                        (0xd, "Top-center (vertical)"),
                        (0xe, "Top-right (vertical)"),
                        (0xf, "Left (vertical)"),
                        (0x10, "Mid-left (vertical)"),
                        (0x11, "Center (vertical)"),
                        (0x12, "Mid-right (vertical)"),
                        (0x13, "Right (vertical)"),
                        (0x14, "Bottom-left (vertical)"),
                        (0x15, "Bottom-center (vertical)"),
                        (0x16, "Bottom-right (vertical)"),
                        (0x1f, "n/a"),
                    ]),
                    Conv::Map(&[
                        (0, "Single Target"),
                        (0x40, "All Target"),
                        (0x80, "Dynamic Single Target"),
                        (0xe0, "n/a"),
                    ]),
                ]),
            ]),
            info("AFPoint", &[
                Condition(|cx| re!(r"E-(520|600|620)\b").is_match(cx.model())),
                Writable("int16u"),
                ValueConv(|v, _| cat![v & 0x1f, " ", v & 0xffe0]),
                ValueConvInv(|v, _| {
                    let items = v.words();
                    if items.len() == 2 { &items[0] + &items[1] } else { v.clone() }
                }),
                PrintHex,
                PrintConvs(&[
                    Conv::Map(&[
                        (0, "(none)"),
                        (2, "Top-center (horizontal)"),
                        (4, "Right (horizontal)"),
                        (5, "Mid-right (horizontal)"),
                        (6, "Center (horizontal)"),
                        (7, "Mid-left (horizontal)"),
                        (8, "Left (horizontal)"),
                        (0xa, "Bottom-center (horizontal)"),
                        (0xc, "Top-center (vertical)"),
                        (0xf, "Right (vertical)"),
                        (0x10, "Mid-right (vertical)"),
                        (0x11, "Center (vertical)"),
                        (0x12, "Mid-left (vertical)"),
                        (0x13, "Left (vertical)"),
                        (0x15, "Bottom-center (vertical)"),
                    ]),
                    Conv::Map(&[(0, "Single Target"), (0x40, "All Target")]),
                ]),
            ]),
            info("AFPoint", &[
                Condition(|cx| !re!("^(E-M|OM-)").is_match(cx.model())),
                Writable("int16u"),
                RawConv(|v, cx| when(v.truthy() || cx.model() != "E-P1", v)),
                PrintMap(&[
                    (0, "Left (or n/a)"),
                    (1, "Center (horizontal)"),
                    (2, "Right"),
                    (3, "Center (vertical)"),
                    (255, "None"),
                ]),
            ]),
            info("AFPoint", &[Writable("int16u")]),
        ]),
        choice(id(0x031b), &[
            info("AFPointDetails", &[
                Condition(|cx| re!("^E-M|^OM-").is_match(cx.model())),
                Writable("int16u"),
                ValueConv(|v, _| cat![
                    v >> 13 & 0x7, " ", v >> 12 & 0x1, " ", v >> 11 & 0x1, " ", v >> 8 & 0x3, " ",
                    v >> 7 & 0x1, " ", v >> 5 & 0x1, " ", v >> 4 & 0x1, " ", v >> 3 & 0x1, " ",
                    v & 0x7,
                ]),
                PrintHex,
                PrintConvs(&[
                    Conv::Map(&[
                        (0, "No Subject Detection"),
                        (1, "Motorsports"),
                        (2, "Airplanes"),
                        (3, "Trains"),
                        (4, "Birds"),
                        (5, "Dogs & Cats"),
                        (6, "Human"),
                    ]),
                    Conv::Map(&[(0, "Face Priority"), (1, "Target Priority")]),
                    Conv::Map(&[(0, "Normal AF"), (1, "AF on Half Press")]),
                    Conv::Map(&[
                        (0, "No Eye-AF"),
                        (1, "Right Eye Priority"),
                        (2, "Left Eye Priority"),
                        (3, "Both Eyes Priority"),
                    ]),
                    Conv::Map(&[(0, "No Face Detection"), (1, "Face Detection")]),
                    Conv::Map(&[(0, "No MF"), (1, "With MF")]),
                    Conv::Map(&[(0, "AF Priority"), (1, "Release Priority")]),
                    Conv::Map(&[(0, "No Object found"), (1, "Object found")]),
                    Conv::Map(&[(0, "MF"), (1, "S-AF"), (2, "C-AF"), (6, "C-AF + TR")]),
                ]),
            ]),
            info("AFPointDetails", &[Writable("int16u")]),
        ]),
        tag(0x0328, "AFInfo", &[SubTable(&AF_INFO)]),
        tag(0x1201, "ExternalFlash", &[Count(2), Writable("int16u"), PrintText(&[("0 0", "Off"), ("1 0", "On")])]),
        tag(0x1203, "ExternalFlashGuideNumber", &[Unknown, Writable("rational64s")]),
        tag(0x1204, "ExternalFlashBounce", &[Writable("int16u"), PrintMap(&[(0, "Bounce or Off"), (1, "Direct")])]),
        tag(0x1205, "ExternalFlashZoom", &[Writable("rational64u")]),
        tag(0x1208, "InternalFlash", &[
            Count(-1),
            Writable("int16u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "Off"), (1, "On")],
                texts: &[("0 0", "Off"), ("1 0", "On")],
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x1209, "ManualFlash", &[
            Count(2),
            Writable("int16u"),
            PrintConv(|v, _| {
                let [a, b] = v.first_words();
                if !a.truthy() {
                    return "Off".into();
                }
                let b = if b == 1 { "Full".into() } else { cat!["1/", b] };
                cat!["On (", b, " strength)"]
            }),
        ]),
        tag(0x120a, "MacroLED", &[Writable("int16u"), PrintMap(OFF_ON)]),
        choice(id(0x1500), &[
            info("SensorTemperature", &[
                DataCondition(|cx| re!(r"E-(1|M5)\b").is_match(cx.model()) || cx.count != 1),
                Writable("int16s"),
                PrintConv(|v, _| {
                    let v = re!(" 0 0$").replace(v, "");
                    cat![v, " C"]
                }),
                PrintConvInv(|v, _| re!(" ?C$").replace(v, "")),
            ]),
            info("SensorTemperature", &[
                Writable("int16s"),
                RawConv(|v, _| when(v.truthy() && v != "-32768", v)),
                ValueConv(|v, _| 84 - 3 * v / 26),
                ValueConvInv(|v, _| int((84 - v) * 26 / 3 + 0.5)),
                PrintConv(|v, _| sprintf!("%.1f C", v)),
                PrintConvInv(|v, _| re!(" ?C$").replace(v, "")),
            ]),
        ]),
        tag(0x1600, "ImageStabilization", &[
            Condition(|cx| cx.get("ImageStabilization").is_undef()),
            Writable("undef"),
            PrintConv(|v, _| {
                if re!(r"^\x00{4}").is_match(v) {
                    "Off".into()
                } else {
                    cat!["On, ", if (unpack1("x44C", v) & 0x01).truthy() { "Mode 1" } else { "Mode 2" }]
                }
            }),
        ]),
        tag(0x2100, "AntiShockWaitingTime", &[]),
    ],
    ..TableDef::new("Olympus::FocusInfo")
};

/// Olympus Image processing IFD.
pub static IMAGE_PROCESSING: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0000, "ImageProcessingVersion", &[
            Count(4),
            Writable("undef"),
            RawConv(|v, _| re!(r"\x00+$").replace(v, "")),
        ]),
        tag(0x0100, "WB_RBLevels", &[Count(-1), Writable("int16u")]),
        tag(0x0102, "WB_RBLevels3000K", &[Count(-1), Writable("int16u")]),
        tag(0x0103, "WB_RBLevels3300K", &[Count(-1), Writable("int16u")]),
        tag(0x0104, "WB_RBLevels3600K", &[Count(-1), Writable("int16u")]),
        tag(0x0105, "WB_RBLevels3900K", &[Count(-1), Writable("int16u")]),
        tag(0x0106, "WB_RBLevels4000K", &[Count(-1), Writable("int16u")]),
        tag(0x0107, "WB_RBLevels4300K", &[Count(-1), Writable("int16u")]),
        tag(0x0108, "WB_RBLevels4500K", &[Count(-1), Writable("int16u")]),
        tag(0x0109, "WB_RBLevels4800K", &[Count(-1), Writable("int16u")]),
        tag(0x010a, "WB_RBLevels5300K", &[Count(-1), Writable("int16u")]),
        tag(0x010b, "WB_RBLevels6000K", &[Count(-1), Writable("int16u")]),
        tag(0x010c, "WB_RBLevels6600K", &[Count(-1), Writable("int16u")]),
        tag(0x010d, "WB_RBLevels7500K", &[Count(-1), Writable("int16u")]),
        tag(0x010e, "WB_RBLevelsCWB1", &[Count(-1), Writable("int16u")]),
        tag(0x010f, "WB_RBLevelsCWB2", &[Count(-1), Writable("int16u")]),
        tag(0x0110, "WB_RBLevelsCWB3", &[Count(-1), Writable("int16u")]),
        tag(0x0111, "WB_RBLevelsCWB4", &[Count(-1), Writable("int16u")]),
        tag(0x0113, "WB_GLevel3000K", &[Writable("int16u")]),
        tag(0x0114, "WB_GLevel3300K", &[Writable("int16u")]),
        tag(0x0115, "WB_GLevel3600K", &[Writable("int16u")]),
        tag(0x0116, "WB_GLevel3900K", &[Writable("int16u")]),
        tag(0x0117, "WB_GLevel4000K", &[Writable("int16u")]),
        tag(0x0118, "WB_GLevel4300K", &[Writable("int16u")]),
        tag(0x0119, "WB_GLevel4500K", &[Writable("int16u")]),
        tag(0x011a, "WB_GLevel4800K", &[Writable("int16u")]),
        tag(0x011b, "WB_GLevel5300K", &[Writable("int16u")]),
        tag(0x011c, "WB_GLevel6000K", &[Writable("int16u")]),
        tag(0x011d, "WB_GLevel6600K", &[Writable("int16u")]),
        tag(0x011e, "WB_GLevel7500K", &[Writable("int16u")]),
        tag(0x011f, "WB_GLevel", &[Writable("int16u")]),
        tag(0x0200, "ColorMatrix", &[Format("int16s"), Count(9), Writable("int16u")]),
        tag(0x0300, "Enhancer", &[Writable("int16u")]),
        tag(0x0301, "EnhancerValues", &[Count(7), Writable("int16u")]),
        tag(0x0310, "CoringFilter", &[Writable("int16u")]),
        tag(0x0311, "CoringValues", &[Count(7), Writable("int16u")]),
        tag(0x0600, "BlackLevel2", &[Count(4), Writable("int16u")]),
        tag(0x0610, "GainBase", &[Writable("int16u")]),
        tag(0x0611, "ValidBits", &[Count(2), Writable("int16u")]),
        tag(0x0612, "CropLeft", &[Count(2), Writable("int16u")]),
        tag(0x0613, "CropTop", &[Count(2), Writable("int16u")]),
        tag(0x0614, "CropWidth", &[Writable("int32u")]),
        tag(0x0615, "CropHeight", &[Writable("int32u")]),
        tag(0x0635, "UnknownBlock1", &[Unknown, Binary, Writable("undef"), Drop(1)]),
        tag(0x0636, "UnknownBlock2", &[Unknown, Binary, Writable("undef"), Drop(1)]),
        tag(0x0805, "SensorCalibration", &[Count(2), Writable("int16s")]),
        tag(0x1010, "NoiseReduction2", &[
            Writable("int16u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "(none)")],
                bits: Some(&[(0, "Noise Reduction"), (1, "Noise Filter"), (2, "Noise Filter (ISO Boost)")]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x1011, "DistortionCorrection2", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x1012, "ShadingCompensation2", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x101c, "MultipleExposureMode", &[
            Count(2),
            Writable("int16u"),
            PrintConvs(&[Conv::Map(&[
                (0, "Off"),
                (1, "Live Composite"),
                (2, "On (2 frames)"),
                (3, "On (3 frames)"),
            ])]),
        ]),
        tag(0x1103, "UnknownBlock3", &[Unknown, Binary, Writable("undef"), Drop(1)]),
        tag(0x1104, "UnknownBlock4", &[Unknown, Binary, Writable("undef"), Drop(1)]),
        tag(0x1112, "AspectRatio", &[
            Count(2),
            Writable("int8u"),
            PrintText(&[
                ("1 1", "4:3"),
                ("1 4", "1:1"),
                ("2 1", "3:2 (RAW)"),
                ("2 2", "3:2"),
                ("3 1", "16:9 (RAW)"),
                ("3 3", "16:9"),
                ("4 1", "1:1 (RAW)"),
                ("4 4", "6:6"),
                ("5 5", "5:4"),
                ("6 6", "7:6"),
                ("7 7", "6:5"),
                ("8 8", "7:5"),
                ("9 1", "3:4 (RAW)"),
                ("9 9", "3:4"),
            ]),
        ]),
        tag(0x1113, "AspectFrame", &[Count(4), Writable("int16u")]),
        tag(0x1200, "FacesDetected", &[Count(-1), Writable("int32u")]),
        tag(0x1201, "FaceDetectArea", &[Binary, Count(-1), Writable("int16s")]),
        tag(0x1202, "MaxFaces", &[Count(3), Writable("int32u")]),
        tag(0x1203, "FaceDetectFrameSize", &[Count(6), Writable("int16u")]),
        tag(0x1207, "FaceDetectFrameCrop", &[Count(12), Writable("int16s")]),
        tag(0x1306, "CameraTemperature", &[
            Format("int16s"),
            Writable("int16u"),
            ValueConv(|v, _| when(v.truthy(), v)),
        ]),
        tag(0x1900, "KeystoneCompensation", &[
            Count(2),
            Writable("int8u"),
            PrintText(&[("0 0", "Off"), ("0 1", "On")]),
        ]),
        tag(0x1901, "KeystoneDirection", &[
            Count(2),
            Writable("int8u"),
            PrintMap(&[(0, "Vertical"), (1, "Horizontal")]),
        ]),
        tag(0x1906, "KeystoneValue", &[Count(3), Writable("int16s")]),
        tag(0x2110, "GNDFilterType", &[Format("int8u"), PrintMap(&[(0, "High"), (1, "Medium"), (2, "Soft")])]),
    ],
    ..TableDef::new("Olympus::ImageProcessing")
};

/// Tags in Olympus QuickTime videos (similar information in Kodak,Minolta,Nikon,Olympus,Pentax and Sanyo videos)
pub static MOV1: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(0, "Make", &[Format("string[24]")]),
        tag(24, "Model", &[Description("Camera Model Name"), Format("string[8]"), PrintText(OLYMPUS_CAMERA_TYPES)]),
        tag(38, "ExposureUnknown", &[
            Unknown,
            Format("int32u"),
            ValueConv(|v, _| if v.truthy() { 10 / v } else { 0.into() }),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(42, "FNumber", &[Format("rational64u"), PrintConv(|v, _| print_f_number(v))]),
        tag(50, "ExposureCompensation", &[Format("rational64s"), PrintConv(|v, _| print_fraction(v))]),
        tag(72, "FocalLength", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f mm", v))]),
    ],
    ..TableDef::binary("Olympus::MOV1")
};

/// Tags in Olympus QuickTime videos (similar information in Kodak,Minolta,Nikon,Olympus,Pentax and Sanyo videos)
pub static MOV2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(0, "Make", &[Format("string[24]")]),
        tag(24, "Model", &[Description("Camera Model Name"), Format("string[24]")]),
        tag(54, "ExposureTime", &[
            Format("int32u"),
            ValueConv(|v, _| if v.truthy() { 10 / v } else { 0.into() }),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(58, "FNumber", &[Format("rational64u"), PrintConv(|v, _| print_f_number(v))]),
        tag(66, "ExposureCompensation", &[Format("rational64s"), PrintConv(|v, _| print_fraction(v))]),
        tag(88, "FocalLength", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f mm", v))]),
        tag(193, "ISO", &[Format("int16u")]),
    ],
    ..TableDef::binary("Olympus::MOV2")
};

/// Yet a different QuickTime TAGS format.
pub static MOV3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[key("OLYM", "OlympusAtom", &[SubTable(&OLYM2)])],
    ..TableDef::new("Olympus::MOV3")
};

/// Tags in Olympus MP4 videos.
pub static MP4: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(0, "Make", &[Format("string[24]")]),
        tag(24, "Model", &[
            Description("Camera Model Name"),
            Format("string[24]"),
            PrintText(&[
                ("SG472", "u7040,S7040"),
                ("SG473", "u9010,S9010"),
                ("SG475", "SP800UZ"),
                ("SG551", "SZ-30MR"),
                ("SG553", "SP-610UZ"),
                ("SG554", "SZ-10"),
                ("SG555", "SZ-20"),
                ("SG573", "SZ-14"),
                ("SG575", "SP-620UZ"),
            ]),
        ]),
        tag(40, "FNumber", &[Format("rational64u"), PrintConv(|v, _| print_f_number(v))]),
        tag(48, "ExposureCompensation", &[Format("rational64s"), PrintConv(|v, _| print_fraction(v))]),
        tag(104, "MovableInfo", &[StartsWith(b"DIGI"), SubTable(&MOVABLE_INFO)]),
        tag(114, "MovableInfo", &[StartsWith(b"DIGI"), SubTable(&MOVABLE_INFO)]),
    ],
    ..TableDef::binary("Olympus::MP4")
};

/// Olympus tags.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0000, "MakerNoteVersion", &[Writable("undef")]),
        tag(0x0001, "MinoltaCameraSettingsOld", &[SubDirectory(&SubDir {
            byte_order: "BigEndian",
            ..SubDir::of(&minolta::CAMERA_SETTINGS)
        })]),
        tag(0x0003, "MinoltaCameraSettings", &[SubDirectory(&SubDir {
            byte_order: "BigEndian",
            ..SubDir::of(&minolta::CAMERA_SETTINGS)
        })]),
        tag(0x0040, "CompressedImageSize", &[Writable("int32u")]),
        tag(0x0081, "PreviewImageData", &[Binary, NotWritable]),
        tag(0x0088, "PreviewImageStart", &[
            Protected(2),
            NotWritable,
            DataTag("PreviewImage"),
            OffsetPair(137),
            IsOffset,
        ]),
        tag(0x0089, "PreviewImageLength", &[Protected(2), NotWritable, DataTag("PreviewImage"), OffsetPair(136)]),
        tag(0x0100, "ThumbnailImage", &[
            Group2("Preview"),
            Binary,
            Writable("undef"),
            WriteCheck(|v, cx| cx.check_image(v)),
        ]),
        tag(0x0104, "BodyFirmwareVersion", &[Writable("string")]),
        tag(0x0200, "SpecialMode", &[Count(3), Writable("int32u"), PrintConv(special_mode)]),
        tag(0x0201, "Quality", &[Writable("int16u"), PrintConv(quality)]),
        tag(0x0202, "Macro", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On"), (2, "Super Macro")])]),
        tag(0x0203, "BWMode", &[
            Description("Black And White Mode"),
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "On"), (6, "(none)")]),
        ]),
        tag(0x0204, "DigitalZoom", &[
            Writable("rational64u"),
            PrintConv(|v, _| {
                let mut v = v.clone();
                if !v.contains(".") {
                    v = cat![v, ".0"];
                }
                v
            }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0205, "FocalPlaneDiagonal", &[
            Writable("rational64u"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(0x0206, "LensDistortionParams", &[Count(6), Writable("int16s")]),
        tag(0x0207, "CameraType", &[
            DataCondition(|cx| cx.data != "NORMAL"),
            Priority(0),
            Writable("string"),
            DataMember("CameraType"),
            RawConv(|v, cx| cx.keep("CameraType", v)),
            ValueConv(|v, _| re!(r"\s+$").replace(v, "")),
            ValueConvInv(|v, _| v.clone()),
            PrintText(OLYMPUS_CAMERA_TYPES),
        ]),
        tag(0x0208, "TextInfo", &[SubTable(&TEXT_INFO)]),
        tag(0x0209, "CameraID", &[Format("string")]),
        tag(0x020b, "EpsonImageWidth", &[Writable("int32u")]),
        tag(0x020c, "EpsonImageHeight", &[Writable("int32u")]),
        tag(0x020d, "EpsonSoftware", &[Writable("string")]),
        tag(0x0280, "PreviewImage", &[
            Group2("Preview"),
            Format("undef"),
            Writable("int8u"),
            DataTag("PreviewImage"),
            WriteCheck(|v, cx| if v == "none" { Undef } else { cx.check_image(v) }),
            RawConv(|v, cx| cx.valid_image(v)),
            ValueConvInv(|v, _| {
                let mut v = v.clone();
                if v == "" {
                    v = "none".into();
                }
                v
            }),
        ]),
        tag(0x0300, "PreCaptureFrames", &[Writable("int16u")]),
        tag(0x0301, "WhiteBoard", &[Writable("int16u")]),
        tag(0x0302, "OneTouchWB", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On"), (2, "On (Preset)")])]),
        tag(0x0303, "WhiteBalanceBracket", &[Writable("int16u")]),
        tag(0x0304, "WhiteBalanceBias", &[Writable("int16u")]),
        tag(0x0400, "SensorArea", &[
            Condition(|cx| cx.get("TIFF_TYPE") == "ERF"),
            Format("int16u"),
            Count(4),
            Writable("undef"),
        ]),
        tag(0x0401, "BlackLevel", &[Condition(|cx| cx.get("TIFF_TYPE") == "ERF"), Count(4), Writable("int32u")]),
        tag(0x0403, "SceneMode", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Normal"),
                (1, "Standard"),
                (2, "Auto"),
                (3, "Intelligent Auto"),
                (4, "Portrait"),
                (5, "Landscape+Portrait"),
                (6, "Landscape"),
                (7, "Night Scene"),
                (8, "Night+Portrait"),
                (9, "Sport"),
                (10, "Self Portrait"),
                (11, "Indoor"),
                (12, "Beach & Snow"),
                (13, "Beach"),
                (14, "Snow"),
                (15, "Self Portrait+Self Timer"),
                (16, "Sunset"),
                (17, "Cuisine"),
                (18, "Documents"),
                (19, "Candle"),
                (20, "Fireworks"),
                (21, "Available Light"),
                (22, "Vivid"),
                (23, "Underwater Wide1"),
                (24, "Underwater Macro"),
                (25, "Museum"),
                (26, "Behind Glass"),
                (27, "Auction"),
                (28, "Shoot & Select1"),
                (29, "Shoot & Select2"),
                (30, "Underwater Wide2"),
                (31, "Digital Image Stabilization"),
                (32, "Face Portrait"),
                (33, "Pet"),
                (34, "Smile Shot"),
                (35, "Quick Shutter"),
                (43, "Hand-held Starlight"),
                (100, "Panorama"),
                (101, "Magic Filter"),
                (103, "HDR"),
            ]),
        ]),
        tag(0x0404, "SerialNumber", &[Writable("string")]),
        tag(0x0405, "Firmware", &[Writable("string")]),
        tag(0x0e00, "PrintIM", &[Description("Print Image Matching"), NotWritable, SubTable(&print_im::MAIN)]),
        tag(0x0f00, "DataDump", &[Binary, NotWritable]),
        tag(0x0f01, "DataDump2", &[Binary, NotWritable]),
        tag(0x0f04, "ZoomedPreviewStart", &[
            Protected(2),
            Writable("int32u"),
            DataTag("ZoomedPreviewImage"),
            OffsetPair(3845),
        ]),
        tag(0x0f05, "ZoomedPreviewLength", &[
            Protected(2),
            Writable("int32u"),
            DataTag("ZoomedPreviewImage"),
            OffsetPair(3844),
        ]),
        tag(0x0f06, "ZoomedPreviewSize", &[Count(2), Writable("int16u")]),
        tag(0x1000, "ShutterSpeedValue", &[
            Priority(0),
            Writable("rational64s"),
            ValueConv(|v, _| if abs(v) < 100 { pow(2, -v) } else { 0.into() }),
            ValueConvInv(|v, _| if v > 0 { -ln(v) / LN_2 } else { (-100).into() }),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x1001, "ISOValue", &[
            Priority(0),
            Writable("rational64s"),
            ValueConv(|v, _| 100 * pow(2, v - 5)),
            ValueConvInv(|v, _| if v > 0 { ln(v / 100) / LN_2 + 5 } else { 0.into() }),
            PrintConv(|v, _| int(v * 100 + 0.5) / 100),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1002, "ApertureValue", &[
            Priority(0),
            Writable("rational64s"),
            ValueConv(|v, _| pow(2, v / 2)),
            ValueConvInv(|v, _| if v > 0 { 2 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1003, "BrightnessValue", &[Priority(0), Writable("rational64s")]),
        tag(0x1004, "FlashMode", &[Writable("int16u"), PrintMap(&[(2, "On"), (3, "Off")])]),
        tag(0x1005, "FlashDevice", &[
            Writable("int16u"),
            PrintMap(&[(0, "None"), (1, "Internal"), (4, "External"), (5, "Internal + External")]),
        ]),
        tag(0x1006, "ExposureCompensation", &[Writable("rational64s")]),
        tag(0x1007, "SensorTemperature", &[Writable("int16s")]),
        tag(0x1008, "LensTemperature", &[Writable("int16s")]),
        tag(0x1009, "LightCondition", &[Writable("int16u")]),
        tag(0x100a, "FocusRange", &[Writable("int16u"), PrintMap(&[(0, "Normal"), (1, "Macro")])]),
        tag(0x100b, "FocusMode", &[Writable("int16u"), PrintMap(&[(0, "Auto"), (1, "Manual")])]),
        tag(0x100c, "ManualFocusDistance", &[
            Writable("rational64u"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(0x100d, "ZoomStepCount", &[Writable("int16u")]),
        tag(0x100e, "FocusStepCount", &[Writable("int16u")]),
        tag(0x100f, "Sharpness", &[
            Priority(0),
            Writable("int16u"),
            PrintMap(&[(0, "Normal"), (1, "Hard"), (2, "Soft")]),
        ]),
        tag(0x1010, "FlashChargeLevel", &[Writable("int16u")]),
        tag(0x1011, "ColorMatrix", &[Format("int16s"), Count(9), Writable("int16u")]),
        tag(0x1012, "BlackLevel", &[Count(4), Writable("int16u")]),
        tag(0x1013, "ColorTemperatureBG", &[Unknown, Writable("int16u")]),
        tag(0x1014, "ColorTemperatureRG", &[Unknown, Writable("int16u")]),
        tag(0x1015, "WBMode", &[
            Count(2),
            Writable("int16u"),
            PrintLookup(&Lookup {
                numbers: &[(1, "Auto")],
                texts: &[
                    ("1 0", "Auto"),
                    ("1 2", "Auto (2)"),
                    ("1 4", "Auto (4)"),
                    ("2 2", "3000 Kelvin"),
                    ("2 3", "3700 Kelvin"),
                    ("2 4", "4000 Kelvin"),
                    ("2 5", "4500 Kelvin"),
                    ("2 6", "5500 Kelvin"),
                    ("2 7", "6500 Kelvin"),
                    ("2 8", "7500 Kelvin"),
                    ("3 0", "One-touch"),
                ],
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x1017, "RedBalance", &[
            Count(2),
            Writable("int16u"),
            ValueConv(|v, _| {
                let v = re!(" .*").replace(v, "");
                v / 256
            }),
            ValueConvInv(|v, _| {
                let v = v * 256;
                cat![v, " 64"]
            }),
        ]),
        tag(0x1018, "BlueBalance", &[
            Count(2),
            Writable("int16u"),
            ValueConv(|v, _| {
                let v = re!(" .*").replace(v, "");
                v / 256
            }),
            ValueConvInv(|v, _| {
                let v = v * 256;
                cat![v, " 64"]
            }),
        ]),
        tag(0x1019, "ColorMatrixNumber", &[Writable("int16u")]),
        tag(0x101a, "SerialNumber", &[Writable("string")]),
        tag(0x101b, "ExternalFlashAE1_0", &[Unknown, Writable("int32u")]),
        tag(0x101c, "ExternalFlashAE2_0", &[Unknown, Writable("int32u")]),
        tag(0x101d, "InternalFlashAE1_0", &[Unknown, Writable("int32u")]),
        tag(0x101e, "InternalFlashAE2_0", &[Unknown, Writable("int32u")]),
        tag(0x101f, "ExternalFlashAE1", &[Unknown, Writable("int32u")]),
        tag(0x1020, "ExternalFlashAE2", &[Unknown, Writable("int32u")]),
        tag(0x1021, "InternalFlashAE1", &[Unknown, Writable("int32u")]),
        tag(0x1022, "InternalFlashAE2", &[Unknown, Writable("int32u")]),
        tag(0x1023, "FlashExposureComp", &[Writable("rational64s")]),
        tag(0x1024, "InternalFlashTable", &[Writable("int16u")]),
        tag(0x1025, "ExternalFlashGValue", &[Writable("rational64s")]),
        tag(0x1026, "ExternalFlashBounce", &[Writable("int16u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x1027, "ExternalFlashZoom", &[Writable("int16u")]),
        tag(0x1028, "ExternalFlashMode", &[Writable("int16u")]),
        tag(0x1029, "Contrast", &[Writable("int16u"), PrintMap(&[(0, "High"), (1, "Normal"), (2, "Low")])]),
        tag(0x102a, "SharpnessFactor", &[Writable("int16u")]),
        tag(0x102b, "ColorControl", &[Count(6), Writable("int16u")]),
        tag(0x102c, "ValidBits", &[Count(2), Writable("int16u")]),
        tag(0x102d, "CoringFilter", &[Writable("int16u")]),
        tag(0x102e, "OlympusImageWidth", &[Writable("int32u")]),
        tag(0x102f, "OlympusImageHeight", &[Writable("int32u")]),
        tag(0x1030, "SceneDetect", &[Writable("int16u")]),
        tag(0x1031, "SceneArea", &[Unknown, Count(8), Writable("int32u")]),
        tag(0x1033, "SceneDetectData", &[Unknown, Binary, Count(720), Writable("int32u")]),
        tag(0x1034, "CompressionRatio", &[Writable("rational64u")]),
        tag(0x1035, "PreviewImageValid", &[Writable("int32u"), DelNumber(0), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x1036, "PreviewImageStart", &[
            Protected(2),
            Writable("int32u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(4151),
            IsOffset,
        ]),
        tag(0x1037, "PreviewImageLength", &[
            Protected(2),
            Writable("int32u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(4150),
        ]),
        tag(0x1038, "AFResult", &[Writable("int16u")]),
        tag(0x1039, "CCDScanMode", &[Writable("int16u"), PrintMap(&[(0, "Interlaced"), (1, "Progressive")])]),
        tag(0x103a, "NoiseReduction", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x103b, "FocusStepInfinity", &[Writable("int16u")]),
        tag(0x103c, "FocusStepNear", &[Writable("int16u")]),
        tag(0x103d, "LightValueCenter", &[Writable("rational64s")]),
        tag(0x103e, "LightValuePeriphery", &[Writable("rational64s")]),
        tag(0x103f, "FieldCount", &[Unknown, Writable("int16u")]),
        choice(id(0x2010), &[
            info("Equipment", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&EQUIPMENT) }),
                NestedHtmlDump(2),
            ]),
            info("EquipmentIFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&EQUIPMENT) }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2020), &[
            info("CameraSettings", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&CAMERA_SETTINGS) }),
                NestedHtmlDump(2),
            ]),
            info("CameraSettingsIFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&CAMERA_SETTINGS) }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2030), &[
            info("RawDevelopment", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&RAW_DEVELOPMENT) }),
                NestedHtmlDump(2),
            ]),
            info("RawDevelopmentIFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&RAW_DEVELOPMENT) }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2031), &[
            info("RawDev2", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&RAW_DEVELOPMENT2) }),
                NestedHtmlDump(2),
            ]),
            info("RawDev2IFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&RAW_DEVELOPMENT2) }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2040), &[
            info("ImageProcessing", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&IMAGE_PROCESSING) }),
                NestedHtmlDump(2),
            ]),
            info("ImageProcessingIFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&IMAGE_PROCESSING) }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2050), &[
            info("FocusInfo", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u" && !cx.get("OlympusCAMER").truthy()),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&FOCUS_INFO) }),
                NestedHtmlDump(2),
            ]),
            info("FocusInfoIFD", &[
                Condition(|cx| !cx.get("OlympusCAMER").truthy()),
                Group1("MakerNotes"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&FOCUS_INFO) }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
            info("CameraParameters", &[Binary, Writable("undef")]),
        ]),
        choice(id(0x2100), &[
            info("Olympus2100", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&FE_TAGS) }),
                NestedHtmlDump(2),
            ]),
            info("Olympus2100IFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(0)),
                    byte_order: "Unknown",
                    ..SubDir::of(&FE_TAGS)
                }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2200), &[
            info("Olympus2200", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&FE_TAGS) }),
                NestedHtmlDump(2),
            ]),
            info("Olympus2200IFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(0)),
                    byte_order: "Unknown",
                    ..SubDir::of(&FE_TAGS)
                }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2300), &[
            info("Olympus2300", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&FE_TAGS) }),
                NestedHtmlDump(2),
            ]),
            info("Olympus2300IFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(0)),
                    byte_order: "Unknown",
                    ..SubDir::of(&FE_TAGS)
                }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2400), &[
            info("Olympus2400", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&FE_TAGS) }),
                NestedHtmlDump(2),
            ]),
            info("Olympus2400IFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(0)),
                    byte_order: "Unknown",
                    ..SubDir::of(&FE_TAGS)
                }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2500), &[
            info("Olympus2500", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&FE_TAGS) }),
                NestedHtmlDump(2),
            ]),
            info("Olympus2500IFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(0)),
                    byte_order: "Unknown",
                    ..SubDir::of(&FE_TAGS)
                }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2600), &[
            info("Olympus2600", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&FE_TAGS) }),
                NestedHtmlDump(2),
            ]),
            info("Olympus2600IFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(0)),
                    byte_order: "Unknown",
                    ..SubDir::of(&FE_TAGS)
                }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2700), &[
            info("Olympus2700", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&FE_TAGS) }),
                NestedHtmlDump(2),
            ]),
            info("Olympus2700IFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(0)),
                    byte_order: "Unknown",
                    ..SubDir::of(&FE_TAGS)
                }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2800), &[
            info("Olympus2800", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&FE_TAGS) }),
                NestedHtmlDump(2),
            ]),
            info("Olympus2800IFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(0)),
                    byte_order: "Unknown",
                    ..SubDir::of(&FE_TAGS)
                }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x2900), &[
            info("Olympus2900", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&FE_TAGS) }),
                NestedHtmlDump(2),
            ]),
            info("Olympus2900IFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(0)),
                    byte_order: "Unknown",
                    ..SubDir::of(&FE_TAGS)
                }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x3000), &[
            info("RawInfo", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&RAW_INFO) }),
                NestedHtmlDump(2),
            ]),
            info("RawInfoIFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&RAW_INFO) }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x4000), &[
            info("MainInfo", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&MAIN) }),
                NestedHtmlDump(2),
            ]),
            info("MainInfoIFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&MAIN) }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
        choice(id(0x5000), &[
            info("UnknownInfo", &[
                DataCondition(|cx| cx.format != "ifd" && cx.format != "int32u"),
                SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&UNKNOWN_INFO) }),
                NestedHtmlDump(2),
            ]),
            info("UnknownInfoIFD", &[
                Group1("MakerNotes"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&UNKNOWN_INFO) }),
                FixFormat("ifd"),
                SubIfd(1),
            ]),
        ]),
    ],
    ..TableDef::new("Olympus::Main")
};

/// Movable information found in MP4 videos.
pub static MOVABLE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(4, "ISO", &[Format("int32u")]),
        tag(44, "EncoderVersion", &[Format("string[16]")]),
        tag(60, "DecoderVersion", &[Format("string[16]")]),
        tag(131, "Thumbnail", &[SubDirectory(&SubDir { base: Some(Base::Start(0)), ..SubDir::of(&THUMBNAIL) })]),
    ],
    ..TableDef::binary("Olympus::MovableInfo")
};

/// Information in OLYM atom of MP4 videos from the TG-810.
pub static OLYM: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(14, "Make", &[Format("string[26]")]),
        tag(40, "Model", &[Description("Camera Model Name"), Format("string[24]"), PrintText(OLYMPUS_CAMERA_TYPES)]),
        tag(90, "FNumber", &[Format("rational64u"), PrintConv(|v, _| print_f_number(v))]),
        tag(127, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Format("string[24]"),
            PrintConv(print_date),
        ]),
        tag(153, "DateTime2", &[Group2("Time"), Format("string[24]")]),
        tag(265, "ThumbnailWidth", &[Format("int16u")]),
        tag(267, "ThumbnailHeight", &[Format("int16u")]),
    ],
    ..TableDef::binary("Olympus::OLYM")
};

/// Yet a different QuickTime OLYM atom format.
pub static OLYM2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        key("prms", "MakerNotes", &[SubTable(&PRMS)]),
        key("scrn", "PreviewInfo", &[SubTable(&SCRN2)]),
        key("thmb", "ThumbInfo", &[SubTable(&THMB2)]),
    ],
    ..TableDef::new("Olympus::OLYM2")
};

pub static RAW_DEV_SUB_IFD: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[],
    ..TableDef::new("Olympus::RawDevSubIFD")
};

/// Olympus RAW processing IFD.
pub static RAW_DEVELOPMENT: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0000, "RawDevVersion", &[Count(4), Writable("undef"), RawConv(|v, _| re!(r"\x00+$").replace(v, ""))]),
        tag(0x0100, "RawDevExposureBiasValue", &[Writable("rational64s")]),
        tag(0x0101, "RawDevWhiteBalanceValue", &[Writable("int16u")]),
        tag(0x0102, "RawDevWBFineAdjustment", &[Writable("int16s")]),
        tag(0x0103, "RawDevGrayPoint", &[Count(3), Writable("int16u")]),
        tag(0x0104, "RawDevSaturationEmphasis", &[Count(3), Writable("int16s")]),
        tag(0x0105, "RawDevMemoryColorEmphasis", &[Writable("int16u")]),
        tag(0x0106, "RawDevContrastValue", &[Count(3), Writable("int16s")]),
        tag(0x0107, "RawDevSharpnessValue", &[Count(3), Writable("int16s")]),
        tag(0x0108, "RawDevColorSpace", &[
            Writable("int16u"),
            PrintMap(&[(0, "sRGB"), (1, "Adobe RGB"), (2, "Pro Photo RGB")]),
        ]),
        tag(0x0109, "RawDevEngine", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "High Speed"),
                (1, "High Function"),
                (2, "Advanced High Speed"),
                (3, "Advanced High Function"),
            ]),
        ]),
        tag(0x010a, "RawDevNoiseReduction", &[
            Writable("int16u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "(none)")],
                bits: Some(&[(0, "Noise Reduction"), (1, "Noise Filter"), (2, "Noise Filter (ISO Boost)")]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x010b, "RawDevEditStatus", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Original"),
                (1, "Edited (Landscape)"),
                (6, "Edited (Portrait)"),
                (8, "Edited (Portrait)"),
            ]),
        ]),
        tag(0x010c, "RawDevSettings", &[
            Writable("int16u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "(none)")],
                bits: Some(&[
                    (0, "WB Color Temp"),
                    (1, "WB Gray Point"),
                    (2, "Saturation"),
                    (3, "Contrast"),
                    (4, "Sharpness"),
                    (5, "Color Space"),
                    (6, "High Function"),
                    (7, "Noise Reduction"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
    ],
    ..TableDef::new("Olympus::RawDevelopment")
};

/// Olympus RAW processing B IFD.
pub static RAW_DEVELOPMENT2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0000, "RawDevVersion", &[Count(4), Writable("undef"), RawConv(|v, _| re!(r"\x00+$").replace(v, ""))]),
        tag(0x0100, "RawDevExposureBiasValue", &[Writable("rational64s")]),
        tag(0x0101, "RawDevWhiteBalance", &[
            Writable("int16u"),
            PrintMap(&[(1, "Color Temperature"), (2, "Gray Point")]),
        ]),
        tag(0x0102, "RawDevWhiteBalanceValue", &[Writable("int16u")]),
        tag(0x0103, "RawDevWBFineAdjustment", &[Writable("int16s")]),
        tag(0x0104, "RawDevGrayPoint", &[Count(3), Writable("int16u")]),
        tag(0x0105, "RawDevContrastValue", &[Count(3), Writable("int16s")]),
        tag(0x0106, "RawDevSharpnessValue", &[Count(3), Writable("int16s")]),
        tag(0x0107, "RawDevSaturationEmphasis", &[Count(3), Writable("int16s")]),
        tag(0x0108, "RawDevMemoryColorEmphasis", &[Writable("int16u")]),
        tag(0x0109, "RawDevColorSpace", &[
            Writable("int16u"),
            PrintMap(&[(0, "sRGB"), (1, "Adobe RGB"), (2, "Pro Photo RGB")]),
        ]),
        tag(0x010a, "RawDevNoiseReduction", &[
            Writable("int16u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "(none)")],
                bits: Some(&[(0, "Noise Reduction"), (1, "Noise Filter"), (2, "Noise Filter (ISO Boost)")]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x010b, "RawDevEngine", &[Writable("int16u"), PrintMap(&[(0, "High Speed"), (1, "High Function")])]),
        tag(0x010c, "RawDevPictureMode", &[
            Writable("int16u"),
            PrintMap(&[(1, "Vivid"), (2, "Natural"), (3, "Muted"), (256, "Monotone"), (512, "Sepia")]),
        ]),
        tag(0x010d, "RawDevPMSaturation", &[Count(3), Writable("int16s")]),
        tag(0x010e, "RawDevPMContrast", &[Count(3), Writable("int16s")]),
        tag(0x010f, "RawDevPMSharpness", &[Count(3), Writable("int16s")]),
        tag(0x0110, "RawDevPM_BWFilter", &[
            Writable("int16u"),
            PrintMap(&[(1, "Neutral"), (2, "Yellow"), (3, "Orange"), (4, "Red"), (5, "Green")]),
        ]),
        tag(0x0111, "RawDevPMPictureTone", &[
            Writable("int16u"),
            PrintMap(&[(1, "Neutral"), (2, "Sepia"), (3, "Blue"), (4, "Purple"), (5, "Green")]),
        ]),
        tag(0x0112, "RawDevGradation", &[Count(3), Writable("int16s")]),
        tag(0x0113, "RawDevSaturation3", &[Count(3), Writable("int16s")]),
        tag(0x0119, "RawDevAutoGradation", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x0120, "RawDevPMNoiseFilter", &[Writable("int16u")]),
        tag(0x0121, "RawDevArtFilter", &[Count(4), Writable("int16u"), PrintConvs(&[Conv::Map(FILTERS)])]),
        tag(0x8000, "RawDevSubIFD", &[
            Group1("MakerNotes"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&RAW_DEV_SUB_IFD) }),
            FixFormat("ifd"),
            SubIfd(1),
        ]),
    ],
    ..TableDef::new("Olympus::RawDevelopment2")
};

/// Olympus raw information tags.
pub static RAW_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[
        tag(0x0000, "RawInfoVersion", &[Count(4), Writable("undef"), RawConv(|v, _| re!(r"\x00+$").replace(v, ""))]),
        tag(0x0100, "WB_RBLevelsUsed", &[Count(2), Writable("int16u")]),
        tag(0x0110, "WB_RBLevelsAuto", &[Count(2), Writable("int16u")]),
        tag(0x0120, "WB_RBLevelsShade", &[Count(2), Writable("int16u")]),
        tag(0x0121, "WB_RBLevelsCloudy", &[Count(2), Writable("int16u")]),
        tag(0x0122, "WB_RBLevelsFineWeather", &[Count(2), Writable("int16u")]),
        tag(0x0123, "WB_RBLevelsTungsten", &[Count(2), Writable("int16u")]),
        tag(0x0124, "WB_RBLevelsEveningSunlight", &[Count(2), Writable("int16u")]),
        tag(0x0130, "WB_RBLevelsDaylightFluor", &[Count(2), Writable("int16u")]),
        tag(0x0131, "WB_RBLevelsDayWhiteFluor", &[Count(2), Writable("int16u")]),
        tag(0x0132, "WB_RBLevelsCoolWhiteFluor", &[Count(2), Writable("int16u")]),
        tag(0x0133, "WB_RBLevelsWhiteFluorescent", &[Count(2), Writable("int16u")]),
        tag(0x0200, "ColorMatrix2", &[Format("int16s"), Count(9), Writable("int16u")]),
        tag(0x0310, "CoringFilter", &[Writable("int16u")]),
        tag(0x0311, "CoringValues", &[Count(11), Writable("int16u")]),
        tag(0x0600, "BlackLevel2", &[Count(4), Writable("int16u")]),
        tag(0x0601, "YCbCrCoefficients", &[Format("rational32u")]),
        tag(0x0611, "ValidPixelDepth", &[Count(2), Writable("int16u")]),
        tag(0x0612, "CropLeft", &[Writable("int16u")]),
        tag(0x0613, "CropTop", &[Writable("int16u")]),
        tag(0x0614, "CropWidth", &[Writable("int32u")]),
        tag(0x0615, "CropHeight", &[Writable("int32u")]),
        tag(0x1000, "LightSource", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Unknown"),
                (16, "Shade"),
                (17, "Cloudy"),
                (18, "Fine Weather"),
                (20, "Tungsten (Incandescent)"),
                (22, "Evening Sunlight"),
                (33, "Daylight Fluorescent"),
                (34, "Day White Fluorescent"),
                (35, "Cool White Fluorescent"),
                (36, "White Fluorescent"),
                (256, "One Touch White Balance"),
                (512, "Custom 1-4"),
            ]),
        ]),
        tag(0x1001, "WhiteBalanceComp", &[Count(3), Writable("int16s")]),
        tag(0x1010, "SaturationSetting", &[Count(3), Writable("int16s")]),
        tag(0x1011, "HueSetting", &[Count(3), Writable("int16s")]),
        tag(0x1012, "ContrastSetting", &[Count(3), Writable("int16s")]),
        tag(0x1013, "SharpnessSetting", &[Count(3), Writable("int16s")]),
        tag(0x2000, "CMExposureCompensation", &[Writable("rational64s")]),
        tag(0x2001, "CMWhiteBalance", &[Writable("int16u")]),
        tag(0x2002, "CMWhiteBalanceComp", &[Writable("int16s")]),
        tag(0x2010, "CMWhiteBalanceGrayPoint", &[Count(3), Writable("int16u")]),
        tag(0x2020, "CMSaturation", &[Count(3), Writable("int16s")]),
        tag(0x2021, "CMHue", &[Count(3), Writable("int16s")]),
        tag(0x2022, "CMContrast", &[Count(3), Writable("int16s")]),
        tag(0x2023, "CMSharpness", &[Count(3), Writable("int16s")]),
    ],
    ..TableDef::new("Olympus::RawInfo")
};

pub static SUBJECT_DETECT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "SubjectDetectFrameSize", &[Format("int16u[2]")]),
        tag(2, "SubjectDetectArea", &[Format("int16u[4]")]),
        tag(6, "SubjectDetectDetail", &[Format("int16u[4]")]),
        tag(10, "SubjectDetectStatus", &[PrintMap(&[
            (0, "No Data"),
            (257, "Subject and L1 Detail Detected"),
            (258, "Subject and L2 Detail Detected"),
            (260, "Subject Detected, No Details"),
            (515, "Face and Eye Detected"),
            (516, "Face Detected"),
            (771, "Subject Detail or Eye Detected"),
            (772, "No Subject or Face Detected"),
        ])]),
    ],
    ..TableDef::binary_rw("Olympus::SubjectDetectInfo")
};

/// TextInfo tags.
pub static TEXT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "Olympus", "Image"],
    process: Some(process_app12),
    tags: &[
        key("Resolution", "", &[]),
        key("Type", "CameraType", &[
            Group2("Camera"),
            DataMember("CameraType"),
            RawConv(|v, cx| cx.keep("CameraType", v)),
            PrintText(OLYMPUS_CAMERA_TYPES),
        ]),
    ],
    ..TableDef::new("Olympus::TextInfo")
};

/// Thumbnail image information found in MP4 videos (similar in Olympus,Samsung,Sanyo)
pub static THUMBNAIL: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[
        tag(1, "ThumbnailWidth", &[]),
        tag(2, "ThumbnailHeight", &[]),
        tag(3, "ThumbnailLength", &[]),
        tag(4, "ThumbnailOffset", &[IsOffset]),
    ],
    ..TableDef::binary("Olympus::Thumbnail")
};

/// Olympus unknown information tags.
pub static UNKNOWN_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[],
    ..TableDef::new("Olympus::UnknownInfo")
};

/// Tags in WAV files from Olympus PCM linear recorders.
pub static WAV: TableDef = TableDef {
    groups: ["MakerNotes", "", "Audio"],
    first_entry: Some(0),
    tags: &[
        tag(12, "Model", &[Description("Camera Model Name"), Format("string[16]")]),
        tag(28, "FileNumber", &[Format("int32u"), PrintConv(|v, _| sprintf!("%.4d", v))]),
        tag(38, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Format("undef[12]"),
            ValueConv(|v, _| {
                let Some(c) = re!(r"^(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})$").captures(v) else { return Undef; };
                let y = if c[1] < 70 { cat!["20", c[1]] } else { cat!["19", c[1]] };
                cat![y, ":", c[2], ":", c[3], " ", c[4], ":", c[5], ":", c[6]]
            }),
            PrintConv(print_date),
        ]),
        tag(50, "DateTimeEnd", &[
            Group2("Time"),
            Format("undef[12]"),
            ValueConv(|v, _| {
                let Some(c) = re!(r"^(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})$").captures(v) else { return Undef; };
                let y = if c[1] < 70 { cat!["20", c[1]] } else { cat!["19", c[1]] };
                cat![y, ":", c[2], ":", c[3], " ", c[4], ":", c[5], ":", c[6]]
            }),
            PrintConv(print_date),
        ]),
        tag(62, "RecordingTime", &[
            Format("undef[6]"),
            ValueConv(|v, _| re!(r"^(\d{2})(\d{2})").replace(v, "$1:$2:")),
        ]),
        tag(512, "Duration", &[Format("int32u"), ValueConv(|v, _| v / 1000), PrintConv(|v, _| duration(v))]),
        tag(522, "Index01", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(532, "Index02", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(542, "Index03", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(552, "Index04", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(562, "Index05", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(572, "Index06", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(582, "Index07", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(592, "Index08", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(602, "Index09", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(612, "Index10", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(622, "Index11", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(632, "Index12", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(642, "Index13", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(652, "Index14", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(662, "Index15", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(672, "Index16", &[
            Format("int32u"),
            RawConv(|v, _| unless(v == 0xffffffff, v)),
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| duration(v)),
        ]),
    ],
    ..TableDef::binary("Olympus::WAV")
};

/// The "prms" atom in E-M5 MOV videos.
pub static PRMS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(18, "Make", &[Format("string[24]")]),
        tag(44, "Model", &[Description("Camera Model Name"), Format("string[24]"), PrintText(OLYMPUS_CAMERA_TYPES)]),
        tag(131, "DateTime1", &[Group2("Time"), Format("string[24]")]),
        tag(157, "DateTime2", &[Group2("Time"), Format("string[24]")]),
        tag(383, "LensModel", &[Format("string[32]")]),
    ],
    ..TableDef::binary("Olympus::prms")
};

/// Thumbnail information found in 'scrn' atom of MP4 videos from the TG-810.
pub static SCRN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(0, "PreviewImageLength", &[Format("int32u")]),
        tag(4, "PreviewImage", &[
            Group2("Preview"),
            FormatOf("undef", |cx| cx.val[0].clone()),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
    ],
    ..TableDef::binary("Olympus::scrn")
};

/// Yet a different "scrn" atom format.
pub static SCRN2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[tag(2, "OlympusPreview", &[SubTable(&SCRN)])],
    ..TableDef::binary("Olympus::scrn2")
};

/// Thumbnail information found in 'thmb' atom of MP4 videos from the TG-810.
pub static THMB: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(0, "ThumbnailLength", &[Format("int32u")]),
        tag(4, "ThumbnailImage", &[
            Group2("Preview"),
            FormatOf("undef", |cx| cx.val[0].clone()),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
    ],
    ..TableDef::binary("Olympus::thmb")
};

/// Yet a different "thmb" atom format.
pub static THMB2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(0, "ThumbnailWidth", &[Format("int16u")]),
        tag(2, "ThumbnailHeight", &[Format("int16u")]),
        tag(4, "ThumbnailLength", &[Format("int32u")]),
        tag(8, "ThumbnailImage", &[
            Group2("Preview"),
            FormatOf("undef", |cx| cx.val[4].clone()),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
    ],
    ..TableDef::binary("Olympus::thmb2")
};

fn contrast_setting_print(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = v.words();
    cat![v[0], " (min ", v[1], ", max ", v[2], ")"]
}

fn body_firmware_version_print(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = sprintf!("%x", v);
    re!("(.{3})$").replace(&v, ".$1")
}

fn body_firmware_version_print_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = sprintf!("%.3f", v);
    let v = re!(r"\.").replace(&v, "");
    hex(&v)
}

/// "Sequential H, Shot 3; Anti-shock"
fn drive_mode(v: &Value, _: &mut Cx<'_>) -> Value {
    const MODES: Names = &[
        (0, "Single Shot"),
        (1, "Continuous Shooting"),
        (2, "Exposure Bracketing"),
        (3, "White Balance Bracketing"),
        (4, "Exposure+WB Bracketing"),
    ];
    const BRACKETING: Names = &[(0, "AE"), (1, "WB"), (2, "FL"), (3, "MF"), (4, "ISO"), (5, "AE Auto"), (6, "Focus")];
    // the E-M1 and newer models have other numbers
    const NEW_MODES: Names = &[
        // mechanical shutter
        (0x01, "Single Shot"),
        (0x02, "Sequential L"),
        (0x03, "Sequential H"),
        (0x07, "Sequential"),
        // anti-shock
        (0x11, "Single Shot"),
        (0x12, "Sequential L"),
        (0x13, "Sequential H"),
        (0x14, "Self-Timer 12 sec"),
        (0x15, "Self-Timer 2 sec"),
        (0x16, "Custom Self-Timer"),
        (0x17, "Sequential"),
        // electronic shutter
        (0x21, "Single Shot"),
        (0x22, "Sequential L"),
        (0x23, "Sequential H"),
        (0x24, "Self-Timer 2 sec"),
        (0x25, "Self-Timer 12 sec"),
        (0x26, "Custom Self-Timer"),
        (0x27, "Sequential"),
        (0x28, "Sequential SH1"),
        (0x29, "Sequential SH2"),
        (0x30, "HighRes Shot"), // (only E-M models)
        (0x41, "ProCap H"),
        (0x42, "ProCap L"),
        (0x43, "ProCap"),
        (0x48, "ProCap SH1"),
        (0x49, "ProCap SH2"),
    ];
    let [mode, shot, bracketing, _, shutter, new_mode] = &v.first_words();
    let shot = if shot.truthy() { cat![", Shot ", shot] } else { "".into() };
    let shutter = match shutter {
        Undef => "".into(),
        _ if num_eq(shutter, 4) => "".into(), // (this is the electronic shutter, which is the usual one)
        _ => cat!["; ", name_or_unknown(&[(0, "Mechanical shutter"), (2, "Anti-shock")], shutter)],
    };
    let mode = if num_eq(mode, 5) && bracketing.is_defined() {
        cat![re!(", ").replace_all(bits(bracketing, BRACKETING, 32), "+"), " Bracketing"]
    } else if new_mode.truthy() {
        name_or_unknown(NEW_MODES, new_mode)
    } else {
        name_or_unknown(MODES, mode)
    };
    cat![mode, shot, shutter]
}

/// Some names have the number of images: "Focus-stacked (8 images)"
fn stacked_image(v: &Value, inverse: bool, names: &Lookup) -> Value {
    if !inverse {
        let (number, key) = (re!(r" (\d+)").find(v, 1), re!(r" (\d+)").replace(v, " *"));
        let name = names.look_up(&key).filter(|_| number.is_defined());
        return match name {
            Some(name) => re!(r"\*").replace(name, |_: &Groups| number.clone()),
            None => cat!["Unknown (", v, ")"],
        };
    }
    let name = v.lc();
    let number = re!(r"(\d+) images").find(&name, 1);
    let name = re!(r"(\d+) images").replace(name, "* images");
    let found = names.texts.iter().find(|(_, n)| name == n.to_lowercase().as_str());
    match found.filter(|_| number.is_defined()) {
        Some((key, _)) => re!(r"\*").changed(key, |_: &Groups| number.clone()).into(),
        None => Undef,
    }
}

/// "Panorama, Sequence: 1, Panorama: Left to Right"
fn special_mode(v: &Value, _: &mut Cx<'_>) -> Value {
    let modes = list!["Normal", "Unknown (1)", "Fast", "Panorama"];
    let directions = list!["(none)", "Left to Right", "Right to Left", "Bottom to Top", "Top to Bottom"];
    let a = v.words();
    if a.len() < 3 {
        return v.clone();
    }
    let name = |names: &Values, n: &Value| names.at(n, "array element").truthy_or(cat!["Unknown (", n, ")"]);
    cat![name(&modes, &a[0]), ", Sequence: ", a[1], ", Panorama: ", name(&directions, &a[2])]
}

/// The numbers have another meaning for most cameras of the type SX.
fn quality(v: &Value, cx: &mut Cx<'_>) -> Value {
    let camera = cx.get("CameraType");
    let is_sx = re!("^(SX|D4322)").is_match(&camera) && !re!(r"^SX151\b").is_match(&camera);
    let names: Names = if is_sx {
        &[(0, "SQ (Low)"), (1, "HQ (Normal)"), (2, "SHQ (Fine)"), (6, "RAW")]
    } else {
        &[
            (1, "SQ (Low)"),
            (2, "HQ (Normal)"),
            (3, "SHQ (Fine)"),
            (4, "RAW"),
            (5, "Medium-Fine"),
            (6, "Small-Fine"),
            (33, "Uncompressed"),
        ]
    };
    name_or_unknown(names, v)
}

fn name_or_unknown(names: &[(i64, &str)], v: &Value) -> Value {
    names.look_up(v).map_or_else(|| cat!["Unknown (", v, ")"], Value::from)
}
