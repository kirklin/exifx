// SPDX-License-Identifier: GPL-3.0-or-later
//! Encryption of PDF files: the standard security handler with RC4 and AES in revisions 2
//! to 6.

use super::object::{DictRef, Number, Obj};
use super::Pdf;
use crate::engine::binary::Order;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::formats::aes::{self, Aes};
use crate::perl::{num, PStr};
use md5::{Digest, Md5};
use sha2::{Sha256, Sha384, Sha512};

/// Used in place of missing characters of a password
const PAD: [u8; 32] = *b"\x28\xBF\x4E\x5E\x4E\x75\x8A\x41\x64\x00\x4E\x56\xFF\xFA\x01\x08\
                         \x2E\x2E\x00\xB6\xD0\x68\x3E\x80\x2F\x0C\xA9\xFE\x64\x53\x69\x7A";

/// Encryption algorithm for strings and streams.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Method {
    #[default]
    Rc4,
    /// `_aesv2`: AES-128
    AesV2,
    /// `_aesv3`: AES-256
    AesV3,
}

/// How a file is encrypted.
#[derive(Default)]
pub struct Encryption {
    /// `_key`: the file-level encryption key. Nothing is encrypted or decrypted without it
    /// (`$cryptInfo` isn't defined).
    key: Option<PStr>,
    pub method: Method,
    /// `_meta`: metadata streams are encrypted as well.
    metadata: bool,
    /// `$cryptString`: strings are encrypted.
    pub strings: bool,
    /// `$cryptStream`: streams are encrypted.
    pub streams: bool,
    /// `_error`: message of the last error.
    pub error: Option<PStr>,
}

/// The key extension for encrypting or decrypting some data.
#[derive(Clone, Copy)]
pub enum KeyExt<'a> {
    /// The object that contains the data ("12 0 R").
    Object(&'a PStr),
    /// Use the encryption key without an extension.
    None,
}

impl Encryption {
    /// Is the encryption key known?
    pub fn is_active(&self) -> bool {
        self.key.is_some()
    }

    /// Decrypt or encrypt some data.
    ///
    /// @perl Image::ExifTool::PDF::Crypt
    pub fn crypt(&mut self, data: PStr, key_ext: KeyExt, encrypt: bool) -> PStr {
        let Some(key) = &self.key else { return data };
        let mut key = key.to_vec();
        // apply the necessary crypt key extension
        if self.method != Method::AesV3 {
            if let KeyExt::Object(obj) = key_ext {
                // extend crypt key using object and generation number
                let Some((num, generation)) = object_numbers(obj) else {
                    self.error = Some("Invalid object reference for encryption".into());
                    return data;
                };
                key.extend_from_slice(&num.to_le_bytes()[..3]);
                key.extend_from_slice(&generation.to_le_bytes()[..2]);
            }
            // add AES-128 salt if necessary (this little gem is conveniently
            // omitted from the Adobe PDF 1.6 documentation, but it appears in ISO32000)
            if self.method == Method::AesV2 {
                key.extend_from_slice(b"sAlT");
            }
            let len = key.len().min(16);
            key = Md5::digest(&key)[..len].to_vec(); // get MD5 digest, and trim if necessary
        }
        let mut data = data.into_vec();
        // perform the decryption/encryption
        if self.method == Method::Rc4 {
            Rc4::new(&key).apply(&mut data);
        } else {
            let r = if encrypt { aes::encrypt(&mut data, &key, None, false) } else { aes::decrypt(&mut data, &key, false) };
            if let Err(e) = r {
                self.error = Some(e.into());
            }
        }
        data.into()
    }

    /// Decrypt the stream of a dictionary, or encrypt it again if it has been decrypted.
    ///
    /// @perl Image::ExifTool::PDF::CryptStream
    pub fn crypt_stream(&mut self, dict: &DictRef, key_ext: Option<&PStr>) {
        if !self.streams {
            return;
        }
        let kind = dict.get("Type");
        let decrypted = dict.borrow().decrypted == Some(true);
        // XRef streams are not encrypted (ref 3, page 50),
        // and Metadata may or may not be encrypted
        let toggled = if self.is_active() && !kind.is("/XRef") && (self.metadata || !kind.is("/Metadata")) {
            let data = dict.borrow().stream.clone();
            // (do not decrypt if the key extension object is undefined)
            if let (Some(data), Some(obj)) = (data, key_ext) {
                dict.set_stream(self.crypt(data, KeyExt::Object(obj), decrypted));
            }
            (!decrypted).then_some(true) // toggle _decrypted flag
        } else {
            Some(false) // stream should never be encrypted
        };
        dict.borrow_mut().decrypted = toggled;
    }
}

