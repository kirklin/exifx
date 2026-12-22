// SPDX-License-Identifier: GPL-3.0-or-later
//! `Encode`: convert text between encodings. These are the parts that Perl has in C: functions like `encode` and
//! `decode`, and the classes for encodings with tables (`Encode::XS`) and for UTF-8 (`Encode::utf8`).

use crate::pcat;
use crate::perl::encodings::{self, Encoding, Stop};
use crate::perl::interp::{result, Interp, Out, Want, R};
use crate::perl::pstr::{Joined, Part};
use crate::perl::utf8::{decode_char, downgrade, push_char};
use crate::perl::var::Var;
use crate::perl::{objects, symtab, ArrayRef, CodeRef, PStr, Sv};
use std::rc::Rc;

// What to do with something that can't be converted (`Encode::FB_CROAK` and so on).
pub const DIE_ON_ERR: i64 = 1;
const WARN_ON_ERR: i64 = 2;
const RETURN_ON_ERR: i64 = 4;
pub const LEAVE_SRC: i64 = 8;
const ONLY_PRAGMA_WARNINGS: i64 = 0x10;
const PERLQQ: i64 = 0x100;
const HTMLCREF: i64 = 0x200;
const XMLCREF: i64 = 0x400;
pub const STOP_AT_PARTIAL: i64 = 0x800;

/// Stands for bytes that aren't a character.
pub const REPLACEMENT: u64 = 0xfffd;

