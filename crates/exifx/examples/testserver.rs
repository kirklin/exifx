// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs commands for the conformance tests, each of them in a process of its own.
//!
//! Most tests take less time than starting a program, so `cargo xtask conform` starts this
//! one and sends it the arguments of each test. A copy of this process (made with `fork`)
//! carries out the command. It hasn't used anything of exifx before, so the result is the
//! same as that of a new process.
//!
//! A request on standard input is the number of arguments and then the length and the bytes
//! of each. The answer is the status of the process (as returned by `waitpid`, or -1 if it
//! took too long), and the length and the bytes of standard output and of standard error. All
//! numbers have 4 bytes in the order of the machine.
//!
//! With arguments, this does the work of a Perl module that isn't installed (see
//! `tools/testing/perl/ExifxCodec.pm`): it converts the data on standard input.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return serve();
    }
    use std::io::{Read, Write};
    let mut data = Vec::new();
    let result = std::io::stdin().read_to_end(&mut data).ok().and_then(|_| convert(&args, &data));
    let ok = result.is_some_and(|d| std::io::stdout().write_all(&d).is_ok());
    std::process::exit(i32::from(!ok));
}

/// Call a function of a Perl module: name and parameters.
fn convert(call: &[String], data: &[u8]) -> Option<Vec<u8>> {
    use exifx::perl::brotli::{bro, unbro};
    use exifx::perl::lzma::decode_raw;
    match call {
        [name] if name == "bro" => bro(data),
        [name, limit] if name == "unbro" => unbro(data, limit.parse().ok()?),
        [name] if name == "lzma" => Some(decode_raw(data, usize::MAX)),
        _ => None,
    }
}

#[cfg(unix)]
fn serve() {
    use std::fs::File;
    use std::io::{BufReader, Read, Write};
    use std::os::fd::AsFd;

    fn number(r: &mut impl Read) -> Option<usize> {
        let mut b = [0; 4];
        r.read_exact(&mut b).ok()?;
        Some(u32::from_ne_bytes(b) as usize)
    }
    // (the objects of the standard library must stay unused for the copies)
    let (Ok(input), Ok(output)) = (std::io::stdin().as_fd().try_clone_to_owned(), std::io::stdout().as_fd().try_clone_to_owned())
    else {
        return;
    };
    let (mut input, mut output) = (BufReader::new(File::from(input)), File::from(output));
    while let Some(count) = number(&mut input) {
        let mut args = Vec::new();
        for _ in 0..count {
            let Some(len) = number(&mut input) else { return };
            let mut a = vec![0; len];
            if input.read_exact(&mut a).is_err() {
                return;
            }
            args.push(a);
        }
        let (status, out, err) = child::run(args);
        let mut answer = status.to_ne_bytes().to_vec();
        for v in [out, err] {
            answer.extend((v.len() as u32).to_ne_bytes());
            answer.extend(v);
        }
        if output.write_all(&answer).is_err() {
            return;
        }
    }
}

#[cfg(not(unix))]
fn serve() {}

#[cfg(unix)]
mod child {
    use std::fs::File;
    use std::io::Read;
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::time::{Duration, Instant};

    /// Time limit for a command
    const LIMIT: Duration = Duration::from_secs(60);

    /// Carry out a command in a copy of this process. Returns its status and what it printed.
    pub fn run(args: Vec<Vec<u8>>) -> (i32, Vec<u8>, Vec<u8>) {
        let (Ok(out), Ok(err)) = (std::io::pipe(), std::io::pipe()) else { return (-1, Vec::new(), Vec::new()) };
        let null = File::open("/dev/null").ok();
        // SAFETY: this process has a single thread, so the copy is complete.
        let pid = unsafe { libc::fork() };
        if pid == 0 {
            let fds = [null.as_ref().map(|f| f.as_raw_fd()), Some(out.1.as_raw_fd()), Some(err.1.as_raw_fd())];
            for (to, from) in fds.into_iter().enumerate() {
                if let Some(from) = from {
                    // SAFETY: both are valid file descriptors.
                    unsafe { libc::dup2(from, to as i32) };
                }
            }
            drop((out, err, null));
            let args = args.into_iter().map(exifx::perl::PStr::from).collect();
            std::process::exit(exifx::cli::start(args));
        }
        drop((out.1, err.1));
        if pid < 0 {
            return (-1, Vec::new(), Vec::new());
        }
        let mut pipes = [(File::from(OwnedFd::from(out.0)), Vec::new()), (File::from(OwnedFd::from(err.0)), Vec::new())];
        let in_time = read_all(&mut pipes, Instant::now() + LIMIT);
        let mut status = 0;
        // SAFETY: `pid` is a child of this process.
        unsafe {
            if !in_time {
                libc::kill(pid, libc::SIGKILL);
            }
            libc::waitpid(pid, &mut status, 0);
        }
        let [(_, out), (_, err)] = pipes;
        (if in_time { status } else { -1 }, out, err)
    }

    /// Read from both pipes until they are closed. Returns false if that takes too long.
    fn read_all(pipes: &mut [(File, Vec<u8>); 2], end: Instant) -> bool {
        let mut open = [true; 2];
        let mut buf = vec![0; 1 << 16];
        while open != [false; 2] {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            let mut fds = [0, 1].map(|i| libc::pollfd {
                fd: if open[i] { pipes[i].0.as_raw_fd() } else { -1 },
                events: libc::POLLIN,
                revents: 0,
            });
            // SAFETY: `fds` has two valid entries.
            unsafe { libc::poll(fds.as_mut_ptr(), 2, left.as_millis() as i32) };
            for i in 0..2 {
                if fds[i].revents != 0 {
                    match pipes[i].0.read(&mut buf) {
                        Ok(n) if n > 0 => pipes[i].1.extend_from_slice(&buf[..n]),
                        _ => open[i] = false,
                    }
                }
            }
        }
        true
    }
}
