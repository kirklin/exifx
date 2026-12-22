// SPDX-License-Identifier: GPL-3.0-or-later
//! `open` for Perl code: files, variables, programs, and other names for handles that are open already.

use super::descriptor::Descriptor;
use super::io::{keep_errno, set_errno, set_error, FileHandle, Kind, Opened};
use super::layers::{self, Spec};
use super::num::{looks_like_number, to_iv};
use super::programs;
use super::stream::{self, Access};
use super::symtab::Glob;
use super::{objects, PStr, ScalarRef, Sv};
use crate::engine::files::{line_break_warning, nul_warning, path, EBADF, EINVAL, ENOENT, EPIPE};
use crate::pcat;
use std::fs::{File, OpenOptions};
use std::rc::Rc;

/// The arguments of `open` after the handle.
pub struct Arguments<'a> {
    /// The mode. If there are no names, one follows the mode here.
    pub mode: PStr,
    pub names: Vec<Sv>,
    /// Is the name `undef` itself? This stands for a new temporary file.
    pub is_temporary: bool,
    /// The name of the handle for messages.
    pub handle: PStr,
    /// Finds another handle by its name.
    pub find: &'a dyn Fn(&PStr) -> Option<Rc<Glob>>,
    /// The layers for files that are read, and for those that are written, if the mode has none (`use open`).
    pub layers: DefaultLayers,
}

#[derive(Default)]
pub struct DefaultLayers {
    pub input: Vec<Spec>,
    pub output: Vec<Spec>,
}

/// What `open` returns, and its warnings.
#[derive(Default)]
pub struct Outcome {
    /// The number of the new process for a pipe, and otherwise 1. This is missing if there was an error, which is in `$!`.
    pub result: Option<i64>,
    pub warnings: Vec<PStr>,
    /// A command that couldn't be started.
    pub no_program: Option<Vec<Sv>>,
    /// An error that ends the program.
    pub error: Option<PStr>,
}

/// Open a file for a handle.
///
/// @perl open
pub fn open(handle: &FileHandle, arguments: &Arguments) -> Outcome {
    let mut opener = Opener { arguments, warnings: Vec::new(), no_program: None, is_copy: false };
    let (result, error) = match handle.reopen(|| opener.start()) {
        Ok(_) if opener.is_copy => (Some(0), None),
        Ok(result) => (result, None),
        Err(e) => (None, Some(e)),
    };
    Outcome { result, warnings: opener.warnings, no_program: opener.no_program, error }
}

/// `sysopen` with the flags and access rights of the C library
pub fn open_with_flags(
    handle: &FileHandle,
    name: &[u8],
    (flags, mode): (i32, u32),
    handle_name: &PStr,
    layers: &[Spec],
) -> Outcome {
    let mut warnings = Vec::new();
    if let Some(warning) = nul_warning(name, "sysopen") {
        set_errno(ENOENT);
        return Outcome { warnings: vec![warning], ..Outcome::default() };
    }
    let constants = super::system::file_constants()[0];
    let has = |name: &str| constants.iter().any(|c| c.0 == name && c.1 != 0 && flags & c.1 == c.1);
    let both = has("O_RDWR");
    let write = both || has("O_WRONLY");
    let access = Access { read: both || !write, write, append: write && has("O_APPEND"), is_new: false };
    let kind = if both { Kind::Both } else if write { Kind::Output } else { Kind::Input };
    let open = || {
        let mut o = OpenOptions::new();
        o.read(access.read).write(write).append(has("O_APPEND"));
        o.truncate(write && has("O_TRUNC")).create(write && has("O_CREAT"));
        o.create_new(write && has("O_CREAT") && has("O_EXCL"));
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, mode);
        #[cfg(not(unix))]
        let _ = mode;
        let stream = checked(o.open(path(name))).and_then(|file| {
            with_layers(stream::Stream::open(Descriptor::new(file), access), layers)
        });
        let opened = stream.map(|stream| Opened::new(stream, kind, write));
        warnings.extend(opened.as_ref().and_then(|opened| reopened_warning(opened, handle_name)));
        Ok::<_, std::convert::Infallible>(opened)
    };
    let result = handle.reopen(open).unwrap_or_default();
    Outcome { result, warnings, ..Outcome::default() }
}

/// A stream with its layers, or none if this isn't possible.
fn with_layers(stream: Rc<stream::Stream>, layers: &[Spec]) -> Option<Rc<stream::Stream>> {
    if stream.add_layers(layers, true) {
        return Some(stream);
    }
    keep_errno(|| stream.close());
    None
}

