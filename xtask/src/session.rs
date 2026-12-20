// SPDX-License-Identifier: GPL-3.0-or-later
//! A program that stays open and runs one command after another (`-stay_open`), which is much
//! faster than starting it for every command.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// What a command printed.
#[derive(Default)]
pub struct Printed {
    pub out: Vec<u8>,
    pub err: Vec<u8>,
    /// Why the program can't be used any more, if it crashed or took too long
    pub end: Option<String>,
}

/// A running program.
pub struct Session {
    child: Child,
    input: Option<ChildStdin>,
    /// Standard output, read by a thread
    output: Receiver<Vec<u8>>,
    /// Standard error is a file: it is complete when the program says that it is ready
    errors: File,
    number: u64,
}

impl Session {
    /// Start a program. `errors` is the name of a temporary file.
    pub fn start(mut command: Command, errors: &Path) -> std::io::Result<Session> {
        let sink = File::options().create(true).write(true).truncate(true).open(errors)?;
        drop(sink);
        let sink = File::options().append(true).open(errors)?;
        let mut child = command
            .args(["-stay_open", "True", "-@", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(sink)
            .spawn()?;
        let input = child.stdin.take();
        let stdout = child.stdout.take();
        let (send, output) = channel();
        std::thread::spawn(move || {
            let Some(mut stdout) = stdout else { return };
            let mut buf = vec![0; 1 << 16];
            while let Ok(n) = stdout.read(&mut buf) {
                if n == 0 || send.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        Ok(Session { child, input, output, errors: File::open(errors)?, number: 0 })
    }

    /// Run a command. The session can't be used again if `end` is set in the result.
    pub fn run<'a>(&mut self, args: impl IntoIterator<Item = &'a [u8]>, limit: Duration) -> Printed {
        self.number += 1;
        let mut text = Vec::new();
        for a in args {
            text.extend(encode(a));
        }
        text.extend(format!("-execute{}\n", self.number).as_bytes());
        // (this fails if the program has crashed, which is noticed below)
        let _ = self.input.as_mut().map(|i| i.write_all(&text).and_then(|()| i.flush()));
        let ready = format!("{{ready{}}}\n", self.number);
        let mut p = Printed::default();
        let until = Instant::now() + limit;
        loop {
            match self.output.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(d) => p.out.extend(d),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    p.end = Some("takes too long".into());
                    break;
                }
                Err(_) => {
                    let status = self.child.wait().map_or_else(|e| e.to_string(), |s| s.to_string());
                    p.end = Some(format!("the program ended ({status})"));
                    break;
                }
            }
            if p.out.ends_with(ready.as_bytes()) {
                p.out.truncate(p.out.len() - ready.len());
                break;
            }
        }
        let _ = self.errors.read_to_end(&mut p.err);
        p
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // (the program ends when its input is closed)
        self.input = None;
        let start = Instant::now();
        while matches!(self.child.try_wait(), Ok(None)) {
            if start.elapsed() > Duration::from_secs(2) {
                let _ = self.child.kill();
                let _ = self.child.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// An argument as a line of an argument file.
fn encode(arg: &[u8]) -> Vec<u8> {
    let special = arg.is_empty()
        || arg[0] == b'#'
        || arg[0].is_ascii_whitespace()
        || arg.iter().any(|&b| b == b'\n' || b == b'\r')
        // (spaces around the first equal sign are removed)
        || arg.iter().position(|&b| b == b'=').is_some_and(|i| {
            arg.get(i + 1) == Some(&b' ') || arg[..i].iter().any(u8::is_ascii_whitespace)
        });
    let mut line = Vec::with_capacity(arg.len() + 8);
    if special {
        line.extend(b"#[CSTR]");
        for &b in arg {
            match b {
                b'\n' => line.extend(b"\\n"),
                b'\r' => line.extend(b"\\r"),
                b'\\' => line.extend(b"\\\\"),
                _ => line.push(b),
            }
        }
    } else {
        line.extend(arg);
    }
    line.push(b'\n');
    line
}
