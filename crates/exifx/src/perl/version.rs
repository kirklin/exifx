// SPDX-License-Identifier: GPL-3.0-or-later
//! Versions of modules and of Perl: `use Module 1.5`, `Module->VERSION(1.5)`, `use 5.010`, and the objects of the
//! module `version`. (Port of `vutil.c` in the source of Perl.)

use super::{modules, symtab, PStr, Sv};

/// The largest number between two points.
const MAX: i32 = i32::MAX;

/// A version number.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Version {
    /// The numbers between the points. The digits behind the point of a decimal number are thousandths and millionths.
    pub parts: Vec<i32>,
    /// Several points, or a "v" at the start.
    pub is_dotted: bool,
    /// There is an underscore, which means that this is a version for tests.
    pub is_alpha: bool,
    /// Digits before the underscore, if there are less than three.
    pub width: Option<i32>,
    /// The version as it was given.
    pub original: Option<PStr>,
    /// One of the numbers is too large.
    pub is_infinite: bool,
}

/// What the start of a text looks like.
#[derive(Default)]
struct Shape {
    end: usize,
    is_dotted: bool,
    points: usize,
    width: i32,
    is_alpha: bool,
}

/// Look at the text of a version before it is taken apart. The error is the reason why it isn't valid.
fn examine(s: &[u8], mut is_dotted: bool) -> Result<Shape, &'static str> {
    let at = |i: usize| s.get(i).copied().unwrap_or(0);
    let is_digit = |i: usize| at(i).is_ascii_digit();
    let is_end = |i: usize| matches!(at(i), 0 | b';' | b'{' | b'}');
    let is_space = |i: usize| matches!(at(i), b' ' | b'\t'..=b'\r');
    let (mut d, mut points, mut width, mut is_alpha) = (0, 0, 3, false);
    let has_v = at(0) == b'v' && !(is_dotted && is_digit(0));
    if has_v {
        d = 1;
        if !is_digit(1) {
            return Err("dotted-decimal versions require at least three parts");
        }
        is_dotted = true;
    } else if !(is_dotted && is_digit(0)) {
        // a decimal number
        let mut starts_again = false;
        if at(0) == b'-' {
            return Err("negative version number");
        }
        while is_digit(d) {
            d += 1;
        }
        if at(d) == b'.' {
            points += 1;
            d += 1;
            if !is_digit(d) && !is_end(d) && !is_space(d) {
                return Err("fractional part required");
            }
            let mut digits = 0;
            while is_digit(d) {
                d += 1;
                digits += 1;
                if at(d) == b'.' {
                    if is_alpha {
                        return Err("underscores before decimal");
                    }
                    // (this has several points, so start again)
                    starts_again = true;
                    break;
                }
                if at(d) == b'_' {
                    if is_alpha {
                        return Err("multiple underscores");
                    }
                    if !is_digit(d + 1) {
                        return Err("misplaced underscore");
                    }
                    width = digits;
                    d += 1;
                    is_alpha = true;
                }
            }
            if starts_again {
                (d, points, width, is_dotted) = (0, 0, 3, true);
            }
        } else if is_end(d) || is_space(d) {
            if d == 0 {
                return Err("version required");
            }
        } else if d == 0 {
            return Err("non-numeric data");
        } else if at(d) == b'_' {
            return Err(if is_digit(d + 1) { "alpha without decimal" } else { "misplaced underscore" });
        } else {
            return Err("non-numeric data");
        }
    }
    if is_dotted && points == 0 {
        while is_digit(d) {
            d += 1;
        }
        if at(d) == b'.' {
            points += 1;
            d += 1;
            while is_digit(d) {
                while is_digit(d) {
                    d += 1;
                }
                if at(d) == b'_' {
                    if is_alpha {
                        return Err("multiple underscores");
                    }
                    d += 1;
                    width += 1;
                    is_alpha = true;
                } else if at(d) == b'.' {
                    if is_alpha {
                        return Err("underscores before decimal");
                    }
                    points += 1;
                    d += 1;
                } else {
                    break;
                }
            }
        }
    }
    while is_space(d) {
        d += 1;
    }
    if d == 0 || !(is_end(d) || is_digit(d)) {
        return Err("non-numeric data");
    }
    if points > 1 && at(d - 1) == b'.' {
        return Err("trailing decimal");
    }
    Ok(Shape { end: d, is_dotted, points, width, is_alpha })
}

