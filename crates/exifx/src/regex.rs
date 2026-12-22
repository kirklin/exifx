// SPDX-License-Identifier: GPL-3.0-or-later
//! Perl regular expressions.
//!
//! Use [`rx!`](crate::rx) for a fixed expression, which is compiled once:
//!
//! ```
//! use exifx::rx;
//! let m = rx!(r"^(\w+)=(\d+)").captures(b"size=12").unwrap();
//! assert_eq!(m.get(1), Some(&b"size"[..]));
//! assert_eq!(&m[2], b"12");
//! assert!(rx!(r"^canon"; "i").is_match(b"Canon EOS"));
//! ```
//!
//! All of the syntax of Perl 5.34 is supported, except for code (`(?{ })`) and extended
//! character classes (`(?[ ])`). As in Perl, only ASCII characters are letters, digits or
//! white space in a string of bytes unless the expression contains something that makes it use
//! Unicode rules (`\p{L}`, `\x{100}`, the flag u).
//!
//! A string that consists of characters ([`Str::is_utf8`]) is matched in its UTF-8 form, so all
//! positions are those of bytes here, too. This needs another program, which is compiled when it is used
//! for the first time.
//!
//! An empty expression matches everywhere. (In a Perl program, `$x =~ //` stands for the
//! last expression that matched instead. This is up to the caller.)

mod class;
mod matcher;
mod parser;
mod program;
mod search;

use crate::strcat;
use crate::unicode::properties;
use crate::unicode::utf8::{self, char_count, char_len, upgrade};
use crate::value::{Str, Value};
use crate::value::string::Joined;
use matcher::{Input, Matcher, Memory, UNSET};
use parser::{Assert, Charset, Flags, Node};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, LazyLock, OnceLock};

/// Number of expressions that are kept by [`Regex::cached`].
const CACHE_SIZE: usize = 1000;

thread_local! {
    static MEMORY: Cell<Option<Memory>> = const { Cell::new(None) };
    static CACHE: RefCell<HashMap<(Str, String), Arc<Regex>>> = RefCell::new(HashMap::new());
}

/// A compiled regular expression.
pub struct Regex {
    src: Str,
    flags: Flags,
    prog: program::Program,
    /// The program for texts of characters
    chars: OnceLock<program::Program>,
    /// Texts of bytes need this program as well, because something can only be found in them with all rules for
    /// characters.
    needs_chars: bool,
    names: Vec<(Str, Vec<u16>)>,
    warnings: Vec<Str>,
    /// The expression ends in a comment.
    open_comment: bool,
    /// The expression is `^`, which stands for the start of every line in `split`.
    only_caret: bool,
    /// The expression is empty, so `split` gives all characters.
    is_empty: bool,
}

/// An expression with variables in it. Perl compiles it again, and prints its warnings about it, when
/// the text isn't the same as the last time.
///
/// ```
/// use exifx::regex::Variable;
/// thread_local!(static UNITS: Variable = const { Variable::new() });
/// let re = UNITS.with(|u| u.compile(b"^(deg|rad)$", "")).unwrap();
/// assert!(re.is_match(b"deg"));
/// ```
#[derive(Debug)]
pub struct Variable(RefCell<Str>);

/// The result of a match: positions of the groups (`$1`, `$2`...).
#[derive(Clone, Debug)]
pub struct Captures<'a> {
    text: &'a [u8],
    /// The text consists of characters.
    utf8: bool,
    spans: Spans,
    last: u16,
    last_closed: u16,
    zero_length: bool,
}

/// A text that can be searched: bytes, or a string that may consist of characters.
pub trait Text {
    /// The bytes, and whether they are the UTF-8 form of characters.
    fn text(&self) -> (&[u8], bool);
}

impl Text for Str {
    fn text(&self) -> (&[u8], bool) {
        (self, self.is_utf8())
    }
}

macro_rules! bytes_as_text {
    ($($type:ty),*) => {
        $(impl Text for $type {
            fn text(&self) -> (&[u8], bool) {
                (AsRef::<[u8]>::as_ref(&**self), false)
            }
        })*
    };
}

bytes_as_text!(Vec<u8>, String, Cow<'_, [u8]>, Cow<'_, str>, bytes::Bytes);

