// SPDX-License-Identifier: GPL-3.0-or-later
//! The standard input and outputs of the program.

use super::files::{errno, EPIPE};
use super::out::{from_text, with_crlf, BUFFER_SIZE, Buffered};
use crate::sys::system::is_windows;
use crate::value::Str;
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, BufRead, IsTerminal, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};

/// One of the standard outputs.
pub struct Standard {
    /// Nothing can be written if it is closed.
    out: Option<Buffered<File>>,
    flush: Flush,
    /// End lines with "\r\n".
    crlf: bool,
    /// How many bytes have been written.
    count: i64,
    /// The number of the first error.
    error: i32,
}

/// When what has been written is passed on to the system.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Flush {
    Always,
    /// At the end of each line
    Line,
    /// When the buffer is full
    Full,
}

impl Standard {
    pub fn output() -> Standard {
        // (A program that uses this library may print something itself with `println!`, and doesn't know that the
        // buffer must be written before it ends. See `buffer`.)
        Standard::new(file_of(&io::stdout()).ok())
    }

    pub fn error_output() -> Standard {
        Standard::new(file_of(&io::stderr()).ok())
    }

    fn new(file: Option<File>) -> Standard {
        Standard { out: file.map(Buffered::new), flush: Flush::Always, crlf: is_windows(), count: 0, error: 0 }
    }

    /// Use the buffer. It must be written before the program ends.
    pub fn buffer(&mut self) {
        self.flush = if io::stdout().is_terminal() { Flush::Line } else { Flush::Full };
    }

    pub fn set_unbuffered(&mut self) {
        self.flush();
        self.flush = Flush::Always;
    }

    pub fn set_crlf(&mut self, crlf: bool) {
        self.flush();
        self.crlf = crlf;
    }

    /// Returns false if there was an error.
    pub fn write(&mut self, data: &[u8]) -> bool {
        let Some(out) = &mut self.out else { return false };
        let data = if self.crlf { with_crlf(data) } else { data.into() };
        let is_flushed = match self.flush {
            Flush::Always => true,
            Flush::Line => data.contains(&b'\n'),
            Flush::Full => false,
        };
        self.count += data.len() as i64;
        let result = out.write(&data).and_then(|()| if is_flushed { out.flush() } else { Ok(()) });
        self.check(result)
    }

    pub fn flush(&mut self) -> bool {
        let result = self.out.as_mut().map_or(Ok(()), Buffered::flush);
        self.check(result)
    }

    fn check(&mut self, result: io::Result<()>) -> bool {
        if let Err(e) = &result {
            self.error = errno(e);
        }
        result.is_ok()
    }

    /// The position in the file, or the number of bytes that have been written if it isn't one.
    pub fn tell(&mut self) -> i64 {
        let position = |out: &mut Buffered<File>| Some(out.out.stream_position().ok()? as i64 + out.waiting() as i64);
        self.out.as_mut().and_then(position).unwrap_or(self.count)
    }

    pub fn seek(&mut self, to: SeekFrom) -> bool {
        self.flush() && self.out.as_mut().is_some_and(|out| out.out.seek(to).is_ok())
    }

    /// Write everything at the end of the program. Returns the number of the first error.
    pub fn finish(&mut self) -> i32 {
        self.flush();
        self.error
    }
}

/// Another handle for a standard input or output, which isn't closed when it is dropped.
#[cfg(unix)]
fn file_of(stream: &impl std::os::fd::AsFd) -> io::Result<File> {
    stream.as_fd().try_clone_to_owned().map(File::from)
}

/// Another handle for a standard input or output, which isn't closed when it is dropped.
#[cfg(windows)]
fn file_of(stream: &impl std::os::windows::io::AsHandle) -> io::Result<File> {
    stream.as_handle().try_clone_to_owned().map(File::from)
}

/// A standard input or output. (WASI can't make another handle for the same file, so this is the only one. It isn't
/// closed when it is dropped, see `closing` in `wasi.rs`.)
#[cfg(target_os = "wasi")]
fn file_of(stream: &impl std::os::fd::AsRawFd) -> io::Result<File> {
    // SAFETY: the standard streams are open
    Ok(unsafe { std::os::fd::FromRawFd::from_raw_fd(stream.as_raw_fd()) })
}

/// The standard input as a file.
pub fn input_file() -> io::Result<File> {
    file_of(&io::stdin())
}

/// The standard output as a file.
pub fn output_file() -> io::Result<File> {
    file_of(&io::stdout())
}

// ---- standard input -----------------------------------------------------------------------------------------------

