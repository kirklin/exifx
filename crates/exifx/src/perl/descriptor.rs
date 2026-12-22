// SPDX-License-Identifier: GPL-3.0-or-later
//! Open files of the system with their numbers. Those from 0 to 2 are the standard input and outputs of this program, and
//! of each program that it starts.

use super::programs::Process;
use crate::engine::files::{error_from, EBADF};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, IsTerminal, Read, Seek, SeekFrom, Write};
use std::rc::{Rc, Weak};

/// The number of the standard error. Programs that are started can use the files up to this one.
pub const LAST_STANDARD: i32 = 2;

/// An open file of the system, which may be used by more than one handle.
pub struct Descriptor {
    number: i32,
    /// This is missing for the standard input and outputs, and for files that were open when the program was started. They
    /// aren't closed when the last handle for them is gone, but only by `close`.
    file: Option<File>,
    /// The program at the other end of a pipe.
    child: RefCell<Option<Process>>,
    /// The start of a character that can't be shown on the screen yet.
    #[cfg(windows)]
    rest: RefCell<Vec<u8>>,
}

thread_local! {
    /// The open files by their numbers.
    static OPEN: RefCell<FxHashMap<i32, Weak<Descriptor>>> = RefCell::default();
}

impl Descriptor {
    fn register(number: i32, file: Option<File>) -> Rc<Descriptor> {
        let descriptor = Rc::new(Descriptor {
            number,
            file,
            child: RefCell::default(),
            #[cfg(windows)]
            rest: RefCell::default(),
        });
        OPEN.with_borrow_mut(|open| open.insert(number, Rc::downgrade(&descriptor)));
        descriptor
    }

    /// A file that has just been opened. It is used in place of the standard input or an output if this was closed before.
    pub fn new(file: File) -> Rc<Descriptor> {
        let number = system::number_of(&file);
        let file = if number <= LAST_STANDARD {
            system::make_standard(file, number);
            None
        } else {
            Some(file)
        };
        Descriptor::register(number, file)
    }

    /// The file that is open with this number.
    pub fn with_number(number: i32) -> io::Result<Rc<Descriptor>> {
        match Descriptor::find(number) {
            Some(descriptor) => Ok(descriptor),
            None => system::borrow(number).map(|_| Descriptor::register(number, None)),
        }
    }

    fn find(number: i32) -> Option<Rc<Descriptor>> {
        OPEN.with_borrow(|open| open.get(&number).and_then(Weak::upgrade))
    }

    pub fn number(&self) -> i32 {
        self.number
    }

    /// Do something with the file of the system.
    pub fn with_file<T>(&self, f: impl FnOnce(&File) -> io::Result<T>) -> io::Result<T> {
        match &self.file {
            Some(file) => f(file),
            None => f(&*system::borrow(self.number)?),
        }
    }

    /// Another number for the same open file, which is the lowest that is free.
    pub fn duplicate(&self) -> io::Result<Rc<Descriptor>> {
        self.with_file(system::duplicate).map(Descriptor::new)
    }

    /// Use another file for this number (0 to 2) from now on. Programs that are started do this, too.
    pub fn replace(&self, other: &Descriptor) -> io::Result<()> {
        other.with_file(|file| system::replace(self.number, file))?;
        self.child.replace(other.child.take());
        Ok(())
    }

    /// Stop using the file. It is closed if no other handle needs it.
    pub fn close(self: Rc<Self>) -> io::Result<()> {
        match Rc::try_unwrap(self) {
            Ok(Descriptor { file: Some(file), .. }) => system::close(file),
            Ok(Descriptor { number, .. }) => system::close_number(number),
            Err(_) => Ok(()),
        }
    }

    /// The program at the other end of a pipe.
    pub fn set_child(&self, child: Process) {
        self.child.replace(Some(child));
    }

    pub fn take_child(&self) -> Option<Process> {
        self.child.take()
    }

    pub fn is_terminal(&self) -> bool {
        self.with_file(|file| Ok(file.is_terminal())).unwrap_or(false)
    }

