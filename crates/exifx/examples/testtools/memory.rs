// SPDX-License-Identifier: GPL-3.0-or-later
//! Limits the memory that can be used for one file, so that a mistake is noticed and
//! doesn't slow down the whole computer.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Number of bytes that one file may need.
const LIMIT: usize = 512 << 20;

/// Bytes in use, and the number that may be used.
static USED: AtomicUsize = AtomicUsize::new(0);
static ALLOWED: AtomicUsize = AtomicUsize::new(usize::MAX);

/// Count the memory of a new allocation. Returns false if this is too much.
fn allowed(size: usize) -> bool {
    let used = USED.fetch_add(size, Ordering::Relaxed);
    used.saturating_add(size) <= ALLOWED.load(Ordering::Relaxed)
}

/// The allocator of the system, with a limit.
pub struct Limited;

// SAFETY: all calls are passed on to the allocator of the system. A null pointer is the
// way to report that there is no memory; the program then ends with a message.
unsafe impl GlobalAlloc for Limited {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !allowed(layout.size()) {
            return std::ptr::null_mut();
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !allowed(layout.size()) {
            return std::ptr::null_mut();
        }
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        USED.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

/// The limit applies to what is used from now on. (Tables stay in memory.)
pub fn start() {
    ALLOWED.store(USED.load(Ordering::Relaxed).saturating_add(LIMIT), Ordering::Relaxed);
}
