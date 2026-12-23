// SPDX-License-Identifier: GPL-3.0-or-later
//! Read RIFF/AVI/WAV meta information.

use super::{
    bmp, casio, exif, icc_profile, id3, jpeg2000, nikon, olympus, pentax, print_date, print_file_size, quicktime, ricoh,
    xmp,
};
use super::def::{choice, id, info, key, tag, text_id, Conv, Data, Names, Start, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::engine::tiff::process_exif;
use crate::formats::gps::{to_dms, DmsFormat};
use crate::formats::quicktime_stream::boxes::{process_gps0, process_gsen};
use crate::formats::riff::{
    calc_duration, convert_riff_date, convert_timecode, process_chunks, process_lucas, process_sglt, process_sllt,
    process_stream_data,
};
use crate::value::*;

/// RIFF chunks containing image data (to include in ImageDataHash digest)
pub static IS_IMAGE_DATA: &[&str] = &["ALPH", "ANIM", "ANMF", "LIST_movi", "VP8 ", "VP8L", "data"];

/// Convert RIFF date to EXIF format.
pub static MONTH_NUM: &[(&str, i64)] = &[
    ("Apr", 4),
    ("Aug", 8),
    ("Dec", 12),
    ("Feb", 2),
    ("Jan", 1),
    ("Jul", 7),
    ("Jun", 6),
    ("Mar", 3),
    ("May", 5),
    ("Nov", 11),
    ("Oct", 10),
    ("Sep", 9),
];

/// MIME types of recognized RIFF-format files.
pub static RIFF_MIME_TYPE: TextNames = &[
    ("AVI", "video/x-msvideo"),
    ("LA", "audio/x-nspaudio"),
    ("OFR", "audio/x-ofr"),
    ("PAC", "audio/x-lpac"),
    ("WAV", "audio/x-wav"),
    ("WEBP", "image/webp"),
    ("WV", "audio/x-wavpack"),
];

/// Recognized RIFF variants.
pub static RIFF_TYPE: TextNames = &[
    ("AVI ", "AVI"),
    ("LA02", "LA"),
    ("LA03", "LA"),
    ("LA04", "LA"),
    ("LPAC", "PAC"),
    ("OFR ", "OFR"),
    ("WAVE", "WAV"),
    ("WEBP", "WEBP"),
    ("wvpk", "WV"),
];

pub static DELETABLE_GROUP: TextNames = &[("SEAL", "SEAL"), ("XMP\0", "XMP")];

/// Map of where information is stored in WebP image.
pub static WEBP_MAP: TextNames = &[
    ("C2PA", "RIFF"),
    ("EXIF", "RIFF"),
    ("ExifIFD", "IFD0"),
    ("GPS", "IFD0"),
    ("GlobParamIFD", "IFD0"),
    ("ICCP", "RIFF"),
    ("ICC_Profile", "ICCP"),
    ("IFD0", "EXIF"),
    ("IFD1", "IFD0"),
    ("InteropIFD", "ExifIFD"),
    ("JUMBF", "C2PA"),
    ("MakerNotes", "ExifIFD"),
    ("PrintIM", "IFD0"),
    ("SubIFD", "IFD0"),
    ("XMP", "XMP "),
    ("XMP ", "RIFF"),
];

pub static AUDIO_ENCODING: Names = &[
    (1, "Microsoft PCM"),
    (2, "Microsoft ADPCM"),
    (3, "Microsoft IEEE float"),
    (4, "Compaq VSELP"),
    (5, "IBM CVSD"),
    (6, "Microsoft a-Law"),
    (7, "Microsoft u-Law"),
    (8, "Microsoft DTS"),
    (9, "DRM"),
    (0xa, "WMA 9 Speech"),
    (0xb, "Microsoft Windows Media RT Voice"),
    (0x10, "OKI-ADPCM"),
    (0x11, "Intel IMA/DVI-ADPCM"),
    (0x12, "Videologic Mediaspace ADPCM"),
    (0x13, "Sierra ADPCM"),
    (0x14, "Antex G.723 ADPCM"),
    (0x15, "DSP Solutions DIGISTD"),
    (0x16, "DSP Solutions DIGIFIX"),
    (0x17, "Dialoic OKI ADPCM"),
    (0x18, "Media Vision ADPCM"),
    (0x19, "HP CU"),
    (0x1a, "HP Dynamic Voice"),
    (0x20, "Yamaha ADPCM"),
    (0x21, "SONARC Speech Compression"),
    (0x22, "DSP Group True Speech"),
    (0x23, "Echo Speech Corp."),
    (0x24, "Virtual Music Audiofile AF36"),
    (0x25, "Audio Processing Tech."),
    (0x26, "Virtual Music Audiofile AF10"),
    (0x27, "Aculab Prosody 1612"),
    (0x28, "Merging Tech. LRC"),
    (0x30, "Dolby AC2"),
    (0x31, "Microsoft GSM610"),
    (0x32, "MSN Audio"),
    (0x33, "Antex ADPCME"),
    (0x34, "Control Resources VQLPC"),
    (0x35, "DSP Solutions DIGIREAL"),
    (0x36, "DSP Solutions DIGIADPCM"),
    (0x37, "Control Resources CR10"),
    (0x38, "Natural MicroSystems VBX ADPCM"),
    (0x39, "Crystal Semiconductor IMA ADPCM"),
    (0x3a, "Echo Speech ECHOSC3"),
    (0x3b, "Rockwell ADPCM"),
    (0x3c, "Rockwell DIGITALK"),
    (0x3d, "Xebec Multimedia"),
    (0x40, "Antex G.721 ADPCM"),
    (0x41, "Antex G.728 CELP"),
    (0x42, "Microsoft MSG723"),
    (0x43, "IBM AVC ADPCM"),
    (0x45, "ITU-T G.726"),
    (0x50, "Microsoft MPEG"),
    (0x51, "RT23 or PAC"),
    (0x52, "InSoft RT24"),
    (0x53, "InSoft PAC"),
    (0x55, "MP3"),
    (0x59, "Cirrus"),
    (0x60, "Cirrus Logic"),
    (0x61, "ESS Tech. PCM"),
    (0x62, "Voxware Inc."),
    (0x63, "Canopus ATRAC"),
    (0x64, "APICOM G.726 ADPCM"),
    (0x65, "APICOM G.722 ADPCM"),
    (0x66, "Microsoft DSAT"),
    (0x67, "Microsoft DSAT DISPLAY"),
    (0x69, "Voxware Byte Aligned"),
    (0x70, "Voxware AC8"),
    (0x71, "Voxware AC10"),
    (0x72, "Voxware AC16"),
    (0x73, "Voxware AC20"),
    (0x74, "Voxware MetaVoice"),
    (0x75, "Voxware MetaSound"),
    (0x76, "Voxware RT29HW"),
    (0x77, "Voxware VR12"),
    (0x78, "Voxware VR18"),
    (0x79, "Voxware TQ40"),
    (0x7a, "Voxware SC3"),
    (0x7b, "Voxware SC3"),
    (0x80, "Soundsoft"),
    (0x81, "Voxware TQ60"),
    (0x82, "Microsoft MSRT24"),
    (0x83, "AT&T G.729A"),
    (0x84, "Motion Pixels MVI MV12"),
    (0x85, "DataFusion G.726"),
    (0x86, "DataFusion GSM610"),
    (0x88, "Iterated Systems Audio"),
    (0x89, "Onlive"),
    (0x8a, "Multitude, Inc. FT SX20"),
    (0x8b, "Infocom ITS A/S G.721 ADPCM"),
    (0x8c, "Convedia G729"),
    (0x8d, "Not specified congruency, Inc."),
    (0x91, "Siemens SBC24"),
    (0x92, "Sonic Foundry Dolby AC3 APDIF"),
    (0x93, "MediaSonic G.723"),
    (0x94, "Aculab Prosody 8kbps"),
    (0x97, "ZyXEL ADPCM"),
    (0x98, "Philips LPCBB"),
    (0x99, "Studer Professional Audio Packed"),
    (0xa0, "Malden PhonyTalk"),
    (0xa1, "Racal Recorder GSM"),
    (0xa2, "Racal Recorder G720.a"),
    (0xa3, "Racal G723.1"),
    (0xa4, "Racal Tetra ACELP"),
    (0xb0, "NEC AAC NEC Corporation"),
    (0xff, "AAC"),
    (0x100, "Rhetorex ADPCM"),
    (0x101, "IBM u-Law"),
    (0x102, "IBM a-Law"),
    (0x103, "IBM ADPCM"),
    (0x111, "Vivo G.723"),
    (0x112, "Vivo Siren"),
    (0x120, "Philips Speech Processing CELP"),
    (0x121, "Philips Speech Processing GRUNDIG"),
    (0x123, "Digital G.723"),
    (0x125, "Sanyo LD ADPCM"),
    (0x130, "Sipro Lab ACEPLNET"),
    (0x131, "Sipro Lab ACELP4800"),
    (0x132, "Sipro Lab ACELP8V3"),
    (0x133, "Sipro Lab G.729"),
    (0x134, "Sipro Lab G.729A"),
    (0x135, "Sipro Lab Kelvin"),
    (0x136, "VoiceAge AMR"),
    (0x140, "Dictaphone G.726 ADPCM"),
    (0x150, "Qualcomm PureVoice"),
    (0x151, "Qualcomm HalfRate"),
    (0x155, "Ring Zero Systems TUBGSM"),
    (0x160, "Microsoft Audio1"),
    (0x161, "Windows Media Audio V2 V7 V8 V9 / DivX audio (WMA) / Alex AC3 Audio"),
    (0x162, "Windows Media Audio Professional V9"),
    (0x163, "Windows Media Audio Lossless V9"),
    (0x164, "WMA Pro over S/PDIF"),
    (0x170, "UNISYS NAP ADPCM"),
    (0x171, "UNISYS NAP ULAW"),
    (0x172, "UNISYS NAP ALAW"),
    (0x173, "UNISYS NAP 16K"),
    (0x174, "MM SYCOM ACM SYC008 SyCom Technologies"),
    (0x175, "MM SYCOM ACM SYC701 G726L SyCom Technologies"),
    (0x176, "MM SYCOM ACM SYC701 CELP54 SyCom Technologies"),
    (0x177, "MM SYCOM ACM SYC701 CELP68 SyCom Technologies"),
    (0x178, "Knowledge Adventure ADPCM"),
    (0x180, "Fraunhofer IIS MPEG2AAC"),
    (0x190, "Digital Theater Systems DTS DS"),
    (0x200, "Creative Labs ADPCM"),
    (0x202, "Creative Labs FASTSPEECH8"),
    (0x203, "Creative Labs FASTSPEECH10"),
    (0x210, "UHER ADPCM"),
    (0x215, "Ulead DV ACM"),
    (0x216, "Ulead DV ACM"),
    (0x220, "Quarterdeck Corp."),
    (0x230, "I-Link VC"),
    (0x240, "Aureal Semiconductor Raw Sport"),
    (0x241, "ESST AC3"),
    (0x250, "Interactive Products HSX"),
    (0x251, "Interactive Products RPELP"),
    (0x260, "Consistent CS2"),
    (0x270, "Sony SCX"),
    (0x271, "Sony SCY"),
    (0x272, "Sony ATRAC3"),
    (0x273, "Sony SPC"),
    (0x280, "TELUM Telum Inc."),
    (0x281, "TELUMIA Telum Inc."),
    (0x285, "Norcom Voice Systems ADPCM"),
    (0x300, "Fujitsu FM TOWNS SND"),
    (0x301, "Fujitsu (not specified)"),
    (0x302, "Fujitsu (not specified)"),
    (0x303, "Fujitsu (not specified)"),
    (0x304, "Fujitsu (not specified)"),
    (0x305, "Fujitsu (not specified)"),
    (0x306, "Fujitsu (not specified)"),
    (0x307, "Fujitsu (not specified)"),
    (0x308, "Fujitsu (not specified)"),
    (0x350, "Micronas Semiconductors, Inc. Development"),
    (0x351, "Micronas Semiconductors, Inc. CELP833"),
    (0x400, "Brooktree Digital"),
    (0x401, "Intel Music Coder (IMC)"),
    (0x402, "Ligos Indeo Audio"),
    (0x450, "QDesign Music"),
    (0x500, "On2 VP7 On2 Technologies"),
    (0x501, "On2 VP6 On2 Technologies"),
    (0x680, "AT&T VME VMPCM"),
    (0x681, "AT&T TCP"),
    (0x700, "YMPEG Alpha (dummy for MPEG-2 compressor)"),
    (0x8ae, "ClearJump LiteWave (lossless)"),
    (0x1000, "Olivetti GSM"),
    (0x1001, "Olivetti ADPCM"),
    (0x1002, "Olivetti CELP"),
    (0x1003, "Olivetti SBC"),
    (0x1004, "Olivetti OPR"),
    (0x1100, "Lernout & Hauspie"),
    (0x1101, "Lernout & Hauspie CELP codec"),
    (0x1102, "Lernout & Hauspie SBC codec"),
    (0x1103, "Lernout & Hauspie SBC codec"),
    (0x1104, "Lernout & Hauspie SBC codec"),
    (0x1400, "Norris Comm. Inc."),
    (0x1401, "ISIAudio"),
    (0x1500, "AT&T Soundspace Music Compression"),
    (0x181c, "VoxWare RT24 speech codec"),
    (0x181e, "Lucent elemedia AX24000P Music codec"),
    (0x1971, "Sonic Foundry LOSSLESS"),
    (0x1979, "Innings Telecom Inc. ADPCM"),
    (0x1c07, "Lucent SX8300P speech codec"),
    (0x1c0c, "Lucent SX5363S G.723 compliant codec"),
    (0x1f03, "CUseeMe DigiTalk (ex-Rocwell)"),
    (0x1fc4, "NCT Soft ALF2CD ACM"),
    (0x2000, "FAST Multimedia DVM"),
    (0x2001, "Dolby DTS (Digital Theater System)"),
    (0x2002, "RealAudio 1 / 2 14.4"),
    (0x2003, "RealAudio 1 / 2 28.8"),
    (0x2004, "RealAudio G2 / 8 Cook (low bitrate)"),
    (0x2005, "RealAudio 3 / 4 / 5 Music (DNET)"),
    (0x2006, "RealAudio 10 AAC (RAAC)"),
    (0x2007, "RealAudio 10 AAC+ (RACP)"),
    (0x2500, "Reserved range to 0x2600 Microsoft"),
    (0x3313, "makeAVIS (ffvfw fake AVI sound from AviSynth scripts)"),
    (0x4143, "Divio MPEG-4 AAC audio"),
    (0x4201, "Nokia adaptive multirate"),
    (0x4243, "Divio G726 Divio, Inc."),
    (0x434c, "LEAD Speech"),
    (0x564c, "LEAD Vorbis"),
    (0x5756, "WavPack Audio"),
    (0x674f, "Ogg Vorbis (mode 1)"),
    (0x6750, "Ogg Vorbis (mode 2)"),
    (0x6751, "Ogg Vorbis (mode 3)"),
    (0x676f, "Ogg Vorbis (mode 1+)"),
    (0x6770, "Ogg Vorbis (mode 2+)"),
    (0x6771, "Ogg Vorbis (mode 3+)"),
    (0x7000, "3COM NBX 3Com Corporation"),
    (0x706d, "FAAD AAC"),
    (0x7a21, "GSM-AMR (CBR, no SID)"),
    (0x7a22, "GSM-AMR (VBR, including SID)"),
    (0xa100, "Comverse Infosys Ltd. G723 1"),
    (0xa101, "Comverse Infosys Ltd. AVQSBC"),
    (0xa102, "Comverse Infosys Ltd. OLDSBC"),
    (0xa103, "Symbol Technologies G729A"),
    (0xa104, "VoiceAge AMR WB VoiceAge Corporation"),
    (0xa105, "Ingenient Technologies Inc. G726"),
    (0xa106, "ISO/MPEG-4 advanced audio Coding"),
    (0xa107, "Encore Software Ltd G726"),
    (0xa109, "Speex ACM Codec xiph.org"),
    (0xdfac, "DebugMode SonicFoundry Vegas FrameServer ACM Codec"),
    (0xe708, "Unknown -"),
    (0xf1ac, "Free Lossless Audio Codec FLAC"),
    (0xfffe, "Extensible"),
    (0xffff, "Development"),
];

/// WebP alpha info.
pub static ALPH: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "AlphaPreprocessing", &[Mask(0x3), PrintMap(&[(0, "none"), (1, "Level Reduction")])]),
        key("0.1", "AlphaFiltering", &[
            Mask(0x3),
            PrintMap(&[(0, "none"), (1, "Horizontal"), (2, "Vertical"), (3, "Gradient")]),
        ]),
        key("0.2", "AlphaCompression", &[Mask(0x3), PrintMap(&[(0, "none"), (1, "Lossless")])]),
    ],
    ..TableDef::binary("RIFF::ALPH")
};

