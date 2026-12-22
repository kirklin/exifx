// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `BZZ.pm`: decompression of BZZ data in DjVu images.
//!
//! The code is based on ZPCodec and BSByteStream of DjVuLibre 3.5.21, which are covered
//! by the GNU General Public License.

use crate::pdata;
use crate::perl::PStr;

crate::subs! { "Image::ExifTool::BZZ" =>
    Val FREQMAX = |_, _| (FREQMAX as i64).into();
    Val CTXIDS = |_, _| (CTXIDS as i64).into();
    Val MAXBLOCK = |_, _| MAXBLOCK.into();
}

/// Number of characters whose frequencies are counted
///
/// @perl Image::ExifTool::BZZ::FREQMAX
const FREQMAX: usize = 4;
/// Number of contexts that depend on the previous character
///
/// @perl Image::ExifTool::BZZ::CTXIDS
const CTXIDS: usize = 3;
/// Largest block in KB
///
/// @perl Image::ExifTool::BZZ::MAXBLOCK
const MAXBLOCK: i64 = 4096;

/// Adaptive binary arithmetic decoder (the "ZP-Coder").
struct Bzz<'a> {
    data: &'a [u8],
    pos: usize,
    /// Number of leading 1 bits of each byte
    ffzt: [i64; 256],
    // state transitions of the contexts: probability, threshold, next state up and down
    p: Vec<i64>,
    m: Vec<i64>,
    up: Vec<u8>,
    dn: Vec<u8>,
    a: i64,
    code: i64,
    fence: i64,
    buffer: i64,
    /// Number of bits in the buffer
    scount: i64,
    /// Number of bytes that may be read after the end of the data
    delay: i64,
    /// The data ended too early.
    truncated: bool,
}

/// One of the tables of the decoder.
fn table(node: crate::data::Node) -> Vec<i64> {
    node.items().map(|n| n.to_int()).collect()
}

