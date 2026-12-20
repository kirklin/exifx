// SPDX-License-Identifier: GPL-3.0-or-later
//! `IO::Uncompress::Bunzip2`: bzip2 decompression.

/// Longest Huffman code
const MAX_CODE_LEN: usize = 20;
/// Number of symbols coded with the same table
const GROUP_SIZE: usize = 50;
const BLOCK_MAGIC: u64 = 0x3141_5926_5359;
const END_MAGIC: u64 = 0x1772_4538_5090;

/// Reads bits, most significant bit first.
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bits: u64,
    count: u32,
}

impl BitReader<'_> {
    /// Read up to 32 bits. `None` at the end of the data.
    fn read(&mut self, n: u32) -> Option<u32> {
        while self.count < n {
            self.bits = self.bits << 8 | u64::from(*self.data.get(self.pos)?);
            self.pos += 1;
            self.count += 8;
        }
        self.count -= n;
        Some((self.bits >> self.count) as u32 & ((1u64 << n) - 1) as u32)
    }

    fn bit(&mut self) -> Option<bool> {
        self.read(1).map(|b| b != 0)
    }

    /// Read the 48 bits that identify a block.
    fn magic(&mut self) -> Option<u64> {
        Some(u64::from(self.read(24)?) << 24 | u64::from(self.read(24)?))
    }
}

/// Canonical Huffman codes.
struct Huffman {
    /// For each length, the number of codes, the first code, and the index of its symbol
    lengths: [(u32, u32, usize); MAX_CODE_LEN + 1],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(sizes: &[u8]) -> Huffman {
        let mut lengths = [(0, 0, 0); MAX_CODE_LEN + 1];
        let mut symbols = Vec::with_capacity(sizes.len());
        let mut code = 0u32;
        for (len, entry) in lengths.iter_mut().enumerate().skip(1) {
            let first = symbols.len();
            symbols.extend((0u16..).zip(sizes).filter(|(_, s)| usize::from(**s) == len).map(|(i, _)| i));
            let count = (symbols.len() - first) as u32;
            code <<= 1;
            *entry = (count, code, first);
            code = code.wrapping_add(count);
        }
        Huffman { lengths, symbols }
    }

    fn decode(&self, r: &mut BitReader<'_>) -> Option<u16> {
        let mut code = 0;
        for &(count, first, index) in &self.lengths[1..] {
            code = code << 1 | r.read(1)?;
            if code.wrapping_sub(first) < count {
                return self.symbols.get(index + (code - first) as usize).copied();
            }
        }
        None
    }
}

/// Checksum of the decompressed data.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &b in data {
        crc ^= u32::from(b) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 { crc << 1 ^ 0x04c1_1db7 } else { crc << 1 };
        }
    }
    !crc
}

/// `bunzip2(\$data => \$out)`: decompress the first bzip2 stream in some data. `None` if it is
/// damaged or incomplete, or if the result is larger than the limit.
pub fn bunzip2(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let level = match data {
        [b'B', b'Z', b'h', n @ b'1'..=b'9', ..] => usize::from(n - b'0'),
        _ => return None,
    };
    let mut r = BitReader { data, pos: 4, bits: 0, count: 0 };
    let mut out = Vec::new();
    let mut combined = 0u32;
    loop {
        match r.magic()? {
            BLOCK_MAGIC => {}
            END_MAGIC => return (r.read(32)? == combined).then_some(out),
            _ => return None,
        }
        let crc = r.read(32)?;
        let start = out.len();
        read_block(&mut r, level * 100_000, &mut out, limit)?;
        if crc32(&out[start..]) != crc {
            return None;
        }
        combined = combined.rotate_left(1) ^ crc;
    }
}

/// Decompress a block of up to `max` bytes (before the first run-length encoding).
fn read_block(r: &mut BitReader<'_>, max: usize, out: &mut Vec<u8>, limit: usize) -> Option<()> {
    if r.bit()? {
        return None; // (randomized blocks were only written by versions before 0.9.5)
    }
    let origin = r.read(24)? as usize;
    let mut symbols = read_symbols(r)?;
    let tables = read_tables(r, symbols.len() + 2)?;

    // undo the Huffman and second run-length encoding, and move to front
    let end = symbols.len() as u16 + 1;
    let mut block: Vec<u8> = Vec::new();
    let (mut run, mut weight) = (0usize, 1usize);
    let mut groups = tables.selectors.iter();
    'groups: loop {
        let table = tables.huffman.get(usize::from(*groups.next()?))?;
        for _ in 0..GROUP_SIZE {
            let symbol = table.decode(r)?;
            if symbol <= 1 {
                // the length of a run is a number with the digits 1 and 2
                run += weight << symbol;
                weight <<= 1;
                if run > max {
                    return None;
                }
                continue;
            }
            if run > 0 {
                block.resize(block.len() + run, *symbols.first()?);
                (run, weight) = (0, 1);
            }
            if symbol == end {
                break 'groups;
            }
            symbols.get_mut(..usize::from(symbol))?.rotate_right(1);
            block.push(symbols[0]);
            if block.len() > max {
                return None;
            }
        }
    }
    if block.len() > max || origin >= block.len() {
        return None;
    }
    expand_runs(&undo_sort(&block, origin), out, limit)
}

