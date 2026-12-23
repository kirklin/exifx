// SPDX-License-Identifier: GPL-3.0-or-later
//! The parser for expressions.

use crate::regex::Regex;
use crate::value::{Str, Value};
use crate::value::tr::Tr;
use std::rc::Rc;

/// An expression, or a statement.
#[derive(Debug)]
pub enum Expr {
    Value(Value),
    /// A text in double quotes.
    Text(Vec<Part>),
    /// `$name`
    Var(Rc<str>),
    /// `$1`; 0 is the whole match (`$&`).
    Group(usize),
    /// `@name`
    List(Rc<str>),
    /// `$#name`
    LastIndex(Rc<str>),
    /// `$name[1]`, `(split)[0, 1]`
    Item(Box<Expr>, Box<Expr>),
    /// `%name`
    Map(Rc<str>),
    /// `$name{key}`
    Entry(Rc<str>, Box<Expr>),
    /// `$info{'TAG'}`: the value of a tag.
    Info(Str),
    /// `$self{NAME}`: something that is known about the file.
    Member(Str),
    /// `NAME`
    Method(&'static str, Vec<Expr>),
    /// Values in brackets, or separated by commas.
    Comma(Vec<Expr>),
    /// The operator is for something like `+=`.
    Assign(Box<Expr>, Option<Op>, Box<Expr>),
    /// `++` or `--`. The result is the old value if `after`.
    Step { target: Box<Expr>, up: bool, after: bool },
    Not(Box<Expr>),
    Negative(Box<Expr>),
    Complement(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    /// `$a < $b < $c`: all comparisons have to be true.
    Chain(Box<Expr>, Vec<(Op, Expr)>),
    /// `CONDITION ? A : B`
    Choice(Box<[Expr; 3]>),
    Range(Box<Expr>, Box<Expr>),
    Match(Box<Expr>, Pattern),
    /// `copy`: the result is the new text, and the old one doesn't change.
    Replace { target: Box<Expr>, pattern: Pattern, new: Box<Expr>, copy: bool },
    Translate { target: Box<Expr>, table: Rc<Tr>, copy: bool },
    Call(&'static str, Vec<Expr>),
    /// `-e NAME` and other tests of files
    FileTest(u8, Box<Expr>),
    /// `map`, `grep` or `sort` with what is done for each item.
    Each(&'static str, Box<Expr>, Box<Expr>),
    Block(Vec<Expr>),
    /// Conditions with their blocks, and what is done if none of them is true.
    If(Vec<(Expr, Expr)>, Option<Box<Expr>>),
    Return(Option<Box<Expr>>),
}

/// A part of a text.
#[derive(Debug)]
pub enum Part {
    Text(Str),
    Value(Expr),
    /// The items are separated by spaces.
    List(Expr),
    /// `\U`, `\L`, `\Q`, `\E`, `\u` or `\l`.
    Mode(u8),
}

/// A regular expression.
#[derive(Debug)]
pub struct Pattern {
    pub source: Box<Expr>,
    pub flags: String,
    /// Find all matches (`/g`).
    pub all: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
    Power,
    Repeat,
    Concat,
    ShiftLeft,
    ShiftRight,
    BitAnd,
    BitOr,
    BitXor,
    And,
    Or,
    /// `//`
    Defined,
    Xor,
    /// Comparison of numbers: `==`, `!=`, `<`, `>`, `<=`, `>=`, `<=>`
    Number(Comparison),
    /// Comparison of texts: `eq`, `ne`, `lt`, `gt`, `le`, `ge`, `cmp`
    Text(Comparison),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
    Equal,
    Different,
    Less,
    Greater,
    NotGreater,
    NotLess,
    Order,
}

impl Op {
    /// The name of an operator in warnings.
    pub fn name(self) -> &'static str {
        use Comparison::*;
        match self {
            Op::Add => "addition (+)",
            Op::Subtract => "subtraction (-)",
            Op::Multiply => "multiplication (*)",
            Op::Divide => "division (/)",
            Op::Modulo => "modulus (%)",
            Op::Power => "exponentiation (**)",
            Op::Repeat => "repeat (x)",
            Op::Concat => "concatenation (.) or string",
            Op::ShiftLeft => "left bitshift (<<)",
            Op::ShiftRight => "right bitshift (>>)",
            Op::BitAnd => "bitwise and (&)",
            Op::BitOr => "bitwise or (|)",
            Op::BitXor => "bitwise xor (^)",
            Op::And | Op::Or | Op::Defined | Op::Xor => "",
            Op::Number(Equal) => "numeric eq (==)",
            Op::Number(Different) => "numeric ne (!=)",
            Op::Number(Less) => "numeric lt (<)",
            Op::Number(Greater) => "numeric gt (>)",
            Op::Number(NotGreater) => "numeric le (<=)",
            Op::Number(NotLess) => "numeric ge (>=)",
            Op::Number(Order) => "numeric comparison (<=>)",
            Op::Text(Equal) => "string eq",
            Op::Text(Different) => "string ne",
            Op::Text(Less) => "string lt",
            Op::Text(Greater) => "string gt",
            Op::Text(NotGreater) => "string le",
            Op::Text(NotLess) => "string ge",
            Op::Text(Order) => "string comparison (cmp)",
        }
    }
}

/// What an operator in the source stands for.
#[derive(Clone, Copy)]
enum Operator {
    Binary(Op),
    Choice,
    Range,
    /// `=~`, or `!~` if this is true.
    Match(bool),
}

/// The precedence of the operators that are used elsewhere.
const CHOICE: u8 = 1;
const RANGE: u8 = 2;
const EQUALITY: u8 = 7;
const RELATION: u8 = 8;
const NAMED_UNARY: u8 = 9;
const MATCH: u8 = 12;
const UNARY: u8 = 13;
const POWER: u8 = 14;

/// Operators with their precedence. Longer ones come first.
const OPERATORS: &[(&str, u8, Operator)] = {
    use Comparison::*;
    use Op::*;
    use Operator::Binary as B;
    &[
        ("<=>", EQUALITY, B(Number(Order))),
        ("**", POWER, B(Power)),
        ("&&", 4, B(And)),
        ("||", 3, B(Or)),
        ("//", 3, B(Defined)),
        ("..", RANGE, Operator::Range),
        ("==", EQUALITY, B(Number(Equal))),
        ("!=", EQUALITY, B(Number(Different))),
        ("=~", MATCH, Operator::Match(false)),
        ("!~", MATCH, Operator::Match(true)),
        ("<=", RELATION, B(Number(NotGreater))),
        (">=", RELATION, B(Number(NotLess))),
        ("<<", 9, B(ShiftLeft)),
        (">>", 9, B(ShiftRight)),
        ("<", RELATION, B(Number(Less))),
        (">", RELATION, B(Number(Greater))),
        ("+", 10, B(Add)),
        ("-", 10, B(Subtract)),
        (".", 10, B(Concat)),
        ("*", 11, B(Multiply)),
        ("/", 11, B(Divide)),
        ("%", 11, B(Modulo)),
        ("&", 6, B(BitAnd)),
        ("|", 5, B(BitOr)),
        ("^", 5, B(BitXor)),
        ("?", CHOICE, Operator::Choice),
        ("x", 11, B(Repeat)),
        ("eq", EQUALITY, B(Text(Equal))),
        ("ne", EQUALITY, B(Text(Different))),
        ("cmp", EQUALITY, B(Text(Order))),
        ("lt", RELATION, B(Text(Less))),
        ("gt", RELATION, B(Text(Greater))),
        ("le", RELATION, B(Text(NotGreater))),
        ("ge", RELATION, B(Text(NotLess))),
    ]
};

/// Functions with one argument, which is `$_` by default.
const UNARY_FUNCTIONS: &[&str] = &[
    "abs", "chr", "cos", "defined", "exp", "hex", "int", "lc", "lcfirst", "length", "log", "oct", "ord", "quotemeta",
    "sin", "sqrt", "uc", "ucfirst",
];

/// Other functions.
const FUNCTIONS: &[&str] = &[
    "DateFmt", "End", "EndDir", "NoDups", "SetTags", "ShiftTime", "atan2", "delete", "die", "exists", "index", "join",
    "keys", "pop", "push", "reverse", "rindex", "scalar", "shift", "split", "sprintf", "substr", "time", "undef",
    "unshift", "values", "warn",
];

const METHODS: &[&str] = &["ConvertDateTime", "GetDescription", "GetGroup", "GetValue", "Options"];

/// Words of Perl that aren't part of this language.
const OTHER_WORDS: &[&str] = &[
    "chomp", "close", "eval", "exec", "exit", "for", "foreach", "last", "local", "localtime", "next", "no", "open", "our",
    "pack", "package", "print", "printf", "qx", "readline", "ref", "require", "sub", "system", "unlink", "unpack", "until",
    "use", "wantarray", "while",
];

/// Tests of files: does it exist, is it a file, a directory or a link, is it empty or how long is it, and can it be read,
/// written or run?
const FILE_TESTS: &[u8] = b"efdlzsrwx";
/// All tests that Perl has.
const PERL_FILE_TESTS: &[u8] = b"rwxoRWXOezsfdlpSugkbctTBAMC";

type Parsed<T> = Result<T, Str>;

/// The names that can be used without a declaration.
#[derive(Clone, Copy, Default)]
pub struct Names<'a> {
    pub values: &'a [&'a str],
    pub lists: &'a [&'a str],
}

