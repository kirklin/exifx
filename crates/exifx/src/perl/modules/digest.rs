// SPDX-License-Identifier: GPL-3.0-or-later
//! Checksums: `Digest::MD5` and `Digest::SHA`.
//!
//! An object of these classes is a reference to a string with the state of its checksum.

use super::base64::encode_base64;
use super::{new_object, object_value, set_object_value};
use crate::engine::registry::{SubDef, SubFn};
use crate::perl::interp::{result, Interp, NativeFn, Out, Want, R};
use crate::perl::io::FileHandle;
use crate::perl::{objects, PStr, Sv};
use sha2::digest::generic_array::GenericArray;

library! {
    "Digest::MD5::new" ("xclass") |it, a, _| {
        if a[0].is_ref() {
            set_md5(it, &a[0], &Md5::new())?;
            return result::value(a[0].clone());
        }
        let class = it.pv(&a[0])?;
        result::value(new_object(&class, Md5::new().to_bytes()))
    };
    "Digest::MD5::clone" ("self") |it, a, _| {
        let state = md5_of(it, &a[0])?;
        let class = objects::class_of(&a[0]).unwrap_or_default();
        result::value(new_object(&class, state.to_bytes()))
    };
    "Digest::MD5::DESTROY" ("context") |_, _, _| Ok(Out::Void);
    "Digest::MD5::add" ("self, ...") |it, a, _| {
        let mut state = md5_of(it, &a[0])?;
        for v in &a[1..] {
            state.update(&it.pv_bytes(v)?);
        }
        set_md5(it, &a[0], &state)?;
        result::value(a[0].clone())
    };
    "Digest::MD5::addfile" ("self, fh") |it, a, _| {
        let mut state = md5_of(it, &a[0])?;
        let Some(file) = it.open_file_argument(&a[1])? else { return Err(it.error("No filehandle passed")) };
        while let Some(data) = next_block(it, &file)? {
            state.update(&data);
        }
        if file.has_failed() {
            return Err(it.error("Reading from filehandle failed"));
        }
        set_md5(it, &a[0], &state)?;
        result::value(a[0].clone())
    };
    "Digest::MD5::digest" ("context") |it, a, _| md5_result(it, &a[0], Form::Binary);
    "Digest::MD5::hexdigest" ("context") |it, a, _| md5_result(it, &a[0], Form::Hex);
    "Digest::MD5::b64digest" ("context") |it, a, _| md5_result(it, &a[0], Form::Base64);
    "Digest::MD5::context" ("ctx, ...") |it, a, want| md5_context(it, a, want);
    "Digest::MD5::md5" ("...") |it, a, _| md5(it, a, "md5", Form::Binary);
    "Digest::MD5::md5_hex" ("...") |it, a, _| md5(it, a, "md5_hex", Form::Hex);
    "Digest::MD5::md5_base64" ("...") |it, a, _| md5(it, a, "md5_base64", Form::Base64);

    "Digest::SHA::newSHA" ("classname, alg") |it, a, _| {
        let (class, alg) = (it.pv(&a[0])?, it.iv(&a[1])?);
        result::value(Sha::new(alg).map_or(Sv::Undef, |s| new_object(&class, s.to_bytes())))
    };
    "Digest::SHA::shainit" ("s, alg") |it, a, _| {
        let new = Sha::new(it.iv(&a[1])?).filter(|_| sha_of(&a[0]).is_some());
        if let Some(s) = &new {
            set_object_value(&a[0], s.to_bytes());
        }
        result::value(i64::from(new.is_some()))
    };
    "Digest::SHA::sharewind" ("s") |_, a, _| {
        if let Some(s) = sha_of(&a[0]).and_then(|s| Sha::new(s.alg)) {
            set_object_value(&a[0], s.to_bytes());
        }
        Ok(Out::Void)
    };
    "Digest::SHA::shawrite" ("bitstr, bitcnt, s") |it, a, _| {
        let (data, bits) = (it.pv(&a[0])?, it.iv(&a[1])? as u64);
        let Some(mut s) = sha_of(&a[2]) else { return result::value(0) };
        let bits = bits.min(data.len() as u64 * 8);
        s.update(&data, bits);
        set_object_value(&a[2], s.to_bytes());
        result::value(bits as i64)
    };
    "Digest::SHA::clone" ("self") |_, a, _| {
        let Some(s) = sha_of(&a[0]) else { return result::value(Sv::Undef) };
        result::value(new_object(&objects::class_of(&a[0]).unwrap_or_default(), s.to_bytes()))
    };
    "Digest::SHA::DESTROY" ("s") |_, _, _| Ok(Out::Void);
    "Digest::SHA::hashsize" ("self") |_, a, _| {
        result::value(sha_of(&a[0]).map_or(Sv::Undef, |s| ((s.digest_len() * 8) as i64).into()))
    };
    "Digest::SHA::algorithm" ("self") |_, a, _| result::value(sha_of(&a[0]).map_or(Sv::Undef, |s| s.alg.into()));
    "Digest::SHA::add" ("self, ...") |it, a, _| {
        let Some(mut s) = sha_of(&a[0]) else { return result::list(Vec::new()) };
        for v in &a[1..] {
            let data = it.pv_bytes(v)?;
            s.update(&data, data.len() as u64 * 8);
        }
        set_object_value(&a[0], s.to_bytes());
        result::value(a[0].clone())
    };
    "Digest::SHA::digest" ("self") |_, a, _| sha_result(&a[0], Form::Binary);
    "Digest::SHA::hexdigest" ("self") |_, a, _| sha_result(&a[0], Form::Hex);
    "Digest::SHA::b64digest" ("self") |_, a, _| sha_result(&a[0], Form::Base64);
    "Digest::SHA::_getstate" ("self") |_, a, _| {
        result::value(sha_of(&a[0]).map_or(Sv::Undef, |s| PStr::from(&s.to_bytes()[4..]).into()))
    };
    "Digest::SHA::_putstate" ("self, packed_state") |it, a, _| {
        let Some(s) = sha_of(&a[0]) else { return result::value(Sv::Undef) };
        let state = it.pv(&a[1])?;
        let new = Sha::from_bytes(&[&(s.alg as u32).to_be_bytes(), &state[..]].concat());
        let Some(new) = new else { return result::value(Sv::Undef) };
        set_object_value(&a[0], new.to_bytes());
        result::value(a[0].clone())
    };
    "Digest::SHA::_addfilebin" ("self, f") |it, a, _| add_file(it, a, false);
    "Digest::SHA::_addfileuniv" ("self, f") |it, a, _| add_file(it, a, true);
}

