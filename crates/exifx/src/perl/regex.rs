// SPDX-License-Identifier: GPL-3.0-or-later
//! Perl regular expressions on byte strings.
//!
//! Use [`rx!`](crate::rx) for a fixed expression, which is compiled once:
//!
//! ```ignore
//! use exifx::rx;
//! let m = rx!(r"^(\w+)=(\d+)").captures(b"size=12").unwrap();
//! assert_eq!(m.get(1), Some(&b"size"[..]));
//! assert_eq!(&m[2], b"12");
//! assert!(rx!(r"^canon"; "i").is_match(b"Canon EOS"));
//! ```

use super::pstr::PStr;
use std::ops::Range;
use std::sync::Arc;

/// A compiled regular expression.
pub struct Regex {
    src: PStr,
}

/// The result of a match: positions of the groups (`$1`, `$2`...).
#[derive(Clone, Debug)]
pub struct Captures<'a> {
    text: &'a [u8],
    spans: Vec<Option<Range<usize>>>,
}

impl<'a> Captures<'a> {
    /// `$1` etc., or `None` if the group didn't take part in the match. Group 0 is the
    /// whole match (`$&`).
    pub fn get(&self, i: usize) -> Option<&'a [u8]> {
        self.span(i).and_then(|r| self.text.get(r))
    }

    /// Position of a group in the text.
    pub fn span(&self, i: usize) -> Option<Range<usize>> {
        self.spans.get(i).cloned().flatten()
    }

    /// A group as a string (empty if it didn't take part in the match).
    pub fn pstr(&self, i: usize) -> PStr {
        self.get(i).unwrap_or(&[]).into()
    }

    /// A group as text (empty if it didn't take part in the match).
    pub fn text(&self, i: usize) -> std::borrow::Cow<'a, str> {
        String::from_utf8_lossy(self.get(i).unwrap_or(&[]))
    }

    /// Integer value of a group (0 if it isn't a number).
    pub fn int(&self, i: usize) -> i64 {
        super::Sv::from(self.get(i).unwrap_or(&[])).to_int()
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
        self.spans.len()
    }

    pub fn is_empty(&self) -> bool {
        false
    }
}

/// `$1` etc. (empty if the group didn't take part in the match).
impl std::ops::Index<usize> for Captures<'_> {
    type Output = [u8];
    fn index(&self, i: usize) -> &[u8] {
        self.get(i).unwrap_or(&[])
    }
}

impl Regex {
    /// Compile an expression. `flags` may contain i, m, s, x (and g, which is ignored).
    /// The error is worded as in Perl.
    pub fn new(src: &[u8], flags: &str) -> Result<Regex, PStr> {
        let _ = flags;
        Ok(Regex { src: src.into() }) // TODO(port)
    }

    /// Same as [`Regex::new`], keeping compiled expressions for later calls.
    pub fn cached(src: &[u8], flags: &str) -> Result<Arc<Regex>, PStr> {
        Regex::new(src, flags).map(Arc::new) // TODO(port)
    }

    /// `(?^i:source)`: how Perl prints a compiled expression.
    pub fn to_pstr(&self) -> PStr {
        self.src.clone() // TODO(port)
    }

    /// `$text =~ /re/`
    pub fn is_match(&self, text: &[u8]) -> bool {
        self.captures(text).is_some()
    }

    /// First match, with its groups.
    pub fn captures<'a>(&self, text: &'a [u8]) -> Option<Captures<'a>> {
        self.captures_at(text, 0)
    }

    /// First match at or after a position. The text before it is visible to `^`, `\b`
    /// and look-behind; `\G` is the position itself.
    pub fn captures_at<'a>(&self, text: &'a [u8], pos: usize) -> Option<Captures<'a>> {
        let _ = (text, pos);
        None // TODO(port)
    }

    /// All matches (`/re/g`).
    pub fn captures_iter<'r, 'a>(&'r self, text: &'a [u8]) -> impl Iterator<Item = Captures<'a>> + use<'r, 'a> {
        let mut pos = 0;
        let mut last_end = None;
        std::iter::from_fn(move || {
            while pos <= text.len() {
                let m = self.captures_at(text, pos)?;
                // (an empty match isn't allowed at the end of the previous match)
                if m.start() == m.end() && last_end == Some(m.end()) {
                    pos = m.end() + 1;
                    continue;
                }
                pos = m.end();
                last_end = Some(pos);
                return Some(m);
            }
            None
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
        let mut last = 0;
        let mut found = false;
        for m in self.captures_iter(text) {
            found = true;
            out.extend_from_slice(&text[last..m.start()]);
            out.extend_from_slice(&f(&m));
            last = m.end();
        }
        found.then(|| {
            out.extend_from_slice(&text[last..]);
            out.into()
        })
    }

    /// `split /re/, $text, $limit` (0 for no limit). Trailing empty fields are removed
    /// unless there is a limit.
    pub fn split(&self, text: &[u8], limit: i64) -> Vec<PStr> {
        let _ = limit;
        vec![text.into()] // TODO(port)
    }
}

/// `split ' ', $text`: words separated by white space.
pub fn split_words(text: &[u8]) -> Vec<PStr> {
    text.split(|b| matches!(b, b' ' | 9..=13)).filter(|w| !w.is_empty()).map(PStr::from).collect()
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