/// Parse the source of an expression.
pub fn parse(source: &[u8], names: Names<'_>) -> Parsed<Expr> {
    let list = |names: &[&str]| names.iter().map(|n| Rc::from(*n)).collect::<Vec<Rc<str>>>();
    let mut p = Parser {
        src: source,
        pos: 0,
        vars: list(names.values),
        lists: list(names.lists),
        maps: Vec::new(),
        warnings: Vec::new(),
        error: None,
        undeclared: None,
    };
    let result = p.statements().and_then(|block| if p.pos < source.len() { p.unexpected() } else { Ok(block) });
    let block = match (result, p.undeclared, p.error) {
        (Err(error), Some(undeclared), _) if error == "syntax error" => return Err(undeclared),
        (Err(error), ..) => return Err(error),
        (_, Some(error), _) | (_, _, Some(error)) => return Err(error),
        (Ok(block), None, None) => block,
    };
    if p.warnings.is_empty() {
        return Ok(block);
    }
    let warn = |message: Str| Expr::Call("warn", vec![Expr::Value(message.into())]);
    Ok(Expr::Block(p.warnings.into_iter().map(warn).chain([block]).collect()))
}

/// What a value that isn't used is called in the warning about it. (There is no warning for 0 and 1.)
pub fn useless(e: &Expr) -> Option<Str> {
    let name: &str = match e {
        Expr::Value(Value::Str(s)) => return Some([b"a constant (\"", &s[..], b"\")"].concat().into()),
        Expr::Value(v) if v.is_undef() || v.to_num() == 0.0 || v.to_num() == 1.0 => return None,
        Expr::Value(v) => return Some(format!("a constant ({})", v.to_text()).into()),
        Expr::Text(_) => "string",
        Expr::Var(name) if **name == *"_" => "a variable",
        Expr::Group(_) => "a variable",
        Expr::Var(_) => "private variable",
        Expr::List(_) => "private array",
        Expr::Map(_) => "private hash",
        Expr::LastIndex(_) => "array length",
        Expr::Item(..) => "array element",
        Expr::Entry(..) | Expr::Info(_) | Expr::Member(_) => "hash element",
        Expr::Not(_) => "not",
        Expr::Negative(_) => "negation (-)",
        Expr::Complement(_) => "1's complement (~)",
        Expr::Binary(op, ..) if !matches!(op, Op::And | Op::Or | Op::Defined) => op.name(),
        Expr::Comma(list) if list.len() == 1 => return useless(&list[0]),
        Expr::Call("defined", _) => "defined operator",
        Expr::Call("join", _) => "join or string",
        Expr::Call(name, _) if UNARY_FUNCTIONS.contains(name) => name,
        Expr::Call(name @ ("index" | "reverse" | "rindex" | "sprintf" | "substr"), _) => name,
        Expr::Each("sort", ..) => "sort",
        _ => return None,
    };
    Some(name.into())
}

/// The warning about a value that isn't used.
pub fn useless_warning(e: &Expr) -> Option<Str> {
    Some([b"Useless use of ", &useless(e)?[..], b" in void context\n"].concat().into())
}

fn syntax_error<T>() -> Parsed<T> {
    Err("syntax error".into())
}

