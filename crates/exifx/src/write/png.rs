// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WritePNG.pl`: adding chunks with meta information to PNG images.

use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::registry::find_code;
use crate::engine::table::{require, table};
use crate::engine::tag::TagRef;
use crate::engine::ExifTool;
use crate::perl::sv::ScalarRef;
use crate::perl::zlib::{crc32, deflate};
use crate::perl::PStr;
use crate::psprintf;
use crate::write::writer::TagsById;

/// What has to be remembered while a PNG image is written.
#[derive(Default)]
pub struct PngState {
    /// `ADD_PNG`: tags that haven't been written yet.
    pub add: TagsById,
    /// `TextChunkType`: name of the chunk for the text that was made last.
    pub text_chunk: Option<&'static str>,
}

/// CRC of a chunk, as it is stored in the file. The name of the chunk is included.
///
/// @perl Image::ExifTool::PNG::CalculateCRC
pub fn chunk_crc(data: &[&[u8]]) -> [u8; 4] {
    data.iter().fold(0, |crc, d| crc32(d, crc)).to_be_bytes()
}

/// Encode data in ASCII Hex (max 72 chars per line).
///
/// @perl Image::ExifTool::PNG::HexEncode
pub fn hex_encode(data: &[u8]) -> Vec<u8> {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut hex = Vec::with_capacity(data.len() * 2 + data.len() / 36 + 1);
    for line in data.chunks(36) {
        hex.extend(line.iter().flat_map(|b| [DIGITS[(b >> 4) as usize], DIGITS[(b & 15) as usize]]));
        hex.push(b'\n');
    }
    hex
}

/// Write a chunk. The data includes its name. Returns true on success.
fn write_chunk(out: &OutFile, data: &[&[u8]]) -> bool {
    let len: usize = data.iter().map(|d| d.len()).sum();
    out.write((len.saturating_sub(4) as u32).to_be_bytes()) && data.iter().all(|d| out.write(d)) && out.write(chunk_crc(data))
}

