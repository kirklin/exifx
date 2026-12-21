// SPDX-License-Identifier: GPL-3.0-or-later
//! Syntax tree of Perl code.
//!
//! Variables are resolved while the code is parsed: a lexical variable is the number of a
//! slot in the pad of its subroutine, and a package variable is a direct reference to its
//! entry in the symbol table.

use super::regex::Regex;
use super::symtab::{Glob, Sigil};
use super::tr::Tr;
use super::warnings::{Line, Warnings};
use super::{CodeRef, PStr, Sv};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// Index of a lexical variable in the pad of its subroutine.
pub type Slot = u32;

/// The code of a file, a string or a subroutine.
pub struct Body {
    pub block: Block,
    /// Size of the pad.
    pub slots: usize,
    /// Name of the variable in each slot, with its sigil, for messages.
    pub names: Vec<PStr>,
    /// Variables of the enclosing code that are used here: (slot there, slot here).
    pub captures: Vec<(Slot, Slot)>,
    /// Variables that existed before the code was run, because subroutines defined in it
    /// refer to them. They are used the first time the code runs.
    pub early: RefCell<Vec<(Slot, Sv)>>,
    /// `state` variables, which keep their values between calls.
    pub statics: Vec<(Slot, Sv)>,
    pub file: Rc<str>,
    /// Package in which the code starts.
    pub package: Rc<str>,
    /// Name of the subroutine without package, or "__ANON__".
    pub name: PStr,
    /// Prototype of the subroutine.
    pub proto: Option<PStr>,
    /// The code uses `@_` in a way that shows whether its items are the variables of the caller.
    pub aliases: bool,
    /// `sub name : lvalue`: something can be assigned to the result.
    pub lvalue: bool,
    /// The variables of calls that have ended. The next calls use them again if nothing refers to them.
    pub spare: RefCell<Vec<Vec<Sv>>>,
}

impl Body {
    /// Code that does nothing.
    pub fn empty(file: Rc<str>, package: Rc<str>) -> Body {
        Body {
            block: Block::default(),
            slots: 0,
            names: Vec::new(),
            captures: Vec::new(),
            early: RefCell::default(),
            statics: Vec::new(),
            file,
            package,
            name: PStr::EMPTY,
            proto: None,
            aliases: false,
            lvalue: false,
            spare: RefCell::default(),
        }
    }
}

/// Statements with their own scope.
#[derive(Default)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    /// The labels of the statements, if there are any.
    pub labels: Option<Labels>,
    /// The variables that are declared within the block.
    pub slots: std::ops::Range<Slot>,
}

/// Labels, and the indexes of the statements that have them.
pub type Labels = Rc<[(PStr, usize)]>;

impl Block {
    /// A block with only one statement.
    pub fn new(line: Line, op: StmtOp) -> Block {
        Block { stmts: vec![Stmt { line, op }], labels: None, slots: 0..0 }
    }
}

pub struct Stmt {
    pub line: Line,
    pub op: StmtOp,
}

pub enum StmtOp {
    Expr(Expr),
    If(Box<If>),
    Loop(Box<Loop>),
    Foreach(Box<Foreach>),
    /// Block that isn't part of another statement: a loop that runs once.
    Block(Box<Bare>),
    /// `given`, with the expression for the topic
    Given(Box<(Expr, Block)>),
    When(Box<When>),
    /// Give the parameters of a subroutine their values.
    Signature(Box<Signature>),
    /// Nothing to do at run time (`sub` and `package` declarations).
    Nop,
}

/// `when (...) { ... }`, or `default { ... }` without a condition
pub struct When {
    pub cond: Option<Expr>,
    pub body: Block,
}

/// `sub name($x, $y = 5, @rest)`
pub struct Signature {
    pub params: Vec<Param>,
    /// The array or hash for all other arguments
    pub rest: Option<(Sigil, Option<Slot>)>,
    /// Number of arguments that have no default value
    pub required: usize,
}

/// A parameter of a subroutine, which may have no name.
pub struct Param {
    pub slot: Option<Slot>,
    /// The default value. (`$x =` has none, but isn't required either.)
    pub default: Option<Option<Expr>>,
}

/// Condition of a statement.
pub struct Test {
    pub expr: Expr,
    /// The condition is met if the expression is false (`unless`, `until`).
    pub negate: bool,
}

