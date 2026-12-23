// SPDX-License-Identifier: GPL-3.0-or-later
//! Garmin FIT (Flexible and Interoperable data Transfer) files (`Garmin.pm`).
//!
//! A file is a list of messages. A definition message has the types of the fields for the data
//! messages that follow it. There may be up to 16 definitions at the same time (the "local
//! messages"). Applications can define their own fields too: two of the message types describe
//! these developer fields.
//!
//! References:
//! 1. <https://developer.garmin.com/fit/overview/>
//! 2. <https://developer.garmin.com/fit/protocol/>
//! 3. <https://github.com/garmin/fit-sdk-tools/blob/main/Profile.xlsx>

use crate::cat;
use crate::engine::ExifTool;
use crate::engine::binary::{format_size, get16u, get8u, le32, read_value, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, define_table, make_tag_name, table, Table};
use crate::engine::tag::{TagInfo, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::tables::def::{Conv, SubDir, TableDef};
use crate::value::{num, LookUp, Str, Value};
use crate::value::tr::keep;
use rustc_hash::{FxHashMap, FxHashSet};
use std::rc::Rc;

/// Names of operations, for warnings.
const NOT_EQUAL: &str = "numeric ne (!=)";
const BITWISE_AND: &str = "bitwise and (&)";
const HASH_ELEMENT: &str = "hash element";
const MATCH: &str = "pattern match (m//)";
const CONCAT: &str = "concatenation (.) or string";

/// Number of the field with the time stamp in all messages.
const TIME_STAMP: i64 = 253;

/// Type of the data of a field.
#[derive(Clone, Copy)]
struct BaseType {
    format: &'static str,
    /// Name in the FIT specification
    name: &'static str,
    invalid: Invalid,
}

/// The value for invalid data.
#[derive(Clone, Copy)]
enum Invalid {
    Empty,
    Int(u64),
    NotANumber,
}

/// The types by their number.
static BASE_TYPES: [(i64, BaseType); 17] = {
    const fn ty(format: &'static str, name: &'static str, invalid: Invalid) -> BaseType {
        BaseType { format, name, invalid }
    }
    [
        (0x00, ty("int8u", "enum", Invalid::Int(0xff))),
        (0x01, ty("int8s", "sint8", Invalid::Int(0x7f))),
        (0x02, ty("int8u", "uint8", Invalid::Int(0xff))),
        (0x07, ty("string", "string", Invalid::Empty)),
        (0x0a, ty("int8u", "uint8z", Invalid::Int(0))),
        (0x0d, ty("undef", "byte", Invalid::Int(0xff))),
        (0x83, ty("int16s", "sing16", Invalid::Int(0x7fff))),
        (0x84, ty("int16u", "uint16", Invalid::Int(0xffff))),
        (0x85, ty("int32s", "sint32", Invalid::Int(0x7fff_ffff))),
        (0x86, ty("int32u", "unit32", Invalid::Int(0xffff_ffff))),
        (0x88, ty("float", "float32", Invalid::NotANumber)),
        (0x89, ty("double", "float64", Invalid::NotANumber)),
        (0x8b, ty("int16u", "uint16z", Invalid::Int(0))),
        (0x8c, ty("int32u", "uint32z", Invalid::Int(0))),
        (0x8e, ty("int64s", "sint64", Invalid::Int(0x7fff_ffff_ffff_ffff))),
        (0x8f, ty("int64u", "uint64", Invalid::Int(0xffff_ffff_ffff_ffff))),
        (0x90, ty("int64u", "uint64z", Invalid::Int(0))),
    ]
};

impl BaseType {
    fn get(id: &Str) -> Option<BaseType> {
        BASE_TYPES.look_up(id)
    }

    /// Is this the value for invalid data?
    fn is_invalid(&self, val: &Value) -> bool {
        match self.invalid {
            Invalid::Empty => val.str_eq(""),
            Invalid::Int(n) => val.str_eq(n.to_string()),
            Invalid::NotANumber => num::use_as_number(val, "$val", NOT_EQUAL).is_nan(),
        }
    }

    /// Format for verbose messages.
    fn describe(&self) -> String {
        format!("{} \"{}\"", self.format, self.name)
    }
}

/// Definition of a field.
struct Field {
    num: i64,
    size: i64,
    /// Base type, or the index of the application for a developer field
    kind: i64,
    developer: bool,
}

/// Where the time stamp of a message comes from.
#[derive(Clone)]
enum TimeStamp {
    /// From the header of a message
    Header(Value),
    /// From a field at this position in the data
    Field { num: i64, size: i64, kind: i64, pos: i64 },
}

/// Definition of a local message.
#[derive(Clone, Default)]
struct Message {
    order: Option<Order>,
    number: Option<i64>,
    name: Str,
    size: i64,
    time: Option<TimeStamp>,
    /// The fields, only if we care about them
    fields: Option<Rc<Vec<Field>>>,
}

/// Values of a message by field number.
type Values = FxHashMap<i64, Value>;

/// What we know about the developer fields of an application.
#[derive(Default)]
struct Developer {
    /// DeveloperDataID message
    id: Option<Values>,
    /// FieldDescription messages by the number of the field
    fields: FxHashMap<Str, Values>,
}

/// State while a file is read.
struct Reader {
    raf: Raf,
    /// End of the data
    end: i64,
    main: Table,
    /// Extract unknown tags?
    unknown: bool,
    messages: FxHashMap<i64, Message>,
    /// Types of the data messages that we have seen
    done: FxHashSet<Option<i64>>,
    /// Current time stamp
    time: Value,
    developers: FxHashMap<Str, Developer>,
}

/// Read Garmin FIT file. Returns 0 if this isn't one.
pub fn process_fit(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid Garmin FIT file
    let Some(head) = raf.read_exact(12).filter(|d| d.ends_with(b".FIT")) else { return 0 };
    et.set_file_type();
    let main = table("Garmin::FIT");
    let developer = table("Garmin::Dev");
    // clear out old developer tags
    for id in developer.keys() {
        developer.remove(id);
    }
    et.handle_tag(main, "vers", get8u(&head, 1));
    if !et.options.extract_embedded.truthy() {
        et.warn_minor("Use ExtractEmbedded option to extract all timed metadata", 3);
    }
    let head_len = get8u(&head, 0);
    let data_len = le32(&head, 4);
    if head_len > 12 {
        raf.read(head_len - 12);
    }
    let mut reader = Reader {
        raf,
        end: head_len + data_len,
        main,
        unknown: et.unknown() != 0 || et.verbose() != 0,
        messages: FxHashMap::default(),
        done: FxHashSet::default(),
        time: Value::Int(0),
        developers: FxHashMap::default(),
    };
    loop {
        match reader.message(et) {
            Ok(true) => {}
            Ok(false) => break,
            Err(msg) => {
                et.warn(msg);
                break;
            }
        }
    }
    et.doc_num = Value::Undef;
    1
}

impl Reader {
    /// Read a message. Returns false at the end of the data.
    fn message(&mut self, et: &mut ExifTool) -> Result<bool, String> {
        let start = self.raf.tell();
        if start >= self.end {
            return Ok(false);
        }
        let Some(flags) = self.raf.read_exact(1).map(|d| get8u(&d, 0)) else { return Ok(false) };
        let local = if flags & 0x80 != 0 {
            // compressed header
            let local = (flags >> 5) & 0x03;
            if let Some(time) = self.next_time(flags & 0x1f) {
                self.messages.entry(local).or_default().time = Some(TimeStamp::Header(time));
            }
            local
        } else if flags & 0x40 != 0 {
            return self.definition(et, start, flags);
        } else {
            flags & 0x0f // normal header
        };
        let Some(message) = self.messages.get(&local).cloned() else {
            return Err(format!("Missing definition for local message {local}"));
        };
        self.data(et, &message, local, flags)?;
        Ok(true)
    }

    /// New time stamp for an offset from a compressed header.
    fn next_time(&self, offset: i64) -> Option<Value> {
        if offset == 0 {
            return None;
        }
        // the FIT specification is stupid here. The offset should have
        // been defined as a simple difference from the previous timestamp
        // instead of the lower 5 bits with a wrap-around.  Dumb.  All the
        // resulting bit gymnastics are totally unnecessary:
        if self.time.is_undef() {
            // (once for the low bits and once for the high bits)
            (0..2).for_each(|_| num::warn_undef_var("$timestamp", BITWISE_AND));
        }
        let time = num::to_uv(&self.time);
        let next = (time & 0xffffffe0) as i64 + offset;
        let low_bits = (time & 0x1f) as i64;
        Some(Value::Int(if offset < low_bits { next + 0x20 } else { next }))
    }

    /// Process the definition message.
    fn definition(&mut self, et: &mut ExifTool, start: i64, flags: i64) -> Result<bool, String> {
        let Some(head) = self.raf.read_exact(5) else {
            // (+2 for checksum)
            let at_end = self.raf.tell() == self.end + 2;
            return if at_end { Ok(false) } else { Err("Unexpected end of file".into()) };
        };
        let local = flags & 0x0f;
        let order = if get8u(&head, 1) != 0 { Order::Big } else { Order::Little };
        set_order(order);
        let number = get16u(&head, 2);
        let field_count = get8u(&head, 4);
        let (tag, name) = self.message_tag(number);
        let mut message =
            Message { order: Some(order), number: Some(number), name: name.clone(), ..Message::default() };
        let sub_table = sub_table(&tag);
        let text = format!(" definition message (local {local})]");
        et.vprint(1, [b"  + [", &name[..], text.as_bytes()].concat());
        // (the message is known from here on, even if there is an error)
        self.messages.insert(local, message.clone());
        let data = self.raf.read_exact(field_count * 3).ok_or("Truncated definition message")?;
        let mut fields = Vec::new();
        // loop through the message field definitions
        for def in data.as_chunks::<3>().0 {
            let (num, size, kind) = (def[0].into(), def[1].into(), def[2].into());
            if BaseType::get(&Value::Int(kind).to_str()).is_some() {
                // remember offset of timestamp if this message has one
                // (IsTimeStamp flag is set for timestamps to consider for
                // incrementing the document number, eg. new GPS fix)
                let is_time = || sub_table.and_then(|t| t.info(num)).is_some_and(|t| t.flag("IsTimeStamp"));
                if num == TIME_STAMP || (message.time.is_none() && is_time()) {
                    message.time = Some(TimeStamp::Field { num, size, kind, pos: message.size });
                }
                fields.push(Field { num, size, kind, developer: false });
            } else {
                et.warn(format!("Unknown field type {kind}"));
            }
            message.size += size;
        }
        // developer data flag
        if flags & 0x20 != 0 {
            let count = self.raf.read_exact(1).ok_or("Missing developer definition")?;
            let data = self.raf.read_exact(get8u(&count, 0) * 3).ok_or("Truncated developer definition")?;
            // loop through the developer fields
            for def in data.as_chunks::<3>().0 {
                fields.push(Field { num: def[0].into(), size: def[1].into(), kind: def[2].into(), developer: true });
                message.size += i64::from(def[1]);
            }
        }
        // save field definitions for messages we care about
        if tag.unknown() == 0 || self.unknown {
            message.fields = Some(Rc::new(fields));
        }
        self.messages.insert(local, message);
        if et.verbose() > 2 {
            self.show_definition(et, start, field_count)?;
        }
        Ok(true)
    }

    /// The tag for a type of message, and its name.
    fn message_tag(&self, number: i64) -> (TagRef, Str) {
        let (tag, name) = match self.main.info(number) {
            Some(tag) => {
                let name = tag.name();
                (tag, name)
            }
            None => {
                let name = Str::from(format!("Unknown{number}"));
                let info = TagInfo::new(name.clone());
                info.set("Unknown", 1);
                (add_tag_to_table(self.main, number, info, false), name)
            }
        };
        if !tag.is_sub_dir() {
            // construct table for this subdirectory
            let table_name: &'static str = format!("Garmin::{name}").leak();
            let table = define_table(TableDef {
                groups: ["Garmin", &table_name["Garmin::".len()..], "Unknown"],
                ..TableDef::new(table_name)
            });
            table.set_var("ID_FMT", "dec");
            table.set_var("NO_LOOKUP", 1);
            tag.set_sub_dir(Some(SubDir::of(table.def())));
        }
        (tag, name)
    }

    /// Show the binary data of a definition message.
    fn show_definition(&self, et: &mut ExifTool, start: i64, field_count: i64) -> Result<(), String> {
        let size = self.raf.tell() - start;
        let data = Some(-size).filter(|n| self.raf.seek(*n, 1)).and_then(|_| self.raf.read_exact(size));
        let data = data.ok_or("Seek error")?;
        let count = match size - 6 - 3 * field_count {
            0 => 0,
            n => (n - 1) / 3,
        };
        et.vprint(1, format!("    ({field_count} data + {count} developer fields)"));
        et.verbose_dump(&data, DumpOpts { data_pos: self.raf.tell() - size, ..DumpOpts::default() });
        Ok(())
    }

    /// Process the data message.
    fn data(&mut self, et: &mut ExifTool, message: &Message, local: i64, flags: i64) -> Result<(), String> {
        let data_pos = self.raf.tell();
        let size = message.size;
        // Perl's warnings if we only know the time stamp from a compressed header
        let undefined = |name: &str, operations: &[&str]| {
            if message.number.is_none() {
                operations.iter().for_each(|op| num::warn_undef_var(name, op));
            }
        };
        undefined("$order", &["string eq", "string eq", MATCH, MATCH]);
        if let Some(order) = message.order {
            set_order(order);
        }
        // (only the first message of each type without the ExtractEmbedded option)
        if !et.options.extract_embedded.truthy() {
            undefined("$msgNum", &[HASH_ELEMENT]);
            if !self.done.insert(message.number) {
                undefined("$num", &["seek"]);
                return if self.raf.seek(size, 1) { Ok(()) } else { Err("Seek error".into()) };
            }
            undefined("$msgNum", &[HASH_ELEMENT]);
        }
        undefined("$len", &[BITWISE_AND, "read"]);
        undefined("$msgSize", &["numeric eq (==)"]);
        let data = self.raf.read_exact(size).ok_or("Truncated data message")?;
        undefined("$msgNum", &[HASH_ELEMENT]);
        undefined("$msgSize", &[CONCAT]);
        let tag = message.number.and_then(|n| self.main.info(n));
        let sub_table = tag.as_ref().and_then(sub_table);
        let indent = et.indent.len();
        et.indent.push_str("| ");
        let compressed = if flags & 0x80 != 0 { "compressed header, " } else { "" };
        let text = if message.number.is_some() { size.to_string() } else { String::new() };
        let text = format!("(local {local}) {compressed}{text}");
        et.verbose_dir_num(tag.map(|t| t.name()).unwrap_or_default(), Value::Undef, &text.into());
        if et.verbose() != 0 {
            undefined("$name", &[CONCAT]);
        }
        if et.verbose() > 2 {
            undefined("$msgSize", &["subtraction (-)"]);
            let data = [&[flags as u8], &data[..]].concat();
            et.verbose_dump(&data, DumpOpts { data_pos: self.raf.tell() - size - 1, ..DumpOpts::default() });
        }
        self.time_stamp(et, message, &data, data_pos, sub_table);
        // ignore this message unless it contains something else we care about
        if let (Some(fields), Some(sub_table)) = (&message.fields, sub_table) {
            let values = self.fields(et, message, fields, &data, data_pos, sub_table);
            self.save_developer_fields(message.number, values);
        }
        et.indent.truncate(indent);
        Ok(())
    }

    /// Start a new document if the message has a new time stamp.
    fn time_stamp(
        &mut self,
        et: &mut ExifTool,
        message: &Message,
        data: &Str,
        data_pos: i64,
        sub_table: Option<Table>,
    ) {
        let (val, parms) = match message.time.clone() {
            Some(TimeStamp::Header(time)) => (time, None),
            Some(TimeStamp::Field { num: TIME_STAMP, size, kind, pos }) => {
                let Some(base) = BaseType::get(&Value::Int(kind).to_str()) else { return };
                let val = read_value(data, pos, base.format, Some(1), Some(size));
                let format = Some(base.describe().into());
                let parms = Parms { data_pos: Some(data_pos), format, ..Parms::at(data, pos, size) };
                (val, Some(parms))
            }
            _ => return,
        };
        num::use_as_number(&val, "$val", NOT_EQUAL);
        if self.time.is_undef() {
            num::warn_undef_var("$timestamp", NOT_EQUAL);
        }
        if num::cmp(&self.time, &val).is_some_and(|order| order.is_eq()) {
            return;
        }
        self.time = val.clone();
        // increment document number for GPS data or any message with a new timestamp
        et.next_doc();
        // save TimeStamp tag now for unknown or compressed message
        if message.fields.is_none() || parms.is_none() {
            // set group 1 to message name
            et.set_group1 = sub_table.map(|t| t.group(1));
            et.handle_tag_with(table("Garmin::Common"), TIME_STAMP, val, parms.unwrap_or_default());
            et.set_group1 = None;
        }
    }

    /// Extract the fields of a data message. Returns the values.
    fn fields(
        &mut self,
        et: &mut ExifTool,
        message: &Message,
        fields: &[Field],
        data: &Str,
        data_pos: i64,
        sub_table: Table,
    ) -> Values {
        let mut values = Values::default();
        let mut pos = 0;
        let mut index = 0;
        for field in fields {
            let start = pos;
            pos += field.size;
            let (table, id, kind) = if field.developer {
                match self.developer_field(field) {
                    Some((id, kind)) => (table("Garmin::Dev"), id, kind),
                    None => {
                        if self.unknown {
                            et.warn("Incomplete developer field definition");
                        }
                        continue;
                    }
                }
            } else {
                let table = standard_field(et, message, field.num, sub_table);
                (table, field.num.to_string().into(), field.kind.to_string().into())
            };
            let Some(base) = BaseType::get(&kind) else {
                et.warn([b"Unknown field type ", &kind[..]].concat());
                et.set_group1 = None;
                continue;
            };
            let size = format_size(base.format);
            if field.size % size != 0 {
                let text = format!("Bad count for {} ", base.format);
                et.warn([text.as_bytes(), &message.name[..], b" field ", &id[..]].concat());
                et.set_group1 = None;
                continue;
            }
            let val = read_value(data, start, base.format, Some(field.size / size), Some(field.size));
            // ignore invalid values
            if !base.is_invalid(&val) {
                let mut format = base.describe();
                if field.developer {
                    format.push_str(&format!(", devIdx={}", field.kind));
                } else {
                    values.insert(field.num, val.clone());
                }
                let val = if base.format == "undef" { Value::new_ref(val) } else { val };
                let parms = Parms {
                    data_pos: Some(data_pos),
                    index: Some(index),
                    format: Some(format.into()),
                    ..Parms::at(data, start, field.size)
                };
                et.handle_tag_with(table, &id, val, parms);
                index += 1;
            }
            et.set_group1 = None;
        }
        values
    }

    /// ID and base type of a developer field, which is added to the table if necessary. `None`
    /// if it isn't defined completely.
    ///
    /// Example layout of developer messages:
    ///
    /// ```text
    /// DevData: app=A idx=0
    /// DevData: app=B idx=1
    /// FieldDescr: idx=0 (app A) num=0 type=uint8  name="speed" units="km/h"
    /// FieldDescr: idx=1 (app B) num=0 type=uint16 name="elev" units="m"
    /// FieldDescr: idx=1 (app B) num=1 type=string name="model" units=""
    /// Message XX definition:
    ///   Fields (2)
    ///     num=0 size=2 type=uint16 (for example)
    ///     num=1 size=4 type=uint32 (for example)
    ///   DevFields (2)
    ///     num=0 size=1 idx=0 (app A speed)
    ///     num=0 size=2 idx=1 (app B elev)
    ///     num=1 size=5 idx=1 (app B model)
    /// Message XX data:
    ///     uint16 uint32 unit8(speed) uint16(elev) "A380\0"(model)
    /// ```
    fn developer_field(&self, field: &Field) -> Option<(Str, Str)> {
        let developer = self.developers.get(&Str::from(field.kind.to_string()))?;
        let description = developer.fields.get(&Str::from(field.num.to_string()))?;
        let value = |n| description.get(&n).filter(|v: &&Value| v.is_defined()).map(Value::to_str);
        let (kind, name) = (value(2)?, value(3)?);
        let app = developer.id.as_ref()?.get(&1).filter(|v| v.is_defined())?.to_str();
        let app: String = app.iter().map(|b| format!("{b:02x}")).collect();
        let id: Str = [app.as_bytes(), b"_", &value(1).unwrap_or_default()[..]].concat().into();
        let table = table("Garmin::Dev");
        if !table.contains(&id) {
            let mut name = make_tag_name(&camel_case(&name));
            // make sure name is unique
            if table.keys().into_iter().filter_map(|id| table.info(id)).any(|t| t.name() == name) {
                // add developer data index
                name = [&name[..], format!("-{}", field.kind).as_bytes()].concat().into();
            }
            let info = TagInfo::new(name);
            if let Some(units) = value(8).filter(Str::truthy) {
                info.set("Units", keep(&units, b"-_a-zA-Z0-9/+*"));
                info.set_print_conv(Some(Conv::Func(|v, cx| cat![v, " ", cx.attribute("Units")])));
            }
            add_tag_to_table(table, &id, info, false);
        }
        Some((id, kind))
    }

    /// Save messages required to decode developer fields.
    fn save_developer_fields(&mut self, number: Option<i64>, values: Values) {
        let index = |n| values.get(&n).filter(|v| v.is_defined()).map(Value::to_str);
        match number {
            // DeveloperDataID
            Some(207) => {
                if let Some(index) = index(3) {
                    self.developers.entry(index).or_default().id = Some(values);
                }
            }
            // FieldDescription
            Some(206) => {
                if let (Some(index), Some(num)) = (index(0), index(1)) {
                    self.developers.entry(index).or_default().fields.insert(num, values);
                }
            }
            _ => {}
        }
    }
}

/// The table for the fields of a type of message.
fn sub_table(tag: &TagRef) -> Option<Table> {
    tag.sub_dir()?.table()
}

/// The table for a standard field: the table of the message or the one for common fields. An
/// unknown field is added to the table of the message.
fn standard_field(et: &mut ExifTool, message: &Message, num: i64, sub_table: Table) -> Table {
    if sub_table.contains(num) {
        return sub_table;
    }
    let common = table("Garmin::Common");
    if common.contains(num) {
        et.set_group1 = Some(sub_table.group(1));
        return common;
    }
    let info = TagInfo::new([&message.name[..], format!("_{num}").as_bytes()].concat());
    info.set("Unknown", 1);
    add_tag_to_table(sub_table, num, info, false);
    sub_table
}

/// Remove underscores before lower-case letters, which become capitals.
fn camel_case(name: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = name.iter().copied().peekable();
    while let Some(b) = rest.next() {
        match rest.peek() {
            Some(next) if b == b'_' && next.is_ascii_lowercase() => {
                out.push(next.to_ascii_uppercase());
                rest.next();
            }
            _ => out.push(b),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::warnings::collect_warnings;

    // (the expected values are from ExifTool)

    #[test]
    fn names_of_developer_fields() {
        for (name, camel) in [("some_name_x", "someNameX"), ("a__b_1", "a_B_1"), ("_a_", "A_"), ("", "")] {
            assert_eq!(camel_case(name.as_bytes()), camel.as_bytes());
        }
    }

    #[test]
    fn invalid_values() {
        let invalid = |kind: i64, val: Value| BaseType::get(&kind.to_string().into()).unwrap().is_invalid(&val);
        assert!(invalid(0, 255.into()) && !invalid(0, "255 255".into()));
        assert!(invalid(0x8f, Value::Uint(u64::MAX)) && !invalid(0x90, Value::Uint(u64::MAX)));
        assert!(invalid(0x8e, i64::MAX.into()) && invalid(7, "".into()) && invalid(0x90, 0.into()));
        let (_, warnings) = collect_warnings(|| {
            assert!(invalid(0x88, f64::NAN.into()) && invalid(0x89, "NaN 1.2".into()));
        });
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].to_text(), "Argument \"NaN 1.2\" isn't numeric in numeric ne (!=)\n");
        assert!(!invalid(0x88, "1 NaN".into()) && !invalid(0x89, 0.into()));
        assert!(BaseType::get(&"3".into()).is_none());
    }
}