/// The warning if a closed standard input or output is used for something else.
fn reopened_warning(opened: &Opened, handle: &PStr) -> Option<PStr> {
    let (name, way) = match (opened.kind, opened.stream.standard_number()) {
        (Kind::Input, Some(1)) => ("STDOUT", "input"),
        (Kind::Input, Some(2)) => ("STDERR", "input"),
        (Kind::Output, Some(0)) => ("STDIN", "output"),
        _ => return None,
    };
    Some(pcat!["Filehandle ", name, " reopened as ", handle, " only for ", way])
}

struct Opener<'a> {
    arguments: &'a Arguments<'a>,
    warnings: Vec<PStr>,
    no_program: Option<Vec<Sv>>,
    /// Is this the new process of `open($fh, '-|')`?
    is_copy: bool,
}

type Result_ = Result<Option<Opened>, PStr>;

impl<'a> Opener<'a> {
    /// Are the names arguments of their own?
    fn is_long(&self) -> bool {
        !self.arguments.names.is_empty()
    }

    fn unknown_mode(&self) -> Result_ {
        Err(pcat!["Unknown open() mode '", self.arguments.mode, "'"])
    }

    fn too_many(&self, mode: &str) -> Result<(), PStr> {
        if self.arguments.names.len() > 1 { Err(format!("More than one argument to '{mode}' open").into()) } else { Ok(()) }
    }

    /// Is this a possible name of a file?
    fn is_valid(&mut self, name: &[u8]) -> bool {
        let warning = nul_warning(name, "open");
        let is_valid = warning.is_none();
        if !is_valid {
            set_errno(ENOENT);
        }
        self.warnings.extend(warning);
        is_valid
    }

    fn start(&mut self) -> Result_ {
        let arguments = self.arguments;
        if arguments.names.first().is_some_and(|name| !self.is_valid(&objects::text(name))) {
            return Ok(None);
        }
        let mode = trim_start(trim_end(&arguments.mode));
        // (a file for both)
        let is_both = matches!(mode, [b'+', b'<' | b'>', ..]) && (!self.is_long() || mode.last() != Some(&b'|'));
        let mode = if is_both { &mode[1..] } else { mode };
        let opened = match mode {
            [b'|', rest @ ..] => return self.pipe_to(rest),
            [b'>', b'>', rest @ ..] => {
                let access = Access { read: is_both, write: true, append: true, is_new: false };
                self.output(rest, Kind::Append, access)?
            }
            [b'>', rest @ ..] => {
                let access = Access { read: is_both, write: true, append: false, is_new: true };
                self.output(rest, if is_both { Kind::Both } else { Kind::Output }, access)?
            }
            [b'<', rest @ ..] => {
                let access = Access { read: true, write: is_both, ..Access::default() };
                self.input(trim_start(rest), if is_both { Kind::Both } else { Kind::Input }, access)?
            }
            [b'-', b'|', rest @ ..] if self.is_long() => return self.pipe_from(None, rest),
            [_, .., b'|'] if !self.is_long() => return self.pipe_from(Some(trim_end(&mode[..mode.len() - 1])), b""),
            _ if self.is_long() => return self.unknown_mode(),
            b"-" => Some(standard(0, false)),
            name => {
                let access = Access { read: true, ..Access::default() };
                self.file(name, Kind::Input, access)?
            }
        };
        if opened.is_none() && !is_both && !mode.starts_with(b">") {
            self.warnings.extend(line_break_warning(&arguments.mode, "open"));
        }
        self.warnings.extend(opened.as_ref().and_then(|opened| reopened_warning(opened, &arguments.handle)));
        Ok(opened)
    }

    fn output(&mut self, rest: &[u8], kind: Kind, access: Access) -> Result_ {
        if let Some(rest) = rest.strip_prefix(b"&") {
            return self.duplicate(rest, kind, access);
        }
        let rest = trim_start(rest);
        if is_standard(rest) {
            self.too_many(">-")?;
            return Ok(Some(standard(1, true)));
        }
        self.file(rest, kind, access)
    }

    fn input(&mut self, rest: &[u8], kind: Kind, access: Access) -> Result_ {
        if let Some(rest) = rest.strip_prefix(b"&") {
            return self.duplicate(rest, kind, access);
        }
        if is_standard(rest) {
            self.too_many("<-")?;
            return Ok(Some(standard(0, access.write)));
        }
        self.file(rest, kind, access)
    }

