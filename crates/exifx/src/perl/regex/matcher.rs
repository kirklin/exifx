// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs a compiled expression.
//!
//! This is a backtracking matcher, because that is what defines which of several possible
//! matches is found and what the groups contain. What has to be done when something doesn't
//! match is kept on an explicit stack, so long texts can't overflow the stack of the thread.
//! Loops over single bytes take one entry on it, regardless of their number of iterations.
//!
//! What happens to the groups when the matcher goes back is the same as in Perl: a loop
//! restores all of them, alternatives only forget the ones that weren't set before, and
//! look-arounds do nothing.
//!
//! All positions are positions of bytes, for texts of characters as well: these are matched in their UTF-8 form.

use super::class;
use super::parser::{Assert, Fold, Verb, INFINITE};
use super::program::{chars_back, chars_on, Block, Curly, Folded, Inst, Loop, Next, Program, Scan};
use super::search::{is_word, From, Start};
use crate::perl::unicode::{breaks, cases};
use crate::perl::utf8::{char_start, decode_char, is_continuation};

/// The position of a group that isn't set.
pub(super) const UNSET: usize = usize::MAX;
/// No entry on the stack.
const NONE: u32 = u32::MAX;
/// The stack can't get larger than this (1 GB). A loop over anything but single characters or
/// strings of a fixed length needs an entry for each iteration, or a few of them.
const MAX_STACK: usize = 1 << 25;

/// The position of a group.
#[derive(Clone, Copy, Debug)]
pub(super) struct Span {
    pub start: usize,
    pub end: usize,
    /// Where it was opened. This is the start once it is closed.
    open: usize,
}

const NO_SPAN: Span = Span { start: UNSET, end: UNSET, open: UNSET };

/// The state of the groups that belongs to saved ones.
#[derive(Clone, Copy, Debug)]
struct Saved {
    /// Number of groups that were saved.
    count: u16,
    last: u16,
    last_closed: u16,
    max_open: u16,
}

/// Which attempt to run a loop again has failed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Again {
    /// One of the iterations that are required
    Required,
    /// A greedy loop: what follows can be tried now.
    Greedy,
    /// A lazy loop: what follows has failed before.
    Lazy,
}

/// Something to do if the match fails.
#[derive(Clone, Copy, Debug)]
enum Frame {
    /// Try the other alternatives.
    Alt { alt: u32, last: u16, last_closed: u16, rest: u64, pos: usize },
    /// Give back one iteration of a loop, down to the position `min`.
    Greedy { curly: u32, last: u16, last_closed: u16, min: usize, pos: usize },
    /// Try one more iteration of a loop, up to the position `limit`.
    Lazy { curly: u32, last: u16, last_closed: u16, limit: usize, pos: usize },
    /// An iteration of a loop over an expression with a fixed length fails.
    BlockBody { block: u32, last: u16, last_closed: u16, count: u32, barrier: u32, pos: usize },
    /// What follows such a loop fails.
    BlockNext { block: u32, last: u16, last_closed: u16, count: u32, pos: usize },
    /// A saved group. These are below the entry that restores them.
    Group { n: u16, span: Span },
    /// Restore groups.
    Restore(Saved),
    /// Restore groups and continue after an optional expression.
    SplitExit { split: u32, saved: Saved, pos: usize },
    /// Try an optional expression.
    SplitBody { split: u32, pos: usize },
    /// The state of a loop. This stays on the stack while the loop is running.
    Loop { info: u32, outer: u32, count: i32, floor: u16, last_pos: usize },
    LoopBody { again: Again, saved: Saved, last_pos: usize, pos: usize },
    LoopNext { lazy: bool, index: u32, last_pos: usize, pos: usize },
    /// The start of a look-around.
    Look { look: u32, barrier: u32, current: u32, len: u32, pos: usize },
    Atomic { barrier: u32, current: u32, next: u32 },
    /// A group was called.
    Call { group: u16, saved: Saved, next: u32, outer: u32, current: u32, pos: usize },
    /// A group that was called is finished.
    Return { saved: Saved, call: u32, current: u32 },
    /// A loop at some position has failed (a bit in `failed`).
    Failed(usize),
    Keep(usize),
    Verb(Verb, usize),
    /// Forget the last mark.
    Mark,
    Then(u32),
}

/// What to do after an attempt that failed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Control {
    /// Try the next position.
    Next,
    /// Try this position next.
    SkipTo(usize),
    /// Don't try any other position.
    Commit,
}

/// Memory for the matcher that is used again for the next match.
#[derive(Default)]
pub(super) struct Memory {
    stack: Vec<Frame>,
    spans: Vec<Span>,
}

/// What to match.
#[derive(Clone, Copy)]
pub(super) struct Input<'t> {
    pub text: &'t [u8],
    /// Where to start.
    pub start: usize,
    /// The position of `\G`.
    pub pos: usize,
    /// The match must not end before this position.
    pub till: usize,
}

pub(super) struct Matcher<'p, 't> {
    prog: &'p Program,
    text: &'t [u8],
    start: usize,
    /// The position of `\G`.
    pos: usize,
    till: usize,
    stack: Vec<Frame>,
    /// The groups. Number 0 isn't used.
    spans: Vec<Span>,
    /// The highest group that is set.
    pub last: u16,
    /// The group that was closed last.
    pub last_closed: u16,
    /// The highest group that was opened.
    max_open: u16,
    /// The innermost loop that is running.
    current: u32,
    /// The innermost look-around, atomic group or iteration that can't be repeated.
    barrier: u32,
    /// The innermost call of a group.
    call: u32,
    /// Start of the match as set by `\K`.
    keep: usize,
    marks: Vec<(u16, usize)>,
    /// Number of iterations of loops until `failed` is used.
    patience: usize,
    /// Positions where loops have failed, a bit for each loop and position.
    failed: Vec<u64>,
    control: Control,
    /// A group calls itself without end.
    pub endless: bool,
}

type Goto = Option<(usize, usize)>;