pub struct If {
    /// Line, condition and block of `if` and of each `elsif`.
    pub arms: Vec<(u32, Test, Block)>,
    pub other: Option<Block>,
}

/// `while`, `until` and `for (;;)`
pub struct Loop {
    pub label: Option<PStr>,
    pub init: Option<Expr>,
    /// `None` is always true.
    pub cond: Option<Test>,
    pub step: Option<Expr>,
    pub body: Block,
    pub cont: Option<Block>,
    /// The body runs before the condition is tested (`do { } while`).
    pub post: bool,
}

pub struct Foreach {
    pub label: Option<PStr>,
    pub var: LoopVar,
    pub list: Expr,
    pub body: Block,
    pub cont: Option<Block>,
}

pub enum LoopVar {
    Lex(Slot),
    Pkg(Rc<Glob>),
}

pub struct Bare {
    pub label: Option<PStr>,
    pub body: Block,
    pub cont: Option<Block>,
}

/// Something that denotes an array.
pub enum Array {
    /// `@x`
    Lex(Slot),
    /// `my @x`
    My(Slot),
    /// `@X::y`
    Pkg(Rc<Glob>),
    /// `@_`
    Args,
    /// `@$x`, or the array of `$x->[0]`. The flag is set for `use strict 'refs'`.
    Deref(Box<Expr>, bool),
    /// `@-` and `@+`
    Starts,
    Ends,
}

/// Something that denotes a hash.
pub enum Hash {
    /// `%x`
    Lex(Slot),
    /// `my %x`
    My(Slot),
    /// `%X::y`
    Pkg(Rc<Glob>),
    /// `%$x`, or the hash of `$x->{a}`. The flag is set for `use strict 'refs'`.
    Deref(Box<Expr>, bool),
    /// `%+`
    Groups,
    /// `%-`
    AllGroups,
    /// `%!`
    Errors,
}

/// Variables with a special meaning that aren't ordinary package variables.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Special {
    /// `$&`
    Match,
    /// `` $` ``
    Before,
    /// `$'`
    After,
    /// `$+`
    LastGroup,
    /// `$^N`
    LastClosed,
    /// `$^S`
    InEval,
    /// `$.`
    LineNumber,
    /// `${^GLOBAL_PHASE}`
    Phase,
    /// `$!`
    Errno,
    /// `$!` in numeric context
    ErrnoNumber,
}

/// Operators with two operands that are always evaluated.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Concat,
    Repeat,
    Shl,
    Shr,
    BitAnd,
    BitOr,
    BitXor,
    /// `&.`, `|.` and `^.`, which take their operands as strings
    TextAnd,
    TextOr,
    TextXor,
    /// `&`, `|` and `^` with `use feature 'bitwise'`: these take them as numbers.
    NumAnd,
    NumOr,
    NumXor,
    NumEq,
    NumNe,
    NumLt,
    NumGt,
    NumLe,
    NumGe,
    NumCmp,
    StrEq,
    StrNe,
    StrLt,
    StrGt,
    StrLe,
    StrGe,
    StrCmp,
    Xor,
    /// The operator under `use integer`.
    Int(IntOp),
}

/// Operators that are different under `use integer`: they convert their operands to integers with a sign.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IntOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Shl,
    Shr,
    And,
    Or,
    Xor,
    NumAnd,
    NumOr,
    NumXor,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Cmp,
}

impl IntOp {
    const ALL: [(IntOp, BinOp); 20] = [
        (IntOp::Add, BinOp::Add),
        (IntOp::Sub, BinOp::Sub),
        (IntOp::Mul, BinOp::Mul),
        (IntOp::Div, BinOp::Div),
        (IntOp::Mod, BinOp::Mod),
        (IntOp::Shl, BinOp::Shl),
        (IntOp::Shr, BinOp::Shr),
        (IntOp::And, BinOp::BitAnd),
        (IntOp::Or, BinOp::BitOr),
        (IntOp::Xor, BinOp::BitXor),
        (IntOp::NumAnd, BinOp::NumAnd),
        (IntOp::NumOr, BinOp::NumOr),
        (IntOp::NumXor, BinOp::NumXor),
        (IntOp::Eq, BinOp::NumEq),
        (IntOp::Ne, BinOp::NumNe),
        (IntOp::Lt, BinOp::NumLt),
        (IntOp::Gt, BinOp::NumGt),
        (IntOp::Le, BinOp::NumLe),
        (IntOp::Ge, BinOp::NumGe),
        (IntOp::Cmp, BinOp::NumCmp),
    ];
}

