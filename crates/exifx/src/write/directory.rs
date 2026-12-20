// SPDX-License-Identifier: GPL-3.0-or-later
//! Which directories change when a file is written, and writing one of them.

use crate::data::{Kind, Node};
use crate::engine::binary::{byte_order, set_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::stack::Level;
use crate::engine::table::{table, Table};
use crate::engine::tag::TagRef;
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::pstr::index;
use crate::perl::{CodeRef, Hv, PStr, Sv};
use crate::write::new_value::{chain, NvRef, TagsById};
use md5::{Digest, Md5};

/// The parent of each directory in a type of file: a name, a list of names, or nothing for a
/// directory at the top.
#[derive(Clone, Copy)]
enum DirMap<'a> {
    Fixed(Node),
    Hash(&'a Hv),
}

impl DirMap<'_> {
    fn contains(self, name: &str) -> bool {
        match self {
            DirMap::Fixed(map) => map.lookup(name).is_some_and(Node::truthy),
            DirMap::Hash(map) => map.get(name.as_bytes()).is_some_and(Sv::truthy),
        }
    }

    /// The parent of a directory. If it can be in several directories, the others are added to
    /// `more`, in reverse order.
    fn parent(self, name: &PStr, more: &mut Vec<PStr>) -> Option<PStr> {
        let names: Vec<PStr> = match self {
            DirMap::Fixed(map) => match map.lookup(name)? {
                n if n.kind() == Kind::List => n.items().map(Node::to_pstr).collect(),
                n => return n.to_sv().defined().map(|n| n.to_pstr()),
            },
            DirMap::Hash(map) => match map.get(&name[..])? {
                Sv::Array(names) => names.borrow().iter().map(Sv::to_pstr).collect(),
                n => return n.clone().defined().map(|n| n.to_pstr()),
            },
        };
        more.extend(names.into_iter().rev());
        more.pop()
    }
}

/// Is a word (of ASCII letters) anywhere in a text? The case isn't significant.
fn has_word(text: &[u8], word: &str) -> bool {
    let is_word = |b: Option<&u8>| b.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
    text.windows(word.len()).enumerate().any(|(i, w)| {
        w.eq_ignore_ascii_case(word.as_bytes()) && !is_word(text[..i].last()) && !is_word(text.get(i + word.len()))
    })
}

/// Name of a MIE group without copy numbers: `/^MIE\d*(-[a-z]+)?\d*$/i`
fn mie_group(group: &[u8]) -> Option<PStr> {
    let digits = |s: &[u8]| s.iter().take_while(|b| b.is_ascii_digit()).count();
    let rest = group.get(3..).filter(|_| group[..3].eq_ignore_ascii_case(b"MIE"))?;
    let rest = &rest[digits(rest)..];
    let letters = rest.strip_prefix(b"-").map_or(0, |s| s.iter().take_while(|b| b.is_ascii_alphabetic()).count());
    let name = if letters > 0 { &rest[..letters + 1] } else { b"" };
    let end = &rest[name.len()..];
    (digits(end) == end.len()).then(|| [b"MIE", name].concat().into())
}

impl ExifTool {
    /// `$self->InitWriteDirs($fileType, $preferredGroup, $altGroup)`: find out which
    /// directories must be edited or created in a type of file. If there is a preferred family 0
    /// group, tags of other groups don't create a directory if they are also written there. This
    /// doesn't apply to the alternate preferred group.
    pub fn init_write_dirs(&mut self, file_type: &str, preferred: Option<&str>, alt: Option<&str>) {
        let map = pdata!("Writer.pl/dirMap").lookup(file_type);
        self.find_write_dirs(map.map(DirMap::Fixed), preferred, alt);
    }

    /// Same as [`ExifTool::init_write_dirs`] with the parent of each directory: a name, a
    /// list of names, or undef.
    pub fn init_write_dirs_map(&mut self, dirs: &Hv, preferred: Option<&str>, alt: Option<&str>) {
        self.find_write_dirs(Some(DirMap::Hash(dirs)), preferred, alt);
    }

