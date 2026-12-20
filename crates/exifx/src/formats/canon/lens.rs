// SPDX-License-Identifier: GPL-3.0-or-later
//! Identification of lenses and sensor sizes.

use crate::engine::config::is_user_lens;
use crate::engine::ExifTool;
use crate::formats::exif::lens::{join_or, match_lens_model, LensNames, TagNumber};
use crate::perl::{warn, HashRef, PStr, Regex, Sv};
use crate::{psprintf, rx};

/// A teleconverter: its factor as text and as a number.
type Converter = (PStr, f64);

/// Factors of all teleconverters, and 1 for no teleconverter.
fn converters() -> Vec<Converter> {
    ["1", "1.4", "2", "2.8"].iter().map(|s| converter(s.as_bytes())).collect()
}

fn converter(factor: &[u8]) -> Converter {
    (factor.into(), Sv::from(factor).to_num())
}

/// `LensWithTC($lens, $shortFocal)`: name of a lens with the teleconverter, if the focal
/// length shows that there is one.
///
/// @perl Image::ExifTool::Canon::LensWithTC
pub fn lens_with_tc(lens: &PStr, short_focal: &TagNumber) -> PStr {
    // add teleconverter multiplication factor if applicable
    // (and if the LensType doesn't already include one)
    if rx!(r"x$").is_match(lens) {
        return lens.clone();
    }
    let Some(c) = rx!(r"(\d+)").captures(lens) else { return lens.clone() };
    let focal = Sv::from(c.pstr(1)).to_num(); // short focal length
    let short_focal = short_focal.get("subtraction (-)");
    match converters().iter().find(|(_, n)| (short_focal - focal * n).abs() <= 0.9) {
        Some((name, n)) if *n > 1.0 => format!("{lens} + {name}x").into(),
        _ => lens.clone(),
    }
}

/// `CalcSensorDiag($self)`: sensor diagonal of a Canon camera in mm.
///
/// This algorithm is fairly reliable, but has been found to give incorrect values for some
/// firmware versions of the EOS 20D, A310, SD40 and IXUS 65
/// (ref <http://wyw.dcweb.cn/download.asp?path=&file=jhead-2.96-ccdwidth_hack.zip>)
///
/// @perl Image::ExifTool::Canon::CalcSensorDiag
pub fn calc_sensor_diag(et: &ExifTool) -> Option<f64> {
    // calculation is based on the rational value of FocalPlaneX/YResolution
    // (most Canon cameras store the sensor size in the denominator)
    let rational = |tag: &str| {
        let r = et.tag_extra.get(tag.as_bytes())?.rational.clone()?;
        let mut parts = r.split(|b| matches!(b, b' ' | b'/')).map(|s| Sv::from(s).to_num());
        Some((parts.next()?, parts.next().unwrap_or(0.0)))
    };
    // assumptions: 1) numerators are image width/height * 1000
    // 2) denominators are sensor width/height in inches * 1000
    let (width, sensor_width) = rational("FocalPlaneXResolution")?;
    let (height, sensor_height) = rational("FocalPlaneYResolution")?;
    // verify assumptions as best we can:
    // numerators are always divisible by 1000
    let ok = width % 1000.0 == 0.0
        && height % 1000.0 == 0.0
        // at least 640x480 pixels (DC models)
        && width >= 640_000.0
        && height >= 480_000.0
        // ... but not too big!
        && width < 10_000_000.0
        && height < 10_000_000.0
        // minimum sensor size is 0.061 inches (DC models)
        && (61.0..1500.0).contains(&sensor_width)
        && (61.0..1000.0).contains(&sensor_height)
        // sensor isn't square (may happen if rationals have been reduced)
        && sensor_width != sensor_height;
    ok.then(|| (sensor_width * sensor_width + sensor_height * sensor_height).sqrt() * 0.0254)
}

/// What is known about the lens that was used.
pub struct Lens<'a> {
    pub lens_type: PStr,
    /// Minimum and maximum focal length.
    pub short_focal: TagNumber<'a>,
    pub long_focal: TagNumber<'a>,
    pub max_aperture: Option<TagNumber<'a>>,
    /// LensModel (may be undefined)
    pub model: &'a Sv,
}

/// Lenses that fit, from the best to the worst match.
#[derive(Default)]
struct Found {
    /// Lenses with the right focal lengths and maximum aperture.
    matches: Vec<PStr>,
    /// Lenses with the right focal lengths.
    likely: Vec<PStr>,
    /// Lenses with the right minimum focal length.
    maybe: Vec<PStr>,
}

