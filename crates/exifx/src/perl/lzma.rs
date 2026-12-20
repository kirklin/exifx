// SPDX-License-Identifier: GPL-3.0-or-later
//! `Compress::Raw::Lzma`: decompression of raw LZMA data, which is needed for 7z archives.
//!
//! This Perl module is optional, and ExifTool prints a warning if it isn't installed. exifx
//! always does what ExifTool does when it is.

/// Number of literal contexts (`lc`), position bits for literals (`lp`) and for other
/// symbols (`pb`). These are the default values, which ExifTool always uses.
const LC: u32 = 3;
const LP: u32 = 0;
const PB: u32 = 2;
const DICT_SIZE: usize = 1 << 23;

const PROB_INIT: u16 = 1 << 10;
const STATES: usize = 12;
const POS_STATES: usize = 1 << PB;
/// Matches are at least this long.
const MIN_LEN: usize = 2;
/// Distances from this slot consist of a slot and direct bits, or a slot, direct bits and
/// four "aligned" bits, instead of only a slot.
const FIRST_MODEL_SLOT: u32 = 4;
const FIRST_ALIGNED_SLOT: u32 = 14;

/// Reads bits with adaptive probabilities. All functions return `None` at the end of the data.
struct RangeDecoder<'a> {
    input: std::slice::Iter<'a, u8>,
    range: u32,
    code: u32,
}

impl<'a> RangeDecoder<'a> {
    fn new(input: &'a [u8]) -> Option<RangeDecoder<'a>> {
        // (the first byte is always 0)
        let (&[0, a, b, c, d], rest) = input.split_first_chunk()? else { return None };
        Some(RangeDecoder { input: rest.iter(), range: u32::MAX, code: u32::from_be_bytes([a, b, c, d]) })
    }

    fn normalize(&mut self) -> Option<()> {
        if self.range < 1 << 24 {
            self.code = self.code << 8 | u32::from(*self.input.next()?);
            self.range <<= 8;
        }
        Some(())
    }

    fn bit(&mut self, prob: &mut u16) -> Option<u32> {
        self.normalize()?;
        let bound = (self.range >> 11) * u32::from(*prob);
        Some(if self.code < bound {
            self.range = bound;
            *prob += ((1 << 11) - *prob) >> 5;
            0
        } else {
            self.range -= bound;
            self.code -= bound;
            *prob -= *prob >> 5;
            1
        })
    }

    /// Bits that all have the same probability
    fn direct_bits(&mut self, count: u32) -> Option<u32> {
        let mut n = 0;
        for _ in 0..count {
            self.normalize()?;
            self.range >>= 1;
            let bit = u32::from(self.code >= self.range);
            self.code -= self.range * bit;
            n = n << 1 | bit;
        }
        Some(n)
    }

    /// Number with the highest bit first. There is a probability for each combination of the
    /// bits before (the first one isn't used).
    fn tree<const N: usize>(&mut self, probs: &mut [u16; N]) -> Option<u32> {
        let mut n = 1;
        while n < N {
            n = n << 1 | self.bit(&mut probs[n])? as usize;
        }
        Some((n - N) as u32)
    }

    /// Number with the lowest bit first
    fn reverse_tree(&mut self, probs: &mut [u16], count: u32) -> Option<u32> {
        let (mut node, mut n) = (1, 0);
        for i in 0..count {
            let bit = self.bit(&mut probs[node])?;
            node = node << 1 | bit as usize;
            n |= bit << i;
        }
        Some(n)
    }
}

/// Probabilities for the length of a match
struct LenDecoder {
    choice: [u16; 2],
    low: [[u16; 8]; POS_STATES],
    mid: [[u16; 8]; POS_STATES],
    high: [u16; 256],
}

impl LenDecoder {
    fn new() -> LenDecoder {
        LenDecoder {
            choice: [PROB_INIT; 2],
            low: [[PROB_INIT; 8]; POS_STATES],
            mid: [[PROB_INIT; 8]; POS_STATES],
            high: [PROB_INIT; 256],
        }
    }

