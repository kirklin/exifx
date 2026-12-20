// SPDX-License-Identifier: GPL-3.0-or-later
//! Waiting for a key at the end of the program (`-k`).

use super::messages::print_stderr;
use crate::perl::symtab::is_windows;
use std::io::{BufRead, Read};

/// Print a message, and wait until a key is pressed.
pub fn wait_for_key() {
    let mut stdin = std::io::stdin().lock();
    if is_windows() {
        // (its package doesn't have the module that waits for any key)
        print_stderr("-- press ENTER --\n");
        let _ = stdin.read_line(&mut String::new());
    } else {
        print_stderr("-- press any key --");
        {
            let _mode = mode::SingleKeys::begin();
            let _ = stdin.read(&mut [0]);
        }
        print_stderr("\u{8} \u{8}".repeat(20)); // remove the message
    }
}

#[cfg(unix)]
mod mode {
    use libc::{tcgetattr, tcsetattr, termios, ECHO, ICANON, STDIN_FILENO, TCSANOW};
    use std::mem::MaybeUninit;

    /// While this exists, the terminal passes on each key immediately, and doesn't show it.
    pub struct SingleKeys(Option<termios>);

    impl SingleKeys {
        pub fn begin() -> SingleKeys {
            let mut old = MaybeUninit::uninit();
            // SAFETY: tcgetattr fills in the structure if it returns 0. (It fails if the standard
            // input isn't a terminal.)
            let old = unsafe { (tcgetattr(STDIN_FILENO, old.as_mut_ptr()) == 0).then(|| old.assume_init()) };
            if let Some(mut new) = old {
                new.c_lflag &= !(ICANON | ECHO);
                new.c_cc[libc::VMIN] = 1;
                new.c_cc[libc::VTIME] = 0;
                // SAFETY: the structure is valid
                unsafe { tcsetattr(STDIN_FILENO, TCSANOW, &new) };
            }
            SingleKeys(old)
        }
    }

    impl Drop for SingleKeys {
        fn drop(&mut self) {
            if let Some(old) = &self.0 {
                // SAFETY: the structure is valid
                unsafe { tcsetattr(STDIN_FILENO, TCSANOW, old) };
            }
        }
    }
}

#[cfg(not(unix))]
mod mode {
    pub struct SingleKeys;

    impl SingleKeys {
        pub fn begin() -> SingleKeys {
            SingleKeys
        }
    }
}
