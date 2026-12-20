// SPDX-License-Identifier: GPL-3.0-or-later
//! Names of lenses: finding the lens among several with the same LensType.

use super::{arg, number};
use crate::data::Node;
use crate::engine::convert::is_float;
use crate::engine::table::require;
use crate::engine::tag::{Conv, TagRef};
use crate::engine::{globals, ExifTool};
use crate::formats::canon;
use crate::perl::regex::split_words;
use crate::perl::{num, HashRef, PStr, Regex, Sv};
use crate::{pdata, rx};
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;

/// `PrintLensInfo($val)`: "12-20mm f/3.8-4.5" from the minimum and maximum focal length
/// and the f-numbers at these focal lengths.
///
/// @perl Image::ExifTool::Exif::PrintLensInfo
pub fn print_lens_info(val: &Sv) -> Sv {
    let mut a = split_words(&val.to_pstr());
    if a.len() != 4 {
        return val.clone();
    }
    for v in &mut a {
        let mut n = Sv::from(&*v);
        if is_float(&mut n) {
            *v = n.to_pstr();
        } else if *v == "inf" || *v == "undef" {
            *v = "?".into();
        } else {
            return val.clone();
        }
    }
    let range = |from: &PStr, to: &PStr| {
        // (the Pentax Q writes zero for upper value of fixed-focal-length lenses)
        if Sv::from(to).truthy() && to != from { format!("{from}-{to}") } else { from.to_string() }
    };
    format!("{}mm f/{}", range(&a[0], &a[1]), range(&a[2], &a[3])).into()
}

/// `GetLensInfo($lens, $unknown)`: minimum and maximum focal length and aperture from the
/// name of a lens. With `unknown`, a "?" is accepted and returned as "undef".
///
/// @perl Image::ExifTool::Exif::GetLensInfo
pub fn get_lens_info(lens: &[u8], unknown: bool) -> Option<[PStr; 4]> {
    let number = if unknown { r"(\d+(?:\.\d+)?|\?)" } else { r"(\d+(?:\.\d+)?)" };
    let range = format!("{number}(?:-{number})?");
    let re = format!(r"{range}\s*mm.*?(?:[fF]\/?\s*){range}");
    let re = Regex::cached(re.as_bytes(), "").ok()?;
    let c = re.captures(lens)?;
    // ($1=short focal, $2=long focal, $3=max aperture wide, $4=max aperture tele)
    let or = |i: usize, default: usize| {
        let v = c.pstr(i);
        let v = if Sv::from(&v).truthy() { v } else { c.pstr(default) };
        if unknown && v == "?" { "undef".into() } else { v }
    };
    Some([or(1, 1), or(2, 1), or(3, 3), or(4, 3)])
}

/// `MatchLensModel($try, $lensModel)`: reduce a list of possible lenses to those that
/// fit the value of LensModel. At least one is left.
///
/// @perl Image::ExifTool::Exif::MatchLensModel
pub fn match_lens_model(lenses: &mut Vec<PStr>, model: &[u8]) {
    if model.is_empty() || model == b"0" {
        return;
    }
    let filter = |lenses: &mut Vec<PStr>, re: &str, flags: &str| {
        let Ok(re) = Regex::cached(re.as_bytes(), flags) else { return };
        if lenses.iter().any(|l| re.is_match(l)) {
            lenses.retain(|l| re.is_match(l));
        }
    };
    // filter by focal length
    if lenses.len() > 1 {
        if let Some(c) = rx!(r"((\d+-)?\d+mm)").captures(model) {
            filter(lenses, &c.text(1), "");
        }
    }
    // filter by aperture
    if lenses.len() > 1 {
        if let Some(c) = rx!(r"(?:F/?|1:)(\d+(\.\d+)?)"; "i").captures(model) {
            filter(lenses, &format!(r"(F/?|1:){}(\b|[A-Z])", c.text(1)), "i");
        }
    }
    // filter by model version, and other lens parameters
    for re in [rx!(r"\b(I+)\b"), rx!(r"\b(USM)\b")] {
        if lenses.len() > 1 {
            if let Some(c) = re.captures(model) {
                filter(lenses, &format!(r"\b{}\b", c.text(1)), "");
            }
        }
    }
}

/// Lookup of lens names by LensType: a table of a module, or the PrintConv of a tag.
#[derive(Clone)]
pub enum LensNames {
    Table(Node),
    Conv(HashRef),
}