/// The functions of the algorithms: `sha1`, `sha1_hex`, `sha1_base64`, `hmac_sha1` and so on.
macro_rules! algorithms {
    (@row $prefix:literal $name:literal $suffix:literal $f:ident $alg:literal $form:ident) => {
        SubDef::new(
            concat!("Digest::SHA::", $prefix, $name, $suffix),
            SubFn::Native(NativeFn::new("...", |it, a, _| $f(it, a, $alg, Form::$form))),
        )
    };
    ($( $name:literal $alg:literal; )*) => {
        pub static ALGORITHMS: &[SubDef] = &[ $(
            algorithms!(@row "" $name "" sha $alg Binary),
            algorithms!(@row "" $name "_hex" sha $alg Hex),
            algorithms!(@row "" $name "_base64" sha $alg Base64),
            algorithms!(@row "hmac_" $name "" hmac $alg Binary),
            algorithms!(@row "hmac_" $name "_hex" hmac $alg Hex),
            algorithms!(@row "hmac_" $name "_base64" hmac $alg Base64),
        )* ];
    };
}

algorithms! {
    "sha1" 1;
    "sha224" 224;
    "sha256" 256;
    "sha384" 384;
    "sha512" 512;
    "sha512224" 512_224;
    "sha512256" 512_256;
}

