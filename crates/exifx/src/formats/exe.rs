// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `EXE.pm`: executable files and libraries of Windows (PE, NE), DOS (MZ), macOS
//! (Mach-O, PEF) and Unix (ELF), static libraries, scripts, and compiled help files (CHM).

use crate::engine::binary::{get16u, get32s, get32u, le16, le32, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::{pdata, rx};

/// Extract information from a CHM file.
///
/// @perl Image::ExifTool::EXE::ProcessCHM
fn process_chm(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(data) = dir.raf.as_ref().and_then(|raf| raf.read_exact(56)) else { return 0 };
    if !rx!(r"^ITSF.{20}\x10\xfd\x01\x7c\xaa\x7b\xd0\x11\x9e\x0c\0\xa0\xc9\x22\xe6\xec"; "s").is_match(&data) {
        return 0;
    }
    et.set_file_type();
    set_order(Order::Little);
    et.process_directory(&mut DirInfo::from_data(data), table("EXE::CHM"));
    1
}

/// Read Unicode string (null terminated) from resource. Returns the string in UTF-8, or in
/// the current character set if `current` is set, and the end position (rounded up to nearest
/// 4 bytes).
///
/// @perl Image::ExifTool::EXE::ReadUnicodeStr
fn read_unicode_str(et: &mut ExifTool, data: &PStr, mut pos: i64, end: i64, current: bool) -> (PStr, i64) {
    let end = end.min(data.len() as i64); // (be safe)
    let start = pos;
    let mut len = 0;
    while pos + 2 <= end {
        pos += 2;
        if le16(data, pos as usize - 2) == 0 {
            break;
        }
        len += 2;
    }
    if pos & 0x03 != 0 {
        pos += 2;
    }
    let to = if current { None } else { Some("UTF8") };
    (et.decode_to(&data.substr(start, len), Some("UTF16"), Order::Little, to, None), pos)
}

/// `($pos + 3) & 0xfffffffc`: align on a 4-byte boundary.
fn align(pos: i64) -> i64 {
    (pos + 3) & 0xffff_fffc
}

/// Process Windows PE Version Resource. Returns true on success.
///
/// @perl Image::ExifTool::EXE::ProcessPEVersion
fn process_pe_version(et: &mut ExifTool, data: &PStr) -> bool {
    let end = data.len() as i64;
    let mut pos = 0;
    let mut first = true;
    // get VS_VERSION_INFO
    loop {
        pos = align(pos);
        if pos + 6 > end {
            return true;
        }
        let len = get16u(data, pos);
        if pos + len > end {
            return false;
        }
        let val_len = get16u(data, pos + 2);
        if len == 0 && val_len == 0 {
            return false; // prevent possible infinite loop
        }
        let (string, str_end) = read_unicode_str(et, data, pos + 6, pos + len, false);
        if str_end + val_len > end {
            return false;
        }
        if first && string != "VS_VERSION_INFO" {
            et.warn("Invalid Version Info block");
            return false;
        }
        first = false;
        if string == "VS_VERSION_INFO" {
            // parse the fixed version info
            let mut dir = DirInfo {
                data_pt: Some(data.clone()),
                data_len: Some(end),
                dir_start: Some(str_end),
                dir_len: Some(val_len),
                ..DirInfo::default()
            };
            et.process_directory(&mut dir, table("EXE::PEVersion"));
            pos = str_end + val_len;
        } else if string == "StringFileInfo" && val_len == 0 {
            pos += len;
            // parse string table
            if !process_pe_strings(et, data, str_end, pos) {
                return false;
            }
        } else {
            pos += len + val_len;
            // ignore other information (for now)
        }
    }
}

/// Process the string table at a position of a version resource. Returns false on error.
fn process_pe_strings(et: &mut ExifTool, data: &PStr, mut pos: i64, end: i64) -> bool {
    let table = table("EXE::PEString");
    let mut first = true;
    while pos + 6 < end {
        let len = get16u(data, pos);
        if len == 0 {
            et.warn("Invalid PEString entry");
            break;
        }
        let val_len = get16u(data, pos + 2);
        let entry_end = pos + len;
        if entry_end > data.len() as i64 {
            return false;
        }
        // get tag ID (converted to UTF8)
        let (tag, val_pos) = read_unicode_str(et, data, pos + 6, entry_end, false);
        if first {
            first = false;
            pos = val_pos;
            // separate the language code and character set
            // (not sure what the CharacterSet tag is for, but the string
            // values stored here are UCS-2 in all my files even if the
            // CharacterSet is otherwise)
            let (language, charset) = tag.split_at_checked(4).unwrap_or((&tag, b""));
            et.handle_tag(table, "LanguageCode", language.to_ascii_uppercase());
            let charset = PStr::from(charset.to_ascii_uppercase());
            if charset.truthy() {
                et.handle_tag(table, "CharacterSet", charset);
            }
            continue;
        }
        // get tag value (converted to current Charset)
        let val = if val_len != 0 {
            read_unicode_str(et, data, val_pos, entry_end, true).0
        } else {
            PStr::EMPTY
        };
        et.handle_tag_with(table, tag, val, Parms { make_tag_info: 1, ..Parms::default() });
        // step to next entry (padded to an even word)
        pos = align(entry_end);
    }
    true
}

/// A section of a PE file.
struct Section {
    /// Position in the file
    base: i64,
    size: i64,
    virtual_address: i64,
}

/// Get actual file offset given a virtual address in a PE file.
///
/// @perl Image::ExifTool::EXE::GetFileOffset
fn get_file_offset(addr: i64, sections: &[Section]) -> Option<i64> {
    let is_inside = |s: &&Section| (s.virtual_address..s.virtual_address + s.size).contains(&addr);
    sections.iter().find(is_inside).map(|s| addr + s.base - s.virtual_address)
}

/// The resources of a PE file.
struct Resources<'a> {
    raf: &'a Raf,
    /// Position of the section
    base: i64,
    sections: &'a [Section],
    is_version: bool,
    got_version: bool,
    /// Number of directories that may still be read. (ExifTool has no such limit, but it
    /// practically never finishes if directories of a damaged file contain themselves.)
    left: usize,
}

