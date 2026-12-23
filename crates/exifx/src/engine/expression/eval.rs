// SPDX-License-Identifier: GPL-3.0-or-later
//! Calculation of expressions.

use super::parser::{useless_warning, Comparison, Expr, Op, Part, Pattern};
use crate::engine::{files, ExifTool};
use crate::engine::value::ValueType;
use crate::regex::{quote_text, split_words_limit, Captures, Regex};
use crate::sys::stat::{Access, Stat};
use crate::unicode::wide;
use crate::value::{self, num, take_failure, Hv, Str, Value};
use crate::value::sprintf::try_sprintf;
use crate::value::string::{index, rindex};
use crate::warnings::warn;
use crate::write::shift::shift_time;
use rustc_hash::FxHashMap;
use std::cmp::Ordering;
use std::rc::Rc;
use std::sync::Arc;

/// Why the calculation stops before the end.
pub enum Stop {
    Error(Str),
    /// `return`
    Return(Value),
}

impl<T: Into<Str>> From<T> for Stop {
    fn from(message: T) -> Stop {
        Stop::Error(message.into())
    }
}

type Result<T> = std::result::Result<T, Stop>;

/// The variables of an expression.
pub struct Evaluator<'a> {
    pub et: &'a mut ExifTool,
    /// The value of `$_`.
    pub topic: Value,
    /// The values of tags.
    pub info: Option<&'a Hv>,
    /// Tags that got another value.
    changed: Hv,
    pub vars: FxHashMap<Rc<str>, Value>,
    pub lists: FxHashMap<Rc<str>, Vec<Value>>,
    maps: FxHashMap<Rc<str>, Hv>,
    /// The last match, and its groups.
    groups: Vec<Value>,
    pub end: bool,
    pub end_dir: bool,
}

/// The name of a variable in warnings, or "" if it doesn't have one.
fn name_of(e: &Expr) -> String {
    match e {
        Expr::Var(name) => format!("${name}"),
        Expr::Group(0) => "$&".into(),
        Expr::Group(n) => format!("${n}"),
        Expr::Info(name) => format!("$info{{\"{}\"}}", name.to_text()),
        Expr::Item(list, i) => match (&**list, &**i) {
            (Expr::List(name), Expr::Value(i)) => format!("${name}[{}]", i.to_text()),
            _ => String::new(),
        },
        Expr::Comma(list) if list.len() == 1 => name_of(&list[0]),
        _ => String::new(),
    }
}

/// The result of a test such as `-e`: undefined if there is no such file.
fn test_file(test: u8, name: &Str) -> Value {
    let path = files::path(name);
    let info = if test == b'l' { Stat::of_link(&path) } else { Stat::of(&path) };
    let Ok(info) = info else { return Value::Undef };
    Value::bool(match test {
        b'e' => true,
        b'f' => info.is_file(),
        b'd' => info.is_dir(),
        b'l' => info.is_link(),
        b'z' => info.size == 0,
        b's' if info.size > 0 => return Value::Int(info.size),
        b's' => false,
        b'r' => info.may_access(Access::Read),
        b'w' => info.may_access(Access::Write),
        _ => info.may_access(Access::Execute),
    })
}

/// The text of a value, with a warning if there is none.
fn text(v: &Value, name: &str, op: &str) -> Str {
    if v.is_undef() {
        num::warn_undef_var(name, op);
    }
    v.to_str()
}

/// The result of a function that may have failed.
fn checked(v: Value) -> Result<Value> {
    take_failure().map_or(Ok(v), |e| Err(e.into()))
}

fn compare(comparison: Comparison, order: Option<Ordering>) -> Value {
    let is_true = match comparison {
        Comparison::Equal => order == Some(Ordering::Equal),
        Comparison::Different => order != Some(Ordering::Equal),
        Comparison::Less => order == Some(Ordering::Less),
        Comparison::Greater => order == Some(Ordering::Greater),
        Comparison::NotGreater => order.is_some_and(Ordering::is_le),
        Comparison::NotLess => order.is_some_and(Ordering::is_ge),
        Comparison::Order => return order.map_or(Value::Undef, |o| Value::Int(o as i64)),
    };
    Value::bool(is_true)
}

/// The position of an item, which counts from the end if it is negative.
fn position(i: &Value, len: usize) -> Option<usize> {
    let i = i.to_int();
    usize::try_from(if i < 0 { i + len as i64 } else { i }).ok()
}

