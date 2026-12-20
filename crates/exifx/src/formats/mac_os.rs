// SPDX-License-Identifier: GPL-3.0-or-later
//! macOS system tags (`MacOS.pm`): attributes of files that aren't in the files themselves,
//! and the "._" files where macOS keeps them on some file systems.
//!
//! The attributes are read and written by the programs of macOS that ExifTool also uses.

use super::plist::process_binary_plist;
use crate::engine::binary::{get16u, get32u, get8u, set_order, Order};
use crate::engine::charset::TextOrder;
use crate::engine::convert::{convert_unix_time, get_unix_time, local_time_zone};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::files::unix_time;
use crate::engine::out::OutFile;
use crate::engine::table::{add_tag_to_table, make_tag_name, require, table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::ExifTool;
use crate::perl::pstr::clip;
use crate::perl::time::{localtime, strftime};
use crate::perl::{PStr, Sv};
use crate::write::new_value::NvRef;
use crate::{groups, pdata, rx};
use std::ffi::OsString;
use std::process::{Command, Stdio};

crate::subs! { "Image::ExifTool::MacOS" =>
    Process ProcessMacOS = |et, dir, _| process_mac_os(et, dir);
    Process ProcessATTR = process_attr;
    Val MDItemLocalTime = |_, a| md_item_local_time(&a.first().map(Sv::to_pstr).unwrap_or_default()).into();
}

/// `@writableMacOSTags`
pub fn writable_tags() -> Vec<&'static str> {
    pdata!("@Writer.pl/writableMacOSTags").items().map(|n| n.text()).collect()
}

/// `MDItemLocalTime($val)`: convert OS MDItem time string ("2017-02-21 17:21:43 +0000") to
/// standard EXIF-formatted local time with timezone.
///
/// @perl Image::ExifTool::MacOS::MDItemLocalTime
fn md_item_local_time(val: &PStr) -> PStr {
    let mut val: PStr = val.iter().map(|&b| if b == b'-' { b':' } else { b }).collect::<Vec<u8>>().into();
    if let Some(s) = rx!(r" ?([-+]\d{2}):?(\d{2})").replace(&val, |c| [&c[1], b":", &c[2]].concat().into()) {
        val = s;
    }
    // convert from UTC to local time
    if rx!(r"\+00:00$").is_match(&val) {
        if let Some(time) = get_unix_time(&val, 0).filter(Sv::truthy) {
            val = convert_unix_time(&time, true, None);
        }
    }
    val
}

// ---- programs -----------------------------------------------------------------------------

/// A name or value as argument of a program.
fn argument(s: &[u8]) -> OsString {
    crate::engine::files::path(s).into_os_string()
}

/// Output of a program, and whether it succeeded. Its error messages are ignored.
fn output(program: &str, args: &[&str], file: &PStr) -> (Vec<u8>, bool) {
    OutFile::stdout().flush();
    match Command::new(program).args(args).arg(argument(file)).stderr(Stdio::null()).output() {
        Ok(out) => (out.stdout, out.status.success()),
        Err(_) => (Vec::new(), false),
    }
}

/// `System(@args)`: call system command, redirecting all output to `/dev/null`. Returns the
/// status code as in Perl: 0 if there was no error, or 256 times the exit code.
///
/// @perl Image::ExifTool::MacOS::System
fn system(args: &[PStr]) -> i64 {
    let Some((program, args)) = args.split_first() else { return -1 };
    let args = args.iter().map(|a| argument(a));
    OutFile::stdout().flush();
    match Command::new(argument(program)).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status() {
        Ok(status) => {
            #[cfg(unix)]
            let code = std::os::unix::process::ExitStatusExt::into_raw(status);
            #[cfg(not(unix))]
            let code = status.code().unwrap_or(-1) << 8;
            code.into()
        }
        Err(_) => -1,
    }
}

// ---- writing ------------------------------------------------------------------------------