    fn read(&mut self, rc: &mut RangeDecoder, pos_state: usize) -> Option<usize> {
        let n = if rc.bit(&mut self.choice[0])? == 0 {
            rc.tree(&mut self.low[pos_state])?
        } else if rc.bit(&mut self.choice[1])? == 0 {
            8 + rc.tree(&mut self.mid[pos_state])?
        } else {
            16 + rc.tree(&mut self.high)?
        };
        Some(n as usize + MIN_LEN)
    }
}

/// Probabilities for everything except lengths
struct Probs {
    literal: Vec<[u16; 0x300]>,
    is_match: [[u16; POS_STATES]; STATES],
    is_rep: [u16; STATES],
    is_rep0: [u16; STATES],
    is_rep1: [u16; STATES],
    is_rep2: [u16; STATES],
    is_rep0_long: [[u16; POS_STATES]; STATES],
    slot: [[u16; 64]; 4],
    /// For distances without aligned bits: a tree for each slot
    special: [[u16; 32]; FIRST_ALIGNED_SLOT as usize],
    align: [u16; 16],
}

struct Decoder<'a> {
    rc: RangeDecoder<'a>,
    probs: Box<Probs>,
    match_len: LenDecoder,
    rep_len: LenDecoder,
    /// What the last symbols were
    state: usize,
    /// The last four distances
    reps: [usize; 4],
    out: Vec<u8>,
}

/// Decompress raw LZMA data with the default parameters. The size of the result isn't known,
/// so this continues until the end of the data or an error, or until there are at least `max`
/// bytes. (There may be a few additional bytes at the end if the size is smaller than this.)
pub fn decode_raw(data: &[u8], max: usize) -> Vec<u8> {
    let Some(rc) = RangeDecoder::new(data) else { return Vec::new() };
    let p = PROB_INIT;
    let mut decoder = Decoder {
        rc,
        probs: Box::new(Probs {
            literal: vec![[p; 0x300]; 1 << (LC + LP)],
            is_match: [[p; POS_STATES]; STATES],
            is_rep: [p; STATES],
            is_rep0: [p; STATES],
            is_rep1: [p; STATES],
            is_rep2: [p; STATES],
            is_rep0_long: [[p; POS_STATES]; STATES],
            slot: [[p; 64]; 4],
            special: [[p; 32]; FIRST_ALIGNED_SLOT as usize],
            align: [p; 16],
        }),
        match_len: LenDecoder::new(),
        rep_len: LenDecoder::new(),
        state: 0,
        reps: [0; 4],
        out: Vec::new(),
    };
    while decoder.out.len() < max && decoder.symbol().is_some() {}
    decoder.out
}