    /// Get the layers from the rest of the mode.
    fn layers(&mut self, text: &[u8]) -> Option<Vec<Spec>> {
        layers::parse(text).map_err(|warning| self.warnings.push(warning)).ok()
    }

    /// The layers of `use open`. The mode decides which ones, and not whether a file can be read.
    fn default_layers(&self, access: Access) -> &'a [Spec] {
        let layers = &self.arguments.layers;
        if access.is_new || access.append { &layers.output } else { &layers.input }
    }

    /// Open a file, or a variable. `rest` is its name, or what follows the mode if the name is an argument.
    fn file(&mut self, rest: &[u8], kind: Kind, access: Access) -> Result_ {
        let layers = if self.is_long() { self.layers(rest) } else { Some(Vec::new()) };
        let stream = match layers {
            Some(own) => {
                let is_default = !self.is_long() || rest.is_empty();
                let layers = if is_default { self.default_layers(access) } else { &own };
                self.open_file(rest, access, &own)?.and_then(|stream| with_layers(stream, layers))
            }
            None => None,
        };
        if stream.is_none() && self.is_long() && !matches!(rest.first(), None | Some(b':' | b'_' | b'A'..=b'Z' | b'a'..=b'z')) {
            return self.unknown_mode();
        }
        Ok(stream.map(|stream| Opened::new(stream, kind, access.write)))
    }

    fn open_file(&mut self, name: &[u8], access: Access, layers: &[Spec]) -> Result<Option<Rc<stream::Stream>>, PStr> {
        let arguments = self.arguments;
        // (only these layers accept other arguments, which don't mean anything)
        let is_last_ignored = matches!(layers.last(), Some(l) if l.name == "utf8" || l.name == "bytes");
        let count = if is_last_ignored { 1 } else { arguments.names.len() };
        let name = match &arguments.names[..count] {
            [_] if arguments.is_temporary => {
                let both = Access { read: true, write: true, ..access };
                let stream = checked(temporary_file()).map(|f| stream::Stream::open(Descriptor::new(f), both));
                // (Perl uses the layers of `use open` twice)
                let is_input = Access { is_new: false, ..access };
                return Ok(stream.and_then(|stream| with_layers(stream, self.default_layers(is_input))));
            }
            [Sv::Ref(text)] if is_variable(&arguments.names[0], text) => return self.variable(text, access),
            [name] => objects::text(name),
            [] => name.into(),
            [first, ..] => {
                let is_variable = layers.is_empty() && matches!(first, Sv::Ref(text) if is_variable(first, text));
                let opener = if is_variable { "scalar" } else { layers::name_of_opener(layers) };
                return Err(format!("More than one argument to open(,':{opener}')").into());
            }
        };
        if !self.is_valid(&name) {
            return Ok(None);
        }
        let mut options = OpenOptions::new();
        options.read(access.read).write(access.write && !access.append).append(access.append);
        let is_new = access.write && matches!(first_of_mode(&arguments.mode), b'>');
        options.create(is_new).truncate(is_new && !access.append);
        let file = options.open(path(&name));
        Ok(checked(file).map(|f| {
            let file = Descriptor::new(f);
            if access.append {
                let _ = file.seek(std::io::SeekFrom::End(0));
            }
            stream::Stream::open(file, access)
        }))
    }

    /// Use the value of a variable as a file.
    fn variable(&mut self, text: &ScalarRef, access: Access) -> Result<Option<Rc<stream::Stream>>, PStr> {
        let is_new = access.write && !access.append && first_of_mode(&self.arguments.mode) == b'>';
        if access.write && text.is_constant() {
            return Err("Modification of a read-only value attempted".into());
        }
        if is_new {
            *text.borrow_mut() = Sv::str("");
        } else if text.borrow().is_defined() {
            let Some(bytes) = text.borrow().to_pstr().downgraded() else {
                self.warnings.push("Strings with code points over 0xFF may not be mapped into in-memory file handles\n".into());
                set_errno(EINVAL);
                return Ok(None);
            };
            if !text.is_constant() {
                *text.borrow_mut() = bytes.into();
            }
        } else if access.append {
            *text.borrow_mut() = Sv::str("");
        }
        Ok(Some(stream::Stream::in_memory(text.clone(), access)))
    }

    /// `>&` and `<&`: use the file of another handle, or the one with a number.
    fn duplicate(&mut self, rest: &[u8], mut kind: Kind, access: Access) -> Result_ {
        let is_new = !rest.starts_with(b"=");
        let rest = trim_start(rest.strip_prefix(b"=").unwrap_or(rest));
        self.too_many(match kind {
            Kind::Input => "<&",
            Kind::Output => ">&",
            Kind::Append => "a&",
            _ => "+&",
        })?;
        let name = self.arguments.names.first();
        if let Some(number) = name.and_then(number_of).or_else(|| number_in(rest)) {
            // (the layers are ignored if the number is an argument)
            let layers = if name.and_then(number_of).is_none() && name.is_some() { self.layers(rest) } else { Some(Vec::new()) };
            if layers.is_none() {
                return if rest.first() == Some(&b':') { Ok(None) } else { self.unknown_mode() };
            }
            let file = Descriptor::with_number(number).and_then(|file| if is_new { file.duplicate() } else { Ok(file) });
            let Some(file) = checked(file) else { return Ok(None) };
            let layers = if name.is_none() || rest.is_empty() { self.default_layers(access) } else { &[] };
            let stream = with_layers(stream::Stream::open(file, access), layers);
            let opened = stream.map(|stream| Opened::new(stream, kind, access.write));
            return Ok(opened.map(|opened| Opened { is_borrowed: !is_new, ..opened }));
        }
        let other = match name {
            Some(name) => handle(name, self.arguments.find)?,
            None => match (self.arguments.find)(&rest.into()).and_then(|g| g.io()) {
                Some(h) => h,
                None => {
                    set_errno(EINVAL);
                    return Ok(None);
                }
            },
        };
        let Some(stream) = other.stream() else {
            set_errno(EBADF);
            return Ok(None);
        };
        stream.flush();
        match stream.standard_number() {
            Some(0) => kind = Kind::Input,
            Some(_) => kind = Kind::Output,
            None if other.kind() == Kind::Socket => kind = Kind::Socket,
            None => {}
        }
        Ok(checked(stream.duplicate(is_new)).map(|stream| Opened::new(stream, kind, access.write)))
    }

    // ---- programs ------------------------------------------------------------------------------------

    /// A program that reads what is written. `rest` is the command, or `-` if it is an argument.
    fn pipe_to(&mut self, rest: &[u8]) -> Result_ {
        if !self.is_long() {
            let mut command = trim_start(rest);
            if self.is_missing(command) {
                return Ok(None);
            }
            if let Some(start) = command.strip_suffix(b"|") {
                command = start;
                self.warnings.push("Can't open bidirectional pipe".into());
            }
            return self.pipe(Some(command), b"", true);
        }
        match rest {
            [b'-', ..] if self.is_missing(&objects::text(&self.arguments.names[0])) => Ok(None),
            [b'-', layers @ ..] => self.pipe(None, trim_start(layers), true),
            _ => self.unknown_mode(),
        }
    }

    /// A program whose output is read.
    fn pipe_from(&mut self, command: Option<&[u8]>, layers: &[u8]) -> Result_ {
        let is_missing = match command {
            Some(command) => self.is_missing(command),
            None => self.is_missing(&objects::text(&self.arguments.names[0])),
        };
        if is_missing { Ok(None) } else { self.pipe(command, trim_start(layers), false) }
    }

    fn is_missing(&mut self, command: &[u8]) -> bool {
        if command.is_empty() {
            self.warnings.push("Missing command in piped open".into());
            set_errno(EPIPE);
        }
        command.is_empty()
    }

    fn pipe(&mut self, command: Option<&[u8]>, layers: &[u8], is_input: bool) -> Result_ {
        let args = match command {
            Some(command) => vec![Sv::from(command)],
            None => self.arguments.names.clone(),
        };
        let access = Access { read: !is_input, write: is_input, append: false, is_new: is_input };
        let is_copy = args.len() == 1 && args[0].to_pstr() == "-";
        let started = if is_copy {
            programs::copy_with_pipe(is_input).inspect(|new| self.is_copy = new.is_none())
        } else {
            programs::start_with_pipe(&args, is_input).map(Some)
        };
        let Some((file, process)) = checked(started).flatten() else {
            self.no_program = (!is_copy).then_some(args);
            return Ok(None);
        };
        let id = process.id();
        let file = Descriptor::new(file);
        file.set_child(process);
        let Some(stream) = with_layers(stream::Stream::open(file, access), self.default_layers(access)) else {
            return Ok(None);
        };
        if !self.layers(layers).is_some_and(|own| stream.add_layers(&own, false)) {
            stream.close();
            return Ok(None);
        }
        Ok(Some(Opened { process: Some(id), ..Opened::new(stream, Kind::Pipe, is_input) }))
    }
}