impl LensNames {
    /// The lookup from a `PrintConv`, if it is a lookup. If there are several
    /// conversions then the first is used, and the second value is true.
    fn from_conv(conv: &Sv) -> Option<(LensNames, bool)> {
        match conv {
            Sv::Hash(h) => Some((LensNames::Conv(h.clone()), false)),
            Sv::Array(_) => match conv.at(0) {
                Sv::Hash(h) => Some((LensNames::Conv(h), true)),
                _ => None,
            },
            _ => None,
        }
    }

    /// `$$printConv{$lensType}`: name of a lens, if there is one.
    pub fn get(&self, id: impl AsRef<[u8]>) -> Option<PStr> {
        let v = match self {
            LensNames::Table(n) => n.lookup(id)?.to_sv(),
            LensNames::Conv(h) => h.borrow().get(id.as_ref()).cloned()?,
        };
        Some(v).filter(Sv::truthy).map(|v| v.to_pstr())
    }

    /// Names of all lenses with this LensType. The first is given without the summary of
    /// the others ("... or other lens").
    pub fn all(&self, id: &PStr) -> Vec<PStr> {
        let Some(first) = self.get(id) else { return Vec::new() };
        let mut list = vec![before_or(&first)];
        list.extend((1..).map_while(|i| self.get(format!("{id}.{i}"))));
        list
    }

    /// Is this the lookup of `Canon.pm`?
    pub fn is_canon(&self) -> bool {
        let canon = pdata!("Image::ExifTool::Canon::canonLensTypes");
        match self {
            LensNames::Table(n) => *n == canon,
            // (the tags refer to the same lookup, but have their own copy here)
            LensNames::Conv(h) => {
                let h = h.borrow();
                h.len() == canon.len() && canon.iter().next().is_some_and(|(k, _)| h.contains_key(k))
            }
        }
    }
}

/// Everything before the first " or ", like `s/ or .*//s`.
fn before_or(name: &PStr) -> PStr {
    match name.windows(4).position(|w| w == b" or ") {
        Some(i) => name.slice(..i),
        None => name.clone(),
    }
}

/// `$Image::ExifTool::userLens{$lens}`: is this one of the user's lenses?
pub fn is_user_lens(lens: &PStr) -> bool {
    globals::with(|g| g.user_lenses.contains(lens))
}

/// Names of Sony E-mount lenses for LensType 65535, numbered in the order of their
/// LensType2.
fn sony_e_lenses() -> LensNames {
    static LENSES: OnceLock<Vec<(String, Vec<u8>)>> = OnceLock::new();
    let lenses = LENSES.get_or_init(|| {
        let mut all: Vec<(&[u8], Node)> = pdata!("Image::ExifTool::Sony::sonyLensTypes2").iter().collect();
        all.sort_by_key(|&(k, _)| k);
        let mut out: Vec<(String, Vec<u8>)> = Vec::new();
        for (_, name) in all {
            // (without /s, so this removes only the rest of the line)
            let name = match rx!(r" or .*").replace(name.bytes(), |_| PStr::EMPTY) {
                Some(n) => n.into_vec(),
                None => name.bytes().to_vec(),
            };
            if !out.iter().any(|(_, n)| *n == name) {
                let id = if out.is_empty() { "65535".into() } else { format!("65535.{}", out.len()) };
                out.push((id, name));
            }
        }
        out
    });
    let map = lenses.iter().map(|(id, n)| (PStr::from(id), Sv::from(&n[..]))).collect();
    LensNames::Conv(Rc::new(RefCell::new(map)))
}

/// A number from a tag. If it isn't one, there is a warning when it is used for the first time.
pub struct TagNumber<'a> {
    value: &'a Sv,
    number: OnceCell<f64>,
}

impl<'a> TagNumber<'a> {
    /// The number of a value.
    pub fn new(value: &'a Sv) -> Self {
        TagNumber { value, number: OnceCell::new() }
    }

    /// The number of a value if it is true, that is if it isn't missing, zero or empty.
    pub fn if_true(value: &'a Sv) -> Option<Self> {
        value.truthy().then(|| TagNumber::new(value))
    }

    /// The value itself.
    fn value(&self) -> &'a Sv {
        self.value
    }

    /// Is the value true?
    pub fn is_true(&self) -> bool {
        self.value.truthy()
    }

    /// The number, for an operation with this name in the messages of Perl.
    pub fn get(&self, op: &str) -> f64 {
        *self.number.get_or_init(|| number(self.value, op))
    }
}