/// `SetMacOSTags($et, $file, \@setTags)`: set MacOS MDItem and XAttr tags from new tag values.
/// Returns 1 if something was set OK, 0 if there was nothing to do, -1 if there was an error
/// (and a warning was issued). There may be errors even if 1 is returned.
///
/// @perl Image::ExifTool::MacOS::SetMacOSTags
pub fn set_mac_os_tags(et: &mut ExifTool, file: &PStr, tags: &[&str]) -> i64 {
    let mut result = 0;
    for &tag in tags {
        let (val, Some(nv)) = et.new_file_value(tag) else { continue };
        let overwrite = et.is_overwriting(&nv, None);
        if !nv.tag.is_list() {
            if overwrite == 0 {
                continue;
            }
            if overwrite < 0 {
                let operation = if nv.shift.borrow().truthy() { "Shifting" } else { "Conditional replacement" };
                et.warn(format!("{operation} of MacOS {tag} not yet supported"));
                continue;
            }
        }
        let val = val.map(|v| v.to_pstr());
        let set = match tag {
            "MDItemFSCreationDate" | "FileCreateDate" => set_creation_date(file, val.unwrap_or_default()),
            "MDItemUserTags" => set_user_tags(et, file, &nv, overwrite, &mut result),
            _ => match pdata!("MacOS.pm/delXAttr").lookup(tag) {
                Some(attr) => SetTag {
                    // (will get this error if attribute doesn't exist)
                    silent_error: Some(256),
                    ..SetTag::new(["/usr/bin/xattr".into(), "-d".into(), attr.to_pstr(), file.clone()], val)
                },
                None => set_finder_info(et, file, tag, val),
            },
        };
        let error = if set.command.is_empty() { set.error } else { system(&set.command) };
        if error == 0 {
            if let Some(val) = set.val {
                et.verbose_value(&format!("+ {tag}"), &val.into(), "");
            }
            result = 1;
        } else if set.silent_error != Some(error) {
            let program = set.command.first().map_or_else(|| "tag".into(), PStr::to_text);
            let program = program.rsplit('/').next().unwrap_or_default();
            et.warn(format!("Error {error} running \"{program}\" to set {tag}"));
            if result == 0 {
                result = -1;
            }
        }
    }
    result
}

/// How to set a tag.
#[derive(Default)]
struct SetTag {
    /// Program and its arguments, or empty if there is nothing (more) to do.
    command: Vec<PStr>,
    /// The new value for verbose output, if any.
    val: Option<PStr>,
    /// Status code of an error that isn't reported.
    silent_error: Option<i64>,
    /// Status code of a program that was already called.
    error: i64,
}

impl SetTag {
    fn new(command: impl Into<Vec<PStr>>, val: Option<PStr>) -> SetTag {
        SetTag { command: command.into(), val, ..SetTag::default() }
    }
}

fn set_creation_date(file: &PStr, mut val: PStr) -> SetTag {
    // convert to local time if value has a time zone
    if val.iter().any(|b| matches!(b, b'-' | b'+' | b'Z')) {
        if let Some(time) = get_unix_time(&val, 1).filter(Sv::truthy) {
            val = convert_unix_time(&time, true, None);
        }
        let end = val.iter().position(|b| matches!(b, b'-' | b'+')).unwrap_or(val.len());
        val = val.slice(..end); // remove time zone
    }
    // reformat for setfile
    let date = rx!(r"(\d{4}):(\d{2}):(\d{2})");
    if let Some(s) = date.replace(&val, |c| [&c[2], b"/", &c[3], b"/", &c[1]].concat().into()) {
        val = s;
    }
    SetTag::new(["/usr/bin/setfile".into(), "-d".into(), val.clone(), file.clone()], Some(val))
}