fn unsupported<T>(what: &[u8]) -> Parsed<T> {
    Err([what, b" isn't supported in expressions"].concat().into())
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn topic() -> Expr {
    Expr::Var("_".into())
}

fn boxed(e: Expr) -> Box<Expr> {
    Box::new(e)
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
    /// Variables that have been declared.
    vars: Vec<Rc<str>>,
    lists: Vec<Rc<str>>,
    maps: Vec<Rc<str>>,
    /// Warnings about the source.
    warnings: Vec<Str>,
    /// An error that only matters if the syntax is right.
    error: Option<Str>,
    /// The error about the first variable that isn't declared.
    undeclared: Option<Str>,
}

impl<'a> Parser<'a> {
    // ---- characters ------------------------------------------------------------------------------

    fn rest(&self) -> &'a [u8] {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn next(&self, n: usize) -> Option<u8> {
        self.src.get(self.pos + n).copied()
    }

    /// Skip space and comments.
    fn space(&mut self) {
        while let Some(b) = self.peek() {
            match b {
                b'#' => self.pos += self.rest().iter().position(|b| *b == b'\n').unwrap_or(self.rest().len()),
                b if b.is_ascii_whitespace() => self.pos += 1,
                _ => break,
            }
        }
    }

    fn eat(&mut self, text: &str) -> bool {
        self.space();
        let found = self.rest().starts_with(text.as_bytes());
        if found {
            self.pos += text.len();
        }
        found
    }

    fn expect(&mut self, text: &str) -> Parsed<()> {
        if self.eat(text) { Ok(()) } else { syntax_error() }
    }

    /// The word at this position. It may have a package: `POSIX::floor`.
    fn word(&self) -> &'a [u8] {
        let s = self.rest();
        let mut n = 0;
        while s.get(n).is_some_and(|b| is_word(*b)) || (n > 0 && s[n..].starts_with(b"::")) {
            n += if s[n] == b':' { 2 } else { 1 };
        }
        &s[..n]
    }

    fn eat_word(&mut self, text: &str) -> bool {
        self.space();
        let found = self.word() == text.as_bytes();
        if found {
            self.pos += text.len();
        }
        found
    }

    /// The error if there is something at this position that can't be used here.
    fn unexpected<T>(&self) -> Parsed<T> {
        let Some(byte) = self.peek().filter(|b| *b >= 0x80) else { return syntax_error() };
        let here = b"<-- HERE";
        let start = format!("Unrecognized character \\x{byte:X}; marked by ");
        let end = format!(" near column {}", self.pos + 1);
        Err([start.as_bytes(), here, b" after ", &self.src[..self.pos], here, end.as_bytes()].concat().into())
    }

    /// Remember the first error of this kind.
    fn later(&mut self, error: impl Into<Str>) {
        self.error.get_or_insert(error.into());
    }

    // ---- statements ------------------------------------------------------------------------------

    /// Statements up to the end, or to the end of the block.
    fn statements(&mut self) -> Parsed<Expr> {
        let mut list = Vec::new();
        loop {
            while self.eat(";") {}
            if matches!(self.peek(), None | Some(b'}')) {
                return Ok(Expr::Block(list));
            }
            if let Some(warning) = list.last().and_then(useless_warning) {
                self.warnings.push(warning);
            }
            let is_declaration = self.word() == b"my";
            let e = self.statement()?;
            // (a declaration has no value, so that there is no warning if it isn't used)
            list.push(if is_declaration && is_target(&e) { Expr::Assign(boxed(e), None, boxed(Expr::Comma(Vec::new()))) } else { e });
        }
    }

    fn block(&mut self) -> Parsed<Expr> {
        self.expect("{")?;
        let block = self.statements()?;
        self.expect("}")?;
        Ok(block)
    }

    fn statement(&mut self) -> Parsed<Expr> {
        for (word, negative) in [("if", false), ("unless", true)] {
            if self.eat_word(word) {
                return self.if_blocks(negative);
            }
        }
        let e = self.expression()?;
        let e = if self.eat_word("if") {
            Expr::If(vec![(self.expression()?, e)], None)
        } else if self.eat_word("unless") {
            Expr::If(vec![(Expr::Not(boxed(self.expression()?)), e)], None)
        } else {
            e
        };
        self.space();
        match self.peek() {
            None | Some(b';' | b'}') => Ok(e),
            _ => self.unexpected(),
        }
    }

    fn if_blocks(&mut self, negative: bool) -> Parsed<Expr> {
        let mut list = Vec::new();
        loop {
            self.expect("(")?;
            let condition = self.expression()?;
            self.expect(")")?;
            let condition =
                if negative && list.is_empty() { Expr::Not(boxed(condition)) } else { condition };
            list.push((condition, self.block()?));
            if self.eat_word("else") {
                return Ok(Expr::If(list, Some(boxed(self.block()?))));
            }
            if !self.eat_word("elsif") {
                return Ok(Expr::If(list, None));
            }
        }
    }

    // ---- operators -------------------------------------------------------------------------------

    /// An expression with `and`, `or`, `xor` and `not`.
    fn expression(&mut self) -> Parsed<Expr> {
        let mut left = self.and_expression()?;
        loop {
            let op = if self.eat_word("or") {
                Op::Or
            } else if self.eat_word("xor") {
                Op::Xor
            } else {
                return Ok(left);
            };
            left = Expr::Binary(op, boxed(left), boxed(self.and_expression()?));
        }
    }

    fn and_expression(&mut self) -> Parsed<Expr> {
        let mut left = self.not_expression()?;
        while self.eat_word("and") {
            left = Expr::Binary(Op::And, boxed(left), boxed(self.not_expression()?));
        }
        Ok(left)
    }

    fn not_expression(&mut self) -> Parsed<Expr> {
        let start = self.pos;
        if !self.eat_word("not") {
            return self.comma();
        }
        self.space();
        if self.peek() == Some(b'(') {
            // (then this is like a function)
            self.pos = start;
            return self.comma();
        }
        Ok(Expr::Not(boxed(self.not_expression()?)))
    }

    /// One value, or several ones separated by commas.
    fn comma(&mut self) -> Parsed<Expr> {
        let first = self.assignment()?;
        if !self.at_comma() {
            return Ok(first);
        }
        let mut list = vec![first];
        while self.eat(",") || self.eat("=>") {
            if !self.starts_term() {
                break;
            }
            list.push(self.assignment()?);
        }
        Ok(Expr::Comma(list))
    }

    fn at_comma(&mut self) -> bool {
        self.space();
        self.peek() == Some(b',') || self.rest().starts_with(b"=>")
    }

    fn assignment(&mut self) -> Parsed<Expr> {
        let target = self.binary(0)?;
        self.space();
        let s = self.rest();
        let op = if s.starts_with(b"=") && !s.starts_with(b"==") && !s.starts_with(b"=~") && !s.starts_with(b"=>") {
            self.pos += 1;
            // ("$a =- 5" could be a mistake)
            if let (Some(op), Some(b)) = (self.peek(), self.next(1)) {
                if b"+-*/%.&|^".contains(&op) && b.is_ascii_whitespace() {
                    self.warnings.push(format!("Reversed {}= operator\n", char::from(op)).into());
                }
            }
            None
        } else {
            let found = OPERATORS.iter().find_map(|(text, _, op)| match op {
                Operator::Binary(op) if !matches!(op, Op::Number(_) | Op::Text(_)) => {
                    let rest = s.strip_prefix(text.as_bytes())?.strip_prefix(b"=")?;
                    (!rest.starts_with(b"=") && !rest.starts_with(b"~")).then_some((text.len() + 1, *op))
                }
                _ => None,
            });
            let Some((len, op)) = found else { return Ok(target) };
            self.pos += len;
            Some(op)
        };
        let is_list = matches!(target, Expr::List(_) | Expr::Map(_) | Expr::Comma(_));
        if !is_target(&target) || (is_list && op.is_some()) {
            return Err("Can't assign a value to this expression".into());
        }
        Ok(Expr::Assign(boxed(target), op, boxed(self.assignment()?)))
    }

    /// The operator at this position with its length.
    fn operator(&mut self) -> Option<(usize, u8, Operator)> {
        self.space();
        let s = self.rest();
        let word = self.word();
        if word.first() == Some(&b'x') && word.len() > 1 && word[1..].iter().all(u8::is_ascii_digit) {
            return Some((1, 11, Operator::Binary(Op::Repeat))); // ("x3")
        }
        let (text, level, op) = OPERATORS.iter().find(|(text, ..)| {
            if word.is_empty() { s.starts_with(text.as_bytes()) } else { word == text.as_bytes() }
        })?;
        // (the operator is part of an assignment)
        let is_comparison = matches!(op, Operator::Binary(Op::Number(_) | Op::Text(_)));
        let after = &s[text.len()..];
        if !is_comparison && after.starts_with(b"=") && !after.starts_with(b"==") && !after.starts_with(b"=~") {
            return None;
        }
        Some((text.len(), *level, *op))
    }

    /// Operators with at least this precedence.
    fn binary(&mut self, min: u8) -> Parsed<Expr> {
        let mut left = self.unary()?;
        while let Some((len, level, op)) = self.operator().filter(|o| o.1 >= min) {
            self.pos += len;
            left = match op {
                Operator::Choice => {
                    let a = self.assignment()?;
                    self.expect(":")?;
                    Expr::Choice(Box::new([left, a, self.assignment()?]))
                }
                Operator::Range => Expr::Range(boxed(left), boxed(self.binary(level + 1)?)),
                Operator::Match(negative) => {
                    let e = match self.unary()? {
                        Expr::Match(_, pattern) => Expr::Match(boxed(left), pattern),
                        Expr::Replace { pattern, new, copy, .. } => {
                            Expr::Replace { target: boxed(check_target(left, copy)?), pattern, new, copy }
                        }
                        Expr::Translate { table, copy, .. } => {
                            Expr::Translate { target: boxed(check_target(left, copy)?), table, copy }
                        }
                        source => {
                            let pattern = Pattern { source: boxed(source), flags: String::new(), all: false };
                            Expr::Match(boxed(left), pattern)
                        }
                    };
                    if negative { Expr::Not(boxed(e)) } else { e }
                }
                // (the right side comes first)
                Operator::Binary(Op::Power) => Expr::Binary(Op::Power, boxed(left), boxed(self.binary(level)?)),
                Operator::Binary(op) if matches!(level, EQUALITY | RELATION) => self.comparisons(left, op, level)?,
                Operator::Binary(op) => {
                    let right = self.binary(level + 1)?;
                    // ("$a & 4 == 4" means "$a & (4 == 4)")
                    let is_comparison = |e: &Expr| matches!(e, Expr::Binary(Op::Number(_), ..) | Expr::Chain(..));
                    if matches!(op, Op::BitAnd | Op::BitOr | Op::BitXor) && (is_comparison(&left) || is_comparison(&right)) {
                        let name = match op {
                            Op::BitAnd => '&',
                            Op::BitOr => '|',
                            _ => '^',
                        };
                        self.warnings.push(format!("Possible precedence problem on bitwise {name} operator\n").into());
                    }
                    Expr::Binary(op, boxed(left), boxed(right))
                }
            };
        }
        Ok(left)
    }

    /// One or more comparisons with the same precedence after a value.
    fn comparisons(&mut self, left: Expr, op: Op, level: u8) -> Parsed<Expr> {
        let is_order = |op| matches!(op, Op::Number(Comparison::Order) | Op::Text(Comparison::Order));
        let mut list = vec![(op, self.binary(level + 1)?)];
        while let Some((len, _, Operator::Binary(next))) = self.operator().filter(|o| o.1 == level) {
            if is_order(op) || is_order(next) {
                return syntax_error();
            }
            self.pos += len;
            list.push((next, self.binary(level + 1)?));
        }
        if list.len() > 1 {
            return Ok(Expr::Chain(boxed(left), list));
        }
        list.pop().map_or_else(syntax_error, |(op, right)| Ok(Expr::Binary(op, boxed(left), boxed(right))))
    }

    fn unary(&mut self) -> Parsed<Expr> {
        self.space();
        for (text, up) in [("++", true), ("--", false)] {
            if self.eat(text) {
                let target = check_target(self.unary()?, false)?;
                return Ok(Expr::Step { target: boxed(target), up, after: false });
            }
        }
        match self.peek() {
            Some(b'!') => {
                self.pos += 1;
                return Ok(Expr::Not(boxed(self.binary(UNARY)?)));
            }
            Some(b'~') => {
                self.pos += 1;
                return Ok(Expr::Complement(boxed(self.binary(UNARY)?)));
            }
            Some(b'-') => {
                self.pos += 1;
                if let Some(test) = self.word().first().copied().filter(|b| self.word().len() == 1 && PERL_FILE_TESTS.contains(b)) {
                    self.pos += 1;
                    self.space();
                    if !self.rest().starts_with(b"=>") {
                        if !FILE_TESTS.contains(&test) {
                            return unsupported(&[b'-', test]);
                        }
                        let file = if self.starts_term() { self.binary(NAMED_UNARY)? } else { topic() };
                        return Ok(Expr::FileTest(test, boxed(file)));
                    }
                    self.pos -= 1;
                }
                self.space();
                // (a word after a minus sign is a text)
                let word = self.word();
                if word.first().is_some_and(|b| b.is_ascii_alphabetic()) && !is_function(word) {
                    let is_call = self.src[self.pos + word.len()..].trim_ascii_start().starts_with(b"(");
                    if !is_call && !word.contains(&b':') {
                        self.pos += word.len();
                        return Ok(Expr::Value(Str::from([b"-", word].concat()).into()));
                    }
                }
                return Ok(Expr::Negative(boxed(self.binary(POWER)?)));
            }
            Some(b'+') => {
                self.pos += 1;
                return self.unary();
            }
            _ => {}
        }
        let e = self.term()?;
        for (text, up) in [("++", true), ("--", false)] {
            if self.eat(text) {
                return Ok(Expr::Step { target: boxed(check_target(e, false)?), up, after: true });
            }
        }
        Ok(e)
    }

    // ---- terms -----------------------------------------------------------------------------------

    /// Can a value begin here?
    fn starts_term(&mut self) -> bool {
        self.space();
        match self.word() {
            b"" if self.peek() == Some(b'%') => self.next(1).is_some_and(|b| b.is_ascii_alphabetic() || b == b'_'),
            b"" => self.peek().is_some_and(|b| !b")]};:,?=<>*|.&^".contains(&b)) || self.number_len() > 0,
            b"x" | b"eq" | b"ne" | b"lt" | b"gt" | b"le" | b"ge" | b"cmp" => false,
            b"and" | b"or" | b"xor" | b"if" | b"unless" => false,
            _ => true,
        }
    }

    fn term(&mut self) -> Parsed<Expr> {
        self.space();
        let Some(first) = self.peek() else { return syntax_error() };
        if self.number_len() > 0 {
            return self.number();
        }
        let e = match first {
            b'$' => return self.variable(false),
            b'@' => {
                self.pos += 1;
                let name = self.word();
                self.pos += name.len();
                return self.list(name);
            }
            b'(' => {
                self.pos += 1;
                let list = if self.eat(")") {
                    Expr::Comma(Vec::new())
                } else {
                    let e = self.expression()?;
                    self.expect(")")?;
                    if matches!(e, Expr::Comma(_)) { e } else { Expr::Comma(vec![e]) }
                };
                // an item of a list
                if self.eat("[") {
                    let index = self.expression()?;
                    self.expect("]")?;
                    return Ok(Expr::Item(boxed(list), boxed(index)));
                }
                list
            }
            b'"' | b'\'' | b'/' => {
                let text = self.quoted()?;
                match first {
                    b'"' => self.text(text, false)?,
                    b'/' => self.match_pattern(text)?,
                    _ => Expr::Value(literal(text).into()),
                }
            }
            b'\\' | b'[' | b'{' => return unsupported(b"A reference"),
            b'%' => {
                self.pos += 1;
                let name = self.word();
                self.pos += name.len();
                return self.map(name);
            }
            b'`' => return unsupported(b"Running a command"),
            _ if is_word(first) => return self.word_term(),
            _ => return self.unexpected(),
        };
        Ok(e)
    }

    /// The length of the number at this position.
    fn number_len(&self) -> usize {
        let s = self.rest();
        let digits = |from: usize| s[from..].iter().take_while(|b| b.is_ascii_digit() || **b == b'_').count();
        if let Some(b'x' | b'X' | b'b' | b'B') = s.get(1).filter(|_| s[0] == b'0') {
            return 2 + s[2..].iter().take_while(|b| b.is_ascii_hexdigit() || **b == b'_').count();
        }
        let is_digit = |i: usize| s.get(i).is_some_and(u8::is_ascii_digit);
        if !is_digit(0) && !(s.first() == Some(&b'.') && is_digit(1)) {
            return 0;
        }
        let mut n = digits(0);
        if s.get(n) == Some(&b'.') && s.get(n + 1) != Some(&b'.') {
            n += 1 + digits(n + 1);
        }
        if let Some(b'e' | b'E') = s.get(n) {
            let sign = usize::from(matches!(s.get(n + 1), Some(b'+' | b'-')));
            if is_digit(n + 1 + sign) {
                n += 1 + sign + digits(n + 1 + sign);
            }
        }
        n
    }

    fn number(&mut self) -> Parsed<Expr> {
        let n = self.number_len();
        let text: Vec<u8> = self.rest()[..n].iter().copied().filter(|b| *b != b'_').collect();
        self.pos += n;
        if self.peek().is_some_and(is_word) && !self.word().starts_with(b"x") {
            return syntax_error();
        }
        let is_octal = text.len() > 1 && text[0] == b'0' && text[1..].iter().all(u8::is_ascii_digit);
        let is_other = text.get(1).is_some_and(|b| b"xXbB".contains(b));
        Ok(Expr::Value(if is_octal || is_other { crate::value::num::oct(&text) } else { crate::value::num::parse_num(&text) }))
    }

    /// A variable, an item of a list, or something about the file.
    fn variable(&mut self, in_text: bool) -> Parsed<Expr> {
        self.pos += 1; // ("$")
        if self.rest().starts_with(b"$self") && !self.next(5).is_some_and(is_word) {
            self.pos += 5;
            return self.member();
        }
        if self.rest().starts_with(b"#") {
            self.pos += 1;
            let name = self.word();
            self.pos += name.len();
            self.list(name)?;
            return Ok(Expr::LastIndex(to_name(name)));
        }
        if self.peek() == Some(b'&') {
            self.pos += 1;
            return Ok(Expr::Group(0));
        }
        let in_brackets = self.peek() == Some(b'{');
        self.pos += usize::from(in_brackets);
        let name = self.word();
        self.pos += name.len();
        if in_brackets {
            self.expect("}")?;
        }
        match name {
            b"" => return syntax_error(),
            b"_" => return Ok(topic()),
            b"self" | b"advFmtSelf" => return self.member(),
            b"info" if self.peek() == Some(b'{') => return Ok(Expr::Info(self.key()?)),
            _ if name.iter().all(u8::is_ascii_digit) => {
                return match std::str::from_utf8(name).ok().and_then(|n| n.parse().ok()) {
                    Some(n) if n > 0 => Ok(Expr::Group(n)),
                    _ => unsupported(b"$0"),
                };
            }
            _ => {}
        }
        // (a bracket in a text is only an index if there is such a list)
        let has_list = self.lists.iter().any(|n| n.as_bytes() == name);
        if self.peek() == Some(b'[') && !in_brackets && (has_list || !in_text) {
            let list = self.list(name)?;
            self.pos += 1;
            let index = self.expression()?;
            self.expect("]")?;
            return Ok(Expr::Item(boxed(list), boxed(index)));
        }
        let has_map = self.maps.iter().any(|n| n.as_bytes() == name);
        if self.peek() == Some(b'{') && !in_brackets && (has_map || !in_text) {
            self.map(name)?;
            self.pos += 1;
            self.space();
            let word = self.word();
            let is_name = !word.is_empty() && self.src[self.pos + word.len()..].trim_ascii_start().starts_with(b"}");
            let key = if is_name {
                self.pos += word.len();
                Expr::Value(Str::from(word).into())
            } else {
                self.expression()?
            };
            self.expect("}")?;
            return Ok(Expr::Entry(to_name(name), boxed(key)));
        }
        if self.vars.iter().any(|n| n.as_bytes() == name) || matches!(name, b"a" | b"b") {
            return Ok(Expr::Var(to_name(name)));
        }
        Ok(self.undeclared(b'$', name, Expr::Var))
    }

    /// Remember that a variable isn't declared.
    fn undeclared(&mut self, kind: u8, name: &[u8], e: fn(Rc<str>) -> Expr) -> Expr {
        let text = [&[kind], name].concat();
        let start: &[u8] = b"Global symbol \"";
        let hint: &[u8] = b"\" requires explicit package name (did you forget to declare \"my ";
        self.undeclared.get_or_insert_with(|| [start, &text, hint, &text, b"\"?)"].concat().into());
        e(to_name(name))
    }

    fn list(&mut self, name: &[u8]) -> Parsed<Expr> {
        if name.is_empty() {
            return syntax_error();
        }
        if self.lists.iter().any(|n| n.as_bytes() == name) {
            return Ok(Expr::List(to_name(name)));
        }
        Ok(self.undeclared(b'@', name, Expr::List))
    }

    fn map(&mut self, name: &[u8]) -> Parsed<Expr> {
        if name.is_empty() {
            return syntax_error();
        }
        if self.maps.iter().any(|n| n.as_bytes() == name) {
            return Ok(Expr::Map(to_name(name)));
        }
        Ok(self.undeclared(b'%', name, Expr::Map))
    }

    /// What follows `$self`: `{NAME}`, `->{NAME}` or `->Function(...)`.
    fn member(&mut self) -> Parsed<Expr> {
        let arrow = self.rest().starts_with(b"->");
        self.pos += if arrow { 2 } else { 0 };
        if self.peek() == Some(b'{') {
            let name = self.key()?;
            return if matches!(self.peek(), Some(b'{' | b'[')) {
                unsupported(b"An item of something about the file")
            } else {
                Ok(Expr::Member(name))
            };
        }
        let name = self.word();
        let Some(method) = METHODS.iter().find(|m| m.as_bytes() == name).filter(|_| arrow) else {
            return unsupported(&[&b"$self"[..], if arrow { b"->" } else { b"" }, name].concat());
        };
        self.pos += name.len();
        let args = if self.eat("(") { self.arguments()? } else { Vec::new() };
        Ok(Expr::Method(method, args))
    }

    /// A name in braces, which may be in quotes.
    fn key(&mut self) -> Parsed<Str> {
        self.expect("{")?;
        self.space();
        let key = match self.peek() {
            Some(b'\'' | b'"') => literal(self.quoted()?),
            _ => {
                let word = self.word();
                self.pos += word.len();
                word.into()
            }
        };
        self.expect("}")?;
        if key.is_empty() { syntax_error() } else { Ok(key) }
    }

    /// The arguments of a function up to the closing bracket.
    fn arguments(&mut self) -> Parsed<Vec<Expr>> {
        if self.eat(")") {
            return Ok(Vec::new());
        }
        let e = self.expression()?;
        self.expect(")")?;
        Ok(if let Expr::Comma(list) = e { list } else { vec![e] })
    }

    /// Something that begins with a word.
    fn word_term(&mut self) -> Parsed<Expr> {
        let word = self.word();
        let start = self.pos;
        self.pos += word.len();
        self.space();
        if self.rest().starts_with(b"=>") {
            return Ok(Expr::Value(Str::from(word).into()));
        }
        if matches!(word, b"q" | b"qq" | b"qw" | b"m" | b"s" | b"tr" | b"y") && self.peek().is_some()
        {
            return self.quote_like(word);
        }
        if let Some(name) = UNARY_FUNCTIONS.iter().find(|n| n.as_bytes() == word) {
            let mut args = if self.eat("(") {
                self.arguments()?
            } else if self.starts_term() {
                vec![self.binary(NAMED_UNARY)?]
            } else {
                Vec::new()
            };
            if args.is_empty() {
                args.push(topic());
            }
            return if args.len() == 1 { Ok(Expr::Call(name, args)) } else { syntax_error() };
        }
        match word {
            b"map" | b"grep" | b"sort" => return self.for_each(word),
            b"not" if self.eat("(") => return Ok(Expr::Not(boxed(Expr::Comma(self.arguments()?)))),
            b"not" => return Ok(Expr::Not(boxed(self.comma()?))),
            b"my" => return self.declaration(),
            b"do" if self.peek() == Some(b'{') => return self.block(),
            b"return" => {
                let value = if self.starts_term() { Some(boxed(self.comma()?)) } else { None };
                return Ok(Expr::Return(value));
            }
            _ => {}
        }
        let Some(name) = FUNCTIONS.iter().find(|n| n.as_bytes() == word) else {
            if OTHER_WORDS.iter().any(|w| w.as_bytes() == word) {
                return unsupported(&[b"\"", word, b"\""].concat());
            }
            if self.eat("(") {
                self.arguments()?;
                self.later([word, b"() isn't supported in expressions"].concat());
            } else if word.contains(&b':') {
                return unsupported(&[word, b"()"].concat());
            } else {
                self.pos = start + word.len();
                self.later([b"Bareword \"", word, b"\" not allowed while \"strict subs\" in use"].concat());
            }
            return Ok(Expr::Value(Str::from(word).into()));
        };
        let args = if self.eat("(") {
            self.arguments()?
        } else if matches!(*name, "time" | "End" | "EndDir") || !self.starts_term() {
            Vec::new()
        } else if matches!(*name, "undef" | "shift" | "pop") && self.rest().starts_with(b"//") {
            Vec::new() // (this is the operator)
        } else if matches!(*name, "delete" | "exists" | "keys" | "pop" | "scalar" | "shift" | "undef" | "values") {
            vec![self.binary(NAMED_UNARY)?]
        } else {
            match self.comma()? {
                Expr::Comma(list) => list,
                e => vec![e],
            }
        };
        self.check_arguments(name, &args)?;
        Ok(Expr::Call(name, args))
    }

    fn check_arguments(&self, name: &str, args: &[Expr]) -> Parsed<()> {
        let (min, max) = match name {
            "End" | "EndDir" | "time" => (0, 0),
            "DateFmt" | "scalar" => (1, 1),
            "ShiftTime" => (1, 3),
            "NoDups" | "undef" => (0, 1),
            "delete" | "exists" | "keys" | "pop" | "shift" | "values" => (1, 1),
            "split" => (0, 3),
            "atan2" => (2, 2),
            "index" | "rindex" => (2, 3),
            "substr" => (2, 4),
            "join" | "sprintf" | "push" | "unshift" => (1, usize::MAX),
            _ => (0, usize::MAX),
        };
        // (functions of ExifTool)
        let place = if name.starts_with(|c: char| c.is_ascii_uppercase()) { "Image::ExifTool::" } else { "" };
        if args.len() < min {
            return Err(format!("Not enough arguments for {place}{name}").into());
        }
        if args.len() > max {
            return Err(format!("Too many arguments for {place}{name}").into());
        }
        let is_wrong = match name {
            "pop" | "shift" | "push" | "unshift" => !matches!(args[0], Expr::List(_)),
            "delete" => !matches!(args[0], Expr::Entry(..)),
            "exists" => !matches!(args[0], Expr::Entry(..) | Expr::Info(_)),
            "keys" | "values" => !matches!(args[0], Expr::Map(_)),
            "undef" => args.first().is_some_and(|e| !is_target(e)),
            _ => false,
        };
        if is_wrong { Err(format!("Wrong argument for {name}").into()) } else { Ok(()) }
    }

    /// `my $name`, `my @name`, `my %name` or `my ($a, @b)`
    fn declaration(&mut self) -> Parsed<Expr> {
        let several = self.eat("(");
        let mut list = Vec::new();
        loop {
            self.space();
            let kind = self.peek();
            self.pos += 1;
            let name = if self.pos <= self.src.len() { self.word() } else { b"" };
            if name.is_empty() || name[0].is_ascii_digit() || name.contains(&b':') {
                return syntax_error();
            }
            self.pos += name.len();
            let name = to_name(name);
            list.push(match kind {
                Some(b'$') => {
                    self.vars.push(name.clone());
                    Expr::Var(name)
                }
                Some(b'@') => {
                    self.lists.push(name.clone());
                    Expr::List(name)
                }
                Some(b'%') => {
                    self.maps.push(name.clone());
                    Expr::Map(name)
                }
                _ => return syntax_error(),
            });
            if !several {
                return list.pop().map_or_else(syntax_error, Ok);
            }
            if !self.eat(",") {
                self.expect(")")?;
                return Ok(Expr::Comma(list));
            }
        }
    }

    /// `map { ... } LIST`, `map EXPR, LIST`, `sort { ... } LIST` or `sort LIST`
    fn for_each(&mut self, word: &[u8]) -> Parsed<Expr> {
        let name = if word == b"map" { "map" } else if word == b"grep" { "grep" } else { "sort" };
        let in_brackets = self.eat("(");
        self.space();
        let body = if self.peek() == Some(b'{') {
            let body = self.block()?;
            self.eat(",");
            body
        } else if name == "sort" {
            // (the order of texts)
            Expr::Binary(Op::Text(Comparison::Order), boxed(Expr::Var("a".into())), boxed(Expr::Var("b".into())))
        } else {
            let body = self.assignment()?;
            self.expect(",")?;
            body
        };
        let list = if self.starts_term() { self.comma()? } else { Expr::Comma(Vec::new()) };
        if in_brackets {
            self.expect(")")?;
        }
        Ok(Expr::Each(name, boxed(body), boxed(list)))
    }

    // ---- texts and patterns ----------------------------------------------------------------------

    /// The text between the delimiter at this position and the closing one. Brackets may be nested.
    fn quoted(&mut self) -> Parsed<&'a [u8]> {
        let Some(open) = self.peek() else { return syntax_error() };
        let close = match open {
            b'(' => b')',
            b'[' => b']',
            b'{' => b'}',
            b'<' => b'>',
            b => b,
        };
        let s = &self.rest()[1..];
        let mut level = 0;
        let mut i = 0;
        while let Some(&b) = s.get(i) {
            if b == b'\\' {
                i += 1;
            } else if b == close && level == 0 {
                self.pos += i + 2;
                return Ok(&s[..i]);
            } else if b == close {
                level -= 1;
            } else if b == open {
                level += 1;
            }
            i += 1;
        }
        Err([b"Can't find the closing \"", &[close][..], b"\""].concat().into())
    }

    /// `q(...)`, `m/.../`, `s/.../.../`, `tr/.../.../` and so on.
    fn quote_like(&mut self, word: &[u8]) -> Parsed<Expr> {
        let open = self.peek();
        let first = self.quoted()?;
        match word {
            b"q" => return Ok(Expr::Value(literal(first).into())),
            b"qq" => return self.text(first, false),
            b"qw" => {
                let words = first.split(u8::is_ascii_whitespace).filter(|w| !w.is_empty());
                return Ok(Expr::Comma(words.map(|w| Expr::Value(literal(w).into())).collect()));
            }
            b"m" => return self.match_pattern(first),
            _ => {}
        }
        // the second part has its own brackets, or shares a delimiter with the first one
        if matches!(open, Some(b'(' | b'[' | b'{' | b'<')) {
            self.space();
        } else {
            self.pos -= 1;
        }
        let second = self.quoted()?;
        let flags = self.word();
        self.pos += flags.len();
        let copy = flags.contains(&b'r');
        if word != b"s" {
            if flags.iter().any(|f| !b"cdsr".contains(f)) {
                return syntax_error();
            }
            for escape in first.windows(2).chain(second.windows(2)).filter(|w| w[0] == b'\\') {
                if escape[1].is_ascii_alphabetic() && !b"ntrfaexocN".contains(&escape[1]) {
                    let c = char::from(escape[1]);
                    self.warnings.push(format!("Unrecognized escape \\{c} passed through\n").into());
                }
            }
            let table = Tr::new(&first.into(), &second.into(), &String::from_utf8_lossy(flags))?;
            return Ok(Expr::Translate { target: boxed(topic()), table: Rc::new(table), copy });
        }
        // (there are no variables between single quotes)
        let is_literal = open == Some(b'\'');
        let pattern = self.pattern(first, flags, b"gimsxnaulore")?;
        let new = if is_literal && !flags.contains(&b'e') {
            Expr::Value(literal(second).into())
        } else if flags.contains(&b'e') {
            self.inner(second, Parser::statements)?
        } else {
            self.inner(second, |p| p.text_parts(false, true))?
        };
        Ok(Expr::Replace { target: boxed(topic()), pattern, new: boxed(new), copy })
    }

    fn match_pattern(&mut self, source: &'a [u8]) -> Parsed<Expr> {
        let flags = self.word();
        // (a word may follow without a space)
        let flags = &flags[..flags.iter().take_while(|f| b"gimsxnaulo".contains(f)).count()];
        self.pos += flags.len();
        if self.peek().is_some_and(is_word) {
            return syntax_error();
        }
        Ok(Expr::Match(boxed(topic()), self.pattern(source, flags, b"gimsxnaulo")?))
    }

    fn pattern(&mut self, source: &'a [u8], flags: &[u8], allowed: &[u8]) -> Parsed<Pattern> {
        if flags.iter().any(|f| !allowed.contains(f)) {
            return syntax_error();
        }
        let all = flags.contains(&b'g');
        let flags: String = flags.iter().filter(|f| !b"gore".contains(f)).map(|f| char::from(*f)).collect();
        let source = self.text(source, true)?;
        if let Expr::Value(Value::Str(s)) = &source {
            Regex::cached(s, &flags)?; // (find mistakes before anything is done)
        }
        Ok(Pattern { source: boxed(source), flags, all })
    }

    /// Parse something inside of a text.
    fn inner<T>(&mut self, source: &'a [u8], f: impl FnOnce(&mut Parser<'a>) -> Parsed<T>) -> Parsed<T> {
        let old = (std::mem::replace(&mut self.src, source), std::mem::take(&mut self.pos));
        let result = f(self);
        let at_end = self.pos >= source.len();
        (self.src, self.pos) = old;
        if at_end { result } else { result.and_then(|_| syntax_error()) }
    }

    /// A text with variables.
    fn text(&mut self, source: &'a [u8], is_pattern: bool) -> Parsed<Expr> {
        self.inner(source, |p| p.text_parts(is_pattern, false))
    }

    fn text_parts(&mut self, is_pattern: bool, is_replacement: bool) -> Parsed<Expr> {
        let mut parts: Vec<Part> = Vec::new();
        let mut level = 0;
        let mut text: Vec<u8> = Vec::new();
        while let Some(b) = self.peek() {
            let next = self.next(1);
            let part = match b {
                b'\\' => match next {
                    Some(mode @ (b'U' | b'L' | b'Q' | b'E' | b'u' | b'l')) => {
                        self.pos += 2;
                        match mode {
                            b'E' if level == 0 => {
                                self.warnings.push("Useless use of \\E\n".into());
                                continue;
                            }
                            b'E' => level -= 1,
                            b'U' | b'L' | b'Q' => level += 1,
                            _ => {}
                        }
                        Part::Mode(mode)
                    }
                    // ("\1" stands for "$1" in the new text of "s///")
                    Some(n @ b'1'..=b'9') if is_replacement && !self.next(2).is_some_and(|b| b.is_ascii_digit()) => {
                        self.pos += 2;
                        let n = n - b'0';
                        self.warnings.push(format!("\\{n} better written as ${n}\n").into());
                        Part::Value(Expr::Group(n.into()))
                    }
                    Some(c) if is_pattern => {
                        text.extend([b'\\', c]);
                        self.pos += 2;
                        continue;
                    }
                    _ => {
                        self.pos += 1;
                        match self.escape()? {
                            Ok(byte) => {
                                text.push(byte);
                                continue;
                            }
                            Err(wide) => Part::Text(wide),
                        }
                    }
                },
                // (this is the end of the text in a pattern, unless a name follows)
                b'$' if next.is_some_and(|n| is_word(n) || b"{&$#".contains(&n))
                    && !(is_pattern && matches!(next, Some(b'$' | b'#')) && !self.rest().starts_with(b"$$self")) =>
                {
                    Part::Value(self.variable(true)?)
                }
                b'@' if self.rest().starts_with(b"@{[") => {
                    self.pos += 3;
                    let list = if self.starts_term() { self.expression()? } else { Expr::Comma(Vec::new()) };
                    self.expect("]")?;
                    self.expect("}")?;
                    Part::List(list)
                }
                b'@' if next.is_some_and(|n| n.is_ascii_alphabetic() || n == b'_') => {
                    self.pos += 1;
                    let name = self.word();
                    self.pos += name.len();
                    let list = self.list(name)?;
                    if self.peek() == Some(b'[') {
                        self.pos += 1;
                        let index = self.expression()?;
                        self.expect("]")?;
                        Part::List(Expr::Item(boxed(list), boxed(index)))
                    } else {
                        Part::List(list)
                    }
                }
                _ => {
                    text.push(b);
                    self.pos += 1;
                    continue;
                }
            };
            if !text.is_empty() {
                parts.push(Part::Text(std::mem::take(&mut text).into()));
            }
            parts.push(part);
        }
        if parts.is_empty() {
            return Ok(Expr::Value(Str::from(text).into()));
        }
        if !text.is_empty() {
            parts.push(Part::Text(text.into()));
        }
        Ok(Expr::Text(parts))
    }

    /// The character for an escape sequence after its backslash, as a byte or as a text.
    fn escape(&mut self) -> Parsed<Result<u8, Str>> {
        let Some(c) = self.peek() else { return syntax_error() };
        self.pos += 1;
        let digits = |s: &[u8], max: usize, radix: u32| {
            s.iter().take(max).take_while(|b| char::from(**b).is_digit(radix)).count()
        };
        let number = |s: &[u8], radix: u32| {
            std::str::from_utf8(s).ok().and_then(|s| u32::from_str_radix(s.trim(), radix).ok()).unwrap_or(0)
        };
        Ok(Ok(match c {
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'f' => 0x0c,
            b'a' => 0x07,
            b'b' => 0x08,
            b'e' => 0x1b,
            b'0'..=b'7' => {
                self.pos -= 1;
                let n = digits(self.rest(), 3, 8);
                let code = number(&self.rest()[..n], 8);
                self.pos += n;
                code as u8
            }
            b'x' if self.peek() == Some(b'{') => {
                let code = number(self.quoted()?, 16);
                match u8::try_from(code) {
                    Ok(byte) => byte,
                    Err(_) => return Ok(Err(Str::from_chars([u64::from(code)]))),
                }
            }
            b'x' => {
                let n = digits(self.rest(), 2, 16);
                let code = number(&self.rest()[..n], 16);
                self.pos += n;
                code as u8
            }
            c => {
                if c.is_ascii_alphanumeric() {
                    self.warnings.push(format!("Unrecognized escape \\{} passed through\n", char::from(c)).into());
                }
                c
            }
        }))
    }
}