impl Version {
    /// Read the version at the start of a text, and return the rest of the text as well. `is_dotted`: the points of a
    /// decimal number separate numbers, too.
    pub fn scan(text: &[u8], is_dotted: bool, warn: &mut dyn FnMut(String)) -> Result<(Version, PStr), String> {
        let start = text.iter().position(|c| !matches!(c, b' ' | b'\t'..=b'\r')).unwrap_or(text.len());
        let s = &text[start..];
        let is_undef = s == b"undef";
        let shape = match examine(s, is_dotted) {
            Ok(shape) => shape,
            Err(_) if is_undef => Shape { is_dotted, width: 3, ..Shape::default() },
            Err(reason) => return Err(invalid(reason)),
        };
        let mut v = Version { is_dotted: shape.is_dotted, is_alpha: shape.is_alpha, ..Version::default() };
        v.width = (!shape.is_dotted && shape.width < 3).then_some(shape.width);
        let at = |i: usize| s.get(i).copied().unwrap_or(0);
        let is_part = |i: usize| at(i).is_ascii_digit() || at(i) == b'_';
        let mut from = usize::from(at(0) == b'v');
        let mut pos = from;
        while is_part(pos) {
            pos += 1;
        }
        let is_first = |from: usize| from == usize::from(at(0) == b'v');
        while !at(pos).is_ascii_alphabetic() || !is_first(from) {
            let mut digits = s.get(from..pos).unwrap_or_default().iter().filter(|c| **c != b'_').map(|c| i32::from(c - b'0'));
            let is_fraction = !shape.is_dotted && from > 0 && shape.points == 1;
            let number = if is_fraction {
                // (three digits stand for a number)
                Some(digits.zip([100, 10, 1]).map(|(d, unit)| d * unit).sum())
            } else {
                digits.try_fold(0i32, |n, d| n.checked_mul(10)?.checked_add(d))
            };
            v.parts.push(number.unwrap_or(MAX));
            if number.is_none() {
                warn("Integer overflow in version".into());
                v.is_infinite = true;
                from = shape.end;
                break;
            }
            match at(pos) {
                b'.' => {
                    pos += 1;
                    from = pos;
                }
                b'_' | b',' if at(pos + 1).is_ascii_digit() => {
                    pos += 1;
                    from = pos;
                }
                b'0'..=b'9' => from = pos,
                _ => {
                    from = pos;
                    break;
                }
            }
            let mut digits = 0;
            while is_part(pos) && (shape.is_dotted || digits < 3) {
                digits += usize::from(at(pos) != b'_');
                pos += 1;
            }
        }
        if shape.is_dotted {
            v.parts.resize(v.parts.len().max(3), 0);
        }
        v.original = Some(if v.is_infinite {
            "v.Inf".into()
        } else if from > 0 {
            let text = s.get(..from).unwrap_or_default();
            // (a version with one point gets a "v" if it is one with several numbers)
            let prefix: &[u8] = if shape.is_dotted && shape.points == 1 && at(0) != b'v' { b"v" } else { b"" };
            [prefix, text].concat().into()
        } else {
            v.parts.push(0);
            "0".into()
        });
        let rest = if is_undef { &[] } else { s.get(from..).unwrap_or_default() };
        Ok((v, rest.into()))
    }

