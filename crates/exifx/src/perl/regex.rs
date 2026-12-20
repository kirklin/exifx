// SPDX-License-Identifier: GPL-3.0-or-later
//! Perl regular expressions on byte strings.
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
//! white space unless the expression contains something that makes it use Unicode rules
//! (`\p{L}`, `\x{100}`, the flag u).
//!
//! An empty expression matches everywhere. (In a Perl program, `$x =~ //` stands for the
//! last expression that matched instead. This is up to the caller.)

mod class;
mod matcher;
mod parser;
mod program;
mod property;
mod search;

use super::pstr::PStr;
use super::Sv;
use matcher::{Input, Matcher, Memory, UNSET};
use parser::{Assert, Charset, Flags, Node};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// Number of expressions that are kept by [`Regex::cached`].
const CACHE_SIZE: usize = 1000;

thread_local! {
    static MEMORY: Cell<Option<Memory>> = const { Cell::new(None) };
    static CACHE: RefCell<HashMap<(PStr, String), Arc<Regex>>> = RefCell::new(HashMap::new());
}

/// A compiled regular expression.
pub struct Regex {
    src: PStr,
    flags: Flags,
    prog: program::Program,
    names: Vec<(PStr, Vec<u16>)>,
    warnings: Vec<PStr>,
    /// The expression ends in a comment.
    open_comment: bool,
    /// The expression is `^`, which stands for the start of every line in `split`.
    only_caret: bool,
}

/// An expression with variables in it. Perl compiles it again, and prints its warnings about it, when
/// the text isn't the same as the last time.
///
/// ```
/// use exifx::perl::regex::Variable;
/// thread_local!(static UNITS: Variable = const { Variable::new() });
/// let re = UNITS.with(|u| u.compile(b"^(deg|rad)$", "")).unwrap();
/// assert!(re.is_match(b"deg"));
/// ```
#[derive(Debug)]
pub struct Variable(RefCell<PStr>);