    /// Initialize `ADD_DIRS` and `EDIT_DIRS` for all directories that need to be created or will
    /// have tags changed in them: the names of their parent directories by their name. Also
    /// initializes the `FORCE_WRITE` lookup.
    ///
    /// @perl Image::ExifTool::InitWriteDirs
    fn find_write_dirs(&mut self, map: Option<DirMap>, preferred: Option<&str>, alt: Option<&str>) {
        self.w.edit_dirs.clear();
        self.w.add_dirs.clear();
        let Some(map) = map else { return };
        // save the preferred group
        self.set("PreferredGroup", preferred);
        for tag in self.get_new_tag_info_list(None) {
            // cycle through all entries for this tag
            for nv in chain(self.get_new_value_hash(&tag, None)) {
                let is_creating = self.is_creating_dir(&nv, preferred, alt);
                self.find_write_dir(map, &nv, is_creating);
            }
        }
        // add delete groups to list of edited groups
        let deleted: Vec<PStr> = self.w.del_group.keys().filter(|g| !g.starts_with(b"-")).cloned().collect();
        for group in deleted {
            // translate necessary group 0 names, and convert XMP group 1 names
            let name = pdata!("Writer.pl/translateWriteGroup").lookup(&group).map_or(group, Node::to_pstr);
            let name = if name.starts_with(b"XMP-") { "XMP".into() } else { name };
            self.edit_dir(map, name, Vec::new(), false);
        }
        // special case to edit JFIF to get resolutions if editing EXIF information
        let has_parent = |p: &Option<PStr>| p.as_ref().is_some_and(PStr::truthy);
        if self.w.edit_dirs.get(&b"IFD0"[..]).is_some_and(has_parent) && map.contains("JFIF") {
            self.w.edit_dirs.insert("JFIF".into(), Some("IFD1".into()));
            self.w.edit_dirs.insert("APP0".into(), None);
        }
        if self.verbose() > 0 {
            let mut dirs: Vec<&PStr> = self.w.edit_dirs.keys().collect();
            dirs.sort();
            self.options.text_out.write(format!("  Editing tags in: {}\n", list_names(&dirs)).as_bytes());
        }
        if self.verbose() > 1 {
            let mut dirs: Vec<&PStr> = self.w.add_dirs.keys().collect();
            dirs.sort();
            self.options.text_out.write(format!("  Creating tags in: {}\n", list_names(&dirs)).as_bytes());
        }
    }

    /// Is the directory for a new value created (otherwise the tag is just deleted or edited)?
    fn is_creating_dir(&self, nv: &NvRef, preferred: Option<&str>, alt: Option<&str>) -> bool {
        // (2 = create tags but not new groups)
        let is_creating = nv.is_creating() && nv.is_creating.get() != Some(2);
        let Some(preferred) = preferred.filter(|g| !g.is_empty()) else { return is_creating };
        let group = self.get_group(&nv.tag, 0);
        if nv.is_creating() {
            // if another group is taking priority, only create directory if specifically adding
            // tags to this group or if this tag isn't being added to the priority group
            let is_elsewhere = nv.create_groups.borrow().borrow().contains(preferred.as_bytes());
            let is_alt = alt.is_some_and(|alt| group == alt);
            is_creating && (group == preferred || !is_elsewhere || is_alt)
        } else {
            // create this directory if any tag is preferred and has a value
            // (unless group creation is disabled via the WriteMode option)
            let mode = self.options.write_mode.to_pstr();
            nv.has_value() && group == preferred && !nv.edit_only.get() && mode.contains(&b'g')
        }
    }

    /// Add the directories for a new value to those that change.
    fn find_write_dir(&mut self, map: DirMap, nv: &NvRef, is_creating: bool) {
        // tag belongs to directory specified by WriteGroup, or by the Group0 name if WriteGroup
        // not defined
        let mut name = nv.write_group();
        // remove MIE copy number(s) if they exist
        if let Some(mie) = mie_group(&name) {
            name = mie;
        }
        let mut more = Vec::new();
        let value = nv.value.borrow().as_ref().map(|v| v.first().cloned().unwrap_or_default());
        match value {
            // allow a group name of '*' to force writing EXIF/IPTC/XMP/PNG (ForceWrite tag)
            Some(val) if name == "*" => {
                let val = if val.truthy() { val.to_pstr() } else { PStr::EMPTY };
                for group in ["EXIF", "IPTC", "XMP", "PNG", "FixBase"] {
                    if has_word(&val, group) || has_word(&val, "All") {
                        more.push(group.into());
                        if group == "FixBase" {
                            more.push("EXIF".into());
                        }
                        self.w.force_write.insert(group.into());
                    }
                }
                if more.is_empty() {
                    return;
                }
                name = more.remove(0);
            }
            // write to specific QuickTime group
            _ if name == "QuickTime" => name = self.get_group(&nv.tag, 1),
            _ => {}
        }
        self.edit_dir(map, name, more, is_creating);
    }