library! {
    "Encode::encode" (Args "encoding, string, check = NULL") |it, a, _| convert(it, a, "encode");
    "Encode::str2bytes" (Args "encoding, string, check = NULL") |it, a, _| convert(it, a, "encode");
    "Encode::decode" (Args "encoding, octets, check = NULL") |it, a, _| convert(it, a, "decode");
    "Encode::bytes2str" (Args "encoding, octets, check = NULL") |it, a, _| convert(it, a, "decode");
    "Encode::encode_utf8" ("string") |it, a, _| {
        result::value(if a[0].is_undef() { Sv::Undef } else { it.object_text(&a[0])?.upgraded().with_utf8(false).into() })
    };
    "Encode::decode_utf8" (Args "octets, check = NULL") |it, a, _| {
        let object = known(&"utf8".into());
        let check = a.get(1).cloned();
        call(it, "decode", &object.unwrap_or_default(), &mut a[0], check).map(Out::Scalar)
    };
    "Encode::from_to" (Args "octets, from, to, check = NULL") |it, a, _| from_to(it, a);
    "Encode::is_utf8" ("sv, check = 0") |_, a, _| result::boolean(matches!(&a[0], Sv::Str(s) if s.is_utf8()));
    "Encode::_utf8_on" (Args "sv") |_, a, _| set_flag(a, true);
    "Encode::_utf8_off" (Args "sv") |_, a, _| set_flag(a, false);
    "Encode::onBOOT" ("") |it, _, _| boot(it, "Encode").map(|_| Out::List(Vec::new()));

    "Encode::DIE_ON_ERR" ("") |_, _, _| result::value(DIE_ON_ERR);
    "Encode::WARN_ON_ERR" ("") |_, _, _| result::value(WARN_ON_ERR);
    "Encode::RETURN_ON_ERR" ("") |_, _, _| result::value(RETURN_ON_ERR);
    "Encode::LEAVE_SRC" ("") |_, _, _| result::value(LEAVE_SRC);
    "Encode::ONLY_PRAGMA_WARNINGS" ("") |_, _, _| result::value(ONLY_PRAGMA_WARNINGS);
    "Encode::PERLQQ" ("") |_, _, _| result::value(PERLQQ);
    "Encode::HTMLCREF" ("") |_, _, _| result::value(HTMLCREF);
    "Encode::XMLCREF" ("") |_, _, _| result::value(XMLCREF);
    "Encode::STOP_AT_PARTIAL" ("") |_, _, _| result::value(STOP_AT_PARTIAL);
    "Encode::FB_DEFAULT" ("") |_, _, _| result::value(0);
    "Encode::FB_CROAK" ("") |_, _, _| result::value(DIE_ON_ERR);
    "Encode::FB_QUIET" ("") |_, _, _| result::value(RETURN_ON_ERR);
    "Encode::FB_WARN" ("") |_, _, _| result::value(RETURN_ON_ERR | WARN_ON_ERR);
    "Encode::FB_PERLQQ" ("") |_, _, _| result::value(PERLQQ | LEAVE_SRC);
    "Encode::FB_HTMLCREF" ("") |_, _, _| result::value(HTMLCREF | LEAVE_SRC);
    "Encode::FB_XMLCREF" ("") |_, _, _| result::value(XMLCREF | LEAVE_SRC);

    "Encode::XS::name" ("obj") |it, a, _| result::value(encoding_of(it, &a[0])?.name);
    "Encode::XS::mime_name" ("obj") |it, a, _| {
        let name = encoding_of(it, &a[0])?.name;
        it.require(&Sv::str("Encode/MIME/Name.pm"))?;
        let code = CodeRef::Missing(Rc::new("Encode::MIME::Name::get_mime_name".into()));
        it.call_sub(&code, vec![name.into()], Want::Scalar)
    };
    "Encode::XS::renew" ("obj") |_, a, _| result::value(a[0].clone());
    "Encode::XS::renewed" ("obj") |_, _, _| result::value(0);
    "Encode::XS::needs_lines" ("obj") |_, _, _| result::boolean(false);
    "Encode::XS::perlio_ok" ("obj") |_, _, _| result::boolean(true);
    "Encode::XS::decode" (Args "obj, src, check_sv = &PL_sv_no") |it, a, _| {
        let e = encoding_of(it, &a[0])?;
        decode_with(it, a, e.name, false, |d, out| e.decode(d, out))
    };
    "Encode::XS::encode" (Args "obj, src, check_sv = &PL_sv_no") |it, a, _| {
        let e = encoding_of(it, &a[0])?;
        encode_with(it, a, e.name, e.replacement, |d, out| e.encode(d, out))
    };
    "Encode::XS::cat_decode" (Args "obj, dst, src, off, term, check_sv = &PL_sv_no") |it, a, _| cat_decode(it, a);

    "Encode::utf8::decode" (Args "obj, src, check_sv = &PL_sv_no") |it, a, _| {
        let is_strict = a[0].get("strict_utf8").truthy();
        let (name, more) = (if is_strict { "UTF-8" } else { "utf8" }, a[0].get("renewed").truthy());
        decode_with(it, a, name, more, |d, out| encodings::decode_utf8(d, is_strict, out))
    };
    "Encode::utf8::encode" (Args "obj, src, check_sv = &PL_sv_no") |it, a, _| {
        if a[0].get("strict_utf8").truthy() && matches!(&a[1], Sv::Str(s) if s.is_utf8()) {
            return encode_with(it, a, "UTF-8", "\u{fffd}".as_bytes(), encodings::encode_utf8);
        }
        // (all characters can be encoded)
        if a[1].is_undef() {
            return result::value(Sv::Undef);
        }
        let source = it.object_text(&a[1])?;
        if Check::new(it, a.get(2))?.changes_source() {
            a[1] = PStr::EMPTY.with_utf8(source.is_utf8()).into();
        }
        result::value(source.upgraded().with_utf8(false))
    };
}

/// Define the encodings that a module has in C.
pub fn boot(it: &mut Interp, module: &str) -> R<bool> {
    let mut is_known = false;
    for (i, e) in encodings::all().iter().enumerate().filter(|(_, e)| e.module == module) {
        is_known = true;
        let object = Sv::new_ref((i + 1).into());
        objects::bless(&object, "Encode::XS".into());
        let define = CodeRef::Missing(Rc::new("Encode::define_encoding".into()));
        it.call_sub(&define, vec![object, e.name.into()], Want::Void)?;
    }
    Ok(is_known)
}