impl Resources<'_> {
    /// Process Windows PE Resources: a directory at a position from the start of the section.
    ///
    /// @perl Image::ExifTool::EXE::ProcessPEResources
    fn process(&mut self, et: &mut ExifTool, start: i64, level: usize) -> Option<()> {
        if level > 10 || self.left == 0 {
            return None; // protect against deep recursion
        }
        self.left -= 1;
        let (raf, base) = (self.raf, self.base);
        // read the resource header
        let read = |pos: i64, len: i64| if raf.seek(pos, 0) { raf.read_exact(len) } else { None };
        let head = read(start + base, 16)?;
        let count = le16(&head, 12) + le16(&head, 14); // named entries, and entries with an ID
        if count > 10000 {
            return None;
        }
        let entries = raf.read_exact(count * 8)?;
        // loop through all resource entries
        for entry in entries.as_chunks::<8>().0 {
            let (name, pos) = (le32(entry, 0), le32(entry, 4));
            if level == 0 {
                // set resource type if this is the 0th level directory
                let kind = pdata!("EXE.pm/resourceType").lookup_int(name).map(|n| n.text());
                self.is_version = kind == Some("Version");
                // ignore everything but the Version resource unless verbose
                if et.verbose() != 0 {
                    let kind = kind.map_or_else(|| format!("Unknown (0x{name:x})"), str::to_string);
                    et.vprint(0, format!("{kind} resource:\n"));
                } else if !self.is_version {
                    continue;
                }
            }
            // is this a directory?
            if pos & 0x8000_0000 != 0 {
                // descend into next directory level
                self.process(et, pos & 0x7fff_ffff, level + 1)?;
            } else if self.is_version && level == 2 && !self.got_version {
                // (only process first Version resource)
                // get position of this resource in the file
                let head = read(pos + base, 16)?;
                let (addr, len) = (le32(&head, 0), le32(&head, 4));
                // determine which section this is in so we can convert the virtual address
                let offset = get_file_offset(addr, self.sections).filter(|&n| n != 0)?;
                let data = read(offset, len)?;
                if !process_pe_version(et, &data) {
                    et.warn("Possibly corrupt Version resource");
                }
                self.got_version = true; // set flag so we don't do this again
            }
        }
        Some(())
    }
}

