// SPDX-License-Identifier: GPL-3.0-or-later
//! Import CSV and JSON database files (`Import.pm`).

crate::subs! { "Image::ExifTool::Import" =>
    Val ReadCSV = |et, a| import(et, a, "CSV", read_csv);
    Val ReadJSON = |et, a| import(et, a, "JSON", |raf, database, missing, charset| {
        read_json(raf, database, missing, charset.map(String::from_utf8_lossy).as_deref())
    });
    Val ReadJSONObject = |_, a| {
        let raf = a.first().and_then(raf::from_perl);
        let data = a.get(1).filter(|v| v.is_ref()).map(Sv::data).unwrap_or_default();
        Json { raf: raf.as_ref(), data, pos: None }.read_object(0).unwrap_or_default()
    };
    Val ToUTF8 = |_, a| to_utf8(a.first().map_or(0, Sv::to_int) as u32).into();
}

use super::xmp::decode_base64;
use crate::engine::charset::{recompose, TextOrder};
use crate::engine::files::Mode;
use crate::engine::raf::{self, Raf};
use crate::engine::table::require;
use crate::engine::ExifTool;
use crate::perl::num::warn_undef_var;
use crate::perl::objects::handle_of;
use crate::perl::{self, Hv, PStr, Sv};
use crate::rx;
use std::cell::RefCell;

