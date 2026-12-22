// SPDX-License-Identifier: GPL-3.0-or-later
//! Package variables and subroutines.
//!
//! The variables of ExifTool's modules are found here by their Perl names, although their
//! values come from the static data. Changes last as long as the thread.

use super::eval::PerlSub;
use super::io::FileHandle;
use super::var::Var;
use super::ast::Func;
use super::{destroy, library, modules, objects, overload, system, ArrayRef, CodeRef, Hv, PStr, ScalarRef, Sv};
use crate::data::{Kind, Node};
use crate::engine::{registry, table};
use crate::pcat;
use rustc_hash::FxHashMap;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};

/// The variables, the subroutine and the file handle with one name (Perl calls this a
/// "typeglob").
///
/// The name is complete but has no sigil: "Image::ExifTool::foo". Lexical variables that
/// belong to a file of ExifTool are treated as package variables with names like "Canon.pm/foo".
pub struct Glob {
    pub name: PStr,
    scalar: RefCell<Option<ScalarRef>>,
    array: RefCell<Option<ArrayRef>>,
    hash: RefCell<Option<Sv>>,
    code: RefCell<Option<CodeRef>>,
    io: RefCell<Option<Rc<FileHandle>>>,
    /// The reference to this.
    own: RefCell<Weak<Var<Sv>>>,
    /// The object to which the file handle is tied.
    tied: RefCell<Option<Sv>>,
    /// The other name after `*x = *y`.
    other_name: RefCell<Option<PStr>>,
    /// `format NAME =`, and the layout of the pages that `write` makes.
    format: RefCell<Option<Box<Format>>>,
    /// Variables that may be used without a package name although `use strict` is in
    /// effect, by their [`Sigil`].
    declared: Cell<u8>,
    /// Arrays and hashes that compiled code uses.
    mentioned: Cell<u8>,
    /// The name of a special variable, if this is another name for it.
    special: OnceCell<PStr>,
}

/// What a symbol has for `write`.
#[derive(Default)]
struct Format {
    code: Option<Rc<PerlSub>>,
    page: Option<PageLayout>,
}

/// The layout of the pages of a file.
#[derive(Clone)]
pub struct PageLayout {
    /// `$%`
    pub number: i64,
    /// `$=`
    pub length: i64,
    /// `$-`: the number of lines left
    pub left: i64,
    /// `$~`
    pub format: PStr,
    /// `$^`: the format for the header
    pub top: PStr,
}

impl PageLayout {
    /// The layout of a file for which nothing has been changed.
    pub fn new(name: &PStr) -> PageLayout {
        let name = name.clone().with_utf8(false);
        PageLayout { number: 0, length: 60, left: 0, top: pcat![name, "_TOP"], format: name }
    }
}

/// Bit in [`Glob::declared`] for names that were used by `our`.
const MENTIONED: u8 = 8;
/// Same, for a subroutine that comes from another package. It can replace a built-in function.
const IMPORTED_SUB: u8 = 16;

thread_local! {
    /// Has a package got a subroutine with the name of a built-in function?
    static REPLACES_FUNCTIONS: Cell<bool> = const { Cell::new(false) };
}

/// The name of the subroutine that is called instead of a built-in function: another package has given it to this one
/// (`use Time::Piece` does this for `localtime`), or it is in the package `CORE::GLOBAL`.
pub fn replacement(package: &str, function: &[u8]) -> Option<PStr> {
    if !REPLACES_FUNCTIONS.get() {
        return None;
    }
    let is_import = |g: &Rc<Glob>| g.declared.get() & IMPORTED_SUB != 0 && g.is_sub_declared();
    let own = find(&[package.as_bytes(), b"::", function].concat()).filter(is_import);
    let global = || find(&[&b"CORE::GLOBAL::"[..], function].concat()).filter(|g| g.is_sub_declared());
    own.or_else(global).map(|g| g.name.clone())
}

/// Kind of a variable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sigil {
    Scalar = 1,
    Array = 2,
    Hash = 4,
}

impl Sigil {
    /// The kind of variable for a character.
    pub fn of(c: Option<u8>) -> Option<Sigil> {
        match c {
            Some(b'$') => Some(Sigil::Scalar),
            Some(b'@') => Some(Sigil::Array),
            Some(b'%') => Some(Sigil::Hash),
            _ => None,
        }
    }

