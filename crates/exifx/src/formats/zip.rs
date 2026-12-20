// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `ZIP.pm`: ZIP, RAR and GZIP archives.
//!
//! Many other formats are ZIP archives. Those that have their own module are recognized here:
//! Office Open XML, iWork and Capture One EIP.

mod archive;

pub use archive::{Failure, Member, Zip};

use super::{capture_one, iwork, ooxml};
use crate::engine::binary::{get16u, get32u, get8u, le32, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, require, table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::ExifTool;
use crate::perl::{num, Hv, PStr, Sv};
use crate::{groups, pdata, rx};

/// Read unsigned LEB (Little Endian Base) from file.
///
/// @perl Image::ExifTool::ZIP::ReadULEB
fn read_uleb(raf: &Raf) -> Sv {
    let mut val = Sv::Int(0);
    let mut shift = 0u32;
    while let Some(&b) = raf.read(1).first() {
        // (what doesn't fit is lost)
        let part = u64::from(b & 0x7f).checked_shl(shift).unwrap_or(0);
        val = num::add(&val, &Sv::uint(part));
        if b & 0x80 == 0 {
            break;
        }
        shift = shift.saturating_add(7);
    }
    val
}

/// Remind of the Duplicates option if there was more than one file.
fn check_duplicates(et: &mut ExifTool, count: i64) {
    if count > 1 && !et.options.duplicates.truthy() {
        et.warn_minor(format!("Use the Duplicates option to extract tags for all {count} files"), 1);
    }
}

/// Extract information from a RAR file.
///
/// @perl Image::ExifTool::ZIP::ProcessRAR
fn process_rar(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let magic = raf.read(7);
    let count = if magic == b"Rar!\x1a\x07\0" {
        // RARv4
        process_rar4(et, &raf)
    } else if magic == b"Rar!\x1a\x07\x01" && raf.read(1) == b"\0" {
        // RARv5
        process_rar5(et, &raf)
    } else {
        return 0;
    };
    et.doc_num = Sv::Int(0);
    check_duplicates(et, count);
    1
}

/// Read the blocks of a RAR file before version 5, and return the number of files.
fn process_rar4(et: &mut ExifTool, raf: &Raf) -> i64 {
    let mut doc_num = 0;
    et.set_file_type();
    set_order(Order::Little);
    et.handle_tag(table("ZIP::RAR5"), "FileVersion", "RAR v4");
    let rar = table("ZIP::RAR");
    // read block header
    while let Some(head) = raf.read_exact(7) {
        let (block, flags) = (get8u(&head, 2), get16u(&head, 3));
        let mut size = get16u(&head, 5) - 7;
        if flags & 0x8000 != 0 {
            let Some(add) = raf.read_exact(4) else { break };
            size += get32u(&add, 0) - 4;
        }
        if size < 0 {
            break;
        }
        // ignore blocks with no data
        if size == 0 {
            continue;
        }
        // don't try to read very large blocks unless LargeFileSupport is enabled
        if size >= 0x8000_0000 {
            let large = et.option("LargeFileSupport");
            if !large.truthy() {
                et.warn("Large block encountered. Aborting.");
                break;
            } else if large.str_eq("2") {
                et.warn("Processing large block (LargeFileSupport is 2)");
            }
        }
        if block == 0x74 {
            // file block: read maximum 4 KB
            let n = size.min(4096);
            let Some(data) = raf.read_exact(n) else { break };
            // add compressed size to start of data so we can extract it with the other tags
            let data = [&(size as u32).to_le_bytes(), &data[..]].concat();
            doc_num += 1;
            et.doc_num = Sv::Int(doc_num);
            et.process_directory(&mut DirInfo { data_pt: Some(data.into()), ..DirInfo::default() }, rar);
            size -= n;
        } else if block == 0x75 && size > 6 {
            // comment block
            let Some(data) = raf.read_exact(size) else { break };
            // save comment, only if "Stored" (this is untested)
            if get8u(&data, 3) == 0x30 {
                et.found_tag("Comment", data.slice(6..));
            }
            continue;
        }
        // seek to the start of the next block
        if size != 0 && !raf.seek(size, 1) {
            break;
        }
    }
    doc_num
}

/// Read a RAR file of version 5, and return the number of files.
fn process_rar5(et: &mut ExifTool, raf: &Raf) -> i64 {
    let mut doc_num = 0;
    et.set_file_type();
    let rar = table("ZIP::RAR5");
    et.handle_tag(rar, "FileVersion", "RAR v5");
    et.indent.push_str("| ");
    // loop through header blocks
    loop {
        raf.seek(4, 1); // skip header CRC
        let head_size = read_uleb(raf).to_int();
        if head_size == 0 {
            break;
        }
        // read the header, which has a reader of its own
        let Some(header) = raf.read_exact(head_size) else { break };
        let header = Raf::from_data(header);
        let head_type = read_uleb(&header).to_int();
        if head_type == 4 {
            // encryption block
            et.warn("File is encrypted.");
            break;
        }
        // skip over all headers except file or service header
        if head_type != 2 && head_type != 3 {
            continue;
        }
        if head_type == 2 {
            et.verbose_dir("RAR5 file", None, Some(head_size));
        }
        let head_flag = read_uleb(&header).to_int();
        read_uleb(&header); // skip extraSize
        let mut data_size = 0;
        if head_flag & 0x0002 != 0 {
            // compressed data size
            let size = read_uleb(&header);
            data_size = size.to_int();
            if head_type == 3 {
                raf.seek(data_size, 1); // skip service data section
                continue;
            }
            et.handle_tag(rar, "CompressedSize", size);
        } else if head_type == 3 {
            continue; // all done with service header
        }
        if !read_rar5_file(et, &header, rar) {
            break;
        }
        doc_num += 1;
        et.doc_num = Sv::Int(doc_num);
        raf.seek(data_size, 1); // skip data section
    }
    et.indent.truncate(et.indent.len() - 2);
    doc_num
}

/// Read the rest of a file header of RAR version 5. Returns false if it is incomplete.
fn read_rar5_file(et: &mut ExifTool, header: &Raf, rar: Table) -> bool {
    let file_flag = read_uleb(header).to_int();
    let uncompressed_size = read_uleb(header);
    if file_flag & 0x0008 == 0 {
        et.handle_tag(rar, "UncompressedSize", uncompressed_size);
    }
    read_uleb(header); // skip file attributes
    if file_flag & 0x0002 != 0 {
        let Some(time) = header.read_exact(4) else { return false };
        // (untested)
        et.handle_tag(rar, "ModifyDate", le32(&time, 0));
    }
    if file_flag & 0x0004 != 0 {
        header.seek(4, 1); // skip CRC if present
    }
    read_uleb(header); // skip compressionInfo
    et.handle_tag(rar, "OperatingSystem", read_uleb(header));
    // get filename
    let Some(len) = header.read_exact(1) else { return false };
    let Some(name) = header.read_exact(get8u(&len, 0)) else { return false };
    et.handle_tag(rar, "ArchivedFileName", name.trim_nulls());
    true
}

/// Extract information from a GNU ZIP file.
///
/// @perl Image::ExifTool::ZIP::ProcessGZIP
fn process_gzip(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let head = raf.read(10);
    if !head.starts_with(b"\x1f\x8b\x08") {
        return 0;
    }
    et.set_file_type();
    set_order(Order::Little);
    let gzip = table("ZIP::GZIP");
    let byte = |i: usize| head.get(i).map(|&b| i64::from(b));
    let flags = byte(3);
    et.handle_tag(gzip, 2, byte(2));
    et.handle_tag(gzip, 3, flags);
    // (ExifTool can't read files which end before this)
    et.handle_tag(gzip, 4, (head.len() >= 8).then(|| get32u(&head, 4)));
    et.handle_tag(gzip, 8, byte(8));
    et.handle_tag(gzip, 9, byte(9));

    // extract file name and comment if they exist
    let flags = flags.unwrap_or(0);
    if flags & 0x18 == 0 {
        return 1;
    }
    if flags & 0x04 != 0 {
        // skip extra field
        let Some(len) = raf.read_exact(2) else { return 1 };
        if raf.read_exact(get16u(&len, 0)).is_none() {
            return 1;
        }
    }
    let mut data = raf.read(4096);
    if data.is_empty() {
        return 1;
    }
    // loop for ArchivedFileName (10) and Comment (11) tags
    for (tag, mask) in [(10, 0x08), (11, 0x10)] {
        if flags & mask == 0 {
            continue;
        }
        let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
        // (the doc specifies the string should be ISO 8859-1,
        // but in OS X it seems to be UTF-8, so don't translate
        // it because I could just as easily screw it up)
        et.handle_tag(gzip, tag, data.slice(..end));
        if end >= data.len() {
            break;
        }
        data = data.slice(end + 1..);
    }
    1
}

/// Extract the attributes of a file in an archive. This is for the main ZIP table.
///
/// @perl Image::ExifTool::ZIP::HandleMember
pub fn handle_member(et: &mut ExifTool, member: &Member) {
    let zip = table("ZIP::Main");
    et.handle_tag(zip, 2, member.version_needed);
    et.handle_tag(zip, 3, member.bit_flag);
    et.handle_tag(zip, 4, member.method);
    et.handle_tag(zip, 5, member.date_time);
    et.handle_tag(zip, 7, member.crc32);
    et.handle_tag(zip, 9, Sv::uint(member.compressed_size));
    et.handle_tag(zip, 11, Sv::uint(member.uncompressed_size));
    et.handle_tag_with(zip, 15, member.name(), Parms { is_wide: member.has_wide_name(), ..Parms::default() });
    if !member.comment.is_empty() {
        et.handle_tag(zip, "_com", &member.comment);
    }
}

/// Look for a file in an archive, and tell about it.
///
/// @perl Image::ExifTool::ZIP::ExtractFile
fn extract_file(et: &mut ExifTool, zip: &Zip, file: &str) -> Option<usize> {
    et.vprint(1, format!("  (Extracting '{file}' from zip archive)\n"));
    zip.member_named(file)
}

/// Open an archive, or explain why it can't be done.
fn open(et: &mut ExifTool, raf: &Raf) -> Option<Zip> {
    let is_file = !raf.is_mem() && !raf.is_pipe();
    et.vprint(1, "  --- using Archive::Zip ---\n");
    let mut zip = if is_file { Zip::from_file(raf) } else { Zip::from_data(raf.slurp()) };
    if is_file && matches!(zip, Err(Failure::Io)) && raf.len().is_some_and(|n| n < 100_000_000) {
        // try again, reading it into memory this time
        zip = Zip::from_data(raf.slurp());
    }
    let err = match zip {
        Ok(zip) => return Some(zip),
        Err(Failure::Format) => "Format error",
        Err(Failure::Io) => "IO error",
        Err(Failure::Error) => "Error 2",
    };
    et.warn(format!("{err} reading ZIP file"));
    None
}

/// Extract information from a ZIP file.
///
/// @perl Image::ExifTool::ZIP::ProcessZIP, Image::ExifTool::ZIP::WarnProc
fn process_zip(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(head) = raf.read_exact(30).filter(|d| d.starts_with(b"PK\x03\x04")) else { return 0 };
    let count = match open(et, &raf) {
        Some(mut zip) => process_archive(et, &mut zip),
        // process the ZIP file by hand if it is damaged
        None => process_headers(et, &raf, head),
    };
    et.doc_num = Sv::Undef;
    check_duplicates(et, count);
    1
}

/// Process an archive according to its type. Returns the number of files if their attributes
/// were extracted.
fn process_archive(et: &mut ExifTool, zip: &mut Zip) -> i64 {
    // extract zip file comment
    if !zip.comment.is_empty() {
        et.found_tag("Comment", &zip.comment);
    }
    // check for an Office Open file (DOCX, etc)
    // --> read '[Content_Types].xml' to determine the file type
    let mut mime = None;
    if let Some(i) = extract_file(et, zip, "[Content_Types].xml") {
        mime = zip.contents(i).ok().and_then(|d| office_type(&d));
    }
    // check for docProps if we couldn't find a MIME type
    if mime.is_some() || !zip.members_matching(rx!(r"^docProps/.*\.(xml|XML)$")).is_empty() {
        require("Image::ExifTool::OOXML");
        ooxml::process_docx(et, zip, mime);
        return 0;
    }
    // check for an EIP file
    if !zip.members_matching(rx!(r"^CaptureOne/.*\.(cos|COS)$")).is_empty() {
        require("Image::ExifTool::CaptureOne");
        capture_one::process_eip(et, zip);
        return 0;
    }
    // check for an iWork file
    let iwork_files =
        rx!(r"(?i)^(index\.(xml|apxl)|QuickLook/Thumbnail\.jpg|[^/]+\.(pages|numbers|key)/Index.(zip|xml|apxl))$");
    if !zip.members_matching(iwork_files).is_empty() {
        require("Image::ExifTool::iWork");
        iwork::process_iwork(et, zip);
        return 0;
    }
    // check for an Open Document, IDML or EPUB file
    if let Some(i) = extract_file(et, zip, "mimetype") {
        let mime = zip.contents(i).unwrap_or_default();
        if let Some(c) = rx!(r"([\x21-\xfe]+)"; "s").captures(&mime) {
            // clean up MIME type just in case (note that MIME is case insensitive)
            if process_open_document(et, zip, &c[1].to_ascii_lowercase()) {
                return 0;
            }
        }
    }
    // otherwise just extract general ZIP information
    process_members(et, zip)
}

/// Get the MIME type of an Office Open file from `[Content_Types].xml`.
fn office_type(data: &[u8]) -> Option<PStr> {
    // first look for the main document with the expected name
    let known = rx!(
        r#"\sPartName\s*=\s*['"](?:/ppt/presentation.xml|/word/document.xml|/xl/workbook.xml)['"][^>]*
           \sContentType\s*=\s*(['"])([^"']+)\.main(\+xml)?\1"#;
        "x"
    );
    // then look for the main part
    let main_part = rx!(r#"<Override[^>]*\sPartName[^<]+\sContentType\s*=\s*(['"])([^"']+)\.main(\+xml)?\1"#);
    // and if all else fails, use the default main
    let default = rx!(r#"ContentType\s*=\s*(['"])([^"']+)\.main(\+xml)?\1"#);
    let found = known.captures(data).or_else(|| main_part.captures(data)).or_else(|| default.captures(data));
    found.map(|c| c.pstr(2)).filter(|m| m.truthy())
}

/// Extract information from an Open Document, IDML or EPUB file. Returns false if it is
/// something else.
fn process_open_document(et: &mut ExifTool, zip: &mut Zip, mime: &[u8]) -> bool {
    let mime = PStr::copy_from(mime);
    let known = pdata!("ZIP.pm/openDocType").lookup(&mime);
    et.set_file_and_mime_type(Some(known.map_or("ZIP", |n| n.text())), Some(mime.clone()), None);
    if known.is_none() {
        et.warn([b"Unrecognized MIMEType ", &mime[..]].concat());
    }
    // extract Open Document metadata from "meta.xml"
    let meta = extract_file(et, zip, "meta.xml")
        // IDML files have metadata in a different place
        .or_else(|| extract_file(et, zip, "META-INF/metadata.xml"));
    if let Some(data) = meta.and_then(|i| zip.contents(i).ok()) {
        let mut dir = DirInfo { dir_name: Some("XML".into()), dir_start: None, ..DirInfo::from_data(data) };
        process_xml(et, &mut dir, table("XMP::Main"));
    }
    // process rootfile of EPUB container if applicable
    let mut found = meta.is_some();
    if !found || mime == "application/epub+zip" {
        found |= process_root_file(et, zip);
    }
    if known.is_none() && !found {
        return false; // continue on to list ZIP contents...
    }
    // extract preview image(s) from "Thumbnails" directory if they exist
    for (ext, tag) in [("jpg", "PreviewImage"), ("png", "PreviewPNG")] {
        let thumb = extract_file(et, zip, &format!("Thumbnails/thumbnail.{ext}"));
        if let Some(data) = thumb.and_then(|i| zip.contents(i).ok()) {
            et.found_tag(tag, data);
        }
    }
    true // all done since we recognized the MIME type or found metadata
}

/// Process XML, avoiding structure warnings when copying from it.
fn process_xml(et: &mut ExifTool, dir: &mut DirInfo, table: Table) {
    let old_warn = et.get("NO_STRUCT_WARN");
    et.set("NO_STRUCT_WARN", 1);
    et.process_directory(dir, table);
    et.set("NO_STRUCT_WARN", old_warn);
}

/// Process the metadata in the root file of an EPUB container. Returns false if there is no
/// such file.
fn process_root_file(et: &mut ExifTool, zip: &mut Zip) -> bool {
    let container = extract_file(et, zip, "META-INF/container.xml").and_then(|i| zip.contents(i).ok());
    let Some(container) = container else { return false };
    let Some(c) = rx!(r#"<rootfile\s+[^>]*?\bfull-path=(['"])(.*?)\1"#; "s").captures(&container) else {
        return false;
    };
    // load the rootfile data (OPF extension; contains XML metadata)
    let Some(i) = zip.member_named(&c[2]) else { return false };
    let Ok(mut data) = zip.contents(i) else { return true };
    // use opf:event to generate more meaningful tag names for dc:date
    let dates = rx!(r#"<dc:date opf:event="(\w+)">([^<]+)</dc:date>"#; "s");
    let renamed = dates.replace_all(&data, |c| {
        let tag = [&c[1], b"Date"].concat();
        let dc = table("XMP::dc");
        if !dc.contains(&tag[..]) {
            add_tag_to_table(dc, &tag[..], date_tag(&tag), false);
        }
        [b"<dc:", &tag[..], b">", &c[2], b"</dc:", &tag, b">"].concat().into()
    });
    if let Some(d) = renamed {
        data = d;
    }
    let ignore: Hv = [("package".into(), Sv::Int(1)), ("metadata".into(), Sv::Int(1))].into_iter().collect();
    let mut dir = DirInfo { dir_start: None, ..DirInfo::from_data(data) }.with("IgnoreProp", Sv::hash(ignore));
    process_xml(et, &mut dir, table("XMP::XML"));
    true
}

/// Definition of a date/time tag for the Dublin Core table.
fn date_tag(id: &[u8]) -> TagInfo {
    let mut name = id.to_vec();
    if let Some(c) = name.first_mut() {
        c.make_ascii_uppercase();
    }
    let info = TagInfo::from_sv(&pdata!("Image::ExifTool::XMP::dateTimeInfo").to_sv());
    info.set("Name", name);
    info.set("List", "Seq");
    if info.groups().is_none() {
        info.set_groups(groups!(2 => "Time"));
    }
    info
}

/// Tag for a file that is extracted from a general archive. (`meta.json` is processed.)
fn special_file(name: &[u8]) -> Option<&'static str> {
    Some(match name {
        b"meta.json" => "",
        b"previews/preview.png" => "PreviewPNG",
        b"preview.jpg" => "PreviewImage",               // (iWork 2013 files)
        b"preview-web.jpg" => "OtherImage",             // (iWork 2013 files)
        b"preview-micro.jpg" => "ThumbnailImage",       // (iWork 2013 files)
        b"QuickLook/Thumbnail.jpg" => "ThumbnailImage", // (iWork 2009 files)
        b"QuickLook/Preview.pdf" => "PreviewPDF",       // (iWork 2009 files)
        _ => return None,
    })
}

/// Extract the attributes of all files, and some special files. Returns the number of files.
fn process_members(et: &mut ExifTool, zip: &mut Zip) -> i64 {
    et.set_file_type();
    let mut iwork_type = None;
    let mut doc_num = 0;
    for i in 0..zip.len() {
        doc_num += 1;
        et.doc_num = Sv::Int(doc_num);
        handle_member(et, &zip.members()[i]);
        let file = zip.members()[i].name().clone();
        // extract things from Sketch files
        if let Some(tag) = special_file(&file) {
            let Ok(data) = zip.contents(i) else {
                et.warn([b"Error extracting ", &file[..]].concat());
                continue;
            };
            if tag.is_empty() {
                et.extract_embedded(Raf::from_data(data));
                if rx!(r"sketch"; "i").is_match(&et.raw_value("App").to_pstr()) {
                    et.override_file_type("SKETCH", None, None);
                }
            } else {
                et.found_tag(tag, data);
            }
        } else if file == "Index/Document.iwa" && iwork_type.is_none() {
            let ext = et.file_ext.clone().unwrap_or_default();
            iwork_type = Some(pdata!("ZIP.pm/iWorkType").lookup(&ext).map_or("PAGES", |n| n.text()));
        } else if let Some(t) = pdata!("ZIP.pm/iWorkFile").lookup(&file) {
            iwork_type = Some(t.text());
        }
    }
    if let Some(t) = iwork_type {
        et.override_file_type(t, None, None);
    }
    doc_num
}

/// Process the ZIP file by hand: extract the values in the local header of each file.
/// `data` is the start of the first header. Returns the number of files.
fn process_headers(et: &mut ExifTool, raf: &Raf, mut data: PStr) -> i64 {
    let mut doc_num = 0;
    et.vprint(1, "  -- processing as binary data --\n");
    raf.seek(30, 0);
    et.set_file_type();
    set_order(Order::Little);

    //  A.  Local file header:
    //  local file header signature     0) 4 bytes  (0x04034b50)
    //  version needed to extract       4) 2 bytes
    //  general purpose bit flag        6) 2 bytes
    //  compression method              8) 2 bytes
    //  last mod file time             10) 2 bytes
    //  last mod file date             12) 2 bytes
    //  crc-32                         14) 4 bytes
    //  compressed size                18) 4 bytes
    //  uncompressed size              22) 4 bytes
    //  file name length               26) 2 bytes
    //  extra field length             28) 2 bytes
    loop {
        let len = get16u(&data, 26) + get16u(&data, 28);
        let Some(more) = raf.read_exact(len) else { break };
        doc_num += 1;
        et.doc_num = Sv::Int(doc_num);
        let header = PStr::from([&data[..], &more[..]].concat());
        let mut dir = DirInfo { data_pos: Some(raf.tell() - 30 - len), ..DirInfo::from_data(header) }
            .with("MixedTags", 1); // (to ignore FileComment tag)
        et.process_directory(&mut dir, table("ZIP::Main"));
        if get16u(&data, 6) & 0x08 != 0 {
            // we don't yet support skipping stream mode data
            // (when this happens, the CRC, compressed size and uncompressed
            //  sizes are set to 0 in the header.  Instead, they are stored
            //  after the compressed data with an optional header of 0x08074b50)
            et.warn("Stream mode data encountered, file list may be incomplete");
            break;
        }
        // skip file data
        if !raf.seek(get32u(&data, 18), 1) {
            break;
        }
        match raf.read_exact(30) {
            Some(d) if d.starts_with(b"PK\x03\x04") => data = d,
            _ => break,
        }
    }
    doc_num
}

crate::subs! { "Image::ExifTool::ZIP" =>
    Process ProcessRAR = process_rar;
    Process ProcessGZIP = process_gzip;
    Process ProcessZIP = process_zip;
}