/// Read which bytes are used in a block.
fn read_symbols(r: &mut BitReader<'_>) -> Option<Vec<u8>> {
    let ranges = r.read(16)?;
    let mut symbols = Vec::new();
    for hi in (0..16u8).filter(|i| ranges & (0x8000 >> i) != 0) {
        let used = r.read(16)?;
        symbols.extend((0..16u8).filter(|i| used & (0x8000 >> i) != 0).map(|lo| hi << 4 | lo));
    }
    (!symbols.is_empty()).then_some(symbols)
}

struct Tables {
    huffman: Vec<Huffman>,
    /// Which table is used for each group of symbols
    selectors: Vec<u8>,
}

/// Read the Huffman tables.
fn read_tables(r: &mut BitReader<'_>, symbols: usize) -> Option<Tables> {
    let num_tables = r.read(3)?;
    let num_selectors = r.read(15)?;
    if !(2..=6).contains(&num_tables) || num_selectors == 0 {
        return None;
    }
    let mut order: Vec<u8> = (0..num_tables as u8).collect();
    let mut selectors = Vec::with_capacity(num_selectors as usize);
    for _ in 0..num_selectors {
        let mut n = 0;
        while r.bit()? {
            n += 1;
        }
        order.get_mut(..=n)?.rotate_right(1);
        selectors.push(order[0]);
    }
    let mut huffman = Vec::new();
    for _ in 0..num_tables {
        let mut len = r.read(5)?;
        let mut sizes = Vec::with_capacity(symbols);
        for _ in 0..symbols {
            loop {
                if !(1..=MAX_CODE_LEN as u32).contains(&len) {
                    return None;
                }
                if !r.bit()? {
                    break;
                }
                len = if r.bit()? { len - 1 } else { len + 1 };
            }
            sizes.push(len as u8);
        }
        huffman.push(Huffman::new(&sizes));
    }
    Some(Tables { huffman, selectors })
}

/// Undo the Burrows-Wheeler transform.
fn undo_sort(block: &[u8], origin: usize) -> Vec<u8> {
    let mut starts = [0usize; 256];
    for &b in block {
        starts[usize::from(b)] += 1;
    }
    let mut sum = 0;
    for s in &mut starts {
        sum += std::mem::replace(s, sum);
    }
    let mut next = vec![0u32; block.len()];
    for (i, &b) in block.iter().enumerate() {
        let s = &mut starts[usize::from(b)];
        next[*s] = i as u32;
        *s += 1;
    }
    let mut i = next[origin] as usize;
    let mut text = Vec::with_capacity(block.len());
    for _ in block {
        text.push(block[i]);
        i = next[i] as usize;
    }
    text
}

/// Undo the first run-length encoding: 4 equal bytes are followed by the number of times
/// that the byte is repeated.
fn expand_runs(text: &[u8], out: &mut Vec<u8>, limit: usize) -> Option<()> {
    let mut same = 0;
    let mut last = None;
    for &b in text {
        if same == 4 {
            out.resize(out.len() + usize::from(b), last.unwrap_or(0));
            same = 0;
            last = None;
        } else {
            same = if last == Some(b) { same + 1 } else { 1 };
            last = Some(b);
            out.push(b);
        }
        if out.len() > limit {
            return None;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn small_streams() {
        let text = hex("425a6839314159265359e08594e0000007d9800010400010003664c410200021923234c6a10000374ec2f27a28b0956502b17c5dc914e1424382165380");
        assert_eq!(bunzip2(&text, 100).unwrap(), b"hello hello hello bzip2 data\n");
        assert_eq!(bunzip2(&text, 10), None);
        assert_eq!(bunzip2(&text[..text.len() - 1], 100), None);
        assert_eq!(bunzip2(&[&text[..], b"garbage"].concat(), 100).unwrap().len(), 29);
        assert_eq!(bunzip2(&hex("425a683917724538509000000000"), 100).unwrap(), b"");
        // (the last bits are padding)
        for i in 0..text.len() - 1 {
            let mut damaged = text.clone();
            damaged[i] ^= 0x10;
            assert_eq!(bunzip2(&damaged, 100), None, "{i}");
        }
    }

    #[test]
    fn runs() {
        let mut want = Vec::new();
        for (b, n) in [(b'a', 3), (b'b', 4), (b'c', 5), (b'd', 259), (b'e', 260), (b'f', 1000)] {
            want.resize(want.len() + n, b);
        }
        assert_eq!(bunzip2(&hex(
            "425a6839314159265359ae80462d0000024101e0003f0000800008200031003023d53d4f24c9d92f3d50e32ecdc461d6843d288d1f177245385090ae80462d"
        ), 10_000).unwrap(), want);
    }
}
