// SPDX-License-Identifier: GPL-3.0-or-later
//! `List::Util`: functions for lists.

use super::arg;
use crate::perl::interp::{random, result, Interp, Out, Want, R};
use crate::perl::{objects, symtab, CodeRef, PStr, Sv, Var};
use rustc_hash::FxHashSet;
use std::cmp::Ordering;
use std::rc::Rc;

library! {
    "List::Util::first" (Args "block, ...") |it, a, _| {
        let found = find(it, a, true)?;
        result::value(found.map_or(Sv::Undef, |i| a[i].clone()))
    };
    "List::Util::any" (Args "block, ...") |it, a, _| result::boolean(find(it, a, true)?.is_some());
    "List::Util::all" (Args "block, ...") |it, a, _| result::boolean(find(it, a, false)?.is_none());
    "List::Util::none" (Args "block, ...") |it, a, _| result::boolean(find(it, a, true)?.is_none());
    "List::Util::notall" (Args "block, ...") |it, a, _| result::boolean(find(it, a, false)?.is_some());
    "List::Util::reduce" ("block, ...") |it, a, _| {
        let last = reductions(it, a, false)?.pop();
        result::value(last.unwrap_or_default())
    };
    "List::Util::reductions" ("block, ...") |it, a, want| {
        let all = reductions(it, a, want == Want::List)?;
        result::list(all)
    };

    "List::Util::sum" ("...") |it, a, _| {
        if a.is_empty() { result::value(Sv::Undef) } else { sum(it, a) }
    };
    "List::Util::sum0" ("...") |it, a, _| sum(it, a);
    "List::Util::product" ("...") |it, a, want| product(it, a, want);
    // (the last one of several equal maximums is returned, but the first minimum)
    "List::Util::min" ("...") |it, a, _| extreme(it, a, |best, v| best > v);
    "List::Util::max" ("...") |it, a, _| extreme(it, a, |best, v| !matches!(best.partial_cmp(&v), Some(Ordering::Greater)));
    "List::Util::minstr" ("...") |it, a, _| extreme_text(it, a, |best, v| best > v);
    "List::Util::maxstr" ("...") |it, a, _| extreme_text(it, a, |best, v| best < v);

    "List::Util::head" ("size, ...") |it, a, _| {
        // (the number has 32 bits)
        let (n, items) = (i64::from(it.iv(&a[0])? as i32), a.len() as i64 - 1);
        let end = if n < 0 { items + n } else { n.min(items) };
        result::list(a[1..(end.max(0) + 1) as usize].to_vec())
    };
    "List::Util::tail" ("size, ...") |it, a, _| {
        let (n, items) = (i64::from(it.iv(&a[0])? as i32), a.len() as i64 - 1);
        let start = if n < 0 { i64::from((n as i32).wrapping_neg()) } else { items - n };
        result::list(a.split_off((start.clamp(0, items) + 1) as usize))
    };
    "List::Util::shuffle" ("...") |it, a, _| {
        let own = own_random();
        for left in (2..=a.len()).rev() {
            let i = random_index(it, own.as_ref(), left)?;
            a.swap(i, left - 1);
        }
        result::list(std::mem::take(a))
    };
    "List::Util::sample" ("...") |it, a, _| {
        let Some(count) = a.first().cloned() else { return result::list(Vec::new()) };
        let count = it.iv(&count)?.max(0) as usize;
        // (the last item takes the place of the number)
        a.swap_remove(0);
        let count = count.min(a.len());
        let own = own_random();
        for done in 0..count {
            let i = random_index(it, own.as_ref(), a.len() - done)?;
            a.swap(done, done + i);
        }
        a.truncate(count);
        result::list(std::mem::take(a))
    };

    "List::Util::uniq" ("...") |it, a, want| unique(it, a, want, |_, v| {
        Ok((v.clone(), (v.is_undef(), objects::text(v))))
    });
    "List::Util::uniqstr" ("...") |it, a, want| unique(it, a, want, |it, v| {
        let s = it.pv(v)?;
        Ok((if v.is_undef() { Sv::Str(s.clone()) } else { v.clone() }, s))
    });
    "List::Util::uniqint" ("...") |it, a, want| unique(it, a, want, |it, v| {
        let n = match v {
            Sv::Int(_) | Sv::Uint(_) => v.clone(),
            v => whole(it.nv(v)?),
        };
        Ok((n.clone(), n.to_pstr()))
    });
    "List::Util::uniqnum" ("...") |it, a, want| unique(it, a, want, |it, v| {
        let n = it.numeric(v)?;
        Ok((if v.is_undef() { Sv::Int(0) } else { v.clone() }, exact(&n)))
    });

    "List::Util::pairs" ("...") |it, a, _| {
        check_pairs(it, a, "pairs")?;
        let pair = |p: &[Sv]| {
            let pair = Sv::list(vec![p[0].clone(), arg(p, 1)]);
            objects::bless(&pair, "List::Util::_Pair".into());
            pair
        };
        result::list(a.chunks(2).map(pair).collect())
    };
    "List::Util::unpairs" ("...") |it, a, _| {
        let mut items = Vec::with_capacity(a.len() * 2);
        for (i, pair) in a.iter().enumerate().filter(|(_, p)| p.is_defined()) {
            let Sv::Array(pair) = pair else {
                return Err(it.error(format!("Not an ARRAY reference at List::Util::unpairs() argument {i}")));
            };
            items.extend([arg(&pair.borrow(), 0), arg(&pair.borrow(), 1)]);
        }
        result::list(items)
    };
    "List::Util::pairkeys" ("...") |it, a, _| {
        check_pairs(it, a, "pairkeys")?;
        result::list(a.chunks(2).map(|p| p[0].clone()).collect())
    };
    "List::Util::pairvalues" ("...") |it, a, _| {
        check_pairs(it, a, "pairvalues")?;
        result::list(a.chunks(2).map(|p| arg(p, 1)).collect())
    };
    "List::Util::pairfirst" (Args "block, ...") |it, a, want| {
        let code = pair_code(it, a, "pairfirst")?;
        let mut found = None;
        with_pairs(it, a, |it, i| {
            let found_it = it.test(&code)?.truthy();
            found = found_it.then_some(i);
            Ok(found_it)
        })?;
        let pair = found.map_or_else(Vec::new, |i| vec![a[i].clone(), arg(a, i + 1)]);
        if want == Want::List { result::list(pair) } else { result::boolean(!pair.is_empty()) }
    };
    "List::Util::pairgrep" (Args "block, ...") |it, a, want| {
        let code = pair_code(it, a, "pairgrep")?;
        let mut found = Vec::new();
        with_pairs(it, a, |it, i| {
            if it.test(&code)?.truthy() {
                found.push(i);
            }
            Ok(false)
        })?;
        if want != Want::List {
            return result::value(found.len());
        }
        result::list(found.into_iter().flat_map(|i| [a[i].clone(), arg(a, i + 1)]).collect())
    };
    "List::Util::pairmap" (Args "block, ...") |it, a, want| {
        let code = pair_code(it, a, "pairmap")?;
        let mut all = Vec::new();
        with_pairs(it, a, |it, _| {
            all.extend(it.call_sub(&code, Vec::new(), Want::List)?.into_list());
            Ok(false)
        })?;
        result::counted(all, want)
    };
}

