// SPDX-License-Identifier: GPL-3.0-or-later
//! Verbose output, hex dumps, and the calls that build the HTML dump.

use super::binary::{byte_order, init_order, Order};
use super::dirinfo::{DirInfo, Parms};
use super::out::OutFile;
use super::tag::{TagId, TagRef};
use super::ExifTool;
use crate::perl::pstr::clip;
use crate::perl::symtab::warnings_enabled;
use crate::perl::{self, num, PStr, Sv};

/// Options of [`hex_dump`].
#[derive(Clone, Default)]
pub struct DumpOpts {
    /// Start of the data to dump.
    pub start: i64,
    /// Number of bytes (all by default).
    pub len: Option<i64>,
    /// Address shown for the first byte (`start + data_pos + base` by default).
    pub addr: Option<i64>,
    /// Fraction to add to `addr`, for an address that was calculated with floating point numbers.
    pub fraction: f64,
    pub data_pos: i64,
    pub base: i64,
    /// Bytes per line (16 by default).
    pub width: usize,
    pub prefix: String,
    /// Limit for the number of bytes to print (0 for no limit).
    pub max_len: i64,
}

/// `HexDump($dataPt, $len, %opts)`
///
/// @perl Image::ExifTool::HexDump
pub fn hex_dump(data: &[u8], opts: &DumpOpts, out: &OutFile) {
    let start = opts.start;
    let width = if opts.width == 0 { 16 } else { opts.width };
    let prefix = &opts.prefix;
    let avail = (data.len() as i64).saturating_sub(start);
    let addr = opts.addr.unwrap_or(start + opts.data_pos + opts.base);
    let mut len = opts.len.unwrap_or(avail);
    let mut more = 0;
    if opts.max_len > 0 && len > opts.max_len {
        // print one line less to allow for the last line below
        let max = (opts.max_len - 1) / width as i64 * width as i64;
        more = len - max;
        len = max;
    }
    let mut s = String::new();
    if len > avail {
        s += &format!("{prefix}    Warning: Attempted dump outside data\n");
        s += &format!("{prefix}    ({len} bytes specified, but only {avail} available)\n");
        len = avail;
    }
    let mut offset = 0;
    while offset < len {
        let d = data_line(data, start + offset, len.saturating_sub(offset).min(width as i64));
        let a = if opts.fraction == 0.0 {
            addr + offset
        } else {
            (addr as f64 + opts.fraction + offset as f64) as i64
        };
        let hex: Vec<String> = d.iter().map(|b| format!("{b:02x}")).collect();
        let text: String = d.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' }).collect();
        // (negative addresses are shown as 64-bit numbers)
        let a = format!("{:04x}", a);
        s += &format!("{prefix}{a:>8}: {:w$}[{text}]\n", hex.join(" "), w = width * 3);
        offset += width as i64;
    }
    if more != 0 {
        s += &format!("{prefix}    [snip {more} bytes]\n");
    }
    out.write(s);
}

/// The bytes of one line of a dump. (A negative position counts from the end of the data.)
fn data_line(data: &[u8], start: i64, len: i64) -> &[u8] {
    if let Some((start, end)) = clip(data.len(), start, Some(len)) {
        return &data[start..end];
    }
    if warnings_enabled() {
        perl::warn("substr outside of string\n");
        for op in ["unpack", "transliteration (tr///)", "concatenation (.) or string"] {
            num::warn_undef_var("$dat", op);
        }
    }
    &[]
}

impl ExifTool {
    /// `$self->VPrint($level, $text)`: print a message if the verbose level is higher
    /// than `level`. A newline is added if it doesn't end with one.
    ///
    /// @perl Image::ExifTool::VPrint
    pub fn vprint(&self, level: i64, text: impl AsRef<[u8]>) {
        if self.verbose() > level {
            let t = text.as_ref();
            self.options.text_out.write(t);
            if t.last() != Some(&b'\n') {
                self.options.text_out.write(b"\n");
            }
        }
    }

