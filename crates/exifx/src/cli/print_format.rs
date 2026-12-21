// SPDX-License-Identifier: GPL-3.0-or-later
//! The `-p` option: output in a format given by the user, on the command line or in a file.

use super::bytes::{find, is_word};
use super::state::Command;
use crate::engine::files::{path, Mode};
use crate::engine::insert::{KeyCache, Missing};
use crate::engine::out::{from_text, OutFile};
use crate::engine::ExifTool;
use crate::perl::{wide, PStr};
use std::io::Read;

/// A section of the print format: "#[HEAD]" etc. at the start of a line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    /// Printed once at the start of the output.
    Head,
    /// Printed when it changes.
    Sect,
    /// The body is skipped if a tag in this section doesn't exist.
    If,
    /// Printed for each file.
    Body,
    /// Printed at the end of a section.
    Ends,
    /// Printed once at the end of the output.
    Tail,
}

/// All sections in the order they are processed.
const SECTIONS: [(Section, &str); 6] = [
    (Section::Head, "HEAD"),
    (Section::Sect, "SECT"),
    (Section::If, "IF"),
    (Section::Body, "BODY"),
    (Section::Ends, "ENDS"),
    (Section::Tail, "TAIL"),
];

/// Lines of each section (`%printFmt`).
#[derive(Clone, Default)]
pub struct PrintFormat {
    sections: [Option<Vec<PStr>>; 6],
    /// The format sets tags with the SetTags function.
    pub sets_tags: bool,
}

impl PrintFormat {
    /// Was no format given?
    pub fn is_empty(&self) -> bool {
        !self.sets_tags && self.sections.iter().all(Option::is_none)
    }

    fn lines(&self, section: Section) -> Option<&Vec<PStr>> {
        self.sections[section as usize].as_ref()
    }

    /// Add a line.
    fn add(&mut self, line: &PStr) -> bool {
        let (section, text) = if line.starts_with(b"#") {
            let header = SECTIONS.iter().find_map(|(section, name)| {
                let rest = line.strip_prefix(b"#[")?.strip_prefix(name.as_bytes())?.strip_prefix(b"]")?;
                Some((*section, PStr::from(rest)))
            });
            match header {
                Some(h) => h,
                None => return false, // ignore comments
            }
        } else {
            (Section::Body, line.clone())
        };
        self.sets_tags |= has_word(&text, b"SetTags");
        self.sections[section as usize].get_or_insert_default().push(text);
        true
    }
}

/// `/\bWORD\b/`
fn has_word(s: &[u8], word: &[u8]) -> bool {
    let mut rest = 0;
    while let Some(i) = find(&s[rest..], word).map(|i| i + rest) {
        let end = i + word.len();
        if (i == 0 || !is_word(s[i - 1])) && s.get(end).is_none_or(|&b| !is_word(b)) {
            return true;
        }
        rest = i + 1;
    }
    false
}

/// Names of all tags in a print format or condition: `/\$\{?((?:[-_0-9A-Z]+:)*[-_0-9A-Z?*]+)/ig`
pub fn requested_tags(expr: &[u8]) -> Vec<PStr> {
    let is_name = |b: u8| is_word(b) || b == b'-';
    let mut tags = Vec::new();
    let mut pos = 0;
    while let Some(i) = expr[pos..].iter().position(|&b| b == b'$') {
        let mut start = pos + i + 1;
        if expr.get(start) == Some(&b'{') {
            start += 1;
        }
        let mut end = start;
        loop {
            let n = expr[end..].iter().take_while(|&&b| is_name(b)).count();
            let next = expr.get(end + n + 1).is_some_and(|&b| is_name(b) || b"?*".contains(&b));
            if n == 0 || expr.get(end + n) != Some(&b':') || !next {
                break;
            }
            end += n + 1;
        }
        end += expr[end..].iter().take_while(|&&b| is_name(b) || b"?*".contains(&b)).count();
        if end > start {
            tags.push(expr[start..end].into());
        }
        pos = end;
    }
    tags
}

impl Command {
    /// Load the format for the -p option. The argument is the name of a file, or the format
    /// itself.
    ///
    /// @perl main::LoadPrintFormat, main::AddPrintFormat
    pub fn load_print_format(&mut self, et: &mut ExifTool, arg: Option<PStr>, no_newline: bool) {
        let Some(arg) = arg else {
            self.error("Must specify file or expression for -p option\n");
            return;
        };
        if !arg.contains(&b'\n') && path(&arg).is_file() {
            if let Ok(mut f) = et.open(&arg, Mode::Read) {
                let mut data = Vec::new();
                let _ = f.read_to_end(&mut data);
                let data = from_text(data);
                for line in data.split_inclusive(|&b| b == b'\n') {
                    self.add_print_format(&line.into());
                }
                return;
            }
        }
        let line = if no_newline { arg } else { [&arg[..], b"\n"].concat().into() };
        self.add_print_format(&line);
    }

    fn add_print_format(&mut self, line: &PStr) {
        if self.print_format.add(line) {
            self.request_tags.extend(requested_tags(line));
        }
    }