    pub fn char(self) -> char {
        match self {
            Sigil::Scalar => '$',
            Sigil::Array => '@',
            Sigil::Hash => '%',
        }
    }

    /// The name of a variable in the static data.
    fn root_name(self, name: &str) -> String {
        match self {
            Sigil::Hash => name.to_string(),
            _ => format!("{}{name}", self.char()),
        }
    }
}

/// Has any file handle been tied?
static HAS_TIED_HANDLES: AtomicBool = AtomicBool::new(false);

/// Has any file handle been tied? If not, there is nothing to look for.
#[inline]
pub fn has_tied_handles() -> bool {
    HAS_TIED_HANDLES.load(Ordering::Relaxed)
}

impl Glob {
    fn new(name: PStr) -> Glob {
        Glob {
            name,
            scalar: RefCell::default(),
            array: RefCell::default(),
            hash: RefCell::default(),
            code: RefCell::default(),
            io: RefCell::default(),
            own: RefCell::default(),
            tied: RefCell::default(),
            other_name: RefCell::default(),
            format: RefCell::default(),
            declared: Cell::new(0),
            mentioned: Cell::new(0),
            special: OnceCell::new(),
        }
    }

    /// `\*x`, which is always the same reference.
    pub fn reference(self: &Rc<Glob>) -> Sv {
        let mut own = self.own.borrow_mut();
        let r = own.upgrade().unwrap_or_else(|| Rc::new(Var::new(Sv::Glob(self.clone()))));
        *own = Rc::downgrade(&r);
        Sv::Ref(r)
    }

    /// `*x` as a text: "*main::x". (The symbol table of a package belongs to `main` as well.)
    pub fn to_text(&self) -> PStr {
        let is_package = self.name.strip_suffix(b"::").is_some_and(|n| memchr::memmem::find(n, b"::").is_none());
        crate::pcat![if is_package { "*main::" } else { "*" }, &self.name]
    }

    /// Static data for the variable.
    fn data(&self, sigil: Sigil) -> Option<Node> {
        Node::root(&sigil.root_name(std::str::from_utf8(&self.name).ok()?))
    }

    /// `\$x`
    pub fn scalar(&self) -> ScalarRef {
        if let Some(s) = &*self.scalar.borrow() {
            return s.clone();
        }
        if modules::run_pending_for(&self.name) {
            return self.scalar();
        }
        let v = self.data(Sigil::Scalar).map_or(Sv::Undef, Node::to_sv);
        let s = Rc::new(Var::new(v));
        *self.scalar.borrow_mut() = Some(s.clone());
        s
    }

    /// Value of `$x`.
    pub fn get(&self) -> Sv {
        if let Some(s) = &*self.scalar.borrow() {
            return s.borrow().clone();
        }
        self.scalar().borrow().clone()
    }

    /// Same as [`Glob::get`], but gives the variable if its value can't be taken from it directly (`tie`).
    pub fn value(&self) -> Result<Sv, ScalarRef> {
        match &*self.scalar.borrow() {
            Some(s) if s.is_magical() => return Err(s.clone()),
            Some(s) => return Ok(s.borrow().clone()),
            None => {}
        }
        Ok(self.scalar().borrow().clone())
    }

    /// `$x eq $text`
    fn is(&self, text: &str) -> bool {
        matches!(&*self.scalar().borrow(), Sv::Str(s) if *s == text)
    }

    /// `$x = $val`
    pub fn set(&self, v: impl Into<Sv>) {
        *self.scalar().borrow_mut() = v.into();
    }

    /// `\@x`
    pub fn array(&self) -> ArrayRef {
        if let Some(a) = &*self.array.borrow() {
            return a.clone();
        }
        if self.name == "Image::ExifTool::MakerNotes::Main" {
            // (this is a part of another table)
            let list = table::maker_notes();
            *self.array.borrow_mut() = list.clone();
            return list.unwrap_or_default();
        }
        if modules::run_pending_for(&self.name) {
            return self.array();
        }
        let a = match self.data(Sigil::Array).map(Node::to_sv) {
            Some(Sv::Array(a)) => a,
            _ => ArrayRef::new(Var::new(modules::initial_array(&self.name.to_text()).unwrap_or_default())),
        };
        self.note_parents(&a);
        *self.array.borrow_mut() = Some(a.clone());
        a
    }