impl Text for [u8] {
    fn text(&self) -> (&[u8], bool) {
        (self, false)
    }
}

impl Text for str {
    fn text(&self) -> (&[u8], bool) {
        (self.as_bytes(), false)
    }
}

impl<const N: usize> Text for [u8; N] {
    fn text(&self) -> (&[u8], bool) {
        (self, false)
    }
}

impl<T: Text + ?Sized> Text for &T {
    fn text(&self) -> (&[u8], bool) {
        T::text(self)
    }
}

impl<T: Text + ?Sized> Text for &mut T {
    fn text(&self) -> (&[u8], bool) {
        T::text(self)
    }
}

/// Start and end of the groups. There are rarely many of them.
#[derive(Clone, Debug)]
enum Spans {
    Few(u8, [(usize, usize); 5]),
    Many(Box<[(usize, usize)]>),
}

impl Spans {
    fn as_slice(&self) -> &[(usize, usize)] {
        match self {
            Spans::Few(n, list) => &list[..*n as usize],
            Spans::Many(list) => list,
        }
    }
}

impl<'a> Captures<'a> {
    /// `$1` etc., or `None` if the group didn't take part in the match. Group 0 is the
    /// whole match (`$&`).
    pub fn get(&self, i: usize) -> Option<&'a [u8]> {
        self.span(i).and_then(|r| self.text.get(r))
    }

    /// Position of a group in the text (`$-[1]` and `$+[1]`).
    pub fn span(&self, i: usize) -> Option<Range<usize>> {
        self.spans.as_slice().get(i).filter(|s| s.0 != UNSET).map(|&(start, end)| start..end)
    }

    /// A group as a string (empty if it didn't take part in the match).
    pub fn str(&self, i: usize) -> Str {
        self.string(self.get(i).unwrap_or(&[]))
    }

    /// A part of the text as a string.
    fn string(&self, part: &[u8]) -> Str {
        Str::from(part).with_utf8(self.utf8)
    }

    /// A group as a scalar (undefined if it didn't take part in the match).
    pub fn value(&self, i: usize) -> Value {
        self.get(i).map_or(Value::Undef, |s| Value::Str(self.string(s)))
    }

    /// A group as text (empty if it didn't take part in the match).
    pub fn text(&self, i: usize) -> std::borrow::Cow<'a, str> {
        String::from_utf8_lossy(self.get(i).unwrap_or(&[]))
    }

    /// Integer value of a group (0 if it isn't a number).
    pub fn int(&self, i: usize) -> i64 {
        Value::from(self.get(i).unwrap_or(&[])).to_int()
    }

    /// Start of the match.
    pub fn start(&self) -> usize {
        self.span(0).map_or(0, |r| r.start)
    }

    /// End of the match (`pos` after a match with /g).
    pub fn end(&self) -> usize {
        self.span(0).map_or(0, |r| r.end)
    }

    /// Text before the match (`` $` ``).
    pub fn before(&self) -> &'a [u8] {
        &self.text[..self.start()]
    }

    /// Text after the match (`$'`).
    pub fn after(&self) -> &'a [u8] {
        &self.text[self.end()..]
    }

    /// Number of groups, including group 0.
    pub fn len(&self) -> usize {
        self.spans.as_slice().len()
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    /// Is this match empty? If it is, the next one with /g must not be empty at the same
    /// position (see [`Regex::next_match`]).
    pub fn zero_length(&self) -> bool {
        self.zero_length
    }

    /// Number of the last group that is set (`$#-`, the group of `$+`).
    pub fn last_group(&self) -> usize {
        self.last.into()
    }

    /// Number of the group that was closed last (the group of `$^N`).
    pub fn last_closed_group(&self) -> usize {
        self.last_closed.into()
    }

    /// The groups as a list: `my ($a, $b) = $x =~ /re/`. Without groups, the list is (1).
    pub fn to_list(&self) -> Vec<Value> {
        if self.len() == 1 { vec![Value::Int(1)] } else { (1..self.len()).map(|i| self.value(i)).collect() }
    }
}

/// `$1` etc. (empty if the group didn't take part in the match).
impl std::ops::Index<usize> for Captures<'_> {
    type Output = [u8];
    fn index(&self, i: usize) -> &[u8] {
        self.get(i).unwrap_or(&[])
    }
}