impl<'p, 't> Matcher<'p, 't> {
    pub fn new(prog: &'p Program, input: Input<'t>, memory: &mut Memory) -> Matcher<'p, 't> {
        let mut spans = std::mem::take(&mut memory.spans);
        spans.clear();
        spans.resize(prog.groups as usize + 1, NO_SPAN);
        Matcher {
            prog,
            text: input.text,
            start: input.start,
            pos: input.pos,
            till: input.till,
            stack: std::mem::take(&mut memory.stack),
            spans,
            last: 0,
            last_closed: 0,
            max_open: 0,
            current: NONE,
            barrier: NONE,
            call: NONE,
            keep: UNSET,
            marks: Vec::new(),
            patience: input.text.len().saturating_mul(4).saturating_add(1000),
            failed: Vec::new(),
            control: Control::Next,
            endless: false,
        }
    }

    /// Give back the memory.
    pub fn finish(mut self, memory: &mut Memory) {
        self.stack.clear();
        if self.stack.capacity() <= 1 << 14 {
            memory.stack = self.stack;
        }
        memory.spans = self.spans;
    }

    /// Find the first match. Returns its start and end.
    pub fn find(&mut self) -> Option<(usize, usize)> {
        let search = &self.prog.search;
        let len = self.text.len();
        if let Some(literal) = search.literal.as_ref().filter(|_| search.whole) {
            let start = self.start + literal.finder.find(self.text.get(self.start..)?)?;
            return Some((start, start + literal.finder.needle().len()));
        }
        let chars = self.prog.chars;
        let mut from = match search.from {
            From::Before(n) if chars => chars_back(self.text, self.start, n),
            From::BeforePos(n) if chars => {
                let from = chars_back(self.text, self.pos, n);
                (chars_on(self.text, from, n) == self.pos).then_some(from)?
            }
            From::Before(n) => self.start.saturating_sub(n),
            From::BeforePos(n) => self.pos.checked_sub(n)?,
            From::Text => 0,
        };
        // the next position of the string that every match contains
        let mut literal_at = None;
        let once = matches!(search.start, Start::Text | Start::Once);
        loop {
            let start = search.start.next(self.text, from)?;
            if len - start < search.min_len {
                return None;
            }
            // (it isn't worth to look for it if there is only one position to try, unless
            // the matcher would do that several times)
            if let Some(literal) = &search.literal {
                if (!once || literal.max == usize::MAX) && (len - start > 16 || search.verbs) {
                    let first = start + literal.min;
                    let found = match literal_at {
                        Some(n) if n >= first => n,
                        _ => first + literal.finder.find(self.text.get(first..)?)?,
                    };
                    literal_at = Some(found);
                    let earliest = found.saturating_sub(literal.max);
                    if earliest > start {
                        if once {
                            return None;
                        }
                        from = self.char_at_or_after(earliest);
                        continue;
                    }
                }
            }
            if let Some(end) = self.run(start) {
                let start = if self.keep == UNSET { start } else { self.keep };
                return Some((start, end));
            }
            match self.control {
                Control::Next => {}
                Control::Commit => return None,
                Control::SkipTo(pos) => {
                    self.control = Control::Next;
                    from = self.char_at_or_after(pos.max(start + 1));
                    continue;
                }
            }
            if once {
                return None;
            }
            from = start + 1;
            if let Some(run) = &search.run {
                from += run.count(&self.text[start..]);
            }
            from = self.char_at_or_after(from);
        }
    }

    /// The start of a character at a position or after it.
    #[inline]
    fn char_at_or_after(&self, mut pos: usize) -> usize {
        while self.prog.chars && self.text.get(pos).is_some_and(|b| is_continuation(*b)) {
            pos += 1;
        }
        pos
    }

    /// The position of a group, if it is set.
    pub fn span(&self, n: usize) -> Option<(usize, usize)> {
        let span = self.spans.get(n)?;
        (span.start != UNSET && span.end != UNSET).then_some((span.start, span.end))
    }

    // ---- groups ------------------------------------------------------------

    fn is_set(&self, n: u16) -> bool {
        self.last >= n && self.span(n as usize).is_some()
    }

    fn close(&mut self, n: u16, start: usize, end: usize) {
        let span = &mut self.spans[n as usize];
        span.start = start;
        span.end = end;
        self.last = self.last.max(n);
        self.last_closed = n;
    }

    /// Forget the groups that weren't set before.
    fn unwind(&mut self, last: u16, last_closed: u16) {
        for n in last..self.last {
            self.spans[n as usize + 1].end = UNSET;
        }
        self.last = last;
        self.last_closed = last_closed;
    }

    /// Save the groups after a given one.
    fn save(&mut self, floor: u16) -> Saved {
        for n in floor + 1..=self.max_open {
            self.stack.push(Frame::Group { n, span: self.spans[n as usize] });
        }
        Saved {
            count: self.max_open.saturating_sub(floor),
            last: self.last,
            last_closed: self.last_closed,
            max_open: self.max_open,
        }
    }

    /// Restore the groups that were saved before the entry at `index` of the stack.
    fn restore(&mut self, saved: Saved, index: usize) {
        self.last = saved.last;
        self.last_closed = saved.last_closed;
        self.max_open = saved.max_open;
        for frame in &self.stack[index - saved.count as usize..index] {
            if let Frame::Group { n, span } = *frame {
                self.spans[n as usize] = span;
            }
        }
        for n in saved.last as usize + 1..self.spans.len() {
            if n > saved.max_open as usize {
                self.spans[n].start = UNSET;
            }
            self.spans[n].end = UNSET;
        }
    }

    /// Restore saved groups, and remove them from the end of the stack.
    fn pop_saved(&mut self, saved: Saved) {
        let index = self.stack.len();
        self.restore(saved, index);
        self.stack.truncate(index - saved.count as usize);
    }

    // ---- the matcher -------------------------------------------------------