/// How much is read from a file at once.
const BUFFER: usize = 65536;

/// The form of a result.
#[derive(Clone, Copy)]
enum Form {
    Binary,
    Hex,
    Base64,
}

impl Form {
    fn show(self, digest: &[u8]) -> R<Out> {
        result::value(match self {
            Form::Binary => PStr::from(digest),
            Form::Hex => digest.iter().map(|b| format!("{b:02x}")).collect::<String>().into(),
            Form::Base64 => {
                let mut text = encode_base64(digest, b"");
                text.truncate(text.iter().take_while(|&&c| c != b'=').count());
                text.into()
            }
        })
    }
}

/// The state of an MD5 checksum (RFC 1321): complete blocks are a part of `state` already.
struct Md5 {
    state: [u32; 4],
    len: u64,
    rest: Vec<u8>,
}

impl Md5 {
    fn new() -> Md5 {
        Md5 { state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476], len: 0, rest: Vec::new() }
    }

    fn from_bytes(b: &[u8]) -> Option<Md5> {
        let (state, b) = b.split_first_chunk::<16>()?;
        let (len, rest) = b.split_first_chunk::<8>()?;
        Some(Md5 { state: words(state), len: u64::from_le_bytes(*len), rest: rest.to_vec() })
    }

    fn state_bytes(&self) -> Vec<u8> {
        self.state.iter().flat_map(|s| s.to_le_bytes()).collect()
    }

    fn to_bytes(&self) -> PStr {
        [&self.state_bytes(), &self.len.to_le_bytes()[..], &self.rest].concat().into()
    }

    fn update(&mut self, data: &[u8]) {
        self.len = self.len.wrapping_add(data.len() as u64);
        self.rest.extend_from_slice(data);
        let (blocks, rest) = self.rest.as_chunks::<64>();
        blocks.iter().for_each(|b| md5_block(&mut self.state, b));
        self.rest = rest.to_vec();
    }

    fn finish(mut self) -> Vec<u8> {
        let bits = self.len.wrapping_mul(8);
        self.update(&[0x80]);
        let zeros = (64 + 56 - self.rest.len()) % 64;
        self.update(&vec![0; zeros]);
        self.update(&bits.to_le_bytes());
        self.state_bytes()
    }
}

fn words<const N: usize, const W: usize>(b: &[u8; N]) -> [u32; W] {
    let mut out = [0; W];
    for (w, b) in out.iter_mut().zip(b.as_chunks::<4>().0) {
        *w = u32::from_le_bytes(*b);
    }
    out
}

fn md5_block(state: &mut [u32; 4], block: &[u8; 64]) {
    const SHIFTS: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let data: [u32; 16] = words(block);
    let [mut a, mut b, mut c, mut d] = *state;
    for i in 0..64 {
        let (f, k) = match i / 16 {
            0 => (b & c | !b & d, i),
            1 => (d & b | !d & c, 5 * i + 1),
            2 => (b ^ c ^ d, 3 * i + 5),
            _ => (c ^ (b | !d), 7 * i),
        };
        let constant = (((i + 1) as f64).sin().abs() * 4_294_967_296.0) as u32;
        let sum = a.wrapping_add(f).wrapping_add(constant).wrapping_add(data[k % 16]);
        (a, d, c, b) = (d, c, b, b.wrapping_add(sum.rotate_left(SHIFTS[i / 16][i % 4])));
    }
    for (s, v) in state.iter_mut().zip([a, b, c, d]) {
        *s = s.wrapping_add(v);
    }
}

