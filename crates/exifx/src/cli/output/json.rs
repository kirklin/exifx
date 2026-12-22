// SPDX-License-Identifier: GPL-3.0-or-later
//! JSON and PHP output.

use super::{is_equal, is_true, Printer, Tag};
use crate::cli::bytes::{cat, split_digits};
use crate::cli::state::{Binary, Command, Html, IdFormat, Json};
use crate::engine::charset::{fix_utf8, is_utf8};
use crate::engine::out::{OutFile, Output};
use crate::engine::value::{ordered_keys, ValueType};
use crate::formats::xmp::encode_base64;
use crate::perl::num::{warn_undef, warn_undef_var};
use crate::perl::{self, wide, Hv, PStr, Sv};

/// Delimiters of the two formats.
struct Syntax {
    open: &'static str,
    close: &'static str,
    open_list: &'static str,
    close_list: &'static str,
    separator: &'static str,
}

impl Json {
    fn syntax(self) -> Syntax {
        match self {
            Json::Json => Syntax { open: "{", close: "}", open_list: "[", close_list: "]", separator: ":" },
            Json::Php => {
                Syntax { open: "Array(", close: ")", open_list: "Array(", close_list: ")", separator: " =>" }
            }
        }
    }
}

/// How the values of a tag are written.
#[derive(Clone, Copy, Default)]
pub(super) struct Quoting {
    /// Quote numbers, too (`-api StructFormat=JSONQ`).
    numbers: bool,
    /// Keep null bytes at the end of a PHP string.
    is_binary: bool,
}

impl Command {
    fn json_syntax(&self) -> Syntax {
        self.json.unwrap_or(Json::Json).syntax()
    }

