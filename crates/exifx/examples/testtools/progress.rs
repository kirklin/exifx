// SPDX-License-Identifier: GPL-3.0-or-later
//! Tells the parent process what is being done, so that it knows the reason if this
//! process crashes or hangs, and catches panics.

use std::cell::RefCell;
use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Exit status of a process that took too long.
const HANGS: i32 = 99;

/// Number of the current case, shared with the thread that checks the time.
static CURRENT: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static PANIC: RefCell<String> = const { RefCell::new(String::new()) };
}

pub struct Progress {
    file: File,
}

impl Progress {
    /// Write the number of the current case to a file, and exit if one takes longer than
    /// the given number of seconds.
    pub fn new(path: &str, seconds: u32) -> std::io::Result<Progress> {
        let file = File::create(path)?;
        std::thread::spawn(move || {
            let (mut last, mut idle) = (0, 0);
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let now = CURRENT.load(Ordering::Relaxed);
                idle = if now == last && now != 0 { idle + 1 } else { 0 };
                last = now;
                if idle >= seconds {
                    std::process::exit(HANGS);
                }
            }
        });
        keep_panics();
        Ok(Progress { file })
    }

    /// Start a case. Numbers begin with 1; 0 means that no time limit applies.
    pub fn start(&mut self, number: u64) {
        CURRENT.store(number, Ordering::Relaxed);
        // (errors don't matter: the number is only needed after a crash)
        let _ = self.file.seek(SeekFrom::Start(0)).and_then(|_| self.file.write_all(&number.to_le_bytes()));
    }
}

/// Keep the messages of panics for [`catch`] instead of printing them.
pub fn keep_panics() {
    std::panic::set_hook(Box::new(|info| {
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string());
        let msg = msg.or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let place = info.location().map_or(String::new(), |l| format!(" at {}:{}", l.file(), l.line()));
        PANIC.with(|p| *p.borrow_mut() = msg + &place);
    }));
}

/// Run something and return the message if it panics.
pub fn catch<R>(f: impl FnOnce() -> R) -> Result<R, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|_| PANIC.with(|p| p.take()))
}
