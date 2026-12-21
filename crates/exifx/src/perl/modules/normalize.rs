// SPDX-License-Identifier: GPL-3.0-or-later
//! `Unicode::Normalize`: the functions that Perl has in C.

use crate::perl::interp::{result, Interp, Out, R};
use crate::perl::unicode::normalize::{self as unicode, Form};
use crate::perl::{PStr, Sv};

library! {
    "Unicode::Normalize::NFD" ("src") |it, a, _| normalized(it, a, Form::Nfd);
    "Unicode::Normalize::NFC" ("src") |it, a, _| normalized(it, a, Form::Nfc);
    "Unicode::Normalize::NFKD" ("src") |it, a, _| normalized(it, a, Form::Nfkd);
    "Unicode::Normalize::NFKC" ("src") |it, a, _| normalized(it, a, Form::Nfkc);
    "Unicode::Normalize::FCC" ("src") |it, a, _| {
        let mut c = unicode::decompose(&chars(it, &a[0])?, false);
        unicode::reorder(&mut c);
        string(&unicode::compose(&c, true))
    };
    "Unicode::Normalize::decompose" ("src, compat = &PL_sv_no") |it, a, _| {
        let compatible = a.get(1).is_some_and(Sv::truthy);
        string(&unicode::decompose(&chars(it, &a[0])?, compatible))
    };
    "Unicode::Normalize::reorder" ("src") |it, a, _| {
        let mut c = chars(it, &a[0])?;
        unicode::reorder(&mut c);
        string(&c)
    };
    "Unicode::Normalize::compose" ("src") |it, a, _| string(&unicode::compose(&chars(it, &a[0])?, false));
    "Unicode::Normalize::composeContiguous" ("src") |it, a, _| string(&unicode::compose(&chars(it, &a[0])?, true));

    "Unicode::Normalize::checkNFD" ("src") |it, a, _| check(it, a, Form::Nfd);
    "Unicode::Normalize::checkNFC" ("src") |it, a, _| check(it, a, Form::Nfc);
    "Unicode::Normalize::checkNFKD" ("src") |it, a, _| check(it, a, Form::Nfkd);
    "Unicode::Normalize::checkNFKC" ("src") |it, a, _| check(it, a, Form::Nfkc);
    "Unicode::Normalize::checkFCD" ("src") |it, a, _| answer(is_fast(&chars(it, &a[0])?, false));
    "Unicode::Normalize::checkFCC" ("src") |it, a, _| answer(is_fast(&chars(it, &a[0])?, true));

    "Unicode::Normalize::getCanon" ("uv") |it, a, _| parts(char_of(it, &a[0])?, false);
    "Unicode::Normalize::getCompat" ("uv") |it, a, _| parts(char_of(it, &a[0])?, true);
    "Unicode::Normalize::getComposite" ("uv, uv2") |it, a, _| {
        let c = unicode::composite(char_of(it, &a[0])?, char_of(it, &a[1])?);
        result::value(c.map_or(Sv::Undef, |c| i64::from(c).into()))
    };
    "Unicode::Normalize::getCombinClass" ("uv") |it, a, _| {
        result::value(i64::from(unicode::combining_class(char_of(it, &a[0])?)))
    };
    "Unicode::Normalize::isExclusion" ("uv") |it, a, _| result::boolean(unicode::is_excluded(char_of(it, &a[0])?));
    "Unicode::Normalize::isSingleton" ("uv") |it, a, _| result::boolean(unicode::is_singleton(char_of(it, &a[0])?));
    "Unicode::Normalize::isNonStDecomp" ("uv") |it, a, _| result::boolean(unicode::is_non_starter(char_of(it, &a[0])?));
    "Unicode::Normalize::isComp2nd" ("uv") |it, a, _| result::boolean(unicode::is_second(char_of(it, &a[0])?));
    "Unicode::Normalize::isNFC_MAYBE" ("uv") |it, a, _| result::boolean(unicode::is_second(char_of(it, &a[0])?));
    "Unicode::Normalize::isNFKC_MAYBE" ("uv") |it, a, _| result::boolean(unicode::is_second(char_of(it, &a[0])?));
    "Unicode::Normalize::isNFD_NO" ("uv") |it, a, _| {
        result::boolean(unicode::parts(char_of(it, &a[0])?, false).is_some())
    };
    "Unicode::Normalize::isNFKD_NO" ("uv") |it, a, _| {
        result::boolean(unicode::parts(char_of(it, &a[0])?, true).is_some())
    };
    "Unicode::Normalize::isComp_Ex" ("uv") |it, a, _| result::boolean(is_never_composed(char_of(it, &a[0])?));
    "Unicode::Normalize::isNFC_NO" ("uv") |it, a, _| result::boolean(is_never_composed(char_of(it, &a[0])?));
    "Unicode::Normalize::isNFKC_NO" ("uv") |it, a, _| {
        let c = char_of(it, &a[0])?;
        let compatible = unicode::parts(c, true);
        // (Hangul isn't in the table of Perl)
        let differs = compatible.is_some() && compatible != unicode::parts(c, false);
        result::boolean(is_never_composed(c) || differs)
    };

    "Unicode::Normalize::splitOnLastStarter" ("src") |it, a, _| {
        let c = chars(it, &a[0])?;
        let at = c.iter().rposition(|c| unicode::combining_class(*c) == 0).unwrap_or(0);
        let part = |c: &[u32]| PStr::from_chars(c.iter().map(|c| u64::from(*c))).into();
        result::list(vec![part(&c[..at]), part(&c[at..])])
    };
}

