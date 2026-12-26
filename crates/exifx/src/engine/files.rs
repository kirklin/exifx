// SPDX-License-Identifier: GPL-3.0-or-later
//! Access to the file system.
//!
//! File names are byte strings in the encoding of the `CharsetFileName` option. Without
//! this option they are passed to the system as they are, except on Windows, where they
//! are UTF-8.

use super::ExifTool;
use super::binary::Order;
use super::charset::TextOrder;
use super::raf::Raf;
use crate::strcat;
use crate::sys::stat::Stat;
use crate::sys::system::is_windows;
use crate::value::Str;
use crate::warnings::warn;
use std::io;
use std::fs::File;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(target_os = "wasi")]
use std::os::wasi::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// How a file is opened.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Read,
    Write,
    /// Read and write an existing file.
    Update,
    Append,
}

/// `IsPC()`: is this a system where a path may start with a drive or a network name?
pub fn is_pc() -> bool {
    is_windows()
}

/// Path for a file name, which can have any encoding. (On Windows, it is UTF-8 or the character set of the system.) A
/// NUL character at its end is ignored.
pub fn path(name: &[u8]) -> PathBuf {
    let name = name.strip_suffix(b"\0").unwrap_or(name);
    #[cfg(not(windows))]
    {
        PathBuf::from(std::ffi::OsStr::from_bytes(name))
    }
    #[cfg(windows)]
    {
        match std::str::from_utf8(name) {
            Ok(name) => PathBuf::from(name),
            Err(_) => PathBuf::from(system_text(name)),
        }
    }
}

/// Decode text in the character set of the system.
#[cfg(windows)]
fn system_text(text: &[u8]) -> std::ffi::OsString {
    use std::os::windows::ffi::OsStringExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MultiByteToWideChar(charset: u32, flags: u32, text: *const u8, len: i32, out: *mut u16, size: i32) -> i32;
    }
    const CP_ACP: u32 = 0;
    // (there are never more UTF-16 units than bytes)
    let mut out = vec![0; text.len()];
    let size = out.len() as i32;
    // SAFETY: both buffers have the given size
    let len = unsafe { MultiByteToWideChar(CP_ACP, 0, text.as_ptr(), size, out.as_mut_ptr(), size) };
    std::ffi::OsString::from_wide(&out[..len.max(0) as usize])
}

/// Functions of Windows that don't work in the same way in the standard library.
#[cfg(windows)]
mod windows {
    use super::{path, path_bytes, windows_long_path};
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        fn DeleteFileW(file: *const u16) -> i32;
    }

    fn wide(p: &Path) -> Vec<u16> {
        path(&windows_long_path(&path_bytes(p))).as_os_str().encode_wide().chain([0]).collect()
    }

    fn check(result: i32) -> io::Result<()> {
        if result == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
        const MOVEFILE_REPLACE_EXISTING: u32 = 1;
        const MOVEFILE_COPY_ALLOWED: u32 = 2;
        let (from, to) = (wide(from), wide(to));
        // SAFETY: both names end with 0
        check(unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED) })
    }

    pub fn remove(file: &Path) -> io::Result<()> {
        let file = wide(file);
        // SAFETY: the name ends with 0
        check(unsafe { DeleteFileW(file.as_ptr()) })
    }

}

/// Rename a file. An existing file is replaced, unless it is protected on Windows (which the standard library
/// ignores).
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    return windows::rename(from, to);
    #[cfg(not(windows))]
    std::fs::rename(from, to)
}

/// Delete a file, unless it is protected on Windows (which the standard library ignores).
pub fn remove(file: &Path) -> io::Result<()> {
    #[cfg(windows)]
    return windows::remove(file);
    #[cfg(not(windows))]
    std::fs::remove_file(file)
}

/// Warn about a file name with a NUL character, see [`nul_warning`].
pub fn check_name(name: &[u8], op: &str) {
    if let Some(msg) = nul_warning(name, op) {
        warn(msg);
    }
}