    /// `\%x`: a hash or a tag table.
    pub fn hash(&self) -> Sv {
        if let Some(h) = &*self.hash.borrow() {
            return h.clone();
        }
        if let Some(package) = self.name.strip_suffix(b"::") {
            let h = SymbolTable::new(package.into()).to_hash();
            *self.hash.borrow_mut() = Some(h.clone());
            return h;
        }
        if modules::run_pending_for(&self.name) {
            return self.hash();
        }
        let h = match self.data(Sigil::Hash) {
            Some(n) => {
                let name = self.name.to_text();
                match if is_table(&name) { table::raw_table(&name) } else { None } {
                    Some(t) => Sv::Table(t),
                    None => n.to_sv(),
                }
            }
            None => Sv::hash(modules::initial_hash(&self.name.to_text()).unwrap_or_default()),
        };
        *self.hash.borrow_mut() = Some(h.clone());
        h
    }

    /// The array, if there is one.
    pub fn used_array(&self) -> Option<ArrayRef> {
        let exists = self.array.borrow().is_some() || self.data(Sigil::Array).is_some();
        exists.then(|| self.array())
    }

    /// The hash, if Perl code has used it.
    pub fn used_hash(&self) -> Option<Sv> {
        self.hash.borrow().clone()
    }

    /// `\&x`. Subroutines of ExifTool can be used without their package in packages below it, as
    /// if they had all been imported.
    pub fn code(&self) -> CodeRef {
        if let Some(c) = &*self.code.borrow() {
            return c.clone();
        }
        let name = self.name.to_text();
        let native = |name: &str| registry::find_sub(name).filter(|_| !modules::needs_loading(name));
        let known = |name: &str| native(name).map(CodeRef::Native).or_else(|| library::find(name));
        if let Some(code) = known(&name) {
            return code;
        }
        if modules::run_pending_for(&self.name) {
            return self.code();
        }
        if let Some(i) = name.rfind("::").filter(|_| name.starts_with("Image::ExifTool::")) {
            if let Some(code) = known(&format!("Image::ExifTool{}", &name[i..])) {
                return code;
            }
        }
        CodeRef::Missing(Rc::new(self.name.clone()))
    }

    /// Is there a subroutine with code? (It may only be declared, or its module isn't loaded.)
    pub fn is_sub_defined(&self) -> bool {
        match self.own_code() {
            Some(CodeRef::Perl(s)) if s.is_in_library() => registry::is_defined(s.name()),
            Some(CodeRef::Perl(s)) => !s.is_forward(),
            Some(CodeRef::Missing(_)) => false,
            Some(CodeRef::Native(d)) => d.is_defined(),
            None if modules::run_pending_for(&self.name) => self.is_sub_defined(),
            None => self.is_known_sub(registry::is_defined),
        }
    }

    /// Is there a subroutine, or at least a declaration of one (`exists &x`)?
    pub fn is_sub_declared(&self) -> bool {
        match self.own_code() {
            Some(CodeRef::Perl(s)) if s.is_in_library() => registry::is_declared(s.name()),
            Some(CodeRef::Native(d)) => d.is_declared(),
            Some(_) => true,
            None if modules::run_pending_for(&self.name) => self.is_sub_declared(),
            None => self.is_known_sub(registry::is_declared),
        }
    }

    /// Is this a subroutine of ExifTool or Perl's library that passes a test?
    fn is_known_sub(&self, test: fn(&str) -> bool) -> bool {
        let name = self.name.to_text();
        (registry::find_sub(&name).is_some() || library::contains(&name)) && test(&name)
    }

    /// The subroutine, if it was defined by Perl code.
    pub fn own_code(&self) -> Option<CodeRef> {
        let own = self.code.borrow().clone()?;
        let mut code = own.clone();
        // after `*x = \&y`, this is the subroutine `y`, even if it was only defined later
        for _ in 0..10 {
            match &code {
                CodeRef::Missing(name) if **name != self.name => match find(name).and_then(|g| g.code.borrow().clone()) {
                    Some(other) => code = other,
                    None => break,
                },
                CodeRef::Missing(_) => break,
                _ => return Some(code),
            }
        }
        Some(own)
    }

