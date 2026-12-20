// SPDX-License-Identifier: GPL-3.0-or-later
//! Large blocks of image data, which are copied after the metadata has been rewritten
//! instead of being loaded into memory.

use super::fixup::FixupRef;
use super::writer::{copy_block, CopyError};
use crate::engine::out::OutFile;
use crate::engine::ExifTool;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A block of data to copy from the original file (`[$pos, $size, $pad, $entry, $subFix]`).
#[derive(Default)]
pub struct ImageBlock {
    /// Position in the original file.
    pub pos: i64,
    /// Number of bytes to copy.
    pub size: i64,
    /// Number of null bytes to add at the end.
    pub pad: i64,
    /// The data can't be read because its size isn't a whole number.
    pub is_unreadable: bool,
    /// Position of the directory entry in the new data if the block is the value of a tag.
    pub entry: Cell<Option<i64>>,
    /// Offsets of this block (and those that follow) in a sub-IFD.
    pub fixup: RefCell<Option<FixupRef>>,
    /// `BlockLen`: where the sub-IFD expects the block, relative to its own start.
    pub expected: Cell<Option<i64>>,
}

/// Shared by the directories that contain each other.
pub type BlockRef = Rc<ImageBlock>;

impl ImageBlock {
    pub fn new(pos: i64, size: i64, pad: i64) -> BlockRef {
        Rc::new(ImageBlock { pos, size, pad, ..ImageBlock::default() })
    }

    /// A block with an impossible size, which gives an error when it is copied.
    pub fn unreadable(pos: i64, size: i64, pad: i64) -> BlockRef {
        Rc::new(ImageBlock { pos, size, pad, is_unreadable: true, ..ImageBlock::default() })
    }

    /// Size in the new file.
    pub fn total(&self) -> i64 {
        self.size + self.pad
    }
}

/// `$$dirInfo{ImageData}`: whether the blocks of an IFD may be copied later. The writer of
/// the IFD replaces this by the list of blocks if there are any.
#[derive(Clone, Default)]
pub enum ImageData {
    /// Everything must be part of the new directory.
    #[default]
    None,
    /// "Main": this is the first IFD of a file.
    Main,
    /// "SubIFD": this is a sub-directory of the first IFD.
    SubIfd,
    Blocks(Vec<BlockRef>),
}

impl ImageData {
    /// `if ($$dirInfo{ImageData})`
    pub fn is_set(&self) -> bool {
        !matches!(self, ImageData::None)
    }

    /// The blocks to copy (`ref $$dirInfo{ImageData}`).
    pub fn blocks(&self) -> Option<&[BlockRef]> {
        match self {
            ImageData::Blocks(b) => Some(b),
            _ => None,
        }
    }
}

impl ExifTool {
    /// `$self->CopyImageData($blocks, $outfile)`: copy blocks from the original file. False
    /// if there was an error.
    ///
    /// @perl Image::ExifTool::CopyImageData
    pub fn copy_image_data(&mut self, blocks: &[BlockRef], out: &OutFile) -> bool {
        if !blocks.is_empty() {
            self.vprint(0, format!("  Copying {} image data blocks\n", blocks.len()));
        }
        let Some(raf) = self.raf.clone() else { return false };
        let failed = blocks.iter().find_map(|b| {
            if !raf.seek(b.pos, 0) {
                return Some("read");
            }
            // (null bytes are added even if there was an error)
            let is_readable = !b.is_unreadable || b.size <= 0;
            let copied = if is_readable { copy_block(&raf, out, b.size) } else { Err(CopyError::Read) };
            if b.pad > 0 && !out.write(vec![0; b.pad as usize]) {
                return Some("writ");
            }
            match copied {
                Ok(()) => None,
                Err(CopyError::Read) => Some("read"),
                Err(CopyError::Write) => Some("writ"),
            }
        });
        if let Some(what) = failed {
            self.error(format!("Error {what}ing image data"));
        }
        failed.is_none()
    }
}