/// (tested with "tag" version 0.9.0)
fn set_user_tags(et: &mut ExifTool, file: &PStr, nv: &NvRef, overwrite: i64, result: &mut i64) -> SetTag {
    let vals = et.get_new_value_list(nv);
    let command = |option: &str, tags: &PStr| ["/usr/local/bin/tag".into(), option.into(), tags.clone(), file.clone()];
    let del = nv.del_value.borrow().clone().unwrap_or_default();
    if overwrite < 0 && !del.is_empty() {
        // delete specified tags
        let del = Sv::join(",", &del);
        let error = system(&command("-r", &del));
        if error == 0 {
            et.verbose_value("- MDItemUserTags", &del.into(), "");
            *result = 1;
        }
        if error != 0 || vals.is_empty() {
            let val = vals.first().map(Sv::to_pstr);
            return SetTag { error, val, ..SetTag::default() };
        }
        // (there is more to do if there are tags to add)
    }
    // add new tags, or overwrite or delete existing tags
    let val = Sv::join(",", &vals);
    if overwrite > 0 {
        et.vprint(1, "    - MDItemUserTags = (all)\n");
    }
    let command = command(if overwrite > 0 { "-s" } else { "-a" }, &val);
    SetTag::new(command, Some(val).filter(|v| !v.is_empty()))
}

/// Set comment or label with the Finder.
fn set_finder_info(et: &mut ExifTool, file: &PStr, tag: &str, val: Option<PStr>) -> SetTag {
    // escape backslashes and quotes for AppleScript
    let escape = |s: &PStr| -> Vec<u8> {
        s.iter().flat_map(|&b| if matches!(b, b'\\' | b'"') { vec![b'\\', b] } else { vec![b] }).collect()
    };
    let (attr, val, text) = if tag == "MDItemFinderComment" {
        // (write finder comment using osascript instead of xattr
        // because it is more work to construct the necessary bplist)
        let val = val.unwrap_or_default(); // set to empty string instead of deleting
        let text = escape(&et.encode(&val, "UTF8", TextOrder::Current));
        ("comment", Some(val), text)
    } else {
        // convert from label to label index (0 for no label)
        let label = val.as_ref().filter(|v| v.truthy()).map_or(0, |v| 8 - Sv::from(v).to_int());
        ("label index", val, label.to_string().into_bytes())
    };
    let find = [b"set fp to POSIX file \"", &escape(file)[..], b"\" as alias"].concat();
    let tell = [b"tell application \"Finder\" to set ", attr.as_bytes(), b" of file fp to \"", &text, b"\""].concat();
    SetTag::new(["/usr/bin/osascript".into(), "-e".into(), find.into(), "-e".into(), tell.into()], val)
}

// ---- reading ------------------------------------------------------------------------------

/// `ExtractMDItemTags($et, $file)`: extract MacOS metadata item tags.
///
/// @perl Image::ExifTool::MacOS::ExtractMDItemTags
pub fn extract_md_item_tags(et: &mut ExifTool, file: &PStr) {
    et.vprint(0, "(running mdls)");
    let (out, ok) = output("/usr/bin/mdls", &[], file);
    if !ok || out.is_empty() {
        et.warn("Error running \"mdls\" to extract MDItem tags");
        return;
    }
    let table = table("MacOS::MDItem");
    et.indent += "| ";
    et.verbose_dir("MDItem", None, None);
    let mut tag = PStr::EMPTY;
    let mut list: Option<Vec<Sv>> = None; // (values of a list that hasn't ended yet)
    for line in lines(&out) {
        let (val, first) = match &mut list {
            None => {
                let Some(c) = rx!(r"^k?(\w+)\s*= ").captures(line) else { continue };
                tag = c.pstr(1);
                if c.after() == b"(" {
                    list = Some(Vec::new()); // (start of a list)
                    continue;
                }
                let val = PStr::from(unquote(c.after()));
                (et.decode(&val, "UTF8").into(), val)
            }
            // (end of a list; an empty one isn't recognized as the end, as in ExifTool)
            Some(items) if line == b")" => {
                let Some(first) = items.first().map(Sv::to_pstr) else { continue };
                (Sv::list(std::mem::take(items)), first)
            }
            Some(items) => {
                // add item to list
                let item = line.strip_prefix(b"    ").unwrap_or(line); // remove leading spaces
                let item = unquote(item.strip_suffix(b",").unwrap_or(item)); // remove trailing comma
                items.push(et.decode(&unescape(item), "UTF8").into());
                continue;
            }
        };
        // add to Extra tags if not done already
        if !table.contains(&tag) {
            let info = new_md_item(&tag, &first, val.is_array());
            et.vprint(0, [b"  [adding ", &tag[..], b"]\n"].concat());
            add_tag_to_table(table, &tag, info, false);
        }
        et.handle_tag(table, &tag, val);
        list = None;
    }
    end_indent(et);
}

