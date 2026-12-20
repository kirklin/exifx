// SPDX-License-Identifier: GPL-3.0-or-later
//! Files with arguments: `-@ ARGFILE`, and the `-stay_open` feature, which keeps such a file
//! open to run many commands with one process.

use super::args::unescape;
use super::bytes::{is_space, is_word, split_digits, trim_newline};
use super::messages::print_stderr;
use super::signals;
use super::state::{App, StayOpen, StayOpenState};
use crate::engine::out::from_text;
use crate::perl::PStr;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::time::Duration;

/// Options with an argument. (Used only to skip these arguments when looking for the end of
/// a command. "#" stands for a number.)
const OPTIONS_WITH_ARG: &[&str] = &[
    "-tagsfromfile", "-addtagsfromfile", "-alltagsfromfile", "-@", "-api", "-c", "-coordformat", "-config",
    "-csvdelim", "-d", "-dateformat", "-diff", "-echo", "-echo#", "-efile", "-efile#", "-efile!", "-efile#!",
    "-ext", "--ext", "-ext+", "--ext+", "-extension", "--extension", "-extension+", "--extension+", "-fileorder",
    "-fileorder#", "-file#", "-geotag", "-globaltimeshift", "-i", "-ignore", "-if", "-if#", "-listitem", "-o",
    "-out", "-o-", "-out-", "-p", "-printformat", "-p-", "-printformat-", "-password", "-require", "-sep",
    "-separator", "-srcfile", "-stay_open", "-use", "-userparam", "-w", "-w!", "-w+", "-w+!", "-w!+", "-textout",
    "-textout!", "-textout+", "-textout+!", "-textout!+", "-tagout", "-tagout!", "-tagout+", "-tagout+!",
    "-tagout!+", "-wext", "-wm", "-writemode", "-x", "-exclude",
];

/// Options without an argument whose lower case version has one.
const OPTIONS_WITHOUT_ARG: &[&str] = &["-D", "-P", "-X"];

/// Is the next argument a value for this option?
fn has_arg(arg: &[u8]) -> bool {
    let is_in = |list: &[&str], s: &[u8]| list.iter().any(|o| o.as_bytes() == s);
    if is_in(OPTIONS_WITHOUT_ARG, arg) {
        return false;
    }
    let lc = arg.to_ascii_lowercase();
    // handle options with a number: /^(.*?)\d+(!?)$/
    let start = lc.iter().position(u8::is_ascii_digit).filter(|&i| matches!(split_digits(&lc[i..]).1, b"" | b"!"));
    is_in(OPTIONS_WITH_ARG, &lc)
        || start.is_some_and(|i| is_in(OPTIONS_WITH_ARG, &[&lc[..i], b"#", split_digits(&lc[i..]).1].concat()))
}

/// Read all arguments from a file.
pub fn read_args(mut file: File) -> Vec<PStr> {
    let mut data = Vec::new();
    let _ = file.read_to_end(&mut data);
    let data = from_text(data);
    // skip Byte Order Mark at the start of a UTF-8 text file
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data);
    data.split_inclusive(|&b| b == b'\n').filter_map(filter_line).collect()
}

/// The argument in a line of a file, or `None` if the line should be ignored.
///
/// @perl main::FilterArgfileLine
fn filter_line(line: &[u8]) -> Option<PStr> {
    if line.starts_with(b"#") {
        // comment lines begin with '#'
        let text = line.strip_prefix(b"#[CSTR]")?;
        // un-escape common C escape sequences
        return Some(unescape(trim_newline(text), |c| {
            vec![match c {
                b'a' => 0x07,
                b'b' => 0x08,
                b'f' => 0x0c,
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                c => c,
            }]
        }));
    }
    let start = line.iter().position(|&b| !is_space(b))?;
    let arg = trim_newline(&line[start..]);
    if arg.is_empty() {
        return None;
    }
    Some(remove_spaces(arg).unwrap_or_else(|| arg.into()))
}

/// Remove white space before, and a single space after '=', '+=', '-=' or '<='
/// (`s/^(-[-_0-9A-Z:]+#?)\s*([-+<]?=) ?/$1$2/i`).
fn remove_spaces(arg: &[u8]) -> Option<PStr> {
    let is_tag = |b: u8| is_word(b) || b == b'-' || b == b':';
    let mut n = 1 + arg.strip_prefix(b"-")?.iter().take_while(|&&b| is_tag(b)).count();
    if n < 2 {
        return None;
    }
    if arg.get(n) == Some(&b'#') {
        n += 1;
    }
    let rest = &arg[n..];
    let rest = &rest[rest.iter().take_while(|&&b| is_space(b)).count()..];
    let op = match rest {
        [b'=', ..] => 1,
        [b'-' | b'+' | b'<', b'=', ..] => 2,
        _ => return None,
    };
    let val = &rest[op..];
    Some([&arg[..n], &rest[..op], val.strip_prefix(b" ").unwrap_or(val)].concat().into())
}