/// The number of the first argument for which the block (the argument before) is true or false. The block can change
/// `$_`, and with it the arguments.
fn find(it: &mut Interp, a: &mut [Sv], wanted: bool) -> R<Option<usize>> {
    let code = it.code_argument(a.first())?;
    let topic = symtab::topic();
    let old = topic.swap_scalar(None);
    let mut found = Ok(None);
    for (i, v) in a.iter_mut().enumerate().skip(1) {
        let cell = Rc::new(Var::new(v.clone()));
        topic.swap_scalar(Some(cell.clone()));
        let r = it.test(&code);
        *v = cell.take();
        match r {
            Ok(r) if r.truthy() == wanted => found = Ok(Some(i)),
            Ok(_) => continue,
            Err(e) => found = Err(e),
        }
        break;
    }
    topic.swap_scalar(old);
    found
}

/// Variables `$a` and `$b` of the calling package while a block is running.
struct Pair {
    vars: [Rc<symtab::Glob>; 2],
    old: [Option<crate::perl::ScalarRef>; 2],
}

impl Pair {
    fn new(it: &Interp) -> Pair {
        let package = it.calling_package();
        let vars = ["a", "b"].map(|n| symtab::glob(format!("{package}::{n}").as_bytes()));
        let old = [vars[0].swap_scalar(None), vars[1].swap_scalar(None)];
        Pair { vars, old }
    }

    fn set(&self, a: Sv, b: Sv) {
        for (g, v) in self.vars.iter().zip([a, b]) {
            g.swap_scalar(Some(Rc::new(Var::new(v))));
        }
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        for (g, old) in self.vars.iter().zip(&mut self.old) {
            g.swap_scalar(old.take());
        }
    }
}