/// Object and generation number of a reference (`/^(I\d+ )?(\d+) (\d+)/`).
fn object_numbers(obj: &[u8]) -> Option<(u32, u32)> {
    let mut words = obj.split(|b| *b == b' ');
    let mut num = words.next()?;
    if let Some(index) = num.strip_prefix(b"I") {
        number(index)?;
        num = words.next()?;
    }
    let generation = words.next()?;
    let digits = generation.iter().take_while(|b| b.is_ascii_digit()).count();
    Some((number(num)?, number(&generation[..digits])?))
}

fn number(d: &[u8]) -> Option<u32> {
    let all_digits = !d.is_empty() && d.iter().all(u8::is_ascii_digit);
    all_digits.then(|| crate::perl::Sv::from(d).to_int() as u32)
}

/// RC4 stream cipher. Encryption is the same as decryption.
struct Rc4 {
    state: [u8; 256],
    x: u8,
    y: u8,
}

impl Rc4 {
    /// @perl Image::ExifTool::PDF::RC4Init
    fn new(key: &[u8]) -> Rc4 {
        let mut state: [u8; 256] = std::array::from_fn(|i| i as u8);
        let mut j = 0u8;
        for (i, k) in (0..256).zip(key.iter().cycle()) {
            j = j.wrapping_add(state[i]).wrapping_add(*k);
            state.swap(i, j.into());
        }
        Rc4 { state, x: 0, y: 0 }
    }

    /// @perl Image::ExifTool::PDF::RC4Crypt
    fn apply(&mut self, data: &mut [u8]) {
        let Rc4 { state: s, x, y } = self;
        for b in data {
            *x = x.wrapping_add(1);
            *y = y.wrapping_add(s[usize::from(*x)]);
            s.swap((*x).into(), (*y).into());
            *b ^= s[usize::from(s[usize::from(*x)].wrapping_add(s[usize::from(*y)]))];
        }
    }
}

/// Hash of a password with a salt and an additional vector for encryption version 5.
///
/// @perl Image::ExifTool::PDF::GetHash
/// @perl Image::ExifTool::PDF::CipherUpdate
fn password_hash(password: &[u8], salt: &[u8], vector: &[u8], rev: f64) -> [u8; 32] {
    let mut hash = Sha256::digest([password, salt, vector].concat()).to_vec();
    // (rev 5 only uses SHA-256, rev 6 a "hardened hash")
    let mut round = 0;
    let mut last = 0;
    while rev != 5.0 && (round < 64 || round < i64::from(last) + 32) {
        let mut data = [password, &hash, vector].concat().repeat(64);
        let iv = std::array::from_fn(|i| hash[16 + i]);
        if let Ok(mut aes) = Aes::new(&hash[..16], iv) {
            aes.encrypt(&mut data);
        }
        last = data.last().copied().unwrap_or(0);
        let sum: u32 = data.iter().take(16).map(|b| u32::from(*b)).sum();
        hash = match sum % 3 {
            0 => Sha256::digest(&data).to_vec(),
            1 => Sha384::digest(&data).to_vec(),
            _ => Sha512::digest(&data).to_vec(),
        };
        round += 1;
    }
    std::array::from_fn(|i| hash[i])
}

/// The entries of the Encrypt dictionary which are needed to find the encryption key.
struct Params {
    version: f64,
    revision: Number,
    /// `Length`: number of bits of the key
    length: Option<Number>,
    /// `O` and `U`: hashes of the owner and user passwords
    owner: PStr,
    user: PStr,
    /// `OE` and `UE`: the encryption key, encrypted with each of the passwords
    owner_key: PStr,
    user_key: PStr,
    /// `P`: permissions
    permissions: Number,
    metadata: bool,
    id: PStr,
}

impl Params {
    /// The key for a password (which has been converted to the necessary character set), or
    /// `None` if it isn't the right one.
    fn find_key(&self, password: &[u8]) -> Result<Option<PStr>, PStr> {
        if self.version < 5.0 { self.find_key_md5(password) } else { self.find_key_sha(password) }
    }