    /// Add a directory with all that contain it to those that change. The same is done for `more`
    /// directories.
    fn edit_dir(&mut self, map: DirMap, name: PStr, mut more: Vec<PStr>, is_creating: bool) {
        let mut next = Some(name);
        while let Some(name) = next.filter(PStr::truthy) {
            let parent = map.parent(&name, &mut more);
            if is_creating {
                self.w.add_dirs.insert(name.clone(), parent.clone());
            }
            self.w.edit_dirs.insert(name, parent.clone());
            next = parent.filter(PStr::truthy).or_else(|| (!more.is_empty()).then(|| more.remove(0)));
        }
    }

    /// `$self->GetAddDirHash($table, $parent)`: the tags of a table with a sub-directory
    /// that must be created, and those with one that must be edited (which includes the
    /// former). The default for the name of the parent directory is group 0 of the table.
    ///
    /// @perl Image::ExifTool::GetAddDirHash
    pub fn get_add_dir_hash(&mut self, table: Table, parent: Option<&PStr>) -> (TagsById, TagsById) {
        let parent = parent.filter(|p| p.truthy()).cloned().unwrap_or_else(|| table.group(0));
        let (mut add, mut edit) = (TagsById::default(), TagsById::default());
        for id in table.keys() {
            for tag in table.info_list(&id) {
                let Some(sub) = tag.sub_dir() else { continue };
                // get name for this sub directory
                // (take directory name from SubDirectory DirName if it exists, otherwise use tag
                // name for directory name and save for next time)
                let name = sub.dir_name.clone().filter(PStr::truthy).unwrap_or_else(|| {
                    let mut sub = (*sub).clone();
                    sub.dir_name = Some(tag.name());
                    tag.set_sub_dir(Some(sub));
                    tag.name()
                });
                // save this directory information if we are writing it
                if self.w.edit_dirs.get(&name).is_some_and(|p| p.as_ref() == Some(&parent)) {
                    edit.insert(id.clone(), tag.clone());
                    if self.w.adds_dir(&name) {
                        add.insert(id.clone(), tag);
                    }
                }
            }
        }
        (add, edit)
    }

    /// `$self->WriteDirectory($dirInfo, $table)`: the new data of a directory. It is empty
    /// if the directory is deleted or wasn't created, and `None` if it stays as it is.
    pub fn write_directory(&mut self, dir: &mut DirInfo, table: Table) -> Option<PStr> {
        self.write_directory_with(dir, table, None)
    }