/// The result, with an error in `$!`.
fn checked<T>(result: std::io::Result<T>) -> Option<T> {
    result.inspect_err(set_error).ok()
}

/// The standard input or output itself. It stays open when this handle is closed.
fn standard(number: usize, is_writing: bool) -> Opened {
    Opened::new(stream::standard(number), Kind::Standard, is_writing)
}

/// Does this name in a mode stand for the standard input or output? The rest is ignored.
fn is_standard(rest: &[u8]) -> bool {
    matches!(rest, [b'-'] | [b'-', b':' | b' ' | b'\t'..=b'\r', ..])
}

/// Is this a reference to a variable (or a constant) that is used as a file? Objects aren't.
fn is_variable(v: &Sv, text: &ScalarRef) -> bool {
    objects::class_of(v).is_none() && !matches!(&*text.borrow(), Sv::Glob(_))
}

/// The first character of a mode, except the one for both ways.
fn first_of_mode(mode: &[u8]) -> u8 {
    let mode = trim_start(mode);
    mode.strip_prefix(b"+").unwrap_or(mode).first().copied().unwrap_or(0)
}

/// The number of a file in an argument: an integer, or text with any number.
fn number_of(v: &Sv) -> Option<i32> {
    match v {
        Sv::Int(n) => Some(i32::try_from(*n).unwrap_or(-1)),
        Sv::Str(s) if looks_like_number(s) => Some(i32::try_from(to_iv(v)).unwrap_or(-1)),
        _ => None,
    }
}

