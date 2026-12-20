// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `AIFF.pm`: Audio Interchange File Format, and the similar container of DjVu.

use crate::engine::binary::{get16u, get32u, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::rx;

crate::subs! { "Image::ExifTool::AIFF" =>
    Process ProcessComment = process_comment;
    Process ProcessAIFF = |et, dir, _| process_aiff(et, dir);
}

/// Process AIFF Comment chunk. Returns 1 on success.
///
/// @perl Image::ExifTool::AIFF::ProcessComment
fn process_comment(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let len = dir.len();
    if len <= 2 {
        return 0;
    }
    let count = get16u(&data, 0);
    let mut pos = 2;
    et.verbose_dir("Comment", Some(count), None);
    for _ in 0..count {
        if pos + 8 > len {
            break;
        }
        let time = get32u(&data, pos);
        let marker = get16u(&data, pos + 4);
        let size = get16u(&data, pos + 6);
        et.handle_tag(table, 0, time);
        if marker != 0 {
            et.handle_tag(table, 1, marker);
        }
        pos += 8;
        if pos + size > len {
            break;
        }
        et.handle_tag(table, 2, data.substr(pos, size));
        pos += size + (size & 1); // account for padding byte if necessary
    }
    1
}

/// Extract information from a AIFF file. Returns 1 on success, 0 if this wasn't a valid
/// AIFF file.
///
/// @perl Image::ExifTool::AIFF::ProcessAIFF
pub fn process_aiff(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid AIFF file
    let Some(head) = raf.read_exact(12) else { return 0 };
    let fast3 = et.options.fast_scan.to_num() == 3.0;
    let mut pos = 12;
    let (table, kind) = if head.starts_with(b"AT&TFORM") {
        // DjVu image:
        // http://www.djvu.org/
        // http://djvu.sourceforge.net/specs/djvu3changes.txt
        let sub_type = raf.read(4);
        if sub_type != "DJVU" && sub_type != "DJVM" {
            return 0;
        }
        pos += 4;
        et.set_file_type_to(Some("DJVU"), None, None);
        if fast3 {
            return 1;
        }
        let t = table("DjVu::Main");
        // modify FileType to indicate a multi-page document
        let old = et.raw_value("FileType");
        if sub_type == "DJVM" && old.truthy() {
            et.value.insert("FileType".into(), format!("{} (multi-page)", old.to_text()).into());
        }
        (t, "DjVu")
    } else {
        let sub_type = match &head[8..] {
            b"AIFF" => "AIFF",
            b"AIFC" => "AIFC",
            _ => return 0,
        };
        if !head.starts_with(b"FORM") {
            return 0;
        }
        et.set_file_type_to(Some(sub_type), None, None);
        if fast3 {
            return 1;
        }
        (table("AIFF::Main"), "AIFF")
    };
    set_byte_order("MM");

    // read through the IFF chunks
    let mut err = false;
    let mut page = 0;
    let mut empty = 0; // (counts empty chunks twice)
    while let Some(head) = raf.read_exact(8) {
        pos += 8;
        let tag = head.slice(..4);
        let mut len = get32u(&head, 4);
        let mut info = et.get_tag_info(table, &tag);
        let msg = format!("' chunk ({len} bytes of data): {}\n", raf.tell());
        et.vprint(0, [b"AIFF '", &tag[..], msg.as_bytes()].concat());
        // AIFF chunks are padded to an even number of bytes
        let mut len2 = len + (len & 1);
        if len2 > 100_000_000 {
            if len2 >= 0x8000_0000 {
                let large = et.options.large_file_support.clone();
                if !large.truthy() {
                    et.warn("End of processing at large chunk (LargeFileSupport not enabled)");
                    break;
                } else if large.str_eq("2") {
                    et.warn("Skipping large chunk (LargeFileSupport is 2)");
                }
            }
            if let Some(t) = info.take() {
                et.warn(format!("Skipping large {} chunk (> 100 MB)", t.name()));
            }
        }
        if let Some(info) = info {
            if info.flag("TypeOnly") {
                len = 4;
                len2 = 4;
                page += 1;
                et.vprint(0, format!("{}Page {page}:\n", et.indent));
            }
            let mut buff = raf.read(len2);
            if (buff.len() as i64) < len {
                err = true;
                break;
            }
            if !info.is_sub_dir() && !info.binary() {
                buff = trim_nulls(buff);
            }
            let p = Parms { data_pos: Some(pos), ..Parms::at(&buff, 0, len) };
            et.handle_tag_with(table, &tag, Sv::from(&buff), p);
        } else if len == 0 {
            empty += 1;
            if empty < 100 {
                empty += 1;
                continue;
            }
            et.warn("Aborting scan.  Too many empty chunks");
            break;
        } else if et.verbose() > 2 && len2 < 1_024_000 {
            let Some(buff) = raf.read_exact(len2) else {
                err = true;
                break;
            };
            et.verbose_dump(&buff, DumpOpts::default());
        } else if !raf.seek(len2, 1) {
            err = true;
            break;
        }
        pos += len2;
        empty = 1;
    }
    if err {
        et.warn(format!("Error reading {kind} file (corrupted?)"));
    }
    1
}

/// Remove trailing nulls: `s/\0+$//`
fn trim_nulls(s: PStr) -> PStr {
    rx!(r"\0+$").replace(&s, |_| "".into()).unwrap_or(s)
}