/// The warning about a file name with a NUL character, which ends the name for the system. `op` is the
/// name of the test in Perl: "ftis" for `-e`, "ftfile" for `-f`, "ftdir" for `-d`, "ftlink" for `-l`.
/// (There is no warning if it is the last character.)
pub fn nul_warning(name: &[u8], op: &str) -> Option<Str> {
    let i = name.iter().position(|b| *b == 0).filter(|i| i + 1 < name.len())?;
    let end = name[i + 1..].split(|b| *b == 0).next().unwrap_or_default();
    Some(strcat!["Invalid \\0 character in pathname for ", op, ": ", &name[..i], "\\0", end])
}

/// The warning about a file that doesn't exist if its name ends with a line break. (Perl assumes that somebody
/// has forgotten to remove it from a line of text.) `call` is the function of the system: "stat" or "open".
pub fn line_break_warning(name: &[u8], call: &str) -> Option<Str> {
    (name.last() == Some(&b'\n')).then(|| strcat!["Unsuccessful ", call, " on filename containing newline"])
}

/// Name of a temporary directory for a test. The parts are separated by "/" on Windows, too, as in all names
/// that the program uses.
#[cfg(test)]
pub fn temporary(name: &str) -> String {
    let dir = std::env::temp_dir().display().to_string();
    let dir = if is_pc() { dir.replace('\\', "/") } else { dir };
    format!("{}/exifx-{}-{name}", dir.trim_end_matches('/'), std::process::id())
}

/// Name of a path as a byte string.
pub fn path_bytes(p: &Path) -> Str {
    #[cfg(not(windows))]
    {
        Str::from(p.as_os_str().as_bytes())
    }
    #[cfg(windows)]
    {
        Str::from(p.to_string_lossy())
    }
}

/// `Cwd::abs_path($file)`: absolute path of a file without symbolic links. The file itself
/// doesn't have to exist, unless there is a slash after its name.
#[cfg(not(windows))]
pub fn real_path(file: &[u8]) -> Option<Str> {
    let mut full = match file.first() {
        Some(b'/') => Vec::new(),
        _ => path_bytes(&std::env::current_dir().ok()?).into_vec(),
    };
    if full == b"/" {
        full.clear(); // (a slash is added before each name)
    }
    let mut rest = file.to_vec();
    let mut links = 0;
    loop {
        // remove the next part from the path
        let slash = rest.iter().position(|&b| b == b'/');
        let left = slash.map(|i| rest.split_off(i + 1));
        let name = rest.strip_suffix(b"/").unwrap_or(&rest);
        match name {
            b"" | b"." => {}
            b".." => full.truncate(full.iter().rposition(|&b| b == b'/').unwrap_or(0)),
            name => {
                let parent = full.len();
                full.push(b'/');
                full.extend_from_slice(name);
                match std::fs::read_link(path(&full)) {
                    Ok(target) => {
                        links += 1;
                        if links > 32 {
                            return None;
                        }
                        // continue with the path in the link
                        let target = path_bytes(&target);
                        full.truncate(if target.starts_with(b"/") { 0 } else { parent });
                        rest = match left {
                            Some(left) => [&target[..], b"/", &left].concat(),
                            None => target.into_vec(),
                        };
                        continue;
                    }
                    Err(_) => match std::fs::symlink_metadata(path(&full)) {
                        Err(e) if left.is_some() || e.kind() != io::ErrorKind::NotFound => return None,
                        _ => {}
                    },
                }
            }
        }
        match left {
            Some(left) => rest = left,
            None => break,
        }
    }
    if full.is_empty() {
        full.push(b'/');
    }
    Some(full.into())
}

/// `Cwd::abs_path($file)`: absolute path of a file with forward slashes. It must exist. (Links aren't followed on
/// Windows.)
#[cfg(windows)]
pub fn real_path(file: &[u8]) -> Option<Str> {
    let file = if file.is_empty() { b"." } else { file };
    if path(file).exists() { full_path(file) } else { None }
}

