// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `RTF.pm`: Rich Text Format documents. The metadata is in the `\info` group, and
//! custom properties are in the `\userprops` group.

use crate::engine::charset::{charset_name, push_utf8, recompose};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::ExifTool;
use crate::perl::pstr::substr_from;
use crate::perl::regex::Variable;
use crate::perl::{num, sprintf, tr, PStr, Sv};
use crate::{pdata, rx};

/// Read this many bytes at once.
const CHUNK: i64 = 65536;

/// Read to nested closing curly bracket "}", and return the text inside brackets. On entry,
/// `pos` must be immediately after the command that opens the bracket. Afterwards it is
/// immediately following the closing brace. More data is read if necessary.
///
/// @perl Image::ExifTool::RTF::ReadToNested
fn read_to_nested(data: &mut Vec<u8>, pos: &mut usize, raf: Option<&Raf>) -> Option<PStr> {
    let start = *pos;
    let mut level = 1;
    loop {
        // look for the next bracket
        let Some(c) = rx!(r"(\\*)([{}])").captures_at(data, *pos) else {
            // must read some more data
            let more = raf?.read(CHUNK);
            if more.is_empty() {
                return None;
            }
            // rewind position to include any leading backslashes
            *pos = data.iter().rposition(|&b| b != b'\\').map_or(0, |i| i + 1);
            data.extend_from_slice(&more);
            continue;
        };
        *pos = c.end();
        // bracket is escaped if preceded by an odd number of backslashes
        if c[1].len() % 2 != 0 {
            continue;
        }
        if &c[2] == b"{" {
            level += 1;
            continue;
        }
        level -= 1;
        if level <= 0 {
            return data.get(start..*pos - 1).map(PStr::copy_from);
        }
    }
}

/// Text of a Unicode character in the current ExifTool Charset.
fn character(et: &mut ExifTool, code: i64) -> PStr {
    match u32::try_from(code) {
        Err(_) if et.options.charset.str_eq("UTF8") => {
            // (Perl can write any number, with up to 13 bytes)
            let mut out = Vec::new();
            push_utf8(&mut out, code as u64);
            out.into()
        }
        code => recompose(Some(et), &[code.unwrap_or(u32::MAX)], None, None),
    }
}

/// Warnings of Perl for a Unicode control without a number.
fn warn_missing_code(et: &ExifTool) {
    num::warn_undef_var("$2", "numeric lt (<)");
    if !et.options.charset.str_eq("UTF8") {
        num::warn_undef_var("$_", "numeric lt (<)");
    }
    num::warn_undef("pack");
}

/// Unescape RTF escape sequences. `charset` is the RTF character set (for hex characters).
///
/// @perl Image::ExifTool::RTF::UnescapeRTF
fn unescape_rtf(et: &mut ExifTool, val: &PStr, charset: &str) -> PStr {
    let without_newlines = |v: &[u8]| v.iter().copied().filter(|b| !matches!(b, b'\n' | b'\r')).collect::<Vec<u8>>();
    // return now unless we have a control sequence
    if !val.contains(&b'\\') {
        return without_newlines(val).into(); // ignore CR's and LF's
    }
    // CR/LF is significant if it terminates a control sequence (so change these to a space)
    let terminated = rx!(r"\\(?:([a-zA-Z]+(?:-?\d+)?)[\n\r]|(.))"; "s").replace_all(val, |c| match c.get(1) {
        Some(word) => [b"\\", word, b" "].concat().into(),
        None => [b"\\", &c[2]].concat().into(),
    });
    let val = terminated.as_ref().unwrap_or(val);
    // protect the newline control sequence by converting to a \par command
    let protected = rx!(r"(\\[\n\r])|(\\.)"; "s")
        .replace_all(val, |c| if c.get(2).is_some() { c.pstr(2) } else { r"\par ".into() });
    // all other CR/LF's are ignored (so delete them)
    let val = without_newlines(protected.as_ref().unwrap_or(val));

    let mut out = Vec::with_capacity(val.len());
    let mut skip = Sv::Int(1); // default Unicode skip count
    let mut pos = 0;
    loop {
        // find next backslash
        let Some(n) = val.get(pos..).unwrap_or_default().iter().position(|&b| b == b'\\') else {
            // add text up to end
            out.extend_from_slice(val.get(pos..).unwrap_or_default());
            break;
        };
        // add text up to start of this control sequence
        out.extend_from_slice(&val[pos..pos + n]);
        pos += n + 1;
        // all done if control sequence is empty
        let Some(&ch) = val.get(pos) else { break };
        // look for an ASCII-letter control word or Unicode control
        if let Some(c) = rx!(r"\G([a-zA-Z]+)(-?\d+)? ?").captures_at(&val, pos) {
            pos = c.end();
            // interpret command if recognized
            match &c[1] {
                b"uc" => skip = c.get(2).into(), // \ucN
                b"u" => {
                    // \uN
                    let code = c.int(2);
                    if c.get(2).is_none() {
                        warn_missing_code(et);
                    }
                    if code < 0 {
                        et.warn("Invalid Unicode character(s) in text");
                        out.push(b'?');
                        continue;
                    }
                    out.extend_from_slice(&character(et, code));
                    if skip.truthy() {
                        // must skip the specified number of characters
                        match skip_characters(&val, pos, &skip) {
                            Some(end) => pos = end,
                            None => break,
                        }
                    }
                }
                word => {
                    if let Some(code) = pdata!("RTF.pm/rtfEntity").lookup(word) {
                        out.extend_from_slice(&character(et, code.to_int()));
                    } // (else ignore the command)
                }
            }
        } else if ch == b'\'' {
            // hex character code
            let Some(hex) = val.get(pos + 1..pos + 3) else { break };
            if hex.iter().all(u8::is_ascii_hexdigit) {
                let code = num::hex(hex).to_int() as u8;
                out.extend_from_slice(&et.decode(&PStr::copy_from(&[code]), charset));
            }
            pos += 3; // skip to after the hex code
        } else {
            // assume a standard control symbol (\, {, }, etc)
            // (note, this may not be valid for some uncommon
            //  control symbols like \~ for non-breaking space)
            out.push(ch);
            pos += 1; // skip to after this character
        }
    }
    out.into()
}