/// `PrintLensID($printConv, $lensType, $shortFocal, $longFocal, $maxAperture, $lensModel)`:
/// attempt to identify the specific lens if multiple lenses have the same LensType.
///
/// @perl Image::ExifTool::Canon::PrintLensID
pub fn print_lens_id(names: &LensNames, lens: &Lens<'_>) -> PStr {
    let id = &lens.lens_type;
    let is_unknown = id == "-1" || id == "65535";
    let has_model = lens.model.truthy();
    let model = lens.model.to_pstr();
    let name = if is_unknown { None } else { names.get(id) };
    if let Some(name) = name {
        // return this lens unless other lenses have the same LensType
        if names.get(format!("{id}.1")).is_none() {
            return lens_with_tc(&name, &lens.short_focal);
        }
        // make list of all possible matching lenses
        if let Some(found) = lens.select(&names.all(id)) {
            return found;
        }
    } else if has_model && rx!(r"\d").is_match(&model) {
        // use lens model as written by the camera
        // (add "Canon" to the start since the Canon cameras only understand Canon lenses)
        return if names.is_canon() { [b"Canon ", &model[..]].concat().into() } else { model };
    }
    let mut focal = PStr::EMPTY;
    if lens.short_focal.is_true() {
        let short = lens.short_focal.get("sprintf");
        let long = lens.long_focal.is_true().then(|| lens.long_focal.get("numeric ne (!=)"));
        focal = match long.filter(|long| *long != short) {
            Some(long) => psprintf!(" %d-%dmm", short, long),
            None => psprintf!(" %dmm", short),
        };
    }
    // (careful because Sigma LensType's may not be integer, so use string comparison)
    if is_unknown { format!("Unknown{focal}").into() } else { format!("Unknown ({id}){focal}").into() }
}

