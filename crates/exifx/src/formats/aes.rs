// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `AES.pm`: AES encryption with cipher-block chaining, as used in PDF files.

crate::subs! { "Image::ExifTool::AES" =>
}

use std::hash::{BuildHasher, Hasher, RandomState};

/// Size of a block in bytes.
const BLOCK: usize = 16;

/// A block of data, and the state of the cipher: four columns of four bytes.
type Block = [u8; BLOCK];

/// The S-box and the reverse S-box.
const SBOX: ([u8; 256], [u8; 256]) = make_sbox();

/// Calculate the S-box: the inverse of each number in GF(2^8), with its bits mixed.
const fn make_sbox() -> ([u8; 256], [u8; 256]) {
    let mut sbox = [0; 256];
    let mut reverse = [0; 256];
    // (p takes all values except 0, and q is always the inverse of p)
    let (mut p, mut q) = (1u8, 1u8);
    loop {
        p ^= xtime(p); // multiply by 3
        q ^= q << 1; // divide by 3
        q ^= q << 2;
        q ^= q << 4;
        if q & 0x80 != 0 {
            q ^= 0x09;
        }
        let s = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4) ^ 0x63;
        sbox[p as usize] = s;
        reverse[s as usize] = p;
        if p == 1 {
            break;
        }
    }
    sbox[0] = 0x63;
    reverse[0x63] = 0;
    (sbox, reverse)
}

/// Product of 2 and a number in GF(2^8).
///
/// @perl Image::ExifTool::AES::xtime
const fn xtime(x: u8) -> u8 {
    (x << 1) ^ ((x >> 7) * 0x1b)
}

/// The cipher: round keys, and the previous block for the chaining.
///
/// Use this to encrypt data in several parts. [`encrypt`] and [`decrypt`] do everything for
/// data that is complete.
pub struct Aes {
    round_keys: Vec<Block>,
    chain: Block,
}

impl Aes {
    /// Prepare the cipher for a key of 16, 24 or 32 bytes and an initialization vector.
    ///
    /// @perl Image::ExifTool::AES::KeyExpansion
    pub fn new(key: &[u8], iv: Block) -> Result<Aes, String> {
        // validate key length
        if !matches!(key.len(), 16 | 24 | 32) {
            return Err(format!("Invalid AES key length ({})", key.len()));
        }
        // the first words are the key itself
        let mut words = key.as_chunks::<4>().0.to_vec();
        let nk = words.len();
        let rounds = nk + 6;
        let mut constant = 1;
        // all others are found from the previous ones
        for i in nk..4 * (rounds + 1) {
            let mut w = words[i - 1];
            if i % nk == 0 {
                w.rotate_left(1);
                w = w.map(|b| SBOX.0[usize::from(b)]);
                w[0] ^= constant;
                constant = xtime(constant);
            } else if nk > 6 && i % nk == 4 {
                w = w.map(|b| SBOX.0[usize::from(b)]);
            }
            let old = words[i - nk];
            words.push(std::array::from_fn(|j| old[j] ^ w[j]));
        }
        let keys = words.as_flattened().as_chunks::<BLOCK>().0.to_vec();
        Ok(Aes { round_keys: keys, chain: iv })
    }

    /// Encrypt all complete blocks of some data in place.
    pub fn encrypt(&mut self, data: &mut [u8]) {
        for b in data.as_chunks_mut::<BLOCK>().0 {
            *b = self.cipher(*b);
        }
    }

    /// Decrypt all complete blocks of some data in place.
    pub fn decrypt(&mut self, data: &mut [u8]) {
        for b in data.as_chunks_mut::<BLOCK>().0 {
            *b = self.inv_cipher(*b);
        }
    }

    /// Encrypt a block.
    ///
    /// @perl Image::ExifTool::AES::Cipher
    fn cipher(&mut self, block: Block) -> Block {
        let last = self.round_keys.len() - 1;
        let mut s = xor(xor(block, self.chain), self.round_keys[0]);
        for (round, key) in self.round_keys.iter().enumerate().skip(1) {
            s = shift_rows(s.map(|b| SBOX.0[usize::from(b)]));
            // (the columns aren't mixed in the last round)
            if round < last {
                mix_columns(&mut s);
            }
            s = xor(s, *key);
        }
        self.chain = s;
        s
    }