/// Process Windows PE file data dictionary. Returns the sections, and false if there is an
/// error processing the PE resources.
///
/// @perl Image::ExifTool::EXE::ProcessPEDict
fn process_pe_dict(et: &mut ExifTool, raf: &Raf, data: &[u8]) -> (Vec<Section>, bool) {
    let mut resources = None; // position of the first resource section
    let mut text = None;
    // remember the section offsets for the VirtualAddress lookup later
    let mut sections = Vec::new();
    // loop through all sections
    for d in data.as_chunks::<40>().0 {
        let section = Section { virtual_address: le32(d, 12), size: le32(d, 16), base: le32(d, 20) };
        // save details of the first resource section (or .text if .rsrc not found, ref forum11465)
        if d.starts_with(b".rsrc\0\0\0") {
            resources.get_or_insert(section.base);
        } else if d.starts_with(b".text\0\0\0") {
            text.get_or_insert(section.base);
        }
        sections.push(section);
    }
    // process the first resource section
    let ok = resources.or(text).is_none_or(|base| {
        let sections = &sections;
        let mut res = Resources { raf, base, sections, is_version: false, got_version: false, left: 100_000 };
        res.process(et, 0, 0).is_some()
    });
    (sections, ok)
}

/// Override file type if necessary for Mach object files and libraries. `fat` is "fat " for
/// a fat binary.
///
/// @perl Image::ExifTool::EXE::MachOverride
fn mach_override(et: &mut ExifTool, object_type: i64, fat: &str) {
    let (kind, ext) = match object_type {
        1 => ("object file", "O"),
        6 => ("dynamic link library", "DYLIB"),
        8 => ("dynamic bound bundle", "DYLIB"),
        9 => ("dynamic link library stub", "DYLIB"),
        _ => return,
    };
    et.override_file_type(&format!("Mach-O {fat}{kind}"), None, Some(ext));
}

/// Extract tags from Mach header. `get_object_type` is set to extract the object type.
/// Returns true if Mach header was found.
///
/// @perl Image::ExifTool::EXE::ExtractMachTags
fn extract_mach_tags(et: &mut ExifTool, data: &[u8], get_object_type: bool) -> bool {
    // get information about mach header based on the magic number (first 4 bytes)
    let (bits, order) = match data.get(..4) {
        Some(b"\xfe\xed\xfa\xce") => ("32 bit", Order::Big),
        Some(b"\xce\xfa\xed\xfe") => ("32 bit", Order::Little),
        Some(b"\xfe\xed\xfa\xcf") => ("64 bit", Order::Big),
        Some(b"\xcf\xfa\xed\xfe") => ("64 bit", Order::Little),
        _ => return false,
    };
    // Mach header structure:
    //  0 int32u magic
    //  4 int32u cputype
    //  8 int32u cpusubtype
    // 12 int32u filetype
    // 16 int32u ncmds
    // 20 int32u sizeofcmds
    // 24 int32u flags
    let table = table("EXE::MachO");
    set_order(order);
    let (cpu_type, sub_type) = (get32s(data, 4), get32s(data, 8));
    et.handle_tag(table, 0, bits);
    et.handle_tag(table, 1, if order == Order::Big { "Big endian" } else { "Little endian" });
    et.handle_tag(table, 3, cpu_type);
    et.handle_tag(table, 4, format!("{cpu_type} {sub_type}"));
    if get_object_type {
        let object_type = get32u(data, 12);
        et.handle_tag(table, 5, object_type);
        et.handle_tag(table, 6, get32u(data, 24));
        // override file type if this is an object file or library
        mach_override(et, object_type, "");
    } else {
        // otherwise this was a static library
        et.override_file_type("Mach-O static library", None, Some("A"));
    }
    true
}

