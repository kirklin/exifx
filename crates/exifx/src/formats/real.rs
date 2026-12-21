// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Real.pm`: RealAudio (RA), RealMedia (RM, RV and RMVB) files and RealMedia Metafiles
//! (RAM and RPM).

use crate::engine::binary::{be16, be32, format_size, read_value, set_byte_order};
use crate::engine::convert::decode_bits;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_tag_table, require, table, Table};
use crate::engine::tag::{Conv, TagInfo, TagRef};
use crate::engine::ExifTool;
use crate::formats::postscript::get_input_record_separator;
use crate::perl::{num, PStr, Sv};
use crate::{pdata, rx};
use std::collections::HashMap;

crate::subs! { "Image::ExifTool::Real" =>
    Process ProcessRealProperties = process_real_properties;
    Process ProcessRealMeta = process_real_meta;
    Process ProcessReal = |et, dir, _| process_real(et, dir);
}

/// Largest number of metadata structures that contain each other.
const MAX_DEPTH: usize = 200;

/// Conversion of metadata with the type "date".
const DATE_CONV: &str = r#"
    $val =~ /^(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})/ ?
    sprintf("%.4d:%.2d:%.2d %.2d:%.2d:%.2d",$1,$2,$3,$4,$5,$6) :
    $val;
"#;

/// Process Real NameValueProperties.
///
/// @perl Image::ExifTool::Real::ProcessRealProperties
fn process_real_properties(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let end = dir.len(); // (ExifTool doesn't add the start of the directory)
    let mut pos = dir.start();
    let has_verbose = et.options.verbose.truthy();
    if has_verbose {
        et.verbose_dir("RealProperties", None, Some(end));
    }
    while pos + 6 <= end {
        // get property size and version
        let (size, version) = (be32(&data, pos), be16(&data, pos + 4));
        if size < 6 {
            break;
        }
        if version != 0 {
            pos += size;
            continue;
        }
        pos += 6;
        let tag_len = usize::try_from(pos).ok().and_then(|n| data.get(n)).map_or_else(
            || {
                num::warn_undef_var("$tagLen", "addition (+)");
                0
            },
            |n| i64::from(*n),
        );
        pos += 1;
        let tag = data.substr(pos, tag_len);
        pos += tag_len;
        if pos + 6 > end {
            break;
        }
        let (kind, val_len) = (be32(&data, pos), be16(&data, pos + 4));
        pos += 6;
        if pos + val_len > end {
            break;
        }
        let format = pdata!("Real.pm/propertyType").lookup_int(kind).map_or("undef", |f| f.text());
        let count = val_len / format_size(format);
        let val = read_value(&data, pos, format, Some(count), Some(end - pos));
        let info = match et.get_tag_info(table, &tag) {
            Some(info) => info,
            None => {
                let name = rx!(r"\s+").replace_all(&tag, |_| PStr::EMPTY).unwrap_or_else(|| tag.clone());
                if !rx!(r"^\w+$").is_match(&name) {
                    continue; // ignore crazy names
                }
                add_tag_to_table(table, &tag, TagInfo::new(name.ucfirst()), false)
            }
        };
        if has_verbose {
            let parms = Parms {
                table: Some(table),
                value: Some(val.clone()),
                addr: Some(pos + dir.pos()),
                format: Some(format.into()),
                count: Some(count),
                ..Parms::at(&data, pos, val_len)
            };
            et.verbose_info(Some(&(&tag).into()), Some(&info), &parms);
        }
        et.found_tag(&info, val);
        pos += val_len;
    }
    1
}