impl StayOpen {
    /// Start to read from a new file.
    pub fn start(&mut self, name: PStr, file: File) {
        self.is_pipe = name == "-" && is_pipe(&file);
        self.name = name; // remember the name of the file we have open
        self.buf.clear();
        self.file = Some(file);
        self.state = StayOpenState::Reading;
    }
}

/// Is this a pipe or a socket?
fn is_pipe(file: &File) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        file.metadata().is_ok_and(|m| m.file_type().is_fifo() || m.file_type().is_socket())
    }
    #[cfg(not(unix))]
    {
        use std::io::IsTerminal;
        !file.is_terminal() && !file.metadata().is_ok_and(|m| m.is_file())
    }
}

impl App {
    /// Read arguments from the `-stay_open` file. Waits until an -execute, -stay_open or -@
    /// option is available, or until there is an error reading the file.
    ///
    /// @perl main::ReadStayOpen
    pub fn read_stay_open(&mut self) {
        let mut new_args = Vec::new();
        let mut last_option = Vec::new();
        let mut skip_arg = false; // the next one is an argument for the last option
        let mut pending = !self.stay_open.buf.is_empty();
        loop {
            if !pending && !self.read_more() {
                return;
            }
            pending = false;
            let mut pos = 0;
            let mut complete = false;
            let buf = std::mem::take(&mut self.stay_open.buf);
            while let Some(n) = buf[pos..].iter().position(|&b| b == b'\n') {
                let line = &buf[pos..=pos + n];
                pos += n + 1;
                let Some(arg) = filter_line(line) else { continue };
                if skip_arg {
                    skip_arg = false;
                    complete = matches!(&last_option[..], b"-stay_open" | b"-@");
                } else {
                    skip_arg = has_arg(&arg);
                    last_option = arg.to_ascii_lowercase();
                    complete = last_option.strip_prefix(b"-execute").is_some_and(|n| n.iter().all(u8::is_ascii_digit));
                }
                new_args.push(arg);
                if complete {
                    break; // process arguments up to this point
                }
            }
            // keep unprocessed data in the buffer
            self.stay_open.buf = buf[pos..].to_vec();
            if complete {
                // process new arguments after -execute or -stay_open option
                for arg in new_args.into_iter().rev() {
                    self.args.push_front(arg);
                }
                return;
            }
        }
    }

    /// Read more data from the `-stay_open` file. Waits for data if there is none. Returns
    /// false if the file was closed.
    fn read_more(&mut self) -> bool {
        let mut block = vec![0; 65536];
        loop {
            // (this read may wait, which is good, if reading from a pipe)
            let result = match &mut self.stay_open.file {
                Some(f) => signals::interruptible(|| f.read(&mut block)),
                None => return false,
            };
            match result {
                // the end of standard input means that the parent process closed its channel
                Ok(0) if self.stay_open.is_pipe => {
                    self.stay_open.close();
                    return false;
                }
                // (a CONT signal while the program waits for a pipe has the same effect as its end)
                Err(e) if e.kind() == ErrorKind::Interrupted && self.stay_open.is_pipe => {
                    self.stay_open.close();
                    return false;
                }
                // read() didn't wait (when reading from a file), so try again after a short time
                Ok(0) => signals::wait(Duration::from_millis(10)),
                Ok(n) => {
                    self.stay_open.buf.extend_from_slice(&block[..n]);
                    return true;
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => {
                    print_stderr("Error reading from ARGFILE\n");
                    self.stay_open.close();
                    return false;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let f = |s: &str| filter_line(s.as_bytes()).map(|a| a.to_text().into_owned());
        // (results of the Perl function)
        assert_eq!(f("# comment\n"), None);
        assert_eq!(f("  \r\n"), None);
        assert_eq!(f("\n"), None);
        assert_eq!(f("  -a b \r\n").as_deref(), Some("-a b "));
        assert_eq!(f("-Title = x\n").as_deref(), Some("-Title=x"));
        assert_eq!(f("-Title =  x\n").as_deref(), Some("-Title= x"));
        assert_eq!(f("-XMP:Subject# += x").as_deref(), Some("-XMP:Subject#+=x"));
        assert_eq!(f("-Subject-=x").as_deref(), Some("-Subject-=x"));
        assert_eq!(f("-Subject -= x").as_deref(), Some("-Subject-=x"));
        assert_eq!(f("-Title <= x").as_deref(), Some("-Title<=x"));
        assert_eq!(f("-Title < x").as_deref(), Some("-Title < x"));
        assert_eq!(f("Title = x").as_deref(), Some("Title = x"));
        assert_eq!(f("#[CSTR]-Title=a\\tb\\\\\\q\n").as_deref(), Some("-Title=a\tb\\q"));
    }

    #[test]
    fn options() {
        for (opt, yes) in [
            ("-d", true), ("-D", false), ("-IF4", true), ("-efile2!", true), ("-g1", false), ("-ext+", true),
            ("-file1", true), ("-Title", false), ("-p", true), ("-P", false), ("-charset", false), ("-W+!", true),
        ] {
            assert_eq!(has_arg(opt.as_bytes()), yes, "{opt}");
        }
    }
}