fn chars(it: &mut Interp, v: &Sv) -> R<Vec<u32>> {
    Ok(it.pv(v)?.chars().map(|c| u32::try_from(c).unwrap_or(0xfffd)).collect())
}

fn char_of(it: &mut Interp, v: &Sv) -> R<u32> {
    Ok(u32::try_from(it.iv(v)?).unwrap_or(0xfffd))
}

fn string(chars: &[u32]) -> R<Out> {
    result::value(PStr::from_chars(chars.iter().map(|c| u64::from(*c))))
}

fn normalized(it: &mut Interp, a: &[Sv], form: Form) -> R<Out> {
    let s = it.pv(&a[0])?;
    if s.is_ascii() {
        return result::value(s.with_utf8(true));
    }
    string(&unicode::normalize(&chars(it, &a[0])?, form))
}

/// Yes, no, or undefined for "maybe".
fn answer(a: Option<bool>) -> R<Out> {
    a.map_or(result::value(Sv::Undef), result::boolean)
}

fn check(it: &mut Interp, a: &[Sv], form: Form) -> R<Out> {
    answer(unicode::check(&chars(it, &a[0])?, form))
}

fn parts(c: u32, compatible: bool) -> R<Out> {
    unicode::parts(c, compatible).map_or(result::value(Sv::Undef), |p| string(&p))
}

/// Is this a character that isn't part of NFC?
fn is_never_composed(c: u32) -> bool {
    unicode::is_excluded(c) || unicode::is_singleton(c) || unicode::is_non_starter(c)
}

/// Is a text in the form "FCD", whose canonical decomposition doesn't have to be reordered, or in the form "FCC", which
/// is also composed (`contiguous`)?
fn is_fast(chars: &[u32], contiguous: bool) -> Option<bool> {
    let mut last = 0;
    let mut maybe = false;
    for &c in chars {
        let parts = unicode::parts(c, false).unwrap_or_default();
        let class = unicode::combining_class(parts.first().copied().unwrap_or(c));
        if class != 0 && class < last || contiguous && is_never_composed(c) {
            return Some(false);
        }
        maybe |= contiguous && unicode::is_second(c);
        last = unicode::combining_class(parts.last().copied().unwrap_or(c));
    }
    if maybe { None } else { Some(true) }
}
