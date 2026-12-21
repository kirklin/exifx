// SPDX-License-Identifier: GPL-3.0-or-later
//! Access to the file system.
//!
//! File names are byte strings in the encoding of the `CharsetFileName` option. Without
//! this option they are passed to the system as they are, except on Windows, where they
//! are UTF-8.

use super::binary::Order;
use super::charset::TextOrder;
use super::out::OutFile;
use super::raf::Raf;
use super::ExifTool;
use crate::perl::{objects, symtab, warn, PStr};
use crate::pcat;
use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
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
///
/// @perl Image::ExifTool::IsPC
pub fn is_pc() -> bool {
    ["MSWin32", "os2", "dos", "NetWare", "symbian", "cygwin"].iter().any(|name| symtab::os_name() == *name)
}

/// Path for a file name, which can have any encoding. (On Windows, it is UTF-8 or the character set of the system.) A
/// NUL character at its end is ignored.
pub fn path(name: &[u8]) -> PathBuf {
    let name = name.strip_suffix(b"\0").unwrap_or(name);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(name))
    }
    #[cfg(windows)]
    {
        match std::str::from_utf8(name) {
            Ok(name) => PathBuf::from(name),
            Err(_) => PathBuf::from(system_text(name)),
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        PathBuf::from(String::from_utf8_lossy(name).into_owned())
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
    use std::fs::File;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, RawHandle};
    use std::path::Path;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        fn DeleteFileW(file: *const u16) -> i32;
        fn GetFileType(file: RawHandle) -> u32;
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

    /// Is this a device such as "nul", or a pipe?
    pub fn is_type(file: &File, pipe: bool) -> bool {
        const FILE_TYPE_CHAR: u32 = 2;
        const FILE_TYPE_PIPE: u32 = 3;
        // SAFETY: the handle is valid
        let kind = unsafe { GetFileType(file.as_raw_handle()) };
        kind == if pipe { FILE_TYPE_PIPE } else { FILE_TYPE_CHAR }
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

/// `-p $file`: is this a pipe?
pub fn is_pipe(file: &File) -> bool {
    #[cfg(unix)]
    return file.metadata().is_ok_and(|m| std::os::unix::fs::FileTypeExt::is_fifo(&m.file_type()));
    #[cfg(windows)]
    return windows::is_type(file, true);
    #[cfg(not(any(unix, windows)))]
    file.metadata().is_ok_and(|m| !m.is_file())
}

/// Is this a device of Windows such as "nul"? The standard library can't give information about it.
pub fn is_windows_device(file: &File) -> bool {
    #[cfg(windows)]
    return windows::is_type(file, false);
    #[cfg(not(windows))]
    {
        let _ = file;
        false
    }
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
pub fn nul_warning(name: &[u8], op: &str) -> Option<PStr> {
    let i = name.iter().position(|b| *b == 0).filter(|i| i + 1 < name.len())?;
    let end = name[i + 1..].split(|b| *b == 0).next().unwrap_or_default();
    Some(pcat!["Invalid \\0 character in pathname for ", op, ": ", &name[..i], "\\0", end])
}

/// The warning about a file that doesn't exist if its name ends with a line break. (Perl assumes that somebody
/// has forgotten to remove it from a line of text.) `call` is the function of the system: "stat" or "open".
pub fn line_break_warning(name: &[u8], call: &str) -> Option<PStr> {
    (name.last() == Some(&b'\n')).then(|| pcat!["Unsuccessful ", call, " on filename containing newline"])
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
pub fn path_bytes(p: &Path) -> PStr {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        PStr::from(p.as_os_str().as_bytes())
    }
    #[cfg(not(unix))]
    {
        PStr::from(p.to_string_lossy())
    }
}

/// `Cwd::abs_path($file)`: absolute path of a file without symbolic links. The file itself
/// doesn't have to exist, unless there is a slash after its name.
#[cfg(unix)]
pub fn real_path(file: &[u8]) -> Option<PStr> {
    let mut full = match file.first() {
        Some(b'/') => Vec::new(),
        _ => path_bytes(&std::env::current_dir().ok()?).into_vec(),
    };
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

/// `Cwd::abs_path($file)`: absolute path of a file with forward slashes. (Links aren't followed on
/// Windows.)
#[cfg(not(unix))]
pub fn real_path(file: &[u8]) -> Option<PStr> {
    let file = if file.is_empty() { ".".into() } else { path(file) };
    let full = std::path::absolute(file).ok()?;
    Some(forward_slashes(&path_bytes(&full)))
}

/// Replace all backslashes in a path.
pub fn forward_slashes(name: &[u8]) -> PStr {
    swap_slashes(name, b'\\', b'/')
}

fn swap_slashes(name: &[u8], from: u8, to: u8) -> PStr {
    name.iter().map(|&b| if b == from { to } else { b }).collect::<Vec<u8>>().into()
}

/// `$self->WindowsLongPath($path)`: absolute path with backslashes. It starts with "\\?\" if it is
/// too long for the usual functions of Windows. (All functions used here accept long paths in any
/// case, so this is only needed for what is printed.)
///
/// @perl Image::ExifTool::WindowsLongPath
pub fn windows_long_path(name: &[u8]) -> PStr {
    let name = swap_slashes(name, b'/', b'\\');
    if name.starts_with(br"\\?\") {
        return name; // already a device path in the format we want
    }
    // (this follows links if it isn't really Windows)
    let local = if cfg!(windows) { name.clone() } else { forward_slashes(&name) };
    long_path(real_path(&local).map_or(name, |full| swap_slashes(&full, b'/', b'\\')))
}

/// Add the prefix for long paths to an absolute path if it is necessary.
fn long_path(full: PStr) -> PStr {
    match full.strip_prefix(b"\\") {
        _ if full.len() <= 247 => full,
        Some(network @ [b'\\', ..]) => [br"\\?\UNC", network].concat().into(),
        _ => [br"\\?\", &full[..]].concat().into(),
    }
}

/// Number of an error (`$! + 0`).
pub fn errno(e: &io::Error) -> i32 {
    const EIO: i32 = 5;
    e.raw_os_error().map_or(EIO, |n| if cfg!(windows) { errno_of_windows(n) } else { n })
}

/// The C library has fewer errors than Windows.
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
        17 => 18,                                                     // EXDEV
        4 => 24,                                                      // EMFILE
        112 => 28,                                                    // ENOSPC
        109 => 32,                                                    // EPIPE
        145 => 41,                                                    // ENOTEMPTY
        _ => 22,                                                      // EINVAL
    }
}

/// The text of an error with this number ("No such file or directory").
pub fn strerror(number: i32) -> String {
    #[cfg(unix)]
    use libc::strerror;
    #[cfg(windows)]
    unsafe extern "C" {
        fn strerror(number: std::ffi::c_int) -> *const std::ffi::c_char;
    }
    #[cfg(any(unix, windows))]
    {
        // SAFETY: strerror returns a valid C string for any number
        let text = unsafe { std::ffi::CStr::from_ptr(strerror(number)) };
        text.to_string_lossy().into_owned()
    }
    #[cfg(not(any(unix, windows)))]
    format!("Error {number}")
}

/// The text of an error as Perl shows it for `$!`.
pub fn errno_text(e: &io::Error) -> String {
    if e.raw_os_error().is_some() { strerror(errno(e)) } else { e.to_string() }
}

/// `SplitFileName($file)`: directory (without trailing slash) and name.
///
/// @perl Image::ExifTool::SplitFileName
pub fn split_file_name(file: &PStr) -> (PStr, PStr) {
    let dos = symtab::is_windows();
    (dir_name(file, dos).into(), base_name(file, dos).into())
}

/// Is this a path separator? With `dos`, the rules of Windows are used.
fn is_sep(b: u8, dos: bool) -> bool {
    b == b'/' || (dos && b == b'\\')
}

/// `File::Basename::fileparse($path)`: directory with trailing separator, and name.
fn file_parse(path: &[u8], dos: bool) -> (Vec<u8>, &[u8]) {
    let end = path.iter().rposition(|&b| is_sep(b, dos) || (dos && b == b':')).map_or(0, |i| i + 1);
    let mut dir = path[..end].to_vec();
    if dos && !dir.last().is_some_and(|&b| is_sep(b, true)) {
        dir.extend_from_slice(b".\\");
    } else if dir.is_empty() {
        dir.extend_from_slice(b"./");
    }
    (dir, &path[end..])
}

/// Remove trailing separators unless there is nothing else (or only a drive).
fn strip_trailing_sep(path: &[u8], dos: bool) -> &[u8] {
    let n = path.iter().rposition(|&b| !is_sep(b, dos)).map_or(0, |i| i + 1);
    match path.get(n) {
        // keep the first separator
        Some(_) if n == 0 || (dos && path[n - 1] == b':') => &path[..n + 1],
        _ => &path[..n],
    }
}

/// `File::Basename::basename($path)`
fn base_name(path: &[u8], dos: bool) -> Vec<u8> {
    let (dir, name) = file_parse(strip_trailing_sep(path, dos), dos);
    if name.is_empty() { dir } else { name.to_vec() }
}

/// `File::Basename::dirname($path)`
fn dir_name(path: &[u8], dos: bool) -> Vec<u8> {
    let (dir, name) = file_parse(path, dos);
    let dir = strip_trailing_sep(&dir, dos);
    if !name.is_empty() {
        return dir.to_vec();
    }
    let (dir, _) = file_parse(dir, dos);
    strip_trailing_sep(&dir, dos).to_vec()
}

/// Seconds since 1970.
pub fn unix_time(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs_f64().ceil() as i64),
    }
}

/// Access, modification and creation times of a file in seconds since 1970. The last one
/// is the time of the last change of the inode except on Windows.
pub fn file_times(m: &Metadata) -> (f64, f64, f64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (m.atime() as f64, m.mtime() as f64, m.ctime() as f64)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILETIME is in 100 ns intervals since 0:00 UTC Jan 1, 1601
        // (89 leap years between 1601 and 1970)
        let unix = |t: u64| t as f64 * 1e-7 - ((1970 - 1601) * 365 + 89) as f64 * 24.0 * 3600.0;
        (unix(m.last_access_time()), unix(m.last_write_time()), unix(m.creation_time()))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let unix = |t: io::Result<SystemTime>| t.map_or(0.0, |t| unix_time(t) as f64);
        (unix(m.accessed()), unix(m.modified()), unix(m.created()))
    }
}