/// Set the file type of an executable that has no extension of its own.
fn set_type(et: &mut ExifTool, file_type: &str) {
    et.set_file_type_to(Some(file_type), None, Some(""));
}

/// Extract information from an EXE file.
///
/// @perl Image::ExifTool::EXE::ProcessEXE
fn process_exe(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let head = raf.read(0x40);
    // (only the file type is wanted if FastScan is 3)
    let fast = et.options.fast_scan.to_num() == 3.0;
    if head.starts_with(b"MZ") && head.len() == 0x40 {
        process_mz(et, &raf, &head, fast);
    } else if head.len() > 12
        && rx!(r"^(\xca\xfe\xba\xbe|\xfe\xed\xfa(\xce|\xcf)|(\xce|\xcf)\xfa\xed\xfe)").is_match(&head)
    {
        process_mach_o(et, &raf, &head, fast);
    } else if head.starts_with(b"Joy!peff") && head.len() > 12 {
        // PEF (classic MacOS)
        // ref http://developer.apple.com/documentation/mac/pdf/MacOS_RT_Architectures.pdf
        set_type(et, "Classic MacOS executable");
        if !fast {
            set_order(Order::Big);
            let mut dir = DirInfo { data_pos: Some(0), ..DirInfo::from_data(head) };
            et.process_directory(&mut dir, table("EXE::PEF"));
        }
    } else if head.starts_with(b"\x7fELF") && head.len() >= 16 {
        process_elf(et, &head, fast);
    } else if head.starts_with(b"!<arch>\x0a") {
        et.set_file_type_to(Some("Static library"), None, Some("A"));
        if !fast {
            process_library(et, &raf);
        }
    } else {
        return process_script(et, &head);
    }
    1
}

/// DOS and Windows EXE
fn process_mz(et: &mut ExifTool, raf: &Raf, head: &[u8], fast: bool) {
    // DOS/Windows executable
    // validate DOS header
    // (ref http://www.delphidabbler.com/articles?article=8&part=2)
    //   0 int16u     magic    - Magic number ("MZ")
    //   2 int16u     cblp     - Bytes on last page of file
    //   4 int16u     cp       - Pages in file
    //   6 int16u     crlc     - Relocations
    //   8 int16u     cparhdr  - Size of header in paragraphs
    //  10 int16u     minalloc - Minimum extra paragraphs needed
    //  12 int16u     maxalloc - Maximum extra paragraphs needed
    //  14 int16u     ss       - Initial (relative) SS value
    //  16 int16u     sp       - Initial SP value
    //  18 int16u     csum     - Checksum
    //  20 int16u     ip       - Initial IP value
    //  22 int16u     cs       - Initial (relative) CS value
    //  24 int16u     lfarlc   - Address of relocation table
    //  26 int16u     ovno     - Overlay number
    //  28 int16u[4]  res      - Reserved words
    //  36 int16u     oemid    - OEM identifier (for oeminfo)
    //  38 int16u     oeminfo  - OEM info; oemid specific
    //  40 int16u[10] res2     - Reserved words
    //  60 int32u;    lfanew   - File address of new exe header
    set_order(Order::Little);
    let (last, pages) = (le16(head, 2), le16(head, 4));
    let file_size = (pages - i64::from(last != 0)) * 512 + last;
    if file_size < 0x40 {
        et.warn("Invalid file size in DOS header");
    }
    // read the Windows NE, PE or LE (virtual device driver) header
    let data = if raf.seek(le32(head, 60), 0) { raf.read(0x40) } else { PStr::EMPTY };
    match data.get(..2) {
        Some(b"NE") => {
            // check for DLL
            let ext = if le16(&data, 0x0c) & 0x80 != 0 { "DLL" } else { "EXE" };
            // offset 0x02 is 2 bytes with linker version and revision numbers
            // offset 0x36 is executable type (2 = Windows)
            et.set_file_type_to(Some(&format!("Win16 {ext}")), None, Some(ext));
        }
        Some(b"PE") => process_pe(et, raf, data, fast),
        Some(b"LE") => et.set_file_type_to(Some("Virtual Device Driver"), None, Some("386")),
        _ => et.set_file_type_to(Some("DOS EXE"), None, Some("exe")),
    }
}