/// All intermediate results of `reduce`, starting with the first item, or only the last one.
fn reductions(it: &mut Interp, a: &[Sv], all: bool) -> R<Vec<Sv>> {
    let code = it.code_argument(a.first())?;
    let mut results: Vec<Sv> = a.get(1).cloned().into_iter().collect();
    let pair = Pair::new(it);
    for v in a.iter().skip(2) {
        pair.set(results.last().cloned().unwrap_or_default(), v.clone());
        let r = it.test(&code)?;
        if !all {
            results.clear();
        }
        results.push(r);
    }
    Ok(results)
}

fn check_pairs(it: &mut Interp, a: &[Sv], name: &str) -> R<()> {
    if a.len() % 2 == 1 && it.warns_about("misc") { it.warning(format!("Odd number of elements in {name}")) } else { Ok(()) }
}

/// The block in front of a list of pairs.
fn pair_code(it: &mut Interp, a: &[Sv], name: &str) -> R<CodeRef> {
    let code = it.code_argument(a.first())?;
    check_pairs(it, &a[1..], name)?;
    Ok(code)
}

/// Do something for each pair of arguments after the first one, until it returns true. It gets the index of the pair.
fn with_pairs(it: &mut Interp, a: &mut [Sv], mut f: impl FnMut(&mut Interp, usize) -> R<bool>) -> R<()> {
    let pair = Pair::new(it);
    for i in (1..a.len()).step_by(2) {
        pair.set(a[i].clone(), arg(a, i + 1));
        let stop = f(it, i)?;
        a[i] = pair.vars[0].get();
        if let Some(b) = a.get_mut(i + 1) {
            *b = pair.vars[1].get();
        }
        if stop {
            break;
        }
    }
    Ok(())
}

/// The sum is an integer as long as there are only integers, and it isn't too large.
fn sum(it: &mut Interp, a: &[Sv]) -> R<Out> {
    accumulate(it, a, 0, i64::checked_add, |x, y| x + y)
}

fn product(it: &mut Interp, a: &mut [Sv], _: Want) -> R<Out> {
    accumulate(it, a, 1, i64::checked_mul, |x, y| x * y)
}

fn accumulate(
    it: &mut Interp,
    a: &[Sv],
    start: i64,
    exact: fn(i64, i64) -> Option<i64>,
    float: fn(f64, f64) -> f64,
) -> R<Out> {
    let Some((first, rest)) = a.split_first() else { return result::value(start) };
    let mut total = match first {
        Sv::Int(n) => Ok(*n),
        v => Err(it.nv(v)?),
    };
    for v in rest {
        total = match (total, v) {
            (Ok(n), Sv::Int(m)) => exact(n, *m).ok_or_else(|| float(n as f64, *m as f64)),
            // (Perl forgets that this has no sign)
            (Ok(n), Sv::Uint(m)) => exact(n, *m as i64).ok_or_else(|| float(n as f64, *m as f64)),
            (Ok(n), v) => Err(float(n as f64, it.nv(v)?)),
            (Err(n), v) => Err(float(n, it.nv(v)?)),
        };
    }
    match total {
        Ok(n) => result::value(n),
        Err(n) => result::number(n),
    }
}

fn extreme(it: &mut Interp, a: &[Sv], is_better: fn(f64, f64) -> bool) -> R<Out> {
    let Some(mut best) = a.first() else { return result::value(Sv::Undef) };
    let mut value = it.nv(best)?;
    for v in &a[1..] {
        let n = it.nv(v)?;
        if is_better(value, n) {
            (best, value) = (v, n);
        }
    }
    result::value(best.clone())
}

fn extreme_text(it: &mut Interp, a: &[Sv], is_better: fn(&PStr, &PStr) -> bool) -> R<Out> {
    let Some(mut best) = a.first() else { return result::value(Sv::Undef) };
    let mut value = if a.len() > 1 { it.pv(best)? } else { PStr::EMPTY };
    for v in &a[1..] {
        let s = it.pv(v)?;
        if is_better(&value, &s) {
            (best, value) = (v, s);
        }
    }
    result::value(best.clone())
}

/// `$List::Util::RAND`, a function that is called instead of `rand`.
fn own_random() -> Option<CodeRef> {
    match symtab::glob(b"List::Util::RAND").get() {
        Sv::Code(c) => Some(c),
        _ => None,
    }
}