/// WebP animation info.
pub static ANIM: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "BackgroundColor", &[Format("int8u[4]")]),
        tag(4, "AnimationLoopCount", &[PrintConv(|v, _| v.truthy_or("inf"))]),
    ],
    ..TableDef::binary("RIFF::ANIM")
};

/// WebP animation frame info.
pub static ANMF: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[tag(12, "Duration", &[
        Format("int32u"),
        RawConv(|v, cx| {
            // the duration is the sum of those for all images
            let duration = v & 0x0fff;
            let sum = cx.value_of("Duration");
            if sum.is_undef() {
                return duration;
            }
            cx.et.value.insert("Duration".into(), sum + duration);
            Undef
        }),
        ValueConv(|v, _| v / 1000),
        PrintConv(|v, _| duration(v)),
    ])],
    ..TableDef::binary("RIFF::ANMF")
};

pub static AVI_HEADER: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[
        tag(0, "FrameRate", &[
            RawConv(|v, _| if v.truthy() { 1e6 / v } else { Undef }),
            PrintConv(|v, _| int(v * 1000 + 0.5) / 1000),
        ]),
        tag(1, "MaxDataRate", &[PrintConv(|v, cx| {
            let is_binary = cx.option("ByteUnit") == "Binary";
            let (unit, large_unit, size) = if is_binary { ("KiB/s", "MiB/s", 1024) } else { ("kB/s", "MB/s", 1000) };
            let rate = v / size;
            if num_gt(&rate, 9999) { sprintf!("%.4g %s", rate / size, large_unit) } else { sprintf!("%.4g %s", rate, unit) }
        })]),
        tag(4, "FrameCount", &[]),
        tag(6, "StreamCount", &[]),
        tag(8, "ImageWidth", &[]),
        tag(9, "ImageHeight", &[]),
    ],
    ..TableDef::binary("RIFF::AVIHeader")
};

