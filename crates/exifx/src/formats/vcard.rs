// SPDX-License-Identifier: GPL-3.0-or-later
//! vCard (VCF), iCalendar (ICS) and V-Note (VNT) files (`VCard.pm`).
//!
//! Tag IDs are the names of properties in lower case with an upper case first letter. The names
//! of objects that contain the property, and its "TYPE" parameter, are added to them.

use super::xmp::decode_base64;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_lang_info, require, table, Table};
use crate::engine::tag::{TagInfo, TagRef};
use crate::engine::ExifTool;
use crate::perl::num::warn_undef_var;
use crate::perl::{PStr, Sv};
use crate::{pcat, pdata, rx};
use rustc_hash::FxHashMap;

crate::subs! { "Image::ExifTool::VCard" =>
    Process ProcessVCard = |et, dir, _| process_vcard(et, dir);
    Val DecodeVCardText = |et, a| {
        let text = |i: usize| a.get(i).filter(|v| v.is_defined()).map(Sv::to_pstr);
        decode_vcard_text(et, &text(1).unwrap_or_default(), text(2).as_ref())
    };
}

/// `ucfirst lc $str`
fn title_case(s: &[u8]) -> PStr {
    PStr::from(s.to_ascii_lowercase()).ucfirst()
}

/// Unescape characters: `s/\\(.)/$unescapeVCard{$1}||$1/sge`. Commas that aren't escaped are
/// replaced by `comma`.
fn unescape(s: &[u8], comma: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.iter();
    while let Some(&b) = bytes.next() {
        out.push(match b {
            b',' => comma,
            b'\\' => match bytes.next() {
                Some(b'n' | b'N') => b'\n',
                Some(&c) => c,
                None => b,
            },
            _ => b,
        });
    }
    out
}

/// `GetVCardTag($et, $table, $tag, $name, $srcInfo, $langCode)`: get the definition of a tag,
/// creating it if necessary with the properties of the tag for the plain property.
///
/// @perl Image::ExifTool::VCard::GetVCardTag
fn get_vcard_tag(
    et: &mut ExifTool,
    table: Table,
    tag: &PStr,
    name: &PStr,
    source: Option<&TagRef>,
    lang: Option<&PStr>,
) -> Option<TagRef> {
    let info = table.info(tag).unwrap_or_else(|| {
        let info = match source {
            Some(t) => TagInfo::clone(t),
            None => {
                et.vprint(0, [et.indent.as_bytes(), b"[adding ", tag, b"]\n"].concat());
                TagInfo::default()
            }
        };
        info.set_name(name);
        info.delete("Description"); // create new description
        add_tag_to_table(table, tag, info, false)
    });
    // handle alternate languages (the "language" parameter)
    match lang.filter(|l| l.truthy()) {
        Some(lang) => get_lang_info(&info, lang),
        None => Some(info),
    }
}

/// `DecodeVCardText($et, $val, $enc)`: decode vCard text. Returns a list if the text contains
/// commas.
///
/// @perl Image::ExifTool::VCard::DecodeVCardText
fn decode_vcard_text(et: &mut ExifTool, val: &PStr, enc: Option<&PStr>) -> Sv {
    let mut val = val.clone();
    match &enc.map(|e| e.to_ascii_lowercase()).unwrap_or_default()[..] {
        b"b" | b"base64" => {
            require("Image::ExifTool::XMP");
            return Sv::bin(decode_base64(&val));
        }
        b"quoted-printable" => {
            // convert "=HH" hex codes to characters
            let hex = |s: &[u8]| s.iter().fold(0, |n, &b| n << 4 | (b as char).to_digit(16).unwrap_or(0) as u8);
            if let Some(s) = rx!("=([0-9a-f]{2})"; "i").replace_all(&val, |c| PStr::from(&[hex(&c[1])][..])) {
                val = s;
            }
        }
        _ => {}
    }
    let val = et.decode(&val, "UTF8"); // convert from UTF-8
    // convert unescaped commas to nulls to separate list items,
    // and unescape necessary characters in value
    let text = unescape(&val, 0);
    // split into list if necessary
    let mut list: Vec<&[u8]> = text.split(|&b| b == 0).collect();
    while list.last().is_some_and(|s| s.is_empty()) {
        list.pop();
    }
    if list.len() > 1 {
        return Sv::list(list.into_iter().map(Sv::from).collect());
    }
    text.into()
}

