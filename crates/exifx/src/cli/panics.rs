// SPDX-License-Identifier: GPL-3.0-or-later
//! Errors in the program itself: a panic while processing a file is reported for this file, and
//! the program continues with the next one.

use std::cell::{Cell, RefCell};
use std::panic::{self, AssertUnwindSafe};
use std::sync::Once;

thread_local! {
    static CATCHING: Cell<bool> = const { Cell::new(false) };
    static MESSAGE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Run a function. If it panics, return a message with the place where this happened.
pub fn catch<R>(f: impl FnOnce() -> R) -> Result<R, String> {
    install_hook();
    let outer = CATCHING.replace(true);
    // (nothing the function was using is trusted afterwards, see the caller)
    let result = panic::catch_unwind(AssertUnwindSafe(f));
    CATCHING.set(outer);
    result.map_err(|payload| {
        if payload.is::<crate::perl::Death>() {
            panic::resume_unwind(payload); // (this ends the program)
        }
        MESSAGE.take().unwrap_or_else(|| "Internal error".into())
    })
}

/// Keep the messages of panics that are caught instead of printing them.
fn install_hook() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let default = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !CATCHING.get() {
                return default(info);
            }
            let what = info.payload();
            let what = what.downcast_ref::<&str>().copied().or(what.downcast_ref::<String>().map(|s| &s[..]));
            let mut msg = String::from("Internal error");
            if let Some(what) = what {
                msg += &format!(": {what}");
            }
            if let Some(l) = info.location() {
                msg += &format!(" ({}:{})", l.file(), l.line());
            }
            MESSAGE.set(Some(msg));
        }));
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn message() {
        assert_eq!(super::catch(|| 1), Ok(1));
        let msg = super::catch(|| panic!("bad {}", 1)).unwrap_err();
        assert!(msg.starts_with("Internal error: bad 1 (") && msg.contains("panics.rs:"), "{msg}");
    }
}
