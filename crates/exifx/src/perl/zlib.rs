// SPDX-License-Identifier: GPL-3.0-or-later
//! `Compress::Zlib`: deflate compression and decompression.
//!
//! [`deflate`] gives exactly the bytes that zlib gives with its default settings, so
//! that written files are the same as those of ExifTool. It follows the algorithm of
//! zlib 1.2.12 by Jean-loup Gailly and Mark Adler (`deflate_slow` and `trees.c`), and the
//! names of the constants are those of zlib.

/// What surrounds the compressed data.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wrap {
    /// zlib header and checksum (`inflateInit()`)
    Zlib,
    /// Nothing (`-WindowBits => -MAX_WBITS`)
    Raw,
    /// gzip header and checksum
    Gzip,
}

/// Result of [`Inflate::inflate`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// `Z_OK`: more input is needed.
    Ok,
    /// `Z_STREAM_END`: this is the end of the compressed data.
    StreamEnd,
    /// `Z_DATA_ERROR`: the data is damaged.
    DataError,
}

/// `adler32`
pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &c in chunk {
            a += u32::from(c);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// `crc32`, continuing from the checksum of the data before (0 at the start).
pub fn crc32(data: &[u8], crc: u32) -> u32 {
    static TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    !data.iter().fold(!crc, |c, &b| TABLE[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8))
}

// ---- codes ---------------------------------------------------------------------

const MAX_BITS: usize = 15;
const L_CODES: usize = 286;
const D_CODES: usize = 30;
const BL_CODES: usize = 19;
const HEAP_SIZE: usize = 2 * L_CODES + 1;
const END_BLOCK: usize = 256;

const EXTRA_LENGTH: [u8; 29] =
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const EXTRA_DIST: [u8; 30] =
    [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const BASE_LENGTH: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
];
const BASE_DIST: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
    8193, 12289, 16385, 24577,
];
/// Order in which the lengths of the bit length codes are stored.
const BL_ORDER: [usize; BL_CODES] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// Length code (0-28) for a match length.
fn length_code(len: usize) -> usize {
    BASE_LENGTH.partition_point(|&b| usize::from(b) <= len) - 1
}

/// Distance code for a distance.
fn dist_code(dist: usize) -> usize {
    BASE_DIST.partition_point(|&b| usize::from(b) <= dist) - 1
}

/// Lengths of the fixed literal and length codes.
fn fixed_lengths() -> [u8; 288] {
    let mut l = [8; 288];
    l[144..256].fill(9);
    l[256..280].fill(7);
    l
}

// ---- compression ----------------------------------------------------------------

const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
const MIN_LOOKAHEAD: usize = MAX_MATCH + MIN_MATCH + 1;
const W_SIZE: usize = 1 << 15;
const W_MASK: usize = W_SIZE - 1;
const MAX_DIST: usize = W_SIZE - MIN_LOOKAHEAD;
/// Matches of length 3 are discarded if their distance exceeds this.
const TOO_FAR: usize = 4096;
/// `Compress::Zlib` uses a memLevel of 9.
const HASH_BITS: usize = 16;
const HASH_MASK: usize = (1 << HASH_BITS) - 1;
const HASH_SHIFT: usize = HASH_BITS.div_ceil(MIN_MATCH);
const LIT_BUFSIZE: usize = 1 << 15;
// settings for level 6
const GOOD_MATCH: usize = 8;
const MAX_LAZY: usize = 16;
const NICE_MATCH: usize = 128;
const MAX_CHAIN: usize = 128;

/// One entry of a Huffman tree.
#[derive(Clone, Copy, Default)]
struct Node {
    /// Frequency, later the code
    fc: u16,
    /// Parent, later the number of bits
    dl: u16,
}

/// A Huffman tree being built.
struct Tree {
    nodes: Vec<Node>,
    /// Number of bits of the static code, if there is one
    fixed: Option<Vec<u8>>,
    extra: &'static [u8],
    extra_base: usize,
    elems: usize,
    max_length: usize,
    /// Largest code with a frequency other than 0
    max_code: usize,
}

/// Bits, least significant first.
#[derive(Default)]
struct BitWriter {
    out: Vec<u8>,
    buf: u64,
    n: u32,
}

impl BitWriter {
    fn send(&mut self, value: usize, bits: usize) {
        self.buf |= (value as u64) << self.n;
        self.n += bits as u32;
        while self.n >= 8 {
            self.out.push(self.buf as u8);
            self.buf >>= 8;
            self.n -= 8;
        }
    }

    /// Fill up the last byte.
    fn windup(&mut self) {
        if self.n > 0 {
            self.out.push(self.buf as u8);
        }
        self.buf = 0;
        self.n = 0;
    }
}

struct Deflate<'a> {
    input: &'a [u8],
    bits: BitWriter,
    window: Vec<u8>,
    prev: Vec<u16>,
    head: Vec<u16>,
    ins_h: usize,
    /// Start of the current block in the window (negative if it was moved out)
    block_start: i64,
    strstart: usize,
    match_start: usize,
    lookahead: usize,
    prev_length: usize,
    /// Distance and length (minus 3) of each match, or 0 and a literal byte
    symbols: Vec<(u16, u8)>,
    literals: Tree,
    distances: Tree,
    bl_tree: Tree,
    heap: [usize; HEAP_SIZE],
    heap_len: usize,
    heap_max: usize,
    depth: [u8; HEAP_SIZE],
    /// Size of the current block in bits with the optimal and the static trees
    opt_len: i64,
    static_len: i64,
}

/// `IO::Compress::RawDeflate`: the same as [`deflate`] without header and checksum.
pub fn raw_deflate(data: &[u8]) -> Vec<u8> {
    let mut z = deflate(data);
    z.truncate(z.len() - 4);
    z.drain(..2);
    z
}

/// `$d = deflateInit(); $d->deflate($data) . $d->flush()`: compress with the default
/// settings of `Compress::Zlib`.
pub fn deflate(data: &[u8]) -> Vec<u8> {
    let tree = |elems: usize, fixed: Option<Vec<u8>>, extra, extra_base, max_length| Tree {
        nodes: vec![Node::default(); 2 * elems + 3],
        fixed,
        extra,
        extra_base,
        elems,
        max_length,
        max_code: 0,
    };
    static EXTRA_BL: [u8; BL_CODES] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 3, 7];
    let mut d = Deflate {
        input: data,
        bits: BitWriter { out: vec![0x78, 0x9c], ..BitWriter::default() },
        window: vec![0; 2 * W_SIZE + MAX_MATCH],
        prev: vec![0; W_SIZE],
        head: vec![0; HASH_MASK + 1],
        ins_h: 0,
        block_start: 0,
        strstart: 0,
        match_start: 0,
        lookahead: 0,
        prev_length: MIN_MATCH - 1,
        symbols: Vec::with_capacity(LIT_BUFSIZE),
        literals: tree(L_CODES, Some(fixed_lengths().to_vec()), &EXTRA_LENGTH, 257, MAX_BITS),
        distances: tree(D_CODES, Some(vec![5; D_CODES]), &EXTRA_DIST, 0, MAX_BITS),
        bl_tree: tree(BL_CODES, None, &EXTRA_BL, 0, 7),
        heap: [0; HEAP_SIZE],
        heap_len: 0,
        heap_max: 0,
        depth: [0; HEAP_SIZE],
        opt_len: 0,
        static_len: 0,
    };
    d.init_block();
    d.run();
    let mut out = d.bits.out;
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

