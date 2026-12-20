// SPDX-License-Identifier: GPL-3.0-or-later
//! What the program does differently on Windows (`windows_exiftool`, the version of the `exiftool`
//! script for that system). This depends on `$^O`, so it can be tested on other systems with a
//! configuration file that changes this variable.

use crate::engine::files::path_bytes;
use crate::perl::PStr;
use crate::rx;

/// The path of the program.
pub fn program_path() -> PStr {
    let own = if cfg!(windows) { std::env::current_exe().ok() } else { None };
    own.or_else(|| std::env::args_os().next().map(Into::into)).map(|p| path_bytes(&p)).unwrap_or_default()
}

/// Options in the name of the program: many people rename it to "exiftool(-k).exe", so that the
/// window stays open if files are dropped on its icon. They are separated by spaces, and may be
/// quoted.
///
/// @perl main::ARGV (in windows_exiftool)
pub fn args_in_name(program: &[u8]) -> Vec<PStr> {
    let found = rx!(r"\(([^\\/]+)\)(.exe|.pl)?$"; "i").captures(program);
    let Some(text) = found.as_ref().and_then(|m| m.get(1)) else { return Vec::new() };
    let is_space = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
    let mut args = Vec::new();
    let mut arg = Vec::new();
    let mut quote = None;
    let mut rest = text;
    loop {
        let (space, after) = rest.split_at(rest.iter().take_while(|b| is_space(b)).count());
        let (mut word, next) = after.split_at(after.iter().take_while(|b| !is_space(b)).count());
        if word.is_empty() {
            return args;
        }
        rest = next;
        match quote {
            Some(_) => arg.extend_from_slice(space), // include quoted white space
            None => arg.clear(),
        }
        // look for the current (or any) quote, up to the end of this word
        while let Some(i) = word.iter().position(|&b| quote.map_or(matches!(b, b'\'' | b'"'), |q| b == q)) {
            arg.extend_from_slice(&word[..i]);
            quote = if quote.is_some() { None } else { Some(word[i]) };
            word = &word[i + 1..];
        }
        arg.extend_from_slice(word);
        if quote.is_none() {
            args.push(PStr::from(&arg));
        }
    }
}

/// The characters of a title that are shown. (ExifTool uses a command of the shell to set the title, and allows only
/// characters that are safe there.)
///
/// @perl main::SetWindowTitle
#[cfg(any(windows, test))]
pub fn safe_title(title: &[u8]) -> Vec<u8> {
    title.iter().copied().filter(|b| b.is_ascii_alphanumeric() || br"-_ ()[]{}%.+/:;,=?*!@#$~'".contains(b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(safe_title(b"a/b.jpg (5%) [1-2] ~'x'"), b"a/b.jpg (5%) [1-2] ~'x'");
        assert_eq!(safe_title("a & b | c > \"d\" ^e `f` \\ é\n".as_bytes()), b"a  b  c  d e f  ");
    }

    #[test]
    fn options_in_the_name() {
        // (the results of the code in windows_exiftool)
        let cases: &[(&str, &[&str])] = &[
            ("exiftool.exe", &[]),
            ("exiftool(-k).exe", &["-k"]),
            (r"C:\Program Files (x86)\exiftool.exe", &[]),
            (r"C:\Program Files (x86)\ExifTool(-k).EXE", &["-k"]),
            (r"C:\a(-b)\c", &[]),
            ("exiftool(-a -u -g1 -w txt).exe", &["-a", "-u", "-g1", "-w", "txt"]),
            ("exiftool(-d '%Y-%m-%d %H' -k).exe", &["-d", "%Y-%m-%d %H", "-k"]),
            ("exiftool(-p 'a  b'c 'd'\"e f\").exe", &["-p", "a  bc", "de f"]),
            ("exiftool(-k 'open).exe", &["-k"]),
            ("exiftool(-k)(-a).exe", &["-k)(-a"]),
            ("exiftool(-k) (2).exe", &["-k)", "(2"]),
            ("exiftool().exe", &[]),
            ("exiftool( ).exe", &[]),
            ("exiftool(-k)", &["-k"]),
            ("exiftool(-k).bat", &[]),
            ("exiftool(  -a   -k  ).pl", &["-a", "-k"]),
            ("x('' -k).exe", &["", "-k"]),
            ("x(a'b\"c' \"d'e f\").exe", &["ab\"c", "d'e f"]),
            ("a(b(-k)).exe", &["b(-k)"]),
        ];
        for (name, args) in cases {
            assert_eq!(args_in_name(name.as_bytes()), *args, "{name}");
        }
    }
}