    fn find_key_md5(&self, password: &[u8]) -> Result<Option<PStr>, PStr> {
        // truncate or pad the password to exactly 32 bytes
        let password: Vec<u8> = password.iter().chain(&PAD).take(32).copied().collect();
        let permissions = self.permissions.get("pack") as i64 as u32;
        let mut key = [&password, &self.owner[..], &permissions.to_le_bytes(), &self.id].concat();
        let mut rep = 1;
        let revision = self.revision.get("numeric eq (==)");
        if revision == 3.0 || revision == 4.0 {
            // must add this if metadata not encrypted
            if !self.metadata {
                key.extend_from_slice(b"\xff\xff\xff\xff");
            }
            rep += 50; // repeat MD5 50 more times if revision is 3 or greater
        }
        let mut len = 5;
        if self.version != 1.0 {
            let bits = self.length.clone().map_or(40.0, |l| l.get("numeric ge (>=)"));
            if bits.is_nan() || bits < 40.0 {
                return Err("Bad Encrypt Length".into());
            }
            len = ((bits / 8.0) as usize).min(16);
        }
        for _ in 0..rep {
            key = Md5::digest(&key)[..len].to_vec();
        }
        // decrypt U to see if a user password is required
        let mut dat;
        if revision >= 3.0 {
            dat = Md5::digest([&PAD, &self.id[..]].concat()).to_vec();
            for i in 0..=19 {
                let k: Vec<u8> = key.iter().map(|b| b ^ i).collect();
                Rc4::new(&k).apply(&mut dat);
            }
            let end = self.user.try_substr(16, None).unwrap_or_else(|| {
                num::warn_undef("concatenation (.) or string");
                PStr::EMPTY
            });
            dat.extend_from_slice(&end);
        } else {
            dat = PAD.to_vec();
            Rc4::new(&key).apply(&mut dat);
        }
        Ok((self.user == dat[..]).then(|| key.into())) // all done if this was the correct key
    }

    fn find_key_sha(&self, password: &[u8]) -> Result<Option<PStr>, PStr> {
        let (o, u) = (&self.owner, &self.user);
        if o.len() < 48 || u.len() < 48 {
            return Err("Invalid O or U Encrypt entries".into());
        }
        // test for the owner password, then for the user password
        for (hash, vector, key) in [(o, u.slice(..48), &self.owner_key), (u, PStr::EMPTY, &self.user_key)] {
            let revision = || self.revision.clone().get("numeric eq (==)");
            let test = |salt| password_hash(password, &hash.slice(salt), &vector, revision());
            if test(32..40)[..] == hash[..32] {
                // decrypt with no padding
                let mut dat = [&[0; 16], &key[..]].concat();
                aes::decrypt(&mut dat, &test(40..48), true)?;
                return Ok(Some(dat.into())); // use this as the file decryption key
            }
        }
        Ok(None)
    }
}