/// Absolute path of a file with forward slashes, even if it doesn't exist.
#[cfg(windows)]
fn full_path(file: &[u8]) -> Option<Str> {
    std::path::absolute(path(file)).ok().map(|full| forward_slashes(&path_bytes(&full)))
}

/// Replace all backslashes in a path.
pub fn forward_slashes(name: &[u8]) -> Str {
    swap_slashes(name, b'\\', b'/')
}

fn swap_slashes(name: &[u8], from: u8, to: u8) -> Str {
    name.iter().map(|&b| if b == from { to } else { b }).collect::<Vec<u8>>().into()
}

/// `WindowsLongPath`: absolute path with backslashes. It starts with "\\?\" if it is
/// too long for the usual functions of Windows. (All functions used here accept long paths in any
/// case, so this is only needed for what is printed.)
pub fn windows_long_path(name: &[u8]) -> Str {
    let name = swap_slashes(name, b'/', b'\\');
    if name.starts_with(br"\\?\") {
        return name; // already a device path in the format we want
    }
    // (this follows links if it isn't really Windows)
    let local = if cfg!(windows) { name.clone() } else { forward_slashes(&name) };
    #[cfg(not(windows))]
    let full = real_path(&local);
    #[cfg(windows)]
    let full = full_path(&local);
    long_path(full.map_or(name, |full| swap_slashes(&full, b'/', b'\\')))
}

/// Add the prefix for long paths to an absolute path if it is necessary.
fn long_path(full: Str) -> Str {
    match full.strip_prefix(b"\\") {
        _ if full.len() <= 247 => full,
        Some(network @ [b'\\', ..]) => [br"\\?\UNC", network].concat().into(),
        _ => [br"\\?\", &full[..]].concat().into(),
    }
}

/// Numbers of errors that are the same in the C libraries of all systems.
pub const ENOENT: i32 = 2;
pub const EIO: i32 = 5;
pub const EBADF: i32 = 9;
pub const ENOTDIR: i32 = 20;
pub const EISDIR: i32 = 21;
pub const EINVAL: i32 = 22;
pub const EPIPE: i32 = 32;

/// An error of the C library that isn't one of Windows.
#[derive(Debug)]
struct Errno(i32);

impl std::error::Error for Errno {}

impl std::fmt::Display for Errno {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&strerror(self.0))
    }
}

/// The error with this number.
pub fn error_from(number: i32) -> io::Error {
    #[cfg(target_os = "wasi")]
    let number = crate::sys::wasi::errors::of_system(number);
    if cfg!(windows) { io::Error::other(Errno(number)) } else { io::Error::from_raw_os_error(number) }
}

/// Number of an error (`$! + 0`).
pub fn errno(e: &io::Error) -> i32 {
    match e.raw_os_error() {
        #[cfg(target_os = "wasi")]
        Some(n) => crate::sys::wasi::errors::usual(n),
        #[cfg(not(target_os = "wasi"))]
        Some(n) => if cfg!(windows) { errno_of_windows(n) } else { n },
        None => e.get_ref().and_then(|e| e.downcast_ref()).map_or(EIO, |e: &Errno| e.0),
    }
}

/// The C library has fewer errors than Windows.
#[cfg_attr(target_os = "wasi", expect(dead_code))]
fn errno_of_windows(error: i32) -> i32 {
    match error {
        2 | 3 | 15 | 18 | 53 | 67 | 161 | 206 => 2,                   // ENOENT
        10 => 7,                                                      // E2BIG
        11 | 188..=202 => 8,                                          // ENOEXEC
        6 | 114 | 130 => 9,                                           // EBADF
        128 | 129 => 10,                                              // ECHILD
        89 | 164 | 215 => 11,                                         // EAGAIN
        7..=9 | 1816 => 12,                                           // ENOMEM
        5 | 16 | 19..=36 | 65 | 82 | 83 | 108 | 132 | 158 | 167 => 13, // EACCES
        80 | 183 => 17,                                               // EEXIST
        17 => 18,                                                 // EXDEV
        4 => 24,                                                  // EMFILE
        112 => 28,                                                // ENOSPC
        109 => 32,                                                // EPIPE
        145 => 41,                                                // ENOTEMPTY
        _ => 22,                                                      // EINVAL
    }
}

