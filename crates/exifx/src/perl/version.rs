// SPDX-License-Identifier: GPL-3.0-or-later
//! Versions of modules: `use Module 1.5` and `Module->VERSION(1.5)`.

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
        if text.iter().all(|&c| c < b' ') {
            // (a literal such as v1.2)
            return Ok(Version { parts: text.iter().map(|&c| c.into()).collect(), is_dotted: true, text });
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

/// `$module->VERSION($required)`: the version of a module. It is an error if it is too old.
pub fn version(module: &str, required: Option<&Sv>) -> Result<Sv, String> {
    let invalid = |reason: &str| format!("Invalid version format ({reason})");
    let own = symtab::glob(format!("{module}::VERSION").as_bytes()).get();
    let have = own.clone().defined().map(|v| Version::new(&v).map_err(invalid)).transpose()?;
    let Some(required) = required else { return Ok(own) };
    let Some(have) = have else {
        if modules::is_built_in(module) {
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
        assert!(version("List::Util", Some(&1.into())).is_ok());
    }
}