/// Acidizer information.
pub static ACIDIZER: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        tag(0, "AcidizerFlags", &[
            Format("int32u"),
            PrintBits(&[
                (0, "One shot"),
                (1, "Root note set"),
                (2, "Stretch"),
                (3, "Disk-based"),
                (4, "High octave"),
            ]),
        ]),
        tag(4, "RootNote", &[
            Format("int16u"),
            PrintMap(&[
                (48, "C"),
                (49, "C#"),
                (50, "D"),
                (51, "D#"),
                (52, "E"),
                (53, "F"),
                (54, "F#"),
                (55, "G"),
                (56, "G#"),
                (57, "A"),
                (58, "A#"),
                (59, "B"),
                (60, "High C"),
                (61, "High C#"),
                (62, "High D"),
                (63, "High D#"),
                (64, "High E"),
                (65, "High F"),
                (66, "High F#"),
                (67, "High G"),
                (68, "High G#"),
                (69, "High A"),
                (70, "High A#"),
                (71, "High B"),
            ]),
        ]),
        tag(12, "Beats", &[Format("int32u")]),
        tag(16, "Meter", &[Format("int16u[2]"), PrintConv(|v, _| re!(r"(\d+) (\d+)").replace(v, "$2/$1"))]),
        tag(20, "Tempo", &[Format("float")]),
    ],
    ..TableDef::binary("RIFF::Acidizer")
};

