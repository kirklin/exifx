// SPDX-License-Identifier: GPL-3.0-or-later
//! Files with a buffer like those of Perl. The buffer has the same size, and it is filled and written at the same times.
//! So other programs find the same in a file, and errors appear at the same places.

use super::descriptor::{Descriptor, ESPIPE};
use super::io::{set_errno, ENOTTY};
use super::stream;
use std::io::{self, SeekFrom};
use std::rc::Rc;

/// The size of the buffer, and of the blocks that are read and written.
const SIZE: usize = 8192;

/// When the buffer is written.
#[derive(Clone, Copy, PartialEq)]
pub enum Flush {
    /// When it is full.
    Full,
    /// After each line, because somebody is watching.
    Line,
    /// After everything that is written, like the standard error.
    Always,
}

pub struct Buffer {
    file: Rc<Descriptor>,
    /// What has been read from the file, or what is to be written.
    data: Vec<u8>,
    /// How much of it the reader has used.
    used: usize,
    /// How many bytes at the start of `data` were put back although there was no room for them. Perl has another layer for
    /// them (`:pending`), which is lost when the position changes.
    pending: usize,
    is_writing: bool,
    /// The position of the buffer in the file. A pipe has no positions, so this counts the bytes there.
    start: i64,
    flush: Flush,
    /// The system adds everything to the end of the file.
    is_append: bool,
    /// The end of the file has been reached, or an error.
    is_finished: bool,
}

impl Buffer {
    /// A buffer for a file that has just been opened. This is the reason for the values that Perl has in `$!` then.
    pub fn new(file: Rc<Descriptor>, is_append: bool) -> Buffer {
        let flush = if file.is_terminal() {
            Flush::Line
        } else {
            set_errno(ENOTTY);
            Flush::Full
        };
        let start = match file.seek(SeekFrom::Current(0)) {
            Ok(n) => n as i64,
            Err(_) => {
                if cfg!(not(windows)) {
                    set_errno(ESPIPE);
                }
                0
            }
        };
        Buffer {
            file,
            data: Vec::new(),
            used: 0,
            pending: 0,
            is_writing: false,
            start,
            flush,
            is_append,
            is_finished: false,
        }
    }

    pub fn file(&self) -> &Rc<Descriptor> {
        &self.file
    }

    /// Another buffer for this or another number of the same file.
    pub fn duplicate(&self, file: Rc<Descriptor>) -> Buffer {
        Buffer::new(file, self.is_append)
    }

    /// Write the rest, and close the file if nobody else uses it. The first error is returned.
    pub fn close(mut self) -> io::Result<()> {
        let result = self.flush();
        let file = self.file.clone();
        drop(self);
        result.and(file.close())
    }

    pub fn set_flush(&mut self, flush: Flush) {
        self.flush = flush;
    }

    pub fn when_flushed(&self) -> Flush {
        self.flush
    }

    /// Is there anything that has to be written?
    pub fn is_writing(&self) -> bool {
        self.is_writing && !self.data.is_empty()
    }

    // ---- reading -------------------------------------------------------------------------------------

    /// What has been read, but not used.
    pub fn rest(&self) -> &[u8] {
        if self.is_writing { &[] } else { &self.data[self.used..] }
    }

    pub fn advance(&mut self, n: usize) {
        self.used += n;
        if self.used >= self.pending {
            self.forget_pending();
        }
    }

    /// Remove the bytes that were put back.
    fn forget_pending(&mut self) {
        if self.pending > 0 {
            self.data.drain(..self.pending);
            self.start += self.pending as i64;
            self.used = self.used.saturating_sub(self.pending);
            self.pending = 0;
        }
    }

    /// Everything that is in the buffer, even if it has been used.
    pub fn contents(&self) -> &[u8] {
        if self.is_writing { &[] } else { &self.data }
    }

    /// Read the next block after everything has been used. Returns false at the end of the file.
    pub fn fill(&mut self) -> io::Result<bool> {
        self.flush()?;
        self.fill_after(0)
    }

    /// Read the next block while a byte is left, which can't be used without knowing the one after it.
    pub fn fill_after_rest(&mut self) -> io::Result<bool> {
        self.data.drain(..self.used);
        self.start += self.used as i64;
        self.used = 0;
        self.fill_after(self.data.len())
    }

    /// Remove what hasn't been used.
    pub fn forget_rest(&mut self) {
        self.data.truncate(self.used);
    }