impl BinOp {
    /// The same operator without `use integer`.
    pub fn base(self) -> BinOp {
        match self {
            BinOp::Int(op) => IntOp::ALL.iter().find(|(o, _)| *o == op).map_or(self, |(_, base)| *base),
            op => op,
        }
    }

    /// The operator that takes the place of this one under `use integer`.
    pub fn to_integer(self) -> BinOp {
        IntOp::ALL.iter().find(|(_, base)| *base == self).map_or(self, |(op, _)| BinOp::Int(*op))
    }

    /// Does the operator convert its operands to numbers?
    pub fn is_numeric(self) -> bool {
        use BinOp::*;
        matches!(
            self.base(),
            Add | Sub | Mul | Div | Mod | Pow | Shl | Shr | NumAnd | NumOr | NumXor | NumEq | NumNe | NumLt | NumGt
            | NumLe | NumGe | NumCmp
        )
    }

    /// Description of the operator in Perl's messages.
    pub fn desc(self) -> &'static str {
        match self {
            BinOp::Add => "addition (+)",
            BinOp::Sub => "subtraction (-)",
            BinOp::Mul => "multiplication (*)",
            BinOp::Div => "division (/)",
            BinOp::Mod => "modulus (%)",
            BinOp::Pow => "exponentiation (**)",
            BinOp::Concat => "concatenation (.) or string",
            BinOp::Repeat => "repeat (x)",
            BinOp::Shl => "left bitshift (<<)",
            BinOp::Shr => "right bitshift (>>)",
            BinOp::BitAnd => "bitwise and (&)",
            BinOp::BitOr => "bitwise or (|)",
            BinOp::BitXor => "bitwise xor (^)",
            BinOp::TextAnd => "string bitwise and (&.)",
            BinOp::TextOr => "string bitwise or (|.)",
            BinOp::TextXor => "string bitwise xor (^.)",
            BinOp::NumAnd => "numeric bitwise and (&)",
            BinOp::NumOr => "numeric bitwise or (|)",
            BinOp::NumXor => "numeric bitwise xor (^)",
            BinOp::NumEq => "numeric eq (==)",
            BinOp::NumNe => "numeric ne (!=)",
            BinOp::NumLt => "numeric lt (<)",
            BinOp::NumGt => "numeric gt (>)",
            BinOp::NumLe => "numeric le (<=)",
            BinOp::NumGe => "numeric ge (>=)",
            BinOp::NumCmp => "numeric comparison (<=>)",
            BinOp::StrEq => "string eq",
            BinOp::StrNe => "string ne",
            BinOp::StrLt => "string lt",
            BinOp::StrGt => "string gt",
            BinOp::StrLe => "string le",
            BinOp::StrGe => "string ge",
            BinOp::StrCmp => "string comparison (cmp)",
            BinOp::Xor => "logical xor",
            BinOp::Int(op) => match op {
                IntOp::Add => "integer addition (+)",
                IntOp::Sub => "integer subtraction (-)",
                IntOp::Mul => "integer multiplication (*)",
                IntOp::Div => "integer division (/)",
                IntOp::Mod => "integer modulus (%)",
                IntOp::Eq => "integer eq (==)",
                IntOp::Ne => "integer ne (!=)",
                IntOp::Lt => "integer lt (<)",
                IntOp::Gt => "integer gt (>)",
                IntOp::Le => "integer le (<=)",
                IntOp::Ge => "integer ge (>=)",
                IntOp::Cmp => "integer comparison (<=>)",
                _ => self.base().desc(),
            },
        }
    }
}

/// Operators that may not evaluate their second operand.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Logic {
    And,
    Or,
    /// `//`
    Defined,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UnOp {
    Not,
    Neg,
    BitNot,
    /// `~.`, and `~` with `use feature 'bitwise'`
    TextNot,
    NumNot,
    /// `-` under `use integer`
    IntNeg,
    /// `~` under `use integer`, without and with the feature
    IntBitNot,
    IntNumNot,
}

impl UnOp {
    /// The operator that takes the place of this one under `use integer`.
    pub fn to_integer(self) -> UnOp {
        match self {
            UnOp::Neg => UnOp::IntNeg,
            UnOp::BitNot => UnOp::IntBitNot,
            UnOp::NumNot => UnOp::IntNumNot,
            op => op,
        }
    }