/// Windows PE file. `data` is the start of the header.
fn process_pe(et: &mut ExifTool, raf: &Raf, mut data: PStr, fast: bool) {
    // PE header comes at byte 4 in data:
    //   4 int16u Machine
    //   6 int16u NumberOfSections
    //   8 int32u TimeDateStamp
    //  12 int32u PointerToSymbolTable
    //  16 int32u NumberOfSymbols
    //  20 int16u SizeOfOptionalHeader
    //  22 int16u Characteristics
    let main = table("EXE::Main");
    let flags = le16(&data, 22); // ImageFileCharacteristics
    // (the bit depth depends on the name of the machine type)
    let machine = main.info(0).map(|info| info.get("PrintConv").get(&le16(&data, 4).to_string()).to_pstr());
    let kind = if machine.is_some_and(|m| rx!("64").is_match(&m)) { "Win64" } else { "Win32" };
    let ext = if flags & 0x2000 != 0 { "DLL" } else { "EXE" };
    et.set_file_type_to(Some(&format!("{kind} {ext}")), None, Some(ext));
    if fast {
        return;
    }
    // read the rest of the optional header if necessary
    let mut size = 0x40;
    let mut magic = 0;
    let more = le16(&data, 20) + 24 - size;
    if more > 0 {
        if let Some(rest) = raf.read_exact(more) {
            data = [&data[..], &rest[..]].concat().into();
            size += more;
            magic = le16(&data, 24);
            // verify PE magic number
            if !matches!(magic, 0x107 | 0x10b | 0x20b) {
                et.warn("Unknown PE magic number");
                return;
            }
        } else {
            et.warn("Error reading optional header");
        }
    }
    // process PE COFF file header
    let mut dir = DirInfo {
        data_pos: Some(raf.tell() - size),
        data_len: Some(size),
        dir_start: Some(4),
        dir_len: Some(size - 4),
        ..DirInfo::from_data(data.clone())
    };
    et.process_directory(&mut dir, main);
    // image data directory entry for debug info is index 6,
    // so offset is 4 bytes + 20 byte header + 96 bytes into PE32 optional
    // header (or 112 bytes for PE32+) + 6 * 8 bytes into data directory
    let entry = data.get(if magic == 0x20b { 184.. } else { 168.. }).filter(|d| d.len() >= 8);
    // virtual address/size of debug section
    let (addr, len) = entry.map_or((0, 0), |d| (le32(d, 0), le32(d, 4)));
    // process data dictionary
    // (ref https://www.debuginfo.com/articles/debuginfomatch.html)
    let sections = le16(&data, 6);
    let Some(data) = raf.read_exact(40 * sections) else { return };
    let (sections, ok) = process_pe_dict(et, raf, &data);
    if !ok {
        et.warn("Error processing PE resources");
    }
    // dive into debug section to extract pdb info if available
    if addr == 0 || len >= 2800 || !matches!(magic, 0x10b | 0x20b) {
        return;
    }
    // get file offset for debug section
    let Some(offset) = get_file_offset(addr, &sections).filter(|&n| n != 0) else { return };
    if raf.seek(offset, 0) {
        if let Some(data) = raf.read_exact(len) {
            process_pe_debug(et, raf, &data);
        }
    }
}