/// The result of a match: positions of the groups (`$1`, `$2`...).
#[derive(Clone, Debug)]
pub struct Captures<'a> {
    text: &'a [u8],
    spans: Spans,
    last: u16,
    last_closed: u16,
    zero_length: bool,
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
    pub fn pstr(&self, i: usize) -> PStr {
        self.get(i).unwrap_or(&[]).into()
    }

    /// A group as a scalar (undefined if it didn't take part in the match).
    pub fn sv(&self, i: usize) -> Sv {
        self.get(i).into()
    }

    /// A group as text (empty if it didn't take part in the match).
    pub fn text(&self, i: usize) -> std::borrow::Cow<'a, str> {
        String::from_utf8_lossy(self.get(i).unwrap_or(&[]))
    }

    /// Integer value of a group (0 if it isn't a number).
    pub fn int(&self, i: usize) -> i64 {
        Sv::from(self.get(i).unwrap_or(&[])).to_int()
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
    pub fn to_list(&self) -> Vec<Sv> {
        if self.len() == 1 { vec![Sv::Int(1)] } else { (1..self.len()).map(|i| self.sv(i)).collect() }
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
        Variable(RefCell::new(PStr::EMPTY))
    }

    /// Same as [`Regex::cached`], with the warnings of Perl.
    pub fn compile(&self, src: &[u8], flags: &str) -> Result<Arc<Regex>, PStr> {
        let re = Regex::cached(src, flags)?;
        if self.replace(src) {
            re.warnings.iter().for_each(super::warn);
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
    pub fn new(src: &[u8], flags: &str) -> Result<Regex, PStr> {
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
        let src = PStr::from(src);
        let parsed = parser::parse(&src, f)?;
        check_look_behind(&parsed.node, &src)?;
        if parsed.utf8 && f.charset == Charset::Default {
            f.charset = Charset::Unicode;
        }
        Ok(Regex {
            prog: program::compile(&parsed.node, parsed.groups),
            only_caret: parsed.only_caret(),
            src,
            flags: f,
            names: parsed.names,
            warnings: parsed.warnings,
            open_comment: parsed.open_comment,
        })
    }

    /// Same as [`Regex::new`], keeping compiled expressions for later calls.
    pub fn cached(src: &[u8], flags: &str) -> Result<Arc<Regex>, PStr> {
        let key = (PStr::from(src), flags.to_string());
        if let Some(re) = CACHE.with_borrow(|cache| cache.get(&key).cloned()) {
            return Ok(re);
        }
        let re = Arc::new(Regex::new(src, flags)?);
        CACHE.with_borrow_mut(|cache| {
            if cache.len() >= CACHE_SIZE {
                cache.clear();
            }
            cache.insert(key, re.clone());
        });
        Ok(re)
    }

    /// `(?^i:source)`: how Perl prints a compiled expression.
    pub fn to_pstr(&self) -> PStr {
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
        out.into()
    }

    /// The source of the expression.
    pub fn source(&self) -> &PStr {
        &self.src
    }

    /// The warnings of Perl about this expression, without the line number.
    pub fn warnings(&self) -> &[PStr] {
        &self.warnings
    }

    /// Number of groups, without group 0.
    pub fn group_count(&self) -> usize {
        self.prog.groups.into()
    }

    /// Named groups with their numbers.
    pub fn names(&self) -> &[(PStr, Vec<u16>)] {
        &self.names
    }

    /// `$+{name}`: the first group with this name that is set.
    pub fn named<'a>(&self, m: &Captures<'a>, name: &[u8]) -> Option<&'a [u8]> {
        let (_, groups) = self.names.iter().find(|(k, _)| k.as_bytes() == name)?;
        groups.iter().find_map(|&n| m.get(n.into()))
    }

    /// `$text =~ /re/`
    pub fn is_match(&self, text: &[u8]) -> bool {
        self.run(Input { text, start: 0, pos: 0, till: 0 }, |_, _| ()).is_some()
    }

    /// First match, with its groups.
    pub fn captures<'a>(&self, text: &'a [u8]) -> Option<Captures<'a>> {
        self.captures_at(text, 0)
    }

    /// First match at or after a position. The text before it is visible to `^`, `\b`
    /// and look-behind; `\G` is the position itself.
    pub fn captures_at<'a>(&self, text: &'a [u8], pos: usize) -> Option<Captures<'a>> {
        self.next_match(text, pos, false)
    }

    /// The next match with /g. If the last one was empty (`after_empty`), this one must not
    /// end at the same position. The caller keeps both: `pos` is the end of the last match.
    pub fn next_match<'a>(&self, text: &'a [u8], pos: usize, after_empty: bool) -> Option<Captures<'a>> {
        self.find(Input { text, start: pos, pos, till: pos + usize::from(after_empty) })
    }

    fn find<'a>(&self, input: Input<'a>) -> Option<Captures<'a>> {
        let text = input.text;
        if input.start > text.len() || input.pos > text.len() {
            return None;
        }
        self.run(input, |m, span| {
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
            let zero_length = span.0 + self.prog.search.from.offset() == span.1;
            Captures { text, spans, last: m.last, last_closed: m.last_closed, zero_length }
        })
    }

    /// Run the expression, and get the result from the matcher.
    fn run<'t, R>(&self, input: Input<'t>, f: impl FnOnce(&Matcher<'_, 't>, (usize, usize)) -> R) -> Option<R> {
        let mut memory = MEMORY.take().unwrap_or_default();
        let mut m = Matcher::new(&self.prog, input, &mut memory);
        let result = m.find().map(|span| f(&m, span));
        m.finish(&mut memory);
        MEMORY.set(Some(memory));
        result
    }

    /// All matches (`/re/g`).
    pub fn captures_iter<'r, 'a>(&'r self, text: &'a [u8]) -> impl Iterator<Item = Captures<'a>> + use<'r, 'a> {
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
    pub fn replaced_iter<'r, 'a>(&'r self, text: &'a [u8]) -> impl Iterator<Item = Captures<'a>> + use<'r, 'a> {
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
    pub fn replace(&self, text: &[u8], f: impl FnOnce(&Captures<'_>) -> PStr) -> Option<PStr> {
        let m = self.captures(text)?;
        let r = f(&m);
        Some([m.before(), &r, m.after()].concat().into())
    }

    /// `s/re/.../g`: replace all matches. `None` if there is no match.
    pub fn replace_all(&self, text: &[u8], mut f: impl FnMut(&Captures<'_>) -> PStr) -> Option<PStr> {
        let mut out = Vec::new();
        let mut pos = 0;
        let mut found = false;
        for m in self.replaced_iter(text) {
            out.extend_from_slice(&text[pos..m.start()]);
            out.extend_from_slice(&f(&m));
            pos = m.end();
            found = true;
        }
        found.then(|| {
            out.extend_from_slice(&text[pos..]);
            out.into()
        })
    }

    /// `split /re/, $text, $limit` (0 for no limit). Trailing empty fields are removed
    /// unless there is a limit. Groups that didn't take part in a match are empty.
    pub fn split(&self, text: &[u8], limit: i64) -> Vec<PStr> {
        self.fields(text, limit).into_iter().map(|field| field.unwrap_or(&[]).into()).collect()
    }

    /// Same as [`Regex::split`], but groups that didn't take part in a match are undefined.
    pub fn split_sv(&self, text: &[u8], limit: i64) -> Vec<Sv> {
        self.fields(text, limit).into_iter().map(Sv::from).collect()
    }

    fn fields<'a>(&self, text: &'a [u8], limit: i64) -> Vec<Option<&'a [u8]>> {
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
            // a match must not be empty at the start of a field. \G is the start of the text
            let input = Input { text, start: pos, pos: 0, till: pos + 1 };
            let Some(m) = self.find(input).filter(|m| m.start() >= pos) else { break };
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
pub fn split_words(text: &[u8]) -> Vec<PStr> {
    text.split(|b| matches!(b, b' ' | 9..=13)).filter(|w| !w.is_empty()).map(PStr::from).collect()
}

/// `split ' ', $text, $limit`: the last field contains the rest of the text.
pub fn split_words_limit(text: &[u8], limit: i64) -> Vec<PStr> {
    let is_space = |b: &u8| matches!(b, b' ' | 9..=13);
    let skip = |s: &[u8]| s.iter().take_while(|&b| is_space(b)).count();
    let mut rest = &text[skip(text)..];
    let mut fields = Vec::new();
    let mut left = limit - 1;
    while left != 0 {
        left -= 1;
        let Some(n) = rest.iter().position(&is_space) else { break };
        fields.push(Some(&rest[..n]));
        rest = &rest[n..];
        rest = &rest[skip(rest)..];
    }
    finish_split(fields, rest, limit).into_iter().map(|field| field.unwrap_or(&[]).into()).collect()
}

/// The length of a look-behind is limited.
fn check_look_behind(root: &Node, src: &[u8]) -> Result<(), PStr> {
    let mut ok = true;
    program::walk(root, &mut |n| {
        if let Node::Look { behind: true, node, .. } = n {
            ok &= program::width(node).1 <= 255;
        }
    });
    if ok { Ok(()) } else { Err(parser::plain_message("Lookbehind longer than 255 not implemented", src)) }
}

impl parser::Parsed {
    fn only_caret(&self) -> bool {
        matches!(self.node, Node::Assert(Assert::Start | Assert::LineStart)) && !self.uses_a
    }
}

impl std::fmt::Debug for Regex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_pstr())
    }
}

/// A fixed regular expression, compiled when first used: `rx!(r"^\d+$")`, or with
/// flags `rx!(r"^canon"; "i")`.
#[macro_export]
macro_rules! rx {
    ($re:literal) => { $crate::rx!($re; "") };
    ($re:literal; $flags:literal) => {{
        static RE: ::std::sync::OnceLock<$crate::perl::Regex> = ::std::sync::OnceLock::new();
        RE.get_or_init(|| {
            $crate::perl::Regex::new(::std::convert::AsRef::<[u8]>::as_ref($re), $flags)
                .unwrap_or_else(|e| panic!("{e}"))
        })
    }};
}