/// Process Real metadata properties.
///
/// @perl Image::ExifTool::Real::ProcessRealMeta
fn process_real_meta(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.len();
    let has_verbose = et.options.verbose.truthy();
    let prefix = dir.get("Prefix").to_pstr();
    if has_verbose {
        et.verbose_dir("RealMetadata", None, Some(dir.len()));
    }
    if et.path.len() > MAX_DEPTH {
        et.warn("Real Metadata nesting too deep");
        return 0;
    }
    while pos + 28 <= end {
        // extract fixed-position metadata structure members
        let members = std::array::from_fn(|i| be32(&data, pos + i as i64 * 4));
        let [size, kind, flags, val_pos, _, num_sub_props, name_len] = members;
        // make pointers relative to data start
        let mut val_pos = val_pos + pos;
        // validate what we have read so far
        let name_end = pos + 28 + name_len;
        if size == 0 || pos + size > end || name_end > end || val_pos < name_end || val_pos + 4 > end {
            break;
        }
        let mut tag = data.substr(pos + 28, name_len).before_null();
        if prefix.truthy() {
            tag = [&prefix[..], b"/", &tag].concat().into();
        }
        let val_len = be32(&data, val_pos);
        val_pos += 4; // point at value itself
        if val_pos + val_len > end {
            break;
        }
        let info = et.get_tag_info(table, &tag).unwrap_or_else(|| {
            let mut name = tag.to_vec();
            name.retain(u8::is_ascii_alphanumeric);
            add_tag_to_table(table, &tag, TagInfo::new(PStr::from(name).ucfirst()), false)
        });
        let format = pdata!("Real.pm/metadataFormat").lookup_int(kind).map(|f| f.text()).filter(|f| !f.is_empty());
        // (binary data of groups and references is only shown in verbose output)
        let format = format.or(has_verbose.then_some("undef"));
        if let Some(format) = format.filter(|_| val_len != 0) {
            let format = match format {
                // (a flag can be 1 or 4 bytes)
                "flag" if val_len == 4 => "int32u",
                "flag" => "int8u",
                _ => format,
            };
            if kind == 7 {
                add_date_conversions(&info);
            }
            let count = val_len / format_size(format);
            let val = read_value(&data, val_pos, format, Some(count), Some(end - val_pos));
            let mut description = format!("type={kind}, flags=").into_bytes();
            if has_verbose {
                let Sv::Hash(names) = pdata!("Real.pm/metadataFlag").to_sv() else { return 0 };
                description.extend_from_slice(&decode_bits(&flags.into(), Some(&names), 0));
            } else {
                description.extend_from_slice(flags.to_string().as_bytes());
            }
            let parms = Parms {
                data_pos: dir.data_pos,
                format: Some(description.into()),
                ..Parms::at(&data, val_pos, val_len)
            };
            et.handle_tag_with(table, &tag, val, parms);
        }
        // extract sub-properties
        if num_sub_props != 0 {
            let start = val_pos + val_len + num_sub_props * 8;
            let mut sub_dir = DirInfo {
                data_pos: dir.data_pos,
                dir_start: Some(start),
                dir_len: Some(pos + size - start),
                ..DirInfo::from_data(data.clone())
            };
            sub_dir.set("Prefix", &tag);
            et.process_directory(&mut sub_dir, table);
        }
        pos += size; // step to next Metadata structure
    }
    if pos != end {
        et.warn("Format error in Real Metadata");
        return 0;
    }
    1
}

/// Add PrintConv and ValueConv for "date" type.
fn add_date_conversions(info: &TagRef) {
    if !info.get("ValueConv").truthy() {
        info.set_value_conv(Some(Conv::expr(DATE_CONV)));
    }
    if !info.get("PrintConv").truthy() {
        info.set_print_conv(Some(Conv::expr("$self->ConvertDateTime($val)")));
    }
}

/// Read information from a Real file.
///
/// @perl Image::ExifTool::Real::ProcessReal
fn process_real(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(head) = raf.read_exact(8) else { return 0 };
    let file_type = if head.starts_with(b".RMF") {
        "RM"
    } else if head.starts_with(b".ra\xfd") {
        "RA"
    } else if [&b"pnm://"[..], b"rtsp://", b"http://"].iter().any(|url| head.starts_with(url)) {
        return process_metafile(et, &raf);
    } else {
        return 0;
    };
    et.set_file_type_to(Some(file_type), None, None);
    if et.options.fast_scan.to_num() == 3.0 {
        return 1;
    }
    set_byte_order("MM");
    if file_type == "RA" {
        process_audio(et, &raf, be16(&head, 4));
        return 1;
    }
    // skip the rest of the RM header
    if !raf.seek(be32(&head, 4) - 8, 1) {
        et.warn("Error seeking in file");
        return 0;
    }
    process_chunks(et, &raf);
    process_footer(et, &raf);
    1
}

/// Process a file with URLs.
fn process_metafile(et: &mut ExifTool, raf: &Raf) -> i64 {
    let table = table("Real::Metafile");
    let mut file_type = Some(if et.file_ext.as_ref().is_some_and(|ext| *ext == "RPM") { "RPM" } else { "RAM" });
    require("Image::ExifTool::PostScript");
    let separator = get_input_record_separator(raf).unwrap_or(b"\n");
    raf.seek(0, 0);
    while let Some(line) = raf.read_line_sep(separator).filter(|line| line.len() <= 256) {
        if !line.truthy() {
            continue;
        }
        let line = line.strip_suffix(separator).map_or_else(|| line.clone(), PStr::from);
        if let Some(file_type) = file_type.take() {
            // must be a Real file type if protocol is http
            if line.starts_with(b"http") && !rx!(r"\.(ra|rm|rv|rmvb|smil)$"; "i").is_match(&line) {
                return 0;
            }
            et.set_file_type_to(Some(file_type), None, None);
            if et.options.fast_scan.to_num() == 3.0 {
                return 1;
            }
        }
        // save URL or Text from RAM file
        let tag = if rx!(r"^[a-z]{3,4}://").is_match(&line) { "url" } else { "txt" };
        et.handle_tag(table, tag, line);
    }
    1
}

