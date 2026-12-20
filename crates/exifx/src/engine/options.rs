// SPDX-License-Identifier: GPL-3.0-or-later
//! ExifTool options (`$$self{OPTIONS}`).

use super::out::OutFile;
use super::table::{add_tag_to_table, get_tag_table, require};
use super::tag::TagInfo;
use super::{globals, ExifTool};
use crate::pcat;
use crate::pdata;
use crate::perl::symtab::is_windows;
use crate::perl::{warn, HashRef, Hv, PStr, Sv};
use std::rc::Rc;

macro_rules! options {
    ( $( $f:ident $n:literal $d:expr; )* ) => {
        /// Current settings. Each field is named after its API option; see the
        /// ExifTool documentation for their meaning.
        #[derive(Clone)]
        pub struct Options {
            $(
                #[doc = concat!("`", $n, "`")]
                pub $f: Sv,
            )*
            /// `TextOut`: destination of verbose output.
            pub text_out: OutFile,
            /// Are lists returned as such (true) or as text (false)? This is set by `ListJoin`.
            /// (In ExifTool, this and the next two are options that have been replaced by others.)
            pub list: Option<bool>,
            /// The last separator for lists that was set, also after `ListJoin` has been cleared.
            pub list_sep: PStr,
            /// XMP is always written in shorthand format, see [`ExifTool::use_xmp_shorthand`].
            xmp_shorthand: bool,
            /// Settings that aren't in the list of options, such as "Group1".
            extra: Vec<(PStr, Sv)>,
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

            /// The value of an option by its exact name.
            pub fn get(&self, name: &str) -> Option<Sv> {
                match name {
                    $( $n => Some(self.$f.clone()), )*
                    // (they can't be set, but a tag of QuickTime and configuration files read them)
                    "List" => self.list.map(|l| Sv::Int(l.into())),
                    "ListSep" => Some(self.list_sep.clone().into()),
                    _ => self.extra.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone()),
                }
            }

            /// `$$options{$name} = $val`: store a value without any checks.
            pub fn put(&mut self, name: &str, v: impl Into<Sv>) {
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
    binary "Binary" Sv::Undef;
    byte_order "ByteOrder" Sv::Undef;
    byte_unit "ByteUnit" Sv::from("SI");
    charset "Charset" Sv::from("UTF8");
    charset_exif "CharsetEXIF" Sv::Undef;
    charset_file_name "CharsetFileName" Sv::Undef;
    charset_id3 "CharsetID3" Sv::from("Latin");
    charset_iptc "CharsetIPTC" Sv::from("Latin");
    charset_photoshop "CharsetPhotoshop" Sv::from("Latin");
    charset_quick_time "CharsetQuickTime" Sv::from("MacRoman");
    charset_riff "CharsetRIFF" Sv::Int(0);
    compact "Compact" Sv::hash(Hv::new());
    composite "Composite" Sv::Int(1);
    compress "Compress" Sv::Undef;
    coord_format "CoordFormat" Sv::Undef;
    date_format "DateFormat" Sv::Undef;
    debug "Debug" Sv::Undef;
    duplicates "Duplicates" Sv::Int(1);
    escape "Escape" Sv::Undef;
    exclude "Exclude" Sv::Undef;
    extended_xmp "ExtendedXMP" Sv::Int(1);
    extract_embedded "ExtractEmbedded" Sv::Undef;
    fast_scan "FastScan" Sv::Undef;
    filter "Filter" Sv::Undef;
    filter_w "FilterW" Sv::Undef;
    fix_base "FixBase" Sv::Undef;
    geolocation "Geolocation" Sv::Undef;
    geoloc_alt_names "GeolocAltNames" Sv::Int(1);
    geoloc_feature "GeolocFeature" Sv::Undef;
    geoloc_min_pop "GeolocMinPop" Sv::Undef;
    geoloc_max_dist "GeolocMaxDist" Sv::Undef;
    geo_max_int_secs "GeoMaxIntSecs" Sv::Int(1800);
    geo_max_ext_secs "GeoMaxExtSecs" Sv::Int(1800);
    geo_max_hdop "GeoMaxHDOP" Sv::Undef;
    geo_max_pdop "GeoMaxPDOP" Sv::Undef;
    geo_min_sats "GeoMinSats" Sv::Undef;
    geo_h_pos_err "GeoHPosErr" Sv::Undef;
    geo_speed_ref "GeoSpeedRef" Sv::Undef;
    geo_user_tag "GeoUserTag" Sv::Undef;
    global_time_shift "GlobalTimeShift" Sv::Undef;
    gps_quadrant "GPSQuadrant" Sv::Undef;
    hex_tag_ids "HexTagIDs" Sv::Int(0);
    html_dump "HtmlDump" Sv::Int(0);
    html_dump_base "HtmlDumpBase" Sv::Undef;
    ignore_groups "IgnoreGroups" Sv::Undef;
    ignore_minor_errors "IgnoreMinorErrors" Sv::Undef;
    ignore_tags "IgnoreTags" Sv::Undef;
    image_hash_type "ImageHashType" Sv::from("MD5");
    keep_utc_time "KeepUTCTime" Sv::Undef;
    lang "Lang" Sv::from("en");
    large_file_support "LargeFileSupport" Sv::Int(1);
    limit_long_values "LimitLongValues" Sv::Int(60);
    list_item "ListItem" Sv::Undef;
    list_join "ListJoin" Sv::from(", ");
    list_split "ListSplit" Sv::Undef;
    maker_notes "MakerNotes" Sv::Undef;
    md_item_tags "MDItemTags" Sv::Undef;
    missing_tag_value "MissingTagValue" Sv::Undef;
    no_mandatory "NoMandatory" Sv::Undef;
    no_multi_exif "NoMultiExif" Sv::Undef;
    no_pdf_list "NoPDFList" Sv::Undef;
    no_warning "NoWarning" Sv::Undef;
    password "Password" Sv::Undef;
    plot "Plot" Sv::Undef;
    print_csv "PrintCSV" Sv::Undef;
    print_conv "PrintConv" Sv::Int(1);
    quick_time_handler "QuickTimeHandler" Sv::Int(1);
    quick_time_pad "QuickTimePad" Sv::Undef;
    quick_time_und_lang "QuickTimeUndLang" Sv::Undef;
    quick_time_utc "QuickTimeUTC" Sv::Undef;
    request_all "RequestAll" Sv::Undef;
    request_tags "RequestTags" Sv::Undef;
    save_bin "SaveBin" Sv::Undef;
    save_format "SaveFormat" Sv::Undef;
    save_path "SavePath" Sv::Undef;
    scan_for_xmp "ScanForXMP" Sv::Undef;
    sort "Sort" Sv::from("Input");
    sort2 "Sort2" Sv::from("File");
    strict_date "StrictDate" Sv::Undef;
    strict_xmp "StrictXMP" Sv::Int(1);
    struct_ "Struct" Sv::Undef;
    struct_format "StructFormat" Sv::Undef;
    system_tags "SystemTags" Sv::Undef;
    system_time_res "SystemTimeRes" Sv::Int(0);
    time_zone "TimeZone" Sv::Undef;
    undef_tags "UndefTags" Sv::Undef;
    unknown "Unknown" Sv::Int(0);
    user_param "UserParam" default_user_param();
    validate "Validate" Sv::Undef;
    verbose "Verbose" Sv::Int(0);
    windows_long_path "WindowsLongPath" Sv::Int(is_windows().into());
    windows_wide_file "WindowsWideFile" Sv::Undef;
    write_mode "WriteMode" Sv::from("wcg");
    x_attr_tags "XAttrTags" Sv::Undef;
    xmp_auto_conv "XMPAutoConv" Sv::Int(1);
}

/// Default value of `UserParam`. ExifTool changes this hash in place, so parameters stay
/// defined after `ClearOptions`, and are the same in all ExifTool objects.
fn default_user_param() -> Sv {
    globals::with(|g| Sv::Hash(g.user_param.clone()))
}

impl Options {
    /// `exists $$options{$name}`
    fn exists(&self, name: &str) -> bool {
        self.get(name).is_some() || matches!(name, "Group#" | "TextOut")
    }

    /// All settings that aren't API options ("Group1" etc.).
    pub fn extra(&self) -> &[(PStr, Sv)] {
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
    pub default: Sv,
    pub description: &'static str,
    /// The option isn't mentioned in the documentation of ExifTool.
    pub undocumented: bool,
}

/// `AvailableOptions()`: all options for [`ExifTool::set_option`] with their default values. Options
/// of ExifTool that are deprecated or that work around errors in old modules of Perl don't
/// exist here (see docs/TESTING.md).
///
/// ```
/// let option = exifx::engine::options::available_options().find(|o| o.name == "ByteUnit").unwrap();
/// assert_eq!(option.default.to_text(), "SI");
/// assert_eq!(option.description, "units for byte conversions (SI or Binary)");
/// ```
///
/// @perl Image::ExifTool::AvailableOptions
pub fn available_options() -> impl Iterator<Item = OptionInfo> {
    let exists = |name: &str| Options::NAMES.contains(&name) || matches!(name, "TextOut" | "Group#");
    let known = pdata!("@ExifTool.pm/availableOptions").items().filter(move |o| exists(o.at(0).map_or("", |n| n.text())));
    known.map(|o| OptionInfo {
        name: o.at(0).map_or("", |n| n.text()),
        default: o.at(1).map(|v| v.to_sv()).unwrap_or_default(),
        description: o.at(2).map_or("", |d| d.text()),
        undocumented: o.at(3).is_some_and(|f| f.to_sv().truthy()),
    })
}

/// `$$options{$opt}{$key}` for an option which is a lookup.
fn lookup(opt: &Sv, key: &[u8]) -> bool {
    match opt {
        Sv::Hash(h) => h.borrow().get(key).is_some_and(Sv::truthy),
        _ => false,
    }
}

impl ExifTool {
    /// `$self->Options($name)`: the value of an option. The name isn't case
    /// sensitive. Known options are faster to read directly: `et.options.unknown`.
    pub fn option(&self, name: &str) -> Sv {
        let key = self.fix_option_name(name).0;
        if key == "TextOut" {
            return self.options.text_out.to_perl();
        }
        let v = self.options.get(&key).unwrap_or_default();
        match (&v, &key[..]) {
            // (the setting is kept in the hash)
            (Sv::Hash(_), "Compact") => v.get(&key),
            _ => v,
        }
    }

    /// Call a function with other options, and restore the original options afterwards: the
    /// options in the arguments of Perl's `ImageInfo` and `GetInfo`. If there is a "Group#"
    /// option, none of the "Group#" options that were set before are used.
    ///
    /// ```no_run
    /// let mut et = exifx::ExifTool::new();
    /// // unconverted values of EXIF tags
    /// let opts = [("Group0", "EXIF".into()), ("PrintConv", 0.into())];
    /// let info = et.with_options(&opts, |et| et.image_info("photo.jpg", &[]));
    /// ```
    pub fn with_options<R>(&mut self, opts: &[(&str, Sv)], f: impl FnOnce(&mut ExifTool) -> R) -> R {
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

    /// `$self->Options($name => $value)`: change an option. Returns its old value.
    ///
    /// @perl Image::ExifTool::Options
    pub fn set_option(&mut self, name: &str, val: impl Into<Sv>) -> Sv {
        let mut new: Sv = val.into();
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
                    self.options.lang = Sv::from(lang);
                    self.cur_lang = None;
                } else if pdata!("@Image::ExifTool::langs").items().any(|l| l.text() == lang) {
                    // make sure the language is available
                    if let Some(t) = crate::data::Node::root(&format!("Image::ExifTool::Lang::{lang}::Translate")) {
                        require(&format!("Image::ExifTool::Lang::{lang}"));
                        self.cur_lang = Some(t);
                        self.options.lang = Sv::from(lang);
                    }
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
                    let name = new.to_pstr();
                    match super::charset::charset_name(&name) {
                        Some(c) => self.options.put(param, c),
                        None => warn(pcat!["Invalid Charset ", name, "\n"]),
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
            "TextOut" => {
                old = self.options.text_out.to_perl();
                self.options.text_out = OutFile::from_perl(&new).unwrap_or_else(OutFile::stdout);
            }
            "RequestTags" => {
                if new.is_undef() {
                    self.options.request_tags = Sv::Undef; // clear the list
                    return old;
                }
                // parse list from delimited string if necessary
                let mut l = list_or_words(&new, b"-?*:");
                super::shortcuts::expand(&mut l, false);
                // add to existing list
                if !self.options.request_tags.truthy() {
                    self.options.request_tags = Sv::list(Vec::new());
                }
                for t in l {
                    let Some((grps, tag)) = split_tag_arg(&t, true) else { continue };
                    if !tag.is_empty() && tag != b"0" {
                        self.options.request_tags.push(Sv::from(tag.to_ascii_lowercase()));
                    }
                    // add requested groups with trailing colon
                    let last = grps.iter().rposition(|&b| b != b':').map_or(0, |i| i + 1);
                    for g in grps[..last].split(|&b| b == b':').filter(|_| last > 0) {
                        let g = [&g.to_ascii_lowercase()[..], b":"].concat();
                        self.options.request_tags.push(Sv::from(g));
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
                    Some(v @ Sv::Hash(_)) => v,
                    _ => Sv::hash(Hv::new()),
                };
                if let Sv::Hash(h) = &cur {
                    for t in l {
                        if let Some((_, tag)) = split_tag_arg(&t, false) {
                            h.borrow_mut().insert(tag.to_ascii_lowercase().into(), Sv::Int(1));
                        }
                    }
                }
                self.options.put(param, cur);
            }
            "ListJoin" => {
                self.options.list = Some(new.is_undef());
                if new.is_defined() {
                    self.options.list_sep = new.to_pstr();
                }
                self.options.list_join = new;
            }
            "Compact" => {
                let mut compact = Hv::new();
                if let Some(h) = new.as_hash() {
                    compact = h.clone(); // (undocumented)
                } else {
                    if new.is_defined() {
                        for w in words(&new.to_pstr(), b"") {
                            let Some(set) = pdata!("ExifTool.pm/compactOpt").lookup(w.to_ascii_lowercase()) else {
                                warn(pcat!["Invalid ", param, " setting '", w, "'\n"]);
                                return old;
                            };
                            if set.kind() == crate::data::Kind::List {
                                for s in set.items() {
                                    compact.insert(s.to_pstr(), Sv::Int(1));
                                }
                            } else {
                                compact.insert(set.to_pstr(), Sv::Int(1));
                            }
                        }
                    }
                    if self.options.xmp_shorthand {
                        compact.insert("Shorthand".into(), Sv::Int(1));
                    }
                    compact.insert(param.into(), new); // preserve most recent setting
                }
                self.options.compact = Sv::hash(compact);
            }
            "NoWarning" => {
                // validate regular expression
                if new.is_defined() {
                    if let Err(e) = crate::perl::Regex::new(&new.to_pstr(), "") {
                        let e = globals::clean_warning(Some(&e)).unwrap_or_default();
                        warn(pcat!["NoWarning: ", e, "\n"]);
                        return old;
                    }
                }
                // add to existing expression if specified
                if plus && old.is_defined() {
                    new = if new.is_defined() { pcat![old.to_pstr(), "|", new.to_pstr()].into() } else { old.clone() };
                }
                self.options.no_warning = new;
            }
            "ImageHashType" => {
                let v = new.to_text().to_ascii_uppercase();
                if new.is_undef() {
                    warn(format!("Can't set {param} to undef\n"));
                } else if matches!(&v[..], "MD5" | "SHA256" | "SHA512") {
                    self.options.image_hash_type = Sv::from(v);
                } else {
                    warn(pcat!["Invalid ", param, " setting '", new.to_pstr(), "'\n"]);
                }
            }
            "StructFormat" => {
                if new.is_defined() {
                    let v = new.to_text().to_ascii_uppercase();
                    if !matches!(&v[..], "JSON" | "JSONQ") {
                        warn(pcat!["Invalid ", param, " setting '", new.to_pstr(), "'\n"]);
                        return old;
                    }
                    new = Sv::from(v);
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
                    Sv::from("SI")
                } else if v.starts_with('I') || v.contains('B') {
                    Sv::from("Binary")
                } else {
                    warn(pcat!["Invalid ", param, " setting '", new.to_pstr(), "'\n"]);
                    return old;
                };
            }
            "Plot" => {
                // add to existing plot settings
                if old.is_defined() && new.is_defined() {
                    new = Sv::from([&old.to_pstr()[..], b",", &new.to_pstr()].concat());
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
            p if p.eq_ignore_ascii_case("geodir") => crate::formats::geolocation::set_geo_dir(new),
            _ => {
                match param {
                    "Escape" => {
                        self.escape_proc = match &new.to_text()[..] {
                            "XML" => {
                                require("Image::ExifTool::XMP");
                                Some(super::Escape::Xml)
                            }
                            "HTML" => {
                                require("Image::ExifTool::HTML");
                                Some(super::Escape::Html)
                            }
                            _ => None,
                        };
                        // must forget saved values since they depend on Escape method
                        self.both.clear();
                    }
                    "GlobalTimeShift" => self.global_time_offset = None, // reset our calculated offset
                    "TimeZone" if !new.to_pstr().is_empty() => {
                        crate::perl::modules::load("POSIX");
                        crate::perl::time::set_tz(&new.to_text());
                    }
                    // load Validate module if Validate option enabled
                    "Validate" if new.truthy() => require("Image::ExifTool::Validate"),
                    _ => {}
                }
                self.options.put(param, new);
            }
        }
        old
    }

    /// Set, change or delete user parameters.
    fn set_user_param(&mut self, new: Sv, old: Sv) -> Sv {
        // clear options if new value is undef
        if new.is_undef() {
            self.options.user_param = Sv::hash(Hv::new());
            return old;
        }
        let Some(table) = get_tag_table("Image::ExifTool::UserParam") else { return old };
        // allow initialization of entire UserParam hash
        if let Some(h) = new.as_hash() {
            let mut params = Hv::new();
            let mut keys: Vec<&PStr> = h.keys().collect();
            keys.sort();
            for k in keys {
                let lc = PStr::from(k.to_ascii_lowercase());
                params.insert(lc.clone(), h[k].clone());
                table.remove(&lc);
                add_tag_to_table(table, lc, TagInfo::named(k), false);
            }
            self.options.user_param = Sv::hash(params);
            return old;
        }
        let clean = |s: &[u8]| -> Vec<u8> {
            s.iter().copied().filter(|b| b.is_ascii_alphanumeric() || b"-_#".contains(b)).collect()
        };
        // (this is changed in place, even if it is shared with saved options)
        let params: HashRef = match &self.options.user_param {
            Sv::Hash(h) => h.clone(),
            _ => Rc::default(),
        };
        let text = new.to_pstr();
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
                    params.borrow_mut().insert(PStr::from(&key), Sv::Str(val));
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
        self.options.user_param = Sv::Hash(params);
        old
    }

    /// Set options to default values.
    ///
    /// @perl Image::ExifTool::ClearOptions
    pub fn clear_options(&mut self) {
        self.options = Options::default();
        // keep necessary member variables in sync with options
        self.cur_lang = None;
        self.escape_proc = None;
        // load user-defined default options
        if let Some(h) = globals::with(|g| g.user_options.clone()) {
            let list: Vec<(PStr, Sv)> = h.borrow().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            for (k, v) in list {
                self.set_option(&k.to_text(), v);
            }
        }
    }

    /// Is this (lower case) tag name listed in the `IgnoreTags` option?
    pub fn is_ignored_tag(&self, lc_tag: &[u8]) -> bool {
        lookup(&self.options.ignore_tags, lc_tag)
    }

    /// Is this (lower case) group name listed in the `IgnoreGroups` option?
    pub fn is_ignored_group(&self, lc_group: &[u8]) -> bool {
        lookup(&self.options.ignore_groups, lc_group)
    }

    /// `$$self{OPTIONS}{Compact}{$key}`
    pub fn compact(&self, key: &str) -> bool {
        self.options.compact.get(key).truthy()
    }
}

/// Items of a list, or the value itself, as strings.
pub(crate) fn to_list(v: &Sv) -> Vec<PStr> {
    match v {
        Sv::Array(a) => a.borrow().iter().map(Sv::to_pstr).collect(),
        other => vec![other.to_pstr()],
    }
}

fn str_list(l: Vec<PStr>) -> Sv {
    Sv::list(l.into_iter().map(Sv::Str).collect())
}

/// `$str =~ /[\w...]+/g`
fn words(s: &PStr, others: &[u8]) -> Vec<PStr> {
    let ok = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_' || others.contains(b);
    s.split(|b| !ok(b)).filter(|w| !w.is_empty()).map(PStr::from).collect()
}

fn list_or_words(v: &Sv, others: &[u8]) -> Vec<PStr> {
    if v.is_array() { to_list(v) } else { words(&v.to_pstr(), others) }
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
    fn text(v: &Sv) -> String {
        match v {
            Sv::Undef => "undef".into(),
            Sv::Array(a) => format!("[{}]", a.borrow().iter().map(text).collect::<Vec<_>>().join(" ")),
            Sv::Hash(h) => {
                let mut l: Vec<String> = h.borrow().iter().map(|(k, v)| format!("{k}={}", text(v))).collect();
                l.sort();
                format!("{{{}}}", l.join(" "))
            }
            v => v.to_text(),
        }
    }

    fn list(items: &[&str]) -> Sv {
        Sv::list(items.iter().map(|s| Sv::from(*s)).collect())
    }

    /// Set options and compare the old and the new value with those of `Options` in Perl.
    fn check(et: &mut ExifTool, cases: &[(&str, Sv, &str, &str)]) {
        for (name, val, old, new) in cases {
            assert_eq!(text(&et.set_option(name, val.clone())), *old, "old value of {name}");
            assert_eq!(text(&et.option(name.trim_end_matches('+'))), *new, "{name} = {}", text(val));
        }
    }

    #[test]
    fn values_of_options() {
        let mut et = ExifTool::new();
        let s = |s: &str| Sv::from(s);
        let all = "[a: y : x: make exif: -foo* b: c:]";
        check(
            &mut et,
            &[
                ("RequestTags", s("a::, :x:y, EXIF:Make#, -foo*"), "undef", "[a: y : x: make exif: -foo*]"),
                // (the old value is the same list)
                ("requesttags", list(&["::", "b:c:"]), all, all),
                ("RequestTags", Sv::Undef, all, "undef"),
                ("IgnoreGroups", s("EXIF:"), "undef", "{}"),
                ("NoWarning", s("abc"), "undef", "abc"),
                ("nowarning+", s("def"), "abc", "abc|def"),
                ("NoWarning+", Sv::Undef, "abc|def", "abc|def"),
                ("NoWarning", Sv::Undef, "abc|def", "undef"),
                ("NoWarning+", s("x"), "undef", "x"),
                ("ByteUnit", s("Metric"), "SI", "SI"),
                ("ByteUnit", s("binary"), "SI", "Binary"),
                ("ByteUnit", s("IT"), "Binary", "Binary"),
                ("ByteUnit", s("x"), "Binary", "Binary"),
                ("ByteUnit", Sv::Undef, "Binary", "Binary"),
                ("ByteUnit", s("Symbol"), "Binary", "SI"),
                ("StructFormat", s("jsonq"), "undef", "JSONQ"),
                ("StructFormat", s("xml"), "JSONQ", "JSONQ"),
                ("StructFormat", Sv::Undef, "JSONQ", "undef"),
                ("ImageHashType", s("sha256"), "MD5", "SHA256"),
                ("ImageHashType", s("x"), "SHA256", "SHA256"),
                ("Plot", s("a"), "undef", "a"),
                ("Plot", s("b"), "a", "a,b"),
                ("Plot", Sv::Undef, "a,b", "undef"),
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
                ("Lang", Sv::Undef, "de", "en"),
                ("group3", s("1"), "undef", "1"),
                ("Group3", s("2"), "1", "2"),
                ("GROUP#", s("3"), "undef", "3"),
                ("nosuch", s("1"), "undef", "1"),
                ("NOSUCH", s("2"), "1", "2"),
                ("Exclude", s("EXIF:Make#"), "undef", "[EXIF:Make]"),
                ("Exclude", Sv::Undef, "[EXIF:Make]", "undef"),
            ],
        );
    }

    #[test]
    fn options_that_change_others() {
        let mut et = ExifTool::new();
        let s = |s: &str| Sv::from(s);
        check(&mut et, &[("Compact", s("NoPadding NoNewline shorthand"), "undef", "NoPadding NoNewline shorthand")]);
        let compact = "{Compact=NoPadding NoNewline shorthand NoNewline=1 NoPadding=1 Shorthand=1}";
        assert_eq!(text(&et.options.compact), compact);
        check(
            &mut et,
            &[
                ("Compact", s("xx"), "NoPadding NoNewline shorthand", "NoPadding NoNewline shorthand"),
                ("Compact", Sv::Undef, "NoPadding NoNewline shorthand", "undef"),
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
        check(&mut et, &[("ListJoin", Sv::Undef, " - ", "undef")]);
        assert_eq!(lists(&et), (Some(true), " - ".into()));
    }

    #[test]
    fn user_parameters() {
        let mut et = ExifTool::new();
        let set = |et: &mut ExifTool, v: Sv, old: &str, params: &str, tags: &str| {
            let given = text(&v);
            assert_eq!(text(&et.set_option("UserParam", v)), old, "old value for {given}");
            assert_eq!(text(&et.options.user_param), params, "after {given}");
            let table = get_tag_table("Image::ExifTool::UserParam").unwrap();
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
        set(&mut et, Sv::hash(all), "{0=zero abc=3=4 new=1 q=1}", "{0=3 a=2 b=1}", tags);
        set(&mut et, Sv::Undef, "{0=3 a=2 b=1}", "{}", tags);
        set(&mut et, "z=1".into(), "undef", "{z=1}", &format!("{tags} z:TagZ"));
        assert_eq!(text(&other.options.user_param), "{0=zero abc=3=4 new=1 q=1}");
    }
}
