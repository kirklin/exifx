// SPDX-License-Identifier: GPL-3.0-or-later
//! `Time::Piece->strptime()`, which reads a date in a given format.
//!
//! ExifTool uses it for new values if the `DateFormat` option is set. The function in this
//! module isn't that of the C library but a copy of an old one from FreeBSD, with some
//! peculiarities: it stops without an error where the text ends, and after a number that is
//! followed by a space, it ignores the format up to its next space.

use super::time::{self, Tm};
use super::{warn, Hv, PStr, Sv};
use std::ops::RangeInclusive;

/// Names of days and months.
pub struct Names {
    /// Full and abbreviated names, starting with Sunday.
    days: [Vec<PStr>; 2],
    /// Full and abbreviated names.
    months: [Vec<PStr>; 2],
    am: PStr,
    pm: PStr,
}

impl Names {
    /// The names in the language of the user: this is what `Time::Piece->use_locale()` does.
    pub fn of_user() -> Names {
        // (1 January 2012 was a Sunday)
        let format = |f: &[u8], hour: i64, day: i64, month: i64| time::strftime(f, &[0, 0, hour, day, month, 112]);
        let days = [b"%A", b"%a"].map(|f| (1..=7).map(|day| format(f, 3, day, 0)).collect());
        let months = [b"%B", b"%b"].map(|f| (0..12).map(|month| format(f, 3, 1, month)).collect());
        Names { days, months, am: format(b"%p", 3, 1, 0), pm: format(b"%p", 18, 1, 0) }
    }

    /// From a hash with the keys that Time::Piece uses.
    pub fn from_hash(v: &Sv) -> Option<Names> {
        let h = v.as_hash()?;
        let list = |key: &str| -> Vec<PStr> {
            let Some(Sv::Array(a)) = h.get(key.as_bytes()) else { return Vec::new() };
            a.borrow().iter().map(Sv::to_pstr).collect()
        };
        let text = |key: &str| h.get(key.as_bytes()).map(Sv::to_pstr).unwrap_or_default();
        Some(Names {
            days: [list("weekday"), list("wday")],
            months: [list("month"), list("mon")],
            am: text("AM"),
            pm: text("PM"),
        })
    }

    pub fn to_hash(&self) -> Sv {
        let list = |names: &[PStr]| Sv::list(names.iter().cloned().map(Sv::Str).collect());
        let months = list(&self.months[0]);
        let entries: Hv = [
            ("weekday", list(&self.days[0])),
            ("wday", list(&self.days[1])),
            ("month", months.clone()),
            ("alt_month", months),
            ("mon", list(&self.months[1])),
            ("AM", Sv::Str(self.am.clone())),
            ("PM", Sv::Str(self.pm.clone())),
        ]
        .into_iter()
        .map(|(k, v)| (PStr::from(k), v))
        .collect();
        Sv::hash(entries)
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

/// A date that was read from a text.
pub struct Reading<'a> {
    /// The values, which are normalized: 31 April is 1 May.
    pub tm: Tm,
    /// Was there anything that tells whether this is summer time?
    pub knows_dst: bool,
    /// The rest of the text.
    pub rest: &'a [u8],
}

/// Read a date. The result is normalized (31 April is 1 May), and has the default values
/// 1970-01-01 00:00:00 for what isn't in the format.
pub fn strptime(text: &[u8], format: &[u8]) -> Result<Tm, PStr> {
    let mut names = Names::of_user();
    if names.am.is_empty() || names.pm.is_empty() || names.am == names.pm {
        (names.am, names.pm) = (PStr::EMPTY, PStr::EMPTY);
    }
    let Reading { tm, rest, .. } = read(text, &names.expand(format), &names, false).ok_or("Error parsing time")?;
    if !rest.is_empty() {
        warn([b"Garbage at end of string in strptime: ", rest, b"\n"].concat());
        warn("Perhaps a format flag did not match the actual input?\n");
    }
    // (it is an error if the seconds are 60)
    time::timegm([tm.sec, tm.min, tm.hour, tm.mday, tm.mon, tm.year + 1900])?;
    Ok(tm)
}

/// Read a date. `None` if the text doesn't match the format. `is_gmt` tells how the C function treats names of time
/// zones and times in seconds; it is on at the start for local times.
pub fn read<'a>(text: &'a [u8], format: &[u8], names: &Names, is_gmt: bool) -> Option<Reading<'a>> {
    // (a string ends at the first null in C)
    let until_null = |s: &[u8]| s.iter().position(|&b| b == 0).unwrap_or(s.len());
    let start = Tm { mday: 1, year: 70, wday: 4, ..Tm::default() };
    let mut reader = Reader { text: &text[..until_null(text)], tm: start, names, is_gmt, knows_dst: false };
    reader.read(&format[..until_null(format)])?;
    let mut tm = reader.tm;
    if tm.mday <= 0 && tm.mon <= 0 {
        // a day of the year
        (tm.mon, tm.mday) = (0, tm.yday + 1);
    }
    Some(Reading { tm: tm.normalize(), knows_dst: reader.knows_dst, rest: reader.text })
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

struct Reader<'a, 'n> {
    /// The part that isn't read yet.
    text: &'a [u8],
    tm: Tm,
    names: &'n Names,
    /// The time zone was in the text.
    is_gmt: bool,
    knows_dst: bool,
}

impl Reader<'_, '_> {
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
        self.knows_dst = true;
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
