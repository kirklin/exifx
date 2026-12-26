// SPDX-License-Identifier: GPL-3.0-or-later
//! What depends on the operating system: files, times and the time zone.

pub(crate) mod glob;
pub mod stat;
pub mod strptime;
pub mod system;
pub mod time;
#[cfg(target_os = "wasi")]
pub(crate) mod wasi;