/// Lines end with "\r\n" on Windows, which is converted unless this has been set.
static IS_BINARY: AtomicBool = AtomicBool::new(false);

/// Read the bytes of the standard input as they are.
pub fn set_binary_input() {
    IS_BINARY.store(true, Ordering::Relaxed);
}

/// Reads the standard input.
pub struct Input;

impl Read for Input {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // show all lines that aren't complete yet on the terminal
        super::out::flush_lines();
        if buf.is_empty() || !is_windows() || IS_BINARY.load(Ordering::Relaxed) {
            return io::stdin().read(buf);
        }
        let mut input = io::stdin().lock();
        let mut n = input.read(buf)?;
        // (the end of a line must not be in two parts)
        if n > 0 && buf[n - 1] == b'\r' && input.fill_buf()?.first() == Some(&b'\n') {
            input.consume(1);
            buf[n - 1] = b'\n';
        }
        let text = from_text(buf[..n].to_vec());
        n = text.len();
        buf[..n].copy_from_slice(&text);
        Ok(n)
    }
}

/// Read a line from the standard input. It is empty at the end.
pub fn read_line() -> Str {
    let mut line = Vec::new();
    let mut byte = [0];
    while matches!(Input.read(&mut byte), Ok(1)) {
        line.push(byte[0]);
        if byte == *b"\n" {
            break;
        }
    }
    line.into()
}

/// Read everything that is left from the standard input.
pub fn read_all() -> Vec<u8> {
    let mut data = Vec::with_capacity(BUFFER_SIZE);
    // (what could be read before an error is used)
    let _ = Input.read_to_end(&mut data);
    data
}

// ---- programs ----------------------------------------------------------------------------------------------------

/// The output of a program while it runs. The program has ended when this is dropped.
pub struct Output(std::process::Child);

/// Start a program. The command is one text, which can use the features of the shell.
pub fn output_of(command: &[u8]) -> io::Result<Output> {
    super::out::flush_all();
    let command = &command[..command.iter().position(|c| *c == 0).unwrap_or(command.len())];
    #[cfg(unix)]
    let mut shell = {
        use std::os::unix::ffi::OsStrExt;
        let mut shell = std::process::Command::new("/bin/sh");
        shell.arg("-c").arg(std::ffi::OsStr::from_bytes(command));
        shell
    };
    #[cfg(windows)]
    let mut shell = {
        use std::os::windows::process::CommandExt;
        let mut shell = std::process::Command::new("cmd.exe");
        shell.raw_arg("/x/d/c \"").raw_arg(&*String::from_utf8_lossy(command)).raw_arg("\"");
        shell
    };
    // (starting it fails if the system has no other programs)
    #[cfg(target_os = "wasi")]
    let mut shell = std::process::Command::new(&*String::from_utf8_lossy(command));
    shell.stdout(std::process::Stdio::piped()).spawn().map(Output)
}

impl Read for Output {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.stdout.as_mut().map_or(Ok(0), |out| out.read(buf))
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // (the program gets an error if it tries to write more)
        self.0.stdout = None;
        let _ = self.0.wait();
    }
}

thread_local! {
    static STDOUT: RefCell<Standard> = RefCell::new(Standard::output());
    static STDERR: RefCell<Standard> = RefCell::new(Standard::error_output());
}

/// Use the standard output of this thread.
pub fn with_stdout<R>(f: impl FnOnce(&mut Standard) -> R) -> R {
    with(&STDOUT, Standard::output, f)
}

/// Use the standard error of this thread.
pub fn with_stderr<R>(f: impl FnOnce(&mut Standard) -> R) -> R {
    with(&STDERR, Standard::error_output, f)
}

fn with<R>(
    standard: &'static std::thread::LocalKey<RefCell<Standard>>,
    new: fn() -> Standard,
    f: impl FnOnce(&mut Standard) -> R,
) -> R {
    // (objects can still write something when their thread ends)
    let mut f = Some(f);
    let result = standard.try_with(|s| f.take().map(|f| f(&mut s.borrow_mut())));
    match (result, f) {
        (Ok(Some(result)), _) => result,
        (_, Some(f)) => f(&mut new()),
        _ => unreachable!("a function is called once"),
    }
}

/// End the program quietly if nobody reads the output any more.
pub fn end_after_broken_pipe(error: i32) {
    // (A signal does this. On macOS it may arrive later than the error, because there is more than one thread.)
    #[cfg(unix)]
    if error == EPIPE {
        // SAFETY: this ends the program, or does nothing if the signal is ignored
        unsafe { libc::raise(libc::SIGPIPE) };
    }
    #[cfg(not(unix))]
    let _ = error == EPIPE;
}