fn md5_of(it: &Interp, v: &Sv) -> R<Md5> {
    if !v.is_ref() || !objects::class_of(v).is_some_and(|c| objects::is_a(&c, b"Digest::MD5")) {
        return Err(it.error("Not a reference to a Digest::MD5 object"));
    }
    object_value(v).and_then(|s| Md5::from_bytes(&s)).ok_or_else(|| it.error("Failed to get MD5_CTX pointer"))
}

fn set_md5(it: &Interp, v: &Sv, state: &Md5) -> R<()> {
    md5_of(it, v)?;
    set_object_value(v, state.to_bytes());
    Ok(())
}

fn md5_result(it: &mut Interp, v: &Sv, form: Form) -> R<Out> {
    let digest = md5_of(it, v)?.finish();
    set_md5(it, v, &Md5::new())?;
    form.show(&digest)
}

/// `$md5->context`: get or set the number of blocks, the state and the rest of the data.
fn md5_context(it: &mut Interp, a: &mut [Sv], _: Want) -> R<Out> {
    let mut md5 = md5_of(it, &a[0])?;
    match a.len() {
        1 => {
            let mut list = vec![Sv::Int((md5.len / 64) as i64), md5.state_bytes().into()];
            if !md5.rest.is_empty() {
                list.push(md5.rest.into());
            }
            result::list(list)
        }
        2 => result::list(Vec::new()),
        n => {
            let (blocks, state) = (it.iv(&a[1])?, it.pv(&a[2])?);
            let mut bytes = state.to_vec();
            bytes.resize(16, 0);
            md5 = Md5 { state: words(bytes.first_chunk::<16>().unwrap_or(&[0; 16])), len: blocks as u64 * 64, rest: Vec::new() };
            if n == 4 {
                md5.update(&it.pv(&a[3])?);
            }
            set_md5(it, &a[0], &md5)?;
            result::value(a[0].clone())
        }
    }
}

fn md5(it: &mut Interp, a: &[Sv], name: &str, form: Form) -> R<Out> {
    let is_object = |v: &Sv| v.is_ref() && objects::class_of(v).is_some_and(|c| *c == b"Digest::MD5"[..]);
    let mistake = match a {
        [v] if is_object(v) => Some("probably called as method"),
        [v] if v.is_ref() => Some("called with reference argument"),
        [v, _, ..] if v.str_eq("Digest::MD5") => Some("probably called as class method"),
        [v, _, ..] if is_object(v) => Some("probably called as method"),
        _ => None,
    };
    if let Some(m) = mistake.filter(|_| it.warns_about("syntax")) {
        it.warning(format!("&Digest::MD5::{name} function {m}"))?;
    }
    let mut md5 = Md5::new();
    for v in a {
        md5.update(&it.pv_bytes(v)?);
    }
    form.show(&md5.finish())
}

/// The state of a checksum of the SHA family. The names of the algorithms are 1, 224, 256, 384, 512, 512224 and 512256.
#[derive(Clone)]
struct Sha {
    alg: i64,
    /// (only the lower halves for algorithms with 32 bits)
    state: [u64; 8],
    /// The number of bits in the block that aren't a part of `state` yet.
    count: usize,
    block: Vec<u8>,
    /// The number of all bits.
    len: u128,
}

