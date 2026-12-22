// SPDX-License-Identifier: GPL-3.0-or-later
//! What a formula can use besides the value itself.

use super::def::{CondFn, Conv, ConvFn, CountFn, Data};
use crate::engine::{globals, ExifTool};
use crate::engine::binary::Order;
use crate::engine::charset::TextOrder;
use crate::engine::raf::Raf;
use crate::engine::tag::TagRef;
use crate::formats::exif;
use crate::value::{binary, fail, take_failure, warn_undefined, Str, Text, Value, Values};
use std::ops::{Deref, DerefMut};

/// Everything that is known when the value of a tag is converted: the file (this is an [`ExifTool`]), and what the
/// formula is used for.
pub struct Cx<'a> {
    pub et: &'a mut ExifTool,
    /// The name of the tag, with a number if there are several of them.
    pub tag: Str,
    pub info: Option<&'a TagRef>,
    /// The values from which a composite tag is calculated: for calculations, easy to read, and as in the file. In
    /// formulas for the number of items these are the values read before, by their position.
    pub val: Values,
    pub prt: Values,
    pub raw: Values,
    /// Names of the groups 0 and 1, which a `RawConv` can change.
    pub groups: [Option<Str>; 2],
    /// The data of the value for conditions, or the data with all values for hooks.
    pub data: &'a Value,
    /// Format of the value, and the number of items.
    pub format: Value,
    pub count: Value,
    /// Size of the data, and the position of the value in it.
    pub size: i64,
    pub pos: i64,
    /// By how much the values after this one are moved because this one has a variable length.
    pub var_size: i64,
    /// The group in which a tag is written or deleted.
    pub want_group: Option<Str>,
    /// Another new value, if a check has changed it.
    pub new_value: Option<Value>,
    /// Options for writing the other tags of `WriteAlso`.
    pub edit_group: bool,
    pub keep_type: bool,
}

/// The context of a formula for a file.
impl<'a> Cx<'a> {
    pub fn new(et: &'a mut ExifTool) -> Cx<'a> {
        Cx {
            et,
            tag: Str::EMPTY,
            info: None,
            val: Values::default(),
            prt: Values::default(),
            raw: Values::default(),
            groups: [None, None],
            data: &Value::Undef,
            format: Value::Undef,
            count: Value::Undef,
            size: 0,
            pos: 0,
            var_size: 0,
            want_group: None,
            new_value: None,
            edit_group: false,
            keep_type: true,
        }
    }

    /// The context for converting the value of a tag.
    pub fn of(et: &'a mut ExifTool, info: &'a TagRef) -> Cx<'a> {
        Cx { tag: info.name(), info: Some(info), ..Cx::new(et) }
    }

    /// The groups that were given for a new value, or the name of the tag. ExifTool uses this instead of a number in some
    /// invalid values, so there is a warning about it.
    pub fn given_name(&self) -> Value {
        self.want_group.as_ref().filter(|group| !group.is_empty()).unwrap_or(&self.tag).clone().into()
    }

    /// Use a formula. An error, such as a division by zero, is returned as a text.
    pub fn run(&mut self, f: ConvFn, v: &Value) -> Result<Value, Str> {
        let result = f(v, self);
        take_failure().map_or(Ok(result), Err)
    }

    /// Same as [`Cx::run`], but warnings are saved instead of printed: see [`globals::get_warning`].
    pub fn convert(&mut self, f: ConvFn, v: &Value) -> Result<Value, Str> {
        globals::set_warning(None);
        crate::warnings::catch_warnings(|| self.run(f, v))
    }

    /// The number of items in a value.
    pub fn count(&mut self, f: CountFn) -> Result<Value, Str> {
        let count = f(self);
        take_failure().map_or(Ok(count), Err)
    }

