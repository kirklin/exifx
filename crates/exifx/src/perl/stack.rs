// SPDX-License-Identifier: GPL-3.0-or-later
//! Protection against stack overflow by code that is nested too deeply.
//!
//! The parser and the interpreter call themselves for each level of nesting. Perl has no
//! such limit, but it is reached only by code that never ends or was made to do harm.

use std::cell::Cell;

thread_local! {
    /// Address of the stack when the parser or interpreter was first called.
    static BASE: Cell<usize> = const { Cell::new(0) };
}

/// Approximate position in the stack.
fn here() -> usize {
    let x = 0u8;
    std::hint::black_box(&raw const x) as usize
}

/// Number of bytes of the stack that may be used. Threads other than the main one usually have
/// a stack of 2 MB.
fn available() -> usize {
    if cfg!(windows) {
        500_000
    } else if std::thread::current().name() == Some("main") {
        5_000_000
    } else {
        1_000_000
    }
}

/// Measures how much of the stack is used, starting at the outermost of the current limits.
pub struct Limit {
    end: usize,
    outermost: bool,
}

impl Limit {
    pub fn new() -> Limit {
        let outermost = BASE.get() == 0;
        if outermost {
            BASE.set(here());
        }
        // (the stack grows downward)
        Limit { end: BASE.get().saturating_sub(available()), outermost }
    }

    /// Is there enough space to go one level deeper?
    pub fn ok(&self) -> bool {
        here() > self.end
    }
}

impl Drop for Limit {
    fn drop(&mut self) {
        if self.outermost {
            BASE.set(0);
        }
    }
}
