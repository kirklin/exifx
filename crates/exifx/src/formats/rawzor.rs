// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Rawzor.pm`: images compressed by Rawzor (RWZ).

use crate::value::ToSize;
use crate::codec::bunzip2::bunzip2;
use crate::engine::ExifTool;
use crate::engine::binary::{get16u, get32u, get64u, get64u_sv, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::value::{num, Str};
use crate::value::string::substr;

/// Newest supported version of Rawzor images (1.99)
const IMPLEMENTED_VERSION: i64 = 199;

/// Extract information from a Rawzor file. The metadata of the original image is
/// decompressed and extracted as well.
pub fn process_rwz(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // read the Rawzor file header:
    //  0 string - "rawzor" signature
    //  6 int16u - Required SDK version
    //  8 int16u - Creator SDK version
    // 10 int64u - RWZ file size
    // 18 int64u - original raw file size
    // 26 undef[12] - reserved
    // 38 int64u - metadata offset
    let Some(header) = raf.read_exact(46).filter(|b| b.starts_with(b"rawzor")) else { return 0 };

    set_order(Order::Little);
    let version = get16u(&header, 6);
    let orig_size = get64u_sv(&header, 18);
    let table = table("Rawzor::Main");
    et.handle_tag(table, "RawzorRequiredVersion", version);
    et.handle_tag(table, "RawzorCreatorVersion", get16u(&header, 8));
    et.handle_tag(table, "OriginalFileSize", orig_size.clone());
    if let Some(factor) = num::div(&orig_size, &get64u_sv(&header, 10)) {
        et.handle_tag(table, "CompressionFactor", factor);
    }
    let orig_size = get64u(&header, 18) as u64;
    if orig_size > 200_000_000 {
        et.warn("Original file too large to extract metadata");
        return 1;
    }
    // check version numbers
    if version > IMPLEMENTED_VERSION {
        et.warn(format!("Version {version} Rawzor images not yet supported"));
        return 1;
    }
    let offset = get64u(&header, 38) as u64;
    if offset > 0x7fff_ffff {
        et.warn("Bad metadata offset");
        return 1;
    }
    // read the metadata header:
    //  0 int64u - metadata section 0 end (offset in original file)
    //  8 int64u - metadata section 1 start
    // 16 int64u - metadata section 1 end
    // 24 int64u - metadata section 2 start
    // 32 undef[4] - reserved
    // 36 int32u - original metadata size
    // 40 int32u - compressed metadata size
    let Some(meta) = raf.read_at(offset as i64, 44) else {
        et.warn("Error reading metadata header");
        return 1;
    };
    if get32u(&meta, 36) != 0 {
        et.set("DontValidateImageData", 1);
        match read_metadata(&raf, &meta, orig_size) {
            // extract original information by calling ExtractInfo recursively
            Ok(data) => et.extract_embedded(Raf::from_data(data)),
            Err(msg) => {
                et.warn(msg);
                return 1;
            }
        };
    }
    // set OriginalFileType from FileType of original file
    // then change FileType and MIMEType to indicate a Rawzor image
    let file_type = et.get("FileType");
    if file_type.truthy() {
        et.handle_tag(table, "OriginalFileType", file_type);
        et.override_file_type("RWZ", None, None);
    } else {
        et.handle_tag(table, "OriginalFileType", "Unknown");
        et.set_file_type();
    }
    1
}

/// Read and decompress the metadata, and re-assemble the original file (sans image data).
/// Returns an error message if something is wrong.
fn read_metadata(raf: &Raf, header: &[u8], orig_size: u64) -> Result<Str, &'static str> {
    const DAMAGED: &str = "Error uncompressing image metadata";
    let meta_size = get32u(header, 36);
    // validate the metadata header and read the compressed metadata
    let [end0, pos1, end1, pos2] = [0, 8, 16, 24].map(|p| i128::from(get64u(header, p) as u64));
    let orig_size = i128::from(orig_size);
    let rest = orig_size - pos2;
    let sorted = end0 <= pos1 && pos1 <= end1 && end1 <= pos2 && pos2 <= orig_size;
    let size = i128::from(meta_size);
    let is_valid = sorted
        && end0 + (end1 - pos1) + rest == size
        && size + (pos1 - end0) + (pos2 - end1) == orig_size;
    let data = raf.read_exact(get32u(header, 40)).filter(|_| is_valid).ok_or("Error reading image metadata")?;
    // uncompress the metadata
    let meta = bunzip2(&data, meta_size.to_size()).filter(|m| m.len() as i64 == meta_size).ok_or(DAMAGED)?;
    let mut out: Vec<u8> = Vec::with_capacity(orig_size as usize);
    let part = |from: i128, len: i128| substr(&meta, from as i64, len as i64);
    out.extend_from_slice(part(0, end0));
    out.resize(out.len() + (pos1 - end0) as usize, 0);
    out.extend_from_slice(part(end0, end1 - pos1));
    out.resize(out.len() + (pos2 - end1) as usize, 0);
    out.extend_from_slice(part(end0 + end1 - pos1, rest));
    Ok(out.into())
}
