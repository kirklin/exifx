// SPDX-License-Identifier: GPL-3.0-or-later
//! Signals, and removing temporary files when the program is interrupted.

use crate::engine::files::path;
use crate::perl::PStr;
use std::cell::RefCell;

thread_local! {
    /// `$tmpFile` and `$tmpText`: files to delete if the program ends early.
    static TEMPORARY: RefCell<[Option<PStr>; 2]> = const { RefCell::new([None, None]) };
}

/// Kinds of temporary files.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Temp {
    /// The new version of the file being written.
    Image = 0,
    /// The text output file for the current file.
    Text = 1,
}

/// Remember the name of an incomplete file, or that there is none any more.
pub fn set_temporary(kind: Temp, name: Option<PStr>) {
    unix::set_name(kind as usize, name.as_ref());
    TEMPORARY.with_borrow_mut(|t| t[kind as usize] = name);
}

/// The name of the current temporary file.
pub fn temporary(kind: Temp) -> Option<PStr> {
    TEMPORARY.with_borrow(|t| t[kind as usize].clone())
}

/// Delete incomplete files (the first part of `Cleanup`).
pub fn remove_temporary_files() {
    for kind in [Temp::Image, Temp::Text] {
        if let Some(name) = temporary(kind) {
            let _ = std::fs::remove_file(path(&name));
            set_temporary(kind, None);
        }
    }
}

pub use unix::{install, Critical};

#[cfg(unix)]
mod unix {
    use crate::perl::PStr;
    use std::ffi::{c_char, c_int, CString};
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering::SeqCst};

    /// Names of the temporary files as C strings for the signal handler.
    static NAMES: [AtomicPtr<c_char>; 2] = [AtomicPtr::new(null_mut()), AtomicPtr::new(null_mut())];
    /// `$critical`: a file is being overwritten, so the program can't be interrupted now.
    static CRITICAL: AtomicBool = AtomicBool::new(false);
    /// `$interrupted`: a signal was received during a critical operation.
    static INTERRUPTED: AtomicBool = AtomicBool::new(false);

    /// Set up the signals as in the script: a broken pipe ends the program silently, and
    /// Ctrl-C removes temporary files first.
    pub fn install() {
        // SAFETY: SIG_DFL and a function with the right signature are valid handlers
        unsafe {
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            libc::signal(libc::SIGINT, on_interrupt as extern "C" fn(c_int) as libc::sighandler_t);
        }
    }

    /// Only functions that are safe in a signal handler may be called here.
    ///
    /// @perl main::SigInt
    extern "C" fn on_interrupt(_: c_int) {
        if CRITICAL.load(SeqCst) {
            INTERRUPTED.store(true, SeqCst);
            return;
        }
        for name in &NAMES {
            let p = name.load(SeqCst);
            if !p.is_null() {
                // SAFETY: the string is valid as long as the pointer is stored
                unsafe { libc::unlink(p) };
            }
        }
        // SAFETY: _exit is always safe to call
        unsafe { libc::_exit(1) }
    }

    pub fn set_name(i: usize, name: Option<&PStr>) {
        let new = name.and_then(|n| CString::new(&n[..]).ok()).map_or(null_mut(), CString::into_raw);
        let old = NAMES[i].swap(new, SeqCst);
        if !old.is_null() {
            // SAFETY: the pointer came from CString::into_raw and isn't stored any more
            drop(unsafe { CString::from_raw(old) });
        }
    }

    /// While this exists, Ctrl-C has no effect. The program is interrupted afterwards.
    pub struct Critical(());

    impl Critical {
        pub fn begin() -> Critical {
            CRITICAL.store(true, SeqCst);
            Critical(())
        }
    }

    impl Drop for Critical {
        fn drop(&mut self) {
            CRITICAL.store(false, SeqCst);
            if INTERRUPTED.load(SeqCst) {
                on_interrupt(libc::SIGINT);
            }
        }
    }
}

#[cfg(not(unix))]
mod unix {
    use crate::perl::PStr;

    pub fn install() {}

    pub fn set_name(_: usize, _: Option<&PStr>) {}

    pub struct Critical(());

    impl Critical {
        pub fn begin() -> Critical {
            Critical(())
        }
    }
}