impl Variable {
    /// An expression that wasn't compiled yet.
    pub const fn new() -> Variable {
        Variable(RefCell::new(Str::EMPTY))
    }

    /// Same as [`Regex::cached`], with the warnings of Perl.
    pub fn compile(&self, src: &(impl Text + ?Sized), flags: &str) -> Result<Arc<Regex>, Str> {
        let re = Regex::cached(src, flags)?;
        if self.replace(src.text().0) {
            re.warnings.iter().for_each(crate::warnings::warn);
        }
        Ok(re)
    }

    /// Remember the text of an expression that isn't needed here because the same is done
    /// without it. Returns `true` if it isn't the text of the last time.
    pub fn replace(&self, src: &[u8]) -> bool {
        let is_new = self.0.borrow()[..] != *src;
        if is_new {
            self.0.replace(src.into());
        }
        is_new
    }
}

impl Default for Variable {
    fn default() -> Variable {
        Variable::new()
    }
}

impl Regex {
    /// Compile an expression. `flags` may contain the flags of a match (a, d, i, l, m, n, p,
    /// s, u, x), others are ignored. The error is worded as in Perl, without the line number.
    pub fn new(src: &(impl Text + ?Sized), flags: &str) -> Result<Regex, Str> {
        let (src, utf8) = src.text();
        Regex::compile(Str::from(src).with_utf8(utf8), flags)
    }

    fn compile(src: Str, flags: &str) -> Result<Regex, Str> {
        let mut f = Flags::default();
        for c in flags.bytes() {
            match c {
                b'i' => f.fold = true,
                b'm' => f.multi_line = true,
                b's' => f.dot_all = true,
                b'n' => f.no_capture = true,
                b'p' => f.keep_copy = true,
                b'x' => {
                    f.extended_more = f.extended;
                    f.extended = true;
                }
                b'a' if f.charset == Charset::Ascii => f.charset = Charset::AsciiStrict,
                b'a' => f.charset = Charset::Ascii,
                b'u' => f.charset = Charset::Unicode,
                b'l' => f.charset = Charset::Locale,
                _ => {}
            }
        }
        let parsed = parser::parse(&src, f, false)?;
        check_look_behind(&parsed.node, &src)?;
        if parsed.unicode && f.charset == Charset::Default {
            f.charset = Charset::Unicode;
        }
        let mut warnings = parsed.warnings.clone();
        let src = if parsed.utf8 { src.upgraded() } else { src };
        if parsed.utf8 {
            warnings.iter_mut().skip(parsed.warnings_in_bytes).for_each(|w| *w = w.upgraded());
        }
        Ok(Regex {
            prog: program::compile(&parsed.node, parsed.groups, false),
            chars: OnceLock::new(),
            needs_chars: parsed.needs_chars(),
            only_caret: parsed.only_caret(),
            is_empty: parsed.is_empty(),
            src,
            flags: f,
            names: parsed.names,
            warnings,
            open_comment: parsed.open_comment,
        })
    }

    /// Same as [`Regex::new`], keeping compiled expressions for later calls.
    pub fn cached(src: &(impl Text + ?Sized), flags: &str) -> Result<Arc<Regex>, Str> {
        let (src, utf8) = src.text();
        // (strings with the same characters aren't the same expression if only one of them has the flag)
        let key = (Str::from(src).with_utf8(utf8), if utf8 { format!("{flags}~") } else { flags.to_string() });
        if let Some(re) = CACHE.with_borrow(|cache| cache.get(&key).cloned()) {
            return Ok(re);
        }
        let re = Arc::new(Regex::compile(key.0.clone(), flags)?);
        CACHE.with_borrow_mut(|cache| {
            if cache.len() >= CACHE_SIZE {
                cache.clear();
            }
            cache.insert(key, re.clone());
        });
        Ok(re)
    }