    /// The version that a value stands for (`version->new($value)`).
    pub fn of(v: &Sv, is_dotted: bool, warn: &mut dyn FnMut(String)) -> Result<Version, String> {
        let (text, is_dotted): (PStr, bool) = match v {
            Sv::Int(n) if *n > MAX.into() => {
                warn(format!("Integer overflow in version {MAX}"));
                (MAX.to_string().into(), is_dotted)
            }
            Sv::Uint(_) => {
                warn(format!("Integer overflow in version {MAX}"));
                (MAX.to_string().into(), is_dotted)
            }
            Sv::Int(n) => (n.to_string().into(), is_dotted),
            Sv::Num(n) => {
                let text = format!("{n:.9}");
                (text.trim_end_matches('0').trim_end_matches('.').into(), is_dotted)
            }
            Sv::Undef => return Err(invalid("non-numeric data")),
            v => {
                let text = v.to_pstr();
                if is_literal(&text) {
                    let numbers: Vec<String> = text.to_text().chars().map(|c| u32::from(c).to_string()).collect();
                    (format!("v{}", numbers.join(".")).into(), true)
                } else {
                    (text, is_dotted)
                }
            }
        };
        let (version, rest) = Version::scan(&text, is_dotted, warn)?;
        if !rest.is_empty() {
            let (text, rest) = (text.to_text(), rest.to_text());
            warn(format!("Version string '{text}' contains invalid data; ignoring: '{rest}'"));
        }
        Ok(version)
    }

    /// The version of an object of the class `version`.
    pub fn from_object(v: &Sv) -> Option<Version> {
        let Sv::Hash(h) = v else { return None };
        let h = h.borrow();
        let Some(Sv::Array(parts)) = h.get("version".as_bytes()) else { return None };
        let parts = parts.borrow().iter().map(|n| n.to_int() as i32).collect();
        let has = |key: &str| h.contains_key(key.as_bytes());
        let original = h.get("original".as_bytes()).filter(|v| v.is_defined()).map(Sv::to_pstr);
        let width = h.get("width".as_bytes()).map(|n| n.to_int() as i32);
        Some(Version {
            parts,
            is_dotted: has("qv"),
            is_alpha: has("alpha"),
            width,
            original,
            is_infinite: has("vinf"),
        })
    }

    fn part(&self, i: usize) -> i32 {
        self.parts.get(i).copied().unwrap_or(0)
    }

    /// Which one is newer? Missing numbers count as 0.
    pub fn compare(&self, other: &Version) -> std::cmp::Ordering {
        let count = self.parts.len().max(other.parts.len());
        (0..count).map(|i| self.part(i).cmp(&other.part(i))).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal)
    }

    /// "v1.500.0"
    pub fn normal(&self) -> String {
        if self.parts.is_empty() {
            return String::new();
        }
        let parts: Vec<String> = (0..self.parts.len().max(3)).map(|i| self.part(i).to_string()).collect();
        format!("v{}", parts.join("."))
    }

    /// "1.500000"
    pub fn number(&self) -> String {
        let Some((first, others)) = self.parts.split_first() else { return "0".into() };
        let thousandths: String = others.iter().map(|n| format!("{n:03}")).collect();
        format!("{}.{}", first.unsigned_abs(), if thousandths.is_empty() { "000" } else { &thousandths })
    }

    /// The version as it was given.
    pub fn text(&self) -> PStr {
        match &self.original {
            Some(text) => text.clone(),
            None if self.is_dotted => self.normal().into(),
            None => self.number().into(),
        }
    }
}

/// Is this the value of a literal such as v1.2? Its characters have these codes.
pub fn is_literal(text: &[u8]) -> bool {
    text.first().is_some_and(|&c| c < b'\t')
}

fn invalid(reason: &str) -> String {
    format!("Invalid version format ({reason})")
}

/// A version in a place where nobody wants to read warnings.
fn quiet(v: &Sv) -> Result<Version, String> {
    Version::of(v, false, &mut |_| {})
}