impl Deflate<'_> {
    /// `fill_window`: read more input, moving the window if it is almost full.
    fn fill_window(&mut self) {
        loop {
            let mut more = 2 * W_SIZE - self.lookahead - self.strstart;
            if self.strstart >= W_SIZE + MAX_DIST {
                self.window.copy_within(W_SIZE..2 * W_SIZE, 0);
                self.match_start = self.match_start.wrapping_sub(W_SIZE);
                self.strstart -= W_SIZE;
                self.block_start -= W_SIZE as i64;
                for p in self.head.iter_mut().chain(&mut self.prev) {
                    *p = p.saturating_sub(W_SIZE as u16);
                }
                more += W_SIZE;
            }
            if self.input.is_empty() {
                return;
            }
            let n = more.min(self.input.len());
            let (now, later) = self.input.split_at(n);
            let at = self.strstart + self.lookahead;
            self.window[at..at + n].copy_from_slice(now);
            self.input = later;
            // initialize the hash value now that we have some input
            // (it is only needed at the start since it is updated for every byte)
            let first = self.strstart == 0 && self.lookahead == 0;
            self.lookahead += n;
            if first && self.lookahead >= MIN_MATCH {
                self.ins_h = usize::from(self.window[0]);
                self.update_hash(1);
            }
            if self.lookahead >= MIN_LOOKAHEAD || self.input.is_empty() {
                return;
            }
        }
    }

    fn update_hash(&mut self, at: usize) {
        self.ins_h = ((self.ins_h << HASH_SHIFT) ^ usize::from(self.window[at])) & HASH_MASK;
    }

    /// `INSERT_STRING`: add the string at a position to the hash table. Returns the
    /// previous string with the same hash (0 if none).
    fn insert_string(&mut self, at: usize) -> usize {
        self.update_hash(at + MIN_MATCH - 1);
        let old = self.head[self.ins_h];
        self.prev[at & W_MASK] = old;
        self.head[self.ins_h] = at as u16;
        usize::from(old)
    }

    /// `longest_match`: length of the longest match, starting with a given string. The
    /// result is not longer than `prev_length` if no better match was found.
    fn longest_match(&mut self, mut cur: usize) -> usize {
        let start = self.strstart;
        let scan = &self.window[start..start + MAX_MATCH];
        let mut best = self.prev_length;
        let limit = start.saturating_sub(MAX_DIST);
        // don't waste too much time if we already have a good match
        let mut chain = if self.prev_length >= GOOD_MATCH { MAX_CHAIN >> 2 } else { MAX_CHAIN };
        // don't look for matches beyond the end of the input
        let nice = NICE_MATCH.min(self.lookahead);
        loop {
            let m = &self.window[cur..cur + MAX_MATCH];
            if m[best] == scan[best] && m[best - 1] == scan[best - 1] && m[0] == scan[0] && m[1] == scan[1] {
                let len = m.iter().zip(scan).take_while(|(a, b)| a == b).count();
                if len > best {
                    self.match_start = cur;
                    best = len;
                    if len >= nice || best >= MAX_MATCH {
                        break;
                    }
                }
            }
            cur = usize::from(self.prev[cur & W_MASK]);
            chain -= 1;
            if cur <= limit || chain == 0 {
                break;
            }
        }
        best.min(self.lookahead)
    }

    /// `deflate_slow`: a match is only used if there is no better match at the next byte.
    fn run(&mut self) {
        let mut match_length = MIN_MATCH - 1;
        let mut match_available = false;
        loop {
            // make sure that we always have enough lookahead, except at the end of the input
            if self.lookahead < MIN_LOOKAHEAD {
                self.fill_window();
                if self.lookahead == 0 {
                    break;
                }
            }
            let hash_head = if self.lookahead >= MIN_MATCH { self.insert_string(self.strstart) } else { 0 };
            // find the longest match, discarding those that aren't longer than the last one
            self.prev_length = match_length;
            let prev_match = self.match_start;
            match_length = MIN_MATCH - 1;
            if hash_head != 0 && self.prev_length < MAX_LAZY && self.strstart - hash_head <= MAX_DIST {
                match_length = self.longest_match(hash_head);
                if match_length == MIN_MATCH && self.strstart - self.match_start > TOO_FAR {
                    match_length = MIN_MATCH - 1;
                }
            }
            if self.prev_length >= MIN_MATCH && match_length <= self.prev_length {
                // use the previous match since the current one isn't better
                let max_insert = (self.strstart + self.lookahead).saturating_sub(MIN_MATCH);
                let full = self.tally(self.strstart - 1 - prev_match, self.prev_length - MIN_MATCH);
                // insert all strings up to the end of the match in the hash table
                self.lookahead -= self.prev_length - 1;
                for _ in 0..self.prev_length - 2 {
                    self.strstart += 1;
                    if self.strstart <= max_insert {
                        self.insert_string(self.strstart);
                    }
                }
                self.prev_length = 0;
                match_available = false;
                match_length = MIN_MATCH - 1;
                self.strstart += 1;
                if full {
                    self.flush_block(false);
                }
            } else {
                if match_available {
                    // there was no match at the previous position: store a single byte
                    if self.tally(0, usize::from(self.window[self.strstart - 1])) {
                        self.flush_block(false);
                    }
                }
                // there may be a better match at the next byte
                match_available = true;
                self.strstart += 1;
                self.lookahead -= 1;
            }
        }
        if match_available {
            self.tally(0, usize::from(self.window[self.strstart - 1]));
        }
        self.flush_block(true);
    }

    // ---- trees ----

    fn init_block(&mut self) {
        for t in [&mut self.literals, &mut self.distances, &mut self.bl_tree] {
            for n in &mut t.nodes[..t.elems] {
                n.fc = 0;
            }
        }
        self.literals.nodes[END_BLOCK].fc = 1;
        self.opt_len = 0;
        self.static_len = 0;
        self.symbols.clear();
    }

    /// `_tr_tally`: save a match (distance, and length minus 3) or a literal (distance 0).
    /// Returns true if the block must be written.
    fn tally(&mut self, dist: usize, lc: usize) -> bool {
        self.symbols.push((dist as u16, lc as u8));
        if dist == 0 {
            self.literals.nodes[lc].fc += 1;
        } else {
            self.literals.nodes[length_code(lc + MIN_MATCH) + 257].fc += 1;
            self.distances.nodes[dist_code(dist)].fc += 1;
        }
        self.symbols.len() == LIT_BUFSIZE - 1
    }

    /// `_tr_flush_block`: write the current block in the way that takes the least space.
    fn flush_block(&mut self, last: bool) {
        let stored_len = (self.strstart as i64 - self.block_start) as usize;
        let mut literals = std::mem::replace(&mut self.literals, Tree::empty());
        let mut distances = std::mem::replace(&mut self.distances, Tree::empty());
        let mut bl_tree = std::mem::replace(&mut self.bl_tree, Tree::empty());
        self.build_tree(&mut literals);
        self.build_tree(&mut distances);
        // build the tree for the bit lengths of the two trees
        for t in [&mut literals, &mut distances] {
            t.runs(|sym, n, _| bl_tree.nodes[sym].fc += n);
        }
        self.build_tree(&mut bl_tree);
        let mut max_bl = BL_CODES - 1;
        while max_bl >= 3 && bl_tree.nodes[BL_ORDER[max_bl]].dl == 0 {
            max_bl -= 1;
        }
        self.opt_len += 3 * (max_bl as i64 + 1) + 5 + 5 + 4;

        let static_lenb = (self.static_len + 3 + 7) >> 3;
        let opt_lenb = ((self.opt_len + 3 + 7) >> 3).min(static_lenb);
        let last_bit = usize::from(last);
        if stored_len as i64 + 4 <= opt_lenb && self.block_start >= 0 {
            self.bits.send(last_bit, 3);
            self.bits.windup();
            let n = stored_len as u16;
            self.bits.out.extend_from_slice(&n.to_le_bytes());
            self.bits.out.extend_from_slice(&(!n).to_le_bytes());
            let at = self.block_start as usize;
            self.bits.out.extend_from_slice(&self.window[at..at + stored_len]);
        } else if static_lenb == opt_lenb {
            self.bits.send((1 << 1) + last_bit, 3);
            for t in [&mut literals, &mut distances] {
                let fixed = t.fixed.clone().unwrap_or_default();
                let codes = make_codes(&fixed);
                for ((n, c), l) in t.nodes.iter_mut().zip(codes).zip(fixed) {
                    *n = Node { fc: c, dl: u16::from(l) };
                }
            }
            self.compress_block(&literals, &distances);
        } else {
            self.bits.send((2 << 1) + last_bit, 3);
            self.bits.send(literals.max_code + 1 - 257, 5);
            self.bits.send(distances.max_code, 5);
            self.bits.send(max_bl + 1 - 4, 4);
            for &c in &BL_ORDER[..=max_bl] {
                self.bits.send(usize::from(bl_tree.nodes[c].dl), 3);
            }
            for t in [&mut literals, &mut distances] {
                t.runs(|sym, n, extra| {
                    let c = bl_tree.nodes[sym];
                    for _ in 0..if extra.1 > 0 { 1 } else { n } {
                        self.bits.send(usize::from(c.fc), usize::from(c.dl));
                    }
                    self.bits.send(extra.0, extra.1);
                });
            }
            self.compress_block(&literals, &distances);
        }
        self.literals = literals;
        self.distances = distances;
        self.bl_tree = bl_tree;
        self.init_block();
        if last {
            self.bits.windup();
        }
        self.block_start = self.strstart as i64;
    }

    /// `compress_block`: write the symbols of a block.
    fn compress_block(&mut self, literals: &Tree, distances: &Tree) {
        let put = |bits: &mut BitWriter, n: Node| bits.send(usize::from(n.fc), usize::from(n.dl));
        for &(dist, lc) in &self.symbols {
            if dist == 0 {
                put(&mut self.bits, literals.nodes[usize::from(lc)]);
                continue;
            }
            let len = usize::from(lc) + MIN_MATCH;
            let c = length_code(len);
            put(&mut self.bits, literals.nodes[c + 257]);
            self.bits.send(len - usize::from(BASE_LENGTH[c]), usize::from(EXTRA_LENGTH[c]));
            let dist = usize::from(dist);
            let c = dist_code(dist);
            put(&mut self.bits, distances.nodes[c]);
            self.bits.send(dist - usize::from(BASE_DIST[c]), usize::from(EXTRA_DIST[c]));
        }
        put(&mut self.bits, literals.nodes[END_BLOCK]);
    }

    /// `smaller`: compare two nodes of a tree, using their depth if they are equally
    /// frequent.
    fn smaller(&self, tree: &Tree, n: usize, m: usize) -> bool {
        let (a, b) = (tree.nodes[n].fc, tree.nodes[m].fc);
        a < b || (a == b && self.depth[n] <= self.depth[m])
    }

    /// `pqdownheap`: restore the order of the heap by moving a node down.
    fn down_heap(&mut self, tree: &Tree, mut k: usize) {
        let v = self.heap[k];
        let mut j = k << 1;
        while j <= self.heap_len {
            if j < self.heap_len && self.smaller(tree, self.heap[j + 1], self.heap[j]) {
                j += 1;
            }
            if self.smaller(tree, v, self.heap[j]) {
                break;
            }
            self.heap[k] = self.heap[j];
            k = j;
            j <<= 1;
        }
        self.heap[k] = v;
    }

    /// `build_tree`: construct a Huffman tree and assign the codes.
    fn build_tree(&mut self, tree: &mut Tree) {
        self.heap_len = 0;
        self.heap_max = HEAP_SIZE;
        let mut max_code = None;
        for n in 0..tree.elems {
            if tree.nodes[n].fc != 0 {
                self.heap_len += 1;
                self.heap[self.heap_len] = n;
                max_code = Some(n);
                self.depth[n] = 0;
            } else {
                tree.nodes[n].dl = 0;
            }
        }
        // force at least two codes
        while self.heap_len < 2 {
            let node = match max_code {
                None => 0,
                Some(m) if m < 2 => m + 1,
                _ => 0,
            };
            if max_code.is_none_or(|m| m < 2) {
                max_code = Some(node);
            }
            self.heap_len += 1;
            self.heap[self.heap_len] = node;
            tree.nodes[node].fc = 1;
            self.depth[node] = 0;
            self.opt_len -= 1;
            if let Some(f) = &tree.fixed {
                self.static_len -= i64::from(f[node]);
            }
        }
        tree.max_code = max_code.unwrap_or(0);
        for n in (1..=self.heap_len / 2).rev() {
            self.down_heap(tree, n);
        }
        // construct the tree by repeatedly combining the two least frequent nodes
        let mut node = tree.elems;
        loop {
            let n = self.heap[1];
            self.heap[1] = self.heap[self.heap_len];
            self.heap_len -= 1;
            self.down_heap(tree, 1);
            let m = self.heap[1];
            self.heap[self.heap_max - 1] = n; // keep the nodes sorted by frequency
            self.heap[self.heap_max - 2] = m;
            self.heap_max -= 2;
            tree.nodes[node].fc = tree.nodes[n].fc + tree.nodes[m].fc;
            self.depth[node] = self.depth[n].max(self.depth[m]) + 1;
            tree.nodes[n].dl = node as u16;
            tree.nodes[m].dl = node as u16;
            self.heap[1] = node;
            node += 1;
            self.down_heap(tree, 1);
            if self.heap_len < 2 {
                break;
            }
        }
        self.heap_max -= 1;
        self.heap[self.heap_max] = self.heap[1];
        self.assign_lengths(tree);
        let lengths: Vec<u8> = tree.nodes[..=tree.max_code].iter().map(|n| n.dl as u8).collect();
        for (n, c) in tree.nodes.iter_mut().zip(make_codes(&lengths)) {
            if n.dl != 0 {
                n.fc = c;
            }
        }
    }

    /// `gen_bitlen`: compute the bit lengths, and the size of the block.
    fn assign_lengths(&mut self, tree: &mut Tree) {
        let max = tree.max_length;
        let mut count = [0i32; MAX_BITS + 1];
        let mut overflow = 0;
        tree.nodes[self.heap[self.heap_max]].dl = 0; // root of the heap
        for h in self.heap_max + 1..HEAP_SIZE {
            let n = self.heap[h];
            let mut bits = usize::from(tree.nodes[usize::from(tree.nodes[n].dl)].dl) + 1;
            if bits > max {
                bits = max;
                overflow += 1;
            }
            tree.nodes[n].dl = bits as u16;
            if n > tree.max_code {
                continue; // not a leaf node
            }
            count[bits] += 1;
            let extra = n.checked_sub(tree.extra_base).map_or(0, |i| usize::from(tree.extra[i]));
            let f = i64::from(tree.nodes[n].fc);
            self.opt_len += f * (bits + extra) as i64;
            if let Some(fixed) = &tree.fixed {
                self.static_len += f * (usize::from(fixed[n]) + extra) as i64;
            }
        }
        if overflow == 0 {
            return;
        }
        // find the first bit length which could increase
        while overflow > 0 {
            let mut bits = max - 1;
            while count[bits] == 0 {
                bits -= 1;
            }
            count[bits] -= 1; // move one leaf down the tree
            count[bits + 1] += 2; // move one overflow item as its brother
            count[max] -= 1;
            overflow -= 2;
        }
        // now recompute all bit lengths, scanning in increasing frequency
        let mut h = HEAP_SIZE;
        for bits in (1..=max).rev() {
            let mut n = count[bits];
            while n != 0 {
                h -= 1;
                let m = self.heap[h];
                if m > tree.max_code {
                    continue;
                }
                let node = &mut tree.nodes[m];
                if usize::from(node.dl) != bits {
                    self.opt_len += (bits as i64 - i64::from(node.dl)) * i64::from(node.fc);
                    node.dl = bits as u16;
                }
                n -= 1;
            }
        }
    }
}