impl Decoder<'_> {
    /// Decode a literal or a match.
    fn symbol(&mut self) -> Option<()> {
        let pos_state = self.out.len() % POS_STATES;
        let (rc, probs, state) = (&mut self.rc, &mut self.probs, self.state);
        if rc.bit(&mut probs.is_match[state][pos_state])? == 0 {
            return self.literal();
        }
        if rc.bit(&mut probs.is_rep[state])? == 0 {
            // a new distance
            let len = self.match_len.read(rc, pos_state)?;
            let distance = self.distance(len)?;
            self.reps.rotate_right(1);
            self.reps[0] = distance;
            self.state = if state < 7 { 7 } else { 10 };
            return self.copy(len);
        }
        // one of the last distances
        if rc.bit(&mut probs.is_rep0[state])? == 0 {
            if rc.bit(&mut probs.is_rep0_long[state][pos_state])? == 0 {
                self.state = if state < 7 { 9 } else { 11 };
                return self.copy(1);
            }
        } else {
            let n = if rc.bit(&mut probs.is_rep1[state])? == 0 {
                1
            } else {
                2 + rc.bit(&mut probs.is_rep2[state])? as usize
            };
            self.reps[..=n].rotate_right(1);
        }
        let len = self.rep_len.read(rc, pos_state)?;
        self.state = if state < 7 { 8 } else { 11 };
        self.copy(len)
    }

    fn literal(&mut self) -> Option<()> {
        // the context is the end of the byte before
        let last = self.out.last().copied().unwrap_or(0);
        let probs = &mut self.probs.literal[usize::from(last >> (8 - LC))];
        let mut n = 1;
        if self.state >= 7 {
            // after a match, compare with the byte that would continue it
            let mut match_byte = usize::from(self.out.len().checked_sub(self.reps[0] + 1).map(|i| self.out[i])?);
            while n < 0x100 {
                match_byte <<= 1;
                let match_bit = match_byte & 0x100;
                let bit = self.rc.bit(&mut probs[0x100 + match_bit + n])? as usize;
                n = n << 1 | bit;
                if bit != match_bit >> 8 {
                    break;
                }
            }
        }
        while n < 0x100 {
            n = n << 1 | self.rc.bit(&mut probs[n])? as usize;
        }
        self.out.push(n as u8);
        self.state = match self.state {
            0..=3 => 0,
            s @ 4..=9 => s - 3,
            s => s - 6,
        };
        Some(())
    }

    fn distance(&mut self, len: usize) -> Option<usize> {
        let slot = self.rc.tree(&mut self.probs.slot[(len - MIN_LEN).min(3)])?;
        if slot < FIRST_MODEL_SLOT {
            return Some(slot as usize);
        }
        let bits = (slot >> 1) - 1;
        let base = (2 | (slot & 1)) << bits;
        Some(if slot < FIRST_ALIGNED_SLOT {
            base + self.rc.reverse_tree(&mut self.probs.special[slot as usize], bits)?
        } else {
            let high = self.rc.direct_bits(bits - 4)? << 4;
            // (the largest distance is an end marker, which copy() takes for an error)
            base + (high | self.rc.reverse_tree(&mut self.probs.align, 4)?)
        } as usize)
    }

    /// Repeat bytes from the last distance.
    fn copy(&mut self, len: usize) -> Option<()> {
        let distance = self.reps[0] + 1;
        if distance > self.out.len().min(DICT_SIZE) {
            return None; // damaged
        }
        let start = self.out.len() - distance;
        for i in start..start + len {
            self.out.push(self.out[i]);
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text and other data with repetitions
    fn sample(len: usize) -> Vec<u8> {
        let mut x: u32 = 1;
        let mut out: Vec<u8> = Vec::new();
        while out.len() < len {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345) & 0x7fff_ffff;
            let r = (x >> 16) as usize;
            match r % 7 {
                0..=2 if out.len() > 20 => {
                    let distance = (r >> 3) % out.len().min(5000) + 1;
                    for _ in 0..(r >> 5) % 40 + 1 {
                        out.push(out[out.len() - distance]);
                    }
                }
                3 => out.extend(b"exifx "),
                4 => out.push((r >> 7) as u8),
                _ => out.push(b'a' + (r >> 7) as u8 % 26),
            }
        }
        out
    }

    /// `lzma.compress(sample(600), format=lzma.FORMAT_RAW, filters=[{"id": lzma.FILTER_LZMA1}])`
    /// in Python
    const COMPRESSED: &str = "00329e0955e56468dd828de028a286305cc83ed8134493503a7447b690403e17403cddabaaac65\
        2353fbf3c30e48b3322fb40d226f9a2125e22ebf44ef2c3a8b0c7e5aa918e3458966c7f56a5fbfe97e31c16904caa3d830ce71bf\
        bfb52cee2b9c289fb892f548625c1dd8cb6a2d620286ae95d001099a5499dafba7f219f7184229fffd2f19f9";

    #[test]
    fn decode() {
        let digits = COMPRESSED.as_bytes().as_chunks::<2>().0;
        let hex = |d: &[u8; 2]| u8::from_str_radix(std::str::from_utf8(d).unwrap(), 16).unwrap();
        let data: Vec<u8> = digits.iter().map(hex).collect();
        let want = sample(600);
        assert_eq!(decode_raw(&data, usize::MAX), want);
        // incomplete data gives the first part, and damaged data ends sooner or later
        let part = decode_raw(&data[..60], usize::MAX);
        assert!(part.len() > 100 && want.starts_with(&part));
        assert!(decode_raw(&data, 100).len() < 100 + 273);
        for i in 0..data.len() {
            let mut bad = data.clone();
            bad[i] ^= 0x55;
            decode_raw(&bad, 10000);
        }
        assert!(decode_raw(b"", 10).is_empty());
        assert!(decode_raw(b"\x01abcdefghi", 10).is_empty());
    }
}