/// Try to identify the lens if several have the same LensType. The arguments are:
/// LensType (printed), its PrintConv, LensSpec (printed), LensType, FocalLength,
/// MaxAperture, MaxApertureValue, MinFocalLength, MaxFocalLength, LensModel,
/// LensFocalRange and LensSpec.
///
/// @perl Image::ExifTool::Exif::PrintLensID
pub fn print_lens_id(et: &mut ExifTool, a: &[Sv]) -> Sv {
    // this logic relies on the LensType lookup:
    if arg(a, 3).is_undef() {
        return Sv::Undef;
    }
    let mut type_name = arg(a, 0).clone();
    let mut lens_type = arg(a, 3).clone();
    // get print conversion hash if necessary
    let mut conv = arg(a, 1).clone();
    if !conv.truthy() {
        let tag = et.tag_info.get("LensType".as_bytes()).cloned();
        conv = tag.and_then(|t: TagRef| t.print_conv()).map_or(Sv::Undef, |c: Conv| c.to_sv());
    }
    let mut names = match LensNames::from_conv(&conv) {
        Some((names, false)) => names,
        Some((names, true)) => {
            let first = |v: &Sv, end: u8| Sv::from(v.to_pstr().split(|&b| b == end).next().unwrap_or_default());
            type_name = first(&type_name, b';');
            lens_type = first(&lens_type, b' ');
            names
        }
        // just copy LensType PrintConv value if it was a lens name
        // (Olympus or Panasonic -- just exclude things like Nikon and Leaf LensType)
        None => {
            let name = type_name.to_pstr();
            if name.windows(2).any(|w| w == b"mm") {
                return type_name;
            }
            let fixed = rx!(r"(\d)\/F").replace(&name, |c| [&c[1], b"mm F"].concat().into());
            return fixed.map_or(Sv::Undef, Sv::from);
        }
    };
    // get LensSpec information if available (Sony)
    let spec = arg(a, 2).to_pstr();
    let spec_info = if arg(a, 2).truthy() { get_lens_info(&spec, false) } else { None };
    // (make sure that focal length and aperture aren't zero)
    let spec_info = spec_info.filter(|s| Sv::from(&s[0]).truthy() && Sv::from(&s[2]).truthy());
    // use MaxApertureValue if MaxAperture is not available
    let max_aperture = TagNumber::if_true(arg(a, 5)).or_else(|| TagNumber::if_true(arg(a, 6)));
    let focal_length = TagNumber::new(arg(a, 4));
    let mut focal_range = (arg(a, 7).clone(), arg(a, 8).clone());
    let range = arg(a, 10).to_pstr();
    if let Some(c) = rx!(r"^(\d+)(?: (?:to )?(\d+))?$").captures(&range).filter(|_| range.truthy()) {
        let long = Sv::from(c.pstr(2));
        focal_range = (c.pstr(1).into(), if long.truthy() { long } else { c.pstr(1).into() });
    }
    let model = arg(a, 9).to_pstr();
    let has_model = arg(a, 9).truthy();

    if et.str("Make") == "SONY" {
        if lens_type.str_eq("65535") {
            // patch for manual lens (forum17379)
            if let Some(name) = names.get("65535").filter(|_| !focal_length.is_true()) {
                // (without MaxAperture this is the value of MaxApertureValue)
                let aperture = max_aperture.as_ref().map(TagNumber::value).unwrap_or(arg(a, 6));
                if number_of(aperture, "$maxAperture", "numeric eq (==)") == 1.0 {
                    return name.into();
                }
            }
            // handle Sony E-type lenses when LensType2 isn't valid (NEX/ILCE models only)
            if rx!(r"NEX|ILCE").is_match(&et.str("Model")) {
                require("Image::ExifTool::Sony");
                names = sony_e_lenses();
            }
        } else {
            let id = num::numify_warn(&lens_type, "numeric ne (!=)").to_int();
            if let Some((other, new_id)) = adapted_lens(id).filter(|_| id != 0xff00) {
                names = other;
                lens_type = new_id.into();
                if let Some(name) = names.get(new_id.to_string()) {
                    type_name = name.into();
                }
            }
        }
    // (Min/MaxFocalLength may report the current focal length for Tamron zoom lenses)
    } else if focal_range.0.truthy()
        && focal_range.1.truthy()
        && !(has_model && rx!(r"^TAMRON.*-\d+mm").is_match(&model))
    {
        // Canon (and some other makes) include makernote information
        // which allows better lens identification
        require("Image::ExifTool::Canon");
        let lens = canon::Lens {
            lens_type: lens_type.to_pstr(),
            short_focal: TagNumber::new(&focal_range.0),
            long_focal: TagNumber::new(&focal_range.1),
            max_aperture,
            model: arg(a, 9),
        };
        return canon::print_lens_id(&names, &lens).into();
    }
    let id = lens_type.to_pstr();
    let Some(full_name) = names.get(&id) else {
        return if has_model { model.into() } else { type_name };
    };
    if names.get(format!("{id}.1")).is_none() {
        return full_name.into();
    }
    // attempt to determine actual lens
    let search = LensSearch { spec: &spec, spec_info, focal_length, max_aperture };
    let found = search.find(&names.all(&id));
    // return the user-defined lens if it exists
    if !found.user.is_empty() {
        // choose the best match if we have more than one
        if found.user.len() > 1 {
            for list in [&found.best, &found.matches] {
                let good: Vec<PStr> = list.iter().filter(|l| is_user_lens(l)).cloned().collect();
                if !good.is_empty() {
                    return join_or(&good);
                }
            }
        }
        return join_or(&found.user);
    }
    // return the best match(es) from the possible lenses, after checking against LensModel
    let mut best = if found.best.is_empty() { found.matches } else { found.best };
    if !best.is_empty() {
        match_lens_model(&mut best, &model);
        return join_or(&best);
    }
    if has_model && full_name.windows(4).any(|w| w == b" or ") {
        return model.into(); // (eg. Sony NEX-5N)
    }
    full_name.into()
}