/// Lines of the output of a program.
fn lines(out: &[u8]) -> impl Iterator<Item = &[u8]> {
    out.split_inclusive(|&b| b == b'\n').map(|l| l.strip_suffix(b"\n").unwrap_or(l))
}

/// Remove quotes if they exist.
fn unquote(s: &[u8]) -> &[u8] {
    if s == b"(null)" {
        return b"";
    }
    match s.strip_prefix(b"\"") {
        Some(s) => s.strip_suffix(b"\"").unwrap_or(s),
        None => s,
    }
}

/// Un-escape quotes, and then backslashes.
fn unescape(s: &[u8]) -> PStr {
    let step = |s: &[u8], escaped: u8| {
        let mut out = Vec::with_capacity(s.len());
        let mut bytes = s.iter().peekable();
        while let Some(&b) = bytes.next() {
            out.push(if b == b'\\' { bytes.next_if(|&&c| c == escaped).copied().unwrap_or(b) } else { b });
        }
        out
    };
    step(&step(s, b'"'), b'\\').into()
}

fn end_indent(et: &mut ExifTool) {
    if et.indent.ends_with("| ") {
        et.indent.truncate(et.indent.len() - 2);
    }
}

/// Definition for an MDItem tag that isn't in the table. `val` is the (first) value.
fn new_md_item(tag: &PStr, val: &[u8], is_list: bool) -> TagInfo {
    let info = TagInfo::default();
    let has = |name: &str| crate::perl::pstr::index(tag, name.as_bytes(), 0).is_some();
    let mut group = None;
    // check for a date/time format
    if rx!(r"^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}").is_match(val) {
        group = Some("Time");
        for (key, conv) in pdata!("MacOS.pm/mdDateInfo").iter() {
            info.set(&String::from_utf8_lossy(key), conv.to_sv());
        }
    }
    // change tags like "com_apple_mail_xxx" to "AppleMailXxx"
    let name = tag.strip_prefix(b"com_").unwrap_or(tag); // remove leading "com_"
    let name = rx!("_([a-z])").replace_all(name, |c| c[1].to_ascii_uppercase().into()).unwrap_or(name.into());
    info.set_name(make_tag_name(&name)); // use CamelCase
    if is_list {
        info.set("List", 1);
    }
    if has("Audio") {
        group = Some("Audio");
    }
    if has("Copyright") || has("Author") {
        group = Some("Author");
    }
    if let Some(group) = group {
        info.set_groups(groups!(2 => group));
    }
    info
}

/// `ReadXAttrValue($et, $table, $tag, $val)`: value of a MacOS extended attribute. Returns
/// `None` if there is no simple value, or if it isn't valid.
///
/// @perl Image::ExifTool::MacOS::ReadXAttrValue
fn read_x_attr_value(et: &mut ExifTool, table: Table, tag: &PStr, val: PStr) -> Option<Sv> {
    // add to our table if necessary
    if !table.contains(tag) {
        let info = TagInfo::new(x_attr_name(tag));
        if tag.strip_suffix(b"\n").unwrap_or(tag).ends_with(b"Date") {
            info.set_groups(groups!(2 => "Time"));
        }
        et.vprint(0, [b"  [adding ", &tag[..], b"]\n"].concat());
        add_tag_to_table(table, tag, info, false);
    }
    if val.starts_with(b"bplist0") {
        let mut dir = DirInfo { data_pt: Some(val), ..DirInfo::default() };
        require("Image::ExifTool::PLIST");
        if process_binary_plist(et, &mut dir, Some(table)) {
            let val = dir.get("Value");
            return (!val.is_hash()).then(|| if is_binary(&val) { Sv::bin(val.to_pstr()) } else { val });
        }
        let name = table.info(tag).map(|t| t.name()).unwrap_or_default();
        et.warn(format!("Error decoding {name}"));
        return None;
    }
    let val = Sv::Str(val);
    Some(if is_binary(&val) { Sv::bin(val.to_pstr()) } else { val })
}