impl Tree {
    fn empty() -> Tree {
        Tree { nodes: Vec::new(), fixed: None, extra: &[], extra_base: 0, elems: 0, max_length: 0, max_code: 0 }
    }

    /// `scan_tree` and `send_tree`: run length coding of the bit lengths. The function
    /// gets a symbol, how often it occurs, and the value and size of the extra bits.
    fn runs(&mut self, mut f: impl FnMut(usize, u16, (usize, usize))) {
        let len = |i: usize| if i <= self.max_code { usize::from(self.nodes[i].dl) } else { 0xffff };
        let limits = |cur: Option<usize>, next: usize| match (cur, next) {
            (_, 0) => (138, 3),
            (Some(c), n) if c == n => (6, 3),
            _ => (7, 4),
        };
        let mut prev = None;
        let mut next = len(0);
        let (mut max, mut min) = limits(None, next);
        let mut count = 0;
        for n in 0..=self.max_code {
            let cur = next;
            next = len(n + 1);
            count += 1;
            if count < max && cur == next {
                continue;
            }
            if count < min {
                f(cur, count as u16, (0, 0));
            } else if cur != 0 {
                if prev != Some(cur) {
                    f(cur, 1, (0, 0));
                    count -= 1;
                }
                f(16, 1, (count - 3, 2));
            } else if count <= 10 {
                f(17, 1, (count - 3, 3));
            } else {
                f(18, 1, (count - 11, 7));
            }
            count = 0;
            prev = Some(cur);
            (max, min) = limits(Some(cur), next);
        }
    }
}