    /// Try to match at a position. Returns the end of the match.
    fn run(&mut self, start: usize) -> Option<usize> {
        if self.max_open > 0 {
            self.spans.fill(NO_SPAN);
            self.last = 0;
            self.last_closed = 0;
            self.max_open = 0;
        }
        self.stack.clear();
        self.current = NONE;
        self.barrier = NONE;
        self.call = NONE;
        self.keep = UNSET;
        let text = self.text;
        let prog = self.prog;
        let insts = &prog.insts[..];
        let mut pc = 0;
        let mut pos = start;
        loop {
            // instructions that don't match give None
            let next: Goto = match insts[pc] {
                Inst::Byte(b) => (text.get(pos) == Some(&b)).then_some((pc + 1, pos + 1)),
                Inst::Either(a, b) => {
                    text.get(pos).filter(|&&x| x == a || x == b).map(|_| (pc + 1, pos + 1))
                }
                Inst::Not(b) => text.get(pos).filter(|&&x| x != b).map(|_| (pc + 1, pos + 1)),
                Inst::Set(i) => {
                    text.get(pos).filter(|&&x| prog.sets[i as usize][x as usize]).map(|_| (pc + 1, pos + 1))
                }
                Inst::Skip(n) => (text.len() - pos >= n as usize).then(|| (pc + 1, pos + n as usize)),
                Inst::Lit(i) => {
                    let lit = &prog.lits[i as usize][..];
                    text[pos..].starts_with(lit).then(|| (pc + 1, pos + lit.len()))
                }
                Inst::LitFold(i) => {
                    let lit = &prog.folded[i as usize][..];
                    text.get(pos..pos + lit.len())
                        .filter(|s| s.iter().zip(lit).all(|(&x, &(a, b))| x == a || x == b))
                        .map(|_| (pc + 1, pos + lit.len()))
                }
                Inst::Chars(i) => prog.charsets[i as usize].len_at(text, pos).map(|n| (pc + 1, pos + n)),
                Inst::Folded(i) => folded(text, pos, &prog.texts[i as usize]).map(|pos| (pc + 1, pos)),
                Inst::Open(n) => {
                    self.spans[n as usize].open = pos;
                    self.max_open = self.max_open.max(n);
                    Some((pc + 1, pos))
                }
                Inst::Close(n) => {
                    let start = self.spans[n as usize].open;
                    self.close(n, start, pos);
                    Some((pc + 1, pos))
                }
                Inst::Jump(to) => Some((to as usize, pos)),
                Inst::Alt(i) => self.alt(i, pos),
                Inst::Curly(i) => self.curly(i, pos),
                Inst::Split(i) => self.split(i, pos),
                Inst::Assert(a) => self.assert(a, pos).then_some((pc + 1, pos)),
                Inst::Match => {
                    if pos >= self.till {
                        return Some(pos);
                    }
                    None
                }
                Inst::Fail => None,
                Inst::Keep => {
                    self.stack.push(Frame::Keep(self.keep));
                    self.keep = pos;
                    Some((pc + 1, pos))
                }
                Inst::LineBreak => line_break(&text[pos..]).map(|n| (pc + 1, pos + n)),
                Inst::Cluster if prog.chars => {
                    let rest = Chars { text, pos };
                    (pos < text.len()).then(|| (pc + 1, chars_on(text, pos, breaks::cluster_len(rest))))
                }
                Inst::Cluster => cluster(&text[pos..]).map(|n| (pc + 1, pos + n)),
                Inst::Save(floor) => {
                    let saved = self.save(floor);
                    self.stack.push(Frame::Restore(saved));
                    Some((pc + 1, pos))
                }
                Inst::Block(i) => self.block(i, pos),
                Inst::BlockEnd => self.block_end(pos),
                Inst::Loop(i) => {
                    let info = &prog.loops[i as usize];
                    let floor = info.floor.min(self.last);
                    let frame = Frame::Loop { info: i, outer: self.current, count: -1, floor, last_pos: UNSET };
                    self.current = self.stack.len() as u32;
                    self.stack.push(frame);
                    self.loop_again(pos)
                }
                Inst::LoopEnd => self.loop_again(pos),
                Inst::Look(i) => self.look(i, pc, pos),
                Inst::LookEnd => self.look_end(pos),
                Inst::Atomic(next) => {
                    let frame = Frame::Atomic { barrier: self.barrier, current: self.current, next };
                    self.barrier = self.stack.len() as u32;
                    self.stack.push(frame);
                    Some((pc + 1, pos))
                }
                Inst::AtomicEnd => self.atomic_end(pos),
                Inst::Ref(i) => {
                    let r = &prog.refs[i as usize];
                    self.reference(&r.groups, r.fold, pos).map(|pos| (pc + 1, pos))
                }
                Inst::CondGroups(i) => {
                    let cond = &prog.conds[i as usize];
                    let set = cond.groups.iter().any(|&n| self.is_set(n));
                    Some((if set { pc + 1 } else { cond.otherwise as usize }, pos))
                }
                Inst::CondRecursion(i) => {
                    let cond = &prog.conds[i as usize];
                    let inside = match (self.stack.get(self.call as usize), cond.recursion) {
                        (Some(Frame::Call { group, .. }), Some(n)) => *group == n,
                        (Some(_), None) => true,
                        _ => false,
                    };
                    Some((if inside { pc + 1 } else { cond.otherwise as usize }, pos))
                }
                Inst::Call(i) => self.call(i, pc, pos),
                Inst::Return => self.call_end(pos),
                Inst::Verb(verb) => {
                    if let Verb::Mark(n) | Verb::Prune(Some(n)) | Verb::Then(Some(n)) = verb {
                        self.marks.push((n, pos));
                        self.stack.push(Frame::Mark);
                    }
                    if !matches!(verb, Verb::Mark(_)) {
                        self.stack.push(Frame::Verb(verb, pos));
                    }
                    Some((pc + 1, pos))
                }
                Inst::Then(alt) => {
                    self.stack.push(Frame::Then(alt));
                    Some((pc + 1, pos))
                }
            };
            (pc, pos) = match next {
                Some(next) => next,
                None => self.backtrack()?,
            };
        }
    }

