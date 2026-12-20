// SPDX-License-Identifier: GPL-3.0-or-later
//! The cross-reference tables of PDF files: where the objects are.

use super::object::{is_space, DictRef, Obj};
use super::{Failure, Pdf};
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::rx;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

/// Where an object is.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Location {
    /// Position in the file, or 0 for a free object.
    File(i64),
    /// Index in an object stream, and reference to the stream.
    Stream(i64, PStr),
}

/// All cross-reference tables of a file.
#[derive(Default)]
pub struct Xref {
    /// Locations by reference ("12 0 R"), `None` for null objects.
    refs: FxHashMap<PStr, Option<Location>>,
    /// Position of the newest copy of each object by its number (or the number of the next
    /// free object, or of the stream that contains the object).
    offsets: FxHashMap<i64, i64>,
    /// `dicts`: cross-reference streams. They are searched when an object is needed.
    streams: Vec<DictRef>,
}

impl Xref {
    /// Locate any object, including compressed objects. The position is 0 if the object is
    /// free. `None` if there is no such object.
    ///
    /// @perl Image::ExifTool::PDF::LocateAnyObject
    pub(super) fn locate_any(&mut self, reference: &PStr) -> Option<Location> {
        if let Some(found) = self.refs.get(reference) {
            return found.clone();
        }
        // get the object number
        let num = leading_number(reference)?;
        if self.offsets.contains_key(&num) {
            return Some(Location::File(0)); // the object number has been reused (old object is free)
        }
        if self.search_streams(num)? == *reference {
            return self.refs.get(reference).cloned().flatten();
        }
        Some(Location::File(0)) // object is free or was reused
    }

    /// Locate a regular object: its position in the file, or 0 if it is free. `None` if
    /// there is no such object, or if it is compressed.
    ///
    /// @perl Image::ExifTool::PDF::LocateObject
    pub fn locate(&mut self, reference: &PStr) -> Option<i64> {
        match self.locate_any(reference)? {
            Location::File(pos) => Some(pos),
            Location::Stream(..) => None,
        }
    }

    /// Position of the newest copy of an object by its number, or the number of the next
    /// free object if it is free.
    pub fn offset(&mut self, num: i64) -> Option<i64> {
        if !self.offsets.contains_key(&num) {
            self.search_streams(num);
        }
        self.offsets.get(&num).copied()
    }

    /// The cross-reference stream of the newest version.
    pub fn newest_stream(&self) -> Option<&DictRef> {
        self.streams.first()
    }

    /// Scan our cross-reference streams for an object, and add what is found to the other
    /// tables. Returns the reference of the object.
    fn search_streams(&mut self, num: i64) -> Option<PStr> {
        let entry = self.streams.iter().find_map(|dict| stream_entry(dict, num))?;
        // by default, use "o g R" as the reference
        // (o = object number, g = generation number)
        // (it is empty if it is missing because of an invalid width)
        let [kind, value, last] = entry.map(Option::unwrap_or_default);
        let generation = entry[2].map_or(String::new(), |n| n.to_string());
        let (reference, location) = match [kind, value, last] {
            // normal object: offset of object from start, generation number
            [1, offset, _] => (format!("{num} {generation} R"), Some(Location::File(offset))),
            // compressed object: stream object number, index of object in stream
            [2, stream, index] => {
                (format!("{num} 0 R"), Some(Location::Stream(index, format!("{stream} 0 R").into())))
            }
            // free object: next free object in linked list, generation number
            [0, ..] => (format!("{num} {generation} R"), Some(Location::File(0))),
            // treat as a null object
            _ => (format!("{num} {generation} R"), None),
        };
        self.offsets.insert(num, value); // remember offsets by object number too
        let reference = PStr::from(reference);
        self.refs.insert(reference.clone(), location);
        Some(reference)
    }
}

/// The three values for an object in a cross-reference stream.
fn stream_entry(dict: &DictRef, num: i64) -> Option<[Option<i64>; 3]> {
    // quick check to see if the object is in the range for this xref stream
    if num >= dict.get("Size").int() {
        return None;
    }
    let index = dict.get("Index").items()?;
    let int = |i: usize| index.get(i).map_or(0, Obj::int);
    // scan the tables for the specified object
    let mut total = 0i64;
    for i in (0..index.len()).step_by(2) {
        let (start, count) = (int(i), int(i + 1));
        // table is in ascending order, so quit if we have passed the object
        if num < start {
            break;
        }
        if num < start.saturating_add(count) {
            return table_entry(dict, (num - start).saturating_add(total));
        }
        total = total.saturating_add(count);
    }
    None
}