/// `use VERSION`: is Perl new enough? For `no VERSION` it must be older. The result tells whether this version of
/// Perl turns on `use strict`.
pub fn check_perl(required: &Sv, no: bool) -> Result<bool, String> {
    let have = quiet(&symtab::glob(b"main::]").get())?;
    let required = quiet(required)?;
    let (shown, own) = (required.normal(), have.normal());
    let is_newer = required.compare(&have).is_gt();
    if no {
        return if is_newer { Ok(false) } else { Err(format!("Perls since {shown} too modern--this is {own}, stopped")) };
    }
    if !is_newer {
        return Ok(required.compare(&Version { parts: vec![5, 11], ..Version::default() }).is_ge());
    }
    let text = required.text();
    let is_clear = required.part(0) > 5
        || required.is_dotted
        || required.parts.len() > 2
        || text.windows(2).any(|w| w == b".0");
    let hint = if is_clear {
        String::new()
    } else {
        // `use 5.8` stands for version 5.800
        let second = required.part(1);
        format!(" (did you mean v5.{}.0?)", second / if second >= 600 { 100 } else { 10 })
    };
    Err(format!("Perl {shown} required{hint}--this is only {own}, stopped"))
}

/// `$module->VERSION($required)`: the version of a module. It is an error if it is too old.
pub fn version(module: &str, required: Option<&Sv>) -> Result<Sv, String> {
    modules::run_pending(module);
    let name = format!("{module}::VERSION");
    // (a package shouldn't exist only because somebody asks for its version)
    let is_part = module.starts_with("Image::ExifTool") || module == "File::RandomAccess";
    let own = if is_part { Some(symtab::glob(name.as_bytes())) } else { symtab::find(name.as_bytes()) };
    let own = own.map(|g| g.get()).unwrap_or_default();
    let read = |v: &Sv| Version::from_object(v).map_or_else(|| quiet(v), Ok);
    let have = own.clone().defined().map(|v| read(&v)).transpose()?;
    let shown = |have: Option<Version>| have.map_or(Sv::Undef, |v| v.text().into());
    let Some(required) = required else { return Ok(shown(have)) };
    let Some(have) = have else {
        if modules::pragma(module).is_some() {
            return Ok(own); // (they are as new as anybody can want)
        }
        let exists = symtab::package_symbols(module).iter().any(|name| *name != "VERSION");
        return Err(if exists {
            format!("{module} does not define ${module}::VERSION--version check failed")
        } else {
            format!("{module} defines neither package nor VERSION--version check failed")
        });
    };
    let required = read(required)?;
    if required.compare(&have).is_gt() {
        let show = |v: &Version| if required.is_dotted { v.normal().into() } else { v.text() };
        let (required, have) = (show(&required), show(&have));
        return Err(format!("{module} version {required} required--this is only version {have}"));
    }
    Ok(shown(Some(have)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_versions() {
        let own = |v: &str| symtab::glob(b"Versions::VERSION").set(v);
        let check = |v: &str| version("Versions", Some(&v.into())).map(|v| v.to_string());
        own("1.50");
        assert_eq!(check("1.5"), Ok("1.50".into()));
        assert_eq!(check("1.51"), Err("Versions version 1.51 required--this is only version 1.50".into()));
        assert_eq!(check("v1.501"), Err("Versions version v1.501.0 required--this is only version v1.500.0".into()));
        assert_eq!(check("x"), Err("Invalid version format (non-numeric data)".into()));
        own("1.2.3");
        assert_eq!(check("1"), Ok("1.2.3".into()));
        assert_eq!(check("1.2.4"), Err("Versions version v1.2.4 required--this is only version v1.2.3".into()));
        assert!(version("NoSuchPackage", None).is_ok_and(|v| v.is_undef()));
        assert!(version("NoSuchPackage", Some(&1.into())).is_err());
        assert!(version("strict", Some(&1.into())).is_ok());
        modules::load("List::Util");
        assert_eq!(version("List::Util", None).map(|v| v.to_string()), Ok("1.55".into()));
    }
}
