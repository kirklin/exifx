// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists, and the functions that work on them.

use super::arrays::at;
use super::jumps::Active;
use super::messages::Culprit;
use super::operands::Operand;
use super::{same, Ctl, Interp, Out, Place, Saved, Want, R};
use crate::perl::ast::*;
use crate::perl::symtab::{self, Glob};
use crate::perl::num::to_iv;
use crate::perl::{num, objects, overload, CodeRef, PStr, ScalarRef, Sv, Var};
use std::cmp::Ordering;
use std::rc::Rc;

impl Interp<'_> {
    /// An item that stands for a variable. The value of a tied variable is only read when it is needed.
    fn alias_of(&mut self, p: Place) -> R<(Sv, Option<Place>)> {
        let v = if p.is_tied() { Sv::Undef } else { self.load(&p)? };
        Ok((v, Some(p)))
    }

    /// Read the values of tied variables.
    pub(super) fn read_aliases(&mut self, items: &mut [(Sv, Option<Place>)]) -> R<()> {
        for (v, place) in items {
            if let Some(p) = place.as_ref().filter(|p| p.is_tied()) {
                *v = self.load(p)?;
            }
        }
        Ok(())
    }

    /// Evaluate an expression in list context, adding the values to a list.
    pub(super) fn list(&mut self, e: &Expr, out: &mut Vec<Sv>) -> R<()> {
        match e {
            Expr::List(l) => self.items(l, out)?,
            Expr::Array(a) => {
                if let Some(a) = self.array(a, false)? {
                    self.array_items(&a, out)?;
                }
            }
            Expr::Hash(h) => {
                if let Some(h) = self.hash(h, false)? {
                    self.hash_items(&h, out)?;
                }
            }
            Expr::Slice(b) => {
                let mut index = Vec::new();
                self.list(&b.1, &mut index)?;
                self.check_subscripts(&index, &b.1, "array slice")?;
                // (unlike the whole array, items of one that doesn't exist create it)
                let a = self.array(&b.0, true)?;
                for i in &index {
                    let i = self.index_of(i)?;
                    out.push(match &a {
                        Some(a) => self.array_get(a, i)?,
                        None => Sv::Undef,
                    });
                }
            }
            Expr::KeySlice(b) => {
                let mut keys = Vec::new();
                self.list(&b.1, &mut keys)?;
                self.check_subscripts(&keys, &b.1, "hash slice")?;
                let h = self.hash(&b.0, true)?;
                for k in keys {
                    let k = self.key_text(k)?;
                    out.push(match &h {
                        Some(h) => self.hash_get(h, &k)?,
                        None => Sv::Undef,
                    });
                }
            }
            Expr::IndexPairs(b) => {
                let mut index = Vec::new();
                self.list(&b.1, &mut index)?;
                let a = self.array(&b.0, true)?;
                for i in index {
                    let v = match &a {
                        Some(a) => {
                            let i = self.index_of(&i)?;
                            self.array_get(a, i)?
                        }
                        None => Sv::Undef,
                    };
                    out.push(i);
                    out.push(v);
                }
            }
            Expr::KeyPairs(b) => {
                let mut keys = Vec::new();
                self.list(&b.1, &mut keys)?;
                let h = self.hash(&b.0, true)?;
                for k in keys {
                    let text = self.key_text(k.clone())?;
                    let v = match &h {
                        Some(h) => self.hash_get(h, &text)?,
                        None => Sv::Undef,
                    };
                    out.push(k);
                    out.push(v);
                }
            }
            Expr::ListSlice(b) => {
                // (the indices are evaluated first)
                let mut index = Vec::new();
                self.list(&b.1, &mut index)?;
                let mut l = Vec::new();
                self.list(&b.0, &mut l)?;
                // (a slice of an empty list is empty)
                if !l.is_empty() {
                    for i in &index {
                        let i = self.index_of(i)?;
                        out.push(at(&l, i).cloned().unwrap_or_default());
                    }
                }
            }
            Expr::RepeatList(b) => self.repeat_list(&b.0, &b.1, out)?,
            Expr::Range(b, _) => self.range_list(&b.0, &b.1, out)?,
            Expr::Cond(b) => {
                let x = if self.is_true(&b.0)? { &b.1 } else { &b.2 };
                self.list(x, out)?;
            }
            Expr::Logic(op, l) => {
                let Some((last, others)) = l.split_last() else { return Ok(()) };
                for x in others {
                    let v = self.scalar(x)?;
                    if !self.goes_on(*op, &v)? {
                        out.push(v);
                        return Ok(());
                    }
                }
                self.list(last, out)?;
            }
            Expr::Ref(x) => match &**x {
                Expr::List(l) if l.len() == 1 && matches!(l[0], Expr::Array(_)) => {
                    // `\(@x)`: a reference to each item
                    let mut items = Vec::new();
                    self.list(x, &mut items)?;
                    out.extend(items.into_iter().map(Sv::new_ref));
                }
                Expr::Call(_) | Expr::Method(_) => {
                    let mut items = Vec::new();
                    self.list(x, &mut items)?;
                    out.extend(items.into_iter().map(Sv::new_ref));
                }
                _ => out.push(self.make_ref(x)?),
            },
            Expr::Func(f, args) => self.func_list(*f, args, out)?,
            Expr::Call(c) => out.extend(self.call(c, Want::List)?.into_list()),
            Expr::Method(m) => out.extend(self.method(m, Want::List)?.into_list()),
            Expr::Match(m) => self.match_list(m, out)?,
            Expr::Map(m) => self.map(m, out)?,
            Expr::Sort(s) => self.sort(s, out)?,
            Expr::AssignList(_) => {
                let mut items = Vec::new();
                self.aliases(e, &mut items)?;
                out.extend(items.into_iter().map(|(v, _)| v));
            }
            Expr::Once(done, b) => {
                self.initialize(*done, &b.1)?;
                self.list(&b.0, out)?;
            }
            Expr::Local(x) => {
                self.localize(x)?;
                self.list(x, out)?;
            }
            Expr::Do(b) => {
                let mut o = Out::List(Vec::new());
                self.block(b, &mut o)?;
                out.extend(o.into_list());
            }
            Expr::Eval(b) => out.extend(self.eval_block(b, Want::List)?.into_list()),
            Expr::EvalStr(s) => out.extend(self.eval_string(s, Want::List)?.into_list()),
            Expr::ReadLine(e) => {
                self.plain_names = matches!(&**e, Expr::Const(_));
                let h = self.scalar(e)?;
                match self.overloaded_lines(&h)? {
                    Some(lines) => out.extend(lines),
                    None => {
                        let h = self.line_handle(e, &h)?;
                        self.read_lines(h, out)?;
                    }
                }
            }
            Expr::Return(_) | Expr::GotoSub(_) | Expr::Jump(..) => {
                self.scalar(e)?;
            }
            _ => {
                let v = self.scalar(e)?;
                out.push(v);
            }
        }
        Ok(())
    }

    /// Keys and values of a hash.
    pub(super) fn hash_items(&mut self, h: &Sv, out: &mut Vec<Sv>) -> R<()> {
        if let Sv::Hash(h) = h {
            if let Some(object) = h.tied() {
                for k in self.tied_keys(&object)? {
                    let v = self.tied_scalar(&object, "FETCH", vec![k.clone()])?;
                    out.extend([k, v]);
                }
                return Ok(());
            }
            for (k, v) in h.borrow().iter() {
                out.push(Sv::Str(k.clone()));
                out.push(v.clone());
            }
            return Ok(());
        }
        for k in self.hash_keys(h)? {
            let v = self.hash_get(h, &k)?;
            out.push(Sv::Str(k));
            out.push(v);
        }
        Ok(())
    }

    /// [`Interp::aliases`] for the variables to which a list has just been assigned. (Declarations aren't
    /// evaluated again, because they would make new variables.)
    fn assigned(&mut self, target: &Expr, out: &mut Vec<(Sv, Option<Place>)>) -> R<()> {
        match target {
            Expr::List(l) => l.iter().try_for_each(|x| self.assigned(x, out)),
            Expr::Local(x) => self.aliases(x, out),
            Expr::My(s) => self.aliases(&Expr::Lex(*s), out),
            Expr::Array(Array::My(s)) => self.aliases(&Expr::Array(Array::Lex(*s)), out),
            Expr::Hash(Hash::My(s)) => self.aliases(&Expr::Hash(Hash::Lex(*s)), out),
            e => self.aliases(e, out),
        }
    }

    /// Evaluate a list whose items can be changed through the variable of a loop. Each value comes
    /// with the place where it is stored, if it has one.
    pub(super) fn aliases(&mut self, e: &Expr, out: &mut Vec<(Sv, Option<Place>)>) -> R<()> {
        match e {
            Expr::List(l) => {
                for x in l {
                    self.aliases(x, out)?;
                }
            }
            Expr::Array(a) => {
                if let Some(a) = self.array(a, true)? {
                    if a.is_magical() && a.tied().is_some() {
                        let len = self.array_len(&a)?;
                        out.extend((0..len).map(|i| (Sv::Undef, Some(Place::Index(a.clone(), i)))));
                        return Ok(());
                    }
                    let mut items = Vec::new();
                    self.array_items(&a, &mut items)?;
                    out.extend(items.into_iter().enumerate().map(|(i, v)| (v, Some(self.item_of(&a, i)))));
                }
            }
            Expr::Lex(_) | Expr::Topic | Expr::Pkg(_) | Expr::Index(_) | Expr::Key(_) | Expr::Deref(..) | Expr::My(_) => {
                let p = self.place(e)?;
                out.push(self.alias_of(p)?);
            }
            Expr::Slice(b) => {
                let mut index = Vec::new();
                self.list(&b.1, &mut index)?;
                if let Some(a) = self.array(&b.0, true)? {
                    for i in index {
                        let i = self.index_of(&i)?;
                        let p = self.item_place(&a, i)?;
                        let v = self.load(&p)?;
                        if v.is_undef() {
                            self.store(&p, Sv::Undef)?; // (slices create missing elements here)
                        }
                        out.push((v, Some(p)));
                    }
                }
            }
            Expr::KeySlice(b) => {
                let mut keys = Vec::new();
                self.list(&b.1, &mut keys)?;
                if let Some(h) = self.hash(&b.0, true)? {
                    for k in keys {
                        let k = self.key_text(k)?;
                        let (v, p) = (self.hash_get(&h, &k)?, Place::Key(h.clone(), k));
                        if v.is_undef() {
                            self.store(&p, Sv::Undef)?;
                        }
                        out.push((v, Some(p)));
                    }
                }
            }
            Expr::Hash(h) => {
                if let Some(h) = self.hash(h, true)? {
                    for k in self.hash_keys(&h)? {
                        let v = self.hash_get(&h, &k)?;
                        out.push((k.clone().into(), None));
                        out.push((v, Some(Place::Key(h.clone(), k))));
                    }
                }
            }
            Expr::Func(Func::Substr | Func::Vec | Func::Pos, args) if !args.is_empty() => {
                // (with four arguments, `substr` changes the string itself)
                let place = if args.len() == 4 { None } else { Some(self.place(e)?) };
                match place.as_ref().and_then(Place::lvalue_cell) {
                    Some(c) => out.push((self.cell_value(&c)?, Some(Place::Cell(c)))),
                    None => out.push((self.scalar(e)?, None)),
                }
            }
            Expr::AssignList(b) => {
                self.assign_list(&b.0, &b.1)?;
                self.assigned(&b.0, out)?;
            }
            Expr::Func(Func::Values, args) => {
                if let Some(Expr::Hash(h)) = args.first() {
                    if let Some(h) = self.hash(h, true)? {
                        for k in self.hash_keys(&h)? {
                            out.push(self.alias_of(Place::Key(h.clone(), k))?);
                        }
                        return Ok(());
                    }
                }
                let mut l = Vec::new();
                self.list(e, &mut l)?;
                out.extend(l.into_iter().map(|v| (v, None)));
            }
            Expr::Cond(b) => {
                let x = if self.is_true(&b.0)? { &b.1 } else { &b.2 };
                self.aliases(x, out)?;
            }
            Expr::Const(v) => out.push((v.clone(), Some(Place::Const(v.clone())))),
            Expr::Logic(..) | Expr::Group(_) | Expr::Special(_) | Expr::Assign(_) | Expr::Update(..) | Expr::IncDec(..) => match self.operand(e, true)? {
                Operand::Place(p) => out.push((self.load(&p)?, Some(p))),
                Operand::Expr(x) if matches!(e, Expr::Logic(..)) => self.aliases(x, out)?,
                Operand::Expr(x) => out.push((self.scalar(x)?, None)),
            },
            // (these return the items themselves)
            Expr::Func(Func::Reverse, args) => {
                let start = out.len();
                for a in args {
                    self.aliases(a, out)?;
                }
                out[start..].reverse();
            }
            Expr::Sort(s) => {
                let mut items = Vec::new();
                self.aliases(&s.list, &mut items)?;
                self.read_aliases(&mut items)?;
                let values: Vec<Sv> = items.iter().map(|(v, _)| v.clone()).collect();
                let order = self.sort_order(s, &values)?;
                out.extend(order.into_iter().filter_map(|i| items.get(i).cloned()));
            }
            Expr::ListSlice(b) => {
                let mut index = Vec::new();
                self.list(&b.1, &mut index)?;
                let mut items = Vec::new();
                self.aliases(&b.0, &mut items)?;
                for i in index.iter().filter(|_| !items.is_empty()) {
                    let i = self.index_of(i)?;
                    let i = if i < 0 { i + items.len() as i64 } else { i };
                    out.push(usize::try_from(i).ok().and_then(|i| items.get(i).cloned()).unwrap_or_default());
                }
            }
            Expr::Func(Func::Shift, _) => match self.place(e)? {
                Place::Temp(v) => out.push((v, None)),
                p => out.push((self.load(&p)?, Some(p))),
            },
            Expr::Map(m) if m.grep => {
                // grep returns aliases of the items
                let mut items = Vec::new();
                self.aliases(&m.list, &mut items)?;
                self.each_topic(items, |p, _, place| {
                    let ok = p.map_item(&m.body)?;
                    if p.truth(&ok)? {
                        let v = symtab::topic().get();
                        out.push((v, place.clone()));
                    }
                    Ok(())
                })?;
            }
            _ => {
                let mut l = Vec::new();
                self.list(e, &mut l)?;
                out.extend(l.into_iter().map(|v| (v, None)));
            }
        }
        Ok(())
    }

    /// Set `$_` to each item of a list and call a function.
    fn each_topic(
        &mut self,
        items: Vec<(Sv, Option<Place>)>,
        mut f: impl FnMut(&mut Self, &Sv, &Option<Place>) -> R<()>,
    ) -> R<()> {
        let topic = symtab::topic();
        let mark = self.saved.len();
        self.localize_scalar(topic.clone());
        let mut r = Ok(());
        let mut cell: Option<ScalarRef> = None;
        for (mut v, place) in items {
            if let Some(p) = place.as_ref().filter(|p| p.is_tied() && !matches!(p, Place::Cell(_))) {
                v = self.load(p)?;
            }
            let own = match &place {
                Some(Place::Cell(c)) => Some(c.clone()),
                Some(p) => p.constant_cell(&v),
                None => None,
            };
            if let Some(c) = own {
                topic.swap_scalar(Some(c));
                cell = None;
                r = f(self, &v, &place);
                if r.is_err() {
                    break;
                }
                continue;
            }
            // use the same variable again, unless there is a reference to it
            let c = match cell.take().filter(|c| Rc::strong_count(c) == 2) {
                Some(c) => {
                    *c.borrow_mut() = v.clone();
                    c
                }
                None => {
                    let c = Rc::new(Var::new(v.clone()));
                    topic.swap_scalar(Some(c.clone()));
                    c
                }
            };
            r = f(self, &v, &place);
            if r.is_err() {
                break;
            }
            let now = c.borrow().clone();
            if !same(&v, &now) {
                r = self.write_back(&place, &v, now);
            }
            cell = Some(c);
        }
        drop(cell);
        self.restore(mark);
        r
    }

    fn map_item(&mut self, body: &MapBody) -> R<Sv> {
        match body {
            MapBody::Expr(e) => self.scalar(e),
            MapBody::Block(b) => {
                let mut o = Out::Scalar(Sv::Undef);
                self.block(b, &mut o)?;
                Ok(o.into_scalar())
            }
        }
    }

    /// `map` and `grep`
    pub(super) fn map(&mut self, m: &Map, out: &mut Vec<Sv>) -> R<()> {
        let mut items = Vec::new();
        self.aliases(&m.list, &mut items)?;
        let matched = self.matched.clone();
        self.each_topic(items, |p, item, _| {
            if m.grep {
                let v = p.map_item(&m.body)?;
                if p.truth(&v)? {
                    let now = p.scalar(&Expr::Topic)?;
                    out.push(if same(item, &now) { item.clone() } else { now });
                }
                return Ok(());
            }
            match &m.body {
                MapBody::Expr(e) => p.list(e, out),
                MapBody::Block(b) => {
                    let mut o = Out::List(Vec::new());
                    p.block(b, &mut o)?;
                    out.extend(o.into_list());
                    Ok(())
                }
            }
        })?;
        self.matched = matched;
        Ok(())
    }

    // ---- sort --------------------------------------------------------------------------------------

    pub(super) fn sort(&mut self, s: &Sort, out: &mut Vec<Sv>) -> R<()> {
        let mut items = Vec::new();
        self.list(&s.list, &mut items)?;
        let order = self.sort_order(s, &items)?;
        out.extend(order.into_iter().map(|i| items.get_mut(i).map(std::mem::take).unwrap_or_default()));
        Ok(())
    }

    /// The indexes of the items in the order in which `sort` returns them.
    fn sort_order(&mut self, s: &Sort, items: &[Sv]) -> R<Vec<usize>> {
        let has_objects = overload::is_used() && items.iter().any(overload::may_have);
        match &s.order {
            Order::Str | Order::StrRev => {
                for (i, v) in items.iter().enumerate() {
                    if v.is_undef() && items.len() > 1 {
                        self.uninitialized_item(None, std::slice::from_ref(&s.list), i, "sort")?;
                    }
                }
                let reverse = matches!(s.order, Order::StrRev);
                if has_objects {
                    return self.sort_objects(items, BinOp::StrCmp, reverse);
                }
                let mut keyed: Vec<(PStr, usize)> =
                    items.iter().enumerate().map(|(i, v)| (objects::plain_text(v), i)).collect();
                if reverse {
                    keyed.sort_by(|a, b| b.0.cmp(&a.0));
                } else {
                    keyed.sort_by(|a, b| a.0.cmp(&b.0));
                }
                Ok(keyed.into_iter().map(|(_, i)| i).collect())
            }
            Order::Num | Order::NumRev => {
                for (i, v) in items.iter().enumerate() {
                    if items.len() > 1 && !matches!(v, Sv::Int(_) | Sv::Num(_) | Sv::Uint(_)) {
                        if v.is_undef() {
                            self.uninitialized_item(None, std::slice::from_ref(&s.list), i, "sort")?;
                        } else {
                            self.check_number(v, &s.list, "sort")?;
                        }
                    }
                }
                let reverse = matches!(s.order, Order::NumRev);
                if has_objects {
                    return self.sort_objects(items, BinOp::NumCmp, reverse);
                }
                self.merge_sort(items, &mut |_, a, b| {
                    let (a, b) = if reverse { (b, a) } else { (a, b) };
                    // (Perl's result for "not a number" isn't defined)
                    Ok(num::cmp(a, b).unwrap_or(Ordering::Equal))
                })
            }
            Order::Block(b) => self.sort_with(items, &s.vars, &mut |p, _, _| {
                let mut o = Out::Scalar(Sv::Undef);
                match p.block(b, &mut o) {
                    Ok(()) => Ok(o.into_scalar()),
                    Err(c) => match *c {
                        Ctl::Return(value) => Ok(value.into_scalar()),
                        c => Err(Box::new(c)),
                    },
                }
            }),
            Order::Sub(c) => {
                let code = self.callee(c)?;
                let vars = self.sort_variables(&code, &s.vars);
                // (a subroutine with this prototype gets the items as arguments)
                let has_args = code.prototype().is_some_and(|p| p == "$$");
                self.sort_with(items, &vars, &mut |p, a, b| {
                    let args = if has_args { vec![a.clone(), b.clone()] } else { Vec::new() };
                    p.call_code(&code, args, Want::Scalar).map(Out::into_scalar)
                })
            }
        }
    }

    /// Sort with the operators of objects.
    fn sort_objects(&mut self, items: &[Sv], op: BinOp, reverse: bool) -> R<Vec<usize>> {
        let none = Expr::Const(Sv::Undef);
        self.merge_sort(items, &mut |p, a, b| {
            let (a, b) = if reverse { (b, a) } else { (a, b) };
            let v = p.apply(op, a, b, &none, &none, true)?;
            let v = p.number(&v)?;
            Ok(num::cmp(&v, &Sv::Int(0)).unwrap_or(Ordering::Equal))
        })
    }

    /// `$a` and `$b` belong to the package of the subroutine that compares.
    fn sort_variables(&self, code: &CodeRef, vars: &(Rc<Glob>, Rc<Glob>)) -> (Rc<Glob>, Rc<Glob>) {
        match code {
            CodeRef::Perl(s) => {
                let package = s.package();
                let var = |n: &str| symtab::glob(format!("{package}::{n}").as_bytes());
                (var("a"), var("b"))
            }
            _ => vars.clone(),
        }
    }

    /// Sort with a function that compares the values of `$a` and `$b`, which it gets as arguments as well.
    fn sort_with(
        &mut self,
        items: &[Sv],
        vars: &(Rc<Glob>, Rc<Glob>),
        compare: &mut dyn FnMut(&mut Self, &Sv, &Sv) -> R<Sv>,
    ) -> R<Vec<usize>> {
        let mark = self.saved.len();
        let (a, b) = (ScalarRef::default(), ScalarRef::default());
        for (g, c) in [(&vars.0, &a), (&vars.1, &b)] {
            let old = g.swap_scalar(Some(c.clone()));
            self.saved.push(Saved::Scalar(g.clone(), old));
        }
        let matched = self.matched.clone();
        let mut order = |p: &mut Self, x: &Sv, y: &Sv| {
            *a.borrow_mut() = x.clone();
            *b.borrow_mut() = y.clone();
            let v = compare(p, x, y)?;
            let v = p.number(&v)?;
            Ok(num::cmp(&v, &Sv::Int(0)).unwrap_or(Ordering::Equal))
        };
        let r = self.within(Active::Sort, |p| p.merge_sort(items, &mut order));
        self.matched = matched;
        self.restore(mark);
        r
    }

    /// A stable sort. The one of the standard library doesn't allow a comparison to fail, and may
    /// panic if the results of the comparisons contradict each other. Returns the indexes of the items.
    fn merge_sort(
        &mut self,
        items: &[Sv],
        compare: &mut dyn FnMut(&mut Self, &Sv, &Sv) -> R<Ordering>,
    ) -> R<Vec<usize>> {
        let n = items.len();
        let mut from: Vec<usize> = (0..n).collect();
        let mut width = 1;
        while width < n {
            let mut to = Vec::with_capacity(n);
            for start in (0..n).step_by(2 * width) {
                let middle = (start + width).min(n);
                let end = (start + 2 * width).min(n);
                let (mut i, mut j) = (start, middle);
                while i < middle && j < end {
                    let second = compare(self, &items[from[i]], &items[from[j]])? == Ordering::Greater;
                    let k = if second { &mut j } else { &mut i };
                    to.push(from[*k]);
                    *k += 1;
                }
                to.extend_from_slice(&from[i..middle]);
                to.extend_from_slice(&from[j..end]);
            }
            from = to;
            width *= 2;
        }
        Ok(from)
    }

    /// Warn about an undefined item of a list that was made by the given expressions. `first` is an
    /// operand before the list.
    pub(super) fn uninitialized_item(&mut self, first: Option<&Expr>, list: &[Expr], i: usize, op: &str) -> R<()> {
        if !self.warnings_enabled() {
            return Ok(());
        }
        // (these functions could change their arguments, so that Perl creates elements for them)
        let create = matches!(op, "sprintf" | "printf");
        let holes = if create { std::mem::take(&mut self.holes) } else { Vec::new() };
        let item = self.item(list, i);
        let mut culprit = item.as_ref().map_or(Culprit::New, |item| self.item_culprit(item));
        if create && matches!(culprit, Culprit::Nothing) && !matches!(item, Some(Item::Expr(Expr::Const(_)))) {
            culprit = Culprit::New;
        }
        let all: Vec<&Expr> = first.into_iter().chain(list).collect();
        let name = self.search_operands(&all, &culprit, true);
        if create {
            self.holes = holes;
        }
        self.warn_undefined(name, op)
    }

    /// Warn about undefined subscripts of a slice.
    fn check_subscripts(&mut self, values: &[Sv], e: &Expr, op: &str) -> R<()> {
        for (i, v) in values.iter().enumerate() {
            if v.is_undef() {
                self.uninitialized_item(None, std::slice::from_ref(e), i, op)?;
            }
        }
        Ok(())
    }

    /// Where item `i` of a list comes from, if this is obvious.
    pub(super) fn item<'e>(&mut self, list: &'e [Expr], i: usize) -> Option<Item<'e>> {
        let mut start = 0;
        for e in list {
            let n = match e {
                Expr::List(l) if list.len() == 1 => return self.item(l, i),
                Expr::Array(a) => {
                    let n = self.array(a, false).ok()?.map_or(0, |a| a.borrow().len());
                    if (start..start + n).contains(&i) {
                        return Some(Item::Index(a, (i - start) as i64));
                    }
                    n
                }
                Expr::Slice(b) => {
                    let indexes = self.simple_list(&b.1)?;
                    if let Some(v) = i.checked_sub(start).and_then(|i| indexes.get(i)) {
                        return Some(Item::Index(&b.0, to_iv(v)));
                    }
                    indexes.len()
                }
                Expr::KeySlice(b) => {
                    let keys = self.simple_list(&b.1)?;
                    if let Some(v) = i.checked_sub(start).and_then(|i| keys.get(i)) {
                        return Some(Item::Key(&b.0, objects::text(v)));
                    }
                    keys.len()
                }
                Expr::Func(Func::Values, args) if matches!(args[..], [Expr::Hash(Hash::Lex(_) | Hash::Pkg(_))]) => {
                    let Expr::Hash(h) = &args[0] else { return None };
                    let hash = self.hash(h, false).ok()??;
                    let keys = self.hash_keys(&hash).ok()?;
                    if let Some(k) = i.checked_sub(start).and_then(|i| keys.get(i)) {
                        return Some(Item::Key(h, k.clone()));
                    }
                    keys.len()
                }
                Expr::Lex(_) | Expr::Pkg(_) | Expr::Topic | Expr::Index(_) | Expr::Key(_) | Expr::Const(_)
                | Expr::Interp(_) | Expr::Concat(_) | Expr::Group(_) | Expr::Binary(..) | Expr::Chain(_) => {
                    if i == start {
                        return Some(Item::Expr(e));
                    }
                    1
                }
                // (the number of values isn't known)
                _ => return None,
            };
            start += n;
        }
        None
    }

    /// Create the missing elements of slices in the arguments of `sprintf`, which could change them.
    pub(super) fn create_items(&mut self, args: &[Expr]) -> R<()> {
        for e in args {
            match e {
                Expr::List(l) => self.create_items(l)?,
                Expr::Slice(b) if self.simple_list(&b.1).is_some() => self.aliases(e, &mut Vec::new())?,
                Expr::KeySlice(b) if self.simple_list(&b.1).is_some() => self.aliases(e, &mut Vec::new())?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Evaluate a list of arguments.
    pub(super) fn values(&mut self, args: &[Expr]) -> R<Vec<Sv>> {
        let mut v = Vec::with_capacity(args.len());
        self.items(args, &mut v)?;
        Ok(v)
    }
}

/// Where an item of a list comes from.
pub(super) enum Item<'e> {
    /// An expression with one value.
    Expr(&'e Expr),
    Index(&'e Array, i64),
    Key(&'e Hash, PStr),
}

#[cfg(test)]
mod tests {
    use crate::perl::eval::{compile, run, Vars};
    use crate::ExifTool;

    fn eval(code: &str) -> String {
        let prog = compile(code.as_bytes()).unwrap();
        run(&mut ExifTool::new(), &prog, &mut Vars::new()).unwrap().to_text()
    }

    #[test]
    fn foreach_changes_the_items() {
        assert_eq!(eval("my @a = (1 .. 5); $_ *= 2 foreach @a[1,-1]; join ' ', @a"), "1 4 3 4 10");
        assert_eq!(eval("my %h = (a => 1, b => 2); $_++ foreach @h{'a','b'}; join ' ', @h{'a','b'}"), "2 3");
        assert_eq!(eval("my @a = (1); $_ .= 'x' foreach @a[0,2]; $a[2] . scalar @a"), "x3");
    }

    /// `s///` and `tr///` create the item that they work on.
    #[test]
    fn changes_create_items() {
        for (code, count) in [
            ("$a[0] =~ s/x//", "1"),
            ("$a[2] =~ s/x/y/g", "3"),
            ("$a[0] =~ tr/x/y/", "1"),
            ("$a[0] =~ tr/x//", "0"),
            ("$a[0] =~ s/x//r", "0"),
            ("$a[0] =~ m/x/", "0"),
        ] {
            assert_eq!(eval(&format!("local $SIG{{__WARN__}} = sub {{}}; my @a; {code}; scalar @a")), count, "{code}");
        }
    }

    /// The messages are those of Perl.
    #[test]
    fn names_of_undefined_items() {
        for (code, name) in [
            // (Perl has no name for items that were never set)
            ("my @a = (1); $a[2] = 3; \"@a\"", ""),
            ("my @a = (1); $a[2] = 3; $a[1] = undef; \"@a\"", " $a[1]"),
            ("my @a = (1); $a[3] = 3; $a[1] = 2; \"@a\"", ""),
            ("my @a = (1, undef, 3); \"@a\"", " $a[1]"),
            ("my @a = (1); $a[2] = 3; my $s = $a[0] . $a[1]", ""),
            ("my @a = (1); $a[2] = 3; my $s = 'x' . $a[1]", " $a[1]"),
        ] {
            let warned = eval(&format!("my $w; local $SIG{{__WARN__}} = sub {{ $w .= $_[0] }}; {code}; $w"));
            assert!(warned.starts_with(&format!("Use of uninitialized value{name} in ")), "{code}: {warned}");
        }
    }
}