/// Process the debug section of a PE file.
fn process_pe_debug(et: &mut ExifTool, raf: &Raf, data: &[u8]) {
    for entry in data.as_chunks::<28>().0 {
        let kind = le32(entry, 12);
        let (len, pos) = (le32(entry, 16), le32(entry, 24));
        if !matches!(kind, 2 | 4) || len >= 10000 || !raf.seek(pos, 0) {
            continue;
        }
        let Some(data) = raf.read_exact(len) else { continue };
        if kind == 2 {
            // CodeView debug info
            let table = match data.get(..4) {
                Some(b"RSDS") => table("EXE::DebugRSDS"),
                Some(b"NB10") => table("EXE::DebugNB10"),
                _ => continue,
            };
            // use timestamp from debug dir
            let data = PStr::from([&entry[4..8], &data[4..]].concat());
            let mut dir = DirInfo { data_pos: Some(pos), ..DirInfo::from_data(data) };
            et.process_directory(&mut dir, table);
        } else if len > 12 {
            // misc debug info
            let mut exe = data.slice(12..);
            if le32(&data, 8) != 0 {
                exe = et.decode(&exe, "UTF16");
            }
            if let Some(s) = rx!(r"\0.*").replace(&exe, |_| PStr::EMPTY) {
                exe = s; // truncate at null
            }
            let parms = Parms { data_pt: Some(data), data_pos: Some(pos), ..Parms::default() };
            et.handle_tag_with(table("EXE::Misc"), 12, exe, parms);
        }
    }
}

/// Mach-O (Mac OS X)
fn process_mach_o(et: &mut ExifTool, raf: &Raf, head: &PStr, fast: bool) {
    // Mach-O executable
    // (ref http://developer.apple.com/documentation/DeveloperTools/Conceptual/MachORuntime/Reference/reference.html)
    if head.starts_with(b"\xca\xfe\xba\xbe") {
        process_fat_mach_o(et, raf, head, fast);
    } else if head.len() >= 16 {
        set_type(et, "Mach-O executable");
        if !fast {
            extract_mach_tags(et, head, true);
        }
    }
}

/// Mach-O file for more than one architecture, or Java bytecode
fn process_fat_mach_o(et: &mut ExifTool, raf: &Raf, head: &PStr, fast: bool) {
    set_order(Order::Big);
    let count = get32u(head, 4); // get architecture count
    // Java bytecode .class files have the same magic number, so we need to look deeper
    // (ref https://github.com/file/file/blob/master/magic/Magdir/cafebabe#L6-L15)
    if count > 30 {
        // this is Java bytecode
        et.set_file_type_to(Some("Java bytecode"), Some("application/java-byte-code"), Some("class"));
        return;
    }
    set_type(et, "Mach-O fat binary executable");
    if fast {
        return;
    }
    let mut data = head.clone();
    let more = count * 20 - (head.len() as i64 - 8);
    if more > 0 {
        let Some(rest) = raf.read_exact(more) else {
            et.warn("Error reading fat-arch headers");
            return;
        };
        data = [&data[..], &rest[..]].concat().into();
    }
    let table = table("EXE::MachO");
    et.handle_tag(table, 2, count);
    for i in 0..count {
        let cpu_type = get32s(&data, 8 + i * 20);
        let sub_type = get32s(&data, 12 + i * 20);
        et.handle_tag(table, 3, cpu_type);
        et.handle_tag(table, 4, format!("{cpu_type} {sub_type}"));
    }
    // load first Mach-O header to get the object file type
    let object = if raf.seek(get32u(&data, 16), 0) { raf.read_exact(16) } else { None };
    let Some(object) = object else {
        et.warn("Error reading file");
        return;
    };
    let order = match &object[..4] {
        b"\xfe\xed\xfa\xce" | b"\xfe\xed\xfa\xcf" => Order::Big,
        b"\xce\xfa\xed\xfe" | b"\xcf\xfa\xed\xfe" => Order::Little,
        _ if object.starts_with(b"!<arch>\x0a") => {
            // .a libraries use this magic number
            et.handle_tag(table, 5, -1);
            // override file type since this is a library
            et.override_file_type("Mach-O fat static library", None, Some("A"));
            return;
        }
        _ => {
            et.warn("Unrecognized object file type");
            return;
        }
    };
    set_order(order);
    let object_type = get32u(&object, 12);
    et.handle_tag(table, 5, object_type);
    // override file type if this is a library or object file
    mach_override(et, object_type, "fat ");
}