impl Lens<'_> {
    /// Choose among several lenses with the same LensType.
    fn select(&self, lenses: &[PStr]) -> Option<PStr> {
        // look for lens in user-defined lenses
        let user: Vec<&PStr> = lenses.iter().filter(|l| is_user_lens(l)).collect();
        let model = self.model.to_pstr();
        if self.model.is_undef() {
            warn("Use of uninitialized value $lensModel in pattern match (m//)\n");
        }
        let has_model = self.model.truthy();
        let found = self.find(lenses, &model);
        if let Some(first) = user.first() {
            // choose the best match if we have more than one
            if user.len() > 1 {
                for list in [&found.matches, &found.likely, &found.maybe] {
                    let good: Vec<PStr> = list.iter().filter(|l| is_user_lens_with_tc(l)).cloned().collect();
                    if !good.is_empty() {
                        return Some(join_or(&good).to_pstr());
                    }
                }
            }
            // default to returning the first user-defined lens
            return Some(lens_with_tc(first, &self.short_focal));
        }
        let mut matches = found.matches;
        // differentiate Sigma Art/Contemporary/Sports models
        if has_model && matches.len() > 1 {
            if let Some(c) = rx!(r"(\| [ACS])").captures(&model) {
                keep_if_any(&mut matches, |l| l.windows(3).any(|w| w == &c[1]));
            }
        }
        if matches.is_empty() {
            matches = if found.likely.is_empty() { found.maybe } else { found.likely };
        }
        // use LensModel focal length and aperture if necessary and available
        if has_model && matches.len() > 1 {
            let re = rx!(r"(\d+(?:\.\d+)?(?:-\d+(?:\.\d+)?)?) ?mm ?f\/?(\d+(?:\.\d+)?(?:-\d+(?:\.\d+)?)?)"; "i");
            let parameters = |name: &[u8]| re.captures(name).map(|c| (c.pstr(1), c.pstr(2)));
            if let Some(wanted) = parameters(&model) {
                keep_if_any(&mut matches, |l| parameters(l).is_some_and(|p| p == wanted));
            }
        }
        match_lens_model(&mut matches, &model);
        if matches.is_empty() { None } else { Some(join_or(&matches).to_pstr()) }
    }

    /// Find the lenses that fit, also with teleconverters.
    fn find(&self, lenses: &[PStr], model: &[u8]) -> Found {
        let mut converters = converters();
        let mut model_tc = None;
        if let Some(c) = rx!(r" \+ ((EXTENDER )?RF)?(\d+(\.\d*)?)x\b").captures(model) {
            // the EOS R5m2 doesn't scale FocalLength or MaxAperture for some adapted
            // 3rd-party EF lenses with an RF extender (eg. Sigma 85mm F1.4 DG HSM | Art
            // + RF1.4x reports 85 mm f/1.4), so also try without scaling (github488)
            converters = vec![converter(&c[3]), converter(b"1")];
            let rf = if c.get(1).is_some() { "RF" } else { "" }; // (Canon RF extender)
            model_tc = Some(format!("{rf}{}x", c.text(3)));
        }
        let mut found = Found::default();
        // attempt to determine actual lens
        // (loop through teleconverter scaling factors)
        for tc in &converters {
            for lens in lenses {
                self.try_lens(lens, tc, model_tc.as_deref(), &mut found);
            }
            if !found.maybe.is_empty() {
                break;
            }
        }
        found
    }

    /// Add a lens to those found if it fits with a teleconverter.
    fn try_lens(&self, lens: &PStr, tc: &Converter, model_tc: Option<&str>, found: &mut Found) {
        let re = rx!(r"(\d+)(?:-(\d+))?mm.*?(?:[fF]\/?)(\d+(?:\.\d+)?)(?:-(\d+(?:\.\d+)?))?");
        let Some(c) = re.captures(lens) else { return };
        // ($1=short focal, $2=long focal, $3=max aperture wide, $4=max aperture tele)
        let number = |i: usize| Sv::from(c.pstr(i)).to_num();
        let (mut sf, mut lf, mut sa, mut la) = (number(1), number(2), number(3), number(4));
        // see if we can rule out this lens by focal length or aperture
        if lf == 0.0 {
            lf = sf;
        }
        if la == 0.0 {
            la = sa;
        }
        // account for converter-specific LensType's (ie. end with " + #.#x")
        if let Some(c) = rx!(r" \+ (\d+(\.\d+)?)x$").captures(lens) {
            let factor = Sv::from(c.pstr(1)).to_num();
            for v in [&mut sf, &mut lf, &mut sa, &mut la] {
                *v *= factor;
            }
        }
        let (tc_name, tc) = tc;
        if (self.short_focal.get("subtraction (-)") - sf * tc).abs() > 0.9 {
            return;
        }
        let mut name = lens.clone();
        if let Some(c) = rx!(r"^(.*) \+ (RF)?(\d+(\.\d*)?)x$").captures(lens) {
            if c.pstr(3) != *tc_name {
                return;
            }
            // remove previous entry if same lens
            if let Ok(re) = Regex::cached(&[b"^", &c[1]].concat(), "") {
                for list in [&mut found.maybe, &mut found.likely, &mut found.matches] {
                    list.pop_if(|l| re.is_match(l));
                }
            }
        } else if *tc > 1.0 {
            name = format!("{lens} + {tc_name}x").into();
        } else if let Some(model_tc) = model_tc {
            name = format!("{lens} + {model_tc}").into();
        }
        found.maybe.push(name.clone());
        if (self.long_focal.get("subtraction (-)") - lf * tc).abs() > 0.9 {
            return;
        }
        found.likely.push(name.clone());
        // (not 100% sure that TC affects MaxAperture, but it should!)
        // (RF 24-105mm F4L IS USM shows a MaxAperture of 4.177)
        // (a lens is kept if the value is "nan")
        let max_aperture = self.max_aperture.as_ref().map(|n| n.get("numeric lt (<)"));
        if !max_aperture.is_some_and(|max| max < sa * tc - 0.18 || max > la * tc + 0.18) {
            found.matches.push(name);
        }
    }
}

/// The same as [`print_lens_id`] for Perl code, with the arguments in the order given there.
pub fn print_lens_id_args(a: &[Sv]) -> PStr {
    let get = |i: usize| a.get(i).unwrap_or(&Sv::Undef);
    let names = match get(0) {
        Sv::Hash(h) => LensNames::Conv(h.clone()),
        _ => LensNames::Conv(HashRef::default()),
    };
    let lens = Lens {
        lens_type: get(1).to_pstr(),
        short_focal: TagNumber::new(get(2)),
        long_focal: TagNumber::new(get(3)),
        max_aperture: TagNumber::if_true(get(4)),
        model: get(5),
    };
    print_lens_id(&names, &lens)
}

/// Is this one of the user's lenses, or one of them with a teleconverter?
fn is_user_lens_with_tc(lens: &PStr) -> bool {
    is_user_lens(lens)
        || rx!(r"^(.*) \+ \d+(\.\d+)?x$").captures(lens).is_some_and(|c| is_user_lens(&c.pstr(1)))
}