/// The encoding of an object of the class `Encode::XS`.
fn encoding_of(it: &Interp, v: &Sv) -> R<&'static Encoding> {
    let index = match v {
        Sv::Ref(r) => r.borrow().to_int(),
        _ => 0,
    };
    let encoding = usize::try_from(index).ok().and_then(|i| encodings::all().get(i.checked_sub(1)?));
    encoding.ok_or_else(|| it.error("Not an object of the class Encode::XS"))
}

/// `Encode::encode($encoding, $string, $check)` and `decode`
fn convert(it: &mut Interp, a: &mut [Sv], method: &str) -> R<Out> {
    let object = find(it, &a[0])?;
    let check = a.get(2).cloned();
    call(it, method, &object, &mut a[1], check).map(Out::Scalar)
}

/// An encoding of `%Encode::Encoding`.
fn known(name: &PStr) -> Option<Sv> {
    symtab::glob(b"Encode::Encoding").hash().as_hash()?.get(name).cloned().filter(Sv::is_ref)
}

/// The object for the name of an encoding.
fn find(it: &mut Interp, name: &Sv) -> R<Sv> {
    if name.is_undef() {
        return Err(it.error("Encoding name should not be undef"));
    }
    if let Sv::Str(s) = name {
        // (this is what the function looks at first)
        if let Some(object) = known(s) {
            return Ok(object);
        }
    }
    let find = CodeRef::Missing(Rc::new("Encode::find_encoding".into()));
    let object = it.call_sub(&find, vec![name.clone()], Want::Scalar)?.into_scalar();
    if object.is_undef() {
        let name = it.object_text(name)?;
        return Err(it.error(pcat!["Unknown encoding '", name, "'"]));
    }
    Ok(object)
}

/// Call `encode` or `decode` of an encoding. With some values of `$check`, this removes what has been converted from the
/// source.
fn call(it: &mut Interp, method: &str, object: &Sv, source: &mut Sv, check: Option<Sv>) -> R<Sv> {
    let changes = match &check {
        Some(c) if !c.is_ref() && c.truthy() => it.iv(c)? & LEAVE_SRC == 0,
        _ => false,
    };
    let class = objects::class_of(object).unwrap_or_else(|| object.to_pstr());
    let Some(code) = objects::find_method(&class, method.as_bytes()) else {
        let message = pcat!["Can't locate object method \"", method, "\" via package \"", class, "\""];
        return Err(it.error(message));
    };
    let args = vec![object.clone(), source.clone(), check.unwrap_or(Sv::bool(false))];
    let args: ArrayRef = Rc::new(Var::new(args));
    let r = it.call_with(&code, args.clone(), Want::Scalar);
    if changes {
        *source = args.borrow().get(1).cloned().unwrap_or_default();
    }
    Ok(r?.into_scalar())
}

/// `Encode::from_to($octets, $from, $to, $check)`: the length of the result, or undef if there was a mistake.
fn from_to(it: &mut Interp, a: &mut [Sv]) -> R<Out> {
    if a[1].is_undef() || a[2].is_undef() {
        return Err(it.error("Encoding name should not be undef"));
    }
    let (from, to) = (find(it, &a[1])?, find(it, &a[2])?);
    let mut octets = a[0].clone();
    let mut string = call(it, "decode", &from, &mut octets, None)?;
    let check = a.get(3).cloned();
    let stops = matches!(&check, Some(c) if !c.is_ref() && c.truthy() && it.iv(c)? & RETURN_ON_ERR != 0);
    let new = call(it, "encode", &to, &mut string, check)?;
    if new.is_undef() || stops && !string.to_pstr().is_empty() {
        if !new.is_undef() {
            a[0] = new;
        }
        return result::value(Sv::Undef);
    }
    let len = new.to_pstr().len();
    a[0] = new;
    result::value(len)
}

/// `Encode::_utf8_on($s)`: what the flag was before, or undef if this isn't a string.
fn set_flag(a: &mut [Sv], on: bool) -> R<Out> {
    let Sv::Str(s) = &a[0] else { return result::value(Sv::Undef) };
    let before = s.is_utf8();
    a[0] = s.clone().with_utf8(on).into();
    result::boolean(before)
}