/// An object that contains the current line, and the number of each kind of object in it.
#[derive(Default)]
struct Level {
    /// Name of the object ("Alarm"), or empty for the outermost one.
    object: PStr,
    count: FxHashMap<PStr, i64>,
}

/// State while a file is read.
struct Reader {
    raf: Raf,
    table: Table,
    /// Kind of file, for warnings.
    label: &'static str,
    /// Top-level component of a calendar that contains the current line.
    component: Option<PStr>,
    /// How many of these there were so far.
    comp_num: FxHashMap<PStr, i64>,
    levels: Vec<Level>,
    /// Was the last line the end of a card or calendar?
    ok: bool,
}

/// Name and parameters of a property.
struct Property {
    tag: PStr,
    name: PStr,
    source: Option<TagRef>,
    params: FxHashMap<PStr, PStr>,
}

/// Read information in a vCard file. Returns 1 on success, 0 if this wasn't a valid vCard file.
///
/// @perl Image::ExifTool::VCard::ProcessVCard
fn process_vcard(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let buff = raf.read(24);
    if buff.is_empty() || !raf.seek(0, 0) {
        return 0;
    }
    let is_start = |s: &str| buff.get(..s.len()).is_some_and(|b| b.eq_ignore_ascii_case(s.as_bytes()));
    let (file_type, label, name, ext, mime) = if is_start("BEGIN:VCARD\r\n") {
        ("VCard", "vCard", "Main", "VCF", None)
    } else if is_start("BEGIN:VCALENDAR\r\n") {
        ("ICS", "iCalendar", "VCalendar", "ICS", None)
    } else if is_start("BEGIN:VNOTE\r\n") {
        ("VNote", "vNote", "VNote", "VNT", Some("text/v-note"))
    } else {
        return 0;
    };
    et.set_file_type_to(Some(file_type), mime, Some(ext));
    if et.options.fast_scan.to_num() == 3.0 {
        return 1;
    }
    let mut reader = Reader {
        raf,
        table: table(&format!("VCard::{name}")),
        label,
        component: None,
        comp_num: FxHashMap::default(),
        levels: vec![Level::default()],
        ok: false,
    };
    // read ahead to next line to see if it is a continuation
    let mut next = reader.read_line();
    while let Some(first) = next {
        let mut line = first.to_vec();
        next = reader.read_line();
        while let Some(more) = next.as_ref().and_then(|n| n.strip_prefix(b" ").or_else(|| n.strip_prefix(b"\t"))) {
            line.extend_from_slice(more);
            next = reader.read_line();
        }
        reader.process_line(et, line.into());
    }
    et.set_group1 = None;
    et.doc_num = Sv::Undef;
    if !reader.ok {
        et.warn(format!("Missing {label} end"));
    }
    1
}

impl Reader {
    fn read_line(&self) -> Option<PStr> {
        let line = self.raf.read_line_sep(b"\r\n")?;
        Some(line.strip_suffix(b"\r\n").map_or(line.clone(), |l| line.slice(..l.len())))
    }

    fn process_line(&mut self, et: &mut ExifTool, line: PStr) {
        if let Some(c) = rx!(r"^(BEGIN|END):(V?)(\w+)$"; "i").captures(&line) {
            let is_begin = c[1].len() == 5;
            self.process_object(is_begin, &title_case(&c[3]), !c[2].is_empty());
            return;
        }
        if self.ok {
            self.ok = false;
            et.doc_count += 1;
            et.doc_num = et.doc_count.into(); // read next card as a new document
        }
        let len = line.iter().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.')).count();
        if len == 0 {
            et.warn(format!("Unrecognized line in {} file", self.label));
            return;
        }
        let mut prop = self.new_property(et, &line.slice(..len));
        let Some(val) = prop.read_params(&line[len..]) else {
            et.warn(format!("Invalid line in {} file", self.label));
            return;
        };
        self.save(et, prop, val);
    }