/// The values at a position in the table of a cross-reference stream. (They are undefined if
/// there are less bytes than values, because of widths that aren't numbers.)
fn table_entry(dict: &DictRef, pos: i64) -> Option<[Option<i64>; 3]> {
    let data = dict.borrow().stream.clone()?;
    let size = usize::try_from(dict.borrow().entry_size).ok()?;
    let start = size.checked_mul(usize::try_from(pos).ok()?)?;
    let mut bytes = data.get(start..start.checked_add(size)?)?.iter();
    // extract values from this table entry
    // (can be 1, 2, 3, 4, etc.. bytes per value)
    let widths = dict.get("W").items()?;
    Some(std::array::from_fn(|i| match widths.get(i) {
        Some(w) if w.truthy() => {
            let mut val = bytes.next().map(|b| i64::from(*b));
            for _ in 1..w.int().min(size as i64 + 8) {
                let next = bytes.next().map_or(0, |b| i64::from(*b));
                val = Some(val.unwrap_or(0).saturating_mul(256).saturating_add(next));
            }
            val
        }
        // use default value if W entry is 0 (as per spec)
        // - 0th element defaults to 1, others default to 0
        _ => Some(i64::from(i == 0)),
    }))
}

/// The number at the start of a string.
fn leading_number(s: &PStr) -> Option<i64> {
    let digits = s.iter().take_while(|b| b.is_ascii_digit()).count();
    (digits > 0).then(|| Sv::Str(s.slice(..digits)).to_int())
}

/// An entry of a cross-reference table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XrefEntry {
    /// Position of the object, or the number of the next free object.
    pub offset: i64,
    /// Generation number.
    pub generation: i64,
    pub free: bool,
}

/// Parse an entry of a cross-reference table: "0000000017 00000 n".
fn parse_entry(line: &PStr) -> Option<XrefEntry> {
    let mut words = line.split(|b| is_space(*b)).filter(|w| !w.is_empty());
    let mut number = || {
        let w = words.next()?;
        w.iter().all(u8::is_ascii_digit).then(|| Sv::from(w).to_int())
    };
    let (offset, generation) = (number()?, number()?);
    let free = match words.next()? {
        b"f" => true,
        b"n" => false,
        _ => return None,
    };
    words.next().is_none().then_some(XrefEntry { offset, generation, free })
}