/// `gen_codes`: the codes for some bit lengths, with reversed bits.
fn make_codes(lengths: &[u8]) -> Vec<u16> {
    let mut count = [0u16; MAX_BITS + 1];
    for &l in lengths {
        count[usize::from(l)] += 1;
    }
    count[0] = 0;
    let mut next = [0u16; MAX_BITS + 2];
    for b in 1..=MAX_BITS {
        next[b + 1] = (next[b] + count[b]) << 1;
    }
    lengths
        .iter()
        .map(|&l| {
            let l = usize::from(l);
            if l == 0 {
                return 0;
            }
            let c = next[l];
            next[l] += 1;
            c.reverse_bits() >> (16 - l)
        })
        .collect()
}

// ---- decompression ---------------------------------------------------------------

/// Decoding table of a Huffman code.
struct Decoder {
    /// Number of codes of each length
    count: [u16; MAX_BITS + 1],
    /// Symbols in order of their codes
    symbols: Vec<u16>,
    /// Symbol and length for each possible value of the next 9 bits (length 0 if longer)
    fast: Vec<(u16, u8)>,
    /// Some codes have no symbol.
    is_incomplete: bool,
}

const FAST_BITS: usize = 9;

impl Decoder {
    /// `None` if the lengths aren't valid. Incomplete codes are allowed only if they consist of
    /// a single bit (not for the lengths of other codes), or if there are no codes at all.
    fn new(lengths: &[u8], is_for_lengths: bool) -> Option<Decoder> {
        let mut count = [0u16; MAX_BITS + 1];
        for &l in lengths {
            count[usize::from(l)] += 1;
        }
        count[0] = 0;
        let mut left = 1i32;
        for &c in &count[1..] {
            left = (left << 1) - i32::from(c);
            if left < 0 {
                return None;
            }
        }
        let max = count.iter().rposition(|&n| n != 0);
        if left > 0 && max.is_some_and(|n| n > 1 || is_for_lengths) {
            return None;
        }
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).filter(|&s| lengths[usize::from(s)] != 0).collect();
        symbols.sort_by_key(|&s| lengths[usize::from(s)]);
        let mut fast = vec![(0, 0); 1 << FAST_BITS];
        for (s, (&l, c)) in lengths.iter().zip(make_codes(lengths)).enumerate() {
            let n = usize::from(l);
            if n != 0 && n <= FAST_BITS {
                for i in (usize::from(c)..1 << FAST_BITS).step_by(1 << n) {
                    fast[i] = (s as u16, l);
                }
            }
        }
        Some(Decoder { count, symbols, fast, is_incomplete: left > 0 })
    }
}