/// ELF (Unix)
fn process_elf(et: &mut ExifTool, head: &PStr, fast: bool) {
    set_type(et, "ELF executable");
    if fast {
        return;
    }
    set_order(if head[5] == 1 { Order::Little } else { Order::Big });
    let mut dir = DirInfo { data_pos: Some(0), dir_start: None, ..DirInfo::from_data(head.clone()) };
    et.process_directory(&mut dir, table("EXE::ELF"));
    // override file type if this is a library or object file
    match et.raw_value("ObjectFileType").to_pstr().as_bytes() {
        b"1" => et.override_file_type("ELF object file", None, Some("O")),
        b"3" => et.override_file_type("ELF shared library", None, Some("SO")),
        _ => {}
    }
}

/// .a libraries
fn process_library(et: &mut ExifTool, raf: &Raf) {
    let mut pos = 8; // current file position
    // check the first archive files
    // (these are ar structures, each 60 bytes long, followed by the data)
    for i in 0..10 {
        // seek to start of the ar structure and read it
        let head = if raf.seek(pos, 0) { raf.read_exact(60) } else { None };
        let Some(head) = head else { break };
        if !head.ends_with(b"`\n") {
            et.warn("Invalid archive header");
            break;
        }
        if i == 0 {
            // extract some information from first file in archive
            let mut dir = DirInfo { data_pos: Some(pos), ..DirInfo::from_data(head.clone()) };
            et.process_directory(&mut dir, table("EXE::AR"));
        }
        // check for extended archive (BSD variant)
        if let Some(c) = rx!(r"^#1/(\d+) *$").captures(&head[..16]) {
            let len = c.pstr(1);
            let len = Sv::from(len).to_num();
            if len > 256.0 {
                et.warn("Invalid extended archive name length");
                break;
            }
            // (we read the name here just to move the file pointer)
            if raf.read_exact(len as i64).is_none() {
                et.warn("Error reading archive name");
                break;
            }
        }
        let digits = head[48..58].iter().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 {
            break; // make sure archive size is a number
        }
        let size = Sv::from(&head[48..48 + digits]).to_int();
        let Some(data) = raf.read_exact(28) else { break }; // read (possible) Mach header
        if extract_mach_tags(et, &data, false) {
            break; // try to extract tags
        }
        pos += 60 + size; // step to next entry
        pos += pos & 0x01; // padded to an even byte
    }
}

/// Various scripts (perl, sh, etc...)
fn process_script(et: &mut ExifTool, head: &[u8]) -> i64 {
    let Some(c) = rx!(r"^#!\s*/\S*bin/(\w+)").captures(head) else { return 0 };
    let mut prog = c.text(1).into_owned();
    if prog == "env" {
        if let Some(c) = rx!(r"\b(perl|python|ruby|php)\b").captures(head) {
            prog = c.text(1).into_owned();
        }
    }
    let ext = match &*prog {
        "perl" => "pl",
        "python" => "py",
        "ruby" => "rb",
        "php" => "php",
        // use '.sh' for extension of all shell scripts
        p if p.ends_with("sh") => "sh",
        _ => "",
    };
    et.set_file_type_to(Some(&format!("{prog} script")), Some(&format!("text/x-{prog}")), Some(ext));
    1
}

crate::subs! { "Image::ExifTool::EXE" =>
    Process ProcessEXE = process_exe;
    Process ProcessCHM = process_chm;
}