/// The number of a value that may be missing. `name` is the variable in the original.
fn number_of(value: &Sv, name: &str, op: &str) -> f64 {
    if value.is_undef() {
        num::warn_undef_var(name, op);
        return 0.0;
    }
    number(value, op)
}

/// Join lens names with " or ".
pub(crate) fn join_or(names: &[PStr]) -> Sv {
    names.join(&b" or "[..]).into()
}

/// Lookup and LensType for a lens on a Sony camera with an adapter that adds an offset to
/// the LensType of another make (ref Jos Roost).
fn adapted_lens(id: i64) -> Option<(LensNames, i64)> {
    // Metabones Canon EF to E-mount adapters add 0xef00, 0xbc00 or 0x7700 to the
    // high byte for 2-byte Canon LensType values, so we need to adjust for these.
    // Offset 0xef00 is also used by Sigma MC-11, Fotodiox and Viltrox EF-E adapters.
    // Have to exclude A-mount Sigma Filtermatic with 'odd' LensType=0xff00.
    require("Image::ExifTool::Minolta");
    if pdata!("Image::ExifTool::Minolta::metabonesID").lookup_int(id & 0xff00).is_some_and(|v| v.to_sv().truthy()) {
        require("Image::ExifTool::Canon");
        let offset = [0xef00, 0xbc00].into_iter().find(|&n| id >= n).unwrap_or(0x7700);
        return Some((LensNames::Table(pdata!("Image::ExifTool::Canon::canonLensTypes")), id - offset));
    }
    // Test for Sigma MC-11 SA-E adapter with Sigma SA lens using 0x4900 offset.
    // (upper limit of test cuts off two highest Sigma lenses, but prevents
    // conflict with old Minolta 25xxx and higher ID's)
    if (0x4900..=0x590a).contains(&id) {
        require("Image::ExifTool::Sigma");
        return Some((LensNames::Table(pdata!("Image::ExifTool::Sigma::sigmaLensTypes")), id - 0x4900));
    }
    None
}

/// What is known about a lens, for choosing among several with the same LensType.
struct LensSearch<'a> {
    spec: &'a [u8],
    spec_info: Option<[PStr; 4]>,
    focal_length: TagNumber<'a>,
    max_aperture: Option<TagNumber<'a>>,
}

/// Result of a [`LensSearch`].
#[derive(Default)]
struct LensMatches {
    /// Lenses that aren't ruled out.
    matches: Vec<PStr>,
    /// Lenses with the closest maximum aperture.
    best: Vec<PStr>,
    user: Vec<PStr>,
}