impl Pdf {
    /// Prepare to decrypt a file: find the key for no password, or the one that was given
    /// as an option. `id` is the first item of the ID in the main dictionary.
    ///
    /// @perl Image::ExifTool::PDF::DecryptInit
    pub(super) fn decrypt_init(&mut self, et: &mut ExifTool, encrypt: &Obj, id: Option<PStr>) -> Result<(), PStr> {
        self.crypt.key = None;
        let Obj::Dict(encrypt) = encrypt else {
            return Err("Error loading Encrypt object".into());
        };
        let filter = encrypt.get("Filter").if_true().map(|f| f.text());
        let Some(filter) = filter.as_ref().and_then(|f| f.strip_prefix(b"/")).map(PStr::from) else {
            return Err("Encrypt dictionary has no Filter!".into());
        };
        // extract some interesting tags
        let or_zero = |key| encrypt.get(key).if_true().unwrap_or_else(|| Obj::plain("0"));
        let (ver, rev) = (or_zero("V"), or_zero("R"));
        let standard = filter == "Standard";
        let mut enc = [&filter[..], b" V", &ver.text()].concat();
        if standard {
            enc.extend_from_slice(&[b".", &rev.text()[..]].concat());
        }
        if let Some(sub) = encrypt.get("SubFilter").text().strip_prefix(b"/") {
            let line = sub.split(|b| *b == b'\n').next().unwrap_or(sub);
            enc.extend_from_slice(&[b" (", line, b")"].concat());
        }
        let length = encrypt.get("Length").if_true();
        if standard {
            let bits = length.as_ref().map_or_else(|| "40".into(), Obj::text);
            enc.extend_from_slice(&[b" (", &bits[..], b"-bit)"].concat());
        }
        let tags = table("PDF::Encrypt");
        et.handle_tag(tags, "Filter", enc);
        if !standard {
            return Err([b"Encryption filter ", &filter[..], b" currently not supported"].concat().into());
        }
        if encrypt.get("R").is_undef() {
            return Err("Standard security handler missing revision".into());
        }
        if !(encrypt.flag("O") && encrypt.flag("P") && encrypt.flag("U")) {
            return Err("Incomplete Encrypt specification".into());
        }
        if Obj::plain([&ver.text()[..], b".", &rev.text()].concat()).num("numeric ge (>=)") >= 5.6 {
            // (ExifTool has an AES implementation in Perl)
            et.warn_minor("Decryption is very slow for encryption V5.6 or higher", 3);
        }
        et.handle_tag(tags, "P", encrypt.get("P").to_sv());

        let version = ver.num("numeric eq (==)");
        let (mut owner_key, mut user_key) = (PStr::EMPTY, PStr::EMPTY);
        if version == 1.0 || version == 2.0 {
            self.crypt.strings = true;
            self.crypt.streams = true;
        } else if version == 4.0 || version == 5.0 {
            self.crypt.strings = standard_filter(encrypt, "StrF")?;
            self.crypt.streams = standard_filter(encrypt, "StmF")?;
            if self.crypt.strings || self.crypt.streams {
                self.crypt.method = crypt_method(encrypt)?;
            }
            if version == 5.0 {
                owner_key = self.encrypted_key(encrypt, "OE")?;
                user_key = self.encrypted_key(encrypt, "UE")?;
            }
        } else {
            return Err([b"Encryption version ", &ver.text()[..], b" currently not supported"].concat().into());
        }
        let Some(id) = id.filter(|id| !matches!(&id[..], b"" | b"0")) else {
            return Err("Can't decrypt (no document ID)".into());
        };
        // set flag indicating whether metadata is encrypted
        // (in version 4 and higher, metadata streams may not be encrypted)
        let meta = encrypt.get("EncryptMetadata").text().to_ascii_lowercase();
        self.crypt.metadata = version < 4.0 || !meta.windows(5).any(|w| w == b"false");
        let params = Params {
            version,
            revision: Number::new(rev.to_sv()),
            length: length.map(|l| Number::new(l.to_sv())),
            owner: self.read_value(&encrypt.get("O")).text(),
            user: self.read_value(&encrypt.get("U")).text(),
            owner_key,
            user_key,
            permissions: Number::new(encrypt.get("P").to_sv()),
            metadata: self.crypt.metadata,
            id,
        };
        // try no password first, then try provided password if available
        let mut key = params.find_key(b"")?;
        if key.is_none() {
            let Some(password) = et.option("Password").defined() else {
                return Err("Document is password protected (use Password option)".into());
            };
            let mut password = password.to_pstr();
            if !password.is_empty() {
                // Note: this should be good for passwords containing reasonable characters,
                // but to be bullet-proof we need to apply the SASLprep (IETF RFC 4013) profile
                // of stringprep (IETF RFC 3454) to the password before encoding in UTF-8
                let set = if version < 5.0 { "PDFDoc" } else { "UTF8" };
                password = et.encode(&password, set, None::<Order>).slice(..127);
            }
            key = params.find_key(&password)?;
        }
        let Some(key) = key else { return Err("Incorrect password".into()) };
        self.remember_state(encrypt, &key);
        self.crypt.key = Some(key);
        Ok(())
    }

    /// Store the state in the dictionary as ExifTool does. This is visible in one case: if the
    /// Encrypt dictionary is part of the trailer, then these entries are written with it.
    fn remember_state(&self, encrypt: &DictRef, key: &PStr) {
        let flag = || Obj::plain("1");
        match self.crypt.method {
            Method::Rc4 => {}
            Method::AesV2 => encrypt.set("_aesv2", flag()),
            Method::AesV3 => encrypt.set("_aesv3", flag()),
        }
        if self.crypt.metadata {
            encrypt.set("_meta", flag());
        }
        encrypt.set("_key", Obj::Plain(key.clone()));
    }