/// Skip `count` characters. (Not simple because RTF control words count as a single
/// character.) Returns the new position, or `None` if there are not enough.
fn skip_characters(val: &[u8], pos: usize, count: &Sv) -> Option<usize> {
    thread_local!(static SKIPPED: Variable = const { Variable::new() });
    // (a negative count isn't a quantifier, so it must be there as text)
    let re = [br"\G([^\\]|\\([a-zA-Z]+)(-?\d+)? ?|\\'.{2}|\\.){", &count.to_pstr()[..], b"}"].concat();
    let re = SKIPPED.with(|s| s.compile(&re, "")).ok()?;
    let end = re.captures_at(val, pos)?.end();
    Some(end)
}

/// Determine the RTF character set from the start of the file.
fn find_charset(et: &mut ExifTool, head: &[u8]) -> PStr {
    let name: PStr = if let Some(c) = rx!(r"\\ansicpg(\d*)").captures(head) {
        [b"cp", &c[1]].concat().into()
    } else if let Some(c) = rx!(r"\\(ansi|mac|pc|pca)[^a-zA-Z]").captures(head) {
        match &c[1] {
            b"ansi" => "Latin",
            b"mac" => "MacRoman",
            b"pc" => "cp437",
            _ => "cp850",
        }
        .into()
    } else {
        et.warn("Unspecified RTF encoding. Will assume Latin");
        "Latin".into()
    };
    charset_name(&name).unwrap_or_else(|| {
        et.warn([b"Unsupported RTF encoding ", &name[..], b". Will assume Latin."].concat());
        "Latin".into()
    })
}

/// Find the next command in a group (eg. "\author", "\*\copyright"), and return its name and
/// the text up to the end of its bracket.
fn next_command(group: &mut Vec<u8>, pos: &mut usize) -> Option<(PStr, PStr)> {
    let c = rx!(r"\{[\n\r]*(\\\*[\n\r]*)?\\([a-zA-Z]+)([^a-zA-Z])").captures_at(group, *pos)?;
    let name = c.pstr(2);
    // anything but a space is included in the contents
    *pos = c.end() - usize::from(&c[3] != b" ");
    let val = read_to_nested(group, pos, None)?;
    Some((name, val))
}

/// Parse RTF date commands.
fn parse_date(val: &[u8]) -> PStr {
    let mut time = vec![Sv::Int(0); 6];
    for c in rx!(r"\\([a-z]+)(\d+)").captures_iter(val) {
        let i = match &c[1] {
            b"yr" => 0,
            b"mo" => 1,
            b"dy" => 2,
            b"hr" => 3,
            b"min" => 4,
            b"sec" => 5,
            _ => continue,
        };
        time[i] = c.pstr(2).into();
    }
    sprintf(b"%.4d:%.2d:%.2d %.2d:%.2d:%.2d", &time)
}

