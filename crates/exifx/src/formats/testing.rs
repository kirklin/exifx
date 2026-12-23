// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists what is found in small files, for the unit tests of formats.

use crate::engine::ExifTool;
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::value::ordered_keys;
use crate::value::{Str, Value};

/// A value with its structure. Bytes that aren't printable ASCII are escaped.
pub(super) fn show(v: &Value) -> String {
    let list = |l: Vec<String>| l.join(",");
    match v {
        Value::Undef => "undef".into(),
        Value::Array(a) => format!("[{}]", list(a.borrow().iter().map(show).collect())),
        Value::Hash(h) => {
            let h = h.borrow();
            format!("{{{}}}", list(ordered_keys(&h).iter().map(|k| format!("{k}={}", show(&h[k]))).collect()))
        }
        Value::Ref(_) => format!("REF<{}>", show(&v.data().into())),
        v => {
            let byte = |b: &u8| match b {
                b' '..=b'[' | b']'..=b'~' => (*b as char).to_string(),
                b => format!("\\x{b:02x}"),
            };
            v.to_str().iter().map(byte).collect()
        }
    }
}

/// Family 1 group, name and raw value of each tag that was found, in the order of the file.
pub(super) fn tags(et: &ExifTool) -> Vec<String> {
    let mut keys: Vec<_> = et.file_order.iter().map(|(k, n)| (*n, k)).collect();
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    keys.iter().map(|(_, k)| format!("{}:{k}={}", et.get_group(*k, 1), show(&et.value[*k]))).collect()
}

/// Read a file with one function, and list the tags (without those that `SetFileType` adds).
pub(super) fn read(
    et: &mut ExifTool,
    process: fn(&mut ExifTool, &mut DirInfo) -> i64,
    data: impl Into<Str>,
) -> Vec<String> {
    let data = data.into();
    let mut dir = DirInfo::from_raf(&Raf::from_data(data.clone()));
    dir.set("TestBuff", data.slice(..data.len().min(crate::engine::filetype::TEST_LEN as usize)));
    assert_eq!(process(et, &mut dir), 1);
    let mut tags = tags(et);
    tags.retain(|t| !["File:FileType", "File:MIMEType"].iter().any(|n| t.starts_with(n)));
    tags
}