    pub fn set_code(&self, c: Option<CodeRef>) {
        drop(self.swap_code(c));
    }

    pub fn io(&self) -> Option<Rc<FileHandle>> {
        self.io.borrow().clone()
    }

    /// The file handle, which is created if there is none.
    pub fn io_or_new(&self) -> Rc<FileHandle> {
        self.io.borrow_mut().get_or_insert_with(FileHandle::unopened).clone()
    }

    /// Use another file handle. (This closes the old one if nobody else has it.)
    pub fn set_io(&self, io: Option<Rc<FileHandle>>) {
        drop(self.io.replace(io));
    }

    /// Has a scalar, array or hash with this name been used?
    pub fn has(&self, kind: Sigil) -> bool {
        match kind {
            Sigil::Scalar => self.scalar.borrow().is_some(),
            Sigil::Array => self.array.borrow().is_some(),
            Sigil::Hash => self.hash.borrow().is_some(),
        }
    }

    /// `format NAME =`
    pub fn format(&self) -> Option<Rc<PerlSub>> {
        self.format.borrow().as_ref().and_then(|f| f.code.clone())
    }

    /// Set the format. Returns the old one.
    pub fn set_format(&self, code: Rc<PerlSub>) -> Option<Rc<PerlSub>> {
        self.format.borrow_mut().get_or_insert_default().code.replace(code)
    }

    /// The layout of the pages of this file, if something has been changed.
    pub fn page_layout(&self) -> Option<PageLayout> {
        self.format.borrow().as_ref().and_then(|f| f.page.clone())
    }

    pub fn set_page_layout(&self, page: PageLayout) {
        self.format.borrow_mut().get_or_insert_default().page = Some(page);
    }

    /// Is the scalar with this name tied?
    pub fn scalar_is_tied(&self) -> bool {
        self.scalar.borrow().as_ref().is_some_and(|c| c.is_magical() && c.tied().is_some())
    }

    /// The object that handles all uses of the file handle (`tie *FH`).
    pub fn tied(&self) -> Option<Sv> {
        self.tied.borrow().clone()
    }

    pub fn set_tied(&self, object: Option<Sv>) {
        if object.is_some() {
            HAS_TIED_HANDLES.store(true, Ordering::Relaxed);
        }
        drop(self.tied.replace(object));
    }

    /// Replace the scalar, returning the old one. `None` stands for a new variable.
    pub fn swap_scalar(&self, new: Option<ScalarRef>) -> Option<ScalarRef> {
        self.scalar.replace(new)
    }

    /// The array of `@Class::ISA` knows its class.
    fn note_parents(&self, a: &ArrayRef) {
        if let Some(class) = self.name.strip_suffix(b"::ISA") {
            Var::set_child(a, class.into());
        }
    }

    pub fn swap_array(&self, new: Option<ArrayRef>) -> Option<ArrayRef> {
        if let Some(a) = &new {
            self.note_parents(a);
        }
        self.array.replace(new)
    }

    pub fn swap_hash(&self, new: Option<Sv>) -> Option<Sv> {
        self.hash.replace(new)
    }

    pub fn swap_code(&self, new: Option<CodeRef>) -> Option<CodeRef> {
        if new.is_some() {
            destroy::note_name(&self.name);
            overload::note_name(&self.name);
        }
        self.code.replace(new)
    }

    /// Move everything into a new entry (`local *x`).
    pub fn take(&self) -> Glob {
        let old = Glob::new(self.name.clone());
        old.take_from(self);
        old
    }

    /// Replace everything by what another entry has, which is empty afterwards.
    pub fn take_from(&self, other: &Glob) {
        self.scalar.replace(other.scalar.take());
        self.array.replace(other.array.take());
        self.hash.replace(other.hash.take());
        self.code.replace(other.code.take());
        self.io.replace(other.io.take());
        self.tied.replace(other.tied.take());
        self.other_name.replace(other.other_name.take());
    }

