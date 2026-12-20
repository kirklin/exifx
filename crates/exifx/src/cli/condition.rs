// SPDX-License-Identifier: GPL-3.0-or-later
//! Conditions of the `-if` option.

use super::bytes::{cat, find, trim_newline};
use super::read::Found;
use super::state::Command;
use crate::engine::extract::Source;
use crate::engine::insert::Missing;
use crate::engine::ExifTool;
use crate::perl::eval::{self, Vars};
use crate::perl::{collect_warnings, Hv, PStr, Sv};
use std::cell::Cell;

thread_local! {
    /// `$end`: a condition called `End()`.
    static END: Cell<bool> = const { Cell::new(false) };
    /// `$endDir`: a condition called `EndDir()`.
    static END_DIR: Cell<bool> = const { Cell::new(false) };
}

/// Forget earlier calls of `End()` and `EndDir()`.
pub fn reset() {
    END.set(false);
    END_DIR.set(false);
}

/// Should no more files be processed?
pub fn end_requested() -> bool {
    END.get()
}

/// Should the other files in this directory be skipped? (True only once.)
pub fn take_end_dir() -> bool {
    END_DIR.replace(false)
}

/// `Image::ExifTool::End()`: stop after this file.
///
/// @perl Image::ExifTool::End
fn end() -> Sv {
    END.set(true);
    Sv::Int(1)
}

/// `Image::ExifTool::EndDir()`: skip the other files in this directory.
///
/// @perl Image::ExifTool::EndDir
fn end_dir() -> Sv {
    END_DIR.set(true);
    Sv::Int(1)
}

crate::subs! { "Image::ExifTool" =>
    Val End = |_et, _a| end();
    Val EndDir = |_et, _a| end_dir();
}

impl Command {
    /// Evaluate the conditions for a file. Returns the information that was read for this if
    /// they are true, or `None`.
    pub fn check_conditions(&mut self, et: &mut ExifTool, src: Source, file: &PStr) -> Option<Found> {
        if self.fail_condition {
            return None;
        }
        let mut tags: Vec<PStr> = Vec::new();
        if !self.tags.is_empty() {
            // return all tags but explicitly mention tags on command line so
            // requested images will generate the appropriate warnings
            tags.push("*".into());
            tags.extend(self.tags.iter().cloned());
        }
        let requested = Sv::list(self.request_tags.iter().map(Sv::from).collect());
        let mut opts = vec![
            ("Duplicates", Sv::Int(1)),
            ("RequestTags", requested),
            ("Verbose", Sv::Int(0)),
            ("HtmlDump", Sv::Int(0)),
        ];
        if let Some(fast) = self.fast_condition {
            opts.push(("FastScan", fast.into()));
        }
        // (a warning of the program itself while the file is read also makes the first condition fail)
        let (info, mut warnings) = collect_warnings(|| super::read::image_info(et, src, &mut tags, &opts));
        let mut values = Hv::new();
        for condition in &self.conditions {
            let (result, more) = collect_warnings(|| {
                let expr = et.insert_tag_values(condition, Some(&tags), Missing::Info(&mut values), None, None);
                self.evaluate(et, &expr.unwrap_or_default(), &values)
            });
            warnings.extend(more);
            match (result, warnings.pop()) {
                (Ok(result), None) if result.truthy() => {}
                (Ok(_), None) => return None,
                (Err(msg), _) | (Ok(_), Some(msg)) => {
                    // the condition fails if a warning is issued
                    if self.verbose() != 0 {
                        self.warn(cat!["Condition: ", message(&msg), " - ", file, "\n"]);
                    }
                    return None;
                }
            }
        }
        if self.fast_condition.is_some_and(|fast| fast != 0) {
            tags.clear(); // ignore if we didn't get all tags
        }
        Some((info, tags))
    }

    /// Evaluate an expression with the tag values in `%info`.
    fn evaluate(&self, et: &mut ExifTool, expr: &PStr, info: &Hv) -> Result<Sv, PStr> {
        let mut vars = Vars::new();
        vars.set("self", Sv::Et);
        vars.set("_", self.topic.take());
        vars.set_hash("info", info.clone());
        let result = eval::compile_scalar(expr).and_then(|p| eval::run(et, &p, &mut vars));
        self.topic.replace(vars.get("_"));
        result
    }
}

/// A warning or error without the place in the expression where it happened.
fn message(msg: &[u8]) -> &[u8] {
    let msg = trim_newline(msg);
    &msg[..find(msg, b" at (eval ").unwrap_or(msg.len())]
}