    /// Decrypt a block.
    ///
    /// @perl Image::ExifTool::AES::InvCipher
    fn inv_cipher(&mut self, block: Block) -> Block {
        let last = self.round_keys.len() - 1;
        let mut s = xor(block, self.round_keys[last]);
        for (round, key) in self.round_keys[..last].iter().enumerate().rev() {
            s = inv_shift_rows(s).map(|b| SBOX.1[usize::from(b)]);
            s = xor(s, *key);
            if round > 0 {
                inv_mix_columns(&mut s);
            }
        }
        xor(s, std::mem::replace(&mut self.chain, block))
    }
}

/// @perl Image::ExifTool::AES::AddRoundKey
fn xor(a: Block, b: Block) -> Block {
    std::array::from_fn(|i| a[i] ^ b[i])
}

/// Rotate each row of the state to the left by its number.
///
/// @perl Image::ExifTool::AES::ShiftRows
fn shift_rows(s: Block) -> Block {
    std::array::from_fn(|i| s[(i + i % 4 * 4) % BLOCK])
}

/// @perl Image::ExifTool::AES::InvShiftRows
fn inv_shift_rows(s: Block) -> Block {
    std::array::from_fn(|i| s[(i + BLOCK - i % 4 * 4) % BLOCK])
}

/// Multiply each column of the state by a fixed polynomial.
///
/// @perl Image::ExifTool::AES::MixColumns
fn mix_columns(s: &mut Block) {
    for c in s.as_chunks_mut::<4>().0 {
        let all = c[0] ^ c[1] ^ c[2] ^ c[3];
        *c = std::array::from_fn(|i| c[i] ^ all ^ xtime(c[i] ^ c[(i + 1) % 4]));
    }
}

/// Undo [`mix_columns`]. The inverse polynomial is the product of the original one and
/// another that has only two terms.
///
/// @perl Image::ExifTool::AES::InvMixColumns
fn inv_mix_columns(s: &mut Block) {
    for c in s.as_chunks_mut::<4>().0 {
        *c = std::array::from_fn(|i| c[i] ^ xtime(xtime(c[i] ^ c[(i + 2) % 4])));
    }
    mix_columns(s);
}

// (S-boxes are applied with `map`, and only products with 2 are needed)
// @perl Image::ExifTool::AES::SubBytes (not needed)
// @perl Image::ExifTool::AES::InvSubBytes (not needed)
// @perl Image::ExifTool::AES::Mult (not needed)

/// `Crypt(\$data, $key, $iv, $noPad)`: encrypt data in place, and put the initialization
/// vector in front of it. This is random if none is given.
///
/// The data is padded so that its length can be recovered when it is decrypted. `no_pad`
/// avoids this if the length is a multiple of 16.
///
/// @perl Image::ExifTool::AES::Crypt
pub fn encrypt(data: &mut Vec<u8>, key: &[u8], iv: Option<Block>, no_pad: bool) -> Result<(), String> {
    let iv = iv.unwrap_or_else(random_iv);
    let mut aes = Aes::new(key, iv)?;
    // (padding bytes have value set to padding length)
    let pad = BLOCK - data.len() % BLOCK;
    if !(pad == BLOCK && no_pad) {
        data.extend(std::iter::repeat_n(pad as u8, pad));
    }
    aes.encrypt(data);
    data.splice(..0, iv);
    Ok(())
}

/// `Crypt(\$data, $key, 0, $noPad)`: decrypt data in place. It starts with the
/// initialization vector. `no_pad` avoids that padding is removed.
///
/// If the padding isn't valid, the data is decrypted but an error is returned.
pub fn decrypt(data: &mut Vec<u8>, key: &[u8], no_pad: bool) -> Result<(), String> {
    let iv = data.first_chunk::<BLOCK>().copied().unwrap_or_default();
    let mut aes = Aes::new(key, iv)?;
    if !data.len().is_multiple_of(BLOCK) {
        return Err("Invalid AES ciphertext length".into());
    }
    data.drain(..BLOCK.min(data.len()));
    aes.decrypt(data);
    if let (Some(&pad), false) = (data.last(), no_pad) {
        // remove padding (padding byte value gives length of padding)
        if usize::from(pad) > BLOCK {
            return Err("AES decryption error (invalid pad byte)".into());
        }
        data.truncate(data.len() - usize::from(pad));
    }
    Ok(())
}