/// Calculate something with two values.
fn binary(op: Op, a: (&Value, &str), b: (&Value, &str)) -> Result<Value> {
    let name = op.name();
    if let Op::Text(comparison) = op {
        let (x, y) = (text(a.0, a.1, name), text(b.0, b.1, name));
        return Ok(compare(comparison, Some(x.cmp(&y))));
    }
    match op {
        Op::Concat => return Ok(wide::concat(&[text(a.0, a.1, name), text(b.0, b.1, name)]).into()),
        Op::Repeat => {
            num::check_number(b.0, b.1, name);
            let n = usize::try_from(b.0.to_int()).unwrap_or(0);
            let part = text(a.0, a.1, name);
            if part.len().saturating_mul(n) > 1 << 30 {
                return Err("Out of memory in repeat (x)".into());
            }
            return Ok(Str::from(part.repeat(n)).with_utf8(part.is_utf8()).into());
        }
        // (bits of two texts)
        Op::BitAnd | Op::BitOr | Op::BitXor if matches!((a.0, b.0), (Value::Str(_), Value::Str(_))) => {}
        _ => num::check_operands(a, b, name),
    }
    let (a, b) = (a.0, b.0);
    Ok(match op {
        Op::Add => num::add(a, b),
        Op::Subtract => num::sub(a, b),
        Op::Multiply => num::mul(a, b),
        Op::Divide => num::div(a, b).ok_or("Illegal division by zero")?,
        Op::Modulo => num::rem(a, b).ok_or("Illegal modulus zero")?,
        Op::Power => num::pow(a, b),
        Op::ShiftLeft => num::shl(a, b),
        Op::ShiftRight => num::shr(a, b),
        Op::BitAnd => num::bitop(b'&', a, b),
        Op::BitOr => num::bitop(b'|', a, b),
        Op::BitXor => num::bitop(b'^', a, b),
        Op::Number(comparison) => compare(comparison, num::cmp(a, b)),
        _ => Value::Undef,
    })
}

/// Change a part of a text after `\U`, `\L` or `\Q`, and its first character after `\u` or `\l`.
fn change_case(mut s: Str, modes: &[u8], first: &mut Option<u8>) -> Str {
    for mode in modes {
        s = match mode {
            b'U' => s.uc(),
            b'L' => s.lc(),
            _ => quote_text(&s),
        };
    }
    if !s.is_empty() {
        match first.take() {
            Some(b'u') => return s.ucfirst(),
            Some(_) => return s.lcfirst(),
            None => {}
        }
    }
    s
}

