// SPDX-License-Identifier: GPL-3.0-or-later
//! What tag tables are made of.
//!
//! ```ignore
//! pub static CAMERA_SETTINGS: TableDef = TableDef {
//!     groups: ["MakerNotes", "", "Camera"],
//!     format: "int16s",
//!     first_entry: Some(1),
//!     tags: &[
//!         tag(1, "MacroMode", &[PrintMap(&[(1, "Macro"), (2, "Normal")])]),
//!         tag(2, "SelfTimer", &[ValueConv(|v, _| v / 10)]),
//!     ],
//!     ..TableDef::binary("Canon::CameraSettings")
//! };
//! ```

use super::Cx;
use crate::engine::ExifTool;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::Table;
use crate::engine::tag::{TagId, TagRef};
use crate::value::{is_int, take_failure, Key, LookUp, Str, Value};

/// Reads the data of a directory. The table is [`Table::none`] if this is the data of a whole file. Returns 1 if the data
/// has been recognized, and otherwise 0.
pub type ProcessFn = fn(&mut ExifTool, &mut DirInfo, Table) -> i64;
/// Writes a directory. Returns its new data, or `None` for no change.
pub type WriteFn = fn(&mut ExifTool, &mut DirInfo, Table) -> Option<Str>;
/// Checks a new value, which may be changed. Returns a message if it is invalid.
pub type CheckFn = fn(&mut ExifTool, &TagRef, &mut Value) -> Option<Str>;
/// The definition of a tag for another language.
pub type LangFn = fn(&mut ExifTool, &TagRef, &[u8]) -> Option<TagRef>;
/// A formula: gets the value and everything else that is known about the tag, and returns the new value. The result is
/// undefined if there is no value.
pub type ConvFn = fn(&Value, &mut Cx<'_>) -> Value;
/// The number of items in a value, calculated from others.
pub type CountFn = fn(&mut Cx<'_>) -> Value;
/// Something that is true or false for a file.
pub type CondFn = fn(&mut Cx<'_>) -> bool;
/// Finds the name of a value that isn't in a [`Lookup`], or the value for such a name (if the second argument is true).
pub type OtherFn = fn(&Value, bool, &'static Lookup) -> Value;

/// A constant text as a value.
fn name(text: &'static str) -> Value {
    Value::Str(Str::from_static(text.as_bytes()))
}

/// Names of numbers. They are in the order of the numbers.
pub type Names = &'static [(i64, &'static str)];
/// Names of texts. They are in alphabetical order.
pub type TextNames = &'static [(&'static str, &'static str)];

/// A tag table, or the definition of a structure.
#[derive(Clone, Copy)]
pub struct TableDef {
    /// "Canon::CameraSettings"
    pub name: &'static str,
    /// Groups of the tags in the families 0, 1 and 2. The name of the format is used if one of the first two is empty,
    /// and "Other" for the last one.
    pub groups: [&'static str; 3],
    /// Reads the data that has these tags.
    pub process: Option<ProcessFn>,
    pub write: Option<WriteFn>,
    /// Checks a new value for one of these tags.
    pub check: Option<CheckFn>,
    pub lang_info: Option<LangFn>,
    /// Format of all values that don't have another one.
    pub format: &'static str,
    /// Format of all tags that can be written, or "1" if this is the one in which they are stored.
    pub writable: &'static str,
    /// Where new tags are written.
    pub write_group: &'static str,
    /// The first position to read if unknown tags are extracted.
    pub first_entry: Option<i64>,
    pub priority: Option<i64>,
    /// Start of the names of unknown tags. It is made from the name of the table if it isn't given.
    pub tag_prefix: Option<&'static str>,
    /// Conversion of unknown tags.
    pub print_conv: Option<ConvFn>,
    /// Tags whose values are needed to read others.
    pub data_members: &'static [Id],
    pub is_offset: &'static [Id],
    pub is_sub_dir: &'static [Id],
    pub namespace: Namespace,
    /// Everything else.
    pub more: &'static [(&'static str, Data)],
    pub tags: &'static [Tag],
}

/// The XML namespace of a table.
#[derive(Clone, Copy)]
pub enum Namespace {
    None,
    /// There is explicitly none.
    Undefined,
    Prefix(&'static str),
    /// A prefix that isn't one of the well-known ones, with its URI.
    New(&'static str, &'static str),
}

impl TableDef {
    pub const fn new(name: &'static str) -> TableDef {
        TableDef {
            name,
            groups: ["", "", ""],
            process: None,
            write: None,
            check: None,
            lang_info: None,
            format: "",
            writable: "",
            write_group: "",
            first_entry: None,
            priority: None,
            tag_prefix: None,
            print_conv: None,
            data_members: &[],
            is_offset: &[],
            is_sub_dir: &[],
            namespace: Namespace::None,
            more: &[],
            tags: &[],
        }
    }

    /// A table for binary data, whose tags are identified by their position.
    pub const fn binary(name: &'static str) -> TableDef {
        TableDef { process: Some(ExifTool::process_binary_data), ..TableDef::new(name) }
    }

    /// The same for data that can also be written.
    pub const fn binary_rw(name: &'static str) -> TableDef {
        TableDef {
            write: Some(ExifTool::write_binary_data),
            check: Some(ExifTool::check_binary_data),
            ..TableDef::binary(name)
        }
    }

    /// The name of a tag that has only one definition.
    pub fn name_of(&self, id: impl Key) -> Option<&'static str> {
        let (number, text) = (id.number(), id.bytes());
        let has_id = |t: &&Tag| match t.id {
            Id::Int(n) => number == Some(n),
            Id::Text(name) => *name == *text,
        };
        match self.tags.iter().find(has_id)?.def {
            Def::One(info) => Some(info.name),
            Def::Choice(_) => None,
        }
    }

    /// All definitions of a tag. (The tags are in the order of their IDs.)
    pub fn infos(&self, id: &TagId) -> &'static [Info] {
        let id = match id {
            TagId::Int(n) => Id::Int(*n),
            TagId::Str(text) => match self.tags.iter().find(|t| matches!(t.id, Id::Text(key) if *key == **text)) {
                Some(tag) => tag.id,
                None => return &[],
            },
        };
        self.tags.binary_search_by_key(&id, |t| t.id).map_or(&[], |i| self.tags[i].def.infos())
    }

    /// One of the values in `more`.
    pub fn more(&self, name: &str) -> Option<Data> {
        self.more.iter().find(|m| m.0 == name).map(|m| m.1)
    }

    /// A special attribute.
    pub fn var(&self, name: &str) -> Option<Data> {
        self.more("VARS")?.look_up(name)
    }
}