    /// `(?^i:source)`: how Perl prints a compiled expression.
    pub fn to_str(&self) -> Str {
        let f = &self.flags;
        let charset = match f.charset {
            Charset::Default => "",
            Charset::Locale => "l",
            Charset::Unicode => "u",
            Charset::Ascii => "a",
            Charset::AsciiStrict => "aa",
        };
        let mut out = format!("(?^{charset}").into_bytes();
        let flags = [
            (f.keep_copy, b'p'),
            (f.multi_line, b'm'),
            (f.dot_all, b's'),
            (f.fold, b'i'),
            (f.extended, b'x'),
            (f.extended_more, b'x'),
            (f.no_capture, b'n'),
        ];
        out.extend(flags.iter().filter(|f| f.0).map(|f| f.1));
        out.push(b':');
        out.extend_from_slice(&self.src);
        if self.open_comment {
            // (otherwise the parenthesis would be part of the comment)
            out.push(b'\n');
        }
        out.push(b')');
        Str::from(out).with_utf8(self.src.is_utf8())
    }

    /// The source of the expression.
    pub fn source(&self) -> &Str {
        &self.src
    }

    /// The warnings of Perl about this expression, without the line number.
    pub fn warnings(&self) -> &[Str] {
        &self.warnings
    }

    /// Number of groups, without group 0.
    pub fn group_count(&self) -> usize {
        self.prog.groups.into()
    }

    /// Named groups with their numbers.
    pub fn names(&self) -> &[(Str, Vec<u16>)] {
        &self.names
    }