    /// Go back to where something else can be tried.
    fn backtrack(&mut self) -> Goto {
        loop {
            let index = self.stack.len().checked_sub(1)?;
            let next = match self.stack[index] {
                Frame::Alt { alt, last, last_closed, rest, pos } => {
                    let alt = &self.prog.alts[alt as usize];
                    if !alt.strings {
                        self.unwind(last, last_closed);
                    }
                    if rest & rest.wrapping_sub(1) == 0 && !(alt.keep && rest != 0) {
                        self.stack.pop();
                    } else if let Frame::Alt { rest, .. } = &mut self.stack[index] {
                        *rest &= rest.wrapping_sub(1);
                    }
                    (rest != 0).then(|| (alt.targets[rest.trailing_zeros() as usize] as usize, pos))
                }
                Frame::Greedy { curly, last, last_closed, min, pos } => {
                    self.stack.pop();
                    let c = &self.prog.curlies[curly as usize];
                    if c.unwind {
                        self.unwind(last, last_closed);
                    }
                    if pos > min { self.greedy(curly, c, min, c.back(self.text, pos)) } else { None }
                }
                Frame::Lazy { curly, last, last_closed, limit, pos } => {
                    self.stack.pop();
                    let c = &self.prog.curlies[curly as usize];
                    if c.unwind {
                        self.unwind(last, last_closed);
                    }
                    match one_more(c, self.text, pos, limit) {
                        Some(pos) => self.lazy(curly, c, UNSET, pos, limit),
                        None => None,
                    }
                }
                Frame::Group { .. } => {
                    self.stack.pop();
                    None
                }
                Frame::Restore(saved) => {
                    self.stack.pop();
                    self.pop_saved(saved);
                    None
                }
                Frame::SplitExit { split, saved, pos } => {
                    self.stack.pop();
                    self.pop_saved(saved);
                    let split = &self.prog.splits[split as usize];
                    split.next.allows(self.text, pos).then_some((split.exit as usize, pos))
                }
                Frame::SplitBody { split, pos } => {
                    self.stack.pop();
                    let split = &self.prog.splits[split as usize];
                    if let Some(floor) = split.save {
                        let saved = self.save(floor);
                        self.stack.push(Frame::Restore(saved));
                    }
                    Some((split.body as usize, pos))
                }
                Frame::Loop { outer, .. } => {
                    self.stack.pop();
                    self.current = outer;
                    None
                }
                Frame::LoopBody { again, saved, last_pos, pos } => {
                    self.stack.pop();
                    self.pop_saved(saved);
                    if again == Again::Greedy {
                        self.loop_next(last_pos, pos)
                    } else {
                        self.undo_iteration(last_pos);
                        None
                    }
                }
                Frame::LoopNext { lazy, index, last_pos, pos } => {
                    self.stack.pop();
                    self.current = index;
                    if lazy {
                        self.loop_more(last_pos, pos)
                    } else {
                        self.undo_iteration(last_pos);
                        None
                    }
                }
                Frame::BlockBody { block, last, last_closed, count, barrier, pos } => {
                    self.stack.pop();
                    self.barrier = barrier;
                    let b = &self.prog.blocks[block as usize];
                    if b.lazy || count < b.min { None } else { self.block_next(block, count, pos, last, last_closed) }
                }
                Frame::BlockNext { block, last, last_closed, count, pos } => {
                    self.stack.pop();
                    self.unwind(last, last_closed);
                    self.block_failed(block, count, pos, last, last_closed)
                }
                Frame::Look { look, barrier, current, len, pos } => {
                    let info = &self.prog.looks[look as usize];
                    // try a look-behind that starts later
                    let shorter = info.behind.filter(|(min, _)| len as usize > *min).map(|_| len - 1);
                    if let (Some(shorter), Frame::Look { len, .. }) = (shorter, &mut self.stack[index]) {
                        *len = shorter;
                        let start = match self.prog.chars {
                            true => chars_back(self.text, pos, shorter as usize),
                            false => pos - shorter as usize,
                        };
                        Some((info.body as usize, start))
                    } else {
                        self.stack.pop();
                        self.barrier = barrier;
                        self.current = current;
                        self.look_failed(look, pos)
                    }
                }
                Frame::Atomic { barrier, current, .. } => {
                    self.stack.pop();
                    self.barrier = barrier;
                    self.current = current;
                    None
                }
                Frame::Call { saved, outer, current, .. } => {
                    self.stack.pop();
                    self.pop_saved(saved);
                    self.call = outer;
                    self.current = current;
                    None
                }
                Frame::Return { saved, call, current } => {
                    self.stack.pop();
                    self.pop_saved(saved);
                    self.call = call;
                    self.current = current;
                    None
                }
                Frame::Failed(bit) => {
                    self.stack.pop();
                    self.failed[bit / 64] |= 1 << (bit % 64);
                    None
                }
                Frame::Keep(keep) => {
                    self.stack.pop();
                    self.keep = keep;
                    None
                }
                Frame::Mark => {
                    self.stack.pop();
                    self.marks.pop();
                    None
                }
                Frame::Verb(verb, pos) => {
                    self.stack.pop();
                    if self.cut(verb, pos) {
                        self.stack.clear();
                        return None;
                    }
                    None
                }
                Frame::Then(alt) => {
                    self.stack.pop();
                    // forget everything up to the alternatives this belongs to
                    while let Some(frame) = self.stack.last() {
                        if matches!(frame, Frame::Alt { alt: i, .. } if *i == alt) {
                            break;
                        }
                        self.undo();
                    }
                    None
                }
            };
            if next.is_some() {
                return next;
            }
        }
    }

    /// Remove the last entry of the stack, restoring the state from before it.
    fn undo(&mut self) {
        match self.stack.pop() {
            Some(Frame::Alt { last, last_closed, .. } | Frame::BlockNext { last, last_closed, .. }) => {
                self.unwind(last, last_closed);
            }
            Some(Frame::Restore(saved) | Frame::SplitExit { saved, .. }) => self.pop_saved(saved),
            Some(Frame::Loop { outer, .. }) => self.current = outer,
            Some(Frame::LoopBody { saved, last_pos, .. }) => {
                self.pop_saved(saved);
                self.undo_iteration(last_pos);
            }
            Some(Frame::LoopNext { index, last_pos, .. }) => {
                self.current = index;
                self.undo_iteration(last_pos);
            }
            Some(Frame::BlockBody { barrier, .. }) => self.barrier = barrier,
            Some(Frame::Look { barrier, current, .. } | Frame::Atomic { barrier, current, .. }) => {
                self.barrier = barrier;
                self.current = current;
            }
            Some(Frame::Call { saved, outer, current, .. }) => {
                self.pop_saved(saved);
                self.call = outer;
                self.current = current;
            }
            Some(Frame::Return { saved, call, current }) => {
                self.pop_saved(saved);
                self.call = call;
                self.current = current;
            }
            Some(Frame::Keep(keep)) => self.keep = keep,
            Some(Frame::Mark) => {
                self.marks.pop();
            }
            _ => {}
        }
    }