/// The number of a file at the end of a mode.
fn number_in(rest: &[u8]) -> Option<i32> {
    let is_number = rest.iter().all(u8::is_ascii_digit) && (rest.len() == 1 || rest.first().is_some_and(|c| *c != b'0'));
    if is_number { std::str::from_utf8(rest).ok()?.parse().ok() } else { None }
}

/// A file for writing and reading that has no name.
fn temporary_file() -> std::io::Result<File> {
    let dir = std::env::temp_dir();
    let options = |name: &std::path::Path| {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(windows)]
        {
            const DELETE_ON_CLOSE: u32 = 0x0400_0000;
            std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, DELETE_ON_CLOSE);
        }
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(name)
    };
    let start = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let mut last = None;
    for i in 0..100 {
        let name = dir.join(format!("PerlIO_{}_{}", std::process::id(), start.wrapping_add(i)));
        match options(&name) {
            Ok(file) => {
                #[cfg(not(windows))]
                std::fs::remove_file(&name)?;
                return Ok(file);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::ErrorKind::AlreadyExists.into()))
}

fn is_space(c: &u8) -> bool {
    c.is_ascii_whitespace() || *c == 0x0b
}

fn trim_start(text: &[u8]) -> &[u8] {
    &text[text.iter().take_while(|c| is_space(c)).count()..]
}

fn trim_end(text: &[u8]) -> &[u8] {
    &text[..text.len() - text.iter().rev().take_while(|c| is_space(c)).count()]
}

/// The handle in an argument, which can also be its name. `find` looks for names.
pub(super) fn handle(v: &Sv, find: &dyn Fn(&PStr) -> Option<Rc<Glob>>) -> Result<Rc<FileHandle>, PStr> {
    let glob = match v {
        Sv::Glob(_) => objects::handle_of(v),
        Sv::Ref(r) => match objects::handle_of(v) {
            Some(glob) => Some(glob),
            None => return handle(&r.borrow(), find),
        },
        v if v.is_undef() || v.is_ref() => return Err("Can't use an undefined value as filehandle reference".into()),
        v => find(&v.to_pstr()),
    };
    let name = glob.as_ref().map(|g| g.name.clone());
    glob.and_then(|g| g.io()).ok_or_else(|| match (v, name) {
        (Sv::Glob(_) | Sv::Ref(_), Some(name)) => {
            let start = name.windows(2).rposition(|w| w == b"::").map_or(0, |i| i + 2);
            pcat!["Bad filehandle: ", name[start..]]
        }
        _ => pcat!["Bad filehandle: ", v.to_pstr()],
    })
}