/// Format and Audio Stream Format chunk data.
pub static AUDIO_FORMAT: TableDef = TableDef {
    groups: ["", "", "Audio"],
    format: "int16u",
    tags: &[
        tag(0, "Encoding", &[PrintHex, PrintMap(AUDIO_ENCODING)]),
        tag(1, "NumChannels", &[]),
        tag(2, "SampleRate", &[Format("int32u")]),
        tag(4, "AvgBytesPerSec", &[Format("int32u")]),
        tag(7, "BitsPerSample", &[]),
    ],
    ..TableDef::binary("RIFF::AudioFormat")
};

/// Broadcast Audio Extension 'bext' information.
pub static BROADCAST_EXT: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        tag(0, "Description", &[Format("string[256]")]),
        tag(256, "Originator", &[Format("string[32]")]),
        tag(288, "OriginatorReference", &[Format("string[32]")]),
        tag(320, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Format("string[18]"),
            ValueConv(|v, _| {
                let t = v.tr("-", ":", "");
                re!(r"^(\d{4}:\d{2}:\d{2})").replace(&t, "$1 ")
            }),
            PrintConv(print_date),
        ]),
        tag(338, "TimeReference", &[
            Format("int32u[2]"),
            ValueConv(|v, _| {
                let v = v.words();
                &v[0] + &v[1] * 4294967296
            }),
        ]),
        tag(346, "BWFVersion", &[Format("int16u")]),
        tag(348, "BWF_UMID", &[
            Format("undef[64]"),
            ValueConv(|v, _| {
                let t = unpack1("H*", v);
                let t = re!("0{64}$").replace(&t, "");
                t.uc()
            }),
        ]),
        tag(602, "CodingHistory", &[FormatOf("string", |cx| Value::from(cx.size - 602))]),
    ],
    ..TableDef::binary("RIFF::BroadcastExt")
};

/// RIFF character set chunk.
pub static CSET: TableDef = TableDef {
    groups: ["", "", "Other"],
    format: "int16u",
    tags: &[
        tag(0, "CodePage", &[RawConv(|v, cx| cx.keep("CodePage", v))]),
        tag(1, "CountryCode", &[]),
        tag(2, "LanguageCode", &[]),
        tag(3, "Dialect", &[]),
    ],
    ..TableDef::binary("RIFF::CSET")
};

/// RIFF composite tags.
pub static COMPOSITE: TableDef = TableDef {
    tags: &[
        key("Duration", "", &[
            Require(&[(0, "RIFF:FrameRate"), (1, "RIFF:FrameCount")]),
            Desire(&[(2, "VideoFrameRate"), (3, "VideoFrameCount")]),
            RawConv(|_, cx| calc_duration(cx.et, &cx.val.to_vec())),
            PrintConv(|v, _| duration(v)),
        ]),
        key("Duration2", "Duration", &[
            Require(&[(0, "RIFF:AvgBytesPerSec")]),
            Desire(&[(1, "FileSize"), (2, "FrameCount"), (3, "VideoFrameCount")]),
            RawConv(|_, cx| {
                if re!("^(LA|OFR|PAC|WV)$").is_match(cx.get("FileType")) || cx.val[2].truthy() || cx.val[3].truthy() {
                    return Undef;
                }
                if !(cx.val[0].truthy() && (cx.get("RIFFDataLen").truthy() || cx.val[1].truthy())) {
                    return Undef;
                }
                cx.get("RIFFDataLen").truthy_or(&cx.val[1]) / &cx.val[0]
            }),
            PrintConv(|v, _| duration(v)),
        ]),
    ],
    ..TableDef::new("RIFF::Composite")
};

/// 64-bit chunk sizes.
pub static DS64: TableDef = TableDef {
    groups: ["", "", "Audio"],
    format: "int64u",
    tags: &[
        tag(0, "RIFFSize64", &[PrintConv(print_file_size)]),
        tag(1, "DataSize64", &[
            DataMember("DataSize64"),
            RawConv(|v, cx| cx.keep("DataSize64", v)),
            PrintConv(print_file_size),
        ]),
        tag(2, "NumberOfSamples64", &[]),
    ],
    ..TableDef::binary("RIFF::DS64")
};

/// Sub chunks of EXIF LIST chunk.
pub static EXIF: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_chunks),
    tags: &[
        key("ecor", "Make", &[Group2("Camera")]),
        key("emdl", "Model", &[Description("Camera Model Name"), Group2("Camera")]),
        key("emnt", "MakerNotes", &[Binary]),
        key("erel", "RelatedImageFile", &[]),
        key("etim", "TimeCreated", &[Group2("Time")]),
        key("eucm", "UserComment", &[PrintConv(|v, cx| cx.exif_text_of("RIFF:UserComment", v))]),
        key("ever", "ExifVersion", &[]),
    ],
    ..TableDef::new("RIFF::Exif")
};

/// Extended AVI Header tags.
pub static EXT_AVI_HDR: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    tags: &[tag(0, "TotalFrameCount", &[])],
    ..TableDef::binary("RIFF::ExtAVIHdr")
};

