// SPDX-License-Identifier: GPL-3.0-or-later
//! Versions of modules and of Perl: `use Module 1.5`, `Module->VERSION(1.5)` and `use 5.010`.

use super::{modules, symtab, PStr, Sv};

/// A version number. The digits behind the point of a decimal number are thousandths and millionths.
struct Version {
    text: PStr,
    parts: Vec<u64>,
    /// Several points, or a "v" at the start.
    is_dotted: bool,
}

impl Version {
    fn new(v: &Sv) -> Result<Version, &'static str> {
        let text = v.clone().defined().ok_or("non-numeric data")?.to_pstr();
        if text.is_empty() {
            return Err("version required");
        }
        if is_literal(&text) {
            return Ok(Version { parts: text.iter().map(|&c| c.into()).collect(), is_dotted: true, text });
        }
        if text.starts_with(b"-") {
            return Err("negative version number");
        }
        let digits = text.strip_prefix(b"v").unwrap_or(&text);
        if !digits.first().is_some_and(u8::is_ascii_digit) {
            return Err("non-numeric data");
        }
        let end = digits.iter().position(|c| !c.is_ascii_digit() && *c != b'.').unwrap_or(digits.len());
        let number = |d: &[u8]| d.iter().fold(0u64, |n, c| n.wrapping_mul(10).wrapping_add((c - b'0').into()));
        let fields: Vec<&[u8]> = digits[..end].split(|&c| c == b'.').collect();
        let is_dotted = digits.len() < text.len() || fields.len() > 2;
        let parts = if is_dotted {
            fields.into_iter().map(number).collect()
        } else {
            let fraction = fields.get(1).copied().unwrap_or_default();
            let thousandths = |d: &[u8]| number(d) * 10u64.pow(3 - d.len() as u32);
            std::iter::once(number(fields[0])).chain(fraction.chunks(3).map(thousandths)).collect()
        };
        Ok(Version { text, parts, is_dotted })
    }

    fn part(&self, i: usize) -> u64 {
        self.parts.get(i).copied().unwrap_or(0)
    }

    fn is_less(&self, other: &Version) -> bool {
        let count = self.parts.len().max(other.parts.len());
        let part = |i| (self.part(i), other.part(i));
        (0..count).map(part).find(|(a, b)| a != b).is_some_and(|(a, b)| a < b)
    }

    /// The version as it is shown in messages: "v1.500.0" or "1.5".
    fn show(&self, dotted: bool) -> String {
        if !dotted {
            return self.text.to_text().into_owned();
        }
        let parts: Vec<String> = (0..self.parts.len().max(3)).map(|i| self.part(i).to_string()).collect();
        format!("v{}", parts.join("."))
    }
}

/// Is this the value of a literal such as v1.2? Its characters have these codes.
pub fn is_literal(text: &[u8]) -> bool {
    text.first().is_some_and(|&c| c < b' ')
}

fn invalid(reason: &str) -> String {
    format!("Invalid version format ({reason})")
}

/// `use VERSION`: is Perl new enough? For `no VERSION` it must be older. The result tells whether this version of
/// Perl turns on `use strict`.
pub fn check_perl(required: &Sv, no: bool) -> Result<bool, String> {
    let have = Version::new(&symtab::glob(b"main::]").get()).map_err(invalid)?;
    let required = Version::new(required).map_err(invalid)?;
    let (shown, own) = (required.show(true), have.show(true));
    if no {
        if have.is_less(&required) {
            return Ok(false);
        }
        return Err(format!("Perls since {shown} too modern--this is {own}, stopped"));
    }
    if !have.is_less(&required) {
        return Ok(!required.is_less(&Version { text: PStr::EMPTY, parts: vec![5, 11], is_dotted: true }));
    }
    let is_clear = required.part(0) > 5
        || required.is_dotted
        || required.parts.len() > 2
        || required.text.windows(2).any(|w| w == b".0");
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
    let have = own.clone().defined().map(|v| Version::new(&v).map_err(invalid)).transpose()?;
    let Some(required) = required else { return Ok(own) };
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
    let required = Version::new(required).map_err(invalid)?;
    if have.is_less(&required) {
        let dotted = required.is_dotted;
        let (required, have) = (required.show(dotted), have.show(dotted));
        return Err(format!("{module} version {required} required--this is only version {have}"));
    }
    Ok(own)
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