/// Is this a value that shouldn't be shown?
fn is_binary(val: &Sv) -> bool {
    !val.is_ref() && (val.to_pstr().contains(&0) || val.to_pstr().len() > 200)
}

/// Generate tag name from attribute name.
fn x_attr_name(tag: &PStr) -> PStr {
    let mut name = &tag[..];
    if let Some(apple) = tag.strip_prefix(b"com.apple.").filter(|s| !s.contains(&b'\n')) {
        name = apple;
        for start in [&b"metadata:_k"[..], b"metadata:k", b"metadata:com_", b"metadata:"] {
            if let Some(rest) = name.strip_prefix(start) {
                name = rest;
                break;
            }
        }
    }
    let name = rx!("[.:_]([a-z])").replace_all(name, |c| c[1].to_ascii_uppercase().into()).unwrap_or(name.into());
    [b"XAttr", &name.ucfirst()[..]].concat().into()
}

/// Remove random ID after `kMDLabel` in tag ID.
fn x_attr_id(name: &[u8]) -> PStr {
    let label = rx!("^com.apple.metadata:kMDLabel_.*"; "s");
    label.replace(name, |_| "com.apple.metadata:kMDLabel".into()).unwrap_or(name.into())
}

/// `ExtractXAttrTags($et, $file)`: read MacOS extended attribute tags using 'xattr' utility.
///
/// @perl Image::ExifTool::MacOS::ExtractXAttrTags
pub fn extract_x_attr_tags(et: &mut ExifTool, file: &PStr) {
    et.vprint(0, "(running xattr)");
    let (out, ok) = output("/usr/bin/xattr", &["-lx"], file);
    if !ok {
        et.warn("Error running \"xattr\" to extract XAttr tags");
    }
    if !ok || out.is_empty() {
        return;
    }
    let table = table("MacOS::XAttr");
    et.indent += "| ";
    et.verbose_dir("XAttr", None, None);
    let mut tag: Option<PStr> = None;
    let mut val: Option<Vec<u8>> = None;
    let mut warn = 0;
    for line in lines(&out).chain([&b""[..]]) {
        if line.get(..8).is_some_and(|n| n.iter().all(u8::is_ascii_hexdigit)) {
            // a line of a hex dump
            if tag.is_none() {
                warn = 1;
                continue;
            }
            match read_hex(&line[8..]) {
                Some(data) => val.get_or_insert_default().extend(data),
                None => warn = 2,
            }
            continue;
        }
        if let (Some(id), Some(data)) = (&tag, &mut val) {
            if let Some(v) = read_x_attr_value(et, table, id, std::mem::take(data).into()) {
                et.handle_tag(table, id, v);
            }
            tag = None;
            val = None;
        }
        if line.is_empty() {
            continue;
        }
        // attribute name must have trailing ":"
        let Some(name) = line.strip_suffix(b":") else {
            warn = 3;
            continue;
        };
        if val.take().is_some() {
            warn = 4;
        }
        tag = Some(x_attr_id(name));
    }
    if warn != 0 {
        et.warn(format!("Error {warn} parsing \"xattr\" output"));
    }
    end_indent(et);
}