    /// `$self->VerboseDir($name, $entries, $size)`: announce a directory.
    pub fn verbose_dir(&self, name: impl AsRef<[u8]>, entries: Option<i64>, size: Option<i64>) {
        self.print_dir(name.as_ref(), &entries.into(), &size.into(), false);
    }

    /// Same as [`ExifTool::verbose_dir`] for numbers that may be fractional or too large for
    /// an integer.
    pub fn verbose_dir_num(&self, name: impl AsRef<[u8]>, entries: impl Into<Sv>, size: &Sv) {
        self.print_dir(name.as_ref(), &entries.into(), size, false);
    }

    /// `$self->VerboseDir($name, $entries, $size, GetByteOrder())`: also shows the byte
    /// order.
    pub fn verbose_dir_order(&self, name: impl AsRef<[u8]>, entries: Option<i64>, size: Option<i64>) {
        self.print_dir(name.as_ref(), &entries.into(), &size.into(), true);
    }

    /// `$self->VerboseDir($dirInfo, $entries)`
    pub fn verbose_dir_info(&self, dir: &DirInfo, entries: Option<i64>, size: Option<i64>) {
        let name = dir.get("Name").defined().filter(Sv::truthy).map_or_else(|| dir.name(), |n| n.to_pstr());
        self.print_dir(&name, &entries.into(), &size.filter(|s| *s != 0).or(dir.dir_len).into(), false);
    }

    /// @perl Image::ExifTool::VerboseDir
    fn print_dir(&self, name: &[u8], entries: &Sv, size: &Sv, order: bool) {
        if !self.options.verbose.truthy() {
            return;
        }
        let indent = &self.indent[..self.indent.len().saturating_sub(2)];
        let mut s = String::new();
        if entries.truthy() || (entries.is_defined() && !size.truthy()) {
            s = format!(" with {} entries", entries.to_text());
        }
        if size.truthy() {
            s += &format!(", {} bytes", size.to_text());
        }
        if order && self.verbose() > 2 {
            s += if byte_order() == Order::Little { ", Little-endian" } else { ", Big-endian" };
        }
        let out = &self.options.text_out;
        out.write([indent.as_bytes(), b"+ [", name, b" directory", s.as_bytes(), b"]\n"].concat());
    }

    /// `$self->VerboseDump($dataPt, %opts)`: hex dump if the verbose level is 3 or more.
    ///
    /// @perl Image::ExifTool::VerboseDump
    pub fn verbose_dump(&self, data: &[u8], opts: DumpOpts) {
        let v = self.verbose();
        if v > 2 {
            let mut o = opts;
            if o.prefix.is_empty() {
                o.prefix = self.indent.clone();
            }
            if o.max_len == 0 {
                o.max_len = match v {
                    3 => 96,
                    4 => 2048,
                    _ => 0,
                };
            }
            hex_dump(data, &o, &self.options.text_out);
        }
    }