/// What identifies a tag in its table: a number or a text.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Id {
    Int(i64),
    Text(&'static [u8]),
}

/// The definition of a tag.
#[derive(Clone, Copy)]
pub struct Tag {
    pub id: Id,
    pub def: Def,
}

#[derive(Clone, Copy)]
pub enum Def {
    One(Info),
    /// The first one whose condition is true.
    Choice(&'static [Info]),
}

impl Def {
    pub fn infos(&'static self) -> &'static [Info] {
        match self {
            Def::One(info) => std::slice::from_ref(info),
            Def::Choice(list) => list,
        }
    }
}

/// Name and attributes of a tag.
#[derive(Clone, Copy)]
pub struct Info {
    /// Empty if the name is made from the ID.
    pub name: &'static str,
    pub attributes: &'static [Attr],
}

impl Info {
    /// An attribute with a simple value.
    pub fn get(&self, name: &str) -> Option<Data> {
        self.attributes.iter().filter_map(Attr::simple).find(|(key, _)| *key == name).map(|(_, value)| value)
    }

    /// Is a simple attribute something else than 0 or an empty text?
    pub fn flag(&self, name: &str) -> bool {
        self.get(name).is_some_and(|v| v.is_true())
    }

    pub fn text(&self, name: &str) -> Option<&'static str> {
        match self.get(name)? {
            Data::Str(text) => Some(text),
            _ => None,
        }
    }

