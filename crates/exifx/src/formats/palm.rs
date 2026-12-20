// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Palm.pm`: Palm databases, Mobipocket and Amazon Kindle books.

use crate::engine::binary::{get16u, get32u, set_order, Order};
use crate::engine::charset::charset_name;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::{PStr, Sv};

crate::subs! { "Image::ExifTool::Palm" =>
    Process ProcessEXTH = process_exth;
    Process ProcessPDB = process_pdb;
}

/// Process the MOBI extended header.
///
/// @perl Image::ExifTool::Palm::ProcessEXTH
fn process_exth(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let encoding = dir.get("Encoding").defined().map_or("UTF8".into(), |v| v.to_text());
    let len = data.len() as i64;

    et.verbose_dir("EXTH", dir.get("NumEntries").defined().map(|v| v.to_int()), Some(len));

    // process the EXTH entries
    let (mut index, mut pos) = (0, 0);
    while pos + 8 <= len {
        let tag = get32u(&data, pos);
        let size = get32u(&data, pos + 4);
        if size < 8 || pos + size > len {
            break;
        }
        let parms = Parms { data_pos: dir.data_pos, index: Some(index), ..Parms::at(&data, pos + 8, size - 8) };
        if let Some(key) = et.handle_tag_with(table, tag, Sv::Undef, parms) {
            // recode text if necessary
            let val = match et.raw_value(&key) {
                Sv::Array(list) => {
                    // (the other items of the list are done already)
                    let last = list.borrow_mut().pop().unwrap_or_default();
                    let last = et.decode(&last.to_pstr(), &encoding);
                    list.borrow_mut().push(last.into());
                    Sv::Array(list)
                }
                val => et.decode(&val.to_pstr(), &encoding).into(),
            };
            et.value.insert(key, val);
        }
        pos += size;
        index += 1;
    }
    1
}

/// Extract information from a Palm DB file.
///
/// @perl Image::ExifTool::Palm::ProcessPDB
fn process_pdb(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid Palm DB file
    let Some(header) = raf.read_exact(86) else { return 0 };
    let Some(ty) = pdata!("Palm.pm/palmTypes").lookup(header.slice(60..68)) else { return 0 };
    let is_mobi = ty.text() == "Mobipocket";

    // read and process the Palm DB file header
    et.set_file_type_to(Some(if is_mobi { "MOBI" } else { "PDB" }), None, None);
    set_order(Order::Big);
    let num_records = get16u(&header, 76);
    let offset = get32u(&header, 78); // get offset to first record
    et.process_directory(&mut DirInfo { data_pt: Some(header), ..DirInfo::default() }, table("Palm::Main"));

    if is_mobi && num_records != 0 {
        process_mobi(et, &raf, offset);
    }
    1
}

/// Read and process the MOBI header (should be the first record).
fn process_mobi(et: &mut ExifTool, raf: &Raf, offset: i64) {
    let Some(header) = raf.read_at(offset, 274) else {
        et.warn("Truncated MOBI header");
        return;
    };
    if header.substr(16, 4) != "MOBI" {
        et.warn("Invalid MOBI header");
        return;
    }
    let mut dir = DirInfo { data_pt: Some(header.clone()), ..DirInfo::default() };
    et.process_directory(&mut dir, table("Palm::MOBI"));

    // get text encoding
    let code_page = et.get("CodePage");
    let encoding = Some(code_page)
        .filter(Sv::truthy)
        .and_then(|c| charset_name(format!("cp{}", c.to_text()).as_bytes()))
        .map_or("UTF8".to_string(), |c| c.to_text().into_owned());

    // extract the BookName string
    let name = raf.read_at(offset + get32u(&header, 84), get32u(&header, 88)).unwrap_or("<err>".into());
    let name = et.decode(&name, &encoding);
    et.value.insert("BookName".into(), name.into());

    // process the MOBI extended header if it exists:
    // first, check the flag bit to see if the EXTH record should exist
    if get32u(&header, 128) & 0x40 == 0 {
        return;
    }
    let pos = offset + get32u(&header, 20) + 16; // MOBI header length (including PalmDOC header)
    let exth = raf.read_at(pos, 12).filter(|b| b.starts_with(b"EXTH") && get32u(b, 4) > 12);
    let Some(exth) = exth else {
        et.warn("Invalid MOBI extended header");
        return;
    };
    // read and process the MOBI extended header
    let Some(data) = raf.read_exact(get32u(&exth, 4) - 12) else {
        et.warn("Truncated MOBI extended header");
        return;
    };
    let mut dir = DirInfo { data_pt: Some(data), data_pos: Some(pos + 12), ..DirInfo::default() }
        .with("NumEntries", get32u(&exth, 8))
        .with("Encoding", PStr::from(encoding));
    et.process_directory(&mut dir, table("Palm::EXTH"));
}