    /// `$+{name}`: the first group with this name that is set.
    pub fn named<'a>(&self, m: &Captures<'a>, name: &[u8]) -> Option<&'a [u8]> {
        let (_, groups) = self.names.iter().find(|(k, _)| k.as_bytes() == name)?;
        groups.iter().find_map(|&n| m.get(n.into()))
    }

    /// `$text =~ /re/`
    pub fn is_match(&self, text: &(impl Text + ?Sized)) -> bool {
        let (text, utf8) = text.text();
        let input = Input { text, start: 0, pos: 0, till: 0 };
        if self.needs_chars && !utf8 {
            return self.find(input, utf8).is_some();
        }
        self.run(input, utf8, |_, _| ()).is_some()
    }

    /// First match, with its groups.
    pub fn captures<'a>(&self, text: &'a (impl Text + ?Sized)) -> Option<Captures<'a>> {
        self.captures_at(text, 0)
    }

    /// First match at or after a position. The text before it is visible to `^`, `\b`
    /// and look-behind; `\G` is the position itself.
    pub fn captures_at<'a>(&self, text: &'a (impl Text + ?Sized), pos: usize) -> Option<Captures<'a>> {
        self.next_match(text, pos, false)
    }

    /// The next match with /g. If the last one was empty (`after_empty`), this one must not
    /// end at the same position. The caller keeps both: `pos` is the end of the last match.
    pub fn next_match<'a>(
        &self,
        text: &'a (impl Text + ?Sized),
        pos: usize,
        after_empty: bool,
    ) -> Option<Captures<'a>> {
        let (text, utf8) = text.text();
        self.find(Input { text, start: pos, pos, till: pos + usize::from(after_empty) }, utf8)
    }

    fn find<'a>(&self, input: Input<'a>, utf8: bool) -> Option<Captures<'a>> {
        let text = input.text;
        if input.start > text.len() || input.pos > text.len() {
            return None;
        }
        if self.needs_chars && !utf8 {
            return self.find_in_bytes(input);
        }
        self.run(input, utf8, |m, span| {
            let groups = self.prog.groups as usize;
            let spans = if groups < 5 {
                let mut list = [(UNSET, UNSET); 5];
                list[0] = span;
                for (i, item) in list.iter_mut().enumerate().take(groups + 1).skip(1) {
                    *item = m.span(i).unwrap_or((UNSET, UNSET));
                }
                Spans::Few(groups as u8 + 1, list)
            } else {
                let rest = (1..=groups).map(|i| m.span(i).unwrap_or((UNSET, UNSET)));
                Spans::Many(std::iter::once(span).chain(rest).collect())
            };
            let offset = self.prog.search.from.offset();
            let zero_length = match utf8 {
                true if offset > 0 => span.0 <= span.1 && char_count(&text[span.0..span.1]) == offset,
                _ => span.0 + offset == span.1,
            };
            Captures { text, utf8, spans, last: m.last, last_closed: m.last_closed, zero_length }
        })
    }

    /// Search a text of bytes with the rules for characters.
    fn find_in_bytes<'a>(&self, input: Input<'a>) -> Option<Captures<'a>> {
        let text = upgrade(input.text);
        let position = |pos: usize| pos + input.text[..pos.min(input.text.len())].iter().filter(|b| **b >= 0x80).count();
        let same =
            Input { text: &text, start: position(input.start), pos: position(input.pos), till: position(input.till) };
        let m = self.find(same, true)?;
        let original = |&(start, end): &(usize, usize)| match start {
            UNSET => (UNSET, UNSET),
            _ => (char_count(&text[..start]), char_count(&text[..end])),
        };
        let spans = Spans::Many(m.spans.as_slice().iter().map(original).collect());
        let Captures { last, last_closed, zero_length, .. } = m;
        Some(Captures { text: input.text, utf8: false, spans, last, last_closed, zero_length })
    }

    /// The program for texts of characters.
    fn char_program(&self) -> &program::Program {
        self.chars.get_or_init(|| {
            // (what is right for bytes is right for characters too)
            let parsed = parser::parse(&self.src, self.flags, true);
            let (node, groups) = parsed.map_or((Node::Fail, self.prog.groups), |p| (p.node, p.groups));
            program::compile(&node, groups, true)
        })
    }

    /// Run the expression, and get the result from the matcher.
    fn run<'t, R>(
        &self,
        input: Input<'t>,
        utf8: bool,
        f: impl FnOnce(&Matcher<'_, 't>, (usize, usize)) -> R,
    ) -> Option<R> {
        let mut memory = MEMORY.take().unwrap_or_default();
        let prog = if utf8 { self.char_program() } else { &self.prog };
        let mut m = Matcher::new(prog, input, &mut memory);
        let result = m.find().map(|span| f(&m, span));
        m.finish(&mut memory);
        MEMORY.set(Some(memory));
        result
    }

    /// All matches (`/re/g`).
    pub fn captures_iter<'r, 'a, T: Text + ?Sized>(
        &'r self,
        text: &'a T,
    ) -> impl Iterator<Item = Captures<'a>> + use<'r, 'a, T> {
        let mut pos = 0;
        let mut empty = false;
        std::iter::from_fn(move || {
            let m = self.next_match(text, pos, empty)?;
            pos = m.end();
            empty = m.zero_length();
            Some(m)
        })
    }

    /// The matches that are replaced by `s/re/.../g`. These are the same as for /g, unless the
    /// expression contains `\K` or `\G`: a match that starts before the end of the last one
    /// ends the search, and only the text between the start and the end counts to find out
    /// if a match is empty.
    pub fn replaced_iter<'r, 'a, T: Text + ?Sized>(
        &'r self,
        text: &'a T,
    ) -> impl Iterator<Item = Captures<'a>> + use<'r, 'a, T> {
        let mut pos = 0;
        let mut empty = false;
        std::iter::from_fn(move || {
            let m = self.next_match(text, pos, empty).filter(|m| m.start() >= pos)?;
            pos = m.end();
            empty = m.start() == m.end();
            Some(m)
        })
    }

    /// `s/re/.../`: replace the first match. `None` if there is no match.
    pub fn replace(&self, text: &(impl Text + ?Sized), f: impl FnOnce(&Captures<'_>) -> Str) -> Option<Str> {
        let m = self.captures(text)?;
        let r = f(&m);
        if !m.utf8 && !r.is_utf8() {
            return Some([m.before(), &r, m.after()].concat().into());
        }
        Some(strcat![m.string(m.before()), r, m.string(m.after())])
    }

    /// `s/re/.../g`: replace all matches. `None` if there is no match.
    pub fn replace_all(&self, text: &(impl Text + ?Sized), mut f: impl FnMut(&Captures<'_>) -> Str) -> Option<Str> {
        let mut out = Joined::default();
        let mut pos = 0;
        let mut found = false;
        let (bytes, utf8) = text.text();
        let push = |out: &mut Joined, part: &[u8]| if utf8 { out.push_utf8(part) } else { out.push_bytes(part) };
        for m in self.replaced_iter(text) {
            push(&mut out, &bytes[pos..m.start()]);
            out.push(&f(&m));
            pos = m.end();
            found = true;
        }
        found.then(|| {
            push(&mut out, &bytes[pos..]);
            out.finish()
        })
    }

    /// `split /re/, $text, $limit` (0 for no limit). Trailing empty fields are removed
    /// unless there is a limit. Groups that didn't take part in a match are empty.
    pub fn split(&self, text: &(impl Text + ?Sized), limit: i64) -> Vec<Str> {
        let (text, utf8) = text.text();
        let fields = self.fields(text, utf8, limit).into_iter();
        fields.map(|field| Str::from(field.unwrap_or(&[])).with_utf8(utf8)).collect()
    }

    /// Same as [`Regex::split`], but groups that didn't take part in a match are undefined.
    pub fn split_values(&self, text: &(impl Text + ?Sized), limit: i64) -> Vec<Value> {
        let (text, utf8) = text.text();
        let string = |s: &[u8]| Value::Str(Str::from(s).with_utf8(utf8));
        self.fields(text, utf8, limit).into_iter().map(|field| field.map_or(Value::Undef, string)).collect()
    }

    fn fields<'a>(&self, text: &'a [u8], utf8: bool, limit: i64) -> Vec<Option<&'a [u8]>> {
        let mut fields = Vec::new();
        let mut pos = 0;
        let mut left = limit - 1;
        while pos < text.len() && left != 0 {
            left -= 1;
            let next = if self.only_caret {
                // a line ends after its newline
                memchr::memchr(b'\n', &text[pos..]).map(|n| pos + n + 1).filter(|&n| n < text.len())
            } else {
                None
            };
            if self.only_caret {
                let Some(next) = next else { break };
                fields.push(Some(&text[pos..next]));
                pos = next;
                continue;
            }
            if self.is_empty {
                let next = pos + if utf8 { char_len(text[pos]) } else { 1 };
                fields.push(text.get(pos..next.min(text.len())));
                pos = next;
                continue;
            }
            // a match must not be empty at the start of a field. \G is the start of the text
            let input = Input { text, start: pos, pos: 0, till: pos + 1 };
            let Some(m) = self.find(input, utf8).filter(|m| m.start() >= pos) else { break };
            fields.push(text.get(pos..m.start()));
            fields.extend((1..m.len()).map(|i| m.get(i)));
            pos = m.end();
        }
        finish_split(fields, &text[pos.min(text.len())..], limit)
    }
}