    /// Can the tag be written? `None` if this depends on the table.
    pub fn writable(&self) -> Option<bool> {
        self.get("Writable").map(|v| v.is_true()).or_else(|| self.is_maker_note().then_some(true))
    }

    /// Are these the maker notes of a camera?
    pub fn is_maker_note(&self) -> bool {
        self.attributes.iter().any(|a| matches!(a, Attr::MakerNote))
    }

    pub fn is_sub_dir(&self) -> bool {
        self.attributes.iter().any(|a| matches!(a, Attr::SubTable(_) | Attr::SubDirectory(_)))
    }

    /// The fields if the value is a structure.
    pub fn structure(&self) -> Option<&'static TableDef> {
        self.attributes.iter().find_map(|a| match a {
            Attr::Struct(fields) => Some(*fields),
            _ => None,
        })
    }
}

/// A tag with a number.
pub const fn tag(id: i64, name: &'static str, attributes: &'static [Attr]) -> Tag {
    Tag { id: Id::Int(id), def: Def::One(Info { name, attributes }) }
}

/// A tag with a text as its ID.
pub const fn key(id: &'static str, name: &'static str, attributes: &'static [Attr]) -> Tag {
    Tag { id: Id::Text(id.as_bytes()), def: Def::One(Info { name, attributes }) }
}

/// A tag with some bytes as its ID.
pub const fn bytes(id: &'static [u8], name: &'static str, attributes: &'static [Attr]) -> Tag {
    Tag { id: Id::Text(id), def: Def::One(Info { name, attributes }) }
}

/// Several definitions for the same ID: the first one whose condition is true is used.
pub const fn choice(id: Id, infos: &'static [Info]) -> Tag {
    Tag { id, def: Def::Choice(infos) }
}

/// One of the definitions of a [`choice`].
pub const fn info(name: &'static str, attributes: &'static [Attr]) -> Info {
    Info { name, attributes }
}

/// The ID of a tag.
pub const fn id(n: i64) -> Id {
    Id::Int(n)
}

/// The ID of a tag which is a text.
pub const fn text_id(text: &'static str) -> Id {
    Id::Text(text.as_bytes())
}

/// Constant data other than tags.
#[derive(Clone, Copy)]
pub enum Data {
    Nothing,
    Int(i64),
    /// A number above `i64::MAX`.
    Big(u64),
    Real(f64),
    Str(&'static str),
    Bytes(&'static [u8]),
    Items(&'static [Data]),
    /// Texts and values, in alphabetical order.
    Map(&'static [(&'static str, Data)]),
    /// Numbers and values, in the order of the numbers.
    IntMap(&'static [(i64, Data)]),
}

/// A list of names for values, with exceptions.
pub struct Lookup {
    pub numbers: Names,
    pub texts: TextNames,
    /// Values that aren't texts, by the text of the key.
    pub values: &'static [(&'static str, Data)],
    /// Names of the bits in a number that isn't in the lists.
    pub bits: Option<Names>,
    /// Finds names that aren't in the lists.
    pub other: Option<OtherFn>,
}

impl Lookup {
    pub const EMPTY: Lookup = Lookup { numbers: &[], texts: &[], values: &[], bits: None, other: None };

    /// What is in the lists for a value.
    pub fn look_up(&self, key: impl Key) -> Option<Value> {
        let name = self.numbers.look_up(&key).or_else(|| self.texts.look_up(&key)).map(name);
        name.or_else(|| self.values.look_up(&key).map(Data::to_value))
    }
}