impl Sha {
    fn new(alg: i64) -> Option<Sha> {
        let state = match alg {
            1 => [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0, 0, 0, 0],
            224 => [
                0xc105_9ed8, 0x367c_d507, 0x3070_dd17, 0xf70e_5939, 0xffc0_0b31, 0x6858_1511, 0x64f9_8fa7, 0xbefa_4fa4,
            ],
            256 => [
                0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
            ],
            384 => [
                0xcbbb_9d5d_c105_9ed8, 0x629a_292a_367c_d507, 0x9159_015a_3070_dd17, 0x152f_ecd8_f70e_5939,
                0x6733_2667_ffc0_0b31, 0x8eb4_4a87_6858_1511, 0xdb0c_2e0d_64f9_8fa7, 0x47b5_481d_befa_4fa4,
            ],
            512 => [
                0x6a09_e667_f3bc_c908, 0xbb67_ae85_84ca_a73b, 0x3c6e_f372_fe94_f82b, 0xa54f_f53a_5f1d_36f1,
                0x510e_527f_ade6_82d1, 0x9b05_688c_2b3e_6c1f, 0x1f83_d9ab_fb41_bd6b, 0x5be0_cd19_137e_2179,
            ],
            512_224 => [
                0x8c3d_37c8_1954_4da2, 0x73e1_9966_89dc_d4d6, 0x1dfa_b7ae_32ff_9c82, 0x679d_d514_582f_9fcf,
                0x0f6d_2b69_7bd4_4da8, 0x77e3_6f73_04c4_8942, 0x3f9d_85a8_6a1d_36c8, 0x1112_e6ad_91d6_92a1,
            ],
            512_256 => [
                0x2231_2194_fc2b_f72c, 0x9f55_5fa3_c84c_64c2, 0x2393_b86b_6f53_b151, 0x9638_7719_5940_eabd,
                0x9628_3ee2_a88e_ffe3, 0xbe5e_1e25_5386_3992, 0x2b01_99fc_2c85_b8aa, 0x0eb7_2ddc_81c5_2ca2,
            ],
            _ => return None,
        };
        let size = if alg <= 256 { 64 } else { 128 };
        Some(Sha { alg, state, count: 0, block: vec![0; size], len: 0 })
    }

    /// Is the state made of numbers with 32 bits?
    fn is_small(&self) -> bool {
        self.alg <= 256
    }

    fn digest_len(&self) -> usize {
        match self.alg {
            1 => 20,
            224 | 512_224 => 28,
            256 | 512_256 => 32,
            384 => 48,
            _ => 64,
        }
    }

    fn state_bytes(&self) -> Vec<u8> {
        if self.is_small() {
            return self.state.iter().flat_map(|s| (*s as u32).to_be_bytes()).collect();
        }
        self.state.iter().flat_map(|s| s.to_be_bytes()).collect()
    }

    /// The number of the algorithm, and the state as `getstate` gives it.
    fn to_bytes(&self) -> PStr {
        let parts = [&self.state_bytes()[..], &self.block, &(self.count as u32).to_be_bytes(), &self.len.to_be_bytes()];
        [&(self.alg as u32).to_be_bytes(), &parts.concat()[..]].concat().into()
    }

    fn from_bytes(b: &[u8]) -> Option<Sha> {
        let (alg, b) = b.split_first_chunk::<4>()?;
        let mut s = Sha::new(i64::from(u32::from_be_bytes(*alg)))?;
        let (state, b) = b.split_at_checked(if s.is_small() { 32 } else { 64 })?;
        for (i, n) in s.state.iter_mut().enumerate() {
            *n = match state.len() {
                32 => u64::from(u32::from_be_bytes(*state.as_chunks::<4>().0.get(i)?)),
                _ => u64::from_be_bytes(*state.as_chunks::<8>().0.get(i)?),
            };
        }
        let (block, b) = b.split_at_checked(s.block.len())?;
        let (count, len) = b.split_first_chunk::<4>()?;
        s.count = (u32::from_be_bytes(*count) as usize).min(block.len() * 8 - 1);
        (s.block, s.len) = (block.to_vec(), u128::from_be_bytes(len.try_into().ok()?));
        Some(s)
    }

    fn process(&mut self, block: &[u8]) {
        if !self.is_small() {
            sha2::compress512(&mut self.state, &[*GenericArray::from_slice(block)]);
            return;
        }
        let mut state = self.state.map(|s| s as u32);
        if self.alg == 1 {
            sha1_block(&mut state, block);
        } else {
            sha2::compress256(&mut state, &[*GenericArray::from_slice(block)]);
        }
        self.state = state.map(u64::from);
    }