    /// Process a line with the start or end of an object. `is_v`: its name begins with "V".
    fn process_object(&mut self, is_begin: bool, what: &PStr, is_v: bool) {
        if matches!(what.as_bytes(), b"Card" | b"Calendar" | b"Note") {
            if is_begin {
                self.levels = vec![Level::default()]; // reset group counters
            } else {
                self.ok = true; // ok if we read at least on full VCARD or VCALENDAR
            }
            return;
        }
        // absorb top-level component into family 1 group name
        if pdata!("VCard.pm/isComponent").contains(what) {
            if is_begin && self.component.is_none() {
                // begin a new top-level component
                self.levels = vec![Level::default()];
                self.component = Some(what.clone());
                *self.comp_num.entry(what.clone()).or_insert(0) += 1;
                return;
            }
            if !is_begin && self.component.as_ref() == Some(what) {
                // this top-level component has ended
                self.component = None;
                return;
            }
        }
        // keep count of each component at this level
        if is_begin {
            if let Some(level) = self.levels.last_mut().filter(|_| is_v) {
                *level.count.entry(what.clone()).or_insert(0) += 1;
            }
            self.levels.push(Level { object: what.clone(), ..Level::default() });
        } else if self.levels.len() > 1 {
            self.levels.pop();
        }
    }

    /// Tag ID and name for a property, and its definition. Also sets the family 1 group.
    fn new_property(&self, et: &mut ExifTool, prop: &PStr) -> Property {
        let mut tag = prop.clone();
        // set group if it exists
        et.set_group1 = match prop.iter().position(|&b| b == b'.').filter(|&i| i > 0) {
            Some(i) => {
                tag = prop.slice(i + 1..);
                Some(title_case(&prop[..i]))
            }
            None => self.component.as_ref().map(|c| pcat![c, self.comp_num.get(c).unwrap_or(&0).to_string()]),
        };
        // preserve mixed case in name if it exists
        let has_lower = tag.iter().any(u8::is_ascii_lowercase);
        let mut name = if has_lower { tag.ucfirst() } else { title_case(&tag) };
        // vCard tag ID's are case-insensitive, so normalize to lowercase with
        // an uppercase first letter for use as a tag name
        tag = title_case(&tag);
        let source = et.get_tag_info(self.table, &tag);
        if let Some(t) = &source {
            name = t.name(); // use our name
        } else if let Some(n) = name.strip_prefix(b"X-") {
            name = PStr::from(n).ucfirst(); // remove leading "X-" from name if it exists
        }
        // add object name(s) to tag if necessary
        for i in (0..self.levels.len() - 1).rev() {
            // use containing object name as tag prefix
            // (this is the innermost object for the first level)
            let object = &self.levels[i.checked_sub(1).unwrap_or(self.levels.len() - 1)].object;
            if i == 1 {
                // (the outermost level isn't an object)
                for operation in ["hash element", "concatenation (.) or string", "concatenation (.) or string"] {
                    warn_undef_var("$pre", operation);
                }
            }
            // add index for object number
            let n = self.levels[i].count.get(object).map(i64::to_string).unwrap_or_default();
            tag = [&object[..], n.as_bytes(), &tag].concat().into();
            name = [&object[..], n.as_bytes(), &name].concat().into();
        }
        Property { tag, name, source, params: FxHashMap::default() }
    }