/// What the caller wants to happen with something that can't be converted.
pub struct Check {
    pub flags: i64,
    /// A function that returns what is used instead.
    code: Option<CodeRef>,
}

/// Something that can't be converted.
enum Mistake<'a> {
    Bytes(&'a [u8]),
    /// A character, and how many bytes it has. This is only one if it isn't complete.
    Char(u64, usize),
}

impl Check {
    /// The argument "check" of a function.
    pub fn new(it: &mut Interp, v: Option<&Sv>) -> R<Check> {
        Ok(match v {
            Some(v) if v.is_ref() => Check { flags: PERLQQ | LEAVE_SRC, code: Some(it.code_argument(Some(v))?) },
            Some(v) if v.is_defined() => Check { flags: it.iv(v)?, code: None },
            _ => Check { flags: 0, code: None },
        })
    }

    /// Is what has been converted removed from the source?
    pub fn changes_source(&self) -> bool {
        self.flags != 0 && self.flags & LEAVE_SRC == 0
    }

    /// Is one of these flags set?
    pub fn has(&self, flags: i64) -> bool {
        self.flags & flags != 0
    }

    /// Die or warn if the caller wants this.
    pub fn report(&self, it: &mut Interp, message: String) -> R<()> {
        if self.has(DIE_ON_ERR) {
            return Err(it.error(message));
        }
        if self.has(WARN_ON_ERR) && (!self.has(ONLY_PRAGMA_WARNINGS) || it.warns_about("utf8")) {
            // (even if warnings are disabled)
            it.issue_warning(pcat![message, it.at_line()])?;
        }
        Ok(())
    }

    /// Die, warn, or find what stands for the mistake: `None` if the conversion stops, and `Some(None)` for the
    /// default.
    fn treat(&self, it: &mut Interp, mistake: &Mistake, name: &str) -> R<Option<Option<PStr>>> {
        let has = |flags| self.has(flags);
        let escaped = |bytes: &[u8]| bytes.iter().map(|b| format!("\\x{b:02X}")).collect::<String>();
        if has(DIE_ON_ERR | WARN_ON_ERR) {
            self.report(it, match mistake {
                Mistake::Bytes(b) => format!("{name} \"{}\" does not map to Unicode", escaped(b)),
                Mistake::Char(c, _) => format!("\"\\x{{{c:04x}}}\" does not map to {name}"),
            })?;
        }
        if has(RETURN_ON_ERR) {
            return Ok(None);
        }
        if let Some(code) = &self.code {
            let args = match mistake {
                Mistake::Bytes(b) => b.iter().map(|b| (*b).into()).collect(),
                Mistake::Char(c, _) => vec![Sv::uint(*c)],
            };
            let new = it.call_sub(code, args, Want::Scalar)?.into_scalar();
            return it.pv(&new).map(|s| Some(Some(s)));
        }
        // (UTF-8 has its own code in Perl)
        let is_utf8 = is_utf8(name);
        let each = |b: &[u8], form: fn(&u8) -> String| b.iter().map(form).collect::<String>().into();
        Ok(Some(has(PERLQQ | HTMLCREF | XMLCREF).then(|| match mistake {
            Mistake::Bytes(b) if !is_utf8 || has(PERLQQ) => escaped(b).into(),
            Mistake::Bytes(b) if has(HTMLCREF) => each(b, |b| format!("&#{b};")),
            Mistake::Bytes(b) => each(b, |b| format!("&#x{b:X};")),
            Mistake::Char(c, 1) if has(PERLQQ) && is_utf8 => format!("\\x{c:04X}").into(),
            Mistake::Char(c, _) if has(PERLQQ) && is_utf8 => format!("\\x{{{c:04X}}}").into(),
            Mistake::Char(c, _) if has(PERLQQ) => format!("\\x{{{c:04x}}}").into(),
            Mistake::Char(c, _) if has(HTMLCREF) => format!("&#{c};").into(),
            Mistake::Char(c, _) => format!("&#x{c:x};").into(),
        })))
    }
}