    /// Same as [`ExifTool::write_directory`] with a specific function to write it.
    ///
    /// @perl Image::ExifTool::WriteDirectory
    pub fn write_directory_with(&mut self, dir: &mut DirInfo, table: Table, proc: Option<&CodeRef>) -> Option<PStr> {
        // set directory name from default group0 name if not done already
        let group0 = table.group(0);
        let name = dir.dir_name.clone().filter(PStr::truthy).unwrap_or_else(|| group0.clone());
        dir.dir_name = Some(name.clone());
        let old_data = dir.data_pt.clone();
        if !self.w.del_group.is_empty() && self.delete_directory(dir, &name, &group0) {
            return Some(PStr::EMPTY);
        }
        // use default proc from tag table if no proc specified
        let proc = proc.cloned().or_else(|| table.write_proc())?;
        let Some(_level) = Level::enter() else {
            self.error("Nesting of directories too deep");
            return None;
        };
        // are we rewriting a pre-existing directory?
        let has_data = old_data.as_ref().is_some_and(|d| !d.is_empty());
        let is_rewriting = dir.dir_len.is_some_and(|n| n != 0) || has_data || dir.raf.is_some();
        // copy or delete new directory as a block if specified
        if let Some(result) = self.write_block(dir, &name, old_data.as_ref(), &proc, is_rewriting) {
            return result;
        }
        if old_data.is_some() {
            if let Some(result) = self.check_duplicate(dir, &name) {
                return result;
            }
        }
        let old_name = self.dir_name.clone();
        let compression = self.get("Compression");
        let subfile = self.get("SubfileType");
        let shown = match &dir.tag_info {
            Some(tag) if name == "MakerNotes" => tag.name(),
            _ => name.clone(),
        };
        if old_name.as_ref() != Some(&shown) {
            let verb = if is_rewriting { "Rewriting" } else { "Creating" };
            self.vprint(0, format!("  {verb} {shown}\n"));
        }
        let old_order = byte_order();
        let old_changed = self.w.changed;
        self.dir_name = Some(name.clone());
        self.path.push(name);
        dir.is_writing = true;

        let new_data = self.call_write(&proc, dir, table);

        self.path.pop();
        // nothing changed if error occurred or nothing was created
        if !new_data.as_ref().is_some_and(|d| !d.is_empty() || is_rewriting) {
            self.w.changed = old_changed;
        }
        self.dir_name = old_name;
        self.set("Compression", compression);
        self.set("SubfileType", subfile);
        set_order(old_order);
        if new_data.as_ref().is_some_and(|d| d.is_empty()) {
            self.vprint(0, format!("  Deleting {shown}\n"));
        }
        if self.w.changed == old_changed {
            self.vprint(2, format!("    [nothing changed in {shown}]\n"));
        }
        new_data
    }

    /// Delete a directory if its group is deleted. True if it isn't written again. Otherwise the
    /// directory is empty if new tags are written to it.
    fn delete_directory(&mut self, dir: &mut DirInfo, name: &PStr, group0: &PStr) -> bool {
        // delete entire directory if specified
        let deleted = |g: &PStr| self.w.del_group.get(g).copied().filter(|n| *n != 0);
        let Some(flag) = deleted(group0).or_else(|| deleted(name)) else { return false };
        let is_deletable = dir.tag_info.as_ref().is_some_and(|t| t.flag("Deletable"));
        if pdata!("Writer.pl/permanentDir").lookup(group0).is_some_and(Node::truthy) && !is_deletable {
            return false;
        }
        if !self.may_delete(dir, name, group0) {
            return false;
        }
        if dir.data_pt.is_some() || dir.raf.is_some() {
            self.w.changed += 1;
            self.vprint(0, format!("  Deleting {name}\n"));
            if *name == "ICC_Profile" {
                self.warn("ICC_Profile deleted. Image colors may be affected");
            }
            // can no longer validate TIFF_END if deleting an entire IFD
            if index(name, b"IFD", 0).is_some() {
                self.delete("TIFF_END");
            }
        }
        // don't add back into the wrong location
        let parent_of = |dir: &[u8]| self.w.add_dirs.get(dir).cloned().flatten().filter(PStr::truthy);
        // (take care because EXIF directory name may be either EXIF or IFD0,
        //  but IFD0 will be the one that appears in the directory map)
        let right = parent_of(name).or_else(|| parent_of(b"IFD0").filter(|_| *name == "EXIF"));
        let Some(right) = right.filter(|_| flag == 2) else { return !dir.flag("NoDelete") };
        // also check grandparent because some routines create 2 levels in 1
        let right2 = parent_of(&right).unwrap_or_default();
        let parent = dir.parent.clone().filter(PStr::truthy);
        if parent.as_ref().is_some_and(|p| *p != right && *p != right2) {
            let parent = parent.unwrap_or_default();
            self.warn_minor(format!("Not recreating {name} in {parent} (should be in {right})"), 1);
            return true;
        }
        // prevent duplicate directories from being recreated at the same path
        let path = [&self.metadata_path()[..], name].join(&b'-').into();
        if !self.w.recreated.insert(path) {
            let place = parent.map(|p| format!(" in {p}")).unwrap_or_default();
            self.warn_minor(format!("Not recreating duplicate {name}{place}"), 1);
            return true;
        }
        // empty the directory
        dir.data_pt = Some(PStr::EMPTY);
        dir.data_len = Some(0);
        dir.dir_start = Some(0);
        dir.dir_len = Some(0);
        dir.raf = None;
        dir.base = None;
        dir.data_pos = None;
        false
    }