/// Bytes in a line of a hex dump. The text after them is ignored.
fn read_hex(line: &[u8]) -> Option<Vec<u8>> {
    let hex = line.split(|&b| b == b'|').next().unwrap_or_default();
    let digits = hex.iter().filter(|b| **b != b' ').map(|&b| (b as char).to_digit(16));
    let digits = digits.collect::<Option<Vec<u32>>>()?;
    let (pairs, rest) = digits.as_chunks::<2>();
    rest.is_empty().then(|| pairs.iter().map(|[a, b]| (a << 4 | b) as u8).collect())
}

/// `GetFileCreateDate($et, $file)`: extract MacOS file creation date/time.
///
/// @perl Image::ExifTool::MacOS::GetFileCreateDate
pub fn get_file_create_date(et: &mut ExifTool, file: &PStr) {
    // (there is no need to run a program for this in Rust)
    et.vprint(0, "(running stat)");
    let Ok(time) = std::fs::symlink_metadata(et.encode_file_name(file)).and_then(|m| m.created()) else {
        et.warn("Error running \"stat\" to extract FileCreateDate");
        return;
    };
    let time = unix_time(time);
    let date = strftime(b"%Y:%m:%d %H:%M:%S", &localtime(time).to_array());
    et.set_group1 = Some("MacOS".into());
    et.found_tag("FileCreateDate", [&date[..], local_time_zone(time).as_bytes()].concat());
    et.set_group1 = None;
}

/// Read ATTR metadata from "._" file.
/// (ref https://www.swiftforensics.com/2018/11/the-dot-underscore-file-format.html)
///
/// @perl Image::ExifTool::MacOS::ProcessATTR
fn process_attr(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let data_pos = dir.pos();
    let data_len = data.len() as i64;
    if data_len < 58 || data.get(34..38) != Some(b"ATTR") {
        et.warn("Invalid ATTR header");
        return 0;
    }
    let entries = get32u(&data, 66);
    et.verbose_dir("ATTR", Some(entries), None);
    let mut pos = 70; // first entry is after ATTR header
    for _ in 0..entries {
        if pos + 12 > data_len {
            et.warn("Truncated ATTR entry");
            break;
        }
        // (the offset is absolute, so convert to relative offset)
        let off = get32u(&data, pos) - data_pos;
        let len = get32u(&data, pos + 4);
        let n = get8u(&data, pos + 10); // number of characters in tag name
        if pos + 11 + n > data_len {
            et.warn("Truncated ATTR name");
            break;
        }
        if off > data_len {
            et.warn("Invalid ATTR offset");
            break;
        }
        // remove null terminator
        let tag = x_attr_id(&data.substr(pos + 11, n).trim_nulls());
        if off + len > data_len {
            et.warn("Truncated ATTR value");
            break;
        }
        // (a negative offset counts from the end of the data)
        let val = clip(data.len(), off, Some(len)).map(|(start, end)| data.slice(start..end));
        if let Some(val) = val.and_then(|v| read_x_attr_value(et, table, &tag, v)) {
            let parms = Parms { data_pos: Some(data_pos), ..Parms::at(&data, off, len) };
            et.handle_tag_with(table, &tag, val, parms);
        }
        pos += (11 + n + 3) & -4; // step to next entry (on even 4-byte boundary)
    }
    1
}