/// The error of Windows for one of the C library. Most of these are about the network. There is nothing like the others,
/// which get number 1 ("Incorrect function").
fn windows_error(errno: i32) -> i32 {
    match errno {
        100 => 10048,                                             // EADDRINUSE
        101 => 10049,                                             // EADDRNOTAVAIL
        102 => 10047,                                             // EAFNOSUPPORT
        103 => 10037,                                             // EALREADY
        105 => 10103,                                             // ECANCELED
        106 => 10053,                                             // ECONNABORTED
        107 => 10061,                                             // ECONNREFUSED
        108 => 10054,                                             // ECONNRESET
        109 => 10039,                                             // EDESTADDRREQ
        110 => 10065,                                             // EHOSTUNREACH
        112 => 10036,                                             // EINPROGRESS
        113 => 10056,                                             // EISCONN
        114 => 10062,                                             // ELOOP
        115 => 10040,                                             // EMSGSIZE
        116 => 10050,                                             // ENETDOWN
        117 => 10052,                                             // ENETRESET
        118 => 10051,                                             // ENETUNREACH
        119 => 10055,                                             // ENOBUFS
        123 => 10042,                                             // ENOPROTOOPT
        126 => 10057,                                             // ENOTCONN
        128 => 10038,                                             // ENOTSOCK
        130 => 10045,                                             // EOPNOTSUPP
        135 => 10043,                                             // EPROTONOSUPPORT
        136 => 10041,                                             // EPROTOTYPE
        138 => 10060,                                             // ETIMEDOUT
        140 => 10035,                                             // EWOULDBLOCK
        104 | 111 | 120..=122 | 124 | 125 | 127 | 129 | 132..=134 | 137 | 139 => 1,
        n => n,
    }
}

/// The text of an error with this number ("No such file or directory").
pub fn strerror(number: i32) -> String {
    #[cfg(not(windows))]
    use libc::strerror;
    #[cfg(windows)]
    unsafe extern "C" {
        fn strerror(number: std::ffi::c_int) -> *const std::ffi::c_char;
    }
    // (the C library of Perl has no texts for higher numbers, so Perl takes those of Windows)
    if cfg!(windows) && number > 43 {
        let number = windows_error(number);
        let text = io::Error::from_raw_os_error(number).to_string();
        let text = text.strip_suffix(&format!(" (os error {number})")).unwrap_or(&text);
        return if text.starts_with("OS Error") { "Unknown Error" } else { text }.into();
    }
    #[cfg(target_os = "wasi")]
    let number = crate::sys::wasi::errors::of_system(number);
    // SAFETY: strerror returns a valid C string for any number
    let text = unsafe { std::ffi::CStr::from_ptr(strerror(number)) }.to_string_lossy();
    // (Perl gets no text for these from macOS, and shows the number)
    if cfg!(target_os = "macos") && text.starts_with("Unknown error") {
        return number.to_string();
    }
    text.into_owned()
}

/// The text of an error as Perl shows it for `$!`.
pub fn errno_text(e: &io::Error) -> String {
    if e.raw_os_error().is_some() { strerror(errno(e)) } else { e.to_string() }
}

/// `SplitFileName`: directory (without trailing slash) and name.
pub fn split_file_name(file: &Str) -> (Str, Str) {
    let dos = is_windows();
    let without_end = strip_separators(file, dos);
    let (parent, last) = split_name(without_end, dos);
    let name = if last.is_empty() { parent } else { last.into() };
    let (dir, rest) = split_name(file, dos);
    let dir = strip_separators(&dir, dos);
    // (the parent directory, if there is a separator at the end)
    let dir = if rest.is_empty() { strip_separators(&split_name(dir, dos).0, dos).into() } else { dir.into() };
    (dir, name)
}

fn is_separator(c: u8, dos: bool) -> bool {
    c == b'/' || dos && c == b'\\'
}

