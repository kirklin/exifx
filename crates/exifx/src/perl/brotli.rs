// SPDX-License-Identifier: GPL-3.0-or-later
//! `IO::Compress::Brotli` and `IO::Uncompress::Brotli`: Brotli compression.
//!
//! These Perl modules are optional, and ExifTool prints a warning where it needs them if they
//! aren't installed. exifx always does what ExifTool does when they are.

use brotli::enc::{BrotliCompress, BrotliEncoderParams, StandardAlloc};
use brotli::{BrotliDecompressStream, BrotliResult, BrotliState};

/// Size of the largest result that ExifTool accepts, unless it knows the size.
pub const MAX_LEN: usize = 100_000_000;

/// `IO::Uncompress::Brotli::unbro($data, $limit)`: `None` if the data is damaged or
/// incomplete, or if the result is longer than the limit.
pub fn unbro(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let alloc = StandardAlloc::default;
    let mut state = BrotliState::new(alloc(), alloc(), alloc());
    let (mut left, mut pos, mut total) = (data.len(), 0, 0);
    let mut out = Vec::new();
    let mut buff = vec![0; 0x10000];
    while out.len() <= limit {
        let (mut free, mut len) = (buff.len(), 0);
        let result = BrotliDecompressStream(
            &mut left, &mut pos, data, &mut free, &mut len, &mut buff, &mut total, &mut state,
        );
        out.extend_from_slice(&buff[..len]);
        match result {
            BrotliResult::ResultSuccess => return Some(out).filter(|v| v.len() <= limit),
            BrotliResult::NeedsMoreOutput => {}
            _ => break,
        }
    }
    None
}

/// `IO::Compress::Brotli::bro($data)`
pub fn bro(mut data: &[u8]) -> Option<Vec<u8>> {
    // (these are the default quality and window size of the module)
    let params = BrotliEncoderParams { quality: 11, lgwin: 22, size_hint: data.len(), ..Default::default() };
    let mut out = Vec::new();
    BrotliCompress(&mut data, &mut out, &params).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for data in [&b""[..], b"a", &b"some text, some text ".repeat(100), &[0; 200_000]] {
            let z = bro(data).unwrap();
            assert_eq!(unbro(&z, data.len()).unwrap(), data);
            if !data.is_empty() {
                assert_eq!(unbro(&z, data.len() - 1), None);
                assert_eq!(unbro(&z[..z.len() - 1], data.len()), None);
            }
        }
    }

    #[test]
    fn stored() {
        // (an uncompressed stream made by ExifTool without the module)
        let data = b"\x0b\x01\x80abc\x03";
        assert_eq!(unbro(data, 3).unwrap(), b"abc");
        assert_eq!(unbro(b"\xff\xff\xff\xff", 100), None);
        assert_eq!(unbro(b"", 100), None);
    }
}
