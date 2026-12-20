// SPDX-License-Identifier: GPL-3.0-or-later
//! Warnings, errors, progress messages and the title of the terminal window.

use super::bytes::cat;
use super::files::Outcome;
use super::state::Command;
use crate::engine::files::Mode;
use crate::engine::info::Info;
use crate::engine::out::{to_text, write_stderr, OutFile};
use crate::engine::ExifTool;
use crate::perl::{PStr, Regex, Sv};
use std::cell::RefCell;
use std::io::Write;

/// Write directly to the standard error.
pub fn print_stderr(msg: impl AsRef<[u8]>) {
    write_stderr(msg.as_ref());
}

impl Command {
    /// Print a warning, unless warnings are disabled. Messages that start with "Error" are
    /// always printed.
    ///
    /// @perl main::Warn
    pub fn warn(&self, msg: impl AsRef<[u8]>) {
        let msg = msg.as_ref();
        if self.quiet < 2 || msg.starts_with(b"Error") {
            print_stderr(msg);
        }
    }

    /// Print a warning, and set the exit status to 1.
    ///
    /// @perl main::Error
    pub fn error(&mut self, msg: impl AsRef<[u8]>) {
        self.warn(msg);
        self.status = 1;
    }

    /// @perl main::WarnOnce
    pub fn warn_once(&mut self, msg: impl AsRef<[u8]>) {
        let msg = msg.as_ref();
        if !self.warned.contains(msg) {
            self.warn(msg);
            self.warned.insert(msg.into());
        }
    }

    /// Print a warning about metadata, unless the NoWarning option suppresses it.
    ///
    /// @perl main::Warning
    pub fn warning(&self, et: &ExifTool, msg: impl AsRef<[u8]>) {
        let msg = msg.as_ref();
        if !is_suppressed(et, msg) {
            self.warn(cat!["Warning: ", msg, "\n"]);
        }
    }

    /// Print a verbose message.
    pub fn say(&self, msg: impl AsRef<[u8]>) {
        self.vout.write(msg);
    }

    /// Print the warnings and errors of a file. Returns true if there was an error.
    ///
    /// @perl main::PrintErrors
    pub fn print_errors(&self, et: &ExifTool, info: &Info, file: &PStr) -> bool {
        let value = |tag: &str| info.get(tag.as_bytes()).filter(|v| v.truthy());
        for tag in ["Warning", "Error"] {
            let Some(val) = value(tag) else { continue };
            self.warn(cat![tag, ": ", val.to_pstr(), " - ", file, "\n"]);
            if et.options.duplicates.truthy() {
                let prefix = format!("{tag} ");
                let mut keys: Vec<&PStr> = info.keys().filter(|k| k.starts_with(prefix.as_bytes())).collect();
                keys.sort();
                for key in keys {
                    self.warn(cat![tag, ": ", info[key].to_pstr(), " - ", file, "\n"]);
                }
            }
        }
        value("Error").is_some()
    }

    /// Add the name of a file to one of the files given with `-efile`.
    ///
    /// @perl main::EFile
    pub fn efile(&mut self, et: &mut ExifTool, entry: &PStr, outcome: Outcome) {
        let Some(name) = self.efile[outcome as usize].clone() else { return };
        if entry.is_empty() || *entry == "-" {
            return;
        }
        self.create_directory(et, &name);
        let ok = match et.open(&name, Mode::Append) {
            Ok(mut f) => {
                let ok = f.write_all(&to_text(&cat![entry, "\n"])).is_ok();
                if !ok {
                    self.warn(cat!["Error writing to ", name, "\n"]);
                }
                ok
            }
            Err(_) => {
                self.warn(cat!["Error opening '", name, "' for append\n"]);
                false
            }
        };
        if !ok {
            // don't try again
            for f in &mut self.efile {
                f.take_if(|f| *f == name);
            }
        }
    }

    /// Print a message with the number of the file, if it is time for one.
    ///
    /// @perl main::Progress
    pub fn progress(&mut self, out: &OutFile, msg: impl AsRef<[u8]>) {
        if let Some(text) = &self.progress.text {
            out.write(cat![msg, text, "\n"]);
            if self.progress.max.is_some() {
                self.progress.next = None;
            }
        }
    }