    /// `*x = *y`: use the variables of another entry.
    pub fn alias(&self, other: &Glob) {
        if let Some(name) = other.special_name() {
            let _ = self.special.set(name);
        }
        *self.scalar.borrow_mut() = Some(other.scalar());
        *self.array.borrow_mut() = Some(other.array());
        *self.hash.borrow_mut() = Some(other.hash());
        *self.code.borrow_mut() = other.own_code();
        // (both names have the same handle, even if a file is opened later)
        self.set_io(Some(other.io_or_new()));
        self.set_tied(other.tied());
        self.other_name.replace(Some(other.effective_name()));
    }

    /// The name of the symbol to which the variables and the file handle belonged first (`*x = *y`).
    pub fn effective_name(&self) -> PStr {
        self.other_name.borrow().as_ref().unwrap_or(&self.name).clone()
    }

    /// The name of the special variable for which this one is another name. (`$OS_ERROR` is `$!` after `use English`.)
    pub fn other_name(&self) -> Option<PStr> {
        self.special.get().cloned()
    }

    pub fn set_other_name(&self, name: PStr) {
        let _ = self.special.set(name);
    }

    fn special_name(&self) -> Option<PStr> {
        let name = self.name.strip_prefix(b"main::").filter(|n| !n.first().is_some_and(u8::is_ascii_alphabetic));
        self.other_name().or_else(|| name.map(PStr::from))
    }

    /// Allow the use of a variable without its package name (`use vars`).
    pub fn declare(&self, sigil: Sigil) {
        self.declared.set(self.declared.get() | sigil as u8);
    }

    /// Another package has given its subroutine to this one.
    pub fn import_sub(&self) {
        self.declared.set(self.declared.get() | IMPORTED_SUB);
        if self.name.starts_with(b"CORE::GLOBAL::") || Func::find(last_name(&self.name)).is_some() {
            REPLACES_FUNCTIONS.set(true);
        }
    }

    /// Remember that there is something with this name (`our`).
    pub fn mention(&self) {
        self.declared.set(self.declared.get() | MENTIONED);
    }

    /// Is there anything with this name?
    pub fn is_known(&self) -> bool {
        self.declared.get() != 0
            || self.mentioned.get() != 0
            || self.scalar.borrow().is_some()
            || self.array.borrow().is_some()
            || self.hash.borrow().is_some()
            || self.code.borrow().is_some()
            || self.io.borrow().is_some()
            || self.is_sub_defined()
            || [Sigil::Scalar, Sigil::Array, Sigil::Hash].into_iter().any(|s| self.data(s).is_some())
    }

    /// May the variable be used without a package name if `use strict` is in effect?
    pub fn is_declared(&self, sigil: Sigil) -> bool {
        self.declared.get() & sigil as u8 != 0 || self.data(sigil).is_some()
    }

    /// Code that uses this array or hash has been compiled.
    pub fn note_use(&self, sigil: Sigil) {
        self.mentioned.set(self.mentioned.get() | sigil as u8);
    }

    /// Does this array or hash exist, or is there code that uses it?
    pub fn exists(&self, sigil: Sigil) -> bool {
        let is_used = match sigil {
            Sigil::Scalar => self.scalar.borrow().is_some(),
            Sigil::Array => self.array.borrow().is_some(),
            Sigil::Hash => self.hash.borrow().is_some(),
        };
        is_used || self.mentioned.get() & sigil as u8 != 0 || self.is_declared(sigil)
    }
}

/// The name of a symbol without its package.
pub fn last_name(name: &[u8]) -> &[u8] {
    let end = name.strip_suffix(b"::").unwrap_or(name).len();
    name[..end].windows(2).rposition(|w| w == b"::").map_or(name, |i| &name[i + 2..])
}

/// Is this the name of one of ExifTool's tag tables? They have at least one of these entries, unlike
/// other hashes. (Structures and default values for tables also have some of them.)
fn is_table(name: &str) -> bool {
    const KEYS: [&str; 8] =
        ["GROUPS", "PROCESS_PROC", "WRITE_PROC", "CHECK_PROC", "FORMAT", "FIRST_ENTRY", "NOTES", "WRITABLE"];
    let is_other = name.ends_with("Defaults")
        || name == "Image::ExifTool::specialTags"
        || name.ends_with("::Composite") && name != "Image::ExifTool::Composite";
    !is_other
        && Node::root(name).is_some_and(|n| {
            n.kind() == Kind::Hash && !n.contains("STRUCT_NAME") && KEYS.iter().any(|k| n.contains(k))
        })
}