/// Sub chunks of hdrl LIST chunk.
pub static HDRL: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_chunks),
    tags: &[
        key("IDIT", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            ValueConv(|v, _| convert_riff_date(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("ISMP", "TimeCode", &[]),
        key("LIST_odml", "OpenDML", &[SubTable(&OPEN_DML)]),
        key("LIST_strl", "Stream", &[SubTable(&STREAM)]),
        key("avih", "AVIHeader", &[SubTable(&AVI_HEADER)]),
    ],
    ..TableDef::new("RIFF::Hdrl")
};

/// Sub chunks of INFO LIST chunk.
pub static INFO: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_chunks),
    format: "string",
    tags: &[
        key("AGES", "Rated", &[]),
        key("CMNT", "Comment", &[Group2("Video")]),
        key("CODE", "EncodedBy", &[]),
        key("COMM", "Comments", &[]),
        key("DIRC", "Directory", &[]),
        key("DISP", "SoundSchemeTitle", &[]),
        key("DTIM", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            ValueConv(|v, _| {
                let mut v = v.clone();
                let items = v.words();
                if items.len() != 2 {
                    return Undef;
                }
                if re!(r"^\d{4}:\d{2}:\d{2} \d{2}:\d{2}:\d{2}$").is_match(&v) {
                    return v.clone();
                }
                v = 1e-7 * (&items[0] * 4294967296 + &items[1]);
                if v != 0 {
                    v -= 134774 * 24 * 3600;
                }
                unix_time(v, false)
            }),
            PrintConv(print_date),
        ]),
        key("GENR", "Genre", &[]),
        key("IARL", "ArchivalLocation", &[]),
        key("IART", "Artist", &[Group2("Author")]),
        key("IAS1", "FirstLanguage", &[]),
        key("IAS2", "SecondLanguage", &[]),
        key("IAS3", "ThirdLanguage", &[]),
        key("IAS4", "FourthLanguage", &[]),
        key("IAS5", "FifthLanguage", &[]),
        key("IAS6", "SixthLanguage", &[]),
        key("IAS7", "SeventhLanguage", &[]),
        key("IAS8", "EighthLanguage", &[]),
        key("IAS9", "NinthLanguage", &[]),
        key("IBSU", "BaseURL", &[]),
        key("ICAS", "DefaultAudioStream", &[]),
        key("ICDS", "CostumeDesigner", &[]),
        key("ICMS", "Commissioned", &[]),
        key("ICMT", "Comment", &[]),
        key("ICNM", "Cinematographer", &[]),
        key("ICNT", "Country", &[]),
        key("ICOP", "Copyright", &[Group2("Author")]),
        key("ICRD", "DateCreated", &[
            Group2("Time"),
            ValueConv(|v, _| re!("-").replace_all(v, ":")),
            PrintConv(print_date),
        ]),
        key("ICRP", "Cropped", &[]),
        key("IDIM", "Dimensions", &[]),
        key("IDIT", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            ValueConv(|v, _| convert_riff_date(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        key("IDPI", "DotsPerInch", &[]),
        key("IDST", "DistributedBy", &[]),
        key("IEDT", "EditedBy", &[]),
        key("IENC", "EncodedBy", &[]),
        key("IENG", "Engineer", &[]),
        key("IGNR", "Genre", &[]),
        key("IKEY", "Keywords", &[]),
        key("ILGT", "Lightness", &[]),
        key("ILGU", "LogoURL", &[]),
        key("ILIU", "LogoIconURL", &[]),
        key("ILNG", "Language", &[]),
        key("IMBI", "MoreInfoBannerImage", &[]),
        key("IMBU", "MoreInfoBannerURL", &[]),
        key("IMED", "Medium", &[]),
        key("IMIT", "MoreInfoText", &[]),
        key("IMIU", "MoreInfoURL", &[]),
        key("IMUS", "MusicBy", &[]),
        key("INAM", "Title", &[]),
        key("IPDS", "ProductionDesigner", &[]),
        key("IPLT", "NumColors", &[]),
        key("IPRD", "Product", &[]),
        key("IPRO", "ProducedBy", &[]),
        key("IRIP", "RippedBy", &[]),
        key("IRTD", "Rating", &[]),
        key("ISBJ", "Subject", &[]),
        key("ISFT", "Software", &[ValueConv(|v, _| {
            let t = re!(r"(\s*\x00)+$").replace(v, "");
            let t = re!(r"(\s*\x00)").replace(&t, ", ");
            re!(r"\x00+").replace_all(&t, "")
        })]),
        key("ISGN", "SecondaryGenre", &[]),
        key("ISHP", "Sharpness", &[]),
        key("ISMP", "TimeCode", &[]),
        key("ISRC", "Source", &[]),
        key("ISRF", "SourceForm", &[]),
        key("ISTD", "ProductionStudio", &[]),
        key("ISTR", "Starring", &[]),
        key("ITCH", "Technician", &[]),
        key("ITRK", "TrackNumber", &[]),
        key("IWMU", "WatermarkURL", &[]),
        key("IWRI", "WrittenBy", &[]),
        key("LANG", "Language", &[]),
        key("LOCA", "Location", &[]),
        key("PRT1", "Part", &[]),
        key("PRT2", "NumberOfParts", &[]),
        key("RATE", "Rate", &[Group2("Video")]),
        key("STAR", "Starring", &[]),
        key("STAT", "Statistics", &[
            Group2("Video"),
            PrintConvs(&[
                Conv::Func(|v, _| cat![v, " frames captured"]),
                Conv::Func(|v, _| cat![v, " dropped"]),
                Conv::Func(|v, _| cat!["Data rate ", v]),
                Conv::Map(&[(0, "Bad"), (1, "OK")]),
            ]),
        ]),
        key("TAPE", "TapeName", &[Group2("Video")]),
        key("TCDO", "EndTimecode", &[
            Group2("Video"),
            ValueConv(|v, _| v * 1e-7),
            PrintConv(|v, _| convert_timecode(v).into()),
        ]),
        key("TCOD", "StartTimecode", &[
            Group2("Video"),
            ValueConv(|v, _| v * 1e-7),
            PrintConv(|v, _| convert_timecode(v).into()),
        ]),
        key("TITL", "Title", &[]),
        key("TLEN", "Length", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " s"])]),
        key("TORG", "Organization", &[]),
        key("TRCK", "TrackNumber", &[]),
        key("TURL", "URL", &[]),
        key("TVER", "Version", &[]),
        key("VMAJ", "VegasVersionMajor", &[Group2("Video")]),
        key("VMIN", "VegasVersionMinor", &[Group2("Video")]),
        key("YEAR", "Year", &[]),
    ],
    ..TableDef::new("RIFF::Info")
};

/// Instrument chunk.
pub static INSTRUMENT: TableDef = TableDef {
    groups: ["", "", "Audio"],
    format: "int8s",
    tags: &[
        tag(0, "UnshiftedNote", &[]),
        tag(1, "FineTune", &[]),
        tag(2, "Gain", &[]),
        tag(3, "LowNote", &[]),
        tag(4, "HighNote", &[]),
        tag(5, "LowVelocity", &[]),
        tag(6, "HighVelocity", &[]),
    ],
    ..TableDef::binary("RIFF::Instrument")
};