/// A random initialization vector.
fn random_iv() -> Block {
    // (each new hasher has random keys)
    let half = || RandomState::new().build_hasher().finish().to_ne_bytes();
    let (a, b) = (half(), half());
    std::array::from_fn(|i| if i < 8 { a[i] } else { b[i - 8] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::convert::print_hex;
    use crate::pdata;

    fn hex(d: &[u8]) -> String {
        print_hex(d).to_text().replace(' ', "")
    }

    const IV: Block = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

    #[test]
    fn substitution_boxes() {
        for (table, want) in [(SBOX.0, pdata!("@AES.pm/sbox")), (SBOX.1, pdata!("@AES.pm/rsbox"))] {
            assert_eq!(want.len(), 256);
            assert!(want.items().zip(table).all(|(a, b)| a.to_int() == i64::from(b)));
        }
    }

    /// (expected values are from AES.pm)
    #[test]
    fn encrypt_and_decrypt() {
        let fox = "The quick brown fox jumps over the lazy dog";
        for (key_len, no_pad, text, want) in [
            (16, false, "", "92acb6b69d07386448f36b3a1cb1c4fd"),
            (16, true, "", ""),
            (16, true, "attack at dawn", "49e1b3e659d2ad5e2a28d90a29abbbc5"),
            (16, false, "0123456789abcdef", "a18b95c1e2b478d65cd37332584948b2eff612ca0480c9351ada66e0b810509a"),
            (16, true, "0123456789abcdef", "a18b95c1e2b478d65cd37332584948b2"),
            (24, false, "attack at dawn", "bdbc449c8a38e97ad6c0cd270b12f361"),
            (
                24,
                false,
                fox,
                "6f59502207b873dfcfc3ea4c2a7ec23faaeb7569fb4d86b79562fbb2f5d54e571c7e5722ff2eb59ef7756d061a77cbfa",
            ),
            (32, false, "attack at dawn", "52bce2879da1aa31db5292b1930133fb"),
            (
                32,
                false,
                fox,
                "73883bd382599f5bd6f0b9cb6892bce8d266983d44cbb7dd6f65ee981c620889a2c2c3ee33c7cde9c51f60712d08f29f",
            ),
        ] {
            let key: Vec<u8> = (1..=key_len).map(|i| (i * 7 + 3) as u8).collect();
            let mut data = text.as_bytes().to_vec();
            encrypt(&mut data, &key, Some(IV), no_pad).unwrap();
            assert_eq!(hex(&data), hex(&IV) + want);
            let mut padded = data.clone();
            decrypt(&mut data, &key, no_pad && text.len() % 16 == 0).unwrap();
            assert_eq!(data, text.as_bytes());
            decrypt(&mut padded, &key, true).unwrap();
            assert_eq!(padded.len(), want.len() / 2);
        }
        // the initialization vector is different each time
        let (mut a, mut b) = (b"text".to_vec(), b"text".to_vec());
        encrypt(&mut a, &[7; 16], None, false).unwrap();
        encrypt(&mut b, &[7; 16], None, false).unwrap();
        assert_ne!(a[..16], b[..16]);
        decrypt(&mut a, &[7; 16], false).unwrap();
        assert_eq!(a, b"text");
    }

    #[test]
    fn errors() {
        let try_decrypt = |len: usize, key: usize| {
            let mut d = vec![b'x'; len];
            let r = decrypt(&mut d, &vec![b'k'; key], false);
            (r.err().unwrap_or_default(), hex(&d))
        };
        let bad = "c28fec33440dcb9e0e48785ee91e42f9";
        assert_eq!(try_decrypt(48, 16), ("AES decryption error (invalid pad byte)".into(), bad.repeat(2)));
        assert_eq!(try_decrypt(47, 16), ("Invalid AES ciphertext length".into(), "78".repeat(47)));
        assert_eq!(try_decrypt(48, 15), ("Invalid AES key length (15)".into(), "78".repeat(48)));
        assert_eq!(try_decrypt(16, 16), Default::default());
        assert_eq!(try_decrypt(0, 16), Default::default());
    }

    #[test]
    fn data_in_parts() {
        let mut aes = Aes::new(&[b'k'; 16], IV).unwrap();
        let mut d = b"0123456789abcdef".to_vec();
        aes.encrypt(&mut d);
        assert_eq!(hex(&d), "c3035351b784886438df501eb402e79d");
        let mut d = b"0123456789abcdefrest".to_vec();
        aes.encrypt(&mut d);
        assert_eq!(hex(&d), "dc3b41d905f655e7486b6937d2861b4d72657374");
    }
}