/// Process a chunk of a file as a directory.
fn process_chunk(et: &mut ExifTool, info: &TagRef, data: PStr, data_pos: i64) {
    let Some(table) = info.sub_dir().and_then(|d| get_tag_table(d.tag_table.as_ref()?)) else { return };
    et.process_directory(&mut DirInfo { data_pos: Some(data_pos), ..DirInfo::from_data(data) }, table);
}

/// Process RealAudio file.
fn process_audio(et: &mut ExifTool, raf: &Raf, version: i64) {
    let tag = PStr::from(format!(".ra{version}"));
    let data_pos = raf.tell();
    let data = raf.read(512);
    if data.is_empty() {
        et.warn("Error reading audio header");
        return;
    }
    let info = et.get_tag_info(table("Real::Audio"), &tag);
    if et.verbose() > 2 {
        let parms = Parms { data_pt: Some(data.clone()), data_pos: Some(data_pos), ..Parms::default() };
        et.verbose_info(Some(&(&tag).into()), info.as_ref(), &parms);
    }
    match info {
        Some(info) => process_chunk(et, &info, data, data_pos),
        None => {
            et.warn("Unsupported RealAudio version");
        }
    }
}

/// Process RealMedia chunks.
fn process_chunks(et: &mut ExifTool, raf: &Raf) {
    let media = table("Real::Media");
    let mut mime_types = Vec::new();
    let mut counts = HashMap::new();
    while let Some(head) = raf.read_exact(10) {
        let (tag, size) = (head.slice(..4), be32(&head, 4));
        if tag == b"\0\0\0\0"[..] {
            break;
        }
        if et.options.verbose.truthy() {
            et.vprint(0, [&tag[..], format!(" chunk ({size} bytes):\n").as_bytes()].concat());
        } else if tag == "DATA" {
            break; // stop normal parsing at DATA tag
        }
        if size & 0x80000000 != 0 || size < 10 {
            et.warn("Bad chunk header");
            break;
        }
        let Some(info) = et.get_tag_info(media, &tag).filter(|t| t.is_sub_dir()) else {
            if !raf.seek(size - 10, 1) {
                et.warn("Error seeking in file");
                break;
            }
            continue;
        };
        let data_pos = raf.tell();
        let Some(data) = raf.read_exact(size - 10) else {
            et.warn([b"Error reading ", &tag[..], b" chunk"].concat());
            break;
        };
        if et.verbose() > 2 {
            let parms = Parms { data_pt: Some(data.clone()), data_pos: Some(data_pos), ..Parms::default() };
            et.verbose_info(Some(&(&tag).into()), Some(&info), &parms);
        }
        let count = counts.entry(tag.clone()).or_insert(0);
        *count += 1;
        if *count > 1 {
            et.set_group1 = Some(format!("+{count}").into());
        }
        process_chunk(et, &info, data, data_pos);
        et.set_group1 = None;
        // keep track of stream MIME types
        let mime = et.get("RealStreamMime").to_pstr();
        if mime.truthy() {
            et.delete("RealStreamMime");
            let mime = mime.before_null();
            if !mime.starts_with(b"logical-") {
                mime_types.push(mime);
            }
        }
    }
    // override MIMEType with stream MIME type if we only have one stream
    if let [mime] = &mime_types[..] {
        if !mime.is_empty() {
            et.value.insert("MIMEType".into(), mime.into());
            et.vprint(0, [b"  MIMEType = ", &mime[..], b"\n"].concat());
        }
    }
}

/// Process footer containing Real metadata and ID3 information.
fn process_footer(et: &mut ExifTool, raf: &Raf) {
    if !raf.seek(-140, 2) {
        return;
    }
    let Some(size) = raf.read_exact(12).filter(|d| d.starts_with(b"RMJE")).map(|d| be32(&d, 8)) else { return };
    let data = raf.seek(-size - 12, 1).then(|| raf.read_exact(size)).flatten();
    if let Some(data) = data.filter(|d| d.starts_with(b"RJMD")) {
        let mut dir = DirInfo {
            data_pos: Some(raf.tell() - size),
            dir_start: Some(8),
            dir_len: Some(size - 8),
            ..DirInfo::from_data(data)
        };
        et.process_directory(&mut dir, table("Real::Metadata"));
    } else {
        et.warn("Bad metadata footer");
    }
    if !raf.seek(-128, 2) {
        return;
    }
    if let Some(data) = raf.read_exact(128).filter(|d| d.starts_with(b"TAG")) {
        et.vprint(0, "ID3v1:\n");
        et.process_directory(&mut DirInfo::from_data(data), table("ID3::v1"));
    }
}