thread_local! {
    /// Character set for `\uHHHH`. It stays set after a JSON file was read.
    static CHARSET: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Objects in JSON files can't be nested deeper than this.
const MAX_DEPTH: usize = 1000;

/// Amount of data to read from a file at a time.
const CHUNK: i64 = 65536;

/// `ReadCSV` and `ReadJSON` for Perl code: the file is a name, a file handle, an object of
/// File::RandomAccess or, for JSON, a reference to the data. Returns undef, or a message with the
/// name of the file.
fn import(
    et: &mut ExifTool,
    a: &[Sv],
    kind: &str,
    read: impl Fn(&Raf, &mut Hv, Option<&[u8]>, Option<&[u8]>) -> Result<(), PStr>,
) -> Sv {
    let file = a.first().cloned().unwrap_or_default();
    let usual_name = format!("{kind} file");
    let is_open = matches!(file, Sv::Raf(_)) || file.is_ref() && handle_of(&file).is_some();
    let (raf, name) = if is_open {
        (raf::from_perl(&file), usual_name.as_str().into())
    } else if file.is_ref() && kind == "JSON" {
        (raf::from_perl(&file), "JSON in memory".into())
    } else {
        let name = file.to_pstr();
        (et.open(&name, Mode::Read).ok().map(Raf::from_file), name)
    };
    let Some(raf) = raf else {
        return Sv::from([b"Error opening ", kind.as_bytes(), b" file '", &name[..], b"'"].concat());
    };
    let arg = |i: usize| a.get(i).filter(|v| v.is_defined()).map(Sv::to_pstr);
    let (missing, option) = (arg(2), arg(3));
    let mut unused = Hv::new();
    let result = match a.get(1) {
        Some(Sv::Hash(database)) => read(&raf, &mut database.borrow_mut(), missing.as_deref(), option.as_deref()),
        _ => read(&raf, &mut unused, missing.as_deref(), option.as_deref()),
    };
    let Err(message) = result else { return Sv::Undef };
    // the functions use the usual name
    match message.windows(usual_name.len()).rposition(|w| w == usual_name.as_bytes()) {
        Some(i) => Sv::from([&message[..i], &name, &message[i + usual_name.len()..]].concat()),
        None => message.into(),
    }
}

/// `ReadCSV($file, \%database, $missingValue, $delim)`: read a CSV file into a database
/// with a hash of tags for each `SourceFile`, which has the names of the tags in the order
/// of the file in "_ordered_keys_". Values which are the same as `missing` are undef.
///
/// There are various flavours of CSV, but here we assume that only double quotes are
/// escaped, and they are escaped by doubling them.
///
/// @perl Image::ExifTool::Import::ReadCSV
pub fn read_csv(raf: &Raf, database: &mut Hv, missing: Option<&[u8]>, delim: Option<&[u8]>) -> Result<(), PStr> {
    let delim = delim.unwrap_or(b",");
    // set input record separator by first newline found in the file
    // (safe because first line should contain only tag names)
    let mut newline: &[u8] = b"";
    loop {
        let buff = raf.read(CHUNK);
        if buff.is_empty() {
            break;
        }
        if let Some(i) = buff.iter().position(|b| matches!(b, b'\r' | b'\n')) {
            newline = if buff[i..].starts_with(b"\r\n") {
                b"\r\n"
            } else if buff[i] == b'\r' {
                b"\r"
            } else {
                b"\n"
            };
            break;
        }
    }
    raf.seek(0, 0);
    let read_line = || raf.read_line_sep(newline);

    let mut tags: Vec<PStr> = Vec::new();
    let mut found = false;
    while let Some(line) = read_line() {
        let vals = split_csv(line, delim, &read_line);
        if tags.is_empty() {
            // the first row should be the tag names
            tags = csv_tags(vals)?;
            continue;
        }
        // save values for each tag
        let mut info = Hv::new();
        let mut keys = Vec::new();
        for (tag, val) in tags.iter().zip(vals) {
            // ignore empty entries unless missingValue is empty too
            if val.is_empty() && missing.is_none_or(|m| !m.is_empty()) {
                continue;
            }
            // delete tag (set value to undef) if value is same as missing tag
            let val = if missing == Some(&val[..]) { Sv::Undef } else { val.into() };
            info.insert(tag.clone(), val);
            keys.push(tag.into());
        }
        info.insert("_ordered_keys_".into(), Sv::list(keys));
        // figure out the file name to use
        if let Some(file) = info.get(&b"SourceFile"[..]).filter(|f| f.truthy()) {
            let file = file.to_pstr();
            database.insert(file, Sv::hash(info));
            found = true;
        }
    }
    if found { Ok(()) } else { Err("No SourceFile column in CSV file".into()) }
}

/// Values of a row of a CSV file. More lines are read if there are newlines in quotes.
fn split_csv(line: PStr, delim: &[u8], read_line: &dyn Fn() -> Option<PStr>) -> Vec<PStr> {
    let mut vals = Vec::new();
    let mut toks = split(&line, delim).into_iter();
    while let Some(tok) = toks.next() {
        // remove leading spaces
        let tok = &tok[tok.iter().take_while(|&&b| b == b' ').count()..];
        let Some(quoted) = tok.strip_prefix(b"\"") else {
            // remove trailing spaces/newlines
            let len = tok.iter().rposition(|b| !matches!(b, b' ' | b'\n' | b'\r')).map_or(0, |i| i + 1);
            vals.push(tok[..len].into());
            continue;
        };
        let mut v = quoted.to_vec();
        // quoted value must end in an odd number of quotes
        while !is_quote_closed(&v) {
            if let Some(tok) = toks.next() {
                v.extend_from_slice(delim);
                v.extend_from_slice(&tok);
                continue;
            }
            // read another line from the file
            let Some(line) = read_line() else { break };
            toks = split(&line, delim).into_iter();
            let Some(tok) = toks.next() else { break };
            v.extend_from_slice(&tok);
        }
        // remove trailing quote and whitespace
        let len = v.len() - v.iter().rev().take_while(|&&b| is_space(b)).count();
        if v[..len].ends_with(b"\"") {
            v.truncate(len - 1);
        }
        vals.push(unescape_quotes(&v)); // un-escape quotes
    }
    vals
}

/// `split /\Q$delim/, $line`
fn split(line: &[u8], delim: &[u8]) -> Vec<PStr> {
    let mut toks: Vec<PStr> = Vec::new();
    if delim.is_empty() {
        return line.chunks(1).map(PStr::from).collect();
    }
    let mut start = 0;
    while let Some(i) = line[start..].windows(delim.len()).position(|w| w == delim) {
        toks.push(line[start..start + i].into());
        start += i + delim.len();
    }
    toks.push(line[start..].into());
    // (empty items at the end aren't returned)
    toks.truncate(toks.iter().rposition(|t| !t.is_empty()).map_or(0, |i| i + 1));
    toks
}

/// Is there an odd number of quotes at the end, before white space?
fn is_quote_closed(v: &[u8]) -> bool {
    let quotes = v.iter().rev().skip_while(|&&b| is_space(b)).take_while(|&&b| b == b'"').count();
    quotes % 2 == 1
}

fn unescape_quotes(v: &[u8]) -> PStr {
    let mut out = Vec::with_capacity(v.len());
    let mut it = v.iter().peekable();
    while let Some(&b) = it.next() {
        out.push(b);
        if b == b'"' {
            it.next_if(|&&n| n == b'"');
        }
    }
    out.into()
}

/// Check the first row of a CSV file, which has the names of the tags.
fn csv_tags(vals: Vec<PStr>) -> Result<Vec<PStr>, PStr> {
    let mut tags: Vec<PStr> = Vec::new();
    for mut val in vals {
        // terminate at first blank tag name (eg. extra comma at end of line)
        if val.is_empty() {
            break;
        }
        if tags.is_empty() && val.starts_with(b"\xef\xbb\xbf") {
            val = val.slice(3..); // remove UTF-8 BOM if it exists
        }
        if !rx!(r"^([-_0-9A-Z]+:)*[-_0-9A-Z]+#?$"; "i").is_match(&val) {
            return Err(if val.contains(&0) {
                "Format error in CSV file (doesn't look like UTF-8)".into()
            } else {
                [b"Invalid tag name '", &val[..], b"' in CSV file"].concat().into()
            });
        }
        tags.push(val);
    }
    let Some(first) = tags.first_mut() else { return Err("No tags found in CSV file".into()) };
    // fix "SourceFile" case if necessary
    if first.eq_ignore_ascii_case(b"SourceFile") {
        *first = "SourceFile".into();
    }
    Ok(tags)
}

/// White space in regular expressions (`\s`).
fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t'..=b'\r')
}