    /// Entry of the Encrypt dictionary with an encrypted key (AES-256).
    fn encrypted_key(&mut self, encrypt: &DictRef, key: &str) -> Result<PStr, PStr> {
        if !encrypt.flag(key) {
            return Err(format!("Missing Encrypt {key} entry").into());
        }
        let val = self.read_value(&encrypt.get(key)).text();
        if val.len() == 32 { Ok(val) } else { Err(format!("Invalid Encrypt {key} entry").into()) }
    }
}

/// Are strings ("StrF") or streams ("StmF") encrypted with the standard crypt filter?
fn standard_filter(encrypt: &DictRef, key: &str) -> Result<bool, PStr> {
    match encrypt.get(key).if_true() {
        None => Ok(false),
        Some(f) if f.is("/Identity") => Ok(false),
        Some(f) if f.is("/StdCF") => Ok(true),
        Some(f) => Err([b"Unsupported ", key.as_bytes(), b" encryption ", &f.text()].concat().into()),
    }
}

/// Encryption method of the standard crypt filter.
fn crypt_method(encrypt: &DictRef) -> Result<Method, PStr> {
    let sub = |d: &DictRef, key: &str| d.get(key).as_dict().cloned();
    let method = sub(encrypt, "CF").and_then(|cf| sub(&cf, "StdCF")).and_then(|cf| cf.get("CFM").if_true());
    let method = method.ok_or("Missing or invalid Encrypt StdCF entry")?.text();
    match &method[..] {
        b"/V2" => Ok(Method::Rc4),
        b"/AESV2" => Ok(Method::AesV2),
        b"/AESV3" => Ok(Method::AesV3),
        _ => Err([b"Unsupported encryption method ", &method[..]].concat().into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::raf::Raf;

    fn hex(d: &[u8]) -> String {
        d.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// (All expected values were made with ExifTool.)
    #[test]
    fn hashes() {
        let h = |pwd: &str, salt: &str, vector: &str, rev| {
            hex(&password_hash(pwd.as_bytes(), salt.as_bytes(), vector.as_bytes(), rev))
        };
        assert_eq!(h("", "12345678", "", 5.0), "ef797c8118f02dfb649607dd5d3f8c7623048c9c063d532cc95c5ed7a898a64f");
        assert_eq!(h("user", "12345678", "", 5.0), "8a35e0ef6b995a3af7a084c7b39f3f9aa96f4ce6b961d27d5ee084a779b93ec3");
        assert_eq!(h("", "12345678", "", 6.0), "eace262798d0f7325982b486540ff1c118871e1515e59ad3ae35f093a26a54a6");
        assert_eq!(
            h("password", "abcdefgh", &"x".repeat(48), 6.0),
            "d81b4b422b84ad866d7d6e3ecdeacfc12b39778728ba370fc621eaa9865ce3f0"
        );
        assert_eq!(
            h(&"p".repeat(127), "abcdefgh", &"y".repeat(48), 6.0),
            "43b1cb596ee53485afd2f27a4c42d2611a97b9fa4838a564f084237f75890ff1"
        );
    }

    /// The examples of t/PDF.t: ID of the file, dictionary, encrypted and decrypted text (in hexadecimal
    /// digits).
    #[test]
    fn decryption() {
        let bytes = |hex: &str| -> PStr {
            let digit = |b: u8| char::from(b).to_digit(16).unwrap() as u8;
            hex.as_bytes().chunks(2).map(|c| digit(c[0]) << 4 | digit(c[1])).collect::<Vec<u8>>().into()
        };
        const TEXT: &str = "546869732077617320612074657374"; // "This was a test"
        for (id, password, dict, encrypted, text) in [
            (
                "12116a1a124ae4cd8179e8978f6ac88b",
                "",
                "/Filter /Standard /P -60 /V 1 /R 0
                /O <2055c756c72e1ad702608e8196acad447ad32d17cff583235f6dd15fed7dab67>
                /U <7150bd1da9d292af3627fca6a8dde1d696e25312041aed09059f9daee04353ae>",
                "34a290d3",
                "5924d335",
            ),
            (
                "d0a736f05faf64c6b52dea82a2ad53e0",
                "",
                "/Filter /Standard /V 4 /R 4 /P -1340 /Length 128 /StmF /StdCF /StrF /StdCF
                /CF << /StdCF << /AuthEvent /DocOpen /CFM /AESV2 /Length 16 >> >> /EncryptMetadata false
                /O <181ee8e93a99fa1c2a534dd68a5ab07c54268cfe8fbf28c468316b6f732674c1>
                /U <a3525aef4143f4419c78b109317f0e5200000000000000000000000000000000>",
                "a86b5e00d9c7e4455cf5d8cedf195c2060e1467ea6d698876a77e9a66cb7867c",
                TEXT,
            ),
            (
                "618cb5be1d82fceea9a501b62d408296",
                "",
                "/Filter /Standard /V 5 /R 5 /P -1028 /Length 256 /StmF /StdCF /StrF /StdCF
                /CF << /StdCF << /AuthEvent /DocOpen /CFM /AESV3 /Length 32 >> >>
                /Perms <014ee28fe2b91e2198a593b7c3b22f50>
                /O <83e5edfcdecbe2ebe6d519dbafe80fd453028dda119eb76d0216e1344392320d60e1467ea6d698876a77e9a66cb7867c>
                /U <e5e7ade8aebdc9413a0fd176efc4081bdbad3b16a67ece7a01fadb24010a003ea86b5e00d9c7e4455cf5d8cedf195c20>
                /OE <a29f37f1f085b575d9016daad05ca466dd073ba5d067cc7ffa8ef7d1605e460e>
                /UE <47ea891b25af77aaceccf8f2fdeff0c09e9d0f67275f059dbfabbb18fcbf848d>",
                "e90756e8fd60fb7390c34d931e3e3d61898cd133e613e8cf86cd40f7b207a62d",
                TEXT,
            ),
            (
                "b5f9d17b07152a45bc0a939727c389ad",
                "ExifTool",
                "/Filter /Standard /V 5 /R 5 /P -1028 /Length 256 /StmF /StdCF /StrF /StdCF
                /CF << /StdCF << /AuthEvent /DocOpen /CFM /AESV3 /Length 32 >> >>
                /Perms <014ee28fe2b91e2198a593b7c3b22f50>
                /O <31eefe924a298d8bf19eafc9be6abdfa65a97478f94e907dccff5ac000b83fa521167b86cf70bf77d4a054bc9a59573d>
                /U <6525a788c2ebf27baa45f526bcdb9d2f96c3c67ae1c62324135cac0b823451ba9ad8edb68d167d2d8370d799c41d17d7>
                /OE <ea58e3c731999cdc0f8a395c7391836c2b2db0b4ac86439b3fe5692ddc71671a>
                /UE <f6818f43e176dfe8912f62717032169cf48854f540f7b7641be363ef50371f07>",
                "8bb3565d8c4b9df8cc350954d9f91a46aa47e40eeb5a0cff559acd5ec3e94244",
                TEXT,
            ),
        ] {
            let mut et = ExifTool::new();
            et.set_option("Password", password);
            let mut pdf = Pdf::new(Raf::from_data(PStr::EMPTY), false);
            let encrypt = pdf.extract_object(&mut et, &mut format!("<< {dict} >>").into());
            pdf.decrypt_init(&mut et, &encrypt, Some(bytes(id))).unwrap();
            let decrypted = pdf.crypt.crypt(bytes(encrypted), KeyExt::Object(&"4 0 R".into()), false);
            assert_eq!((hex(&decrypted), &pdf.crypt.error), (text.to_string(), &None));
        }
    }

    #[test]
    fn rc4() {
        let mut data = b"Plaintext".to_vec();
        Rc4::new(b"Key").apply(&mut data);
        assert_eq!(hex(&data), "bbf316e8d940af0ad3");
    }

    #[test]
    fn references() {
        let r = |s: &str| object_numbers(s.as_bytes());
        assert_eq!(r("12 0 R"), Some((12, 0)));
        assert_eq!(r("12 3 obj"), Some((12, 3)));
        assert_eq!(r("I5 12 65535"), Some((12, 65535)));
        assert_eq!(r("I 12 0"), None);
        assert_eq!(r("none"), None);
        assert_eq!(r("12"), None);
        assert_eq!(r("12 R"), None);
    }
}
