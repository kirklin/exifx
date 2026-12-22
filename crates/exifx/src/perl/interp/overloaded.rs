// SPDX-License-Identifier: GPL-3.0-or-later
//! Operators that a class defines for its objects (`use overload`).
//!
//! This follows the function `Perl_amagic_call` of Perl, which finds the function for an operator, or another
//! operator that can be used instead.

use super::{Interp, Out, Place, Want, R};
use crate::perl::ast::*;
use crate::perl::overload::{self, Fallback};
use crate::perl::regex::Regex;
use crate::perl::{objects, CodeRef, PStr, Sv};
use std::rc::Rc;
use std::sync::Arc;

/// How often the result of a conversion is converted again if it is an object as well.
const MAX_CONVERSIONS: usize = 100;

/// The operators of the class of an operand.
struct Class {
    name: PStr,
    fallback: Fallback,
}

impl Interp<'_> {
    /// The operators of an object. `None` if it has none.
    fn operators_of(&self, v: &Sv) -> Option<Class> {
        if !self.line.warnings.has_operators() {
            return None;
        }
        let name = overload::class_of(v)?;
        let fallback = overload::fallback(&name);
        Some(Class { name, fallback })
    }
}

/// The operator that can be used instead of a comparison.
fn comparison(op: &str) -> Option<&'static str> {
    match op {
        "<" | "<=" | ">" | ">=" | "==" | "!=" => Some("<=>"),
        "lt" | "le" | "gt" | "ge" | "eq" | "ne" => Some("cmp"),
        _ => None,
    }
}

impl BinOp {
    /// The operator as it is written.
    pub(super) fn symbol(self) -> &'static str {
        use BinOp::*;
        match self {
            Add => "+",
            Sub => "-",
            Mul => "*",
            Div => "/",
            Mod => "%",
            Pow => "**",
            Concat => ".",
            Repeat => "x",
            Shl => "<<",
            Shr => ">>",
            BitAnd | NumAnd => "&",
            BitOr | NumOr => "|",
            BitXor | NumXor => "^",
            TextAnd => "&.",
            TextOr => "|.",
            TextXor => "^.",
            NumEq => "==",
            NumNe => "!=",
            NumLt => "<",
            NumGt => ">",
            NumLe => "<=",
            NumGe => ">=",
            NumCmp => "<=>",
            StrEq => "eq",
            StrNe => "ne",
            StrLt => "lt",
            StrGt => "gt",
            StrLe => "le",
            StrGe => "ge",
            Int(_) => self.base().symbol(),
            StrCmp => "cmp",
            Xor => "xor",
        }
    }
}

/// A constant with the value of an expression, which isn't evaluated again. If it has none, the expression is only used
/// to give a warning about this.
fn value_of(v: Sv, e: &Expr) -> Expr {
    match (v, e) {
        (Sv::Undef, Expr::Lex(s)) => Expr::Lex(*s),
        (Sv::Undef, Expr::Pkg(g)) => Expr::Pkg(g.clone()),
        (v, _) => Expr::Const(v),
    }
}

