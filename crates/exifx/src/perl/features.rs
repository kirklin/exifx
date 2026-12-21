// SPDX-License-Identifier: GPL-3.0-or-later
//! `use feature`: parts of the language that have to be enabled before they can be used.

use super::Sv;

macro_rules! features {
    ($($id:ident $name:literal $since:expr;)*) => {
        /// A part of the language.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Feature { $($id),* }

        /// The names, and the first version of Perl whose `use v5.X` enables them (0 if they are always enabled).
        const FEATURES: &[(&str, Feature, u64)] = &[$(($name, Feature::$id, $since)),*];
    };
}

/// Not enabled by any version.
const NEVER: u64 = u64::MAX;

features! {
    Indirect "indirect" 0;
    Multidimensional "multidimensional" 0;
    BarewordFilehandles "bareword_filehandles" 0;
    Say "say" 10;
    State "state" 10;
    Switch "switch" 10;
    UnicodeStrings "unicode_strings" 11;
    CurrentSub "current_sub" 15;
    Evalbytes "evalbytes" 15;
    Fc "fc" 15;
    UnicodeEval "unicode_eval" 15;
    PostderefQq "postderef_qq" 23;
    Bitwise "bitwise" 27;
    DeclaredRefs "declared_refs" NEVER;
    Isa "isa" NEVER;
    Refaliasing "refaliasing" NEVER;
    Signatures "signatures" NEVER;
    Try "try" NEVER;
}

/// The features that are enabled at some place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Features(u32);

impl Default for Features {
    fn default() -> Features {
        Features::of_version(0)
    }
}

impl Features {
    /// Those that `use v5.X` enables. (There are none before v5.10.)
    pub fn of_version(minor: u64) -> Features {
        let bits = FEATURES.iter().filter(|(_, _, since)| *since <= minor && *since != NEVER).map(|(_, f, _)| 1 << *f as u32);
        Features(bits.sum())
    }

    pub fn has(self, f: Feature) -> bool {
        self.0 >> f as u32 & 1 != 0
    }

    /// `use feature LIST` if `on` is set, otherwise `no feature LIST`
    pub fn change(&mut self, on: bool, list: &[Sv]) -> Result<(), String> {
        if list.is_empty() {
            if on {
                return Err("No features specified".into());
            }
            *self = Features::default();
            return Ok(());
        }
        for name in list {
            let name = name.to_text();
            let bits = match name.strip_prefix(':') {
                Some(bundle) => {
                    bundle_bits(bundle).ok_or_else(|| format!("Feature bundle \"{bundle}\" is not supported by Perl 5.34.1"))?
                }
                None => match FEATURES.iter().find(|(n, ..)| *n == name) {
                    Some((_, f, _)) => 1 << *f as u32,
                    // (these had to be enabled once, or don't exist any more)
                    None if matches!(&name[..], "postderef" | "lexical_subs") || !on && name == "array_base" => 0,
                    None => return Err(format!("Feature \"{name}\" is not supported by Perl 5.34.1")),
                },
            };
            self.0 = if on { self.0 | bits } else { self.0 & !bits };
        }
        Ok(())
    }
}

/// The features of a bundle like "5.10", "all" or "default".
fn bundle_bits(name: &str) -> Option<u32> {
    if name == "all" {
        return Some((1 << FEATURES.len()) - 1);
    }
    if name == "default" {
        return Some(Features::default().0);
    }
    let mut parts = name.split('.');
    let (major, minor, patch) = (parts.next()?, parts.next()?, parts.next());
    let is_number = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if major != "5" || !is_number(minor) || patch.is_some_and(|p| !is_number(p)) || parts.next().is_some() {
        return None;
    }
    let minor: u64 = minor.parse().ok()?;
    (10..=34).contains(&minor).then(|| Features::of_version(minor).0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundles() {
        let after = |on: bool, list: &[&str]| {
            let mut f = Features::default();
            f.change(on, &list.iter().map(|n| Sv::str(*n)).collect::<Vec<_>>()).map(|()| f)
        };
        assert!(after(true, &["say"]).unwrap().has(Feature::Say));
        assert!(!after(true, &["say"]).unwrap().has(Feature::State));
        assert!(after(true, &[":5.10"]).unwrap().has(Feature::State));
        assert!(!after(true, &[":5.10.1"]).unwrap().has(Feature::Fc));
        assert!(after(true, &[":5.34"]).unwrap().has(Feature::Bitwise));
        assert!(!after(true, &[":5.34"]).unwrap().has(Feature::Signatures));
        assert!(after(true, &[":all"]).unwrap().has(Feature::Signatures));
        assert!(!after(false, &[":all"]).unwrap().has(Feature::Indirect));
        assert_eq!(after(true, &["x"]), Err("Feature \"x\" is not supported by Perl 5.34.1".into()));
        assert_eq!(after(true, &[":5.36"]), Err("Feature bundle \"5.36\" is not supported by Perl 5.34.1".into()));
        assert_eq!(after(true, &[]), Err("No features specified".into()));
        assert_eq!(after(false, &[]), Ok(Features::default()));
    }
}