/// Trailer dictionaries, each with the name of the entry that led to it ("Main" for the first).
pub(super) type Trailers = Vec<(DictRef, &'static str)>;

impl Pdf {
    /// Read the cross-reference tables of all versions of the file, starting with the newest
    /// one at the given offset. This part of ReadPDF also returns the Encrypt entry and
    /// the document ID.
    pub(super) fn read_xrefs(
        &mut self,
        et: &mut ExifTool,
        start: PStr,
    ) -> Result<(Trailers, Obj, Option<PStr>), Failure> {
        // offsets as text and as numbers
        let mut offsets = VecDeque::from([(start.clone(), Sv::Str(start).to_int(), "Main")]);
        let mut loaded: FxHashSet<PStr> = FxHashSet::default();
        let mut trailers = Trailers::new();
        let (mut encrypt, mut id) = (Obj::Undef, None);
        // (free objects are saved for the last xref table only)
        let mut save_free = true;
        let (mut xref_size, mut dict_size) = (0, Sv::from(0));
        while let Some((offset, pos, kind)) = offsets.pop_front() {
            if loaded.contains(&offset) {
                continue; // avoid infinite recursion
            }
            // problems with other tables than the newest one are not fatal
            let main = loaded.is_empty();
            let problem = |et: &mut ExifTool, failure: Failure, msg: &str| {
                if main {
                    return Err(failure);
                }
                et.warn(msg);
                Ok(())
            };
            if !self.raf.seek(pos.saturating_add(self.base), 0) {
                problem(et, Failure::XrefOffset, "Bad offset for secondary xref table")?;
                continue;
            }
            // Note: care must be taken because ReadLine may read more than we want if
            // the newline sequence for this table is different than the rest of the file
            let Some(mut line) = std::iter::from_fn(|| self.read_line()).find(|l| !is_blank(l)) else {
                problem(et, Failure::XrefRead, "Bad offset for secondary xref table")?;
                continue;
            };
            let mut is_stream = false;
            if let Some(end) = rx!(r"^\s*xref\s+").captures(&line).map(|m| m.end()) {
                line = self.read_table(line.slice(end..), save_free, &mut xref_size)?;
                save_free = false; // only do this for the last xref table
            } else if let Some(end) = rx!(r"^\s*(\d+)\s+(\d+)\s+obj").captures(&line).map(|m| m.end()) {
                // this is a PDF-1.5 cross-reference stream dictionary
                line = line.slice(end..);
                is_stream = true;
            } else {
                problem(et, Failure::XrefTable, "Invalid secondary xref table")?;
                continue;
            }
            let Obj::Dict(dict) = self.extract_object(et, &mut line) else {
                problem(et, Failure::MainDict, "Error loading secondary dictionary")?;
                continue;
            };
            // keep track of total trailer dictionary Size
            let size = dict.get("Size").to_sv();
            if size.truthy() && size.to_num() > dict_size.to_num() {
                dict_size = size;
            }
            if is_stream && !self.add_xref_stream(et, &dict) {
                problem(et, Failure::XrefStream, "Invalid xref stream in secondary dictionary")?;
            }
            loaded.insert(offset);
            // load XRef stream in hybrid file if it exists
            if let Some(pos) = dict.get("XRefStm").if_true() {
                offsets.push_back((pos.text(), pos.int(), "XRefStm"));
            }
            if let Some(e) = dict.get("Encrypt").if_true() {
                encrypt = if e.is("null") { Obj::Undef } else { e }; // (have seen "null")
            }
            if let Some(items) = dict.get("ID").items() {
                id = Some(self.read_value(items.first().unwrap_or(&Obj::Undef)).text());
            }
            // load previous xref table if it exists
            if let Some(pos) = dict.get("Prev").if_true() {
                offsets.push_back((pos.text(), pos.int(), "Prev"));
            }
            trailers.push((dict, kind));
        }
        if xref_size as f64 > dict_size.to_num() {
            let msg = format!("Objects in xref table ({xref_size}) exceed trailer dictionary Size (");
            let msg = [msg.as_bytes(), &dict_size.to_pstr(), b")"].concat();
            if self.capture.is_some() { et.error(msg) } else { et.warn(msg) };
        }
        Ok((trailers, encrypt, id))
    }

    /// Read a table up to its "trailer" keyword, starting with the rest of the first line.
    /// Returns the rest of the last one. `last` is set to the highest object number.
    fn read_table(&mut self, first: PStr, save_free: bool, last: &mut i64) -> Result<PStr, Failure> {
        let mut line = first;
        loop {
            // read another line if necessary (skipping blank lines)
            while is_blank(&line) {
                line = self.read_line().ok_or(Failure::XrefRead)?;
            }
            if let Some(m) = rx!(r"^\s*trailer[\s<[(]").captures(&line) {
                return Ok(line.slice(m.end() - 1..));
            }
            let m = rx!(r"^\s*(\d+)\s+(\d+)\s+").captures(&line).ok_or(Failure::XrefTable)?;
            let (start, count) = (m.int(1), m.int(2));
            if !self.raf.seek(m.end() as i64 - line.len() as i64, 1) {
                return Err(Failure::XrefTable);
            }
            for i in 0..count {
                let entry = self.raf.read_exact(20).ok_or(Failure::XrefRead)?;
                let entry = parse_entry(&entry).ok_or(Failure::XrefTable)?;
                let num = start.saturating_add(i);
                *last = num.max(*last);
                // save offset for newest copy of all objects
                // (or next object number for free objects), unless an entry
                // was generated from a stream or found in a newer table
                if self.xref.offset(num).is_some() {
                    continue;
                }
                self.xref.offsets.insert(num, entry.offset);
                if !entry.free {
                    // also save offset keyed by object reference string
                    let reference = format!("{num} {} R", entry.generation);
                    self.xref.refs.insert(reference.into(), Some(Location::File(entry.offset)));
                } else if let Some(c) = self.capture.as_mut().filter(|_| save_free) {
                    // save free objects in last xref table for rewriting
                    c.free.insert(num, entry);
                }
            }
            // (I have a sample from Adobe which has an empty xref table)
            line = PStr::EMPTY;
        }
    }

    /// Decode and save an XRef stream from a PDF-1.5 file (but parse it later as required
    /// to save time). False if it isn't valid.
    ///
    /// Note: this technique can potentially result in an old object being used if the file
    /// was incrementally updated and an older object from an xref table was replaced by a
    /// newer object in an xref stream. But doing so isn't a good idea (if allowed at all)
    /// because a PDF 1.4 consumer would also make this same mistake.
    fn add_xref_stream(&mut self, et: &mut ExifTool, dict: &DictRef) -> bool {
        let widths = dict.get("W").items().unwrap_or_default();
        let size = dict.get("Size");
        if !(dict.get("Type").is("/XRef") && widths.len() > 2 && size.truthy() && self.decode_stream(et, dict)) {
            return false;
        }
        // create Index entry if it doesn't exist
        if !dict.flag("Index") {
            dict.set("Index", Obj::array(vec![Obj::plain("0"), size]));
        }
        dict.borrow_mut().entry_size = widths.iter().fold(0, |sum, w| w.int().saturating_add(sum));
        // save this stream dictionary to use later if required
        self.xref.streams.push(dict.clone());
        true
    }
}

fn is_blank(line: &[u8]) -> bool {
    line.iter().all(|b| is_space(*b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries() {
        let e = |s: &str| parse_entry(&s.into()).map(|e| (e.offset, e.generation, e.free));
        assert_eq!(e("0000000017 00000 n \n"), Some((17, 0, false)));
        assert_eq!(e("0000000005 65535 f\r\n"), Some((5, 65535, true)));
        assert_eq!(e("0000000017 00000 x \n"), None);
        assert_eq!(e("0000000017 n        "), None);
        assert_eq!(e("17 0 n 0000000000 00"), None);
    }

    #[test]
    fn streams() {
        let dict = DictRef::new();
        let ints = |v: &[i64]| Obj::array(v.iter().map(|n| Obj::plain(n.to_string())).collect());
        dict.set("Size", Obj::plain("20"));
        dict.set("Index", ints(&[0, 2, 10, 3]));
        dict.set("W", ints(&[1, 2, 1]));
        dict.borrow_mut().entry_size = 4;
        dict.set_stream(b"\x00\x00\x05\xff\x01\x01\x02\x03\x02\x00\x07\x09\x03\x00\x01\x00\x01\x00".as_slice());
        let mut xref = Xref { streams: vec![dict], ..Xref::default() };
        assert_eq!(xref.locate_any(&"0 255 R".into()), Some(Location::File(0)));
        assert_eq!(xref.offset(0), Some(5));
        assert_eq!(xref.locate_any(&"1 3 R".into()), Some(Location::File(0x102)));
        assert_eq!(xref.locate_any(&"1 4 R".into()), Some(Location::File(0)));
        assert_eq!(xref.locate_any(&"10 0 R".into()), Some(Location::Stream(9, "7 0 R".into())));
        assert_eq!(xref.locate(&"10 0 R".into()), None);
        assert_eq!(xref.locate_any(&"11 0 R".into()), None);
        assert_eq!(xref.offset(11), Some(1));
        assert_eq!(xref.locate_any(&"12 0 R".into()), None); // (outside the data)
        assert_eq!(xref.offset(5), None);
        assert_eq!(xref.offset(20), None);
        assert_eq!(xref.locate_any(&"x".into()), None);
        // (without a number for the last width, there is no generation number)
        let dict = DictRef::new();
        dict.set("Size", Obj::plain("2"));
        dict.set("Index", ints(&[0, 2]));
        dict.set("W", Obj::array(vec![Obj::plain("1"), Obj::plain("1"), Obj::plain("x")]));
        dict.borrow_mut().entry_size = 2;
        dict.set_stream(b"\x00\x00\x01\x05".as_slice());
        let mut xref = Xref { streams: vec![dict], ..Xref::default() };
        assert_eq!(xref.locate_any(&"1 0 R".into()), Some(Location::File(0)));
        assert_eq!(xref.offset(1), Some(5));
    }
}
