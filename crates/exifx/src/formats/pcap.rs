// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PCAP.pm`: captured network packets in the PCAP and PCAPNG formats, and CAP files
//! of the Microsoft Network Monitor.

use crate::engine::binary::{get16u, get32u, le16, le32, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::filetype::set_file_description;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::rx;

/// Extract information from a PCAP, PCAPNG or CAP file.
///
/// @perl Image::ExifTool::PCAP::ProcessPCAP
fn process_pcap(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid PCAP file
    let Some(head) = raf.read_exact(24) else { return 0 };
    let magic = rx!(r"^\xa1\xb2(\xc3\xd4|\x3c\x4d)\0.\0.|(\xd4\xc3|\x4d\x3c)\xb2\xa1.\0.\0"; "s");
    if let Some(c) = magic.captures(&head) {
        let unit = c.get(1).or(c.get(2)).unwrap_or_default();
        et.set("TSResol", if matches!(unit, b"\xc3\xd4" | b"\xd4\xc3") { 1e-6 } else { 1e-9 });
        let order = if head.starts_with(b"\xa1") { Order::Big } else { Order::Little };
        start(et, "PCAP", order, &head, 4);
        process_packet_header(et, &raf, &head);
    } else if let Some(c) = rx!(r"^\x0a\x0d\x0d\x0a.{4}(\x1a\x2b\x3c\x4d|\x4d\x3c\x2b\x1a)"; "s").captures(&head) {
        let order = if c[1] == *b"\x1a\x2b\x3c\x4d" { Order::Big } else { Order::Little };
        start(et, "PCAPNG", order, &head, 12);
        process_blocks(et, &raf);
    } else if head.starts_with(b"GMBU\0\x02") {
        process_cap(et, &raf, &head);
    } else {
        return 0;
    }
    1
}

/// Set the file type, and extract the version and byte order.
fn start(et: &mut ExifTool, file_type: &str, order: Order, head: &[u8], ver_pos: usize) {
    et.set_file_type_to(Some(file_type), None, None);
    set_order(order);
    let table = table("PCAP::Main");
    let version = format!("{file_type} {}.{}", get16u(head, ver_pos), get16u(head, ver_pos + 2));
    et.handle_tag(table, "PCAPVersion", version);
    et.handle_tag(table, "ByteOrder", order.name());
}

/// Extract information from the start of a Windows Network Monitor 2.0 CAP file.
fn process_cap(et: &mut ExifTool, raf: &Raf, head: &[u8]) {
    // http://web.archive.org/web/20240430011527/https://learn.microsoft.com/en-us/windows/win32/
    // netmon2/capturefile-header-values
    set_file_description("CAP", "Microsoft Network Monitor Capture");
    et.set_file_type_to(Some("CAP"), Some("application/octet-stream"), Some("cap"));
    let table = table("PCAP::Main");
    // link type, year, month, day of the week, day, hour, minute, second and milliseconds
    let a = |i: usize| le16(head, 6 + 2 * i);
    et.set("WindowsTS", 1);
    let time = format!("{:04}:{:02}:{:02} {:02}:{:02}:{:02}.{:03}", a(1), a(2), a(4), a(5), a(6), a(7), a(8));
    et.handle_tag(table, "LinkType", a(0));
    et.handle_tag(table, "TimeStamp", time);
    if !raf.seek(40, 0) {
        return;
    }
    let Some(d) = raf.read_exact(8) else { return };
    let (pos, len) = (le32(&d, 0), le32(&d, 4));
    // extract comment
    if len < 1024 && raf.seek(pos, 0) {
        if let Some(comment) = raf.read_exact(len) {
            et.handle_tag(table, 1, comment); // (null terminated? Unicode?)
        }
    }
}

/// Extract the link type and the time of the first packet from a PCAP file.
fn process_packet_header(et: &mut ExifTool, raf: &Raf, head: &[u8]) {
    let table = table("PCAP::Main");
    et.handle_tag(table, "LinkType", get16u(head, 22));
    let Some(d) = raf.read_exact(8) else {
        et.warn("Truncated PCAP file");
        return;
    };
    let time = get32u(&d, 0) as f64 + get32u(&d, 4) as f64 * et.get("TSResol").to_num();
    et.handle_tag(table, "TimeStamp", time);
}

/// Read through PCAPNG options for the SHB, IDB and get the timestamp from the first EPD.
fn process_blocks(et: &mut ExifTool, raf: &Raf) {
    let table = table("PCAP::Main");
    let mut dir = "SHB"; // Section Header Block
    while let Some(head) = raf.read_exact(4) {
        let (opt, len) = (get16u(&head, 0), get16u(&head, 2));
        if opt == 0 {
            // (end of options?)
            let Some(d) = raf.read_exact(20) else { break };
            match get32u(&d, 4) {
                1 => {
                    et.handle_tag(table, "LinkType", get16u(&d, 12));
                    dir = "IDB"; // Interface Description Block
                    continue; // continue with IDB options
                }
                6 => time_stamp(et, raf, &d, table), // EPD (Enhanced Packet Data)
                _ => {}
            }
            break;
        }
        let n = (len + 3) & 0xfffc; // round to an even 4 bytes
        let Some(data) = raf.read_exact(n) else {
            et.warn(format!("Error reading {dir} options"));
            break;
        };
        let id = if table.contains(opt) { PStr::from(opt.to_string()) } else { format!("{dir}-{opt}").into() };
        let parms = Parms { data_pos: Some(raf.tell() - n), make_tag_info: 1, ..Parms::first(&data, Some(len)) };
        et.handle_tag_with(table, &id, Sv::Undef, parms);
    }
}

/// Extract the time of the first packet in a PCAPNG file.
fn time_stamp(et: &mut ExifTool, raf: &Raf, head: &[u8], table: Table) {
    let high = 4294967296.0 * get32u(head, 16) as f64;
    // (the low word is read here, but because of a mistake ExifTool uses the first word of
    // the previous data instead)
    if raf.read_exact(4).is_none() {
        return;
    }
    let unit = et.get("TSResol");
    if unit.truthy() {
        let time = (high + get32u(head, 0) as f64) * unit.to_num() + et.get("TSOff").to_num();
        et.handle_tag(table, "TimeStamp", time);
    }
}

crate::subs! { "Image::ExifTool::PCAP" =>
    Process ProcessPCAP = process_pcap;
}