/// Process the commands in the `\info` group.
fn process_info(et: &mut ExifTool, info: PStr, charset: &str) {
    let main = table("RTF::Main");
    let mut info = info.into_vec();
    let mut pos = 0;
    while let Some((tag, val)) = next_command(&mut info, &mut pos) {
        let is_date = main.info(&tag).and_then(|i| i.format()).is_some_and(|f| f == "date");
        let val = if is_date { parse_date(&val) } else { unescape_rtf(et, &val, charset) };
        // create tagInfo for unknown tags
        if !main.contains(&tag) {
            let mut name = tag.to_vec();
            if let Some(c) = name.first_mut() {
                c.make_ascii_uppercase();
            }
            add_tag_to_table(main, &tag, TagInfo::new(name), false);
        }
        et.handle_tag(main, &tag, val);
    }
}

/// Process user properties.
///
/// (There is a declaration for a function of this name in ExifTool, but it doesn't exist.)
fn process_user_props(et: &mut ExifTool, props: PStr, charset: &str) {
    let user = table("RTF::UserProps");
    let mut props = props.into_vec();
    let mut pos = 0;
    let mut tag: Option<PStr> = None;
    while let Some((command, val)) = next_command(&mut props, &mut pos) {
        let val = unescape_rtf(et, &val, charset);
        if command == "propname" {
            tag = Some(val);
            continue;
        }
        if command != "staticval" {
            continue; // ignore \linkval and \proptype for now
        }
        let Some(name) = &mut tag else { continue };
        // capitalize all words in tag name
        if let Some(n) = rx!(r"\s(.)").replace_all(name, |c| c[1].to_ascii_uppercase().into()) {
            *name = n;
        }
        *name = tr::keep(name, b"-_a-zA-Z0-9"); // remove illegal characters
        if !name.truthy() {
            continue;
        }
        // create tagInfo for unknown tags
        if !user.contains(&*name) {
            add_tag_to_table(user, &*name, TagInfo::new(name.clone()), false);
        }
        et.handle_tag(user, &*name, val);
    }
}

/// Read information in a RTF document.
///
/// @perl Image::ExifTool::RTF::ProcessRTF
fn process_rtf(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let head = raf.read(64);
    if head.is_empty() || !raf.seek(0, 0) || !rx!(r"^[\n\r]*\{[\n\r]*\\rtf[^a-zA-Z]").is_match(&head) {
        return 0;
    }
    et.set_file_type();
    let charset = find_charset(et, &head).to_text().into_owned();

    // scan for \info group
    let mut data: Vec<u8> = Vec::new();
    let mut any = false;
    loop {
        let more = raf.read(CHUNK);
        if more.is_empty() {
            break;
        }
        // read more but leave some overlap for the match
        data = [substr_from(&data, -16), &more[..]].concat();
        any = true;
        let Some(c) = rx!(r"[^\\]\{[\n\r]*\\info([^a-zA-Z])").captures(&data) else { continue };
        // anything but a space is included in the contents
        let mut pos = c.end() - usize::from(&c[1] != b" ");
        let Some(info) = read_to_nested(&mut data, &mut pos, Some(&raf)) else {
            et.warn("Unterminated information group");
            break;
        };
        process_info(et, info, &charset);
    }
    if !any {
        return 1;
    }
    // scan for \userprops (but don't read more from file to find the start of this command)
    if let Some(c) = rx!(r"[^\\]\{[\n\r]*\\\*[\n\r]*\\userprops([^a-zA-Z])").captures(&data) {
        // Note: The RTF spec places brackets around each propinfo structure,
        // but Microsoft Word doesn't write it this way, so tolerate either.
        let mut pos = c.end() - usize::from(&c[1] != b" ");
        match read_to_nested(&mut data, &mut pos, Some(&raf)) {
            Some(props) => process_user_props(et, props, &charset),
            None => {
                et.warn("Unterminated user properties");
            }
        }
    }
    1
}

crate::subs! { "Image::ExifTool::RTF" =>
    Process ProcessRTF = process_rtf;
    Val UnescapeRTF = |et, a| {
        let text = |i: usize| a.get(i).map(Sv::to_pstr).unwrap_or_default();
        unescape_rtf(et, &text(1), &text(2).to_text()).into()
    };
}
