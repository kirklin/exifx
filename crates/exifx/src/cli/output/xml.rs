// SPDX-License-Identifier: GPL-3.0-or-later
//! RDF/XML output.

use super::{is_equal, is_true, Printer, Tag};
use crate::cli::bytes::cat;
use crate::cli::state::Command;
use crate::engine::charset::{fix_utf8, is_utf8};
use crate::engine::out::from_text;
use crate::engine::value::{ordered_keys, ValueType};
use crate::formats::html::escape_html_as;
use crate::formats::xmp::{encode_base64, escape_xml, full_escape_xml};
use crate::pcat;
use crate::perl::num::{warn_undef, warn_undef_var};
use crate::perl::pstr::Joined;
use crate::perl::{self, wide, PStr, Sv};
use indexmap::IndexMap;

/// Is this a control character that is invalid in XML?
fn is_invalid(b: u8) -> bool {
    b < 0x20 && !matches!(b, 9 | 10 | 13)
}

/// Make a valid XML name: remove other characters, and add an underline if it doesn't start
/// with a letter.
fn xml_name(name: &[u8]) -> Vec<u8> {
    let mut name: Vec<u8> = name.iter().copied().filter(|b| b.is_ascii_alphanumeric() || b"-_.".contains(b)).collect();
    if !name.first().is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_') {
        name.insert(0, b'_');
    }
    name
}

/// Text with "\n" at the end of each line, which is replaced when it is written.
fn lines_of(s: PStr) -> PStr {
    let utf8 = s.is_utf8();
    PStr::from(from_text(s.into_vec())).with_utf8(utf8)
}

impl Command {
    /// Clean a string for XML: escape characters, and replace control characters and malformed
    /// UTF-8.
    ///
    /// @perl main::CleanXML
    fn clean_xml(&self, s: &PStr) -> PStr {
        escape_xml(&self.valid_xml(s))
    }

    fn valid_xml(&self, s: &PStr) -> PStr {
        wide::map(s, |s| {
            let mut s: PStr = s.iter().map(|&b| if is_invalid(b) { b'.' } else { b }).collect::<Vec<_>>().into();
            if self.alt_charset.is_none() {
                fix_utf8(&mut s, None);
            }
            s
        })
    }

    /// Escape characters for HTML, in the character set of the output.
    fn escape_html(&self, s: &PStr) -> PStr {
        escape_html_as(s, self.alt_charset.as_ref().map(PStr::to_text).as_deref())
    }

    /// Encode a string for XML. Binary data is encoded as base64. Returns the URI of the
    /// encoding if there is one.
    ///
    /// @perl main::EncodeXML
    fn encode_xml(&self, s: &PStr) -> (PStr, Option<&'static str>) {
        let is_valid = self.alt_charset.is_some() || wide::all(s, |s| is_utf8(s, false) >= 0);
        if s.iter().any(|&b| is_invalid(b)) || !is_valid {
            (encode_base64(&wide::low_bytes(s), false), Some("http://www.w3.org/2001/XMLSchema#base64Binary"))
        } else if self.escape_html {
            (self.escape_html(s), None)
        } else {
            (escape_xml(s), None)
        }
    }

    /// Format a value of any type, starting with the end of the opening tag.
    ///
    /// @perl main::FormatXML
    fn format_xml(&self, val: &Sv, indent: &str, group: &[u8]) -> PStr {
        let _call = perl::enter("main::FormatXML");
        match val {
            Sv::Array(list) => {
                // convert list into an rdf:Bag
                let mut out = Joined::from_start(pcat![">\n", indent, " <rdf:Bag>"]);
                for v in list.borrow().iter() {
                    let item = self.format_xml(v, &format!("{indent}  "), group);
                    out.push(&pcat!["\n", indent, "  <rdf:li", item, "</rdf:li>"]);
                }
                out.push(&pcat!["\n", indent, " </rdf:Bag>\n", indent]);
                out.finish()
            }
            Sv::Hash(h) => {
                let h = h.borrow();
                let mut out = Joined::from_start(" rdf:parseType='Resource'>".into());
                for key in ordered_keys(&h) {
                    // (some variable-namespace XML structure fields may have a different group)
                    let colon = key.iter().position(|&b| b == b':');
                    let (ns, name) = match colon {
                        // colons in JSON structure elements are not namespaces
                        Some(_) if group == b"JSON" => {
                            (group, key.iter().map(|&b| if b == b':' { b'_' } else { b }).collect())
                        }
                        Some(i) => (&key[..i], key[i + 1..].to_vec()),
                        None => (group, key.to_vec()),
                    };
                    let token = cat![xml_name(ns), ":", xml_name(&name)];
                    let v = self.format_xml(h.get(&key).unwrap_or(&Sv::Undef), &format!("{indent} "), group);
                    out.push(&pcat!["\n", indent, " <", token, v, "</", token, ">"]);
                }
                out.push(&pcat!["\n", indent]);
                out.finish()
            }
            Sv::Undef => {
                // (the list of the keys of a structure can contain names that don't exist)
                warn_undef("pattern match (m//)");
                if self.alt_charset.is_none() {
                    ["scalar assignment", "pattern match (m//)"].into_iter().for_each(warn_undef);
                }
                warn_undef_var("$str", "substitution (s///)");
                if self.escape_html {
                    warn_undef_var("$str", "pattern match (m//)");
                }
                warn_undef_var("$val", "concatenation (.) or string");
                ">".into()
            }
            // (note: binary data should have already been converted)
            v => match self.encode_xml(&v.to_pstr()) {
                (text, Some(encoding)) => pcat![" rdf:datatype='", encoding, "'>\n", text],
                (text, None) => pcat![">", text],
            },
        }
    }
}