/// A conversion of a value.
#[derive(Clone, Copy)]
pub enum Conv {
    /// The value stays the same.
    None,
    Func(ConvFn),
    Map(Names),
    Text(TextNames),
    Lookup(&'static Lookup),
    Bits(Names),
    /// A conversion for each item of the value.
    List(&'static [Conv]),
    /// The rest of the items is converted like the one before.
    Repeat,
}

impl Conv {
    /// What is in the lists for a value.
    pub fn look_up(&self, key: impl Key) -> Option<Value> {
        match self {
            Conv::Map(names) => names.look_up(key).map(name),
            Conv::Text(names) => names.look_up(key).map(name),
            Conv::Lookup(lookup) => lookup.look_up(key),
            _ => None,
        }
    }

    /// Is this a list of names (or of other values)?
    pub fn is_lookup(&self) -> bool {
        matches!(self, Conv::Map(_) | Conv::Text(_) | Conv::Lookup(_) | Conv::Bits(_))
    }

    /// Names of the bits in values that aren't in the lists.
    pub fn bits(&self) -> Option<Names> {
        match self {
            Conv::Bits(names) => Some(names),
            Conv::Lookup(lookup) => lookup.bits,
            _ => None,
        }
    }

    /// The function for values that aren't in the lists, with the lists.
    pub fn other(&self) -> Option<(OtherFn, &'static Lookup)> {
        match self {
            Conv::Lookup(lookup) => lookup.other.map(|f| (f, *lookup)),
            _ => None,
        }
    }

    /// Everything in the lists: first the numbers, and then the texts.
    pub fn entries(&self) -> Vec<(Value, Value)> {
        let numbers = |names: Names| names.iter().map(|(n, text)| (Value::Int(*n), name(text)));
        let texts = |names: TextNames| names.iter().map(|(key, text)| (name(key), name(text)));
        match self {
            Conv::Map(names) => numbers(names).collect(),
            Conv::Text(names) => texts(names).collect(),
            Conv::Lookup(l) => {
                let values = l.values.iter().map(|(key, data)| (name(key), data.to_value()));
                numbers(l.numbers).chain(texts(l.texts)).chain(values).collect()
            }
            _ => Vec::new(),
        }
    }
}

/// Where the data of a sub-directory starts.
#[derive(Clone, Copy)]
pub enum Start {
    /// So many bytes after the start of the value.
    Value(i64),
    /// At the offset which is the value of the tag, plus this number.
    Offset(i64),
    /// At the offset from the start of the directory which is the value of the tag.
    Directory,
    At(i64),
    /// After a name and its length in 4 bytes. (The length isn't known here.)
    AfterName,
}

impl Start {
    /// The position where the data starts. `value` is the position of the value of the tag, `offset` the value itself if
    /// it is an offset, and `dir` the start of the directory that contains the tag.
    pub fn position(self, value: i64, offset: i64, dir: i64) -> i64 {
        match self {
            Start::Value(n) => value + n,
            Start::Offset(n) => offset + n,
            Start::Directory => dir + offset,
            Start::At(n) => n,
            Start::AfterName => value + 4,
        }
    }

    /// The same if the value of the tag may be something else than a number: then there is no result.
    pub fn of_value(self, value: i64, offset: &Value, dir: i64) -> Option<i64> {
        let start = match self {
            Start::Offset(0) => offset.clone(),
            Start::Offset(n) => offset + n,
            Start::Directory => offset + dir,
            start => return Some(start.position(value, 0, dir)),
        };
        is_int(&start).then(|| start.to_int())
    }
}

/// What offsets in a sub-directory are relative to.
#[derive(Clone, Copy)]
pub enum Base {
    /// The start of the directory, plus this number.
    Start(i64),
    At(i64),
    /// The start of the file.
    File,
}

impl Base {
    /// The position. `start` is that of the directory, and `base` what the offsets of the directory with the tag are
    /// relative to.
    pub fn position(self, start: i64, base: i64) -> i64 {
        match self {
            Base::Start(n) => start + n,
            Base::At(n) => n,
            Base::File => -base,
        }
    }
}

/// The data of a sub-directory, for the check whether it is valid.
pub struct Found<'a> {
    pub value: &'a Value,
    pub data: &'a Value,
    pub start: i64,
    pub size: i64,
    /// The type of a tag in an ICC profile.
    pub kind: &'a Str,
}

/// An offset in maker notes which isn't correct.
pub struct WrongOffset {
    pub tag: i64,
    pub offset: i64,
    pub size: i64,
    /// The end of the values before this one, relative to the same position as the offset.
    pub end: i64,
    pub is_writing: bool,
}

/// Is a directory read by this function?
pub fn is_read_by(process: Option<ProcessFn>, f: ProcessFn) -> bool {
    process.is_some_and(|process| std::ptr::fn_addr_eq(process, f))
}

/// Is a directory written by this function?
pub fn is_written_by(write: Option<WriteFn>, f: WriteFn) -> bool {
    write.is_some_and(|write| std::ptr::fn_addr_eq(write, f))
}

/// Returns the correct offset, or `None` if there is no value for the tag.
pub type FixOffsetFn = fn(&mut WrongOffset) -> Option<i64>;

/// The value of a tag contains other tags.
#[derive(Clone, Copy)]
pub struct SubDir {
    pub table: Option<&'static TableDef>,
    /// Name of the directory, if it isn't the name of the tag.
    pub dir_name: &'static str,
    pub start: Option<Start>,
    pub base: Option<Base>,
    pub byte_order: &'static str,
    pub validate: Option<fn(&Found<'_>) -> bool>,
    /// Reads the data, if this isn't done by the function of the table.
    pub process: Option<ProcessFn>,
    pub write: Option<WriteFn>,
    pub max_subdirs: Option<i64>,
    pub decrypt_start: Option<i64>,
    pub dir_offset: Option<i64>,
    /// The data starts after an offset. This is the position of this offset in the value.
    pub offset_pos: Option<i64>,
    /// Corrects the offsets in maker notes.
    pub fix_offset: Option<FixOffsetFn>,
    /// Everything else.
    pub more: &'static [(&'static str, Data)],
}

