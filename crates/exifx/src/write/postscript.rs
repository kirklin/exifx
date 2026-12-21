// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WritePostScript.pl`: write PostScript, EPS and Illustrator files.
//!
//! Structure of a DSC PS/EPS document:
//!
//! ```text
//! %!PS-Adobe-3.0     [plus " EPSF-3.0" for EPS]
//!   <comments>
//! %%EndComments      [optional]
//! %%BeginXxxx
//!   <stuff to ignore>
//! %%EndXxxx
//! %%BeginProlog
//!   <prolog stuff>
//! %%EndProlog
//! %%BeginSetup
//!   <setup stuff>
//! %%EndSetup
//! %ImageData x x x x  [written by Photoshop]
//! %BeginPhotoshop: xxxx
//!   <ascii-hex IRB information>
//! %EndPhotosop
//! %%BeginICCProfile: (name) <num> <type>
//!   <ICC Profile info>
//! %%EndICCProfile
//! %begin_xml_code
//!   <postscript code to define and read the XMP stream object>
//! %begin_xml_packet: xxxx
//!   <XMP data>
//! %end_xml_packet
//!   <postscript code to add XMP stream to dictionary>
//! %end_xml_code
//! %%Page: x x         [PS only (optional?)]
//!   <graphics commands>
//! %%PageTrailer
//! %%Trailer
//!   <a bit more code to bracket EPS content for distiller>
//! %%EOF
//! ```