    fn save(&self, et: &mut ExifTool, prop: Property, mut val: PStr) {
        let Property { mut tag, mut name, source, mut params } = prop;
        let mut add = |s: &[u8]| {
            tag = [&tag[..], s].concat().into();
            name = [&name[..], s].concat().into();
        };
        // add 'Type' parameter to id and name if it exists
        if let Some(t) = params.get(&b"Type"[..]).filter(|t| t.truthy()) {
            add(t);
        }
        // convert base64-encoded data
        if let Some(c) = rx!(r"^data:(\w+)/(\w+);base64,").captures(&val) {
            add(&title_case(&c[1]));
            add(&title_case(&c[2]));
            params.insert("Encoding".into(), "base64".into());
            val = c.after().into();
        }
        let text = decode_vcard_text(et, &val, params.get(&b"Encoding"[..]));
        let lang = params.get(&b"Language"[..]);
        let info = get_vcard_tag(et, self.table, &tag, &name, source.as_ref(), lang);
        et.handle_tag_with(self.table, &tag, text, Parms { tag_info: info, ..Parms::default() });
        // handle some other parameters that we care about (ignore the rest for now)
        for p in ["Geo", "Label", "Tzid"] {
            let Some(val) = params.get(p.as_bytes()) else { continue };
            // use tag attributes from our table if it exists
            let source = et.get_tag_info(self.table, p);
            let param = source.as_ref().map_or_else(|| p.into(), |t| t.name());
            let text = decode_vcard_text(et, val, None);
            // add parameter to tag ID and name
            let tag: PStr = [&tag[..], p.as_bytes()].concat().into();
            let name = [&name[..], &param].concat().into();
            let info = get_vcard_tag(et, self.table, &tag, &name, source.as_ref(), lang);
            et.handle_tag_with(self.table, &tag, text, Parms { tag_info: info, ..Parms::default() });
        }
    }
}

impl Property {
    /// Parse the parameters after the name of a property. Returns the value of the property, or
    /// `None` if the line isn't valid.
    fn read_params(&mut self, line: &[u8]) -> Option<PStr> {
        let mut rest = line;
        while let Some(s) = rest.strip_prefix(b";") {
            let len = s.iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'-').count();
            let (mut param, mut s) = (title_case(&s[..len]), s);
            // convert old vCard 2.x parameters to the new "TYPE=" format
            match s[len..].strip_prefix(b"=") {
                Some(v) => s = v,
                None => param = "Type".into(),
            }
            // read parameter value
            // (added to an earlier value of the same parameter)
            let mut val = self.params.get(&param).map(|v| v.to_vec()).unwrap_or_default();
            while let Some((part, after)) = split_param(s) {
                let part = if param == "Type" { title_case(part) } else { part.into() };
                val.extend_from_slice(&part);
                s = after;
            }
            self.params.insert(param, unescape(&val, b',').into());
            rest = s;
        }
        rest.strip_prefix(b":").map(PStr::from)
    }
}

