// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions of ExifTool (`library.pl`) and of Perl's modules (`modules.pl`) that are still written in Perl,
//! because nothing but the Perl code of configuration files calls them.

// @perl Image::ExifTool::AddCleanup, Image::ExifTool::AvailableOptions, Image::ExifTool::DirStart
// @perl Image::ExifTool::DummyWriteProc, Image::ExifTool::DoUnpack, Image::ExifTool::DoUnpackDbl
// @perl Image::ExifTool::DoUnpackRev, Image::ExifTool::DoUnpackStd, Image::ExifTool::GetNewValues
// @perl Image::ExifTool::GetTagInfoList, Image::ExifTool::SwapBytes, Image::ExifTool::SwapWords
// @perl Image::ExifTool::TagTableKeys

use super::parser::{Source, Strict};
use super::warnings::Warnings;
use super::{symtab, CodeRef};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::sync::OnceLock;

/// The files, and their names in messages.
const SOURCES: [(&str, &str); 2] =
    [("Image/ExifTool.pm", include_str!("library.pl")), ("modules.pl", include_str!("modules.pl"))];

/// The source of a function, and its package.
struct Function {
    file: &'static str,
    package: &'static str,
    source: &'static str,
}

/// All functions by their full names.
fn functions() -> &'static FxHashMap<String, Function> {
    static FUNCTIONS: OnceLock<FxHashMap<String, Function>> = OnceLock::new();
    FUNCTIONS.get_or_init(|| {
        let mut all = FxHashMap::default();
        for (file, text) in SOURCES {
            add_functions(file, text, &mut all);
        }
        all
    })
}

fn add_functions(file: &'static str, text: &'static str, all: &mut FxHashMap<String, Function>) {
    let mut package = "main";
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if let Some(name) = line.strip_prefix("package ").and_then(|l| l.trim_end().strip_suffix(';')) {
            package = name;
        } else if let Some(rest) = line.strip_prefix("sub ") {
            let name = rest.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default();
            let source = &text[at..];
            // (short ones are on one line)
            let is_short = line.trim_end().ends_with('}');
            let end = if is_short { line.len() } else { source.find("\n}\n").map_or(0, |n| n + 3) };
            all.insert(format!("{package}::{name}"), Function { file, package, source: &source[..end] });
        }
        at += line.len();
    }
}

/// The names of the functions of a package, without it.
pub fn names(package: &str) -> impl Iterator<Item = &'static str> {
    let start = format!("{package}::");
    functions().keys().filter_map(move |n| n.strip_prefix(&start)).filter(|n| !n.contains("::"))
}

thread_local! {
    /// Name of the function that is being compiled. It doesn't exist yet.
    static COMPILING: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Is there a function with this name?
pub fn contains(name: &str) -> bool {
    functions().contains_key(name) && COMPILING.with_borrow(|c| c != name)
}

/// Is code from a file with this name part of this library? (Configuration files can replace functions.)
pub fn is_own(file: &str) -> bool {
    SOURCES.iter().any(|s| s.0 == file)
}

/// The code of a function, which is compiled if that hasn't been done yet.
pub fn find(name: &str) -> Option<CodeRef> {
    let f = functions().get(name).filter(|_| contains(name))?;
    let g = symtab::glob(name.as_bytes());
    if let Some(code) = g.own_code() {
        return Some(code);
    }
    let outer = COMPILING.replace(name.to_string());
    let source = Source {
        src: f.source.into(),
        file: f.file.into(),
        package: f.package.into(),
        strict: Strict::ALL,
        warnings: Warnings::default(),
        run_early: None,
    };
    // (this defines the function, which may use lexical variables of the file)
    let parsed = source.parse_module_sub("ExifTool.pm");
    COMPILING.set(outer);
    debug_assert!(super::parser::errors(&parsed.notes).is_none(), "{name}: {:?}", super::parser::errors(&parsed.notes));
    g.own_code()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_can_be_compiled() {
        assert!(functions().len() > 30);
        for (name, f) in functions() {
            assert!(f.source.ends_with("}\n"), "{name}");
            assert!(matches!(find(name), Some(CodeRef::Perl(_))), "{name}");
            assert!(crate::engine::registry::find_sub(name).is_none(), "{name} exists twice");
        }
        assert!(find("Image::ExifTool::Foo").is_none());
    }
}