/// Directory with a separator at the end, and name. With `dos`, the rules of Windows are used.
fn split_name(path: &[u8], dos: bool) -> (Str, &[u8]) {
    let start = path.iter().rposition(|&c| is_separator(c, dos) || dos && c == b':').map_or(0, |i| i + 1);
    let (dir, name) = path.split_at(start);
    let dir = match dir.last() {
        Some(&c) if is_separator(c, dos) => dir.into(),
        _ if dos => strcat![dir, ".\\"],
        _ => "./".into(),
    };
    (dir, name)
}

/// Remove separators at the end unless there is nothing else (or only a drive).
fn strip_separators(path: &[u8], dos: bool) -> &[u8] {
    let end = path.iter().rposition(|&c| !is_separator(c, dos)).map_or(0, |i| i + 1);
    match path.get(end) {
        // keep the first separator
        Some(_) if end == 0 || dos && path[end - 1] == b':' => &path[..=end],
        _ => &path[..end],
    }
}

/// Seconds since 1970.
pub fn unix_time(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs_f64().ceil() as i64),
    }
}

/// The standard input or output as a file.
fn standard_stream(mode: Mode) -> io::Result<File> {
    // (the standard input is also used to update "-")
    if matches!(mode, Mode::Write | Mode::Append) {
        // (what has been written comes first)
        super::out::flush_all();
        super::stdio::output_file()
    } else {
        super::stdio::input_file()
    }
}

/// The standard input as a file, for information about it.
pub(crate) fn standard_input() -> io::Result<File> {
    standard_stream(Mode::Read)
}

/// The standard output as a file, to change its times.
pub(crate) fn standard_output() -> io::Result<File> {
    standard_stream(Mode::Write)
}

/// Does Perl use the standard input or output for this name? A space or colon after the minus
/// is the start of the layers and other parts of a mode in `open`, and the rest is ignored.
pub(crate) fn is_standard_stream(name: &[u8]) -> bool {
    match name {
        [b'-'] => true,
        [b'-', c, ..] => matches!(c, b' ' | b'\t'..=b'\r' | b':'),
        _ => false,
    }
}

/// A file whose dates or attributes are changed. The functions for this accept a name and an open file.
#[derive(Clone)]
pub enum Target<'a> {
    /// The name of the file
    Name(Str),
    /// The file itself, which must be open for writing
    Open(&'a File),
}

impl From<&Str> for Target<'_> {
    fn from(name: &Str) -> Self {
        Target::Name(name.clone())
    }
}
impl From<&str> for Target<'_> {
    fn from(name: &str) -> Self {
        Target::Name(name.into())
    }
}
impl From<&Path> for Target<'_> {
    fn from(name: &Path) -> Self {
        Target::Name(path_bytes(name))
    }
}
impl<'a> From<&'a File> for Target<'a> {
    fn from(file: &'a File) -> Target<'a> {
        Target::Open(file)
    }
}

impl ExifTool {
    /// `EncodeFileName`: path for a file name in the encoding of the
    /// `CharsetFileName` option. (The options for wide characters and long paths of
    /// Windows aren't needed: this always works.)
    pub fn encode_file_name(&mut self, file: &Str) -> PathBuf {
        // (nothing after a null can be part of the name)
        let until_null = |name: &Str| name.split(|&b| b == 0).next().map(Str::from).unwrap_or_default();
        let file = until_null(file);
        if file == "-" || file.is_ascii() {
            return path(&file);
        }
        let charset = self.options.charset_file_name.clone();
        if charset.truthy() {
            // recode as UTF-8 if necessary
            let charset = charset.to_text();
            if !is_windows() {
                let name = self.decode_to(&file, Some(&charset), TextOrder::Current, Some("UTF8"), TextOrder::Current);
                return path(&name);
            }
            // (names are UTF-16 on Windows, where a byte that isn't valid UTF-8 becomes a null)
            let wide = self.decode_to(&file, Some(&charset), TextOrder::Current, Some("UTF16"), Order::Little);
            let name = self.decode_to(&wide, Some("UTF16"), Order::Little, Some("UTF8"), TextOrder::Current);
            return path(&until_null(&name));
        }
        if is_windows() && charset.is_undef() && super::charset::is_utf8(&file, false) < 0 {
            self.warn("FileName encoding must be specified");
        }
        path(&file)
    }