/// Kinds of chunks for a directory.
enum Profile<'a> {
    /// ICC profile with this name, as compressed iCCP chunk.
    Icc(&'a PStr),
    /// EXIF information in a chunk of this type.
    Exif(&'a str),
    /// Profile with the type of ImageMagick, and the type in its header.
    Text(&'a str, &'a str),
}

/// Write profile chunk. Returns true on success.
///
/// @perl Image::ExifTool::PNG::WriteProfile
fn write_profile(out: &OutFile, profile: Profile, data: &[u8]) -> bool {
    match profile {
        Profile::Icc(name) => write_chunk(out, &[b"iCCP", name, b"\0\0", &deflate(data)]),
        Profile::Exif(chunk) => {
            if chunk.eq_ignore_ascii_case("zxif") {
                // (proposed compressed EXIF)
                let len = (data.len() as u32).to_be_bytes();
                return write_chunk(out, &[chunk.as_bytes(), b"\0", &len, &deflate(data)]);
            }
            write_chunk(out, &[chunk.as_bytes(), data]) // standard EXIF
        }
        Profile::Text(raw_type, header) => {
            // write as ASCII-hex encoded profile in zTXt chunk
            let header = psprintf!("\n%s profile\n%8d\n", header, data.len());
            let text = [&header[..], &hex_encode(data)].concat();
            // (one null for the end of the keyword, and the compression type 0=deflate)
            write_chunk(out, &[b"zTXtRaw profile type ", raw_type.as_bytes(), b"\0\0", &deflate(&text)])
        }
    }
}

/// New name for the ICC profile.
pub fn profile_name(et: &mut ExifTool) -> Option<PStr> {
    let info = table("PNG::Main").info("iCCP-name")?;
    let nv = et.get_new_value_hash(&info, None)?;
    et.get_new_value(&nv).map(|v| v.to_pstr())
}

/// Data of a new directory, or `None` if there is nothing to write.
fn new_directory(et: &mut ExifTool, dir: &mut DirInfo, table: &str) -> Option<PStr> {
    dir.parent = Some("PNG".into());
    et.write_directory(dir, crate::engine::table::table(table)).filter(|d| !d.is_empty())
}

fn named(name: &str) -> DirInfo {
    DirInfo { dir_name: Some(name.into()), ..DirInfo::default() }
}

/// Add iCCP-related chunks to the PNG image if necessary (must come before PLTE and IDAT).
///
/// @perl Image::ExifTool::PNG::Add_iCCP
pub fn add_iccp(et: &mut ExifTool, out: &OutFile) {
    if et.w.adds_dir("ICC_Profile") {
        // write new ICC data
        if let Some(data) = new_directory(et, &mut named("ICC_Profile"), "ICC_Profile::Main") {
            let name = profile_name(et).unwrap_or_else(|| "icm".into());
            if write_profile(out, Profile::Icc(&name), &data) {
                et.vprint(0, psprintf!("Created ICC profile with name '%s'\n", name));
                et.w.add_dirs.shift_remove(&b"ICC_Profile"[..]); // don't add it again
            }
        }
    }
    // must also add sRGB and gAMA before PLTE and IDAT
    let add = &mut et.state::<PngState>().add;
    let before: TagsById = [b"sRGB", b"gAMA"]
        .into_iter()
        .filter_map(|tag| add.shift_remove_entry(&crate::engine::tag::TagId::from(&tag[..])))
        .collect();
    if !before.is_empty() {
        let save = std::mem::replace(add, before);
        add_chunks(et, out, None);
        et.state::<PngState>().add = save;
    }
}

/// This is called after we edit an existing directory. On return, `out` is empty if the
/// directory is to be deleted. (`non_standard`: the location is non-standard, so it is updated
/// but not created from scratch.)
///
/// @perl Image::ExifTool::PNG::DoneDir
pub fn done_dir(et: &mut ExifTool, dir: impl AsRef<[u8]>, out: &ScalarRef, non_standard: bool) {
    require("Image/ExifTool/WritePNG.pl");
    let name = dir.as_ref();
    let dir = if name == b"IFD0" { b"EXIF" } else { name };
    // don't add this directory again unless this is in a non-standard location
    if !non_standard {
        et.w.add_dirs.shift_remove(dir);
        if dir == b"EXIF" {
            et.w.add_dirs.shift_remove(&b"IFD0"[..]);
        }
    } else if et.w.deletes(dir) || et.w.deletes(name) {
        et.vprint(0, psprintf!("  Deleting non-standard %s\n", PStr::from(dir)));
        *out.borrow_mut() = PStr::EMPTY.into();
    }
}

/// Generate tEXt, zTXt or iTXt data for writing, not including the 8-byte chunk header. The
/// type of the chunk is stored in the state.
///
/// @perl Image::ExifTool::PNG::BuildTextChunk
pub fn build_text_chunk(et: &mut ExifTool, tag: &PStr, info: &TagRef, val: &PStr, lang: Option<&PStr>) -> PStr {
    let lang = lang.filter(|l| l.truthy());
    let mut tag = tag.clone();
    let mut val = val.clone();
    // compress if specified
    let compress = et.options.compress.truthy();
    let (mut try_compress, mut international, mut encode) = (false, false, false);
    if info.is_sub_dir() {
        if info.name() == "XMP" {
            international = true; // write as iTXt but avoid encoding
            // (never compress XMP)
        } else {
            try_compress = true; // compress raw profile if possible
        }
    } else {
        try_compress = compress;
        if let Some(lang) = lang {
            international = true; // write as iTXt if it has a language code
            // remove language code from tagID
            if let Some(t) = tag.strip_suffix(&lang[..]).and_then(|t| t.strip_suffix(b"-")) {
                tag = t.into();
            }
        } else if et.options.charset.to_pstr() != "Latin" && !val.is_ascii() {
            international = true; // write as iTXt if it contains non-Latin special characters
        } else if info.flag("iTXt") {
            international = true; // write as iTXt if specified in user-defined tag
        }
        encode = international;
    }
    let mut compressed = None;
    if try_compress {
        // only compress if it actually saves space
        compressed = Some(deflate(&val)).filter(|c| c.len() < val.len());
        // warn if any user-specified compression fails
        if compressed.is_none() && !info.is_sub_dir() {
            et.warn_minor(format!("PNG:{} not compressed (uncompressed data is smaller)", info.name()), 1);
        }
    }
    // decide whether to write as iTXt, zTXt or tEXt
    let (chunk, extra): (_, Vec<u8>) = if international {
        let method: &[u8] = if compressed.is_some() { b"\x01\0" } else { b"\0\0" };
        // iTXt is encoded as UTF-8 (but note that XMP is already UTF-8)
        if encode {
            val = et.encode(&val, "UTF8", None);
        }
        ("iTXt", [method, lang.map_or(b"", |l| &l[..]), b"\0\0"].concat())
    } else if compressed.is_some() {
        ("zTXt", b"\0".to_vec())
    } else {
        ("tEXt", Vec::new())
    };
    et.state::<PngState>().text_chunk = Some(chunk);
    [&tag[..], b"\0", &extra, compressed.as_deref().unwrap_or(&val)].concat().into()
}

/// Add any outstanding new chunks to the PNG image: the given directory, or all except EXIF
/// ('IFD0'), including PNG tags. Returns true on success.
///
/// @perl Image::ExifTool::PNG::AddChunks
pub fn add_chunks(et: &mut ExifTool, out: &OutFile, dir: Option<&str>) -> bool {
    require("Image/ExifTool/WritePNG.pl");
    let mut ok = true;
    let dirs = match dir {
        Some(dir) => vec![PStr::from(dir)], // don't add any PNG tags
        None => {
            // add all PNG tags once
            let mut tags: Vec<_> = std::mem::take(&mut et.state::<PngState>().add)
                .into_iter()
                .map(|(id, info)| (id.to_pstr(), info))
                .collect();
            tags.sort_by(|a, b| a.0.cmp(&b.0));
            for (tag, info) in tags {
                ok &= add_tag(et, out, &tag, &info);
            }
            // add all directories
            let mut dirs: Vec<PStr> = et.w.add_dirs.keys().cloned().collect();
            dirs.sort();
            dirs
        }
    };
    // create any necessary directories
    for name in dirs {
        // make sure we want to add it first, and
        // wait until specifically asked to write EXIF 'IFD0'
        if !et.w.adds_dir(&name) || (name == "IFD0" && dir.is_none()) {
            continue;
        }
        match add_directory(et, out, &name) {
            Some(written) => ok &= written,
            None => continue,
        }
        et.w.add_dirs.shift_remove(&name); // don't add again
    }
    ok
}

/// Write a new PNG tag if necessary.
fn add_tag(et: &mut ExifTool, out: &OutFile, tag: &PStr, info: &TagRef) -> bool {
    if info.flag("FakeTag") {
        return true; // (iCCP-name)
    }
    let Some(nv) = et.get_new_value_hash(info, None) else { return true };
    // (native PNG information is always preferred, so don't rely on just IsCreating)
    if !nv.is_creating() && et.is_overwriting(&nv, None) <= 0 {
        return true;
    }
    let Some(val) = et.get_new_value(&nv) else { return true };
    if nv.edit_only.get() {
        return true;
    }
    let data = val.data();
    let written = if info.table() == Some(table("PNG::TextualData")) {
        let lang = info.lang_code();
        let data = build_text_chunk(et, tag, info, &data, lang.as_ref());
        let chunk = et.state::<PngState>().text_chunk.take().unwrap_or("tEXt");
        write_chunk(out, &[chunk.as_bytes(), &data])
    } else {
        write_chunk(out, &[tag, &data])
    };
    et.verbose_value(format!("+ PNG:{}", info.name()), &val, "");
    et.w.changed += 1;
    written
}

/// Create a directory. Returns whether it was written, or `None` if it can't be stored in PNG
/// images.
fn add_directory(et: &mut ExifTool, out: &OutFile, name: &PStr) -> Option<bool> {
    let mut dir = DirInfo { dir_name: Some(name.clone()), parent: Some("PNG".into()), ..DirInfo::default() };
    let written = match &name[..] {
        b"IFD0" => {
            let chunk = "eXIf"; // (zxIf was not adopted)
            et.vprint(0, format!("Creating {chunk} chunk:\n"));
            et.tiff_type = "APP1".into();
            let write = find_code("Image::ExifTool::WriteTIFF");
            let data = et.write_directory_with(&mut dir, table("Exif::Main"), Some(&write)).filter(|d| !d.is_empty());
            data.is_none_or(|d| write_profile(out, Profile::Exif(chunk), &d))
        }
        b"XMP" => {
            et.vprint(0, "Creating XMP iTXt chunk:\n");
            dir.set("ReadOnly", 1);
            // the packet is read-only (because of CRC)
            let data = new_directory(et, &mut dir, "XMP::Main")
                .and_then(|mut d| super::xmp::validate_xmp(&mut d, 'r').then_some(d));
            // (previously, XMP was created as a non-standard XMP profile chunk,
            // but now write XMP iTXt chunk according to XMP specification)
            data.is_none_or(|d| write_chunk(out, &[b"iTXtXML:com.adobe.xmp\0\0\0\0\0", &d]))
        }
        b"IPTC" => {
            et.warn_minor("Creating non-standard IPTC in PNG", 1);
            et.vprint(0, "Creating IPTC profile:\n");
            // write new IPTC data (stored in a Photoshop directory)
            dir.dir_name = Some("Photoshop".into());
            let data = new_directory(et, &mut dir, "Photoshop::Main");
            data.is_none_or(|d| write_profile(out, Profile::Text("iptc", "IPTC"), &d))
        }
        b"ICC_Profile" => {
            et.vprint(0, "Creating ICC profile:\n");
            // write new ICC data (only done if we couldn't create iCCP chunk)
            new_directory(et, &mut dir, "ICC_Profile::Main").is_none_or(|d| {
                let ok = write_profile(out, Profile::Text("icm", "ICC"), &d);
                et.warn("Wrote ICC as a raw profile (no Compress::Zlib)");
                ok
            })
        }
        b"PNG-pHYs" => {
            et.vprint(0, "Creating pHYs chunk (default 2834 pixels per meter):\n");
            let blank = PStr::from_static(b"\0\0\x0b\x12\0\0\x0b\x12\x01"); // 2834 pixels per meter (72 dpi)
            dir.data_pt = Some(blank);
            let data = new_directory(et, &mut dir, "PNG::PhysicalPixel");
            data.is_none_or(|d| write_chunk(out, &[b"pHYs", &d])) // CRC includes chunk name
        }
        _ => return None,
    };
    Some(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tag::{SubDir, TagInfo};
    use crate::perl::Sv;

    /// Output of HexEncode in Perl.
    #[test]
    fn hexadecimal_text() {
        let text = "0123456789".repeat(8);
        let expected = "303132333435363738393031323334353637383930313233343536373839303132333435\n\
                        363738393031323334353637383930313233343536373839303132333435363738393031\n\
                        3233343536373839\n";
        assert_eq!(hex_encode(text.as_bytes()), expected.as_bytes());
        assert_eq!(hex_encode(b""), b"");
    }

    #[test]
    fn checksums() {
        // the IEND chunk of all images
        assert_eq!(chunk_crc(&[b"IEND"]), [0xae, 0x42, 0x60, 0x82]);
        assert_eq!(chunk_crc(&[b"IE", b"", b"ND"]), [0xae, 0x42, 0x60, 0x82]);
    }

    /// Kinds of text chunks. (Values from BuildTextChunk in Perl.)
    #[test]
    fn text_chunks() {
        let short = "short".to_string();
        let long = "a".repeat(100);
        let accents = "caf\u{e9}".repeat(20);
        let zip = b"\x78\x9c\x4b\x4c\xa4\x3d\0\0\x7a\x47\x25\xe5";
        let zip_accents = b"\x78\x9c\x4b\x4e\x4c\x3b\xbc\x32\x99\xb6\x04\0\x22\x2e\x33\xb9";
        let plain = |v: &str| v.as_bytes().to_vec();
        // attributes of the tag, value, Compress option, language -> type, header, value
        type Test<'a> = (&'a str, &'a str, bool, Option<&'a str>, &'a str, &'a [u8], Vec<u8>);
        let tests: Vec<Test> = vec![
            ("Title", &short, false, None, "tEXt", b"Title\0", plain(&short)),
            ("Title", &short, true, None, "tEXt", b"Title\0", plain(&short)),
            ("Title", &short, false, Some("de-DE"), "iTXt", b"Title\0\0\0de-DE\0\0", plain(&short)),
            ("iTXt", &short, false, None, "iTXt", b"Title\0\0\0\0\0", plain(&short)),
            ("XMP", &short, false, Some("de-DE"), "iTXt", b"Title-de-DE\0\0\0de-DE\0\0", plain(&short)),
            ("Title", &long, false, None, "tEXt", b"Title\0", plain(&long)),
            ("IPTC", &long, false, None, "zTXt", b"Title\0\0", zip.to_vec()),
            ("Title", &long, true, None, "zTXt", b"Title\0\0", zip.to_vec()),
            ("Title", &long, true, Some("de-DE"), "iTXt", b"Title\0\x01\0de-DE\0\0", zip.to_vec()),
            ("XMP", &long, true, None, "iTXt", b"Title\0\0\0\0\0", plain(&long)),
            ("Title", &accents, false, None, "iTXt", b"Title\0\0\0\0\0", plain(&accents)),
            ("Title", &accents, true, None, "iTXt", b"Title\0\x01\0\0\0", zip_accents.to_vec()),
            ("IPTC", &accents, false, None, "zTXt", b"Title\0\0", zip_accents.to_vec()),
        ];
        for (kind, val, compress, lang, chunk, header, data) in tests {
            let mut et = ExifTool::new();
            et.options.compress = Sv::from(compress as i64);
            let info = TagInfo::new(kind);
            match kind {
                "XMP" | "IPTC" => info.set_sub_dir(Some(SubDir::default())),
                "iTXt" => info.set("iTXt", 1),
                _ => {}
            }
            let tag = lang.map_or_else(|| "Title".to_string(), |l| format!("Title-{l}"));
            let lang = lang.map(PStr::from);
            let text = build_text_chunk(&mut et, &tag.into(), &info.into_ref(), &val.into(), lang.as_ref());
            assert_eq!(et.state::<PngState>().text_chunk, Some(chunk), "{kind} {lang:?}");
            assert_eq!(text, [header, &data].concat()[..], "{kind} {lang:?}");
        }
    }
}