    /// Do what has to be done before a value is read. Errors are ignored.
    pub fn hook(&mut self, f: fn(&mut Cx<'_>)) {
        f(self);
        take_failure();
    }

    /// Is a condition true? An error is saved like a warning, and then it is false.
    pub fn check(&mut self, f: CondFn) -> bool {
        globals::set_warning(None);
        let is_true = crate::warnings::catch_warnings(|| f(self));
        match take_failure() {
            Some(e) => {
                globals::set_warning(Some(e));
                false
            }
            None => is_true,
        }
    }

    // ---- what is remembered while a file is read ----

    /// Something that has been set before with [`Cx::set`], or by the code that reads the file.
    pub fn get(&self, name: &str) -> Value {
        self.et.get(name)
    }

    pub fn set(&mut self, name: &'static str, v: impl Into<Value>) {
        self.et.set(name, v);
    }

    /// Same as [`Cx::set`], and returns the value.
    pub fn keep(&mut self, name: &'static str, v: impl Into<Value>) -> Value {
        let v = v.into();
        self.et.set(name, v.clone());
        v
    }

    pub fn has(&self, name: &str) -> bool {
        self.et.get(name).is_defined()
    }

    pub fn delete(&mut self, name: &str) -> Value {
        self.et.delete(name)
    }

    pub fn make(&self) -> Value {
        self.et.get("Make")
    }

    pub fn model(&self) -> Value {
        self.et.get("Model")
    }

    pub fn option(&self, name: &str) -> Value {
        self.et.option(name)
    }

    /// Append an item to a list that is remembered.
    pub fn push(&mut self, name: &'static str, v: impl Into<Value>) {
        let v = v.into();
        match self.et.get(name) {
            Value::Array(list) => list.borrow_mut().push(v),
            _ => self.et.set(name, Value::list(vec![v])),
        }
    }

    /// The value of another tag that has been found already, as it is in the file.
    pub fn value_of(&self, tag: impl Text) -> Value {
        self.et.value.get(&tag.text("hash element")[..]).cloned().unwrap_or_default()
    }

    /// How the values of another tag are printed.
    pub fn names_of(&self, tag: &str) -> Conv {
        self.et.tag_info.get(tag.as_bytes()).and_then(|t| t.print_conv()).unwrap_or(Conv::None)
    }

    /// An attribute of the tag.
    pub fn attribute(&self, name: &str) -> Value {
        self.info.map_or(Value::Undef, |t| t.get(name))
    }

    /// The name of the tag, without a number.
    pub fn name(&self) -> Str {
        self.info.map(|t| t.name()).unwrap_or_default()
    }

    /// Change the type of the file, if this is known now. The MIME type and the extension are those of the type if
    /// they aren't given.
    pub fn override_file_type(&mut self, file_type: &str, mime: Option<&str>, extension: Option<&str>) {
        self.et.override_file_type(file_type, mime, extension);
    }

    /// The message if the value can't be converted.
    pub fn set_warning(&mut self, message: impl Text) {
        globals::set_warning(Some(message.text("scalar assignment").into_owned()));
    }

    pub fn clear_warning(&mut self) {
        globals::set_warning(None);
    }

    // ---- images and other information in the file ----

    /// Put the tag into the groups of the first one from which it is calculated. `v` has the names of these tags.
    pub fn use_groups_of(&mut self, v: &Value) {
        let tag = v.get("0").to_str();
        self.groups = [0, 1].map(|family| Some(self.et.get_group(&tag, family)));
    }

    /// The image with the position and the length that are the first two values. See [`Cx::use_groups_of`] for `v`.
    pub fn image(&mut self, v: &Value, name: &str) -> Value {
        self.use_groups_of(v);
        exif::image::extract_image(self.et, &self.val[0], &self.val[1], Some(name)).map_or(Value::Undef, binary)
    }

    /// Calculate the tag again from other tags.
    pub fn found_again(&mut self, sources: &[Value]) {
        let Some(info) = self.info else { return };
        let sources = sources.iter().enumerate().map(|(i, name)| (i.to_string().into(), name.clone()));
        self.et.found_tag(info, Value::hash(sources.collect()));
    }

    /// Read the information in another file, which is the value, as a document of its own.
    pub fn read_embedded(&mut self, file: &Value) {
        self.et.next_doc();
        let raf = Raf::from_data(file.data());
        if self.et.filename.is_some() {
            self.et.extract_embedded(raf);
            self.et.doc_num = Value::Int(0);
            return;
        }
        // The name of the file isn't known while it is written. ExifTool then tries all types that a name can stand for,
        // and stops at the first one, because it has no module. So the tag gets no value, and what has been set for the
        // embedded file stays.
        self.et.raf = Some(raf);
        self.et.processed.clear();
        (self.et.exif_data, self.et.exif_pos) = (None, None);
        self.et.file_type = "360".into();
        fail("Can't locate Image/ExifTool/360.pm in @INC");
    }

    // ---- conversions which depend on options ----

    /// A date and time in the format of the option `DateFormat`.
    pub fn date_time(&mut self, v: &Value) -> Value {
        self.et.convert_date_time(v).unwrap_or_else(fail)
    }

    /// The date and time for a text in nearly any format.
    pub fn inverse_date(&mut self, v: &Value) -> Value {
        self.inverse_date_with(v, None, false)
    }

    /// The same: with a time zone (or not), and for dates without a time.
    pub fn inverse_date_with(&mut self, v: &Value, zone: Option<bool>, date_only: bool) -> Value {
        self.et.inverse_date_time(v, zone, date_only).unwrap_or_else(fail)
    }

    /// Text in another character set.
    pub fn decode_text(&mut self, v: &Value, charset: impl Text) -> Value {
        self.decode_order(v, charset, "")
    }

    /// The same for characters of several bytes in this byte order.
    pub fn decode_order(&mut self, v: &Value, charset: impl Text, order: &str) -> Value {
        if v.is_undef() {
            return Value::Undef;
        }
        let (text, charset) = (v.to_str(), charset.text("").to_text().to_string());
        let decoded = self.et.decode_to(&text, Some(&charset), text_order(order), None, text_order(""));
        // (a reference to binary data stays one)
        if v.is_ref() && decoded == text { v.clone() } else { decoded.into() }
    }

    pub fn encode_text(&mut self, v: &Value, charset: impl Text) -> Value {
        self.encode_order(v, charset, "")
    }

    pub fn encode_order(&mut self, v: &Value, charset: impl Text, order: &str) -> Value {
        if v.is_undef() {
            return Value::Undef;
        }
        let charset = charset.text("").to_text().to_string();
        self.et.encode(&v.to_str(), &charset, text_order(order)).into()
    }

    /// Text that starts with the name of its character set, as in the EXIF tag `UserComment`. If `flex` is set, it may
    /// also be something else than ASCII although it is said to be that.
    pub fn exif_text(&mut self, v: &Value, flex: bool) -> Value {
        let name = self.tag.to_text().into_owned();
        exif::convert_exif_text(self, &v.to_str(), flex, Some(&name)).into()
    }

    /// The same with another name for warnings.
    pub fn exif_text_of(&mut self, name: &str, v: &Value) -> Value {
        exif::convert_exif_text(self, &v.to_str(), false, Some(name)).into()
    }

    /// The message if a new value isn't a JPEG image, but should be one.
    pub fn check_image(&mut self, v: &Value) -> Value {
        self.et.check_image(&v.to_str()).into()
    }

    /// The data of an image, unless it isn't valid.
    pub fn valid_image(&mut self, v: &Value) -> Value {
        let name = self.tag.to_text();
        if v.is_undef() {
            warn_undefined(&Value::Undef, "substitution (s///)");
            let is_ignored = self.et.validate_image(Str::default(), &name).is_some();
            return if is_ignored { binary(Value::Undef) } else { Value::Undef };
        }
        // (binary data may be given as such)
        let data = v.data();
        self.et.validate_image(data, &name).map_or(Value::Undef, |image| Value::new_ref(Value::Str(image)))
    }
}

/// The `PrintConv` of a date and time, which is shown in the format of the option `DateFormat`.
pub fn print_date(v: &Value, cx: &mut Cx<'_>) -> Value {
    cx.date_time(v)
}

/// The `PrintConv` of the size of a file or a part of it. The option `ByteUnit` selects the units.
pub fn print_file_size(v: &Value, cx: &mut Cx<'_>) -> Value {
    cx.convert_file_size(v)
}

/// The byte order of a text by its name.
fn text_order(name: &str) -> TextOrder {
    match name {
        "Unknown" => TextOrder::Unknown,
        name => Order::parse(name).into(),
    }
}

impl Deref for Cx<'_> {
    type Target = ExifTool;
    fn deref(&self) -> &ExifTool {
        self.et
    }
}

impl DerefMut for Cx<'_> {
    fn deref_mut(&mut self) -> &mut ExifTool {
        self.et
    }
}

impl From<Data> for Value {
    fn from(data: Data) -> Value {
        data.to_value()
    }
}
