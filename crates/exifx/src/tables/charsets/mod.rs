// SPDX-License-Identifier: GPL-3.0-or-later
//! Character sets: the characters for the codes in each of them.

mod jis;
mod mac_chinese_cn;
mod mac_chinese_tw;
mod mac_japanese;
mod mac_korean;
mod mac_r_symbol;
mod shift_jis;
mod small;

use super::def::TextNames;

/// Codes and what they stand for: the first code, and the characters for this one and those that follow. (The first byte
/// is in the high bits if a code has two of them.)
pub type Chars = &'static [(u16, &'static str)];

/// How many bytes a character has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Width {
    One,
    Two,
    Four,
    /// One or two bytes for a character, or a byte may stand for several characters.
    Variable,
}

/// A character set.
#[derive(Debug)]
pub struct Charset {
    pub name: &'static str,
    pub width: Width,
    /// The characters whose codes aren't the same as in Unicode.
    pub chars: Chars,
    /// Codes that stand for several characters.
    pub sequences: Chars,
    /// Text in this set can be read, but not written.
    pub decode_only: bool,
    /// Characters below 0x80 may be different from ASCII.
    pub remaps_ascii: bool,
}

impl Charset {
    /// A form of Unicode.
    const fn unicode(name: &'static str, width: Width) -> Charset {
        Charset { name, width, chars: &[], sequences: &[], decode_only: false, remaps_ascii: false }
    }

    /// A set with one byte for a character.
    const fn one_byte(name: &'static str, chars: Chars) -> Charset {
        Charset { chars, ..Charset::unicode(name, Width::One) }
    }

    /// A set in which the number of bytes varies.
    const fn variable(name: &'static str, chars: Chars, sequences: Chars) -> Charset {
        Charset { chars, sequences, decode_only: true, ..Charset::unicode(name, Width::Variable) }
    }

    /// Is this UTF-8 (or ASCII)?
    pub fn is_utf8(&self) -> bool {
        self.width == Width::One && self.chars.is_empty()
    }
}

/// All character sets.
pub static CHARSETS: &[Charset] = &[
    Charset::unicode("UTF8", Width::One),
    Charset::unicode("ASCII", Width::One), // (treated like UTF8)
    Charset::unicode("UCS2", Width::Two),
    Charset::unicode("Unicode", Width::Two), // (the same)
    Charset::unicode("UTF16", Width::Two),   // (UCS2 with pairs of surrogates)
    Charset::unicode("UCS4", Width::Four),
    Charset::one_byte("Arabic", small::ARABIC),
    Charset::one_byte("Baltic", small::BALTIC),
    Charset::one_byte("Cyrillic", small::CYRILLIC),
    Charset::one_byte("DOSCyrillic", small::DOS_CYRILLIC),
    Charset::one_byte("DOSLatin1", small::DOS_LATIN1),
    Charset::one_byte("DOSLatinUS", small::DOS_LATIN_US),
    Charset::one_byte("Greek", small::GREEK),
    Charset::one_byte("Hebrew", small::HEBREW),
    Charset::one_byte("Latin", small::LATIN),
    Charset::one_byte("Latin2", small::LATIN2),
    // (directional characters aren't supported)
    Charset { decode_only: true, ..Charset::one_byte("MacArabic", small::MAC_ARABIC) },
    Charset::one_byte("MacCroatian", small::MAC_CROATIAN),
    Charset::one_byte("MacCyrillic", small::MAC_CYRILLIC),
    Charset::one_byte("MacGreek", small::MAC_GREEK),
    Charset::one_byte("MacIceland", small::MAC_ICELAND),
    Charset::one_byte("MacLatin2", small::MAC_LATIN2),
    Charset::one_byte("MacRoman", small::MAC_ROMAN),
    Charset::one_byte("MacRomanian", small::MAC_ROMANIAN),
    Charset::one_byte("MacTurkish", small::MAC_TURKISH),
    Charset { remaps_ascii: true, ..Charset::one_byte("PDFDoc", small::PDF_DOC) },
    Charset::one_byte("Thai", small::THAI),
    Charset::one_byte("Turkish", small::TURKISH),
    Charset::one_byte("Vietnam", small::VIETNAM),
    Charset { chars: jis::JIS, ..Charset::unicode("JIS", Width::Two) },
    Charset { chars: small::SYMBOL, ..Charset::unicode("Symbol", Width::Two) },
    Charset::variable("MacChineseCN", mac_chinese_cn::MAC_CHINESE_CN, mac_chinese_cn::MAC_CHINESE_CN_SEQUENCES),
    Charset::variable("MacChineseTW", mac_chinese_tw::MAC_CHINESE_TW, mac_chinese_tw::MAC_CHINESE_TW_SEQUENCES),
    // (directional characters aren't supported)
    Charset::variable("MacHebrew", small::MAC_HEBREW, small::MAC_HEBREW_SEQUENCES),
    Charset {
        remaps_ascii: true,
        ..Charset::variable("MacJapanese", mac_japanese::MAC_JAPANESE, mac_japanese::MAC_JAPANESE_SEQUENCES)
    },
    Charset::variable("MacKorean", mac_korean::MAC_KOREAN, mac_korean::MAC_KOREAN_SEQUENCES),
    Charset::variable("MacRSymbol", mac_r_symbol::MAC_R_SYMBOL, &[]),
    Charset::variable("MacThai", small::MAC_THAI, small::MAC_THAI_SEQUENCES),
    Charset { remaps_ascii: true, ..Charset::variable("ShiftJIS", shift_jis::SHIFT_JIS, &[]) },
];

