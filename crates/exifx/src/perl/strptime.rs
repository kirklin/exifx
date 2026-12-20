// SPDX-License-Identifier: GPL-3.0-or-later
//! `Time::Piece->strptime()`, which reads a date in a given format.
//!
//! ExifTool uses it for new values if the `DateFormat` option is set. The function in this
//! module isn't that of the C library but a copy of an old one from FreeBSD, with some
//! peculiarities: it stops without an error where the text ends, and after a number that is
//! followed by a space, it ignores the format up to its next space.

use super::time::{self, Tm};
use super::{warn, PStr};
use std::ops::RangeInclusive;

/// Names of days and months in the language of the user.
struct Names {
    /// Full and abbreviated names, starting with Sunday.
    days: [Vec<PStr>; 2],
    /// Full and abbreviated names.
    months: [Vec<PStr>; 2],
    am: PStr,
    pm: PStr,
}

impl Names {
    /// This is what `Time::Piece->use_locale()` does.
    fn new() -> Names {
        // (1 January 2012 was a Sunday)
        let format = |f: &[u8], hour: i64, day: i64, month: i64| time::strftime(f, &[0, 0, hour, day, month, 112]);
        let days = [b"%A", b"%a"].map(|f| (1..=7).map(|day| format(f, 3, day, 0)).collect());
        let months = [b"%B", b"%b"].map(|f| (0..12).map(|month| format(f, 3, 1, month)).collect());
        let (mut am, mut pm) = (format(b"%p", 3, 1, 0), format(b"%p", 18, 1, 0));
        if am.is_empty() || pm.is_empty() || am == pm {
            (am, pm) = (PStr::EMPTY, PStr::EMPTY);
        }
        Names { days, months, am, pm }
    }

    /// Replace the formats that depend on whether the language has names for a.m. and p.m.
    fn expand(&self, format: &[u8]) -> Vec<u8> {
        let time: &[u8] = if self.am.is_empty() { b"%H:%M:%S" } else { b"%I:%M:%S %p" };
        let mut out = Vec::new();
        let mut rest = format;
        while let Some((&c, after)) = rest.split_first() {
            let len = match (c, after.first()) {
                (b'%', Some(b'c')) => {
                    out.extend_from_slice(b"%a %d %b %Y ");
                    out.extend_from_slice(time);
                    2
                }
                (b'%', Some(b'r' | b'X')) => {
                    out.extend_from_slice(time);
                    2
                }
                (b'%', Some(&b)) if b == b'%' || b.is_ascii_alphabetic() => {
                    out.extend_from_slice(&[c, b]);
                    2
                }
                _ => {
                    out.push(c);
                    1
                }
            };
            rest = &rest[len..];
        }
        out
    }
}

/// Read a date. The result is normalized (31 April is 1 May), and has the default values
/// 1970-01-01 00:00:00 for what isn't in the format.
pub fn strptime(text: &[u8], format: &[u8]) -> Result<Tm, PStr> {
    // (a string ends at the first null in C)
    let until_null = |s: &[u8]| s.iter().position(|&b| b == 0).unwrap_or(s.len());
    let names = Names::new();
    let format = names.expand(format);
    let start = Tm { mday: 1, year: 70, wday: 4, ..Tm::default() };
    let mut reader = Reader { text: &text[..until_null(text)], tm: start, names: &names, is_gmt: false };
    reader.read(&format[..until_null(&format)]).ok_or("Error parsing time")?;
    if !reader.text.is_empty() {
        warn([b"Garbage at end of string in strptime: ", reader.text, b"\n"].concat());
        warn("Perhaps a format flag did not match the actual input?\n");
    }
    let mut tm = reader.tm;
    if tm.mday <= 0 && tm.mon <= 0 {
        // a day of the year
        (tm.mon, tm.mday) = (0, tm.yday + 1);
    }
    tm = tm.normalize();
    // (it is an error if the seconds are 60)
    time::timegm([tm.sec, tm.min, tm.hour, tm.mday, tm.mon, tm.year + 1900])?;
    Ok(tm)
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

struct Reader<'a> {
    /// The part that isn't read yet.
    text: &'a [u8],
    tm: Tm,
    names: &'a Names,
    /// The time zone was in the text.
    is_gmt: bool,
}