    /// Read a block to this place in the buffer.
    fn fill_after(&mut self, n: usize) -> io::Result<bool> {
        if self.is_finished {
            return Ok(false);
        }
        if self.flush == Flush::Line {
            // (the user should see a question before giving the answer)
            stream::flush_lines();
        }
        self.data.resize(SIZE.max(n + 1), 0);
        let result = loop {
            match self.file.read(&mut self.data[n..]) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                result => break result,
            }
        };
        self.data.truncate(n + result.as_ref().map_or(0, |n| *n));
        match &result {
            Ok(0) => {
                self.is_finished = true;
                set_errno(0);
            }
            Ok(_) => {}
            Err(e) => self.is_finished = e.kind() != io::ErrorKind::WouldBlock,
        }
        result.map(|n| n > 0)
    }

    /// Put a byte back, which will be the next one.
    pub fn unread(&mut self, byte: u8) -> io::Result<()> {
        if self.is_writing {
            self.flush()?;
        }
        if self.data.is_empty() {
            // (Perl uses an empty buffer from its end)
            self.data.resize(SIZE, 0);
            self.used = SIZE;
            self.start -= SIZE as i64;
        }
        if self.used > 0 {
            self.used -= 1;
            self.data[self.used] = byte;
        } else {
            self.data.insert(0, byte);
            self.start -= 1;
            self.pending += 1;
        }
        Ok(())
    }

    /// Try to read again after the end of the file or an error.
    pub fn forget_end(&mut self) {
        self.is_finished = false;
    }

    // ---- writing -------------------------------------------------------------------------------------

    pub fn write(&mut self, data: &[u8]) -> io::Result<()> {
        if !self.is_writing {
            self.flush()?;
            // (what is left can't be read again)
            self.forget_data();
        }
        let lines = match self.flush {
            Flush::Line => data.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1),
            _ => 0,
        };
        let (lines, rest) = data.split_at(lines);
        let mut result = Ok(());
        if !lines.is_empty() {
            result = self.add(lines).and_then(|()| self.flush());
        }
        result = result.and(self.add(rest));
        if self.flush == Flush::Always { result.and(self.flush()) } else { result }
    }

    /// Add data to the buffer, which is written each time when it is full.
    fn add(&mut self, mut data: &[u8]) -> io::Result<()> {
        while self.data.len() + data.len() >= SIZE {
            let n = match self.data.len() {
                0 => data.len() - data.len() % SIZE,
                len => SIZE - len,
            };
            let (now, rest) = data.split_at(n);
            if self.data.is_empty() {
                // (there is no need to copy whole blocks)
                self.write_out(now)?;
            } else {
                self.data.extend_from_slice(now);
                self.flush()?;
            }
            data = rest;
        }
        self.is_writing |= !data.is_empty();
        self.data.extend_from_slice(data);
        Ok(())
    }

    fn write_out(&mut self, mut data: &[u8]) -> io::Result<()> {
        while !data.is_empty() {
            match self.file.write(data) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.start += n as i64;
                    data = &data[n..];
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn forget_data(&mut self) {
        self.start += self.used as i64;
        self.used = 0;
        self.data.clear();
        self.is_writing = false;
    }

    /// Write what is in the buffer. After an error, the rest is lost. If the file is being read, the system gets to know
    /// how much of the buffer has been used. This isn't possible for a pipe, so nothing happens there.
    pub fn flush(&mut self) -> io::Result<()> {
        if self.is_writing {
            let data = std::mem::take(&mut self.data);
            let result = self.write_out(&data);
            self.data = data;
            self.forget_data();
            return result;
        }
        self.forget_pending();
        if self.used < self.data.len() {
            let at = u64::try_from(self.start + self.used as i64);
            if at.is_err() || at.is_ok_and(|at| self.file.seek(SeekFrom::Start(at)).is_err()) {
                return Ok(());
            }
        }
        self.forget_data();
        Ok(())
    }

    // ---- positions -----------------------------------------------------------------------------------

    pub fn seek(&mut self, to: SeekFrom) -> io::Result<()> {
        self.flush()?;
        self.start = self.file.seek(to)? as i64;
        self.is_finished = false;
        Ok(())
    }

    /// The position of the next byte that is read or written. This writes the buffer if only the system knows where it will be
    /// in the file.
    pub fn tell(&mut self) -> io::Result<i64> {
        if self.is_append && self.is_writing {
            self.flush()?;
            self.start = self.file.seek(SeekFrom::Current(0)).map_or(self.start, |n| n as i64);
        }
        Ok(self.start + if self.is_writing { self.data.len() } else { self.used } as i64)
    }

    /// The standard input or an output has been replaced by another file. What has been read from the old one stays in the buffer,
    /// and positions start from zero.
    pub fn restart(&mut self) {
        self.start = 0;
        self.is_finished = false;
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // (there is nobody who could be told about an error)
        let _ = self.flush();
    }
}