    /// May a directory be deleted that is part of a deleted group?
    fn may_delete(&mut self, dir: &DirInfo, name: &PStr, group0: &PStr) -> bool {
        if dir.flag("Permanent") {
            self.warn(format!("Not deleting permanent {name} directory"));
            return false;
        }
        // (allow non-permanent MakerNote directories to be deleted, ie. NikonCapture)
        let is_permanent = dir.tag_info.as_ref().and_then(|t| t.permanent()).is_none_or(|p| p != 0);
        let in_exif_ifd = dir.parent.as_ref().is_some_and(|p| *p == "ExifIFD");
        let group = [group0, name].into_iter().zip([true, false]).find(|(g, is_group0)| match &g[..] {
            b"MakerNotes" => true,
            b"IFD0" | b"ExifIFD" => !is_group0,
            _ => false,
        });
        let raw = self.is_raw_type();
        // allow MakerNotes to be deleted from ExifIFD of CR3 file
        if let Some((group, _)) = group.filter(|_| raw != 0 && is_permanent && !(raw == 2 && in_exif_ifd)) {
            self.warn_minor(format!("Can't delete {group} from {}", self.str("FileType")), 1);
            return false;
        }
        if pdata!("Writer.pl/blockExifTypes").lookup(&self.file_type).is_some_and(Node::truthy) {
            return true;
        }
        // restrict delete logic to prevent entire tiff image from being killed
        // (don't allow IFD0 to be deleted, and delete only ExifIFD if EXIF specified)
        match &self.file_type[..] {
            b"PSD" => *group0 != "Photoshop", // don't delete Photoshop directories from PSD image
            b"EPS" | b"PS" => true,           // allow anything to be deleted from PostScript files
            _ if *name == "IFD0" => {
                if self.w.deletes("IFD0") {
                    let kind = if self.tiff_type.truthy() { &self.tiff_type } else { &self.file_type };
                    self.warn_minor(format!("Can't delete IFD0 from {kind}"), 1);
                }
                false
            }
            _ => !(*group0 == "EXIF" && self.w.deletes("EXIF")) || self.w.deletes(name) || *name == "ExifIFD",
        }
    }

    /// Copy or delete a directory as a block if there is a new value for the entire block.
    fn write_block(
        &mut self,
        dir: &mut DirInfo,
        name: &PStr,
        old_data: Option<&PStr>,
        proc: &CodeRef,
        is_rewriting: bool,
    ) -> Option<Option<PStr>> {
        let name = if *name == "IFD0" { PStr::from("EXIF") } else { name.clone() };
        let tag = table("Extra").info(&name).or_else(|| dir.tag_info.clone())?;
        let nv = self.get_new_value_hash(&tag, None)?;
        if self.is_overwriting(&nv, None) == 0 || (nv.create_only.get() && is_rewriting) {
            return None;
        }
        // protect against writing EXIF to wrong file types, etc
        if name == "EXIF" {
            if !pdata!("Writer.pl/blockExifTypes").lookup(&self.file_type).is_some_and(Node::truthy) {
                self.warn(format!("Can't write EXIF as a block to {} file", self.file_type));
                return None;
            }
            // this can happen if we call WriteDirectory for an EXIF directory without going
            // through WriteTIFF as the WriteProc (which happens if conditionally replacing
            // the EXIF block and the condition fails), but we never want to do a block write
            // in this case because the EXIF block would end up with two TIFF headers
            if proc.name() != "Image::ExifTool::WriteTIFF" {
                return None;
            }
        }
        if self.is_overwriting(&nv, Some(&Sv::str(old_data.cloned().unwrap_or_default()))) == 0 {
            return None;
        }
        let new = self.get_new_value(&nv).map(|v| v.data()).filter(|v| !v.is_empty());
        let mut new = match new {
            Some(new) => {
                self.vprint(0, format!("  Writing {name} as a block\n"));
                add_tiff_header(&tag, new)
            }
            None => {
                if old_data.is_none() && dir.raf.is_none() {
                    return Some(Some(PStr::EMPTY)); // nothing to do if block never existed
                }
                // don't allow MakerNotes to be removed from RAW files, but allow MakerNotes to be
                // deleted from ExifIFD of CR3 image (shouldn't be there)
                let raw = self.is_raw_type();
                let in_exif_ifd = dir.parent.as_ref().is_some_and(|p| *p == "ExifIFD");
                if name == "MakerNotes" && raw != 0 && !(raw == 2 && in_exif_ifd) {
                    self.warn_minor(format!("Can't delete MakerNotes from {}", self.str("FileType")), 1);
                    return Some(None);
                }
                self.vprint(0, format!("  Deleting {name} as a block\n"));
                PStr::EMPTY
            }
        };
        dir.set("BlockWrite", 1); // set flag indicating we did a block write
        // pad if necessary and calculate NewIPTCDigest when writing IPTC
        if name == "IPTC" {
            if dir.parent.as_ref().is_some_and(|p| *p == "IFD0") && new.len() % 4 != 0 {
                let mut padded = new.to_vec();
                padded.resize(new.len().next_multiple_of(4), 0);
                new = padded.into();
            }
            self.set("NewIPTCDigest", Sv::bin(Md5::digest(&new).to_vec()));
        }
        self.w.changed += 1;
        Some(Some(new))
    }