    /// Does the standard library read this file? Its buffer may have something that the rest of a program, which uses
    /// this library, has left there.
    fn is_standard_input(&self) -> bool {
        self.number == 0 && self.file.is_none() && (cfg!(not(windows)) || self.is_terminal())
    }

    /// The buffer must be large enough for all that the standard library reads at once (8192 bytes), so that nothing is left in its own buffer.
    pub fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.is_standard_input() {
            let n = io::stdin().lock().read(buffer)?;
            // (it doesn't tell if the file isn't open)
            return if n == 0 { system::check_input().map(|()| 0) } else { Ok(n) };
        }
        self.with_file(|mut file| file.read(buffer))
    }

    /// Read what is there now, up to so many bytes, without any buffer.
    pub fn read_directly(&self, n: usize) -> io::Result<Vec<u8>> {
        let mut data = vec![0; n.min(1 << 30)];
        let n = if cfg!(windows) && self.is_standard_input() {
            self.read(&mut data)?
        } else {
            self.with_file(|mut file| file.read(&mut data))?
        };
        data.truncate(n);
        data.shrink_to_fit();
        Ok(data)
    }

    pub fn write(&self, data: &[u8]) -> io::Result<usize> {
        if self.number == 1 {
            // (what the rest of the program has printed comes first)
            let _ = io::stdout().flush();
        }
        #[cfg(windows)]
        if self.file.is_none() && self.number > 0 && self.is_terminal() {
            return self.show(data).map(|()| data.len());
        }
        self.with_file(|mut file| file.write(data))
    }

    /// Write to the screen. The standard library shows only UTF-8 there. Windows shows everything else in the character
    /// set of the console.
    #[cfg(windows)]
    fn show(&self, data: &[u8]) -> io::Result<()> {
        let write = |text: &[u8]| {
            if self.number == 1 { io::stdout().write_all(text).and_then(|()| io::stdout().flush()) } else { io::stderr().write_all(text) }
        };
        let mut text = self.rest.take();
        text.extend_from_slice(data);
        match std::str::from_utf8(&text) {
            Ok(_) => write(&text),
            Err(e) if e.error_len().is_none() => {
                self.rest.replace(text.split_off(e.valid_up_to()));
                write(&text)
            }
            Err(_) => self.with_file(|mut file| file.write_all(&text)),
        }
    }

    /// The new position in the file. A pipe has none.
    pub fn seek(&self, to: SeekFrom) -> io::Result<u64> {
        self.with_file(|mut file| if system::can_seek(file) { file.seek(to) } else { Err(error_from(ESPIPE)) })
    }
}

/// Use this file as the standard input (0) or an output from now on.
pub fn replace_standard(number: i32, file: &File) -> io::Result<()> {
    system::replace(number, file)
}

/// The error of the system for a pipe that is used like a file.
pub const ESPIPE: i32 = 29;