/// Why decoding stopped.
enum Stop {
    /// The input isn't complete
    Input,
    Error,
}

/// Bits of the input.
struct BitReader<'a> {
    data: &'a [u8],
    /// Position in bits
    pos: usize,
}

impl BitReader<'_> {
    /// The next bits, without using them. Bits after the end are 0.
    fn peek(&self, n: usize) -> usize {
        let at = self.pos >> 3;
        let v = match self.data.get(at..at + 4) {
            Some(b) => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            None => self.data.get(at..).unwrap_or(&[]).iter().rev().fold(0, |v, &b| (v << 8) | u32::from(b)),
        };
        (v >> (self.pos & 7)) as usize & ((1 << n) - 1)
    }

    fn left(&self) -> usize {
        (self.data.len() * 8).saturating_sub(self.pos)
    }

    fn bits(&mut self, n: usize) -> Result<usize, Stop> {
        if self.left() < n {
            return Err(Stop::Input);
        }
        let v = self.peek(n);
        self.pos += n;
        Ok(v)
    }

    fn symbol(&mut self, d: &Decoder) -> Result<usize, Stop> {
        let (s, l) = d.fast[self.peek(FAST_BITS)];
        if l != 0 {
            if self.left() < usize::from(l) {
                return Err(Stop::Input);
            }
            self.pos += usize::from(l);
            return Ok(usize::from(s));
        }
        if d.is_incomplete {
            self.bits(1)?;
            return Err(Stop::Error);
        }
        let v = self.peek(MAX_BITS);
        let (mut code, mut first, mut index) = (0usize, 0usize, 0usize);
        for len in 1..=MAX_BITS {
            if self.left() < len {
                return Err(Stop::Input);
            }
            code |= (v >> (len - 1)) & 1;
            let n = usize::from(d.count[len]);
            if code < first + n {
                self.pos += len;
                return d.symbols.get(index + code - first).map(|&s| usize::from(s)).ok_or(Stop::Error);
            }
            index += n;
            first = (first + n) << 1;
            code <<= 1;
        }
        Err(Stop::Error)
    }

    fn align(&mut self) {
        self.pos = self.pos.div_ceil(8) * 8;
    }
}

/// Where decompression continues.
enum State {
    Header,
    Block,
    /// Bytes left in a stored block
    Stored(usize),
    Codes(Box<(Decoder, Decoder)>),
    Trailer,
    End,
    Error,
}

/// `Compress::Zlib::inflateInit()`: decompression in one or more steps.
pub struct Inflate {
    wrap: Wrap,
    state: State,
    /// Input that isn't used yet
    input: Vec<u8>,
    /// Position in the input in bits
    pos: usize,
    last: bool,
    /// Everything decompressed so far
    out: Vec<u8>,
    limit: usize,
}

impl Inflate {
    pub fn new(wrap: Wrap) -> Inflate {
        Inflate {
            wrap,
            state: State::Header,
            input: Vec::new(),
            pos: 0,
            last: false,
            out: Vec::new(),
            limit: usize::MAX,
        }
    }

    /// Stop with an error when the result gets larger than this.
    pub fn with_limit(mut self, limit: usize) -> Inflate {
        self.limit = limit;
        self
    }

    /// `($out, $status) = $inflate->inflate($data)`: decompress the next part of the data.
    pub fn inflate(&mut self, data: &[u8]) -> (Vec<u8>, Status) {
        let from = self.out.len();
        let status = self.run(data);
        (self.out[from..].to_vec(), status)
    }

    /// Decompress data in one step. (There is only one copy of the result, which may be large.)
    pub fn inflate_all(mut self, data: &[u8]) -> (Vec<u8>, Status) {
        let status = self.run(data);
        (self.out, status)
    }

    /// Decompress the next part of the data. The result is added to `out`.
    fn run(&mut self, data: &[u8]) -> Status {
        self.input.extend_from_slice(data);
        let input = std::mem::take(&mut self.input);
        let mut r = BitReader { data: &input, pos: self.pos };
        let status = loop {
            let start = r.pos;
            match self.step(&mut r) {
                Ok(()) if matches!(self.state, State::End) => break Status::StreamEnd,
                Ok(()) => {}
                Err(Stop::Input) => {
                    // (codes are used one by one, anything else starts again)
                    if !matches!(self.state, State::Codes(_) | State::Stored(_)) {
                        r.pos = start;
                    }
                    break Status::Ok;
                }
                Err(Stop::Error) => {
                    self.state = State::Error;
                    break Status::DataError;
                }
            }
        };
        // (after an error, all bytes that have been looked at are used)
        let used = if status == Status::DataError { r.pos.div_ceil(8) } else { r.pos >> 3 }.min(input.len());
        self.pos = if status == Status::DataError { 0 } else { r.pos - used * 8 };
        self.input = input;
        self.input.drain(..used);
        status
    }

    /// Input after the end of the compressed data, or after an error.
    pub fn unused(&self) -> &[u8] {
        &self.input
    }