/// A text in single quotes, where a backslash only matters before a quote or another backslash.
fn literal(source: &[u8]) -> Str {
    let mut out = Vec::with_capacity(source.len());
    let mut i = 0;
    while let Some(&b) = source.get(i) {
        i += usize::from(b == b'\\' && matches!(source.get(i + 1), Some(b'\\' | b'\'')));
        out.push(source[i]);
        i += 1;
    }
    out.into()
}

fn is_function(word: &[u8]) -> bool {
    [UNARY_FUNCTIONS, FUNCTIONS, OTHER_WORDS, &["do", "grep", "map", "q", "qq", "qw", "sort"]]
        .iter()
        .any(|list| list.iter().any(|w| w.as_bytes() == word))
}

fn to_name(name: &[u8]) -> Rc<str> {
    String::from_utf8_lossy(name).into()
}

/// Can the expression get another value?
fn is_target(e: &Expr) -> bool {
    match e {
        Expr::Var(_) | Expr::List(_) | Expr::Map(_) | Expr::Entry(..) | Expr::Info(_) => true,
        Expr::Item(list, _) => matches!(**list, Expr::List(_)),
        Expr::Call("substr", args) => args.len() < 4 && is_target(&args[0]),
        Expr::Comma(list) => {
            list.iter().all(|e| is_target(e) || matches!(e, Expr::Call("undef", args) if args.is_empty()))
        }
        _ => false,
    }
}

/// The target of an operator that changes a value, unless it only makes a changed copy.
fn check_target(e: Expr, copy: bool) -> Parsed<Expr> {
    let e = match e {
        Expr::Comma(mut list) if list.len() == 1 => list.remove(0),
        // ("($a = $b) =~ s/x/y/" changes $a)
        e => e,
    };
    if copy || is_target(&e) || matches!(&e, Expr::Assign(target, ..) if is_target(target)) {
        return Ok(e);
    }
    Err("Can't change the value of this expression".into())
}
