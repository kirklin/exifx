// SPDX-License-Identifier: GPL-3.0-or-later
//! Protection against files with directories that are nested so deep that the stack of the thread
//! would overflow. ExifTool has no limit, but it needs a lot of memory for such files.

use std::cell::Cell;

/// Directories can't be nested deeper than this, even if the stack is large, since each of them
/// needs some memory. (More than 20 levels are very unusual.)
const MAX_LEVELS: usize = 1000;

/// The same for files in files.
pub const MAX_FILES: usize = 100;

/// The warning in this case, which ExifTool has only for PDF files.
pub const TOO_DEEP: &str = "Nesting too deep (directory ignored)";

/// How much of the stack is used by default. New threads have 2 MB, but the main thread has only
/// 1 MB on Windows, and the innermost directory needs some, too.
const DEFAULT_LIMIT: usize = 600 << 10;

/// What is left for the innermost directory if the size of the stack is known.
const RESERVE: usize = 400 << 10;

/// The stack of a thread.
#[derive(Clone, Copy)]
struct Stack {
    /// The highest address that was seen. (The stack grows downwards.)
    top: usize,
    /// Number of bytes that may be used below it.
    limit: usize,
    /// Number of directories that are being read or written.
    levels: usize,
}

thread_local! {
    static STACK: Cell<Stack> = const { Cell::new(Stack { top: 0, limit: DEFAULT_LIMIT, levels: 0 }) };
}

/// Tell exifx the size of the stack of the current thread in bytes.
///
/// Files may have directories in directories in directories. exifx ignores what is nested too deep,
/// so that a file that was made on purpose can't crash the program. Without this function it assumes a
/// small stack, which is enough for about 100 levels. With 8 MB it reads up to 1000 levels.
///
/// ```
/// let size = 8 << 20;
/// let thread = std::thread::Builder::new().stack_size(size).spawn(move || {
///     exifx::set_stack_size(size);
///     exifx::image_info("photo.jpg").text("Model")
/// });
/// # thread.unwrap().join().unwrap();
/// ```
pub fn set_stack_size(size: usize) {
    STACK.set(Stack { limit: size.saturating_sub(RESERVE), ..STACK.get() });
}

/// A directory that is being read or written. It ends when this value is dropped.
pub struct Level(());

impl Level {
    /// Start with another directory. `None` if there is no room for it. Every function that handles
    /// directories in directories has to do this, unless it has a limit of a few hundred itself.
    pub fn enter() -> Option<Level> {
        let local = 0u8;
        let position = std::ptr::from_ref(std::hint::black_box(&local)).addr();
        let mut stack = STACK.get();
        stack.top = stack.top.max(position);
        let is_full = stack.levels >= MAX_LEVELS || stack.top - position > stack.limit;
        stack.levels += usize::from(!is_full);
        STACK.set(stack);
        (!is_full).then_some(Level(()))
    }
}

impl Drop for Level {
    fn drop(&mut self) {
        let stack = STACK.get();
        STACK.set(Stack { levels: stack.levels.saturating_sub(1), ..stack });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Number of calls until there is no room.
    fn depth<const SIZE: usize>(n: usize) -> usize {
        let frame = std::hint::black_box([0u8; SIZE]);
        match Level::enter() {
            Some(_level) => depth::<SIZE>(n + 1) + usize::from(frame[SIZE - 1]),
            None => n,
        }
    }

    #[test]
    fn limits() {
        let run = |size: Option<usize>, f: fn(usize) -> usize| {
            let thread = std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
                size.into_iter().for_each(set_stack_size);
                let n = f(0);
                (n, f(0) == n)
            });
            thread.expect("a new thread").join().expect("no panic")
        };
        let (n, is_same) = run(None, depth::<50_000>);
        assert!((8..=13).contains(&n) && is_same, "{n}");
        let (n, _) = run(Some(1 << 20), depth::<50_000>);
        assert!((8..=13).contains(&n), "{n}");
        assert!(run(Some(16 << 20), depth::<50_000>).0 > 200);
        assert_eq!(run(Some(16 << 20), depth::<100>), (MAX_LEVELS, true));
    }
}
