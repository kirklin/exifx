// SPDX-License-Identifier: GPL-3.0-or-later
//! Pictures of `format` and `formline`: lines of text with fields such as `@<<<`, `@##.##` and `^*`.

/// A part of a picture (`S_doparseform` in the source of Perl).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// The start of a line
    Line,
    /// Copy this number of characters.
    Literal(usize),
    /// Leave out this number of characters.
    Skip(usize),
    /// Take the next value for a field with this number of characters.
    Fetch(usize),
    /// Find how much of the value fits into the field: up to the end of a line,
    ToNewline,
    /// or up to the last place where the text can be divided.
    ToBreak,
    /// Fill the rest of the field.
    Space,
    /// Fill half of the rest of the field.
    HalfSpace,
    /// Write the part of the value that fits.
    Item,
    /// Show that there is more text (`...`).
    More,
    /// Remove what has been written from the variable.
    Chop,
    /// Write the next line of the value (`^*`),
    OneLine,
    /// or all lines (`@*`).
    AllLines,
    Number(NumberField),
    /// The end of a line. Spaces before it are removed.
    Newline,
    /// Remove the line if its fields are empty (`~`), and repeat it until they are (`~~`).
    Blank(bool),
}

/// `@###.##`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NumberField {
    pub width: usize,
    /// The number of digits after the point, if there is a point
    pub digits: Option<usize>,
    /// The field is filled with zeros (`@0##`).
    pub zeros: bool,
    /// The field is empty for an undefined value (`^###`).
    pub blank: bool,
}

impl NumberField {
    /// Write a number, or `#` characters if there isn't enough space for it.
    pub fn show(&self, value: f64) -> String {
        let digits = self.digits.unwrap_or(0);
        let used = usize::from(value < 0.0) + usize::from(self.digits.is_some()) + digits;
        let limit = 10f64.powi(self.width as i32 - used as i32);
        let half = 0.5 / 10f64.powi(digits as i32);
        if value >= 0.0 && value + half >= limit || value < 0.0 && value - half <= -limit {
            return "#".repeat(self.width);
        }
        let mut text = format!("{value:.digits$}");
        if value.is_nan() {
            text = "nan".into();
        } else if self.digits == Some(0) {
            text.push('.');
        }
        let missing = self.width.saturating_sub(text.len());
        if self.zeros && !value.is_nan() {
            let sign = usize::from(text.starts_with('-'));
            text.insert_str(sign, &"0".repeat(missing));
        } else {
            text.insert_str(0, &" ".repeat(missing));
        }
        text
    }
}

/// Divide a picture into steps.
pub fn parse(picture: &[u8]) -> Result<Vec<Step>, &'static str> {
    if picture.is_empty() {
        return Err("Null picture in formline");
    }
    let end = picture.len();
    let at = |i: usize| picture.get(i).copied().unwrap_or(0);
    let mut steps = vec![Step::Line];
    let (mut pos, mut base, mut spaces) = (0, 0, 0);
    let (mut is_blank, mut repeats, mut has_number) = (false, false, false);
    // (a text field may need spaces after it)
    let mut fill = false;
    while pos <= end {
        let c = at(pos);
        pos += 1;
        match c {
            b'~' => {
                if at(pos) == b'~' {
                    repeats = true;
                    spaces += 1;
                    pos += 1;
                }
                is_blank = true;
                spaces += 1;
            }
            b' ' | b'\t' => spaces += 1,
            b'\n' | 0 if c != 0 || pos > end => {
                // (`pos` is after the end of the line, or after the end of the picture)
                let is_line = c == b'\n';
                let text = pos - 1 - base - spaces;
                if text > 0 {
                    steps.extend(fill.then_some(Step::Space));
                    steps.push(Step::Literal(text));
                }
                fill = false;
                if spaces > 0 {
                    steps.push(Step::Skip(spaces));
                }
                spaces = 0;
                if is_line {
                    steps.push(Step::Newline);
                }
                if is_blank {
                    steps.push(Step::Blank(repeats));
                }
                if !is_line || pos >= end {
                    break;
                }
                steps.push(Step::Line);
                (is_blank, repeats) = (false, false);
                base = pos;
            }
            b'@' | b'^' => {
                let chops = c == b'^';
                steps.extend(std::mem::take(&mut fill).then_some(Step::Space));
                if pos - 1 > base {
                    steps.push(Step::Literal(pos - 1 - base));
                }
                base = pos - 1;
                let count = |from: usize, c: u8| picture[from.min(end)..].iter().take_while(|x| **x == c).count();
                if at(pos) == b'*' {
                    pos += 1;
                    steps.push(Step::Fetch(2));
                    steps.push(if chops { Step::OneLine } else { Step::AllLines });
                    steps.extend(chops.then_some(Step::Chop));
                } else if at(pos) == b'#' || matches!(at(pos), b'.' | b'0') && at(pos + 1) == b'#' {
                    let zeros = at(pos) == b'0';
                    pos += usize::from(zeros);
                    pos += count(pos, b'#');
                    let mut digits = None;
                    if at(pos) == b'.' {
                        pos += 1;
                        let n = count(pos, b'#');
                        digits = Some(n);
                        pos += n;
                    }
                    let width = pos - base;
                    steps.push(Step::Fetch(width));
                    steps.push(Step::Number(NumberField { width, digits, zeros, blank: chops }));
                    has_number |= !chops;
                } else {
                    let side = at(pos);
                    if matches!(side, b'<' | b'>' | b'|') {
                        pos += count(pos, side);
                    }
                    fill = side != b'>';
                    let has_more = picture[pos.min(end)..].starts_with(b"...");
                    pos += if has_more { 3 } else { 0 };
                    steps.push(Step::Fetch(pos - base));
                    steps.push(if chops { Step::ToBreak } else { Step::ToNewline });
                    match side {
                        b'>' => steps.push(Step::Space),
                        b'|' => steps.push(Step::HalfSpace),
                        _ => {}
                    }
                    steps.push(Step::Item);
                    steps.extend(has_more.then_some(Step::More));
                    steps.extend(chops.then_some(Step::Chop));
                }
                base = pos;
                spaces = 0;
            }
            _ => spaces = 0,
        }
    }
    let repeats = steps.contains(&Step::Blank(true));
    if has_number && repeats {
        return Err("Repeated format line will never terminate (~~ and @#)");
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures() {
        use Step::*;
        assert_eq!(parse(b"a @<< b\n").unwrap(), [
            Line, Literal(2), Fetch(3), ToNewline, Item, Space, Literal(2), Newline
        ]);
        assert_eq!(parse(b"^>>~~").unwrap(), [
            Line, Fetch(3), ToBreak, Space, Item, Chop, Skip(2), Blank(true)
        ]);
        assert!(parse(b"").is_err());
        assert!(parse(b"~~ @##\n").is_err());
    }

    #[test]
    fn numbers() {
        let field = |width, digits, zeros| NumberField { width, digits, zeros, blank: false };
        assert_eq!(field(6, Some(2), false).show(3.14159), "  3.14");
        assert_eq!(field(6, Some(2), true).show(-3.14159), "-03.14");
        assert_eq!(field(3, None, false).show(1000.0), "###");
        assert_eq!(field(4, Some(0), false).show(12.0), " 12.");
    }
}