/// The maker notes used by some digital cameras.
pub static JUNK: TableDef = TableDef { groups: ["", "", "Audio"], tags: &[], ..TableDef::binary("RIFF::Junk") };

/// RIFF info.
pub static MAIN: TableDef = TableDef {
    process: Some(process_chunks),
    tags: &[
        key("ALPH", "ALPH", &[SubTable(&ALPH)]),
        key("ANIM", "ANIM", &[SubTable(&ANIM)]),
        key("ANMF", "ANMF", &[SubTable(&ANMF)]),
        key("C2PA", "JUMBF", &[SubTable(&jpeg2000::MAIN), Deletable]),
        key("CSET", "CharacterSet", &[SubTable(&CSET)]),
        choice(text_id("EXIF"), &[
            info("EXIF", &[
                DataCondition(|cx| re!(r"^(II\x2a\x00|MM\x00\x2a)").is_match(cx.data)),
                SubDirectory(&SubDir { process: Some(process_exif), ..SubDir::of(&exif::MAIN) }),
            ]),
            info("EXIF", &[
                DataCondition(|cx| {
                    re!(r"^Exif\x00\x00(II\x2a\x00|MM\x00\x2a)").is_match(cx.data)
                        && (cx.warn_minor("Improper EXIF header", 1) || true)
                }),
                SubDirectory(&SubDir {
                    start: Some(Start::At(6)),
                    process: Some(process_exif),
                    ..SubDir::of(&exif::MAIN)
                }),
            ]),
            info("UnknownEXIF", &[Binary]),
        ]),
        key("ICCP", "ICC_Profile", &[SubTable(&icc_profile::MAIN)]),
        key("ID3 ", "ID3-2", &[SubTable(&id3::MAIN)]),
        key("IDIT", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            ValueConv(|v, _| convert_riff_date(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        choice(text_id("JUNK"), &[
            info("OlympusJunk", &[StartsWith(b"OLYMDigital Camera"), SubTable(&olympus::AVI)]),
            info("CasioJunk", &[
                StartsWith(b"QVMI"),
                SubDirectory(&SubDir {
                    dir_name: "IFD0",
                    start: Some(Start::At(10)),
                    byte_order: "BigEndian",
                    more: &[("Multi", Data::Int(0))],
                    ..SubDir::of(&exif::MAIN)
                }),
            ]),
            info("RicohJunk", &[
                StartsWith(b"ucmt"),
                SubDirectory(&SubDir { process: Some(process_chunks), ..SubDir::of(&ricoh::AVI) }),
            ]),
            info("PentaxJunk", &[StartsWith(b"IIII\x01\0"), SubTable(&pentax::JUNK)]),
            info("PentaxJunk2", &[StartsWith(b"PENTDigital Camera"), SubTable(&pentax::JUNK2)]),
            info("LucasJunk", &[
                DataCondition(|cx| re!("^0G(DA|PS)").is_match(cx.data)),
                SubDirectory(&SubDir { process: Some(process_lucas), ..SubDir::of(&quicktime::STREAM) }),
            ]),
            info("TextJunk", &[RawConv(|v, _| re!(r"^([^\x00-\x1f\x7f-\xff]+)\x00*$").find(v, 1))]),
        ]),
        key("JUNQ", "OldXMP", &[Binary]),
        key("LIST_INF0", "Info", &[SubTable(&INFO)]),
        key("LIST_INFO", "Info", &[SubTable(&INFO)]),
        key("LIST_Tdat", "Tdat", &[SubTable(&TDAT)]),
        key("LIST_adtl", "AssociatedDataList", &[SubTable(&MAIN)]),
        key("LIST_exif", "Exif", &[SubTable(&EXIF)]),
        key("LIST_hdrl", "Hdrl", &[SubTable(&HDRL)]),
        key("LIST_hydt", "PentaxData", &[SubDirectory(&SubDir {
            process: Some(process_chunks),
            ..SubDir::of(&pentax::AVI)
        })]),
        key("LIST_ncdt", "NikonData", &[SubDirectory(&SubDir {
            process: Some(process_chunks),
            ..SubDir::of(&nikon::AVI)
        })]),
        key("LIST_pntx", "PentaxData2", &[SubDirectory(&SubDir {
            process: Some(process_chunks),
            ..SubDir::of(&pentax::AVI)
        })]),
        key("SEAL", "SEAL", &[SubTable(&xmp::SEAL)]),
        key("SGLT", "BikeBroAccel", &[SubDirectory(&SubDir {
            process: Some(process_sglt),
            ..SubDir::of(&quicktime::STREAM)
        })]),
        key("SLLT", "BikeBroGPS", &[SubDirectory(&SubDir {
            process: Some(process_sllt),
            ..SubDir::of(&quicktime::STREAM)
        })]),
        key("VP8 ", "VP8Bitstream", &[
            DataCondition(|cx| re!(r"(?s)^...\x9d\x01\x2a").is_match(cx.data)),
            SubTable(&VP8),
        ]),
        key("VP8L", "VP8L", &[StartsWith(b"/"), SubTable(&VP8L)]),
        key("VP8X", "VP8X", &[SubTable(&VP8X)]),
        key("XMP\0", "XMP", &[
            Condition(|cx| cx.warn_minor("Incorrect XMP tag ID", 1) || true),
            SubTable(&xmp::MAIN),
        ]),
        key("XMP ", "XMP", &[SubTable(&xmp::MAIN)]),
        key("_PMX", "XMP", &[SubTable(&xmp::MAIN)]),
        key("aXML", "", &[SubTable(&xmp::XML)]),
        key("acid", "Acidizer", &[SubTable(&ACIDIZER)]),
        key("afsp", "", &[]),
        key("bext", "BroadcastExtension", &[SubTable(&BROADCAST_EXT)]),
        key("cue ", "CuePoints", &[Binary]),
        key("ds64", "DataSize64", &[SubTable(&DS64)]),
        key("fact", "NumberOfSamples", &[RawConv(|v, _| get32u(v, 0))]),
        key("fmt ", "AudioFormat", &[SubTable(&AUDIO_FORMAT)]),
        key("gps0", "GPSTrack", &[
            SubDirectory(&SubDir { process: Some(process_gps0), ..SubDir::of(&quicktime::STREAM) }),
            SetGroups("RIFF"),
        ]),
        key("gsen", "GSensor", &[
            SubDirectory(&SubDir { process: Some(process_gsen), ..SubDir::of(&quicktime::STREAM) }),
            SetGroups("RIFF"),
        ]),
        key("guan", "Guano", &[]),
        key("iXML", "", &[SubTable(&xmp::XML)]),
        key("id3 ", "ID3", &[SubTable(&id3::MAIN)]),
        key("inst", "Instrument", &[SubTable(&INSTRUMENT)]),
        key("labl", "CuePointLabel", &[
            Priority(0),
            ValueConv(|v, _| {
                let str = v.substr_from(4);
                let str = re!(r"\x00+$").replace(&str, "");
                cat![unpack1("V", v), " ", str]
            }),
        ]),
        key("list", "ListType", &[]),
        key("ltxt", "LabeledText", &[
            Priority(0),
            ValueConv(|v, _| {
                let mut items = unpack("VVa4vvvv", v);
                items[2] = cat!["'", items[2], "'"];
                let txt = v.substr_from(18);
                let txt = re!(r"\x00+$").replace(&txt, "");
                list![items, &txt].join(" ")
            }),
        ]),
        key("note", "CuePointNote", &[
            Priority(0),
            ValueConv(|v, _| {
                let str = v.substr_from(4);
                let str = re!(r"\x00+$").replace(&str, "");
                cat![unpack1("V", v), " ", str]
            }),
        ]),
        key("olym", "Olym", &[SubTable(&olympus::WAV)]),
        key("plst", "Playlist", &[Binary]),
        key("smpl", "Sampler", &[SubTable(&SAMPLER)]),
        key("tx_USER", "UserText", &[SubTable(&USER_TEXT)]),
        key("tx_Unknown", "Text", &[]),
    ],
    ..TableDef::new("RIFF::Main")
};

/// Open DML tags.
pub static OPEN_DML: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_chunks),
    tags: &[key("dmlh", "ExtendedAVIHeader", &[SubTable(&EXT_AVI_HDR)])],
    ..TableDef::new("RIFF::OpenDML")
};

/// Sampler chunk.
pub static SAMPLER: TableDef = TableDef {
    groups: ["", "", "Audio"],
    format: "int32u",
    tags: &[
        tag(0, "Manufacturer", &[]),
        tag(1, "Product", &[]),
        tag(2, "SamplePeriod", &[]),
        tag(3, "MIDIUnityNote", &[]),
        tag(4, "MIDIPitchFraction", &[]),
        tag(5, "SMPTEFormat", &[PrintMap(&[
            (0, "none"),
            (24, "24 fps"),
            (25, "25 fps"),
            (29, "29 fps"),
            (30, "30 fps"),
        ])]),
        tag(6, "SMPTEOffset", &[ValueConv(|v, _| {
            let str = sprintf!("%.8x", v);
            re!("(..)(..)(..)(..)").replace(&str, "$1:$2:$3:$4")
        })]),
        tag(7, "NumSampleLoops", &[]),
        tag(8, "SamplerDataLen", &[]),
        tag(9, "SamplerData", &[Binary, FormatOf("undef", |cx| Value::from(cx.size - 40))]),
    ],
    ..TableDef::binary("RIFF::Sampler")
};

pub static STREAM: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_chunks),
    tags: &[
        key("strd", "StreamData", &[SubTable(&STREAM_DATA)]),
        choice(text_id("strf"), &[
            info("AudioFormat", &[Condition(|cx| cx.get("RIFFStreamType") == "auds"), SubTable(&AUDIO_FORMAT)]),
            info("VideoFormat", &[Condition(|cx| cx.get("RIFFStreamType") == "vids"), SubTable(&bmp::MAIN)]),
            info("TextFormat", &[
                Condition(|cx| cx.get("RIFFStreamType") == "txts"),
                Hidden,
                RawConv(|_, cx| {
                    if !cx.option("ExtractEmbedded").truthy() {
                        cx.warn_minor("Use ExtractEmbedded option to extract timed text", 3);
                    }
                    Undef
                }),
            ]),
        ]),
        key("strh", "StreamHeader", &[SubTable(&STREAM_HEADER)]),
        key("strn", "StreamName", &[]),
    ],
    ..TableDef::new("RIFF::Stream")
};