impl Reader<'_> {
    /// Read what is in the format, or as much of it as is in the text. `None` if the text doesn't
    /// match.
    fn read(&mut self, mut format: &[u8]) -> Option<()> {
        while let Some((&c, rest)) = format.split_first() {
            if self.text.is_empty() {
                break;
            }
            format = rest;
            if c != b'%' {
                if is_space(c) {
                    self.skip_space();
                } else {
                    self.literal(c)?;
                }
                continue;
            }
            // %E and %O before a format have no effect
            let mut code = 0;
            let mut modifiers = 0;
            while let Some((&c, rest)) = format.split_first() {
                (code, format) = (c, rest);
                if !matches!(c, b'E' | b'O') || modifiers == 1 {
                    break;
                }
                modifiers += 1;
            }
            let was_number = self.item(code)?;
            if was_number && self.text.first().is_some_and(|&b| is_space(b)) {
                let skipped = format.iter().take_while(|&&b| !is_space(b)).count();
                format = &format[skipped..];
            }
        }
        Some(())
    }

    /// Read what belongs to one format code. True if it was a number.
    fn item(&mut self, code: u8) -> Option<bool> {
        match code {
            0 | b'%' => self.literal(b'%')?,
            b'+' | b'c' => self.read(b"%a %d %b %Y %I:%M:%S %p %Z")?,
            b'D' => self.read(b"%m/%d/%y")?,
            b'F' => self.read(b"%Y-%m-%d")?,
            b'R' => self.read(b"%H:%M")?,
            b'r' => self.read(b"%I:%M:%S %p")?,
            b'T' | b'X' => self.read(b"%H:%M:%S")?,
            b'x' => self.read(b"%a %d %b %Y")?,
            b'n' | b't' => {
                self.text.first().filter(|&&b| is_space(b))?;
                self.skip_space();
            }
            b'C' => self.tm.year = self.number(2, 19..=99)? * 100 - 1900,
            b'j' => (self.tm.yday, self.tm.mday) = (self.number(3, 1..=366)? - 1, 0),
            b'M' | b'S' | b'Y' | b'y' if self.text.first().is_some_and(|&b| is_space(b)) => {}
            b'M' => {
                self.tm.min = self.number(2, 0..=59)?;
                return Some(true);
            }
            b'S' => {
                self.tm.sec = self.number(2, 0..=60)?;
                return Some(true);
            }
            b'H' | b'k' => {
                self.tm.hour = self.number(2, 0..=23)?;
                return Some(true);
            }
            b'I' | b'l' => {
                self.tm.hour = self.number(2, 0..=12)?;
                return Some(true);
            }
            b'U' | b'W' => {
                self.number(2, 0..=53)?;
                return Some(true);
            }
            b'u' | b'w' => {
                self.tm.wday = self.number(1, if code == b'u' { 0..=7 } else { 0..=6 })? % 7;
                return Some(true);
            }
            b'd' | b'e' => {
                self.tm.mday = self.number(2, 0..=31)?;
                return Some(true);
            }
            b'm' => {
                self.tm.mon = self.number(2, 1..=12)? - 1;
                return Some(true);
            }
            b'Y' => {
                self.tm.year = self.number(4, 1900..=9999)? - 1900;
                return Some(true);
            }
            b'y' => {
                let year = self.number(2, 0..=99)?;
                self.tm.year = if year < 69 { year + 100 } else { year };
                return Some(true);
            }
            b'p' | b'P' => self.half_day()?,
            b'A' | b'a' => self.tm.wday = self.name(&self.names.days[usize::from(code == b'a')])?,
            b'B' => self.tm.mon = self.name(&self.names.months[0])?,
            b'b' | b'h' => self.tm.mon = self.name(&self.names.months[1])?,
            b's' => self.seconds()?,
            b'Z' => self.zone_name()?,
            b'z' => self.zone_offset()?,
            _ => {}
        }
        Some(false)
    }

    fn skip_space(&mut self) {
        let n = self.text.iter().take_while(|&&b| is_space(b)).count();
        self.text = &self.text[n..];
    }

    fn literal(&mut self, c: u8) -> Option<()> {
        self.text = self.text.strip_prefix(&[c])?;
        Some(())
    }

    /// Read a number with a limited number of digits.
    fn number(&mut self, digits: usize, range: RangeInclusive<i64>) -> Option<i64> {
        let n = self.text.iter().take(digits).take_while(|b| b.is_ascii_digit()).count();
        let (number, rest) = self.text.split_at(n);
        self.text = rest;
        let value = number.iter().fold(0, |v, b| v * 10 + i64::from(b - b'0'));
        (n > 0 && range.contains(&value)).then_some(value)
    }

    /// Read a.m. or p.m., which must come after the hour.
    fn half_day(&mut self) -> Option<()> {
        let is_pm = self.name(&[self.names.am.clone(), self.names.pm.clone()])? == 1;
        self.tm.hour = match self.tm.hour {
            13.. => return None,
            12 if !is_pm => 0,
            hour if hour != 12 && is_pm => hour + 12,
            hour => hour,
        };
        Some(())
    }

    /// Index of the name at the start of the text.
    fn name(&mut self, names: &[PStr]) -> Option<i64> {
        let matches = |name: &PStr| self.text.get(..name.len()).is_some_and(|t| t.eq_ignore_ascii_case(name));
        let i = names.iter().position(matches)?;
        self.text = &self.text[names[i].len()..];
        i64::try_from(i).ok()
    }

    /// Read a time in seconds since 1970, which replaces everything.
    fn seconds(&mut self) -> Option<()> {
        let text = self.text;
        self.skip_space();
        let sign = usize::from(matches!(self.text.first(), Some(b'+' | b'-')));
        let digits = self.text[sign..].iter().take_while(|b| b.is_ascii_digit()).count();
        let (number, rest) = self.text.split_at(sign + digits);
        let (time, rest) = match digits {
            0 => (0, text),
            _ => (std::str::from_utf8(number).ok()?.parse().ok()?, rest),
        };
        self.text = rest;
        self.tm = if self.is_gmt { time::localtime(time) } else { time::gmtime(time) };
        Some(())
    }

    fn zone_name(&mut self) -> Option<()> {
        let n = self.text.iter().take_while(|b| b.is_ascii_uppercase()).count();
        let (name, rest) = self.text.split_at(n);
        if n > 0 {
            self.is_gmt |= name == b"GMT";
            if !self.is_gmt {
                return None;
            }
            self.text = rest;
        }
        Some(())
    }

    /// Read a time zone like +0100, and convert the time to UTC.
    fn zone_offset(&mut self) -> Option<()> {
        let (sign, rest) = match self.text {
            [b'+', rest @ ..] => (1, rest),
            [b'-', rest @ ..] => (-1, rest),
            _ => return None,
        };
        let digits = rest.get(..4).filter(|d| d.iter().all(u8::is_ascii_digit))?;
        let offset = digits.iter().fold(0, |v, b| v * 10 + i64::from(b - b'0'));
        self.text = &rest[4..];
        self.tm.hour -= sign * (offset / 100);
        self.tm.min -= sign * (offset % 100);
        self.is_gmt = true;
        Some(())
    }
}