    /// Print the information of a file in this format. Returns the number of lines.
    pub fn print_with_format(
        &mut self,
        et: &mut ExifTool,
        out: &OutFile,
        name: Option<&PStr>,
        tags: &[PStr],
    ) -> usize {
        self.trailer = PStr::EMPTY;
        let mut line_count = 0;
        // repeat for each embedded document if necessary (only if -ee is used)
        let last_doc = if et.options.extract_embedded.truthy() { et.doc_count } else { 0 };
        // (cache tag keys if there are sub-documents)
        let mut cache = KeyCache::default();
        let mut doc: Vec<i64> = vec![0];
        while doc[0] <= last_doc {
            let doc_num = join_doc(&doc);
            let is_main = doc_num == "0";
            let mut skip_body = false;
            for (section, _) in SECTIONS {
                let Some(lines) = self.print_format.lines(section).cloned() else { continue };
                if section == Section::Head {
                    if let Some(name) = name {
                        if !self.text_out.wrote_head.insert(name.clone()) {
                            continue;
                        }
                    }
                }
                if section == Section::Body && skip_body {
                    continue;
                }
                // only repeat SECT/IF/BODY/ENDS for documents
                if !is_main && matches!(section, Section::Head | Section::Tail) {
                    continue;
                }
                let group = match (last_doc != 0, is_main) {
                    (false, _) => None,
                    (true, true) => Some("Main".to_string()),
                    (true, false) => Some(format!("Doc{doc_num}")),
                };
                // silence warnings for "IF" and for sub-documents after the first
                let silent = section == Section::If
                    || ((doc[0] > 1 || doc.len() > 1) && !et.options.ignore_minor_errors.truthy());
                let mut text: Vec<PStr> = Vec::new();
                for line in &lines {
                    let missing = if silent { Missing::Silent } else { Missing::Warn };
                    let cache = (last_doc != 0).then_some(&mut cache);
                    let result = et.insert_tag_values(line, Some(tags), missing, group.as_deref(), cache);
                    match result {
                        None => skip_body |= section == Section::If,
                        Some(_) if section == Section::If => {}
                        Some(s) => {
                            text.push(s);
                            line_count += 1;
                        }
                    }
                }
                self.print_section(section, &text, out);
            }
            next_document(et, &mut doc);
        }
        if name.is_none() {
            // print the header only once per output file
            self.print_format.sections[Section::Head as usize] = None;
        }
        line_count
    }

    fn print_section(&mut self, section: Section, lines: &[PStr], out: &OutFile) {
        let text = wide::concat(lines);
        match section {
            Section::Sect => {
                // (an empty header counts as none)
                let is_true = |s: &[u8]| !s.is_empty() && s != b"0";
                if self.section.as_ref().is_some_and(|s| is_true(s) && *s != text) {
                    out.write(&self.section_trailer);
                    self.section = None;
                }
                self.section_trailer = PStr::EMPTY;
                if !self.section.as_ref().is_some_and(|s| is_true(s)) {
                    out.write(&text);
                    self.section = Some(text);
                }
            }
            Section::Ends => {
                if self.section.is_some() {
                    self.section_trailer = wide::concat(&[self.section_trailer.clone(), text]);
                }
            }
            Section::Tail => self.trailer = wide::concat(&[self.trailer.clone(), text]),
            // (here each line is printed on its own)
            _ => lines.iter().for_each(|line| _ = out.write(line)),
        }
    }
}

/// `join '-', @doc`
fn join_doc(doc: &[i64]) -> String {
    doc.iter().map(i64::to_string).collect::<Vec<_>>().join("-")
}

/// Go to the next document or sub-document that has tags.
fn next_document(et: &ExifTool, doc: &mut Vec<i64>) {
    doc.push(1);
    while doc.len() > 1 {
        if et.has_doc.contains(join_doc(doc).as_bytes()) {
            break;
        }
        doc.pop();
        if let Some(n) = doc.last_mut() {
            *n += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_names() {
        let t = |s: &str| requested_tags(s.as_bytes()).iter().map(|t| t.to_text().into_owned()).collect::<Vec<_>>();
        assert_eq!(t("$make ${IFD0:Model#} $$ $1 $:x"), ["make", "IFD0:Model", "1"]);
        assert_eq!(t("${exif:*date;s/a/$b/}"), ["exif:*date", "b"]);
        assert_eq!(t("$a:$b: $c:?"), ["a", "b", "c:?"]);
        assert_eq!(t("nothing"), [""; 0]);
    }

    #[test]
    fn sections() {
        let mut f = PrintFormat::default();
        for line in ["#[HEAD]a\n", "# comment\n", "b\n", "#[BODY]#c\n", "#[FOO]x\n"] {
            f.add(&line.into());
        }
        assert_eq!(f.lines(Section::Head).unwrap(), &["a\n"]);
        assert_eq!(f.lines(Section::Body).unwrap(), &["b\n", "#c\n"]);
        assert!(f.lines(Section::Tail).is_none() && !f.sets_tags && !f.is_empty());
        f.add(&"${make;SetTags('Title' => $_)}".into());
        assert!(f.sets_tags);
    }
}