    /// The matcher goes back over a verb. Returns true if this attempt has failed.
    fn cut(&mut self, verb: Verb, pos: usize) -> bool {
        self.control = match verb {
            Verb::Commit => Control::Commit,
            Verb::Skip(None) => Control::SkipTo(pos),
            Verb::Skip(Some(name)) => match self.marks.iter().rev().find(|m| m.0 == name) {
                Some(&(_, pos)) => Control::SkipTo(pos),
                // (without the mark it has no effect)
                None => return false,
            },
            _ => Control::Next,
        };
        true
    }

    fn assert(&self, a: Assert, pos: usize) -> bool {
        let text = self.text;
        match a {
            Assert::Start => pos == 0,
            Assert::LineStart => pos == 0 || (text[pos - 1] == b'\n' && pos < text.len()),
            Assert::End => pos == text.len() || text[pos..] == *b"\n",
            Assert::LineEnd => pos == text.len() || text[pos] == b'\n',
            Assert::VeryEnd => pos == text.len(),
            Assert::Pos => pos == self.pos,
            Assert::Word(unicode) | Assert::NotWord(unicode) => {
                let boundary = is_word(text, pos.checked_sub(1), unicode) != is_word(text, Some(pos), unicode);
                boundary == matches!(a, Assert::Word(_))
            }
            Assert::CharWord(negated) => {
                let is_word = |pos: usize| class::WORD_CHARS.len_at(text, pos).is_some();
                let before = pos > 0 && is_word(char_start(text, pos - 1));
                (before != is_word(pos)) != negated
            }
            Assert::Break(kind, negated) => breaks::is_break(kind, text, pos) != negated,
        }
    }

    /// Compare the text with the first of these groups that is set. Returns the position after it.
    fn reference(&self, groups: &[u16], fold: Fold, pos: usize) -> Option<usize> {
        let n = *groups.iter().find(|&&n| self.is_set(n))?;
        let (start, end) = self.span(n as usize)?;
        let group = self.text.get(start..end)?;
        if fold != Fold::None && self.prog.chars {
            let strict = fold == Fold::Ascii;
            let chars = Chars { text: group, pos: 0 }.flat_map(|c| class::fold(c, strict)).collect();
            return folded(self.text, pos, &Folded { chars, strict });
        }
        let here = self.text.get(pos..pos + group.len())?;
        let same = match fold {
            Fold::None => here == group,
            Fold::Ascii => here.eq_ignore_ascii_case(group),
            Fold::Unicode => here.iter().zip(group).all(|(a, b)| a == b || *a == class::other_case(*b, true)),
        };
        same.then_some(pos + group.len())
    }

    fn alt(&mut self, index: u32, pos: usize) -> Goto {
        let alt = &self.prog.alts[index as usize];
        let all = match self.text.get(pos) {
            Some(&b) => alt.table[b as usize],
            None => alt.end,
        };
        if all == 0 {
            return None;
        }
        let rest = all & (all - 1);
        if rest != 0 || alt.keep {
            self.stack.push(Frame::Alt { alt: index, last: self.last, last_closed: self.last_closed, rest, pos });
        }
        Some((alt.targets[all.trailing_zeros() as usize] as usize, pos))
    }

    /// Can a loop be continued at this position? It can't if it has failed there before.
    ///
    /// Loops in loops like `(a+)+b` can take a time that is exponential in the length of
    /// the text. This only looks at what has failed if there are suspiciously many
    /// iterations, because most of the time it would be a waste (Perl does the same).
    fn can_continue(&mut self, memo: Option<u32>, pos: usize) -> bool {
        if self.stack.len() > MAX_STACK {
            self.give_up();
            return false;
        }
        let Some(memo) = memo else { return true };
        if self.patience > 0 {
            self.patience -= 1;
            return true;
        }
        let len = self.text.len() + 1;
        if self.failed.is_empty() {
            self.failed = vec![0; (len * self.prog.memos as usize).div_ceil(64)];
        }
        let bit = memo as usize * len + pos;
        if self.failed[bit / 64] >> (bit % 64) & 1 != 0 {
            return false;
        }
        self.stack.push(Frame::Failed(bit));
        true
    }

    /// End the search without a match.
    fn give_up(&mut self) {
        self.control = Control::Commit;
        self.stack.clear();
    }

    fn split(&mut self, index: u32, pos: usize) -> Goto {
        let split = &self.prog.splits[index as usize];
        if !self.can_continue(split.memo, pos) {
            return None;
        }
        let body = split.first.allows(self.text, pos);
        let exit = split.next.allows(self.text, pos);
        if split.lazy && exit {
            if body {
                self.stack.push(Frame::SplitBody { split: index, pos });
            }
            return Some((split.exit as usize, pos));
        }
        if !body {
            return exit.then_some((split.exit as usize, pos));
        }
        if let Some(floor) = split.save {
            let saved = self.save(floor);
            // (what follows a lazy loop has failed already)
            self.stack.push(if split.lazy {
                Frame::Restore(saved)
            } else {
                Frame::SplitExit { split: index, saved, pos }
            });
        } else if exit {
            let saved = Saved { count: 0, last: self.last, last_closed: self.last_closed, max_open: self.max_open };
            self.stack.push(Frame::SplitExit { split: index, saved, pos });
        }
        Some((split.body as usize, pos))
    }

    // ---- loops over strings of a fixed length ------------------------------