impl LensSearch<'_> {
    fn find(&self, lenses: &[PStr]) -> LensMatches {
        let mut out = LensMatches::default();
        let mut diff: Option<f64> = None;
        for lens in lenses {
            if is_user_lens(lens) {
                out.user.push(lens.clone());
            }
            // short focal, long focal, max aperture at short focal, at long focal
            let Some(info) = get_lens_info(lens, false).filter(|i| Sv::from(&i[0]).truthy()) else { continue };
            let [mut sf, mut lf, mut sa, mut la] = info.map(|v| Sv::from(v).to_num());
            // check against LensSpec parameters if available
            if let Some(spec) = &self.spec_info {
                let [sf0, lf0, sa0, la0] = spec.clone().map(|v| Sv::from(v).to_num());
                let differs = |a: f64, b: f64, limit: f64| (a - b).abs() > limit;
                if differs(sf, sf0, 0.5) || differs(sa, sa0, 0.15) || differs(lf, lf0, 0.5) || differs(la, la0, 0.15) {
                    continue;
                }
                // the basic parameters match, but also check against additional lens features:
                // for Sony A and E lenses, the full LensSpec string should match with end of
                // LensType, excluding any part between () at the end, and preceded by a space
                // (the space ensures that e.g. Zeiss Loxia 21mm having LensSpec "E 21mm F2.8"
                // will not be identified as "Sony FE 21mm F2.8 (SEL28F20 + SEL075UWC)")
                if self.has_spec(lens) {
                    out.best = vec![lens.clone()];
                    break;
                }
                // exactly-matching Sony lens should have been found above, so only add
                // non-Sony lenses
                if !lens.starts_with(b"Sony ") {
                    out.best.push(lens.clone());
                }
                continue;
            }
            // adjust focal length and aperture if teleconverter is attached (Minolta)
            if let Some(c) = rx!(r" \+ .*? (\d+(\.\d+)?)x( |$)").captures(lens) {
                let factor = Sv::from(c.pstr(1)).to_num();
                for v in [&mut sf, &mut lf, &mut sa, &mut la] {
                    *v *= factor;
                }
            }
            // see if we can rule out this lens using FocalLength and MaxAperture
            let focal = &self.focal_length;
            let focal = focal.is_true().then(|| focal.get("numeric lt (<)"));
            if focal.is_some_and(|f| f < sf - 0.5 || f > lf + 0.5) {
                continue;
            }
            if let Some(max) = &self.max_aperture {
                let max = max.get("numeric lt (<)");
                // it seems that most manufacturers set MaxAperture and MaxApertureValue
                // to the maximum aperture (smallest F number) for the current focal length
                // of the lens, so assume that MaxAperture varies with focal length and find
                // the closest match (this is somewhat contrary to the EXIF specification which
                // states "The smallest F number of the lens", without mention of focal length)
                if max < sa - 0.15 || max > la + 0.15 {
                    continue; // (0.15 is arbitrary)
                }
                // now determine the best match for this aperture
                let d = (max - self.expected_aperture(sf, lf, sa, la)).abs();
                if let Some(diff) = diff {
                    if d > diff + 0.15 {
                        continue; // (0.15 is arbitrary)
                    }
                    if d < diff - 0.15 {
                        out.best.clear();
                    }
                }
                diff = Some(d);
                out.best.push(lens.clone());
            }
            out.matches.push(lens.clone());
        }
        out
    }

    /// Approximate maximum aperture at the focal length.
    fn expected_aperture(&self, sf: f64, lf: f64, sa: f64, la: f64) -> f64 {
        if sf == lf || sa == la {
            return sa; // either 1) prime lens or 2) fixed-aperture zoom
        }
        let op = "numeric le (<=)";
        let focal = match self.focal_length.value() {
            v if v.is_undef() => number_of(v, "$focalLength", op),
            _ => self.focal_length.get(op),
        };
        if focal <= sf {
            sa // 3) zoom at min focal
        } else if focal >= lf {
            la
        } else {
            // assume a log-log variation of max aperture with focal length
            // (see http://regex.info/blog/2006-10-05/263)
            (sa.ln() + (la.ln() - sa.ln()) / (lf.ln() - sf.ln()) * (focal.ln() - sf.ln())).exp()
        }
    }

    /// Does the name of a lens end with the LensSpec, apart from "GM" or text in brackets?
    fn has_spec(&self, lens: &[u8]) -> bool {
        let spec = [b" ", self.spec].concat();
        lens.windows(spec.len()).enumerate().filter(|(_, w)| *w == spec).any(|(i, _)| {
            matches!(&lens[i + spec.len()..], b"" | b"\n" | b" GM" | b" GM\n" | [b' ', b'(', ..])
        })
    }
}