impl<'a> Bzz<'a> {
    /// @perl Image::ExifTool::BZZ::new, Image::ExifTool::BZZ::Init
    fn new(data: &'a [u8]) -> Bzz<'a> {
        // create machine independent ffz table
        let ffzt = std::array::from_fn(|i| i64::from((i as u8).leading_ones()));
        let bytes = |v: Vec<i64>| v.into_iter().map(|n| n as u8).collect();
        // read first 16 bits of code
        let (code, pos) = match data {
            [a, b, ..] => (i64::from(*a) << 8 | i64::from(*b), 2),
            [a] => (i64::from(*a) << 8 | 0xff, 1),
            [] => (0xffff, 0),
        };
        Bzz {
            data,
            pos,
            ffzt,
            p: table(pdata!("@BZZ.pm/default_ztable_p")),
            m: table(pdata!("@BZZ.pm/default_ztable_m")),
            up: bytes(table(pdata!("@BZZ.pm/default_ztable_up"))),
            dn: bytes(table(pdata!("@BZZ.pm/default_ztable_dn"))),
            a: 0,
            code,
            fence: code.min(0x7fff), // compute initial fence
            buffer: 0,
            scount: 0,
            delay: 25,
            truncated: false,
        }
    }

    /// Decode a bit with an adaptive context.
    ///
    /// @perl Image::ExifTool::BZZ::decoder
    fn decode(&mut self, ctx: &mut u8) -> i64 {
        let z = self.a + self.p[usize::from(*ctx)];
        if z <= self.fence {
            self.a = z;
            return i64::from(*ctx & 1);
        }
        self.decode_sub(z, Some(ctx))
    }

    /// Decode a bit without a context.
    fn decode_plain(&mut self) -> i64 {
        self.decode_sub(0x8000 + (self.a >> 1), None)
    }

    /// Decode an integer with a number of bits. It has an additional leading 1.
    fn decode_int(&mut self, bits: u32, mut bit: impl FnMut(&mut Self, usize) -> i64) -> i64 {
        let mut n = 1i64;
        while n < 1 << bits {
            n = n << 1 | bit(self, n as usize);
        }
        n
    }

    /// @perl Image::ExifTool::BZZ::decode_sub
    fn decode_sub(&mut self, mut z: i64, mut ctx: Option<&mut u8>) -> i64 {
        // ensure that we have at least 16 bits of encoded data available
        if self.scount < 16 {
            // preload byte by byte until we have at least 24 bits
            while self.scount <= 24 {
                let byte = match self.data.get(self.pos) {
                    Some(&b) => {
                        self.pos += 1;
                        i64::from(b)
                    }
                    None => {
                        self.delay -= 1;
                        if self.delay < 1 {
                            self.truncated = true;
                            return 0;
                        }
                        0xff
                    }
                };
                self.buffer = self.buffer << 8 | byte;
                self.scount += 8;
            }
        }
        // save bit
        let mut a = self.a;
        let mut bit = 0;
        if let Some(ctx) = &ctx {
            bit = i64::from(**ctx & 1);
            // avoid interval reversion
            z = z.min(0x6000 + ((z + a) >> 2));
        }
        // test MPS/LPS (more or less probable symbol)
        let mut code = self.code;
        if z > code {
            bit ^= 1;
            // LPS branch
            z = 0x10000 - z;
            a += z;
            code += z;
            // LPS adaptation
            if let Some(ctx) = &mut ctx {
                **ctx = self.dn[usize::from(**ctx)];
            }
            // LPS renormalization
            let shift = if a >= 0xff00 {
                self.ffzt[(a & 0xff) as usize] + 8
            } else {
                self.ffzt[(a >> 8 & 0xff) as usize]
            };
            self.scount -= shift;
            self.a = a << shift & 0xffff;
            code = code << shift & 0xffff | self.buffer >> self.scount & ((1 << shift) - 1);
        } else {
            // MPS adaptation
            if let Some(ctx) = &mut ctx {
                if a >= self.m[usize::from(**ctx)] {
                    **ctx = self.up[usize::from(**ctx)];
                }
            }
            // MPS renormalization
            self.scount -= 1;
            self.a = z << 1 & 0xffff;
            code = code << 1 & 0xffff | self.buffer >> self.scount & 1;
        }
        // adjust fence and save new code
        self.fence = if code >= 0x8000 { 0x7fff } else { code };
        self.code = code;
        bit
    }
}

/// Decode the characters of a block, which are sorted (Burrows-Wheeler transform) and
/// encoded by their position in a list of recently used characters (move to front).
/// Returns them with the position of the end marker, or `None` if the data is damaged.
fn decode_block(z: &mut Bzz<'_>, size: usize) -> Option<(Vec<u8>, usize)> {
    // decode estimation speed
    let mut fshift = 0;
    if z.decode_plain() != 0 {
        fshift += 1;
        if z.decode_plain() != 0 {
            fshift += 1;
        }
    }
    // prepare quasi MTF
    let mut mtf: Vec<u8> = (0..=255).collect();
    let mut freq = [0i64; FREQMAX];
    let mut fadd = 4i64;
    let mut mtfno = 3usize;
    let mut marker = None;
    let mut ctx = [0u8; 300];
    let mut dat = vec![0u8; size];
    for (i, out) in dat.iter_mut().enumerate() {
        if z.truncated {
            return None;
        }
        let Some(n) = decode_mtf_index(z, &mut ctx, mtfno) else {
            mtfno = 256;
            marker = Some(i);
            continue; // no rotation necessary
        };
        mtfno = n;
        let c = mtf[mtfno];
        *out = c;
        // rotate mtf according to empirical frequencies, which are adjusted for overflow
        fadd += fadd >> fshift;
        if fadd > 0x1000_0000 {
            fadd >>= 24;
            for f in &mut freq {
                *f >>= 24;
            }
        }
        // relocate new char according to new freq
        let fc = fadd + freq.get(mtfno).copied().unwrap_or(0);
        let mut k = mtfno;
        while k >= FREQMAX {
            mtf[k] = mtf[k - 1];
            k -= 1;
        }
        while k > 0 && fc >= freq[k - 1] {
            mtf[k] = mtf[k - 1];
            freq[k] = freq[k - 1];
            k -= 1;
        }
        mtf[k] = c;
        freq[k] = fc;
    }
    let marker = marker.filter(|&m| m >= 1 && !z.truncated)?;
    Some((dat, marker))
}

/// Decode a position in the list of characters. `None` for the end marker. The context
/// depends on the previous position.
fn decode_mtf_index(z: &mut Bzz<'_>, ctx: &mut [u8; 300], previous: usize) -> Option<usize> {
    let id = previous.min(CTXIDS - 1);
    // the first two positions have their own contexts
    for i in 0..2 {
        if z.decode(&mut ctx[i * CTXIDS + id]) != 0 {
            return Some(i);
        }
    }
    let mut cp = 2 * CTXIDS;
    for bits in 1..8 {
        if z.decode(&mut ctx[cp]) != 0 {
            // (the leading 1 of the integer is the first position with this number of bits)
            return Some(z.decode_int(bits, |z, n| z.decode(&mut ctx[cp + n])) as usize);
        }
        cp += 1 << bits;
    }
    None
}

/// `Decode($data)`: decompress BZZ data. `None` if it is damaged.
///
/// @perl Image::ExifTool::BZZ::Decode
pub fn decode(data: &[u8]) -> Option<PStr> {
    let mut z = Bzz::new(data);
    // decode block size
    let size = z.decode_int(24, |z, _| z.decode_plain()) - (1 << 24);
    z.truncated = false; // (an early end of the data isn't an error yet)
    if size == 0 {
        return Some(PStr::EMPTY);
    }
    if size > MAXBLOCK * 1024 {
        return None;
    }
    let size = size as usize;
    let (dat, marker) = decode_block(&mut z, size)?;
    Some(undo_sort(&dat, marker)?.into())
}

/// Reconstruct the text from its sorted characters.
fn undo_sort(sorted: &[u8], marker: usize) -> Option<Vec<u8>> {
    // number each character among those with the same value
    let mut count = [0usize; 256];
    let mut posn = Vec::with_capacity(sorted.len());
    for (i, &c) in sorted.iter().enumerate() {
        if i == marker {
            posn.push((0u8, 0usize)); // (initialize marker entry just to be safe)
            continue;
        }
        let n = &mut count[usize::from(c)];
        posn.push((c, *n & 0xff_ffff));
        *n += 1;
    }
    // compute sorted char positions
    let mut last = 1;
    for c in &mut count {
        last += std::mem::replace(c, last);
    }
    // undo the sort transform
    let mut text = vec![0u8; sorted.len() - 1];
    let mut i = 0;
    for out in text.iter_mut().rev() {
        let (c, n) = posn.get(i).copied().unwrap_or_default();
        *out = c;
        i = count[usize::from(c)] + n;
    }
    // final check
    (i == marker).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_data() {
        // (values from Perl)
        assert_eq!(decode(b"").unwrap(), "");
        assert_eq!(decode(b"\xff\xff").unwrap(), "");
        assert_eq!(decode(b"\xff\xff\xf7").unwrap(), &[0; 7]);
        assert_eq!(decode(b"\0\0"), None);
        assert_eq!(decode(&[0; 22]), None);
    }
}