    fn curly(&mut self, index: u32, pos: usize) -> Goto {
        let c = &self.prog.curlies[index as usize];
        if c.step == 0 {
            return self.char_curly(index, c, pos);
        }
        let rest = &self.text[pos..];
        let most = if c.max == usize::MAX { rest.len() } else { rest.len().min(c.max.saturating_mul(c.step)) };
        if c.lazy {
            // first what is required
            let mut start = pos;
            for _ in 0..c.min {
                start = one_more(c, self.text, start, pos + most)?;
            }
            return self.lazy(index, c, pos, start, pos + most);
        }
        let (count, end) = match &c.scan {
            Scan::Sequence(sets) => {
                let same = |part: &&[u8]| part.iter().zip(sets).all(|(&b, set)| set.matches(b));
                let count = rest[..most].chunks_exact(c.step).take_while(same).count();
                (count, pos + count * c.step)
            }
            Scan::LineBreak => {
                let (mut count, mut end) = (0, pos);
                while let Some(n) = line_break(&self.text[end..]).filter(|_| count < c.max) {
                    end += n;
                    count += 1;
                }
                (count, end)
            }
            scan => {
                let count = scan.count(&rest[..most]);
                (count, pos + count)
            }
        };
        if count < c.min {
            return None;
        }
        if c.possessive {
            return c.next.allows(self.text, end).then_some((c.exit as usize, end));
        }
        self.greedy(index, c, end - (count - c.min) * c.step, end)
    }

    /// A loop over characters that can have more than one byte.
    fn char_curly(&mut self, index: u32, c: &Curly, pos: usize) -> Goto {
        let text = self.text;
        let limit = if c.max == usize::MAX { text.len() } else { chars_on(text, pos, c.max) };
        if c.lazy {
            let mut start = pos;
            for _ in 0..c.min {
                start = one_more(c, text, start, limit)?;
            }
            return self.lazy(index, c, pos, start, limit);
        }
        let end = pos + c.scan.count(&text[pos..limit]);
        let min = chars_on(&text[..end], pos, c.min);
        // (are there enough of them?)
        if c.min > 0 && min == end {
            let missing = (0..c.min).try_fold(pos, |at, _| (at < end).then(|| at + c.len_at(text, at))).is_none();
            if missing {
                return None;
            }
        }
        if c.possessive {
            return c.next.allows(text, end).then_some((c.exit as usize, end));
        }
        self.greedy(index, c, min, end)
    }

    /// Continue after a greedy loop that ends at `end`, or earlier but not before `min`.
    fn greedy(&mut self, index: u32, c: &Curly, min: usize, end: usize) -> Goto {
        let text = self.text;
        // the last position where the rest can match
        let pos = match &c.next {
            Next::Any => end,
            Next::Byte(b) if c.step <= 1 => min + memchr::memrchr(*b, &text[min..text.len().min(end + 1)])?,
            next => {
                let mut pos = end;
                while !next.allows(text, pos) {
                    if pos == min {
                        return None;
                    }
                    pos = c.back(text, pos);
                }
                pos
            }
        };
        if pos > min || c.unwind {
            let (last, last_closed) = (self.last, self.last_closed);
            self.stack.push(Frame::Greedy { curly: index, last, last_closed, min, pos });
            if c.group != 0 {
                let start = (c.min > 0 || pos > min).then(|| c.back(text, pos));
                self.set_iteration(c.group, start, pos);
            }
        }
        Some((c.exit as usize, pos))
    }

    /// Continue after a lazy loop at `pos` or later. `start` is the start of the loop if it
    /// hasn't matched anything yet.
    fn lazy(&mut self, index: u32, c: &Curly, start: usize, pos: usize, limit: usize) -> Goto {
        let pos = next_allowed(c, self.text, pos, limit)?;
        if pos < limit || c.unwind {
            let (last, last_closed) = (self.last, self.last_closed);
            self.stack.push(Frame::Lazy { curly: index, last, last_closed, limit, pos });
            if c.group != 0 {
                self.set_iteration(c.group, (pos != start).then(|| c.back(self.text, pos)), pos);
            }
        }
        Some((c.exit as usize, pos))
    }

    /// Set the group in a loop to the last iteration, which has this start if there was one.
    fn set_iteration(&mut self, group: u16, start: Option<usize>, end: usize) {
        self.max_open = self.max_open.max(group);
        match start {
            Some(start) => self.close(group, start, end),
            None => self.spans[group as usize].end = UNSET,
        }
    }

    /// The start of an iteration that ends at a position.
    fn block_start(&self, b: &Block, end: usize) -> usize {
        if self.prog.chars { chars_back(self.text, end, b.len) } else { end - b.len }
    }

    fn block(&mut self, index: u32, pos: usize) -> Goto {
        let b = &self.prog.blocks[index as usize];
        let (last, last_closed) = (self.last, self.last_closed);
        if b.group != 0 {
            self.max_open = self.max_open.max(b.group);
        }
        if if b.lazy { b.min } else { b.max } == 0 {
            return match self.block_next(index, 0, pos, last, last_closed) {
                None => self.block_failed(index, 0, pos, last, last_closed),
                next => next,
            };
        }
        self.block_body(index, 0, pos, last, last_closed)
    }

    /// Run an iteration.
    fn block_body(&mut self, index: u32, count: u32, pos: usize, last: u16, last_closed: u16) -> Goto {
        let frame = Frame::BlockBody { block: index, last, last_closed, count, barrier: self.barrier, pos };
        self.barrier = self.stack.len() as u32;
        self.stack.push(frame);
        Some((self.prog.blocks[index as usize].body as usize, pos))
    }

    fn block_end(&mut self, pos: usize) -> Goto {
        let index = self.barrier as usize;
        let Some(&Frame::BlockBody { block, last, last_closed, count, barrier, .. }) = self.stack.get(index) else {
            return None;
        };
        self.stack.truncate(index);
        self.barrier = barrier;
        let b = &self.prog.blocks[block as usize];
        let count = count + 1;
        let max = if b.lazy { b.min } else { b.max };
        if max == INFINITE || count < max {
            return self.block_body(block, count, pos, last, last_closed);
        }
        match self.block_next(block, count, pos, last, last_closed) {
            None => self.block_failed(block, count, pos, last, last_closed),
            next => next,
        }
    }

