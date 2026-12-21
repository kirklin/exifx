// SPDX-License-Identifier: GPL-3.0-or-later
//! The methods and operators of the class `version`. Its objects are hashes with the parts of the version.

use super::text;
use crate::perl::interp::{result, Interp, Out, R};
use crate::perl::version::{self, Version};
use crate::perl::{objects, symtab, Hv, PStr, Sv};

library! {
    "version::new" ("...") |it, a, _| new(it, a);
    "version::parse" ("...") |it, a, _| new(it, a);
    "version::qv" ("...") |it, a, _| declare(it, a);
    "version::declare" ("...") |it, a, _| declare(it, a);
    "version::normal" ("ver") |it, a, _| {
        let version = object(it, &a[0], "ver")?;
        result::value(version.normal())
    };
    "version::numify" ("lobj, ...") |it, a, _| numify(it, a);
    "version::(0+" ("lobj, ...") |it, a, _| numify(it, a);
    "version::stringify" ("lobj, ...") |it, a, _| stringify(it, a);
    "version::(\"\"" ("lobj, ...") |it, a, _| stringify(it, a);
    "version::vcmp" ("lobj, robj, ...") |it, a, _| compare(it, a);
    "version::(cmp" ("lobj, robj, ...") |it, a, _| compare(it, a);
    "version::(<=>" ("lobj, robj, ...") |it, a, _| compare(it, a);
    "version::(bool" ("lobj, ...") |it, a, _| {
        let version = object(it, &a[0], "lobj")?;
        result::value(i64::from(version.parts.iter().any(|n| *n != 0)))
    };
    "version::(+" ("lobj, ...") |it, a, _| no_operator(it, a);
    "version::(-" ("lobj, ...") |it, a, _| no_operator(it, a);
    "version::(*" ("lobj, ...") |it, a, _| no_operator(it, a);
    "version::(/" ("lobj, ...") |it, a, _| no_operator(it, a);
    "version::(+=" ("lobj, ...") |it, a, _| no_operator(it, a);
    "version::(-=" ("lobj, ...") |it, a, _| no_operator(it, a);
    "version::(*=" ("lobj, ...") |it, a, _| no_operator(it, a);
    "version::(/=" ("lobj, ...") |it, a, _| no_operator(it, a);
    "version::(abs" ("lobj, ...") |it, a, _| no_operator(it, a);
    "version::(nomethod" ("lobj, ...") |it, a, _| no_operator(it, a);
    "version::((" ("...") |it, a, _| no_operator(it, a);
    "version::()" ("...") |it, a, _| no_operator(it, a);
    "version::noop" ("lobj, ...") |it, a, _| no_operator(it, a);
    "version::is_alpha" ("lobj") |it, a, _| {
        let version = object(it, &a[0], "lobj")?;
        result::boolean(version.is_alpha)
    };
    "version::is_qv" ("lobj") |it, a, _| {
        let version = object(it, &a[0], "lobj")?;
        result::boolean(version.is_dotted)
    };
    // `UNIVERSAL::VERSION` after `use version`
    "version::_VERSION" ("sv, ...") |it, a, _| {
        let class = objects::class_of(&a[0]).unwrap_or_else(|| text(a, 0));
        version::version(&class.to_text(), a.get(1)).map(Out::Scalar).map_err(|e| it.error(e))
    };
}

/// `version->new($version)`, also with a revision number of CVS
fn new(it: &mut Interp, a: &[Sv]) -> R<Out> {
    let value = match a {
        [_, _, revision] => format!("v{}", revision.to_text()).into(),
        [_, v] if v.is_defined() => v.clone(),
        [_] | [_, _] => "undef".into(),
        _ => return Err(it.error("Usage: version::new(class, version)")),
    };
    let version = read(it, &value, false)?;
    result::value(new_object(&version, class(a)))
}

/// `qv($version)` and `version->declare($version)`
fn declare(it: &mut Interp, a: &[Sv]) -> R<Out> {
    let value = match a {
        [v] => v,
        [_, Sv::Undef] => return Err(it.error("Invalid version format (version required)")),
        [_, v] => v,
        _ => return Err(it.error("Usage: version::qv(ver)")),
    };
    if is_version(value) {
        return Err(it.error("Invalid version format (non-numeric data)"));
    }
    let version = read(it, value, true)?;
    result::value(new_object(&version, if a.len() > 1 { class(a) } else { "version".into() }))
}

fn numify(it: &mut Interp, a: &[Sv]) -> R<Out> {
    let version = object(it, &a[0], "lobj")?;
    if version.is_alpha && it.warns_about("numeric") {
        it.warning("alpha->numify() is lossy")?;
    }
    result::value(version.number())
}

fn stringify(it: &mut Interp, a: &[Sv]) -> R<Out> {
    let version = object(it, &a[0], "lobj")?;
    result::value(version.text())
}

fn compare(it: &mut Interp, a: &[Sv]) -> R<Out> {
    let left = object(it, &a[0], "lobj")?;
    let right = match &a[1] {
        v if is_version(v) => object(it, v, "robj")?,
        Sv::Undef => Version { parts: vec![0], ..Version::default() },
        v => read(it, v, false)?,
    };
    let order = if a.get(2).is_some_and(Sv::truthy) { right.compare(&left) } else { left.compare(&right) };
    result::value(order as i64)
}

fn no_operator(it: &Interp, a: &[Sv]) -> R<Out> {
    let is_it = a.first().is_some_and(is_version);
    Err(it.error(if is_it { "operation not supported with version object" } else { "lobj is not of type version" }))
}

fn is_version(v: &Sv) -> bool {
    v.is_ref() && objects::class_of(v).is_some_and(|c| objects::is_a(&c, b"version"))
}

/// The class for a new object. (An object can be used instead of its name.)
fn class(a: &[Sv]) -> PStr {
    let object = a.first().filter(|v| v.is_ref());
    object.and_then(objects::class_of).unwrap_or_else(|| text(a, 0))
}

/// The version for a value, with warnings.
fn read(it: &mut Interp, v: &Sv, is_dotted: bool) -> R<Version> {
    if is_version(v) {
        return object(it, v, "ver");
    }
    let mut warnings = Vec::new();
    let version = Version::of(v, is_dotted, &mut |text| warnings.push(text)).map_err(|e| it.error(e))?;
    for text in warnings {
        if it.warns_about(if text.starts_with("Integer") { "overflow" } else { "misc" }) {
            it.warning(text)?;
        }
    }
    Ok(version)
}

/// The version of an object.
fn object(it: &Interp, v: &Sv, name: &str) -> R<Version> {
    if !is_version(v) {
        return Err(it.error(format!("{name} is not of type version")));
    }
    Version::from_object(v).ok_or_else(|| it.error("Invalid version object"))
}

fn new_object(version: &Version, class: PStr) -> Sv {
    // (operators are only looked for in the symbol table)
    if symtab::find(b"version::((").is_none_or(|g| g.own_code().is_none()) {
        super::define_all("version");
    }
    let mut h = Hv::new();
    if version.is_dotted {
        h.insert("qv".into(), 1.into());
    }
    if version.is_alpha {
        h.insert("alpha".into(), 1.into());
    }
    if let Some(width) = version.width {
        h.insert("width".into(), width.into());
    }
    if version.is_infinite {
        h.insert("vinf".into(), 1.into());
    }
    if let Some(original) = &version.original {
        h.insert("original".into(), Sv::Str(original.clone()));
    }
    h.insert("version".into(), Sv::list(version.parts.iter().map(|n| (*n).into()).collect()));
    let object = Sv::hash(h);
    objects::bless(&object, class);
    object
}