/// Is this one of the two names of UTF-8?
fn is_utf8(name: &str) -> bool {
    name == "utf8" || name == "UTF-8"
}

/// The source of a conversion from bytes, or an error if there is a character that doesn't fit into a byte.
pub fn bytes_of(it: &mut Interp, v: &Sv) -> R<PStr> {
    it.object_text(v)?.downgraded().ok_or_else(|| it.error("Wide character"))
}

/// Convert bytes to a string of characters. If there may be `more` data, an incomplete character at the end is left.
fn decode_with(it: &mut Interp, a: &mut [Sv], name: &str, more: bool, step: impl Fn(&[u8], &mut Vec<u8>) -> Stop) -> R<Out> {
    if a[1].is_undef() {
        return result::value(Sv::Undef);
    }
    let source = bytes_of(it, &a[1])?;
    let check = Check::new(it, a.get(2))?;
    let stops = !is_utf8(name) || more || check.flags & STOP_AT_PARTIAL != 0;
    let mut out = Vec::with_capacity(source.len());
    let mut at = 0;
    let rest = loop {
        let (bad, len) = match step(&source[at..], &mut out) {
            Stop::End => break source.len(),
            Stop::Partial(n) if stops => break at + n,
            Stop::Partial(n) => (at + n, source.len() - at - n),
            Stop::Bad(n, len) => (at + n, len),
        };
        match check.treat(it, &Mistake::Bytes(&source[bad..bad + len]), name)? {
            None => break bad,
            Some(None) => push_char(&mut out, REPLACEMENT),
            Some(Some(new)) => out.extend_from_slice(&new.upgraded()),
        }
        at = bad + len;
    };
    if check.changes_source() {
        a[1] = source.slice(rest..).into();
    }
    result::value(PStr::utf8(out))
}

/// Convert a string to bytes.
fn encode_with(it: &mut Interp, a: &mut [Sv], name: &str, default: &[u8], step: impl Fn(&[u8], &mut Vec<u8>) -> Stop) -> R<Out> {
    if a[1].is_undef() {
        return result::value(Sv::Undef);
    }
    let source = it.object_text(&a[1])?.upgraded();
    let check = Check::new(it, a.get(2))?;
    if check.changes_source() {
        a[1] = source.clone().into();
    }
    let mut out = Vec::with_capacity(source.len());
    let mut at = 0;
    let rest = loop {
        let (bad, len) = match step(&source[at..], &mut out) {
            Stop::End => break source.len(),
            Stop::Partial(n) if !is_utf8(name) || check.has(STOP_AT_PARTIAL) => break at + n,
            Stop::Partial(n) => (at + n, source.len() - at - n),
            Stop::Bad(n, len) => (at + n, len),
        };
        let c = decode_char(&source[bad..]).0.unwrap_or(REPLACEMENT);
        match check.treat(it, &Mistake::Char(c, len), name)? {
            None => break bad,
            Some(None) => out.extend_from_slice(default),
            Some(Some(new)) => push_bytes(it, &mut out, &new)?,
        }
        at = bad + len;
    };
    if check.changes_source() {
        a[1] = source.slice(rest..).into();
    }
    result::value(PStr::from(out))
}

/// Add what a function has returned instead of a character.
fn push_bytes(it: &Interp, out: &mut Vec<u8>, new: &PStr) -> R<()> {
    let bytes = if new.is_utf8() { downgrade(new) } else { Some(new.to_vec()) };
    out.extend(bytes.ok_or_else(|| it.error("Wide character"))?);
    Ok(())
}