    /// Continue after the loop, giving back iterations as necessary.
    fn block_next(&mut self, index: u32, count: u32, pos: usize, last: u16, last_closed: u16) -> Goto {
        let b = &self.prog.blocks[index as usize];
        if !b.next.allows(self.text, pos) {
            return if b.lazy { None } else { self.block_failed(index, count, pos, last, last_closed) };
        }
        if b.group != 0 {
            self.set_iteration(b.group, (count > 0).then(|| self.block_start(b, pos)), pos);
        }
        self.stack.push(Frame::BlockNext { block: index, last, last_closed, count, pos });
        Some((b.exit as usize, pos))
    }

    /// What follows the loop doesn't match: try one iteration more or less.
    fn block_failed(&mut self, index: u32, count: u32, pos: usize, last: u16, last_closed: u16) -> Goto {
        let b = &self.prog.blocks[index as usize];
        if b.lazy {
            if count == b.max {
                return None;
            }
            return self.block_body(index, count, pos, last, last_closed);
        }
        let (mut count, mut pos) = (count, pos);
        while count > b.min {
            count -= 1;
            pos = self.block_start(b, pos);
            if b.next.allows(self.text, pos) {
                return self.block_next(index, count, pos, last, last_closed);
            }
        }
        None
    }

    // ---- other loops -------------------------------------------------------

    fn loop_info(&mut self) -> Option<(&'p Loop, &mut Frame)> {
        let frame = self.stack.get_mut(self.current as usize)?;
        let Frame::Loop { info, .. } = frame else { return None };
        Some((&self.prog.loops[*info as usize], frame))
    }

    /// At the start of a loop and after each iteration.
    fn loop_again(&mut self, pos: usize) -> Goto {
        let text = self.text;
        let (info, Frame::Loop { count, last_pos, .. }) = self.loop_info()? else { return None };
        *count = count.saturating_add(1);
        let (count, last_pos) = (*count as u32, *last_pos);
        let body = info.first.allows(text, pos);
        if count < info.min {
            if !body {
                self.undo_iteration(last_pos);
                return None;
            }
            return self.loop_body(Again::Required, last_pos, pos);
        }
        if !self.can_continue(info.memo, pos) {
            self.undo_iteration(last_pos);
            return None;
        }
        // after an empty iteration, another one would be empty too
        if pos == last_pos {
            return self.loop_next(last_pos, pos);
        }
        if info.lazy {
            if info.next.allows(text, pos) {
                return self.loop_exit(true, last_pos, pos);
            }
            return self.loop_more(last_pos, pos);
        }
        if body && (count < info.max || info.max == INFINITE) {
            return self.loop_body(Again::Greedy, last_pos, pos);
        }
        self.loop_next(last_pos, pos)
    }

    fn loop_body(&mut self, again: Again, last_pos: usize, pos: usize) -> Goto {
        let (info, Frame::Loop { last_pos: old, floor, .. }) = self.loop_info()? else { return None };
        *old = pos;
        let floor = *floor;
        let saved = self.save(floor);
        self.stack.push(Frame::LoopBody { again, saved, last_pos, pos });
        Some((info.body as usize, pos))
    }

    /// Continue after the loop, or go back if that can't match.
    fn loop_next(&mut self, last_pos: usize, pos: usize) -> Goto {
        let (info, _) = self.loop_info()?;
        if info.next.allows(self.text, pos) {
            return self.loop_exit(false, last_pos, pos);
        }
        self.undo_iteration(last_pos);
        None
    }

    fn loop_exit(&mut self, lazy: bool, last_pos: usize, pos: usize) -> Goto {
        let index = self.current;
        let (info, Frame::Loop { outer, .. }) = self.loop_info()? else { return None };
        self.current = *outer;
        self.stack.push(Frame::LoopNext { lazy, index, last_pos, pos });
        Some((info.exit as usize, pos))
    }

    /// Run another iteration of a lazy loop.
    fn loop_more(&mut self, last_pos: usize, pos: usize) -> Goto {
        let text = self.text;
        let (info, Frame::Loop { count, .. }) = self.loop_info()? else { return None };
        if (*count as u32 >= info.max && info.max != INFINITE) || !info.first.allows(text, pos) {
            self.undo_iteration(last_pos);
            return None;
        }
        self.loop_body(Again::Lazy, last_pos, pos)
    }

    /// Restore the state of the loop from before the last iteration.
    fn undo_iteration(&mut self, last: usize) {
        if let Some((_, Frame::Loop { count, last_pos, .. })) = self.loop_info() {
            *count = count.saturating_sub(1);
            *last_pos = last;
        }
    }

    // ---- look-around, atomic groups and calls ------------------------------

    fn look(&mut self, index: u32, pc: usize, pos: usize) -> Goto {
        let info = &self.prog.looks[index as usize];
        let (mut len, mut start) = (0, pos);
        if let Some((min, max)) = info.behind {
            if self.prog.chars {
                while len < max && start > 0 {
                    start = char_start(self.text, start - 1);
                    len += 1;
                }
            } else {
                len = max.min(pos);
                start = pos - len;
            }
            if len < min {
                return self.look_failed(index, pos);
            }
        }
        let frame =
            Frame::Look { look: index, barrier: self.barrier, current: self.current, len: len as u32, pos };
        self.barrier = self.stack.len() as u32;
        self.stack.push(frame);
        Some((pc + 1, start))
    }

    /// The expression in a look-around matches.
    fn look_end(&mut self, end: usize) -> Goto {
        let index = self.barrier as usize;
        let Some(&Frame::Look { look, barrier, current, pos, .. }) = self.stack.get(index) else { return None };
        let info = &self.prog.looks[look as usize];
        if info.behind.is_some() && end != pos {
            return None;
        }
        self.stack.truncate(index);
        self.barrier = barrier;
        self.current = current;
        match (info.negative, info.otherwise) {
            (false, _) => Some((info.next as usize, pos)),
            (true, Some(otherwise)) => Some((otherwise as usize, pos)),
            (true, None) => None,
        }
    }

    /// The expression in a look-around doesn't match.
    fn look_failed(&mut self, look: u32, pos: usize) -> Goto {
        let info = &self.prog.looks[look as usize];
        match (info.negative, info.otherwise) {
            (true, _) => Some((info.next as usize, pos)),
            (false, Some(otherwise)) => Some((otherwise as usize, pos)),
            (false, None) => None,
        }
    }