impl SubDir {
    /// Is this a valid directory?
    pub fn accepts(&self, found: &Found<'_>) -> bool {
        self.validate.is_none_or(|is_valid| is_valid(found) && take_failure().is_none())
    }

    pub const fn new() -> SubDir {
        SubDir {
            table: None,
            dir_name: "",
            start: None,
            base: None,
            byte_order: "",
            validate: None,
            process: None,
            write: None,
            max_subdirs: None,
            decrypt_start: None,
            dir_offset: None,
            offset_pos: None,
            fix_offset: None,
            more: &[],
        }
    }

    pub const fn of(table: &'static TableDef) -> SubDir {
        SubDir { table: Some(table), ..SubDir::new() }
    }

    /// The name of the directory if it isn't the name of the tag.
    pub fn dir_name(&self) -> Option<Str> {
        Some(self.dir_name).filter(|name| !name.is_empty()).map(|name| Str::from_static(name.as_bytes()))
    }

    /// One of the values in `more`.
    pub fn more(&self, name: &str) -> Option<Data> {
        self.more.iter().find(|m| m.0 == name).map(|m| m.1)
    }

    /// The same as a value, which is undefined if there is no such attribute.
    pub fn more_value(&self, name: &str) -> Value {
        self.more(name).map_or(Value::Undef, |data| data.to_value())
    }

    /// The same for an integer.
    pub fn more_int(&self, name: &str) -> Option<i64> {
        match self.more(name)? {
            Data::Int(n) => Some(n),
            _ => None,
        }
    }

    /// Is one of them set to something else than 0?
    pub fn flag(&self, name: &str) -> bool {
        self.more(name).is_some_and(|v| v.is_true())
    }
}

impl Default for SubDir {
    fn default() -> SubDir {
        SubDir::new()
    }
}