/// The next part of the value of a parameter, and what follows it: a text in quotes, or up to a
/// comma, which is part of the value then.
fn split_param(s: &[u8]) -> Option<(&[u8], &[u8])> {
    if let Some(quoted) = s.strip_prefix(b"\"") {
        if let Some(end) = quoted.iter().position(|&b| b == b'"') {
            let after = &quoted[end + 1..];
            return Some((&quoted[..end], after.strip_prefix(b",").unwrap_or(after)));
        }
    }
    let mut len = s.iter().take_while(|b| !matches!(b, b'"' | b';' | b':' | b',')).count();
    if len == 0 {
        return None;
    }
    len += usize::from(s.get(len) == Some(&b','));
    Some(s.split_at(len))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::testing::read;

    fn vcard(data: &str) -> Vec<String> {
        read(&mut ExifTool::new(), process_vcard, data.replace('\n', "\r\n"))
    }

    #[test]
    fn contacts() {
        let data = "BEGIN:VCARD\nVERSION:4.0\nFN;CHARSET=UTF-8:Zo\u{eb} \\n x\\, y\n\
                    N;LANGUAGE=fr:Nom;Pr\u{e9}nom;;;\nTEL;TYPE=work,voice;VALUE=uri:tel:+1-111\nTEL;WORK;FAX:123\n\
                    item1.EMAIL;type=INTERNET:a@b.c\nitem1.X-ABLabel:Work\nPHOTO;ENCODING=b;TYPE=JPEG:AAEC\n AwQ=\n\
                    LOGO:data:image/png;base64,iVBORw0KGgo=\nNOTE;ENCODING=QUOTED-PRINTABLE:caf=C3=A9=0A=\nnext\n\
                    ADR;TYPE=home;LABEL=\"a\\nb\":;;Street 1;City\nCATEGORIES:a,b\\,c\nX-A-b;P=1:x\nEND:VCARD\n";
        let tags = [
            "VCard:VCardVersion=4.0",
            "VCard:FormattedName=Zo\\xc3\\xab \\x0a x, y",
            "VCard:Name-fr=Nom;Pr\\xc3\\xa9nom;;;",
            "VCard:TelephoneWorkVoice=tel:+1-111",
            "VCard:TelephoneWorkFax=123",
            "Item1:EmailInternet=a@b.c",
            "Item1:ABLabel=Work",
            "VCard:PhotoJpeg=REF<\\x00\\x01\\x02\\x03\\x04>",
            "VCard:LogoImagePng=REF<\\x89PNG\\x0d\\x0a\\x1a\\x0a>",
            "VCard:Note=caf\\xc3\\xa9\\x0a=",
            "ExifTool:Warning=Invalid line in vCard file",
            "VCard:AddressHome=;;Street 1;City",
            "VCard:AddressHomeLabel=a\\x0ab",
            "VCard:Categories=[a,b,c]",
            "VCard:A-b=x",
        ];
        assert_eq!(vcard(data), tags);
        // continued lines, and a second card without end
        let data = "BEGIN:VCARD\nFN:a\n  b\n\tc\nEND:VCARD\nBEGIN:VCARD\nFN:d";
        let tags = ["VCard:FormattedName=a bc", "VCard:FormattedName (1)=d", "ExifTool:Warning=Missing vCard end"];
        assert_eq!(vcard(data), tags);
    }

    #[test]
    fn calendars_and_notes() {
        let data = "BEGIN:VCALENDAR\nPRODID:P\nBEGIN:VTIMEZONE\nTZID:Z\nBEGIN:STANDARD\nTZNAME:EST\nEND:STANDARD\n\
                    END:VTIMEZONE\nBEGIN:VEVENT\nDTSTART;TZID=Z:20190102T030405\nATTENDEE;CN=\"A B\";ROLE=CHAIR:mailto:a@b\n\
                    BEGIN:VALARM\nTRIGGER;RELATED=START:-PT10M\nEND:VALARM\nEND:VEVENT\nBEGIN:VEVENT\nSUMMARY:Two\n\
                    END:VEVENT\nBEGIN:X-Y\nA:1\nEND:X-Y\nEND:VCALENDAR\n";
        let tags = [
            "VCalendar:Software=P",
            "Timezone1:TimezoneID=Z",
            "Timezone1:StandardTimezoneName=EST",
            "Event1:DateTimeStart=20190102T030405",
            "Event1:DateTimeStartTimezoneID=Z",
            "Event1:Attendee=mailto:a@b",
            "Event1:Alarm1Trigger=-PT10M",
            "Event2:Summary=Two",
            "VCalendar:Begin=X-Y",
            "VCalendar:TagA=1",
            "VCalendar:End=X-Y",
        ];
        assert_eq!(vcard(data), tags);
        let data = "BEGIN:VNOTE\nBODY;ENCODING=QUOTED-PRINTABLE:a=0D=0Ab\nDCREATED:20090203T040506\nEND:VNOTE\n";
        assert_eq!(vcard(data), ["VNote:Body=a\\x0d\\x0ab", "VNote:CreateDate=20090203T040506"]);
    }
}
