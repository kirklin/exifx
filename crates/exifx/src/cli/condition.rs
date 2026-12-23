// SPDX-License-Identifier: GPL-3.0-or-later
//! Conditions of the `-if` option.

use super::bytes::{cat, find, trim_newline};
use super::read::Found;
use super::state::Command;
use crate::engine::ExifTool;
use crate::engine::expression::Scope;
use crate::engine::extract::Source;
use crate::engine::insert::Missing;
use crate::value::{Hv, Str, Value};
use crate::warnings::collect_warnings;

impl Command {
    /// Evaluate the conditions for a file. Returns the information that was read for this if
    /// they are true, or `None`.
    pub fn check_conditions(&mut self, et: &mut ExifTool, src: Source, file: &Str) -> Option<Found> {
        if self.fail_condition {
            return None;
        }
        let mut tags: Vec<Str> = Vec::new();
        if !self.tags.is_empty() {
            // return all tags but explicitly mention tags on command line so
            // requested images will generate the appropriate warnings
            tags.push("*".into());
            tags.extend(self.tags.iter().cloned());
        }
        let requested = Value::list(self.request_tags.iter().map(Value::from).collect());
        let mut opts = vec![
            ("Duplicates", Value::Int(1)),
            ("RequestTags", requested),
            ("Verbose", Value::Int(0)),
            ("HtmlDump", Value::Int(0)),
        ];
        if let Some(fast) = self.fast_condition {
            opts.push(("FastScan", fast.into()));
        }
        // (a warning of the program itself while the file is read also makes the first condition fail)
        let (info, mut warnings) = collect_warnings(|| super::read::image_info(et, src, &mut tags, &opts));
        let mut values = Hv::new();
        for condition in self.conditions.clone() {
            let (result, more) = collect_warnings(|| {
                let expr = et.insert_tag_values(&condition, Some(&tags), Missing::Info(&mut values), None, None);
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

    /// Evaluate an expression with these values of tags.
    fn evaluate(&mut self, et: &mut ExifTool, expr: &Str, info: &Hv) -> Result<Value, Str> {
        let mut scope = Scope { topic: self.topic.take(), info, end: false, end_dir: false };
        let result = et.evaluate(expr, &mut scope);
        self.end |= scope.end;
        self.end_dir |= scope.end_dir;
        self.topic.replace(scope.topic);
        result
    }
}

/// A warning or error without the place in the expression where it happened.
fn message(msg: &[u8]) -> &[u8] {
    let msg = trim_newline(msg);
    &msg[..find(msg, b" at ").unwrap_or(msg.len())]
}