    fn process_own(&mut self) {
        let block = std::mem::take(&mut self.block);
        self.process(&block);
        (self.block, self.count) = (block, 0);
    }

    /// Add the first bits of the data.
    fn update(&mut self, data: &[u8], bits: u64) {
        self.len = self.len.wrapping_add(u128::from(bits));
        self.add(data, bits);
    }

    /// (What isn't used of the block keeps its old value: `getstate` shows it.)
    fn add(&mut self, mut data: &[u8], mut bits: u64) {
        let size = self.block.len();
        if !self.count.is_multiple_of(8) {
            for i in 0..bits {
                let is_on = data[(i / 8) as usize] & 0x80 >> (i % 8) != 0;
                let (byte, mask) = (self.count / 8, 0x80 >> (self.count % 8));
                if is_on { self.block[byte] |= mask } else { self.block[byte] &= !mask }
                self.count += 1;
                if self.count == size * 8 {
                    self.process_own();
                }
            }
            return;
        }
        let start = self.count / 8;
        let space = ((size - start) * 8) as u64;
        if start > 0 && bits >= space {
            let (first, rest) = data.split_at(size - start);
            self.block[start..].copy_from_slice(first);
            self.process_own();
            (data, bits) = (rest, bits - space);
        }
        while bits >= (size * 8) as u64 {
            let (block, rest) = data.split_at(size);
            self.process(block);
            (data, bits) = (rest, bits - (size * 8) as u64);
        }
        if bits > 0 {
            let (start, len) = (self.count / 8, bits.div_ceil(8) as usize);
            self.block[start..start + len].copy_from_slice(&data[..len]);
            self.count += bits as usize;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        let size = self.block.len() * 8;
        let len = self.len.to_be_bytes();
        let len = if self.is_small() { &len[8..] } else { &len[..] };
        self.add(&[0x80], 1);
        let zeros = (2 * size - len.len() * 8 - self.count) % size;
        self.add(&vec![0; zeros / 8 + 1], zeros as u64);
        self.add(len, len.len() as u64 * 8);
        let mut digest = self.state_bytes();
        digest.truncate(self.digest_len());
        digest
    }
}

/// SHA-1 (RFC 3174)
fn sha1_block(state: &mut [u32; 8], block: &[u8]) {
    let mut w = [0u32; 80];
    for (w, b) in w.iter_mut().zip(block.as_chunks::<4>().0) {
        *w = u32::from_be_bytes(*b);
    }
    for i in 16..80 {
        w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
    }
    let [mut a, mut b, mut c, mut d, mut e, ..] = *state;
    for (i, w) in w.iter().enumerate() {
        let (f, k) = match i {
            0..20 => (b & c | !b & d, 0x5a82_7999),
            20..40 => (b ^ c ^ d, 0x6ed9_eba1),
            40..60 => (b & c | b & d | c & d, 0x8f1b_bcdc),
            _ => (b ^ c ^ d, 0xca62_c1d6),
        };
        let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w);
        (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
    }
    for (s, v) in state.iter_mut().zip([a, b, c, d, e]) {
        *s = s.wrapping_add(v);
    }
}

fn sha_of(v: &Sv) -> Option<Sha> {
    objects::class_of(v).filter(|c| objects::is_a(c, b"Digest::SHA"))?;
    Sha::from_bytes(&object_value(v)?)
}

fn sha_result(v: &Sv, form: Form) -> R<Out> {
    let Some(s) = sha_of(v) else { return result::value(Sv::Undef) };
    if let Some(new) = Sha::new(s.alg) {
        set_object_value(v, new.to_bytes());
    }
    form.show(&s.finish())
}

/// The next bytes of a file, or none at its end. (Characters are used as UTF-8.)
fn next_block(it: &mut Interp, file: &FileHandle) -> R<Option<PStr>> {
    Ok(it.with_layers(file, || file.read_bytes(BUFFER))?.filter(|d| !d.is_empty()))
}

/// Add the contents of a file. With universal line ends, "\r\n" and "\r" count as "\n".
fn add_file(it: &mut Interp, a: &mut [Sv], is_text: bool) -> R<Out> {
    let (Some(mut s), Some(file)) = (sha_of(&a[0]), it.open_file_argument(&a[1])?) else {
        return result::list(Vec::new());
    };
    let mut after_return = false;
    while let Some(data) = next_block(it, &file)? {
        let mut data = data.to_vec();
        if is_text {
            let mut text = Vec::with_capacity(data.len());
            for c in data {
                if !(c == b'\n' && after_return) {
                    text.push(if c == b'\r' { b'\n' } else { c });
                }
                after_return = c == b'\r';
            }
            data = text;
        }
        s.update(&data, data.len() as u64 * 8);
    }
    set_object_value(&a[0], s.to_bytes());
    result::value(a[0].clone())
}

fn sha(it: &mut Interp, a: &[Sv], alg: i64, form: Form) -> R<Out> {
    let Some(mut s) = Sha::new(alg) else { return result::value(Sv::Undef) };
    for v in a {
        let data = it.pv_bytes(v)?;
        s.update(&data, data.len() as u64 * 8);
    }
    form.show(&s.finish())
}

/// A checksum with a key (RFC 2104), which is the last argument.
fn hmac(it: &mut Interp, a: &[Sv], alg: i64, form: Form) -> R<Out> {
    let (Some(mut inner), Some(mut outer)) = (Sha::new(alg), Sha::new(alg)) else { return result::value(Sv::Undef) };
    let (key, data) = match a.split_last() {
        Some((key, data)) => (it.pv_bytes(key)?, data),
        None => (PStr::default(), a),
    };
    let size = inner.block.len();
    let mut key = key.to_vec();
    if key.len() > size {
        let mut s = inner.clone();
        s.update(&key, key.len() as u64 * 8);
        key = s.finish();
    }
    key.resize(size, 0);
    let start = |s: &mut Sha, mask: u8| s.update(&key.iter().map(|b| b ^ mask).collect::<Vec<u8>>(), size as u64 * 8);
    start(&mut inner, 0x36);
    start(&mut outer, 0x5c);
    for v in data {
        let data = it.pv_bytes(v)?;
        inner.update(&data, data.len() as u64 * 8);
    }
    let digest = inner.finish();
    outer.update(&digest, digest.len() as u64 * 8);
    form.show(&outer.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// perl -MDigest::MD5=md5_hex -e 'print md5_hex("a" x 100)'
    #[test]
    fn md5_in_parts() {
        let mut md5 = Md5::new();
        for _ in 0..10 {
            md5 = Md5::from_bytes(&md5.to_bytes()).unwrap();
            md5.update(b"aaaaaaaaaa");
        }
        assert_eq!(hex(&md5.finish()), "36a92cc94a9e0fa21f625f8bfb007adf");
        assert_eq!(hex(&Md5::new().finish()), "d41d8cd98f00b204e9800998ecf8427e");
    }

    /// perl -MDigest::SHA -e 'print Digest::SHA->new($alg)->add_bits("110")->add("a" x 130)->hexdigest'
    #[test]
    fn sha_of_bits() {
        let digest = |alg| {
            let mut s = Sha::new(alg).unwrap();
            s.update(&[0b1100_0000], 3);
            s.update(&[b'a'; 130], 1040);
            hex(&Sha::from_bytes(&s.to_bytes()).unwrap().finish())
        };
        assert_eq!(digest(1), "e5826c9c08a8af9ef17e85a3a987e0e5025aa200");
        assert_eq!(digest(224), "ad7d825d065651758d3c8059d8e0d979fa5c10c6d12699d2a899462b");
        assert_eq!(digest(512_256), "69e9c7a19e8e13fe05f659de40e87581695341a206f43567f690af6e253948d4");
    }
}