macro_rules! attributes {
    (
        special { $( $(#[$special_doc:meta])* $special:ident $(($($special_type:ty),+))?, )* }
        flags { $( $(#[$flag_doc:meta])* $flag:ident $flag_name:literal $flag_value:literal, )* }
        numbers { $( $(#[$number_doc:meta])* $number:ident $number_name:literal, )* }
        texts { $( $(#[$text_doc:meta])* $text:ident $text_name:literal, )* }
    ) => {
        /// An attribute of a tag.
        #[derive(Clone, Copy)]
        pub enum Attr {
            $( $(#[$special_doc])* $special $(($($special_type),+))?, )*
            $( $(#[$flag_doc])* $flag, )*
            $( $(#[$number_doc])* $number(i64), )*
            $( $(#[$text_doc])* $text(&'static str), )*
            /// Any other attribute.
            Set(&'static str, Data),
        }

        impl Attr {
            /// The name of an attribute with a simple value, and the value.
            pub fn simple(&self) -> Option<(&'static str, Data)> {
                Some(match *self {
                    $( Attr::$flag => ($flag_name, Data::Int($flag_value)), )*
                    $( Attr::$number(n) => ($number_name, Data::Int(n)), )*
                    $( Attr::$text(s) => ($text_name, Data::Str(s)), )*
                    Attr::Set(name, value) => (name, value),
                    _ => return None,
                })
            }
        }
    };
}

attributes! {
    special {
        // ---- conversions ----
        /// Converts the value when it is read. The tag doesn't exist if the result is undefined.
        RawConv(ConvFn),
        /// Converts the value into one that is good for calculations.
        ValueConv(ConvFn),
        /// Converts the result of the `ValueConv` into one that is easy to read.
        PrintConv(ConvFn),
        RawConvInv(ConvFn),
        ValueConvInv(ConvFn),
        PrintConvInv(ConvFn),
        /// Names of the values.
        PrintMap(Names),
        PrintText(TextNames),
        PrintLookup(&'static Lookup),
        /// Names of the bits in the value.
        PrintBits(Names),
        /// Different conversions for each item of the value.
        PrintConvs(&'static [Conv]),
        PrintConvInvs(&'static [Conv]),
        ValueLookup(&'static Lookup),
        ValueConvs(&'static [Conv]),
        ValueConvInvs(&'static [Conv]),
        /// The conversion of the table isn't used either.
        NoPrintConv,
        NoPrintConvInv,

        // ---- conditions and other formulas ----
        /// The definition is used only if this is true.
        Condition(CondFn),
        /// A condition which depends on the data of the value, its format or the number of items.
        DataCondition(CondFn),
        /// The definition is used only if the data of the value starts with these bytes.
        StartsWith(&'static [u8]),
        /// Format of the value, and a formula for the number of items.
        FormatOf(&'static str, CountFn),
        /// Is done before the value is read from binary data. It can move the following tags.
        Hook(fn(&mut Cx<'_>)),
        /// The value is an offset if this is true.
        IsOffsetIf(ConvFn),
        /// Checks the value if the option `Validate` is set, and returns a message if it is wrong.
        Validate(ConvFn),
        /// Checks a new value, and returns a message if it can't be written.
        WriteCheck(ConvFn),
        /// Checks whether the tag can be deleted, and returns a message if not.
        DelCheck(ConvFn),
        /// Other tags that are written together with this one.
        WriteAlso(&'static [(&'static str, ConvFn)]),
        /// The tag is only written if this is true.
        WriteCondition(CondFn),
        WriteHook(ConvFn),
        WrongBase(ConvFn),
        /// Gets the start and the position of the directory, and returns the base of the offset.
        ChangeBase(fn(i64, i64) -> i64),

        // ---- structure ----
        Group0(&'static str),
        Group1(&'static str),
        Group2(&'static str),
        /// The value is a block of maker notes. This stands for the format and the groups of all of them, and for the
        /// flags of those that have a sub-directory.
        MakerNote,
        /// The value has the tags of another table.
        SubTable(&'static TableDef),
        SubDirectory(&'static SubDir),
        /// The value is a structure with these fields.
        Struct(&'static TableDef),
        /// Tags from which this one is calculated: position in `cx.val` and name.
        Require(&'static [(usize, &'static str)]),
        Desire(&'static [(usize, &'static str)]),
        /// The tag isn't calculated if one of these exists.
        Inhibit(&'static [(usize, &'static str)]),
        /// Units of the items in the value.
        Units(&'static [&'static str]),
        /// The highest and the lowest value that can be written, if it isn't an integer.
        MaxReal(f64),
        MinReal(f64),
    }
    flags {
        /// Extracted only if the option `Unknown` is set.
        Unknown "Unknown" 1,
        /// The value is shown only if the option `Binary` is set.
        Binary "Binary" 1,
        /// Another tag of the same name is written if there is one.
        Avoid "Avoid" 1,
        /// This tag is written if there are several with the same name.
        Preferred "Preferred" 1,
        NotPreferred "Preferred" 0,
        /// Part of a structure.
        Flat "Flat" 1,
        Hidden "Hidden" 1,
        /// The specification of the metadata requires this tag. (This is only shown in the list of all tags.)
        Mandatory "Mandatory" 1,
        /// Unknown values are shown in hexadecimal form.
        PrintHex "PrintHex" 1,
        IsWritable "Writable" 1,
        NotWritable "Writable" 0,
        Permanent "Permanent" 1,
        NotPermanent "Permanent" 0,
        IsList "List" 1,
        NoList "List" 0,
        NoShift "Shift" 0,
        IsOffset "IsOffset" 1,
        MakerNotes "MakerNotes" 1,
        /// One value is written as a list with one item.
        FixCount "FixCount" 1,
        /// The group in which other tags are deleted together with this one.
        DelGroup "DelGroup" 1,
        /// Integer in a file format that has signed and unsigned ones.
        Signed "Signed" 1,
        IsDuration "IsDuration" 1,
        IsTimeStamp "IsTimeStamp" 1,
        IsImageData "IsImageData" 1,
        IsPhaseOne "IsPhaseOne" 1,
        IsProtobuf "IsProtobuf" 1,
        IsHeader "IsHeader" 1,
        NotIfd "NotIFD" 1,
        NotEbml "NotEBML" 1,
        NotFlat "NotFlat" 1,
        NotRealPair "NotRealPair" 1,
        LookAhead "LookAhead" 1,
        WritePseudo "WritePseudo" 1,
        WriteNothing "WriteNothing" 1,
        PsRaw "PSRaw" 1,
        Resource "Resource" 1,
        AutoSplit "AutoSplit" 1,
        PreservePadding "PreservePadding" 1,
        SubDoc "SubDoc" 1,
        LongBinary "LongBinary" 1,
        LargeTag "LargeTag" 1,
        Deletable "Deletable" 1,
        NoSave "NoSave" 1,
        NoDecode "NoDecode" 1,
        NoProcess "NoProcess" 1,
        NoSubStruct "NoSubStruct" 1,
        ConvertBinary "ConvertBinary" 1,
        ConvertToDict "ConvertToDict" 1,
        AddUnits "AddUnits" 1,
        LanguageCode "LanguageCode" 1,
        SetBase "SetBase" 1,
        Pdf2 "PDF2" 1,
        Triplet "Triplet" 1,
        LeicaTrailer "LeicaTrailer" 1,
        PutFirst "PutFirst" 1,
        Compressible "Compressible" 1,
        JoinStreams "JoinStreams" 1,
        JoinPath "JoinPath" 1,
        RawJoin "RawJoin" 1,
        BlockExtract "BlockExtract" 1,
        EntryBased "EntryBased" 1,
        TypeOnly "TypeOnly" 1,
        ReadFromRaf "ReadFromRAF" 1,
        TruncateOk "TruncateOK" 1,
        Multi "Multi" 1,
        IgnoreDuplicates "IgnoreDuplicates" 1,
        CompressedPlist "CompressedPLIST" 1,
        FakeTag "FakeTag" 1,
        PossiblePreview "PossiblePreview" 1,
        MakerPreview "MakerPreview" 1,
        PanasonicHack "PanasonicHack" 1,
        DontRead "DontRead" 1,
        CantCreate "CanCreate" 0,
    }
    numbers {
        /// The bits of the number that belong to this tag.
        Mask "Mask",
        BitShift "BitShift",
        /// Number of items to write.
        Count "Count",
        /// 1 for tags that are only written if they are given by name with their group, 2 for those that can't be written
        /// directly, 3 for both.
        Protected "Protected",
        /// A tag replaces one with the same name and a lower priority.
        Priority "Priority",
        Max "Max",
        Min "Min",
        /// The tag with the size of the data at this offset, or with the offset of the data of this size.
        OffsetPair "OffsetPair",
        Index "Index",
        /// Number of bytes after which a text ends.
        TextOffset "IText",
        /// Value that is written to delete the tag.
        DelNumber "DelValue",
        NestedHtmlDump "NestedHtmlDump",
        Combine "Combine",
        Drop "Drop",
        RecordSize "RecordSize",
        WriteLast "WriteLast",
        /// The numbers of a value with named bits: their size, and the size of all of them together.
        BitsPerWord "BitsPerWord",
        BitsTotal "BitsTotal",
        SubIfd "SubIFD",
        FixedSize "FixedSize",
        IncludeLengthBytes "IncludeLengthBytes",
        AdjustSize "AdjustSize",
    }
    texts {
        /// Shown instead of the name, if it can't be made from the name.
        Description "Description",
        /// Format of the value, if it isn't the one in which it is stored: `int16u`, `string[8]`, ...
        Format "Format",
        /// Format in which the tag is written.
        Writable "Writable",
        WriteGroup "WriteGroup",
        /// "Bag", "Seq" or "Alt" for lists in XMP, or the character between the items.
        List "List",
        /// "Time" for dates and times that can be shifted.
        Shift "Shift",
        /// Name of the data at an offset.
        DataTag "DataTag",
        /// The value is needed to read other tags.
        DataMember "DataMember",
        DelText "DelValue",
        /// Format of the data element in DICOM.
        Vr "VR",
        Type "Type",
        /// Start of the names of the fields of a structure.
        FlatName "FlatName",
        /// Format that is used instead of a wrong one.
        FixFormat "FixFormat",
        NamespaceOf "Namespace",
        NonStandard "NonStandard",
        AllowGroup "AllowGroup",
        ByteOrder "ByteOrder",
        JumbfSuffix "JUMBF_Suffix",
        SeekInfo "SeekInfo",
        Encoding "Encoding",
        SetGroups "SetGroups",
        SetGroup1 "SetGroup1",
        MediaType "MediaType",
        /// End of a value of unknown length.
        Terminator "Terminator",
    }
}

impl Data {
    pub fn is_undef(self) -> bool {
        matches!(self, Data::Nothing)
    }

    pub fn to_value(self) -> Value {
        match self {
            Data::Nothing => Value::Undef,
            Data::Int(n) => Value::Int(n),
            Data::Big(n) => Value::Uint(n),
            Data::Real(n) => Value::Num(n),
            Data::Str(s) => Value::Str(Str::from_static(s.as_bytes())),
            Data::Bytes(s) => Value::Str(Str::from_static(s)),
            Data::Items(items) => Value::list(items.iter().map(|v| v.to_value()).collect()),
            Data::Map(items) => {
                Value::hash(items.iter().map(|(k, v)| (Str::from_static(k.as_bytes()), v.to_value())).collect())
            }
            Data::IntMap(items) => Value::hash(items.iter().map(|(k, v)| (Str::from(k.to_string()), v.to_value())).collect()),
        }
    }

    /// An item of a list with keys.
    pub fn look_up(self, key: impl Key) -> Option<Data> {
        match self {
            Data::Map(items) => items.look_up(key),
            Data::IntMap(items) => items.look_up(key),
            _ => None,
        }
    }

    /// The items of a list. Another value is a list with one item.
    pub fn items(&self) -> &[Data] {
        match self {
            Data::Nothing => &[],
            Data::Items(items) => items,
            one => std::slice::from_ref(one),
        }
    }

    /// Is this something else than nothing, 0 or an empty text?
    pub fn is_true(self) -> bool {
        match self {
            Data::Nothing | Data::Int(0) => false,
            Data::Str(s) => !matches!(s, "" | "0"),
            Data::Bytes(s) => !matches!(s, b"" | b"0"),
            Data::Real(n) => n != 0.0,
            _ => true,
        }
    }

    /// The text, or "" if this is something else.
    pub fn text(self) -> &'static str {
        match self {
            Data::Str(s) => s,
            _ => "",
        }
    }
}
