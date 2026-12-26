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
mod zh_cn_names;
mod zh_tw;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::sys::system::is_like_exiftool;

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
    let words = LANGUAGES.iter().find(|l| l.0 == code)?.2;
    if code != "zh_cn" || is_like_exiftool() {
        return Some(words);
    }
    static CHINESE: OnceLock<Vec<(&str, Translation)>> = OnceLock::new();
    Some(CHINESE.get_or_init(|| with_names(words, zh_cn_names::NAMES)))
}

/// The translations of a language with other names for some tags.
fn with_names(words: Language, names: &[(&'static str, &'static str)]) -> Vec<(&'static str, Translation)> {
    let mut all: BTreeMap<_, _> = words.iter().copied().collect();
    for (tag, description) in names {
        all.entry(*tag).or_insert(name("")).description = description;
    }
    all.into_iter().collect()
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
        assert!(zh_cn_names::NAMES.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn names_are_added() {
        static WORDS: Language =
            &[("Flash", values("闪光", &[("Off", "关")])), ("Make", name("厂商")), ("Sky", values("", &[]))];
        let all = with_names(WORDS, &[("Aperture", "光圈"), ("Flash", "闪光灯"), ("Sky", "天空")]);
        let descriptions: Vec<_> = all.iter().map(|(tag, t)| (*tag, t.description, t.values.len())).collect();
        assert_eq!(descriptions, [("Aperture", "光圈", 0), ("Flash", "闪光灯", 1), ("Make", "厂商", 0), ("Sky", "天空", 0)]);
    }

    /// Chinese names have the same punctuation everywhere, and don't repeat what is in the list of ExifTool.
    #[test]
    fn chinese_names() {
        let is_chinese = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
        for (tag, name) in zh_cn_names::NAMES {
            assert!(!name.is_empty() && !name.contains(['(', ')', '/', ',', ':', '。']), "{tag}: {name}");
            let chars: Vec<char> = name.chars().collect();
            let needs_space = |a: char, b: char| is_chinese(a) && b.is_ascii_alphanumeric();
            let touches = chars.windows(2).any(|w| needs_space(w[0], w[1]) || needs_space(w[1], w[0]));
            assert!(!touches, "{tag}: {name}");
            let known = zh_cn::WORDS.iter().find(|w| w.0 == *tag);
            assert!(known.is_none_or(|w| w.1.description != *name), "{tag}: {name}");
        }
    }
}