    /// Guard against writing the same directory twice.
    fn check_duplicate(&mut self, dir: &DirInfo, name: &PStr) -> Option<Option<PStr>> {
        let (Some(start), Some(pos)) = (dir.dir_start, dir.data_pos) else { return None };
        if dir.flag("NoRefTest") {
            return None;
        }
        let addr = [pos, dir.base(), self.base].iter().fold(start, |a, b| a.wrapping_add(*b));
        // (Phase One P25 IIQ files have ICC_Profile duplicated in IFD0 and IFD1)
        let is_allowed = *name == "ICC_Profile" && self.tiff_type == "IIQ";
        let previous = self.processed.get(&addr).filter(|p| p.truthy() && !is_allowed).cloned();
        let Some(previous) = previous else {
            self.processed.insert(addr, name.clone());
            return None;
        };
        if dir.dir_len == Some(0) && *name != previous {
            // it is hypothetically possible to have 2 different directories with the same address
            // if one has a length of zero
            return None;
        }
        if self.error_minor(format!("{name} pointer references previous {previous} directory"), true) {
            return Some(None);
        }
        self.warn(format!("Deleting duplicate {name} directory"));
        self.vprint(0, format!("  Deleting {name}\n"));
        // delete the duplicate directory (don't recreate it when writing new tags to prevent
        // propagating a duplicate IFD in cases like when the same ExifIFD exists in both IFD0 and
        // IFD1)
        Some(Some(PStr::EMPTY))
    }
}

/// The names with a space after each of them.
fn list_names(names: &[&PStr]) -> String {
    names.iter().map(|n| format!("{n} ")).collect()
}

/// Add back the TIFF header when writing MakerNoteCanon to CMT3 in CR3 images.
fn add_tiff_header(tag: &TagRef, data: PStr) -> PStr {
    if tag.name() != "MakerNoteCanon" || tag.id().to_pstr() != "CMT3" || tag.table() != Some(table("Canon::uuid")) {
        return data;
    }
    let header: &[u8] = if data.first() == Some(&0) { b"MM\0\x2a\0\0\0\x08" } else { b"II\x2a\0\x08\0\0\0" };
    [header, &data].concat().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_groups() {
        assert!(has_word(b"exif,xmp", "XMP") && has_word(b"All", "All") && has_word(b"a all.", "All"));
        assert!(!has_word(b"exif2", "EXIF") && !has_word(b"_exif", "EXIF") && !has_word(b"", "All"));
        let mie = |g: &str| mie_group(g.as_bytes()).map(|g| g.to_string());
        assert_eq!(mie("MIE"), Some("MIE".into()));
        assert_eq!(mie("MIE2-Doc"), Some("MIE-Doc".into()));
        assert_eq!(mie("mie-camera12"), Some("MIE-camera".into()));
        assert_eq!(mie("MIE1-"), None);
        assert_eq!(mie("MIE-a-b"), None);
        assert_eq!(mie("XMP"), None);
    }
}