/// A random number below `count`.
fn random_index(it: &mut Interp, own: Option<&CodeRef>, count: usize) -> R<usize> {
    let r = match own {
        Some(code) => {
            let n = it.test(code)?.to_num();
            n - n.floor()
        }
        None => random(),
    };
    Ok(((r * count as f64) as usize).min(count - 1))
}

/// The items that are different from those before them, or their number. `convert` returns the item for the result, and
/// a key that is the same if two items are the same.
fn unique<K: std::hash::Hash + Eq>(
    it: &mut Interp,
    a: &[Sv],
    want: Want,
    convert: fn(&mut Interp, &Sv) -> R<(Sv, K)>,
) -> R<Out> {
    // (a single item isn't converted)
    if let [v] = a {
        if v.is_defined() {
            return result::counted(vec![v.clone()], want);
        }
    }
    let mut seen = FxHashSet::default();
    let mut items = Vec::new();
    for v in a {
        let (item, key) = convert(it, v)?;
        if seen.insert(key) {
            items.push(item);
        }
    }
    result::counted(items, want)
}

/// The integer part of a number. It stays a floating point number if it is too large for an integer.
fn whole(n: f64) -> Sv {
    if n.is_nan() || n >= -(2f64.powi(63)) && n < 2f64.powi(63) {
        Sv::Int(n as i64)
    } else if n > 0.0 && n < 2f64.powi(64) {
        Sv::Uint(n as u64)
    } else {
        Sv::Num(n.trunc())
    }
}

/// A text that is the same for numbers with the same value, even if they have more digits than Perl shows.
fn exact(n: &Sv) -> PStr {
    match n {
        Sv::Num(n) if n.is_nan() => "nan".into(),
        Sv::Num(n) if n.trunc() == *n && n.abs() < 2f64.powi(64) => format!("{}", *n as i128).into(),
        Sv::Num(n) => format!("{n:e}").into(),
        v => v.to_pstr(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ExifTool;

    fn run(name: &str, args: &[Sv]) -> String {
        super::super::load_native("List::Util");
        let code = symtab::glob(format!("List::Util::{name}").as_bytes()).code();
        let r = ExifTool::new().call_code_list(&code, &mut args.to_vec());
        let show = |l: Vec<Sv>| l.iter().map(Sv::to_text).collect::<Vec<_>>().join("|");
        r.map_or_else(|e| e.to_text().into_owned(), show)
    }

    /// perl -MList::Util=sum -e 'print sum(1e15, 1)'
    #[test]
    fn sums_and_extremes() {
        let ints = |l: &[i64]| l.iter().map(|n| Sv::Int(*n)).collect::<Vec<_>>();
        assert_eq!(run("sum", &ints(&[1, 2, 3])), "6");
        assert_eq!(run("sum", &ints(&[i64::MAX, 1])), "9.22337203685478e+18");
        assert_eq!(run("sum", &[Sv::Num(1e15), Sv::Int(1)]), "1e+15");
        assert_eq!(run("sum", &[]), "");
        assert_eq!(run("sum0", &[]), "0");
        assert_eq!(run("product", &ints(&[2, 3, 7])), "42");
        assert_eq!(run("max", &[Sv::str("3abc"), Sv::Int(2)]), "3abc");
        assert_eq!(run("minstr", &[Sv::str("b"), Sv::str("a"), Sv::str("c")]), "a");
    }

    #[test]
    fn parts_of_lists() {
        let list = |n: i64| [n, 1, 2, 3].map(Sv::Int);
        assert_eq!(run("head", &list(2)), "1|2");
        assert_eq!(run("head", &list(-1)), "1|2");
        assert_eq!(run("head", &list(-4)), "");
        assert_eq!(run("tail", &list(2)), "2|3");
        assert_eq!(run("tail", &list(-1)), "2|3");
        assert_eq!(run("tail", &list(9)), "1|2|3");
        assert_eq!(run("uniq", &[Sv::Undef, Sv::str(""), Sv::str("a"), Sv::Undef]), "||a");
        assert_eq!(run("uniqnum", &[Sv::Int(1), Sv::str("1.0"), Sv::Num(1.0), Sv::Int(0)]), "1|0");
        assert_eq!(run("uniqint", &[Sv::Num(1.5), Sv::Int(1), Sv::Num(1e20)]), "1|1e+20");
        assert_eq!(run("pairkeys", &list(0)), "0|2");
    }
}