    fn step(&mut self, r: &mut BitReader<'_>) -> Result<(), Stop> {
        match &mut self.state {
            State::Header => {
                self.header(r)?;
                self.state = State::Block;
            }
            State::Block => {
                if self.last {
                    r.align();
                    self.state = State::Trailer;
                    return Ok(());
                }
                self.last = false;
                let last = r.bits(1)? == 1;
                self.state = match r.bits(2)? {
                    0 => {
                        r.align();
                        let (n, c) = (r.bits(16)?, r.bits(16)?);
                        if n != !c & 0xffff {
                            return Err(Stop::Error);
                        }
                        State::Stored(n)
                    }
                    1 => {
                        let lit = Decoder::new(&fixed_lengths(), false).ok_or(Stop::Error)?;
                        let dist = Decoder::new(&[5; 32], false).ok_or(Stop::Error)?;
                        State::Codes(Box::new((lit, dist)))
                    }
                    2 => State::Codes(Box::new(dynamic_codes(r)?)),
                    _ => return Err(Stop::Error),
                };
                self.last = last;
            }
            State::Stored(left) => {
                let at = r.pos >> 3;
                let n = (*left).min(r.data.len().saturating_sub(at));
                self.out.extend_from_slice(&r.data[at..at + n]);
                r.pos += n * 8;
                *left -= n;
                if *left > 0 {
                    return Err(Stop::Input);
                }
                self.state = State::Block;
            }
            State::Codes(codes) => {
                let (lit, dist) = &**codes;
                loop {
                    let start = r.pos;
                    match copy_symbol(r, lit, dist, &mut self.out) {
                        Ok(true) => {}
                        Ok(false) => break,
                        Err(Stop::Input) => {
                            r.pos = start;
                            return Err(Stop::Input);
                        }
                        Err(e) => return Err(e),
                    }
                    if self.out.len() > self.limit {
                        return Err(Stop::Error);
                    }
                }
                self.state = State::Block;
            }
            State::Trailer => {
                match self.wrap {
                    Wrap::Raw => {}
                    Wrap::Zlib => {
                        let sum = (r.bits(16)? as u32) | ((r.bits(16)? as u32) << 16);
                        if sum.swap_bytes() != adler32(&self.out) {
                            return Err(Stop::Error);
                        }
                    }
                    Wrap::Gzip => {
                        let sum = (r.bits(16)? as u32) | ((r.bits(16)? as u32) << 16);
                        let len = (r.bits(16)? as u32) | ((r.bits(16)? as u32) << 16);
                        if sum != crc32(&self.out, 0) || len != self.out.len() as u32 {
                            return Err(Stop::Error);
                        }
                    }
                }
                self.state = State::End;
            }
            State::End => {}
            State::Error => return Err(Stop::Error),
        }
        Ok(())
    }

    fn header(&self, r: &mut BitReader<'_>) -> Result<(), Stop> {
        match self.wrap {
            Wrap::Raw => {}
            Wrap::Zlib => {
                let (cmf, flg) = (r.bits(8)?, r.bits(8)?);
                // (preset dictionaries aren't supported)
                if (cmf << 8 | flg) % 31 != 0 || cmf & 0x0f != 8 || cmf >> 4 > 7 || flg & 0x20 != 0 {
                    return Err(Stop::Error);
                }
            }
            Wrap::Gzip => {
                let id = r.bits(16)?;
                let (method, flags) = (r.bits(8)?, r.bits(8)?);
                if id != 0x8b1f || method != 8 || flags & 0xe0 != 0 {
                    return Err(Stop::Error);
                }
                for _ in 0..3 {
                    r.bits(16)?; // time, extra flags, operating system
                }
                if flags & 4 != 0 {
                    for _ in 0..r.bits(16)? {
                        r.bits(8)?;
                    }
                }
                for f in [8, 16] {
                    // (file name and comment)
                    while flags & f != 0 && r.bits(8)? != 0 {}
                }
                if flags & 2 != 0 {
                    r.bits(16)?;
                }
            }
        }
        Ok(())
    }
}

/// Read the codes of a dynamic block.
fn dynamic_codes(r: &mut BitReader<'_>) -> Result<(Decoder, Decoder), Stop> {
    let (nlen, ndist, ncode) = (r.bits(5)? + 257, r.bits(5)? + 1, r.bits(4)? + 4);
    if nlen > L_CODES || ndist > D_CODES {
        return Err(Stop::Error);
    }
    let mut l = [0; BL_CODES];
    for &i in &BL_ORDER[..ncode] {
        l[i] = r.bits(3)? as u8;
    }
    let d = Decoder::new(&l, true).ok_or(Stop::Error)?;
    if d.is_incomplete {
        // (without any codes, each bit stands for a length of 0, but there must be an end)
        for _ in 0..nlen + ndist {
            r.bits(1)?;
        }
        return Err(Stop::Error);
    }
    let mut lengths: Vec<u8> = Vec::with_capacity(nlen + ndist);
    while lengths.len() < nlen + ndist {
        let (v, n) = match r.symbol(&d)? {
            s @ 0..16 => (s as u8, 1),
            16 => {
                let n = r.bits(2)? + 3;
                (*lengths.last().ok_or(Stop::Error)?, n)
            }
            17 => (0, r.bits(3)? + 3),
            _ => (0, r.bits(7)? + 11),
        };
        lengths.extend(std::iter::repeat_n(v, n));
    }
    if lengths.len() > nlen + ndist || lengths[END_BLOCK] == 0 {
        return Err(Stop::Error);
    }
    let lit = Decoder::new(&lengths[..nlen], false).ok_or(Stop::Error)?;
    let dist = Decoder::new(&lengths[nlen..], false).ok_or(Stop::Error)?;
    Ok((lit, dist))
}

/// Decode one literal or match. False at the end of the block.
fn copy_symbol(r: &mut BitReader<'_>, lit: &Decoder, dist: &Decoder, out: &mut Vec<u8>) -> Result<bool, Stop> {
    let s = r.symbol(lit)?;
    if s < END_BLOCK {
        out.push(s as u8);
        return Ok(true);
    }
    if s == END_BLOCK {
        return Ok(false);
    }
    let s = s - 257;
    let len = usize::from(*BASE_LENGTH.get(s).ok_or(Stop::Error)?) + r.bits(usize::from(EXTRA_LENGTH[s]))?;
    let s = r.symbol(dist)?;
    let d = usize::from(*BASE_DIST.get(s).ok_or(Stop::Error)?) + r.bits(usize::from(EXTRA_DIST[s]))?;
    let from = out.len().checked_sub(d).ok_or(Stop::Error)?;
    if d > W_SIZE {
        return Err(Stop::Error);
    }
    if d >= len {
        out.extend_from_within(from..from + len);
    } else {
        for i in 0..len {
            out.push(out[from + i]);
        }
    }
    Ok(true)
}

/// Decompress complete data. `None` if it is damaged or incomplete.
pub fn inflate(data: &[u8], wrap: Wrap) -> Option<Vec<u8>> {
    match Inflate::new(wrap).inflate_all(data) {
        (out, Status::StreamEnd) => Some(out),
        _ => None,
    }
}

/// `inflateInit()->inflate($data)` where `$data` is used after an error: `Compress::Zlib` removes
/// what it has read, so the error is the rest of the data (nothing if it is incomplete).
pub fn inflate_or_rest(data: &[u8]) -> Result<Vec<u8>, Vec<u8>> {
    let mut stream = Inflate::new(Wrap::Zlib);
    match stream.run(data) {
        Status::StreamEnd => Ok(stream.out),
        Status::Ok => Err(Vec::new()),
        // (it doesn't change the data if a preset dictionary is needed)
        Status::DataError if needs_dictionary(data) => Err(data.to_vec()),
        Status::DataError => Err(stream.input),
    }
}