struct SymTab {
    globs: RefCell<FxHashMap<PStr, Rc<Glob>>>,
    topic: Rc<Glob>,
    eval_error: Rc<Glob>,
    /// `$^O`
    system: Rc<Glob>,
    /// `$^W`: are warnings enabled?
    warnings: Rc<Glob>,
}

thread_local! {
    static SYMTAB: SymTab = SymTab::new();
}

impl SymTab {
    fn new() -> SymTab {
        let topic = Rc::new(Glob::new("main::_".into()));
        let mut globs = FxHashMap::default();
        globs.insert(topic.name.clone(), topic.clone());
        let mut add = |name: &str| {
            let g = Rc::new(Glob::new(PStr::from(name)));
            globs.insert(g.name.clone(), g.clone());
            g
        };
        add("main::\"").set(" ");
        add("main::;").set("\x1c");
        add("main::/").set("\n");
        add("main::0").set(program_name());
        for (name, v) in ["<", ">", "(", ")"].into_iter().zip(system::identity()) {
            add(&format!("main::{name}")).set(v);
        }
        add("main::$").set(i64::from(std::process::id()));
        add("main::|").set(0);
        let eval_error = add("main::@");
        eval_error.set("");
        let system = add("main::^O");
        system.set(match std::env::consts::OS {
            "macos" => "darwin",
            "windows" => "MSWin32",
            other => other,
        });
        add("main::^T").set(super::time::now() as i64);
        add("main::]").set("5.034001");
        add("main::^X").set("perl");
        add("Image::ExifTool::VERSION").set(crate::EXIFTOOL_VERSION);
        // (other special variables that have a value from the start)
        for name in ["[", "-", "%", "?", "^P", "^D", "^C", "^TAINT", "^UNICODE", "^UTF8LOCALE"] {
            add(&format!("main::{name}")).set(0);
        }
        add("main::=").set(60);
        add("main::^F").set(2);
        for (name, value) in
            [("~", "STDOUT"), ("^", "STDOUT_TOP"), (":", " \n-"), ("^L", "\x0c"), ("^A", ""), ("^V", "v5.34.1")]
        {
            add(&format!("main::{name}")).set(value);
        }
        let warnings = add("main::^W");
        warnings.set(1);
        let env = std::env::vars_os().filter(|(k, _)| !k.as_encoded_bytes().starts_with(b"=")).map(|(k, v)| {
            // (Windows doesn't distinguish upper and lower case, and Perl has names in upper case)
            let k = if cfg!(windows) { k.to_ascii_uppercase() } else { k };
            (PStr::from(k.as_encoded_bytes()), Sv::from(v.as_encoded_bytes()))
        });
        *add("main::ENV").hash.borrow_mut() = Some(Sv::hash(env.collect()));
        SymTab { globs: RefCell::new(globs), topic, eval_error, system, warnings }
    }
}

/// `$^O`: name of the operating system. The configuration file of a user can change it, as in
/// Perl. This is how the code for other systems is tested.
pub fn os_name() -> PStr {
    SYMTAB.with(|s| s.system.get().to_pstr())
}

/// `$^O eq 'MSWin32'`
pub fn is_windows() -> bool {
    SYMTAB.with(|s| s.system.is("MSWin32"))
}

/// `$^O eq 'darwin'`
pub fn is_mac() -> bool {
    SYMTAB.with(|s| s.system.is("darwin"))
}

/// `$0`: the path of this program
fn program_name() -> PStr {
    let name = std::env::args_os().next().unwrap_or_default();
    let is_path = name.as_encoded_bytes().iter().any(|c| matches!(c, b'/' | b'\\'));
    match std::env::current_exe() {
        Ok(exe) if !is_path => exe.as_os_str().as_encoded_bytes().into(),
        _ => name.as_encoded_bytes().into(),
    }
}

