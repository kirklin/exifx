// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WritePhotoshop.pl`: writing Photoshop image resource blocks (IRB).

use crate::engine::binary::{get16u, get32u, get8u, set16, set32, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{get_tag_table, table, Table};
use crate::engine::tag::{TagId, TagRef};
use crate::engine::ExifTool;
use crate::perl::{self, num, PStr, Sv};
use crate::rx;
use crate::write::writer::TagsById;
use std::rc::Rc;

/// Types of resources that may be found.
const TYPES: [&[u8]; 5] = [b"8BIM", b"PHUT", b"DCSR", b"AgHg", b"MeSa"];

/// IDs of the resources with IPTC and XMP.
const IPTC_DATA: i64 = 0x0404;
const XMP: i64 = 0x0424;

/// Strip the resource name from a value, and prepare it for writing. `name` is the padded
/// pascal string of the resource. Both are changed if necessary.
///
/// @perl Image::ExifTool::Photoshop::SetResourceName
fn set_resource_name(info: &TagRef, name: &mut PStr, val: &mut PStr) {
    let Some(set_name) = info.str("SetResourceName") else { return };
    // extract resource name from value
    let new = if let Some(m) = rx!(r".*/#(.{0,255})#/$"; "s").captures(val) {
        let new = m.pstr(1);
        // strip name from value
        *val = val.substr(0, -4 - new.len() as i64);
        new
    } else if set_name == "1" {
        return; // use old name
    } else {
        set_name
    };
    // convert to padded pascal string
    let mut text = [&[new.len() as u8][..], &new].concat();
    if text.len() & 1 != 0 {
        text.push(0);
    }
    *name = text.into();
}

/// A resource of the old data.
struct Resource {
    kind: PStr,
    tag: i64,
    /// Padded pascal string
    name: PStr,
    /// Position and size of the value. (The size is missing if the data is shorter than it should be.)
    start: i64,
    size: Option<i64>,
}

impl Resource {
    // Format: 0) Type, 4 bytes - '8BIM' (or the rare 'PHUT', 'DCSR', 'AgHg' or 'MeSa')
    //         1) TagID,2 bytes
    //         2) Name, pascal string padded to even no. bytes
    //         3) Size, 4 bytes - N
    //         4) Data, N bytes
    fn read(data: &PStr, pos: i64, end: i64) -> Result<Resource, String> {
        if pos > data.len() as i64 {
            // (the data is shorter than it should be)
            perl::warn("substr outside of string");
            num::warn_undef_var("$type", "pattern match (m//)");
        }
        let kind = data.substr(pos, 4);
        if !TYPES.contains(&&kind[..]) {
            return Err("Bad Photoshop IRB resource".into());
        }
        // get resource block name (pascal string padded to an even # of bytes)
        let name_len = (get8u(data, pos + 6) + 2) & !1;
        let start = pos + name_len + 10;
        if start > end {
            return Err("Bad APP13 resource block".into());
        }
        let size = (start <= data.len() as i64).then(|| get32u(data, pos + 6 + name_len));
        if let Some(size) = size.filter(|size| size + start > end) {
            return Err(format!("Bad APP13 resource data size {size}"));
        }
        if size.is_none() {
            num::warn_undef_var("$size", "addition (+)");
        }
        Ok(Resource { kind, tag: get16u(data, pos + 4), name: data.substr(pos + 6, name_len), start, size })
    }

    fn is_8bim(&self) -> bool {
        self.kind == "8BIM"
    }

    /// The old value, with the messages of Perl if it is missing.
    fn value(&self, data: &PStr) -> PStr {
        if self.size.is_none() {
            num::warn_undef_var("$size", "substr");
            perl::warn("substr outside of string");
        }
        data.substr(self.start, self.size.unwrap_or(0))
    }
}

/// The new data and what must still be written.
struct Editor {
    table: Table,
    /// Name of the directory
    name: Option<PStr>,
    /// `$iptcDigestInfo`: definition of IPTCDigest
    digest_info: Option<TagRef>,
    /// Tags with a new value, and those with a sub-directory to create or to edit
    new_tags: TagsById,
    add_dirs: TagsById,
    edit_dirs: TagsById,
    /// New data, or `None` if the old data is bad
    out: Option<Vec<u8>>,
}

impl Editor {
    /// Is this the definition of IPTCDigest?
    fn is_digest(&self, info: &TagRef) -> bool {
        self.digest_info.as_ref().is_some_and(|d| Rc::ptr_eq(d, info))
    }

    /// Write a resource, padded to an even number of bytes.
    fn write(&mut self, kind: &[u8], tag: i64, name: &[u8], val: &[u8]) {
        let out = self.out.get_or_insert_default();
        out.extend_from_slice(kind);
        out.extend(set16(tag));
        out.extend_from_slice(name);
        out.extend(set32(val.len() as i64));
        out.extend_from_slice(val);
        if val.len() & 1 != 0 {
            out.push(0); // must null pad to even byte
        }
    }

    /// Rewrite an existing resource with a new value. `None` if it is deleted.
    fn replace(&mut self, et: &mut ExifTool, old: &mut Resource, value: PStr, info: &TagRef) -> Option<PStr> {
        let nv = et.get_new_value_hash(info, None)?;
        // check to see if we are overwriting this tag
        let is_digest = self.is_digest(info);
        let mut is_overwriting = et.is_overwriting(&nv, Some(&Sv::str(value.clone()))) != 0;
        // handle special 'new' and 'old' values for IPTCDigest
        if !is_overwriting && is_digest {
            let deleted = nv.del_value.borrow();
            let deletes = |name: &str, member: &str| {
                let digest = et.get(member).defined();
                deleted.iter().flatten().any(|v| v.data() == *name) && digest.is_some_and(|d| d.data() == value)
            };
            is_overwriting = deletes("new", "NewIPTCDigest") || deletes("old", "OldIPTCDigest");
        }
        if !is_overwriting {
            return Some(value);
        }
        et.verbose_value(format!("- Photoshop:{}", info.name()), &Sv::str(value), "");
        et.w.changed += 1;
        // handle IPTCDigest specially because we want to write it last
        // so the new IPTC digest will be known
        if is_digest {
            self.new_tags.insert(TagId::Int(old.tag), info.clone()); // add later
            return None;
        }
        let mut value = et.get_new_value(&nv)?.data();
        // set resource name if necessary
        set_resource_name(info, &mut old.name, &mut value);
        et.verbose_value(format!("+ Photoshop:{}", info.name()), &Sv::str(value.clone()), "");
        Some(value)
    }

    /// Definition of a resource whose sub-directory should be edited.
    fn sub_dir_info(&self, et: &mut ExifTool, tag: i64) -> Option<TagRef> {
        if let Some(info) = self.edit_dirs.get(&TagId::Int(tag)) {
            return Some(info.clone());
        }
        // process subdirectory anyway if writable (except EXIF to avoid recursion)
        // --> this allows IPTC to be processed if found here in TIFF images
        // (but allow EXIF to be written in PSD files if XMP or IPTC tags are
        //  being written because I have seen cases of XMP in PSD-EXIFInfo-IFD0
        //  and IPTC in PSD-EXIFInfo-IFD0-IPTC, see forum10768 and forum13198)
        let info = et.get_tag_info(self.table, tag)?;
        let name = info.sub_dir()?.tag_table.clone()?;
        let edits = |id: i64| self.edit_dirs.contains_key(&TagId::Int(id));
        if name == "Image::ExifTool::Exif::Main" && !(et.file_type == "PSD" && (edits(IPTC_DATA) || edits(XMP))) {
            return None;
        }
        get_tag_table(&name)?.write_proc().map(|_| info)
    }

    /// Rewrite tags in the old directory, deleting ones as necessary. (The Photoshop
    /// directory entries aren't in any particular order.)
    fn rewrite(&mut self, et: &mut ExifTool, data: &PStr, start: i64, len: i64) -> Result<(), String> {
        let end = start + len;
        let mut pos = start;
        // (as in ExifTool, a resource with another type than '8BIM' has the definition of the
        //  resource before it)
        let mut info: Option<TagRef> = None;
        while pos + 8 < end {
            // each entry must be on same even byte boundary as directory start
            pos += (pos ^ start) & 1;
            let mut old = Resource::read(data, pos, end)?;
            pos = old.start + old.size.unwrap_or(0);
            let new = if old.is_8bim() { self.new_tags.shift_remove(&TagId::Int(old.tag)) } else { None };
            let value = if let Some(new) = new {
                info = Some(new.clone());
                let value = old.value(data);
                self.replace(et, &mut old, value, &new)
            } else {
                if old.is_8bim() {
                    info = self.sub_dir_info(et, old.tag);
                }
                let mut new = None;
                if let Some(info) = info.as_ref().filter(|t| t.sub_dir().is_some()) {
                    self.add_dirs.shift_remove(&TagId::Int(old.tag));
                    let sub = DirInfo {
                        data_pt: Some(data.clone()),
                        dir_start: Some(old.start),
                        data_len: Some(len),
                        dir_len: old.size,
                        ..DirInfo::default()
                    };
                    new = self.write_sub_dir(et, sub, info);
                    if let Some(new) = new.as_mut().filter(|v| !v.is_empty()) {
                        set_resource_name(info, &mut old.name, new);
                    }
                }
                match new {
                    Some(new) => Some(new).filter(|v| !v.is_empty()), // (or remove subdirectory entry)
                    None => {
                        let value = old.value(data);
                        if old.size.is_none() {
                            num::warn_undef_var("$_[1]", "pack");
                            num::warn_undef_var("$value", "concatenation (.) or string");
                            num::warn_undef_var("$newSize", "bitwise and (&)");
                        }
                        Some(value) // rewrite old directory
                    }
                }
            };
            if let Some(value) = value {
                // write this directory entry
                self.write(&old.kind, old.tag, &old.name, &value);
            }
            if old.size.is_none() {
                num::warn_undef_var("$size", "addition (+)");
            }
        }
        Ok(())
    }

    /// Write any remaining entries we didn't find in the old directory.
    fn write_rest(&mut self, et: &mut ExifTool) {
        // (might as well write them in numerical tag order)
        let ids = self.new_tags.keys().chain(self.add_dirs.keys());
        let mut tags_left: Vec<i64> = ids.filter_map(|id| id.as_int()).collect();
        tags_left.sort_unstable();
        for tag in tags_left {
            let id = TagId::Int(tag);
            let mut name = PStr::from("\0\0");
            let (info, value) = if let Some(info) = self.new_tags.get(&id).cloned() {
                let value = self.new_value(et, &info);
                if let Some(value) = &value {
                    et.verbose_value(format!("+ Photoshop:{}", info.name()), &Sv::str(value.clone()), "");
                    et.w.changed += 1;
                }
                (info, value)
            } else if let Some(info) = self.add_dirs.get(&id).cloned() {
                // create new directory
                let value = self.write_sub_dir(et, DirInfo::default(), &info).filter(|v| v.truthy());
                (info, value)
            } else {
                continue;
            };
            let Some(mut value) = value else { continue };
            // set resource name if necessary
            set_resource_name(&info, &mut name, &mut value);
            // write the new directory entry
            self.write(b"8BIM", tag, &name, &value);
            et.w.changed += 1;
        }
    }

    /// Value of a tag to create. `None` if it is deleted, or shouldn't be added.
    fn new_value(&self, et: &mut ExifTool, info: &TagRef) -> Option<PStr> {
        let nv = et.get_new_value_hash(info, None)?;
        let value = et.get_new_value(&nv)?.data();
        // handle new IPTCDigest value specially
        if self.is_digest(info) {
            // (we already know we want to create this tag)
            return match &value[..] {
                b"new" => et.get("NewIPTCDigest").defined().map(|d| d.data()),
                b"old" => et.get("OldIPTCDigest").defined().map(|d| d.data()),
                _ => Some(value),
            };
        }
        // don't add this tag unless specified
        nv.is_creating().then_some(value)
    }

    /// Write the sub-directory of a tag.
    fn write_sub_dir(&self, et: &mut ExifTool, dir: DirInfo, info: &TagRef) -> Option<PStr> {
        let sub = info.sub_dir()?;
        let tags = get_tag_table(sub.tag_table.as_ref()?)?;
        let mut dir = DirInfo { parent: self.name.clone(), ..dir };
        et.write_directory_with(&mut dir, tags, sub.write_proc.as_ref())
    }
}

/// Write Photoshop IRB resources. The result may be empty if there is no Photoshop data.
///
/// @perl Image::ExifTool::Photoshop::WritePhotoshop
pub fn write_photoshop(et: &mut ExifTool, dir: &mut DirInfo, main: Table) -> Option<PStr> {
    let data = dir.data();
    let start = dir.start();
    let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(data.len() as i64 - start);
    // make a hash of new tag info, keyed on tagID
    let new_tags = et.get_new_tag_info_hash(&[main]);
    let (add_dirs, edit_dirs) = et.get_add_dir_hash(main, None);
    let mut editor = Editor {
        table: main,
        name: dir.dir_name.clone(),
        digest_info: table("Photoshop::Main").info(0x0425),
        new_tags,
        add_dirs,
        edit_dirs,
        out: Some(Vec::new()),
    };
    set_order(Order::Big); // Photoshop is always big-endian
    if let Err(msg) = editor.rewrite(et, &data, start, len) {
        et.error(msg);
        editor.out = None;
    }
    editor.write_rest(et);
    editor.out.map(PStr::from)
}

crate::subs! { "Image::ExifTool::Photoshop" =>
    Write WritePhotoshop = write_photoshop;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taginfo;

    #[test]
    fn resource_names() {
        let set = |default: &str, val: &[u8]| {
            let info = taginfo! { "Name" => "Test", "SetResourceName" => default }.into_ref();
            let (mut name, mut val) = (PStr::from("\x03old"), PStr::from(val));
            set_resource_name(&info, &mut name, &mut val);
            (name.to_text().into_owned(), val.to_text().into_owned())
        };
        let text = |name: &str, val: &str| (name.to_owned(), val.to_owned());
        assert_eq!(set("1", b"VALUE/#name#/"), text("\x04name\0", "VALUE"));
        assert_eq!(set("1", b"a/#b#/c/#de#/"), text("\x02de\0", "a/#b#/c"));
        assert_eq!(set("1", b"VALUE/#N#/\n"), text("\x01N", "VALUE/"));
        assert_eq!(set("1", b"VALUE"), text("\x03old", "VALUE"));
        assert_eq!(set("ab", b"VALUE"), text("\x02ab\0", "VALUE"));
        assert_eq!(set("Default", b"/##/"), text("\0\0", ""));
    }

    #[test]
    fn resources() {
        let data = PStr::from(b"8BIM\x04\x04\x03abc\0\0\0\x02xy8BIM\x04\x05\0\0\0\0\0\x03xy");
        let read = |pos, end| Resource::read(&data, pos, end).map(|r| (r.tag, r.name, r.start, r.size));
        assert_eq!(read(0, 32), Ok((0x0404, "\x03abc".into(), 14, Some(2))));
        assert_eq!(read(16, 30), Err("Bad APP13 resource data size 3".into()));
        assert_eq!(read(16, 27), Err("Bad APP13 resource block".into()));
        assert_eq!(read(1, 32), Err("Bad Photoshop IRB resource".into()));
    }
}
