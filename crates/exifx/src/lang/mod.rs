// SPDX-License-Identifier: GPL-3.0-or-later
//! Translations of the descriptions of tags, and of the names of their values.

mod cs;
mod de;
mod en_ca;
mod en_gb;
mod es;
mod fi;
mod fr;
mod it;
mod ja;
mod ko;
mod nl;
mod pl;
mod ru;
mod sk;
mod sv;
mod tr;
mod zh_cn;
mod zh_tw;

/// The translations for one tag.
#[derive(Clone, Copy)]
pub struct Translation {
    /// The description of the tag, or an empty text if this isn't translated.
    pub description: &'static str,
    /// The names of values: in English, and translated.
    pub values: &'static [(&'static str, &'static str)],
}

/// The translations of a language by the name of the tag.
pub type Language = &'static [(&'static str, Translation)];

const fn name(description: &'static str) -> Translation {
    values(description, &[])
}

const fn values(description: &'static str, values: &'static [(&'static str, &'static str)]) -> Translation {
    Translation { description, values }
}

/// All languages: code, name and translations.
pub static LANGUAGES: &[(&str, &str, Language)] = &[
    ("cs", "Czech (Čeština)", cs::WORDS),
    ("de", "German (Deutsch)", de::WORDS),
    ("en", "English", &[]),
    ("en_ca", "Canadian English", en_ca::WORDS),
    ("en_gb", "British English", en_gb::WORDS),
    ("es", "Spanish (Español)", es::WORDS),
    ("fi", "Finnish (Suomi)", fi::WORDS),
    ("fr", "French (Français)", fr::WORDS),
    ("it", "Italian (Italiano)", it::WORDS),
    ("ja", "Japanese (日本語)", ja::WORDS),
    ("ko", "Korean (한국어)", ko::WORDS),
    ("nl", "Dutch (Nederlands)", nl::WORDS),
    ("pl", "Polish (Polski)", pl::WORDS),
    ("ru", "Russian (Русский)", ru::WORDS),
    ("sk", "Slovak (Slovenčina)", sk::WORDS),
    ("sv", "Swedish (Svenska)", sv::WORDS),
    ("tr", "Turkish (Türkçe)", tr::WORDS),
    ("zh_cn", "Simplified Chinese (简体中文)", zh_cn::WORDS),
    ("zh_tw", "Traditional Chinese (繁體中文)", zh_tw::WORDS),
];

/// The translations of a language by its code.
pub fn find(code: &str) -> Option<Language> {
    LANGUAGES.iter().find(|l| l.0 == code).map(|l| l.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_sorted() {
        for (code, _, words) in LANGUAGES {
            assert!(words.windows(2).all(|w| w[0].0 < w[1].0), "{code}");
            for (tag, t) in *words {
                assert!(t.values.windows(2).all(|w| w[0].0 < w[1].0), "{code} {tag}");
            }
        }
    }
}