/// Convert unicode code point to UTF-8, or to the character set of the JSON file.
///
/// @perl Image::ExifTool::Import::ToUTF8
fn to_utf8(c: u32) -> PStr {
    let charset = CHARSET.with_borrow(Option::clone).unwrap_or_else(|| {
        // (this is JSON in another kind of file, and no JSON file was read before: the result is two bytes)
        for (name, op) in [
            ("$charset", "hash element"),
            ("$csType", "numeric eq (==)"),
            ("$csType", "bitwise and (&)"),
            ("$csType", "bitwise and (&)"),
            ("$charset", "string eq"),
            ("$csType", "bitwise and (&)"),
        ] {
            warn_undef_var(name, op);
        }
        "UCS2".into()
    });
    recompose(None, &[c], Some(&charset), TextOrder::Current)
}

/// Object or array that is being read.
enum Partial {
    Hash(Hv, Vec<Sv>),
    List(Vec<Sv>),
}

impl From<Partial> for Sv {
    fn from(p: Partial) -> Sv {
        match p {
            Partial::Hash(mut h, keys) => {
                h.insert("_ordered_keys_".into(), Sv::list(keys));
                Sv::hash(h)
            }
            Partial::List(v) => Sv::list(v),
        }
    }
}

/// Text of a JSON file.
struct Json<'a> {
    raf: Option<&'a Raf>,
    /// The part that was read from the file and is needed.
    data: PStr,
    /// Position in this part. `None` after a search that found nothing.
    pos: Option<usize>,
}