    /// Description for messages.
    pub fn desc(self) -> &'static str {
        match self {
            UnOp::Not => "not",
            UnOp::Neg => "negation (-)",
            UnOp::IntNeg => "integer negation (-)",
            UnOp::BitNot | UnOp::IntBitNot => "1's complement (~)",
            UnOp::NumNot | UnOp::IntNumNot => "numeric 1's complement (~)",
            UnOp::TextNot => "string 1's complement (~)",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IncDec {
    PreInc,
    PreDec,
    PostInc,
    PostDec,
}

impl IncDec {
    /// Description for messages.
    pub fn desc(self) -> &'static str {
        match self {
            IncDec::PreInc => "preincrement (++)",
            IncDec::PreDec => "predecrement (--)",
            IncDec::PostInc => "postincrement (++)",
            IncDec::PostDec => "postdecrement (--)",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Jump {
    Next,
    Last,
    Redo,
    Goto,
    /// The end of `given`, or of one pass of a loop with `when`
    Break,
    /// `continue`: go on after `when`.
    Continue,
}

impl Jump {
    pub fn name(self) -> &'static str {
        match self {
            Jump::Next => "next",
            Jump::Last => "last",
            Jump::Redo => "redo",
            Jump::Goto => "goto",
            Jump::Break => "break",
            Jump::Continue => "continue",
        }
    }
}

pub enum Expr {
    /// A number, or a string without variables.
    Const(Sv),
    /// `(a, b, c)`
    List(Vec<Expr>),
    /// A string with variables: the parts are joined.
    Interp(Vec<Expr>),
    /// Values that are joined by operators (`$a . $b . "c"`).
    Concat(Vec<Expr>),
    /// An array in a string, joined with `$"`.
    Join(Box<Expr>),

    // ---- variables
    /// `$x`
    Lex(Slot),
    /// `my $x`
    My(Slot),
    /// `state $x = ...`: the variable, and an assignment that is made only once. The variable in the slot is
    /// true after that.
    Once(Slot, Box<(Expr, Expr)>),
    /// `$X::y`
    Pkg(Rc<Glob>),
    /// `$_`
    Topic,
    /// `$1`
    Group(usize),
    Special(Special),
    /// `$$x`. The flag is set for `use strict 'refs'`.
    Deref(Box<Expr>, bool),
    /// `@x`
    Array(Array),
    /// `%x`
    Hash(Hash),
    /// `$#x`
    LastIndex(Array),
    /// `$x[i]`
    Index(Box<(Array, Expr)>),
    /// `$x{k}`
    Key(Box<(Hash, Expr)>),
    /// `@x[...]`
    Slice(Box<(Array, Expr)>),
    /// `@x{...}`
    KeySlice(Box<(Hash, Expr)>),
    /// `%x[...]`
    IndexPairs(Box<(Array, Expr)>),
    /// `%x{...}`
    KeyPairs(Box<(Hash, Expr)>),
    /// `(...)[...]`
    ListSlice(Box<(Expr, Expr)>),
    /// `*x`
    Glob(Rc<Glob>),
    /// `*$x`. The flag is set for `use strict 'refs'`.
    GlobDeref(Box<Expr>, bool),
    /// `*x{THING}`
    GlobPart(Box<(Expr, Expr)>),

    // ---- references
    /// `\x`
    Ref(Box<Expr>),
    /// `\&x`
    CodeRef(Rc<Glob>),
    /// `\&$x`
    CodeDeref(Box<Expr>),
    /// `[...]`
    AnonArray(Vec<Expr>),
    /// `{...}`
    AnonHash(Vec<Expr>),
    /// `sub {...}`
    AnonSub(Rc<Body>),

    // ---- operators
    Binary(BinOp, Box<(Expr, Expr)>),
    /// `a < b < c`: the next comparison is made if all before are true.
    Chain(Box<(Expr, Vec<(BinOp, Expr)>)>),
    /// `(...) x n`
    RepeatList(Box<(Expr, Expr)>),
    /// `a && b && c`
    Logic(Logic, Vec<Expr>),
    Unary(UnOp, Box<Expr>),
    /// `a ? b : c`
    Cond(Box<(Expr, Expr, Expr)>),
    /// `a .. b`. The state is used in scalar context.
    Range(Box<(Expr, Expr)>, FlipFlop),
    /// `a ~~ b`
    SmartMatch(Box<(Expr, Expr)>),
    /// `$x isa Class`
    Isa(Box<(Expr, Expr)>),
    /// `$x = ...`
    Assign(Box<(Expr, Expr)>),
    /// `($x, @y) = ...`
    AssignList(Box<(Expr, Expr)>),
    /// `$x += ...`
    Update(BinOp, Box<(Expr, Expr)>),
    /// `$x ||= ...`
    UpdateLogic(Logic, Box<(Expr, Expr)>),
    IncDec(IncDec, Box<Expr>),

    // ---- patterns
    /// `m//`
    Match(Box<Match>),
    /// `s///`
    Subst(Box<Subst>),
    /// `tr///`
    Trans(Box<Trans>),
    /// `qr//`
    Pattern(Box<Pattern>),

    // ---- calls
    Func(Func, Vec<Expr>),
    Call(Box<Call>),
    Method(Box<Method>),
    Sort(Box<Sort>),
    Map(Box<Map>),
    /// `print` and `printf`
    Print(Box<Print>),
    /// `-e $file`
    FileTest(u8, Box<Expr>),
    /// `<FH>`
    ReadLine(Box<Expr>),

    // ---- control
    Do(Box<Block>),
    Eval(Box<Block>),
    EvalStr(Box<EvalStr>),
    Local(Box<Expr>),
    Return(Option<Box<Expr>>),
    /// `goto &name`
    GotoSub(Box<Callee>),
    /// With the label, which may be calculated.
    Jump(Jump, Option<Box<Expr>>),
    WantArray,
    /// `__SUB__`
    CurrentSub,
}

/// State of `a .. b` in scalar context.
#[derive(Default)]
pub struct FlipFlop {
    /// How often it has been true since `a` was, or 0
    pub count: Cell<i64>,
    /// Written as `...`: `b` isn't tested at the same time as `a`.
    pub waits: bool,
}

/// A regular expression, which may contain variables.
pub struct Pattern {
    pub src: Expr,
    /// Modifiers that the regular expression engine must know about.
    pub flags: &'static str,
    /// The source is constant.
    pub constant: bool,
    /// Written as `/.../`, `m/.../` or `qr/.../`, and not as another expression.
    pub from_slashes: bool,
    /// The compiled pattern, if it is constant.
    pub compiled: OnceCell<Arc<Regex>>,
    /// The last pattern that was used, if it isn't constant.
    pub last: RefCell<Option<(PStr, Arc<Regex>)>>,
}

impl Pattern {
    /// The pattern is the value of an expression: `$val =~ $re`
    pub fn from_value(src: Expr) -> Pattern {
        Pattern {
            src,
            flags: "",
            constant: false,
            from_slashes: false,
            compiled: OnceCell::new(),
            last: RefCell::default(),
        }
    }
}

pub struct Match {
    /// `$_` if not given.
    pub target: Option<Expr>,
    pub pattern: Pattern,
    /// Modifier `g`
    pub global: bool,
    /// Modifier `c`: keep the position after a match that failed.
    pub keep_pos: bool,
    /// The target if it is a constant, and where the next match starts in it.
    pub constant: RefCell<Option<(PStr, (usize, bool))>>,
    /// `m?...?`, which matches only once (until `reset`). Has it matched?
    pub once: Option<Rc<Cell<bool>>>,
}

pub struct Subst {
    pub target: Option<Expr>,
    pub pattern: Pattern,
    pub with: Expr,
    pub global: bool,
    /// Modifier `r`: return the result instead of changing the variable.
    pub copy: bool,
}

pub struct Trans {
    pub target: Option<Expr>,
    pub tr: Tr,
    /// The variable isn't changed: `tr/a-z//`.
    pub count_only: bool,
    /// Modifier `r`
    pub copy: bool,
}

pub enum Callee {
    Named(Rc<Glob>),
    /// `&$x(...)` or `$x->(...)`. The flag is set for `use strict 'refs'`.
    Expr(Expr, bool),
}

pub struct Call {
    pub code: Callee,
    pub args: Vec<Expr>,
    /// `&foo;`: call with the arguments of the current subroutine.
    pub same_args: bool,
}

impl Call {
    /// The value, if this is the name of a constant.
    pub fn constant(&self) -> Option<Sv> {
        match &self.code {
            Callee::Named(g) if self.args.is_empty() && !self.same_args => match g.own_code()? {
                CodeRef::Perl(s) => s.constant_value().filter(|l| l.len() == 1)?.pop(),
                _ => None,
            },
            _ => None,
        }
    }
}

pub enum MethodName {
    Named(PStr),
    Expr(Expr),
}

pub struct Method {
    pub object: Expr,
    pub name: MethodName,
    pub args: Vec<Expr>,
    /// Package of the code, for `SUPER::`.
    pub package: Rc<str>,
}

/// How `sort` compares.
pub enum Order {
    /// `sort @x`
    Str,
    /// `sort { $b cmp $a } @x`
    StrRev,
    /// `sort { $a <=> $b } @x`
    Num,
    /// `sort { $b <=> $a } @x`
    NumRev,
    Block(Block),
    /// Name of a subroutine, or an expression that gives a reference to it.
    Sub(Callee),
}

pub struct Sort {
    pub order: Order,
    pub list: Expr,
    /// `$a` and `$b` of the package.
    pub vars: (Rc<Glob>, Rc<Glob>),
}

pub enum MapBody {
    Block(Block),
    Expr(Expr),
}

/// `map` and `grep`
pub struct Map {
    pub grep: bool,
    pub body: MapBody,
    pub list: Expr,
}

pub struct Print {
    /// File handle, or `None` for the selected one.
    pub to: Option<Expr>,
    pub args: Vec<Expr>,
    /// `printf`
    pub format: bool,
    /// `say`
    pub newline: bool,
}

/// `eval $string`
pub struct EvalStr {
    pub src: Expr,
    /// Lexical variables that can be used by the string.
    pub scope: Vec<(PStr, Slot)>,
    /// Same for variables declared with `our`.
    pub ours: Vec<(PStr, Rc<Glob>)>,
    pub package: Rc<str>,
    pub strict: super::parser::Strict,
    pub warnings: Warnings,
    pub features: super::features::Features,
}

macro_rules! funcs {
    ($( $id:ident $name:literal $kind:ident $min:literal $max:tt $desc:literal; )*) => {
        /// Built-in functions.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Func { $($id),* }

        impl Func {
            /// Find a function by name.
            pub fn find(name: &[u8]) -> Option<Func> {
                static INDEX: std::sync::OnceLock<rustc_hash::FxHashMap<&'static [u8], Func>> =
                    std::sync::OnceLock::new();
                let index = INDEX.get_or_init(|| [$( ($name.as_bytes(), Func::$id) ),*].into_iter().collect());
                index.get(name).copied()
            }

            pub fn name(self) -> &'static str {
                match self { $( Func::$id => $name ),* }
            }

            /// Description of the function in messages about its arguments.
            pub fn desc(self) -> &'static str {
                match self { $( Func::$id => if $desc.is_empty() { $name } else { $desc } ),* }
            }

            /// How the arguments are parsed.
            pub fn kind(self) -> FuncKind {
                match self { $( Func::$id => FuncKind::$kind ),* }
            }

            /// Smallest and largest number of arguments.
            pub fn arity(self) -> (usize, usize) {
                match self { $( Func::$id => ($min, $max) ),* }
            }
        }
    };
}

/// How the arguments of a function are parsed if they aren't in parentheses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FuncKind {
    /// No arguments.
    None,
    /// One argument. The operator binds tighter than comparisons.
    Unary,
    /// Same, with `$_` as the default.
    Topic,
    /// All arguments up to the end of the list.
    List,
}

