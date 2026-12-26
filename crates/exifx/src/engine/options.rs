// SPDX-License-Identifier: GPL-3.0-or-later
//! The options of ExifTool.

use super::{globals, ExifTool};
use super::modules::require;
use super::out::OutFile;
use super::table::{add_tag_to_table, get_tag_table};
use super::tag::{own_group, TagInfo};
use crate::{lang, strcat};
use crate::sys::system::is_windows;
use crate::value::{HashRef, Hv, LookUp, Str, Value};
use crate::warnings::warn;
use std::rc::Rc;

macro_rules! options {
    ( $( $(#[$doc:meta])* $f:ident $n:literal $d:expr, $description:literal; )* ) => {
        /// The settings of an [`ExifTool`] object. Each field is an option of ExifTool.
        ///
        /// [`ExifTool::set_option`] changes them by their names (these aren't case sensitive),
        /// and the fields are the fastest way to read them. Most options are off if their value is
        /// undefined or 0, and on if it is 1. [`available_options`] is a list of all options with
        /// their default values.
        ///
        /// ```
        /// let mut et = exifx::ExifTool::new();
        /// et.set_option("Duplicates", 0);
        /// et.set_option("dateformat", "%d.%m.%Y"); // returns the old value
        /// et.set_option("DateFormat", exifx::Value::Undef);
        /// assert!(!et.options.duplicates.truthy());
        /// ```
        ///
        /// Some settings aren't fields here:
        ///
        /// - `Group0`, `Group1` ... (or `Group` for family 0): only return tags of these groups,
        ///   which are a name or a list of names. A "-" at the start leaves out a group. The names
        ///   are case sensitive.
        /// - `BlockExtract`: return some directories as a block of data (the documentation of the
        ///   tags tells which ones); 2 doesn't read the tags in the block.
        /// - `NoDups`: remove duplicate items of lists that are written.
        /// - `GeoDir`: directory of another database of cities, `Geolocation.dat`. It is used by all
        ///   objects, and must be set before the first use of the database.
        #[derive(Clone)]
        pub struct Options {
            $(
                #[doc = concat!("`", $n, "`:")]
                $(#[$doc])*
                pub $f: Value,
            )*
            /// `TextOut`: where the output of `Verbose` and `HtmlDump` goes, by default the standard
            /// output. Set this field to an [`OutFile`], for example `OutFile::mem()`.
            pub text_out: OutFile,
            /// Are lists returned as such (true) or as text (false)? This is set by `ListJoin`.
            /// (In ExifTool, this and the next two are options that have been replaced by others.)
            pub list: Option<bool>,
            /// The last separator for lists that was set, also after `ListJoin` has been cleared.
            pub list_sep: Str,
            /// XMP is always written in shorthand format, see [`ExifTool::use_xmp_shorthand`].
            xmp_shorthand: bool,
            /// Settings that aren't in the list of options, such as "Group1".
            extra: Vec<(Str, Value)>,
        }

        impl Default for Options {
            fn default() -> Options {
                Options {
                    $( $f: $d, )*
                    text_out: OutFile::stdout(),
                    list: None,
                    list_sep: ", ".into(),
                    xmp_shorthand: false,
                    extra: Vec::new(),
                }
            }
        }

        impl Options {
            /// Names of all options.
            pub const NAMES: &[&str] = &[ $( $n, )* ];

            /// Short descriptions of the options.
            const DESCRIPTIONS: &[&str] = &[ $( $description, )* ];

            /// The value of an option by its exact name.
            pub fn get(&self, name: &str) -> Option<Value> {
                match name {
                    $( $n => Some(self.$f.clone()), )*
                    // (they can't be set, but a tag of QuickTime reads them)
                    "List" => self.list.map(|l| Value::Int(l.into())),
                    "ListSep" => Some(self.list_sep.clone().into()),
                    _ => self.extra.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone()),
                }
            }

            /// Store a value without any checks.
            pub fn put(&mut self, name: &str, v: impl Into<Value>) {
                let v = v.into();
                match name {
                    $( $n => self.$f = v, )*
                    _ => match self.extra.iter_mut().find(|(k, _)| *k == name) {
                        Some((_, old)) => *old = v,
                        None => self.extra.push((name.into(), v)),
                    },
                }
            }
        }
    };
}

options! {
    /// Return the data of all binary tags, such as ThumbnailImage. Without this, large blocks are only read if
    /// the tag is requested by its name; otherwise the value just tells the size. Off by default.
    binary "Binary" Value::Undef, "flag to extract binary values even if tag not specified";
    /// Byte order of EXIF information that is created: "MM" or "II". Existing information keeps its order. If
    /// this isn't set, the order of maker notes that are copied is used, or else "MM". The tag ExifByteOrder
    /// does the same, but the option takes precedence.
    byte_order "ByteOrder" Value::Undef, "default byte order when creating EXIF information";
    /// Units of FileSize and other numbers of bytes: "SI" (1 kB is 1000 bytes, the default) or "Binary" (1 KiB
    /// is 1024 bytes).
    byte_unit "ByteUnit" Value::from("SI"), "units for byte conversions (SI or Binary)";
    /// Character set of the values that are returned and set, "UTF8" by default. The others are "Latin",
    /// "Latin2", "Cyrillic", "Greek", "Turkish", "Hebrew", "Arabic", "Baltic", "Vietnam", "Thai", "DOSLatinUS",
    /// "DOSLatin1", "DOSCyrillic", "MacRoman", "MacLatin2", "MacCyrillic", "MacGreek", "MacTurkish",
    /// "MacRomanian", "MacIceland" and "MacCroatian". Names of code pages like "cp1252" are possible, too. An
    /// unknown name causes a warning, and the option doesn't change.
    charset "Charset" Value::from("UTF8"), "character set for converting Unicode characters";
    /// Character set of EXIF strings with the format "ASCII" in the file, such as "UTF8" (as the guidelines of
    /// the Metadata Working Group recommend). Not set by default: the bytes aren't converted.
    charset_exif "CharsetEXIF" Value::Undef, "internal EXIF \"ASCII\" string encoding";
    /// Character set of the names of files that are passed to the functions. By default they are used as they
    /// are, and on Windows they are UTF-8 if they are valid.
    charset_file_name "CharsetFileName" Value::Undef, "external encoding for file names";
    /// Character set of ID3v1 strings in the file. The default is "Latin", as the specification says.
    charset_id3 "CharsetID3" Value::from("Latin"), "internal ID3v1 character set";
    /// Character set of IPTC information that has no CodedCharacterSet tag, "Latin" by default. It is used when
    /// a file is read or written, and also when values are set.
    charset_iptc "CharsetIPTC" Value::from("Latin"), "fallback IPTC character set if no CodedCharacterSet";
    /// Character set of the names of Photoshop resources, "Latin" by default.
    charset_photoshop "CharsetPhotoshop" Value::from("Latin"), "internal encoding for Photoshop resource names";
    /// Character set of QuickTime strings that don't specify one, "MacRoman" by default.
    charset_quick_time "CharsetQuickTime" Value::from("MacRoman"), "internal QuickTime string encoding";
    /// Character set of strings in RIFF files, such as AVI and WAV. The default of 0 means the one in the CSET
    /// chunk, or "Latin" if there is none. With an undefined value the bytes aren't converted.
    charset_riff "CharsetRIFF" Value::Int(0), "internal RIFF string encoding (0=default to Latin)";
    /// How to write XMP in less space: a list of settings, separated by commas. "NoPadding" leaves out the
    /// empty space at the end of embedded XMP, "NoIndent" the spaces at the start of lines, and "NoNewline"
    /// unnecessary ends of lines ("AllSpace" is all three). "Shorthand" writes simple properties as attributes,
    /// and "OneDesc" puts everything into one rdf:Description ("AllFormat" is both). "All" is everything.
    /// "OneDesc" isn't good for more than 64 KiB in a JPEG file, because large descriptions can't be moved to
    /// extended XMP then.
    compact "Compact" Value::hash(Hv::new()), "write compact XMP";
    /// Make Composite tags, which are calculated from other tags. On by default.
    composite "Composite" Value::Int(1), "flag to calculate Composite tags";
    /// Compress new values where the format allows it: in PNG, JXL, HEIC and MIE files. If this is 0,
    /// compressed information in JXL files is written uncompressed when it is changed. Not set by default.
    compress "Compress" Value::Undef, "flag to write new values as compressed if possible";
    /// Format of GPS coordinates: a format of `printf` for degrees, minutes and seconds. Minutes and seconds
    /// may be left out. The direction (N, S, E or W) follows the coordinate, unless the first format has a "+"
    /// or "-" (such as `%+.6f`), which gives a number with a sign. The default is `%d deg %d' %.2f"` when
    /// reading, and `%d %d %.8f` when copying, which is more exact.
    coord_format "CoordFormat" Value::Undef, "GPS lat/long coordinate format";
    /// Format of dates and times with the codes of `strftime`, for example "%Y-%m-%d %H:%M:%S". There are some
    /// more codes: `%f` for the fraction of the second (`%3f` for three digits), `%s` for the seconds since
    /// 1970, and `%z` and `%:z` for the time zone. A date that can't be converted is returned as it is, unless
    /// `StrictDate` is set. New values have to be in this format, too. By default dates look like "2024:12:31
    /// 23:59:59".
    date_format "DateFormat" Value::Undef, "format for date/time";
    /// Print more messages for finding errors in the program. (Not documented by ExifTool.)
    debug "Debug" Value::Undef, "enable debugging output";
    /// Return all values of tags with the same name. The others have a key like "ModifyDate (1)". On by
    /// default. If this is 0, only the most important value is returned.
    duplicates "Duplicates" Value::Int(1), "flag to save duplicate tag values";
    /// Replace special characters in the values: "HTML" or "XML". New values are converted back. Not set by
    /// default.
    escape "Escape" Value::Undef, "escape special characters";
    /// Tags to leave out: a name or a list of names, which may have groups and wildcards. They are still read,
    /// so other tags can be left out in the next call of [`ExifTool::get_info`]; `IgnoreTags` avoids reading
    /// them. Tags that are requested by name are returned anyway.
    exclude "Exclude" Value::Undef, "tags to exclude";
    /// Which extended XMP in JPEG files to use: 0 for none, 1 for the one that belongs to the main XMP (the
    /// default), 2 for all, or the GUID of the one to use.
    extended_xmp "ExtendedXMP" Value::Int(1), "strategy for reading extended XMP";
    /// Also read documents inside of the file: in EPS, PDF, MPF and OOXML files, all frames of EXR images,
    /// information that belongs to a time in videos (such as GPS tracks), and more. 2 also reads the H264
    /// stream of videos until the first information is found, and 3 reads all of it. The tags have the groups
    /// "Doc1", "Doc2" ... in family 3. Off by default.
    extract_embedded "ExtractEmbedded" Value::Undef, "flag to extract information from embedded documents";
    /// Read less to be faster. 1 doesn't look for information at the end of JPEG, GIF, RIFF and other files. 2
    /// also skips maker notes, and stops at the image data of PNG and QuickTime files. 3 only returns the
    /// FileType, from the header of the file, and what the file system knows. 4 takes the FileType from the
    /// name, without reading the file. 5 doesn't make Composite tags either. Not set by default.
    fast_scan "FastScan" Value::Undef, "flag to avoid scanning for trailer";
    /// An [expression](crate::engine::expression) that is applied to each value that is returned (unless `PrintConv` is
    /// off). It changes the variable `$_`, for example `s/,/;/g`. If `$_` is undefined afterwards, the value doesn't
    /// change. Lists are filtered item by item.
    filter "Filter" Value::Undef, "output filter for all tag values";
    /// An expression that is applied to new values before their conversion, like `Filter`. If `$_` is undefined
    /// afterwards, the tag isn't written.
    filter_w "FilterW" Value::Undef, "input filter when writing tag values";
    /// Correct the offsets in maker notes, which are wrong if a program has moved the maker notes. The number
    /// is added to all offsets, and an empty string means that the best number is guessed. By default nothing
    /// is corrected.
    fix_base "FixBase" Value::Undef, "fix maker notes base offsets";
    /// Make Geolocation tags: the nearest city for the position in the file, or the position of the city in the
    /// file. The value 1 uses the tags of the file. A string like "44.56,-72.33" (which may be followed by
    /// ",num=5" to get more than one city) or "Paris,France" is used for files without this information. It may
    /// also contain names of tags like "$GPSLatitude,$GPSLongitude", and regular expressions such as "/^Par/".
    /// Not set by default.
    geolocation "Geolocation" Value::Undef, "generate geolocation tags";
    /// Search in the other names of cities as well, if there is a database with these. On by default.
    geoloc_alt_names "GeolocAltNames" Value::Int(1), "search alternate city names if available";
    /// Kinds of places to search, separated by commas, for example "PPLC,PPLA". A "-" at the start leaves them
    /// out instead. These are the feature codes of geonames.org. Not set by default.
    geoloc_feature "GeolocFeature" Value::Undef, "regular expression of geolocation features to match";
    /// Search only cities with at least this many inhabitants. Not set by default.
    geoloc_min_pop "GeolocMinPop" Value::Undef, "minimum geolocation population";
    /// Return no city if the nearest one is farther away than this, in km. Not set by default.
    geoloc_max_dist "GeolocMaxDist" Value::Undef, "maximum geolocation distance";
    /// Longest time between two points of a track, in seconds, for calculating a position between them when
    /// geotagging. If the time is longer, one of the points is used, as described at `GeoMaxExtSecs`. With 0 it
    /// is always the nearest point. The default is 1800.
    geo_max_int_secs "GeoMaxIntSecs" Value::Int(1800), "geotag maximum interpolation time (secs)";
    /// Longest time from the nearest point of a track, in seconds, for using its position. If it is longer,
    /// geotagging fails. The default is 1800.
    geo_max_ext_secs "GeoMaxExtSecs" Value::Int(1800), "geotag maximum extrapolation time (secs)";
    /// Don't use points with a larger horizontal dilution of precision when geotagging. Not set by default.
    geo_max_hdop "GeoMaxHDOP" Value::Undef, "geotag maximum HDOP";
    /// Don't use points with a larger position dilution of precision when geotagging. Not set by default.
    geo_max_pdop "GeoMaxPDOP" Value::Undef, "geotag maximum PDOP";
    /// Don't use points with fewer satellites when geotagging. Not set by default.
    geo_min_sats "GeoMinSats" Value::Undef, "geotag minimum satellites";
    /// Expression that calculates GPSHPositioningError when geotagging, for example "$GPSDOP * 4". Not set
    /// by default.
    geo_h_pos_err "GeoHPosErr" Value::Undef, "geotag GPSHPositioningError based on $GPSDOP";
    /// Unit of GPSSpeed when geotagging: "K" (or "km/h") or "M" (or "mph"). Everything else means knots, which
    /// is the default.
    geo_speed_ref "GeoSpeedRef" Value::Undef, "geotag GPSSpeedRef";
    /// More tags to write when geotagging with a GPX or CSV file: "TAG=NAME", separated by commas. NAME is the
    /// name of a property in the GPX file or of a column in the CSV file, and its value is taken from the
    /// nearest point. Not set by default.
    geo_user_tag "GeoUserTag" Value::Undef, "user-defined tags for geotagging";
    /// Shift all dates and times that are returned, for example "-1:30" for one and a half hours back, or
    /// "0:0:1 0" for one day forward. For years and months the start should be given as a tag, because they
    /// have different lengths: "createdate-1:0:0 0". Otherwise this is the first date that is shifted. Values
    /// that aren't converted don't change. Not set by default.
    global_time_shift "GlobalTimeShift" Value::Undef, "apply time shift to all extracted date/time values";
    /// "NE", "NW", "SE" or "SW": where GPS positions are if the file doesn't say it. By default this is "NE",
    /// with a warning.
    gps_quadrant "GPSQuadrant" Value::Undef, "quadrant for GPS if not otherwise known";
    /// Use hexadecimal numbers for the IDs of tags in the groups of family 7. Off by default.
    hex_tag_ids "HexTagIDs" Value::Int(0), "use hex tag ID's in family 7 group names";
    /// Write an HTML page that shows the structure of the file, to the destination `TextOut`. The larger the
    /// number (0 to 3), the larger are the blocks that are shown completely. Not set (0) by default, which
    /// writes nothing.
    html_dump "HtmlDump" Value::Int(0), "HTML dump (0-3, higher # = bigger limit)";
    /// Number that is subtracted from the offsets in the HTML page: 0 shows positions in the file. By default
    /// they are relative to the start of the EXIF information.
    html_dump_base "HtmlDumpBase" Value::Undef, "base address for HTML dump";
    /// Groups that aren't read: names separated by commas, which may have the number of the family in front
    /// ("1IFD1"). New groups are added to the ones that were set before; an undefined value removes all.
    ignore_groups "IgnoreGroups" Value::Undef, "list of groups to ignore when extracting";
    /// Continue after minor errors, which become warnings, and don't return minor warnings. The messages about
    /// these start with `[minor]`, or with `[Minor]` if the option also changes how the file is read. Off by
    /// default.
    ignore_minor_errors "IgnoreMinorErrors" Value::Undef, "ignore minor errors when reading/writing";
    /// Tags that aren't read, which saves memory: names separated by commas, without groups and wildcards.
    /// "All" leaves out everything except the tags of `RequestTags`. New names are added to the ones that were
    /// set before; an undefined value removes all.
    ignore_tags "IgnoreTags" Value::Undef, "list of tags to ignore when extracting";
    /// Algorithm of the tag ImageDataHash: "MD5" (the default), "SHA256" or "SHA512".
    image_hash_type "ImageHashType" Value::from("MD5"), "image hash algorithm";
    /// Return times that are stored in UTC with the time zone "Z" instead of converting them to local time. Off
    /// by default.
    keep_utc_time "KeepUTCTime" Value::Undef, "do not convert times stored as UTC";
    /// Language of descriptions and converted values: "cs", "de", "en" (the default), "en_ca", "en_gb", "es",
    /// "fi", "fr", "it", "ja", "ko", "nl", "pl", "ru", "sk", "sv", "tr", "zh_cn" or "zh_tw". The option doesn't
    /// change if there is no such language.
    lang "Lang" Value::from("en"), "localized language for descriptions etc";
    /// What to do with blocks that are larger than 2 GB: 1 reads them (the default), 2 also gives a warning,
    /// and 0 stops there.
    large_file_support "LargeFileSupport" Value::Int(1), "flag indicating support of 64-bit file offsets";
    /// Longest value of some tags, most of them unknown. Longer values end with "[...]". A number below 5 means
    /// that there is no limit. The default is 60.
    limit_long_values "LimitLongValues" Value::Int(60), "length limit for long values";
    /// Return only one item of each list: 0 is the first one, -1 the last one. Not set by default.
    list_item "ListItem" Value::Undef, "used to return a specific item from lists";
    /// Text between the items of a list, ", " by default. With an undefined value lists are returned as
    /// [`Value::Array`]. Values that aren't converted are always lists.
    list_join "ListJoin" Value::from(", "), "join lists together with this separator";
    /// Regular expression to split new values of tags that are lists, for example `,\s*`. Not set by default.
    list_split "ListSplit" Value::Undef, "regex for splitting list-type tag values when writing";
    /// Also return maker notes, and other information that can be copied as a whole, as one block of data. 1
    /// adds the parts of maker notes that are elsewhere in the file, and 2 returns them as they are. Not set by
    /// default.
    maker_notes "MakerNotes" Value::Undef, "extract maker notes as a block";
    /// Return the metadata of Spotlight on macOS (what the program `mdls` shows). Off by default.
    md_item_tags "MDItemTags" Value::Undef, "extract MacOS metadata item tags";
    /// Text for tags without a value in strings like "$Make $Model". If it isn't set, such a tag is an error,
    /// or an empty string if `IgnoreMinorErrors` is set.
    missing_tag_value "MissingTagValue" Value::Undef, "value for missing tags when expanded in expressions";
    /// Don't add the tags that EXIF information must have according to the standard. Off by default.
    no_mandatory "NoMandatory" Value::Undef, "bypass writing of mandatory EXIF tags";
    /// Give an error if the EXIF information of a JPEG file is too large for one segment. By default it is
    /// divided into several segments, which most programs can't read.
    no_multi_exif "NoMultiExif" Value::Undef, "raise error when writing multi-segment EXIF";
    /// Don't split lists in PDF files into items. Off by default.
    no_pdf_list "NoPDFList" Value::Undef, "flag to avoid splitting PDF List-type tag values";
    /// Regular expression for warnings that aren't returned, for example "^Ignored". This has no other effect.
    /// The name "NoWarning+" adds another expression. Not set by default.
    no_warning "NoWarning" Value::Undef, "regular expression for warnings to suppress";
    /// Password of PDF files that are encrypted.
    password "Password" Value::Undef, "password for password-protected PDF documents";
    /// Settings for the plots of the program, separated by commas: "Type" ("Line", "Scatter" or "Histogram"),
    /// "Style" ("Line", "Marker" or "Fill"), "NBins", "Size", "Margin", "Legend", "TxtPad", "LineSpacing",
    /// "Stroke", "Title", "XLabel", "YLabel", "XMin", "XMax", "YMin", "YMax", "Multi", "Split", "Grid", "Text",
    /// "Bkg", "Cols" and "Marks", each followed by "=" and a value. They are added to the ones that were set
    /// before. This is for `-plot`; see the documentation of ExifTool.
    plot "Plot" Value::Undef, "SVG plot settings";
    /// Write information about time directly to the standard output in CSV format instead of returning tags. At
    /// the moment this is only possible for PDR data of General Motors. It sets `IgnoreTags` to "all" and
    /// `ExtractEmbedded` to 1. Not set by default.
    print_csv "PrintCSV" Value::Undef, "flag to print CSV directly (selected metadata types only)";
    /// Return values that are easy to read, such as "1/60" or "Rotate 90 CW", and expect new values in this
    /// form. On by default. With 0 all values are the ones for calculations.
    print_conv "PrintConv" Value::Int(1), "flag to enable print conversion";
    /// Add a handler to a new Meta box when ItemList tags are added to a QuickTime file, because some programs
    /// of Apple don't find the tags otherwise. On by default.
    quick_time_handler "QuickTimeHandler" Value::Int(1), "flag to add mdir Handler to newly created Meta box";
    /// Keep the size of atoms that become smaller by adding null bytes, as in CR3 files of Canon. Off by
    /// default.
    quick_time_pad "QuickTimePad" Value::Undef, "flag to preserve padding of QuickTime CR3 tags";
    /// Write the language code "und" instead of 0 if there is no language, because some programs of Apple
    /// expect this. Off by default.
    quick_time_und_lang "QuickTimeUndLang" Value::Undef, "use 0x55c4 instead of 0x0000 for undefined language code";
    /// Dates and times in QuickTime files are UTC, as the specification says, and are converted to local time.
    /// By default they aren't converted, because many cameras store the local time. (CR3 files are always UTC.)
    quick_time_utc "QuickTimeUTC" Value::Undef, "assume that QuickTime date/time tags are stored as UTC";
    /// Return tags that are normally only returned if they are requested by name. 2 and 3 are for more of them,
    /// as described in the documentation of the tags. Not set by default.
    request_all "RequestAll" Value::Undef, "extract all tags that must be specifically requested";
    /// More tags to request when a file is read: a list, or names in a string. Groups have a colon at the end
    /// ("MacOS:"). New names are added to the ones that were set before; an undefined value removes all. This
    /// matters for tags that are only read on request, and together with `IgnoreTags`.
    request_tags "RequestTags" Value::Undef, "extra tags to request (on top of those in the tag list)";
    /// Keep the original bytes of the values, for [`ExifTool::get_value`] with the type
    /// [`ValueType::Bin`](super::value::ValueType). Off by default.
    save_bin "SaveBin" Value::Undef, "save binary values of tags";
    /// Remember the format of values in EXIF information, for the groups of family 6 ("int16u" etc.). Off by
    /// default.
    save_format "SaveFormat" Value::Undef, "save family 6 tag TIFF format";
    /// Remember where tags are in the file, for the groups of family 5 ("JPEG-APP1-IFD0-ExifIFD"). Off by
    /// default.
    save_path "SavePath" Value::Undef, "save family 5 location path";
    /// Look for XMP in the whole file if there is none at the usual places, also in files of an unknown type.
    /// Together with `FastScan` this is only done for unknown types. Off by default.
    scan_for_xmp "ScanForXMP" Value::Undef, "flag to scan for XMP information in all files";
    /// Order of the tags that are returned: "Input" (in the order of the arguments, the default), "File" (as
    /// they are in the file), "Tag" (by name), "Descr" (by description in the current language), or "Group0",
    /// "Group1" etc. by the groups of these families, which may be several ("Group0:1").
    sort "Sort" Value::from("Input"), "order to sort found tags (Input, File, Tag, Descr, Group#)";
    /// Order of the tags in each group if `Sort` is by groups: "File" (the default), "Tag" or "Descr".
    sort2 "Sort2" Value::from("File"), "secondary sort order for tags in a group (File, Tag, Descr)";
    /// What to do with dates that don't match `DateFormat`: 0 returns or writes them unchanged, and 1 leaves
    /// them out. This also affects the CreationTime of PNG files: with 1 it is written in the standard format,
    /// and there is a warning about others. By default this is 0, but 1 for copying.
    strict_date "StrictDate" Value::Undef, "flag to return undef for invalid date conversions";
    /// Don't change XMP that is at unusual places in JPEG, PSD and TIFF files. On by default.
    strict_xmp "StrictXMP" Value::Int(1), "flag to avoid editing XMP in non-standard locations";
    /// How to return structures of XMP: 0 returns each field as a tag, 1 returns structures ([`Value::Hash`]) and
    /// 2 returns both. By default this is 0 for reading and 2 for copying. For writing both are always
    /// possible.
    struct_ "Struct" Value::Undef, "return structures as hash references";
    /// Format of structures in strings: "JSON", or "JSONQ" for JSON with quotes around numbers. By default this
    /// is the format of ExifTool, like "{Name=x,Type=y}".
    struct_format "StructFormat" Value::Undef, "format for structure serialization when reading/writing";
    /// Return more information of the file system: FileAttributes, FileDeviceNumber, FileInodeNumber,
    /// FileHardLinks, FileUserID, FileGroupID, FileDeviceID, FileBlockSize and FileBlockCount. Off by default.
    system_tags "SystemTags" Value::Undef, "extract additional File System tags";
    /// Number of digits after the decimal point for times of the file system and some other times. A negative
    /// number removes zeros at the end. The default is 0.
    system_time_res "SystemTimeRes" Value::Int(0), "number of sub-second digits in system and epoch times";
    /// Time zone for local times, for example "America/New_York", "EST5EDT" or "+05:00" (which is west of UTC,
    /// as in the variable TZ). By default it is the one of the system.
    time_zone "TimeZone" Value::Undef, "local time zone";
    /// Tags that don't exist are undefined in conditions, also if `IgnoreMinorErrors` or `MissingTagValue` is
    /// set. Off by default.
    undef_tags "UndefTags" Value::Undef, "leave undef tags in -if conditions when -m or -f are used";
    /// Return tags whose meaning isn't known: 1 for those with an ID, 2 also for those in binary data. Off by
    /// default.
    unknown "Unknown" Value::Int(0), "flag to get values of unknown tags (0-2)";
    /// Parameters that can be used like tags in expressions: "NAME=VALUE" sets one, "NAME=" removes it,
    /// "NAME^=" makes it empty, and an undefined value removes all. If the name ends with "#", it is also
    /// returned as a tag. [`ExifTool::user_param`] returns their values.
    user_param "UserParam" default_user_param(), "user parameters for additional user-defined tag values";
    /// Check the file more thoroughly, and give warnings about everything that isn't as it should be. Off by
    /// default.
    validate "Validate" Value::Undef, "perform additional validation";
    /// Print messages about what is found in the file to the destination `TextOut`. The higher the number, the
    /// more there are: 1 for names and values, 2 for details, 3 for the start of the data in hexadecimal, 4 for
    /// all of it, and 5 also for the segments of JPEG files. 0 by default.
    verbose "Verbose" Value::Int(0), "print verbose messages (0-5, higher # = more verbose)";
    /// Allow long names of files on Windows. On by default there.
    windows_long_path "WindowsLongPath" Value::Int(is_windows().into()),
        "enable support for long pathnames (enables WindowsWideFile)";
    /// Use functions of Windows for all names of files, also for those without special characters. This isn't
    /// necessary here, because it is always so.
    windows_wide_file "WindowsWideFile" Value::Undef, "force the use of Windows wide-character file routines";
    /// What may be written: "w" allows to change tags, "c" to create tags, and "g" to create groups. The
    /// default is "wcg".
    write_mode "WriteMode" Value::from("wcg"), "enable all write modes by default";
    /// Return the extended attributes of files on macOS. Off by default.
    x_attr_tags "XAttrTags" Value::Undef, "extract MacOS extended attribute tags";
    /// Convert values of unknown XMP tags that look like numbers or dates. On by default.
    xmp_auto_conv "XMPAutoConv" Value::Int(1), "automatic conversion of unknown XMP tag values";
}

/// Default value of `UserParam`. ExifTool changes this list in place, so parameters stay defined after the options have
/// been cleared, and are the same in all ExifTool objects.
fn default_user_param() -> Value {
    globals::with(|g| Value::Hash(g.user_param.clone()))
}

impl Options {
    /// Is there an option with this name?
    fn exists(&self, name: &str) -> bool {
        self.get(name).is_some() || name == "Group#"
    }

    /// All settings that aren't API options ("Group1" etc.).
    pub fn extra(&self) -> &[(Str, Value)] {
        &self.extra
    }

    /// Remove all "Group#" options. When a "Group#" option is in the arguments of a method, only
    /// those in the arguments are used.
    pub fn remove_groups(&mut self) {
        self.extra.retain(|(name, _)| !name.starts_with(b"Group"));
    }
}

/// Description of an option.
pub struct OptionInfo {
    pub name: &'static str,
    /// The default value.
    pub default: Value,
    pub description: &'static str,
    /// The option isn't mentioned in the documentation of ExifTool.
    pub undocumented: bool,
}

/// All options for [`ExifTool::set_option`] with their default values. Options of ExifTool that are deprecated or that work
/// around errors in old modules of Perl don't exist here (see docs/DIFFERENCES.md).
///
/// ```
/// let option = exifx::engine::options::available_options().find(|o| o.name == "ByteUnit").unwrap();
/// assert_eq!(option.default.to_text(), "SI");
/// assert_eq!(option.description, "units for byte conversions (SI or Binary)");
/// ```
pub fn available_options() -> impl Iterator<Item = OptionInfo> {
    let defaults = Options::default();
    let known = Options::NAMES.iter().zip(Options::DESCRIPTIONS);
    let known = known.map(move |(name, description)| (*name, defaults.get(name).unwrap_or_default(), *description));
    let others = [
        ("Group#", Value::Undef, "return tags for specified groups in family #"),
        ("TextOut", Value::Undef, "file for Verbose/HtmlDump output"),
    ];
    let mut all: Vec<_> = known.chain(others).collect();
    all.sort_by_key(|(name, ..)| position(name));
    all.into_iter().map(|(name, default, description)| OptionInfo {
        name,
        default,
        description,
        undocumented: name == "Debug",
    })
}

/// Where the two options that aren't in the list are in the documentation of ExifTool.
fn position(name: &str) -> (usize, bool) {
    let after = match name {
        "Group#" => "GPSQuadrant",
        "TextOut" => "SystemTimeRes",
        _ => name,
    };
    (Options::NAMES.iter().position(|n| *n == after).unwrap_or_default(), after != name)
}

/// Words for the option `Compact` with the settings that they stand for.
const COMPACT: &[(&str, &[&str])] = &[
    ("0", &["None"]),
    ("1", &["NoPadding"]),
    ("2", &["NoPadding", "NoIndent"]),
    ("3", &["NoPadding", "NoIndent", "OneDesc"]),
    ("4", &["NoPadding", "NoIndent", "OneDesc", "NoNewline"]),
    ("5", &["NoPadding", "NoIndent", "OneDesc", "NoNewline", "Shorthand"]),
    ("all", &["NoPadding", "NoIndent", "NoNewline", "Shorthand", "OneDesc"]),
    ("allformat", &["Shorthand", "OneDesc"]),
    ("allspace", &["NoPadding", "NoIndent", "NoNewline"]),
    ("noindent", &["NoIndent"]),
    ("nonewline", &["NoNewline"]),
    ("nonewlines", &["NoNewline"]),
    ("nopad", &["NoPadding"]),
    ("nopadding", &["NoPadding"]),
    ("nospace", &["NoIndent"]),
    ("nospaces", &["NoIndent"]),
    ("onedesc", &["OneDesc"]),
    ("onedescr", &["OneDesc"]),
    ("shorthand", &["Shorthand"]),
];

/// Is a name in the lookup of an option?
fn lookup(opt: &Value, key: &[u8]) -> bool {
    match opt {
        Value::Hash(h) => h.borrow().get(key).is_some_and(Value::truthy),
        _ => false,
    }
}

impl ExifTool {
    /// The value of an option. The name isn't case sensitive. Known options are faster to read directly:
    /// `et.options.unknown`.
    pub fn option(&self, name: &str) -> Value {
        let key = self.fix_option_name(name).0;
        let v = self.options.get(&key).unwrap_or_default();
        match (&v, &key[..]) {
            // (the setting is kept in the hash)
            (Value::Hash(_), "Compact") => v.get(&key),
            _ => v,
        }
    }

    /// Call a function with other options, and restore the original options afterwards. If there is a "Group#" option, none
    /// of the "Group#" options that were set before are used.
    ///
    /// ```no_run
    /// let mut et = exifx::ExifTool::new();
    /// // unconverted values of EXIF tags
    /// let opts = [("Group0", "EXIF".into()), ("PrintConv", 0.into())];
    /// let info = et.with_options(&opts, |et| et.image_info("photo.jpg", &[]));
    /// ```
    pub fn with_options<R>(&mut self, opts: &[(&str, Value)], f: impl FnOnce(&mut ExifTool) -> R) -> R {
        let saved = self.options.clone();
        if opts.iter().any(|(name, _)| name.starts_with("Group")) {
            self.options.remove_groups();
        }
        for (name, val) in opts {
            self.set_option(name, val.clone());
        }
        let result = f(self);
        self.options = saved;
        result
    }

    /// Write XMP in shorthand format in addition to what the option `Compact` says, now and when it is
    /// changed later (the option `-z`).
    pub fn use_xmp_shorthand(&mut self) {
        self.options.xmp_shorthand = true;
        self.set_option("Compact", self.option("Compact"));
    }

    /// Correct the case of an option name, and tell if it ended with "+".
    fn fix_option_name(&self, name: &str) -> (String, bool) {
        if self.options.exists(name) {
            return (name.to_string(), false);
        }
        let (name, plus) = match name.strip_suffix('+') {
            Some(n) => (n, true),
            None => (name, false),
        };
        let same = |k: &str| k.eq_ignore_ascii_case(name);
        if let Some(n) = Options::NAMES.iter().find(|n| same(n)) {
            return (n.to_string(), plus);
        }
        if let Some((n, _)) = self.options.extra.iter().find(|(n, _)| same(&n.to_text())) {
            return (n.to_text().into_owned(), plus);
        }
        if name.len() >= 5 && name.is_char_boundary(5) && name[..5].eq_ignore_ascii_case("group") {
            let rest = &name[5..];
            if rest.bytes().all(|b| b.is_ascii_digit()) {
                return (format!("Group{rest}"), plus);
            }
        }
        (name.to_string(), plus)
    }

    /// Change an option. Returns its old value.
    pub fn set_option(&mut self, name: &str, val: impl Into<Value>) -> Value {
        let mut new: Value = val.into();
        let (param, plus) = self.fix_option_name(name);
        let param = &param[..];
        let mut old = self.options.get(param).unwrap_or_default();
        if old.is_hash() && param == "Compact" {
            old = old.get(param);
        }
        match param {
            "Lang" => {
                // allow this to be set to undef to select the default language
                let lang = if new.is_undef() { "en".into() } else { new.to_text() };
                if lang == "en" {
                    self.options.lang = Value::from(lang);
                    self.cur_lang = None;
                } else if let Some(language) = lang::find(&lang) {
                    self.cur_lang = Some(language);
                    self.options.lang = Value::from(lang);
                }
            }
            "Exclude" if new.is_defined() => {
                let mut l = to_list(&new);
                super::shortcuts::expand(&mut l, true); // (also remove '#' suffix)
                self.options.exclude = str_list(l);
            }
            p if p.starts_with("Charset") => {
                // only allow valid character sets to be set
                if new.truthy() {
                    let name = new.to_str();
                    match super::charset::charset_name(&name) {
                        Some(c) => self.options.put(param, c),
                        None => warn(strcat!["Invalid Charset ", name, "\n"]),
                    }
                } else if matches!(param, "CharsetEXIF" | "CharsetFileName" | "CharsetRIFF") {
                    self.options.put(param, new); // only these may be set to a false value
                } else if param == "CharsetQuickTime" {
                    self.options.put(param, "MacRoman");
                } else {
                    self.options.put(param, "Latin"); // all others default to Latin
                }
            }
            "UserParam" => return self.set_user_param(new, old),
            "RequestTags" => {
                if new.is_undef() {
                    self.options.request_tags = Value::Undef; // clear the list
                    return old;
                }
                // parse list from delimited string if necessary
                let mut l = list_or_words(&new, b"-?*:");
                super::shortcuts::expand(&mut l, false);
                // add to existing list
                if !self.options.request_tags.truthy() {
                    self.options.request_tags = Value::list(Vec::new());
                }
                for t in l {
                    let Some((grps, tag)) = split_tag_arg(&t, true) else { continue };
                    if !tag.is_empty() && tag != b"0" {
                        self.options.request_tags.push(Value::from(tag.to_ascii_lowercase()));
                    }
                    // add requested groups with trailing colon
                    let last = grps.iter().rposition(|&b| b != b':').map_or(0, |i| i + 1);
                    for g in grps[..last].split(|&b| b == b':').filter(|_| last > 0) {
                        let g = [&g.to_ascii_lowercase()[..], b":"].concat();
                        self.options.request_tags.push(Value::from(g));
                    }
                }
            }
            "IgnoreTags" | "IgnoreGroups" => {
                if new.is_undef() || new.is_hash() {
                    self.options.put(param, new);
                    return old;
                }
                let mut l = list_or_words(&new, b"-?*:#");
                if param == "IgnoreTags" {
                    super::shortcuts::expand(&mut l, false);
                }
                // add to existing tags/groups to ignore
                let cur = match self.options.get(param) {
                    Some(v @ Value::Hash(_)) => v,
                    _ => Value::hash(Hv::new()),
                };
                if let Value::Hash(h) = &cur {
                    for t in l {
                        if let Some((_, tag)) = split_tag_arg(&t, false) {
                            h.borrow_mut().insert(tag.to_ascii_lowercase().into(), Value::Int(1));
                        }
                    }
                }
                self.options.put(param, cur);
            }
            "ListJoin" => {
                self.options.list = Some(new.is_undef());
                if new.is_defined() {
                    self.options.list_sep = new.to_str();
                }
                self.options.list_join = new;
            }
            "Compact" => {
                let mut compact = Hv::new();
                if let Some(h) = new.as_hash() {
                    compact = h.clone(); // (undocumented)
                } else {
                    if new.is_defined() {
                        for w in words(&new.to_str(), b"") {
                            let Some(settings) = COMPACT.look_up(&w.to_ascii_lowercase()[..]) else {
                                warn(strcat!["Invalid ", param, " setting '", w, "'\n"]);
                                return old;
                            };
                            compact.extend(settings.iter().map(|s| (Str::from(*s), Value::Int(1))));
                        }
                    }
                    if self.options.xmp_shorthand {
                        compact.insert("Shorthand".into(), Value::Int(1));
                    }
                    compact.insert(param.into(), new); // preserve most recent setting
                }
                self.options.compact = Value::hash(compact);
            }
            "NoWarning" => {
                // validate regular expression
                if new.is_defined() {
                    if let Err(e) = crate::regex::Regex::new(&new.to_str(), "") {
                        let e = globals::clean_warning(Some(&e)).unwrap_or_default();
                        warn(strcat!["NoWarning: ", e, "\n"]);
                        return old;
                    }
                }
                // add to existing expression if specified
                if plus && old.is_defined() {
                    new = if new.is_defined() { strcat![old.to_str(), "|", new.to_str()].into() } else { old.clone() };
                }
                self.options.no_warning = new;
            }
            "ImageHashType" => {
                let v = new.to_text().to_ascii_uppercase();
                if new.is_undef() {
                    warn(format!("Can't set {param} to undef\n"));
                } else if matches!(&v[..], "MD5" | "SHA256" | "SHA512") {
                    self.options.image_hash_type = Value::from(v);
                } else {
                    warn(strcat!["Invalid ", param, " setting '", new.to_str(), "'\n"]);
                }
            }
            "StructFormat" => {
                if new.is_defined() {
                    let v = new.to_text().to_ascii_uppercase();
                    if !matches!(&v[..], "JSON" | "JSONQ") {
                        warn(strcat!["Invalid ", param, " setting '", new.to_str(), "'\n"]);
                        return old;
                    }
                    new = Value::from(v);
                }
                self.options.struct_format = new;
            }
            "ByteUnit" => {
                if new.is_undef() {
                    warn(format!("Can't set {param} to undef\n"));
                    return old;
                }
                // (allow "Metric" or "SI" for SI, and "IT" or "Binary" for Binary)
                let v = new.to_text().to_ascii_uppercase();
                self.options.byte_unit = if v.starts_with('S') || v.contains('M') {
                    Value::from("SI")
                } else if v.starts_with('I') || v.contains('B') {
                    Value::from("Binary")
                } else {
                    warn(strcat!["Invalid ", param, " setting '", new.to_str(), "'\n"]);
                    return old;
                };
            }
            "Plot" => {
                // add to existing plot settings
                if old.is_defined() && new.is_defined() {
                    new = Value::from([&old.to_str()[..], b",", &new.to_str()].concat());
                }
                self.options.plot = new;
            }
            "KeepUTCTime" => {
                globals::with(|g| g.keep_utc_time = new.clone());
                self.options.keep_utc_time = new;
            }
            "SystemTimeRes" => {
                globals::with(|g| g.system_time_res = new.to_int());
                self.options.system_time_res = new;
            }
            p if p.eq_ignore_ascii_case("geodir") => crate::formats::geolocation::set_geo_dir(&new),
            _ => {
                match param {
                    "Escape" => {
                        self.escape_proc = match &new.to_text()[..] {
                            "XML" => {
                                require("XMP");
                                Some(super::Escape::Xml)
                            }
                            "HTML" => {
                                require("HTML");
                                Some(super::Escape::Html)
                            }
                            _ => None,
                        };
                        // must forget saved values since they depend on Escape method
                        self.both.clear();
                    }
                    "GlobalTimeShift" => self.global_time_offset = None, // reset our calculated offset
                    "TimeZone" if !new.to_str().is_empty() => {
                        crate::sys::time::set_tz(&new.to_text());
                    }
                    // load Validate module if Validate option enabled
                    "Validate" if new.truthy() => require("Validate"),
                    _ => {}
                }
                self.options.put(param, new);
            }
        }
        old
    }

    /// Set, change or delete user parameters.
    fn set_user_param(&mut self, new: Value, old: Value) -> Value {
        // clear options if new value is undef
        if new.is_undef() {
            self.options.user_param = Value::hash(Hv::new());
            return old;
        }
        let Some(table) = get_tag_table("UserParam") else { return old };
        // allow initialization of entire UserParam hash
        if let Some(h) = new.as_hash() {
            let mut params = Hv::new();
            let mut keys: Vec<&Str> = h.keys().collect();
            keys.sort();
            for k in keys {
                let lc = Str::from(k.to_ascii_lowercase());
                params.insert(lc.clone(), h[k].clone());
                table.remove(&lc);
                add_tag_to_table(table, lc, TagInfo::named(k), false);
            }
            self.options.user_param = Value::hash(params);
            return old;
        }
        let clean = |s: &[u8]| -> Vec<u8> {
            s.iter().copied().filter(|b| b.is_ascii_alphanumeric() || b"-_#".contains(b)).collect()
        };
        // (this is changed in place, even if it is shared with saved options)
        let params: HashRef = match &self.options.user_param {
            Value::Hash(h) => h.clone(),
            _ => Rc::default(),
        };
        let text = new.to_str();
        let (mut key, old) = match text.iter().position(|&b| b == b'=') {
            // set/reset single UserParam parameter
            Some(i) => {
                let name = &text[..i];
                let force = name.strip_suffix(b"\n").unwrap_or(name).ends_with(b"^");
                let name = clean(name);
                let val = text.slice(i + 1..);
                let key = name.to_ascii_lowercase();
                table.remove(&key[..]);
                let old = params.borrow().get(&key[..]).cloned().unwrap_or_default();
                if !val.is_empty() || force {
                    params.borrow_mut().insert(Str::from(&key), Value::Str(val));
                    add_tag_to_table(table, &key[..], TagInfo::named(name), false);
                } else {
                    params.borrow_mut().shift_remove(&key[..]);
                }
                (key, old)
            }
            None => {
                let key = clean(&text.to_ascii_lowercase());
                table.remove(&key[..]);
                let old = params.borrow().get(&key[..]).cloned().unwrap_or_default();
                (key, old)
            }
        };
        // remove alternate version of tag
        if key.last() == Some(&b'#') {
            key.pop();
        } else {
            key.push(b'#');
        }
        table.remove(&key[..]);
        params.borrow_mut().shift_remove(&key[..]);
        self.options.user_param = Value::Hash(params);
        old
    }

    /// Set options to default values.
    pub fn clear_options(&mut self) {
        self.options = Options::default();
        // keep necessary member variables in sync with options
        self.cur_lang = None;
        self.escape_proc = None;
    }

    /// Is this (lower case) tag name listed in the `IgnoreTags` option?
    pub fn is_ignored_tag(&self, lc_tag: &[u8]) -> bool {
        lookup(&self.options.ignore_tags, lc_tag)
    }

    /// Is this (lower case) group name listed in the `IgnoreGroups` option?
    pub fn is_ignored_group(&self, lc_group: &[u8]) -> bool {
        let is_listed = |group: &[u8]| lookup(&self.options.ignore_groups, group);
        // ("ExifTool" is another name for our own group. There may be a family number before it)
        let family = lc_group.strip_suffix(own_group().as_bytes());
        is_listed(lc_group) || family.is_some_and(|n| is_listed(&[n, b"exiftool"].concat()))
    }

    /// Is a setting of the option `Compact` on?
    pub fn compact(&self, key: &str) -> bool {
        self.options.compact.get(key).truthy()
    }
}

/// Items of a list, or the value itself, as strings.
pub(crate) fn to_list(v: &Value) -> Vec<Str> {
    match v {
        Value::Array(a) => a.borrow().iter().map(Value::to_str).collect(),
        other => vec![other.to_str()],
    }
}

fn str_list(l: Vec<Str>) -> Value {
    Value::list(l.into_iter().map(Value::Str).collect())
}

/// The words in a text. They consist of letters, digits, underlines and some other characters.
fn words(s: &Str, others: &[u8]) -> Vec<Str> {
    let ok = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_' || others.contains(b);
    s.split(|b| !ok(b)).filter(|w| !w.is_empty()).map(Str::from).collect()
}

fn list_or_words(v: &Value, others: &[u8]) -> Vec<Str> {
    if v.is_array() { to_list(v) } else { words(&v.to_str(), others) }
}

/// Split "Group:Tag#" into groups (without trailing colon) and tag name.
pub(crate) fn split_tag_arg(s: &[u8], allow_empty: bool) -> Option<(&[u8], &[u8])> {
    let s = s.strip_suffix(b"\n").unwrap_or(s);
    let (g, t) = match s.iter().rposition(|&b| b == b':') {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (&s[..0], s),
    };
    let t = t.strip_suffix(b"#").unwrap_or(t);
    let ok = !g.contains(&b'\n') && t.iter().all(|b| b.is_ascii_alphanumeric() || b"-_?*".contains(b));
    (ok && (allow_empty || !t.is_empty())).then_some((g, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text form of a value, for comparison.
    fn text(v: &Value) -> String {
        match v {
            Value::Undef => "undef".into(),
            Value::Array(a) => format!("[{}]", a.borrow().iter().map(text).collect::<Vec<_>>().join(" ")),
            Value::Hash(h) => {
                let mut l: Vec<String> = h.borrow().iter().map(|(k, v)| format!("{k}={}", text(v))).collect();
                l.sort();
                format!("{{{}}}", l.join(" "))
            }
            v => v.to_text(),
        }
    }

    fn list(items: &[&str]) -> Value {
        Value::list(items.iter().map(|s| Value::from(*s)).collect())
    }

    /// Set options and compare the old and the new value with those of `Options` in Perl.
    fn check(et: &mut ExifTool, cases: &[(&str, Value, &str, &str)]) {
        for (name, val, old, new) in cases {
            assert_eq!(text(&et.set_option(name, val.clone())), *old, "old value of {name}");
            assert_eq!(text(&et.option(name.trim_end_matches('+'))), *new, "{name} = {}", text(val));
        }
    }

    #[test]
    fn values_of_options() {
        let mut et = ExifTool::new();
        let s = |s: &str| Value::from(s);
        let all = "[a: y : x: make exif: -foo* b: c:]";
        check(
            &mut et,
            &[
                ("RequestTags", s("a::, :x:y, EXIF:Make#, -foo*"), "undef", "[a: y : x: make exif: -foo*]"),
                // (the old value is the same list)
                ("requesttags", list(&["::", "b:c:"]), all, all),
                ("RequestTags", Value::Undef, all, "undef"),
                ("IgnoreGroups", s("EXIF:"), "undef", "{}"),
                ("NoWarning", s("abc"), "undef", "abc"),
                ("nowarning+", s("def"), "abc", "abc|def"),
                ("NoWarning+", Value::Undef, "abc|def", "abc|def"),
                ("NoWarning", Value::Undef, "abc|def", "undef"),
                ("NoWarning+", s("x"), "undef", "x"),
                ("ByteUnit", s("Metric"), "SI", "SI"),
                ("ByteUnit", s("binary"), "SI", "Binary"),
                ("ByteUnit", s("IT"), "Binary", "Binary"),
                ("ByteUnit", s("x"), "Binary", "Binary"),
                ("ByteUnit", Value::Undef, "Binary", "Binary"),
                ("ByteUnit", s("Symbol"), "Binary", "SI"),
                ("StructFormat", s("jsonq"), "undef", "JSONQ"),
                ("StructFormat", s("xml"), "JSONQ", "JSONQ"),
                ("StructFormat", Value::Undef, "JSONQ", "undef"),
                ("ImageHashType", s("sha256"), "MD5", "SHA256"),
                ("ImageHashType", s("x"), "SHA256", "SHA256"),
                ("Plot", s("a"), "undef", "a"),
                ("Plot", s("b"), "a", "a,b"),
                ("Plot", Value::Undef, "a,b", "undef"),
                ("CharsetEXIF", s("utf8"), "undef", "UTF8"),
                ("CharsetEXIF", s(""), "UTF8", ""),
                ("CharsetEXIF", s("nope"), "", ""),
                ("CharsetEXIF", s("0"), "", "0"),
                ("CharsetID3", s("cp1251"), "Latin", "Cyrillic"),
                ("CharsetID3", s(""), "Cyrillic", "Latin"),
                ("CharsetQuickTime", s(""), "MacRoman", "MacRoman"),
                ("CharsetIPTC", s("cp1250"), "Latin", "Latin2"),
                ("CharsetIPTC", s("latin"), "Latin2", "Latin"),
                ("Lang", s("de"), "en", "de"),
                ("Lang", s("xx"), "de", "de"),
                ("Lang", Value::Undef, "de", "en"),
                ("group3", s("1"), "undef", "1"),
                ("Group3", s("2"), "1", "2"),
                ("GROUP#", s("3"), "undef", "3"),
                ("nosuch", s("1"), "undef", "1"),
                ("NOSUCH", s("2"), "1", "2"),
                ("Exclude", s("EXIF:Make#"), "undef", "[EXIF:Make]"),
                ("Exclude", Value::Undef, "[EXIF:Make]", "undef"),
            ],
        );
    }

    #[test]
    fn options_that_change_others() {
        let mut et = ExifTool::new();
        let s = |s: &str| Value::from(s);
        check(&mut et, &[("Compact", s("NoPadding NoNewline shorthand"), "undef", "NoPadding NoNewline shorthand")]);
        let compact = "{Compact=NoPadding NoNewline shorthand NoNewline=1 NoPadding=1 Shorthand=1}";
        assert_eq!(text(&et.options.compact), compact);
        check(
            &mut et,
            &[
                ("Compact", s("xx"), "NoPadding NoNewline shorthand", "NoPadding NoNewline shorthand"),
                ("Compact", Value::Undef, "NoPadding NoNewline shorthand", "undef"),
            ],
        );
        assert_eq!(text(&et.options.compact), "{Compact=undef}");
        et.use_xmp_shorthand();
        assert_eq!(text(&et.options.compact), "{Compact=undef Shorthand=1}");
        check(&mut et, &[("Compact", s("NoIndent"), "undef", "NoIndent")]);
        assert_eq!(text(&et.options.compact), "{Compact=NoIndent NoIndent=1 Shorthand=1}");
        let lists = |et: &ExifTool| {
            assert_eq!(text(&et.option("ListSep")), et.options.list_sep.to_text());
            (et.options.list, et.options.list_sep.to_text().into_owned())
        };
        assert_eq!(lists(&et), (None, ", ".into()));
        check(&mut et, &[("ListSep", s(" ignored "), ", ", ", ")]);
        check(&mut et, &[("ListJoin", s(" - "), ", ", " - ")]);
        assert_eq!(lists(&et), (Some(false), " - ".into()));
        check(&mut et, &[("ListJoin", Value::Undef, " - ", "undef")]);
        assert_eq!(lists(&et), (Some(true), " - ".into()));
    }

    #[test]
    fn user_parameters() {
        let mut et = ExifTool::new();
        let set = |et: &mut ExifTool, v: Value, old: &str, params: &str, tags: &str| {
            let given = text(&v);
            assert_eq!(text(&et.set_option("UserParam", v)), old, "old value for {given}");
            assert_eq!(text(&et.options.user_param), params, "after {given}");
            let table = get_tag_table("UserParam").unwrap();
            let mut names: Vec<String> =
                table.keys().iter().map(|k| format!("{k}:{}", table.info(k).unwrap().name())).collect();
            names.sort();
            assert_eq!(names.join(" "), tags, "after {given}");
        };
        for (val, old, params, tags) in [
            ("Abc=1", "undef", "{abc=1}", "abc:Abc"),
            ("abc", "1", "{abc=1}", ""),
            ("Abc#=2", "undef", "{abc#=2}", "abc#:Abc"),
            ("abc", "undef", "{}", ""),
            ("abc=5", "undef", "{abc=5}", "abc:Abc"),
            ("x y^=", "undef", "{abc=5 xy=}", "abc:Abc xy:Xy"),
            ("0=zero", "undef", "{0=zero abc=5 xy=}", "0:UserParam_0 abc:Abc xy:Xy"),
            ("X y=", "", "{0=zero abc=5}", "0:UserParam_0 abc:Abc"),
            ("q^\n=1", "undef", "{0=zero abc=5 q=1}", "0:UserParam_0 abc:Abc q:TagQ"),
            ("Abc=3=4", "5", "{0=zero abc=3=4 q=1}", "0:UserParam_0 abc:Abc q:TagQ"),
        ] {
            set(&mut et, val.into(), old, params, tags);
        }
        // the default is the same hash for all objects
        let other = ExifTool::new();
        et.clear_options();
        let tags = "0:UserParam_0 abc:Abc new:New q:TagQ";
        set(&mut et, "new=1".into(), "undef", "{0=zero abc=3=4 new=1 q=1}", tags);
        assert_eq!(text(&other.options.user_param), "{0=zero abc=3=4 new=1 q=1}");
        let all: Hv = [("B", "1"), ("a", "2"), ("0", "3")].iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        let tags = "0:UserParam_0 a:TagA abc:Abc b:TagB new:New q:TagQ";
        set(&mut et, Value::hash(all), "{0=zero abc=3=4 new=1 q=1}", "{0=3 a=2 b=1}", tags);
        set(&mut et, Value::Undef, "{0=3 a=2 b=1}", "{}", tags);
        set(&mut et, "z=1".into(), "undef", "{z=1}", &format!("{tags} z:TagZ"));
        assert_eq!(text(&other.options.user_param), "{0=zero abc=3=4 new=1 q=1}");
    }
}