/// Read information from a MacOS "._" sidecar file. Returns 1 on success, 0 if this wasn't a
/// valid "._" file.
/// (ref https://www.swiftforensics.com/2018/11/the-dot-underscore-file-format.html)
///
/// @perl Image::ExifTool::MacOS::ProcessMacOS
fn process_mac_os(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(hdr) = raf.read_exact(26) else { return 0 };
    if !hdr.starts_with(b"\0\x05\x16\x07\0") || hdr[6..24] != b"\0\0Mac OS X        "[..] {
        return 0;
    }
    // (extension may be anything, so just echo back the incoming file extension if it exists)
    let ext = et.file_ext.as_ref().map(|e| e.to_text().into_owned());
    et.set_file_type_to(None, None, ext.as_deref());
    let version = hdr[5];
    if version != 2 {
        et.warn(format!("Unsupported file version {version}"));
        return 1;
    }
    set_order(Order::Big);
    let table = table("MacOS::Main");
    let entries = get16u(&hdr, 0x18);
    et.verbose_dir("MacOS", Some(entries), None);
    let Some(hdr) = raf.read_exact(entries * 12) else {
        et.warn("Truncated header");
        return 1;
    };
    for i in 0..entries {
        let pos = i * 12;
        let tag = get32u(&hdr, pos);
        let off = get32u(&hdr, pos + 4);
        let len = get32u(&hdr, pos + 8);
        if len > 100_000_000 {
            et.warn("Record size too large");
            break;
        }
        let Some(data) = raf.read_at(off, len) else {
            et.warn("Truncated record");
            break;
        };
        let parms = Parms { data_pt: Some(data), data_pos: Some(off), index: Some(i), ..Parms::default() };
        et.handle_tag_with(table, tag, Sv::Undef, parms);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::testing::read;

    /// The contents of a "._" file with these attributes.
    fn sidecar(attributes: &[(&str, &[u8])]) -> Vec<u8> {
        let entry_len = |name: &str| (11 + name.len() + 1).next_multiple_of(4);
        let size = 70 + attributes.iter().map(|(name, _)| entry_len(name)).sum::<usize>();
        let (mut entries, mut values) = (Vec::new(), Vec::new());
        for (name, val) in attributes {
            let mut entry = ((38 + size + values.len()) as u32).to_be_bytes().to_vec();
            entry.extend((val.len() as u32).to_be_bytes());
            entry.extend([0, 0, name.len() as u8 + 1]);
            entry.extend(name.bytes());
            entry.resize(entry_len(name), 0);
            entries.extend(entry);
            values.extend(*val);
        }
        let count = (attributes.len() as u32).to_be_bytes();
        let block = [&[0; 34][..], b"ATTR", &[0; 28], &count, &entries, &values].concat();
        let header = b"\0\x05\x16\x07\0\x02\0\0Mac OS X        \0\x01\0\0\0\x09\0\0\0\x26";
        [header, &(block.len() as u32).to_be_bytes()[..], &block].concat()
    }

    #[test]
    fn attributes() {
        let list = b"bplist00\xa1\x01Sabc\x08\x0a\0\0\0\0\0\0\x01\x01\0\0\0\0\0\0\0\x02\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x0e";
        let mut data = sidecar(&[
            ("com.apple.quarantine", b"0083;5f3b;Safari;A-B"),
            ("com.apple.metadata:kMDItemWhereFroms", list),
            ("com.apple.metadata:_kMDItemUserTags", b"x"),
            ("com.apple.metadata:kMDLabel_ab12", b"1"),
            ("my.attr_name:x", b"v\0"),
            ("com.apple.metadata:com_apple_backup", b"z"),
        ]);
        let tags = [
            "MacOS:XAttrQuarantine=0083;5f3b;Safari;A-B",
            "MacOS:XAttrMDItemWhereFroms=[abc]",
            "MacOS:XAttrMDItemUserTags=x",
            "MacOS:XAttrMDLabel=1",
            r"MacOS:XAttrMyAttrNameX=REF<v\x00>",
            "MacOS:XAttrAppleBackup=z",
        ];
        assert_eq!(read(&mut ExifTool::new(), process_mac_os, data.clone()), tags);
        data.pop();
        assert_eq!(read(&mut ExifTool::new(), process_mac_os, data), ["ExifTool:Warning=Truncated record"]);
    }

    #[test]
    fn hex_dump() {
        // (a line of "xattr -lx" after the address)
        assert_eq!(read_hex(b"  30 30 38 33 3B 7C 0a  |0083;|.|").as_deref(), Some(&b"0083;|\n"[..]));
        assert_eq!(read_hex(b""), Some(Vec::new()));
        assert_eq!(read_hex(b"  30 3"), None);
        assert_eq!(read_hex(b"  30 3x"), None);
    }
}