/// Add the last field, and remove empty ones at the end if there is no limit.
fn finish_split<'a>(mut fields: Vec<Option<&'a [u8]>>, rest: &'a [u8], limit: i64) -> Vec<Option<&'a [u8]>> {
    if !rest.is_empty() || (!fields.is_empty() && limit != 0) {
        fields.push(Some(rest));
    } else if limit == 0 {
        while fields.last().is_some_and(|f| f.is_none_or(<[u8]>::is_empty)) {
            fields.pop();
        }
    }
    fields
}

/// `split ' ', $text`: words separated by white space.
pub fn split_words(text: &[u8]) -> Vec<Str> {
    text.split(|b| matches!(b, b' ' | 9..=13)).filter(|w| !w.is_empty()).map(Str::from).collect()
}

/// `split ' ', $text, $limit`: the last field contains the rest of the text. `unicode`: characters above 0x7f
/// can be white space even if the text consists of bytes.
pub fn split_words_limit(text: &Str, limit: i64, unicode: bool) -> Vec<Str> {
    static SPACES: LazyLock<properties::Ranges> =
        LazyLock::new(|| properties::lookup(b"xposixspace", false).unwrap_or_default());
    let utf8 = text.is_utf8();
    // the length of the white space at the start of a text that isn't empty
    let space = |s: &[u8]| match s[0] {
        b' ' | 9..=13 => Some(1),
        0..=0x7f => None,
        b if utf8 => {
            let (c, len) = utf8::decode_char(s);
            let c = c.and_then(|c| u32::try_from(c).ok())?;
            (b < 0xf0 && properties::contains(&SPACES, c)).then_some(len)
        }
        b => (unicode && matches!(b, 0x85 | 0xa0)).then_some(1),
    };
    let skip = |mut s: &'_ [u8]| {
        let len = s.len();
        while let Some(n) = s.first().and_then(|_| space(s)) {
            s = &s[n..];
        }
        len - s.len()
    };
    let word = |s: &[u8]| {
        let mut n = 0;
        while n < s.len() && space(&s[n..]).is_none() {
            n += if utf8 { char_len(s[n]) } else { 1 };
        }
        (n < s.len()).then_some(n)
    };
    let mut rest = &text[skip(text)..];
    let mut fields = Vec::new();
    let mut left = limit - 1;
    while left != 0 {
        left -= 1;
        let Some(n) = word(rest) else { break };
        fields.push(Some(&rest[..n]));
        rest = &rest[n..];
        rest = &rest[skip(rest)..];
    }
    let fields = finish_split(fields, rest, limit).into_iter();
    fields.map(|field| Str::from(field.unwrap_or(&[])).with_utf8(utf8)).collect()
}