impl Json<'_> {
    /// `/(\S)/g`: find the next character that isn't white space.
    fn next_char(&mut self) -> Option<u8> {
        let start = self.pos.unwrap_or(0);
        let i = self.data.iter().skip(start).position(|&b| !is_space(b));
        self.pos = i.map(|i| start + i + 1);
        i.and_then(|i| self.data.get(start + i)).copied()
    }

    /// Read another 64kB and add to the data after this position. False if there isn't any.
    fn read_more(&mut self, pos: usize, did_bom: &mut bool) -> bool {
        let Some(raf) = self.raf else { return false };
        let mut buff = raf.read(CHUNK);
        self.pos = None;
        if buff.is_empty() {
            self.data = PStr::EMPTY;
            return false;
        }
        if pos < self.data.len() {
            buff = [&self.data[pos..], &buff].concat().into();
        }
        if !*did_bom {
            if buff.starts_with(b"\xef\xbb\xbf") {
                buff = buff.slice(3..); // remove UTF-8 BOM if it exists
            }
            *did_bom = true;
        }
        self.data = buff;
        self.pos = Some(0);
        true
    }

    /// `ReadJSONObject($raf, $buffPt)`: JSON object (string, hash or array), or `None` on
    /// EOF or empty object or array.
    ///
    /// @perl Image::ExifTool::Import::ReadJSONObject
    fn read_object(&mut self, depth: usize) -> Option<Sv> {
        if depth > MAX_DEPTH {
            return None;
        }
        let _call = perl::enter("Image::ExifTool::Import::ReadJSONObject");
        let mut pos = Some(self.pos.unwrap_or(0));
        self.pos = pos;
        let (mut read_more, mut did_bom) = (false, false);
        let mut tok = None;
        let mut key: Option<Sv> = None;
        let mut partial = None;
        // (what was read is returned if the end of the file is missing)
        'tok: while let Some(start) = pos {
            if start >= self.data.len() || read_more {
                if !self.read_more(start, &mut did_bom) {
                    break;
                }
                pos = Some(0);
                read_more = false;
            }
            // ("0" is false, so the next character is used if we need to read more after it)
            if tok.is_none_or(|t| t == b'0') {
                // skip white space and find next character
                tok = self.next_char();
                pos = if tok.is_some() { self.pos } else { Some(self.data.len()) };
            }
            let Some(tok) = tok else { continue };
            // see what type of object this is
            match tok {
                b'{' => loop {
                    // read "KEY":"VALUE" pairs
                    if key.is_none() {
                        key = self.read_object(depth + 1);
                        pos = self.pos;
                    }
                    let hash = partial.get_or_insert_with(|| Partial::Hash(Hv::new(), Vec::new()));
                    // (key may be undef for empty JSON object)
                    if let Some(k) = &key {
                        // scan to delimiting ':'
                        match self.next_char() {
                            Some(b':') => {}
                            Some(_) => return None, // error if not a colon
                            None => {
                                read_more = true;
                                continue 'tok;
                            }
                        }
                        let val = self.read_object(depth + 1);
                        pos = self.pos;
                        let val = val?;
                        if let Partial::Hash(h, keys) = hash {
                            h.insert(k.to_pstr(), val);
                            keys.push(k.to_pstr().into());
                        }
                        key = None;
                    }
                    // scan to delimiting ',' or bounding '}'
                    match self.next_char() {
                        Some(b'}') => break 'tok, // check for end of object
                        Some(b',') => {}
                        Some(_) => return None, // error if not a comma
                        None => {
                            read_more = true;
                            continue 'tok;
                        }
                    }
                },
                b'[' => loop {
                    let item = self.read_object(depth + 1);
                    pos = self.pos;
                    let list = partial.get_or_insert_with(|| Partial::List(Vec::new()));
                    // (item may be undef for empty array)
                    if let (Partial::List(v), Some(item)) = (list, item) {
                        v.push(item);
                    }
                    // scan to delimiting ',' or bounding ']'
                    match self.next_char() {
                        Some(b']') => break 'tok, // check for end of array
                        Some(b',') => {}
                        Some(_) => return None, // error if not a comma
                        None => {
                            read_more = true;
                            continue 'tok;
                        }
                    }
                },
                b'"' => {
                    // quoted string
                    let start = pos.unwrap_or(0);
                    let Some(len) = string_len(&self.data[start..]) else {
                        self.pos = None;
                        read_more = true;
                        continue;
                    };
                    self.pos = Some(start + len + 1);
                    return Some(unescape_string(&self.data[start..start + len]).into());
                }
                b']' | b'}' | b',' => {
                    // return undef for empty object, array, or list item
                    // (empty list item actually not valid JSON)
                    self.pos = self.pos.map(|p| p.saturating_sub(1));
                    return None;
                }
                _ => {
                    // number, 'true', 'false', 'null'
                    let start = pos.unwrap_or(0);
                    let is_end = |&b: &u8| is_space(b) || matches!(b, b':' | b',' | b'}' | b']');
                    let Some(len) = self.data[start..].iter().position(is_end) else {
                        self.pos = None;
                        read_more = true;
                        continue;
                    };
                    self.pos = Some(start + len);
                    return Some([&[tok], &self.data[start..start + len]].concat().into());
                }
            }
        }
        partial.map(Sv::from)
    }
}

/// Length of a string up to the closing quote.
fn string_len(data: &[u8]) -> Option<usize> {
    let mut escaped = false;
    data.iter().position(|&b| {
        let end = b == b'"' && !escaped;
        escaped = b == b'\\' && !escaped;
        end
    })
}

