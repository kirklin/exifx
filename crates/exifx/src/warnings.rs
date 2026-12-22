// SPDX-License-Identifier: GPL-3.0-or-later
//! Warnings about values that a formula doesn't expect. They are printed on standard error, or become warnings about the
//! file.

use crate::value::Str;

thread_local! {
    static CATCHING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static COLLECTED: std::cell::RefCell<Option<Vec<Str>>> = const { std::cell::RefCell::new(None) };
}

/// Print a message on standard error, or save it if warnings are being caught by [`catch_warnings`].
pub fn warn(msg: impl Into<Str>) {
    let msg = msg.into();
    if CATCHING.get() > 0 {
        crate::engine::globals::set_warning(Some(msg));
    } else if COLLECTED.with_borrow_mut(|c| c.as_mut().map(|c| c.push(msg.clone()))).is_none() {
        print_warning(&msg);
    }
}

/// Print a warning, even if warnings are being caught.
pub fn print_warning(msg: &Str) {
    let end = if msg.ends_with(b"\n") { "" } else { "\n" };
    crate::engine::out::write_stderr(crate::strcat![msg, end]);
}

/// Run something with warnings saved for [`get_warning`](crate::engine::globals::get_warning)
/// instead of printed.
pub fn catch_warnings<R>(f: impl FnOnce() -> R) -> R {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            CATCHING.set(CATCHING.get() - 1);
        }
    }
    CATCHING.set(CATCHING.get() + 1);
    let _guard = Guard;
    f()
}

/// Run something, and return its warnings instead of printing or saving them. (Warnings that are
/// caught within `f` aren't part of them.)
pub fn collect_warnings<R>(f: impl FnOnce() -> R) -> (R, Vec<Str>) {
    let old = (COLLECTED.replace(Some(Vec::new())), CATCHING.replace(0));
    let r = f();
    CATCHING.set(old.1);
    (r, COLLECTED.replace(old.0).unwrap_or_default())
}

#[cfg(test)]
mod warning_tests {
    use super::*;
    use crate::engine::globals::{get_warning, set_warning};

    #[test]
    fn innermost_handler_gets_warnings() {
        set_warning(None);
        let (_, warnings) = collect_warnings(|| {
            warn("a");
            catch_warnings(|| {
                warn("b");
                assert_eq!(collect_warnings(|| warn("c")).1, ["c"]);
                assert_eq!(get_warning(), Some("b".into()));
            });
            warn("d");
        });
        assert_eq!(warnings, ["a", "d"]);
        assert_eq!(get_warning(), Some("b".into()));
        set_warning(None);
    }
}