    /// Escape a string for JSON or PHP, and quote it if necessary.
    ///
    /// @perl main::EscapeJSON
    pub(super) fn escape_json(&self, text: &PStr, quote: Quoting) -> Vec<u8> {
        let val = &text[..];
        let is_php = self.json == Some(Json::Php);
        if !quote.numbers {
            // JSON boolean (true or false), also with a newline at the end
            let word = val.strip_suffix(b"\n").unwrap_or(val);
            if !is_php && (word.eq_ignore_ascii_case(b"true") || word.eq_ignore_ascii_case(b"false")) {
                return val.to_ascii_lowercase();
            }
            // JSON/PHP number
            if is_json_number(val) {
                return val.to_vec();
            }
        }
        // encode JSON string in base64 if necessary
        if !is_php && self.binary != Binary::Off && !wide::all(text, |s| is_utf8(s, false) >= 0) {
            return cat!["\"base64:", encode_base64(&wide::low_bytes(text), true), "\""];
        }
        let val = if is_php && !quote.is_binary {
            // remove trailing nulls unless binary
            &val[..val.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1)]
        } else {
            val
        };
        let mut out = vec![b'"'];
        for &b in val {
            match b {
                b'"' | b'\\' => out.extend([b'\\', b]),
                b'\t' => out.extend(b"\\t"),
                b'\n' => out.extend(b"\\n"),
                b'\r' => out.extend(b"\\r"),
                0 if !is_php => {} // remove all nulls
                b'$' if is_php => out.extend(b"\\$"),
                // escape other control characters
                0..=0x1f | 0x7f if is_php => out.extend(format!("\\x{b:02X}").bytes()),
                0..=0x1f | 0x7f => out.extend(format!("\\u{b:04X}").bytes()),
                _ => out.push(b),
            }
        }
        out.push(b'"');
        let mut out = wide::changed(text, out);
        if !is_php && self.alt_charset.is_none() {
            // JSON strings must be valid UTF8
            out = wide::map(&out, |mut s| {
                fix_utf8(&mut s, None);
                s
            });
        }
        // (each string is written on its own)
        let is_utf8 = self.text_out.format.is_none() && OutFile::stdout().is_utf8();
        if is_utf8 { out.output_utf8() } else { out.output() }.into_owned()
    }

    /// Add a value of any type to the output.
    ///
    /// @perl main::FormatJSON
    fn format_json(&self, out: &mut Vec<u8>, val: &Sv, indent: &str, quote: Quoting) {
        let _call = perl::enter("main::FormatJSON");
        let s = self.json_syntax();
        match val {
            Sv::Array(list) => {
                let list = list.borrow();
                if self.join_lists && !list.first().is_some_and(Sv::is_ref) {
                    out.extend(self.escape_json(&Sv::join(&self.list_sep, list.iter()), quote));
                    return;
                }
                out.extend(s.open_list.bytes());
                for (i, v) in list.iter().enumerate() {
                    if i > 0 {
                        out.push(b',');
                    }
                    self.format_json(out, v, indent, quote);
                }
                out.extend(s.close_list.bytes());
            }
            Sv::Hash(h) => {
                let h = h.borrow();
                out.extend(s.open.bytes());
                for (i, key) in ordered_keys(&h).iter().enumerate() {
                    if i > 0 {
                        out.push(b',');
                    }
                    let name = self.escape_json(key, Quoting { numbers: true, ..quote });
                    out.extend(cat!["\n", indent, "  ", name, s.separator, " "]);
                    let v = h.get(key).unwrap_or(&Sv::Undef);
                    if self.show_id == Some(IdFormat::Hex) && *key == "id" {
                        if v.is_undef() {
                            warn_undef("pattern match (m//)");
                        }
                        // hack to force decimal id's to be printed as strings with -H
                        if is_decimal(&v.to_pstr()) {
                            out.extend(cat!["\"", v.to_pstr(), "\""]);
                            continue;
                        }
                    }
                    self.format_json(out, v, &format!("{indent}  "), quote);
                }
                out.extend(cat!["\n", indent, s.close]);
            }
            // (note: binary data should have already been converted)
            v if v.is_ref() => out.extend(b"\"<err>\""),
            v => {
                if v.is_undef() {
                    self.warn_undefined(quote);
                }
                out.extend(self.escape_json(&v.to_pstr(), quote));
            }
        }
    }

    /// The messages of Perl if an undefined value is escaped. (The list of the keys of a structure
    /// can contain names that don't exist.)
    fn warn_undefined(&self, quote: Quoting) {
        let is_php = self.json == Some(Json::Php);
        let mut ops = Vec::new();
        if !quote.numbers {
            ops.extend(["$str|pattern match (m//)"; 2]);
        }
        if !is_php && self.binary != Binary::Off {
            ops.extend(["|scalar assignment", "|pattern match (m//)"]);
        }
        ops.push("$str|substitution (s///)");
        if is_php {
            ops.extend((0..if quote.is_binary { 2 } else { 3 }).map(|_| "$str|substitution (s///)"));
        } else {
            ops.extend(["$str|transliteration (tr///)", "$str|substitution (s///)"]);
            if self.alt_charset.is_none() {
                ops.extend(["|scalar assignment", "|pattern match (m//)"]);
            }
        }
        ops.push("$str|concatenation (.) or string");
        ops.iter().filter_map(|op| op.split_once('|')).for_each(|(name, op)| warn_undef_var(name, op));
    }
}

/// `/^-?(\d|[1-9]\d{1,14})(\.\d{1,16})?(e[-+]?\d{1,3})?$/i` (bigger numbers caused problems for
/// some JSON parsers)
fn is_json_number(s: &[u8]) -> bool {
    let s = s.strip_suffix(b"\n").unwrap_or(s);
    let (int, mut rest) = split_digits(s.strip_prefix(b"-").unwrap_or(s));
    if int.is_empty() || int.len() > 15 || (int.len() > 1 && int[0] == b'0') {
        return false;
    }
    if let Some(r) = rest.strip_prefix(b".") {
        let (frac, r) = split_digits(r);
        if frac.is_empty() || frac.len() > 16 {
            return false;
        }
        rest = r;
    }
    if let Some(r) = rest.strip_prefix(b"e").or(rest.strip_prefix(b"E")) {
        let (exp, r) = split_digits(r.strip_prefix(b"-").or(r.strip_prefix(b"+")).unwrap_or(r));
        if exp.is_empty() || exp.len() > 3 {
            return false;
        }
        rest = r;
    }
    rest.is_empty()
}