use super::writer::TagsById;
use crate::engine::binary::{get32u, put16, put32, set32, set_byte_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::tag::TagId;
use crate::engine::ExifTool;
use crate::formats::postscript::{decode_comment, decode_hex, get_input_record_separator, Block, Lines};
use crate::perl::pstr::substr_from;
use crate::perl::sv::Hv;
use crate::perl::regex::Variable;
use crate::perl::{PStr, Regex, Sv};
use crate::engine::config::version;
use crate::rx;

crate::subs! { "Image::ExifTool::PostScript" =>
    Process WritePS = write_ps;
}

/// Where information is stored in PS images (`%psMap`).
const DIRS: [(&str, &str); 14] = [
    ("XMP", "PostScript"),
    ("Photoshop", "PostScript"),
    ("IPTC", "Photoshop"),
    ("EXIFInfo", "Photoshop"),
    ("EXIF", "EXIFInfo"),
    ("IFD0", "EXIFInfo"),
    ("IFD1", "IFD0"),
    ("ICC_Profile", "PostScript"),
    ("ExifIFD", "IFD0"),
    ("GPS", "IFD0"),
    ("SubIFD", "IFD0"),
    ("GlobParamIFD", "IFD0"),
    ("PrintIM", "IFD0"),
    ("InteropIFD", "ExifIFD"),
];

/// Directories in the order in which they are created: Photoshop first, then XMP if necessary.
const BLOCKS: [Block; 3] = [Block::Photoshop, Block::IccProfile, Block::Xmp];

/// Code in front of the XMP, for programs that convert the file to PDF.
const XMP_START: &str = r"/pdfmark where {pop true} {false} ifelse
/currentdistillerparams where {pop currentdistillerparams
/CoreDistVersion get 5000 ge } {false} ifelse
and not {userdict /pdfmark /cleartomark load put} if
[/NamespacePush pdfmark
[/_objdef {exiftool_metadata_stream} /type /stream /OBJ pdfmark
[{exiftool_metadata_stream} 2 dict begin /Type /Metadata def
  /Subtype /XML def currentdict end /PUT pdfmark
/MetadataString $len string def % exact length of metadata
/TempString 100 string def
/ConsumeMetadata {
currentfile TempString readline pop pop
currentfile MetadataString readstring pop pop
} bind def
ConsumeMetadata
%begin_xml_packet: $len
";

/// Write PS file. Returns 1 on success, 0 if this wasn't a valid PS file, or -1 if a write
/// error occurred.
///
/// @perl Image::ExifTool::PostScript::WritePS
fn write_ps(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let (Some(raf), Some(out)) = (dir.raf.clone(), dir.out_file.clone()) else { return 0 };
    let mut start = raf.read(4);
    let mut dos = None;
    match &start[..] {
        b"%!PS" => {}
        b"%!Ad" => {
            // I've seen PS files start with "%!Adobe-PS"...
            let rest = raf.read(6);
            if rest != "obe-PS" {
                return 0;
            }
            start = [start, rest].concat().into();
        }
        b"\xc5\xd0\xd3\xc6" => {
            // process DOS binary PS files
            // - save DOS header then seek ahead and check PS header
            let Some(rest) = raf.read_exact(26) else { return 0 };
            let mut header = [start, rest].concat();
            match write_dos_header(et, &raf, &out, &mut header) {
                Ok(d) => dos = Some(d),
                Err(msg) => {
                    et.error(msg);
                    return 1;
                }
            }
            start = "%!PS".into();
        }
        _ => return 0,
    }
    // rewrite PostScript data
    let newline = get_input_record_separator(&raf);
    let Some((newline, line)) = newline.and_then(|n| Some((n, raf.read_line_sep(n)?))) else {
        et.error("Invalid PostScript data");
        return 1;
    };
    let line = [start, line].concat();
    let version = rx!(r"^%!PS-Adobe-3\.(\d+)\b").captures(&line);
    if version.is_none_or(|m| m.int(1) >= 2)
        && et.error_minor("Document does not conform to DSC spec. Metadata may be unreadable by other apps", true)
    {
        return 1;
    }

    // get hash of new information keyed by tagID and directories to add/edit
    let tags = et.get_new_tag_info_hash(&[table("PostScript::Main")]);
    // figure out which directories we need to write (PostScript takes priority)
    // (MakerNotes are in the ExifIFD as well)
    let dirs = DIRS.iter().chain(&[("MakerNotes", "ExifIFD")]);
    let dirs = Hv::from_iter(dirs.map(|(name, parent)| (PStr::from(*name), Sv::from(*parent))));
    et.init_write_dirs_map(&dirs, Some("PostScript"), None);
    // set XMP hint flag (1 for adding, 0 for deleting, undef for no change)
    let hint = if et.w.deletes("XMP") { Some(false) } else { et.w.adds_dir("XMP").then_some(true) };

    let mut writer = Writer {
        failed: !out.write(&line) || dos.as_ref().is_some_and(|d| d.failed),
        lines: Lines::new(&raf, newline, dos.as_ref().map(|d| d.end)),
        tags,
        add_hint: hint == Some(true),
        hint,
        is_eps: rx!("EPSF").is_match(&line),
        wrote_begin: false,
        trailer: None,
        done: Vec::new(),
        mode: None,
        end_token: None,
        buff: Vec::new(),
        out,
    };
    if let Err(token) = writer.rewrite(et) {
        et.error([b"Invalid token ", &token[..]].concat());
        return 1;
    }
    if let Some(dos) = &dos {
        writer.write_dos_length(et, dos.start);
    }
    // issue warning if we couldn't write any information
    if !writer.failed {
        writer.check_all_written(et);
    }
    if let Some(token) = &writer.end_token {
        et.error([b"File missing ", &token[..]].concat());
    }
    if writer.failed { -1 } else { 1 }
}

/// Position of the PostScript data in a file with a DOS header.
struct Dos {
    /// `$psNewStart`: start of the data in the new file.
    start: i64,
    /// End of the data in the original file.
    end: i64,
    failed: bool,
}

/// Write the DOS header, and the preview image after it. The file is then at the first byte
/// after "%!PS". Returns an error message if something is wrong with the file.
fn write_dos_header(
    et: &mut ExifTool,
    raf: &Raf,
    out: &OutFile,
    header: &mut [u8],
) -> Result<Dos, &'static str> {
    set_byte_order("II");
    let start = get32u(header, 4);
    if !raf.seek(start, 0) || raf.read(4) != "%!PS" {
        return Err("Invalid PS header");
    }
    let end = start + get32u(header, 8);
    let len = header.len() as i64;
    let (metafile, tiff) = (get32u(header, 12), get32u(header, 20));
    let read = |pos, size| if raf.seek(pos, 0) { raf.read_exact(size) } else { None };
    put16(0xffff, header, 28); // ignore checksum
    let preview = if tiff != 0 {
        let mut dir = DirInfo { parent: Some("PS".into()), base: Some(tiff), ..DirInfo::from_raf(raf) }
            .with("NoTiffEnd", 1); // no end-of-TIFF check
        let new_out = OutFile::mem();
        dir.out_file = Some(new_out.clone());
        let new = (et.process_tiff(&mut dir, None) > 0).then(|| new_out.take()).filter(PStr::truthy);
        set_byte_order("II"); // (WriteTIFF may change this)
        let data = match new {
            Some(new) => PStr::from(substr_from(&new, tiff)), // remove header written by WriteTIFF()
            None => {
                // error rewriting TIFF, so just copy over original data
                let data = read(tiff, get32u(header, 24)).ok_or("Error reading embedded TIFF")?;
                et.warn("Bad embedded TIFF");
                data
            }
        };
        put32(0, header, 12); // zero metafile pointer
        put32(0, header, 16); // zero metafile length
        put32(len, header, 20); // set TIFF pointer
        put32(data.len() as i64, header, 24); // set TIFF length
        data
    } else if metafile != 0 {
        // copy over metafile section
        let data = read(metafile, get32u(header, 16)).ok_or("Error reading metafile section")?;
        put32(len, header, 12); // set metafile pointer
        data
    } else {
        PStr::EMPTY
    };
    let new_start = len + preview.len() as i64;
    put32(new_start, header, 4); // set pointer to start of PS
    let failed = !out.write(&header[..]) || !out.write(&preview);
    raf.seek(start + 4, 0); // seek back to where we were
    Ok(Dos { start: new_start, end, failed })
}

/// State of [`write_ps`] while a file is rewritten.
struct Writer {
    out: OutFile,
    lines: Lines,
    /// New values for the tags in comments. They are removed when they were written.
    tags: TagsById,
    /// Add a comment which says that there is XMP (`XMP_HINT` in the list of new tags).
    add_hint: bool,
    /// How to change this comment: true for adding XMP, false for deleting it.
    hint: Option<bool>,
    is_eps: bool,
    /// The comments around the current block have been written already.
    wrote_begin: bool,
    /// Code to write at the end of the file.
    trailer: Option<Vec<u8>>,
    /// Directories which have been written.
    done: Vec<Block>,
    /// Kind of data in the current block, if it is going to be changed.
    mode: Option<Block>,
    /// Comment at the end of the current block.
    end_token: Option<PStr>,
    /// Data of the current block.
    buff: Vec<u8>,
    /// There was a write error.
    failed: bool,
}

/// What to do with a line.
enum Action {
    Write(PStr),
    Drop,
    /// The rest of the file has been written.
    Finish,
}

impl Writer {
    fn write(&mut self, data: &[u8]) {
        self.failed |= !self.out.write(data);
    }

    /// Text with the line breaks of this file.
    fn with_newlines(&self, text: &str) -> Vec<u8> {
        text.split('\n').collect::<Vec<_>>().join(&self.lines.newline.to_string()).into_bytes()
    }

    fn write_text(&mut self, text: &str) {
        self.write(&self.with_newlines(text));
    }

    fn is_done(&self, block: Block) -> bool {
        self.done.contains(&block)
    }

    fn has_new_tags(&self) -> bool {
        self.add_hint || !self.tags.is_empty()
    }

    /// Rewrite the file after the first line. Returns the token which ends a block if it
    /// isn't a valid regular expression (ExifTool stops with an error message of Perl).
    fn rewrite(&mut self, et: &mut ExifTool) -> Result<(), PStr> {
        while let Some(line) = self.lines.next_line() {
            if let Some(token) = self.end_token.clone() {
                self.block_line(et, line, &token)?;
                continue;
            }
            if let Some(m) = rx!(r"^(%{1,2})(Begin)(?!Object:)(.*?)[:\x0d\x0a]"; "i").captures(&line) {
                self.begin_block(et, &line, &m[1], &m[2], &m[3]);
                continue;
            }
            match self.comment(et, line) {
                // write new information or copy existing line
                Action::Write(line) => self.write(&line),
                Action::Drop => {}
                Action::Finish => break,
            }
        }
        Ok(())
    }

    /// Process a line in a block of data.
    fn block_line(&mut self, et: &mut ExifTool, line: PStr, token: &PStr) -> Result<(), PStr> {
        // look for end token (which is used as a regular expression)
        thread_local!(static END: Variable = const { Variable::new() });
        let end = [b"^", &token[..], br"\s*$"].concat();
        let end = END.with(|v| v.compile(&end, "is")).map_err(|_| token.clone())?;
        if end.is_match(&line) {
            self.end_token = None;
            // found end: process this information
            let Some(mode) = self.mode else {
                self.write(&line);
                return Ok(());
            };
            if self.is_done(mode) {
                et.error_minor(format!("Multiple {} directories", mode.name()), true);
            }
            self.done.push(mode);
            let data = std::mem::take(&mut self.buff);
            self.write_directory(et, mode, Some(data.into()));
            // write end token if we wrote the begin token
            if self.wrote_begin {
                self.write(&line);
            }
            return Ok(());
        }
        // buffer data in current begin/end block
        match self.mode {
            Some(Block::Xmp) => self.buff.extend_from_slice(&line),
            // data is ASCII-hex encoded
            Some(_) => self.buff.extend_from_slice(&decode_hex(&line)),
            // pick up XMP in unrecognized blocks for editing in place
            None if et.w.edits_dir("XMP")
                && rx!(r"^<\?xpacket begin=.{7,13}W5M0MpCehiHzreSzNTczkc9d").is_match(&line) =>
            {
                self.buff = line.to_vec();
                self.mode = Some(Block::Xmp);
            }
            None => self.write(&line),
        }
        Ok(())
    }

    /// The beginning of a data block (can only write XMP and Photoshop). The parameters are
    /// the parts of its token.
    fn begin_block(&mut self, et: &mut ExifTool, line: &PStr, percent: &[u8], begin: &[u8], name: &[u8]) {
        // comments section is over... write any new tags now
        if self.has_new_tags() {
            self.write_new_tags(et);
        }
        self.hint = None;
        if et.verbose() > 1 {
            et.options.text_out.write([begin, name, b"\n"].concat());
        }
        let end: &[u8] = if begin == b"begin" { b"end" } else { b"End" };
        self.end_token = Some([percent, end, name].concat().into());
        let mode = match &name.to_ascii_lowercase()[..] {
            b"_xml_code" => Some(Block::Xmp),
            b"photoshop" => Some(Block::Photoshop),
            b"iccprofile" => Some(Block::IccProfile),
            _ => None,
        };
        self.mode = mode.filter(|m| et.w.edits_dir(m.name()));
        self.wrote_begin = self.mode.is_none(); // not editing this directory
        if self.wrote_begin {
            self.write(line);
        }
        self.buff.clear();
    }

    /// Process a line outside of any block.
    fn comment(&mut self, et: &mut ExifTool, line: PStr) -> Action {
        if let Some(m) = rx!(r"^%%(?!Page:|PlateFile:|BeginObject:)(\w+): ?(.*)"; "s").captures(&line) {
            return self.tag_comment(et, &m.pstr(1), &m.pstr(2), &line);
        }
        // (note: Adobe InDesign doesn't put colon after %ADO_ContainsXMP -- doh!)
        if let Some(hint) = self.hint {
            if let Some(m) = rx!(r"^%ADO_ContainsXMP:? ?(.+?)[\x0d\x0a]*$"; "s").captures(&line) {
                // delete XMP hint flags
                self.add_hint = false;
                self.hint = None;
                // change the XMP hint if necessary
                return Action::Write(match hint {
                    true if &m[1] != b"NoMain" => line,
                    true => self.with_newlines("%ADO_ContainsXMP: MainFirst\n").into(),
                    false => self.with_newlines("%ADO_ContainsXMP: NoMain\n").into(),
                });
            }
        }
        // look for end of comments section
        let is_comment = rx!(r"^%\S").is_match(&line);
        let ends_comments = rx!(r"^%(%EndComments|%Page:|%PlateFile:|%BeginObject:|.*BeginLayer)");
        if self.has_new_tags() && (!is_comment || ends_comments.is_match(&line)) {
            // write new tags at end of comments section
            self.write_new_tags(et);
            self.hint = None;
        }
        // look for start of drawing commands (AI uses "%AI5_BeginLayer",
        // and Helios uses "%%BeginObject:")
        if rx!(r"^%(%Page:|%PlateFile:|%BeginObject:|.*BeginLayer)").is_match(&line)
            || !rx!(r"^(%.*|\s*)$"; "s").is_match(&line)
        {
            // we have reached the first page or drawing command, so create necessary
            // directories and copy the rest of the file, then all done
            self.create_directories(et, line.starts_with(b"%%PlateFile:"));
            self.copy_rest(line);
            return Action::Finish;
        }
        Action::Write(line)
    }

    /// Rewrite information from PostScript tags in comments.
    fn tag_comment(&mut self, et: &mut ExifTool, tag: &PStr, val: &PStr, line: &PStr) -> Action {
        // handle Adobe Illustrator files specially
        // - EVENTUALLY IT WOULD BE BETTER TO FIND ANOTHER IDENTIFICATION METHOD
        //   (because Illustrator doesn't care if the Creator is changed)
        if tag == "Creator" && val.starts_with(b"Adobe Illustrator") {
            // disable writing XMP to PostScript-format Adobe Illustrator files
            // because it confuses Illustrator
            if et.w.edits_dir("XMP") {
                et.warn("Can't write XMP to PostScript-format Illustrator files");
                // pretend like we wrote it already so we won't try to add it later
                self.done.push(Block::Xmp);
            }
            // don't allow "Creator" to be changed in Illustrator files
            // (we need it to be able to recognize these files)
            // --> find a better way to do this!
            if self.tags.shift_remove(&TagId::from(tag)).is_some() {
                et.warn("Can't change Postscript:Creator of Illustrator files");
            }
        }
        if tag == "XMP_HINT" && self.add_hint {
            self.add_hint = false; // (this isn't a tag)
            return Action::Drop;
        }
        // write it then forget it
        let Some(info) = self.tags.shift_remove(&TagId::from(tag)) else { return Action::Write(line.clone()) };
        // decode comment string (reading continuation lines if necessary)
        let mut data = line.to_vec();
        let val = decode_comment(val, &mut self.lines, Some(&mut data));
        let joined = val.as_list().map(|items| Sv::join(et.options.list_sep.clone(), items.iter()));
        let val = joined.map_or(val, Sv::from);
        let Some(nv) = et.get_new_value_hash(&info, None) else { return Action::Write(data.into()) };
        if et.is_overwriting(&nv, Some(&val)) == 0 {
            return Action::Write(data.into());
        }
        let name = info.name();
        et.verbose_value(format!("- PostScript:{name}"), &val, "");
        let new = et.get_new_value(&nv);
        et.w.changed += 1;
        let Some(new) = new else { return Action::Drop }; // tag is being deleted
        et.verbose_value(format!("+ PostScript:{name}"), &new, "");
        Action::Write(encode_tag(tag, &new.to_pstr(), &self.lines.newline))
    }

    /// Write new tags information in comments section.
    ///
    /// @perl Image::ExifTool::PostScript::WriteNewTags
    fn write_new_tags(&mut self, et: &mut ExifTool) {
        let mut tags: Vec<_> =
            std::mem::take(&mut self.tags).into_iter().map(|(id, info)| (id.to_pstr(), info)).collect();
        tags.sort_by(|a, b| a.0.cmp(&b.0));
        for (tag, info) in tags {
            let Some(nv) = et.get_new_value_hash(&info, None).filter(|nv| nv.is_creating()) else { continue };
            let val = et.get_new_value(&nv).unwrap_or_default();
            et.verbose_value(format!("+ PostScript:{}", info.name()), &val, "");
            self.write(&encode_tag(&tag, &val.to_pstr(), &self.lines.newline));
            et.w.changed += 1;
        }
        // write XMP hint if necessary
        if std::mem::take(&mut self.add_hint) {
            self.write_text("%ADO_ContainsXMP: MainFirst\n");
        }
    }

    /// Create the directories which don't exist yet.
    fn create_directories(&mut self, et: &mut ExifTool, is_plate_file: bool) {
        for block in BLOCKS {
            if !et.w.edits_dir(block.name()) || self.is_done(block) {
                continue;
            }
            if is_plate_file {
                // PlateFile comments may contain offsets so we can't edit these files!
                et.warn("Can only edit PostScript information DCS Plate files");
                break;
            }
            if et.w.adds_dir(block.name()) || block == Block::Xmp {
                self.wrote_begin = false;
                self.write_directory(et, block, None);
                self.done.push(block);
            }
        }
    }

    /// Copy the rest of the file, which starts with the given line.
    fn copy_rest(&mut self, line: PStr) {
        let mut data = Some(line);
        if let Some(trailer) = self.trailer.take() {
            // write trailer before %%EOF
            while let Some(line) = data.take() {
                self.write(&line);
                data = self.next_line_before_eof();
                if data.as_ref().is_some_and(|d| rx!(r"^%%EOF\b").is_match(d)) {
                    break;
                }
            }
            self.write(&trailer);
        }
        // simply copy the rest of the file if any data is left
        let Some(data) = data else { return };
        self.write(&data);
        for line in std::mem::take(&mut self.lines.queue) {
            self.write(&line);
        }
        loop {
            let data = self.lines.raf.read(65536);
            if data.is_empty() {
                break;
            }
            let data = self.lines.check_end(data);
            self.write(&data);
        }
    }

    /// The next line while looking for the end of the file.
    fn next_line_before_eof(&mut self) -> Option<PStr> {
        if let Some(line) = self.lines.queue.pop_front() {
            return Some(line);
        }
        let data = self.lines.raf.read_line_sep(&self.lines.newline)?;
        let data = self.lines.check_end(data);
        // split data before "%%EOF"
        // (necessary if data contains other newline sequences)
        let Some(m) = rx!(r"[\x0d\x0a]%%EOF\b").captures(&data) else { return Some(data) };
        let pos = m.end() - 5;
        self.lines.queue.push_back(data.slice(pos..));
        Some(data.slice(..pos))
    }

    /// Set the length of the PS section in the DOS header (very dumb design).
    fn write_dos_length(&mut self, et: &mut ExifTool, start: i64) {
        if self.failed {
            return;
        }
        let end = self.out.tell();
        let len = set32(end - start);
        let written = match self.out.with_mem(|data| data.get_mut(8..12).map(|d| d.copy_from_slice(&len))) {
            Some(done) => done.is_some(),
            None => self.out.seek(8, 0) && self.out.write(len) && self.out.seek(end, 0),
        };
        if !written {
            et.error("Can't write DOS-style PS files in non-seekable stream");
            self.failed = true;
        }
    }

    fn check_all_written(&self, et: &mut ExifTool) {
        let mut missing = Vec::new();
        if !self.tags.is_empty() {
            missing.push("PostScript");
        }
        for block in BLOCKS {
            let name = block.name();
            if et.w.edits_dir(name) && !self.is_done(block) && !et.w.deletes(name) {
                missing.push(name);
            }
        }
        if !missing.is_empty() {
            et.warn(format!("Couldn't write {} information", missing.join("/")));
        }
    }

    /// Write a directory inside a PS document. It is created if there is no data, or if the
    /// data is empty.
    ///
    /// @perl Image::ExifTool::PostScript::WritePSDirectory
    fn write_directory(&mut self, et: &mut ExifTool, block: Block, data: Option<PStr>) {
        let name = block.name();
        let tags = table(&format!("{name}::Main"));
        // Note: `wrote_begin` may be set for XMP (it is always false for other dirs, but if
        // set, the begin/end markers were already written)
        if block == Block::Xmp {
            match data {
                Some(data) if !data.is_empty() => self.change_xmp(et, tags, data),
                data => self.create_xmp(et, tags, data),
            }
            return;
        }
        let new = et.write_directory(&mut directory(name, data.clone()), tags); // use modified directory
        let Some(data) = new.or(data).filter(|d| !d.is_empty()) else { return }; // nothing to create
        // write Photoshop or ICC_Profile directory
        if block == Block::Photoshop {
            self.write_text(&format!("%BeginPhotoshop: {}\n", data.len()));
        } else {
            self.write_text("%%BeginICCProfile: (Photoshop Profile) -1 Hex\n");
        }
        // write as an ASCII-hex comment
        for bytes in data.chunks(32) {
            let hex: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
            self.write_text(&format!("% {hex}\n"));
        }
        self.write_text(if block == Block::Photoshop { "%EndPhotoshop\n" } else { "%%EndICCProfile\n" });
    }

    /// Write XMP directory to file, with begin/end tokens if necessary.
    ///
    /// @perl Image::ExifTool::PostScript::WriteXMPDir
    fn write_xmp_dir(&mut self, parts: &[&[u8]]) {
        if !self.wrote_begin {
            self.write_text("%begin_xml_code\n");
        }
        for part in parts {
            self.write(part);
        }
        if !self.wrote_begin {
            self.write_text("%end_xml_code\n");
        }
    }

    /// Change the XMP in a block, which contains the code around it as well.
    fn change_xmp(&mut self, et: &mut ExifTool, tags: Table, data: PStr) {
        // isolate the XMP
        let start = rx!(r"(.*)(<\?xpacket begin=.{7,13}W5M0MpCehiHzreSzNTczkc9d)"; "s").captures(&data);
        let Some((start, header_end)) = start.and_then(|m| Some((m.span(2)?.start, m.end()))) else {
            et.warn("No XMP packet start");
            return self.write_xmp_dir(&[&data]);
        };
        let Some(end) = rx!(r"<\?xpacket end=.(w|r).\?>"; "s").captures_at(&data, header_end).map(|m| m.end()) else {
            et.warn("No XMP packet end");
            return self.write_xmp_dir(&[&data]);
        };
        let mut before = data.slice(..start);
        let after = data.slice(end..);
        // determine if we can adjust the XMP size
        let len = rx!(r"%begin_xml_packet: (\d+)"; "s").captures(&before).map(|m| m.pstr(1));
        let len = len.filter(PStr::truthy).and_then(|len| Regex::cached(&[br"\b", &len[..], br"\b"].concat(), "s").ok());
        let len = len.filter(|re| re.captures_iter(&before).count() == 2);
        // process XMP only
        let mut dir = directory("XMP", Some(data.slice(start..end)));
        // must edit in place if we can't reliably change the XMP length
        if len.is_none() {
            dir.set("InPlace", 1);
        }
        let Some(mut xmp) = et.write_directory(&mut dir, tags) else {
            // just write the original XMP
            return self.write_xmp_dir(&[&data]);
        };
        if xmp.is_empty() {
            // it would be really difficult to delete the XMP,
            // so instead we write a blank XMP record
            xmp = empty_xmp(!et.compact("NoPadding"));
        }
        // replace xmp size in PS code
        if let Some(text) = len.and_then(|re| re.replace_all(&before, |_| xmp.len().to_string().into())) {
            before = text;
        }
        self.write_xmp_dir(&[&before, &xmp, &after]);
    }

    /// Create XMP, and necessary PS/EPS code to support it.
    fn create_xmp(&mut self, et: &mut ExifTool, tags: Table, data: Option<PStr>) {
        let xmp = et.write_directory(&mut directory("XMP", data), tags);
        let Some(xmp) = xmp.filter(|x| !x.is_empty()) else { return };
        let before = XMP_START.replace("$len", &xmp.len().to_string());
        // note: the linefeed before %end_xml_packet is necessary
        let mut after = String::from(
            "\n%end_xml_packet\n\
            [{exiftool_metadata_stream} MetadataString /PUT pdfmark\n",
        );
        if self.is_eps {
            after += "[/Document 1 dict begin\n  \
                /Metadata {exiftool_metadata_stream} def currentdict end /BDC pdfmark\n\
                [/NamespacePop pdfmark\n";
            // write this at end of file
            self.trailer = Some(self.with_newlines("[/EMC pdfmark\n"));
        } else {
            after += "[{Catalog} {exiftool_metadata_stream} /Metadata pdfmark\n\
                [/NamespacePop pdfmark\n";
        }
        // use proper newline characters
        let (before, after) = (self.with_newlines(&before), self.with_newlines(&after));
        self.write_xmp_dir(&[&before, &xmp, &after]);
    }
}

fn directory(name: &str, data: Option<PStr>) -> DirInfo {
    let len = Some(data.as_ref().map_or(0, |d| d.len() as i64));
    DirInfo {
        data_pt: data,
        data_len: len,
        dir_start: Some(0),
        dir_len: len,
        dir_name: Some(name.into()),
        parent: Some("PostScript".into()),
        ..DirInfo::default()
    }
}

/// Blank XMP record.
fn empty_xmp(padding: bool) -> PStr {
    let mut xmp = b"<?xpacket begin='\xef\xbb\xbf' id='W5M0MpCehiHzreSzNTczkc9d'?>\n".to_vec();
    let meta = format!("<x:xmpmeta xmlns:x='adobe:ns:meta/' x:xmptk='Image::ExifTool {}'>\n", version());
    xmp.extend_from_slice(meta.as_bytes());
    xmp.extend_from_slice(b"</x:xmpmeta>\n");
    if padding {
        xmp.extend_from_slice((" ".repeat(100) + "\n").repeat(24).as_bytes());
    }
    xmp.extend_from_slice(b"<?xpacket end='w'?>");
    xmp.into()
}

/// Encode PostScript tag/value as a comment. This adds brackets, escapes special characters,
/// and limits line length.
///
/// @perl Image::ExifTool::PostScript::EncodeTag
fn encode_tag(tag: &PStr, val: &PStr, newline: &PStr) -> PStr {
    let mut line = [b"%%", &tag[..], b": "].concat();
    if rx!(r"^\d+$").is_match(val) {
        line.extend_from_slice(val);
    } else {
        line.push(b'(');
        for b in val.iter() {
            match b {
                // escape brackets and backslashes
                b'(' | b')' | b'\\' => line.extend_from_slice(&[b'\\', *b]),
                b'\n' => line.extend_from_slice(b"\\n"),
                b'\r' => line.extend_from_slice(b"\\r"),
                b'\t' => line.extend_from_slice(b"\\t"),
                // use octal escape codes for other control characters
                0..=0x1f | 0x7f | 0xff => line.extend_from_slice(format!("\\{b:03o}").as_bytes()),
                _ => line.push(*b),
            }
        }
        line.push(b')');
    }
    // postscript line limit is 255 characters (but it seems that
    // the limit may be 254 characters if the DOS CR/LF is used)
    // --> split if necessary using continuation comment "%%+"
    let mut n = 254;
    while line.len() > n {
        line.splice(n..n, [&newline[..], b"%%+"].concat());
        n += 254 + newline.len();
    }
    line.extend_from_slice(newline);
    line.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_tags() {
        let encode = |tag: &str, val: &[u8], newline: &str| encode_tag(&tag.into(), &val.into(), &newline.into());
        let special = b"a(b)\\c\n\r\t\x01\x7f\xff\xe9";
        assert_eq!(encode("Title", special, "\n"), b"%%Title: (a\\(b\\)\\\\c\\n\\r\\t\\001\\177\\377\xe9)\n"[..]);
        assert_eq!(encode("Title", b"", "\r\n"), "%%Title: ()\r\n");
        assert_eq!(encode("Pages", b"12", "\n"), "%%Pages: 12\n");
        assert_eq!(encode("Pages", b"-1", "\n"), "%%Pages: (-1)\n");
        assert_eq!(encode("Pages", b"12\n", "\r\n"), "%%Pages: 12\n\r\n");
    }

    #[test]
    fn long_lines_are_split() {
        let encode = |val: &str, newline: &str| encode_tag(&"Title".into(), &val.into(), &newline.into()).to_string();
        assert_eq!(encode(&"x".repeat(243), "\n"), format!("%%Title: ({})\n", "x".repeat(243)));
        assert_eq!(encode(&"x".repeat(244), "\r\n"), format!("%%Title: ({}\r\n%%+)\r\n", "x".repeat(244)));
        let long = encode(&"0123456789".repeat(60), "\n");
        let lines: Vec<&str> = long.lines().collect();
        assert_eq!(lines.iter().map(|l| l.len()).collect::<Vec<_>>(), [254, 254, 107]);
        assert!(lines[0].ends_with("34") && lines[1].starts_with("%%+56") && lines[2].starts_with("%%+67"));
    }
}
