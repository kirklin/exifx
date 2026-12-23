// SPDX-License-Identifier: GPL-3.0-or-later
//! Read QuickTime and MP4 meta information.

use super::{
    audible, canon, cbor, dji, exif, flir, font, fujifilm, gm, gopro, icc_profile, jpeg, jpeg2000, kandao, kodak,
    microsoft, mini, minolta, nikon, olympus, panasonic, parrot, pentax, plist, print_date, ricoh, samsung, sanyo, sony,
    vivo, xmp, Cx,
};
use super::def::{
    bytes, choice, id, info, key, tag, text_id, Base, Conv, Data, Lookup, Names, Start, SubDir, TableDef, TextNames,
};
use super::def::Attr::*;
use crate::ValueType;
use crate::engine::tiff;
use crate::engine::dirs::DirInfo;
use crate::engine::jpeg::process_jpeg_sub;
use crate::engine::table::table;
use crate::formats::exif::{print_exposure_time, print_f_number, print_fraction};
use crate::formats::exif::ifd::process_exif;
use crate::formats::gps::{print_time_stamp, to_degrees, to_dms, DmsFormat};
use crate::formats::id3::{get_genre_id, print_genre};
use crate::formats::ligo_gps::{process_gku, process_ligo_gps_dir, process_ligo_json_dir};
use crate::formats::plist::process_binary_plist_dir;
use crate::formats::quicktime::{calc_rotation, ee_warn, process_mov};
use crate::formats::quicktime::convert::{
    calc_sample_rate, convert_chapter_list, convert_iso6709, fix_wrong_format, get_matrix_structure,
    get_rotation_matrix, print_chapter, print_gps_coordinates, unpack_lang,
};
use crate::formats::quicktime::dirs::{
    process_encoding_params, process_hybrid, process_keys, process_meta_data, process_meta_keys, process_nextbase,
    process_rights, process_sample_desc,
};
use crate::formats::quicktime::items::{
    parse_alternatives, parse_content_describes, parse_item_info_entry, parse_item_location, parse_item_prop_assoc,
};
use crate::formats::quicktime_stream::process_free_gps;
use crate::formats::quicktime_stream::boxes::{
    process_360fly, process_3gf, process_camm, process_fmas, process_garmin_gps, process_gdat, process_gps0,
    process_gsen, process_kenwood, process_nbmt, process_wolfbox,
};
use crate::formats::quicktime_stream::samples::process_mebx;
use crate::formats::quicktime_stream::text::{process_gps_log, process_subtitles, process_tx3g};
use crate::formats::quicktime_stream::trailers::{process_insta360_dir, process_ttad};
use crate::formats::riff::process_chunks;
use crate::formats::xmp::{format_xmp_date, xmp_date};
use crate::value::*;
use crate::write::quicktime::{check_qt_value, lang_info, write_quicktime};
use crate::write::quicktime::keys::{write_keys, write_nextbase};
use crate::write::quicktime::values::{conv_inv_iso6709, print_inv_gps_coordinates};
use crate::write::tiff::make_tiff_header;
use crate::write::xmp::{process_gspherical, write_gspherical};

pub static EE_BOX: &[(&str, TextNames)] = &[
    ("", &[("GPS ", "main"), ("gps ", "moov")]),
    ("camm", &[
        ("co64", "stbl"),
        ("stco", "stbl"),
        ("stsc", "stbl"),
        ("stsz", "stbl"),
        ("stts", "stbl"),
        ("stz2", "stbl"),
    ]),
    ("ctbx", &[
        ("co64", "stbl"),
        ("stco", "stbl"),
        ("stsc", "stbl"),
        ("stsz", "stbl"),
        ("stts", "stbl"),
        ("stz2", "stbl"),
    ]),
    ("data", &[
        ("co64", "stbl"),
        ("stco", "stbl"),
        ("stsc", "stbl"),
        ("stsz", "stbl"),
        ("stts", "stbl"),
        ("stz2", "stbl"),
    ]),
    ("meta", &[
        ("co64", "stbl"),
        ("stco", "stbl"),
        ("stsc", "stbl"),
        ("stsz", "stbl"),
        ("stts", "stbl"),
        ("stz2", "stbl"),
    ]),
    ("sbtl", &[
        ("co64", "stbl"),
        ("stco", "stbl"),
        ("stsc", "stbl"),
        ("stsz", "stbl"),
        ("stts", "stbl"),
        ("stz2", "stbl"),
    ]),
    ("text", &[
        ("co64", "stbl"),
        ("stco", "stbl"),
        ("stsc", "stbl"),
        ("stsz", "stbl"),
        ("stts", "stbl"),
        ("stz2", "stbl"),
    ]),
    ("vide", &[
        ("JPEG", "stsd"),
        ("co64", "stbl"),
        ("stco", "stbl"),
        ("stsc", "stbl"),
        ("stsz", "stbl"),
        ("stts", "stbl"),
        ("stz2", "stbl"),
    ]),
];

/// Media types for which we have separate Keys tables (AudioKeys, VideoKeys)
pub static AV_TYPE: TextNames = &[("soun", "Audio"), ("vide", "Video")];

/// Properties which don't get inherited from the parent 1 = parent doesn't inherit this property 2 = parent doesn't
/// inherit, but child does.
pub static DONT_INHERIT: &[(&str, i64)] = &[
    ("colr", 2),
    ("hvcC", 2),
    ("imir", 1),
    ("irot", 1),
    ("ispe", 1),
    ("pasp", 1),
    ("pixi", 1),
];

/// QuickTime data atom encodings for string types.
pub static STRING_ENCODING: Names = &[(1, "UTF8"), (2, "UTF16"), (3, "ShiftJIS"), (4, "UTF8"), (5, "UTF16")];

pub static DUP_DIR_OK: &[&str] = &["----", "ipco", "iref", "moof", "sdpd", "traf"];

/// Tags that may be duplicated and directories that may contain duplicate tags (used only to avoid warnings when
/// Validate-ing)
pub static DUP_TAG_OK: &[&str] = &[
    "----", "CCDT", "cdsc", "csgm", "dimg", "free", "infe", "maxr", "mdat", "moof", "sbgp", "sgpd",
    "trak", "uuid",
];

/// Boxes to save when ExtractEmbedded is set to 2 or higher.
pub static EE_BOX2: &[(&str, TextNames)] = &[("vide", &[("avcC", "stsd")])];

/// Look up file type from ftyp atom type, with MIME type in comment if known.
pub static FTYP_LOOKUP: TextNames = &[
    ("3g2a", "3GPP2 Media (.3G2) compliant with 3GPP2 C.S0050-0 V1.0"),
    ("3g2b", "3GPP2 Media (.3G2) compliant with 3GPP2 C.S0050-A V1.0.0"),
    ("3g2c", "3GPP2 Media (.3G2) compliant with 3GPP2 C.S0050-B v1.0"),
    ("3ge6", "3GPP (.3GP) Release 6 MBMS Extended Presentations"),
    ("3ge7", "3GPP (.3GP) Release 7 MBMS Extended Presentations"),
    ("3gg6", "3GPP Release 6 General Profile"),
    ("3gp1", "3GPP Media (.3GP) Release 1 (probably non-existent)"),
    ("3gp2", "3GPP Media (.3GP) Release 2 (probably non-existent)"),
    ("3gp3", "3GPP Media (.3GP) Release 3 (probably non-existent)"),
    ("3gp4", "3GPP Media (.3GP) Release 4"),
    ("3gp5", "3GPP Media (.3GP) Release 5"),
    ("3gp6", "3GPP Media (.3GP) Release 6"),
    ("3gs7", "3GPP Media (.3GP) Release 7 Streaming Servers"),
    ("CAEP", "Canon Digital Camera"),
    ("CDes", "Convergent Design"),
    ("F4A ", "Audio for Adobe Flash Player 9+ (.F4A)"),
    ("F4B ", "Audio Book for Adobe Flash Player 9+ (.F4B)"),
    ("F4P ", "Protected Video for Adobe Flash Player 9+ (.F4P)"),
    ("F4V ", "Video for Adobe Flash Player 9+ (.F4V)"),
    ("JP2 ", "JPEG 2000 Image (.JP2) [ISO 15444-1 ?]"),
    ("JP20", "Unknown, from GPAC samples (prob non-existent)"),
    ("KDDI", "3GPP2 EZmovie for KDDI 3G cellphones"),
    ("M4A ", "Apple iTunes AAC-LC (.M4A) Audio"),
    ("M4B ", "Apple iTunes AAC-LC (.M4B) Audio Book"),
    ("M4P ", "Apple iTunes AAC-LC (.M4P) AES Protected Audio"),
    ("M4V ", "Apple iTunes Video (.M4V) Video"),
    ("M4VH", "Apple TV (.M4V)"),
    ("M4VP", "Apple iPhone (.M4V)"),
    ("MPPI", "Photo Player, MAF [ISO/IEC 23000-3]"),
    ("MSNV", "MPEG-4 (.MP4) for SonyPSP"),
    ("NDAS", "MP4 v2 [ISO 14496-14] Nero Digital AAC Audio"),
    ("NDSC", "MPEG-4 (.MP4) Nero Cinema Profile"),
    ("NDSH", "MPEG-4 (.MP4) Nero HDTV Profile"),
    ("NDSM", "MPEG-4 (.MP4) Nero Mobile Profile"),
    ("NDSP", "MPEG-4 (.MP4) Nero Portable Profile"),
    ("NDSS", "MPEG-4 (.MP4) Nero Standard Profile"),
    ("NDXC", "H.264/MPEG-4 AVC (.MP4) Nero Cinema Profile"),
    ("NDXH", "H.264/MPEG-4 AVC (.MP4) Nero HDTV Profile"),
    ("NDXM", "H.264/MPEG-4 AVC (.MP4) Nero Mobile Profile"),
    ("NDXP", "H.264/MPEG-4 AVC (.MP4) Nero Portable Profile"),
    ("NDXS", "H.264/MPEG-4 AVC (.MP4) Nero Standard Profile"),
    ("ROSS", "Ross Video"),
    ("XAVC", "Sony XAVC"),
    ("aax ", "Audible Enhanced Audiobook (.AAX)"),
    ("avc1", "MP4 Base w/ AVC ext [ISO 14496-12:2005]"),
    ("avif", "AV1 Image File Format (.AVIF)"),
    ("avio", "AV1 Intra-Only Image (.AVIF)"),
    ("avis", "AV1 Image Sequence (.AVIF)"),
    ("caqv", "Casio Digital Camera"),
    ("crx ", "Canon Raw (.CRX)"),
    ("da0a", "DMB MAF w/ MPEG Layer II aud, MOT slides, DLS, JPG/PNG/MNG images"),
    ("da0b", "DMB MAF, extending DA0A, with 3GPP timed text, DID, TVA, REL, IPMP"),
    ("da1a", "DMB MAF audio with ER-BSAC audio, JPG/PNG/MNG images"),
    ("da1b", "DMB MAF, extending da1a, with 3GPP timed text, DID, TVA, REL, IPMP"),
    ("da2a", "DMB MAF aud w/ HE-AAC v2 aud, MOT slides, DLS, JPG/PNG/MNG images"),
    ("da2b", "DMB MAF, extending da2a, with 3GPP timed text, DID, TVA, REL, IPMP"),
    ("da3a", "DMB MAF aud with HE-AAC aud, JPG/PNG/MNG images"),
    ("da3b", "DMB MAF, extending da3a w/ BIFS, 3GPP timed text, DID, TVA, REL, IPMP"),
    ("dmb1", "DMB MAF supporting all the components defined in the specification"),
    ("dmpf", "Digital Media Project"),
    ("drc1", "Dirac (wavelet compression), encapsulated in ISO base media (MP4)"),
    ("dv1a", "DMB MAF vid w/ AVC vid, ER-BSAC aud, BIFS, JPG/PNG/MNG images, TS"),
    ("dv1b", "DMB MAF, extending dv1a, with 3GPP timed text, DID, TVA, REL, IPMP"),
    ("dv2a", "DMB MAF vid w/ AVC vid, HE-AAC v2 aud, BIFS, JPG/PNG/MNG images, TS"),
    ("dv2b", "DMB MAF, extending dv2a, with 3GPP timed text, DID, TVA, REL, IPMP"),
    ("dv3a", "DMB MAF vid w/ AVC vid, HE-AAC aud, BIFS, JPG/PNG/MNG images, TS"),
    ("dv3b", "DMB MAF, extending dv3a, with 3GPP timed text, DID, TVA, REL, IPMP"),
    ("dvr1", "DVB (.DVB) over RTP"),
    ("dvt1", "DVB (.DVB) over MPEG-2 Transport Stream"),
    ("heic", "High Efficiency Image Format HEVC still image (.HEIC)"),
    ("heix", "High Efficiency Image Format still image (.HEIF)"),
    ("hevc", "High Efficiency Image Format HEVC sequence (.HEICS)"),
    ("isc2", "ISMACryp 2.0 Encrypted File"),
    ("iso2", "MP4 Base Media v2 [ISO 14496-12:2005]"),
    ("iso3", "MP4 Base Media v3"),
    ("iso4", "MP4 Base Media v4"),
    ("iso5", "MP4 Base Media v5"),
    ("iso6", "MP4 Base Media v6"),
    ("iso7", "MP4 Base Media v7"),
    ("iso8", "MP4 Base Media v8"),
    ("iso9", "MP4 Base Media v9"),
    ("isom", "MP4 Base Media v1 [IS0 14496-12:2003]"),
    ("jpm ", "JPEG 2000 Compound Image (.JPM) [ISO 15444-6]"),
    ("jpx ", "JPEG 2000 with extensions (.JPX) [ISO 15444-2]"),
    ("miaf", "Multi-Image Application Format (.AVIF)"),
    ("mif1", "High Efficiency Image Format still image (.HEIF)"),
    ("mif3", "Multi-Image Format v3"),
    ("mj2s", "Motion JPEG 2000 [ISO 15444-3] Simple Profile"),
    ("mjp2", "Motion JPEG 2000 [ISO 15444-3] General Profile"),
    ("mmp4", "MPEG-4/3GPP Mobile Profile (.MP4/3GP) (for NTT)"),
    ("mp21", "MPEG-21 [ISO/IEC 21000-9]"),
    ("mp41", "MP4 v1 [ISO 14496-1:ch13]"),
    ("mp42", "MP4 v2 [ISO 14496-14]"),
    ("mp71", "MP4 w/ MPEG-7 Metadata [per ISO 14496-12]"),
    ("mqt ", "Sony / Mobile QuickTime (.MQV) US Patent 7,477,830 (Sony Corp)"),
    ("msf1", "High Efficiency Image Format sequence (.HEIFS)"),
    ("msf3", "Multi-Sequence Format v3"),
    ("odcf", "OMA DCF DRM Format 2.0 (OMA-TS-DRM-DCF-V2_0-20060303-A)"),
    ("opf2", "OMA PDCF DRM Format 2.1 (OMA-TS-DRM-DCF-V2_1-20070724-C)"),
    ("opx2", "OMA PDCF DRM + XBS extensions (OMA-TS-DRM_XBS-V1_0-20070529-C)"),
    ("pana", "Panasonic Digital Camera"),
    ("qt  ", "Apple QuickTime (.MOV/QT)"),
    ("sdv ", "SD Memory Card Video"),
    ("ssc1", "Samsung stereoscopic, single stream"),
    ("ssc2", "Samsung stereoscopic, dual stream"),
];

/// Atoms required for generating ImageDataHash.
pub static HASH_BOX: &[(&str, TextNames)] = &[
    ("soun", &[
        ("co64", "stbl"),
        ("stco", "stbl"),
        ("stsc", "stbl"),
        ("stsz", "stbl"),
        ("stts", "stbl"),
        ("stz2", "stbl"),
    ]),
    ("vide", &[
        ("co64", "stbl"),
        ("stco", "stbl"),
        ("stsc", "stbl"),
        ("stsz", "stbl"),
        ("stts", "stbl"),
        ("stz2", "stbl"),
    ]),
];

/// Image types in AVIF and HEIC files.
pub static IS_IMAGE_DATA: &[&str] = &["av01", "avc1", "hvc1", "hvt1", "lhv1"];

/// MIME types for all entries in the ftypLookup with file extensions (defaults to 'video/mp4' if not found in this
/// lookup)
pub static MIME_LOOKUP: TextNames = &[
    ("3G2", "video/3gpp2"),
    ("3GP", "video/3gpp"),
    ("AAX", "audio/vnd.audible.aax"),
    ("AVIF", "image/avif"),
    ("CRX", "video/x-canon-crx"),
    ("DVB", "video/vnd.dvb.file"),
    ("F4A", "audio/mp4"),
    ("F4B", "audio/mp4"),
    ("HEIC", "image/heic"),
    ("HEICS", "image/heic-sequence"),
    ("HEIF", "image/heif"),
    ("HEIFS", "image/heif-sequence"),
    ("HEVC", "image/heic-sequence"),
    ("JP2", "image/jp2"),
    ("JPM", "image/jpm"),
    ("JPX", "image/jpx"),
    ("M4A", "audio/mp4"),
    ("M4B", "audio/mp4"),
    ("M4P", "audio/mp4"),
    ("M4V", "video/x-m4v"),
    ("MOV", "video/quicktime"),
    ("MQV", "video/quicktime"),
];

pub static QT_FLAGS: Names = &[
    (0, "undef"),
    (1, "UTF-8"),
    (2, "UTF-16"),
    (3, "ShiftJIS"),
    (4, "UTF-8 sort"),
    (5, "UTF-16 sort"),
    (13, "JPEG"),
    (14, "PNG"),
    (21, "signed int"),
    (22, "unsigned int"),
    (23, "float"),
    (24, "double"),
    (27, "BMP"),
    (28, "QT atom"),
    (65, "int8s"),
    (66, "int16s"),
    (67, "int32s"),
    (70, "float[2] point"),
    (71, "float[2] size"),
    (72, "float[4] rect"),
    (74, "int64s"),
    (75, "int8u"),
    (76, "int16u"),
    (77, "int32u"),
    (78, "int64u"),
    (79, "double[3][3]"),
];

/// Path to Keys/ItemList/UserData tags stored in tracks.
pub static TRACK_PATH: TextNames = &[
    ("MOV-Movie-Track-Meta-ItemList", "Keys"),
    ("MOV-Movie-Track-UserData", "UserData"),
    ("MOV-Movie-Track-UserData-Meta-ItemList", "ItemList"),
];

/// Use extension to determine file type.
pub static USE_EXT: TextNames = &[("GLV", "MP4")];

pub static DIR_MAP: &[(&str, TextNames)] = &[
    ("CR3", &[
        ("CanonVRD", "UUID-Canon2"),
        ("ExifIFD", "UUID-Canon"),
        ("GPS", "UUID-Canon"),
        ("IFD0", "UUID-Canon"),
        ("Movie", "MOV"),
        ("UUID-Canon", "Movie"),
        ("UUID-Canon2", "MOV"),
        ("XMP", "MOV"),
    ]),
    ("HEIC", &[
        ("EXIF", "ItemInformation"),
        ("ExifIFD", "IFD0"),
        ("GPS", "IFD0"),
        ("GlobParamIFD", "IFD0"),
        ("ICC_Profile", "ItemPropertyContainer"),
        ("IFD0", "EXIF"),
        ("IFD1", "IFD0"),
        ("InteropIFD", "ExifIFD"),
        ("ItemInformation", "Meta"),
        ("ItemPropertyContainer", "Meta"),
        ("MakerNotes", "ExifIFD"),
        ("Meta", "MOV"),
        ("PrintIM", "IFD0"),
        ("SubIFD", "IFD0"),
        ("XMP", "ItemInformation"),
    ]),
    ("MIF3", &[
        ("EXIF", "Mini"),
        ("ExifIFD", "IFD0"),
        ("GPS", "IFD0"),
        ("GlobParamIFD", "IFD0"),
        ("ICC_Profile", "Mini"),
        ("IFD0", "EXIF"),
        ("IFD1", "IFD0"),
        ("InteropIFD", "ExifIFD"),
        ("MakerNotes", "ExifIFD"),
        ("Mini", "MOV"),
        ("PrintIM", "IFD0"),
        ("SubIFD", "IFD0"),
        ("XMP", "Mini"),
    ]),
    ("MOV", &[
        ("AudioKeys", "Track"),
        ("GSpherical", "SphericalVideoXML"),
        ("ItemList", "Meta"),
        ("Keys", "Movie"),
        ("Meta", "UserData"),
        ("Microsoft", "UserData"),
        ("Movie", "MOV"),
        ("QuickTime", "ItemList"),
        ("SphericalVideoXML", "Track"),
        ("Track", "Movie"),
        ("UserData", "Movie"),
        ("VideoKeys", "Track"),
        ("XMP", "UserData"),
    ]),
    ("MP4", &[
        ("AudioKeys", "Track"),
        ("GSpherical", "SphericalVideoXML"),
        ("ItemList", "Meta"),
        ("Keys", "Movie"),
        ("Meta", "UserData"),
        ("Microsoft", "UserData"),
        ("Movie", "MOV"),
        ("QuickTime", "ItemList"),
        ("SphericalVideoXML", "Track"),
        ("Track", "Movie"),
        ("UserData", "Movie"),
        ("VideoKeys", "Track"),
        ("XMP", "MOV"),
    ]),
];

/// Boxes that may exist in an "empty" Meta box:
pub static EMPTY_META: TextNames = &[
    ("ctry", "Country"),
    ("free", "Free"),
    ("hdlr", "Handler"),
    ("keys", "Keys"),
    ("lang", "Language"),
];

/// Starting word for Keys tags which use a full tag ID.
pub static FULL_KEYS_ID: &[&str] = &["com", "samsung", "xiaomi"];

/// Convert ExifTool Format to QuickTime type.
pub static QT_FORMAT: &[(&str, i64)] = &[
    ("double", 24),
    ("float", 23),
    ("int16s", 21),
    ("int16u", 22),
    ("int32s", 21),
    ("int32u", 22),
    ("int64s", 21),
    ("int64u", 22),
    ("int8s", 21),
    ("int8u", 22),
    ("string", 1),
    ("undef", 0),
];

/// HEVC configuration.
pub static AV1_CONFIG: TableDef = TableDef {
    groups: ["", "", "Video"],
    first_entry: Some(0),
    tags: &[
        tag(0, "AV1ConfigurationVersion", &[Mask(0x7f)]),
        tag(1, "SeqProfile", &[Unknown, Mask(0xe0)]),
        tag(2, "SeqTier0", &[Unknown, Mask(0x80)]),
        tag(3, "InitialDelaySamples", &[
            Unknown,
            RawConv(|v, _| if (v & 0x10).truthy() { Undef } else { (v & 0x0f) + 1 }),
        ]),
        key("1.1", "SeqLevelIdx0", &[Unknown, Mask(0x1f)]),
        key("2.1", "HighBitDepth", &[Unknown, Mask(0x40)]),
        key("2.2", "TwelveBit", &[Unknown, Mask(0x20)]),
        key("2.3", "ChromaFormat", &[
            Mask(0x1c),
            PrintMap(&[(0, "YUV 4:4:4"), (2, "YUV 4:2:2"), (3, "YUV 4:2:0"), (7, "Monochrome 4:0:0")]),
        ]),
        key("2.4", "ChromaSamplePosition", &[
            Mask(0x3),
            PrintMap(&[(0, "Unknown"), (1, "Vertical"), (2, "Colocated"), (3, "(reserved)")]),
        ]),
    ],
    ..TableDef::binary("QuickTime::AV1Config")
};

pub static ACCEL360_FLY: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        tag(1, "AccelMode", &[Unknown]),
        tag(2, "SampleTime", &[
            Group2("Video"),
            Format("int64u"),
            ValueConv(|v, _| v / 1e6),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(10, "AccelYPR", &[Format("float[3]")]),
    ],
    ..TableDef::binary("QuickTime::Accel360Fly")
};

/// MP4 audio media header.
pub static AUDIO_HEADER: TableDef = TableDef {
    groups: ["", "", "Audio"],
    format: "int16u",
    tags: &[tag(2, "Balance", &[Format("fixed16s")])],
    ..TableDef::binary("QuickTime::AudioHeader")
};

/// Keys tags in the audio track.
pub static AUDIO_KEYS: TableDef = TableDef {
    groups: ["", "AudioKeys", "Audio"],
    process: Some(process_keys),
    write: Some(write_keys),
    check: Some(check_qt_value),
    lang_info: Some(lang_info),
    writable: "1",
    write_group: "AudioKeys",
    tags: &[
        key("player.movie.audio.balance", "Balance", &[]),
        key("player.movie.audio.bass", "Bass", &[]),
        key("player.movie.audio.gain", "AudioGain", &[]),
        key("player.movie.audio.mute", "Mute", &[Format("int8u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        key("player.movie.audio.pitchshift", "PitchShift", &[]),
        key("player.movie.audio.treble", "Treble", &[]),
    ],
    ..TableDef::new("QuickTime::AudioKeys")
};

/// APRF atom information.
pub static AUDIO_PROF: TableDef = TableDef {
    groups: ["", "", "Audio"],
    format: "int32u",
    tags: &[
        tag(0, "AudioProfileVersion", &[Unknown]),
        tag(1, "AudioTrackID", &[]),
        tag(2, "AudioCodec", &[Format("undef[4]")]),
        tag(3, "AudioCodecInfo", &[Unknown, PrintConv(|v, _| sprintf!("0x%.4x", v))]),
        tag(4, "AudioAttributes", &[PrintBits(&[(0, "Encrypted"), (1, "Variable bitrate"), (2, "Dual mono")])]),
        tag(5, "AudioAvgBitrate", &[ValueConv(|v, _| v * 1000), PrintConv(|v, _| bitrate(v))]),
        tag(6, "AudioMaxBitrate", &[ValueConv(|v, _| v * 1000), PrintConv(|v, _| bitrate(v))]),
        tag(7, "AudioSampleRate", &[]),
        tag(8, "AudioChannels", &[]),
    ],
    ..TableDef::binary("QuickTime::AudioProf")
};

/// 4-character Vendor ID codes.
pub static VENDOR_ID: TextNames = &[
    (" KD ", "Kodak"),
    ("AR.D", "Parrot AR.Drone"),
    ("FFMP", "FFmpeg"),
    ("GIC ", "General Imaging Co."),
    ("KMPI", "Konica-Minolta"),
    ("NIKO", "Nikon"),
    ("SMI ", "Sorenson Media Inc."),
    ("ZORA", "Zoran Corporation"),
    ("appl", "Apple"),
    ("fe20", "Olympus (fe20)"),
    ("kdak", "Kodak"),
    ("leic", "Leica"),
    ("mino", "Minolta"),
    ("niko", "Nikon"),
    ("olym", "Olympus"),
    ("pana", "Panasonic"),
    ("pent", "Pentax"),
    ("pr01", "Olympus (pr01)"),
    ("sany", "Sanyo"),
];

/// MP4 audio sample description box.
pub static AUDIO_SAMPLE_DESC: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_hybrid),
    tags: &[
        tag(0x0004, "AudioFormat", &[
            Format("undef[4]"),
            RawConv(|v, cx| {
                cx.set("AudioFormat", v);
                if !re!(r"(?i)^[\w ]{4}$").is_match(v) {
                    return Undef;
                }
                if v == "drms" && cx.get("FileType") == "M4A" {
                    cx.override_file_type("M4P", None, None);
                }
                v.clone()
            }),
        ]),
        tag(0x0014, "AudioVendorID", &[
            Condition(|cx| cx.get("AudioFormat") != "mp4s"),
            Format("undef[4]"),
            RawConv(|v, _| unless(v == "\0\0\0\0", v)),
            PrintText(VENDOR_ID),
        ]),
        tag(0x0018, "AudioChannels", &[Format("int16u")]),
        tag(0x001a, "AudioBitsPerSample", &[Format("int16u")]),
        tag(0x0020, "AudioSampleRate", &[Format("fixed32u")]),
        key("SA3D", "SpatialAudio", &[SubTable(&SPATIAL_AUDIO)]),
        key("btrt", "BitrateInfo", &[SubTable(&BITRATE)]),
        key("chan", "AudioChannelLayout", &[SubTable(&CHANNEL_LAYOUT)]),
        key("damr", "DecodeConfig", &[SubTable(&DECODE_CONFIG)]),
        key("pinf", "PurchaseInfo", &[SubTable(&PROTECTION_INFO)]),
        key("sinf", "ProtectionInfo", &[SubTable(&PROTECTION_INFO)]),
        key("wave", "Wave", &[SubTable(&WAVE)]),
    ],
    ..TableDef::new("QuickTime::AudioSampleDesc")
};

/// 'btrt' atom information.
pub static BITRATE: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    priority: Some(0),
    tags: &[tag(0, "BufferSize", &[]), tag(1, "MaxBitrate", &[]), tag(2, "AverageBitrate", &[])],
    ..TableDef::binary("QuickTime::Bitrate")
};

/// Compressed movie atoms.
pub static CMOVIE: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[key("dcom", "Compression", &[])],
    ..TableDef::new("QuickTime::CMovie")
};

pub static CHANNEL_LABEL: Names = &[
    (0, "Unused"),
    (1, "Left"),
    (2, "Right"),
    (3, "Center"),
    (4, "LFEScreen"),
    (5, "LeftSurround"),
    (6, "RightSurround"),
    (7, "LeftCenter"),
    (8, "RightCenter"),
    (9, "CenterSurround"),
    (10, "LeftSurroundDirect"),
    (11, "RightSurroundDirect"),
    (12, "TopCenterSurround"),
    (13, "VerticalHeightLeft"),
    (14, "VerticalHeightCenter"),
    (15, "VerticalHeightRight"),
    (16, "TopBackLeft"),
    (17, "TopBackCenter"),
    (18, "TopBackRight"),
    (33, "RearSurroundLeft"),
    (34, "RearSurroundRight"),
    (35, "LeftWide"),
    (36, "RightWide"),
    (37, "LFE2"),
    (38, "LeftTotal"),
    (39, "RightTotal"),
    (40, "HearingImpaired"),
    (41, "Narration"),
    (42, "Mono"),
    (43, "DialogCentricMix"),
    (44, "CenterSurroundDirect"),
    (45, "Haptic"),
    (100, "UseCoordinates"),
    (200, "Ambisonic_W"),
    (201, "Ambisonic_X"),
    (202, "Ambisonic_Y"),
    (203, "Ambisonic_Z"),
    (204, "MS_Mid"),
    (205, "MS_Side"),
    (206, "XY_X"),
    (207, "XY_Y"),
    (301, "HeadphonesLeft"),
    (302, "HeadphonesRight"),
    (304, "ClickTrack"),
    (305, "ForeignLanguage"),
    (400, "Discrete"),
    (65536, "Discrete_0"),
    (65537, "Discrete_1"),
    (65538, "Discrete_2"),
    (65539, "Discrete_3"),
    (65540, "Discrete_4"),
    (65541, "Discrete_5"),
    (65542, "Discrete_6"),
    (65543, "Discrete_7"),
    (65544, "Discrete_8"),
    (65545, "Discrete_9"),
    (65546, "Discrete_10"),
    (65547, "Discrete_11"),
    (65548, "Discrete_12"),
    (65549, "Discrete_13"),
    (65550, "Discrete_14"),
    (65551, "Discrete_15"),
    (131071, "Discrete_65535"),
    (4294967295, "Unknown"),
];

/// Audio channel layout.
pub static CHANNEL_LAYOUT: TableDef = TableDef {
    groups: ["", "", "Audio"],
    data_members: &[id(0), id(8)],
    tags: &[
        tag(4, "LayoutFlags", &[
            Format("int16u"),
            RawConv(|v, cx| cx.keep("LayoutFlags", v)),
            PrintMap(&[
                (0, "UseDescriptions"),
                (1, "UseBitmap"),
                (100, "Mono"),
                (101, "Stereo"),
                (102, "StereoHeadphones"),
                (103, "MatrixStereo"),
                (104, "MidSide"),
                (105, "XY"),
                (106, "Binaural"),
                (107, "Ambisonic_B_Format"),
                (108, "Quadraphonic"),
                (109, "Pentagonal"),
                (110, "Hexagonal"),
                (111, "Octagonal"),
                (112, "Cube"),
                (113, "MPEG_3_0_A"),
                (114, "MPEG_3_0_B"),
                (115, "MPEG_4_0_A"),
                (116, "MPEG_4_0_B"),
                (117, "MPEG_5_0_A"),
                (118, "MPEG_5_0_B"),
                (119, "MPEG_5_0_C"),
                (120, "MPEG_5_0_D"),
                (121, "MPEG_5_1_A"),
                (122, "MPEG_5_1_B"),
                (123, "MPEG_5_1_C"),
                (124, "MPEG_5_1_D"),
                (125, "MPEG_6_1_A"),
                (126, "MPEG_7_1_A"),
                (127, "MPEG_7_1_B"),
                (128, "MPEG_7_1_C"),
                (129, "Emagic_Default_7_1"),
                (130, "SMPTE_DTV"),
                (131, "ITU_2_1"),
                (132, "ITU_2_2"),
                (133, "DVD_4"),
                (134, "DVD_5"),
                (135, "DVD_6"),
                (136, "DVD_10"),
                (137, "DVD_11"),
                (138, "DVD_18"),
                (139, "AudioUnit_6_0"),
                (140, "AudioUnit_7_0"),
                (141, "AAC_6_0"),
                (142, "AAC_6_1"),
                (143, "AAC_7_0"),
                (144, "AAC_Octagonal"),
                (145, "TMH_10_2_std"),
                (146, "TMH_10_2_full"),
                (147, "DiscreteInOrder"),
                (148, "AudioUnit_7_0_Front"),
                (149, "AC3_1_0_1"),
                (150, "AC3_3_0"),
                (151, "AC3_3_1"),
                (152, "AC3_3_0_1"),
                (153, "AC3_2_1_1"),
                (154, "AC3_3_1_1"),
                (155, "EAC_6_0_A"),
                (156, "EAC_7_0_A"),
                (157, "EAC3_6_1_A"),
                (158, "EAC3_6_1_B"),
                (159, "EAC3_6_1_C"),
                (160, "EAC3_7_1_A"),
                (161, "EAC3_7_1_B"),
                (162, "EAC3_7_1_C"),
                (163, "EAC3_7_1_D"),
                (164, "EAC3_7_1_E"),
                (165, "EAC3_7_1_F"),
                (166, "EAC3_7_1_G"),
                (167, "EAC3_7_1_H"),
                (168, "DTS_3_1"),
                (169, "DTS_4_1"),
                (170, "DTS_6_0_A"),
                (171, "DTS_6_0_B"),
                (172, "DTS_6_0_C"),
                (173, "DTS_6_1_A"),
                (174, "DTS_6_1_B"),
                (175, "DTS_6_1_C"),
                (176, "DTS_7_0"),
                (177, "DTS_7_1"),
                (178, "DTS_8_0_A"),
                (179, "DTS_8_0_B"),
                (180, "DTS_8_1_A"),
                (181, "DTS_8_1_B"),
                (182, "DTS_6_1_D"),
                (183, "AAC_7_1_B"),
                (65535, "Unknown"),
            ]),
        ]),
        tag(6, "AudioChannels", &[
            Condition(|cx| cx.get("LayoutFlags") != 0 && cx.get("LayoutFlags") != 1),
            Format("int16u"),
        ]),
        tag(8, "AudioChannelTypes", &[
            Condition(|cx| cx.get("LayoutFlags") == 1),
            Format("int32u"),
            PrintBits(&[
                (0, "Left"),
                (1, "Right"),
                (2, "Center"),
                (3, "LFEScreen"),
                (4, "LeftSurround"),
                (5, "RightSurround"),
                (6, "LeftCenter"),
                (7, "RightCenter"),
                (8, "CenterSurround"),
                (9, "LeftSurroundDirect"),
                (10, "RightSurroundDirect"),
                (11, "TopCenterSurround"),
                (12, "VerticalHeightLeft"),
                (13, "VerticalHeightCenter"),
                (14, "VerticalHeightRight"),
                (15, "TopBackLeft"),
                (16, "TopBackCenter"),
                (17, "TopBackRight"),
            ]),
        ]),
        tag(12, "NumChannelDescriptions", &[
            Condition(|cx| cx.get("LayoutFlags") == 1),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("NumChannelDescriptions", v)),
        ]),
        tag(16, "Channel1Label", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 0),
            Format("int32u"),
            PrintMap(CHANNEL_LABEL),
        ]),
        tag(20, "Channel1Flags", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 0),
            Format("int32u"),
            PrintBits(&[(0, "Rectangular"), (1, "Spherical"), (2, "Meters")]),
        ]),
        tag(24, "Channel1Coordinates", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 0),
            Format("float[3]"),
        ]),
        tag(36, "Channel2Label", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 1),
            Format("int32u"),
            PrintMap(CHANNEL_LABEL),
        ]),
        tag(40, "Channel2Flags", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 1),
            Format("int32u"),
            PrintBits(&[(0, "Rectangular"), (1, "Spherical"), (2, "Meters")]),
        ]),
        tag(44, "Channel2Coordinates", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 1),
            Format("float[3]"),
        ]),
        tag(56, "Channel3Label", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 2),
            Format("int32u"),
            PrintMap(CHANNEL_LABEL),
        ]),
        tag(60, "Channel3Flags", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 2),
            Format("int32u"),
            PrintBits(&[(0, "Rectangular"), (1, "Spherical"), (2, "Meters")]),
        ]),
        tag(64, "Channel3Coordinates", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 2),
            Format("float[3]"),
        ]),
        tag(76, "Channel4Label", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 3),
            Format("int32u"),
            PrintMap(CHANNEL_LABEL),
        ]),
        tag(80, "Channel4Flags", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 3),
            Format("int32u"),
            PrintBits(&[(0, "Rectangular"), (1, "Spherical"), (2, "Meters")]),
        ]),
        tag(84, "Channel4Coordinates", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 3),
            Format("float[3]"),
        ]),
        tag(96, "Channel5Label", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 4),
            Format("int32u"),
            PrintMap(CHANNEL_LABEL),
        ]),
        tag(100, "Channel5Flags", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 4),
            Format("int32u"),
            PrintBits(&[(0, "Rectangular"), (1, "Spherical"), (2, "Meters")]),
        ]),
        tag(104, "Channel5Coordinates", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 4),
            Format("float[3]"),
        ]),
        tag(116, "Channel6Label", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 5),
            Format("int32u"),
            PrintMap(CHANNEL_LABEL),
        ]),
        tag(120, "Channel6Flags", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 5),
            Format("int32u"),
            PrintBits(&[(0, "Rectangular"), (1, "Spherical"), (2, "Meters")]),
        ]),
        tag(124, "Channel6Coordinates", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 5),
            Format("float[3]"),
        ]),
        tag(136, "Channel7Label", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 6),
            Format("int32u"),
            PrintMap(CHANNEL_LABEL),
        ]),
        tag(140, "Channel7Flags", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 6),
            Format("int32u"),
            PrintBits(&[(0, "Rectangular"), (1, "Spherical"), (2, "Meters")]),
        ]),
        tag(144, "Channel7Coordinates", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 6),
            Format("float[3]"),
        ]),
        tag(156, "Channel8Label", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 7),
            Format("int32u"),
            PrintMap(CHANNEL_LABEL),
        ]),
        tag(160, "Channel8Flags", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 7),
            Format("int32u"),
            PrintBits(&[(0, "Rectangular"), (1, "Spherical"), (2, "Meters")]),
        ]),
        tag(164, "Channel8Coordinates", &[
            Condition(|cx| cx.get("LayoutFlags") == 1 && cx.get("NumChannelDescriptions") > 7),
            Format("float[3]"),
        ]),
    ],
    ..TableDef::binary("QuickTime::ChannelLayout")
};

/// 'clap' atom information.
pub static CLEAN_APERTURE: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "rational64s",
    tags: &[
        tag(0, "CleanApertureWidth", &[]),
        tag(1, "CleanApertureHeight", &[]),
        tag(2, "CleanApertureOffsetX", &[]),
        tag(3, "CleanApertureOffsetY", &[]),
    ],
    ..TableDef::binary("QuickTime::CleanAperture")
};

/// (NOTE: conversions are the same as Image::ExifTool::ICC_Profile::ColorRep tags)
pub static COLOR_REP: TableDef = TableDef {
    groups: ["", "", "Video"],
    first_entry: Some(0),
    tags: &[
        tag(0, "ColorProfiles", &[Format("undef[4]")]),
        tag(4, "ColorPrimaries", &[
            Format("int16u"),
            PrintMap(&[
                (1, "BT.709"),
                (2, "Unspecified"),
                (4, "BT.470 System M (historical)"),
                (5, "BT.470 System B, G (historical)"),
                (6, "BT.601"),
                (7, "SMPTE 240"),
                (8, "Generic film (color filters using illuminant C)"),
                (9, "BT.2020, BT.2100"),
                (10, "SMPTE 428 (CIE 1931 XYZ)"),
                (11, "SMPTE RP 431-2"),
                (12, "SMPTE EG 432-1"),
                (22, "EBU Tech. 3213-E"),
            ]),
        ]),
        tag(6, "TransferCharacteristics", &[
            Format("int16u"),
            PrintMap(&[
                (0, "For future use (0)"),
                (1, "BT.709"),
                (2, "Unspecified"),
                (3, "For future use (3)"),
                (4, "BT.470 System M (historical)"),
                (5, "BT.470 System B, G (historical)"),
                (6, "BT.601"),
                (7, "SMPTE 240 M"),
                (8, "Linear"),
                (9, "Logarithmic (100 : 1 range)"),
                (10, "Logarithmic (100 * Sqrt(10) : 1 range)"),
                (11, "IEC 61966-2-4"),
                (12, "BT.1361"),
                (13, "sRGB or sYCC"),
                (14, "BT.2020 10-bit systems"),
                (15, "BT.2020 12-bit systems"),
                (16, "SMPTE ST 2084, ITU BT.2100 PQ"),
                (17, "SMPTE ST 428"),
                (18, "BT.2100 HLG, ARIB STD-B67"),
            ]),
        ]),
        tag(8, "MatrixCoefficients", &[
            Format("int16u"),
            PrintMap(&[
                (0, "Identity matrix"),
                (1, "BT.709"),
                (2, "Unspecified"),
                (3, "For future use (3)"),
                (4, "US FCC 73.628"),
                (5, "BT.470 System B, G (historical)"),
                (6, "BT.601"),
                (7, "SMPTE 240 M"),
                (8, "YCgCo"),
                (9, "BT.2020 non-constant luminance, BT.2100 YCbCr"),
                (10, "BT.2020 constant luminance"),
                (11, "SMPTE ST 2085 YDzDx"),
                (12, "Chromaticity-derived non-constant luminance"),
                (13, "Chromaticity-derived constant luminance"),
                (14, "BT.2100 ICtCp"),
            ]),
        ]),
        tag(10, "VideoFullRangeFlag", &[Mask(0x80), PrintMap(&[(0, "Limited"), (1, "Full")])]),
    ],
    ..TableDef::binary("QuickTime::ColorRep")
};

/// QuickTime composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        key("AvgBitrate", "", &[
            Priority(0),
            Require(&[(0, "QuickTime::MediaDataSize"), (1, "QuickTime::Duration")]),
            RawConv(average_bitrate),
            PrintConv(|v, _| bitrate(v)),
        ]),
        key("CDDBDiscPlayTime", "", &[
            Group2("Audio"),
            Require(&[(0, "CDDB1Info")]),
            ValueConv(
                |v, _| if let Some(c) = re!("(?i)^..([a-z0-9]{4})").captures(v) { hex(&c[1]) } else { Undef },
            ),
            PrintConv(|v, _| duration(v)),
        ]),
        key("CDDBDiscTracks", "", &[
            Group2("Audio"),
            Require(&[(0, "CDDB1Info")]),
            ValueConv(|v, _| {
                if let Some(c) = re!("(?i)^.{6}([a-z0-9]{2})").captures(v) { hex(&c[1]) } else { Undef }
            }),
        ]),
        key("GPSAltitude", "", &[
            Group2("Location"),
            Priority(0),
            Require(&[(0, "QuickTime:GPSCoordinates")]),
            ValueConv(|v, _| {
                let c = v.words();
                if c[2].is_defined() { abs(&c[2]) } else { Undef }
            }),
            PrintConv(|v, _| cat![v, " m"]),
        ]),
        key("GPSAltitude2", "GPSAltitude", &[
            Group2("Location"),
            Require(&[(0, "QuickTime:LocationInformation")]),
            ValueConv(|v, _| if let Some(c) = re!(r"Alt=([-+.\d]+)").captures(v) { abs(&c[1]) } else { Undef }),
            PrintConv(|v, _| cat![v, " m"]),
        ]),
        key("GPSAltitudeRef", "", &[
            Group2("Location"),
            Priority(0),
            Require(&[(0, "QuickTime:GPSCoordinates")]),
            ValueConv(|v, _| {
                let c = v.words();
                if c[2].is_defined() {
                    Value::from(if c[2] < 0 { 1 } else { 0 })
                } else {
                    Undef
                }
            }),
            PrintMap(&[(0, "Above Sea Level"), (1, "Below Sea Level")]),
        ]),
        key("GPSAltitudeRef2", "GPSAltitudeRef", &[
            Group2("Location"),
            Require(&[(0, "QuickTime:LocationInformation")]),
            ValueConv(|v, _| {
                if let Some(c) = re!(r"Alt=([-+.\d]+)").captures(v) {
                    Value::from(if c[1] < 0 { 1 } else { 0 })
                } else {
                    Undef
                }
            }),
            PrintMap(&[(0, "Above Sea Level"), (1, "Below Sea Level")]),
        ]),
        key("GPSLatitude", "", &[
            Group2("Location"),
            Require(&[(0, "QuickTime:GPSCoordinates")]),
            ValueConv(|v, _| {
                let c = v.words();
                c[0].clone()
            }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        key("GPSLatitude2", "GPSLatitude", &[
            Group2("Location"),
            Require(&[(0, "QuickTime:LocationInformation")]),
            ValueConv(|v, _| re!(r"Lat=([-+.\d]+)").find(v, 1)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        key("GPSLongitude", "", &[
            Group2("Location"),
            Require(&[(0, "QuickTime:GPSCoordinates")]),
            ValueConv(|v, _| {
                let c = v.words();
                c[1].clone()
            }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        key("GPSLongitude2", "GPSLongitude", &[
            Group2("Location"),
            Require(&[(0, "QuickTime:LocationInformation")]),
            ValueConv(|v, _| re!(r"Lon=([-+.\d]+)").find(v, 1)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        key("Rotation", "", &[
            Protected(1),
            Require(&[(0, "QuickTime:MatrixStructure"), (1, "QuickTime:HandlerType")]),
            IsWritable,
            WriteAlso(&[("MatrixStructure", |v, _| get_rotation_matrix(v).into())]),
            ValueConv(|_, cx| calc_rotation(cx).into()),
            ValueConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::new("QuickTime::Composite")
};

pub static CONTENT_LIGHT_LEVEL: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[tag(0, "MaxContentLightLevel", &[]), tag(1, "MaxPicAverageLightLevel", &[])],
    ..TableDef::binary("QuickTime::ContentLightLevel")
};

/// MP4 data information box.
pub static DATA_INFO: TableDef = TableDef {
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[key("dref", "DataRef", &[SubDirectory(&SubDir { start: Some(Start::At(8)), ..SubDir::of(&DATA_REF) })])],
    ..TableDef::new("QuickTime::DataInfo")
};

/// MP4 data reference box.
pub static DATA_REF: TableDef = TableDef {
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[
        key("url\0", "URL", &[
            Format("undef"),
            RawConv(|v, _| {
                if (unpack1("N", v) & 0x01).truthy() {
                    return Undef;
                }
                let t = v.substr_from(4);
                re!(r"(?s)\x00.*").replace(&t, "")
            }),
        ]),
        key("url ", "URL", &[
            Format("undef"),
            RawConv(|v, _| {
                if (unpack1("N", v) & 0x01).truthy() {
                    return Undef;
                }
                let t = v.substr_from(4);
                re!(r"(?s)\x00.*").replace(&t, "")
            }),
        ]),
        key("urn ", "URN", &[
            Format("undef"),
            RawConv(|v, _| {
                if (unpack1("N", v) & 0x01).truthy() {
                    return Undef;
                }
                let t = v.substr_from(4);
                let t = if t.is_undef() { missing("$_") } else { &t };
                let t = re!(r"\x00+").replace(t, "; ");
                re!(r"(?s)\x00.*").replace(&t, "")
            }),
        ]),
    ],
    ..TableDef::new("QuickTime::DataRef")
};

/// AMR decode config box.
pub static DECODE_CONFIG: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[tag(0, "EncoderVendor", &[Format("undef[4]")]), tag(4, "EncoderVersion", &[])],
    ..TableDef::binary("QuickTime::DecodeConfig")
};

/// ITunes audio encoding parameters.
pub static ENCODING_PARAMS: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_encoding_params),
    tags: &[
        key("abrt", "AudioAvailableBitRateRange", &[]),
        key("acbf", "AudioBitRateControlMode", &[]),
        key("acef", "AudioExtendFrequencies", &[]),
        key("brat", "AudioCurrentTargetBitRate", &[]),
        key("cdcv", "AudioComponentVersion", &[ValueConv(|v, _| unpack("ncc", pack!("N", v)).join("."))]),
        key("cmnc", "AudioAvailableNumberChannels", &[]),
        key("init", "AudioIsInitialized", &[]),
        key("lmrc", "AudioDoesSampleRateConversion", &[]),
        key("mdel", "AudioMinimumDelayMode", &[]),
        key("mnip", "AudioMinimumNumberInputPackets", &[]),
        key("mnop", "AudioMinimumNumberOutputPackets", &[]),
        key("oppr", "AudioOutputPrecedence", &[]),
        key("pad0", "AudioZeroFramesPadded", &[]),
        key("pakb", "AudioMaximumPacketByteSize", &[]),
        key("pakd", "AudioRequiresPacketDescription", &[]),
        key("pakf", "AudioPacketFrameSize", &[]),
        key("prmm", "AudioCodecPrimeMethod", &[]),
        key("srcq", "AudioQualitySetting", &[]),
        key("tbuf", "AudioInputBufferSize", &[]),
        key("ubuf", "AudioUsedInputBufferSize", &[]),
        key("ursr", "AudioUseRecommendedSampleRate", &[]),
        key("vbrq", "AudioVBRQuality", &[]),
        key("vers", "AudioEncodingParamsVersion", &[]),
        key("vpk?", "AudioHasVariablePacketByteSizes", &[]),
    ],
    ..TableDef::new("QuickTime::EncodingParams")
};

/// Tag decoded from timed face records.
pub static FACE_INFO: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[key("crec", "FaceRec", &[SubTable(&FACE_REC)])],
    ..TableDef::new("QuickTime::FaceInfo")
};

/// Tag decoded from timed face records.
pub static FACE_REC: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[key("cits", "FaceItem", &[SubDirectory(&SubDir { process: Some(process_mebx), ..SubDir::of(&KEYS) })])],
    ..TableDef::new("QuickTime::FaceRec")
};

/// FPRF atom information.
pub static FILE_PROF: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    tags: &[
        tag(0, "FileProfileVersion", &[Unknown]),
        tag(1, "FileFunctionFlags", &[PrintBits(&[(28, "Fragmented"), (29, "Additional tracks"), (30, "Edited")])]),
    ],
    ..TableDef::binary("QuickTime::FileProf")
};

/// MPEG-4 'ftyp' atom.
pub static FILE_TYPE: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    tags: &[
        tag(0, "MajorBrand", &[
            Format("undef[4]"),
            RawConv(|v, cx| cx.keep("MajorBrand", v)),
            PrintText(FTYP_LOOKUP),
        ]),
        choice(id(1), &[
            info("MinorVersion", &[
                DataCondition(|cx| {
                    !re!("^(mif3|msf3)$").is_match(cx.get("MajorBrand"))
                        || !re!("(?i)^[a-z0-9]{4}$").is_match(cx.data)
                }),
                Format("undef[4]"),
                ValueConv(|v, _| sprintf!("%x.%x.%x", unpack("nCC", v))),
            ]),
            info("CompatibleBrand", &[
                Format("undef[4]"),
                RawConv(|v, cx| {
                    cx.override_file_type(
                        &cx.get("MajorBrand").uc().to_text(),
                        Some(&cat!["image/", v].to_text()),
                        Some(&v.uc().to_text()),
                    );
                    v.clone()
                }),
            ]),
        ]),
        tag(2, "CompatibleBrands", &[
            FormatOf("undef", |cx| Value::from(cx.size - 8)),
            IsList,
            ValueConv(|v, _| {
                let brands = re!("(?s).{4}").find_all(v);
                brands.iter().filter(|b| !b.contains("\0")).cloned().collect::<Values>().into()
            }),
        ]),
    ],
    ..TableDef::binary("QuickTime::FileType")
};

/// Flip uuid data.
pub static FLIP: TableDef = TableDef {
    groups: ["", "MakerNotes", "Image"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[
        tag(1, "PreviewImageWidth", &[]),
        tag(2, "PreviewImageHeight", &[]),
        tag(13, "PreviewImageLength", &[]),
        tag(14, "SerialNumber", &[Group2("Camera"), Format("string[16]")]),
        tag(28, "PreviewImage", &[
            Group2("Preview"),
            FormatOf("undef", |cx| cx.val[13].clone()),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
    ],
    ..TableDef::binary("QuickTime::Flip")
};

pub static FUSION360_FLY: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        tag(1, "FusionMode", &[Unknown]),
        tag(2, "SampleTime", &[
            Group2("Video"),
            Format("int64u"),
            ValueConv(|v, _| v / 1e6),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(10, "FusionYPR", &[Format("float[3]")]),
    ],
    ..TableDef::binary("QuickTime::Fusion360Fly")
};

pub static GPS360_FLY: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        tag(1, "GPSMode", &[Unknown]),
        tag(2, "SampleTime", &[
            Group2("Video"),
            Format("int64u"),
            ValueConv(|v, _| v / 1e6),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(10, "GPSLatitude", &[
            Format("float"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(14, "GPSLongitude", &[
            Format("float"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(18, "GPSAltitude", &[Format("float"), PrintConv(|v, _| cat![v, " m"])]),
        tag(22, "GPSSpeed", &[Format("int16u"), ValueConv(|v, _| v * 0.036), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(24, "GPSTrack", &[Format("int16u"), ValueConv(|v, _| v / 100)]),
        tag(26, "Acceleration", &[Format("int16u"), ValueConv(|v, _| v / 1000)]),
    ],
    ..TableDef::binary("QuickTime::GPS360Fly")
};

/// Generic media header.
pub static GEN_MEDIA_HEADER: TableDef = TableDef {
    process: Some(process_mov),
    tags: &[
        key("gmin", "GenMediaInfo", &[SubTable(&GEN_MEDIA_INFO)]),
        key("text", "Text", &[Unknown, Binary]),
        key("tmcd", "TimeCode", &[SubTable(&TIME_CODE)]),
    ],
    ..TableDef::new("QuickTime::GenMediaHeader")
};

pub static GRAPHICS_MODE: Names = &[
    (0, "srcCopy"),
    (1, "srcOr"),
    (2, "srcXor"),
    (3, "srcBic"),
    (4, "notSrcCopy"),
    (5, "notSrcOr"),
    (6, "notSrcXor"),
    (7, "notSrcBic"),
    (8, "patCopy"),
    (9, "patOr"),
    (0xa, "patXor"),
    (0xb, "patBic"),
    (0xc, "notPatCopy"),
    (0xd, "notPatOr"),
    (0xe, "notPatXor"),
    (0xf, "notPatBic"),
    (0x20, "blend"),
    (0x21, "addPin"),
    (0x22, "addOver"),
    (0x23, "subPin"),
    (0x24, "transparent"),
    (0x25, "addMax"),
    (0x26, "subOver"),
    (0x27, "addMin"),
    (0x31, "grayishTextOr"),
    (0x32, "hilite"),
    (0x40, "ditherCopy"),
    (0x100, "Alpha"),
    (0x101, "White Alpha"),
    (0x102, "Pre-multiplied Black Alpha"),
    (0x110, "Component Alpha"),
];

/// Generic media info.
pub static GEN_MEDIA_INFO: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        tag(0, "GenMediaVersion", &[]),
        tag(1, "GenFlags", &[Format("int8u[3]")]),
        tag(4, "GenGraphicsMode", &[Format("int16u"), PrintHex, PrintMap(GRAPHICS_MODE)]),
        tag(6, "GenOpColor", &[Format("int16u[3]")]),
        tag(12, "GenBalance", &[Format("fixed16s")]),
    ],
    ..TableDef::binary("QuickTime::GenMediaInfo")
};

/// Groups List container.
pub static GROUPS_LIST: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[
        key("altr", "Alternatives", &[RawConv(|v, cx| {
            parse_alternatives(cx, &v.to_str());
            Undef
        })]),
        key("ster", "StereoImage", &[SubTable(&STEREO_IMAGE)]),
    ],
    ..TableDef::new("QuickTime::GroupsList")
};

pub static GYRO360_FLY: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        tag(1, "GyroMode", &[Unknown]),
        tag(2, "SampleTime", &[
            Group2("Video"),
            Format("int64u"),
            ValueConv(|v, _| v / 1e6),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(10, "GyroYPR", &[Format("float[3]")]),
    ],
    ..TableDef::binary("QuickTime::Gyro360Fly")
};

/// HEVC configuration.
pub static HEVC_CONFIG: TableDef = TableDef {
    groups: ["", "", "Video"],
    first_entry: Some(0),
    tags: &[
        tag(0, "HEVCConfigurationVersion", &[]),
        tag(1, "GeneralProfileSpace", &[Mask(0xc0), PrintMap(&[(0, "Conforming")])]),
        tag(2, "GenProfileCompatibilityFlags", &[
            Format("int32u"),
            PrintBits(&[
                (20, "High Throughput Screen Content Coding Extensions"),
                (21, "Scalable Format Range Extensions"),
                (22, "Screen Content Coding Extensions"),
                (23, "3D Main"),
                (24, "Scalable Main"),
                (25, "Multiview Main"),
                (26, "High Throughput"),
                (27, "Format Range Extensions"),
                (28, "Main Still Picture"),
                (29, "Main 10"),
                (30, "Main"),
                (31, "No Profile"),
            ]),
        ]),
        tag(6, "ConstraintIndicatorFlags", &[Format("int8u[6]")]),
        tag(12, "GeneralLevelIDC", &[PrintConv(|v, _| sprintf!("%d (level %.1f)", v, v / 30))]),
        tag(13, "MinSpatialSegmentationIDC", &[Format("int16u"), Mask(0xfff)]),
        tag(15, "ParallelismType", &[Mask(0x3)]),
        tag(16, "ChromaFormat", &[
            Mask(0x3),
            PrintMap(&[(0, "Monochrome"), (1, "4:2:0"), (2, "4:2:2"), (3, "4:4:4")]),
        ]),
        tag(17, "BitDepthLuma", &[Mask(0x7), ValueConv(|v, _| v + 8)]),
        tag(18, "BitDepthChroma", &[Mask(0x7), ValueConv(|v, _| v + 8)]),
        tag(19, "AverageFrameRate", &[Format("int16u"), ValueConv(|v, _| v / 256)]),
        tag(21, "ConstantFrameRate", &[
            Mask(0xc0),
            PrintMap(&[
                (0, "Unknown"),
                (1, "Constant Frame Rate"),
                (2, "Each Temporal Layer is Constant Frame Rate"),
            ]),
        ]),
        key("1.1", "GeneralTierFlag", &[Mask(0x20), PrintMap(&[(0, "Main Tier"), (1, "High Tier")])]),
        key("1.2", "GeneralProfileIDC", &[
            Mask(0x1f),
            PrintMap(&[
                (0, "No Profile"),
                (1, "Main"),
                (2, "Main 10"),
                (3, "Main Still Picture"),
                (4, "Format Range Extensions"),
                (5, "High Throughput"),
                (6, "Multiview Main"),
                (7, "Scalable Main"),
                (8, "3D Main"),
                (9, "Screen Content Coding Extensions"),
                (10, "Scalable Format Range Extensions"),
                (11, "High Throughput Screen Content Coding Extensions"),
            ]),
        ]),
        key("21.1", "NumTemporalLayers", &[Mask(0x38)]),
        key("21.2", "TemporalIDNested", &[Mask(0x4), PrintMap(&[(0, "No"), (1, "Yes")])]),
    ],
    ..TableDef::binary("QuickTime::HEVCConfig")
};

/// Unknown information stored in HTC One (M8) videos.
pub static HTC_BINARY: TableDef = TableDef {
    groups: ["MakerNotes", "HTC", "Video"],
    format: "int32u",
    first_entry: Some(0),
    tag_prefix: Some("HTCBinary"),
    tags: &[],
    ..TableDef::binary("QuickTime::HTCBinary")
};

/// Proprietary HTC atom (HTC One MP4 video)
pub static HTC_INFO: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[key("slmt", "Unknown_slmt", &[Unknown, Format("int32u")])],
    ..TableDef::new("QuickTime::HTCInfo")
};

/// MP4 handler box.
pub static HANDLER: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        tag(4, "HandlerClass", &[
            Format("undef[4]"),
            RawConv(|v, _| unless(v == "\0\0\0\0", v)),
            PrintText(&[("dhlr", "Data Handler"), ("mhlr", "Media Handler")]),
        ]),
        tag(8, "HandlerType", &[
            Format("undef[4]"),
            RawConv(handler_type),
            PrintText(&[
                ("alis", "Alias Data"),
                ("camm", "Camera Metadata"),
                ("crsm", "Clock Reference"),
                ("data", "Data"),
                ("hint", "Hint Track"),
                ("ipsm", "IPMP"),
                ("m7sm", "MPEG-7 Stream"),
                ("mdir", "Metadata"),
                ("mdta", "Metadata Tags"),
                ("meta", "NRT Metadata"),
                ("mjsm", "MPEG-J"),
                ("nrtm", "Non-Real Time Metadata"),
                ("ocsm", "Object Content"),
                ("odsm", "Object Descriptor"),
                ("pict", "Picture"),
                ("priv", "Private"),
                ("psmd", "Panasonic Static Metadata"),
                ("sbtl", "Subtitle"),
                ("sdsm", "Scene Description"),
                ("soun", "Audio Track"),
                ("subp", "Subpicture"),
                ("text", "Text"),
                ("tmcd", "Time Code"),
                ("url ", "URL"),
                ("vide", "Video Track"),
            ]),
        ]),
        tag(12, "HandlerVendorID", &[
            Format("undef[4]"),
            RawConv(|v, _| unless(v == "\0\0\0\0", v)),
            PrintText(VENDOR_ID),
        ]),
        tag(24, "HandlerDescription", &[
            Format("string"),
            RawConv(|v, _| {
                let mut v = v.clone();
                if let Some(c) = re!(r"^([\x00-\x1f])").captures(&v) && num_lt(c[1].ord(), Value::from(v.len())) {
                    v = v.substr(1, c[1].ord().to_int());
                }
                when(v.len() != 0, v)
            }),
        ]),
    ],
    ..TableDef::binary("QuickTime::Handler")
};

/// MP4 hint media header.
pub static HINT_HEADER: TableDef = TableDef {
    format: "int16u",
    tags: &[
        tag(2, "MaxPDUSize", &[]),
        tag(3, "AvgPDUSize", &[]),
        tag(4, "MaxBitrate", &[Format("int32u"), PrintConv(|v, _| bitrate(v))]),
        tag(6, "AvgBitrate", &[Format("int32u"), PrintConv(|v, _| bitrate(v))]),
    ],
    ..TableDef::binary("QuickTime::HintHeader")
};

/// 'hnti' atoms.
pub static HINT_INFO: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[
        key("rtp ", "RealtimeStreamingProtocol", &[PrintConv(|v, _| re!("^sdp ").replace(v, "(SDP) "))]),
        key("sdp ", "StreamingDataProtocol", &[]),
    ],
    ..TableDef::new("QuickTime::HintInfo")
};

/// MP4 hint sample description box.
pub static HINT_SAMPLE_DESC: TableDef = TableDef {
    process: Some(process_hybrid),
    tags: &[
        tag(0x0004, "HintFormat", &[Format("undef[4]")]),
        tag(0x0010, "HintTrackVersion", &[Format("int16u")]),
        tag(0x0014, "MaxPacketSize", &[Format("int32u")]),
        key("snro", "SequenceNumberRandomOffset", &[Format("int32u")]),
        key("tims", "RTPTimeScale", &[Format("int32u")]),
        key("tsro", "TimestampRandomOffset", &[Format("int32u")]),
    ],
    ..TableDef::new("QuickTime::HintSampleDesc")
};

/// 'hinf' atoms.
pub static HINT_TRACK_INFO: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[
        key("dimm", "ImmediateDataBytes", &[Format("int64u")]),
        key("dmax", "LargestPacketDuration", &[Format("int32u"), PrintConv(|v, _| sprintf!("%.3f s", v / 1000))]),
        key("dmed", "MediaTrackBytes", &[Format("int64u")]),
        key("drep", "RepeatedDataBytes", &[Format("int64u")]),
        key("maxr", "MaxDataRate", &[
            Format("int32u"),
            Count(2),
            PrintConv(|v, _| {
                let a = v.words();
                sprintf!("%d bytes in %.3f s", a[1], &a[0] / 1000)
            }),
        ]),
        key("npck", "NumPackets", &[Format("int32u")]),
        key("nump", "NumPackets", &[Format("int64u")]),
        key("payt", "PayloadType", &[
            Format("undef"),
            ValueConv(|v, _| cat![unpack1("N", v), " ", v.substr_from(5)]),
            PrintConv(|v, _| re!(" ").replace(v, ", ")),
        ]),
        key("pmax", "LargestPacketSize", &[Format("int32u")]),
        key("tmax", "MaxTransmissionTime", &[Format("int32u"), PrintConv(|v, _| sprintf!("%.3f s", v / 1000))]),
        key("tmin", "MinTransmissionTime", &[Format("int32u"), PrintConv(|v, _| sprintf!("%.3f s", v / 1000))]),
        key("totl", "TotalBytes", &[Format("int32u")]),
        key("tpaY", "TotalBytesNoRTPHeaders", &[Format("int32u")]),
        key("tpay", "TotalBytesNoRTPHeaders", &[Format("int32u")]),
        key("tpyl", "TotalBytesNoRTPHeaders", &[Format("int64u")]),
        key("trpY", "TotalBytes", &[Format("int64u")]),
        key("trpy", "TotalBytes", &[Format("int64u")]),
    ],
    ..TableDef::new("QuickTime::HintTrackInfo")
};

pub static INSV_MAKER_NOTES: TableDef = TableDef {
    groups: ["", "MakerNotes", "Camera"],
    tags: &[
        tag(0x000a, "SerialNumber", &[]),
        tag(0x0012, "Model", &[]),
        tag(0x001a, "Firmware", &[]),
        tag(0x002a, "Parameters", &[ValueConv(|v, _| v.tr("_", " ", ""))]),
    ],
    ..TableDef::new("QuickTime::INSV_MakerNotes")
};

/// Atoms used in QTIF files.
pub static IMAGE_FILE: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_mov),
    tags: &[
        key("idat", "ImageData", &[Binary]),
        key("idsc", "ImageDescription", &[SubTable(&VISUAL_SAMPLE_DESC)]),
        key("iicc", "ICC_Profile", &[SubTable(&icc_profile::MAIN)]),
    ],
    ..TableDef::new("QuickTime::ImageFile")
};

pub static ITEM_INFO: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[key("infe", "ItemInfoEntry", &[
        WriteHook(|v, cx| {
            parse_item_info_entry(cx, &v.to_str());
            Undef
        }),
        RawConv(|v, cx| {
            parse_item_info_entry(cx, &v.to_str());
            Undef
        }),
    ])],
    ..TableDef::new("QuickTime::ItemInfo")
};

/// Item list atoms -> these atoms are unique, and contain one or more 'data' atoms.
pub static ITEM_LIST: TableDef = TableDef {
    groups: ["", "ItemList", "Audio"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    check: Some(check_qt_value),
    lang_info: Some(lang_info),
    format: "string",
    writable: "1",
    write_group: "ItemList",
    more: &[("PREFERRED", Data::Int(2))],
    tags: &[
        key("----", "iTunesInfo", &[
            SubDirectory(&SubDir { dir_name: "iTunes", ..SubDir::of(&ITUNES_INFO) }),
            Deletable,
        ]),
        key("@PST", "ParentShortTitle", &[]),
        key("@ppi", "ParentProductID", &[]),
        key("@pti", "ParentTitle", &[]),
        key("@sti", "ShortTitle", &[]),
        key("AACR", "Unknown_AACR", &[Unknown]),
        key("CDEK", "Unknown_CDEK", &[Unknown]),
        key("CDET", "Unknown_CDET", &[Unknown]),
        key("GUID", "GUID", &[]),
        key("VERS", "ProductVersion", &[]),
        key("aART", "AlbumArtist", &[Group2("Author")]),
        key("akID", "AppleStoreAccountType", &[
            Format("int8u"),
            Writable("int8s"),
            PrintMap(&[(0, "iTunes"), (1, "AOL")]),
        ]),
        key("albm", "Album", &[Avoid, NotPreferred]),
        key("apID", "AppleStoreAccount", &[]),
        key("atID", "ArtistID", &[Format("int32u"), Writable("int32s")]),
        key("auth", "Author", &[Group2("Author")]),
        key("catg", "Category", &[]),
        key("cmID", "ComposerID", &[]),
        key("cnID", "AppleStoreCatalogID", &[Format("int32u"), Writable("int32s")]),
        key("covr", "CoverArt", &[Group2("Preview"), Binary]),
        key("cpil", "Compilation", &[Format("int8u"), Writable("int8s"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        key("cprt", "Copyright", &[Group2("Author")]),
        key("cust", "CameraInfo", &[Group2("Camera")]),
        key("desc", "Description", &[Avoid, NotPreferred]),
        key("disk", "DiskNumber", &[
            Format("undef"),
            ValueConv(|v, _| {
                if v.len() < 6 {
                    return binary(v);
                }
                let a = unpack("x2nn", v);
                if a[1].truthy() { a.join(" of ") } else { a[0].clone() }
            }),
            ValueConvInv(|v, _| {
                let mut a = re!(r"\d+").find_all(v);
                if a.is_empty() || a.len() > 2 {
                    return Undef;
                }
                if a.len() == 1 {
                    a.push(0);
                }
                pack!("n3", 0, a)
            }),
        ]),
        key("dscp", "Description", &[Avoid, NotPreferred]),
        key("egid", "EpisodeGlobalUniqueID", &[]),
        key("geID", "GenreID", &[
            Format("int32u"),
            Writable("int32s"),
            PrintMap(&[
                (2, "Music|Blues"),
                (3, "Music|Comedy"),
                (4, "Music|Children's Music"),
                (5, "Music|Classical"),
                (6, "Music|Country"),
                (7, "Music|Electronic"),
                (8, "Music|Holiday"),
                (9, "Music|Classical|Opera"),
                (10, "Music|Singer/Songwriter"),
                (11, "Music|Jazz"),
                (12, "Music|Latino"),
                (13, "Music|New Age"),
                (14, "Music|Pop"),
                (15, "Music|R&B/Soul"),
                (16, "Music|Soundtrack"),
                (17, "Music|Dance"),
                (18, "Music|Hip-Hop/Rap"),
                (19, "Music|World"),
                (20, "Music|Alternative"),
                (21, "Music|Rock"),
                (22, "Music|Christian & Gospel"),
                (23, "Music|Vocal"),
                (24, "Music|Reggae"),
                (25, "Music|Easy Listening"),
                (26, "Podcasts"),
                (27, "Music|J-Pop"),
                (28, "Music|Enka"),
                (29, "Music|Anime"),
                (30, "Music|Kayokyoku"),
                (31, "Music Videos"),
                (32, "TV Shows"),
                (33, "Movies"),
                (34, "Music"),
                (35, "iPod Games"),
                (36, "App Store"),
                (37, "Tones"),
                (38, "Books"),
                (39, "Mac App Store"),
                (40, "Textbooks"),
                (50, "Music|Fitness & Workout"),
                (51, "Music|Pop|K-Pop"),
                (52, "Music|Karaoke"),
                (53, "Music|Instrumental"),
                (74, "Audiobooks|News"),
                (75, "Audiobooks|Programs & Performances"),
                (500, "Fitness Music"),
                (501, "Fitness Music|Pop"),
                (502, "Fitness Music|Dance"),
                (503, "Fitness Music|Hip-Hop"),
                (504, "Fitness Music|Rock"),
                (505, "Fitness Music|Alt/Indie"),
                (506, "Fitness Music|Latino"),
                (507, "Fitness Music|Country"),
                (508, "Fitness Music|World"),
                (509, "Fitness Music|New Age"),
                (510, "Fitness Music|Classical"),
                (1001, "Music|Alternative|College Rock"),
                (1002, "Music|Alternative|Goth Rock"),
                (1003, "Music|Alternative|Grunge"),
                (1004, "Music|Alternative|Indie Rock"),
                (1005, "Music|Alternative|New Wave"),
                (1006, "Music|Alternative|Punk"),
                (1007, "Music|Blues|Chicago Blues"),
                (1009, "Music|Blues|Classic Blues"),
                (1010, "Music|Blues|Contemporary Blues"),
                (1011, "Music|Blues|Country Blues"),
                (1012, "Music|Blues|Delta Blues"),
                (1013, "Music|Blues|Electric Blues"),
                (1014, "Music|Children's Music|Lullabies"),
                (1015, "Music|Children's Music|Sing-Along"),
                (1016, "Music|Children's Music|Stories"),
                (1017, "Music|Classical|Avant-Garde"),
                (1018, "Music|Classical|Baroque Era"),
                (1019, "Music|Classical|Chamber Music"),
                (1020, "Music|Classical|Chant"),
                (1021, "Music|Classical|Choral"),
                (1022, "Music|Classical|Classical Crossover"),
                (1023, "Music|Classical|Early Music"),
                (1024, "Music|Classical|Impressionist"),
                (1025, "Music|Classical|Medieval Era"),
                (1026, "Music|Classical|Minimalism"),
                (1027, "Music|Classical|Modern Era"),
                (1028, "Music|Classical|Opera"),
                (1029, "Music|Classical|Orchestral"),
                (1030, "Music|Classical|Renaissance"),
                (1031, "Music|Classical|Romantic Era"),
                (1032, "Music|Classical|Wedding Music"),
                (1033, "Music|Country|Alternative Country"),
                (1034, "Music|Country|Americana"),
                (1035, "Music|Country|Bluegrass"),
                (1036, "Music|Country|Contemporary Bluegrass"),
                (1037, "Music|Country|Contemporary Country"),
                (1038, "Music|Country|Country Gospel"),
                (1039, "Music|Country|Honky Tonk"),
                (1040, "Music|Country|Outlaw Country"),
                (1041, "Music|Country|Traditional Bluegrass"),
                (1042, "Music|Country|Traditional Country"),
                (1043, "Music|Country|Urban Cowboy"),
                (1044, "Music|Dance|Breakbeat"),
                (1045, "Music|Dance|Exercise"),
                (1046, "Music|Dance|Garage"),
                (1047, "Music|Dance|Hardcore"),
                (1048, "Music|Dance|House"),
                (1049, "Music|Dance|Jungle/Drum'n'bass"),
                (1050, "Music|Dance|Techno"),
                (1051, "Music|Dance|Trance"),
                (1052, "Music|Jazz|Big Band"),
                (1053, "Music|Jazz|Bop"),
                (1054, "Music|Easy Listening|Lounge"),
                (1055, "Music|Easy Listening|Swing"),
                (1056, "Music|Electronic|Ambient"),
                (1057, "Music|Electronic|Downtempo"),
                (1058, "Music|Electronic|Electronica"),
                (1060, "Music|Electronic|IDM/Experimental"),
                (1061, "Music|Electronic|Industrial"),
                (1062, "Music|Singer/Songwriter|Alternative Folk"),
                (1063, "Music|Singer/Songwriter|Contemporary Folk"),
                (1064, "Music|Singer/Songwriter|Contemporary Singer/Songwriter"),
                (1065, "Music|Singer/Songwriter|Folk-Rock"),
                (1066, "Music|Singer/Songwriter|New Acoustic"),
                (1067, "Music|Singer/Songwriter|Traditional Folk"),
                (1068, "Music|Hip-Hop/Rap|Alternative Rap"),
                (1069, "Music|Hip-Hop/Rap|Dirty South"),
                (1070, "Music|Hip-Hop/Rap|East Coast Rap"),
                (1071, "Music|Hip-Hop/Rap|Gangsta Rap"),
                (1072, "Music|Hip-Hop/Rap|Hardcore Rap"),
                (1073, "Music|Hip-Hop/Rap|Hip-Hop"),
                (1074, "Music|Hip-Hop/Rap|Latin Rap"),
                (1075, "Music|Hip-Hop/Rap|Old School Rap"),
                (1076, "Music|Hip-Hop/Rap|Rap"),
                (1077, "Music|Hip-Hop/Rap|Underground Rap"),
                (1078, "Music|Hip-Hop/Rap|West Coast Rap"),
                (1079, "Music|Holiday|Chanukah"),
                (1080, "Music|Holiday|Christmas"),
                (1081, "Music|Holiday|Christmas: Children's"),
                (1082, "Music|Holiday|Christmas: Classic"),
                (1083, "Music|Holiday|Christmas: Classical"),
                (1084, "Music|Holiday|Christmas: Jazz"),
                (1085, "Music|Holiday|Christmas: Modern"),
                (1086, "Music|Holiday|Christmas: Pop"),
                (1087, "Music|Holiday|Christmas: R&B"),
                (1088, "Music|Holiday|Christmas: Religious"),
                (1089, "Music|Holiday|Christmas: Rock"),
                (1090, "Music|Holiday|Easter"),
                (1091, "Music|Holiday|Halloween"),
                (1092, "Music|Holiday|Holiday: Other"),
                (1093, "Music|Holiday|Thanksgiving"),
                (1094, "Music|Christian & Gospel|CCM"),
                (1095, "Music|Christian & Gospel|Christian Metal"),
                (1096, "Music|Christian & Gospel|Christian Pop"),
                (1097, "Music|Christian & Gospel|Christian Rap"),
                (1098, "Music|Christian & Gospel|Christian Rock"),
                (1099, "Music|Christian & Gospel|Classic Christian"),
                (1100, "Music|Christian & Gospel|Contemporary Gospel"),
                (1101, "Music|Christian & Gospel|Gospel"),
                (1103, "Music|Christian & Gospel|Praise & Worship"),
                (1104, "Music|Christian & Gospel|Southern Gospel"),
                (1105, "Music|Christian & Gospel|Traditional Gospel"),
                (1106, "Music|Jazz|Avant-Garde Jazz"),
                (1107, "Music|Jazz|Contemporary Jazz"),
                (1108, "Music|Jazz|Crossover Jazz"),
                (1109, "Music|Jazz|Dixieland"),
                (1110, "Music|Jazz|Fusion"),
                (1111, "Music|Jazz|Latin Jazz"),
                (1112, "Music|Jazz|Mainstream Jazz"),
                (1113, "Music|Jazz|Ragtime"),
                (1114, "Music|Jazz|Smooth Jazz"),
                (1115, "Music|Latino|Latin Jazz"),
                (1116, "Music|Latino|Contemporary Latin"),
                (1117, "Music|Latino|Pop Latino"),
                (1118, "Music|Latino|Raices"),
                (1119, "Music|Latino|Urbano latino"),
                (1120, "Music|Latino|Baladas y Boleros"),
                (1121, "Music|Latino|Rock y Alternativo"),
                (1122, "Music|Brazilian"),
                (1123, "Music|Latino|Musica Mexicana"),
                (1124, "Music|Latino|Musica tropical"),
                (1125, "Music|New Age|Environmental"),
                (1126, "Music|New Age|Healing"),
                (1127, "Music|New Age|Meditation"),
                (1128, "Music|New Age|Nature"),
                (1129, "Music|New Age|Relaxation"),
                (1130, "Music|New Age|Travel"),
                (1131, "Music|Pop|Adult Contemporary"),
                (1132, "Music|Pop|Britpop"),
                (1133, "Music|Pop|Pop/Rock"),
                (1134, "Music|Pop|Soft Rock"),
                (1135, "Music|Pop|Teen Pop"),
                (1136, "Music|R&B/Soul|Contemporary R&B"),
                (1137, "Music|R&B/Soul|Disco"),
                (1138, "Music|R&B/Soul|Doo Wop"),
                (1139, "Music|R&B/Soul|Funk"),
                (1140, "Music|R&B/Soul|Motown"),
                (1141, "Music|R&B/Soul|Neo-Soul"),
                (1142, "Music|R&B/Soul|Quiet Storm"),
                (1143, "Music|R&B/Soul|Soul"),
                (1144, "Music|Rock|Adult Alternative"),
                (1145, "Music|Rock|American Trad Rock"),
                (1146, "Music|Rock|Arena Rock"),
                (1147, "Music|Rock|Blues-Rock"),
                (1148, "Music|Rock|British Invasion"),
                (1149, "Music|Rock|Death Metal/Black Metal"),
                (1150, "Music|Rock|Glam Rock"),
                (1151, "Music|Rock|Hair Metal"),
                (1152, "Music|Rock|Hard Rock"),
                (1153, "Music|Rock|Metal"),
                (1154, "Music|Rock|Jam Bands"),
                (1155, "Music|Rock|Prog-Rock/Art Rock"),
                (1156, "Music|Rock|Psychedelic"),
                (1157, "Music|Rock|Rock & Roll"),
                (1158, "Music|Rock|Rockabilly"),
                (1159, "Music|Rock|Roots Rock"),
                (1160, "Music|Rock|Singer/Songwriter"),
                (1161, "Music|Rock|Southern Rock"),
                (1162, "Music|Rock|Surf"),
                (1163, "Music|Rock|Tex-Mex"),
                (1165, "Music|Soundtrack|Foreign Cinema"),
                (1166, "Music|Soundtrack|Musicals"),
                (1167, "Music|Comedy|Novelty"),
                (1168, "Music|Soundtrack|Original Score"),
                (1169, "Music|Soundtrack|Soundtrack"),
                (1171, "Music|Comedy|Standup Comedy"),
                (1172, "Music|Soundtrack|TV Soundtrack"),
                (1173, "Music|Vocal|Standards"),
                (1174, "Music|Vocal|Traditional Pop"),
                (1175, "Music|Jazz|Vocal Jazz"),
                (1176, "Music|Vocal|Vocal Pop"),
                (1177, "Music|African|Afro-Beat"),
                (1178, "Music|African|Afro-Pop"),
                (1179, "Music|World|Cajun"),
                (1180, "Music|World|Celtic"),
                (1181, "Music|World|Celtic Folk"),
                (1182, "Music|World|Contemporary Celtic"),
                (1183, "Music|Reggae|Modern Dancehall"),
                (1184, "Music|World|Drinking Songs"),
                (1185, "Music|Indian|Indian Pop"),
                (1186, "Music|World|Japanese Pop"),
                (1187, "Music|World|Klezmer"),
                (1188, "Music|World|Polka"),
                (1189, "Music|World|Traditional Celtic"),
                (1190, "Music|World|Worldbeat"),
                (1191, "Music|World|Zydeco"),
                (1192, "Music|Reggae|Roots Reggae"),
                (1193, "Music|Reggae|Dub"),
                (1194, "Music|Reggae|Ska"),
                (1195, "Music|World|Caribbean"),
                (1196, "Music|World|South America"),
                (1197, "Music|Arabic"),
                (1198, "Music|World|North America"),
                (1199, "Music|World|Hawaii"),
                (1200, "Music|World|Australia"),
                (1201, "Music|World|Japan"),
                (1202, "Music|World|France"),
                (1203, "Music|African"),
                (1204, "Music|World|Asia"),
                (1205, "Music|World|Europe"),
                (1206, "Music|World|South Africa"),
                (1207, "Music|Jazz|Hard Bop"),
                (1208, "Music|Jazz|Trad Jazz"),
                (1209, "Music|Jazz|Cool Jazz"),
                (1210, "Music|Blues|Acoustic Blues"),
                (1211, "Music|Classical|High Classical"),
                (1220, "Music|Brazilian|Axe"),
                (1221, "Music|Brazilian|Bossa Nova"),
                (1222, "Music|Brazilian|Choro"),
                (1223, "Music|Brazilian|Forro"),
                (1224, "Music|Brazilian|Frevo"),
                (1225, "Music|Brazilian|MPB"),
                (1226, "Music|Brazilian|Pagode"),
                (1227, "Music|Brazilian|Samba"),
                (1228, "Music|Brazilian|Sertanejo"),
                (1229, "Music|Brazilian|Baile Funk"),
                (1230, "Music|Alternative|Chinese Alt"),
                (1231, "Music|Alternative|Korean Indie"),
                (1232, "Music|Chinese"),
                (1233, "Music|Chinese|Chinese Classical"),
                (1234, "Music|Chinese|Chinese Flute"),
                (1235, "Music|Chinese|Chinese Opera"),
                (1236, "Music|Chinese|Chinese Orchestral"),
                (1237, "Music|Chinese|Chinese Regional Folk"),
                (1238, "Music|Chinese|Chinese Strings"),
                (1239, "Music|Chinese|Taiwanese Folk"),
                (1240, "Music|Chinese|Tibetan Native Music"),
                (1241, "Music|Hip-Hop/Rap|Chinese Hip-Hop"),
                (1242, "Music|Hip-Hop/Rap|Korean Hip-Hop"),
                (1243, "Music|Korean"),
                (1244, "Music|Korean|Korean Classical"),
                (1245, "Music|Korean|Korean Trad Song"),
                (1246, "Music|Korean|Korean Trad Instrumental"),
                (1247, "Music|Korean|Korean Trad Theater"),
                (1248, "Music|Rock|Chinese Rock"),
                (1249, "Music|Rock|Korean Rock"),
                (1250, "Music|Pop|C-Pop"),
                (1251, "Music|Pop|Cantopop/HK-Pop"),
                (1252, "Music|Pop|Korean Folk-Pop"),
                (1253, "Music|Pop|Mandopop"),
                (1254, "Music|Pop|Tai-Pop"),
                (1255, "Music|Pop|Malaysian Pop"),
                (1256, "Music|Pop|Pinoy Pop"),
                (1257, "Music|Pop|Original Pilipino Music"),
                (1258, "Music|Pop|Manilla Sound"),
                (1259, "Music|Pop|Indo Pop"),
                (1260, "Music|Pop|Thai Pop"),
                (1261, "Music|Vocal|Trot"),
                (1262, "Music|Indian"),
                (1263, "Music|Indian|Bollywood"),
                (1264, "Music|Indian|Regional Indian|Tamil"),
                (1265, "Music|Indian|Regional Indian|Telugu"),
                (1266, "Music|Indian|Regional Indian"),
                (1267, "Music|Indian|Devotional & Spiritual"),
                (1268, "Music|Indian|Sufi"),
                (1269, "Music|Indian|Indian Classical"),
                (1270, "Music|Russian|Russian Chanson"),
                (1271, "Music|World|Dini"),
                (1272, "Music|Turkish|Halk"),
                (1273, "Music|Turkish|Sanat"),
                (1274, "Music|World|Dangdut"),
                (1275, "Music|World|Indonesian Religious"),
                (1276, "Music|World|Calypso"),
                (1277, "Music|World|Soca"),
                (1278, "Music|Indian|Ghazals"),
                (1279, "Music|Indian|Indian Folk"),
                (1280, "Music|Turkish|Arabesque"),
                (1281, "Music|African|Afrikaans"),
                (1282, "Music|World|Farsi"),
                (1283, "Music|World|Israeli"),
                (1284, "Music|Arabic|Khaleeji"),
                (1285, "Music|Arabic|North African"),
                (1286, "Music|Arabic|Arabic Pop"),
                (1287, "Music|Arabic|Islamic"),
                (1288, "Music|Soundtrack|Sound Effects"),
                (1289, "Music|Folk"),
                (1290, "Music|Orchestral"),
                (1291, "Music|Marching"),
                (1293, "Music|Pop|Oldies"),
                (1294, "Music|Country|Thai Country"),
                (1295, "Music|World|Flamenco"),
                (1296, "Music|World|Tango"),
                (1297, "Music|World|Fado"),
                (1298, "Music|World|Iberia"),
                (1299, "Music|Russian"),
                (1300, "Music|Turkish"),
                (1301, "Podcasts|Arts"),
                (1302, "Podcasts|Society & Culture|Personal Journals"),
                (1303, "Podcasts|Comedy"),
                (1304, "Podcasts|Education"),
                (1305, "Podcasts|Kids & Family"),
                (1306, "Podcasts|Arts|Food"),
                (1307, "Podcasts|Health"),
                (1309, "Podcasts|TV & Film"),
                (1310, "Podcasts|Music"),
                (1311, "Podcasts|News & Politics"),
                (1314, "Podcasts|Religion & Spirituality"),
                (1315, "Podcasts|Science & Medicine"),
                (1316, "Podcasts|Sports & Recreation"),
                (1318, "Podcasts|Technology"),
                (1320, "Podcasts|Society & Culture|Places & Travel"),
                (1321, "Podcasts|Business"),
                (1323, "Podcasts|Games & Hobbies"),
                (1324, "Podcasts|Society & Culture"),
                (1325, "Podcasts|Government & Organizations"),
                (1337, "Music Videos|Classical|Piano"),
                (1401, "Podcasts|Arts|Literature"),
                (1402, "Podcasts|Arts|Design"),
                (1404, "Podcasts|Games & Hobbies|Video Games"),
                (1405, "Podcasts|Arts|Performing Arts"),
                (1406, "Podcasts|Arts|Visual Arts"),
                (1410, "Podcasts|Business|Careers"),
                (1412, "Podcasts|Business|Investing"),
                (1413, "Podcasts|Business|Management & Marketing"),
                (1415, "Podcasts|Education|K-12"),
                (1416, "Podcasts|Education|Higher Education"),
                (1417, "Podcasts|Health|Fitness & Nutrition"),
                (1420, "Podcasts|Health|Self-Help"),
                (1421, "Podcasts|Health|Sexuality"),
                (1438, "Podcasts|Religion & Spirituality|Buddhism"),
                (1439, "Podcasts|Religion & Spirituality|Christianity"),
                (1440, "Podcasts|Religion & Spirituality|Islam"),
                (1441, "Podcasts|Religion & Spirituality|Judaism"),
                (1443, "Podcasts|Society & Culture|Philosophy"),
                (1444, "Podcasts|Religion & Spirituality|Spirituality"),
                (1446, "Podcasts|Technology|Gadgets"),
                (1448, "Podcasts|Technology|Tech News"),
                (1450, "Podcasts|Technology|Podcasting"),
                (1454, "Podcasts|Games & Hobbies|Automotive"),
                (1455, "Podcasts|Games & Hobbies|Aviation"),
                (1456, "Podcasts|Sports & Recreation|Outdoor"),
                (1459, "Podcasts|Arts|Fashion & Beauty"),
                (1460, "Podcasts|Games & Hobbies|Hobbies"),
                (1461, "Podcasts|Games & Hobbies|Other Games"),
                (1462, "Podcasts|Society & Culture|History"),
                (1463, "Podcasts|Religion & Spirituality|Hinduism"),
                (1464, "Podcasts|Religion & Spirituality|Other"),
                (1465, "Podcasts|Sports & Recreation|Professional"),
                (1466, "Podcasts|Sports & Recreation|College & High School"),
                (1467, "Podcasts|Sports & Recreation|Amateur"),
                (1468, "Podcasts|Education|Educational Technology"),
                (1469, "Podcasts|Education|Language Courses"),
                (1470, "Podcasts|Education|Training"),
                (1471, "Podcasts|Business|Business News"),
                (1472, "Podcasts|Business|Shopping"),
                (1473, "Podcasts|Government & Organizations|National"),
                (1474, "Podcasts|Government & Organizations|Regional"),
                (1475, "Podcasts|Government & Organizations|Local"),
                (1476, "Podcasts|Government & Organizations|Non-Profit"),
                (1477, "Podcasts|Science & Medicine|Natural Sciences"),
                (1478, "Podcasts|Science & Medicine|Medicine"),
                (1479, "Podcasts|Science & Medicine|Social Sciences"),
                (1480, "Podcasts|Technology|Software How-To"),
                (1481, "Podcasts|Health|Alternative Health"),
                (1482, "Podcasts|Arts|Books"),
                (1483, "Podcasts|Fiction"),
                (1484, "Podcasts|Fiction|Drama"),
                (1485, "Podcasts|Fiction|Science Fiction"),
                (1486, "Podcasts|Fiction|Comedy Fiction"),
                (1487, "Podcasts|History"),
                (1488, "Podcasts|True Crime"),
                (1489, "Podcasts|News"),
                (1490, "Podcasts|News|Business News"),
                (1491, "Podcasts|Business|Management"),
                (1492, "Podcasts|Business|Marketing"),
                (1493, "Podcasts|Business|Entrepreneurship"),
                (1494, "Podcasts|Business|Non-Profit"),
                (1495, "Podcasts|Comedy|Improv"),
                (1496, "Podcasts|Comedy|Comedy Interviews"),
                (1497, "Podcasts|Comedy|Stand-Up"),
                (1498, "Podcasts|Education|Language Learning"),
                (1499, "Podcasts|Education|How To"),
                (1500, "Podcasts|Education|Self-Improvement"),
                (1501, "Podcasts|Education|Courses"),
                (1502, "Podcasts|Leisure"),
                (1503, "Podcasts|Leisure|Automotive"),
                (1504, "Podcasts|Leisure|Aviation"),
                (1505, "Podcasts|Leisure|Hobbies"),
                (1506, "Podcasts|Leisure|Crafts"),
                (1507, "Podcasts|Leisure|Games"),
                (1508, "Podcasts|Leisure|Home & Garden"),
                (1509, "Podcasts|Leisure|Video Games"),
                (1510, "Podcasts|Leisure|Animation & Manga"),
                (1511, "Podcasts|Government"),
                (1512, "Podcasts|Health & Fitness"),
                (1513, "Podcasts|Health & Fitness|Alternative Health"),
                (1514, "Podcasts|Health & Fitness|Fitness"),
                (1515, "Podcasts|Health & Fitness|Nutrition"),
                (1516, "Podcasts|Health & Fitness|Sexuality"),
                (1517, "Podcasts|Health & Fitness|Mental Health"),
                (1518, "Podcasts|Health & Fitness|Medicine"),
                (1519, "Podcasts|Kids & Family|Education for Kids"),
                (1520, "Podcasts|Kids & Family|Stories for Kids"),
                (1521, "Podcasts|Kids & Family|Parenting"),
                (1522, "Podcasts|Kids & Family|Pets & Animals"),
                (1523, "Podcasts|Music|Music Commentary"),
                (1524, "Podcasts|Music|Music History"),
                (1525, "Podcasts|Music|Music Interviews"),
                (1526, "Podcasts|News|Daily News"),
                (1527, "Podcasts|News|Politics"),
                (1528, "Podcasts|News|Tech News"),
                (1529, "Podcasts|News|Sports News"),
                (1530, "Podcasts|News|News Commentary"),
                (1531, "Podcasts|News|Entertainment News"),
                (1532, "Podcasts|Religion & Spirituality|Religion"),
                (1533, "Podcasts|Science"),
                (1534, "Podcasts|Science|Natural Sciences"),
                (1535, "Podcasts|Science|Social Sciences"),
                (1536, "Podcasts|Science|Mathematics"),
                (1537, "Podcasts|Science|Nature"),
                (1538, "Podcasts|Science|Astronomy"),
                (1539, "Podcasts|Science|Chemistry"),
                (1540, "Podcasts|Science|Earth Sciences"),
                (1541, "Podcasts|Science|Life Sciences"),
                (1542, "Podcasts|Science|Physics"),
                (1543, "Podcasts|Society & Culture|Documentary"),
                (1544, "Podcasts|Society & Culture|Relationships"),
                (1545, "Podcasts|Sports"),
                (1546, "Podcasts|Sports|Soccer"),
                (1547, "Podcasts|Sports|Football"),
                (1548, "Podcasts|Sports|Basketball"),
                (1549, "Podcasts|Sports|Baseball"),
                (1550, "Podcasts|Sports|Hockey"),
                (1551, "Podcasts|Sports|Running"),
                (1552, "Podcasts|Sports|Rugby"),
                (1553, "Podcasts|Sports|Golf"),
                (1554, "Podcasts|Sports|Cricket"),
                (1555, "Podcasts|Sports|Wrestling"),
                (1556, "Podcasts|Sports|Tennis"),
                (1557, "Podcasts|Sports|Volleyball"),
                (1558, "Podcasts|Sports|Swimming"),
                (1559, "Podcasts|Sports|Wilderness"),
                (1560, "Podcasts|Sports|Fantasy Sports"),
                (1561, "Podcasts|TV & Film|TV Reviews"),
                (1562, "Podcasts|TV & Film|After Shows"),
                (1563, "Podcasts|TV & Film|Film Reviews"),
                (1564, "Podcasts|TV & Film|Film History"),
                (1565, "Podcasts|TV & Film|Film Interviews"),
                (1602, "Music Videos|Blues"),
                (1603, "Music Videos|Comedy"),
                (1604, "Music Videos|Children's Music"),
                (1605, "Music Videos|Classical"),
                (1606, "Music Videos|Country"),
                (1607, "Music Videos|Electronic"),
                (1608, "Music Videos|Holiday"),
                (1609, "Music Videos|Classical|Opera"),
                (1610, "Music Videos|Singer/Songwriter"),
                (1611, "Music Videos|Jazz"),
                (1612, "Music Videos|Latin"),
                (1613, "Music Videos|New Age"),
                (1614, "Music Videos|Pop"),
                (1615, "Music Videos|R&B/Soul"),
                (1616, "Music Videos|Soundtrack"),
                (1617, "Music Videos|Dance"),
                (1618, "Music Videos|Hip-Hop/Rap"),
                (1619, "Music Videos|World"),
                (1620, "Music Videos|Alternative"),
                (1621, "Music Videos|Rock"),
                (1622, "Music Videos|Christian & Gospel"),
                (1623, "Music Videos|Vocal"),
                (1624, "Music Videos|Reggae"),
                (1625, "Music Videos|Easy Listening"),
                (1626, "Music Videos|Podcasts"),
                (1627, "Music Videos|J-Pop"),
                (1628, "Music Videos|Enka"),
                (1629, "Music Videos|Anime"),
                (1630, "Music Videos|Kayokyoku"),
                (1631, "Music Videos|Disney"),
                (1632, "Music Videos|French Pop"),
                (1633, "Music Videos|German Pop"),
                (1634, "Music Videos|German Folk"),
                (1635, "Music Videos|Alternative|Chinese Alt"),
                (1636, "Music Videos|Alternative|Korean Indie"),
                (1637, "Music Videos|Chinese"),
                (1638, "Music Videos|Chinese|Chinese Classical"),
                (1639, "Music Videos|Chinese|Chinese Flute"),
                (1640, "Music Videos|Chinese|Chinese Opera"),
                (1641, "Music Videos|Chinese|Chinese Orchestral"),
                (1642, "Music Videos|Chinese|Chinese Regional Folk"),
                (1643, "Music Videos|Chinese|Chinese Strings"),
                (1644, "Music Videos|Chinese|Taiwanese Folk"),
                (1645, "Music Videos|Chinese|Tibetan Native Music"),
                (1646, "Music Videos|Hip-Hop/Rap|Chinese Hip-Hop"),
                (1647, "Music Videos|Hip-Hop/Rap|Korean Hip-Hop"),
                (1648, "Music Videos|Korean"),
                (1649, "Music Videos|Korean|Korean Classical"),
                (1650, "Music Videos|Korean|Korean Trad Song"),
                (1651, "Music Videos|Korean|Korean Trad Instrumental"),
                (1652, "Music Videos|Korean|Korean Trad Theater"),
                (1653, "Music Videos|Rock|Chinese Rock"),
                (1654, "Music Videos|Rock|Korean Rock"),
                (1655, "Music Videos|Pop|C-Pop"),
                (1656, "Music Videos|Pop|Cantopop/HK-Pop"),
                (1657, "Music Videos|Pop|Korean Folk-Pop"),
                (1658, "Music Videos|Pop|Mandopop"),
                (1659, "Music Videos|Pop|Tai-Pop"),
                (1660, "Music Videos|Pop|Malaysian Pop"),
                (1661, "Music Videos|Pop|Pinoy Pop"),
                (1662, "Music Videos|Pop|Original Pilipino Music"),
                (1663, "Music Videos|Pop|Manilla Sound"),
                (1664, "Music Videos|Pop|Indo Pop"),
                (1665, "Music Videos|Pop|Thai Pop"),
                (1666, "Music Videos|Vocal|Trot"),
                (1671, "Music Videos|Brazilian"),
                (1672, "Music Videos|Brazilian|Axe"),
                (1673, "Music Videos|Brazilian|Baile Funk"),
                (1674, "Music Videos|Brazilian|Bossa Nova"),
                (1675, "Music Videos|Brazilian|Choro"),
                (1676, "Music Videos|Brazilian|Forro"),
                (1677, "Music Videos|Brazilian|Frevo"),
                (1678, "Music Videos|Brazilian|MPB"),
                (1679, "Music Videos|Brazilian|Pagode"),
                (1680, "Music Videos|Brazilian|Samba"),
                (1681, "Music Videos|Brazilian|Sertanejo"),
                (1682, "Music Videos|Classical|High Classical"),
                (1683, "Music Videos|Fitness & Workout"),
                (1684, "Music Videos|Instrumental"),
                (1685, "Music Videos|Jazz|Big Band"),
                (1686, "Music Videos|Pop|K-Pop"),
                (1687, "Music Videos|Karaoke"),
                (1688, "Music Videos|Rock|Heavy Metal"),
                (1689, "Music Videos|Spoken Word"),
                (1690, "Music Videos|Indian"),
                (1691, "Music Videos|Indian|Bollywood"),
                (1692, "Music Videos|Indian|Regional Indian|Tamil"),
                (1693, "Music Videos|Indian|Regional Indian|Telugu"),
                (1694, "Music Videos|Indian|Regional Indian"),
                (1695, "Music Videos|Indian|Devotional & Spiritual"),
                (1696, "Music Videos|Indian|Sufi"),
                (1697, "Music Videos|Indian|Indian Classical"),
                (1698, "Music Videos|Russian|Russian Chanson"),
                (1699, "Music Videos|World|Dini"),
                (1700, "Music Videos|Turkish|Halk"),
                (1701, "Music Videos|Turkish|Sanat"),
                (1702, "Music Videos|World|Dangdut"),
                (1703, "Music Videos|World|Indonesian Religious"),
                (1704, "Music Videos|Indian|Indian Pop"),
                (1705, "Music Videos|World|Calypso"),
                (1706, "Music Videos|World|Soca"),
                (1707, "Music Videos|Indian|Ghazals"),
                (1708, "Music Videos|Indian|Indian Folk"),
                (1709, "Music Videos|Turkish|Arabesque"),
                (1710, "Music Videos|African|Afrikaans"),
                (1711, "Music Videos|World|Farsi"),
                (1712, "Music Videos|World|Israeli"),
                (1713, "Music Videos|Arabic"),
                (1714, "Music Videos|Arabic|Khaleeji"),
                (1715, "Music Videos|Arabic|North African"),
                (1716, "Music Videos|Arabic|Arabic Pop"),
                (1717, "Music Videos|Arabic|Islamic"),
                (1718, "Music Videos|Soundtrack|Sound Effects"),
                (1719, "Music Videos|Folk"),
                (1720, "Music Videos|Orchestral"),
                (1721, "Music Videos|Marching"),
                (1723, "Music Videos|Pop|Oldies"),
                (1724, "Music Videos|Country|Thai Country"),
                (1725, "Music Videos|World|Flamenco"),
                (1726, "Music Videos|World|Tango"),
                (1727, "Music Videos|World|Fado"),
                (1728, "Music Videos|World|Iberia"),
                (1729, "Music Videos|Russian"),
                (1730, "Music Videos|Turkish"),
                (1731, "Music Videos|Alternative|College Rock"),
                (1732, "Music Videos|Alternative|Goth Rock"),
                (1733, "Music Videos|Alternative|Grunge"),
                (1734, "Music Videos|Alternative|Indie Rock"),
                (1735, "Music Videos|Alternative|New Wave"),
                (1736, "Music Videos|Alternative|Punk"),
                (1737, "Music Videos|Blues|Acoustic Blues"),
                (1738, "Music Videos|Blues|Chicago Blues"),
                (1739, "Music Videos|Blues|Classic Blues"),
                (1740, "Music Videos|Blues|Contemporary Blues"),
                (1741, "Music Videos|Blues|Country Blues"),
                (1742, "Music Videos|Blues|Delta Blues"),
                (1743, "Music Videos|Blues|Electric Blues"),
                (1744, "Music Videos|Children's Music|Lullabies"),
                (1745, "Music Videos|Children's Music|Sing-Along"),
                (1746, "Music Videos|Children's Music|Stories"),
                (1747, "Music Videos|Christian & Gospel|CCM"),
                (1748, "Music Videos|Christian & Gospel|Christian Metal"),
                (1749, "Music Videos|Christian & Gospel|Christian Pop"),
                (1750, "Music Videos|Christian & Gospel|Christian Rap"),
                (1751, "Music Videos|Christian & Gospel|Christian Rock"),
                (1752, "Music Videos|Christian & Gospel|Classic Christian"),
                (1753, "Music Videos|Christian & Gospel|Contemporary Gospel"),
                (1754, "Music Videos|Christian & Gospel|Gospel"),
                (1755, "Music Videos|Christian & Gospel|Praise & Worship"),
                (1756, "Music Videos|Christian & Gospel|Southern Gospel"),
                (1757, "Music Videos|Christian & Gospel|Traditional Gospel"),
                (1758, "Music Videos|Classical|Avant-Garde"),
                (1759, "Music Videos|Classical|Baroque Era"),
                (1760, "Music Videos|Classical|Chamber Music"),
                (1761, "Music Videos|Classical|Chant"),
                (1762, "Music Videos|Classical|Choral"),
                (1763, "Music Videos|Classical|Classical Crossover"),
                (1764, "Music Videos|Classical|Early Music"),
                (1765, "Music Videos|Classical|Impressionist"),
                (1766, "Music Videos|Classical|Medieval Era"),
                (1767, "Music Videos|Classical|Minimalism"),
                (1768, "Music Videos|Classical|Modern Era"),
                (1769, "Music Videos|Classical|Orchestral"),
                (1770, "Music Videos|Classical|Renaissance"),
                (1771, "Music Videos|Classical|Romantic Era"),
                (1772, "Music Videos|Classical|Wedding Music"),
                (1773, "Music Videos|Comedy|Novelty"),
                (1774, "Music Videos|Comedy|Standup Comedy"),
                (1775, "Music Videos|Country|Alternative Country"),
                (1776, "Music Videos|Country|Americana"),
                (1777, "Music Videos|Country|Bluegrass"),
                (1778, "Music Videos|Country|Contemporary Bluegrass"),
                (1779, "Music Videos|Country|Contemporary Country"),
                (1780, "Music Videos|Country|Country Gospel"),
                (1781, "Music Videos|Country|Honky Tonk"),
                (1782, "Music Videos|Country|Outlaw Country"),
                (1783, "Music Videos|Country|Traditional Bluegrass"),
                (1784, "Music Videos|Country|Traditional Country"),
                (1785, "Music Videos|Country|Urban Cowboy"),
                (1786, "Music Videos|Dance|Breakbeat"),
                (1787, "Music Videos|Dance|Exercise"),
                (1788, "Music Videos|Dance|Garage"),
                (1789, "Music Videos|Dance|Hardcore"),
                (1790, "Music Videos|Dance|House"),
                (1791, "Music Videos|Dance|Jungle/Drum'n'bass"),
                (1792, "Music Videos|Dance|Techno"),
                (1793, "Music Videos|Dance|Trance"),
                (1794, "Music Videos|Easy Listening|Lounge"),
                (1795, "Music Videos|Easy Listening|Swing"),
                (1796, "Music Videos|Electronic|Ambient"),
                (1797, "Music Videos|Electronic|Downtempo"),
                (1798, "Music Videos|Electronic|Electronica"),
                (1799, "Music Videos|Electronic|IDM/Experimental"),
                (1800, "Music Videos|Electronic|Industrial"),
                (1801, "Music Videos|Hip-Hop/Rap|Alternative Rap"),
                (1802, "Music Videos|Hip-Hop/Rap|Dirty South"),
                (1803, "Music Videos|Hip-Hop/Rap|East Coast Rap"),
                (1804, "Music Videos|Hip-Hop/Rap|Gangsta Rap"),
                (1805, "Music Videos|Hip-Hop/Rap|Hardcore Rap"),
                (1806, "Music Videos|Hip-Hop/Rap|Hip-Hop"),
                (1807, "Music Videos|Hip-Hop/Rap|Latin Rap"),
                (1808, "Music Videos|Hip-Hop/Rap|Old School Rap"),
                (1809, "Music Videos|Hip-Hop/Rap|Rap"),
                (1810, "Music Videos|Hip-Hop/Rap|Underground Rap"),
                (1811, "Music Videos|Hip-Hop/Rap|West Coast Rap"),
                (1812, "Music Videos|Holiday|Chanukah"),
                (1813, "Music Videos|Holiday|Christmas"),
                (1814, "Music Videos|Holiday|Christmas: Children's"),
                (1815, "Music Videos|Holiday|Christmas: Classic"),
                (1816, "Music Videos|Holiday|Christmas: Classical"),
                (1817, "Music Videos|Holiday|Christmas: Jazz"),
                (1818, "Music Videos|Holiday|Christmas: Modern"),
                (1819, "Music Videos|Holiday|Christmas: Pop"),
                (1820, "Music Videos|Holiday|Christmas: R&B"),
                (1821, "Music Videos|Holiday|Christmas: Religious"),
                (1822, "Music Videos|Holiday|Christmas: Rock"),
                (1823, "Music Videos|Holiday|Easter"),
                (1824, "Music Videos|Holiday|Halloween"),
                (1825, "Music Videos|Holiday|Thanksgiving"),
                (1826, "Music Videos|Jazz|Avant-Garde Jazz"),
                (1828, "Music Videos|Jazz|Bop"),
                (1829, "Music Videos|Jazz|Contemporary Jazz"),
                (1830, "Music Videos|Jazz|Cool Jazz"),
                (1831, "Music Videos|Jazz|Crossover Jazz"),
                (1832, "Music Videos|Jazz|Dixieland"),
                (1833, "Music Videos|Jazz|Fusion"),
                (1834, "Music Videos|Jazz|Hard Bop"),
                (1835, "Music Videos|Jazz|Latin Jazz"),
                (1836, "Music Videos|Jazz|Mainstream Jazz"),
                (1837, "Music Videos|Jazz|Ragtime"),
                (1838, "Music Videos|Jazz|Smooth Jazz"),
                (1839, "Music Videos|Jazz|Trad Jazz"),
                (1840, "Music Videos|Latin|Alternative & Rock in Spanish"),
                (1841, "Music Videos|Latin|Baladas y Boleros"),
                (1842, "Music Videos|Latin|Contemporary Latin"),
                (1843, "Music Videos|Latin|Latin Jazz"),
                (1844, "Music Videos|Latin|Latin Urban"),
                (1845, "Music Videos|Latin|Pop in Spanish"),
                (1846, "Music Videos|Latin|Raices"),
                (1847, "Music Videos|Latin|Musica Mexicana"),
                (1848, "Music Videos|Latin|Salsa y Tropical"),
                (1849, "Music Videos|New Age|Healing"),
                (1850, "Music Videos|New Age|Meditation"),
                (1851, "Music Videos|New Age|Nature"),
                (1852, "Music Videos|New Age|Relaxation"),
                (1853, "Music Videos|New Age|Travel"),
                (1854, "Music Videos|Pop|Adult Contemporary"),
                (1855, "Music Videos|Pop|Britpop"),
                (1856, "Music Videos|Pop|Pop/Rock"),
                (1857, "Music Videos|Pop|Soft Rock"),
                (1858, "Music Videos|Pop|Teen Pop"),
                (1859, "Music Videos|R&B/Soul|Contemporary R&B"),
                (1860, "Music Videos|R&B/Soul|Disco"),
                (1861, "Music Videos|R&B/Soul|Doo Wop"),
                (1862, "Music Videos|R&B/Soul|Funk"),
                (1863, "Music Videos|R&B/Soul|Motown"),
                (1864, "Music Videos|R&B/Soul|Neo-Soul"),
                (1865, "Music Videos|R&B/Soul|Soul"),
                (1866, "Music Videos|Reggae|Modern Dancehall"),
                (1867, "Music Videos|Reggae|Dub"),
                (1868, "Music Videos|Reggae|Roots Reggae"),
                (1869, "Music Videos|Reggae|Ska"),
                (1870, "Music Videos|Rock|Adult Alternative"),
                (1871, "Music Videos|Rock|American Trad Rock"),
                (1872, "Music Videos|Rock|Arena Rock"),
                (1873, "Music Videos|Rock|Blues-Rock"),
                (1874, "Music Videos|Rock|British Invasion"),
                (1875, "Music Videos|Rock|Death Metal/Black Metal"),
                (1876, "Music Videos|Rock|Glam Rock"),
                (1877, "Music Videos|Rock|Hair Metal"),
                (1878, "Music Videos|Rock|Hard Rock"),
                (1879, "Music Videos|Rock|Jam Bands"),
                (1880, "Music Videos|Rock|Prog-Rock/Art Rock"),
                (1881, "Music Videos|Rock|Psychedelic"),
                (1882, "Music Videos|Rock|Rock & Roll"),
                (1883, "Music Videos|Rock|Rockabilly"),
                (1884, "Music Videos|Rock|Roots Rock"),
                (1885, "Music Videos|Rock|Singer/Songwriter"),
                (1886, "Music Videos|Rock|Southern Rock"),
                (1887, "Music Videos|Rock|Surf"),
                (1888, "Music Videos|Rock|Tex-Mex"),
                (1889, "Music Videos|Singer/Songwriter|Alternative Folk"),
                (1890, "Music Videos|Singer/Songwriter|Contemporary Folk"),
                (1891, "Music Videos|Singer/Songwriter|Contemporary Singer/Songwriter"),
                (1892, "Music Videos|Singer/Songwriter|Folk-Rock"),
                (1893, "Music Videos|Singer/Songwriter|New Acoustic"),
                (1894, "Music Videos|Singer/Songwriter|Traditional Folk"),
                (1895, "Music Videos|Soundtrack|Foreign Cinema"),
                (1896, "Music Videos|Soundtrack|Musicals"),
                (1897, "Music Videos|Soundtrack|Original Score"),
                (1898, "Music Videos|Soundtrack|Soundtrack"),
                (1899, "Music Videos|Soundtrack|TV Soundtrack"),
                (1900, "Music Videos|Vocal|Standards"),
                (1901, "Music Videos|Vocal|Traditional Pop"),
                (1902, "Music Videos|Jazz|Vocal Jazz"),
                (1903, "Music Videos|Vocal|Vocal Pop"),
                (1904, "Music Videos|African"),
                (1905, "Music Videos|African|Afro-Beat"),
                (1906, "Music Videos|African|Afro-Pop"),
                (1907, "Music Videos|World|Asia"),
                (1908, "Music Videos|World|Australia"),
                (1909, "Music Videos|World|Cajun"),
                (1910, "Music Videos|World|Caribbean"),
                (1911, "Music Videos|World|Celtic"),
                (1912, "Music Videos|World|Celtic Folk"),
                (1913, "Music Videos|World|Contemporary Celtic"),
                (1914, "Music Videos|World|Europe"),
                (1915, "Music Videos|World|France"),
                (1916, "Music Videos|World|Hawaii"),
                (1917, "Music Videos|World|Japan"),
                (1918, "Music Videos|World|Klezmer"),
                (1919, "Music Videos|World|North America"),
                (1920, "Music Videos|World|Polka"),
                (1921, "Music Videos|World|South Africa"),
                (1922, "Music Videos|World|South America"),
                (1923, "Music Videos|World|Traditional Celtic"),
                (1924, "Music Videos|World|Worldbeat"),
                (1925, "Music Videos|World|Zydeco"),
                (1926, "Music Videos|Christian & Gospel"),
                (1928, "Music Videos|Classical|Art Song"),
                (1929, "Music Videos|Classical|Brass & Woodwinds"),
                (1930, "Music Videos|Classical|Solo Instrumental"),
                (1931, "Music Videos|Classical|Contemporary Era"),
                (1932, "Music Videos|Classical|Oratorio"),
                (1933, "Music Videos|Classical|Cantata"),
                (1934, "Music Videos|Classical|Electronic"),
                (1935, "Music Videos|Classical|Sacred"),
                (1936, "Music Videos|Classical|Guitar"),
                (1938, "Music Videos|Classical|Violin"),
                (1939, "Music Videos|Classical|Cello"),
                (1940, "Music Videos|Classical|Percussion"),
                (1941, "Music Videos|Electronic|Dubstep"),
                (1942, "Music Videos|Electronic|Bass"),
                (1943, "Music Videos|Hip-Hop/Rap|UK Hip-Hop"),
                (1944, "Music Videos|Reggae|Lovers Rock"),
                (1945, "Music Videos|Alternative|EMO"),
                (1946, "Music Videos|Alternative|Pop Punk"),
                (1947, "Music Videos|Alternative|Indie Pop"),
                (1948, "Music Videos|New Age|Yoga"),
                (1949, "Music Videos|Pop|Tribute"),
                (1950, "Music Videos|Pop|Shows"),
                (1951, "Music Videos|Cuban"),
                (1952, "Music Videos|Cuban|Mambo"),
                (1953, "Music Videos|Cuban|Chachacha"),
                (1954, "Music Videos|Cuban|Guajira"),
                (1955, "Music Videos|Cuban|Son"),
                (1956, "Music Videos|Cuban|Bolero"),
                (1957, "Music Videos|Cuban|Guaracha"),
                (1958, "Music Videos|Cuban|Timba"),
                (1959, "Music Videos|Soundtrack|Video Game"),
                (1960, "Music Videos|Indian|Regional Indian|Punjabi|Punjabi Pop"),
                (1961, "Music Videos|Indian|Regional Indian|Bengali|Rabindra Sangeet"),
                (1962, "Music Videos|Indian|Regional Indian|Malayalam"),
                (1963, "Music Videos|Indian|Regional Indian|Kannada"),
                (1964, "Music Videos|Indian|Regional Indian|Marathi"),
                (1965, "Music Videos|Indian|Regional Indian|Gujarati"),
                (1966, "Music Videos|Indian|Regional Indian|Assamese"),
                (1967, "Music Videos|Indian|Regional Indian|Bhojpuri"),
                (1968, "Music Videos|Indian|Regional Indian|Haryanvi"),
                (1969, "Music Videos|Indian|Regional Indian|Odia"),
                (1970, "Music Videos|Indian|Regional Indian|Rajasthani"),
                (1971, "Music Videos|Indian|Regional Indian|Urdu"),
                (1972, "Music Videos|Indian|Regional Indian|Punjabi"),
                (1973, "Music Videos|Indian|Regional Indian|Bengali"),
                (1974, "Music Videos|Indian|Indian Classical|Carnatic Classical"),
                (1975, "Music Videos|Indian|Indian Classical|Hindustani Classical"),
                (1976, "Music Videos|African|Afro House"),
                (1977, "Music Videos|African|Afro Soul"),
                (1978, "Music Videos|African|Afrobeats"),
                (1979, "Music Videos|African|Benga"),
                (1980, "Music Videos|African|Bongo-Flava"),
                (1981, "Music Videos|African|Coupe-Decale"),
                (1982, "Music Videos|African|Gqom"),
                (1983, "Music Videos|African|Highlife"),
                (1984, "Music Videos|African|Kuduro"),
                (1985, "Music Videos|African|Kizomba"),
                (1986, "Music Videos|African|Kwaito"),
                (1987, "Music Videos|African|Mbalax"),
                (1988, "Music Videos|African|Ndombolo"),
                (1989, "Music Videos|African|Shangaan Electro"),
                (1990, "Music Videos|African|Soukous"),
                (1991, "Music Videos|African|Taarab"),
                (1992, "Music Videos|African|Zouglou"),
                (1993, "Music Videos|Turkish|Ozgun"),
                (1994, "Music Videos|Turkish|Fantezi"),
                (1995, "Music Videos|Turkish|Religious"),
                (1996, "Music Videos|Pop|Turkish Pop"),
                (1997, "Music Videos|Rock|Turkish Rock"),
                (1998, "Music Videos|Alternative|Turkish Alternative"),
                (1999, "Music Videos|Hip-Hop/Rap|Turkish Hip-Hop/Rap"),
                (2000, "Music Videos|African|Maskandi"),
                (2001, "Music Videos|Russian|Russian Romance"),
                (2002, "Music Videos|Russian|Russian Bard"),
                (2003, "Music Videos|Russian|Russian Pop"),
                (2004, "Music Videos|Russian|Russian Rock"),
                (2005, "Music Videos|Russian|Russian Hip-Hop"),
                (2006, "Music Videos|Arabic|Levant"),
                (2007, "Music Videos|Arabic|Levant|Dabke"),
                (2008, "Music Videos|Arabic|Maghreb Rai"),
                (2009, "Music Videos|Arabic|Khaleeji|Khaleeji Jalsat"),
                (2010, "Music Videos|Arabic|Khaleeji|Khaleeji Shailat"),
                (2011, "Music Videos|Tarab"),
                (2012, "Music Videos|Tarab|Iraqi Tarab"),
                (2013, "Music Videos|Tarab|Egyptian Tarab"),
                (2014, "Music Videos|Tarab|Khaleeji Tarab"),
                (2015, "Music Videos|Pop|Levant Pop"),
                (2016, "Music Videos|Pop|Iraqi Pop"),
                (2017, "Music Videos|Pop|Egyptian Pop"),
                (2018, "Music Videos|Pop|Maghreb Pop"),
                (2019, "Music Videos|Pop|Khaleeji Pop"),
                (2020, "Music Videos|Hip-Hop/Rap|Levant Hip-Hop"),
                (2021, "Music Videos|Hip-Hop/Rap|Egyptian Hip-Hop"),
                (2022, "Music Videos|Hip-Hop/Rap|Maghreb Hip-Hop"),
                (2023, "Music Videos|Hip-Hop/Rap|Khaleeji Hip-Hop"),
                (2024, "Music Videos|Alternative|Indie Levant"),
                (2025, "Music Videos|Alternative|Indie Egyptian"),
                (2026, "Music Videos|Alternative|Indie Maghreb"),
                (2027, "Music Videos|Electronic|Levant Electronic"),
                (2028, "Music Videos|Electronic|Electro-Cha'abi"),
                (2029, "Music Videos|Electronic|Maghreb Electronic"),
                (2030, "Music Videos|Folk|Iraqi Folk"),
                (2031, "Music Videos|Folk|Khaleeji Folk"),
                (2032, "Music Videos|Dance|Maghreb Dance"),
                (4000, "TV Shows|Comedy"),
                (4001, "TV Shows|Drama"),
                (4002, "TV Shows|Animation"),
                (4003, "TV Shows|Action & Adventure"),
                (4004, "TV Shows|Classics"),
                (4005, "TV Shows|Kids & Family"),
                (4006, "TV Shows|Nonfiction"),
                (4007, "TV Shows|Reality TV"),
                (4008, "TV Shows|Sci-Fi & Fantasy"),
                (4009, "TV Shows|Sports"),
                (4010, "TV Shows|Teens"),
                (4011, "TV Shows|Latino TV"),
                (4401, "Movies|Action & Adventure"),
                (4402, "Movies|Anime"),
                (4403, "Movies|Classics"),
                (4404, "Movies|Comedy"),
                (4405, "Movies|Documentary"),
                (4406, "Movies|Drama"),
                (4407, "Movies|Foreign"),
                (4408, "Movies|Horror"),
                (4409, "Movies|Independent"),
                (4410, "Movies|Kids & Family"),
                (4411, "Movies|Musicals"),
                (4412, "Movies|Romance"),
                (4413, "Movies|Sci-Fi & Fantasy"),
                (4414, "Movies|Short Films"),
                (4415, "Movies|Special Interest"),
                (4416, "Movies|Thriller"),
                (4417, "Movies|Sports"),
                (4418, "Movies|Western"),
                (4419, "Movies|Urban"),
                (4420, "Movies|Holiday"),
                (4421, "Movies|Made for TV"),
                (4422, "Movies|Concert Films"),
                (4423, "Movies|Music Documentaries"),
                (4424, "Movies|Music Feature Films"),
                (4425, "Movies|Japanese Cinema"),
                (4426, "Movies|Jidaigeki"),
                (4427, "Movies|Tokusatsu"),
                (4428, "Movies|Korean Cinema"),
                (4429, "Movies|Russian"),
                (4430, "Movies|Turkish"),
                (4431, "Movies|Bollywood"),
                (4432, "Movies|Regional Indian"),
                (4433, "Movies|Middle Eastern"),
                (4434, "Movies|African"),
                (6000, "App Store|Business"),
                (6001, "App Store|Weather"),
                (6002, "App Store|Utilities"),
                (6003, "App Store|Travel"),
                (6004, "App Store|Sports"),
                (6005, "App Store|Social Networking"),
                (6006, "App Store|Reference"),
                (6007, "App Store|Productivity"),
                (6008, "App Store|Photo & Video"),
                (6009, "App Store|News"),
                (6010, "App Store|Navigation"),
                (6011, "App Store|Music"),
                (6012, "App Store|Lifestyle"),
                (6013, "App Store|Health & Fitness"),
                (6014, "App Store|Games"),
                (6015, "App Store|Finance"),
                (6016, "App Store|Entertainment"),
                (6017, "App Store|Education"),
                (6018, "App Store|Books"),
                (6020, "App Store|Medical"),
                (6021, "App Store|Magazines & Newspapers"),
                (6022, "App Store|Catalogs"),
                (6023, "App Store|Food & Drink"),
                (6024, "App Store|Shopping"),
                (6025, "App Store|Stickers"),
                (6026, "App Store|Developer Tools"),
                (6027, "App Store|Graphics & Design"),
                (7001, "App Store|Games|Action"),
                (7002, "App Store|Games|Adventure"),
                (7003, "App Store|Games|Casual"),
                (7004, "App Store|Games|Board"),
                (7005, "App Store|Games|Card"),
                (7006, "App Store|Games|Casino"),
                (7007, "App Store|Games|Dice"),
                (7008, "App Store|Games|Educational"),
                (7009, "App Store|Games|Family"),
                (7011, "App Store|Games|Music"),
                (7012, "App Store|Games|Puzzle"),
                (7013, "App Store|Games|Racing"),
                (7014, "App Store|Games|Role Playing"),
                (7015, "App Store|Games|Simulation"),
                (7016, "App Store|Games|Sports"),
                (7017, "App Store|Games|Strategy"),
                (7018, "App Store|Games|Trivia"),
                (7019, "App Store|Games|Word"),
                (8001, "Tones|Ringtones|Alternative"),
                (8002, "Tones|Ringtones|Blues"),
                (8003, "Tones|Ringtones|Children's Music"),
                (8004, "Tones|Ringtones|Classical"),
                (8005, "Tones|Ringtones|Comedy"),
                (8006, "Tones|Ringtones|Country"),
                (8007, "Tones|Ringtones|Dance"),
                (8008, "Tones|Ringtones|Electronic"),
                (8009, "Tones|Ringtones|Enka"),
                (8010, "Tones|Ringtones|French Pop"),
                (8011, "Tones|Ringtones|German Folk"),
                (8012, "Tones|Ringtones|German Pop"),
                (8013, "Tones|Ringtones|Hip-Hop/Rap"),
                (8014, "Tones|Ringtones|Holiday"),
                (8015, "Tones|Ringtones|Inspirational"),
                (8016, "Tones|Ringtones|J-Pop"),
                (8017, "Tones|Ringtones|Jazz"),
                (8018, "Tones|Ringtones|Kayokyoku"),
                (8019, "Tones|Ringtones|Latin"),
                (8020, "Tones|Ringtones|New Age"),
                (8021, "Tones|Ringtones|Classical|Opera"),
                (8022, "Tones|Ringtones|Pop"),
                (8023, "Tones|Ringtones|R&B/Soul"),
                (8024, "Tones|Ringtones|Reggae"),
                (8025, "Tones|Ringtones|Rock"),
                (8026, "Tones|Ringtones|Singer/Songwriter"),
                (8027, "Tones|Ringtones|Soundtrack"),
                (8028, "Tones|Ringtones|Spoken Word"),
                (8029, "Tones|Ringtones|Vocal"),
                (8030, "Tones|Ringtones|World"),
                (8050, "Tones|Alert Tones|Sound Effects"),
                (8051, "Tones|Alert Tones|Dialogue"),
                (8052, "Tones|Alert Tones|Music"),
                (8053, "Tones|Ringtones"),
                (8054, "Tones|Alert Tones"),
                (8055, "Tones|Ringtones|Alternative|Chinese Alt"),
                (8056, "Tones|Ringtones|Alternative|College Rock"),
                (8057, "Tones|Ringtones|Alternative|Goth Rock"),
                (8058, "Tones|Ringtones|Alternative|Grunge"),
                (8059, "Tones|Ringtones|Alternative|Indie Rock"),
                (8060, "Tones|Ringtones|Alternative|Korean Indie"),
                (8061, "Tones|Ringtones|Alternative|New Wave"),
                (8062, "Tones|Ringtones|Alternative|Punk"),
                (8063, "Tones|Ringtones|Anime"),
                (8064, "Tones|Ringtones|Arabic"),
                (8065, "Tones|Ringtones|Arabic|Arabic Pop"),
                (8066, "Tones|Ringtones|Arabic|Islamic"),
                (8067, "Tones|Ringtones|Arabic|Khaleeji"),
                (8068, "Tones|Ringtones|Arabic|North African"),
                (8069, "Tones|Ringtones|Blues|Acoustic Blues"),
                (8070, "Tones|Ringtones|Blues|Chicago Blues"),
                (8071, "Tones|Ringtones|Blues|Classic Blues"),
                (8072, "Tones|Ringtones|Blues|Contemporary Blues"),
                (8073, "Tones|Ringtones|Blues|Country Blues"),
                (8074, "Tones|Ringtones|Blues|Delta Blues"),
                (8075, "Tones|Ringtones|Blues|Electric Blues"),
                (8076, "Tones|Ringtones|Brazilian"),
                (8077, "Tones|Ringtones|Brazilian|Axe"),
                (8078, "Tones|Ringtones|Brazilian|Baile Funk"),
                (8079, "Tones|Ringtones|Brazilian|Bossa Nova"),
                (8080, "Tones|Ringtones|Brazilian|Choro"),
                (8081, "Tones|Ringtones|Brazilian|Forro"),
                (8082, "Tones|Ringtones|Brazilian|Frevo"),
                (8083, "Tones|Ringtones|Brazilian|MPB"),
                (8084, "Tones|Ringtones|Brazilian|Pagode"),
                (8085, "Tones|Ringtones|Brazilian|Samba"),
                (8086, "Tones|Ringtones|Brazilian|Sertanejo"),
                (8087, "Tones|Ringtones|Children's Music|Lullabies"),
                (8088, "Tones|Ringtones|Children's Music|Sing-Along"),
                (8089, "Tones|Ringtones|Children's Music|Stories"),
                (8090, "Tones|Ringtones|Chinese"),
                (8091, "Tones|Ringtones|Chinese|Chinese Classical"),
                (8092, "Tones|Ringtones|Chinese|Chinese Flute"),
                (8093, "Tones|Ringtones|Chinese|Chinese Opera"),
                (8094, "Tones|Ringtones|Chinese|Chinese Orchestral"),
                (8095, "Tones|Ringtones|Chinese|Chinese Regional Folk"),
                (8096, "Tones|Ringtones|Chinese|Chinese Strings"),
                (8097, "Tones|Ringtones|Chinese|Taiwanese Folk"),
                (8098, "Tones|Ringtones|Chinese|Tibetan Native Music"),
                (8099, "Tones|Ringtones|Christian & Gospel"),
                (8100, "Tones|Ringtones|Christian & Gospel|CCM"),
                (8101, "Tones|Ringtones|Christian & Gospel|Christian Metal"),
                (8102, "Tones|Ringtones|Christian & Gospel|Christian Pop"),
                (8103, "Tones|Ringtones|Christian & Gospel|Christian Rap"),
                (8104, "Tones|Ringtones|Christian & Gospel|Christian Rock"),
                (8105, "Tones|Ringtones|Christian & Gospel|Classic Christian"),
                (8106, "Tones|Ringtones|Christian & Gospel|Contemporary Gospel"),
                (8107, "Tones|Ringtones|Christian & Gospel|Gospel"),
                (8108, "Tones|Ringtones|Christian & Gospel|Praise & Worship"),
                (8109, "Tones|Ringtones|Christian & Gospel|Southern Gospel"),
                (8110, "Tones|Ringtones|Christian & Gospel|Traditional Gospel"),
                (8111, "Tones|Ringtones|Classical|Avant-Garde"),
                (8112, "Tones|Ringtones|Classical|Baroque Era"),
                (8113, "Tones|Ringtones|Classical|Chamber Music"),
                (8114, "Tones|Ringtones|Classical|Chant"),
                (8115, "Tones|Ringtones|Classical|Choral"),
                (8116, "Tones|Ringtones|Classical|Classical Crossover"),
                (8117, "Tones|Ringtones|Classical|Early Music"),
                (8118, "Tones|Ringtones|Classical|High Classical"),
                (8119, "Tones|Ringtones|Classical|Impressionist"),
                (8120, "Tones|Ringtones|Classical|Medieval Era"),
                (8121, "Tones|Ringtones|Classical|Minimalism"),
                (8122, "Tones|Ringtones|Classical|Modern Era"),
                (8123, "Tones|Ringtones|Classical|Orchestral"),
                (8124, "Tones|Ringtones|Classical|Renaissance"),
                (8125, "Tones|Ringtones|Classical|Romantic Era"),
                (8126, "Tones|Ringtones|Classical|Wedding Music"),
                (8127, "Tones|Ringtones|Comedy|Novelty"),
                (8128, "Tones|Ringtones|Comedy|Standup Comedy"),
                (8129, "Tones|Ringtones|Country|Alternative Country"),
                (8130, "Tones|Ringtones|Country|Americana"),
                (8131, "Tones|Ringtones|Country|Bluegrass"),
                (8132, "Tones|Ringtones|Country|Contemporary Bluegrass"),
                (8133, "Tones|Ringtones|Country|Contemporary Country"),
                (8134, "Tones|Ringtones|Country|Country Gospel"),
                (8135, "Tones|Ringtones|Country|Honky Tonk"),
                (8136, "Tones|Ringtones|Country|Outlaw Country"),
                (8137, "Tones|Ringtones|Country|Thai Country"),
                (8138, "Tones|Ringtones|Country|Traditional Bluegrass"),
                (8139, "Tones|Ringtones|Country|Traditional Country"),
                (8140, "Tones|Ringtones|Country|Urban Cowboy"),
                (8141, "Tones|Ringtones|Dance|Breakbeat"),
                (8142, "Tones|Ringtones|Dance|Exercise"),
                (8143, "Tones|Ringtones|Dance|Garage"),
                (8144, "Tones|Ringtones|Dance|Hardcore"),
                (8145, "Tones|Ringtones|Dance|House"),
                (8146, "Tones|Ringtones|Dance|Jungle/Drum'n'bass"),
                (8147, "Tones|Ringtones|Dance|Techno"),
                (8148, "Tones|Ringtones|Dance|Trance"),
                (8149, "Tones|Ringtones|Disney"),
                (8150, "Tones|Ringtones|Easy Listening"),
                (8151, "Tones|Ringtones|Easy Listening|Lounge"),
                (8152, "Tones|Ringtones|Easy Listening|Swing"),
                (8153, "Tones|Ringtones|Electronic|Ambient"),
                (8154, "Tones|Ringtones|Electronic|Downtempo"),
                (8155, "Tones|Ringtones|Electronic|Electronica"),
                (8156, "Tones|Ringtones|Electronic|IDM/Experimental"),
                (8157, "Tones|Ringtones|Electronic|Industrial"),
                (8158, "Tones|Ringtones|Fitness & Workout"),
                (8159, "Tones|Ringtones|Folk"),
                (8160, "Tones|Ringtones|Hip-Hop/Rap|Alternative Rap"),
                (8161, "Tones|Ringtones|Hip-Hop/Rap|Chinese Hip-Hop"),
                (8162, "Tones|Ringtones|Hip-Hop/Rap|Dirty South"),
                (8163, "Tones|Ringtones|Hip-Hop/Rap|East Coast Rap"),
                (8164, "Tones|Ringtones|Hip-Hop/Rap|Gangsta Rap"),
                (8165, "Tones|Ringtones|Hip-Hop/Rap|Hardcore Rap"),
                (8166, "Tones|Ringtones|Hip-Hop/Rap|Hip-Hop"),
                (8167, "Tones|Ringtones|Hip-Hop/Rap|Korean Hip-Hop"),
                (8168, "Tones|Ringtones|Hip-Hop/Rap|Latin Rap"),
                (8169, "Tones|Ringtones|Hip-Hop/Rap|Old School Rap"),
                (8170, "Tones|Ringtones|Hip-Hop/Rap|Rap"),
                (8171, "Tones|Ringtones|Hip-Hop/Rap|Underground Rap"),
                (8172, "Tones|Ringtones|Hip-Hop/Rap|West Coast Rap"),
                (8173, "Tones|Ringtones|Holiday|Chanukah"),
                (8174, "Tones|Ringtones|Holiday|Christmas"),
                (8175, "Tones|Ringtones|Holiday|Christmas: Children's"),
                (8176, "Tones|Ringtones|Holiday|Christmas: Classic"),
                (8177, "Tones|Ringtones|Holiday|Christmas: Classical"),
                (8178, "Tones|Ringtones|Holiday|Christmas: Jazz"),
                (8179, "Tones|Ringtones|Holiday|Christmas: Modern"),
                (8180, "Tones|Ringtones|Holiday|Christmas: Pop"),
                (8181, "Tones|Ringtones|Holiday|Christmas: R&B"),
                (8182, "Tones|Ringtones|Holiday|Christmas: Religious"),
                (8183, "Tones|Ringtones|Holiday|Christmas: Rock"),
                (8184, "Tones|Ringtones|Holiday|Easter"),
                (8185, "Tones|Ringtones|Holiday|Halloween"),
                (8186, "Tones|Ringtones|Holiday|Thanksgiving"),
                (8187, "Tones|Ringtones|Indian"),
                (8188, "Tones|Ringtones|Indian|Bollywood"),
                (8189, "Tones|Ringtones|Indian|Devotional & Spiritual"),
                (8190, "Tones|Ringtones|Indian|Ghazals"),
                (8191, "Tones|Ringtones|Indian|Indian Classical"),
                (8192, "Tones|Ringtones|Indian|Indian Folk"),
                (8193, "Tones|Ringtones|Indian|Indian Pop"),
                (8194, "Tones|Ringtones|Indian|Regional Indian"),
                (8195, "Tones|Ringtones|Indian|Sufi"),
                (8196, "Tones|Ringtones|Indian|Regional Indian|Tamil"),
                (8197, "Tones|Ringtones|Indian|Regional Indian|Telugu"),
                (8198, "Tones|Ringtones|Instrumental"),
                (8199, "Tones|Ringtones|Jazz|Avant-Garde Jazz"),
                (8201, "Tones|Ringtones|Jazz|Big Band"),
                (8202, "Tones|Ringtones|Jazz|Bop"),
                (8203, "Tones|Ringtones|Jazz|Contemporary Jazz"),
                (8204, "Tones|Ringtones|Jazz|Cool Jazz"),
                (8205, "Tones|Ringtones|Jazz|Crossover Jazz"),
                (8206, "Tones|Ringtones|Jazz|Dixieland"),
                (8207, "Tones|Ringtones|Jazz|Fusion"),
                (8208, "Tones|Ringtones|Jazz|Hard Bop"),
                (8209, "Tones|Ringtones|Jazz|Latin Jazz"),
                (8210, "Tones|Ringtones|Jazz|Mainstream Jazz"),
                (8211, "Tones|Ringtones|Jazz|Ragtime"),
                (8212, "Tones|Ringtones|Jazz|Smooth Jazz"),
                (8213, "Tones|Ringtones|Jazz|Trad Jazz"),
                (8214, "Tones|Ringtones|Pop|K-Pop"),
                (8215, "Tones|Ringtones|Karaoke"),
                (8216, "Tones|Ringtones|Korean"),
                (8217, "Tones|Ringtones|Korean|Korean Classical"),
                (8218, "Tones|Ringtones|Korean|Korean Trad Instrumental"),
                (8219, "Tones|Ringtones|Korean|Korean Trad Song"),
                (8220, "Tones|Ringtones|Korean|Korean Trad Theater"),
                (8221, "Tones|Ringtones|Latin|Alternative & Rock in Spanish"),
                (8222, "Tones|Ringtones|Latin|Baladas y Boleros"),
                (8223, "Tones|Ringtones|Latin|Contemporary Latin"),
                (8224, "Tones|Ringtones|Latin|Latin Jazz"),
                (8225, "Tones|Ringtones|Latin|Latin Urban"),
                (8226, "Tones|Ringtones|Latin|Pop in Spanish"),
                (8227, "Tones|Ringtones|Latin|Raices"),
                (8228, "Tones|Ringtones|Latin|Musica Mexicana"),
                (8229, "Tones|Ringtones|Latin|Salsa y Tropical"),
                (8230, "Tones|Ringtones|Marching Bands"),
                (8231, "Tones|Ringtones|New Age|Healing"),
                (8232, "Tones|Ringtones|New Age|Meditation"),
                (8233, "Tones|Ringtones|New Age|Nature"),
                (8234, "Tones|Ringtones|New Age|Relaxation"),
                (8235, "Tones|Ringtones|New Age|Travel"),
                (8236, "Tones|Ringtones|Orchestral"),
                (8237, "Tones|Ringtones|Pop|Adult Contemporary"),
                (8238, "Tones|Ringtones|Pop|Britpop"),
                (8239, "Tones|Ringtones|Pop|C-Pop"),
                (8240, "Tones|Ringtones|Pop|Cantopop/HK-Pop"),
                (8241, "Tones|Ringtones|Pop|Indo Pop"),
                (8242, "Tones|Ringtones|Pop|Korean Folk-Pop"),
                (8243, "Tones|Ringtones|Pop|Malaysian Pop"),
                (8244, "Tones|Ringtones|Pop|Mandopop"),
                (8245, "Tones|Ringtones|Pop|Manilla Sound"),
                (8246, "Tones|Ringtones|Pop|Oldies"),
                (8247, "Tones|Ringtones|Pop|Original Pilipino Music"),
                (8248, "Tones|Ringtones|Pop|Pinoy Pop"),
                (8249, "Tones|Ringtones|Pop|Pop/Rock"),
                (8250, "Tones|Ringtones|Pop|Soft Rock"),
                (8251, "Tones|Ringtones|Pop|Tai-Pop"),
                (8252, "Tones|Ringtones|Pop|Teen Pop"),
                (8253, "Tones|Ringtones|Pop|Thai Pop"),
                (8254, "Tones|Ringtones|R&B/Soul|Contemporary R&B"),
                (8255, "Tones|Ringtones|R&B/Soul|Disco"),
                (8256, "Tones|Ringtones|R&B/Soul|Doo Wop"),
                (8257, "Tones|Ringtones|R&B/Soul|Funk"),
                (8258, "Tones|Ringtones|R&B/Soul|Motown"),
                (8259, "Tones|Ringtones|R&B/Soul|Neo-Soul"),
                (8260, "Tones|Ringtones|R&B/Soul|Soul"),
                (8261, "Tones|Ringtones|Reggae|Modern Dancehall"),
                (8262, "Tones|Ringtones|Reggae|Dub"),
                (8263, "Tones|Ringtones|Reggae|Roots Reggae"),
                (8264, "Tones|Ringtones|Reggae|Ska"),
                (8265, "Tones|Ringtones|Rock|Adult Alternative"),
                (8266, "Tones|Ringtones|Rock|American Trad Rock"),
                (8267, "Tones|Ringtones|Rock|Arena Rock"),
                (8268, "Tones|Ringtones|Rock|Blues-Rock"),
                (8269, "Tones|Ringtones|Rock|British Invasion"),
                (8270, "Tones|Ringtones|Rock|Chinese Rock"),
                (8271, "Tones|Ringtones|Rock|Death Metal/Black Metal"),
                (8272, "Tones|Ringtones|Rock|Glam Rock"),
                (8273, "Tones|Ringtones|Rock|Hair Metal"),
                (8274, "Tones|Ringtones|Rock|Hard Rock"),
                (8275, "Tones|Ringtones|Rock|Metal"),
                (8276, "Tones|Ringtones|Rock|Jam Bands"),
                (8277, "Tones|Ringtones|Rock|Korean Rock"),
                (8278, "Tones|Ringtones|Rock|Prog-Rock/Art Rock"),
                (8279, "Tones|Ringtones|Rock|Psychedelic"),
                (8280, "Tones|Ringtones|Rock|Rock & Roll"),
                (8281, "Tones|Ringtones|Rock|Rockabilly"),
                (8282, "Tones|Ringtones|Rock|Roots Rock"),
                (8283, "Tones|Ringtones|Rock|Singer/Songwriter"),
                (8284, "Tones|Ringtones|Rock|Southern Rock"),
                (8285, "Tones|Ringtones|Rock|Surf"),
                (8286, "Tones|Ringtones|Rock|Tex-Mex"),
                (8287, "Tones|Ringtones|Singer/Songwriter|Alternative Folk"),
                (8288, "Tones|Ringtones|Singer/Songwriter|Contemporary Folk"),
                (8289, "Tones|Ringtones|Singer/Songwriter|Contemporary Singer/Songwriter"),
                (8290, "Tones|Ringtones|Singer/Songwriter|Folk-Rock"),
                (8291, "Tones|Ringtones|Singer/Songwriter|New Acoustic"),
                (8292, "Tones|Ringtones|Singer/Songwriter|Traditional Folk"),
                (8293, "Tones|Ringtones|Soundtrack|Foreign Cinema"),
                (8294, "Tones|Ringtones|Soundtrack|Musicals"),
                (8295, "Tones|Ringtones|Soundtrack|Original Score"),
                (8296, "Tones|Ringtones|Soundtrack|Sound Effects"),
                (8297, "Tones|Ringtones|Soundtrack|Soundtrack"),
                (8298, "Tones|Ringtones|Soundtrack|TV Soundtrack"),
                (8299, "Tones|Ringtones|Vocal|Standards"),
                (8300, "Tones|Ringtones|Vocal|Traditional Pop"),
                (8301, "Tones|Ringtones|Vocal|Trot"),
                (8302, "Tones|Ringtones|Jazz|Vocal Jazz"),
                (8303, "Tones|Ringtones|Vocal|Vocal Pop"),
                (8304, "Tones|Ringtones|African"),
                (8305, "Tones|Ringtones|African|Afrikaans"),
                (8306, "Tones|Ringtones|African|Afro-Beat"),
                (8307, "Tones|Ringtones|African|Afro-Pop"),
                (8308, "Tones|Ringtones|Turkish|Arabesque"),
                (8309, "Tones|Ringtones|World|Asia"),
                (8310, "Tones|Ringtones|World|Australia"),
                (8311, "Tones|Ringtones|World|Cajun"),
                (8312, "Tones|Ringtones|World|Calypso"),
                (8313, "Tones|Ringtones|World|Caribbean"),
                (8314, "Tones|Ringtones|World|Celtic"),
                (8315, "Tones|Ringtones|World|Celtic Folk"),
                (8316, "Tones|Ringtones|World|Contemporary Celtic"),
                (8317, "Tones|Ringtones|World|Dangdut"),
                (8318, "Tones|Ringtones|World|Dini"),
                (8319, "Tones|Ringtones|World|Europe"),
                (8320, "Tones|Ringtones|World|Fado"),
                (8321, "Tones|Ringtones|World|Farsi"),
                (8322, "Tones|Ringtones|World|Flamenco"),
                (8323, "Tones|Ringtones|World|France"),
                (8324, "Tones|Ringtones|Turkish|Halk"),
                (8325, "Tones|Ringtones|World|Hawaii"),
                (8326, "Tones|Ringtones|World|Iberia"),
                (8327, "Tones|Ringtones|World|Indonesian Religious"),
                (8328, "Tones|Ringtones|World|Israeli"),
                (8329, "Tones|Ringtones|World|Japan"),
                (8330, "Tones|Ringtones|World|Klezmer"),
                (8331, "Tones|Ringtones|World|North America"),
                (8332, "Tones|Ringtones|World|Polka"),
                (8333, "Tones|Ringtones|Russian"),
                (8334, "Tones|Ringtones|Russian|Russian Chanson"),
                (8335, "Tones|Ringtones|Turkish|Sanat"),
                (8336, "Tones|Ringtones|World|Soca"),
                (8337, "Tones|Ringtones|World|South Africa"),
                (8338, "Tones|Ringtones|World|South America"),
                (8339, "Tones|Ringtones|World|Tango"),
                (8340, "Tones|Ringtones|World|Traditional Celtic"),
                (8341, "Tones|Ringtones|Turkish"),
                (8342, "Tones|Ringtones|World|Worldbeat"),
                (8343, "Tones|Ringtones|World|Zydeco"),
                (8345, "Tones|Ringtones|Classical|Art Song"),
                (8346, "Tones|Ringtones|Classical|Brass & Woodwinds"),
                (8347, "Tones|Ringtones|Classical|Solo Instrumental"),
                (8348, "Tones|Ringtones|Classical|Contemporary Era"),
                (8349, "Tones|Ringtones|Classical|Oratorio"),
                (8350, "Tones|Ringtones|Classical|Cantata"),
                (8351, "Tones|Ringtones|Classical|Electronic"),
                (8352, "Tones|Ringtones|Classical|Sacred"),
                (8353, "Tones|Ringtones|Classical|Guitar"),
                (8354, "Tones|Ringtones|Classical|Piano"),
                (8355, "Tones|Ringtones|Classical|Violin"),
                (8356, "Tones|Ringtones|Classical|Cello"),
                (8357, "Tones|Ringtones|Classical|Percussion"),
                (8358, "Tones|Ringtones|Electronic|Dubstep"),
                (8359, "Tones|Ringtones|Electronic|Bass"),
                (8360, "Tones|Ringtones|Hip-Hop/Rap|UK Hip Hop"),
                (8361, "Tones|Ringtones|Reggae|Lovers Rock"),
                (8362, "Tones|Ringtones|Alternative|EMO"),
                (8363, "Tones|Ringtones|Alternative|Pop Punk"),
                (8364, "Tones|Ringtones|Alternative|Indie Pop"),
                (8365, "Tones|Ringtones|New Age|Yoga"),
                (8366, "Tones|Ringtones|Pop|Tribute"),
                (8367, "Tones|Ringtones|Pop|Shows"),
                (8368, "Tones|Ringtones|Cuban"),
                (8369, "Tones|Ringtones|Cuban|Mambo"),
                (8370, "Tones|Ringtones|Cuban|Chachacha"),
                (8371, "Tones|Ringtones|Cuban|Guajira"),
                (8372, "Tones|Ringtones|Cuban|Son"),
                (8373, "Tones|Ringtones|Cuban|Bolero"),
                (8374, "Tones|Ringtones|Cuban|Guaracha"),
                (8375, "Tones|Ringtones|Cuban|Timba"),
                (8376, "Tones|Ringtones|Soundtrack|Video Game"),
                (8377, "Tones|Ringtones|Indian|Regional Indian|Punjabi|Punjabi Pop"),
                (8378, "Tones|Ringtones|Indian|Regional Indian|Bengali|Rabindra Sangeet"),
                (8379, "Tones|Ringtones|Indian|Regional Indian|Malayalam"),
                (8380, "Tones|Ringtones|Indian|Regional Indian|Kannada"),
                (8381, "Tones|Ringtones|Indian|Regional Indian|Marathi"),
                (8382, "Tones|Ringtones|Indian|Regional Indian|Gujarati"),
                (8383, "Tones|Ringtones|Indian|Regional Indian|Assamese"),
                (8384, "Tones|Ringtones|Indian|Regional Indian|Bhojpuri"),
                (8385, "Tones|Ringtones|Indian|Regional Indian|Haryanvi"),
                (8386, "Tones|Ringtones|Indian|Regional Indian|Odia"),
                (8387, "Tones|Ringtones|Indian|Regional Indian|Rajasthani"),
                (8388, "Tones|Ringtones|Indian|Regional Indian|Urdu"),
                (8389, "Tones|Ringtones|Indian|Regional Indian|Punjabi"),
                (8390, "Tones|Ringtones|Indian|Regional Indian|Bengali"),
                (8391, "Tones|Ringtones|Indian|Indian Classical|Carnatic Classical"),
                (8392, "Tones|Ringtones|Indian|Indian Classical|Hindustani Classical"),
                (8393, "Tones|Ringtones|African|Afro House"),
                (8394, "Tones|Ringtones|African|Afro Soul"),
                (8395, "Tones|Ringtones|African|Afrobeats"),
                (8396, "Tones|Ringtones|African|Benga"),
                (8397, "Tones|Ringtones|African|Bongo-Flava"),
                (8398, "Tones|Ringtones|African|Coupe-Decale"),
                (8399, "Tones|Ringtones|African|Gqom"),
                (8400, "Tones|Ringtones|African|Highlife"),
                (8401, "Tones|Ringtones|African|Kuduro"),
                (8402, "Tones|Ringtones|African|Kizomba"),
                (8403, "Tones|Ringtones|African|Kwaito"),
                (8404, "Tones|Ringtones|African|Mbalax"),
                (8405, "Tones|Ringtones|African|Ndombolo"),
                (8406, "Tones|Ringtones|African|Shangaan Electro"),
                (8407, "Tones|Ringtones|African|Soukous"),
                (8408, "Tones|Ringtones|African|Taarab"),
                (8409, "Tones|Ringtones|African|Zouglou"),
                (8410, "Tones|Ringtones|Turkish|Ozgun"),
                (8411, "Tones|Ringtones|Turkish|Fantezi"),
                (8412, "Tones|Ringtones|Turkish|Religious"),
                (8413, "Tones|Ringtones|Pop|Turkish Pop"),
                (8414, "Tones|Ringtones|Rock|Turkish Rock"),
                (8415, "Tones|Ringtones|Alternative|Turkish Alternative"),
                (8416, "Tones|Ringtones|Hip-Hop/Rap|Turkish Hip-Hop/Rap"),
                (8417, "Tones|Ringtones|African|Maskandi"),
                (8418, "Tones|Ringtones|Russian|Russian Romance"),
                (8419, "Tones|Ringtones|Russian|Russian Bard"),
                (8420, "Tones|Ringtones|Russian|Russian Pop"),
                (8421, "Tones|Ringtones|Russian|Russian Rock"),
                (8422, "Tones|Ringtones|Russian|Russian Hip-Hop"),
                (8423, "Tones|Ringtones|Arabic|Levant"),
                (8424, "Tones|Ringtones|Arabic|Levant|Dabke"),
                (8425, "Tones|Ringtones|Arabic|Maghreb Rai"),
                (8426, "Tones|Ringtones|Arabic|Khaleeji|Khaleeji Jalsat"),
                (8427, "Tones|Ringtones|Arabic|Khaleeji|Khaleeji Shailat"),
                (8428, "Tones|Ringtones|Tarab"),
                (8429, "Tones|Ringtones|Tarab|Iraqi Tarab"),
                (8430, "Tones|Ringtones|Tarab|Egyptian Tarab"),
                (8431, "Tones|Ringtones|Tarab|Khaleeji Tarab"),
                (8432, "Tones|Ringtones|Pop|Levant Pop"),
                (8433, "Tones|Ringtones|Pop|Iraqi Pop"),
                (8434, "Tones|Ringtones|Pop|Egyptian Pop"),
                (8435, "Tones|Ringtones|Pop|Maghreb Pop"),
                (8436, "Tones|Ringtones|Pop|Khaleeji Pop"),
                (8437, "Tones|Ringtones|Hip-Hop/Rap|Levant Hip-Hop"),
                (8438, "Tones|Ringtones|Hip-Hop/Rap|Egyptian Hip-Hop"),
                (8439, "Tones|Ringtones|Hip-Hop/Rap|Maghreb Hip-Hop"),
                (8440, "Tones|Ringtones|Hip-Hop/Rap|Khaleeji Hip-Hop"),
                (8441, "Tones|Ringtones|Alternative|Indie Levant"),
                (8442, "Tones|Ringtones|Alternative|Indie Egyptian"),
                (8443, "Tones|Ringtones|Alternative|Indie Maghreb"),
                (8444, "Tones|Ringtones|Electronic|Levant Electronic"),
                (8445, "Tones|Ringtones|Electronic|Electro-Cha'abi"),
                (8446, "Tones|Ringtones|Electronic|Maghreb Electronic"),
                (8447, "Tones|Ringtones|Folk|Iraqi Folk"),
                (8448, "Tones|Ringtones|Folk|Khaleeji Folk"),
                (8449, "Tones|Ringtones|Dance|Maghreb Dance"),
                (9002, "Books|Nonfiction"),
                (9003, "Books|Romance"),
                (9004, "Books|Travel & Adventure"),
                (9007, "Books|Arts & Entertainment"),
                (9008, "Books|Biographies & Memoirs"),
                (9009, "Books|Business & Personal Finance"),
                (9010, "Books|Children & Teens"),
                (9012, "Books|Humor"),
                (9015, "Books|History"),
                (9018, "Books|Religion & Spirituality"),
                (9019, "Books|Science & Nature"),
                (9020, "Books|Sci-Fi & Fantasy"),
                (9024, "Books|Lifestyle & Home"),
                (9025, "Books|Self-Development"),
                (9026, "Books|Comics & Graphic Novels"),
                (9027, "Books|Computers & Internet"),
                (9028, "Books|Cookbooks, Food & Wine"),
                (9029, "Books|Professional & Technical"),
                (9030, "Books|Parenting"),
                (9031, "Books|Fiction & Literature"),
                (9032, "Books|Mysteries & Thrillers"),
                (9033, "Books|Reference"),
                (9034, "Books|Politics & Current Events"),
                (9035, "Books|Sports & Outdoors"),
                (10001, "Books|Lifestyle & Home|Antiques & Collectibles"),
                (10002, "Books|Arts & Entertainment|Art & Architecture"),
                (10003, "Books|Religion & Spirituality|Bibles"),
                (10004, "Books|Self-Development|Spirituality"),
                (10005, "Books|Business & Personal Finance|Industries & Professions"),
                (10006, "Books|Business & Personal Finance|Marketing & Sales"),
                (10007, "Books|Business & Personal Finance|Small Business & Entrepreneurship"),
                (10008, "Books|Business & Personal Finance|Personal Finance"),
                (10009, "Books|Business & Personal Finance|Reference"),
                (10010, "Books|Business & Personal Finance|Careers"),
                (10011, "Books|Business & Personal Finance|Economics"),
                (10012, "Books|Business & Personal Finance|Investing"),
                (10013, "Books|Business & Personal Finance|Finance"),
                (10014, "Books|Business & Personal Finance|Management & Leadership"),
                (10015, "Books|Comics & Graphic Novels|Graphic Novels"),
                (10016, "Books|Comics & Graphic Novels|Manga"),
                (10017, "Books|Computers & Internet|Computers"),
                (10018, "Books|Computers & Internet|Databases"),
                (10019, "Books|Computers & Internet|Digital Media"),
                (10020, "Books|Computers & Internet|Internet"),
                (10021, "Books|Computers & Internet|Network"),
                (10022, "Books|Computers & Internet|Operating Systems"),
                (10023, "Books|Computers & Internet|Programming"),
                (10024, "Books|Computers & Internet|Software"),
                (10025, "Books|Computers & Internet|System Administration"),
                (10026, "Books|Cookbooks, Food & Wine|Beverages"),
                (10027, "Books|Cookbooks, Food & Wine|Courses & Dishes"),
                (10028, "Books|Cookbooks, Food & Wine|Special Diet"),
                (10029, "Books|Cookbooks, Food & Wine|Special Occasions"),
                (10030, "Books|Cookbooks, Food & Wine|Methods"),
                (10031, "Books|Cookbooks, Food & Wine|Reference"),
                (10032, "Books|Cookbooks, Food & Wine|Regional & Ethnic"),
                (10033, "Books|Cookbooks, Food & Wine|Specific Ingredients"),
                (10034, "Books|Lifestyle & Home|Crafts & Hobbies"),
                (10035, "Books|Professional & Technical|Design"),
                (10036, "Books|Arts & Entertainment|Theater"),
                (10037, "Books|Professional & Technical|Education"),
                (10038, "Books|Nonfiction|Family & Relationships"),
                (10039, "Books|Fiction & Literature|Action & Adventure"),
                (10040, "Books|Fiction & Literature|African American"),
                (10041, "Books|Fiction & Literature|Religious"),
                (10042, "Books|Fiction & Literature|Classics"),
                (10043, "Books|Fiction & Literature|Erotica"),
                (10044, "Books|Sci-Fi & Fantasy|Fantasy"),
                (10045, "Books|Fiction & Literature|Gay"),
                (10046, "Books|Fiction & Literature|Ghost"),
                (10047, "Books|Fiction & Literature|Historical"),
                (10048, "Books|Fiction & Literature|Horror"),
                (10049, "Books|Fiction & Literature|Literary"),
                (10050, "Books|Mysteries & Thrillers|Hard-Boiled"),
                (10051, "Books|Mysteries & Thrillers|Historical"),
                (10052, "Books|Mysteries & Thrillers|Police Procedural"),
                (10053, "Books|Mysteries & Thrillers|Short Stories"),
                (10054, "Books|Mysteries & Thrillers|British Detectives"),
                (10055, "Books|Mysteries & Thrillers|Women Sleuths"),
                (10056, "Books|Romance|Erotic Romance"),
                (10057, "Books|Romance|Contemporary"),
                (10058, "Books|Romance|Paranormal"),
                (10059, "Books|Romance|Historical"),
                (10060, "Books|Romance|Short Stories"),
                (10061, "Books|Romance|Suspense"),
                (10062, "Books|Romance|Western"),
                (10063, "Books|Sci-Fi & Fantasy|Science Fiction"),
                (10064, "Books|Sci-Fi & Fantasy|Science Fiction & Literature"),
                (10065, "Books|Fiction & Literature|Short Stories"),
                (10066, "Books|Reference|Foreign Languages"),
                (10067, "Books|Arts & Entertainment|Games"),
                (10068, "Books|Lifestyle & Home|Gardening"),
                (10069, "Books|Self-Development|Health & Fitness"),
                (10070, "Books|History|Africa"),
                (10071, "Books|History|Americas"),
                (10072, "Books|History|Ancient"),
                (10073, "Books|History|Asia"),
                (10074, "Books|History|Australia & Oceania"),
                (10075, "Books|History|Europe"),
                (10076, "Books|History|Latin America"),
                (10077, "Books|History|Middle East"),
                (10078, "Books|History|Military"),
                (10079, "Books|History|United States"),
                (10080, "Books|History|World"),
                (10081, "Books|Children & Teens|Children's Fiction"),
                (10082, "Books|Children & Teens|Children's Nonfiction"),
                (10083, "Books|Professional & Technical|Law"),
                (10084, "Books|Fiction & Literature|Literary Criticism"),
                (10085, "Books|Science & Nature|Mathematics"),
                (10086, "Books|Professional & Technical|Medical"),
                (10087, "Books|Arts & Entertainment|Music"),
                (10088, "Books|Science & Nature|Nature"),
                (10089, "Books|Arts & Entertainment|Performing Arts"),
                (10090, "Books|Lifestyle & Home|Pets"),
                (10091, "Books|Nonfiction|Philosophy"),
                (10092, "Books|Arts & Entertainment|Photography"),
                (10093, "Books|Fiction & Literature|Poetry"),
                (10094, "Books|Self-Development|Psychology"),
                (10095, "Books|Reference|Almanacs & Yearbooks"),
                (10096, "Books|Reference|Atlases & Maps"),
                (10097, "Books|Reference|Catalogs & Directories"),
                (10098, "Books|Reference|Consumer Guides"),
                (10099, "Books|Reference|Dictionaries & Thesauruses"),
                (10100, "Books|Reference|Encyclopedias"),
                (10101, "Books|Reference|Etiquette"),
                (10102, "Books|Reference|Quotations"),
                (10103, "Books|Reference|Words & Language"),
                (10104, "Books|Reference|Writing"),
                (10105, "Books|Religion & Spirituality|Bible Studies"),
                (10106, "Books|Religion & Spirituality|Buddhism"),
                (10107, "Books|Religion & Spirituality|Christianity"),
                (10108, "Books|Religion & Spirituality|Hinduism"),
                (10109, "Books|Religion & Spirituality|Islam"),
                (10110, "Books|Religion & Spirituality|Judaism"),
                (10111, "Books|Science & Nature|Astronomy"),
                (10112, "Books|Science & Nature|Chemistry"),
                (10113, "Books|Science & Nature|Earth Sciences"),
                (10114, "Books|Science & Nature|Essays"),
                (10115, "Books|Science & Nature|History"),
                (10116, "Books|Science & Nature|Life Sciences"),
                (10117, "Books|Science & Nature|Physics"),
                (10118, "Books|Science & Nature|Reference"),
                (10119, "Books|Self-Development|Self-Improvement"),
                (10120, "Books|Nonfiction|Social Science"),
                (10121, "Books|Sports & Outdoors|Baseball"),
                (10122, "Books|Sports & Outdoors|Basketball"),
                (10123, "Books|Sports & Outdoors|Coaching"),
                (10124, "Books|Sports & Outdoors|Extreme Sports"),
                (10125, "Books|Sports & Outdoors|Football"),
                (10126, "Books|Sports & Outdoors|Golf"),
                (10127, "Books|Sports & Outdoors|Hockey"),
                (10128, "Books|Sports & Outdoors|Mountaineering"),
                (10129, "Books|Sports & Outdoors|Outdoors"),
                (10130, "Books|Sports & Outdoors|Racket Sports"),
                (10131, "Books|Sports & Outdoors|Reference"),
                (10132, "Books|Sports & Outdoors|Soccer"),
                (10133, "Books|Sports & Outdoors|Training"),
                (10134, "Books|Sports & Outdoors|Water Sports"),
                (10135, "Books|Sports & Outdoors|Winter Sports"),
                (10136, "Books|Reference|Study Aids"),
                (10137, "Books|Professional & Technical|Engineering"),
                (10138, "Books|Nonfiction|Transportation"),
                (10139, "Books|Travel & Adventure|Africa"),
                (10140, "Books|Travel & Adventure|Asia"),
                (10141, "Books|Travel & Adventure|Specialty Travel"),
                (10142, "Books|Travel & Adventure|Canada"),
                (10143, "Books|Travel & Adventure|Caribbean"),
                (10144, "Books|Travel & Adventure|Latin America"),
                (10145, "Books|Travel & Adventure|Essays & Memoirs"),
                (10146, "Books|Travel & Adventure|Europe"),
                (10147, "Books|Travel & Adventure|Middle East"),
                (10148, "Books|Travel & Adventure|United States"),
                (10149, "Books|Nonfiction|True Crime"),
                (11001, "Books|Sci-Fi & Fantasy|Fantasy|Contemporary"),
                (11002, "Books|Sci-Fi & Fantasy|Fantasy|Epic"),
                (11003, "Books|Sci-Fi & Fantasy|Fantasy|Historical"),
                (11004, "Books|Sci-Fi & Fantasy|Fantasy|Paranormal"),
                (11005, "Books|Sci-Fi & Fantasy|Fantasy|Short Stories"),
                (11006, "Books|Sci-Fi & Fantasy|Science Fiction & Literature|Adventure"),
                (11007, "Books|Sci-Fi & Fantasy|Science Fiction & Literature|High Tech"),
                (11008, "Books|Sci-Fi & Fantasy|Science Fiction & Literature|Short Stories"),
                (11009, "Books|Professional & Technical|Education|Language Arts & Disciplines"),
                (11010, "Books|Communications & Media"),
                (11011, "Books|Communications & Media|Broadcasting"),
                (11012, "Books|Communications & Media|Digital Media"),
                (11013, "Books|Communications & Media|Journalism"),
                (11014, "Books|Communications & Media|Photojournalism"),
                (11015, "Books|Communications & Media|Print"),
                (11016, "Books|Communications & Media|Speech"),
                (11017, "Books|Communications & Media|Writing"),
                (11018, "Books|Arts & Entertainment|Art & Architecture|Urban Planning"),
                (11019, "Books|Arts & Entertainment|Dance"),
                (11020, "Books|Arts & Entertainment|Fashion"),
                (11021, "Books|Arts & Entertainment|Film"),
                (11022, "Books|Arts & Entertainment|Interior Design"),
                (11023, "Books|Arts & Entertainment|Media Arts"),
                (11024, "Books|Arts & Entertainment|Radio"),
                (11025, "Books|Arts & Entertainment|TV"),
                (11026, "Books|Arts & Entertainment|Visual Arts"),
                (11027, "Books|Biographies & Memoirs|Arts & Entertainment"),
                (11028, "Books|Biographies & Memoirs|Business"),
                (11029, "Books|Biographies & Memoirs|Culinary"),
                (11030, "Books|Biographies & Memoirs|Gay & Lesbian"),
                (11031, "Books|Biographies & Memoirs|Historical"),
                (11032, "Books|Biographies & Memoirs|Literary"),
                (11033, "Books|Biographies & Memoirs|Media & Journalism"),
                (11034, "Books|Biographies & Memoirs|Military"),
                (11035, "Books|Biographies & Memoirs|Politics"),
                (11036, "Books|Biographies & Memoirs|Religious"),
                (11037, "Books|Biographies & Memoirs|Science & Technology"),
                (11038, "Books|Biographies & Memoirs|Sports"),
                (11039, "Books|Biographies & Memoirs|Women"),
                (11040, "Books|Romance|New Adult"),
                (11042, "Books|Romance|Romantic Comedy"),
                (11043, "Books|Romance|Gay & Lesbian"),
                (11044, "Books|Fiction & Literature|Essays"),
                (11045, "Books|Fiction & Literature|Anthologies"),
                (11046, "Books|Fiction & Literature|Comparative Literature"),
                (11047, "Books|Fiction & Literature|Drama"),
                (11049, "Books|Fiction & Literature|Fairy Tales, Myths & Fables"),
                (11050, "Books|Fiction & Literature|Family"),
                (11051, "Books|Comics & Graphic Novels|Manga|School Drama"),
                (11052, "Books|Comics & Graphic Novels|Manga|Human Drama"),
                (11053, "Books|Comics & Graphic Novels|Manga|Family Drama"),
                (11054, "Books|Sports & Outdoors|Boxing"),
                (11055, "Books|Sports & Outdoors|Cricket"),
                (11056, "Books|Sports & Outdoors|Cycling"),
                (11057, "Books|Sports & Outdoors|Equestrian"),
                (11058, "Books|Sports & Outdoors|Martial Arts & Self Defense"),
                (11059, "Books|Sports & Outdoors|Motor Sports"),
                (11060, "Books|Sports & Outdoors|Rugby"),
                (11061, "Books|Sports & Outdoors|Running"),
                (11062, "Books|Self-Development|Diet & Nutrition"),
                (11063, "Books|Science & Nature|Agriculture"),
                (11064, "Books|Science & Nature|Atmosphere"),
                (11065, "Books|Science & Nature|Biology"),
                (11066, "Books|Science & Nature|Ecology"),
                (11067, "Books|Science & Nature|Environment"),
                (11068, "Books|Science & Nature|Geography"),
                (11069, "Books|Science & Nature|Geology"),
                (11070, "Books|Nonfiction|Social Science|Anthropology"),
                (11071, "Books|Nonfiction|Social Science|Archaeology"),
                (11072, "Books|Nonfiction|Social Science|Civics"),
                (11073, "Books|Nonfiction|Social Science|Government"),
                (11074, "Books|Nonfiction|Social Science|Social Studies"),
                (11075, "Books|Nonfiction|Social Science|Social Welfare"),
                (11076, "Books|Nonfiction|Social Science|Society"),
                (11077, "Books|Nonfiction|Philosophy|Aesthetics"),
                (11078, "Books|Nonfiction|Philosophy|Epistemology"),
                (11079, "Books|Nonfiction|Philosophy|Ethics"),
                (11080, "Books|Nonfiction|Philosophy|Language"),
                (11081, "Books|Nonfiction|Philosophy|Logic"),
                (11082, "Books|Nonfiction|Philosophy|Metaphysics"),
                (11083, "Books|Nonfiction|Philosophy|Political"),
                (11084, "Books|Nonfiction|Philosophy|Religion"),
                (11085, "Books|Reference|Manuals"),
                (11086, "Books|Kids"),
                (11087, "Books|Kids|Animals"),
                (11088, "Books|Kids|Basic Concepts"),
                (11089, "Books|Kids|Basic Concepts|Alphabet"),
                (11090, "Books|Kids|Basic Concepts|Body"),
                (11091, "Books|Kids|Basic Concepts|Colors"),
                (11092, "Books|Kids|Basic Concepts|Counting & Numbers"),
                (11093, "Books|Kids|Basic Concepts|Date & Time"),
                (11094, "Books|Kids|Basic Concepts|General"),
                (11095, "Books|Kids|Basic Concepts|Money"),
                (11096, "Books|Kids|Basic Concepts|Opposites"),
                (11097, "Books|Kids|Basic Concepts|Seasons"),
                (11098, "Books|Kids|Basic Concepts|Senses & Sensation"),
                (11099, "Books|Kids|Basic Concepts|Size & Shape"),
                (11100, "Books|Kids|Basic Concepts|Sounds"),
                (11101, "Books|Kids|Basic Concepts|Words"),
                (11102, "Books|Kids|Biography"),
                (11103, "Books|Kids|Careers & Occupations"),
                (11104, "Books|Kids|Computers & Technology"),
                (11105, "Books|Kids|Cooking & Food"),
                (11106, "Books|Kids|Arts & Entertainment"),
                (11107, "Books|Kids|Arts & Entertainment|Art"),
                (11108, "Books|Kids|Arts & Entertainment|Crafts"),
                (11109, "Books|Kids|Arts & Entertainment|Music"),
                (11110, "Books|Kids|Arts & Entertainment|Performing Arts"),
                (11111, "Books|Kids|Family"),
                (11112, "Books|Kids|Fiction"),
                (11113, "Books|Kids|Fiction|Action & Adventure"),
                (11114, "Books|Kids|Fiction|Animals"),
                (11115, "Books|Kids|Fiction|Classics"),
                (11116, "Books|Kids|Fiction|Comics & Graphic Novels"),
                (11117, "Books|Kids|Fiction|Culture, Places & People"),
                (11118, "Books|Kids|Fiction|Family & Relationships"),
                (11119, "Books|Kids|Fiction|Fantasy"),
                (11120, "Books|Kids|Fiction|Fairy Tales, Myths & Fables"),
                (11121, "Books|Kids|Fiction|Favorite Characters"),
                (11122, "Books|Kids|Fiction|Historical"),
                (11123, "Books|Kids|Fiction|Holidays & Celebrations"),
                (11124, "Books|Kids|Fiction|Monsters & Ghosts"),
                (11125, "Books|Kids|Fiction|Mysteries"),
                (11126, "Books|Kids|Fiction|Nature"),
                (11127, "Books|Kids|Fiction|Religion"),
                (11128, "Books|Kids|Fiction|Sci-Fi"),
                (11129, "Books|Kids|Fiction|Social Issues"),
                (11130, "Books|Kids|Fiction|Sports & Recreation"),
                (11131, "Books|Kids|Fiction|Transportation"),
                (11132, "Books|Kids|Games & Activities"),
                (11133, "Books|Kids|General Nonfiction"),
                (11134, "Books|Kids|Health"),
                (11135, "Books|Kids|History"),
                (11136, "Books|Kids|Holidays & Celebrations"),
                (11137, "Books|Kids|Holidays & Celebrations|Birthdays"),
                (11138, "Books|Kids|Holidays & Celebrations|Christmas & Advent"),
                (11139, "Books|Kids|Holidays & Celebrations|Easter & Lent"),
                (11140, "Books|Kids|Holidays & Celebrations|General"),
                (11141, "Books|Kids|Holidays & Celebrations|Halloween"),
                (11142, "Books|Kids|Holidays & Celebrations|Hanukkah"),
                (11143, "Books|Kids|Holidays & Celebrations|Other"),
                (11144, "Books|Kids|Holidays & Celebrations|Passover"),
                (11145, "Books|Kids|Holidays & Celebrations|Patriotic Holidays"),
                (11146, "Books|Kids|Holidays & Celebrations|Ramadan"),
                (11147, "Books|Kids|Holidays & Celebrations|Thanksgiving"),
                (11148, "Books|Kids|Holidays & Celebrations|Valentine's Day"),
                (11149, "Books|Kids|Humor"),
                (11150, "Books|Kids|Humor|Jokes & Riddles"),
                (11151, "Books|Kids|Poetry"),
                (11152, "Books|Kids|Learning to Read"),
                (11153, "Books|Kids|Learning to Read|Chapter Books"),
                (11154, "Books|Kids|Learning to Read|Early Readers"),
                (11155, "Books|Kids|Learning to Read|Intermediate Readers"),
                (11156, "Books|Kids|Nursery Rhymes"),
                (11157, "Books|Kids|Government"),
                (11158, "Books|Kids|Reference"),
                (11159, "Books|Kids|Religion"),
                (11160, "Books|Kids|Science & Nature"),
                (11161, "Books|Kids|Social Issues"),
                (11162, "Books|Kids|Social Studies"),
                (11163, "Books|Kids|Sports & Recreation"),
                (11164, "Books|Kids|Transportation"),
                (11165, "Books|Young Adult"),
                (11166, "Books|Young Adult|Animals"),
                (11167, "Books|Young Adult|Biography"),
                (11168, "Books|Young Adult|Careers & Occupations"),
                (11169, "Books|Young Adult|Computers & Technology"),
                (11170, "Books|Young Adult|Cooking & Food"),
                (11171, "Books|Young Adult|Arts & Entertainment"),
                (11172, "Books|Young Adult|Arts & Entertainment|Art"),
                (11173, "Books|Young Adult|Arts & Entertainment|Crafts"),
                (11174, "Books|Young Adult|Arts & Entertainment|Music"),
                (11175, "Books|Young Adult|Arts & Entertainment|Performing Arts"),
                (11176, "Books|Young Adult|Family"),
                (11177, "Books|Young Adult|Fiction"),
                (11178, "Books|Young Adult|Fiction|Action & Adventure"),
                (11179, "Books|Young Adult|Fiction|Animals"),
                (11180, "Books|Young Adult|Fiction|Classics"),
                (11181, "Books|Young Adult|Fiction|Comics & Graphic Novels"),
                (11182, "Books|Young Adult|Fiction|Culture, Places & People"),
                (11183, "Books|Young Adult|Fiction|Dystopian"),
                (11184, "Books|Young Adult|Fiction|Family & Relationships"),
                (11185, "Books|Young Adult|Fiction|Fantasy"),
                (11186, "Books|Young Adult|Fiction|Fairy Tales, Myths & Fables"),
                (11187, "Books|Young Adult|Fiction|Favorite Characters"),
                (11188, "Books|Young Adult|Fiction|Historical"),
                (11189, "Books|Young Adult|Fiction|Holidays & Celebrations"),
                (11190, "Books|Young Adult|Fiction|Horror, Monsters & Ghosts"),
                (11191, "Books|Young Adult|Fiction|Crime & Mystery"),
                (11192, "Books|Young Adult|Fiction|Nature"),
                (11193, "Books|Young Adult|Fiction|Religion"),
                (11194, "Books|Young Adult|Fiction|Romance"),
                (11195, "Books|Young Adult|Fiction|Sci-Fi"),
                (11196, "Books|Young Adult|Fiction|Coming of Age"),
                (11197, "Books|Young Adult|Fiction|Sports & Recreation"),
                (11198, "Books|Young Adult|Fiction|Transportation"),
                (11199, "Books|Young Adult|Games & Activities"),
                (11200, "Books|Young Adult|General Nonfiction"),
                (11201, "Books|Young Adult|Health"),
                (11202, "Books|Young Adult|History"),
                (11203, "Books|Young Adult|Holidays & Celebrations"),
                (11204, "Books|Young Adult|Holidays & Celebrations|Birthdays"),
                (11205, "Books|Young Adult|Holidays & Celebrations|Christmas & Advent"),
                (11206, "Books|Young Adult|Holidays & Celebrations|Easter & Lent"),
                (11207, "Books|Young Adult|Holidays & Celebrations|General"),
                (11208, "Books|Young Adult|Holidays & Celebrations|Halloween"),
                (11209, "Books|Young Adult|Holidays & Celebrations|Hanukkah"),
                (11210, "Books|Young Adult|Holidays & Celebrations|Other"),
                (11211, "Books|Young Adult|Holidays & Celebrations|Passover"),
                (11212, "Books|Young Adult|Holidays & Celebrations|Patriotic Holidays"),
                (11213, "Books|Young Adult|Holidays & Celebrations|Ramadan"),
                (11214, "Books|Young Adult|Holidays & Celebrations|Thanksgiving"),
                (11215, "Books|Young Adult|Holidays & Celebrations|Valentine's Day"),
                (11216, "Books|Young Adult|Humor"),
                (11217, "Books|Young Adult|Humor|Jokes & Riddles"),
                (11218, "Books|Young Adult|Poetry"),
                (11219, "Books|Young Adult|Politics & Government"),
                (11220, "Books|Young Adult|Reference"),
                (11221, "Books|Young Adult|Religion"),
                (11222, "Books|Young Adult|Science & Nature"),
                (11223, "Books|Young Adult|Coming of Age"),
                (11224, "Books|Young Adult|Social Studies"),
                (11225, "Books|Young Adult|Sports & Recreation"),
                (11226, "Books|Young Adult|Transportation"),
                (11227, "Books|Communications & Media"),
                (11228, "Books|Military & Warfare"),
                (11229, "Books|Romance|Inspirational"),
                (11231, "Books|Romance|Holiday"),
                (11232, "Books|Romance|Wholesome"),
                (11233, "Books|Romance|Military"),
                (11234, "Books|Arts & Entertainment|Art History"),
                (11236, "Books|Arts & Entertainment|Design"),
                (11243, "Books|Business & Personal Finance|Accounting"),
                (11244, "Books|Business & Personal Finance|Hospitality"),
                (11245, "Books|Business & Personal Finance|Real Estate"),
                (11246, "Books|Humor|Jokes & Riddles"),
                (11247, "Books|Religion & Spirituality|Comparative Religion"),
                (11255, "Books|Cookbooks, Food & Wine|Culinary Arts"),
                (11259, "Books|Mysteries & Thrillers|Cozy"),
                (11260, "Books|Politics & Current Events|Current Events"),
                (11261, "Books|Politics & Current Events|Foreign Policy & International Relations"),
                (11262, "Books|Politics & Current Events|Local Government"),
                (11263, "Books|Politics & Current Events|National Government"),
                (11264, "Books|Politics & Current Events|Political Science"),
                (11265, "Books|Politics & Current Events|Public Administration"),
                (11266, "Books|Politics & Current Events|World Affairs"),
                (11273, "Books|Nonfiction|Family & Relationships|Family & Childcare"),
                (11274, "Books|Nonfiction|Family & Relationships|Love & Romance"),
                (11275, "Books|Sci-Fi & Fantasy|Fantasy|Urban"),
                (11276, "Books|Reference|Foreign Languages|Arabic"),
                (11277, "Books|Reference|Foreign Languages|Bilingual Editions"),
                (11278, "Books|Reference|Foreign Languages|African Languages"),
                (11279, "Books|Reference|Foreign Languages|Ancient Languages"),
                (11280, "Books|Reference|Foreign Languages|Chinese"),
                (11281, "Books|Reference|Foreign Languages|English"),
                (11282, "Books|Reference|Foreign Languages|French"),
                (11283, "Books|Reference|Foreign Languages|German"),
                (11284, "Books|Reference|Foreign Languages|Hebrew"),
                (11285, "Books|Reference|Foreign Languages|Hindi"),
                (11286, "Books|Reference|Foreign Languages|Italian"),
                (11287, "Books|Reference|Foreign Languages|Japanese"),
                (11288, "Books|Reference|Foreign Languages|Korean"),
                (11289, "Books|Reference|Foreign Languages|Linguistics"),
                (11290, "Books|Reference|Foreign Languages|Other Languages"),
                (11291, "Books|Reference|Foreign Languages|Portuguese"),
                (11292, "Books|Reference|Foreign Languages|Russian"),
                (11293, "Books|Reference|Foreign Languages|Spanish"),
                (11294, "Books|Reference|Foreign Languages|Speech Pathology"),
                (11295, "Books|Science & Nature|Mathematics|Advanced Mathematics"),
                (11296, "Books|Science & Nature|Mathematics|Algebra"),
                (11297, "Books|Science & Nature|Mathematics|Arithmetic"),
                (11298, "Books|Science & Nature|Mathematics|Calculus"),
                (11299, "Books|Science & Nature|Mathematics|Geometry"),
                (11300, "Books|Science & Nature|Mathematics|Statistics"),
                (11301, "Books|Professional & Technical|Medical|Veterinary"),
                (11302, "Books|Professional & Technical|Medical|Neuroscience"),
                (11303, "Books|Professional & Technical|Medical|Immunology"),
                (11304, "Books|Professional & Technical|Medical|Nursing"),
                (11305, "Books|Professional & Technical|Medical|Pharmacology & Toxicology"),
                (11306, "Books|Professional & Technical|Medical|Anatomy & Physiology"),
                (11307, "Books|Professional & Technical|Medical|Dentistry"),
                (11308, "Books|Professional & Technical|Medical|Emergency Medicine"),
                (11309, "Books|Professional & Technical|Medical|Genetics"),
                (11310, "Books|Professional & Technical|Medical|Psychiatry"),
                (11311, "Books|Professional & Technical|Medical|Radiology"),
                (11312, "Books|Professional & Technical|Medical|Alternative Medicine"),
                (11317, "Books|Nonfiction|Philosophy|Political Philosophy"),
                (11319, "Books|Nonfiction|Philosophy|Philosophy of Language"),
                (11320, "Books|Nonfiction|Philosophy|Philosophy of Religion"),
                (11327, "Books|Nonfiction|Social Science|Sociology"),
                (11329, "Books|Professional & Technical|Engineering|Aeronautics"),
                (11330, "Books|Professional & Technical|Engineering|Chemical & Petroleum Engineering"),
                (11331, "Books|Professional & Technical|Engineering|Civil Engineering"),
                (11332, "Books|Professional & Technical|Engineering|Computer Science"),
                (11333, "Books|Professional & Technical|Engineering|Electrical Engineering"),
                (11334, "Books|Professional & Technical|Engineering|Environmental Engineering"),
                (11335, "Books|Professional & Technical|Engineering|Mechanical Engineering"),
                (11336, "Books|Professional & Technical|Engineering|Power Resources"),
                (11337, "Books|Comics & Graphic Novels|Manga|Boys"),
                (11338, "Books|Comics & Graphic Novels|Manga|Men"),
                (11339, "Books|Comics & Graphic Novels|Manga|Girls"),
                (11340, "Books|Comics & Graphic Novels|Manga|Women"),
                (11341, "Books|Comics & Graphic Novels|Manga|Other"),
                (11342, "Books|Comics & Graphic Novels|Manga|Yaoi"),
                (11343, "Books|Comics & Graphic Novels|Manga|Comic Essays"),
                (12001, "Mac App Store|Business"),
                (12002, "Mac App Store|Developer Tools"),
                (12003, "Mac App Store|Education"),
                (12004, "Mac App Store|Entertainment"),
                (12005, "Mac App Store|Finance"),
                (12006, "Mac App Store|Games"),
                (12007, "Mac App Store|Health & Fitness"),
                (12008, "Mac App Store|Lifestyle"),
                (12010, "Mac App Store|Medical"),
                (12011, "Mac App Store|Music"),
                (12012, "Mac App Store|News"),
                (12013, "Mac App Store|Photography"),
                (12014, "Mac App Store|Productivity"),
                (12015, "Mac App Store|Reference"),
                (12016, "Mac App Store|Social Networking"),
                (12017, "Mac App Store|Sports"),
                (12018, "Mac App Store|Travel"),
                (12019, "Mac App Store|Utilities"),
                (12020, "Mac App Store|Video"),
                (12021, "Mac App Store|Weather"),
                (12022, "Mac App Store|Graphics & Design"),
                (12201, "Mac App Store|Games|Action"),
                (12202, "Mac App Store|Games|Adventure"),
                (12203, "Mac App Store|Games|Casual"),
                (12204, "Mac App Store|Games|Board"),
                (12205, "Mac App Store|Games|Card"),
                (12206, "Mac App Store|Games|Casino"),
                (12207, "Mac App Store|Games|Dice"),
                (12208, "Mac App Store|Games|Educational"),
                (12209, "Mac App Store|Games|Family"),
                (12210, "Mac App Store|Games|Kids"),
                (12211, "Mac App Store|Games|Music"),
                (12212, "Mac App Store|Games|Puzzle"),
                (12213, "Mac App Store|Games|Racing"),
                (12214, "Mac App Store|Games|Role Playing"),
                (12215, "Mac App Store|Games|Simulation"),
                (12216, "Mac App Store|Games|Sports"),
                (12217, "Mac App Store|Games|Strategy"),
                (12218, "Mac App Store|Games|Trivia"),
                (12219, "Mac App Store|Games|Word"),
                (13001, "App Store|Magazines & Newspapers|News & Politics"),
                (13002, "App Store|Magazines & Newspapers|Fashion & Style"),
                (13003, "App Store|Magazines & Newspapers|Home & Garden"),
                (13004, "App Store|Magazines & Newspapers|Outdoors & Nature"),
                (13005, "App Store|Magazines & Newspapers|Sports & Leisure"),
                (13006, "App Store|Magazines & Newspapers|Automotive"),
                (13007, "App Store|Magazines & Newspapers|Arts & Photography"),
                (13008, "App Store|Magazines & Newspapers|Brides & Weddings"),
                (13009, "App Store|Magazines & Newspapers|Business & Investing"),
                (13010, "App Store|Magazines & Newspapers|Children's Magazines"),
                (13011, "App Store|Magazines & Newspapers|Computers & Internet"),
                (13012, "App Store|Magazines & Newspapers|Cooking, Food & Drink"),
                (13013, "App Store|Magazines & Newspapers|Crafts & Hobbies"),
                (13014, "App Store|Magazines & Newspapers|Electronics & Audio"),
                (13015, "App Store|Magazines & Newspapers|Entertainment"),
                (13017, "App Store|Magazines & Newspapers|Health, Mind & Body"),
                (13018, "App Store|Magazines & Newspapers|History"),
                (13019, "App Store|Magazines & Newspapers|Literary Magazines & Journals"),
                (13020, "App Store|Magazines & Newspapers|Men's Interest"),
                (13021, "App Store|Magazines & Newspapers|Movies & Music"),
                (13023, "App Store|Magazines & Newspapers|Parenting & Family"),
                (13024, "App Store|Magazines & Newspapers|Pets"),
                (13025, "App Store|Magazines & Newspapers|Professional & Trade"),
                (13026, "App Store|Magazines & Newspapers|Regional News"),
                (13027, "App Store|Magazines & Newspapers|Science"),
                (13028, "App Store|Magazines & Newspapers|Teens"),
                (13029, "App Store|Magazines & Newspapers|Travel & Regional"),
                (13030, "App Store|Magazines & Newspapers|Women's Interest"),
                (15000, "Textbooks|Arts & Entertainment"),
                (15001, "Textbooks|Arts & Entertainment|Art & Architecture"),
                (15002, "Textbooks|Arts & Entertainment|Art & Architecture|Urban Planning"),
                (15003, "Textbooks|Arts & Entertainment|Art History"),
                (15004, "Textbooks|Arts & Entertainment|Dance"),
                (15005, "Textbooks|Arts & Entertainment|Design"),
                (15006, "Textbooks|Arts & Entertainment|Fashion"),
                (15007, "Textbooks|Arts & Entertainment|Film"),
                (15008, "Textbooks|Arts & Entertainment|Games"),
                (15009, "Textbooks|Arts & Entertainment|Interior Design"),
                (15010, "Textbooks|Arts & Entertainment|Media Arts"),
                (15011, "Textbooks|Arts & Entertainment|Music"),
                (15012, "Textbooks|Arts & Entertainment|Performing Arts"),
                (15013, "Textbooks|Arts & Entertainment|Photography"),
                (15014, "Textbooks|Arts & Entertainment|Theater"),
                (15015, "Textbooks|Arts & Entertainment|TV"),
                (15016, "Textbooks|Arts & Entertainment|Visual Arts"),
                (15017, "Textbooks|Biographies & Memoirs"),
                (15018, "Textbooks|Business & Personal Finance"),
                (15019, "Textbooks|Business & Personal Finance|Accounting"),
                (15020, "Textbooks|Business & Personal Finance|Careers"),
                (15021, "Textbooks|Business & Personal Finance|Economics"),
                (15022, "Textbooks|Business & Personal Finance|Finance"),
                (15023, "Textbooks|Business & Personal Finance|Hospitality"),
                (15024, "Textbooks|Business & Personal Finance|Industries & Professions"),
                (15025, "Textbooks|Business & Personal Finance|Investing"),
                (15026, "Textbooks|Business & Personal Finance|Management & Leadership"),
                (15027, "Textbooks|Business & Personal Finance|Marketing & Sales"),
                (15028, "Textbooks|Business & Personal Finance|Personal Finance"),
                (15029, "Textbooks|Business & Personal Finance|Real Estate"),
                (15030, "Textbooks|Business & Personal Finance|Reference"),
                (15031, "Textbooks|Business & Personal Finance|Small Business & Entrepreneurship"),
                (15032, "Textbooks|Children & Teens"),
                (15033, "Textbooks|Children & Teens|Fiction"),
                (15034, "Textbooks|Children & Teens|Nonfiction"),
                (15035, "Textbooks|Comics & Graphic Novels"),
                (15036, "Textbooks|Comics & Graphic Novels|Graphic Novels"),
                (15037, "Textbooks|Comics & Graphic Novels|Manga"),
                (15038, "Textbooks|Communications & Media"),
                (15039, "Textbooks|Communications & Media|Broadcasting"),
                (15040, "Textbooks|Communications & Media|Digital Media"),
                (15041, "Textbooks|Communications & Media|Journalism"),
                (15042, "Textbooks|Communications & Media|Photojournalism"),
                (15043, "Textbooks|Communications & Media|Print"),
                (15044, "Textbooks|Communications & Media|Speech"),
                (15045, "Textbooks|Communications & Media|Writing"),
                (15046, "Textbooks|Computers & Internet"),
                (15047, "Textbooks|Computers & Internet|Computers"),
                (15048, "Textbooks|Computers & Internet|Databases"),
                (15049, "Textbooks|Computers & Internet|Digital Media"),
                (15050, "Textbooks|Computers & Internet|Internet"),
                (15051, "Textbooks|Computers & Internet|Network"),
                (15052, "Textbooks|Computers & Internet|Operating Systems"),
                (15053, "Textbooks|Computers & Internet|Programming"),
                (15054, "Textbooks|Computers & Internet|Software"),
                (15055, "Textbooks|Computers & Internet|System Administration"),
                (15056, "Textbooks|Cookbooks, Food & Wine"),
                (15057, "Textbooks|Cookbooks, Food & Wine|Beverages"),
                (15058, "Textbooks|Cookbooks, Food & Wine|Courses & Dishes"),
                (15059, "Textbooks|Cookbooks, Food & Wine|Culinary Arts"),
                (15060, "Textbooks|Cookbooks, Food & Wine|Methods"),
                (15061, "Textbooks|Cookbooks, Food & Wine|Reference"),
                (15062, "Textbooks|Cookbooks, Food & Wine|Regional & Ethnic"),
                (15063, "Textbooks|Cookbooks, Food & Wine|Special Diet"),
                (15064, "Textbooks|Cookbooks, Food & Wine|Special Occasions"),
                (15065, "Textbooks|Cookbooks, Food & Wine|Specific Ingredients"),
                (15066, "Textbooks|Engineering"),
                (15067, "Textbooks|Engineering|Aeronautics"),
                (15068, "Textbooks|Engineering|Chemical & Petroleum Engineering"),
                (15069, "Textbooks|Engineering|Civil Engineering"),
                (15070, "Textbooks|Engineering|Computer Science"),
                (15071, "Textbooks|Engineering|Electrical Engineering"),
                (15072, "Textbooks|Engineering|Environmental Engineering"),
                (15073, "Textbooks|Engineering|Mechanical Engineering"),
                (15074, "Textbooks|Engineering|Power Resources"),
                (15075, "Textbooks|Fiction & Literature"),
                (15076, "Textbooks|Fiction & Literature|Latino"),
                (15077, "Textbooks|Fiction & Literature|Action & Adventure"),
                (15078, "Textbooks|Fiction & Literature|African American"),
                (15079, "Textbooks|Fiction & Literature|Anthologies"),
                (15080, "Textbooks|Fiction & Literature|Classics"),
                (15081, "Textbooks|Fiction & Literature|Comparative Literature"),
                (15082, "Textbooks|Fiction & Literature|Erotica"),
                (15083, "Textbooks|Fiction & Literature|Gay"),
                (15084, "Textbooks|Fiction & Literature|Ghost"),
                (15085, "Textbooks|Fiction & Literature|Historical"),
                (15086, "Textbooks|Fiction & Literature|Horror"),
                (15087, "Textbooks|Fiction & Literature|Literary"),
                (15088, "Textbooks|Fiction & Literature|Literary Criticism"),
                (15089, "Textbooks|Fiction & Literature|Poetry"),
                (15090, "Textbooks|Fiction & Literature|Religious"),
                (15091, "Textbooks|Fiction & Literature|Short Stories"),
                (15092, "Textbooks|Health, Mind & Body"),
                (15093, "Textbooks|Health, Mind & Body|Fitness"),
                (15094, "Textbooks|Health, Mind & Body|Self-Improvement"),
                (15095, "Textbooks|History"),
                (15096, "Textbooks|History|Africa"),
                (15097, "Textbooks|History|Americas"),
                (15098, "Textbooks|History|Americas|Canada"),
                (15099, "Textbooks|History|Americas|Latin America"),
                (15100, "Textbooks|History|Americas|United States"),
                (15101, "Textbooks|History|Ancient"),
                (15102, "Textbooks|History|Asia"),
                (15103, "Textbooks|History|Australia & Oceania"),
                (15104, "Textbooks|History|Europe"),
                (15105, "Textbooks|History|Middle East"),
                (15106, "Textbooks|History|Military"),
                (15107, "Textbooks|History|World"),
                (15108, "Textbooks|Humor"),
                (15109, "Textbooks|Language Studies"),
                (15110, "Textbooks|Language Studies|African Languages"),
                (15111, "Textbooks|Language Studies|Ancient Languages"),
                (15112, "Textbooks|Language Studies|Arabic"),
                (15113, "Textbooks|Language Studies|Bilingual Editions"),
                (15114, "Textbooks|Language Studies|Chinese"),
                (15115, "Textbooks|Language Studies|English"),
                (15116, "Textbooks|Language Studies|French"),
                (15117, "Textbooks|Language Studies|German"),
                (15118, "Textbooks|Language Studies|Hebrew"),
                (15119, "Textbooks|Language Studies|Hindi"),
                (15120, "Textbooks|Language Studies|Indigenous Languages"),
                (15121, "Textbooks|Language Studies|Italian"),
                (15122, "Textbooks|Language Studies|Japanese"),
                (15123, "Textbooks|Language Studies|Korean"),
                (15124, "Textbooks|Language Studies|Linguistics"),
                (15125, "Textbooks|Language Studies|Other Language"),
                (15126, "Textbooks|Language Studies|Portuguese"),
                (15127, "Textbooks|Language Studies|Russian"),
                (15128, "Textbooks|Language Studies|Spanish"),
                (15129, "Textbooks|Language Studies|Speech Pathology"),
                (15130, "Textbooks|Lifestyle & Home"),
                (15131, "Textbooks|Lifestyle & Home|Antiques & Collectibles"),
                (15132, "Textbooks|Lifestyle & Home|Crafts & Hobbies"),
                (15133, "Textbooks|Lifestyle & Home|Gardening"),
                (15134, "Textbooks|Lifestyle & Home|Pets"),
                (15135, "Textbooks|Mathematics"),
                (15136, "Textbooks|Mathematics|Advanced Mathematics"),
                (15137, "Textbooks|Mathematics|Algebra"),
                (15138, "Textbooks|Mathematics|Arithmetic"),
                (15139, "Textbooks|Mathematics|Calculus"),
                (15140, "Textbooks|Mathematics|Geometry"),
                (15141, "Textbooks|Mathematics|Statistics"),
                (15142, "Textbooks|Medicine"),
                (15143, "Textbooks|Medicine|Anatomy & Physiology"),
                (15144, "Textbooks|Medicine|Dentistry"),
                (15145, "Textbooks|Medicine|Emergency Medicine"),
                (15146, "Textbooks|Medicine|Genetics"),
                (15147, "Textbooks|Medicine|Immunology"),
                (15148, "Textbooks|Medicine|Neuroscience"),
                (15149, "Textbooks|Medicine|Nursing"),
                (15150, "Textbooks|Medicine|Pharmacology & Toxicology"),
                (15151, "Textbooks|Medicine|Psychiatry"),
                (15152, "Textbooks|Medicine|Psychology"),
                (15153, "Textbooks|Medicine|Radiology"),
                (15154, "Textbooks|Medicine|Veterinary"),
                (15155, "Textbooks|Mysteries & Thrillers"),
                (15156, "Textbooks|Mysteries & Thrillers|British Detectives"),
                (15157, "Textbooks|Mysteries & Thrillers|Hard-Boiled"),
                (15158, "Textbooks|Mysteries & Thrillers|Historical"),
                (15159, "Textbooks|Mysteries & Thrillers|Police Procedural"),
                (15160, "Textbooks|Mysteries & Thrillers|Short Stories"),
                (15161, "Textbooks|Mysteries & Thrillers|Women Sleuths"),
                (15162, "Textbooks|Nonfiction"),
                (15163, "Textbooks|Nonfiction|Family & Relationships"),
                (15164, "Textbooks|Nonfiction|Transportation"),
                (15165, "Textbooks|Nonfiction|True Crime"),
                (15166, "Textbooks|Parenting"),
                (15167, "Textbooks|Philosophy"),
                (15168, "Textbooks|Philosophy|Aesthetics"),
                (15169, "Textbooks|Philosophy|Epistemology"),
                (15170, "Textbooks|Philosophy|Ethics"),
                (15171, "Textbooks|Philosophy|Philosophy of Language"),
                (15172, "Textbooks|Philosophy|Logic"),
                (15173, "Textbooks|Philosophy|Metaphysics"),
                (15174, "Textbooks|Philosophy|Political Philosophy"),
                (15175, "Textbooks|Philosophy|Philosophy of Religion"),
                (15176, "Textbooks|Politics & Current Events"),
                (15177, "Textbooks|Politics & Current Events|Current Events"),
                (15178, "Textbooks|Politics & Current Events|Foreign Policy & International Relations"),
                (15179, "Textbooks|Politics & Current Events|Local Governments"),
                (15180, "Textbooks|Politics & Current Events|National Governments"),
                (15181, "Textbooks|Politics & Current Events|Political Science"),
                (15182, "Textbooks|Politics & Current Events|Public Administration"),
                (15183, "Textbooks|Politics & Current Events|World Affairs"),
                (15184, "Textbooks|Professional & Technical"),
                (15185, "Textbooks|Professional & Technical|Design"),
                (15186, "Textbooks|Professional & Technical|Language Arts & Disciplines"),
                (15187, "Textbooks|Professional & Technical|Engineering"),
                (15188, "Textbooks|Professional & Technical|Law"),
                (15189, "Textbooks|Professional & Technical|Medical"),
                (15190, "Textbooks|Reference"),
                (15191, "Textbooks|Reference|Almanacs & Yearbooks"),
                (15192, "Textbooks|Reference|Atlases & Maps"),
                (15193, "Textbooks|Reference|Catalogs & Directories"),
                (15194, "Textbooks|Reference|Consumer Guides"),
                (15195, "Textbooks|Reference|Dictionaries & Thesauruses"),
                (15196, "Textbooks|Reference|Encyclopedias"),
                (15197, "Textbooks|Reference|Etiquette"),
                (15198, "Textbooks|Reference|Quotations"),
                (15199, "Textbooks|Reference|Study Aids"),
                (15200, "Textbooks|Reference|Words & Language"),
                (15201, "Textbooks|Reference|Writing"),
                (15202, "Textbooks|Religion & Spirituality"),
                (15203, "Textbooks|Religion & Spirituality|Bible Studies"),
                (15204, "Textbooks|Religion & Spirituality|Bibles"),
                (15205, "Textbooks|Religion & Spirituality|Buddhism"),
                (15206, "Textbooks|Religion & Spirituality|Christianity"),
                (15207, "Textbooks|Religion & Spirituality|Comparative Religion"),
                (15208, "Textbooks|Religion & Spirituality|Hinduism"),
                (15209, "Textbooks|Religion & Spirituality|Islam"),
                (15210, "Textbooks|Religion & Spirituality|Judaism"),
                (15211, "Textbooks|Religion & Spirituality|Spirituality"),
                (15212, "Textbooks|Romance"),
                (15213, "Textbooks|Romance|Contemporary"),
                (15214, "Textbooks|Romance|Erotic Romance"),
                (15215, "Textbooks|Romance|Paranormal"),
                (15216, "Textbooks|Romance|Historical"),
                (15217, "Textbooks|Romance|Short Stories"),
                (15218, "Textbooks|Romance|Suspense"),
                (15219, "Textbooks|Romance|Western"),
                (15220, "Textbooks|Sci-Fi & Fantasy"),
                (15221, "Textbooks|Sci-Fi & Fantasy|Fantasy"),
                (15222, "Textbooks|Sci-Fi & Fantasy|Fantasy|Contemporary"),
                (15223, "Textbooks|Sci-Fi & Fantasy|Fantasy|Epic"),
                (15224, "Textbooks|Sci-Fi & Fantasy|Fantasy|Historical"),
                (15225, "Textbooks|Sci-Fi & Fantasy|Fantasy|Paranormal"),
                (15226, "Textbooks|Sci-Fi & Fantasy|Fantasy|Short Stories"),
                (15227, "Textbooks|Sci-Fi & Fantasy|Science Fiction"),
                (15228, "Textbooks|Sci-Fi & Fantasy|Science Fiction & Literature"),
                (15229, "Textbooks|Sci-Fi & Fantasy|Science Fiction & Literature|Adventure"),
                (15230, "Textbooks|Sci-Fi & Fantasy|Science Fiction & Literature|High Tech"),
                (15231, "Textbooks|Sci-Fi & Fantasy|Science Fiction & Literature|Short Stories"),
                (15232, "Textbooks|Science & Nature"),
                (15233, "Textbooks|Science & Nature|Agriculture"),
                (15234, "Textbooks|Science & Nature|Astronomy"),
                (15235, "Textbooks|Science & Nature|Atmosphere"),
                (15236, "Textbooks|Science & Nature|Biology"),
                (15237, "Textbooks|Science & Nature|Chemistry"),
                (15238, "Textbooks|Science & Nature|Earth Sciences"),
                (15239, "Textbooks|Science & Nature|Ecology"),
                (15240, "Textbooks|Science & Nature|Environment"),
                (15241, "Textbooks|Science & Nature|Essays"),
                (15242, "Textbooks|Science & Nature|Geography"),
                (15243, "Textbooks|Science & Nature|Geology"),
                (15244, "Textbooks|Science & Nature|History"),
                (15245, "Textbooks|Science & Nature|Life Sciences"),
                (15246, "Textbooks|Science & Nature|Nature"),
                (15247, "Textbooks|Science & Nature|Physics"),
                (15248, "Textbooks|Science & Nature|Reference"),
                (15249, "Textbooks|Social Science"),
                (15250, "Textbooks|Social Science|Anthropology"),
                (15251, "Textbooks|Social Science|Archaeology"),
                (15252, "Textbooks|Social Science|Civics"),
                (15253, "Textbooks|Social Science|Government"),
                (15254, "Textbooks|Social Science|Social Studies"),
                (15255, "Textbooks|Social Science|Social Welfare"),
                (15256, "Textbooks|Social Science|Society"),
                (15257, "Textbooks|Social Science|Society|African Studies"),
                (15258, "Textbooks|Social Science|Society|American Studies"),
                (15259, "Textbooks|Social Science|Society|Asia Pacific Studies"),
                (15260, "Textbooks|Social Science|Society|Cross-Cultural Studies"),
                (15261, "Textbooks|Social Science|Society|European Studies"),
                (15262, "Textbooks|Social Science|Society|Immigration & Emigration"),
                (15263, "Textbooks|Social Science|Society|Indigenous Studies"),
                (15264, "Textbooks|Social Science|Society|Latin & Caribbean Studies"),
                (15265, "Textbooks|Social Science|Society|Middle Eastern Studies"),
                (15266, "Textbooks|Social Science|Society|Race & Ethnicity Studies"),
                (15267, "Textbooks|Social Science|Society|Sexuality Studies"),
                (15268, "Textbooks|Social Science|Society|Women's Studies"),
                (15269, "Textbooks|Social Science|Sociology"),
                (15270, "Textbooks|Sports & Outdoors"),
                (15271, "Textbooks|Sports & Outdoors|Baseball"),
                (15272, "Textbooks|Sports & Outdoors|Basketball"),
                (15273, "Textbooks|Sports & Outdoors|Coaching"),
                (15274, "Textbooks|Sports & Outdoors|Equestrian"),
                (15275, "Textbooks|Sports & Outdoors|Extreme Sports"),
                (15276, "Textbooks|Sports & Outdoors|Football"),
                (15277, "Textbooks|Sports & Outdoors|Golf"),
                (15278, "Textbooks|Sports & Outdoors|Hockey"),
                (15279, "Textbooks|Sports & Outdoors|Motor Sports"),
                (15280, "Textbooks|Sports & Outdoors|Mountaineering"),
                (15281, "Textbooks|Sports & Outdoors|Outdoors"),
                (15282, "Textbooks|Sports & Outdoors|Racket Sports"),
                (15283, "Textbooks|Sports & Outdoors|Reference"),
                (15284, "Textbooks|Sports & Outdoors|Soccer"),
                (15285, "Textbooks|Sports & Outdoors|Training"),
                (15286, "Textbooks|Sports & Outdoors|Water Sports"),
                (15287, "Textbooks|Sports & Outdoors|Winter Sports"),
                (15288, "Textbooks|Teaching & Learning"),
                (15289, "Textbooks|Teaching & Learning|Adult Education"),
                (15290, "Textbooks|Teaching & Learning|Curriculum & Teaching"),
                (15291, "Textbooks|Teaching & Learning|Educational Leadership"),
                (15292, "Textbooks|Teaching & Learning|Educational Technology"),
                (15293, "Textbooks|Teaching & Learning|Family & Childcare"),
                (15294, "Textbooks|Teaching & Learning|Information & Library Science"),
                (15295, "Textbooks|Teaching & Learning|Learning Resources"),
                (15296, "Textbooks|Teaching & Learning|Psychology & Research"),
                (15297, "Textbooks|Teaching & Learning|Special Education"),
                (15298, "Textbooks|Travel & Adventure"),
                (15299, "Textbooks|Travel & Adventure|Africa"),
                (15300, "Textbooks|Travel & Adventure|Americas"),
                (15301, "Textbooks|Travel & Adventure|Americas|Canada"),
                (15302, "Textbooks|Travel & Adventure|Americas|Latin America"),
                (15303, "Textbooks|Travel & Adventure|Americas|United States"),
                (15304, "Textbooks|Travel & Adventure|Asia"),
                (15305, "Textbooks|Travel & Adventure|Caribbean"),
                (15306, "Textbooks|Travel & Adventure|Essays & Memoirs"),
                (15307, "Textbooks|Travel & Adventure|Europe"),
                (15308, "Textbooks|Travel & Adventure|Middle East"),
                (15309, "Textbooks|Travel & Adventure|Oceania"),
                (15310, "Textbooks|Travel & Adventure|Specialty Travel"),
                (15311, "Textbooks|Comics & Graphic Novels|Comics"),
                (15312, "Textbooks|Reference|Manuals"),
                (16001, "App Store|Stickers|Emoji & Expressions"),
                (16003, "App Store|Stickers|Animals & Nature"),
                (16005, "App Store|Stickers|Art"),
                (16006, "App Store|Stickers|Celebrations"),
                (16007, "App Store|Stickers|Celebrities"),
                (16008, "App Store|Stickers|Comics & Cartoons"),
                (16009, "App Store|Stickers|Eating & Drinking"),
                (16010, "App Store|Stickers|Gaming"),
                (16014, "App Store|Stickers|Movies & TV"),
                (16015, "App Store|Stickers|Music"),
                (16017, "App Store|Stickers|People"),
                (16019, "App Store|Stickers|Places & Objects"),
                (16021, "App Store|Stickers|Sports & Activities"),
                (16025, "App Store|Stickers|Kids & Family"),
                (16026, "App Store|Stickers|Fashion"),
                (100000, "Music|Christian & Gospel"),
                (100001, "Music|Classical|Art Song"),
                (100002, "Music|Classical|Brass & Woodwinds"),
                (100003, "Music|Classical|Solo Instrumental"),
                (100004, "Music|Classical|Contemporary Era"),
                (100005, "Music|Classical|Oratorio"),
                (100006, "Music|Classical|Cantata"),
                (100007, "Music|Classical|Electronic"),
                (100008, "Music|Classical|Sacred"),
                (100009, "Music|Classical|Guitar"),
                (100010, "Music|Classical|Piano"),
                (100011, "Music|Classical|Violin"),
                (100012, "Music|Classical|Cello"),
                (100013, "Music|Classical|Percussion"),
                (100014, "Music|Electronic|Dubstep"),
                (100015, "Music|Electronic|Bass"),
                (100016, "Music|Hip-Hop/Rap|UK Hip-Hop"),
                (100017, "Music|Reggae|Lovers Rock"),
                (100018, "Music|Alternative|EMO"),
                (100019, "Music|Alternative|Pop Punk"),
                (100020, "Music|Alternative|Indie Pop"),
                (100021, "Music|New Age|Yoga"),
                (100022, "Music|Pop|Tribute"),
                (100023, "Music|Pop|Shows"),
                (100024, "Music|Cuban"),
                (100025, "Music|Cuban|Mambo"),
                (100026, "Music|Cuban|Chachacha"),
                (100027, "Music|Cuban|Guajira"),
                (100028, "Music|Cuban|Son"),
                (100029, "Music|Cuban|Bolero"),
                (100030, "Music|Cuban|Guaracha"),
                (100031, "Music|Cuban|Timba"),
                (100032, "Music|Soundtrack|Video Game"),
                (100033, "Music|Indian|Regional Indian|Punjabi|Punjabi Pop"),
                (100034, "Music|Indian|Regional Indian|Bengali|Rabindra Sangeet"),
                (100035, "Music|Indian|Regional Indian|Malayalam"),
                (100036, "Music|Indian|Regional Indian|Kannada"),
                (100037, "Music|Indian|Regional Indian|Marathi"),
                (100038, "Music|Indian|Regional Indian|Gujarati"),
                (100039, "Music|Indian|Regional Indian|Assamese"),
                (100040, "Music|Indian|Regional Indian|Bhojpuri"),
                (100041, "Music|Indian|Regional Indian|Haryanvi"),
                (100042, "Music|Indian|Regional Indian|Odia"),
                (100043, "Music|Indian|Regional Indian|Rajasthani"),
                (100044, "Music|Indian|Regional Indian|Urdu"),
                (100045, "Music|Indian|Regional Indian|Punjabi"),
                (100046, "Music|Indian|Regional Indian|Bengali"),
                (100047, "Music|Indian|Indian Classical|Carnatic Classical"),
                (100048, "Music|Indian|Indian Classical|Hindustani Classical"),
                (100049, "Music|African|Afro House"),
                (100050, "Music|African|Afro Soul"),
                (100051, "Music|African|Afrobeats"),
                (100052, "Music|African|Benga"),
                (100053, "Music|African|Bongo-Flava"),
                (100054, "Music|African|Coupe-Decale"),
                (100055, "Music|African|Gqom"),
                (100056, "Music|African|Highlife"),
                (100057, "Music|African|Kuduro"),
                (100058, "Music|African|Kizomba"),
                (100059, "Music|African|Kwaito"),
                (100060, "Music|African|Mbalax"),
                (100061, "Music|African|Ndombolo"),
                (100062, "Music|African|Shangaan Electro"),
                (100063, "Music|African|Soukous"),
                (100064, "Music|African|Taarab"),
                (100065, "Music|African|Zouglou"),
                (100066, "Music|Turkish|Ozgun"),
                (100067, "Music|Turkish|Fantezi"),
                (100068, "Music|Turkish|Religious"),
                (100069, "Music|Pop|Turkish Pop"),
                (100070, "Music|Rock|Turkish Rock"),
                (100071, "Music|Alternative|Turkish Alternative"),
                (100072, "Music|Hip-Hop/Rap|Turkish Hip-Hop/Rap"),
                (100073, "Music|African|Maskandi"),
                (100074, "Music|Russian|Russian Romance"),
                (100075, "Music|Russian|Russian Bard"),
                (100076, "Music|Russian|Russian Pop"),
                (100077, "Music|Russian|Russian Rock"),
                (100078, "Music|Russian|Russian Hip-Hop"),
                (100079, "Music|Arabic|Levant"),
                (100080, "Music|Arabic|Levant|Dabke"),
                (100081, "Music|Arabic|Maghreb Rai"),
                (100082, "Music|Arabic|Khaleeji|Khaleeji Jalsat"),
                (100083, "Music|Arabic|Khaleeji|Khaleeji Shailat"),
                (100084, "Music|Tarab"),
                (100085, "Music|Tarab|Iraqi Tarab"),
                (100086, "Music|Tarab|Egyptian Tarab"),
                (100087, "Music|Tarab|Khaleeji Tarab"),
                (100088, "Music|Pop|Levant Pop"),
                (100089, "Music|Pop|Iraqi Pop"),
                (100090, "Music|Pop|Egyptian Pop"),
                (100091, "Music|Pop|Maghreb Pop"),
                (100092, "Music|Pop|Khaleeji Pop"),
                (100093, "Music|Hip-Hop/Rap|Levant Hip-Hop"),
                (100094, "Music|Hip-Hop/Rap|Egyptian Hip-Hop"),
                (100095, "Music|Hip-Hop/Rap|Maghreb Hip-Hop"),
                (100096, "Music|Hip-Hop/Rap|Khaleeji Hip-Hop"),
                (100097, "Music|Alternative|Indie Levant"),
                (100098, "Music|Alternative|Indie Egyptian"),
                (100099, "Music|Alternative|Indie Maghreb"),
                (100100, "Music|Electronic|Levant Electronic"),
                (100101, "Music|Electronic|Electro-Cha'abi"),
                (100102, "Music|Electronic|Maghreb Electronic"),
                (100103, "Music|Folk|Iraqi Folk"),
                (100104, "Music|Folk|Khaleeji Folk"),
                (100105, "Music|Dance|Maghreb Dance"),
                (40000000, "iTunes U"),
                (40000001, "iTunes U|Business & Economics"),
                (40000002, "iTunes U|Business & Economics|Economics"),
                (40000003, "iTunes U|Business & Economics|Finance"),
                (40000004, "iTunes U|Business & Economics|Hospitality"),
                (40000005, "iTunes U|Business & Economics|Management"),
                (40000006, "iTunes U|Business & Economics|Marketing"),
                (40000007, "iTunes U|Business & Economics|Personal Finance"),
                (40000008, "iTunes U|Business & Economics|Real Estate"),
                (40000009, "iTunes U|Engineering"),
                (40000010, "iTunes U|Engineering|Chemical & Petroleum Engineering"),
                (40000011, "iTunes U|Engineering|Civil Engineering"),
                (40000012, "iTunes U|Engineering|Computer Science"),
                (40000013, "iTunes U|Engineering|Electrical Engineering"),
                (40000014, "iTunes U|Engineering|Environmental Engineering"),
                (40000015, "iTunes U|Engineering|Mechanical Engineering"),
                (40000016, "iTunes U|Music, Art, & Design"),
                (40000017, "iTunes U|Music, Art, & Design|Architecture"),
                (40000019, "iTunes U|Music, Art, & Design|Art History"),
                (40000020, "iTunes U|Music, Art, & Design|Dance"),
                (40000021, "iTunes U|Music, Art, & Design|Film"),
                (40000022, "iTunes U|Music, Art, & Design|Design"),
                (40000023, "iTunes U|Music, Art, & Design|Interior Design"),
                (40000024, "iTunes U|Music, Art, & Design|Music"),
                (40000025, "iTunes U|Music, Art, & Design|Theater"),
                (40000026, "iTunes U|Health & Medicine"),
                (40000027, "iTunes U|Health & Medicine|Anatomy & Physiology"),
                (40000028, "iTunes U|Health & Medicine|Behavioral Science"),
                (40000029, "iTunes U|Health & Medicine|Dentistry"),
                (40000030, "iTunes U|Health & Medicine|Diet & Nutrition"),
                (40000031, "iTunes U|Health & Medicine|Emergency Medicine"),
                (40000032, "iTunes U|Health & Medicine|Genetics"),
                (40000033, "iTunes U|Health & Medicine|Gerontology"),
                (40000034, "iTunes U|Health & Medicine|Health & Exercise Science"),
                (40000035, "iTunes U|Health & Medicine|Immunology"),
                (40000036, "iTunes U|Health & Medicine|Neuroscience"),
                (40000037, "iTunes U|Health & Medicine|Pharmacology & Toxicology"),
                (40000038, "iTunes U|Health & Medicine|Psychiatry"),
                (40000039, "iTunes U|Health & Medicine|Global Health"),
                (40000040, "iTunes U|Health & Medicine|Radiology"),
                (40000041, "iTunes U|History"),
                (40000042, "iTunes U|History|Ancient History"),
                (40000043, "iTunes U|History|Medieval History"),
                (40000044, "iTunes U|History|Military History"),
                (40000045, "iTunes U|History|Modern History"),
                (40000046, "iTunes U|History|African History"),
                (40000047, "iTunes U|History|Asia-Pacific History"),
                (40000048, "iTunes U|History|European History"),
                (40000049, "iTunes U|History|Middle Eastern History"),
                (40000050, "iTunes U|History|North American History"),
                (40000051, "iTunes U|History|South American History"),
                (40000053, "iTunes U|Communications & Journalism"),
                (40000054, "iTunes U|Philosophy"),
                (40000055, "iTunes U|Religion & Spirituality"),
                (40000056, "iTunes U|Languages"),
                (40000057, "iTunes U|Languages|African Languages"),
                (40000058, "iTunes U|Languages|Ancient Languages"),
                (40000061, "iTunes U|Languages|English"),
                (40000063, "iTunes U|Languages|French"),
                (40000064, "iTunes U|Languages|German"),
                (40000065, "iTunes U|Languages|Italian"),
                (40000066, "iTunes U|Languages|Linguistics"),
                (40000068, "iTunes U|Languages|Spanish"),
                (40000069, "iTunes U|Languages|Speech Pathology"),
                (40000070, "iTunes U|Writing & Literature"),
                (40000071, "iTunes U|Writing & Literature|Anthologies"),
                (40000072, "iTunes U|Writing & Literature|Biography"),
                (40000073, "iTunes U|Writing & Literature|Classics"),
                (40000074, "iTunes U|Writing & Literature|Literary Criticism"),
                (40000075, "iTunes U|Writing & Literature|Fiction"),
                (40000076, "iTunes U|Writing & Literature|Poetry"),
                (40000077, "iTunes U|Mathematics"),
                (40000078, "iTunes U|Mathematics|Advanced Mathematics"),
                (40000079, "iTunes U|Mathematics|Algebra"),
                (40000080, "iTunes U|Mathematics|Arithmetic"),
                (40000081, "iTunes U|Mathematics|Calculus"),
                (40000082, "iTunes U|Mathematics|Geometry"),
                (40000083, "iTunes U|Mathematics|Statistics"),
                (40000084, "iTunes U|Science"),
                (40000085, "iTunes U|Science|Agricultural"),
                (40000086, "iTunes U|Science|Astronomy"),
                (40000087, "iTunes U|Science|Atmosphere"),
                (40000088, "iTunes U|Science|Biology"),
                (40000089, "iTunes U|Science|Chemistry"),
                (40000090, "iTunes U|Science|Ecology"),
                (40000091, "iTunes U|Science|Geography"),
                (40000092, "iTunes U|Science|Geology"),
                (40000093, "iTunes U|Science|Physics"),
                (40000094, "iTunes U|Social Science"),
                (40000095, "iTunes U|Law & Politics|Law"),
                (40000096, "iTunes U|Law & Politics|Political Science"),
                (40000097, "iTunes U|Law & Politics|Public Administration"),
                (40000098, "iTunes U|Social Science|Psychology"),
                (40000099, "iTunes U|Social Science|Social Welfare"),
                (40000100, "iTunes U|Social Science|Sociology"),
                (40000101, "iTunes U|Society"),
                (40000103, "iTunes U|Society|Asia Pacific Studies"),
                (40000104, "iTunes U|Society|European Studies"),
                (40000105, "iTunes U|Society|Indigenous Studies"),
                (40000106, "iTunes U|Society|Latin & Caribbean Studies"),
                (40000107, "iTunes U|Society|Middle Eastern Studies"),
                (40000108, "iTunes U|Society|Women's Studies"),
                (40000109, "iTunes U|Teaching & Learning"),
                (40000110, "iTunes U|Teaching & Learning|Curriculum & Teaching"),
                (40000111, "iTunes U|Teaching & Learning|Educational Leadership"),
                (40000112, "iTunes U|Teaching & Learning|Family & Childcare"),
                (40000113, "iTunes U|Teaching & Learning|Learning Resources"),
                (40000114, "iTunes U|Teaching & Learning|Psychology & Research"),
                (40000115, "iTunes U|Teaching & Learning|Special Education"),
                (40000116, "iTunes U|Music, Art, & Design|Culinary Arts"),
                (40000117, "iTunes U|Music, Art, & Design|Fashion"),
                (40000118, "iTunes U|Music, Art, & Design|Media Arts"),
                (40000119, "iTunes U|Music, Art, & Design|Photography"),
                (40000120, "iTunes U|Music, Art, & Design|Visual Art"),
                (40000121, "iTunes U|Business & Economics|Entrepreneurship"),
                (40000122, "iTunes U|Communications & Journalism|Broadcasting"),
                (40000123, "iTunes U|Communications & Journalism|Digital Media"),
                (40000124, "iTunes U|Communications & Journalism|Journalism"),
                (40000125, "iTunes U|Communications & Journalism|Photojournalism"),
                (40000126, "iTunes U|Communications & Journalism|Print"),
                (40000127, "iTunes U|Communications & Journalism|Speech"),
                (40000128, "iTunes U|Communications & Journalism|Writing"),
                (40000129, "iTunes U|Health & Medicine|Nursing"),
                (40000130, "iTunes U|Languages|Arabic"),
                (40000131, "iTunes U|Languages|Chinese"),
                (40000132, "iTunes U|Languages|Hebrew"),
                (40000133, "iTunes U|Languages|Hindi"),
                (40000134, "iTunes U|Languages|Indigenous Languages"),
                (40000135, "iTunes U|Languages|Japanese"),
                (40000136, "iTunes U|Languages|Korean"),
                (40000137, "iTunes U|Languages|Other Languages"),
                (40000138, "iTunes U|Languages|Portuguese"),
                (40000139, "iTunes U|Languages|Russian"),
                (40000140, "iTunes U|Law & Politics"),
                (40000141, "iTunes U|Law & Politics|Foreign Policy & International Relations"),
                (40000142, "iTunes U|Law & Politics|Local Governments"),
                (40000143, "iTunes U|Law & Politics|National Governments"),
                (40000144, "iTunes U|Law & Politics|World Affairs"),
                (40000145, "iTunes U|Writing & Literature|Comparative Literature"),
                (40000146, "iTunes U|Philosophy|Aesthetics"),
                (40000147, "iTunes U|Philosophy|Epistemology"),
                (40000148, "iTunes U|Philosophy|Ethics"),
                (40000149, "iTunes U|Philosophy|Metaphysics"),
                (40000150, "iTunes U|Philosophy|Political Philosophy"),
                (40000151, "iTunes U|Philosophy|Logic"),
                (40000152, "iTunes U|Philosophy|Philosophy of Language"),
                (40000153, "iTunes U|Philosophy|Philosophy of Religion"),
                (40000154, "iTunes U|Social Science|Archaeology"),
                (40000155, "iTunes U|Social Science|Anthropology"),
                (40000156, "iTunes U|Religion & Spirituality|Buddhism"),
                (40000157, "iTunes U|Religion & Spirituality|Christianity"),
                (40000158, "iTunes U|Religion & Spirituality|Comparative Religion"),
                (40000159, "iTunes U|Religion & Spirituality|Hinduism"),
                (40000160, "iTunes U|Religion & Spirituality|Islam"),
                (40000161, "iTunes U|Religion & Spirituality|Judaism"),
                (40000162, "iTunes U|Religion & Spirituality|Other Religions"),
                (40000163, "iTunes U|Religion & Spirituality|Spirituality"),
                (40000164, "iTunes U|Science|Environment"),
                (40000165, "iTunes U|Society|African Studies"),
                (40000166, "iTunes U|Society|American Studies"),
                (40000167, "iTunes U|Society|Cross-cultural Studies"),
                (40000168, "iTunes U|Society|Immigration & Emigration"),
                (40000169, "iTunes U|Society|Race & Ethnicity Studies"),
                (40000170, "iTunes U|Society|Sexuality Studies"),
                (40000171, "iTunes U|Teaching & Learning|Educational Technology"),
                (40000172, "iTunes U|Teaching & Learning|Information/Library Science"),
                (40000173, "iTunes U|Languages|Dutch"),
                (40000174, "iTunes U|Languages|Luxembourgish"),
                (40000175, "iTunes U|Languages|Swedish"),
                (40000176, "iTunes U|Languages|Norwegian"),
                (40000177, "iTunes U|Languages|Finnish"),
                (40000178, "iTunes U|Languages|Danish"),
                (40000179, "iTunes U|Languages|Polish"),
                (40000180, "iTunes U|Languages|Turkish"),
                (40000181, "iTunes U|Languages|Flemish"),
                (50000024, "Audiobooks"),
                (50000040, "Audiobooks|Fiction"),
                (50000041, "Audiobooks|Arts & Entertainment"),
                (50000042, "Audiobooks|Biographies & Memoirs"),
                (50000043, "Audiobooks|Business & Personal Finance"),
                (50000044, "Audiobooks|Kids & Young Adults"),
                (50000045, "Audiobooks|Classics"),
                (50000046, "Audiobooks|Comedy"),
                (50000047, "Audiobooks|Drama & Poetry"),
                (50000048, "Audiobooks|Speakers & Storytellers"),
                (50000049, "Audiobooks|History"),
                (50000050, "Audiobooks|Languages"),
                (50000051, "Audiobooks|Mysteries & Thrillers"),
                (50000052, "Audiobooks|Nonfiction"),
                (50000053, "Audiobooks|Religion & Spirituality"),
                (50000054, "Audiobooks|Science & Nature"),
                (50000055, "Audiobooks|Sci Fi & Fantasy"),
                (50000056, "Audiobooks|Self-Development"),
                (50000057, "Audiobooks|Sports & Outdoors"),
                (50000058, "Audiobooks|Technology"),
                (50000059, "Audiobooks|Travel & Adventure"),
                (50000061, "Music|Spoken Word"),
                (50000063, "Music|Disney"),
                (50000064, "Music|French Pop"),
                (50000066, "Music|German Pop"),
                (50000068, "Music|German Folk"),
                (50000069, "Audiobooks|Romance"),
                (50000070, "Audiobooks|Audiobooks Latino"),
                (50000071, "Books|Comics & Graphic Novels|Manga|Action"),
                (50000072, "Books|Comics & Graphic Novels|Manga|Comedy"),
                (50000073, "Books|Comics & Graphic Novels|Manga|Erotica"),
                (50000074, "Books|Comics & Graphic Novels|Manga|Fantasy"),
                (50000075, "Books|Comics & Graphic Novels|Manga|Four Cell Manga"),
                (50000076, "Books|Comics & Graphic Novels|Manga|Gay & Lesbian"),
                (50000077, "Books|Comics & Graphic Novels|Manga|Hard-Boiled"),
                (50000078, "Books|Comics & Graphic Novels|Manga|Heroes"),
                (50000079, "Books|Comics & Graphic Novels|Manga|Historical Fiction"),
                (50000080, "Books|Comics & Graphic Novels|Manga|Mecha"),
                (50000081, "Books|Comics & Graphic Novels|Manga|Mystery"),
                (50000082, "Books|Comics & Graphic Novels|Manga|Nonfiction"),
                (50000083, "Books|Comics & Graphic Novels|Manga|Religious"),
                (50000084, "Books|Comics & Graphic Novels|Manga|Romance"),
                (50000085, "Books|Comics & Graphic Novels|Manga|Romantic Comedy"),
                (50000086, "Books|Comics & Graphic Novels|Manga|Science Fiction"),
                (50000087, "Books|Comics & Graphic Novels|Manga|Sports"),
                (50000088, "Books|Fiction & Literature|Light Novels"),
                (50000089, "Books|Comics & Graphic Novels|Manga|Horror"),
                (50000090, "Books|Comics & Graphic Novels|Comics"),
                (50000091, "Books|Romance|Multicultural"),
                (50000092, "Audiobooks|Erotica"),
                (50000093, "Audiobooks|Light Novels"),
            ]),
        ]),
        key("gnre", "Genre", &[
            Avoid,
            Format("undef"),
            NotPreferred,
            ValueConv(|v, _| unpack1("n", v)),
            ValueConvInv(|v, _| if re!(r"^\d+$").is_match(v) { pack!("n", v) } else { Undef }),
            PrintConv(|v, _| {
                if !re!(r"^\d+$").is_match(v) {
                    return v.clone();
                }
                print_genre(&(v - 1).to_str()).into()
            }),
            PrintConvInv(|v, _| {
                if re!("^[0-9]+$").is_match(v) {
                    return v.clone();
                }
                let id = get_genre_id(v);
                if id.is_defined() && re!(r"^\d+$").is_match(&id) { id + 1 } else { Undef }
            }),
        ]),
        key("grup", "Grouping", &[Avoid, NotPreferred]),
        key("gshh", "GoogleHostHeader", &[Format("string")]),
        key("gspm", "GooglePingMessage", &[Format("string")]),
        key("gspu", "GooglePingURL", &[Format("string")]),
        key("gssd", "GoogleSourceData", &[Format("string")]),
        key("gsst", "GoogleStartTime", &[Format("string")]),
        key("gstd", "GoogleTrackDuration", &[
            Format("string"),
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| duration(v)),
            PrintConvInv(track_duration_inv),
        ]),
        key("hdvd", "HDVideo", &[Format("int8u"), Writable("int8s"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        key("itnu", "iTunesU", &[
            Description("iTunes U"),
            Format("int8u"),
            Writable("int8s"),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
        key("keyw", "Keyword", &[]),
        key("ldes", "LongDescription", &[]),
        key("ownr", "Owner", &[]),
        key("pcst", "Podcast", &[Format("int8u"), Writable("int8s"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        key("perf", "Performer", &[]),
        key("pgap", "PlayGap", &[Format("int8u"), Writable("int8s"), PrintMap(&[(0, "Insert Gap"), (1, "No Gap")])]),
        key("plID", "AlbumID", &[Format("int64u"), Writable("int32s")]),
        key("prID", "ProductID", &[]),
        key("purd", "PurchaseDate", &[]),
        key("purl", "PodcastURL", &[]),
        key("rate", "RatingPercent", &[]),
        key("rldt", "ReleaseDate", &[Group2("Time")]),
        key("rtng", "Rating", &[
            Format("int8u"),
            Writable("int8s"),
            PrintMap(&[(0, "none"), (1, "Explicit"), (2, "Clean"), (4, "Explicit (old)")]),
        ]),
        key("sdes", "StoreDescription", &[]),
        key("sfID", "AppleStoreCountry", &[
            Format("int32u"),
            Writable("int32s"),
            PrintMap(&[
                (143441, "United States"),
                (143442, "France"),
                (143443, "Germany"),
                (143444, "United Kingdom"),
                (143445, "Austria"),
                (143446, "Belgium"),
                (143447, "Finland"),
                (143448, "Greece"),
                (143449, "Ireland"),
                (143450, "Italy"),
                (143451, "Luxembourg"),
                (143452, "Netherlands"),
                (143453, "Portugal"),
                (143454, "Spain"),
                (143455, "Canada"),
                (143456, "Sweden"),
                (143457, "Norway"),
                (143458, "Denmark"),
                (143459, "Switzerland"),
                (143460, "Australia"),
                (143461, "New Zealand"),
                (143462, "Japan"),
                (143463, "Hong Kong"),
                (143464, "Singapore"),
                (143465, "China"),
                (143466, "Republic of Korea"),
                (143467, "India"),
                (143468, "Mexico"),
                (143469, "Russia"),
                (143470, "Taiwan"),
                (143471, "Vietnam"),
                (143472, "South Africa"),
                (143473, "Malaysia"),
                (143474, "Philippines"),
                (143475, "Thailand"),
                (143476, "Indonesia"),
                (143477, "Pakistan"),
                (143478, "Poland"),
                (143479, "Saudi Arabia"),
                (143480, "Turkey"),
                (143481, "United Arab Emirates"),
                (143482, "Hungary"),
                (143483, "Chile"),
                (143484, "Nepal"),
                (143485, "Panama"),
                (143486, "Sri Lanka"),
                (143487, "Romania"),
                (143489, "Czech Republic"),
                (143491, "Israel"),
                (143492, "Ukraine"),
                (143493, "Kuwait"),
                (143494, "Croatia"),
                (143495, "Costa Rica"),
                (143496, "Slovakia"),
                (143497, "Lebanon"),
                (143498, "Qatar"),
                (143499, "Slovenia"),
                (143501, "Colombia"),
                (143502, "Venezuela"),
                (143503, "Brazil"),
                (143504, "Guatemala"),
                (143505, "Argentina"),
                (143506, "El Salvador"),
                (143507, "Peru"),
                (143508, "Dominican Republic"),
                (143509, "Ecuador"),
                (143510, "Honduras"),
                (143511, "Jamaica"),
                (143512, "Nicaragua"),
                (143513, "Paraguay"),
                (143514, "Uruguay"),
                (143515, "Macau"),
                (143516, "Egypt"),
                (143517, "Kazakhstan"),
                (143518, "Estonia"),
                (143519, "Latvia"),
                (143520, "Lithuania"),
                (143521, "Malta"),
                (143523, "Moldova"),
                (143524, "Armenia"),
                (143525, "Botswana"),
                (143526, "Bulgaria"),
                (143528, "Jordan"),
                (143529, "Kenya"),
                (143530, "Macedonia"),
                (143531, "Madagascar"),
                (143532, "Mali"),
                (143533, "Mauritius"),
                (143534, "Niger"),
                (143535, "Senegal"),
                (143536, "Tunisia"),
                (143537, "Uganda"),
                (143538, "Anguilla"),
                (143539, "Bahamas"),
                (143540, "Antigua and Barbuda"),
                (143541, "Barbados"),
                (143542, "Bermuda"),
                (143543, "British Virgin Islands"),
                (143544, "Cayman Islands"),
                (143545, "Dominica"),
                (143546, "Grenada"),
                (143547, "Montserrat"),
                (143548, "St. Kitts and Nevis"),
                (143549, "St. Lucia"),
                (143550, "St. Vincent and The Grenadines"),
                (143551, "Trinidad and Tobago"),
                (143552, "Turks and Caicos"),
                (143553, "Guyana"),
                (143554, "Suriname"),
                (143555, "Belize"),
                (143556, "Bolivia"),
                (143557, "Cyprus"),
                (143558, "Iceland"),
                (143559, "Bahrain"),
                (143560, "Brunei Darussalam"),
                (143561, "Nigeria"),
                (143562, "Oman"),
                (143563, "Algeria"),
                (143564, "Angola"),
                (143565, "Belarus"),
                (143566, "Uzbekistan"),
                (143568, "Azerbaijan"),
                (143571, "Yemen"),
                (143572, "Tanzania"),
                (143573, "Ghana"),
                (143575, "Albania"),
                (143576, "Benin"),
                (143577, "Bhutan"),
                (143578, "Burkina Faso"),
                (143579, "Cambodia"),
                (143580, "Cape Verde"),
                (143581, "Chad"),
                (143582, "Republic of the Congo"),
                (143583, "Fiji"),
                (143584, "Gambia"),
                (143585, "Guinea-Bissau"),
                (143586, "Kyrgyzstan"),
                (143587, "Lao People's Democratic Republic"),
                (143588, "Liberia"),
                (143589, "Malawi"),
                (143590, "Mauritania"),
                (143591, "Federated States of Micronesia"),
                (143592, "Mongolia"),
                (143593, "Mozambique"),
                (143594, "Namibia"),
                (143595, "Palau"),
                (143597, "Papua New Guinea"),
                (143598, "Sao Tome and Principe"),
                (143599, "Seychelles"),
                (143600, "Sierra Leone"),
                (143601, "Solomon Islands"),
                (143602, "Swaziland"),
                (143603, "Tajikistan"),
                (143604, "Turkmenistan"),
                (143605, "Zimbabwe"),
            ]),
        ]),
        key("shwm", "ShowMovement", &[Format("int8u"), Writable("int8s"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        key("snal", "PreviewImage", &[Group2("Preview"), Binary]),
        key("soaa", "SortAlbumArtist", &[]),
        key("soal", "SortAlbum", &[]),
        key("soar", "SortArtist", &[]),
        key("soco", "SortComposer", &[]),
        key("sonm", "SortName", &[]),
        key("sosn", "SortShow", &[]),
        key("stik", "MediaType", &[
            Format("int8u"),
            Writable("int8s"),
            PrintMap(&[
                (0, "Movie (old)"),
                (1, "Normal (Music)"),
                (2, "Audiobook"),
                (5, "Whacked Bookmark"),
                (6, "Music Video"),
                (9, "Movie"),
                (10, "TV Show"),
                (11, "Booklet"),
                (14, "Ringtone"),
                (21, "Podcast"),
                (23, "iTunes U"),
            ]),
        ]),
        key("titl", "Title", &[Avoid, NotPreferred]),
        key("tmpo", "BeatsPerMinute", &[Format("int16u"), Writable("int16s")]),
        key("tnal", "ThumbnailImage", &[Group2("Preview"), Binary]),
        key("trkn", "TrackNumber", &[
            Format("undef"),
            ValueConv(|v, _| {
                if v.len() < 6 {
                    return binary(v);
                }
                let a = unpack("x2nn", v);
                if a[1].truthy() { a.join(" of ") } else { a[0].clone() }
            }),
            ValueConvInv(|v, _| {
                let mut a = re!(r"\d+").find_all(v);
                if a.is_empty() || a.len() > 2 {
                    return Undef;
                }
                if a.len() == 1 {
                    a.push(0);
                }
                pack!("n4", 0, a, 0)
            }),
        ]),
        key("tven", "TVEpisodeID", &[]),
        key("tves", "TVEpisode", &[Format("int32u"), Writable("int32s")]),
        key("tvnn", "TVNetworkName", &[]),
        key("tvsh", "TVShow", &[]),
        key("tvsn", "TVSeason", &[Format("int32u")]),
        key("xid ", "ISRC", &[]),
        key("yrrc", "Year", &[]),
        bytes(b"\xa9ART", "Artist", &[]),
        bytes(b"\xa9alb", "Album", &[]),
        bytes(b"\xa9ard", "ArtDirector", &[]),
        bytes(b"\xa9arg", "Arranger", &[]),
        bytes(b"\xa9aut", "Author", &[Group2("Author"), Avoid, NotPreferred]),
        bytes(b"\xa9cmt", "Comment", &[]),
        bytes(b"\xa9com", "Composer", &[Avoid, NotPreferred]),
        bytes(b"\xa9con", "Conductor", &[]),
        bytes(b"\xa9cpy", "Copyright", &[Group2("Author"), Avoid, NotPreferred]),
        bytes(b"\xa9day", "ContentCreateDate", &[
            Group2("Time"),
            Shift("Time"),
            ValueConv(content_create_date_value),
            ValueConvInv(content_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(true), false)),
        ]),
        bytes(b"\xa9des", "Description", &[]),
        bytes(b"\xa9dir", "Director", &[]),
        bytes(b"\xa9enc", "EncodedBy", &[]),
        bytes(b"\xa9gen", "Genre", &[]),
        bytes(b"\xa9grp", "Grouping", &[]),
        bytes(b"\xa9lyr", "Lyrics", &[]),
        bytes(b"\xa9mvc", "MovementCount", &[Format("int16u"), Writable("int16s")]),
        bytes(b"\xa9mvi", "MovementNumber", &[Format("int16u"), Writable("int16s")]),
        bytes(b"\xa9mvn", "MovementName", &[]),
        bytes(b"\xa9nam", "Title", &[]),
        bytes(b"\xa9nrt", "Narrator", &[]),
        bytes(b"\xa9ope", "OriginalArtist", &[]),
        bytes(b"\xa9prd", "Producer", &[]),
        bytes(b"\xa9pub", "Publisher", &[]),
        bytes(b"\xa9sne", "SoundEngineer", &[]),
        bytes(b"\xa9sol", "Soloist", &[]),
        bytes(b"\xa9st3", "Subtitle", &[]),
        bytes(b"\xa9too", "Encoder", &[]),
        bytes(b"\xa9trk", "Track", &[]),
        bytes(b"\xa9wrk", "Work", &[]),
        bytes(b"\xa9wrt", "Composer", &[]),
        bytes(b"\xa9xpd", "ExecutiveProducer", &[]),
        bytes(b"\xa9xyz", "GPSCoordinates", &[
            Group2("Location"),
            ValueConv(|v, _| convert_iso6709(&v.to_str()).into()),
            ValueConvInv(|v, _| conv_inv_iso6709(&v.to_str()).into()),
            PrintConv(|v, cx| print_gps_coordinates(cx, &v.to_str()).into()),
            PrintConvInv(|v, _| print_inv_gps_coordinates(&v.to_str()).into()),
        ]),
    ],
    ..TableDef::new("QuickTime::ItemList")
};

pub static ITEM_PROP: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[
        key("ipco", "ItemPropertyContainer", &[SubTable(&ITEM_PROP_CONT)]),
        key("ipma", "ItemPropertyAssociation", &[RawConv(|v, cx| {
            parse_item_prop_assoc(cx, &v.to_str());
            Undef
        })]),
    ],
    ..TableDef::new("QuickTime::ItemProp")
};

pub static ITEM_PROP_CONT: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    check: Some(check_qt_value),
    more: &[("PERMANENT", Data::Int(1)), ("VARS", Data::Map(&[("START_INDEX", Data::Int(1))]))],
    tags: &[
        key("auxC", "AuxiliaryImageType", &[
            Format("undef"),
            RawConv(|v, _| {
                let v = v.substr_from(4);
                re!(r"(?s)\x00.*").replace(&v, "")
            }),
        ]),
        key("av1C", "AV1Configuration", &[SubTable(&AV1_CONFIG)]),
        key("clap", "CleanAperture", &[Format("rational64s")]),
        key("clli", "ContentLightLevel", &[SubTable(&CONTENT_LIGHT_LEVEL)]),
        choice(text_id("colr"), &[
            info("ICC_Profile", &[
                DataCondition(|cx| re!("^(prof|rICC)").is_match(cx.data)),
                SubDirectory(&SubDir { start: Some(Start::At(4)), ..SubDir::of(&icc_profile::MAIN) }),
            ]),
            info("ColorRepresentation", &[SubTable(&COLOR_REP)]),
        ]),
        key("hvcC", "HEVCConfiguration", &[SubTable(&HEVC_CONFIG)]),
        key("imir", "Mirroring", &[
            Protected(1),
            Format("int8u"),
            Writable("int8u"),
            PrintMap(&[(0, "Vertical"), (1, "Horizontal")]),
        ]),
        key("irot", "Rotation", &[
            Protected(1),
            Format("int8u"),
            Writable("int8u"),
            PrintMap(&[(0, "Horizontal (normal)"), (1, "Rotate 270 CW"), (2, "Rotate 180"), (3, "Rotate 90 CW")]),
        ]),
        key("ispe", "ImageSpatialExtent", &[
            DataCondition(|cx| re!(r"^\x00{4}").is_match(cx.data)),
            RawConv(|v, cx| {
                let size = unpack("x4N*", v);
                if size.len() < 2 {
                    return Undef;
                }
                if !cx.doc_num.truthy() {
                    cx.found_tag("ImageWidth", &size[0]);
                    cx.found_tag("ImageHeight", &size[1]);
                }
                size.join(" ")
            }),
            PrintConv(|v, _| v.tr(" ", "x", "")),
        ]),
        key("pasp", "PixelAspectRatio", &[Protected(1), Format("int32u"), Count(2), Writable("int32u")]),
        key("pixi", "ImagePixelDepth", &[
            DataCondition(|cx| re!(r"(?s)^\x00{4}.").is_match(cx.data)),
            RawConv(|v, _| unpack("x5C*", v).join(" ")),
        ]),
        key("rloc", "RelativeLocation", &[Format("int32u"), RawConv(|v, _| re!(r"^\S+\s+").replace(v, ""))]),
    ],
    ..TableDef::new("QuickTime::ItemPropCont")
};

pub static ITEM_REF: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[
        key("auxl", "AuxiliaryImageRef", &[RawConv(|_, _| Undef)]),
        key("cdsc", "ContentDescribes", &[
            WriteHook(|v, cx| {
                parse_content_describes(cx, &v.to_str());
                Undef
            }),
            RawConv(|v, cx| {
                parse_content_describes(cx, &v.to_str());
                Undef
            }),
        ]),
        key("dimg", "DerivedImageRef", &[
            WriteHook(|v, cx| {
                parse_content_describes(cx, &v.to_str());
                Undef
            }),
            RawConv(|v, cx| {
                parse_content_describes(cx, &v.to_str());
                Undef
            }),
        ]),
        key("thmb", "ThumbnailRef", &[RawConv(|_, _| Undef)]),
    ],
    ..TableDef::new("QuickTime::ItemRef")
};

/// Item list keys.
pub static KEYS: TableDef = TableDef {
    groups: ["", "Keys", ""],
    process: Some(process_keys),
    write: Some(write_keys),
    check: Some(check_qt_value),
    lang_info: Some(lang_info),
    writable: "1",
    write_group: "Keys",
    tags: &[
        key("Encoded_With", "EncodedWith", &[]),
        key("album", "Album", &[]),
        key("apple.photos.variation-identifier", "ApplePhotosVariationIdentifier", &[Writable("int64s")]),
        key("artist", "", &[]),
        key("artwork", "", &[]),
        key("author", "Author", &[Group2("Author")]),
        key("collection.user", "UserCollection", &[]),
        key("com.android.capture.fps", "AndroidCaptureFPS", &[Writable("float")]),
        key("com.android.manufacturer", "AndroidMake", &[]),
        key("com.android.model", "AndroidModel", &[]),
        key("com.android.version", "AndroidVersion", &[]),
        key("com.xiaomi.hdr10", "XiaomiHDR10", &[Writable("int32s")]),
        key("com.xiaomi.preview_video_cover", "XiaomiPreviewVideoCover", &[Writable("int32s")]),
        key("comment", "", &[]),
        key("compatible_brands", "CompatibleBrands", &[Avoid]),
        key("content.identifier", "ContentIdentifier", &[]),
        key("copyright", "Copyright", &[Group2("Author")]),
        key("creation_time", "CreationTime", &[
            Group2("Time"),
            Avoid,
            Shift("Time"),
            ValueConv(content_create_date_value),
            ValueConvInv(content_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(true), false)),
        ]),
        key("creationdate", "CreationDate", &[
            Group2("Time"),
            Shift("Time"),
            ValueConv(content_create_date_value),
            ValueConvInv(content_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(true), false)),
        ]),
        key("description", "", &[]),
        key("detected-face", "FaceInfo", &[NotWritable, SubTable(&FACE_INFO)]),
        key("detected-face.bounds", "DetectedFaceBounds", &[
            NotWritable,
            PrintConv(|v, _| v.words().map(|t| int(t * 1e6 + 0.5) / 1e6).join(" ")),
            PrintConvInv(|v, _| v.clone()),
        ]),
        key("detected-face.face-id", "DetectedFaceID", &[NotWritable]),
        key("detected-face.roll-angle", "DetectedFaceRollAngle", &[NotWritable]),
        key("detected-face.yaw-angle", "DetectedFaceYawAngle", &[NotWritable]),
        key("direction.facing", "CameraDirection", &[Group2("Location")]),
        key("direction.motion", "CameraMotion", &[Group2("Location")]),
        key("director", "", &[]),
        key("displayname", "DisplayName", &[]),
        key("encoder", "", &[]),
        key("full-frame-rate-playback-intent", "FullFrameRatePlaybackIntent", &[]),
        key("genre", "", &[]),
        key("information", "", &[]),
        key("keywords", "", &[]),
        key("live-photo-info", "LivePhotoInfo", &[
            NotWritable,
            ValueConv(|v, _| unpack("VfVVf6c4lCCcclf4Vvv", v).join(" ")),
        ]),
        key("live-photo.auto", "LivePhotoAuto", &[Writable("int8u")]),
        key("live-photo.vitality-score", "LivePhotoVitalityScore", &[Writable("float")]),
        key("live-photo.vitality-scoring-version", "LivePhotoVitalityScoringVersion", &[Writable("int64s")]),
        key("location.ISO6709", "GPSCoordinates", &[
            Group2("Location"),
            ValueConv(|v, _| convert_iso6709(&v.to_str()).into()),
            ValueConvInv(|v, _| conv_inv_iso6709(&v.to_str()).into()),
            PrintConv(|v, cx| print_gps_coordinates(cx, &v.to_str()).into()),
            PrintConvInv(|v, _| print_inv_gps_coordinates(&v.to_str()).into()),
        ]),
        key("location.accuracy.horizontal", "LocationAccuracyHorizontal", &[]),
        key("location.body", "LocationBody", &[Group2("Location")]),
        key("location.date", "LocationDate", &[
            Group2("Time"),
            Shift("Time"),
            ValueConv(content_create_date_value),
            ValueConvInv(content_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(true), false)),
        ]),
        key("location.name", "LocationName", &[Group2("Location")]),
        key("location.note", "LocationNote", &[Group2("Location")]),
        key("location.role", "LocationRole", &[
            Group2("Location"),
            PrintMap(&[(0, "Shooting Location"), (1, "Real Location"), (2, "Fictional Location")]),
        ]),
        key("major_brand", "MajorBrand", &[Avoid]),
        key("make", "Make", &[Group2("Camera")]),
        key("minor_version", "MinorVersion", &[Avoid]),
        key("model", "Model", &[Group2("Camera")]),
        key("player.movie.audio.balance", "Balance", &[]),
        key("player.movie.audio.bass", "Bass", &[]),
        key("player.movie.audio.gain", "AudioGain", &[]),
        key("player.movie.audio.mute", "Mute", &[Format("int8u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        key("player.movie.audio.pitchshift", "PitchShift", &[]),
        key("player.movie.audio.treble", "Treble", &[]),
        key("player.movie.visual.brightness", "Brightness", &[]),
        key("player.movie.visual.color", "Color", &[]),
        key("player.movie.visual.contrast", "Contrast", &[]),
        key("player.movie.visual.tint", "Tint", &[]),
        key("player.version", "PlayerVersion", &[]),
        key("producer", "", &[]),
        key("publisher", "", &[]),
        key("rating.user", "UserRating", &[]),
        key("samsung.android.utc_offset", "AndroidTimeZone", &[Group2("Time")]),
        key("scene-illuminance", "SceneIlluminance", &[NotWritable, ValueConv(|v, _| unpack1("N", v))]),
        key("sdpd", "SDPD", &[SubTable(&SDPD)]),
        key("setu", "SETU", &[SubTable(&SETU)]),
        key("smartstyle-info", "SmartStyleInfo", &[SubDirectory(&SubDir {
            process: Some(process_binary_plist_dir),
            ..SubDir::of(&plist::MAIN)
        })]),
        key("smartstyle.bypassed", "SmartstyleBypassed", &[NotWritable]),
        key("smartstyle.cast", "SmartstyleCast", &[NotWritable]),
        key("smartstyle.color", "SmartstyleColor", &[NotWritable]),
        key("smartstyle.intensity", "SmartstyleIntensity", &[NotWritable]),
        key("smartstyle.rendering-version", "SmartstyleRenderingVersion", &[NotWritable]),
        key("smartstyle.tone", "SmartstyleTone", &[NotWritable]),
        key("software", "", &[]),
        key("spatial.aggressors-seen", "SpatialAggressorsSeen", &[]),
        key("spatial.format-version", "SpatialFormatVersion", &[]),
        key("still-image-time", "StillImageTime", &[NotWritable]),
        key("title", "", &[]),
        key("version", "Version", &[]),
        key("video-orientation", "VideoOrientation", &[NotWritable, PrintMap(exif::ORIENTATION)]),
        key("xiaomi.exifInfo.videoinfo", "XiaomiExifInfo", &[]),
        key("year", "", &[Group2("Time")]),
    ],
    ..TableDef::new("QuickTime::Keys")
};

pub static MAG360_FLY: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        tag(1, "MagMode", &[Unknown]),
        tag(2, "SampleTime", &[
            Group2("Video"),
            Format("int64u"),
            ValueConv(|v, _| v / 1e6),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(10, "MagnetometerXYZ", &[Format("float[3]")]),
    ],
    ..TableDef::binary("QuickTime::Mag360Fly")
};

/// QuickTime atoms.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[
        key("GPS ", "GPSDataList2", &[Unknown, Binary]),
        key("IDIT", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Permanent,
            Format("string"),
            IsWritable,
            Shift("Time"),
            DelText("0000-00-00T00:00:00+0000"),
            ValueConv(|v, _| v.tr("-", ":", "")),
            ValueConvInv(|v, _| re!(r"(\d+):(\d+):").replace(v, "$1-$2-")),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(true), false)),
        ]),
        key("PICT", "PreviewPICT", &[Group2("Preview"), Binary]),
        key("SEAL", "SEAL", &[SubTable(&xmp::SEAL)]),
        key("_htc", "HTCInfo", &[SubTable(&HTC_INFO)]),
        key(
            "ardt",
            "ARDroneFile",
            &[ValueConv(|v, _| if v.len() > 4 { v.substr_from(4) } else { v.clone() })],
        ),
        key("cust", "CustomInfo", &[]),
        key("frea", "Kodak_frea", &[SubTable(&kodak::FREA)]),
        choice(text_id("free"), &[
            info("KodakFree", &[
                DataCondition(|cx| re!(r"(?s)^\x00\x00\x00.Seri").is_match(cx.data)),
                SubTable(&kodak::FREE),
            ]),
            info("Pittasoft", &[
                DataCondition(|cx| re!(r"(?s)^\x00\x00..(cprt|sttm|ptnm|ptrh|thum|gps |3gf )").is_match(cx.data)),
                SubTable(&PITTASOFT),
            ]),
            info("ThumbnailImage", &[
                DataCondition(|cx| re!(r"(?s)^.{4}mdat\xff\xd8\xff").is_match(cx.data)),
                Group2("Preview"),
                Binary,
                RawConv(|v, _| {
                    let len = unpack1("N", v);
                    if len <= 8 || num_gt(&len, Value::from(v.len())) {
                        return Undef;
                    }
                    v.substr(8, (len - 8).to_int())
                }),
            ]),
            info("HighlightMarkers", &[
                DataCondition(|cx| re!("(?s)^data.{4}hglg.{5}").is_match(cx.data)),
                RawConv(|v, _| {
                    let len = unpack1("x4N", v);
                    if len < 13 || num_gt(&len + 4, Value::from(v.len())) {
                        return Undef;
                    }
                    let n = int((len - 13) / 5);
                    unpack(cat!["x17(xV)", n], v).map(|t| t / 1000).into()
                }),
            ]),
            info("", &[Unknown, Binary]),
        ]),
        key("ftyp", "FileType", &[SubTable(&FILE_TYPE)]),
        key("gdat", "GPSData", &[SubDirectory(&SubDir { process: Some(process_gdat), ..SubDir::of(&STREAM) })]),
        key("gps0", "GPSTrack", &[SubDirectory(&SubDir { process: Some(process_gps0), ..SubDir::of(&STREAM) })]),
        key("gsen", "GSensor", &[SubDirectory(&SubDir { process: Some(process_gsen), ..SubDir::of(&STREAM) })]),
        key("inst", "Insta360Info", &[
            SubDirectory(&SubDir { process: Some(process_insta360_dir), ..SubDir::of(&STREAM) }),
            DontRead,
            WriteLast(1),
        ]),
        key("junk", "", &[Unknown, Binary]),
        key("kfix", "KFIX", &[SubTable(&kandao::MAIN)]),
        key("kstb", "KSTB", &[SubTable(&kandao::MAIN)]),
        key("kvar", "KVAR", &[SubTable(&kandao::MAIN), BlockExtract]),
        key("mdat", "MediaData", &[Unknown, Binary]),
        key("mdat-offset", "MediaDataOffset", &[RawConv(|v, cx| cx.keep("MediaDataOffset", v))]),
        key("mdat-size", "MediaDataSize", &[RawConv(|v, cx| cx.keep("MediaDataSize", v))]),
        key("meco", "OtherMeta", &[SubTable(&OTHER_META)]),
        key("meta", "Meta", &[SubDirectory(&SubDir { start: Some(Start::At(4)), ..SubDir::of(&META) })]),
        key("mini", "Mini", &[SubTable(&mini::MAIN)]),
        key("moof", "MovieFragment", &[SubTable(&MOVIE_FRAGMENT)]),
        key("moov", "Movie", &[SubTable(&MOVIE)]),
        key("mpvd", "MotionPhotoVideo", &[Binary, Writable("undef"), WriteLast(1)]),
        key("nbmt", "NextbaseMeta", &[SubDirectory(&SubDir { process: Some(process_nbmt), ..SubDir::of(&STREAM) })]),
        key("pict", "PreviewPICT", &[Group2("Preview"), Binary]),
        key("pnot", "Preview", &[SubTable(&PREVIEW)]),
        key("prrt", "ARDroneTelemetry", &[ValueConv(drone_telemetry)]),
        key("sefd", "SamsungTrailer", &[SubTable(&samsung::TRAILER), WriteLast(2)]),
        choice(text_id("skip"), &[
            info("CanonSkip", &[
                DataCondition(|cx| re!(r"(?s)^\x00.{3}(CNDB|CNCV|CNMN|CNFV|CNTH|CNDM)").is_match(cx.data)),
                SubTable(&canon::SKIP),
            ]),
            info("SkipInfoBE", &[
                DataCondition(|cx| re!(r"(?s)^\x00[\x00-\x08]..[a-zA-Z ]{4}").is_match(cx.data)),
                SubTable(&SKIP_INFO),
            ]),
            info("SkipInfoLE", &[
                DataCondition(|cx| re!(r"(?s)^.{32}[a-zA-Z ]{4}..[\x00-\x08]\x00").is_match(cx.data) && true),
                SubDirectory(&SubDir {
                    start: Some(Start::At(32)),
                    byte_order: "Little-endian",
                    process: Some(process_chunks),
                    ..SubDir::of(&SKIP_INFO)
                }),
            ]),
            info("PreviewImage", &[
                DataCondition(|cx| re!(r"^.{12}\xff\xd8\xff").is_match(cx.data)),
                Group2("Preview"),
                Binary,
                RawConv(|v, _| {
                    let len = get32u(v, 8);
                    if !num_ge(Value::from(v.len()), &len + 12) {
                        return Undef;
                    }
                    v.substr(12, len.to_int())
                }),
            ]),
            info("LigoGPSInfo", &[
                DataCondition(|cx| cx.data.starts_with("LIGOGPSINFO\0") && cx.option("ExtractEmbedded").truthy()),
                SubDirectory(&SubDir { process: Some(process_ligo_gps_dir), ..SubDir::of(&STREAM) }),
            ]),
            info("Skip", &[
                Unknown,
                Binary,
                RawConv(|v, cx| {
                    if v.starts_with("LIGOGPSINFO\0") {
                        cx.warn_minor("Use the ExtractEmbedded option to decode timed GPS", 3);
                        return Undef;
                    }
                    v.clone()
                }),
            ]),
        ]),
        key("thm ", "ThumbnailImage", &[Group2("Preview"), Binary]),
        key("thum", "ThumbnailImage", &[Group2("Preview"), Binary]),
        key("udat", "GPSLog", &[
            Binary,
            RawConv(|v, cx| {
                let log = re!(r"\x00+$").replace(v, "");
                if log.len() > 0 && cx.option("ExtractEmbedded").truthy() {
                    let mut dir = DirInfo { data_pt: Some(log.to_str()), ..DirInfo::default() };
                    process_gps_log(cx, &mut dir, table("QuickTime::Stream"));
                }
                log
            }),
        ]),
        choice(text_id("udta"), &[
            info("KenwoodData", &[
                StartsWith(b"VIDEOUUUUUUUUUUUUUUUUUUUUUU"),
                SubDirectory(&SubDir { process: Some(process_kenwood), ..SubDir::of(&STREAM) }),
            ]),
            info("LigoJSON", &[
                StartsWith(b"LIGOGPSINFO {"),
                SubDirectory(&SubDir { process: Some(process_ligo_json_dir), ..SubDir::of(&STREAM) }),
            ]),
            info("GKUData", &[
                DataCondition(|cx| re!("^.{8}__V35AX_QVDATA__").is_match(cx.data)),
                SubDirectory(&SubDir { process: Some(process_gku), ..SubDir::of(&STREAM) }),
            ]),
            info("FLIRData", &[SubTable(&flir::USER_DATA)]),
        ]),
        choice(text_id("uuid"), &[
            info("XMP", &[
                StartsWith(b"\xbe\x7a\xcf\xcb\x97\xa9\x42\xe8\x9c\x71\x99\x94\x91\xe3\xaf\xac"),
                WriteGroup("XMP"),
                SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&xmp::MAIN) }),
                PreservePadding,
            ]),
            info("UUID-PROF", &[
                StartsWith(b"\x50\x52\x4f\x46\x21\xd2\x4f\xce\xbb\x88\x69\x5c\xfa\xc9\xc7\x40"),
                SubDirectory(&SubDir { start: Some(Start::At(24)), ..SubDir::of(&PROFILE) }),
            ]),
            info("UUID-Flip", &[
                StartsWith(b"\x4a\xb0\x3b\x0f\x61\x8d\x40\x75\x82\xb2\xd9\xfa\xce\xd3\x5f\xf5"),
                SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&FLIP) }),
            ]),
            info("UUID-Canon2", &[
                StartsWith(b"\x21\x0f\x16\x87\x91\x49\x11\xe4\x81\x11\x00\x24\x21\x31\xfc\xe4"),
                SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&canon::UUID2) }),
                WriteLast(1),
            ]),
            info("SensorData", &[
                DataCondition(|cx| {
                    cx.data.starts_with(b"\xef\xe1\x58\x9a\xbb\x77\x49\xef\x80\x95\x27\x75\x9e\xb1\xdc\x6f")
                        && cx.option("ExtractEmbedded").truthy()
                }),
                SubTable(&TAGS360_FLY),
            ]),
            info("SensorData", &[
                StartsWith(b"\xef\xe1\x58\x9a\xbb\x77\x49\xef\x80\x95\x27\x75\x9e\xb1\xdc\x6f"),
                RawConv(|v, cx| {
                    cx.warn_minor("Use the ExtractEmbedded option to decode timed SensorData", 3);
                    binary(v)
                }),
            ]),
            info("UUID-Vivo", &[
                StartsWith(b"vivoMediaExtInfo"),
                SubDirectory(&SubDir { dir_name: "VivoInfo", start: Some(Start::At(20)), ..SubDir::of(&vivo::MAIN) }),
                WriteLast(1),
            ]),
            info("JUMBF", &[
                DataCondition(|cx| {
                    re!(r"(?s)^\xd8\xfe\xc3\xd6\x1b\x0e\x48\x3c\x92\x97\x58\x28\x87\x7e\xc4\x81.{4}manifest\x00").is_match(cx.data)
                }),
                SubDirectory(&SubDir {
                    dir_name: "JUMBF",
                    start: Some(Start::At(37)),
                    ..SubDir::of(&jpeg2000::MAIN)
                }),
                Deletable,
            ]),
            info("CBOR", &[
                DataCondition(|cx| {
                    re!(r"(?s)^\xd8\xfe\xc3\xd6\x1b\x0e\x48\x3c\x92\x97\x58\x28\x87\x7e\xc4\x81.{4}merkle\x00").is_match(cx.data)
                }),
                SubDirectory(&SubDir { start: Some(Start::At(27)), ..SubDir::of(&cbor::MAIN) }),
                Deletable,
            ]),
            info("PreviewImage", &[
                DataCondition(|cx| {
                    re!(r"(?s)^\xea\xf4\x2b\x5e\x1c\x98\x4b\x88\xb9\xfb\xb7\xdc\x40\x6e\x4d\x16.{32}").is_match(cx.data)
                }),
                Group2("Preview"),
                PreservePadding,
                RawConv(|v, cx| {
                    let v = v.substr_from(0x30);
                    cx.valid_image(&v)
                }),
            ]),
            info("ThumbnailImage", &[
                DataCondition(|cx| {
                    re!(r"(?s)^\x11\x6e\x40\xdc\xb1\x86\x46\xe4\x84\x7c\xd9\xc0\xc3\x49\x10\x81.{8}\xff\xd8\xff").is_match(cx.data)
                }),
                Group2("Preview"),
                Binary,
                RawConv(|v, _| {
                    let len = get32u(v, 0x10);
                    if !num_ge(Value::from(v.len()), &len + 0x18) {
                        return Undef;
                    }
                    v.substr(0x18, len.to_int())
                }),
            ]),
            info("UUID-Unknown", &[Unknown, ValueConv(uuid_unknown_value)]),
        ]),
        key("wide", "", &[Unknown, Binary]),
    ],
    ..TableDef::new("QuickTime::Main")
};

/// MP4 media box.
pub static MEDIA: TableDef = TableDef {
    groups: ["", "Track#", "Video"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[
        key("elng", "ExtendedLanguageTag", &[]),
        key("hdlr", "Handler", &[SubTable(&HANDLER)]),
        key("mdhd", "MediaHeader", &[SubTable(&MEDIA_HEADER)]),
        key("minf", "MediaInfo", &[SubTable(&MEDIA_INFO)]),
    ],
    ..TableDef::new("QuickTime::Media")
};

/// MP4 media header box.
pub static MEDIA_HEADER: TableDef = TableDef {
    groups: ["", "Track#", "Video"],
    format: "int32u",
    data_members: &[id(0), id(1), id(2), id(3), id(4)],
    tags: &[
        tag(0, "MediaHeaderVersion", &[RawConv(|v, cx| cx.keep("MediaHeaderVersion", v))]),
        tag(1, "MediaCreateDate", &[
            Group2("Time"),
            Permanent,
            IsWritable,
            Shift("Time"),
            DelNumber(0),
            Hook(|cx| {
                if cx.get("MediaHeaderVersion").truthy() {
                    cx.format = "int64u".into();
                    cx.var_size += 4;
                }
            }),
            RawConv(media_create_date_raw),
            RawConvInv(media_create_date_raw_inv),
            ValueConv(media_create_date_value),
            ValueConvInv(media_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(media_create_date_print_inv),
        ]),
        tag(2, "MediaModifyDate", &[
            Group2("Time"),
            Permanent,
            IsWritable,
            Shift("Time"),
            DelNumber(0),
            Hook(|cx| {
                if cx.get("MediaHeaderVersion").truthy() {
                    cx.format = "int64u".into();
                    cx.var_size += 4;
                }
            }),
            RawConv(media_create_date_raw),
            RawConvInv(media_create_date_raw_inv),
            ValueConv(media_create_date_value),
            ValueConvInv(media_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(media_create_date_print_inv),
        ]),
        tag(3, "MediaTimeScale", &[RawConv(|v, cx| cx.keep("MediaTS", v))]),
        tag(4, "MediaDuration", &[
            Hook(|cx| {
                if cx.get("MediaHeaderVersion").truthy() {
                    cx.format = "int64u".into();
                    cx.var_size += 4;
                }
            }),
            RawConv(|v, cx| if cx.get("MediaTS").truthy() { v / cx.get("MediaTS") } else { v.clone() }),
            PrintConv(|v, cx| if cx.get("MediaTS").truthy() { duration(v) } else { v.clone() }),
        ]),
        tag(5, "MediaLanguageCode", &[
            Format("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| {
                if v < 0x400 || v == 0x7fff {
                    v.clone()
                } else {
                    pack!("C*", list![10, 5, 0].map(|t| (v >> t & 0x1f) + 0x60))
                }
            }),
            PrintConv(|v, _| {
                if !re!(r"^\d+$").is_match(v) {
                    return v.clone();
                }
                let name = font::TT_LANG.look_up("Macintosh").and_then(|names| names.look_up(v));
                name.map_or_else(|| cat!["Unknown (", v, ")"], Value::from)
            }),
        ]),
    ],
    ..TableDef::binary_rw("QuickTime::MediaHeader")
};

/// MP4 media information box.
pub static MEDIA_INFO: TableDef = TableDef {
    groups: ["", "Track#", "Video"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[
        key("dinf", "DataInfo", &[SubTable(&DATA_INFO)]),
        key("gmhd", "GenMediaHeader", &[SubTable(&GEN_MEDIA_HEADER)]),
        key("hdlr", "Handler", &[SubTable(&HANDLER)]),
        key("hmhd", "HintHeader", &[SubTable(&HINT_HEADER)]),
        key("nmhd", "NullMediaHeader", &[Unknown, Binary]),
        key("smhd", "AudioHeader", &[SubTable(&AUDIO_HEADER)]),
        key("stbl", "SampleTable", &[SubTable(&SAMPLE_TABLE)]),
        key("vmhd", "VideoHeader", &[SubTable(&VIDEO_HEADER)]),
    ],
    ..TableDef::new("QuickTime::MediaInfo")
};

/// Meta atoms.
pub static META: TableDef = TableDef {
    groups: ["", "Meta", "Video"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[
        key("bxml", "BinaryXML", &[Unknown, Binary]),
        key("dinf", "DataInfo", &[SubTable(&DATA_INFO)]),
        key("free", "Free", &[Unknown, Binary]),
        key("grpl", "GroupsList", &[SubTable(&GROUPS_LIST)]),
        key("hdlr", "Handler", &[SubTable(&HANDLER)]),
        key("idat", "MetaImageSize", &[
            Condition(|cx| cx.get("FileType") == "HEIC"),
            Format("int16u"),
            PrintConv(|v, _| re!(r"^(\d+) (\d+) (\d+) (\d+)").replace(v, "$3x$4")),
        ]),
        choice(text_id("iinf"), &[
            info("ItemInformation", &[
                DataCondition(|cx| {
                    cx.set("LastItemID", -1);
                    cx.data.starts_with("\0")
                }),
                SubDirectory(&SubDir { start: Some(Start::At(6)), ..SubDir::of(&ITEM_INFO) }),
            ]),
            info("ItemInformation", &[SubDirectory(&SubDir { start: Some(Start::At(8)), ..SubDir::of(&ITEM_INFO) })]),
        ]),
        key("iloc", "ItemLocation", &[
            WriteHook(|v, cx| {
                parse_item_location(cx, &v.to_str());
                Undef
            }),
            RawConv(|v, cx| {
                parse_item_location(cx, &v.to_str());
                Undef
            }),
        ]),
        key("ilst", "ItemList", &[SubDirectory(&SubDir {
            more: &[("HasData", Data::Int(1))],
            ..SubDir::of(&ITEM_LIST)
        })]),
        key("ipmc", "IPMPControl", &[Unknown, Binary]),
        key("ipro", "ItemProtection", &[Unknown, Binary]),
        key("iprp", "ItemProperties", &[SubTable(&ITEM_PROP)]),
        key("iref", "ItemReference", &[
            DataCondition(|cx| {
                cx.set("ItemRefVersion", cx.data.ord());
                true
            }),
            SubDirectory(&SubDir { start: Some(Start::At(4)), ..SubDir::of(&ITEM_REF) }),
        ]),
        choice(text_id("keys"), &[
            info("AudioKeys", &[Condition(|cx| cx.get("MediaType") == "soun"), SubTable(&AUDIO_KEYS)]),
            info("VideoKeys", &[Condition(|cx| cx.get("MediaType") == "vide"), SubTable(&VIDEO_KEYS)]),
            info("Keys", &[SubTable(&KEYS)]),
        ]),
        choice(text_id("pitm"), &[
            info("PrimaryItemReference", &[
                StartsWith(b"\0"),
                WriteHook(|v, cx| cx.keep("PrimaryItem", unpack1("x4n", v))),
                RawConv(|v, cx| cx.keep("PrimaryItem", unpack1("x4n", v))),
            ]),
            info("PrimaryItemReference", &[
                WriteHook(|v, cx| cx.keep("PrimaryItem", unpack1("x4N", v))),
                RawConv(|v, cx| cx.keep("PrimaryItem", unpack1("x4N", v))),
            ]),
        ]),
        choice(text_id("uuid"), &[
            info("MetaVersion", &[
                StartsWith(b"\x85\xc0\xb6\x87\x82\x0f\x11\xe0\x81\x11\xf4\xce\x46\x2b\x6a\x48"),
                RawConv(|v, _| v.substr_from(0x14)),
            ]),
            info("UUID-Unknown", &[Unknown, ValueConv(uuid_unknown_value)]),
        ]),
        key("xml ", "XML", &[
            Binary,
            Protected(1),
            SubDirectory(&SubDir {
                more: &[("IgnoreProp", Data::Map(&[("NonRealTimeMeta", Data::Int(1))]))],
                ..SubDir::of(&xmp::XML)
            }),
            BlockExtract,
        ]),
    ],
    ..TableDef::new("QuickTime::Meta")
};

/// User-specific media data atoms.
pub static META_DATA: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_meta_data),
    tag_prefix: Some("MetaData"),
    tags: &[
        tag(0x0001, "Title", &[]),
        tag(0x0003, "ProductionDate", &[
            Group2("Time"),
            Permanent,
            IsWritable,
            Shift("Time"),
            DelText("0000/00/00 00:00:00"),
            ValueConv(|v, _| v.tr("/", ":", "")),
            ValueConvInv(|v, _| re!(r"^(\d{4}):(\d{2}):").replace(v, "$1/$2/")),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(0x0004, "Software", &[]),
        tag(0x0005, "Product", &[]),
        tag(0x000a, "TrackProperty", &[
            RawConv(|v, _| unpack("Nnn", v).join(" ")),
            PrintConvs(&[
                Conv::Lookup(&Lookup {
                    numbers: &[(0, "No presentation")],
                    bits: Some(&[(0, "Main track")]),
                    ..Lookup::EMPTY
                }),
                Conv::Lookup(&Lookup {
                    numbers: &[(0, "No attributes")],
                    bits: Some(&[(15, "Read only")]),
                    ..Lookup::EMPTY
                }),
                Conv::Func(|v, _| cat!["Priority ", v]),
            ]),
        ]),
        tag(0x000b, "TimeZone", &[
            Group2("Time"),
            Permanent,
            IsWritable,
            DelNumber(0),
            RawConv(|v, _| get16s(v, 0)),
            RawConvInv(|v, _| set16s(v)),
            PrintConv(|v, _| time_zone(v)),
            PrintConvInv(|_, _| {
                // (this has a mistake in ExifTool, so this tag can't be written)
                fail("Can't find string terminator \"'\" anywhere before EOF")
            }),
        ]),
        tag(0x000c, "ModifyDate", &[
            Group2("Time"),
            Permanent,
            IsWritable,
            Shift("Time"),
            DelText("0000/00/00 00:00:00"),
            ValueConv(|v, _| v.tr("/", ":", "")),
            ValueConvInv(|v, _| re!(r"^(\d{4}):(\d{2}):").replace(v, "$1/$2/")),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
    ],
    ..TableDef::new("QuickTime::MetaData")
};

/// Metabox relation.
pub static META_RELATION: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    tags: &[],
    ..TableDef::binary("QuickTime::MetaRelation")
};

/// MP4 metadata sample description box.
pub static META_SAMPLE_DESC: TableDef = TableDef {
    process: Some(process_hybrid),
    tags: &[
        tag(0x0004, "MetaFormat", &[Format("undef[4]"), RawConv(|v, cx| cx.keep("MetaFormat", v))]),
        tag(0x0008, "MetaType", &[
            FormatOf("undef", |cx| Value::from(cx.size - 8)),
            RawConv(|v, cx| cx.keep("MetaType", re!(r"(application[^\x00]+)").find(v, 1))),
        ]),
        key("btrt", "BitrateInfo", &[SubTable(&BITRATE)]),
        key("keys", "Keys", &[SubDirectory(&SubDir { process: Some(process_meta_keys), ..SubDir::of(&KEYS) })]),
    ],
    ..TableDef::new("QuickTime::MetaSampleDesc")
};

/// Movie atoms.
pub static MOVIE: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[
        key("cmov", "CompressedMovie", &[SubTable(&CMOVIE)]),
        key("gps ", "GPSDataList", &[Unknown, Binary]),
        key("htka", "HTCTrack", &[SubTable(&TRACK)]),
        key("iods", "InitialObjectDescriptor", &[Unknown, Binary]),
        key("meco", "OtherMeta", &[SubTable(&OTHER_META)]),
        key("meta", "Meta", &[SubTable(&META)]),
        key("mvhd", "MovieHeader", &[SubTable(&MOVIE_HEADER)]),
        key("trak", "Track", &[SubTable(&TRACK), CantCreate]),
        key("udta", "UserData", &[SubTable(&USER_DATA)]),
        choice(text_id("uuid"), &[
            info("UUID-USMT", &[
                StartsWith(b"\x55\x53\x4d\x54\x21\xd2\x4f\xce\xbb\x88\x69\x5c\xfa\xc9\xc7\x40"),
                SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&USER_MEDIA) }),
            ]),
            info("UUID-Canon", &[
                StartsWith(b"\x85\xc0\xb6\x87\x82\x0f\x11\xe0\x81\x11\xf4\xce\x46\x2b\x6a\x48"),
                SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&canon::UUID) }),
            ]),
            info("GarminGPS", &[
                DataCondition(|cx| {
                    cx.data.starts_with(b"\x9b\x63\x0f\x8d\x63\x74\x40\xec\x82\x04\xbc\x5f\xf5\x09\x17\x28")
                        && cx.option("ExtractEmbedded").truthy()
                }),
                SubDirectory(&SubDir { process: Some(process_garmin_gps), ..SubDir::of(&STREAM) }),
            ]),
            info("GarminGPS", &[
                StartsWith(b"\x9b\x63\x0f\x8d\x63\x74\x40\xec\x82\x04\xbc\x5f\xf5\x09\x17\x28"),
                RawConv(|v, cx| {
                    cx.warn_minor("Use the ExtractEmbedded option to decode timed Garmin GPS", 3);
                    binary(v)
                }),
            ]),
            info("UUID-Unknown", &[Unknown, ValueConv(uuid_unknown_value)]),
        ]),
    ],
    ..TableDef::new("QuickTime::Movie")
};

pub static MOVIE_FRAG_HDR: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    tags: &[tag(1, "MovieFragmentSequence", &[])],
    ..TableDef::binary("QuickTime::MovieFragHdr")
};

pub static MOVIE_FRAGMENT: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[
        key("meta", "Meta", &[SubTable(&META)]),
        key("mfhd", "MovieFragmentHeader", &[SubTable(&MOVIE_FRAG_HDR)]),
        key("traf", "TrackFragment", &[SubTable(&TRACK_FRAGMENT)]),
    ],
    ..TableDef::new("QuickTime::MovieFragment")
};

/// Movie header data block.
pub static MOVIE_HEADER: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    data_members: &[id(0), id(1), id(2), id(3), id(4)],
    tags: &[
        tag(0, "MovieHeaderVersion", &[Format("int8u"), RawConv(|v, cx| cx.keep("MovieHeaderVersion", v))]),
        tag(1, "CreateDate", &[
            Group2("Time"),
            Permanent,
            IsWritable,
            Shift("Time"),
            DelNumber(0),
            Hook(|cx| {
                if cx.get("MovieHeaderVersion").truthy() {
                    cx.format = "int64u".into();
                    cx.var_size += 4;
                }
            }),
            RawConv(|v, cx| {
                let mut v = v.clone();
                if v.truthy() {
                    let offset = (66 * 365 + 17) * 24 * 3600;
                    if v >= offset || cx.option("QuickTimeUTC").truthy() {
                        v -= offset;
                    } else if !cx.get("IsWriting").truthy() {
                        cx.warn_minor("Patched incorrect time zero for QuickTime date/time tag", 1);
                    }
                } else {
                    if cx.option("StrictDate").truthy() {
                        v = Undef;
                    }
                }
                cx.keep("CreateDate", v)
            }),
            RawConvInv(media_create_date_raw_inv),
            ValueConv(media_create_date_value),
            ValueConvInv(media_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(media_create_date_print_inv),
        ]),
        tag(2, "ModifyDate", &[
            Group2("Time"),
            Permanent,
            IsWritable,
            Shift("Time"),
            DelNumber(0),
            Hook(|cx| {
                if cx.get("MovieHeaderVersion").truthy() {
                    cx.format = "int64u".into();
                    cx.var_size += 4;
                }
            }),
            RawConv(media_create_date_raw),
            RawConvInv(media_create_date_raw_inv),
            ValueConv(media_create_date_value),
            ValueConvInv(media_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(media_create_date_print_inv),
        ]),
        tag(3, "TimeScale", &[RawConv(|v, cx| cx.keep("TimeScale", v))]),
        tag(4, "Duration", &[
            Hook(|cx| {
                if cx.get("MovieHeaderVersion").truthy() {
                    cx.format = "int64u".into();
                    cx.var_size += 4;
                }
            }),
            ValueConv(duration_value),
            PrintConv(|v, cx| if cx.get("TimeScale").truthy() { duration(v) } else { v.clone() }),
        ]),
        tag(5, "PreferredRate", &[ValueConv(|v, _| v / 0x10000)]),
        tag(6, "PreferredVolume", &[
            Format("int16u"),
            ValueConv(|v, _| v / 256),
            PrintConv(|v, _| sprintf!("%.2f%%", v * 100)),
        ]),
        tag(9, "MatrixStructure", &[
            Format("fixed32s[9]"),
            ValueConv(|v, _| v.words().map_some(&[2, 5, 8], |t| t / 0x4000).join(" ")),
        ]),
        tag(18, "PreviewTime", &[
            ValueConv(duration_value),
            PrintConv(|v, cx| if cx.get("TimeScale").truthy() { duration(v) } else { v.clone() }),
        ]),
        tag(19, "PreviewDuration", &[
            ValueConv(duration_value),
            PrintConv(|v, cx| if cx.get("TimeScale").truthy() { duration(v) } else { v.clone() }),
        ]),
        tag(20, "PosterTime", &[
            ValueConv(duration_value),
            PrintConv(|v, cx| if cx.get("TimeScale").truthy() { duration(v) } else { v.clone() }),
        ]),
        tag(21, "SelectionTime", &[
            ValueConv(duration_value),
            PrintConv(|v, cx| if cx.get("TimeScale").truthy() { duration(v) } else { v.clone() }),
        ]),
        tag(22, "SelectionDuration", &[
            ValueConv(duration_value),
            PrintConv(|v, cx| if cx.get("TimeScale").truthy() { duration(v) } else { v.clone() }),
        ]),
        tag(23, "CurrentTime", &[
            ValueConv(duration_value),
            PrintConv(|v, cx| if cx.get("TimeScale").truthy() { duration(v) } else { v.clone() }),
        ]),
        tag(24, "NextTrackID", &[]),
    ],
    ..TableDef::binary_rw("QuickTime::MovieHeader")
};

/// Nextbase tags.
pub static NEXTBASE: TableDef = TableDef {
    groups: ["", "Nextbase", "Camera"],
    process: Some(process_nextbase),
    write: Some(write_nextbase),
    tags: &[
        key("2nd Cam", "SecondCam", &[]),
        key("Alerts", "", &[]),
        key("Alexa", "", &[]),
        key("Alexa - Paired Device Name", "", &[]),
        key("Alexa - Pairing", "", &[]),
        key("Alexa - Privacy Mode", "", &[]),
        key("Alexa - Wake Word Language", "", &[]),
        key("Audio", "", &[]),
        key("Auto Power Off", "", &[]),
        key("Battery Status", "", &[]),
        key("Bluetooth MAC Address", "", &[]),
        key("Bluetooth Name", "", &[]),
        key("Country", "", &[]),
        key("Default Settings", "", &[]),
        key("Device Sounds", "", &[]),
        key("Dual Files", "", &[]),
        key("Emergency SOS", "", &[]),
        key("Exposure", "", &[]),
        key("Extreme Weather Mode", "", &[]),
        key("FCC-ID", "", &[]),
        key("Firmware", "", &[]),
        key("Firmware Version", "", &[]),
        key("Format SD Card", "", &[]),
        key("G Sensor", "", &[]),
        key("GPS Stamp", "", &[]),
        key("Image Stabilisation", "", &[]),
        key("Keep User Settings", "", &[]),
        key("Language", "", &[]),
        key("Linux", "", &[]),
        key("Model", "", &[]),
        key("Model Stamp", "", &[]),
        key("MyNextbase - Paired Device Name", "", &[]),
        key("MyNextbase - Pairing", "", &[]),
        key("NBCD", "", &[]),
        key("Number / License Plate", "", &[]),
        key("Parking Mode", "", &[]),
        key("RTOS", "", &[]),
        key("Recording History", "", &[]),
        key("Resolution", "", &[]),
        key("Reversing Camera", "", &[]),
        key("SD Card Class", "", &[]),
        key("SD Card Format", "", &[]),
        key("SD Card Manf Date", "", &[]),
        key("SD Card Manf ID", "", &[]),
        key("SD Card Model No", "", &[]),
        key("SD Card OEM ID", "", &[]),
        key("SD Card Serial No", "", &[]),
        key("SD Card Size", "", &[]),
        key("SD Card Type", "", &[]),
        key("SD Card Used Space", "", &[]),
        key("Screen Dimming", "", &[]),
        key("Screen Saver", "", &[]),
        key("Serial No", "SerialNumber", &[]),
        key("Speed Stamp", "", &[]),
        key("Speed Units", "", &[]),
        key("System Info", "", &[]),
        key("Time & Date", "TimeAndDate", &[Group2("Time")]),
        key("Time Lapse", "", &[]),
        key("Time Stamp", "VideoTimeStamp", &[]),
        key("Time Zone / DST", "", &[Group2("Time")]),
        key("Video Length", "", &[]),
        key("Wi-Fi MAC Address", "", &[]),
        key("Wi-Fi Password", "", &[]),
        key("Wi-Fi SSID", "", &[]),
        key("what3words", "What3Words", &[]),
    ],
    ..TableDef::new("QuickTime::Nextbase")
};

/// Additional metadata container.
pub static OTHER_META: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[key("mere", "MetaRelation", &[SubTable(&META_RELATION)]), key("meta", "Meta", &[SubTable(&META)])],
    ..TableDef::new("QuickTime::OtherMeta")
};

/// MP4 generic sample description box.
pub static OTHER_SAMPLE_DESC: TableDef = TableDef {
    process: Some(process_hybrid),
    tags: &[
        tag(0x0004, "OtherFormat", &[Format("undef[4]"), RawConv(|v, cx| cx.keep("MetaFormat", v))]),
        tag(0x0018, "PlaybackFrameRate", &[Condition(|cx| cx.get("MetaFormat") == "tmcd"), Format("rational64u")]),
        key("ftab", "FontTable", &[Format("undef"), ValueConv(|v, _| v.substr_from(5))]),
        key("mrld", "MarlinDictionary", &[SubTable(&gm::MRLD)]),
        key("mrlh", "MarlinHeader", &[SubTable(&gm::MRLH)]),
        key("mrlv", "MarlinValues", &[SubTable(&gm::MRLV)]),
        key("name", "OtherName", &[Format("undef"), ValueConv(|v, _| v.substr_from(4))]),
    ],
    ..TableDef::new("QuickTime::OtherSampleDesc")
};

/// Atoms in Pittasoft "free" atom.
pub static PITTASOFT: TableDef = TableDef {
    process: Some(process_mov),
    tags: &[
        key("3gf ", "AccelData", &[SubDirectory(&SubDir { process: Some(process_3gf), ..SubDir::of(&STREAM) })]),
        key("cprt", "Copyright", &[]),
        key("gps ", "GPSLog", &[
            Binary,
            RawConv(|v, cx| {
                let log = re!(r"\x00+$").replace(v, "");
                if log.len() > 0 && cx.option("ExtractEmbedded").truthy() {
                    let mut dir = DirInfo { data_pt: Some(log.to_str()), ..DirInfo::default() };
                    process_gps_log(cx, &mut dir, table("QuickTime::Stream"));
                }
                log
            }),
        ]),
        key("ptnm", "OriginalFileName", &[ValueConv(|v, _| v.substr(4, -1))]),
        key("ptrh", "", &[SubTable(&PITTASOFT)]),
        key("sttm", "StartTime", &[
            Group2("Time"),
            Format("int64u"),
            RawConv(|v, cx| cx.keep("StartTime", v)),
            ValueConv(|v, _| {
                let secs = int(v / 1000);
                cat![unix_time(&secs, false), sprintf!(".%03d", v - &secs * 1000)]
            }),
            PrintConv(print_date),
        ]),
        key("thum", "PreviewImage", &[
            Group2("Preview"),
            Binary,
            RawConv(|v, _| {
                if v.len() <= 4 {
                    return Undef;
                }
                let len = unpack1("N", v);
                if !num_ge(Value::from(v.len()), 4 + &len) {
                    return Undef;
                }
                v.substr(4, len.to_int())
            }),
        ]),
    ],
    ..TableDef::new("QuickTime::Pittasoft")
};

/// Preview data block.
pub static PREVIEW: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int16u",
    tags: &[
        tag(0, "PreviewDate", &[
            Group2("Time"),
            Permanent,
            Format("int32u"),
            IsWritable,
            Shift("Time"),
            DelNumber(0),
            RawConv(media_create_date_raw),
            RawConvInv(media_create_date_raw_inv),
            ValueConv(media_create_date_value),
            ValueConvInv(media_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(media_create_date_print_inv),
        ]),
        tag(2, "PreviewVersion", &[]),
        tag(3, "PreviewAtomType", &[Format("string[4]")]),
        tag(5, "PreviewAtomIndex", &[]),
    ],
    ..TableDef::binary_rw("QuickTime::Preview")
};

pub static PREVIEW_INFO: TableDef = TableDef {
    first_entry: Some(0),
    tags: &[tag(8, "PreviewImage", &[Group2("Preview"), Binary, FormatOf("undef", |cx| Value::from(cx.size - 8))])],
    ..TableDef::binary("QuickTime::PreviewInfo")
};

/// Profile atoms.
pub static PROFILE: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[
        key("APRF", "AudioProfile", &[SubTable(&AUDIO_PROF)]),
        key("FPRF", "FileGlobalProfile", &[SubTable(&FILE_PROF)]),
        key("OLYM", "OlympusOLYM", &[SubDirectory(&SubDir {
            byte_order: "BigEndian",
            ..SubDir::of(&olympus::OLYM)
        })]),
        key("VPRF", "VideoProfile", &[SubTable(&VIDEO_PROF)]),
    ],
    ..TableDef::new("QuickTime::Profile")
};

pub static PROTECTION_INFO: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_mov),
    tags: &[
        key("enda", "Endianness", &[
            Format("int16u"),
            PrintMap(&[(0, "Big-endian (Motorola, MM)"), (1, "Little-endian (Intel, II)")]),
        ]),
        key("frma", "OriginalFormat", &[]),
        key("schi", "SchemeInfo", &[SubTable(&SCHEME_INFO)]),
        key("schm", "SchemeType", &[SubTable(&SCHEME_TYPE)]),
    ],
    ..TableDef::new("QuickTime::ProtectionInfo")
};

pub static RVMI_GREV: TableDef = TableDef {
    groups: ["", "", "Location"],
    first_entry: Some(0),
    tags: &[
        tag(4, "GPSLatitude", &[
            Format("int32s"),
            RawConv(gps_latitude_raw),
            ValueConv(|v, _| to_degrees(&(v / 1e6).to_str(), true, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(8, "GPSLongitude", &[
            Format("int32s"),
            ValueConv(|v, _| to_degrees(&(v / 1e6).to_str(), true, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(16, "GPSSpeed", &[Format("int16s"), ValueConv(|v, _| v / 10)]),
        tag(18, "GPSTrack", &[Format("int16u"), ValueConv(|v, _| v * 2)]),
    ],
    ..TableDef::binary("QuickTime::RVMI_gReV")
};

pub static RVMI_SREV: TableDef = TableDef {
    groups: ["", "", "Location"],
    first_entry: Some(0),
    tags: &[tag(4, "GSensor", &[Format("int16s[3]"), ValueConv(|v, _| v.words().map(|t| t / 1000).join(" "))])],
    ..TableDef::binary("QuickTime::RVMI_sReV")
};

pub static RIGHTS: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_rights),
    tags: &[
        key("aver", "VersionRestrictions", &[]),
        key("medi", "MediaFlags", &[]),
        key("mode", "ModeFlags", &[]),
        key("plat", "Platform", &[]),
        key("song", "ItemID", &[]),
        key("tool", "ItemTool", &[Format("string")]),
        key("tran", "TransactionID", &[]),
        key("veID", "ItemVendorID", &[]),
    ],
    ..TableDef::new("QuickTime::Rights")
};

pub static ROT360_FLY: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        tag(1, "RotMode", &[Unknown]),
        tag(2, "SampleTime", &[
            Group2("Video"),
            Format("int64u"),
            ValueConv(|v, _| v / 1e6),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(10, "RotationXYZ", &[Format("float[3]")]),
    ],
    ..TableDef::binary("QuickTime::Rot360Fly")
};

pub static ROVE_GPS: TableDef = TableDef {
    groups: ["", "", "Location"],
    first_entry: Some(0),
    tags: &[
        tag(0, "GPSLatitude", &[
            Format("double"),
            ValueConv(|v, _| {
                let deg = int(v / 100);
                &deg + (v - &deg * 100) / 60
            }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(8, "GPSLongitude", &[
            Format("double"),
            ValueConv(|v, _| {
                let deg = int(v / 100);
                &deg + (v - &deg * 100) / 60
            }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(20, "GPSSpeed", &[Format("int16u"), ValueConv(|v, _| v * 1.852)]),
        tag(22, "GPSDateTime", &[
            Description("GPS Date/Time"),
            Group2("Time"),
            Format("int8u[6]"),
            ValueConv(|v, _| {
                let mut v = v.words();
                v[0] = &v[0] + 2000;
                sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", v)
            }),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::binary("QuickTime::RoveGPS")
};

/// MP4 sample table box.
pub static SAMPLE_TABLE: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[
        key("co64", "ChunkOffset64", &[Unknown, Binary]),
        key("cslg", "CompositionToDecodeTimelineMapping", &[Unknown, Binary]),
        key("ctts", "CompositionTimeToSample", &[Unknown, Binary]),
        key("padb", "SamplePaddingBits", &[Unknown, Binary]),
        key("sbgp", "SampleToGroup", &[Unknown, Binary]),
        key("sdtp", "IdependentAndDisposableSamples", &[Unknown, Binary]),
        key("sgpd", "SampleGroupDescription", &[Unknown, Binary]),
        key("stco", "ChunkOffset", &[Unknown, Binary]),
        key("stdp", "SampleDegradationPriority", &[Unknown, Binary]),
        key("stps", "PartialSyncSamples", &[ValueConv(|v, _| unpack("x8N*", v).join(" "))]),
        key("stsc", "SampleToChunk", &[Unknown, Binary]),
        choice(text_id("stsd"), &[
            info("AudioSampleDesc", &[
                Condition(|cx| cx.get("HandlerType").truthy() && cx.get("HandlerType") == "soun"),
                SubDirectory(&SubDir { process: Some(process_sample_desc), ..SubDir::of(&AUDIO_SAMPLE_DESC) }),
            ]),
            info("VisualSampleDesc", &[
                Condition(|cx| cx.get("HandlerType").truthy() && cx.get("HandlerType") == "vide"),
                SubDirectory(&SubDir { process: Some(process_sample_desc), ..SubDir::of(&VISUAL_SAMPLE_DESC) }),
            ]),
            info("HintSampleDesc", &[
                Condition(|cx| cx.get("HandlerType").truthy() && cx.get("HandlerType") == "hint"),
                SubDirectory(&SubDir { process: Some(process_sample_desc), ..SubDir::of(&HINT_SAMPLE_DESC) }),
            ]),
            info("MetaSampleDesc", &[
                Condition(|cx| cx.get("HandlerType").truthy() && cx.get("HandlerType") == "meta"),
                SubDirectory(&SubDir { process: Some(process_sample_desc), ..SubDir::of(&META_SAMPLE_DESC) }),
            ]),
            info("OtherSampleDesc", &[SubDirectory(&SubDir {
                process: Some(process_sample_desc),
                ..SubDir::of(&OTHER_SAMPLE_DESC)
            })]),
        ]),
        key("stsh", "ShadowSyncSampleTable", &[Unknown, Binary]),
        key("stss", "SyncSampleTable", &[Unknown, Binary]),
        key("stsz", "SampleSizes", &[Unknown, Binary]),
        choice(text_id("stts"), &[
            info("VideoFrameRate", &[
                Condition(|cx| cx.get("MediaType") == "vide"),
                Format("undef"),
                RawConv(|v, cx| calc_sample_rate(cx, &v.to_str())),
                PrintConv(|v, _| int(v * 1000 + 0.5) / 1000),
            ]),
            info("TimeToSampleTable", &[Unknown, Binary, Format("undef")]),
        ]),
        key("stz2", "CompactSampleSizes", &[Unknown, Binary]),
        key("subs", "Sub-sampleInformation", &[Unknown, Binary]),
    ],
    ..TableDef::new("QuickTime::SampleTable")
};

pub static SCHEME_INFO: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_mov),
    tags: &[
        key("cert", "Certificate", &[ValueConv(|v, _| cat!["0x", unpack1("H*", v)])]),
        key("iviv", "InitializationVector", &[ValueConv(|v, _| unpack1("H*", v))]),
        key("key ", "KeyID", &[ValueConv(|v, _| cat!["0x", unpack1("H*", v)])]),
        key("name", "UserName", &[Group2("Author")]),
        key("righ", "Rights", &[Group2("Author"), SubTable(&RIGHTS)]),
        key("user", "UserID", &[Group2("Author"), ValueConv(|v, _| cat!["0x", unpack1("H*", v)])]),
    ],
    ..TableDef::new("QuickTime::SchemeInfo")
};

/// Scheme type atom.
pub static SCHEME_TYPE: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        tag(4, "SchemeType", &[Format("undef[4]")]),
        tag(8, "SchemeVersion", &[Format("int16u")]),
        tag(10, "SchemeURL", &[FormatOf("string", |cx| Value::from(cx.size - 10))]),
    ],
    ..TableDef::binary("QuickTime::SchemeType")
};

/// Stuff seen in 'skip' atom (70mai Pro Plus+ MP4 videos, and other models)
pub static SKIP_INFO: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[
        key("thma", "ThumbnailImage", &[Group2("Preview"), Binary]),
        key("tima", "Duration", &[Priority(0), Format("int32u"), PrintConv(|v, _| duration(v))]),
        key("ver ", "Version", &[]),
    ],
    ..TableDef::new("QuickTime::SkipInfo")
};

/// Spatial audio.
pub static SPATIAL_AUDIO: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        tag(0, "SpatialAudioVersion", &[]),
        tag(1, "AmbisonicType", &[PrintMap(&[(0, "Periphonic")])]),
        tag(2, "AmbisonicOrder", &[Format("int32u")]),
        tag(6, "AmbisonicChannelOrdering", &[PrintMap(&[(0, "ACN")])]),
        tag(7, "AmbisonicNormalization", &[PrintMap(&[(0, "SN3D")])]),
        tag(8, "AmbisonicChannels", &[Format("int32u")]),
        tag(12, "AmbisonicChannelMap", &[FormatOf("int32u", |cx| cx.val[8].clone())]),
    ],
    ..TableDef::binary("QuickTime::SpatialAudio")
};

/// Stereo image info.
pub static STEREO_IMAGE: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    tags: &[
        tag(1, "StereoImageGroupID", &[]),
        tag(2, "StereoImageEntities", &[]),
        tag(3, "StereoImageLeftID", &[]),
        tag(4, "StereoImageRightID", &[]),
    ],
    ..TableDef::binary("QuickTime::StereoImage")
};

pub static STREAM: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        key("Accelerometer", "", &[]),
        key("AccelerometerData", "", &[]),
        key("AngularVelocity", "", &[]),
        key("CTMD", "CTMD", &[SubTable(&canon::CTMD)]),
        key("CameraDateTime", "", &[Group2("Time"), PrintConv(print_date)]),
        key("CameraModel", "", &[Group2("Camera")]),
        key("Car", "", &[]),
        key("DateTimeOriginal", "", &[
            Description("Date/Time Original"),
            Group2("Time"),
            PrintConv(print_date),
        ]),
        key("DateTimeStamp", "", &[Group2("Time"), PrintConv(print_date)]),
        key("Distance", "", &[PrintConv(|v, _| cat![v, " m"])]),
        key("ExposureCompensation", "", &[Group2("Camera"), PrintConv(|v, _| print_fraction(v))]),
        key("ExposureTime", "", &[Group2("Camera"), PrintConv(|v, _| print_exposure_time(v))]),
        key("FNumber", "", &[Group2("Camera"), PrintConv(|v, _| print_f_number(v))]),
        key("FrameNumber", "", &[Group2("Video")]),
        key("GPSAltitude", "", &[PrintConv(|v, _| cat![sprintf!("%.4f", v) + 0, " m"])]),
        key("GPSDOP", "", &[Description("GPS Dilution Of Precision")]),
        key("GPSDateTime", "", &[
            Description("GPS Date/Time"),
            Group2("Time"),
            RawConv(|v, cx| {
                cx.set("FoundGPSDateTime", 1);
                v.clone()
            }),
            PrintConv(print_date),
        ]),
        key("GPSLatitude", "", &[
            RawConv(gps_latitude_raw),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        key("GPSLatitude2", "", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N")))]),
        key("GPSLongitude", "", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E")))]),
        key("GPSLongitude2", "", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E")))]),
        key("GPSSatellites", "", &[]),
        key("GPSSpeed", "", &[PrintConv(|v, _| sprintf!("%.4f", v) + 0)]),
        key("GPSSpeedRef", "", &[PrintText(&[("K", "km/h"), ("M", "mph"), ("N", "knots")])]),
        key("GPSTimeStamp", "", &[Group2("Time"), PrintConv(|v, _| print_time_stamp(&v.to_str()).into())]),
        key("GPSTrack", "", &[PrintConv(|v, _| sprintf!("%.4f", v) + 0)]),
        key("GPSTrackRef", "", &[PrintText(&[("M", "Magnetic North"), ("T", "True North")])]),
        key("GSensor", "", &[]),
        key("INSV", "", &[Group0("Trailer"), Group1("Insta360"), SubTable(&INSV_MAKER_NOTES)]),
        key("ISO", "", &[Group2("Camera")]),
        key("JPEG", "JpgFromRaw", &[Group2("Preview"), RawConv(|v, cx| cx.valid_image(v))]),
        key("KiloCalories", "", &[Group2("Other")]),
        key("MagneticVariation", "", &[]),
        choice(text_id("RVMI"), &[
            info("RVMI_gReV", &[
                StartsWith(b"gReV"),
                SubDirectory(&SubDir { byte_order: "Little-endian", ..SubDir::of(&RVMI_GREV) }),
            ]),
            info("RVMI_sReV", &[
                StartsWith(b"sReV"),
                SubDirectory(&SubDir { byte_order: "Little-endian", ..SubDir::of(&RVMI_SREV) }),
            ]),
        ]),
        key("RawGSensor", "", &[ValueConv(|v, _| v.words().map(|t| t / 1000).join(" "))]),
        key("SampleDateTime", "", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time_digits(v, false, -6)),
            PrintConv(print_date),
        ]),
        key("SampleDuration", "", &[Group2("Video"), PrintConv(|v, _| duration(v))]),
        key("SampleTime", "", &[Group2("Video"), PrintConv(|v, _| duration(v))]),
        key("Text", "", &[Group2("Other")]),
        key("TimeCode", "", &[Group2("Video")]),
        key("Unknown00", "", &[Unknown]),
        key("Unknown01", "", &[Unknown]),
        key("Unknown02", "", &[Unknown]),
        key("Unknown03", "", &[Unknown]),
        key("UserLabel", "", &[Group2("Other")]),
        key("VerticalSpeed", "", &[PrintConv(|v, _| cat![v, " m/s"])]),
        key("VideoTimeStamp", "", &[Group2("Video")]),
        choice(text_id("camm"), &[
            info("camm0", &[
                DataCondition(|cx| re!(r"(?s)^..\x00\x00").is_match(cx.data)),
                SubDirectory(&SubDir { byte_order: "Little-Endian", ..SubDir::of(&CAMM0) }),
            ]),
            info("camm1", &[
                DataCondition(|cx| re!(r"(?s)^..\x01\x00").is_match(cx.data)),
                SubDirectory(&SubDir { byte_order: "Little-Endian", ..SubDir::of(&CAMM1) }),
            ]),
            info("camm2", &[
                DataCondition(|cx| re!(r"(?s)^..\x02\x00").is_match(cx.data)),
                SubDirectory(&SubDir { byte_order: "Little-Endian", ..SubDir::of(&CAMM2) }),
            ]),
            info("camm3", &[
                DataCondition(|cx| re!(r"(?s)^..\x03\x00").is_match(cx.data)),
                SubDirectory(&SubDir { byte_order: "Little-Endian", ..SubDir::of(&CAMM3) }),
            ]),
            info("camm4", &[
                DataCondition(|cx| re!(r"(?s)^..\x04\x00").is_match(cx.data)),
                SubDirectory(&SubDir { byte_order: "Little-Endian", ..SubDir::of(&CAMM4) }),
            ]),
            info("camm5", &[
                DataCondition(|cx| re!(r"(?s)^..\x05\x00").is_match(cx.data)),
                SubDirectory(&SubDir { byte_order: "Little-Endian", ..SubDir::of(&CAMM5) }),
            ]),
            info("camm6", &[
                DataCondition(|cx| re!(r"(?s)^..\x06\x00").is_match(cx.data)),
                SubDirectory(&SubDir { byte_order: "Little-Endian", ..SubDir::of(&CAMM6) }),
            ]),
            info("camm7", &[
                DataCondition(|cx| re!(r"(?s)^..\x07\x00").is_match(cx.data)),
                SubDirectory(&SubDir { byte_order: "Little-Endian", ..SubDir::of(&CAMM7) }),
            ]),
        ]),
        key("dbgi", "DJIDebug", &[Set("Unknown", Data::Int(2)), SubTable(&dji::PROTOBUF)]),
        key("djmd", "DJIMetadata", &[SubTable(&dji::PROTOBUF)]),
        key("fdsc", "fdsc", &[StartsWith(b"GPRO"), SubTable(&gopro::FDSC)]),
        choice(text_id("gpmd"), &[
            info("gpmd_Kingslim", &[
                DataCondition(|cx| re!(r"(?s)^.{21}\x00\x00\x00A[NS][EW]").is_match(cx.data)),
                SubDirectory(&SubDir { process: Some(process_free_gps), ..SubDir::of(&STREAM) }),
            ]),
            info("gpmd_Rove", &[
                StartsWith(b"\x00\x00\xf2\xe1\xf0\xee\x54\x54"),
                SubDirectory(&SubDir { process: Some(process_subtitles), ..SubDir::of(&STREAM) }),
            ]),
            info("gpmd_FMAS", &[
                StartsWith(b"FMAS\0\0\0\0"),
                SubDirectory(&SubDir { process: Some(process_fmas), ..SubDir::of(&STREAM) }),
            ]),
            info("gpmd_Wolfbox", &[
                DataCondition(|cx| re!(r"(?s)^.{136}(0{16}[A-Z]{4}|https://www.redtiger\x00)").is_match(cx.data)),
                SubDirectory(&SubDir { process: Some(process_wolfbox), ..SubDir::of(&STREAM) }),
            ]),
            info("gpmd_GoPro", &[SubTable(&gopro::GPMF)]),
        ]),
        key("marl", "marl", &[SubTable(&gm::MARL)]),
        key("mebx", "mebx", &[SubDirectory(&SubDir { process: Some(process_mebx), ..SubDir::of(&KEYS) })]),
        key("mett", "mett", &[SubTable(&parrot::METT)]),
        key("rtmd", "rtmd", &[SubTable(&sony::RTMD)]),
        choice(text_id("ssmd"), &[
            info("RoveGPS", &[
                DataCondition(|cx| cx.data.len() == 32 && !cx.data.starts_with(b"\x00\x00\xe0\xff\xff\xff\xef\x41")),
                SubDirectory(&SubDir { byte_order: "Little-Endian", ..SubDir::of(&ROVE_GPS) }),
            ]),
            info("Accelerometer", &[
                DataCondition(|cx| cx.data.len() == 12),
                Format("float"),
                ByteOrder("Little-Endian"),
            ]),
            info("PreviewImage", &[
                StartsWith(b"\xff\xd8\xff"),
                Group2("Preview"),
                RawConv(|v, cx| cx.valid_image(v)),
            ]),
        ]),
        key("text", "PreviewInfo", &[
            DataCondition(|cx| {
                cx.data.len() > 12
                    && num_eq(get32u(cx.data, 4), Value::from(cx.data.len()))
                    && re!(r"(?s)^.{8}\xff\xd8\xff").is_match(cx.data)
            }),
            SubTable(&PREVIEW_INFO),
        ]),
        key("tx3g", "tx3g", &[SubTable(&TX3G)]),
    ],
    ..TableDef::new("QuickTime::Stream")
};

/// TimeCode media info.
pub static TC_MEDIA_INFO: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        tag(4, "TextFont", &[Format("int16u"), PrintMap(&[(0, "System")])]),
        tag(6, "TextFace", &[
            Format("int16u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "Plain")],
                bits: Some(&[
                    (0, "Bold"),
                    (1, "Italic"),
                    (2, "Underline"),
                    (3, "Outline"),
                    (4, "Shadow"),
                    (5, "Condense"),
                    (6, "Extend"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(8, "TextSize", &[Format("int16u")]),
        tag(12, "TextColor", &[Format("int16u[3]")]),
        tag(18, "BackgroundColor", &[Format("int16u[3]")]),
        tag(24, "FontName", &[
            Format("pstring"),
            ValueConv(|v, cx| cx.decode_text(v, cx.option("CharsetQuickTime"))),
        ]),
    ],
    ..TableDef::binary("QuickTime::TCMediaInfo")
};

pub static TAGS360_FLY: TableDef = TableDef {
    process: Some(process_360fly),
    tags: &[
        tag(0x0001, "Accel360Fly", &[SubTable(&ACCEL360_FLY)]),
        tag(0x0002, "Gyro360Fly", &[SubTable(&GYRO360_FLY)]),
        tag(0x0003, "Mag360Fly", &[SubTable(&MAG360_FLY)]),
        tag(0x0005, "GPS360Fly", &[SubTable(&GPS360_FLY)]),
        tag(0x0006, "Rot360Fly", &[SubTable(&ROT360_FLY)]),
        tag(0x00fa, "Fusion360Fly", &[SubTable(&FUSION360_FLY)]),
    ],
    ..TableDef::new("QuickTime::Tags360Fly")
};

/// TimeCode header.
pub static TIME_CODE: TableDef = TableDef {
    process: Some(process_mov),
    tags: &[key("tcmi", "TCMediaInfo", &[SubTable(&TC_MEDIA_INFO)])],
    ..TableDef::new("QuickTime::TimeCode")
};

/// TomTom Bandit Action Cam metadata.
pub static TOM_TOM: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[
        key("TTAD", "TomTomAD", &[SubDirectory(&SubDir { process: Some(process_ttad), ..SubDir::of(&STREAM) })]),
        key("TTHL", "TomTomHL", &[Unknown, Binary]),
        key("TTID", "TomTomID", &[ValueConv(|v, _| unpack1("x4H*", v))]),
        key("TTVD", "TomTomVD", &[IsList, ValueConv(|v, _| re!(r"[\x20-\x7e]+").find_all(v).join(" "))]),
        key("TTVI", "TomTomVI", &[Unknown, Format("int32u")]),
    ],
    ..TableDef::new("QuickTime::TomTom")
};

/// Track atoms.
pub static TRACK: TableDef = TableDef {
    groups: ["", "Track#", "Video"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[
        key("mdia", "Media", &[SubTable(&MEDIA)]),
        key("meco", "OtherMeta", &[SubTable(&OTHER_META)]),
        key("meta", "Meta", &[SubTable(&META)]),
        key("tapt", "TrackAperture", &[SubTable(&TRACK_APERTURE)]),
        key("tkhd", "TrackHeader", &[SubTable(&TRACK_HEADER)]),
        key("tref", "TrackRef", &[SubTable(&TRACK_REF)]),
        key("udta", "UserData", &[SubTable(&USER_DATA)]),
        choice(text_id("uuid"), &[
            info("UUID-USMT", &[
                StartsWith(b"\x55\x53\x4d\x54\x21\xd2\x4f\xce\xbb\x88\x69\x5c\xfa\xc9\xc7\x40"),
                SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&USER_MEDIA) }),
            ]),
            info("SphericalVideoXML", &[
                StartsWith(b"\xff\xcc\x82\x63\xf8\x55\x4a\x93\x88\x14\x58\x7a\x02\x52\x1f\xdd"),
                WriteGroup("GSpherical"),
                SubDirectory(&SubDir {
                    start: Some(Start::At(16)),
                    process: Some(process_gspherical),
                    write: Some(write_gspherical),
                    ..SubDir::of(&xmp::MAIN)
                }),
                MediaType("vide"),
            ]),
            info("UUID-Unknown", &[Unknown, ValueConv(uuid_unknown_value)]),
        ]),
    ],
    ..TableDef::new("QuickTime::Track")
};

/// Track aperture mode dimensions atoms.
pub static TRACK_APERTURE: TableDef = TableDef {
    groups: ["", "Track#", "Video"],
    process: Some(process_mov),
    tags: &[
        key("clef", "CleanApertureDimensions", &[
            Format("fixed32u"),
            Count(3),
            ValueConv(|v, _| re!("^.*? ").replace(v, "")),
            PrintConv(|v, _| v.tr(" ", "x", "")),
        ]),
        key("enof", "EncodedPixelsDimensions", &[
            Format("fixed32u"),
            Count(3),
            ValueConv(|v, _| re!("^.*? ").replace(v, "")),
            PrintConv(|v, _| v.tr(" ", "x", "")),
        ]),
        key("prof", "ProductionApertureDimensions", &[
            Format("fixed32u"),
            Count(3),
            ValueConv(|v, _| re!("^.*? ").replace(v, "")),
            PrintConv(|v, _| v.tr(" ", "x", "")),
        ]),
    ],
    ..TableDef::new("QuickTime::TrackAperture")
};

pub static TRACK_FRAGMENT: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    tags: &[key("meta", "Meta", &[SubTable(&META)])],
    ..TableDef::new("QuickTime::TrackFragment")
};

/// Track header data block.
pub static TRACK_HEADER: TableDef = TableDef {
    groups: ["", "Track#", "Video"],
    format: "int32u",
    data_members: &[id(0), id(1), id(2), id(5), id(7)],
    tags: &[
        tag(0, "TrackHeaderVersion", &[
            Priority(0),
            Format("int8u"),
            RawConv(|v, cx| cx.keep("TrackHeaderVersion", v)),
        ]),
        tag(1, "TrackCreateDate", &[
            Group2("Time"),
            Permanent,
            Priority(0),
            IsWritable,
            Shift("Time"),
            DelNumber(0),
            Hook(|cx| {
                if cx.get("TrackHeaderVersion").truthy() {
                    cx.format = "int64u".into();
                    cx.var_size += 4;
                }
            }),
            RawConv(media_create_date_raw),
            RawConvInv(media_create_date_raw_inv),
            ValueConv(media_create_date_value),
            ValueConvInv(media_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(media_create_date_print_inv),
        ]),
        tag(2, "TrackModifyDate", &[
            Group2("Time"),
            Permanent,
            Priority(0),
            IsWritable,
            Shift("Time"),
            DelNumber(0),
            Hook(|cx| {
                if cx.get("TrackHeaderVersion").truthy() {
                    cx.format = "int64u".into();
                    cx.var_size += 4;
                }
            }),
            RawConv(media_create_date_raw),
            RawConvInv(media_create_date_raw_inv),
            ValueConv(media_create_date_value),
            ValueConvInv(media_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(media_create_date_print_inv),
        ]),
        tag(3, "TrackID", &[Priority(0)]),
        tag(5, "TrackDuration", &[
            Priority(0),
            Hook(|cx| {
                if cx.get("TrackHeaderVersion").truthy() {
                    cx.format = "int64u".into();
                    cx.var_size += 4;
                }
            }),
            ValueConv(duration_value),
            PrintConv(|v, cx| if cx.get("TimeScale").truthy() { duration(v) } else { v.clone() }),
        ]),
        tag(7, "ImageSizeLookahead", &[
            Hidden,
            Format("int32u[14]"),
            RawConv(|v, cx| {
                cx.set("ImageSizeLookahead", v);
                Undef
            }),
        ]),
        tag(8, "TrackLayer", &[Priority(0), Format("int16u")]),
        tag(9, "TrackVolume", &[
            Priority(0),
            Format("int16u"),
            ValueConv(|v, _| v / 256),
            PrintConv(|v, _| sprintf!("%.2f%%", v * 100)),
        ]),
        tag(10, "MatrixStructure", &[
            Permanent,
            Protected(1),
            Format("fixed32s[9]"),
            IsWritable,
            RawConvInv(|v, cx| get_matrix_structure(cx, &v.to_str()).into()),
            ValueConv(|v, _| v.words().map_some(&[2, 5, 8], |t| t / 0x4000).join(" ")),
            ValueConvInv(|v, _| v.words().map_some(&[2, 5, 8], |t| t * 0x4000).join(" ")),
        ]),
        tag(19, "ImageWidth", &[Priority(0), RawConv(|v, _| fix_wrong_format(v))]),
        tag(20, "ImageHeight", &[Priority(0), RawConv(|v, _| fix_wrong_format(v))]),
    ],
    ..TableDef::binary_rw("QuickTime::TrackHeader")
};

/// Track reference atoms.
pub static TRACK_REF: TableDef = TableDef {
    groups: ["", "Track#", "Video"],
    process: Some(process_mov),
    tags: &[
        key("cdsc", "ContentDescribes", &[Format("int32u"), PrintConv(|v, _| cat!["Track ", v])]),
        key("chap", "ChapterListTrackID", &[Format("int32u")]),
        key("clcp", "ClosedCaptionTrack", &[Format("int32u")]),
        key("fall", "AlternateFormatTrack", &[Format("int32u")]),
        key("folw", "SubtitleTrack", &[Format("int32u")]),
        key("forc", "ForcedSubtitleTrack", &[Format("int32u")]),
        key("mpod", "ElementaryStreamTrack", &[Format("int32u"), ValueConv(|v, _| re!("^1 ").replace(v, ""))]),
        key("scpt", "TranscriptTrack", &[Format("int32u")]),
        key("ssrc", "Non-primarySourceTrack", &[Format("int32u")]),
        key("sync", "SyncronizedTrack", &[Format("int32u")]),
        key("tmcd", "TimecodeTrack", &[Format("int32u")]),
    ],
    ..TableDef::new("QuickTime::TrackRef")
};

/// User data atoms.
pub static USER_DATA: TableDef = TableDef {
    groups: ["", "UserData", "Video"],
    process: Some(process_mov),
    write: Some(write_quicktime),
    check: Some(check_qt_value),
    lang_info: Some(lang_info),
    format: "string",
    writable: "1",
    write_group: "UserData",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("@day", "ContentCreateDate", &[
            Group2("Time"),
            Avoid,
            Shift("Time"),
            NotPreferred,
            ValueConv(content_create_date_value),
            ValueConvInv(content_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(true), false)),
        ]),
        key("@mak", "Make", &[Avoid, NotPreferred]),
        key("@mod", "Model", &[Avoid, NotPreferred]),
        key("@sec", "SamsungSec", &[SubTable(&samsung::SEC), Preferred]),
        key("@swr", "SoftwareVersion", &[Avoid, NotPreferred]),
        key("@xyz", "GPSCoordinates", &[
            Group2("Location"),
            Avoid,
            NotPreferred,
            ValueConv(|v, _| convert_iso6709(&v.to_str()).into()),
            ValueConvInv(|v, _| conv_inv_iso6709(&v.to_str()).into()),
            PrintConv(|v, cx| print_gps_coordinates(cx, &v.to_str()).into()),
            PrintConvInv(|v, _| print_inv_gps_coordinates(&v.to_str()).into()),
        ]),
        key("AllF", "PlayAllFrames", &[Format("int8u"), Preferred]),
        key("CAME", "SerialNumberHash", &[
            Description("Camera Serial Number Hash"),
            Preferred,
            ValueConv(|v, _| unpack1("H*", v)),
            ValueConvInv(|v, _| pack!("H*", v)),
        ]),
        key("CNCV", "CompressorVersion", &[Format("string"), Preferred]),
        key("CNFV", "FirmwareVersion", &[Format("string"), Preferred]),
        key("CNMN", "Model", &[Description("Camera Model Name"), Avoid, Format("string"), NotPreferred]),
        key("CNOP", "CanonCNOP", &[SubTable(&canon::CNOP), Preferred]),
        key("CNTH", "CanonCNTH", &[SubTable(&canon::CNTH), Preferred]),
        key("DcMD", "KodakDcMD", &[SubTable(&kodak::DC_MD), Preferred]),
        key("FFMV", "FujiFilmFFMV", &[SubTable(&fujifilm::FFMV), Preferred]),
        key("FIRM", "FirmwareVersion", &[Avoid, NotPreferred]),
        key("FOV\0", "FieldOfView", &[Preferred]),
        key("GPMF", "GoProGPMF", &[SubTable(&gopro::GPMF), Preferred]),
        key("GoPr", "GoProType", &[Preferred]),
        key("INFO", "SamsungINFO", &[SubTable(&samsung::INFO), Preferred]),
        key("LEIC", "LeicaLEIC", &[SubTable(&panasonic::PANA), Preferred]),
        key("LENS", "LensSerialNumber", &[Preferred]),
        key("LOOP", "LoopStyle", &[Format("int32u"), Preferred, PrintMap(&[(1, "Normal"), (2, "Palindromic")])]),
        key("Lvlm", "LevelMeter", &[Unknown, Format("rational64s"), Preferred]),
        key("MMA0", "MinoltaMMA0", &[SubTable(&minolta::MMA), Preferred]),
        key("MMA1", "MinoltaMMA1", &[SubTable(&minolta::MMA), Preferred]),
        key("MUID", "MediaUID", &[Preferred, ValueConv(|v, _| unpack1("H*", v))]),
        key("MVTG", "FujiFilmMVTG", &[
            SubDirectory(&SubDir {
                dir_name: "IFD0",
                start: Some(Start::At(16)),
                base: Some(Base::Start(0)),
                byte_order: "LittleEndian",
                process: Some(process_exif),
                ..SubDir::of(&exif::MAIN)
            }),
            Preferred,
        ]),
        key("NCDT", "NikonNCDT", &[SubTable(&nikon::NCDT), Preferred]),
        key("PANA", "PanasonicPANA", &[SubTable(&panasonic::PANA), Preferred]),
        key("PENT", "PentaxPENT", &[
            SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&pentax::PENT) }),
            Preferred,
        ]),
        choice(text_id("PXMN"), &[
            info("MakerNotePentax5b", &[
                StartsWith(b"PENTAX \0MM"),
                SubDirectory(&SubDir {
                    start: Some(Start::At(10)),
                    base: Some(Base::Start(-10)),
                    byte_order: "BigEndian",
                    process: Some(process_exif),
                    ..SubDir::of(&pentax::MAIN)
                }),
            ]),
            info("MakerNotePentax5c", &[
                StartsWith(b"PENTAX \0II"),
                SubDirectory(&SubDir {
                    start: Some(Start::At(10)),
                    base: Some(Base::Start(-10)),
                    byte_order: "LittleEndian",
                    process: Some(process_exif),
                    ..SubDir::of(&pentax::MAIN)
                }),
            ]),
            info("MakerNoteRicohPentax2", &[
                StartsWith(b"RICOH\0II"),
                SubDirectory(&SubDir {
                    start: Some(Start::At(8)),
                    base: Some(Base::Start(-8)),
                    byte_order: "LittleEndian",
                    process: Some(process_exif),
                    ..SubDir::of(&pentax::MAIN)
                }),
            ]),
            info("MakerNoteRicohPentax3", &[
                StartsWith(b"RICOH\0MM"),
                SubDirectory(&SubDir {
                    start: Some(Start::At(8)),
                    base: Some(Base::Start(-8)),
                    byte_order: "BigEndian",
                    process: Some(process_exif),
                    ..SubDir::of(&pentax::MAIN)
                }),
            ]),
            info("MakerNotePentaxUnknown", &[Binary]),
        ]),
        key("PXTH", "PentaxPreview", &[SubTable(&pentax::PXTH), Preferred]),
        key("QVMI", "CasioQVMI", &[
            SubDirectory(&SubDir {
                dir_name: "IFD0",
                start: Some(Start::At(10)),
                byte_order: "BigEndian",
                process: Some(process_exif),
                more: &[("Multi", Data::Int(0))],
                ..SubDir::of(&exif::MAIN)
            }),
            Preferred,
        ]),
        key("RDTA", "RicohRDTA", &[SubTable(&ricoh::RDTA), Preferred]),
        key("RDTB", "RicohRDTB", &[SubTable(&ricoh::RDTB), Preferred]),
        key("RDTC", "RicohRDTC", &[SubTable(&ricoh::RDTC), Preferred]),
        key("RDTG", "RicohRDTG", &[SubTable(&ricoh::RDTG), Preferred]),
        key("RDTL", "RicohRDTL", &[SubTable(&ricoh::RDTL), Preferred]),
        key("RICO", "RicohInfo", &[
            DataCondition(|cx| re!(r"(?s)^\xff\xe1..Exif\x00\x00").is_match(cx.data)),
            SubDirectory(&SubDir { process: Some(process_jpeg_sub), ..SubDir::of(&jpeg::MAIN) }),
            Preferred,
        ]),
        key("RMKN", "RicohRMKN", &[
            SubDirectory(&SubDir { process: Some(tiff::process_exif), ..SubDir::of(&exif::MAIN) }),
            Preferred,
        ]),
        key("RTHU", "PreviewImage", &[Group2("Preview"), NotWritable, RawConv(|v, cx| cx.valid_image(v))]),
        key("SDLN", "PlayMode", &[Preferred]),
        choice(text_id("SIGM"), &[
            info("SigmaEXIF", &[
                DataCondition(|cx| re!(r"^(II\x2a\x00|MM\x00\x2a)").is_match(cx.data)),
                SubDirectory(&SubDir { process: Some(tiff::process_exif), ..SubDir::of(&exif::MAIN) }),
            ]),
            info("PreviewImage", &[
                DataCondition(|cx| {
                    cx.data.len() > 0x20 && num_eq(Value::from(cx.data.len()), unpack1("x6V", cx.data) + 0x20)
                }),
                Group2("Preview"),
                SetBase,
                RawConv(|v, cx| {
                    let image = cx.valid_image(&v.substr_from(0x20));
                    if image.truthy() {
                        cx.base += 0x20;
                        cx.read_embedded(&image);
                    }
                    image
                }),
            ]),
        ]),
        key("SNum", "SerialNumber", &[Group2("Camera"), Avoid, NotPreferred]),
        key("SelO", "PlaySelection", &[Format("int8u"), Preferred]),
        choice(text_id("TAGS"), &[
            info("FujiFilmTags", &[
                StartsWith(b"FUJIFILM DIGITAL CAMERA\0"),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&fujifilm::MOV) }),
            ]),
            info("KodakTags", &[
                StartsWith(b"EASTMAN KODAK COMPANY"),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&kodak::MOV) }),
            ]),
            info("KonicaMinoltaTags", &[
                StartsWith(b"KONICA MINOLTA DIGITAL CAMERA"),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&minolta::MOV1) }),
            ]),
            info("MinoltaTags", &[
                StartsWith(b"MINOLTA DIGITAL CAMERA"),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&minolta::MOV2) }),
            ]),
            info("NikonTags", &[
                StartsWith(b"NIKON DIGITAL CAMERA\0"),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&nikon::MOV) }),
            ]),
            info("OlympusTags1", &[
                DataCondition(|cx| re!(r"(?s)^OLYMPUS DIGITAL CAMERA\x00.{9}\x01\x00").is_match(cx.data)),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&olympus::MOV1) }),
            ]),
            info("OlympusTags2", &[
                DataCondition(|cx| {
                    cx.data.starts_with("OLYMPUS DIGITAL CAMERA")
                        && !re!(r"(?s)^OLYMPUS DIGITAL CAMERA\x00.{21}\x0a\x00{3}").is_match(cx.data)
                }),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&olympus::MOV2) }),
            ]),
            info("OlympusTags3", &[
                StartsWith(b"OLYMPUS DIGITAL CAMERA\0"),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&olympus::MP4) }),
            ]),
            info("OlympusTags4", &[
                DataCondition(|cx| re!(r"(?s)^.{16}OLYM\x00").is_match(cx.data)),
                SubDirectory(&SubDir { start: Some(Start::At(12)), ..SubDir::of(&olympus::MOV3) }),
            ]),
            info("PentaxTags", &[
                StartsWith(b"PENTAX DIGITAL CAMERA\0"),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&pentax::MOV) }),
            ]),
            info("SamsungTags", &[
                StartsWith(b"SAMSUNG DIGITAL CAMERA\0"),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&samsung::MP4) }),
            ]),
            info("SanyoMOV", &[
                DataCondition(|cx| cx.data.starts_with("SANYO DIGITAL CAMERA\0") && cx.get("FileType") == "MOV"),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&sanyo::MOV) }),
            ]),
            info("SanyoMP4", &[
                DataCondition(|cx| cx.data.starts_with("SANYO DIGITAL CAMERA\0") && cx.get("FileType") == "MP4"),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&sanyo::MP4) }),
            ]),
            info("UnknownTags", &[Unknown, Binary]),
        ]),
        key("TTMD", "TomTomMetaData", &[SubTable(&TOM_TOM), Preferred]),
        key("WLOC", "WindowLocation", &[Format("int16u"), Preferred]),
        key("XMP_", "XMP", &[WriteGroup("XMP"), SubTable(&xmp::MAIN), Preferred]),
        key("Xtra", "MicrosoftXtra", &[
            WriteGroup("Microsoft"),
            SubDirectory(&SubDir { dir_name: "Microsoft", ..SubDir::of(&microsoft::XTRA) }),
            Preferred,
        ]),
        key("_cx_", "CX", &[Unknown, Format("rational64s"), Preferred]),
        key("_cy_", "CY", &[Unknown, Format("rational64s"), Preferred]),
        key("_yaw", "Yaw", &[Avoid, Format("rational64s"), NotPreferred]),
        key("adzc", "Unknown_adzc", &[Unknown, Hidden, TextOffset(6), Preferred]),
        key("adze", "Unknown_adze", &[Unknown, Hidden, TextOffset(6), Preferred]),
        key("adzm", "Unknown_adzm", &[Unknown, Hidden, TextOffset(6), Preferred]),
        key("albm", "Album", &[Avoid, TextOffset(6), NotPreferred]),
        key("albr", "AlbumArtist", &[Group2("Author")]),
        key("angl", "CameraAngle", &[Format("string"), Preferred]),
        key("apmd", "ApertureMode", &[Format("undef"), Preferred]),
        key("auth", "Author", &[Group2("Author"), Avoid, TextOffset(6), NotPreferred]),
        key("btec", "GlamourSettings", &[SubTable(&dji::GLAMOUR), Preferred]),
        key("ccid", "ContentID", &[Preferred]),
        key("cdis", "ContentDistributorID", &[Preferred]),
        key("chpl", "ChapterList", &[
            Preferred,
            ValueConv(|v, _| convert_chapter_list(&v.to_str())),
            PrintConv(|v, _| print_chapter(v)),
        ]),
        key("clfn", "ClipFileName", &[Format("string"), Preferred]),
        key("clid", "ClipID", &[Format("string"), Preferred]),
        key("clsf", "Classification", &[
            Avoid,
            Writable("undef"),
            TextOffset(12),
            NotPreferred,
            ValueConv(|v, _| {
                re!("^(.{4})(.{2})").replace(v, |c: &Groups| cat![
                    "Entity=",
                    c[1],
                    " Index=",
                    unpack1("n", &c[2]),
                    " ",
                ])
            }),
            ValueConvInv(|v, _| {
                re!(r"(?i)Entity=(.{4}) Index=(\d+) ?").replace(v, |c: &Groups| cat![c[1], pack!("n", c[2])])
            }),
        ]),
        key("cmid", "CameraID", &[Format("string"), Preferred]),
        key("cmnm", "Model", &[Description("Camera Model Name"), Avoid, Format("string"), NotPreferred]),
        key("coll", "CollectionName", &[Avoid, TextOffset(6), NotPreferred]),
        key("cprt", "Copyright", &[Group2("Author"), Avoid, TextOffset(6), NotPreferred]),
        key("cver", "CodeVersion", &[Preferred]),
        key("cvru", "CoverURI", &[Preferred]),
        key("date", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Shift("Time"),
            Preferred,
            ValueConv(content_create_date_value),
            ValueConvInv(content_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(true), false)),
        ]),
        key("dscp", "Description", &[Avoid, TextOffset(6), NotPreferred]),
        key("finm", "OriginalFileName", &[NotWritable, Preferred]),
        key("fsid", "OriginalFilePath", &[Preferred]),
        key("gnre", "Genre", &[Avoid, TextOffset(6), NotPreferred]),
        key("hinf", "HintTrackInfo", &[SubTable(&HINT_TRACK_INFO), Preferred]),
        key("hinv", "HintVersion", &[Preferred]),
        key("hnti", "HintInfo", &[SubTable(&HINT_INFO), Preferred]),
        key("htcb", "HTCBinary", &[SubTable(&HTC_BINARY), Preferred]),
        key("icnu", "IconURI", &[Preferred]),
        key("infi", "CameraInfo", &[SubTable(&NEXTBASE)]),
        key("info", "FirmwareVersion", &[Preferred]),
        key("infu", "InfoURL", &[Preferred]),
        key("kgtt", "TrackType", &[TextOffset(4), Preferred]),
        key("kywd", "Keywords", &[NotWritable, Preferred, RawConv(keywords)]),
        key("loci", "LocationInformation", &[
            Group2("Location"),
            Avoid,
            Writable("undef"),
            TextOffset(6),
            NoDecode,
            NotPreferred,
            RawConv(location),
            RawConvInv(location_inv),
        ]),
        key("lrcu", "LyricsURI", &[Preferred]),
        key("lvlm", "LevelMeter", &[Unknown, Format("rational64s"), Preferred]),
        key("manu", "Make", &[
            Avoid,
            NotWritable,
            NotPreferred,
            RawConv(|v, _| {
                let v = re!(r"(?s)^\x00{4}..").replace(v, "");
                re!(r"\x00.*").replace(&v, "")
            }),
        ]),
        key("mcvr", "PreviewImage", &[Group2("Preview"), Binary]),
        key("meta", "Meta", &[SubDirectory(&SubDir { start: Some(Start::At(4)), ..SubDir::of(&META) }), Preferred]),
        key("modl", "Model", &[
            Description("Camera Model Name"),
            Avoid,
            NotWritable,
            NotPreferred,
            RawConv(|v, _| {
                let v = re!(r"(?s)^\x00{4}..").replace(v, "");
                re!(r"\x00.*").replace(&v, "")
            }),
        ]),
        key("nail", "ThumbnailTIFF", &[
            Group2("Preview"),
            Binary,
            NotWritable,
            Preferred,
            RawConv(|v, _| {
                if v.len() < 8 {
                    return Undef;
                }
                let [width, height] = unpack("NN", v).array().map(|n: Value| n.to_int());
                let size = width.saturating_mul(height);
                if (v.len() as i64) - 8 < size {
                    return Undef;
                }
                cat![make_tiff_header(width, height, 1, 8, None, None), v.substr(8, size)]
            }),
        ]),
        key("name", "Name", &[Preferred]),
        key("nbpl", "Unknown_nbpl", &[Unknown, Hidden, Preferred]),
        key("perf", "Performer", &[Avoid, TextOffset(6), NotPreferred]),
        key("pmcc", "GarminSettings", &[
            Preferred,
            ValueConv(|v, _| v.substr_from(4)),
            ValueConvInv(|v, _| cat!["\0\0\0\x01", v]),
        ]),
        key("pose", "pose", &[SubTable(&kodak::POSE), Preferred]),
        key("ptch", "Pitch", &[Avoid, Format("rational64s"), NotPreferred]),
        key("ptv ", "PrintToVideo", &[SubTable(&VIDEO), Preferred]),
        key("rads", "Rads", &[Unknown, Format("rational64s"), Preferred]),
        key("reel", "ReelName", &[Format("string"), Preferred]),
        key("roll", "Roll", &[Avoid, Format("rational64s"), NotPreferred]),
        key("rtng", "Rating", &[
            Avoid,
            Writable("undef"),
            TextOffset(14),
            NotPreferred,
            ValueConv(|v, _| re!("^(.{4})(.{4})").replace(v, "Entity=$1 Criteria=$2 ")),
            ValueConvInv(|v, _| re!("(?i)Entity=(.{4}) Criteria=(.{4}) ?").replace(v, "$1$2")),
        ]),
        key("scen", "Scene", &[Format("string"), Preferred]),
        key("scrn", "OlympusPreview", &[
            DataCondition(|cx| re!(r"(?s)^.{4}\xff\xd8\xff\xdb").is_match(cx.data)),
            SubTable(&olympus::SCRN),
            Preferred,
        ]),
        key("shot", "ShotName", &[Format("string"), Preferred]),
        key("slno", "SerialNumber", &[Format("string"), Preferred]),
        key("smta", "SamsungSmta", &[
            SubDirectory(&SubDir { start: Some(Start::At(4)), ..SubDir::of(&samsung::SMTA) }),
            Preferred,
        ]),
        key("tags", "Audible_tags", &[SubTable(&audible::TAGS), Preferred]),
        choice(text_id("thmb"), &[
            info("MakerNotePentax5a", &[
                StartsWith(b"PENTAX \0II"),
                SubDirectory(&SubDir {
                    start: Some(Start::At(10)),
                    base: Some(Base::Start(-10)),
                    byte_order: "LittleEndian",
                    process: Some(process_exif),
                    ..SubDir::of(&pentax::MAIN)
                }),
            ]),
            info("OlympusThumbnail", &[
                DataCondition(|cx| re!(r"(?s)^.{4}\xff\xd8\xff\xdb").is_match(cx.data)),
                SubTable(&olympus::THMB),
            ]),
            info("ThumbnailImage", &[
                DataCondition(|cx| re!(r"(?s)^.{8}\xff\xd8\xff[\xdb\xe0]").is_match(cx.data)),
                Group2("Preview"),
                Binary,
                RawConv(|v, _| v.substr_from(8)),
            ]),
            info("ThumbnailPNG", &[
                DataCondition(|cx| re!(r"(?s)^.{8}\x89PNG\r\n\x1a\n").is_match(cx.data)),
                Group2("Preview"),
                Binary,
                RawConv(|v, _| v.substr_from(8)),
            ]),
            info("UnknownThumbnail", &[Group2("Preview"), Binary]),
        ]),
        key("time", "TimeStamp", &[
            Group2("Time"),
            Format("int32u"),
            NotWritable,
            Preferred,
            ValueConv(|v, _| {
                let v = re!(" .*").replace(v, "");
                unix_time(v, false)
            }),
            PrintConv(print_date),
        ]),
        key("titl", "Title", &[Avoid, TextOffset(6), NotPreferred]),
        key("tnam", "TrackName", &[TextOffset(4), Preferred]),
        key("urat", "UserRating", &[
            Avoid,
            Writable("undef"),
            NotPreferred,
            ValueConv(|v, _| {
                if v.len() < 8 {
                    return "<err>".into();
                }
                unpack1("x7C", v)
            }),
            ValueConvInv(|v, _| pack!("N2", 0, v)),
        ]),
        choice(text_id("uuid"), &[
            info("GarminSoftware", &[
                StartsWith(b"VIRBactioncamera"),
                RawConv(|v, _| v.substr_from(16)),
                RawConvInv(|v, _| cat!["VIRBactioncamera", v]),
            ]),
            info("GarminModel", &[
                StartsWith(b"\xf7\x6c\xd7\x6a\x07\x5b\x4a\x1e\xb3\x1c\x0e\x7f\xab\x7e\x09\xd4"),
                NotWritable,
                RawConv(|v, _| {
                    if v.len() <= 25 {
                        return Undef;
                    }
                    let len = unpack1("x24C", v);
                    if !num_ge(Value::from(v.len()), 25 + &len) {
                        return Undef;
                    }
                    v.substr(25, len.to_int())
                }),
            ]),
            info("UUID-Unknown", &[Unknown, NotWritable, ValueConv(uuid_unknown_value)]),
        ]),
        key("vndr", "Vendor", &[Preferred]),
        key("vrot", "AccelerometerData", &[
            Format("rational64s"),
            Preferred,
            ValueConv(|v, _| {
                let v = re!(r"^-?\d+ ").replace(v, "");
                binary(v)
            }),
        ]),
        key("yrrc", "Year", &[
            Group2("Time"),
            Avoid,
            Writable("undef"),
            NotPreferred,
            ValueConv(|v, _| if v.len() >= 6 { unpack1("x4n", v) } else { "<err>".into() }),
            ValueConvInv(|v, _| pack!("Nn", 0, v)),
        ]),
        bytes(b"\xa9ART", "Artist", &[]),
        bytes(b"\xa9TIM", "StartTimecode", &[Preferred]),
        bytes(b"\xa9TSC", "StartTimeScale", &[Preferred]),
        bytes(b"\xa9TSZ", "StartTimeSampleSize", &[Preferred]),
        bytes(b"\xa9alb", "Album", &[]),
        bytes(b"\xa9arg", "Arranger", &[]),
        bytes(b"\xa9ark", "ArrangerKeywords", &[Preferred]),
        bytes(b"\xa9cmt", "Comment", &[]),
        bytes(b"\xa9cok", "ComposerKeywords", &[Preferred]),
        bytes(b"\xa9com", "Composer", &[]),
        bytes(b"\xa9cpy", "Copyright", &[Group2("Author")]),
        bytes(b"\xa9day", "ContentCreateDate", &[
            Group2("Time"),
            Shift("Time"),
            ValueConv(content_create_date_value),
            ValueConvInv(content_create_date_value_inv),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(true), false)),
        ]),
        bytes(b"\xa9dir", "Director", &[]),
        bytes(b"\xa9dji", "UserData_dji", &[Unknown, Hidden, Binary, Format("undef"), Preferred]),
        bytes(b"\xa9ed1", "Edit1", &[Preferred]),
        bytes(b"\xa9ed2", "Edit2", &[Preferred]),
        bytes(b"\xa9ed3", "Edit3", &[Preferred]),
        bytes(b"\xa9ed4", "Edit4", &[Preferred]),
        bytes(b"\xa9ed5", "Edit5", &[Preferred]),
        bytes(b"\xa9ed6", "Edit6", &[Preferred]),
        bytes(b"\xa9ed7", "Edit7", &[Preferred]),
        bytes(b"\xa9ed8", "Edit8", &[Preferred]),
        bytes(b"\xa9ed9", "Edit9", &[Preferred]),
        bytes(b"\xa9enc", "EncoderID", &[Preferred]),
        bytes(b"\xa9fmt", "Format", &[Preferred]),
        bytes(b"\xa9fpt", "Pitch", &[Preferred]),
        bytes(b"\xa9frl", "Roll", &[Preferred]),
        bytes(b"\xa9fyw", "Yaw", &[Preferred]),
        bytes(b"\xa9gen", "Genre", &[]),
        bytes(b"\xa9gpt", "CameraPitch", &[Preferred]),
        bytes(b"\xa9grl", "CameraRoll", &[Preferred]),
        bytes(b"\xa9grp", "Grouping", &[]),
        bytes(b"\xa9gyw", "CameraYaw", &[Preferred]),
        bytes(b"\xa9inf", "Information", &[Preferred]),
        bytes(b"\xa9isr", "ISRCCode", &[Preferred]),
        bytes(b"\xa9lab", "RecordLabelName", &[Preferred]),
        bytes(b"\xa9lal", "RecordLabelURL", &[Preferred]),
        bytes(b"\xa9lyr", "Lyrics", &[]),
        bytes(b"\xa9mak", "Make", &[Preferred]),
        bytes(b"\xa9mal", "MakerURL", &[Preferred]),
        bytes(b"\xa9mdl", "Model", &[Avoid, Format("string"), NotPreferred]),
        bytes(b"\xa9mdt", "UserData_mdt", &[Unknown, Hidden, Binary, Format("undef"), Preferred]),
        bytes(b"\xa9mod", "Model", &[Preferred]),
        bytes(b"\xa9nam", "Title", &[]),
        bytes(b"\xa9pdk", "ProducerKeywords", &[Preferred]),
        bytes(b"\xa9phg", "RecordingCopyright", &[Preferred]),
        bytes(b"\xa9prd", "Producer", &[]),
        bytes(b"\xa9prf", "Performers", &[Preferred]),
        bytes(b"\xa9prk", "PerformerKeywords", &[Preferred]),
        bytes(b"\xa9prl", "PerformerURL", &[Preferred]),
        bytes(b"\xa9req", "Requirements", &[Preferred]),
        bytes(b"\xa9res", "UserData_res", &[Unknown, Hidden, Binary, Format("undef"), Preferred]),
        bytes(b"\xa9snk", "SubtitleKeywords", &[Preferred]),
        bytes(b"\xa9snm", "Subtitle", &[]),
        bytes(b"\xa9src", "SourceCredits", &[Preferred]),
        bytes(b"\xa9swf", "SongWriter", &[Preferred]),
        bytes(b"\xa9swk", "SongWriterKeywords", &[Preferred]),
        bytes(b"\xa9swr", "SoftwareVersion", &[Preferred]),
        bytes(b"\xa9too", "Encoder", &[]),
        bytes(b"\xa9trk", "Track", &[]),
        bytes(b"\xa9uid", "UserData_uid", &[Unknown, Hidden, Binary, Format("undef"), Preferred]),
        bytes(b"\xa9wrt", "Composer", &[Avoid, NotPreferred]),
        bytes(b"\xa9xsp", "SpeedX", &[Preferred]),
        bytes(b"\xa9xyz", "GPSCoordinates", &[
            Group2("Location"),
            ValueConv(|v, _| convert_iso6709(&v.to_str()).into()),
            ValueConvInv(|v, _| conv_inv_iso6709(&v.to_str()).into()),
            PrintConv(|v, cx| print_gps_coordinates(cx, &v.to_str()).into()),
            PrintConvInv(|v, _| print_inv_gps_coordinates(&v.to_str()).into()),
        ]),
        bytes(b"\xa9ysp", "SpeedY", &[Preferred]),
        bytes(b"\xa9zsp", "SpeedZ", &[Preferred]),
    ],
    ..TableDef::new("QuickTime::UserData")
};

/// User-specific media data atoms.
pub static USER_MEDIA: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[key("MTDT", "MetaData", &[SubTable(&META_DATA)])],
    ..TableDef::new("QuickTime::UserMedia")
};

/// Print to video data block.
pub static VIDEO: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        tag(0, "DisplaySize", &[PrintMap(&[
            (0, "Normal"),
            (1, "Double Size"),
            (2, "Half Size"),
            (3, "Full Screen"),
            (4, "Current Size"),
        ])]),
        tag(6, "SlideShow", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
    ],
    ..TableDef::binary("QuickTime::Video")
};

/// MP4 video media header.
pub static VIDEO_HEADER: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int16u",
    tags: &[tag(2, "GraphicsMode", &[PrintHex, PrintMap(GRAPHICS_MODE)]), tag(3, "OpColor", &[Format("int16u[3]")])],
    ..TableDef::binary("QuickTime::VideoHeader")
};

/// Keys tags in the video track.
pub static VIDEO_KEYS: TableDef = TableDef {
    groups: ["", "VideoKeys", "Camera"],
    process: Some(process_keys),
    write: Some(write_keys),
    check: Some(check_qt_value),
    lang_info: Some(lang_info),
    writable: "1",
    write_group: "VideoKeys",
    tags: &[
        key("camera.focal_length.35mm_equivalent", "FocalLengthIn35mmFormat", &[]),
        key("camera.framereadouttimeinmicroseconds", "FrameReadoutTime", &[
            ValueConv(|v, _| v * 1e-6),
            ValueConvInv(|v, _| int(v * 1e6 + 0.5)),
            PrintConv(|v, _| cat![v * 1e6, " microseconds"]),
            PrintConvInv(|v, _| {
                let v = re!(" .*").replace(v, "");
                v * 1e-6
            }),
        ]),
        key("camera.identifier", "CameraIdentifier", &[]),
        key("camera.lens_irisfnumber", "LensIrisFNumber", &[]),
        key("camera.lens_model", "LensModel", &[]),
        key("com.apple.photos.captureMode", "CaptureMode", &[]),
    ],
    ..TableDef::new("QuickTime::VideoKeys")
};

/// VPRF atom information.
pub static VIDEO_PROF: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    tags: &[
        tag(0, "VideoProfileVersion", &[Unknown]),
        tag(1, "VideoTrackID", &[]),
        tag(2, "VideoCodec", &[Format("undef[4]")]),
        tag(3, "VideoCodecInfo", &[Unknown, PrintConv(|v, _| sprintf!("0x%.4x", v))]),
        tag(4, "VideoAttributes", &[PrintBits(&[
            (0, "Encrypted"),
            (1, "Variable bitrate"),
            (2, "Variable frame rate"),
            (3, "Interlaced"),
        ])]),
        tag(5, "VideoAvgBitrate", &[ValueConv(|v, _| v * 1000), PrintConv(|v, _| bitrate(v))]),
        tag(6, "VideoMaxBitrate", &[ValueConv(|v, _| v * 1000), PrintConv(|v, _| bitrate(v))]),
        tag(7, "VideoAvgFrameRate", &[Format("fixed32u"), PrintConv(|v, _| int(v * 1000 + 0.5) / 1000)]),
        tag(8, "VideoMaxFrameRate", &[Format("fixed32u"), PrintConv(|v, _| int(v * 1000 + 0.5) / 1000)]),
        tag(9, "VideoSize", &[Format("int16u[2]"), PrintConv(|v, _| v.tr(" ", "x", ""))]),
        tag(10, "PixelAspectRatio", &[Format("int16u[2]"), PrintConv(|v, _| v.tr(" ", ":", ""))]),
    ],
    ..TableDef::binary("QuickTime::VideoProf")
};

/// Video and image sample description data block.
pub static VISUAL_SAMPLE_DESC: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_hybrid),
    format: "int16u",
    tags: &[
        tag(0x0002, "CompressorID", &[Format("string[4]")]),
        tag(0x000a, "VendorID", &[Format("string[4]"), RawConv(|v, _| when(v.len() != 0, v)), PrintText(VENDOR_ID)]),
        tag(0x0010, "SourceImageWidth", &[]),
        tag(0x0011, "SourceImageHeight", &[]),
        tag(0x0012, "XResolution", &[Format("fixed32u")]),
        tag(0x0014, "YResolution", &[Format("fixed32u")]),
        tag(0x0019, "CompressorName", &[
            Format("string[32]"),
            RawConv(|v, _| {
                let mut v = v.clone();
                if let Some(c) = re!(r"^([\x00-\x1f])").captures(&v) && num_lt(c[1].ord(), Value::from(v.len())) {
                    v = v.substr(1, c[1].ord().to_int());
                }
                when(v.len() != 0, v)
            }),
        ]),
        tag(0x0029, "BitDepth", &[]),
        key("CDI1", "CDI1", &[SubDirectory(&SubDir { start: Some(Start::At(4)), ..SubDir::of(&canon::CDI1) })]),
        key("CMP1", "CMP1", &[SubTable(&canon::CMP1)]),
        key("JPEG", "JPEGInfo", &[Unknown, Binary]),
        key("avcC", "AVCConfiguration", &[Unknown, Binary]),
        key("btrt", "BitrateInfo", &[SubTable(&BITRATE)]),
        key("clap", "CleanAperture", &[SubTable(&CLEAN_APERTURE)]),
        key("colr", "ColorRepresentation", &[SubTable(&COLOR_REP)]),
        key("fiel", "VideoFieldOrder", &[
            ValueConv(|v, _| unpack("C*", v).join(" ")),
            PrintConvs(&[Conv::Map(&[(1, "Progressive"), (2, "2:1 Interlaced")])]),
        ]),
        key("gama", "Gamma", &[Format("fixed32u")]),
        key("hfov", "HorizontalFieldOfView", &[Format("int32u"), ValueConv(|v, _| v / 1000)]),
        key("pasp", "PixelAspectRatio", &[ValueConv(|v, _| unpack("N*", v).join(":"))]),
        key("st3d", "Stereoscopic3D", &[
            Format("int8u"),
            ValueConv(|v, _| re!(".* ").replace(v, "")),
            PrintMap(&[
                (0, "Monoscopic"),
                (1, "Stereoscopic Top-Bottom"),
                (2, "Stereoscopic Left-Right"),
                (3, "Stereoscopic Stereo-Custom"),
                (4, "Stereoscopic Right-Left"),
            ]),
        ]),
        key("sv3d", "SphericalVideo", &[SubTable(&SV3D)]),
        key("vexu", "VideoExtendedUsage", &[SubTable(&VEXU)]),
    ],
    ..TableDef::new("QuickTime::VisualSampleDesc")
};

pub static WAVE: TableDef = TableDef {
    process: Some(process_mov),
    tags: &[
        key("enda", "Endianness", &[
            Format("int16u"),
            PrintMap(&[(0, "Big-endian (Motorola, MM)"), (1, "Little-endian (Intel, II)")]),
        ]),
        key("frma", "PurchaseFileFormat", &[]),
    ],
    ..TableDef::new("QuickTime::Wave")
};

pub static CAMM0: TableDef = TableDef {
    groups: ["", "", "Location"],
    process: Some(process_camm),
    first_entry: Some(0),
    tags: &[tag(0x0004, "AngleAxis", &[Format("float[3]")])],
    ..TableDef::new("QuickTime::camm0")
};

pub static CAMM1: TableDef = TableDef {
    groups: ["", "", "Camera"],
    process: Some(process_camm),
    first_entry: Some(0),
    tags: &[
        tag(0x0004, "PixelExposureTime", &[
            Format("int32s"),
            ValueConv(|v, _| v * 1e-9),
            PrintConv(|v, _| sprintf!("%.4g ms", v * 1000)),
        ]),
        tag(0x0008, "RollingShutterSkewTime", &[
            Format("int32s"),
            ValueConv(|v, _| v * 1e-9),
            PrintConv(|v, _| sprintf!("%.4g ms", v * 1000)),
        ]),
    ],
    ..TableDef::new("QuickTime::camm1")
};

pub static CAMM2: TableDef = TableDef {
    groups: ["", "", "Location"],
    process: Some(process_camm),
    first_entry: Some(0),
    tags: &[tag(0x0004, "AngularVelocity", &[Format("float[3]")])],
    ..TableDef::new("QuickTime::camm2")
};

pub static CAMM3: TableDef = TableDef {
    groups: ["", "", "Location"],
    process: Some(process_camm),
    first_entry: Some(0),
    tags: &[tag(0x0004, "Acceleration", &[Format("float[3]")])],
    ..TableDef::new("QuickTime::camm3")
};

pub static CAMM4: TableDef = TableDef {
    groups: ["", "", "Location"],
    process: Some(process_camm),
    first_entry: Some(0),
    tags: &[tag(0x0004, "Position", &[Format("float[3]")])],
    ..TableDef::new("QuickTime::camm4")
};

pub static CAMM5: TableDef = TableDef {
    groups: ["", "", "Location"],
    process: Some(process_camm),
    first_entry: Some(0),
    tags: &[
        tag(0x0004, "GPSLatitude", &[
            Format("double"),
            RawConv(gps_latitude_raw),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(0x000c, "GPSLongitude", &[
            Format("double"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(0x0014, "GPSAltitude", &[
            Format("double"),
            PrintConv(|v, _| {
                let t = sprintf!("%.6f", v);
                let t = re!(r"\.?0+$").replace(&t, "");
                cat![t, " m"]
            }),
        ]),
    ],
    ..TableDef::new("QuickTime::camm5")
};

pub static CAMM6: TableDef = TableDef {
    groups: ["", "", "Location"],
    process: Some(process_camm),
    first_entry: Some(0),
    tags: &[
        tag(0x0004, "GPSDateTime", &[
            Description("GPS Date/Time"),
            Group2("Time"),
            Format("double"),
            RawConv(|v, cx| {
                cx.set("FoundGPSDateTime", 1);
                v.clone()
            }),
            ValueConv(gps_date_time),
            PrintConv(print_date),
        ]),
        tag(0x000c, "GPSMeasureMode", &[
            Format("int32u"),
            PrintMap(&[(0, "No Measurement"), (2, "2-Dimensional Measurement"), (3, "3-Dimensional Measurement")]),
        ]),
        tag(0x0010, "GPSLatitude", &[
            Format("double"),
            RawConv(gps_latitude_raw),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(0x0018, "GPSLongitude", &[
            Format("double"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(0x0020, "GPSAltitude", &[
            Format("float"),
            PrintConv(|v, _| {
                let t = sprintf!("%.3f", v);
                let t = re!(r"\.?0+$").replace(&t, "");
                cat![t, " m"]
            }),
        ]),
        tag(0x0024, "GPSHorizontalAccuracy", &[Format("float")]),
        tag(0x0028, "GPSVerticalAccuracy", &[Format("float")]),
        tag(0x002c, "GPSVelocityEast", &[Format("float")]),
        tag(0x0030, "GPSVelocityNorth", &[Format("float")]),
        tag(0x0034, "GPSVelocityUp", &[Format("float")]),
        tag(0x0038, "GPSSpeedAccuracy", &[Format("float")]),
    ],
    ..TableDef::new("QuickTime::camm6")
};

pub static CAMM7: TableDef = TableDef {
    groups: ["", "", "Location"],
    process: Some(process_camm),
    first_entry: Some(0),
    tags: &[tag(0x0004, "MagneticField", &[Format("float[3]")])],
    ..TableDef::new("QuickTime::camm7")
};

/// 'cams' atom information.
pub static CAMS: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[key("blin", "Baseline", &[
        RawConv(|v, _| if v.len() == 8 { get32u(v, 4) } else { Undef }),
        ValueConv(|v, _| v / 1000),
        PrintConv(|v, _| cat![v, " mm"]),
    ])],
    ..TableDef::new("QuickTime::cams")
};

/// 'cbmp' atom information.
pub static CBMP: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    tags: &[tag(1, "Layout", &[]), tag(2, "Padding", &[])],
    ..TableDef::binary("QuickTime::cbmp")
};

/// 'cmfy' atom information.
pub static CMFY: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[key("dadj", "DisparityAdjustment", &[
        RawConv(|v, _| if v.len() == 8 { get32s(v, 4) } else { Undef }),
        ValueConv(|v, _| v / 10000),
    ])],
    ..TableDef::new("QuickTime::cmfy")
};

/// 'equi' atom information.
pub static EQUI: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    tags: &[
        tag(1, "ProjectionBoundsTop", &[ValueConv(|v, _| v / 4294967296)]),
        tag(2, "ProjectionBoundsBottom", &[ValueConv(|v, _| v / 4294967296)]),
        tag(3, "ProjectionBoundsLeft", &[ValueConv(|v, _| v / 4294967296)]),
        tag(4, "ProjectionBoundsRight", &[ValueConv(|v, _| v / 4294967296)]),
    ],
    ..TableDef::binary("QuickTime::equi")
};

/// 'eyes' atom information.
pub static EYES: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[
        key("cams", "StereoCameraSystem", &[SubTable(&CAMS)]),
        key("cmfy", "StereoComfort", &[SubTable(&CMFY)]),
        key("stri", "StereoInfo", &[
            Format("undef"),
            RawConv(|v, _| if let Some(c) = re!("^.{4}(.)$").captures(v) { c[1].ord() } else { Undef }),
            PrintBits(&[
                (0, "Has left eye"),
                (1, "Has right eye"),
                (2, "Has additional views"),
                (3, "Eye views reversed"),
            ]),
        ]),
    ],
    ..TableDef::new("QuickTime::eyes")
};

/// ITunes info ('----') atoms.
pub static ITUNES_INFO: TableDef = TableDef {
    groups: ["", "iTunes", "Audio"],
    process: Some(process_mov),
    tags: &[
        key("ARTISTS", "Artists", &[]),
        key("Actors", "", &[]),
        key("BARCODE", "Barcode", &[]),
        key("CATALOGNUMBER", "CatalogNumber", &[]),
        key("COSTUME_DESIGNER", "CostumeDesigner", &[]),
        key("DIRECTOR", "Director", &[]),
        key("DIRECTOR_OF_PHOTOGRAPHY", "DirectorOfPhotography", &[]),
        key("DISCNUMBER", "DiscNumber", &[]),
        key("Dynamic Range (DR)", "DynamicRange", &[]),
        key("Dynamic Range (R128)", "DynamicRangeR128", &[]),
        key("EDITED_BY", "EditedBy", &[]),
        key("Encoding Params", "EncodingParams", &[SubTable(&ENCODING_PARAMS)]),
        key("IMDB_ID", "", &[]),
        key("LABEL", "Label", &[]),
        key("MEDIA", "Media", &[]),
        key("MOOD", "Mood", &[]),
        key("PRODUCER", "Producer", &[]),
        key("PRODUCTION_DESIGNER", "ProductionDesigner", &[]),
        key("Peak Level (R128)", "PeakLevelR128", &[]),
        key("Peak Level (Sample)", "PeakLevelSample", &[]),
        key("RATING", "Rating", &[]),
        key("SCREENPLAY_BY", "ScreenplayBy", &[]),
        key("SCRIPT", "Script", &[]),
        key("TIPL", "", &[]),
        key("TMDB_ID", "", &[]),
        key("TRACKNUMBER", "TrackNumber", &[]),
        key("Volume Level (R128)", "VolumeLevelR128", &[]),
        key("Volume Level (ReplayGain)", "ReplayVolumeLevel", &[]),
        key("data", "Data", &[Set("Hidden", Data::Int(2)), Triplet]),
        key("iTunEXTC", "ContentRating", &[]),
        key("iTunMOVI", "iTunMOVI", &[SubTable(&plist::MAIN)]),
        key("iTunNORM", "VolumeNormalization", &[PrintConv(|v, _| {
            let v = re!(r" 0+(\w)").replace_all(v, " $1");
            re!(r"^\s+").replace(&v, "")
        })]),
        key("iTunSMPB", "iTunSMPB", &[
            Description("iTunSMPB"),
            PrintConv(|v, _| {
                let v = re!(r" 0+(\w)").replace_all(v, " $1");
                re!(r"^\s+").replace(&v, "")
            }),
        ]),
        key("iTunes_CDDB_1", "CDDB1Info", &[]),
        key("iTunes_CDDB_TrackNumber", "CDDBTrackNumber", &[]),
        key("initialkey", "InitialKey", &[]),
        key("mean", "Mean", &[Set("Hidden", Data::Int(2)), Triplet]),
        key("name", "Name", &[Set("Hidden", Data::Int(2)), Triplet]),
        key("originaldate", "OriginalDate", &[]),
        key("originalyear", "OriginalYear", &[]),
        key("popularimeter", "Popularimeter", &[]),
        key("replaygain_track_gain", "ReplayTrackGain", &[]),
        key("replaygain_track_peak", "ReplayTrackPeak", &[]),
        key("tool", "iTunTool", &[
            Description("iTunTool"),
            Format("int32u"),
            PrintConv(|v, _| sprintf!("0x%.8x", v)),
        ]),
        key("~length", "Length", &[]),
    ],
    ..TableDef::new("QuickTime::iTunesInfo")
};

/// 'prhd' atom information.
pub static PRHD: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "fixed32s",
    tags: &[tag(1, "PoseYawDegrees", &[]), tag(2, "PosePitchDegrees", &[]), tag(3, "PoseRollDegrees", &[])],
    ..TableDef::binary("QuickTime::prhd")
};

/// 'proj' atom information.
pub static PROJ: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[
        key("cbmp", "CubemapProj", &[SubTable(&CBMP)]),
        key("equi", "EquirectangularProj", &[SubTable(&EQUI)]),
        key("prhd", "ProjectionHeader", &[SubTable(&PRHD)]),
        key("prji", "ProjectionInfo", &[
            ValueConv(|v, _| if v.len() == 8 { v.substr_from(4) } else { Undef }),
            PrintText(&[
                ("equi", "Equirectangular"),
                ("fish", "Fisheye Lens"),
                ("hequ", "Half Equirectangular"),
                ("prim", "Parametric Immersive"),
                ("rect", "Rectilinear"),
            ]),
        ]),
    ],
    ..TableDef::new("QuickTime::proj")
};

pub static SDPD: TableDef = TableDef {
    process: Some(process_mov),
    tags: &[key("sdpi", "SDPI", &[Unknown, Format("int32u")])],
    ..TableDef::new("QuickTime::sdpd")
};

pub static SETU: TableDef = TableDef {
    process: Some(process_mov),
    tags: &[
        key("cfgv", "CFGV", &[SubDirectory(&SubDir {
            process: Some(process_binary_plist_dir),
            ..SubDir::of(&plist::MAIN)
        })]),
        key("dims", "Dimensions", &[Format("int32u"), Count(2), PrintConv(|v, _| v.tr(" ", "x", ""))]),
    ],
    ..TableDef::new("QuickTime::setu")
};

/// 'sv3d' atom information.
pub static SV3D: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[
        key("proj", "Projection", &[SubTable(&PROJ)]),
        key("svhd", "MetadataSource", &[Format("undef"), ValueConv(|v, _| v.tr("\0", "", "d"))]),
    ],
    ..TableDef::new("QuickTime::sv3d")
};

pub static TX3G: TableDef = TableDef {
    groups: ["", "", "Location"],
    process: Some(process_tx3g),
    first_entry: Some(0),
    tags: &[
        key("Alt", "GPSAltitude", &[ValueConv(|v, _| re!(r"\s*m$").replace(v, "")), PrintConv(|v, _| cat![v, " m"])]),
        key("DateTime", "", &[Group2("Time"), PrintConv(print_date)]),
        key("EV", "ExposureCompensation", &[]),
        key("F-NUM", "FNumber", &[PrintConv(|v, _| print_f_number(v))]),
        key("GPSDateTime", "", &[Description("GPS Date/Time"), Group2("Time"), PrintConv(print_date)]),
        key("GimPitch", "GimbalPitch", &[]),
        key("GimRoll", "GimbalRoll", &[]),
        key("GimYaw", "GimbalYaw", &[]),
        key("HomeLat", "GPSHomeLatitude", &[
            RawConv(gps_latitude_raw),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        key("HomeLon", "GPSHomeLongitude", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E")))]),
        key("ISO", "", &[]),
        key("Lat", "GPSLatitude", &[
            RawConv(gps_latitude_raw),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        key("Lon", "GPSLongitude", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E")))]),
        key("Pitch", "Pitch", &[]),
        key("Roll", "Roll", &[]),
        key("SHUTTER", "ExposureTime", &[ValueConv(|v, _| 1 / v), PrintConv(|v, _| print_exposure_time(v))]),
        key("Text", "", &[Group2("Other")]),
        key("Yaw", "Yaw", &[]),
    ],
    ..TableDef::new("QuickTime::tx3g")
};

/// 'vexu' atom information.
pub static VEXU: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_mov),
    tags: &[key("eyes", "Eyes", &[SubTable(&EYES)]), key("proj", "Projection", &[SubTable(&PROJ)])],
    ..TableDef::new("QuickTime::vexu")
};

fn content_create_date_value(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = xmp_date(v, false);
    re!(r"([-+]\d{2})(\d{2})$").replace(&v, "$1:$2")
}

fn content_create_date_value_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut v = v.clone();
    let tmp = Value::from(format_xmp_date(&v.to_str()));
    if tmp.is_defined() {
        v = tmp;
        v = re!(r"([-+]\d{2}):(\d{2})$").replace(&v, "$1$2");
    }
    v
}

fn uuid_unknown_value(v: &Value, _: &mut Cx<'_>) -> Value {
    if let Some(c) = re!(r"^([\x20-\x7e]*)\x00*$").captures(v) { c[1].clone() } else { binary(v) }
}

fn media_create_date_raw(v: &Value, cx: &mut Cx<'_>) -> Value {
    let mut v = v.clone();
    if v.truthy() {
        let offset = (66 * 365 + 17) * 24 * 3600;
        if v >= offset || cx.option("QuickTimeUTC").truthy() {
            v -= offset;
        } else if !cx.get("IsWriting").truthy() {
            cx.warn_minor("Patched incorrect time zero for QuickTime date/time tag", 1);
        }
    } else {
        if cx.option("StrictDate").truthy() {
            v = Undef;
        }
    }
    v
}

fn media_create_date_raw_inv(v: &Value, cx: &mut Cx<'_>) -> Value {
    let mut v = v.clone();
    if v.truthy() && cx.get("FileType") == "CR3" && !cx.option("QuickTimeUTC").truthy() {
        let offset = (66 * 365 + 17) * 24 * 3600;
        v = unix_time(&v - offset, false);
        v = get_unix_time(&v, true) + offset;
    }
    v
}

fn media_create_date_value(v: &Value, cx: &mut Cx<'_>) -> Value {
    unix_time(v, cx.option("QuickTimeUTC").truthy() || cx.get("FileType") == "CR3")
}

fn media_create_date_value_inv(v: &Value, cx: &mut Cx<'_>) -> Value {
    let v = get_unix_time(v, cx.option("QuickTimeUTC").truthy());
    if v.is_undef() {
        return Undef;
    }
    if !v.truthy() {
        return v.clone();
    }
    v + (66 * 365 + 17) * 24 * 3600
}

fn media_create_date_print_inv(v: &Value, cx: &mut Cx<'_>) -> Value {
    if v == "0000:00:00 00:00:00" {
        return v.clone();
    }
    cx.inverse_date(v)
}

fn duration_value(v: &Value, cx: &mut Cx<'_>) -> Value {
    if cx.get("TimeScale").truthy() { v / cx.get("TimeScale") } else { v.clone() }
}

fn gps_latitude_raw(v: &Value, cx: &mut Cx<'_>) -> Value {
    cx.set("FoundGPSLatitude", 1);
    v.clone()
}

/// Bits per second, for the size of all data and the duration.
fn average_bitrate(_: &Value, cx: &mut Cx<'_>) -> Value {
    if !cx.val[1].truthy() {
        return Undef;
    }
    let scale = cx.get("TimeScale");
    let duration = if scale.truthy() { &cx.val[1] / scale } else { cx.val[1].clone() };
    let mut size = cx.val[0].clone();
    let mut key = Str::from("MediaDataSize");
    while let Some(next) = cx.next_tag_key(&key) {
        size += cx.get_value(&next, Some(ValueType::ValueConv));
        key = next;
    }
    int(size * 8 / duration + 0.5)
}

/// Remember the types of all tracks.
fn handler_type(v: &Value, cx: &mut Cx<'_>) -> Value {
    let is_known = cx.has_item("HasHandler", v.to_str());
    let has_option = |cx: &Cx<'_>, name: &str| cx.option(name).truthy();
    if !is_known && EE_BOX.has(v) && v != "vide" && !has_option(cx, "ExtractEmbedded") && !has_option(cx, "Validate") {
        ee_warn(cx);
    }
    if v != "alis" && v != "url " {
        cx.set("HandlerType", v);
    }
    if cx.path.iter().nth_back(1).is_some_and(|dir| dir == "Media") {
        cx.set("MediaType", v);
    }
    if !is_known {
        cx.push("HasHandler", v);
    }
    v.clone()
}

/// The number of seconds for "1 days 2:03:04.5"
fn track_duration_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let sign = if v.starts_with("-") { -1 } else { 1 };
    let parts = re!(r"(\d+(?:\.\d+)?)").find_all(v);
    let missing = 4usize.saturating_sub(parts.len());
    let part = |i: usize| if i < missing { 0.into() } else { parts[i - missing].clone() };
    (((part(0) * 24 + part(1)) * 60 + part(2)) * 60 + part(3)) * sign
}

/// The numbers of each record, in lines of text.
fn drone_telemetry(v: &Value, cx: &mut Cx<'_>) -> Value {
    let size = v.len() as i64;
    if size < 12 || !cx.option("Binary").truthy() {
        return binary(v);
    }
    let record = get16u(v, 2).to_int();
    if record == 0 {
        return binary(v); // (ExifTool never stops in this case)
    }
    let mut lines = Values::default();
    set_byte_order("II");
    for pos in (12..=size - record).step_by(record as usize) {
        // the second number is 7 for the start, 3 for moving, 4 for hovering, 9 for landing (?), and 2 for landed
        let mut numbers = list![get16u(v, pos), get16u(v, pos + 2)];
        for i in 0..(record - 4) / 4 {
            let at = pos + 4 + i * 4;
            numbers.push(match i {
                1..=3 => get_float(v, at), // pitch, roll and yaw
                0..=5 => get32u(v, at) / 1000, // the time, the speed (?) and the altitude
                _ => get32u(v, at),
            });
        }
        lines.push(cat![numbers.join(" "), "\n"]);
    }
    set_byte_order("MM");
    binary(lines.join(""))
}

/// Several texts, and a number for the language. An iPhone writes only the texts.
fn keywords(v: &Value, cx: &mut Cx<'_>) -> Value {
    let separator = cx.option("ListSep").to_text();
    if !v.starts_with("\0") {
        return re!(r"\x00+").split(v).join(&separator);
    }
    if v.len() < 7 {
        return "<err>".into();
    }
    let end = v.len() as i64;
    let mut words = Values::default();
    let mut pos = 7;
    for _ in 0..get8u(v, 6).to_int() {
        if pos >= end {
            break;
        }
        let size = get8u(v, pos).to_int();
        if pos + 1 + size > end {
            break;
        }
        let word = v.substr(pos + 1, size);
        words.push(if word.starts_with(b"\xfe\xff") { cx.decode_text(&word, "UTF16") } else { word });
        pos += 1 + size;
    }
    match unpack_lang(get16u(v, 4).to_int(), false) {
        Some(lang) => cat!["(", lang, ") ", words.join(&separator)],
        None => words.join(&separator),
    }
}

/// "Vancouver Role=shooting Lat=49.28000 Lon=-123.12000 Alt=4.00 Body=earth Notes=..."
fn location(v: &Value, cx: &mut Cx<'_>) -> Value {
    let mut rest = v.clone();
    let name = if v.starts_with(b"\xfe\xff") { take_utf16(&mut rest, cx) } else { take_utf8(&mut rest, cx) };
    let Some(name) = name.filter(|_| rest.len() >= 13) else { return "<err>".into() };
    let role = get8u(&rest, 0);
    let role = [(0, "shooting"), (1, "real"), (2, "fictional"), (3, "reserved")]
        .look_up(&role)
        .map_or_else(|| cat!["unknown(", role, ")"], Value::from);
    let [longitude, latitude, altitude] = [1, 5, 9].map(|pos| get_fixed32s(&rest, pos));
    let mut text = cat![if name.len() > 0 { name } else { "(none)".into() }, " Role=", role];
    text = cat![text, sprintf!(" Lat=%.5f Lon=%.5f Alt=%.2f", latitude, longitude, altitude)];
    rest = rest.substr_from(13);
    for title in [" Body=", " Notes="] {
        if let Some(part) = take_utf16(&mut rest, cx).or_else(|| take_utf8(&mut rest, cx)) {
            text = cat![text, title, part];
        }
    }
    text
}

fn location_inv(v: &Value, cx: &mut Cx<'_>) -> Value {
    let mut rest = v.clone();
    let mut take = |pattern: &Re| {
        let found = pattern.captures(&rest)?;
        rest = pattern.replace(&rest, "");
        Some(found[1].clone())
    };
    let latitude = take(re!(r"(?i) Lat=([-+]?[.\d]+)")).unwrap_or(999.into());
    let longitude = take(re!(r"(?i) Lon=([-+]?[.\d]+)")).unwrap_or(999.into());
    let altitude = take(re!(r"(?i) Alt=([-+]?[.\d]+)")).unwrap_or(0.into());
    let [notes, body, role] = [re!("(?i) Notes=(.*)"), re!("(?i) Body=(.*)"), re!("(?i) Role=(.*)")]
        .map(|pattern| take(pattern).unwrap_or("".into()));
    let name = if rest == "(none)" { "".into() } else { rest };
    let role = [("fictional", 2), ("real", 1)].look_up(role.lc()).unwrap_or(0);
    let position = [longitude, latitude, altitude].map(set_fixed32s);
    cat![cx.encode_text(&name, "UTF8"), "\0", set8u(role), &position[..], body, "\0", notes, "\0"]
}

/// Some cameras count the seconds from 1980 instead of 1970.
fn gps_date_time(v: &Value, cx: &mut Cx<'_>) -> Value {
    let created = cx.get("CreateDate");
    let is_1980 = created.truthy() && num_gt(created - v, 24 * 3600 * 365 * 5);
    let seconds = if is_1980 { v + 315_964_800 } else { v.clone() };
    cat![unix_time_digits(seconds, false, -6), "Z"]
}

/// Take a text from the start of the data, which ends with a null byte.
fn take_utf8(data: &mut Value, cx: &mut Cx<'_>) -> Option<Value> {
    let c = re!(r"(?s)^(.*?)\x00").captures(&*data)?;
    *data = data.substr_from(c[0].len() as i64);
    Some(cx.decode_text(&c[1], "UTF8"))
}

/// The same for UTF-16 with a byte order mark.
fn take_utf16(data: &mut Value, cx: &mut Cx<'_>) -> Option<Value> {
    let c = re!(r"(?s)^(\xfe\xff(.{2})*?)\x00\x00").captures(&*data)?;
    *data = data.substr_from(c[0].len() as i64);
    Some(cx.decode_text(&c[1], "UTF16"))
}