/// Does the symbol table still exist? (It is gone when a thread has ended.)
pub fn is_available() -> bool {
    SYMTAB.try_with(|_| ()).is_ok()
}

/// Entry for a name, which is created if it doesn't exist.
pub fn glob(name: &[u8]) -> Rc<Glob> {
    SYMTAB.with(|s| {
        if let Some(g) = s.globs.borrow().get(name) {
            return g.clone();
        }
        let g = Rc::new(Glob::new(name.into()));
        g.set_io(standard_handle(name));
        s.globs.borrow_mut().insert(g.name.clone(), g.clone());
        g
    })
}

/// The file handle for `STDIN`, `STDOUT` and `STDERR`. Perl accepts these names in lower case, too.
fn standard_handle(name: &[u8]) -> Option<Rc<FileHandle>> {
    let name = name.strip_prefix(b"main::std").or_else(|| name.strip_prefix(b"main::STD"));
    Some(match name? {
        b"IN" => FileHandle::standard(0),
        b"OUT" => FileHandle::standard(1),
        b"ERR" => FileHandle::standard(2),
        b"in" => glob(b"main::STDIN").io_or_new(),
        b"out" => glob(b"main::STDOUT").io_or_new(),
        b"err" => glob(b"main::STDERR").io_or_new(),
        _ => return None,
    })
}

/// Entry for a name if it exists.
pub fn find(name: &[u8]) -> Option<Rc<Glob>> {
    SYMTAB.with(|s| s.globs.borrow().get(name).cloned())
}

/// Same for a name that may belong to the package `main`.
pub fn find_name(name: &PStr) -> Option<Rc<Glob>> {
    if name.windows(2).any(|w| w == b"::") { find(name) } else { find(&[b"main::", &name[..]].concat()) }
}

/// All entries with certain names.
pub fn all(is_wanted: impl Fn(&[u8]) -> bool) -> Vec<Rc<Glob>> {
    SYMTAB.with(|s| s.globs.borrow().iter().filter(|(name, _)| is_wanted(name)).map(|(_, g)| g.clone()).collect())
}

/// A new entry that isn't in the symbol table, for `open(my $fh, ...)`. The name is for messages.
pub fn anonymous(name: PStr) -> Rc<Glob> {
    Rc::new(Glob::new(name))
}

/// `Symbol::gensym()`: a new entry with a number.
pub fn numbered() -> Rc<Glob> {
    thread_local! {
        static COUNT: Cell<usize> = const { Cell::new(0) };
    }
    let n = COUNT.replace(COUNT.get() + 1);
    Rc::new(Glob::new(format!("Symbol::GEN{n}").into()))
}

/// Entry for `$_`.
pub fn topic() -> Rc<Glob> {
    SYMTAB.with(|s| s.topic.clone())
}

/// Entry for `$@`, the error of the last `eval`.
pub fn eval_error() -> Rc<Glob> {
    SYMTAB.with(|s| s.eval_error.clone())
}

/// Value of `$^W`: are warnings enabled that aren't on by default? The `exiftool` script
/// enables them, and this has an effect on conditions and conversions, so this is the default.
pub fn warnings_enabled() -> bool {
    SYMTAB.with(|s| s.warnings.get().truthy())
}

/// `$^W = $on`. Returns the old value.
pub fn enable_warnings(on: bool) -> bool {
    let old = warnings_enabled();
    SYMTAB.with(|s| s.warnings.set(i64::from(on)));
    old
}

/// Names of the variables and subroutines in a package.
pub fn package_symbols(package: &str) -> Vec<PStr> {
    modules::run_pending(package);
    let prefix = if package == "main" { String::new() } else { format!("{package}::") };
    let mut names: Vec<PStr> = SYMTAB.with(|s| {
        let globs = s.globs.borrow();
        let names = globs.keys().filter_map(|k| k.strip_prefix(prefix.as_bytes()));
        let names = names.map(|n| if prefix.is_empty() { n.strip_prefix(b"main::").unwrap_or(n) } else { n });
        // (a package within this one has the name "Foo::")
        let first = |n: &[u8]| memchr::memmem::find(n, b"::").map_or(n.len(), |i| i + 2);
        names.map(|n| PStr::from(&n[..first(n)])).collect()
    });
    names.sort_unstable();
    names.dedup();
    names
}