/// Remove all lenses that don't fit, unless none fits.
fn keep_if_any(lenses: &mut Vec<PStr>, fits: impl Fn(&PStr) -> bool) {
    if lenses.iter().any(&fits) {
        lenses.retain(fits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::config::add_user_lens;
    use crate::pdata;

    /// Name of a lens from its LensType, focal lengths, maximum aperture and LensModel.
    fn name(id: i64, short: i64, long: i64, max_aperture: f64, model: Sv) -> PStr {
        let names = LensNames::Table(pdata!("Image::ExifTool::Canon::canonLensTypes"));
        let (short, long, max_aperture) = (Sv::Int(short), Sv::Int(long), Sv::Num(max_aperture));
        let lens = Lens {
            lens_type: id.to_string().into(),
            short_focal: TagNumber::new(&short),
            long_focal: TagNumber::new(&long),
            max_aperture: TagNumber::if_true(&max_aperture),
            model: &model,
        };
        print_lens_id(&names, &lens)
    }

    // (all expected values are from Perl)

    #[test]
    fn lenses_without_model() {
        for (id, short, long, aperture, want) in [
            (1, 50, 50, 1.8, "Canon EF 50mm f/1.8"),
            (1, 70, 70, 2.5, "Canon EF 50mm f/1.8 + 1.4x"),
            (1, 100, 100, 3.6, "Canon EF 50mm f/1.8 + 2x"),
            (10, 50, 50, 1.8, "Canon EF 50mm f/2.5 Macro or Sigma 50mm f/2.8 EX"),
            (10, 50, 50, 2.5, "Canon EF 50mm f/2.5 Macro"),
            (33, 50, 50, 1.5, "Carl Zeiss Planar T* 50mm f/1.4 ZE"),
            (33, 99, 99, 9.0, "Unknown (33) 99mm"),
            (150, 30, 30, 1.4, "Sigma 30mm f/1.4 DC HSM"),
            (150, 14, 14, 2.8, "Canon EF 14mm f/2.8L USM"),
            (173, 180, 180, 3.5, "Canon EF 180mm Macro f/3.5L USM or Sigma 180mm EX HSM Macro f/3.5"),
            (173, 252, 252, 5.0, "Canon EF 180mm Macro f/3.5L USM + 1.4x or Sigma 180mm EX HSM Macro f/3.5 + 1.4x"),
            (253, 140, 400, 4.0, "Unknown (253) 140-400mm"),
            (12345, 50, 50, 1.8, "Unknown (12345) 50mm"),
            (-1, 50, 70, 1.8, "Unknown 50-70mm"),
            (65535, 0, 0, 0.0, "Unknown"),
        ] {
            assert_eq!(name(id, short, long, aperture, "".into()), want, "{id}");
        }
    }

    #[test]
    fn lenses_with_model() {
        for (id, short, long, aperture, model, want) in [
            (12345, 50, 50, 1.8, "EF50mm f/1.8", "Canon EF50mm f/1.8"),
            (-1, 24, 70, 2.8, "RF24-70mm F2.8 L IS USM", "Canon RF24-70mm F2.8 L IS USM"),
            (61182, 24, 105, 4.0, "RF24-105mm F4 L IS USM", "Canon RF 24-105mm F4L IS USM"),
            (61182, 50, 50, 1.2, "RF50mm F1.2L USM", "Canon RF 50mm F1.2L USM"),
            (137, 18, 250, 3.5, "18-250mm", "Sigma 18-250mm f/3.5-6.3 DC OS HSM"),
            (137, 85, 85, 1.4, "85mm F1.4 DG HSM | Art 016", "Canon EF 85mm f/1.2L USM"),
            (137, 119, 119, 2.0, "85mm F1.4 DG HSM | Art 016 + RF1.4x", "Canon EF 85mm f/1.2L USM + 1.4x"),
            (368, 70, 200, 2.8, "70-200mm F2.8 DG OS HSM | Sports 018", "Sigma 70mm f/2.8 DG Macro"),
        ] {
            assert_eq!(name(id, short, long, aperture, model.into()), want, "{model}");
        }
    }

    #[test]
    fn user_defined_lenses() {
        let sigma = "Sigma 50mm f/2.8 EX";
        add_user_lens(sigma.into());
        assert_eq!(name(10, 50, 50, 2.8, "".into()), sigma);
        assert_eq!(name(10, 99, 99, 2.8, "".into()), sigma);
        add_user_lens("Canon EF 50mm f/2.5 Macro".into());
        assert_eq!(name(10, 50, 50, 2.8, "".into()), sigma);
        assert_eq!(name(10, 50, 50, 2.5, "".into()), "Canon EF 50mm f/2.5 Macro");
    }
}