    /// `$self->VerboseInfo($tagID, $tagInfo, %parms)`: print information about a tag.
    ///
    /// @perl Image::ExifTool::VerboseInfo
    pub fn verbose_info(&mut self, id: Option<&TagId>, info: Option<&TagRef>, parms: &Parms) {
        init_order();
        let verbose = self.verbose();
        let out = self.options.text_out.clone();
        // generate hex number if tagID is numerical
        // (Note: ExifTool looks for ID_FMT in the wrong place, so it is always hex)
        let mut hex = id.filter(|i| i.is_digits()).map(TagId::to_hex);
        let id = id.map_or_else(|| PStr::from("Unknown"), TagId::to_pstr);
        // get tag name
        let tag: PStr = if let Some(n) = info.map(|t| t.name()).filter(PStr::truthy) {
            n
        } else if let Some(n) = parms.name.clone().filter(PStr::truthy) {
            // (used for PNG Plus FPX tags)
            hex = None;
            n
        } else {
            let prefix = parms.table.map(|t| t.tag_prefix()).filter(PStr::truthy);
            if prefix.is_some() || hex.is_some() {
                let p = prefix.unwrap_or_else(|| "Unknown".into());
                let n = hex.as_ref().map_or_else(|| id.clone(), PStr::from);
                [&p[..], b"_", &n].concat().into()
            } else {
                id.clone()
            }
        };
        let data = parms.data_pt.as_ref();
        let size = parms.size.or(data.map(|d| d.len() as i64));
        let mut indent = self.indent.clone();

        // Level 1: print tag/value information
        let mut line = indent.clone().into_bytes();
        if let Some(i) = parms.index_range.clone().or(parms.index.map(|i| i.to_string().into())) {
            line.extend_from_slice(&i);
            line.extend_from_slice(b") ");
            if i.len() < 2 {
                line.push(b' ');
            }
            indent += "    "; // indent everything else to align with tag name
        }
        line.extend_from_slice(&tag);
        if info.is_some_and(|t| t.is_sub_dir()) {
            line.extend_from_slice(b" (SubDirectory) -->");
        } else {
            let max = 90 - line.len() as i64;
            let val = match &parms.value {
                Some(v) if v.is_defined() => Some(match v {
                    Sv::Array(a) => {
                        let items: Vec<PStr> = a.borrow().iter().map(Sv::to_pstr).collect();
                        Sv::from([b"[", &items.join(&b","[..])[..], b"]"].concat())
                    }
                    other => other.clone(),
                }),
                _ => data.map(|d| Sv::Str(d.substr(parms.start.unwrap_or(0), size.unwrap_or(0)))),
            };
            if let Some(v) = val {
                line.extend_from_slice(b" = ");
                line.extend_from_slice(&self.printable(&v, Some(max)));
            }
        }
        line.push(b'\n');
        out.write(line);

        // Level 2: print detailed information about the tag
        let extra = parms.extra.as_ref();
        let format = parms.format.as_ref().filter(|f| f.truthy());
        let has_extra = extra.is_some_and(|e| e.truthy());
        if verbose > 1 && (has_extra || format.is_some() || data.is_some() || size.is_some() || id.contains(&b'/')) {
            let mut line = format!("{indent}- Tag ").into_bytes();
            match &hex {
                Some(h) => line.extend_from_slice(h.as_bytes()),
                None => {
                    line.push(b'\'');
                    for &b in id.iter() {
                        if (0x20..0x7f).contains(&b) {
                            line.push(b);
                        } else {
                            line.extend_from_slice(format!("\\x{b:02x}").as_bytes());
                        }
                    }
                    line.push(b'\'');
                }
            }
            line.extend_from_slice(extra.map_or(&[], |e| e));
            if format.is_some() || size.is_some() {
                line.extend_from_slice(b" (");
                if let Some(n) = size {
                    line.extend_from_slice(format!("{n} bytes").as_bytes());
                    if format.is_some() {
                        line.extend_from_slice(b", ");
                    }
                }
                if let Some(f) = format {
                    line.extend_from_slice(f);
                    if let Some(n) = parms.count.filter(|n| *n != 0) {
                        line.extend_from_slice(format!("[{n}]").as_bytes());
                    }
                }
                line.push(b')');
            }
            if verbose > 2 && data.is_some() {
                line.push(b':');
            }
            line.push(b'\n');
            out.write(line);
        }

        // Level 3: do hex dump of value
        if let (true, Some(d), false) = (verbose > 2, data, info.is_some_and(|t| t.flag("ReadFromRAF"))) {
            let o = DumpOpts {
                start: parms.start.unwrap_or(0),
                len: size,
                addr: parms.addr,
                data_pos: parms.data_pos.unwrap_or(0),
                base: parms.base.unwrap_or(0),
                prefix: indent,
                // limit dump length if Verbose < 5
                max_len: match verbose {
                    3 => 96,
                    4 => 2048,
                    _ => parms.max_len.unwrap_or(0),
                },
                ..DumpOpts::default()
            };
            hex_dump(d, &o, &out);
        }
    }