/// Has anything been defined in a package?
pub fn has_package(package: &[u8]) -> bool {
    let is_part = |k: &PStr| k.strip_prefix(package).is_some_and(|rest| rest.starts_with(b"::"));
    SYMTAB.with(|s| s.globs.borrow().keys().any(is_part))
}

/// All classes that may have parents.
pub fn classes() -> Vec<PStr> {
    SYMTAB.with(|s| s.globs.borrow().keys().filter_map(|k| k.strip_suffix(b"::ISA")).map(PStr::from).collect())
}

/// `%Foo::`: the entries for a package.
pub struct SymbolTable {
    package: PStr,
}

impl SymbolTable {
    pub fn new(package: PStr) -> SymbolTable {
        SymbolTable { package: if package.is_empty() { "main".into() } else { package } }
    }

    /// The hash, whose methods are in modules/symbols.rs.
    fn to_hash(&self) -> Sv {
        let object = Sv::new_ref(Sv::Str(self.package.clone()));
        objects::bless(&object, "exifx::SymbolTable".into());
        let h = Rc::new(Var::new(Hv::default()));
        Var::set_tied(&h, Some(object));
        Sv::Hash(h)
    }

    fn full_name(&self, name: &[u8]) -> PStr {
        let is_main = self.package == "main";
        if is_main && name.ends_with(b"::") { name.into() } else { crate::pcat![&self.package, "::", name] }
    }

    /// The names of all entries, sorted.
    pub fn names(&self) -> Vec<PStr> {
        let package = self.package.to_text();
        let own = package_symbols(&package).into_iter().filter(|n| !n.is_empty());
        let mut names: Vec<PStr> = own.filter(|n| n.ends_with(b"::") || self.create(n).is_known()).collect();
        names.extend(registry::names_in(&package).into_iter().chain(library::names(&package)).map(PStr::from));
        if package == "main" {
            names.extend(modules::packages());
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    /// The entry with this name, if there is one.
    pub fn find(&self, name: &[u8]) -> Option<Rc<Glob>> {
        if name.ends_with(b"::") {
            return self.names().iter().any(|n| **n == *name).then(|| self.create(name));
        }
        let full = self.full_name(name);
        let exists = find(&full).is_some_and(|g| g.is_known());
        (exists || self.names().iter().any(|n| **n == *name)).then(|| glob(&full))
    }

    /// The entry with this name, which is added if there is none.
    pub fn create(&self, name: &[u8]) -> Rc<Glob> {
        glob(&self.full_name(name))
    }

    /// Use another entry with this name from now on.
    pub fn replace(&self, name: &[u8], other: &Rc<Glob>) {
        SYMTAB.with(|s| s.globs.borrow_mut().insert(self.full_name(name), other.clone()));
    }

    /// Remove an entry. Code that has been compiled still uses it.
    pub fn remove(&self, name: &[u8]) -> Option<Rc<Glob>> {
        let old = self.find(name);
        let entry = SYMTAB.with(|s| s.globs.borrow_mut().remove(&self.full_name(name)));
        if name.ends_with(b"::") {
            // (with everything that is in this package)
            let start = self.full_name(name);
            SYMTAB.with(|s| s.globs.borrow_mut().retain(|k, _| !k.starts_with(&start)));
        }
        // (one without any content isn't found, but it exists too)
        old.or(entry)
    }
}

/// A package by its number, which is small enough to be kept with every statement.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Package(u32);

thread_local! {
    /// The names of all packages for which code has been compiled. There are only a few.
    static PACKAGES: RefCell<Vec<Rc<str>>> = RefCell::new(vec!["main".into()]);
}

impl Package {
    pub fn new(name: &Rc<str>) -> Package {
        PACKAGES.with_borrow_mut(|all| {
            let known = all.iter().position(|p| Rc::ptr_eq(p, name) || p == name);
            Package(known.unwrap_or_else(|| {
                all.push(name.clone());
                all.len() - 1
            }) as u32)
        })
    }

    pub fn name(self) -> Rc<str> {
        PACKAGES.with_borrow(|all| all.get(self.0 as usize).cloned().unwrap_or_else(|| "main".into()))
    }
}