/// `/^\d+\.\d+$/`
fn is_decimal(s: &[u8]) -> bool {
    let (int, rest) = split_digits(s);
    let frac = rest.strip_prefix(b".").unwrap_or_default();
    !int.is_empty() && !frac.is_empty() && frac.iter().all(u8::is_ascii_digit)
}

impl Printer<'_> {
    /// `$ind` and `$sep`: indentation of the tags, and separator after their names. (The script
    /// doesn't set them, and `$quote`, if there is also an option for an HTML page.)
    fn json_layout(&self) -> (&'static str, &'static str) {
        let indent = if self.cmd.show_group.is_some() && !self.cmd.group_for_all() { "    " } else { "  " };
        if self.is_html() { ("", "") } else { (indent, self.cmd.json_syntax().separator) }
    }

    fn json_quoting(&self, is_binary: bool) -> Quoting {
        Quoting { numbers: !self.is_html() && self.et.options.struct_format.str_eq("JSONQ"), is_binary }
    }

    fn is_html(&self) -> bool {
        self.cmd.html != Html::No
    }

    /// Print text with strings that have been encoded for the layers of the file.
    fn print_encoded(&self, s: Vec<u8>) {
        if let Some(t) = &self.text {
            t.out.write_encoded(&s);
        }
    }

    pub(super) fn start_json(&mut self) {
        let s = self.cmd.json_syntax();
        let name = self.cmd.convert_file_name(self.et, self.file);
        let name = self.cmd.escape_json(&name, Quoting { numbers: true, is_binary: false });
        let comma = if self.cmd.comma { ",\n" } else { "" };
        self.print_encoded(cat![comma, s.open, "\n  \"SourceFile\"", s.separator, " ", name]);
        self.cmd.comma = true;
    }

    pub(super) fn end_json(&mut self) {
        let close = self.cmd.json_syntax().close;
        if is_true(&self.last_group) {
            self.print_encoded(cat!["\n  ", close]);
        }
        self.print_encoded(cat!["\n", close]);
        self.cmd.comma = true;
    }

    /// Start an object for the tags of a group.
    pub(super) fn start_json_group(&mut self, group: &PStr) {
        let s = self.cmd.json_syntax();
        let is_first = !is_true(&self.last_group);
        let close = if is_first { String::new() } else { format!("\n  {}", s.close) };
        let comma = if !is_first || self.cmd.comma { "," } else { "" };
        self.print_encoded(cat![close, comma, "\n  \"", group, "\"", s.separator, " ", s.open]);
        self.cmd.comma = false;
        self.printed.clear(); // allow duplicate names in different groups
    }

    pub(super) fn print_json(&mut self, tag: &Tag<'_>) {
        let name: PStr = match &tag.group {
            Some(g) if self.cmd.group_for_all() => cat![g, ":", tag.name].into(),
            _ => tag.name.clone(),
        };
        if !self.printed.insert(name.clone()) {
            return;
        }
        let val = if self.cmd.show_id.is_some() || self.cmd.format < 0 {
            self.json_details(tag)
        } else {
            tag.val.clone()
        };
        let (indent, separator) = self.json_layout();
        let comma = if self.cmd.comma { "," } else { "" };
        let mut out = cat![comma, "\n", indent, "\"", name, "\"", separator, " "];
        self.cmd.format_json(&mut out, &val, indent, self.json_quoting(tag.is_binary));
        self.print_encoded(out);
        self.cmd.comma = true;
    }

    /// An object with the value and more information about the tag (`-l`, `-D`, `-t`).
    fn json_details(&mut self, tag: &Tag<'_>) -> Sv {
        let mut h = Hv::new();
        let mut add = |key: &str, val: Sv| _ = h.insert(key.into(), val);
        add("val", tag.val.clone());
        if self.cmd.show_id.is_some() {
            let (id, lang) = self.tag_id(tag.key, |id| id);
            if let Some(lang) = lang {
                add("lang", lang.into());
            }
            add("id", id.into());
        }
        if self.cmd.tab_format {
            add("table", self.et.get_table_name(tag.key).into());
            if let Some(index) = self.et.get_tag_index(tag.key) {
                add("index", index.into());
            }
        }
        if self.cmd.format < 0 {
            add("desc", self.et.get_description(tag.key).into());
            if self.et.options.print_conv.truthy() {
                let num = self.et.get_value(tag.key, Some(ValueType::ValueConv));
                if num.is_defined() && !is_equal(&num, &tag.val, true) {
                    add("num", num);
                }
            }
            if let Some(extra) = self.et.tag_extra.get(tag.key) {
                if let Some(format) = extra.group(6) {
                    add("fmt", format.into());
                }
                if let Some(data) = &extra.bin_val {
                    add("hex", self.hex_dump(data).into());
                }
                if let Some(r) = extra.rational.as_ref().filter(|_| self.et.options.save_bin.truthy()) {
                    add("rat", r.into());
                }
            }
        }
        Sv::hash(h)
    }

    /// Bytes in hexadecimal, up to the length given by the LimitLongValues option.
    fn hex_dump(&self, data: &[u8]) -> String {
        let max = (self.et.options.limit_long_values.to_num() - 5.0) / 3.0;
        let hex = |d: &[u8]| d.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>();
        if max >= 0.0 && data.len() > max as usize {
            let mut h = hex(&data[..max as usize]);
            h.push("[...]".into());
            return h.join(" ");
        }
        hex(data).join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn escape(cmd: &Command, s: impl Into<PStr>) -> String {
        String::from_utf8(cmd.escape_json(&s.into(), Quoting::default())).unwrap()
    }

    #[test]
    fn json_strings() {
        // (results of the Perl function)
        let mut cmd = Command { json: Some(Json::Json), ..Command::default() };
        for (s, want) in [
            ("12", "12"),
            ("-0.5e+10", "-0.5e+10"),
            ("012", "\"012\""),
            ("1.", "\"1.\""),
            ("1234567890123456", "\"1234567890123456\""),
            ("True", "true"),
            ("FALSE\n", "false\n"),
            ("true\n\n", "\"true\\n\\n\""),
            ("a\"b\\\t\u{1}\0\u{7f}", "\"a\\\"b\\\\\\t\\u0001\\u007F\""),
            ("$x", "\"$x\""),
        ] {
            assert_eq!(escape(&cmd, s.as_bytes()), want);
        }
        assert_eq!(escape(&cmd, b"a\xffb"), "\"a?b\"");
        cmd.binary = Binary::Encoded;
        assert_eq!(escape(&cmd, b"a\xffb"), "\"base64:Yf9i\"");
    }

    #[test]
    fn php_strings() {
        let cmd = Command { json: Some(Json::Php), ..Command::default() };
        for (s, want) in [
            ("True", "\"True\""),
            ("$x\n\u{1}\0", "\"\\$x\\n\\x01\""),
            ("a\0b", "\"a\\x00b\""),
        ] {
            assert_eq!(escape(&cmd, s.as_bytes()), want);
        }
    }

    #[test]
    fn json_values() {
        let mut cmd = Command { json: Some(Json::Json), ..Command::default() };
        let list = Sv::list(vec![Sv::from("a"), Sv::Int(1)]);
        let mut h = Hv::new();
        h.insert("b".into(), list.clone());
        h.insert("a".into(), Sv::from("x"));
        let format = |cmd: &Command, v: &Sv| {
            let mut out = Vec::new();
            cmd.format_json(&mut out, v, "  ", Quoting::default());
            String::from_utf8(out).unwrap()
        };
        assert_eq!(format(&cmd, &Sv::hash(h)), "{\n    \"a\": \"x\",\n    \"b\": [\"a\",1]\n  }");
        cmd.join_lists = true;
        assert_eq!(format(&cmd, &list), "\"a, 1\"");
    }
}