/// The length of a look-behind is limited.
fn check_look_behind(root: &Node, src: &Str) -> Result<(), Str> {
    let mut ok = true;
    program::walk(root, &mut |n| {
        if let Node::Look { behind: true, node, .. } = n {
            ok &= program::width(node).1 <= 255;
        }
    });
    if ok { Ok(()) } else { Err(parser::plain_message("Lookbehind longer than 255 not implemented", src)) }
}

impl parser::Parsed {
    /// Do texts of bytes need the program for characters?
    fn needs_chars(&self) -> bool {
        let mut found = self.long_folds;
        program::walk(&self.node, &mut |n| found |= matches!(n, Node::Assert(Assert::Break(..))));
        found
    }

    fn is_empty(&self) -> bool {
        matches!(&self.node, Node::Empty)
    }

    fn only_caret(&self) -> bool {
        matches!(self.node, Node::Assert(Assert::Start | Assert::LineStart)) && !self.uses_a
    }
}

impl std::fmt::Debug for Regex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_str())
    }
}

/// A fixed expression, which is compiled when it is used for the first time.
pub struct Pattern {
    source: &'static [u8],
    flags: &'static str,
    regex: OnceLock<Box<Regex>>,
}

impl Pattern {
    pub const fn new(source: &'static [u8], flags: &'static str) -> Pattern {
        Pattern { source, flags, regex: OnceLock::new() }
    }

    pub fn get(&self) -> &Regex {
        self.regex.get_or_init(|| {
            let regex = Regex::new(self.source, self.flags);
            Box::new(regex.unwrap_or_else(|e| panic!("bad pattern {}: {e}", Str::from(self.source))))
        })
    }
}

/// A fixed regular expression, compiled when first used: `rx!(r"^\d+$")`, or with
/// flags `rx!(r"^canon"; "i")`.
#[macro_export]
macro_rules! rx {
    ($re:literal) => { $crate::rx!($re; "") };
    ($re:literal; $flags:literal) => {{
        static PATTERN: $crate::regex::Pattern = $crate::regex::Pattern::new($re.as_bytes(), $flags);
        PATTERN.get()
    }};
}
/// `quotemeta($text)`: put a backslash before each character that may have a meaning in a regular expression. In a text
/// in UTF-8 these are only some of the characters above 0x7f.
pub fn quote_text(text: &Str) -> Str {
    if !text.is_utf8() || text.is_ascii() {
        return quotemeta(text).with_utf8(text.is_utf8());
    }
    let mut out = Vec::with_capacity(text.len() + 8);
    let mut rest = &text[..];
    while let Some(&first) = rest.first() {
        let (part, after) = rest.split_at(utf8::char_len(first).min(rest.len()));
        let is_quoted = match utf8::decode_char(part).0 {
            Some(..0x80) => !(first.is_ascii_alphanumeric() || first == b'_'),
            Some(c) => properties::has("_perl_quotemeta", c),
            None => false,
        };
        if is_quoted {
            out.push(b'\\');
        }
        out.extend_from_slice(part);
        rest = after;
    }
    Str::utf8(out)
}

/// The same for a string of bytes.
pub fn quotemeta(text: &[u8]) -> Str {
    let mut out = Vec::with_capacity(text.len() + 8);
    for &c in text {
        if !(c.is_ascii_alphanumeric() || c == b'_') {
            out.push(b'\\');
        }
        out.push(c);
    }
    out.into()
}

