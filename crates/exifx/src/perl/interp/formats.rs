// SPDX-License-Identifier: GPL-3.0-or-later
//! `formline` and `write`: text in columns, on pages with a header.

use super::handles::{selected, set_selected, short_name};
use super::{Interp, Place, Want, R};
use crate::perl::ast::*;
use crate::perl::eval::PerlSub;
use crate::perl::picture::{self, Step};
use crate::perl::symtab::{self, Glob, PageLayout};
use crate::perl::pstr::is_space;
use crate::perl::{CodeRef, PStr, Sv};
use std::rc::Rc;

/// The variables for the pages of the selected file: `$%`, `$=`, `$-`, `$~` and `$^`
const PAGE_VARIABLES: [&[u8]; 5] = [b"main::%", b"main::=", b"main::-", b"main::~", b"main::^"];

/// `$^A`: what `formline` has written
fn accumulator() -> Rc<Glob> {
    symtab::glob(b"main::^A")
}

fn count_lines(text: &[u8]) -> i64 {
    text.iter().filter(|c| **c == b'\n').count() as i64
}

/// The layout that belongs to the selected file at the moment.
fn current_layout() -> PageLayout {
    let [number, length, left, format, top] = PAGE_VARIABLES.map(|n| symtab::glob(n).get());
    PageLayout {
        number: number.to_int(),
        length: length.to_int(),
        left: left.to_int().max(0),
        format: format.to_pstr(),
        top: top.to_pstr(),
    }
}

/// The layout of the pages of a file.
fn layout(g: &Rc<Glob>) -> PageLayout {
    if Rc::ptr_eq(g, &selected()) {
        return current_layout();
    }
    g.page_layout().unwrap_or_else(|| PageLayout::new(&short_name(g)))
}

fn set_layout(g: &Rc<Glob>, page: PageLayout) {
    if !Rc::ptr_eq(g, &selected()) {
        g.set_page_layout(page);
        return;
    }
    let values = [page.number.into(), page.length.into(), page.left.into(), page.format.into(), page.top.into()];
    for (name, v) in PAGE_VARIABLES.into_iter().zip::<[Sv; 5]>(values) {
        symtab::glob(name).set(v);
    }
}

/// `select(FH)`: the variables for the layout have the values of this file now. Returns the old one.
pub(super) fn select(new: &Rc<Glob>) -> Rc<Glob> {
    let old = selected();
    if !Rc::ptr_eq(&old, new) {
        old.set_page_layout(current_layout());
        let page = new.page_layout().unwrap_or_else(|| PageLayout::new(&short_name(new)));
        set_selected(new.clone());
        set_layout(new, page);
        symtab::glob(b"main::|").set(i64::from(new.io().is_some_and(|h| h.autoflush())));
    }
    old
}

/// `close`: the next page is the first one.
pub(super) fn start_again(g: &Rc<Glob>) {
    if Rc::ptr_eq(g, &selected()) || g.page_layout().is_some() {
        let page = layout(g);
        set_layout(g, PageLayout { number: 0, left: page.length, ..page });
    }
}

/// The text that is written by a picture. The line that isn't complete is kept apart, because it may be removed.
struct Lines {
    done: Vec<u8>,
    line: Vec<u8>,
    is_utf8: bool,
}

impl Lines {
    fn append(&mut self, text: &PStr) {
        if text.is_utf8() == self.is_utf8 {
            self.line.extend_from_slice(text);
            return;
        }
        if !self.is_utf8 {
            for part in [&mut self.done, &mut self.line] {
                *part = PStr::from(&part[..]).upgraded().to_vec();
            }
            self.is_utf8 = true;
        }
        self.line.extend_from_slice(&text.upgraded());
    }

    fn end_line(&mut self) {
        self.done.append(&mut self.line);
    }

    fn finish(mut self) -> PStr {
        self.end_line();
        PStr::from(self.done).with_utf8(self.is_utf8)
    }
}

/// The value for a field.
#[derive(Default)]
struct Item {
    index: usize,
    /// There is no value for the field.
    is_missing: bool,
    text: PStr,
    /// How many characters of it fit into the field, and where it can be divided
    size: usize,
    end: usize,
}