impl<'a> Evaluator<'a> {
    pub fn new(et: &'a mut ExifTool, topic: Value) -> Evaluator<'a> {
        Evaluator {
            et,
            topic,
            info: None,
            changed: Hv::default(),
            vars: FxHashMap::default(),
            lists: FxHashMap::default(),
            maps: FxHashMap::default(),
            groups: Vec::new(),
            end: false,
            end_dir: false,
        }
    }

    /// The result of a whole expression.
    pub fn run(&mut self, e: &Expr) -> std::result::Result<Value, Str> {
        match self.value(e) {
            Ok(v) | Err(Stop::Return(v)) => Ok(v),
            Err(Stop::Error(message)) => Err(message),
        }
    }

    // ---- values ----------------------------------------------------------------------------------

    /// One value. This is the last one of several values, and the number of items of a list.
    fn value(&mut self, e: &Expr) -> Result<Value> {
        Ok(match e {
            Expr::Value(v) => v.clone(),
            Expr::Text(parts) => self.text_of(parts)?,
            Expr::Var(name) if **name == *"_" => self.topic.clone(),
            Expr::Var(name) => self.vars.get(name).cloned().unwrap_or_default(),
            Expr::Group(n) => self.groups.get(*n).cloned().unwrap_or_default(),
            Expr::List(name) => Value::Int(self.lists.get(name).map_or(0, Vec::len) as i64),
            Expr::LastIndex(name) => Value::Int(self.lists.get(name).map_or(0, Vec::len) as i64 - 1),
            Expr::Item(..) => self.items(e)?.pop().unwrap_or_default(),
            Expr::Map(name) => Value::Int(self.maps.get(name).map_or(0, Hv::len) as i64),
            Expr::Entry(name, key) => {
                let key = self.value(key)?.to_str();
                self.maps.get(name).and_then(|map| map.get(&key)).cloned().unwrap_or_default()
            }
            Expr::Info(name) => {
                let v = self.changed.get(name).or_else(|| self.info?.get(name));
                v.cloned().unwrap_or_default()
            }
            Expr::Member(name) => self.et.get(name),
            Expr::Method(name, args) => self.method(name, args)?,
            Expr::Comma(list) => {
                let mut last = Value::Undef;
                for (i, e) in list.iter().enumerate() {
                    // ("$iso => 50" is probably a mistake)
                    if let Some(message) = useless_warning(e).filter(|_| i + 1 < list.len()) {
                        warn(message);
                    }
                    last = self.value(e)?;
                }
                last
            }
            Expr::Assign(target, op, new) => self.assign(target, *op, new)?,
            Expr::Step { target, up, after } => {
                let old = self.value(target)?;
                let new = if *up { num::inc(&old) } else { num::dec(&old) };
                self.set(target, new.clone())?;
                match after {
                    true if old.is_undef() => Value::Int(0),
                    true => old,
                    false => new,
                }
            }
            Expr::Not(e) => Value::bool(!self.value(e)?.truthy()),
            Expr::Negative(e) => {
                let v = self.value(e)?;
                let is_name = matches!(&v, Value::Str(s) if s.first().is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_'));
                if !is_name {
                    num::check_number(&v, &name_of(e), "negation (-)");
                }
                num::neg(&v)
            }
            Expr::Complement(e) => {
                let v = self.value(e)?;
                if v.is_undef() {
                    num::warn_undef_var(&name_of(e), "1's complement (~)");
                }
                // (the text of a false condition is empty, but it is the number 0)
                num::bitnot(if matches!(&v, Value::Str(s) if Value::is_false_string(s)) { &Value::Int(0) } else { &v })
            }
            Expr::Binary(op, a, b) => {
                let left = self.value(a)?;
                match op {
                    Op::And if !left.truthy() => left,
                    Op::Or if left.truthy() => left,
                    Op::Defined if left.is_defined() => left,
                    Op::And | Op::Or | Op::Defined => self.value(b)?,
                    Op::Xor => Value::bool(left.truthy() != self.value(b)?.truthy()),
                    _ => {
                        let right = self.value(b)?;
                        binary(*op, (&left, &name_of(a)), (&right, &name_of(b)))?
                    }
                }
            }
            Expr::Chain(first, list) => {
                let (mut left, mut name) = (self.value(first)?, name_of(first));
                let mut result = Value::Undef;
                for (op, e) in list {
                    let right = self.value(e)?;
                    let right_name = name_of(e);
                    result = binary(*op, (&left, &name), (&right, &right_name))?;
                    if !result.truthy() {
                        break;
                    }
                    (left, name) = (right, right_name);
                }
                result
            }
            Expr::Choice(parts) => {
                let [condition, yes, no] = &**parts;
                if self.value(condition)?.truthy() { self.value(yes)? } else { self.value(no)? }
            }
            Expr::FileTest(test, file) => {
                let v = self.value(file)?;
                test_file(*test, &text(&v, &name_of(file), &format!("-{}", char::from(*test))))
            }
            Expr::Range(..) | Expr::Each("map" | "grep", ..) => Value::Int(self.items(e)?.len() as i64),
            Expr::Each(..) => Value::Undef,
            Expr::Match(target, pattern) => {
                let subject = self.subject(target, "pattern match (m//)")?;
                let re = self.regex(pattern)?;
                let found = re.captures(&subject);
                if let Some(m) = &found {
                    self.remember(m);
                }
                Value::bool(found.is_some())
            }
            Expr::Replace { target, pattern, new, copy } => self.replace(target, pattern, new, *copy)?,
            Expr::Translate { target, table, copy } => {
                let subject = self.subject(target, "transliteration (tr///)")?;
                let (new, n) = table.apply_to(&subject);
                if *copy {
                    new.into()
                } else {
                    if new != subject {
                        self.set(target, new.into())?;
                    }
                    Value::Int(n as i64)
                }
            }
            Expr::Call(name, args) => self.call(name, args)?,
            Expr::Block(list) => {
                let mut last = Value::Undef;
                for e in list {
                    last = self.value(e)?;
                }
                last
            }
            Expr::If(blocks, other) => {
                for (condition, block) in blocks {
                    let v = self.value(condition)?;
                    if v.truthy() {
                        return self.value(block);
                    }
                    if other.is_none() && blocks.len() == 1 {
                        return Ok(v);
                    }
                }
                other.as_ref().map_or(Ok(Value::Undef), |e| self.value(e))?
            }
            Expr::Return(e) => {
                let v = match e.as_deref() {
                    None => Value::Undef,
                    Some(Expr::Comma(list)) => self.all_items(list)?.pop().unwrap_or_default(),
                    Some(e) => self.value(e)?,
                };
                return Err(Stop::Return(v));
            }
        })
    }

    /// All values of a list.
    fn items(&mut self, e: &Expr) -> Result<Vec<Value>> {
        Ok(match e {
            Expr::List(name) => self.lists.get(name).cloned().unwrap_or_default(),
            Expr::Map(name) => {
                let map = self.maps.get(name).into_iter().flat_map(Hv::iter);
                map.flat_map(|(key, v)| [Value::from(key), v.clone()]).collect()
            }
            Expr::Call(name @ ("keys" | "values"), args) => {
                let Expr::Map(map) = &args[0] else { return Ok(Vec::new()) };
                let map = self.maps.get(map).into_iter().flat_map(Hv::iter);
                map.map(|(key, v)| if *name == "keys" { Value::from(key) } else { v.clone() }).collect()
            }
            Expr::Comma(list) => {
                let mut items = Vec::new();
                for e in list {
                    items.append(&mut self.items(e)?);
                }
                items
            }
            Expr::Item(list, i) => {
                let list = self.items(list)?;
                let indices = self.items(i)?;
                // (nothing is the result if there isn't any item)
                if list.is_empty() && indices.len() > 1 {
                    return Ok(Vec::new());
                }
                let item = |i: &Value| position(i, list.len()).and_then(|i| list.get(i).cloned()).unwrap_or_default();
                indices.iter().map(item).collect()
            }
            Expr::Range(a, b) => {
                let (from, to) = (self.value(a)?, self.value(b)?);
                num::check_operands((&from, &name_of(a)), (&to, &name_of(b)), "range (or flop)");
                let (from, to) = (from.to_int(), to.to_int());
                if to.saturating_sub(from) > 1_000_000 {
                    return Err("Too many items in a range".into());
                }
                (from..=to).map(Value::Int).collect()
            }
            Expr::Choice(parts) => {
                let [condition, yes, no] = &**parts;
                if self.value(condition)?.truthy() { self.items(yes)? } else { self.items(no)? }
            }
            Expr::Match(target, pattern) => {
                let subject = self.subject(target, "pattern match (m//)")?;
                let re = self.regex(pattern)?;
                let mut items = Vec::new();
                for m in re.captures_iter(&subject) {
                    self.remember(&m);
                    // (without groups this is the text for /g, and 1 otherwise)
                    if pattern.all && m.len() < 2 {
                        items.push(m.value(0));
                    } else {
                        items.extend(m.to_list());
                    }
                    if !pattern.all {
                        break;
                    }
                }
                items
            }
            Expr::Each(name, body, list) => self.for_each(name, body, list)?,
            Expr::Call("split", args) => self.split(args)?,
            Expr::Call("reverse", args) => {
                let mut items = self.all_items(args)?;
                items.reverse();
                items
            }
            Expr::Block(list) => {
                let Some((last, first)) = list.split_last() else { return Ok(Vec::new()) };
                for e in first {
                    self.value(e)?;
                }
                self.items(last)?
            }
            Expr::Assign(target, None, _) if matches!(**target, Expr::List(_) | Expr::Map(_) | Expr::Comma(_)) => {
                self.value(e)?;
                self.items(target)?
            }
            e => vec![self.value(e)?],
        })
    }

    fn all_items(&mut self, list: &[Expr]) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        for e in list {
            items.append(&mut self.items(e)?);
        }
        Ok(items)
    }

    /// `map`, `grep` and `sort`
    fn for_each(&mut self, name: &str, body: &Expr, list: &Expr) -> Result<Vec<Value>> {
        let items = self.items(list)?;
        if name == "sort" {
            return self.sort(body, items);
        }
        let old = self.topic.clone();
        let mut out = Vec::new();
        for item in items {
            self.topic = item;
            if name == "map" {
                out.append(&mut self.items(body)?);
            } else if self.value(body)?.truthy() {
                out.push(self.topic.clone());
            }
        }
        self.topic = old;
        Ok(out)
    }

    fn sort(&mut self, body: &Expr, mut items: Vec<Value>) -> Result<Vec<Value>> {
        let [a, b] = ["a", "b"].map(Rc::<str>::from);
        let old = [self.vars.get(&a).cloned(), self.vars.get(&b).cloned()];
        let mut stop = None;
        items.sort_by(|x, y| {
            if stop.is_some() {
                return Ordering::Equal;
            }
            self.vars.insert(a.clone(), x.clone());
            self.vars.insert(b.clone(), y.clone());
            match self.value(body) {
                Ok(v) => v.to_num().partial_cmp(&0.0).unwrap_or(Ordering::Equal),
                Err(e) => {
                    stop = Some(e);
                    Ordering::Equal
                }
            }
        });
        for (name, old) in [a, b].into_iter().zip(old) {
            match old {
                Some(v) => _ = self.vars.insert(name, v),
                None => _ = self.vars.remove(&name),
            }
        }
        stop.map_or(Ok(items), Err)
    }

    /// The text for something in double quotes, or the source of a pattern.
    fn text_of(&mut self, parts: &[Part]) -> Result<Value> {
        let mut out: Vec<Str> = Vec::with_capacity(parts.len());
        let mut modes: Vec<u8> = Vec::new();
        let mut first = None;
        let op = if parts.len() == 1 { "string" } else { "concatenation (.) or string" };
        for part in parts {
            let s = match part {
                Part::Text(s) => s.clone(),
                Part::Value(e) => text(&self.value(e)?, &name_of(e), op),
                Part::List(e) => {
                    let items = self.items(e)?;
                    let items: Vec<Str> = items.iter().map(|v| text(v, "", "join or string")).collect();
                    wide::join(&" ".into(), &items)
                }
                Part::Mode(mode) => {
                    match mode {
                        b'E' => _ = modes.pop(),
                        b'u' | b'l' => first = Some(*mode),
                        // (only one of these is possible at the same time)
                        mode => {
                            modes.retain(|m| *m == b'Q' || *mode == b'Q');
                            modes.push(*mode);
                        }
                    }
                    continue;
                }
            };
            out.push(change_case(s, &modes, &mut first));
        }
        Ok(wide::concat(&out).into())
    }

    // ---- changes ---------------------------------------------------------------------------------

    fn assign(&mut self, target: &Expr, op: Option<Op>, new: &Expr) -> Result<Value> {
        if let Expr::List(_) | Expr::Map(_) | Expr::Comma(_) = target {
            let items = self.items(new)?;
            let count = items.len();
            self.set_items(target, items)?;
            return Ok(Value::Int(count as i64));
        }
        let v = match op {
            None => self.value(new)?,
            Some(op) => {
                let old = self.value(target)?;
                match op {
                    Op::And if !old.truthy() => return Ok(old),
                    Op::Or if old.truthy() => return Ok(old),
                    Op::Defined if old.is_defined() => return Ok(old),
                    Op::And | Op::Or | Op::Defined => self.value(new)?,
                    _ => {
                        let right = self.value(new)?;
                        // (these don't mind if there was no value before)
                        let old = match (old, op) {
                            (Value::Undef, Op::Concat) => Str::EMPTY.into(),
                            (Value::Undef, Op::Add | Op::Subtract | Op::BitOr | Op::BitXor) => Value::Int(0),
                            (old, _) => old,
                        };
                        binary(op, (&old, &name_of(target)), (&right, &name_of(new)))?
                    }
                }
            }
        };
        self.set(target, v.clone())?;
        Ok(v)
    }

    /// Give several variables the values of a list.
    fn set_items(&mut self, target: &Expr, items: Vec<Value>) -> Result<()> {
        let targets = match target {
            Expr::Comma(targets) => &targets[..],
            target => std::slice::from_ref(target),
        };
        let mut items = items.into_iter();
        for target in targets {
            match target {
                Expr::List(name) => _ = self.lists.insert(name.clone(), items.by_ref().collect()),
                Expr::Map(name) => {
                    let mut map = Hv::default();
                    while let Some(key) = items.next() {
                        let v = items.next();
                        if v.is_none() {
                            warn("Odd number of elements in hash assignment\n");
                        }
                        map.insert(key.to_str(), v.unwrap_or_default());
                    }
                    self.maps.insert(name.clone(), map);
                }
                Expr::Call(..) => _ = items.next(), // (undef)
                target => self.set(target, items.next().unwrap_or_default())?,
            }
        }
        Ok(())
    }

    fn set(&mut self, target: &Expr, v: Value) -> Result<()> {
        match target {
            Expr::Var(name) if **name == *"_" => self.topic = v,
            Expr::Var(name) => _ = self.vars.insert(name.clone(), v),
            Expr::Info(name) => _ = self.changed.insert(name.clone(), v),
            Expr::Entry(name, key) => {
                let key = self.value(key)?.to_str();
                self.maps.entry(name.clone()).or_default().insert(key, v);
            }
            Expr::Assign(target, ..) => self.set(target, v)?,
            // a part of a text
            Expr::Call(_, args) => {
                let text = self.value(&args[0])?.to_str();
                let start = self.value(&args[1])?.to_int();
                let len = args.get(2).map(|e| self.value(e)).transpose()?.filter(Value::is_defined).map(|v| v.to_int());
                let (from, to) = text.clip(start, len).ok_or("substr outside of string")?;
                self.set(&args[0], wide::concat(&[text.slice(..from), v.to_str(), text.slice(to..)]).into())?;
            }
            Expr::Item(list, i) => {
                let Expr::List(name) = &**list else { return Ok(()) };
                let i = self.value(i)?;
                let list = self.lists.entry(name.clone()).or_default();
                let i = position(&i, list.len()).filter(|i| *i < 1_000_000);
                let i = i.ok_or("Modification of non-creatable array value attempted")?;
                if i >= list.len() {
                    list.resize(i + 1, Value::Undef);
                }
                list[i] = v;
            }
            _ => {}
        }
        Ok(())
    }

    // ---- patterns --------------------------------------------------------------------------------

    /// The text that an operator is applied to.
    fn subject(&mut self, target: &Expr, op: &str) -> Result<Str> {
        let v = self.value(target)?;
        Ok(text(&v, &name_of(target), op))
    }

    fn regex(&mut self, pattern: &Pattern) -> Result<Arc<Regex>> {
        let source = self.value(&pattern.source)?;
        let source = text(&source, &name_of(&pattern.source), "regexp compilation");
        Ok(Regex::cached(&source, &pattern.flags)?)
    }

    fn remember(&mut self, m: &Captures<'_>) {
        self.groups = (0..=m.last_group().max(m.len().saturating_sub(1))).map(|i| m.value(i)).collect();
    }

    fn replace(&mut self, target: &Expr, pattern: &Pattern, new: &Expr, copy: bool) -> Result<Value> {
        let subject = self.subject(target, "substitution (s///)")?;
        let re = self.regex(pattern)?;
        let mut out: Vec<Str> = Vec::new();
        let mut pos = 0;
        let mut count = 0;
        for m in re.replaced_iter(&subject) {
            self.remember(&m);
            let new_text = self.value(new)?;
            out.push(subject.slice(pos..m.start()));
            out.push(text(&new_text, &name_of(new), "substitution iterator"));
            pos = m.end();
            count += 1;
            if !pattern.all {
                break;
            }
        }
        if count == 0 {
            return Ok(if copy { subject.into() } else { Value::bool(false) });
        }
        out.push(subject.slice(pos..subject.len()));
        let result = Value::from(wide::concat(&out));
        if copy {
            return Ok(result);
        }
        self.set(target, result)?;
        Ok(Value::Int(count))
    }

    // ---- functions -------------------------------------------------------------------------------

    /// `split PATTERN, TEXT, LIMIT`
    fn split(&mut self, args: &[Expr]) -> Result<Vec<Value>> {
        let subject = match args.get(1) {
            Some(e) => self.value(e)?,
            None => self.topic.clone(),
        };
        let subject = text(&subject, &args.get(1).map_or("$_".into(), name_of), "split");
        let limit = args.get(2).map_or(Ok(Value::Int(0)), |e| self.value(e))?.to_int();
        let words = |s: &Str| split_words_limit(s, limit, false).into_iter().map(Value::from).collect();
        let re = match args.first() {
            None => return Ok(words(&subject)),
            Some(Expr::Match(_, pattern)) => self.regex(pattern)?,
            Some(e) => {
                let separator = self.value(e)?.to_str();
                if &separator[..] == b" " {
                    return Ok(words(&subject));
                }
                Regex::cached(&separator, "")?
            }
        };
        Ok(re.split_values(&subject, limit))
    }

    fn method(&mut self, name: &str, args: &[Expr]) -> Result<Value> {
        let args = self.all_items(args)?;
        let Some(first) = args.first() else { return Err(format!("Not enough arguments for {name}").into()) };
        Ok(match name {
            "ConvertDateTime" => self.et.convert_date_time(first)?,
            "GetValue" => {
                let ty = match args.get(1).map(Value::to_text).as_deref() {
                    None => None,
                    Some("ValueConv") => Some(ValueType::ValueConv),
                    Some("PrintConv") => Some(ValueType::PrintConv),
                    Some("Raw") => Some(ValueType::Raw),
                    Some(other) => return Err(format!("Unknown type of value: {other}").into()),
                };
                match self.et.get_value(first.to_str(), ty) {
                    Value::Array(list) => {
                        let list: Vec<Str> = list.borrow().iter().map(Value::to_str).collect();
                        wide::join(&self.et.options.list_sep, &list).into()
                    }
                    v => v,
                }
            }
            "GetDescription" => self.et.get_description(&first.to_str()).into(),
            "GetGroup" => self.et.get_group(&first.to_str(), args.get(1).map_or(0, Value::to_int) as _).into(),
            // (a parameter of the user)
            "Options" if args.len() == 2 && &first.to_str()[..] == b"UserParam" => {
                let key = args[1].to_str().lc();
                match self.et.option("UserParam") {
                    Value::Hash(params) => params.borrow().get(&key).cloned().unwrap_or_default(),
                    _ => Value::Undef,
                }
            }
            _ if args.len() > 1 => return Err("Options can't be changed in expressions".into()),
            _ => self.et.option(&first.to_text()),
        })
    }

    fn call(&mut self, name: &str, args: &[Expr]) -> Result<Value> {
        match name {
            "split" => return Ok(Value::Int(self.split(args)?.len() as i64)),
            "defined" => {
                return Ok(Value::bool(match &args[0] {
                    Expr::List(name) => self.lists.get(name).is_some_and(|l| !l.is_empty()),
                    e => self.value(e)?.is_defined(),
                }));
            }
            "undef" => {
                match args.first() {
                    Some(Expr::List(name)) => _ = self.lists.insert(name.clone(), Vec::new()),
                    Some(target) => self.set(target, Value::Undef)?,
                    None => {}
                }
                return Ok(Value::Undef);
            }
            "exists" | "delete" => {
                let Expr::Entry(map, key) = &args[0] else {
                    let Expr::Info(key) = &args[0] else { return Ok(Value::Undef) };
                    return Ok(Value::bool(self.info.is_some_and(|info| info.contains_key(key))));
                };
                let key = self.value(key)?.to_str();
                let map = self.maps.entry(map.clone()).or_default();
                return Ok(match name {
                    "exists" => Value::bool(map.contains_key(&key)),
                    _ => map.shift_remove(&key).unwrap_or_default(),
                });
            }
            "keys" | "values" => return self.value(&args[0]),
            "push" | "unshift" => {
                let Expr::List(list) = &args[0] else { return Ok(Value::Undef) };
                let new = self.all_items(&args[1..])?;
                let list = self.lists.entry(list.clone()).or_default();
                let at = if name == "push" { list.len() } else { 0 };
                list.splice(at..at, new);
                return Ok(Value::Int(list.len() as i64));
            }
            "pop" | "shift" => {
                let Expr::List(list) = &args[0] else { return Ok(Value::Undef) };
                let list = self.lists.entry(list.clone()).or_default();
                return Ok(match name {
                    "pop" => list.pop().unwrap_or_default(),
                    _ if list.is_empty() => Value::Undef,
                    _ => list.remove(0),
                });
            }
            "reverse" => {
                let items = if args.is_empty() { vec![self.topic.clone()] } else { self.all_items(args)? };
                let items: Vec<Str> = items.iter().map(|v| text(v, "", "reverse")).collect();
                return Ok(wide::concat(&items).reversed().into());
            }
            "join" => {
                let items = self.all_items(args)?;
                let Some((separator, items)) = items.split_first() else { return Ok(Value::Undef) };
                let items: Vec<Str> = items.iter().map(|v| text(v, "", "join or string")).collect();
                return Ok(wide::join(&separator.to_str(), &items).into());
            }
            "sprintf" => {
                let items = self.all_items(args)?;
                let Some((format, items)) = items.split_first() else { return Ok(Value::Undef) };
                return Ok(try_sprintf(&format.to_str(), items)?.into());
            }
            "die" | "warn" => {
                let items: Vec<Str> = self.all_items(args)?.iter().map(Value::to_str).collect();
                let message = wide::concat(&items);
                if name == "die" {
                    return Err(if message.is_empty() { "Died".into() } else { message }.into());
                }
                warn(if message.is_empty() { "Warning: something's wrong".into() } else { message });
                return Ok(Value::Int(1));
            }
            "scalar" => return self.value(&args[0]),
            "time" => return Ok(Value::Int(crate::sys::time::now() as i64)),
            "End" => {
                self.end = true;
                return Ok(Value::Int(1));
            }
            "EndDir" => {
                self.end_dir = true;
                return Ok(Value::Int(1));
            }
            "SetTags" => {
                let tags = self.all_items(args)?;
                let (image, result) = self.et.set_tags(&self.topic, &tags);
                self.topic = image;
                return Ok(Value::Int(result));
            }
            _ => {}
        }
        let mut vals = Vec::with_capacity(args.len());
        for e in args {
            vals.push(self.value(e)?);
        }
        let name_of_arg = |i: usize| args.get(i).map_or(String::new(), name_of);
        let text_of_arg = |i: usize| text(&vals[i], &name_of_arg(i), name);
        match name {
            "index" | "rindex" => {
                let (s, what) = (text_of_arg(0), text_of_arg(1));
                let (s, what) = if s.is_utf8() || what.is_utf8() { (s.upgraded(), what.upgraded()) } else { (s, what) };
                let from = vals.get(2).map(|v| s.byte_position(usize::try_from(v.to_int()).unwrap_or(0)));
                let found = match name {
                    "index" => index(&s, &what, from.unwrap_or(0).min(s.len())),
                    _ => rindex(&s, &what, from.unwrap_or(usize::MAX)),
                };
                Ok(Value::Int(found.map_or(-1, |at| s.char_position(at) as i64)))
            }
            "substr" => {
                let s = text_of_arg(0);
                let start = vals[1].to_int();
                let len = vals.get(2).filter(|v| v.is_defined()).map(Value::to_int);
                let part = s.try_substr(start, len);
                if let (Some(new), Some((a, b))) = (vals.get(3), s.clip(start, len)) {
                    let new = wide::concat(&[s.slice(..a), new.to_str(), s.slice(b..)]);
                    self.set(&args[0], new.into())?;
                }
                Ok(part.into())
            }
            "atan2" => checked(value::atan2(&vals[0], &vals[1])),
            "DateFmt" => {
                self.topic = self.et.date_fmt(&self.topic, &vals[0]);
                checked(self.topic.clone())
            }
            "NoDups" => {
                self.topic = self.et.no_dups(&self.topic, vals.first().is_some_and(Value::truthy));
                Ok(self.topic.clone())
            }
            "ShiftTime" => {
                // (the result is a message if this isn't possible)
                let (target, shift, dir) = if vals.len() == 1 {
                    (None, &vals[0], 0)
                } else {
                    (Some(&args[0]), &vals[1], vals.get(2).map_or(0, Value::to_int))
                };
                let mut date = target.map_or(&self.topic, |_| &vals[0]).to_str();
                let result = shift_time(&mut date, &shift.to_str(), dir, None);
                if result.is_ok() {
                    match target {
                        Some(target) => self.set(target, date.into())?,
                        None => self.topic = date.into(),
                    }
                }
                Ok(result.err().into())
            }
            "length" if vals[0].is_undef() => Ok(Value::Undef),
            "length" => Ok(Value::Int(vals[0].to_str().char_count() as i64)),
            "lc" => Ok(text_of_arg(0).lc().into()),
            "uc" => Ok(text_of_arg(0).uc().into()),
            "lcfirst" => Ok(text_of_arg(0).lcfirst().into()),
            "ucfirst" => Ok(text_of_arg(0).ucfirst().into()),
            "quotemeta" => Ok(quote_text(&text_of_arg(0)).into()),
            "ord" => Ok(Value::uint(text_of_arg(0).chars().next().unwrap_or(0))),
            "hex" => Ok(num::hex(&text_of_arg(0))),
            "oct" => Ok(num::oct(&text_of_arg(0))),
            _ => {
                let mut v = &vals[0];
                if v.is_undef() {
                    num::warn_undef_var(&name_of_arg(0), name);
                    v = &Value::Int(0);
                }
                let function = match name {
                    "int" => value::int,
                    "abs" => value::abs,
                    "sqrt" => value::sqrt,
                    "exp" => value::exp,
                    "log" => value::ln,
                    "sin" => value::sin,
                    "cos" => value::cos,
                    _ => value::chr,
                };
                checked(function(v))
            }
        }
    }
}