    /// `$self->VerboseValue($str, $value, $extra)`: print a value being written.
    ///
    /// @perl Image::ExifTool::VerboseValue
    pub fn verbose_value(&mut self, label: impl AsRef<[u8]>, val: &Sv, extra: &str) {
        let label = label.as_ref();
        if self.verbose() <= 1 {
            return; // only if the verbose level is 2 or more
        }
        let width = 81 - label.len() as i64 - extra.len() as i64;
        let v = self.printable(val, Some(width));
        let out = &self.options.text_out;
        out.write([b"    ", label, b" = '", &v, b"'", extra.as_bytes(), b"\n"].concat());
    }

    /// Is an HTML dump being made?
    pub fn is_dump(&self) -> bool {
        self.html_dump.is_some()
    }

    /// `$self->HDump($pos, $len, $comment, $tip, $flags, $ifd)`: save information for
    /// the HTML dump.
    ///
    /// @perl Image::ExifTool::HDump
    pub fn hdump(&mut self, pos: i64, len: i64, comment: &str, tip: Option<&str>, flags: i64, ifd: Option<&str>) {
        self.hdump_bytes(pos, len, comment.as_bytes(), tip.map(str::as_bytes), flags, ifd);
    }

    /// Like [`hdump`](Self::hdump), for a comment and a tip that may contain any bytes.
    pub fn hdump_bytes(
        &mut self,
        pos: i64,
        len: i64,
        comment: &[u8],
        tip: Option<&[u8]>,
        flags: i64,
        ifd: Option<&str>,
    ) {
        if self.html_dump.is_none() {
            return;
        }
        let mut pos = pos + self.base;
        let mut len = len;
        let mut tip = tip;
        // skip structural data blocks which have been removed from the middle of this dump
        // (SkipData list contains ordered [start,end+1] offsets to skip)
        let skip = self.get("SkipData");
        let Some(dump) = &mut self.html_dump else { return };
        if let Some(l) = skip.as_list() {
            let end = pos + len;
            for s in l.iter() {
                let (a, b) = (s.at(0).to_int(), s.at(1).to_int());
                if end <= a {
                    break;
                }
                if pos >= b {
                    pos += b - a;
                    continue;
                }
                if pos != a {
                    dump.add_bytes(pos, a - pos, comment, tip, flags, ifd);
                    len -= a - pos;
                    tip = Some(b"SAME");
                }
                pos = b;
            }
        }
        dump.add_bytes(pos, len, comment, tip, flags, ifd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dump_format() {
        let out = OutFile::mem();
        let d: Vec<u8> = (0x20..0x20 + 40).collect();
        hex_dump(&d, &DumpOpts { addr: Some(0x100), prefix: "| ".into(), max_len: 33, ..DumpOpts::default() }, &out);
        assert_eq!(
            out.data().to_text(),
            "|     0100: 20 21 22 23 24 25 26 27 28 29 2a 2b 2c 2d 2e 2f [ !\"#$%&'()*+,-./]\n\
             |     0110: 30 31 32 33 34 35 36 37 38 39 3a 3b 3c 3d 3e 3f [0123456789:;<=>?]\n\
             |     [snip 8 bytes]\n"
        );
    }

    #[test]
    fn dump_from_negative_position() {
        let out = OutFile::mem();
        let d: Vec<u8> = (0x20..0x7f).collect();
        hex_dump(&d, &DumpOpts { start: -20, len: Some(20), data_pos: 20, ..DumpOpts::default() }, &out);
        hex_dump(&d, &DumpOpts { start: -5, len: Some(20), data_pos: 5, ..DumpOpts::default() }, &out);
        assert_eq!(
            out.data().to_text(),
            "    0000: 6b 6c 6d 6e 6f 70 71 72 73 74 75 76 77 78 79 7a [klmnopqrstuvwxyz]\n\
             \x20   0010: 7b 7c 7d 7e                                     [{|}~]\n\
             \x20   0000: 7a 7b 7c 7d 7e                                  [z{|}~]\n\
             \x20   0010: 2b 2c 2d 2e                                     [+,-.]\n"
        );
    }
}