impl Interp<'_> {
    /// `formline($picture, @values)`
    #[inline(never)]
    pub(super) fn formline(&mut self, args: &[Expr]) -> R<Sv> {
        loop {
            let picture = self.string_arg(&args[0], "formline", true)?;
            let mut values = Vec::new();
            self.argument_places(&args[1..], &mut values)?;
            // (the values are evaluated again if the line is repeated)
            if !self.fill_picture(&picture, &args[1..], &values)? {
                return Ok(Sv::Int(1));
            }
        }
    }

    /// The text for a field. An undefined value is empty.
    fn field_text(&mut self, item: &mut Item, args: &[Expr], values: &[(Sv, Option<Place>)]) -> R<()> {
        if item.is_missing {
            item.text = PStr::EMPTY;
            return Ok(());
        }
        let v = self.field_value(item.index, values)?;
        if v.is_undef() {
            self.uninitialized_item(None, args, item.index, "formline")?;
        }
        item.text = self.text(&v)?;
        Ok(())
    }

    /// (a variable may have been changed by a field before)
    fn field_value(&mut self, i: usize, values: &[(Sv, Option<Place>)]) -> R<Sv> {
        match values.get(i) {
            Some((_, Some(p))) => self.load(p),
            Some((v, None)) => Ok(v.clone()),
            None => Ok(Sv::Undef),
        }
    }

    /// Write a picture with these values to `$^A`. Returns true if it must be repeated.
    /// (`pp_formline` in the source of Perl)
    fn fill_picture(&mut self, picture: &PStr, args: &[Expr], values: &[(Sv, Option<Place>)]) -> R<bool> {
        let steps = picture::parse(picture).map_err(|e| self.die(e))?;
        let before = accumulator().get().to_pstr();
        let mut lines = count_lines(&before);
        let mut out = Lines { is_utf8: before.is_utf8(), done: before.to_vec(), line: Vec::new() };
        let breaks = symtab::glob(b"main:::").get().to_pstr();
        let mut at_spaces = breaks.contains(&b' ');
        let mut has_text = false;
        let (mut pos, mut next, mut width) = (0, 0, 0);
        let mut item = Item::default();
        for step in steps {
            match step {
                Step::Line => {
                    out.end_line();
                    lines += 1;
                    has_text = false;
                }
                Step::Literal(n) => {
                    let text = picture.slice(pos..pos + n);
                    pos += n;
                    let text: Vec<u8> = text.iter().map(|&c| if c == b'~' { b' ' } else { c }).collect();
                    out.append(&PStr::from(text).with_utf8(picture.is_utf8()));
                }
                Step::Skip(n) => pos += n,
                Step::Fetch(n) => {
                    pos += n;
                    width = n;
                    item = Item { index: next, is_missing: next >= values.len(), ..Item::default() };
                    next += 1;
                    if item.is_missing {
                        self.warn("Not enough format arguments")?;
                    }
                }
                Step::ToNewline => {
                    self.field_text(&mut item, args, values)?;
                    let (mut end, mut size) = (0, 0);
                    while let Some(&c) = item.text.get(end) {
                        if c == b'\n' {
                            break;
                        }
                        has_text |= !c.is_ascii_control();
                        end += char_len(&item.text, end);
                        size += 1;
                        if size == width {
                            break;
                        }
                    }
                    (item.end, item.size) = (end, size);
                }
                Step::ToBreak => {
                    self.field_text(&mut item, args, values)?;
                    let text = &item.text;
                    let (mut end, mut size) = (0, 0);
                    let mut found = None;
                    while let Some(&c) = text.get(end) {
                        if is_space(c) {
                            if c == b'\n' || at_spaces {
                                found = Some((end, size));
                                if c == b'\n' {
                                    break;
                                }
                            }
                            // (a space after the last character of the field belongs to it)
                            if size == width {
                                break;
                            }
                        } else {
                            if size == width {
                                break;
                            }
                            if breaks.contains(&c) && end + 1 < text.len() {
                                found = Some((end + 1, size + 1));
                            }
                            has_text |= !c.is_ascii_control();
                        }
                        end += char_len(text, end);
                        size += 1;
                    }
                    (item.end, item.size) = match found {
                        Some(f) if end < text.len() => f,
                        _ => (end, size),
                    };
                }
                Step::Space => {
                    out.line.extend(std::iter::repeat_n(b' ', width.saturating_sub(item.size)));
                    width = width.min(item.size);
                }
                Step::HalfSpace => {
                    let n = width.saturating_sub(item.size) / 2;
                    out.line.extend(std::iter::repeat_n(b' ', n));
                    width -= n;
                }
                Step::Item => {
                    let shown = |&c: &u8| if c.is_ascii_control() { b' ' } else { c };
                    let text: Vec<u8> = item.text[..item.end].iter().map(shown).collect();
                    out.append(&PStr::from(text).with_utf8(item.text.is_utf8()));
                }
                Step::More => {
                    let rest = &item.text[item.end..];
                    let is_end = if at_spaces { rest.iter().all(|c| is_space(*c)) } else { rest.is_empty() };
                    if !is_end {
                        out.line.extend(std::iter::repeat_n(b' ', width.saturating_sub(item.size)));
                        width = width.min(item.size);
                        show_more(&mut out.line);
                    }
                }
                Step::Chop => {
                    if !item.is_missing {
                        let mut from = item.end;
                        if at_spaces {
                            from += item.text[from..].iter().take_while(|c| is_space(**c)).count();
                        }
                        let rest = item.text.slice(from..);
                        match values.get(item.index) {
                            Some((_, Some(p))) => self.store(p, Sv::Str(rest))?,
                            _ if from > 0 => return Err(self.die("Modification of a read-only value attempted")),
                            _ => {}
                        }
                    }
                }
                Step::OneLine | Step::AllLines => {
                    self.field_text(&mut item, args, values)?;
                    let is_one = step == Step::OneLine;
                    if is_one {
                        at_spaces = false;
                    }
                    item.end = item.text.len();
                    if item.text.is_empty() {
                        continue;
                    }
                    has_text = true;
                    let mut shown = item.text.len();
                    match item.text.iter().position(|c| *c == b'\n') {
                        Some(i) if is_one => {
                            shown = i;
                            item.end = i + 1;
                        }
                        Some(_) => {
                            let is_whole = item.text.ends_with(b"\n");
                            lines += count_lines(&item.text) - i64::from(is_whole);
                            shown -= usize::from(is_whole);
                        }
                        None => {}
                    }
                    out.append(&item.text.slice(..shown));
                }
                Step::Number(field) => {
                    let v = if item.is_missing { Sv::str("") } else { self.field_value(item.index, values)? };
                    if field.blank && v.is_undef() {
                        out.line.extend(std::iter::repeat_n(b' ', field.width));
                        continue;
                    }
                    has_text = true;
                    if let Some(e) = args.get(item.index).filter(|_| args.len() == values.len()) {
                        self.check_number(&v, e, "formline")?;
                    }
                    let n = self.number(&v)?.to_num();
                    out.line.extend_from_slice(field.show(n).as_bytes());
                }
                Step::Newline => {
                    pos += 1;
                    let end = out.line.iter().rposition(|c| *c != b' ').map_or(0, |i| i + 1);
                    out.line.truncate(end);
                    out.line.push(b'\n');
                }
                Step::Blank(repeats) => {
                    if !has_text {
                        out.line.clear();
                        lines -= 1;
                    } else if repeats {
                        let is_same = out.done.ends_with(&out.line);
                        accumulator().set(out.finish());
                        if lines >= 200 && is_same {
                            return Err(self.die("Runaway format"));
                        }
                        return Ok(true);
                    }
                }
            }
        }
        accumulator().set(out.finish());
        Ok(false)
    }

    /// The format with a name.
    fn format(&self, g: &Rc<Glob>, name: &PStr) -> Option<Rc<Glob>> {
        if *name == short_name(g) && g.format().is_some() {
            return Some(g.clone());
        }
        symtab::find(&self.full_name(name))
    }

    /// Run the code of a format. The file is selected meanwhile, so that it can use `$%` and so on.
    fn run_format(&mut self, g: &Rc<Glob>, code: Rc<PerlSub>) -> R<()> {
        let old = select(g);
        let r = self.call_code(&CodeRef::Perl(code), Vec::new(), Want::Void);
        select(&old);
        r.map(drop)
    }

    /// `write(FH)`
    #[inline(never)]
    pub(super) fn write_format(&mut self, args: &[Expr]) -> R<Sv> {
        let g = self.handle_arg(args.first())?.unwrap_or_else(selected);
        if g.io().is_none() {
            return Ok(Sv::bool(false));
        }
        let mut page = layout(&g);
        let found = self.format(&g, &page.format);
        let Some(code) = found.as_ref().and_then(|f| f.format()) else {
            let name = self.full_name(&page.format);
            let name = name.strip_prefix(b"main::").unwrap_or(&name).to_vec();
            return Err(self.die([b"Undefined format \"", &name[..], b"\" called"].concat()));
        };
        self.run_format(&g, code)?;
        page = layout(&g);
        let lines = count_lines(&accumulator().get().to_pstr());
        let mut has_header = false;
        while page.left < lines {
            let default = pcat_top(&g);
            let mut top = self.format(&g, &page.top).filter(|t| t.format().is_some());
            if top.is_none() && page.top == default {
                top = self.format(&g, &"top".into()).filter(|t| t.format().is_some());
            }
            let Some(code) = top.and_then(|t| t.format()) else {
                page.left = page.length;
                break;
            };
            if has_header {
                // (it still doesn't fit)
                if page.left <= 0 {
                    break;
                }
                let body = accumulator().get().to_pstr();
                let ends = body.iter().enumerate().filter(|(_, c)| **c == b'\n').map(|(i, _)| i + 1);
                if let Some(end) = ends.take(page.left as usize).nth(page.left as usize - 1) {
                    self.write_to(Some(g.clone()), &body.slice(..end), "write")?;
                    accumulator().set(body.slice(end..));
                }
            }
            if page.left >= 0 && page.number > 0 {
                let feed = symtab::glob(b"main::^L").get().to_pstr();
                self.write_to(Some(g.clone()), &feed, "write")?;
            }
            page.left = page.length;
            page.number += 1;
            has_header = true;
            set_layout(&g, page);
            let body = accumulator().get();
            accumulator().set("");
            self.run_format(&g, code)?;
            let header = accumulator().get().to_pstr();
            accumulator().set(body);
            page = layout(&g);
            page.left -= count_lines(&header);
            if page.left < 0 {
                self.warn("page overflow")?;
            }
            self.write_to(Some(g.clone()), &header, "write")?;
        }
        let text = accumulator().get().to_pstr();
        let done = self.write_to(Some(g.clone()), &text, "write")?;
        if done.truthy() {
            page.left -= lines;
            if page.left < 0 {
                self.warn("page overflow")?;
            }
            accumulator().set("");
        }
        set_layout(&g, page);
        Ok(Sv::bool(done.truthy()))
    }
}

/// `STDOUT_TOP`
fn pcat_top(g: &Glob) -> PStr {
    PageLayout::new(&short_name(g)).top
}

/// The number of bytes of a character.
fn char_len(text: &PStr, pos: usize) -> usize {
    match text.get(pos) {
        Some(c) if text.is_utf8() => crate::perl::utf8::char_len(*c).clamp(1, text.len() - pos),
        _ => 1,
    }
}

/// Replace the end of a line by "...".
fn show_more(line: &mut Vec<u8>) {
    let mut start = line.len().saturating_sub(3);
    if line[start..] == *b"   " {
        while start > 0 && is_space(line[start - 1]) {
            start -= 1;
        }
    }
    let end = (start + 3).max(line.len());
    line.resize(end, b' ');
    line[start..start + 3].copy_from_slice(b"...");
}
