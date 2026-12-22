// SPDX-License-Identifier: GPL-3.0-or-later
//! The grammar of Perl, and the tables for a parser that finds the same errors as Perl.
//!
//! Perl's parser is made by yacc, and goes on after an error in the way of all these parsers: it leaves what
//! it is in until it gets to a statement, and ignores tokens up to the end of that. The messages that follow depend on
//! this. The parser for programs isn't used for it, because it is made for correct code: this one is only needed
//! after an error, and doesn't do anything but find the places where a token isn't possible.
//!
//! The tables are made when they are needed the first time (LALR(1), with the rules of Bison for conflicts and
//! for reductions that don't depend on the next token).

use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Precedences from low to high: `<` is for operators that are grouped from the left, `>` from the right,
/// and `-` for those that can't be repeated.
const PRECEDENCE: &str = "
- LOW
- LOOPEX
< OROP
< ANDOP
> NOTOP
- LSTOP LSTOPSUB
< ,
> ASSIGNOP
> ? :
- DOTDOT
< OROR DORDOR
< ANDAND
< BITOROP
< BITANDOP
< CHEQOP NCEQOP
< CHRELOP NCRELOP
- UNIOP UNIOPSUB
- REQUIRE
< SHIFTOP
< ADDOP
< MULOP
< MATCHOP
> ! ~ UMINUS REFGEN
> POWOP
- PREINC PREDEC POSTINC POSTDEC POSTJOIN
< ARROW
- )
< (
< [ {
";

/// The rules: a name, and what it can consist of. `%` gives the precedence of a rule. Names in capitals and
/// punctuation are tokens.
const RULES: &str = "
program = remember stmtseq
block = { remember stmtseq }
remember =
mblock = { mremember stmtseq }
mremember =
stmtseq =
stmtseq = stmtseq fullstmt
fullstmt = barestmt
fullstmt = labfullstmt
labfullstmt = LABEL barestmt
labfullstmt = LABEL labfullstmt
barestmt = SUB subname startsub startbody proto subattrlist optsubbody
barestmt = PACKAGE BAREWORD BAREWORD ;
barestmt = USE startsub BAREWORD BAREWORD optlistexpr ;
barestmt = IF ( remember mexpr ) mblock else
barestmt = UNLESS ( remember mexpr ) mblock else
barestmt = GIVEN ( remember mexpr ) mblock
barestmt = WHEN ( remember mexpr ) mblock
barestmt = DEFAULT block
barestmt = WHILE ( remember texpr ) mintro mblock cont
barestmt = UNTIL ( remember iexpr ) mintro mblock cont
barestmt = FOR ( remember mnexpr ; wantterm texpr ; wantterm mintro mnexpr ) mblock
barestmt = FOR MY remember my_scalar ( mexpr ) mblock cont
barestmt = FOR scalar ( remember mexpr ) mblock cont
barestmt = FOR my_refgen remember my_var ( mexpr ) mblock cont
barestmt = FOR REFGEN refgen_topic ( remember mexpr ) mblock cont
barestmt = FOR ( remember mexpr ) mblock cont
barestmt = block cont
barestmt = PACKAGE BAREWORD BAREWORD { remember stmtseq }
barestmt = sideff ;
barestmt = YADAYADA ;
barestmt = ;
sideff = error
sideff = expr
sideff = expr IF condition
sideff = expr UNLESS condition
sideff = expr WHILE condition
sideff = expr UNTIL iexpr
sideff = expr FOR condition
sideff = expr WHEN condition
condition = expr
else =
else = ELSE mblock
else = ELSIF ( mexpr ) mblock else
cont =
cont = CONTINUE block
wantterm =
mintro =
nexpr =
nexpr = sideff
texpr =
texpr = expr
iexpr = expr
mexpr = expr
mnexpr = nexpr
startsub =
startbody =
startanonsub =
subname = BAREWORD
subname = PRIVATEREF
proto =
proto = THING
subattrlist =
subattrlist = COLONATTR THING
subattrlist = COLONATTR
myattrlist = COLONATTR THING
myattrlist = COLONATTR
optsubbody = subbody
optsubbody = ;
subbody = remember { stmtseq }
expr = expr ANDOP expr
expr = expr OROP expr
expr = listexpr % LOW
listexpr = listexpr ,
listexpr = listexpr , term
listexpr = term % LOW
listop = LSTOP indirob listexpr
listop = FUNC ( indirob expr )
listop = term ARROW method ( optlistexpr )
listop = term ARROW method
listop = METHOD indirob optlistexpr
listop = FUNCMETH indirob ( optexpr )
listop = LSTOP optlistexpr
listop = FUNC ( optexpr )
listop = LSTOPSUB startanonsub block optlistexpr % LSTOP
method = METHOD
method = scalar
subscripted = gelem { expr ; }
subscripted = scalar [ expr ]
subscripted = term ARROW [ expr ]
subscripted = subscripted [ expr ]
subscripted = scalar { expr ; }
subscripted = term ARROW { expr ; }
subscripted = subscripted { expr ; }
subscripted = term ARROW ( )
subscripted = term ARROW ( expr )
subscripted = subscripted ( expr )
subscripted = subscripted ( )
subscripted = ( expr ) [ expr ]
subscripted = QWLIST [ expr ]
subscripted = ( ) [ expr ]
termbinop = term ASSIGNOP term
termbinop = term POWOP term
termbinop = term MULOP term
termbinop = term ADDOP term
termbinop = term SHIFTOP term
termbinop = relopchain % LOW
termbinop = eqopchain % LOW
termbinop = term BITANDOP term
termbinop = term BITOROP term
termbinop = term DOTDOT term
termbinop = term ANDAND term
termbinop = term OROR term
termbinop = term DORDOR term
termbinop = term MATCHOP term
relopchain = term CHRELOP term
relopchain = relopchain CHRELOP term
termbinop = term NCRELOP term
eqopchain = term CHEQOP term
eqopchain = eqopchain CHEQOP term
termbinop = term NCEQOP term
termunop = - term % UMINUS
termunop = + term % UMINUS
termunop = ! term
termunop = ~ term
termunop = term POSTINC
termunop = term POSTDEC
termunop = term POSTJOIN
termunop = PREINC term
termunop = PREDEC term
anonymous = [ optexpr ]
anonymous = HASHBRACK optexpr ; } % (
anonymous = ANONSUB startanonsub proto subattrlist subbody % (
termdo = DO term % UNIOP
termdo = DO block % (
term = termbinop
term = termunop
term = anonymous
term = termdo
term = term ? term : term
term = REFGEN term
term = myattrterm % UNIOP
term = LOCAL term % UNIOP
term = ( expr )
term = QWLIST
term = ( )
term = scalar % (
term = star % (
term = hsh % (
term = ary % (
term = arylen % (
term = subscripted
term = sliceme [ expr ]
term = kvslice [ expr ]
term = sliceme { expr ; }
term = kvslice { expr ; }
term = THING % (
term = amper
term = amper ( )
term = amper ( expr )
term = NOAMP subname optlistexpr
term = term ARROW $ *
term = term ARROW @ *
term = term ARROW % *
term = term ARROW & *
term = term ARROW * * % (
term = LOOPEX
term = LOOPEX term
term = NOTOP listexpr
term = UNIOP
term = UNIOP block
term = UNIOP term
term = REQUIRE
term = REQUIRE term
term = UNIOPSUB
term = UNIOPSUB term
term = FUNC0
term = FUNC0 ( )
term = FUNC0OP
term = FUNC0OP ( )
term = FUNC0SUB
term = FUNC1 ( )
term = FUNC1 ( expr )
term = PMFUNC SUBLEXSTART listexpr optrepl SUBLEXEND % (
term = FUNC SUBLEXSTART optexpr SUBLEXEND % (
term = BAREWORD
term = listop
myattrterm = MY myterm myattrlist
myattrterm = MY myterm
myattrterm = MY REFGEN myterm myattrlist
myattrterm = MY REFGEN term
myterm = ( expr )
myterm = ( )
myterm = scalar % (
myterm = hsh % (
myterm = ary % (
optlistexpr = % LOW
optlistexpr = listexpr % LOW
optexpr =
optexpr = expr
optrepl =
optrepl = / expr
my_scalar = scalar
my_var = scalar
my_var = ary
my_var = hsh
refgen_topic = my_var
refgen_topic = amper
my_refgen = MY REFGEN
my_refgen = REFGEN MY
amper = & indirob
scalar = $ indirob
ary = @ indirob
hsh = % indirob
arylen = DOLSHARP indirob
arylen = term ARROW DOLSHARP *
star = * indirob
sliceme = ary
sliceme = term ARROW @
kvslice = hsh
kvslice = term ARROW %
gelem = star
gelem = term ARROW *
indirob = BAREWORD
indirob = scalar % LOW
indirob = block
indirob = PRIVATEREF
";

/// A set of tokens. (There are fewer than 127 of them.)
type Set = u128;

/// Stands for the tokens that can follow a rule while the tables are made.
const FOLLOWING: Set = 1 << 127;

/// The number of a token or of a name in the grammar.
pub type Symbol = u8;

/// What to do in a state when there is a certain token.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Shift(u16),
    Reduce(u16),
    Error,
}

/// A rule of the grammar.
pub struct Rule {
    pub name: &'static str,
    /// Number of symbols that it replaces.
    pub len: usize,
    lhs: Symbol,
    rhs: Vec<Symbol>,
    precedence: Option<(u8, u8)>,
}

/// The tables of the parser.
pub struct Tables {
    pub rules: Vec<Rule>,
    tokens: FxHashMap<&'static str, Symbol>,
    actions: Vec<Vec<Action>>,
    /// The rule that is used in a state if no action is known for the token.
    defaults: Vec<Option<u16>>,
    /// Does the default rule need no token?
    fixed: Vec<bool>,
    gotos: FxHashMap<(u16, Symbol), u16>,
}

impl Tables {
    /// The tables for Perl.
    pub fn get() -> &'static Tables {
        static TABLES: OnceLock<Tables> = OnceLock::new();
        TABLES.get_or_init(|| Builder::new().tables())
    }

    /// The number of a token by its name.
    pub fn token(&self, name: &str) -> Symbol {
        self.tokens.get(name).copied().unwrap_or(ERROR)
    }

    /// The rule that applies in this state whatever the next token is.
    pub fn fixed_rule(&self, state: u16) -> Option<u16> {
        self.defaults[state as usize].filter(|_| self.fixed[state as usize])
    }

    /// The name of the token with which a rule starts.
    pub fn first_token(&self, rule: u16) -> Option<&'static str> {
        let first = *self.rules[rule as usize].rhs.first()?;
        self.tokens.iter().find(|(_, n)| **n == first).map(|(name, _)| *name)
    }

    /// What to do in a state with this token.
    pub fn action(&self, state: u16, token: Symbol) -> Action {
        match self.actions[state as usize][token as usize] {
            Action::Error => self.defaults[state as usize].map_or(Action::Error, Action::Reduce),
            a => a,
        }
    }

    /// The state after an error if it can be handled in this state.
    pub fn after_error(&self, state: u16) -> Option<u16> {
        match self.actions[state as usize][ERROR as usize] {
            Action::Shift(s) => Some(s),
            _ => None,
        }
    }

    /// The state after a rule has been applied that led back to the given state.
    pub fn goto(&self, state: u16, rule: u16) -> Option<u16> {
        self.gotos.get(&(state, self.rules[rule as usize].lhs)).copied()
    }
}

/// The end of the source.
pub const END: Symbol = 0;
/// The token that stands for a statement with an error.
pub const ERROR: Symbol = 1;

/// A position in a rule.
type Item = (u16, u8);

struct Builder {
    rules: Vec<Rule>,
    tokens: FxHashMap<&'static str, Symbol>,
    /// Rules of each name. The first index is for the number after the last token.
    by_name: Vec<Vec<u16>>,
    first: Vec<Set>,
    nullable: Vec<bool>,
    count: usize,
    /// Precedence and associativity of the tokens.
    precedence: Vec<Option<(u8, u8)>>,
}

impl Builder {
    fn new() -> Builder {
        let lines = || RULES.lines().filter(|l| !l.is_empty());
        let mut names: Vec<&'static str> = lines().filter_map(|l| l.split(' ').next()).collect();
        names.sort_unstable();
        names.dedup();
        let mut tokens: FxHashMap<&'static str, Symbol> = FxHashMap::default();
        tokens.extend([("end", END), ("error", ERROR)]);
        // (a `%` before the last word is a token only in the rules of hashes)
        let split = |l: &'static str| {
            let mut words: Vec<&'static str> = l.split(' ').filter(|w| !w.is_empty()).collect();
            let n = words.len();
            let is_name = |w: &str| w.bytes().all(|b| b.is_ascii_uppercase()) || w == "(";
            let precedence = if n >= 3 && words[n - 2] == "%" && is_name(words[n - 1]) {
                words.truncate(n - 2);
                l.split(' ').next_back()
            } else {
                None
            };
            (words, precedence)
        };
        for line in lines() {
            for word in &split(line).0[2..] {
                if names.binary_search(word).is_err() {
                    let next = tokens.len() as Symbol;
                    tokens.entry(word).or_insert(next);
                }
            }
        }
        let count = tokens.len();
        let mut levels: FxHashMap<&str, (u8, u8)> = FxHashMap::default();
        for (level, line) in PRECEDENCE.lines().filter(|l| !l.is_empty()).enumerate() {
            let mut words = line.split(' ');
            let kind = words.next().and_then(|w| w.bytes().next()).unwrap_or(b'-');
            words.for_each(|w| _ = levels.insert(w, (level as u8, kind)));
        }
        let mut precedence = vec![None; count];
        for (name, number) in &tokens {
            precedence[*number as usize] = levels.get(name).copied();
        }
        let symbol = |w: &str| match tokens.get(w) {
            Some(n) => *n,
            None => (count + names.binary_search(&w).unwrap_or(0)) as Symbol,
        };
        let mut rules = Vec::new();
        for line in lines() {
            let (words, own) = split(line);
            let rhs: Vec<Symbol> = words[2..].iter().map(|w| symbol(w)).collect();
            let last = rhs.iter().rev().find(|s| (**s as usize) < count).and_then(|s| precedence[*s as usize]);
            let precedence = own.map_or(last, |w| levels.get(w).copied());
            rules.push(Rule { name: words[0], len: rhs.len(), lhs: symbol(words[0]), rhs, precedence });
        }
        let mut by_name = vec![Vec::new(); names.len()];
        rules.iter().enumerate().for_each(|(i, r)| by_name[r.lhs as usize - count].push(i as u16));
        let mut b = Builder { rules, tokens, by_name, first: Vec::new(), nullable: Vec::new(), count, precedence };
        b.find_first(count + names.len());
        b
    }

    /// The tokens with which each symbol can start, and whether it can be empty.
    fn find_first(&mut self, symbols: usize) {
        self.first = (0..symbols).map(|s| if s < self.count { 1 << s } else { 0 }).collect();
        self.nullable = vec![false; symbols];
        loop {
            let mut changed = false;
            for r in &self.rules {
                let (set, empty) = self.first_of(&r.rhs);
                let lhs = r.lhs as usize;
                changed |= self.first[lhs] | set != self.first[lhs] || empty && !self.nullable[lhs];
                self.first[lhs] |= set;
                self.nullable[lhs] |= empty;
            }
            if !changed {
                return;
            }
        }
    }

    fn first_of(&self, symbols: &[Symbol]) -> (Set, bool) {
        let mut set = 0;
        for s in symbols {
            set |= self.first[*s as usize];
            if !self.nullable[*s as usize] {
                return (set, false);
            }
        }
        (set, true)
    }

    fn next_symbol(&self, item: Item) -> Option<Symbol> {
        self.rules[item.0 as usize].rhs.get(item.1 as usize).copied()
    }

    /// All rules that can start at the position of some items, and the tokens that can follow them.
    fn closure(&self, kernel: &[(Item, Set)]) -> Vec<(Item, Set)> {
        let mut following: Vec<Set> = vec![0; self.rules.len()];
        let mut added = Vec::new();
        let mut open: Vec<(Item, Set)> = kernel.to_vec();
        while let Some((item, set)) = open.pop() {
            let Some(name) = self.next_symbol(item).map(usize::from).filter(|s| *s >= self.count) else { continue };
            let rest = &self.rules[item.0 as usize].rhs[item.1 as usize + 1..];
            let (mut next, empty) = self.first_of(rest);
            if empty {
                next |= set;
            }
            for r in &self.by_name[name - self.count] {
                let known = &mut following[*r as usize];
                let is_new = *known == 0;
                if *known | next != *known || is_new {
                    *known |= next;
                    if is_new {
                        added.push(*r);
                    }
                    open.push(((*r, 0), *known));
                }
            }
        }
        let own = kernel.iter().copied();
        own.chain(added.into_iter().map(|r| ((r, 0), following[r as usize]))).collect()
    }

    fn tables(self) -> Tables {
        // the states without the tokens that can follow
        let mut kernels: Vec<Vec<Item>> = vec![vec![(0, 0)]];
        let mut known: FxHashMap<Vec<Item>, u16> = FxHashMap::default();
        known.insert(kernels[0].clone(), 0);
        let mut gotos: FxHashMap<(u16, Symbol), u16> = FxHashMap::default();
        let mut i = 0;
        while i < kernels.len() {
            let kernel: Vec<_> = kernels[i].iter().map(|k| (*k, FOLLOWING)).collect();
            let mut next: BTreeMap<Symbol, Vec<Item>> = BTreeMap::new();
            for (item, _) in self.closure(&kernel) {
                if let Some(s) = self.next_symbol(item) {
                    next.entry(s).or_default().push((item.0, item.1 + 1));
                }
            }
            for (symbol, mut items) in next {
                items.sort_unstable();
                let number = *known.entry(items.clone()).or_insert_with(|| {
                    kernels.push(items);
                    kernels.len() as u16 - 1
                });
                gotos.insert((i as u16, symbol), number);
            }
            i += 1;
        }
        // the tokens that can follow: they come from the rules of the same state, or from the state before
        let mut following: Vec<Vec<Set>> = kernels.iter().map(|k| vec![0; k.len()]).collect();
        following[0][0] = 1 << END;
        let mut links: Vec<Vec<Vec<(u16, usize)>>> = kernels.iter().map(|k| vec![Vec::new(); k.len()]).collect();
        let place = |state: u16, item: Item| kernels[state as usize].iter().position(|k| *k == item).unwrap_or(0);
        for (s, kernel) in kernels.iter().enumerate() {
            for (k, item) in kernel.iter().enumerate() {
                for (from, set) in self.closure(&[(*item, FOLLOWING)]) {
                    let Some(symbol) = self.next_symbol(from) else { continue };
                    let Some(to) = gotos.get(&(s as u16, symbol)).copied() else { continue };
                    let at = place(to, (from.0, from.1 + 1));
                    following[to as usize][at] |= set & !FOLLOWING;
                    if set & FOLLOWING != 0 {
                        links[s][k].push((to, at));
                    }
                }
            }
        }
        let mut open: Vec<(usize, usize)> =
            kernels.iter().enumerate().flat_map(|(s, k)| (0..k.len()).map(move |i| (s, i))).collect();
        while let Some((s, k)) = open.pop() {
            let set = following[s][k];
            for (to, at) in &links[s][k] {
                let known = &mut following[*to as usize][*at];
                if *known | set != *known {
                    *known |= set;
                    open.push((*to as usize, *at));
                }
            }
        }
        // the actions
        let mut t = Tables {
            rules: Vec::new(),
            tokens: FxHashMap::default(),
            actions: Vec::with_capacity(kernels.len()),
            defaults: Vec::new(),
            fixed: Vec::new(),
            gotos: FxHashMap::default(),
        };
        for (s, kernel) in kernels.iter().enumerate() {
            let items: Vec<_> = kernel.iter().copied().zip(following[s].iter().copied()).collect();
            let mut row = vec![Action::Error; self.count];
            let mut never = 0;
            for (token, action) in row.iter_mut().enumerate() {
                if let Some(to) = gotos.get(&(s as u16, token as Symbol)) {
                    *action = Action::Shift(*to);
                }
            }
            let has_shifts = row.iter().any(|a| *a != Action::Error);
            let mut reductions: Vec<(u16, Set)> = Vec::new();
            for (item, set) in self.closure(&items) {
                if self.next_symbol(item).is_none() {
                    reductions.push((item.0, set));
                }
            }
            reductions.sort_unstable();
            for (rule, set) in &reductions {
                for token in (0..self.count).filter(|t| set & (1 << t) != 0) {
                    row[token] = match row[token] {
                        Action::Shift(to) => match self.choose(*rule, token) {
                            Some(true) => Action::Reduce(*rule),
                            Some(false) => Action::Shift(to),
                            None => {
                                never |= 1 << token;
                                Action::Error
                            }
                        },
                        Action::Error if never & (1 << token) == 0 => Action::Reduce(*rule),
                        // (the first rule of the grammar wins)
                        other => other,
                    };
                }
            }
            // the rule for most tokens is the default. There is none where an error can be handled.
            let uses = |r: u16| row.iter().filter(|a| **a == Action::Reduce(r)).count();
            let best = reductions.iter().map(|(r, _)| *r).max_by_key(|r| (uses(*r), std::cmp::Reverse(*r)));
            let handles_errors = matches!(row[ERROR as usize], Action::Shift(_));
            let best = best.filter(|r| !handles_errors && never == 0 && uses(*r) > 0);
            if let Some(best) = best {
                row.iter_mut().filter(|a| **a == Action::Reduce(best)).for_each(|a| *a = Action::Error);
            }
            t.fixed.push(best.is_some() && !has_shifts && row.iter().all(|a| *a == Action::Error));
            t.defaults.push(best);
            t.actions.push(row);
        }
        t.gotos = gotos.into_iter().filter(|((_, s), _)| *s as usize >= self.count).collect();
        (t.rules, t.tokens) = (self.rules, self.tokens);
        t
    }

    /// Is a rule applied before a token that could also be added? `None` if both isn't allowed.
    fn choose(&self, rule: u16, token: usize) -> Option<bool> {
        match (self.rules[rule as usize].precedence, self.precedence[token]) {
            (Some((r, _)), Some((t, kind))) if r == t => match kind {
                b'<' => Some(true),
                b'>' => Some(false),
                _ => None,
            },
            (Some((r, _)), Some((t, _))) => Some(r > t),
            _ => Some(false),
        }
    }
}