/// Unescape characters, and decode base64 (binary data) values.
fn unescape_string(s: &[u8]) -> PStr {
    let mut val = Vec::with_capacity(s.len());
    let mut rest = s;
    while let Some((&b, tail)) = rest.split_first() {
        let hex = if b == b'\\' { tail.get(1..5).filter(|_| tail[0].eq_ignore_ascii_case(&b'u')) } else { None };
        let code = hex.filter(|h| h.iter().all(u8::is_ascii_hexdigit)).and_then(|h| std::str::from_utf8(h).ok());
        if let Some(c) = code.and_then(|h| u32::from_str_radix(h, 16).ok()) {
            val.extend_from_slice(&to_utf8(c));
            rest = &tail[5..];
        } else {
            val.push(b);
            rest = tail;
        }
    }
    if val.contains(&b'\\') {
        let mut out = Vec::with_capacity(val.len());
        let mut it = val.iter().copied().peekable();
        while let Some(b) = it.next() {
            let c = if b == b'\\' { it.next() } else { None };
            out.push(match c {
                None => b,
                Some(b't') => b'\t',
                Some(b'n') => b'\n',
                Some(b'r') => b'\r',
                Some(b'b') => 0x08,
                Some(b'f') => 0x0c,
                Some(c) => c,
            });
        }
        val = out;
    }
    if val.starts_with(b"base64:")
        && val.len() % 4 == 3
        && rx!(r"^base64:[A-Za-z0-9+/]*={0,2}$").is_match(&val)
    {
        require("Image::ExifTool::XMP");
        return decode_base64(&val[7..]);
    }
    val.into()
}

/// `ReadJSONObject(undef, \$data)`: read a JSON object (string, hash or array) from memory.
/// `None` if it is invalid or empty. The order of the keys of a hash is in
/// "_ordered_keys_".
pub fn read_json_object(data: &PStr) -> Option<Sv> {
    Json { raf: None, data: data.clone(), pos: None }.read_object(0)
}

