// SPDX-License-Identifier: GPL-3.0-or-later
//! Hash of the image data in a file (the `ImageDataHash` tag).

use super::raf::Raf;
use super::ExifTool;
use md5::Digest;

/// `$$self{ImageDataHash}`: a digest object to which readers add the image data they
/// come across.
pub struct ImageHash {
    kind: Kind,
    empty: bool,
}

enum Kind {
    Md5(md5::Md5),
    Sha256(sha2::Sha256),
    Sha512(sha2::Sha512),
}

impl ImageHash {
    /// Start a hash of the type given by the `ImageHashType` option: "MD5", "SHA256" or
    /// "SHA512".
    pub fn new(name: &str) -> ImageHash {
        let kind = match name.to_ascii_uppercase().as_str() {
            "SHA256" => Kind::Sha256(sha2::Sha256::new()),
            "SHA512" => Kind::Sha512(sha2::Sha512::new()),
            _ => Kind::Md5(md5::Md5::new()),
        };
        ImageHash { kind, empty: true }
    }

    /// `$hash->add($data)`
    pub fn add(&mut self, data: &[u8]) {
        self.empty &= data.is_empty();
        match &mut self.kind {
            Kind::Md5(h) => h.update(data),
            Kind::Sha256(h) => h.update(data),
            Kind::Sha512(h) => h.update(data),
        }
    }

    /// `$hash->hexdigest`, or `None` if there was no data.
    pub fn hex_digest(self) -> Option<String> {
        if self.empty {
            return None;
        }
        let hex = |d: &[u8]| d.iter().map(|b| format!("{b:02x}")).collect();
        Some(match self.kind {
            Kind::Md5(h) => hex(&h.finalize()),
            Kind::Sha256(h) => hex(&h.finalize()),
            Kind::Sha512(h) => hex(&h.finalize()),
        })
    }
}

impl ExifTool {
    /// `$self->ImageDataHash($raf, $size, $type, $noMsg)`: add data at the current
    /// position of the file to the hash (up to the end if `size` is `None`), and return
    /// its length. Nothing is done unless a hash was requested. Problems are only reported
    /// if there is a description of the data.
    ///
    /// @perl Image::ExifTool::ImageDataHash
    pub fn image_data_hash(&mut self, raf: &Raf, size: Option<i64>, what: Option<&str>, quiet: bool) -> i64 {
        super::binary::init_order();
        if self.image_hash.is_none() {
            return 0;
        }
        const BLOCK: i64 = 65536;
        let mut total = 0;
        let mut left = size;
        loop {
            let mut n = BLOCK;
            if let Some(left) = &mut left {
                if *left == 0 {
                    break;
                }
                n = BLOCK.min(*left);
                *left -= n;
            }
            let data = raf.read(n);
            if data.is_empty() {
                if let (Some(what), Some(_)) = (what, left) {
                    self.warn(format!("Error reading {what} data"));
                }
                break;
            }
            if let Some(h) = &mut self.image_hash {
                h.add(&data);
            }
            total += data.len() as i64;
        }
        if let (Some(what), true) = (what, total != 0 && !quiet && self.options.verbose.truthy()) {
            self.vprint(0, format!("{}(ImageDataHash: {total} bytes of {what} data)\n", self.indent));
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digests() {
        let digest = |kind, data: &[u8]| {
            let mut h = ImageHash::new(kind);
            h.add(data);
            h.hex_digest()
        };
        assert_eq!(digest("MD5", b"abc").unwrap(), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            digest("sha256", b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(digest("SHA512", b"abc").unwrap().len(), 128);
        assert_eq!(digest("MD5", b""), None);
    }

    #[test]
    fn data_from_a_file() {
        let mut et = ExifTool::new();
        et.init();
        let raf = Raf::from_data(&b"xabcabc"[..]);
        assert_eq!(et.image_data_hash(&raf, None, None, false), 0);
        assert_eq!(raf.tell(), 0);
        et.image_hash = Some(ImageHash::new("MD5"));
        raf.seek(1, 0);
        assert_eq!(et.image_data_hash(&raf, Some(3), Some("raw"), false), 3);
        assert_eq!(et.image_hash.take().unwrap().hex_digest().unwrap(), "900150983cd24fb0d6963f7d28e17f72");
        // the end of the file is only an error if a size was given
        et.image_hash = Some(ImageHash::new("MD5"));
        assert_eq!(et.image_data_hash(&raf, None, Some("raw"), false), 3);
        assert!(et.was_warned.is_empty());
        et.image_data_hash(&raf, Some(1), Some("raw"), false);
        assert_eq!(et.was_warned.len(), 1);
    }
}