/// Is this zlib data with a preset dictionary?
fn needs_dictionary(data: &[u8]) -> bool {
    let [cmf, flags, _, _, _, _, ..] = data else { return false };
    cmf & 0x0f == 8 && cmf >> 4 < 8 && flags & 0x20 != 0 && u16::from_be_bytes([*cmf, *flags]) % 31 == 0
}

/// `IO::Uncompress::Gunzip::gunzip(\$data, \$out)`: decompress the first file in gzip data.
/// Checksums aren't verified, and data that isn't compressed is returned as it is. The error
/// is `$GunzipError`.
pub fn gunzip(data: &[u8]) -> Result<Vec<u8>, String> {
    if !data.starts_with(b"\x1f\x8b") {
        return Ok(data.into());
    }
    let start = gzip_header(data).map_err(|e| format!("Header Error: {e}"))?;
    match Inflate::new(Wrap::Raw).inflate_all(&data[start..]) {
        (out, Status::StreamEnd) => Ok(out),
        (_, Status::Ok) => Err("unexpected end of file".into()),
        (_, Status::DataError) => Err("Inflation Error: data error".into()),
    }
}

/// Check the header of gzip data. Returns its length.
fn gzip_header(data: &[u8]) -> Result<usize, String> {
    let &[_, _, method, flags, _, _, _, _, _, _, ..] = data else {
        return Err("Minimum header size is 10 bytes".into());
    };
    if method != 8 {
        return Err(format!("Not Deflate (CM is {method})"));
    }
    if flags & 0xe0 != 0 {
        return Err("Use of Reserved Bits in FLG field.".into());
    }
    let mut pos = 10;
    let truncated = |name: &str| format!("Truncated in {name} Section");
    if flags & 4 != 0 {
        let len = data.get(pos..pos + 2).ok_or_else(|| truncated("FEXTRA Length"))?;
        pos += 2 + usize::from(u16::from_le_bytes([len[0], len[1]]));
        if pos > data.len() {
            return Err(truncated("FEXTRA Body"));
        }
    }
    for (flag, name) in [(8, "FNAME"), (16, "FCOMMENT")] {
        if flags & flag != 0 {
            let len = data[pos..].iter().position(|b| *b == 0).ok_or_else(|| truncated(name))?;
            pos += len + 1;
        }
    }
    if flags & 2 != 0 {
        pos += 2;
        if pos > data.len() {
            return Err(truncated("FHCRC"));
        }
    }
    Ok(pos)
}