/// The process for a command line, as Perl starts it. What has been printed so far appears before its output.
#[cfg(windows)]
pub fn shell_command(line: &[u8]) -> Command {
    use std::os::windows::process::CommandExt;
    OutFile::stdout().flush();
    let mut c = Command::new("cmd");
    objects::pass_env(&mut c);
    c.args(["/x", "/d", "/c"]).raw_arg(path(line));
    c
}

/// The process for a command line, as Perl starts it: without a shell if it has no special characters. What has been
/// printed so far appears before its output.
#[cfg(not(windows))]
pub fn shell_command(line: &[u8]) -> Command {
    OutFile::stdout().flush();
    // (all messages can go to the output without a shell, too)
    let trimmed = line.trim_ascii_end();
    let direct = trimmed.strip_suffix(b"2>&1").filter(|l| l.last().is_some_and(u8::is_ascii_whitespace));
    let words = direct.unwrap_or(line.strip_suffix(b"\n").unwrap_or(line));
    let mut words_left = words.split(|b| b.is_ascii_whitespace() || *b == 0x0b).filter(|w| !w.is_empty());
    let mut c = Command::new("/bin/sh");
    objects::pass_env(&mut c);
    if needs_shell(words) {
        #[cfg(unix)]
        std::os::unix::process::CommandExt::arg0(&mut c, "sh");
        c.arg("-c").arg(path(line));
        return c;
    }
    let Some(program) = words_left.next() else {
        // (the new process of Perl has nothing to do)
        c.args(["-c", "exit 255"]);
        return c;
    };
    c = Command::new(path(program));
    objects::pass_env(&mut c);
    c.args(words_left.map(path));
    #[cfg(unix)]
    if direct.is_some() {
        // SAFETY: a new process may call this function
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut c, || {
                libc::dup2(libc::STDOUT_FILENO, libc::STDERR_FILENO);
                Ok(())
            })
        };
    }
    c
}