    /// Set the window title for the next file, if it is time for it.
    pub fn progress_title(&mut self, orig: &PStr) {
        let p = &mut self.progress;
        let Some(format) = &p.title else { return };
        if p.next.is_none_or(|next| p.count >= next) {
            let max = p.max.unwrap_or(0);
            let ratio = if max != 0 { format!("{}/{max}", p.count) } else { "0/0".into() };
            let done = if max != 0 { p.count as f64 / max as f64 } else { 0.0 };
            set_window_title(&expand_title(format, orig, &ratio, done));
            if p.max.is_some() {
                p.next = None;
            } else {
                p.next = Some(p.next.unwrap_or(0) + p.incr);
            }
        }
        // (the number of files isn't counted for "-progress:%f")
        if p.max.is_none() {
            p.count += 1;
        }
    }
}

/// Replace the codes in a window title: %b for a bar, %f for the file name, %p for the
/// percentage and %r for the ratio.
fn expand_title(format: &[u8], file: &[u8], ratio: &str, done: f64) -> Vec<u8> {
    let mut width = 20; // length of bar
    let mut out = Vec::new();
    // the first "%<n>b" sets the length of all bars
    let mut format = format.to_vec();
    let sized = format.iter().enumerate().filter(|(_, b)| **b == b'%').find_map(|(i, _)| {
        let (digits, rest) = super::bytes::split_digits(&format[i + 1..]);
        (!digits.is_empty() && rest.first() == Some(&b'b')).then(|| (i, digits.to_vec()))
    });
    if let Some((i, digits)) = sized {
        width = super::bytes::number(&digits).min(10_000) as usize;
        format.drain(i + 1..i + 1 + digits.len());
    }
    let mut rest = &format[..];
    while let Some(i) = rest.iter().position(|&b| b == b'%') {
        out.extend_from_slice(&rest[..i]);
        rest = &rest[i + 1..];
        match rest.first() {
            Some(b'%') => out.push(b'%'),
            Some(b'b') => {
                let bar = ((done * width as f64 + 0.5) as usize).min(width);
                out.extend(std::iter::repeat_n(b'I', bar));
                out.extend(std::iter::repeat_n(b'.', width - bar));
            }
            Some(b'f') => out.extend_from_slice(file),
            Some(b'p') => out.extend_from_slice(format!("{}", (100.0 * done + 0.5) as i64).as_bytes()),
            Some(b'r') => out.extend_from_slice(ratio.as_bytes()),
            _ => {
                out.push(b'%');
                continue;
            }
        }
        rest = &rest[1..];
    }
    out.extend_from_slice(rest);
    out
}

thread_local! {
    /// `$curTitle`: current window title.
    static TITLE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Set the title of the terminal window, or reset it if the title is empty.
///
/// @perl main::SetWindowTitle
pub fn set_window_title(title: &[u8]) {
    TITLE.with_borrow_mut(|cur| {
        if cur != title {
            *cur = title.to_vec();
            show_title(title);
        }
    });
}

#[cfg(not(windows))]
fn show_title(title: &[u8]) {
    // (this works only for terminals like xterm, and if the standard error is the terminal)
    print_stderr(cat![b"\x1b]0;", title, b"\x07"]);
}

#[cfg(windows)]
fn show_title(title: &[u8]) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleTitleW(title: *const u16) -> i32;
    }
    // (ExifTool uses the shell for this, and allows only characters that are safe there)
    let is_safe = |b: &u8| b.is_ascii_alphanumeric() || b"-_ ()[]{}%.+/:;,=?*!@#$~'".contains(b);
    let title: Vec<u16> = title.iter().copied().filter(is_safe).map(u16::from).chain([0]).collect();
    // SAFETY: the title ends with a null
    unsafe { SetConsoleTitleW(title.as_ptr()) };
}

/// Is a warning disabled by the NoWarning option?
pub fn is_suppressed(et: &ExifTool, msg: &[u8]) -> bool {
    match &et.options.no_warning {
        Sv::Undef => false,
        re => Regex::cached(&re.to_pstr(), "").is_ok_and(|re| re.is_match(msg)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title() {
        let t = |f: &str, done| String::from_utf8(expand_title(f.as_bytes(), b"a.jpg", "1/4", done)).unwrap();
        assert_eq!(t("ExifTool %p%%", 0.25), "ExifTool 25%");
        assert_eq!(t("%4b %f %r %x", 0.5), "II.. a.jpg 1/4 %x");
        assert_eq!(t("%b|", 1.0), "IIIIIIIIIIIIIIIIIIII|");
        assert_eq!(t("%2b%b%5b", 0.0), "....%5b");
    }
}