/// `$encoding->cat_decode($dst, $src, $offset, $term)`: decode up to a string that ends a part, and add the result to
/// the first argument. True if the end was found.
fn cat_decode(it: &mut Interp, a: &mut [Sv]) -> R<Out> {
    let e = encoding_of(it, &a[0])?;
    let source = bytes_of(it, &a[2])?;
    let start = usize::try_from(it.iv(&a[3])?).unwrap_or(0).min(source.len());
    let term = it.object_text(&a[4])?;
    let mut out = Vec::new();
    let mut at = start;
    let mut is_found = false;
    while at < source.len() && !is_found {
        let len = e.sequence_len(source[at]).max(1);
        let Some(part) = source.get(at..at + len) else { break };
        if e.decode(part, &mut out) != Stop::End {
            push_char(&mut out, REPLACEMENT);
        }
        at += len;
        is_found = !term.is_empty() && out.ends_with(&term);
    }
    let mut new = Joined::from_start(it.object_text(&a[1])?);
    out.as_slice().add_to(&mut new);
    a[1] = new.finish().into();
    a[3] = at.into();
    result::boolean(is_found)
}

#[cfg(test)]
mod tests {
    use crate::engine::ExifTool;
    use crate::perl::eval::{compile_cached, run, Vars};

    /// Code that uses the modules, and what it gives in Perl. Strings are shown with their flag, and the numbers of the
    /// characters that aren't ASCII.
    #[test]
    fn modules_for_characters() {
        let cases = [
            (r#"decode("cp1252", "\x80\x99")"#, r"u\x{20ac}\x{2122}"),
            (r#"encode("cp1252", "\x{20ac}\x{3042}")"#, r"b\x{80}?"),
            (r#"decode("shiftjis", "\x82\xa0a")"#, r"u\x{3042}a"),
            (r#"encode("euc-jp", "\x{3042}")"#, r"b\x{a4}\x{a2}"),
            (r#"encode("ascii", "\x{e9}", FB_PERLQQ)"#, r"b\x{00e9}"),
            (r#"eval { decode("UTF-8", "\xff", FB_CROAK | LEAVE_SRC) }; $@ =~ s/ at .*//sr"#,
             r#"bUTF-8 "\xFF" does not map to Unicode"#),
            (r#"encode("UTF-16", "a\x{1f600}")"#, r"b\x{fe}\x{ff}\x{0}a\x{d8}=\x{de}\x{0}"),
            (r#"decode("UTF-16LE", "a\0\x3d\xd8\0\xde")"#, r"ua\x{1f600}"),
            (r#"my $s = "a\xc3"; my $r = decode("utf8", $s, FB_QUIET); "$r|$s""#, r"ua|\x{c3}"),
            (r#"encode("iso-2022-jp", "\x{3042}")"#, r#"b\x{1b}$B$"\x{1b}(B"#),
            (r#"NFD("\x{e9}\x{ac01}")"#, r"ue\x{301}\x{1100}\x{1161}\x{11a8}"),
            (r#"NFC("e\x{301}\x{327}")"#, r"u\x{229}\x{301}"),
            (r#"NFKC("\x{fb01}\x{2460}")"#, "ufi1"),
            (r#"NFD("caf\x{e9}") =~ s/\pM//gr"#, "ucafe"),
            (r#"encode("MIME-Header", "\x{e9}")"#, "b=?UTF-8?B?w6k=?="),
            (r#"join ",", map { find_encoding($_)->name } qw(utf8 UTF-8 latin1 sjis)"#,
             "butf8,utf-8-strict,iso-8859-1,shiftjis"),
        ];
        for (code, expected) in cases {
            let code = format!(
                "package main; use Encode qw(:all); use Unicode::Normalize; my $r = do {{ {code} }}; \
                 my $shown = join '', map {{ ord() < 32 || ord() > 126 ? sprintf('\\x{{%x}}', ord) : $_ }} split //, $r; \
                 (utf8::is_utf8($r) ? 'u' : 'b') . $shown"
            );
            let prog = compile_cached(&code.as_str().into()).unwrap();
            let r = run(&mut ExifTool::new(), &prog, &mut Vars::new()).unwrap();
            assert_eq!(r.to_text(), expected, "{code}");
        }
    }
}