    /// `Open`: open a file. "-" is the standard input or output, see
    /// [`is_standard_stream`].
    pub fn open(&mut self, name: &Str, mode: Mode) -> io::Result<File> {
        self.delete("TRUST_PIPE");
        if is_standard_stream(name) {
            return standard_stream(mode);
        }
        let mut o = File::options();
        match mode {
            Mode::Read => o.read(true),
            Mode::Write => o.write(true).create(true).truncate(true),
            Mode::Update => o.read(true).write(true),
            Mode::Append => o.append(true).create(true),
        };
        o.open(self.encode_file_name(name))
    }

    /// Open a file for reading. This may also be the output of a command ("cmd |") if the
    /// `TRUST_PIPE` member is set.
    pub fn open_raf(&mut self, name: &Str) -> io::Result<Raf> {
        let trusted = self.flag("TRUST_PIPE");
        self.delete("TRUST_PIPE");
        if is_standard_stream(name) {
            return Ok(Raf::stdin());
        }
        match name.strip_suffix(b"|") {
            Some(command) if trusted => Ok(Raf::from_reader(Box::new(super::stdio::output_of(command)?))),
            _ => self.open(name, Mode::Read).map(Raf::from_file),
        }
    }

    /// `Exists`: does a file exist?
    pub fn exists(&mut self, name: &Str, writing: bool) -> bool {
        let p = self.encode_file_name(name);
        let is_device = || {
            cfg!(windows) && File::open(&p).and_then(|f| Stat::of_file(&f)).is_ok_and(|s| s.is_char_device())
        };
        check_name(name, "ftis");
        if writing {
            check_name(name, "ftlink");
            // (named pipes already exist, but we pretend that they don't
            //  so we will be able to write them)
            return (p.exists() || p.is_symlink() || is_device()) && !Stat::of(&p).is_ok_and(|s| s.is_fifo());
        }
        p.exists() || is_device()
    }

    /// `IsDirectory`
    pub fn is_directory(&mut self, name: &Str) -> bool {
        check_name(name, "ftdir");
        self.encode_file_name(name).is_dir()
    }