/// `IO::Uncompress::RawInflate::rawinflate`: decompress data without header and checksum.
///
/// This gives the original data if it doesn't look like compressed data, which means that there
/// is an error in the first part of it (this is the "transparent" mode of the module, on by
/// default). `None` if damaged or missing data is found later.
pub fn raw_inflate(data: &[u8]) -> Option<Vec<u8>> {
    /// The first part ends when this many bytes were read, or the buffer for the result is full.
    const FIRST_INPUT: usize = 16384;
    /// Minimum size of this buffer.
    const MIN_BUFFER: usize = 4096;
    let mut inflate = Inflate::new(Wrap::Raw);
    match inflate.inflate(data) {
        (out, Status::StreamEnd) => Some(out),
        (out, _) => {
            // (the buffer had the compressed data before, with two more bytes at the end)
            let buffer = (data.len().clamp(MIN_BUFFER, FIRST_INPUT) + 2).next_multiple_of(8) - 1;
            let read = data.len() - inflate.unused().len();
            (out.len() <= buffer && read <= FIRST_INPUT).then(|| data.to_vec())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(kind: usize, n: usize) -> Vec<u8> {
        let mut x = 12345u32 + kind as u32;
        (0..n)
            .map(|i| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let r = (x >> 16) as usize;
                match kind {
                    0 => r as u8,
                    1 => b"abcdefgh"[r % 8],
                    2 => (i / 7) as u8,
                    3 => if r.is_multiple_of(10) { r as u8 >> 3 } else { (i % 50) as u8 },
                    _ => b' ',
                }
            })
            .collect()
    }

    #[test]
    fn round_trip() {
        for kind in 0..5 {
            for n in [0, 1, 2, 3, 10, 300, 5000, 70_000, 200_000] {
                let d = sample(kind, n);
                let z = deflate(&d);
                assert_eq!(inflate(&z, Wrap::Zlib).as_deref(), Some(&d[..]), "{kind} {n}");
                assert_eq!(inflate(&z[2..], Wrap::Raw).as_deref(), Some(&d[..]));
                assert!(inflate(&z[..z.len() - 1], Wrap::Zlib).is_none());
                // in small pieces
                let mut inf = Inflate::new(Wrap::Zlib);
                let mut all = Vec::new();
                let mut status = Status::Ok;
                for part in z.chunks(n / 50 + 1) {
                    assert_eq!(status, Status::Ok);
                    let (o, s) = inf.inflate(part);
                    all.extend(o);
                    status = s;
                }
                assert_eq!(status, Status::StreamEnd);
                assert!(all == d);
            }
        }
    }

    #[test]
    fn same_as_zlib() {
        // crc32 of what Compress::Zlib gives for the same data
        let expected: &[(usize, usize, usize, u32)] = &[
            (0, 0, 8, 0xc36c0b3c),
            (0, 1, 9, 0x0c88b523),
            (0, 3, 11, 0x803de20c),
            (0, 300, 311, 0x7dfb88f4),
            (0, 70000, 70021, 0xb741ae8c),
            (0, 200000, 200041, 0x95bda11f),
            (1, 0, 8, 0xc36c0b3c),
            (1, 1, 9, 0x4009d0fe),
            (1, 3, 11, 0xfb9b8853),
            (1, 300, 153, 0x94fbce03),
            (1, 70000, 30815, 0xc87ee9a4),
            (1, 200000, 85512, 0x381efcc2),
            (2, 0, 8, 0xc36c0b3c),
            (2, 1, 9, 0x19c6d804),
            (2, 3, 11, 0xbf03b5cd),
            (2, 300, 78, 0x4ffa3f2b),
            (2, 70000, 833, 0x4a1ba008),
            (2, 200000, 1526, 0x65d6ffb5),
            (3, 0, 8, 0xc36c0b3c),
            (3, 1, 9, 0x19c6d804),
            (3, 3, 11, 0x71e76c86),
            (3, 300, 138, 0xcd9da79c),
            (3, 70000, 15851, 0x7a80bad1),
            (3, 200000, 44623, 0xe2b92827),
            (4, 0, 8, 0xc36c0b3c),
            (4, 1, 9, 0xb2861b7e),
            (4, 3, 11, 0x60817428),
            (4, 300, 13, 0x46096245),
            (4, 70000, 92, 0x3e1e848d),
            (4, 200000, 218, 0x321a4e42),
        ];
        for &(kind, n, len, crc) in expected {
            let z = deflate(&sample(kind, n));
            assert_eq!((z.len(), crc32(&z, 0)), (len, crc), "{kind} {n}");
        }
    }

    #[test]
    fn gunzip_errors() {
        let text = sample(3, 500);
        let packed = raw_deflate(&text);
        let gz = [b"\x1f\x8b\x08\0\0\0\0\0\0\x03", &packed[..], &[0; 8]].concat();
        let changed = |pos: usize, b: u8| {
            let mut d = gz.clone();
            d[pos] = b;
            gunzip(&d).unwrap_err()
        };
        assert_eq!(gunzip(&gz).as_deref(), Ok(&text[..]));
        assert_eq!(gunzip(&[&gz[..], b"more"].concat()).as_deref(), Ok(&text[..]));
        assert_eq!(gunzip(&gz[..gz.len() - 8]).as_deref(), Ok(&text[..]));
        let header = b"\x1f\x8b\x08\x1e\0\0\0\0\0\x03\x03\0abcname\0comment\0\x12\x34";
        assert_eq!(gunzip(&[&header[..], &packed].concat()).as_deref(), Ok(&text[..]));
        for (len, section) in [(11, "FEXTRA Length"), (14, "FEXTRA Body"), (19, "FNAME"), (27, "FCOMMENT"), (29, "FHCRC")] {
            assert_eq!(gunzip(&header[..len]), Err(format!("Header Error: Truncated in {section} Section")));
        }
        for plain in [&b""[..], b"\x1f", b"plain text"] {
            assert_eq!(gunzip(plain).as_deref(), Ok(plain));
        }
        assert_eq!(gunzip(&gz[..9]).unwrap_err(), "Header Error: Minimum header size is 10 bytes");
        assert_eq!(gunzip(&gz[..100]).unwrap_err(), "unexpected end of file");
        assert_eq!(gunzip(&gz[..10]).unwrap_err(), "unexpected end of file");
        assert_eq!(changed(2, 7), "Header Error: Not Deflate (CM is 7)");
        assert_eq!(changed(3, 0x20), "Header Error: Use of Reserved Bits in FLG field.");
        assert_eq!(changed(10, 0xff), "Inflation Error: data error");
    }

    #[test]
    fn raw_inflate_like_perl() {
        // (expected results are from IO::Uncompress::RawInflate)
        let same = |data: &[u8]| assert_eq!(raw_inflate(data).as_deref(), Some(data));
        for data in [&b""[..], b"this is not compressed", &[0; 20], &[255; 20], b"\x01"] {
            same(data);
        }
        assert_eq!(raw_inflate(b"\x01\x03\0\xfc\xffabc").as_deref(), Some(&b"abc"[..]));
        same(b"\x01\x03\0\xfc\xfeabc"); // bad size
        same(b"\x01\x05\0\xfa\xffabc"); // too short
        let data = b"A".repeat(5000);
        let z = raw_deflate(&data);
        assert_eq!(raw_inflate(&z), Some(data.clone()));
        assert_eq!(raw_inflate(&[&z[..], b"trailing data"].concat()), Some(data));
        // a run of the letter A, and then an invalid block: size of the run and of all data
        let run = |n: usize, size: usize| {
            let codes: &[u8] = match n {
                4103 => b"\xec\xc1\x81\0\0\0\0\xc3\x20\xb6\xf9\x4b\x1d\xe4\x55\x01\0\0\0\x27\x06\0\0\xff\xff",
                4104 => b"\xec\xc1\x81\0\0\0\0\xc3\x20\xb6\xf9\x4b\x1d\xe4\x55\x01\0\0\0\x2f\x06\0\0\xff\xff",
                _ => b"\xec\xc1\x31\x01\0\0\0\xc2\xa0\x6c\xeb\x5f\xca\x16\x5e\x40\x01\0\0\0\0\x2f\x03\0\0\xff\xff",
            };
            let mut z = [codes, &b"\x07"[..]].concat();
            z.resize(size, 255);
            z
        };
        same(&run(4103, 200));
        assert_eq!(raw_inflate(&run(4104, 200)), None);
        assert_eq!(raw_inflate(&run(5008, 5006)), None);
        same(&run(5008, 5007));
    }

    #[test]
    fn checksums() {
        assert_eq!(crc32(b"123456789", 0), 0xcbf4_3926);
        assert_eq!(crc32(b"6789", crc32(b"12345", 0)), 0xcbf4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }

    #[test]
    fn rest_after_errors() {
        // (message of zlib, damaged data in hexadecimal, and the number of bytes left in the input)
        let cases = [
            ("incorrect header check", "67617262616765", 5),
            ("unknown compression method", "1b9c030000000001", 6),
            ("invalid window size", "881c31323334", 4),
            ("need dictionary", "78bb3132333435363738", 10),
            ("invalid block type", "789c07", 0),
            ("invalid block type", "789c0600", 1),
            ("invalid stored block lengths", "789cd1955b17f1", 0),
            ("too many length or distance symbols", "789cfdea07", 0),
            ("invalid code lengths set", "789cad27048f", 0),
            (
                "invalid bit length repeat",
                "789c058f21004000001000bc2b48f14a98e7a348116ce380d98d030b1fd5b90045da82c4fb9e9210963a4511461f4e31\
                 bb96420595c44fa45a08b4a31800",
                16,
            ),
            (
                "invalid code -- missing end-of-block",
                "789c1d3c01000000000000642ffd6d6e6ab5d5cf1442e1d2041d35b73ee962ed1124514a36b80e1f7fa5b6bdbe53ad1c\
                 fe94e9212270ebac9d090bf2f801",
                16,
            ),
            (
                "invalid literal/lengths set",
                "789c15b801000000058000b0188026e93b0d759edaf4d37f466ec9708183e6806adee2f1d8356a8923e19e8299092d78\
                 019bbf3ff9c3c7c6a34ca3853303",
                0,
            ),
            ("invalid literal/length code", "789cda3fe6", 0),
            ("invalid distance code", "789c0aa5ed0b2a", 1),
            ("invalid distance too far back", "789c1b45b2", 1),
            ("incorrect data check", "78010300000000c5", 0),
            ("incomplete", "789c4b", 0),
            ("empty", "", 0),
        ];
        for (message, hex, rest) in cases {
            let digits: Vec<u8> = hex.bytes().filter_map(|c| char::from(c).to_digit(16)).map(|d| d as u8).collect();
            let data: Vec<u8> = digits.chunks(2).map(|d| d[0] << 4 | d[1]).collect();
            assert_eq!(inflate_or_rest(&data), Err(data[data.len() - rest..].to_vec()), "{message}");
        }
        assert_eq!(inflate_or_rest(b"\x78\x9c\x03\0\0\0\0\x01rest"), Ok(Vec::new()));
    }
}