pub static STREAM_DATA: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_stream_data),
    tags: &[
        key("AVIF", "AVIF", &[SubDirectory(&SubDir {
            dir_name: "IFD0",
            start: Some(Start::At(8)),
            byte_order: "LittleEndian",
            ..SubDir::of(&exif::MAIN)
        })]),
        key("CASI", "CasioData", &[SubTable(&casio::AVI)]),
        key("Zora", "VendorName", &[]),
        key("unknown", "UnknownData", &[RawConv(|v, _| when(re!(r"^[^\x00-\x1f\x7f-\xff]+$").is_match(v), v))]),
    ],
    ..TableDef::new("RIFF::StreamData")
};

pub static STREAM_HEADER: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(0, "StreamType", &[
            Format("string[4]"),
            RawConv(|v, cx| {
                cx.set("RIFFStreamNum", cx.get("RIFFStreamNum").truthy_or(0) + 1);
                cx.keep("RIFFStreamType", v)
            }),
            PrintText(&[
                ("auds", "Audio"),
                ("iavs", "Interleaved Audio+Video"),
                ("mids", "MIDI"),
                ("txts", "Text"),
                ("vids", "Video"),
            ]),
        ]),
        choice(id(1), &[
            info("AudioCodec", &[
                Condition(|cx| cx.get("RIFFStreamType") == "auds"),
                Format("string[4]"),
                RawConv(|v, cx| {
                    // remember this by the number of the stream
                    let mut codecs = cx.get("RIFFStreamCodec").as_list().map(|c| c.to_vec()).unwrap_or_default();
                    let number = cx.get("RIFFStreamNum").to_int();
                    let i = usize::try_from(number - 1).ok().or_else(|| codecs.len().checked_sub(1));
                    let Some(i) = i else {
                        cx.set("RIFFStreamCodec", Value::list(codecs));
                        return fail("Modification of non-creatable array value attempted, subscript -1");
                    };
                    if codecs.len() <= i {
                        codecs.resize(i + 1, Undef);
                    }
                    codecs[i] = v.clone();
                    cx.set("RIFFStreamCodec", Value::list(codecs));
                    v.clone()
                }),
            ]),
            info("VideoCodec", &[
                Condition(|cx| cx.get("RIFFStreamType") == "vids"),
                Format("string[4]"),
                RawConv(|v, cx| {
                    // remember this by the number of the stream
                    let mut codecs = cx.get("RIFFStreamCodec").as_list().map(|c| c.to_vec()).unwrap_or_default();
                    let number = cx.get("RIFFStreamNum").to_int();
                    let i = usize::try_from(number - 1).ok().or_else(|| codecs.len().checked_sub(1));
                    let Some(i) = i else {
                        cx.set("RIFFStreamCodec", Value::list(codecs));
                        return fail("Modification of non-creatable array value attempted, subscript -1");
                    };
                    if codecs.len() <= i {
                        codecs.resize(i + 1, Undef);
                    }
                    codecs[i] = v.clone();
                    cx.set("RIFFStreamCodec", Value::list(codecs));
                    v.clone()
                }),
            ]),
            info("Codec", &[
                Format("string[4]"),
                RawConv(|v, cx| {
                    // remember this by the number of the stream
                    let mut codecs = cx.get("RIFFStreamCodec").as_list().map(|c| c.to_vec()).unwrap_or_default();
                    let number = cx.get("RIFFStreamNum").to_int();
                    let i = usize::try_from(number - 1).ok().or_else(|| codecs.len().checked_sub(1));
                    let Some(i) = i else {
                        cx.set("RIFFStreamCodec", Value::list(codecs));
                        return fail("Modification of non-creatable array value attempted, subscript -1");
                    };
                    if codecs.len() <= i {
                        codecs.resize(i + 1, Undef);
                    }
                    codecs[i] = v.clone();
                    cx.set("RIFFStreamCodec", Value::list(codecs));
                    v.clone()
                }),
            ]),
        ]),
        choice(id(5), &[
            info("AudioSampleRate", &[
                Condition(|cx| cx.get("RIFFStreamType") == "auds"),
                Format("rational64u"),
                ValueConv(|v, _| if v.truthy() { 1 / v } else { 0.into() }),
                PrintConv(|v, _| int(v * 100 + 0.5) / 100),
            ]),
            info("VideoFrameRate", &[
                Condition(|cx| cx.get("RIFFStreamType") == "vids"),
                Format("rational64u"),
                RawConv(|v, _| if v.truthy() { 1 / v } else { Undef }),
                PrintConv(|v, _| int(v * 1000 + 0.5) / 1000),
            ]),
            info("StreamSampleRate", &[
                Format("rational64u"),
                ValueConv(|v, _| if v.truthy() { 1 / v } else { 0.into() }),
                PrintConv(|v, _| int(v * 1000 + 0.5) / 1000),
            ]),
        ]),
        choice(id(8), &[
            info("AudioSampleCount", &[Condition(|cx| cx.get("RIFFStreamType") == "auds")]),
            info("VideoFrameCount", &[Condition(|cx| cx.get("RIFFStreamType") == "vids")]),
            info("StreamSampleCount", &[]),
        ]),
        tag(
            10,
            "Quality",
            &[PrintConv(|v, _| if v == "4294967295" { "Default".into() } else { v.clone() })],
        ),
        tag(11, "SampleSize", &[PrintConv(|v, _| {
            if v.truthy() {
                cat![v, " byte", if v == 1 { "" } else { "s" }]
            } else {
                "Variable".into()
            }
        })]),
    ],
    ..TableDef::binary("RIFF::StreamHeader")
};