const ANY: usize = usize::MAX;

funcs! {
    Abs "abs" Topic 0 1 "";
    Alarm "alarm" Topic 0 1 "";
    Atan2 "atan2" List 2 2 "";
    Binmode "binmode" List 1 2 "";
    Bless "bless" List 1 2 "";
    Caller "caller" Unary 0 1 "";
    Chdir "chdir" Unary 0 1 "";
    Chmod "chmod" List 0 ANY "";
    Chomp "chomp" Topic 0 ANY "";
    Chop "chop" Topic 0 ANY "";
    Chown "chown" List 0 ANY "";
    Chr "chr" Topic 0 1 "";
    Close "close" Unary 0 1 "";
    Closedir "closedir" Unary 1 1 "";
    Cos "cos" Topic 0 1 "";
    Defined "defined" Topic 0 1 "defined operator";
    Delete "delete" Unary 1 1 "";
    Die "die" List 0 ANY "";
    Each "each" Unary 1 1 "";
    Eof "eof" Unary 0 1 "";
    Exec "exec" List 0 ANY "";
    Exists "exists" Unary 1 1 "";
    Exit "exit" Unary 0 1 "";
    Exp "exp" Topic 0 1 "";
    Fileno "fileno" Unary 1 1 "";
    Flock "flock" List 2 2 "";
    Fork "fork" None 0 0 "";
    Formline "formline" List 1 ANY "";
    Getc "getc" Unary 0 1 "";
    Endgrent "endgrent" None 0 0 "";
    Endpwent "endpwent" None 0 0 "";
    Getgrent "getgrent" None 0 0 "";
    Getgrgid "getgrgid" Unary 1 1 "";
    Getgrnam "getgrnam" Unary 1 1 "";
    Getlogin "getlogin" None 0 0 "";
    Getpgrp "getpgrp" Unary 0 1 "";
    Getppid "getppid" None 0 0 "";
    Getpriority "getpriority" List 2 2 "";
    Getpwent "getpwent" None 0 0 "";
    Getpwnam "getpwnam" Unary 1 1 "";
    Getpwuid "getpwuid" Unary 1 1 "";
    Glob "glob" Topic 0 1 "";
    Gmtime "gmtime" Unary 0 1 "";
    Hex "hex" Topic 0 1 "";
    Index "index" List 2 3 "";
    Int "int" Topic 0 1 "";
    Join "join" List 1 ANY "join or string";
    Keys "keys" Unary 1 1 "";
    Kill "kill" List 0 ANY "";
    Lc "lc" Topic 0 1 "";
    Lcfirst "lcfirst" Topic 0 1 "";
    Length "length" Topic 0 1 "";
    Link "link" List 2 2 "";
    Localtime "localtime" Unary 0 1 "";
    Lock "lock" Unary 1 1 "";
    Log "log" Topic 0 1 "";
    Lstat "lstat" Topic 0 1 "";
    Mkdir "mkdir" List 0 2 "";
    Oct "oct" Topic 0 1 "";
    Open "open" List 1 ANY "";
    Opendir "opendir" List 2 2 "";
    Ord "ord" Topic 0 1 "";
    Pack "pack" List 1 ANY "";
    Pipe "pipe" List 2 2 "";
    Pop "pop" Unary 0 1 "";
    Pos "pos" Topic 0 1 "match position";
    Prototype "prototype" Topic 0 1 "subroutine prototype";
    Push "push" List 1 ANY "";
    Quotemeta "quotemeta" Topic 0 1 "";
    Rand "rand" Unary 0 1 "";
    Read "read" List 3 4 "";
    Readdir "readdir" Unary 1 1 "";
    Readline "readline" Unary 0 1 "<HANDLE>";
    Readlink "readlink" Topic 0 1 "";
    Ref "ref" Topic 0 1 "reference-type operator";
    Rename "rename" List 2 2 "";
    Require "require" Topic 0 1 "";
    Reset "reset" Unary 0 1 "symbol reset";
    Reverse "reverse" List 0 ANY "";
    Rewinddir "rewinddir" Unary 1 1 "";
    Rindex "rindex" List 2 3 "";
    Rmdir "rmdir" Topic 0 1 "";
    Scalar "scalar" Unary 1 1 "";
    Seek "seek" List 3 3 "";
    Seekdir "seekdir" List 2 2 "";
    Select "select" List 0 4 "";
    Setgrent "setgrent" None 0 0 "";
    Setpgrp "setpgrp" List 0 2 "";
    Setpriority "setpriority" List 3 3 "";
    Setpwent "setpwent" None 0 0 "";
    Shift "shift" Unary 0 1 "";
    Sin "sin" Topic 0 1 "";
    Sleep "sleep" Unary 0 1 "";
    Splice "splice" List 1 ANY "";
    Split "split" List 0 3 "";
    Sprintf "sprintf" List 1 ANY "";
    Sqrt "sqrt" Topic 0 1 "";
    Srand "srand" Unary 0 1 "";
    Stat "stat" Topic 0 1 "";
    Study "study" Topic 0 1 "";
    Substr "substr" List 2 4 "";
    Symlink "symlink" List 2 2 "";
    Sysopen "sysopen" List 3 4 "";
    Sysread "sysread" List 3 4 "";
    Sysseek "sysseek" List 3 3 "";
    System "system" List 0 ANY "";
    Syswrite "syswrite" List 2 4 "";
    Tell "tell" Unary 0 1 "";
    Telldir "telldir" Unary 1 1 "";
    Tie "tie" List 2 ANY "";
    Tied "tied" Unary 1 1 "";
    Time "time" None 0 0 "";
    Times "times" None 0 0 "";
    Truncate "truncate" List 2 2 "";
    Uc "uc" Topic 0 1 "";
    Ucfirst "ucfirst" Topic 0 1 "";
    Umask "umask" Unary 0 1 "";
    Undef "undef" Unary 0 1 "undef operator";
    Unlink "unlink" List 0 ANY "";
    Unpack "unpack" List 1 2 "";
    Untie "untie" Unary 1 1 "";
    Unshift "unshift" List 1 ANY "";
    Utime "utime" List 0 ANY "";
    Values "values" Unary 1 1 "";
    Vec "vec" List 3 3 "";
    Wait "wait" None 0 0 "";
    Waitpid "waitpid" List 2 2 "";
    Warn "warn" List 0 ANY "";
    Write "write" Unary 0 1 "";
    // the end of all files in `@ARGV`
    EofAll "eof()" None 0 0 "eof";
    // `system { $program } @args`
    ExecFile "exec PROGRAM" List 1 ANY "exec";
    SystemFile "system PROGRAM" List 1 ANY "system";
    // functions that this program doesn't have
    Accept "accept" List 2 2 "";
    Bind "bind" List 2 2 "";
    Chroot "chroot" Topic 0 1 "";
    Connect "connect" List 2 2 "";
    Dbmclose "dbmclose" Unary 1 1 "";
    Dbmopen "dbmopen" List 3 3 "";
    Fcntl "fcntl" List 3 3 "";
    Gethostbyaddr "gethostbyaddr" List 2 2 "";
    Gethostbyname "gethostbyname" Unary 1 1 "";
    Gethostent "gethostent" None 0 0 "";
    Getnetbyaddr "getnetbyaddr" List 2 2 "";
    Getnetbyname "getnetbyname" Unary 1 1 "";
    Getnetent "getnetent" None 0 0 "";
    Getpeername "getpeername" Unary 1 1 "";
    Getprotobyname "getprotobyname" Unary 1 1 "";
    Getprotobynumber "getprotobynumber" Unary 1 1 "";
    Getprotoent "getprotoent" None 0 0 "";
    Getservbyname "getservbyname" List 2 2 "";
    Getservbyport "getservbyport" List 2 2 "";
    Getservent "getservent" None 0 0 "";
    Getsockname "getsockname" Unary 1 1 "";
    Getsockopt "getsockopt" List 3 3 "";
    Ioctl "ioctl" List 3 3 "";
    Listen "listen" List 2 2 "";
    Msgctl "msgctl" List 3 3 "";
    Msgget "msgget" List 2 2 "";
    Msgrcv "msgrcv" List 5 5 "";
    Msgsnd "msgsnd" List 3 3 "";
    Recv "recv" List 4 4 "";
    Semctl "semctl" List 4 4 "";
    Semget "semget" List 3 3 "";
    Semop "semop" List 2 2 "";
    Send "send" List 3 4 "";
    Setsockopt "setsockopt" List 4 4 "";
    Shmctl "shmctl" List 3 3 "";
    Shmget "shmget" List 3 3 "";
    Shmread "shmread" List 4 4 "";
    Shmwrite "shmwrite" List 4 4 "";
    Shutdown "shutdown" List 2 2 "";
    Socket "socket" List 4 4 "";
    Socketpair "socketpair" List 5 5 "";
    Syscall "syscall" List 1 ANY "";
    // the command in backticks
    Backtick "readpipe" Topic 0 1 "quoted execution (``, qx)";
    // names of files are looked up in the script's search path
    DoFile "do FILE" Unary 1 1 "do \"file\"";
    // case folding in strings: \F
    Fc "fc" Topic 0 1 "";
    // `\x{...}` etc. can't be used for this, so it has no name in Perl
    Stringify "\"\"" Unary 1 1 "string";
}