/// Does a command line have variables, more than one command or anything else for the shell?
#[cfg(not(windows))]
fn needs_shell(line: &[u8]) -> bool {
    let is_command = |name: &[u8]| {
        line.strip_prefix(name).is_some_and(|rest| rest.first().is_some_and(u8::is_ascii_whitespace))
    };
    let word = line.iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'_').count();
    is_command(b".")
        || is_command(b"exec")
        || line.get(word) == Some(&b'=')
        || line.iter().any(|b| b"$&*(){}[]'\";\\|?<>~`\n".contains(b))
}

/// Output of a command. The process is finished when this is dropped.
struct Pipe(Child);

impl Pipe {
    fn open(command: &[u8]) -> io::Result<Pipe> {
        shell_command(command).stdout(Stdio::piped()).spawn().map(Pipe)
    }
}

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.stdout.as_mut().map_or(Ok(0), |out| out.read(buf))
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        // (the command gets an error if it tries to write more)
        drop(self.0.stdout.take());
        let _ = self.0.wait();
    }
}

/// The standard input or output as a file.
fn standard_stream(mode: Mode) -> io::Result<File> {
    #[cfg(windows)]
    use std::os::windows::io::AsHandle;
    #[cfg(not(windows))]
    use std::os::fd::AsFd;
    macro_rules! dup {
        ($s:expr) => {{
            #[cfg(windows)]
            let h = $s.as_handle().try_clone_to_owned()?;
            #[cfg(not(windows))]
            let h = $s.as_fd().try_clone_to_owned()?;
            h.into()
        }};
    }
    Ok(match mode {
        Mode::Read => dup!(io::stdin()),
        Mode::Write | Mode::Append => dup!(io::stdout()),
        Mode::Update => return Err(io::ErrorKind::NotFound.into()),
    })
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
    Name(PStr),
    /// The file itself, which must be open for writing
    Open(&'a File),
}

impl From<&PStr> for Target<'_> {
    fn from(name: &PStr) -> Self {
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
    /// `$self->EncodeFileName($file)`: path for a file name in the encoding of the
    /// `CharsetFileName` option. (The options for wide characters and long paths of
    /// Windows aren't needed: this always works.)
    ///
    /// @perl Image::ExifTool::EncodeFileName
    pub fn encode_file_name(&mut self, file: &PStr) -> PathBuf {
        // (nothing after a null can be part of the name)
        let until_null = |name: &PStr| name.split(|&b| b == 0).next().map(PStr::from).unwrap_or_default();
        let file = until_null(file);
        if file == "-" || file.is_ascii() {
            return path(&file);
        }
        let charset = self.options.charset_file_name.clone();
        if charset.truthy() {
            // recode as UTF-8 if necessary
            let charset = charset.to_text();
            if !symtab::is_windows() {
                let name = self.decode_to(&file, Some(&charset), TextOrder::Current, Some("UTF8"), TextOrder::Current);
                return path(&name);
            }
            // (names are UTF-16 on Windows, where a byte that isn't valid UTF-8 becomes a null)
            let wide = self.decode_to(&file, Some(&charset), TextOrder::Current, Some("UTF16"), Order::Little);
            let name = self.decode_to(&wide, Some("UTF16"), Order::Little, Some("UTF8"), TextOrder::Current);
            return path(&until_null(&name));
        }
        if symtab::is_windows() && charset.is_undef() && super::charset::is_utf8(&file, false) < 0 {
            self.warn("FileName encoding must be specified");
        }
        path(&file)
    }

    /// `$self->Open($file, $mode)`: open a file. "-" is the standard input or output, see
    /// [`is_standard_stream`].
    ///
    /// @perl Image::ExifTool::Open
    pub fn open(&mut self, name: &PStr, mode: Mode) -> io::Result<File> {
        self.delete("TRUST_PIPE");
        if is_standard_stream(name) {
            if matches!(mode, Mode::Write | Mode::Append) {
                OutFile::stdout().flush(); // (what is written to the file comes afterwards)
            }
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
    pub fn open_raf(&mut self, name: &PStr) -> io::Result<Raf> {
        let trusted = self.flag("TRUST_PIPE");
        self.delete("TRUST_PIPE");
        if is_standard_stream(name) {
            return Ok(Raf::stdin());
        }
        match name.strip_suffix(b"|") {
            Some(command) if trusted => Ok(Raf::from_reader(Box::new(Pipe::open(command)?))),
            _ => self.open(name, Mode::Read).map(Raf::from_file),
        }
    }

    /// `$self->Exists($file, $writing)`: does a file exist?
    ///
    /// @perl Image::ExifTool::Exists
    pub fn exists(&mut self, name: &PStr, writing: bool) -> bool {
        let p = self.encode_file_name(name);
        let is_device = || cfg!(windows) && File::open(&p).is_ok_and(|f| is_windows_device(&f));
        check_name(name, "ftis");
        if writing {
            check_name(name, "ftlink");
            // (named pipes already exist, but we pretend that they don't
            //  so we will be able to write them)
            return (p.exists() || p.is_symlink() || is_device()) && !is_fifo(&p);
        }
        p.exists() || is_device()
    }

    /// `$self->IsDirectory($file)`
    ///
    /// @perl Image::ExifTool::IsDirectory
    pub fn is_directory(&mut self, name: &PStr) -> bool {
        check_name(name, "ftdir");
        self.encode_file_name(name).is_dir()
    }

    /// `$self->CreateDirectory($file)`: create the directory for a file if necessary.
    /// Returns true if a directory was created, or an error message.
    ///
    /// @perl Image::ExifTool::CreateDirectory
    pub fn create_directory(&mut self, file: &PStr) -> Result<bool, PStr> {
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

    /// `$self->GetFileTime($file)`: access, modification and creation times, in seconds
    /// since 1970.
    ///
    /// @perl Image::ExifTool::GetFileTime
    pub fn get_file_time<'a>(&mut self, file: impl Into<Target<'a>>) -> Option<(f64, f64, f64)> {
        let file = match file.into() {
            Target::Name(name) => name,
            Target::Open(f) => return f.metadata().ok().map(|m| file_times(&m)),
        };
        let meta = match self.open(&file, Mode::Read) {
            Ok(f) => f.metadata(),
            Err(e) if !self.is_directory(&file) => Err(e),
            Err(_) => std::fs::metadata(self.encode_file_name(&file)),
        };
        match meta {
            Ok(m) => Some(file_times(&m)),
            Err(_) => {
                self.warn([b"GetFileTime error for '", &file[..], b"'"].concat());
                None
            }
        }
    }
}

/// `-p $path`: is this a named pipe?
fn is_fifo(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        std::fs::metadata(p).is_ok_and(|m| m.file_type().is_fifo())
    }
    #[cfg(not(unix))]
    {
        let _ = p;
        false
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
    fn split_names() {
        // path, dirname, basename; then the same for Windows
        for (path, dir, name, dos_dir, dos_name) in [
            ("", ".", "./", ".", ".\\"),
            ("/", "/", "/", "/", "/"),
            ("//", "/", "/", "/", "/"),
            ("a", ".", "a", ".", "a"),
            ("a//", ".", "a", ".", "a"),
            ("/a", "/", "a", "/", "a"),
            ("a//b//", "a", "b", "a", "b"),
            ("./a", ".", "a", ".", "a"),
            ("../", ".", "..", ".", ".."),
            ("a/b/c.d", "a/b", "c.d", "a/b", "c.d"),
            ("C:", ".", "C:", "C:.", "C:.\\"),
            ("C:a", ".", "C:a", "C:.", "a"),
            ("C:\\", ".", "C:\\", "C:\\", "C:\\"),
            ("C:\\a", ".", "C:\\a", "C:\\", "a"),
            ("C:\\a\\b.c", ".", "C:\\a\\b.c", "C:\\a", "b.c"),
            ("C:/a/b", "C:/a", "b", "C:/a", "b"),
            ("\\\\srv\\share\\x", ".", "\\\\srv\\share\\x", "\\\\srv\\share", "x"),
            ("a/b\\", "a", "b\\", "a", "b"),
            ("a\n/b\n", "a\n", "b\n", "a\n", "b\n"),
        ] {
            let split = |dos| (PStr::from(dir_name(path.as_bytes(), dos)), PStr::from(base_name(path.as_bytes(), dos)));
            assert_eq!(split(false), (dir.into(), name.into()), "{path}");
            assert_eq!(split(true), (dos_dir.into(), dos_name.into()), "{path}");
        }
    }

    #[test]
    fn files_and_directories() {
        let mut et = ExifTool::new();
        let tmp = temporary("files");
        let name = |n: &str| PStr::from(format!("{tmp}/{n}"));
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
        assert_eq!(et.encode_file_name(&PStr::from(&b"caf\xe9"[..])), PathBuf::from("caf\u{e9}"));
    }
}
