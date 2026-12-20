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
    system::set_name(kind as usize, name.as_ref());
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

pub use system::{ignore_during, install, interruptible, leave_to_worker, wait, Critical};

#[cfg(unix)]
mod system {
    use crate::perl::PStr;
    use std::ffi::{c_char, c_int, CString};
    use std::mem::MaybeUninit;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering::SeqCst};
    use std::time::Duration;

    /// Names of the temporary files as C strings for the signal handler.
    static NAMES: [AtomicPtr<c_char>; 2] = [AtomicPtr::new(null_mut()), AtomicPtr::new(null_mut())];
    /// `$critical`: a file is being overwritten, so the program can't be interrupted now.
    static CRITICAL: AtomicBool = AtomicBool::new(false);
    /// `$interrupted`: a signal was received during a critical operation.
    static INTERRUPTED: AtomicBool = AtomicBool::new(false);

    /// Set up the signals as in the script: a broken pipe ends the program silently, and
    /// Ctrl-C removes temporary files first.
    pub fn install() {
        // SAFETY: SIG_DFL and functions with the right signature are valid handlers
        unsafe {
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            libc::signal(libc::SIGINT, on_interrupt as extern "C" fn(c_int) as libc::sighandler_t);
            libc::signal(libc::SIGCONT, on_continue as extern "C" fn(c_int) as libc::sighandler_t);
        }
    }

    /// Write to another program that has been started, and wait for its end. Meanwhile, Ctrl-C is
    /// only for the other program, and it isn't fatal if it doesn't read everything.
    pub fn ignore_during<R>(f: impl FnOnce() -> R) -> R {
        // SAFETY: SIG_IGN is a valid handler
        unsafe {
            libc::signal(libc::SIGPIPE, libc::SIG_IGN);
            libc::signal(libc::SIGINT, libc::SIG_IGN);
        }
        let result = f();
        install();
        result
    }

    /// A signal without effect, except that it ends a call of [`wait`].
    ///
    /// @perl main::SigCont
    extern "C" fn on_continue(_: c_int) {}

    /// Run a function whose calls of the system end with an error if a CONT signal is received.
    /// Otherwise they go on, as if nothing had happened.
    pub fn interruptible<R>(f: impl FnOnce() -> R) -> R {
        let set = |flags: c_int| {
            let mut action = MaybeUninit::<libc::sigaction>::zeroed();
            // SAFETY: a structure of zeros is valid, and the handler has the right signature
            unsafe {
                let a = action.assume_init_mut();
                a.sa_sigaction = on_continue as extern "C" fn(c_int) as libc::sighandler_t;
                a.sa_flags = flags;
                libc::sigaction(libc::SIGCONT, a, null_mut());
            }
        };
        set(0);
        let result = f();
        set(libc::SA_RESTART);
        result
    }

    /// Don't receive this signal in the current thread any more, but only in the one that waits.
    pub fn leave_to_worker() {
        let mut set = MaybeUninit::uninit();
        // SAFETY: sigemptyset initializes the set
        unsafe {
            libc::sigemptyset(set.as_mut_ptr());
            libc::sigaddset(set.as_mut_ptr(), libc::SIGCONT);
            libc::pthread_sigmask(libc::SIG_BLOCK, set.as_ptr(), null_mut());
        }
    }

    /// Wait for a short time. This ends early if a CONT signal is received.
    pub fn wait(time: Duration) {
        let time = libc::timespec { tv_sec: 0, tv_nsec: time.subsec_nanos() as _ };
        // SAFETY: the pointer is valid. (thread::sleep would go on after a signal.)
        unsafe { libc::nanosleep(&time, null_mut()) };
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

/// Ctrl-C on Windows: the system calls a function in another thread.
#[cfg(windows)]
mod system {
    use crate::engine::files::path;
    use crate::perl::PStr;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::Mutex;

    static NAMES: Mutex<[Option<PathBuf>; 2]> = Mutex::new([None, None]);
    /// `$critical`: a file is being overwritten, so the program can't be interrupted now.
    static CRITICAL: AtomicBool = AtomicBool::new(false);
    /// `$interrupted`: Ctrl-C was pressed during a critical operation.
    static INTERRUPTED: AtomicBool = AtomicBool::new(false);
    /// Ctrl-C is only for another program.
    static IGNORED: AtomicBool = AtomicBool::new(false);

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
    }

    /// Ctrl-C removes temporary files before it ends the program.
    pub fn install() {
        // SAFETY: the function has the right signature
        unsafe { SetConsoleCtrlHandler(Some(on_interrupt), 1) };
    }

    /// Returns 1 if nothing else should happen.
    ///
    /// @perl main::SigInt
    unsafe extern "system" fn on_interrupt(event: u32) -> i32 {
        const CTRL_C: u32 = 0;
        if event != CTRL_C {
            return 0;
        }
        if CRITICAL.load(SeqCst) {
            INTERRUPTED.store(true, SeqCst);
        } else if !IGNORED.load(SeqCst) {
            end();
        }
        1
    }

    fn end() {
        for name in NAMES.lock().into_iter().flat_map(|names| names.clone()).flatten() {
            let _ = std::fs::remove_file(name);
        }
        std::process::exit(1);
    }

    /// Wait for the end of another program that has been started. Meanwhile, Ctrl-C is only for that one.
    pub fn ignore_during<R>(f: impl FnOnce() -> R) -> R {
        IGNORED.store(true, SeqCst);
        let result = f();
        IGNORED.store(false, SeqCst);
        result
    }

    pub fn interruptible<R>(f: impl FnOnce() -> R) -> R {
        f()
    }

    pub fn leave_to_worker() {}

    pub fn wait(time: std::time::Duration) {
        std::thread::sleep(time);
    }

    pub fn set_name(i: usize, name: Option<&PStr>) {
        if let Ok(mut names) = NAMES.lock() {
            names[i] = name.map(|n| path(n));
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
                end();
            }
        }
    }
}

#[cfg(not(any(unix, windows)))]
mod system {
    use crate::perl::PStr;

    pub fn install() {}

    pub fn ignore_during<R>(f: impl FnOnce() -> R) -> R {
        f()
    }

    pub fn interruptible<R>(f: impl FnOnce() -> R) -> R {
        f()
    }

    pub fn leave_to_worker() {}

    pub fn wait(time: std::time::Duration) {
        std::thread::sleep(time);
    }

    pub fn set_name(_: usize, _: Option<&PStr>) {}

    pub struct Critical(());

    impl Critical {
        pub fn begin() -> Critical {
            Critical(())
        }
    }
}