/// `ReadJSON($file, \%database, $missingValue, $charset)`: read a JSON file into a database
/// with a hash of tags for each `SourceFile` ("*" if there is none). Tags with the value
/// `missing` are set to undef.
///
/// @perl Image::ExifTool::Import::ReadJSON
pub fn read_json(raf: &Raf, database: &mut Hv, missing: Option<&[u8]>, charset: Option<&str>) -> Result<(), PStr> {
    // initialize character set for converting "\uHHHH" chars
    let charset = charset.filter(|c| !c.is_empty()).unwrap_or("UTF8");
    CHARSET.set(Some(charset.into()));
    let object = Json { raf: Some(raf), data: PStr::EMPTY, pos: None }.read_object(0).unwrap_or_default();
    let list = match &object {
        Sv::Array(a) => a.borrow().clone(),
        Sv::Hash(_) => vec![object],
        _ => {
            let is_binary = raf.seek(0, 0) && raf.read(64).contains(&0);
            let note = if is_binary { " (doesn't look like UTF-8)" } else { "" };
            return Err(format!("Format error in JSON file{note}").into());
        }
    };
    let mut found = false;
    for info in list {
        let Sv::Hash(hash) = &info else { continue };
        let mut hash = hash.borrow_mut();
        // fix "SourceFile" case, or assume '*' if SourceFile not specified
        if !hash.contains_key(&b"SourceFile"[..]) {
            let key = hash.keys().find(|k| rx!(r"^SourceFile$"; "i").is_match(k)).cloned();
            let file = key.and_then(|k| hash.shift_remove(&k)).unwrap_or_else(|| "*".into());
            hash.insert("SourceFile".into(), file);
        }
        if let Some(missing) = missing {
            for val in hash.values_mut().filter(|v| v.str_eq(missing)) {
                *val = Sv::Undef;
            }
        }
        let file = hash.get(&b"SourceFile"[..]).map(Sv::to_pstr).unwrap_or_default();
        drop(hash);
        database.insert(file, info);
        found = true;
    }
    if found { Ok(()) } else { Err("No valid JSON objects in JSON file".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::testing::show;

    fn json(s: &str) -> String {
        read_json_object(&s.into()).map_or("undef".into(), |v| show(&v))
    }

    #[test]
    fn json_objects() {
        CHARSET.set(None);
        assert_eq!(json(r#"{"a":"\u00e9x"}"#), r"{a=\x00\xe9x}");
        CHARSET.set(Some("UTF8".into()));
        assert_eq!(json(r#"{"a":"\u00e9x"}"#), r"{a=\xc3\xa9x}");
        assert_eq!(json(r#"{"a":"\u0041\u0000b"}"#), "{a=Ab}");
        assert_eq!(json(r#"{"a":"\ud83d\ude00"}"#), r"{a=\xed\xa0\xbd\xed\xb8\x80}");
        assert_eq!(json(r#"{"a":1,"b":"#), "undef");
        assert_eq!(json(r#"{"a":1,"b":"x""#), "{a=1,b=x}");
        assert_eq!(json(r#"{"a":1,"b":2"#), "undef");
        assert_eq!(json("[1,2,true,null ]"), "[1,2,true,null]");
        assert_eq!(json("[1 2]"), "undef");
        assert_eq!(json("[]"), "[]");
        assert_eq!(json(r#" { "a" : [ ] , "b" : { } } "#), "{a=[],b={}}");
        assert_eq!(json(r#"{"a":"x\\"}"#), r"{a=x\x5c}");
        assert_eq!(json(r#"{"a":"x\"y\n"}"#), r#"{a=x"y\x0a}"#);
        assert_eq!(json(r#"{"a":"base64:aGVsbG8="}"#), "{a=hello}");
        assert_eq!(json(r#"{"a":"base64:aGVsbG8"}"#), "{a=base64:aGVsbG8}");
        assert_eq!(json(r#"{"a":"base64:aGVsbA=="}"#), "{a=hell}");
        assert_eq!(json(r#""abc""#), "abc");
        assert_eq!(json("12.5"), "undef");
        assert_eq!(json("12.5 "), "12.5");
        assert_eq!(json(""), "undef");
        assert_eq!(json("{a:1}"), "{a=1}");
        assert_eq!(json(r#"{"a":1 "b":2}"#), "undef");
        assert_eq!(json(r#"{"a" 1}"#), "undef");
        assert_eq!(json(r#"{"a":1,"a":2}"#), "{a=2,a=2}");
        assert_eq!(json(&"[".repeat(100_000)), "undef");
    }

    #[test]
    fn csv_files() {
        let read = |data: &str, missing: Option<&[u8]>, delim: Option<&[u8]>| {
            let mut db = Hv::default();
            let result = read_csv(&Raf::from_data(data), &mut db, missing, delim);
            let mut files: Vec<_> = db.iter().map(|(k, v)| format!("{k}:{}", show(v))).collect();
            files.sort();
            result.map(|()| files.join(" ")).map_err(|e| e.to_text().into_owned())
        };
        let ok = |s: &str| Ok(s.to_string());
        assert_eq!(
            read("SourceFile,Title,XMP:Subject\na.jpg,\"x, \"\"y\"\"\",1\nb.jpg,,\"2\n3\"\n", None, None),
            ok(r#"a.jpg:{SourceFile=a.jpg,Title=x, "y",XMP:Subject=1} b.jpg:{SourceFile=b.jpg,XMP:Subject=2\x0a3}"#)
        );
        assert_eq!(
            read("SourceFile;T\na;-\nb;c;d\n", Some(b"-"), Some(b";")),
            ok("a:{SourceFile=a,T=undef} b:{SourceFile=b,T=c}")
        );
        assert_eq!(
            read("\u{feff}SourceFile\tT\n./a//b.jpg\tx\n", None, Some(b"\t")),
            ok("./a//b.jpg:{SourceFile=./a//b.jpg,T=x}")
        );
        assert_eq!(read("SourceFile,T\r\na,b\r\n", None, None), ok("a:{SourceFile=a,T=b}"));
        assert_eq!(read("SourceFile,T\ra,b\rc,d", None, None), ok("a:{SourceFile=a,T=b} c:{SourceFile=c,T=d}"));
        assert_eq!(read("SourceFile,\na,b\n", None, None), ok("a:{SourceFile=a}"));
        for (data, error) in [
            ("Source,T\na,b\n", "No SourceFile column in CSV file"),
            ("", "No SourceFile column in CSV file"),
            ("\n", "No tags found in CSV file"),
            ("SourceFile,A b,-x\n", "Invalid tag name 'A b' in CSV file"),
            ("SourceFile,\"T\na,b\n", "Invalid tag name 'T\na,b\n' in CSV file"),
        ] {
            assert_eq!(read(data, None, None), Err(error.to_string()));
        }
    }
}