/// A character set by its name.
pub fn find(name: &str) -> Option<&'static Charset> {
    CHARSETS.iter().find(|c| c.name == name)
}

/// All names of the character sets in lower case, and their standard name.
pub static NAMES: TextNames = &[
    ("arabic", "Arabic"),
    ("baltic", "Baltic"),
    ("cp10000", "MacRoman"),
    ("cp10006", "MacGreek"),
    ("cp10007", "MacCyrillic"),
    ("cp10010", "MacRomanian"),
    ("cp10029", "MacLatin2"),
    ("cp10079", "MacIceland"),
    ("cp10081", "MacTurkish"),
    ("cp10082", "MacCroatian"),
    ("cp1250", "Latin2"),
    ("cp1251", "Cyrillic"),
    ("cp1252", "Latin"),
    ("cp1253", "Greek"),
    ("cp1254", "Turkish"),
    ("cp1255", "Hebrew"),
    ("cp1256", "Arabic"),
    ("cp1257", "Baltic"),
    ("cp1258", "Vietnam"),
    ("cp437", "DOSLatinUS"),
    ("cp65001", "UTF8"),
    ("cp850", "DOSLatin1"),
    ("cp866", "DOSCyrillic"),
    ("cp874", "Thai"),
    ("cyrillic", "Cyrillic"),
    ("doscyrillic", "DOSCyrillic"),
    ("doslatin1", "DOSLatin1"),
    ("doslatinus", "DOSLatinUS"),
    ("greek", "Greek"),
    ("hebrew", "Hebrew"),
    ("latin", "Latin"),
    ("latin1", "Latin"),
    ("latin2", "Latin2"),
    ("mac", "MacRoman"),
    ("maccroatian", "MacCroatian"),
    ("maccyrillic", "MacCyrillic"),
    ("macgreek", "MacGreek"),
    ("maciceland", "MacIceland"),
    ("maclatin2", "MacLatin2"),
    ("macroman", "MacRoman"),
    ("macromanian", "MacRomanian"),
    ("macturkish", "MacTurkish"),
    ("roman", "MacRoman"),
    ("russian", "Cyrillic"),
    ("thai", "Thai"),
    ("turkish", "Turkish"),
    ("utf-8", "UTF8"),
    ("utf8", "UTF8"),
    ("vietnam", "Vietnam"),
];