    /// `CreateDirectory`: create the directory for a file if necessary.
    /// Returns true if a directory was created, or an error message.
    pub fn create_directory(&mut self, file: &Str) -> Result<bool, Str> {
        let mut created = false;
        let end = file.iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1); // (without file name)
        let dir = file.slice(..end);
        if dir.is_empty() || self.is_directory(&dir) {
            return Ok(false);
        }
        // create each directory of the path that doesn't exist
        for (i, _) in dir.iter().enumerate().filter(|&(i, &b)| b == b'/' && i > 0 && dir[i - 1] != b'/') {
            let part = dir.slice(..i);
            // don't try to create a network drive root directory
            let is_network_root = is_pc() && part.starts_with(b"//") && !part[2..].contains(&b'/');
            if self.is_directory(&part) || is_network_root {
                continue;
            }
            if std::fs::create_dir(self.encode_file_name(&part)).is_err() {
                return Err([b"Error creating directory ", &part[..]].concat().into());
            }
            created = true;
        }
        Ok(created)
    }

    /// `GetFileTime`: access, modification and creation times, in seconds
    /// since 1970.
    pub fn get_file_time<'a>(&mut self, file: impl Into<Target<'a>>) -> Option<(f64, f64, f64)> {
        let file = match file.into() {
            Target::Name(name) => name,
            Target::Open(f) => return Stat::of_file(f).ok().map(|s| (s.atime, s.mtime, s.ctime)),
        };
        let stat = match self.open(&file, Mode::Read) {
            Ok(f) => Stat::of_file(&f),
            Err(e) if !self.is_directory(&file) => Err(e),
            Err(_) => Stat::of(&self.encode_file_name(&file)),
        };
        match stat {
            Ok(s) => Some((s.atime, s.mtime, s.ctime)),
            Err(_) => {
                self.warn([b"GetFileTime error for '", &file[..], b"'"].concat());
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn real_paths() {
        let base = std::env::current_dir().unwrap();
        let real = |s: &str| real_path(s.as_bytes()).map(|p| p.to_text().into_owned());
        let inside = |s: &str| Some(format!("{}{s}", base.display()));
        // (results of Cwd::abs_path)
        assert_eq!(real(""), inside(""));
        assert_eq!(real("."), inside(""));
        assert_eq!(real("src//engine/../lib.rs"), inside("/src/lib.rs"));
        assert_eq!(real("src/"), inside("/src"));
        assert_eq!(real("no such file"), inside("/no such file"));
        assert_eq!(real("src/./missing"), inside("/src/missing"));
        assert_eq!(real("missing/"), None);
        assert_eq!(real("missing/a"), None);
        assert_eq!(real("src/lib.rs/a"), None);
        assert_eq!(real("//usr//lib/.."), Some("/usr".into()));
        assert_eq!(real("/.."), Some("/".into()));
    }

    #[test]
    fn long_paths() {
        let long = "x".repeat(250);
        for (full, expected) in [
            (r"C:\a\b.jpg".to_string(), r"C:\a\b.jpg".to_string()),
            (format!(r"C:\{}", &long[..244]), format!(r"C:\{}", &long[..244])),
            (format!(r"C:\{}", &long[..245]), format!(r"\\?\C:\{}", &long[..245])),
            (format!(r"\\server\{long}"), format!(r"\\?\UNC\server\{long}")),
        ] {
            assert_eq!(long_path(full.as_str().into()), expected);
        }
        assert_eq!(windows_long_path(br"\\?\C:/a\b"), r"\\?\C:\a\b");
    }

    #[test]
    fn files_and_directories() {
        let mut et = ExifTool::new();
        let tmp = temporary("files");
        let name = |n: &str| Str::from(format!("{tmp}/{n}"));
        assert_eq!(et.create_directory(&name("a/b/c.txt")), Ok(true));
        assert_eq!(et.create_directory(&name("a/b/c.txt")), Ok(false));
        assert!(et.is_directory(&name("a/b")) && et.exists(&name("a/b"), false));
        assert!(!et.exists(&name("a/b/c.txt"), true));
        let mut f = et.open(&name("a/b/c.txt"), Mode::Write).unwrap();
        io::Write::write_all(&mut f, b"text").unwrap();
        drop(f);
        assert!(et.exists(&name("a/b/c.txt"), true) && !et.is_directory(&name("a/b/c.txt")));
        assert_eq!(et.open_raf(&name("a/b/c.txt")).unwrap().read(10), "text");
        let (_, time, _) = et.get_file_time(&name("a/b/c.txt")).unwrap();
        assert!(time > 1.7e9);
        assert!(et.get_file_time(&name("a/b")).is_some());
        let err = et.create_directory(&name("a/b/c.txt/d/e")).unwrap_err();
        assert_eq!(err[..], [b"Error creating directory ", &name("a/b/c.txt")[..]].concat());
        assert!(et.get_file_time(&name("x")).is_none());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn pipes() {
        let mut et = ExifTool::new();
        assert!(et.open_raf(&"echo hello |".into()).is_err());
        et.set("TRUST_PIPE", 1);
        let raf = et.open_raf(&"echo hello |".into()).unwrap();
        assert_eq!(raf.read(100), "hello\n");
        assert!(!et.flag("TRUST_PIPE"));
        assert!(et.open_raf(&"echo hello |".into()).is_err());
    }

    #[test]
    fn encoded_names() {
        let mut et = ExifTool::new();
        assert_eq!(et.encode_file_name(&"caf\u{e9}".into()), PathBuf::from("caf\u{e9}"));
        et.options.charset_file_name = "Latin".into();
        assert_eq!(et.encode_file_name(&Str::from(&b"caf\xe9"[..])), PathBuf::from("caf\u{e9}"));
    }
}