/// Add tag groups from structure fields to a list for xmlns.
///
/// @perl main::AddGroups
fn add_groups(val: &Sv, group: &PStr, groups: &mut IndexMap<PStr, PStr>) {
    let _call = perl::enter("main::AddGroups");
    match val {
        Sv::Hash(h) => {
            let h = h.borrow();
            let mut keys: Vec<&PStr> = h.keys().collect();
            keys.sort();
            for key in keys {
                if let Some(i) = key.iter().position(|&b| b == b':').filter(|_| *group != "JSON") {
                    groups.entry(key.slice(..i)).or_insert_with(|| group.clone());
                }
                if h[key].is_ref() {
                    add_groups(&h[key], group, groups);
                }
            }
        }
        Sv::Array(list) => list.borrow().iter().filter(|v| v.is_ref()).for_each(|v| add_groups(v, group, groups)),
        _ => {}
    }
}

impl Printer<'_> {
    pub(super) fn start_xml(&mut self, tags: &[PStr]) {
        // define namespaces for all tag groups
        let mut groups: IndexMap<PStr, PStr> = IndexMap::new();
        for key in tags {
            let names = self.et.get_all_groups_of(key, false);
            let name = |i: usize| names.get(i).filter(|g| is_true(g)).cloned();
            let (g0, g1) = match (name(0), name(1)) {
                (g0, Some(g1)) => (g0.unwrap_or_default(), g1),
                _ if self.cmd.force_print.is_some() => ("Unknown".into(), "Unknown".into()),
                _ => continue,
            };
            // add groups from structure fields
            if let Some(val) = self.info.get(key).filter(|v| v.is_ref()) {
                add_groups(val, &g0, &mut groups);
            }
            // include family 0 and 1 groups in URI except for internal tags
            // (this will put internal tags in the "XML" group on readback)
            groups.entry(g1).or_insert(g0);
        }
        let mut out = cat!["\n<rdf:Description rdf:about='", self.cmd.clean_xml(self.file), "'"];
        out.extend(b"\n  xmlns:et='http://ns.exiftool.org/1.0/'");
        out.extend(cat![" et:toolkit='Image::ExifTool ", crate::engine::config::version(), "'"]);
        for (g1, g0) in &groups {
            let is_internal = g0 == g1 && [&b"ExifTool"[..], b"File", b"Composite", b"Unknown"].contains(&&g0[..]);
            let uri = if is_internal { g0.to_vec() } else { cat![g0, "/", g1] };
            out.extend(cat!["\n  xmlns:", g1, "='http://ns.exiftool.org/", uri, "/1.0/'"]);
        }
        if self.cmd.format < 1 {
            out.push(b'>'); // finish rdf:Description token unless short format
        }
        self.print(out);
    }

    pub(super) fn end_xml(&mut self) {
        // close rdf:Description element
        self.print(if self.cmd.format < 1 { "\n</rdf:Description>\n" } else { "/>\n" });
    }

    pub(super) fn print_xml(&mut self, tag: &Tag<'_>) {
        let group = tag.group.clone().unwrap_or_default();
        let token = cat![group, ":", tag.name];
        if self.cmd.format > 0 {
            // XML does not allow duplicate attributes
            if self.printed.insert(token.clone().into()) {
                let val = lines_of(self.xml_attribute(&tag.val));
                self.print(pcat!["\n ", token, "='", val, "'"]);
            }
            return;
        }
        let attributes = self.xml_attributes(tag);
        let indent = if self.cmd.format >= 0 { " " } else { "   " };
        // (values may have line breaks of Windows, which must not be changed when the text is written there)
        let val = lines_of(self.cmd.format_xml(&tag.val, indent, &group));
        if self.cmd.format >= 0 {
            // normal output format (note: this will give
            // non-standard RDF/XML if there are any attributes)
            self.print(pcat!["\n <", token, attributes, val, "</", token, ">"]);
            return;
        }
        // long format: description and both values
        let desc = self.et.get_description(tag.key);
        let end = if attributes.is_empty() {
            self.print(cat!["\n <", token, " rdf:parseType='Resource'>"]);
            ""
        } else {
            self.print(cat!["\n <", token, ">\n  <rdf:Description", attributes, ">"]);
            "\n  </rdf:Description>"
        };
        self.print(pcat!["\n   <et:desc>", self.cmd.clean_xml(&desc), "</et:desc>"]);
        let mut num = Some(val);
        if self.et.options.print_conv.truthy() {
            self.print(pcat!["\n   <et:prt", num.take().unwrap_or_default(), "</et:prt>"]);
            // print ValueConv value only if different
            let v = self.et.get_value(tag.key, Some(ValueType::ValueConv)).or("");
            if !is_equal(&v, &tag.val, true) {
                num = Some(lines_of(self.cmd.format_xml(&v, indent, &group)));
            }
        }
        if let Some(num) = num {
            self.print(pcat!["\n   <et:val", num, "</et:val>"]);
        }
        self.print(cat![end, "\n </", token, ">"]);
    }

    /// A value in the short format, where each tag is an attribute.
    fn xml_attribute(&mut self, val: &Sv) -> PStr {
        let val = if self.cmd.structured && val.is_ref() {
            crate::formats::xmp_struct::serialize_struct(self.et, val)
        } else {
            val.to_pstr()
        };
        if self.cmd.escape_html { self.cmd.escape_html(&self.cmd.valid_xml(&val)) } else { self.cmd.clean_xml(&val) }
    }

    /// Attributes with the ID and the table of a tag (`-D`, `-t`). New ones must also be added
    /// to `%ignoreEtProp` in XMP.pm.
    fn xml_attributes(&self, tag: &Tag<'_>) -> Vec<u8> {
        let mut out = Vec::new();
        if self.cmd.show_id.is_some() {
            let (id, lang) = self.tag_id(tag.key, |id| full_escape_xml(&id));
            out.extend(cat![" et:id='", id, "'"]);
            if let Some(lang) = lang {
                out.extend(cat![" xml:lang='", lang, "'"]);
            }
        }
        if self.cmd.tab_format {
            out.extend(cat![" et:table='", self.et.get_table_name(tag.key), "'"]);
            if let Some(index) = self.et.get_tag_index(tag.key) {
                out.extend(cat![" et:index='", index.to_string(), "'"]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perl::Hv;

    #[test]
    fn names() {
        assert_eq!(xml_name(b"1st tag"), b"_1sttag");
        assert_eq!(xml_name(b""), b"_");
        assert_eq!(xml_name(b"a-b.c_d"), b"a-b.c_d");
    }

    #[test]
    fn values() {
        // (results of the Perl function)
        let cmd = Command::default();
        let f = |v: Sv| cmd.format_xml(&v, " ", b"XMP-x").to_string();
        assert_eq!(f(Sv::from("a")), ">a");
        assert_eq!(
            f(Sv::from("a\x01")),
            " rdf:datatype='http://www.w3.org/2001/XMLSchema#base64Binary'>\nYQE=\n"
        );
        let list = Sv::list(vec![Sv::from("a"), Sv::Int(2)]);
        assert_eq!(
            f(list.clone()),
            ">\n  <rdf:Bag>\n   <rdf:li>a</rdf:li>\n   <rdf:li>2</rdf:li>\n  </rdf:Bag>\n "
        );
        let mut h = Hv::new();
        h.insert("b".into(), Sv::from("x"));
        h.insert("dc:a".into(), Sv::from("y"));
        assert_eq!(
            f(Sv::hash(h)),
            " rdf:parseType='Resource'>\n  <XMP-x:b>x</XMP-x:b>\n  <dc:a>y</dc:a>\n "
        );
    }
}