/// Sub chunks of Tdat LIST chunk.
pub static TDAT: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_chunks),
    tags: &[],
    ..TableDef::new("RIFF::Tdat")
};

/// Streamed USER txts written by Momento M6 dashcam.
pub static USER_TEXT: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        tag(28, "GPSAltitude", &[Format("int32u"), ValueConv(|v, _| v / 10)]),
        tag(40, "Accelerometer", &[Format("float[3]")]),
        tag(56, "GPSSpeed", &[Format("float")]),
        tag(60, "GPSLatitude", &[
            Format("float"),
            ValueConv(|v, _| {
                let deg = int(v / 100);
                &deg + (v - &deg * 100) / 60
            }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(64, "GPSLongitude", &[
            Format("float"),
            ValueConv(|v, _| {
                let deg = int(v / 100);
                -(&deg + (v - &deg * 100) / 60)
            }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(68, "GPSDateTime", &[
            Description("GPS Date/Time"),
            Group2("Time"),
            Format("int32u"),
            ValueConv(|v, _| unix_time(v, false)),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::binary("RIFF::UserText")
};

/// VP8 bitstream.
pub static VP8: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "VP8Version", &[
            Mask(0xe),
            PrintMap(&[
                (0, "0 (bicubic reconstruction, normal loop)"),
                (1, "1 (bilinear reconstruction, simple loop)"),
                (2, "2 (bilinear reconstruction, no loop)"),
                (3, "3 (no reconstruction, no loop)"),
            ]),
        ]),
        tag(6, "ImageWidth", &[Priority(0), Format("int16u"), Mask(0x3fff)]),
        tag(8, "ImageHeight", &[Priority(0), Format("int16u"), Mask(0x3fff)]),
        key("6.1", "HorizontalScale", &[Format("int16u"), Mask(0xc000)]),
        key("8.1", "VerticalScale", &[Format("int16u"), Mask(0xc000)]),
    ],
    ..TableDef::binary("RIFF::VP8")
};

/// WebP lossless info.
pub static VP8L: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(1, "ImageWidth", &[
            Priority(0),
            Format("int16u"),
            RawConv(|v, cx| {
                cx.override_file_type(&cat![cx.value_of("FileType"), " (lossless)"].to_text(), None, Some("webp"));
                v.clone()
            }),
            ValueConv(|v, _| (v & 0x3fff) + 1),
        ]),
        tag(2, "ImageHeight", &[Priority(0), Format("int32u"), ValueConv(|v, _| (v >> 6 & 0x3fff) + 1)]),
        tag(4, "AlphaIsUsed", &[Mask(0x10), PrintMap(&[(0, "No"), (1, "Yes")])]),
    ],
    ..TableDef::binary("RIFF::VP8L")
};

/// WebP extended info.
pub static VP8X: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "WebP_Flags", &[
            Description("WebP Flags"),
            Format("int32u"),
            PrintBits(&[(1, "Animation"), (2, "XMP"), (3, "EXIF"), (4, "Alpha"), (5, "ICC Profile")]),
        ]),
        tag(4, "ImageWidth", &[Format("int32u"), ValueConv(|v, _| (v & 0xffffff) + 1)]),
        tag(6, "ImageHeight", &[Format("int32u"), ValueConv(|v, _| (v >> 8) + 1)]),
    ],
    ..TableDef::binary("RIFF::VP8X")
};