    fn atomic_end(&mut self, pos: usize) -> Goto {
        let index = self.barrier as usize;
        let Some(&Frame::Atomic { barrier, current, next }) = self.stack.get(index) else { return None };
        self.stack.truncate(index);
        self.barrier = barrier;
        self.current = current;
        Some((next as usize, pos))
    }

    /// Call a group as a subroutine.
    fn call(&mut self, index: u32, pc: usize, pos: usize) -> Goto {
        let (group, entry) = self.prog.calls[index as usize];
        // has it been called at this position already?
        let mut outer = self.call;
        while let Some(&Frame::Call { group: g, pos: p, outer: next, .. }) = self.stack.get(outer as usize) {
            if p != pos {
                break;
            }
            if g == group {
                self.endless = true;
                self.give_up();
                return None;
            }
            outer = next;
        }
        if self.stack.len() > MAX_STACK {
            self.give_up();
            return None;
        }
        let saved = self.save(0);
        let frame =
            Frame::Call { group, saved, next: pc as u32 + 1, outer: self.call, current: self.current, pos };
        self.call = self.stack.len() as u32;
        self.current = NONE;
        self.stack.push(frame);
        Some((entry as usize, pos))
    }

    /// Return from a call. The groups are those from before it again.
    fn call_end(&mut self, pos: usize) -> Goto {
        let index = self.call as usize;
        let Some(&Frame::Call { saved, next, outer, current, .. }) = self.stack.get(index) else { return None };
        let inner = self.save(0);
        self.stack.push(Frame::Return { saved: inner, call: self.call, current: self.current });
        self.restore(saved, index);
        self.call = outer;
        self.current = current;
        Some((next as usize, pos))
    }
}

/// Match one more iteration of a loop at a position. Returns the position after it.
#[inline]
fn one_more(c: &Curly, text: &[u8], pos: usize, limit: usize) -> Option<usize> {
    match &c.scan {
        Scan::Sequence(sets) => {
            let part = text.get(pos..pos + c.step).filter(|_| pos + c.step <= limit)?;
            part.iter().zip(sets).all(|(&b, set)| set.matches(b)).then_some(pos + c.step)
        }
        Scan::LineBreak => line_break(&text[pos..]).map(|n| pos + n),
        Scan::Chars(set) if pos < limit => set.len_at(text, pos).map(|n| pos + n),
        scan if c.step == 0 => (pos < limit && scan.matches(text[pos])).then(|| pos + c.len_at(text, pos)),
        scan => (pos < limit && scan.matches(text[pos])).then_some(pos + 1),
    }
}

/// The next position at or after `pos` where a lazy loop can end.
fn next_allowed(c: &Curly, text: &[u8], mut pos: usize, limit: usize) -> Option<usize> {
    if c.at_last && pos < text.len() && pos + c.len_at(text, pos) == text.len() {
        return Some(pos);
    }
    let rest = &text[pos..];
    let found = match (&c.scan, &c.next) {
        (_, Next::Any) => return Some(pos),
        (Scan::Any, Next::Byte(b)) => match &c.until {
            Some(finder) => finder.find(rest)?,
            None => memchr::memchr(*b, rest)?,
        },
        (Scan::Not1(stop), Next::Byte(b)) => match &c.until {
            Some(finder) => find_before(finder, *stop, rest)?,
            None => memchr::memchr2(*b, *stop, rest).filter(|&n| rest[n] == *b)?,
        },
        _ => {
            while !c.next.allows(text, pos) {
                pos = one_more(c, text, pos, limit)?;
            }
            return Some(pos);
        }
    };
    (pos + found <= limit).then_some(pos + found)
}

/// Find a string that starts before a byte, or at it.
fn find_before(finder: &memchr::memmem::Finder<'_>, stop: u8, text: &[u8]) -> Option<usize> {
    // (one of them can be very far away)
    let mut size = 256;
    loop {
        let part = &text[..text.len().min(size)];
        if let Some(n) = finder.find(part) {
            return memchr::memchr(stop, &part[..n]).is_none().then_some(n);
        }
        let end = memchr::memchr(stop, part).map_or(usize::MAX, |n| n + finder.needle().len());
        if end <= part.len() || part.len() == text.len() {
            return None;
        }
        size *= 4;
    }
}

/// The characters of a text in UTF-8 from a position on. (Characters above 0x10ffff are the same as each other here.)
struct Chars<'t> {
    text: &'t [u8],
    pos: usize,
}

impl Iterator for Chars<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        let rest = self.text.get(self.pos..).filter(|t| !t.is_empty())?;
        let (c, len) = decode_char(rest);
        self.pos += len;
        Some(c.map_or(0xfffd, |c| u32::try_from(c).unwrap_or(u32::MAX)))
    }
}

/// Compare a text at a position without regard to the case. Returns the position after it. A character that stands for
/// several letters must be a part of it as a whole.
fn folded(text: &[u8], pos: usize, want: &Folded) -> Option<usize> {
    let mut chars = Chars { text, pos };
    let mut rest = &want.chars[..];
    while let Some(first) = rest.first() {
        let c = chars.next()?;
        let special = want.strict && c >= 0x80;
        rest = match cases::map(c, cases::Case::Fold) {
            cases::Changed::One(f) if !special => (f == *first).then(|| &rest[1..])?,
            _ => rest.strip_prefix(&class::fold(c, want.strict)[..])?,
        };
    }
    Some(chars.pos.min(text.len()))
}

/// Length of a line break (`\R`) at the start of the text.
fn line_break(text: &[u8]) -> Option<usize> {
    match text {
        [b'\r', b'\n', ..] => Some(2),
        [b, ..] if class::VERTICAL.contains(*b) => Some(1),
        _ => None,
    }
}

/// Length of what is seen as one character (`\X`) at the start of the text.
fn cluster(text: &[u8]) -> Option<usize> {
    match text {
        [b'\r', b'\n', ..] => Some(2),
        [_, ..] => Some(1),
        [] => None,
    }
}