impl Interp<'_> {
    /// The function of a class for an operator.
    fn operator(&mut self, class: &Class, op: &str) -> R<Option<CodeRef>> {
        overload::method(&class.name, op).map_err(|e| self.die(e))
    }

    /// Call the function for an operator.
    fn call_operator(&mut self, code: &CodeRef, args: Vec<Sv>) -> R<Sv> {
        self.call_code(code, args, Want::Scalar).map(Out::into_scalar)
    }

    /// `x op y` if one of the operands is an object with operators. `assign` is set for `x op= y`: then the
    /// function may change its first operand, so that this gets a copy of its own if anything else refers to it.
    /// `None` means that the operator treats the operands like other values.
    /// The operator `~~` of an object.
    pub(super) fn overloaded_smart_match(&mut self, object: &Sv, other: &Sv, swapped: bool) -> R<Option<Sv>> {
        let Some(class) = self.operators_of(object) else { return Ok(None) };
        let Some(code) = self.operator(&class, "~~")? else { return Ok(None) };
        self.call_operator(&code, vec![object.clone(), other.clone(), Sv::bool(swapped)]).map(Some)
    }

    pub(super) fn overloaded(&mut self, op: &str, x: &Sv, y: &Sv, assign: Option<&Place>) -> R<Option<Sv>> {
        let left = self.operators_of(x);
        let with_assign = format!("{op}=");
        let name = if assign.is_some() { &with_assign } else { op };
        // (the first operand as the function gets it)
        let mut x = x.clone();
        if let Some(c) = &left {
            let mut code = self.operator(c, name)?;
            let is_own = code.is_some();
            if code.is_none() && assign.is_some() && c.fallback > Fallback::Never {
                code = self.operator(c, op)?;
            }
            if let Some(code) = code {
                if let Some(place) = assign.filter(|_| is_own) {
                    x = self.own_copy(place, x, 3)?;
                }
                let swapped = if assign.is_some() { Sv::Undef } else { Sv::bool(false) };
                return self.call_operator(&code, vec![x, y.clone(), swapped]).map(Some);
            }
        }
        let right = self.operators_of(y);
        if let Some(c) = &right {
            if let Some(code) = self.operator(c, op)? {
                return self.call_operator(&code, vec![y.clone(), x, Sv::bool(true)]).map(Some);
            }
        }
        if left.is_none() && right.is_none() {
            return Ok(None);
        }
        let may_replace = |c: &Option<Class>| c.as_ref().is_some_and(|c| c.fallback > Fallback::Never);
        if may_replace(&left) || may_replace(&right) {
            if matches!(op, "." | "x") {
                return Ok(None); // (this uses the strings)
            }
            if let Some(other) = comparison(op) {
                let mut found = None;
                if let Some(c) = &left {
                    found = self.operator(c, other)?.map(|code| (code, false));
                }
                if let (None, Some(c)) = (&found, &right) {
                    found = self.operator(c, other)?.map(|code| (code, true));
                }
                if let Some((code, swapped)) = found {
                    let args = if swapped { [y.clone(), x] } else { [x, y.clone()] };
                    let [a, b] = args;
                    let order = self.call_operator(&code, vec![a, b, Sv::bool(swapped)])?;
                    let order = self.number(&order)?.to_int();
                    return Ok(Some(Sv::bool(match op {
                        "<" | "lt" => order < 0,
                        "<=" | "le" => order <= 0,
                        ">" | "gt" => order > 0,
                        ">=" | "ge" => order >= 0,
                        "==" | "eq" => order == 0,
                        _ => order != 0,
                    })));
                }
            }
        }
        // a function for everything that isn't defined
        for (class, swapped) in [(&left, false), (&right, true)] {
            let Some(c) = class else { continue };
            if let Some(code) = self.operator(c, "nomethod")? {
                if let Some(place) = assign.filter(|_| !swapped) {
                    x = self.own_copy(place, x, 3)?;
                }
                let args = if swapped { [y.clone(), x] } else { [x, y.clone()] };
                let [a, b] = args;
                let how = match assign {
                    Some(_) if !swapped => Sv::Undef,
                    _ => Sv::bool(swapped),
                };
                return self.call_operator(&code, vec![a, b, how, name.into()]).map(Some);
            }
        }
        let is_default = |c: &Option<Class>| c.as_ref().is_none_or(|c| c.fallback == Fallback::Always);
        if is_default(&left) && is_default(&right) {
            return Ok(None);
        }
        let describe = |c: &Option<Class>| match c {
            Some(c) => format!("in overloaded package {}", c.name),
            None => "has no overloaded magic".into(),
        };
        let message = format!(
            "Operation \"{name}\": no method found,\n\tleft argument {},\n\tright argument {}",
            describe(&left),
            describe(&right)
        );
        Err(self.die(message))
    }

    /// The object in a variable that is about to be changed. If there are other references to it, the variable gets a
    /// copy, which the function for `=` makes.
    fn own_copy(&mut self, place: &Place, x: Sv, owners: usize) -> R<Sv> {
        let count = match &x {
            Sv::Ref(r) => Rc::strong_count(r),
            Sv::Array(r) => Rc::strong_count(r),
            Sv::Hash(r) => Rc::strong_count(r),
            _ => 0,
        };
        if count <= owners {
            return Ok(x);
        }
        match self.overloaded_unary("=", &x)? {
            Some(copy) if copy.is_ref() => {
                self.store(place, copy.clone())?;
                Ok(copy)
            }
            Some(_) => Err(self.die("Copy method did not return a reference")),
            None => Ok(x),
        }
    }

    /// The result of an operator with one operand if this is an object that has it, or something that can be
    /// used instead.
    pub(super) fn overloaded_unary(&mut self, op: &str, x: &Sv) -> R<Option<Sv>> {
        let Some(class) = self.operators_of(x) else { return Ok(None) };
        let args = || vec![x.clone(), Sv::Undef, Sv::bool(false)];
        if let Some(code) = self.operator(&class, op)? {
            return self.call_operator(&code, args()).map(Some);
        }
        if class.fallback > Fallback::Never {
            let others: &[&str] = match op {
                "bool" => &["0+", "\"\""],
                "0+" => &["\"\"", "bool"],
                "\"\"" => &["0+", "bool"],
                "!" => &["bool", "0+", "\"\""],
                _ => &[],
            };
            for other in others {
                if let Some(code) = self.operator(&class, other)? {
                    let v = self.call_operator(&code, args())?;
                    return Ok(Some(if op == "!" { Sv::bool(!self.truth(&v)?) } else { v }));
                }
            }
            match op {
                "neg" => {
                    if let Some(code) = self.operator(&class, "-")? {
                        return self.call_operator(&code, vec![x.clone(), Sv::Int(0), Sv::bool(true)]).map(Some);
                    }
                }
                "abs" => {
                    let can_compare = self.operator(&class, "<")?.is_some() || self.operator(&class, "<=>")?.is_some();
                    let negate = self.operator(&class, "neg")?;
                    let subtract = self.operator(&class, "-")?;
                    if can_compare && (negate.is_some() || subtract.is_some()) {
                        let is_negative = self.overloaded("<", x, &Sv::Int(0), None)?.unwrap_or_default();
                        if !self.truth(&is_negative)? {
                            return Ok(Some(x.clone()));
                        }
                        return match (negate, subtract) {
                            (Some(code), _) => self.call_operator(&code, args()).map(Some),
                            (_, Some(code)) => {
                                self.call_operator(&code, vec![x.clone(), Sv::Int(0), Sv::bool(true)]).map(Some)
                            }
                            _ => Ok(None),
                        };
                    }
                }
                // (a simple value in a scalar is copied without a function)
                "=" => {
                    if let Sv::Ref(r) = x {
                        let v = r.borrow().clone();
                        if !v.is_ref() {
                            let copy = Sv::new_ref(v);
                            objects::bless(&copy, class.name.clone());
                            return Ok(Some(copy));
                        }
                    }
                }
                // (these are done in the usual way)
                "int" | "<>" | "-X" | "qr" | "${}" | "@{}" | "%{}" | "&{}" | "*{}" => return Ok(None),
                _ => {}
            }
        }
        if let Some(code) = self.operator(&class, "nomethod")? {
            let args = vec![x.clone(), Sv::Undef, Sv::bool(false), op.into()];
            return self.call_operator(&code, args).map(Some);
        }
        if class.fallback == Fallback::Always {
            return Ok(None);
        }
        Err(self.die(format!("Operation \"{op}\": no method found, argument in overloaded package {}", class.name)))
    }

    /// `++` and `--` for an object. Returns false if it has nothing for this. `owners` is the number of references
    /// to the object that don't matter: if there are more, the object is copied before it is changed.
    pub(super) fn overloaded_step(&mut self, place: &Place, x: &Sv, delta: i64, owners: usize) -> R<bool> {
        let Some(class) = self.operators_of(x) else { return Ok(false) };
        let (op, add) = if delta > 0 { ("++", "+") } else { ("--", "-") };
        if let Some(code) = self.operator(&class, op)? {
            let x = self.own_copy(place, x.clone(), owners)?;
            self.call_operator(&code, vec![x, Sv::Undef, Sv::bool(false)])?;
            return Ok(true);
        }
        if class.fallback > Fallback::Never {
            for name in [format!("{add}="), add.to_string()] {
                if let Some(code) = self.operator(&class, &name)? {
                    let x = if name == add { x.clone() } else { self.own_copy(place, x.clone(), owners)? };
                    let v = self.call_operator(&code, vec![x, Sv::Int(1), Sv::Undef])?;
                    self.store(place, v)?;
                    return Ok(true);
                }
            }
        }
        if let Some(code) = self.operator(&class, "nomethod")? {
            // (Perl ignores the result)
            self.call_operator(&code, vec![x.clone(), Sv::Undef, Sv::bool(false), op.into()])?;
            return Ok(true);
        }
        if class.fallback == Fallback::Always {
            return Ok(false);
        }
        Err(self.die(format!("Operation \"{op}\": no method found, argument in overloaded package {}", class.name)))
    }

    // ---- conversions ------------------------------------------------------------------------------

    /// Convert an object with one of its operators for conversions. `None` if it isn't one that has any.
    fn converted(&mut self, op: &str, v: &Sv) -> R<Option<Sv>> {
        let mut result = None;
        for _ in 0..MAX_CONVERSIONS {
            let object = result.as_ref().unwrap_or(v);
            match self.overloaded_unary(op, object)? {
                // (the object itself is converted without its operators)
                Some(new) if new.is_ref() && new.addr() == object.addr() => break,
                Some(new) => result = Some(new),
                None => break,
            }
            if !result.as_ref().is_some_and(overload::may_have) {
                break;
            }
        }
        Ok(result)
    }

    /// The value as a string, for native code.
    pub(in crate::perl) fn object_text(&mut self, v: &Sv) -> R<PStr> {
        self.text(v)
    }

    /// The value as a string.
    #[inline]
    pub(super) fn text(&mut self, v: &Sv) -> R<PStr> {
        match v {
            Sv::Str(s) => Ok(s.clone()),
            v if overload::may_have(v) => self.text_of_object(v),
            v => Ok(objects::text(v)),
        }
    }

    #[inline(never)]
    fn text_of_object(&mut self, v: &Sv) -> R<PStr> {
        let new = self.converted("\"\"", v)?;
        Ok(objects::plain_text(new.as_ref().unwrap_or(v)))
    }

    /// The value as a number. (Other values than objects stay as they are.)
    #[inline]
    pub(super) fn number(&mut self, v: &Sv) -> R<Sv> {
        if overload::may_have(v) { Ok(self.converted("0+", v)?.unwrap_or_else(|| v.clone())) } else { Ok(v.clone()) }
    }

    /// Same for a value that isn't needed any more.
    #[inline]
    pub(super) fn number_if_object(&mut self, v: Sv) -> R<Sv> {
        if overload::may_have(&v) { self.number(&v) } else { Ok(v) }
    }

    /// `-e $object`: `None` if the class doesn't define this.
    pub(super) fn overloaded_test(&mut self, test: u8, v: &Sv) -> R<Option<Sv>> {
        let Some(class) = self.operators_of(v) else { return Ok(None) };
        let name = Sv::from(&[test][..]);
        if let Some(code) = self.operator(&class, "-X")? {
            return self.call_operator(&code, vec![v.clone(), name, Sv::bool(false)]).map(Some);
        }
        self.overloaded_unary("-X", v)
    }

    /// `<$object>` in list context
    pub(super) fn overloaded_lines(&mut self, v: &Sv) -> R<Option<Vec<Sv>>> {
        let Some(class) = self.operators_of(v) else { return Ok(None) };
        let Some(code) = self.operator(&class, "<>")? else { return Ok(None) };
        self.call_code(&code, vec![v.clone(), Sv::Undef, Sv::bool(false)], Want::List).map(|o| Some(o.into_list()))
    }

    /// Is the value true?
    #[inline]
    pub(super) fn truth(&mut self, v: &Sv) -> R<bool> {
        if overload::may_have(v) { self.truth_of_object(v) } else { Ok(v.truthy()) }
    }

    #[inline(never)]
    fn truth_of_object(&mut self, v: &Sv) -> R<bool> {
        Ok(self.converted("bool", v)?.is_none_or(|v| v.truthy()))
    }

    /// What an object gives if it is used as a reference (`@$object`). `op` is the name of the operator.
    #[inline]
    pub(super) fn referenced(&mut self, op: &str, v: Sv) -> R<Sv> {
        if overload::may_have(&v) { self.referenced_object(op, v) } else { Ok(v) }
    }

    #[inline(never)]
    fn referenced_object(&mut self, op: &str, mut v: Sv) -> R<Sv> {
        for _ in 0..MAX_CONVERSIONS {
            let Some(new) = self.overloaded_unary(op, &v)? else { break };
            if !new.is_ref() {
                return Err(self.die("Overloaded dereference did not return a reference"));
            }
            let is_same = new.addr() == v.addr();
            v = new;
            if is_same || !overload::may_have(&v) {
                break;
            }
        }
        Ok(v)
    }

    /// The pattern of an object that is used as a regular expression.
    pub(super) fn overloaded_pattern(&mut self, v: &Sv) -> R<Option<Arc<Regex>>> {
        if !overload::may_have(v) {
            return Ok(None);
        }
        match self.overloaded_unary("qr", v)? {
            Some(Sv::Regex(r)) => Ok(Some(r)),
            Some(Sv::Ref(r)) if matches!(&*r.borrow(), Sv::Regex(_)) => match &*r.borrow() {
                Sv::Regex(r) => Ok(Some(r.clone())),
                _ => Ok(None),
            },
            Some(_) => Err(self.die("Overloaded qr did not return a REGEXP")),
            None => Ok(None),
        }
    }

    /// The functions that a class can define: `abs($object)`.
    pub(super) fn overloaded_function(&mut self, f: Func, args: &[Expr]) -> R<Option<Sv>> {
        let is_known = matches!(
            f,
            Func::Abs | Func::Int | Func::Sqrt | Func::Log | Func::Exp | Func::Sin | Func::Cos | Func::Atan2
        );
        // (the arguments can only be evaluated once, and then they are constants)
        if !is_known || args.iter().all(|e| matches!(e, Expr::Const(v) if !v.is_ref())) {
            return Ok(None);
        }
        match args {
            [e] => {
                let v = self.scalar(e)?;
                if let Some(result) = self.overloaded_unary(f.name(), &v)? {
                    return Ok(Some(result));
                }
                let v = self.number_if_object(v)?;
                self.func_of_value(f, v, e).map(Some)
            }
            [a, b] => {
                let (x, y) = (self.scalar(a)?, self.scalar(b)?);
                if let Some(result) = self.overloaded(f.name(), &x, &y, None)? {
                    return Ok(Some(result));
                }
                // (this must not get an expression again that isn't a constant. The second value is used first.)
                let y = self.defined_number(f, y, b, args)?;
                let x = self.defined_number(f, x, a, args)?;
                self.func(f, &[Expr::Const(x), Expr::Const(y)]).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// The number of one of the arguments, with a warning if it isn't defined.
    fn defined_number(&mut self, f: Func, v: Sv, e: &Expr, all: &[Expr]) -> R<Sv> {
        let v = self.number_if_object(v)?;
        if v.is_undef() {
            self.check_operand(&v, e, f.desc(), &all.iter().collect::<Vec<_>>())?;
            return Ok(Sv::Int(0));
        }
        Ok(v)
    }

    /// Call a function with the value of its argument. (The expression is needed for warnings.)
    fn func_of_value(&mut self, f: Func, v: Sv, e: &Expr) -> R<Sv> {
        if v.is_undef() {
            self.uninitialized(e, f.desc(), true)?;
            return self.func(f, &[Expr::Const(Sv::Int(0))]);
        }
        self.func(f, &[value_of(v, e)])
    }

    /// The arguments of `sprintf`, with objects converted to what their conversion in the format needs.
    pub(super) fn format_values(&mut self, format: &PStr, values: &[Sv]) -> R<Vec<Sv>> {
        if !values.iter().any(Sv::is_ref) {
            return Ok(values.to_vec());
        }
        let uses = crate::perl::sprintf::uses(format, values);
        let mut new = Vec::with_capacity(values.len());
        for (i, v) in values.iter().enumerate() {
            let as_text = uses.iter().find(|u| u.0 == i).is_none_or(|u| u.1);
            new.push(match v {
                v if !v.is_ref() => v.clone(),
                v if as_text => Sv::Str(self.text(v)?),
                v => self.number(v)?,
            });
        }
        Ok(new)
    }

    /// The values with objects converted to strings, for functions that don't know about operators.
    pub(super) fn plain_values(&mut self, values: Vec<Sv>) -> R<Vec<Sv>> {
        if !overload::is_used() || !values.iter().any(overload::may_have) {
            return Ok(values);
        }
        values.into_iter().map(|v| if overload::may_have(&v) { self.text(&v).map(Sv::Str) } else { Ok(v) }).collect()
    }

    /// The arguments of `pack`, with objects converted to what the template needs.
    pub(super) fn packed_values(&mut self, template: &[u8], mut values: Vec<Sv>) -> R<Vec<Sv>> {
        if overload::is_used() && values.iter().any(overload::may_have) {
            let numbers = crate::perl::pack::numbers(template, &values);
            for (i, v) in values.iter_mut().enumerate().filter(|(_, v)| overload::may_have(v)) {
                *v = if numbers.contains(&i) { self.number(v)? } else { Sv::Str(self.text(v)?) };
            }
        }
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use crate::perl::eval::{compile, run, Vars};
    use crate::ExifTool;

    /// The functions are called again with the values of their arguments, but only once.
    #[test]
    fn functions_of_undefined_values() {
        for (call, expected) in [
            ("atan2($x, 1)", "0 Use of uninitialized value $x in atan2 at "),
            ("atan2(0, $x)", "0 Use of uninitialized value $x in atan2 at "),
            ("cos($x)", "1 Use of uninitialized value $x in cos at "),
        ] {
            let code = "{ package OvF; use overload '+' => sub { 5 }; } my ($w, $x) = ''; \
                        local $SIG{__WARN__} = sub { $w .= $_[0] }; my $r = CALL; \"$r $w\"";
            let prog = compile(code.replace("CALL", call).as_bytes()).unwrap();
            let result = run(&mut ExifTool::new(), &prog, &mut Vars::new()).unwrap().to_text();
            assert!(result.starts_with(expected) && result.matches("Use of").count() == 1, "{call}: {result}");
        }
    }
}