#[cfg(unix)]
mod system {
    use super::*;
    use std::mem::ManuallyDrop;
    use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};

    fn result(n: libc::c_int) -> io::Result<libc::c_int> {
        if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n) }
    }

    pub fn number_of(file: &File) -> i32 {
        file.as_raw_fd()
    }

    /// Let other programs use the file, too.
    pub fn make_standard(file: File, number: i32) {
        let _ = file.into_raw_fd();
        // SAFETY: this doesn't use memory
        unsafe { libc::fcntl(number, libc::F_SETFD, 0) };
    }

    /// A file that isn't closed by the caller.
    pub fn borrow(number: i32) -> io::Result<ManuallyDrop<File>> {
        // SAFETY: the file is open, and stays open
        unsafe {
            result(libc::fcntl(number, libc::F_GETFD))?;
            Ok(ManuallyDrop::new(File::from_raw_fd(number)))
        }
    }

    pub fn duplicate(file: &File) -> io::Result<File> {
        // SAFETY: the new number belongs to nobody else
        unsafe { result(libc::fcntl(file.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0)).map(|n| File::from_raw_fd(n)) }
    }

    pub fn replace(number: i32, file: &File) -> io::Result<()> {
        // SAFETY: this doesn't use memory, and nobody owns the files from 0 to 2
        result(unsafe { libc::dup2(file.as_raw_fd(), number) }).map(drop)
    }

    pub fn close(file: File) -> io::Result<()> {
        close_number(file.into_raw_fd())
    }

    pub fn close_number(number: i32) -> io::Result<()> {
        // SAFETY: nobody uses the file after this
        result(unsafe { libc::close(number) }).map(drop)
    }

    /// Can the standard input be read?
    pub fn check_input() -> io::Result<()> {
        // SAFETY: this doesn't use memory
        let flags = result(unsafe { libc::fcntl(0, libc::F_GETFL) })?;
        if flags & libc::O_ACCMODE == libc::O_WRONLY { Err(error_from(EBADF)) } else { Ok(()) }
    }

    pub fn can_seek(_: &File) -> bool {
        true // (or there is an error)
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::ffi::c_void;
    use std::mem::ManuallyDrop;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle};
    use std::sync::atomic::{AtomicU32, Ordering};

    type Handle = *mut c_void;

    unsafe extern "system" {
        fn GetStdHandle(number: u32) -> Handle;
        fn SetStdHandle(number: u32, handle: Handle) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
        fn GetFileType(handle: Handle) -> u32;
    }

    /// The standard input and outputs that have been closed, by their bits.
    static CLOSED: AtomicU32 = AtomicU32::new(0);

    /// The number for this in the functions of Windows.
    fn id(number: i32) -> u32 {
        (-10 - number) as u32
    }

    /// The lowest number that is free. Windows has none itself.
    pub fn number_of(_: &File) -> i32 {
        let is_free = |n: &i32| match n {
            0..=LAST_STANDARD => CLOSED.load(Ordering::Relaxed) & 1 << n != 0,
            n => Descriptor::find(*n).is_none(),
        };
        (0..).find(is_free).unwrap_or(i32::MAX)
    }

    fn set_standard(number: i32, handle: Handle) {
        // SAFETY: the handle is open, or null
        unsafe { SetStdHandle(id(number), handle) };
        CLOSED.fetch_and(!(1 << number), Ordering::Relaxed);
    }

    pub fn make_standard(file: File, number: i32) {
        set_standard(number, file.into_raw_handle());
    }

    pub fn borrow(number: i32) -> io::Result<ManuallyDrop<File>> {
        if !(0..=LAST_STANDARD).contains(&number) || CLOSED.load(Ordering::Relaxed) & 1 << number != 0 {
            return Err(error_from(EBADF));
        }
        // SAFETY: the handle is open, and stays open
        unsafe {
            let handle = GetStdHandle(id(number));
            // (programs without a console have none)
            if handle.is_null() || handle as isize == -1 { Err(error_from(EBADF)) } else { Ok(ManuallyDrop::new(File::from_raw_handle(handle))) }
        }
    }

    pub fn duplicate(file: &File) -> io::Result<File> {
        file.try_clone()
    }

    pub fn replace(number: i32, file: &File) -> io::Result<()> {
        let new = file.try_clone()?;
        let _ = close_number(number);
        make_standard(new, number);
        Ok(())
    }

    pub fn close(file: File) -> io::Result<()> {
        close_handle(file.into_raw_handle())
    }

    fn close_handle(handle: Handle) -> io::Result<()> {
        // SAFETY: nobody uses the file after this
        if unsafe { CloseHandle(handle) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    pub fn close_number(number: i32) -> io::Result<()> {
        let handle = borrow(number)?.as_raw_handle();
        set_standard(number, std::ptr::null_mut());
        CLOSED.fetch_or(1 << number, Ordering::Relaxed);
        close_handle(handle)
    }

    pub fn check_input() -> io::Result<()> {
        Ok(())
    }

    /// Windows seems to do this with pipes and the console, too.
    pub fn can_seek(file: &File) -> bool {
        const DISK: u32 = 1;
        // SAFETY: the handle is open
        unsafe { GetFileType(file.as_raw_handle()) == DISK }
    }
}
