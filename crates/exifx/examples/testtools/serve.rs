// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the calls of a Perl script: the other end of the pipes of
//! tools/testing/upstream/Image/ExifTool.pm, where the messages are described.
//!
//! The library has typed functions instead of the flexible arguments of ExifTool, so this
//! does what `ParseArguments` does in Perl.

use crate::progress::{catch, keep_panics};
use exifx::engine::extract::Source;
use exifx::engine::insert::Missing;
use exifx::engine::out::OutFile;
use exifx::engine::table::{get_tag_table, require};
use exifx::engine::tag::{TagId, TagRef};
use exifx::engine::value::{ordered_keys, ValueType};
use exifx::engine::{config, filetype, info, lists, lookup, options, registry, shortcuts};
use exifx::formats::{aes, geolocation, mwg, sony};
use exifx::perl::{collect_warnings, Hv};
use exifx::write::writer::{Dest, SetArg, SetOpts};
use exifx::{ExifTool, Info, PStr, Sv};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

/// Levels of nested values that are sent.
const MAX_LEVEL: usize = 20;
/// Number of the standard output.
const STDOUT: u32 = 1;

/// An argument of a call.
#[derive(Clone)]
enum Arg {
    Value(Sv),
    /// Number of an ExifTool object
    Object(u32),
    /// Contents of a file that is open for reading
    Contents(PStr),
    /// File that is open for reading, and perhaps for writing
    Open(OpenFile),
    /// Number of a file that is open for writing
    Output(u32),
    /// Hash with other arguments in it, such as options with a file
    Options(Vec<(PStr, Arg)>),
}

/// A file that is open in the script. It is opened again here.
#[derive(Clone)]
struct OpenFile {
    name: PathBuf,
    pos: u64,
    write: bool,
}

/// Why a call failed. Perl gets this as the message of `die`.
type Failure = String;

struct Server {
    objects: HashMap<u32, ExifTool>,
    next: u32,
    /// Files that are open for writing
    files: HashMap<u32, OutFile>,
}

pub fn main(_: &[String]) {
    keep_panics();
    require("Image::ExifTool");
    let mut server = Server { objects: HashMap::new(), next: 1, files: HashMap::new() };
    let (mut input, mut output) = (std::io::stdin().lock(), std::io::stdout().lock());
    loop {
        let mut len = [0; 4];
        if input.read_exact(&mut len).is_err() {
            return; // the script has ended
        }
        let mut request = vec![0; u32::from_be_bytes(len) as usize];
        if input.read_exact(&mut request).is_err() {
            return eprintln!("exifx: incomplete request");
        }
        let answer = server.answer(&request);
        let len = (answer.len() as u32).to_be_bytes();
        if output.write_all(&len).and_then(|_| output.write_all(&answer)).and_then(|_| output.flush()).is_err() {
            return;
        }
    }
}

// ---- messages -------------------------------------------------------------------------

/// Reads the values of a request.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes(&mut self, n: usize) -> Result<PStr, Failure> {
        let (a, b) = self.0.split_at_checked(n).ok_or("incomplete request")?;
        self.0 = b;
        Ok(a.into())
    }

    fn number(&mut self) -> Result<u32, Failure> {
        Ok(self.bytes(4)?.iter().fold(0, |n, &b| n << 8 | u32::from(b)))
    }

    fn string(&mut self) -> Result<PStr, Failure> {
        let n = self.number()?;
        self.bytes(n as usize)
    }

    fn arg(&mut self) -> Result<Arg, Failure> {
        Ok(match self.bytes(1)?[0] {
            b'O' => Arg::Object(self.number()?),
            b'F' => Arg::Contents(self.string()?),
            b'P' => {
                let write = self.bytes(1)?[0] != 0;
                let pos = self.bytes(8)?.iter().fold(0, |n, &b| n << 8 | u64::from(b));
                let name = PathBuf::from(self.string()?.to_text().into_owned());
                Arg::Open(OpenFile { name, pos, write })
            }
            b'W' => Arg::Output(self.number()?),
            b'u' => Arg::Value(Sv::Undef),
            b's' => Arg::Value(Sv::Str(self.string()?)),
            b'&' => Arg::Value(Sv::new_ref(self.value()?)),
            b'[' => {
                let n = self.number()?;
                Arg::Value(Sv::list((0..n).map(|_| self.value()).collect::<Result<_, _>>()?))
            }
            b'{' => {
                let n = self.number()?;
                let items: Vec<(PStr, Arg)> =
                    (0..n).map(|_| Ok((self.string()?, self.arg()?))).collect::<Result<_, Failure>>()?;
                if items.iter().all(|(_, v)| matches!(v, Arg::Value(_))) {
                    let value = |v| if let Arg::Value(v) = v { v } else { Sv::Undef };
                    Arg::Value(Sv::hash(items.into_iter().map(|(k, v)| (k, value(v))).collect::<Hv>()))
                } else {
                    Arg::Options(items)
                }
            }
            t => return Err(format!("unknown type {t}")),
        })
    }

    fn value(&mut self) -> Result<Sv, Failure> {
        match self.arg()? {
            Arg::Value(v) => Ok(v),
            _ => Err("objects and files can't be inside of other values".into()),
        }
    }
}

fn number(out: &mut Vec<u8>, n: usize) {
    out.extend((n as u32).to_be_bytes());
}

fn string(out: &mut Vec<u8>, s: &[u8]) {
    number(out, s.len());
    out.extend_from_slice(s);
}

fn write_value(out: &mut Vec<u8>, v: &Sv, level: usize) {
    if level > MAX_LEVEL {
        return out.push(b'u');
    }
    match v {
        Sv::Undef => out.push(b'u'),
        Sv::Ref(r) => {
            out.push(b'&');
            write_value(out, &r.borrow(), level + 1);
        }
        Sv::Array(a) => {
            let a = a.borrow();
            out.push(b'[');
            number(out, a.len());
            a.iter().for_each(|v| write_value(out, v, level + 1));
        }
        Sv::Hash(h) => {
            let h = h.borrow();
            out.push(b'{');
            number(out, h.len());
            for (k, v) in h.iter() {
                string(out, k);
                write_value(out, v, level + 1);
            }
        }
        Sv::Tag(t) => {
            // the attributes, without the table that contains it
            let items = t.keys().into_iter().filter(|k| *k != "Table").map(|k| (k.clone(), t.get(&k.to_text())));
            write_value(out, &Sv::hash(items.collect::<Hv>()), level + 1);
        }
        _ => {
            out.push(b's');
            string(out, &v.to_pstr());
        }
    }
}

// ---- calls ----------------------------------------------------------------------------

/// Arguments of methods that read a file.
#[derive(Default)]
struct Request {
    /// Name of the file
    name: Option<PStr>,
    /// Open file or data. It is used instead of the name.
    data: Option<Source>,
    tags: Vec<PStr>,
    options: Vec<(PStr, Arg)>,
    /// Position of a list of tags in the arguments. It gets the keys of the tags that were found.
    list: Option<usize>,
}

impl Request {
    fn source(&self) -> Option<Source> {
        self.data.clone().or_else(|| self.name.clone().map(Source::File))
    }
}

impl Server {
    fn answer(&mut self, request: &[u8]) -> Vec<u8> {
        let mut args = Vec::new();
        let (result, warnings) = collect_warnings(|| {
            let (name, list, a) = Server::arguments(request)?;
            args = a;
            catch(|| self.call(&name, list, &mut args)).unwrap_or_else(|panic| Err(format!("exifx: panic: {panic}\n")))
        });
        let mut out = vec![b'['];
        number(&mut out, 5);
        let results = match result {
            Ok(r) => {
                out.push(b'u');
                r
            }
            Err(message) => {
                // (without a line feed, Perl adds the line of the script)
                write_value(&mut out, &Sv::from(message), 0);
                Vec::new()
            }
        };
        write_value(&mut out, &Sv::list(results), 0);
        // arguments that are references may have been changed
        let mut changed = Vec::new();
        for (i, a) in args.iter().enumerate() {
            match a {
                Arg::Value(Sv::Ref(r)) => changed.extend([Sv::from(i), r.borrow().clone()]),
                Arg::Value(v @ (Sv::Array(_) | Sv::Hash(_))) => changed.extend([Sv::from(i), v.clone()]),
                _ => {}
            }
        }
        write_value(&mut out, &Sv::list(changed), 0);
        let mut files: Vec<_> = self.files.iter().map(|(n, f)| (*n, f.take())).filter(|(_, d)| !d.is_empty()).collect();
        files.sort_by_key(|(n, _)| *n);
        let output: Vec<Sv> = files.into_iter().flat_map(|(n, d)| [Sv::from(n), Sv::Str(d)]).collect();
        write_value(&mut out, &Sv::list(output), 0);
        write_value(&mut out, &Sv::list(warnings.into_iter().map(Sv::Str).collect()), 0);
        out
    }

    /// Split a request into the name of the function, the context and the arguments.
    fn arguments(request: &[u8]) -> Result<(String, bool, Vec<Arg>), Failure> {
        let mut r = Reader(request);
        if r.bytes(1)?[..] != b"["[..] {
            return Err("a request must be a list".into());
        }
        let n = r.number()?;
        let name = r.value()?.to_text();
        let list = r.value()?.truthy();
        let args = (2..n).map(|_| r.arg()).collect::<Result<_, _>>()?;
        Ok((name, list, args))
    }

    /// Call a function. Returns a list, of which Perl uses the last value in scalar context.
    fn call(&mut self, name: &str, list: bool, args: &mut [Arg]) -> Result<Vec<Sv>, Failure> {
        let short = name.strip_prefix("Image::ExifTool::").unwrap_or(name);
        if let Some(Arg::Object(id)) = args.first() {
            let id = *id;
            if short == "DESTROY" {
                self.objects.remove(&id);
                return Ok(Vec::new());
            }
            let mut et = self.objects.remove(&id).ok_or("unknown object")?;
            // (the object is lost after a panic)
            let result = self.method(&mut et, short, list, args);
            self.objects.insert(id, et);
            return result;
        }
        let value = |i: usize| match args.get(i) {
            Some(Arg::Value(v)) => v.clone(),
            _ => Sv::Undef,
        };
        let text = |i: usize| value(i).to_pstr();
        let group = |i: usize| value(i).defined().map(|v| v.to_pstr());
        let names = |v: Vec<PStr>| v.into_iter().map(Sv::Str).collect();
        Ok(match short {
            "new" => {
                let mut et = ExifTool::new();
                et.options.text_out = self.output(STDOUT);
                self.next += 1;
                self.objects.insert(self.next, et);
                vec![self.next.into()]
            }
            // (without an object, a new one is used)
            "ImageInfo" => {
                let mut et = ExifTool::new();
                et.options.text_out = self.output(STDOUT);
                return self.image_info(&mut et, args, 0);
            }
            "require" => {
                require(&text(0).to_text());
                Vec::new()
            }
            "config" => {
                config::run(&mut ExifTool::new(), "config", &text(0)).map_err(|e| e.to_string())?;
                Vec::new()
            }
            "variables" => {
                let langs = exifx::data::Node::root("@Image::ExifTool::langs");
                let langs = langs.into_iter().flat_map(|l| l.items().map(|n| Sv::from(n.text())).collect::<Vec<_>>());
                [exifx::EXIFTOOL_VERSION.into(), "".into()].into_iter().chain(langs).collect()
            }
            "definition" => {
                let table = get_tag_table(text(0)).ok_or("unknown table")?;
                let list: Vec<TagRef> = table.info_list(TagId::new(text(1)));
                list.first().map(Sv::from).into_iter().collect()
            }
            "GetTagName" => vec![info::get_tag_name(&text(0)).into()],
            "OrderedKeys" => match value(0) {
                Sv::Hash(h) => names(ordered_keys(&h.borrow())),
                _ => Vec::new(),
            },
            "GetShortcuts" => names(shortcuts::names()),
            "GetAllTags" => names(lists::get_all_tags(group(0).as_deref())),
            "GetWritableTags" => names(lists::get_writable_tags(group(0).as_deref())),
            "GetAllGroups" => names(lists::get_all_groups(&value(0).to_text(), false)),
            "GetDeleteGroups" => names(lists::get_delete_groups()),
            "GetFileType" => match (group(0), value(1)) {
                (None, any) => names(filetype::supported_extensions(any.is_defined() && any.to_pstr() == "0")),
                (Some(f), v) if v.truthy() => vec![filetype::get_file_description(&f).into()],
                (Some(f), any) if list => names(filetype::get_file_types(&f, any.is_defined() && any.to_pstr() == "0")),
                (Some(f), _) => filetype::get_file_type(&f).map(Sv::Str).into_iter().collect(),
            },
            "AvailableOptions" => {
                let option = |o: options::OptionInfo| {
                    let flag = if o.undocumented { vec![1.into()] } else { Vec::new() };
                    Sv::list([vec![o.name.into(), o.default, o.description.into()], flag].concat())
                };
                vec![Sv::list(options::available_options().map(option).collect())]
            }
            "AddUserDefinedTags" => {
                let tags: Hv = (1..args.len()).step_by(2).map(|i| (text(i), value(i + 1))).collect();
                let Sv::Hash(tags) = Sv::hash(tags) else { return Ok(Vec::new()) };
                vec![lookup::add_user_defined_tags(&text(0), tags).into()]
            }
            "MWG::Load" => {
                mwg::load();
                Vec::new()
            }
            "Geolocation::AddEntry" => {
                let args: Vec<Sv> = (0..args.len()).map(value).collect();
                vec![i64::from(geolocation::add_entry(&args)).into()]
            }
            "Sony::Decrypt" => {
                let mut data = target(&value(0)).to_pstr().into_vec();
                sony::decrypt(&mut data, value(1).to_int(), value(2).to_int(), value(3).to_int());
                args[0] = Arg::Value(Sv::bin(data));
                Vec::new()
            }
            "AES::Crypt" => {
                let mut data = target(&value(0)).to_pstr().into_vec();
                let (key, no_pad) = (text(1), value(3).truthy());
                let result = if value(2).truthy() {
                    let iv = value(2).to_pstr().first_chunk::<16>().copied();
                    aes::encrypt(&mut data, &key, iv, no_pad)
                } else {
                    aes::decrypt(&mut data, &key, no_pad)
                };
                args[0] = Arg::Value(Sv::bin(data));
                vec![result.map_or_else(Sv::from, |_| Sv::Undef)]
            }
            _ => return self.native(name, list, args),
        })
    }

    /// Call any function that expressions can use.
    fn native(&mut self, name: &str, list: bool, args: &mut [Arg]) -> Result<Vec<Sv>, Failure> {
        let mut et = ExifTool::new();
        let mut values: Vec<Sv> = Vec::new();
        for a in args.iter() {
            match a {
                Arg::Value(v) => values.push(v.clone()),
                _ => return Err(format!("exifx: {name} can't be called with an object")),
            }
        }
        let code = registry::find_code(name);
        let result = if list {
            et.call_code_list(&code, &mut values)
        } else {
            et.call_code(&code, &mut values).map(|v| vec![v])
        };
        for (a, v) in args.iter_mut().zip(values) {
            *a = Arg::Value(v);
        }
        result.map_err(|e| e.to_string())
    }

    /// Call a method. The first argument is the object.
    fn method(&mut self, et: &mut ExifTool, name: &str, list: bool, args: &mut [Arg]) -> Result<Vec<Sv>, Failure> {
        let value = |i: usize| match args.get(i) {
            Some(Arg::Value(v)) => v.clone(),
            _ => Sv::Undef,
        };
        let text = |i: usize| value(i).to_pstr();
        let optional = |i: usize| value(i).defined().map(|v| v.to_text());
        let names = |v: Vec<PStr>| v.into_iter().map(Sv::Str).collect::<Vec<Sv>>();
        // (an array in scalar context is the number of its elements)
        let tags = |v: Vec<PStr>| if list { names(v) } else { vec![Sv::from(v.len() as i64)] };
        Ok(match name {
            "ImageInfo" => return self.image_info(et, args, 1),
            "ExtractInfo" => {
                let r = self.request(args, 1, true)?;
                let saved = et.options.clone();
                self.set_options(et, &r.options);
                let ok = match r.source() {
                    Some(s) => et.extract_file(s, &texts(&r.tags)),
                    None => et.extract_info(),
                };
                et.options = saved;
                vec![i64::from(ok).into()]
            }
            "GetInfo" => {
                let r = self.request(args, 1, false)?;
                let saved = et.options.clone();
                self.set_options(et, &r.options);
                // (`undef` stands for the tags that were requested before)
                let again = args.len() == 2 && value(1).is_undef();
                let (info, keys) = if again { et.get_info_list() } else { et.get_info_list_for(&r.tags) };
                et.options = saved;
                update_list(args, r.list, keys);
                vec![info_value(info)]
            }
            "CombineInfo" => {
                let infos: Vec<Info> = (1..args.len()).map(|i| to_info(&value(i))).collect();
                vec![info_value(et.combine_info(&infos))]
            }
            "Options" => return self.options(et, args),
            "ClearOptions" => {
                et.clear_options();
                et.options.text_out = self.output(STDOUT);
                Vec::new()
            }
            "GetValue" => {
                let ty = match optional(2).as_deref() {
                    None => None,
                    Some("PrintConv") => Some(ValueType::PrintConv),
                    Some("ValueConv") => Some(ValueType::ValueConv),
                    Some("Both") => Some(ValueType::Both),
                    Some("Raw") => Some(ValueType::Raw),
                    Some("Bin") => Some(ValueType::Bin),
                    Some("Rational") => Some(ValueType::Rational),
                    Some(t) => return Err(format!("unknown type of value {t}")),
                };
                match ty {
                    // (in scalar context, this is the last one of the two values)
                    Some(ValueType::Both) => et.get_values(text(1), ty),
                    Some(ValueType::Bin | ValueType::Rational) => vec![et.get_value(text(1), ty)],
                    _ if list => et.get_values(text(1), ty),
                    _ => vec![et.get_value(text(1), ty)],
                }
            }
            "GetGroup" => {
                let mut values = [Sv::Et, value(1), value(2)];
                let code = registry::find_code("Image::ExifTool::GetGroup");
                let result = if list {
                    et.call_code_list(&code, &mut values)
                } else {
                    et.call_code(&code, &mut values).map(|v| vec![v])
                };
                result.map_err(|e| e.to_string())?
            }
            "GetGroups" => match value(1) {
                Sv::Hash(h) => {
                    let keys: Vec<PStr> = h.borrow().keys().cloned().collect();
                    names(et.get_groups(Some(&keys), &optional(2).unwrap_or("0".into())))
                }
                _ => names(et.get_groups(None, &optional(1).unwrap_or("0".into()))),
            },
            "GetTagList" => {
                let keys = match value(1) {
                    Sv::Hash(h) => h.borrow().keys().cloned().collect(),
                    Sv::Array(a) => a.borrow().iter().map(Sv::to_pstr).collect(),
                    // (the order may be the first argument)
                    v => {
                        let sort = optional(2).or(v.defined().map(|v| v.to_text()));
                        return Ok(tags(et.get_found_tags(sort.as_deref(), optional(3).as_deref())));
                    }
                };
                tags(et.get_tag_list(keys, optional(2).as_deref(), optional(3).as_deref()))
            }
            "GetFoundTags" => tags(et.get_found_tags(optional(1).as_deref(), optional(2).as_deref())),
            "GetRequestedTags" => tags(et.get_requested_tags().to_vec()),
            "GetDescription" => vec![et.get_description(&text(1)).into()],
            "GetTagID" => {
                let (id, lang) = et.get_tag_id(&text(1));
                match id.map(|i| i.to_sv()) {
                    Some(id) if list => vec![id, lang.map_or(Sv::Undef, Sv::Str)],
                    id => vec![id.unwrap_or("".into())],
                }
            }
            "GetTableName" => vec![et.get_table_name(&text(1)).into()],
            "GetTagIndex" => vec![et.get_tag_index(&text(1)).map_or(Sv::Undef, Sv::from)],
            "InsertTagValues" => {
                let found: Option<Vec<PStr>> = match value(2) {
                    Sv::Array(a) => Some(a.borrow().iter().map(Sv::to_pstr).collect()),
                    _ => None,
                };
                let missing = match optional(3).as_deref() {
                    None | Some("") => Missing::Empty,
                    Some("Error") => Missing::Error,
                    Some("Warn") => Missing::Warn,
                    Some(_) => Missing::Silent,
                };
                let s = et.insert_tag_values(&text(1), found.as_deref(), missing, optional(4).as_deref(), None);
                vec![s.map_or(Sv::Undef, Sv::Str)]
            }
            "SetNewValue" => {
                if args.len() < 2 {
                    et.clear_new_values();
                    return Ok(vec![1.into()]);
                }
                let options = (3..args.len()).step_by(2).map(|i| (text(i), value(i + 1)));
                let (n, error) = et.set_new_value(text(1), value(2), &set_options(options)?);
                vec![n.into(), error.map_or(Sv::Undef, Sv::Str)]
            }
            "SetNewValuesFromFile" => {
                let mut tags = Vec::new();
                for i in 2..args.len() {
                    tags.extend(set_args(&value(i))?);
                }
                let info = match args.get(1) {
                    Some(Arg::Object(id)) => {
                        let id = *id;
                        let mut source = self.objects.remove(&id).ok_or("unknown source object")?;
                        let info = et.set_new_values_from(&mut source, &tags);
                        self.objects.insert(id, source);
                        info
                    }
                    a => et.set_new_values_from_file(self.source(a).ok_or("missing source")?, &tags),
                };
                vec![info_value(info)]
            }
            "GetNewValues" | "GetNewValue" => {
                let values = et.get_new_values(text(1));
                if list { values } else { values.into_iter().take(1).collect() }
            }
            "CountNewValues" => {
                let (n, pseudo) = et.count_new_values();
                if list { vec![n.into(), pseudo.into()] } else { vec![n.into()] }
            }
            "SaveNewValues" => vec![et.save_new_values().into()],
            "RestoreNewValues" => {
                et.restore_new_values();
                Vec::new()
            }
            "SetAlternateFile" => {
                let file = value(2).defined().map(|v| v.to_pstr());
                vec![i64::from(et.set_alternate_file(&text(1).to_text(), file.as_ref())).into()]
            }
            "WriteInfo" => return self.write_info(et, args),
            "SetNewGroups" => {
                let groups: Vec<String> = (1..args.len()).map(|i| value(i).to_text()).collect();
                et.set_new_groups(&groups.iter().map(String::as_str).collect::<Vec<_>>());
                Vec::new()
            }
            "GetNewGroups" if list => names(et.get_new_groups()),
            "GetNewGroups" => vec![et.get_new_groups().len().into()],
            "SetFileModifyDate" => {
                let (time, tag, is_unix) = (value(2).defined(), optional(3), value(4).truthy());
                vec![et.set_file_modify_date(&text(1), time, tag.as_deref(), is_unix).into()]
            }
            "SetFileName" => {
                let (new, option) = (value(2).defined().map(|v| v.to_pstr()), optional(3));
                let used = value(4).defined().map(|v| v.truthy());
                vec![et.set_file_name(&text(1), new.as_ref(), option.as_deref(), used).into()]
            }
            "SetSystemTags" => vec![et.set_system_tags(&text(1)).into()],
            "BuildCompositeTags" => {
                et.build_composite_tags(value(1).truthy());
                Vec::new()
            }
            "GetAllGroups" => {
                names(lists::get_all_groups(&optional(1).unwrap_or("0".into()), et.options.hex_tag_ids.truthy()))
            }
            _ => return Err(format!("exifx: method {name} isn't supported by the test server")),
        })
    }

    fn image_info(&mut self, et: &mut ExifTool, args: &mut [Arg], first: usize) -> Result<Vec<Sv>, Failure> {
        let r = self.request(args, first, true)?;
        let saved = et.options.clone();
        self.set_options(et, &r.options);
        let source = r.source().unwrap_or(Source::File(PStr::EMPTY));
        let (info, keys) = et.image_info_list(source, &texts(&r.tags));
        et.options = saved;
        update_list(args, r.list, keys);
        Ok(vec![info_value(info)])
    }

    /// `$et->WriteInfo($source, $destination, $type)`
    fn write_info(&mut self, et: &mut ExifTool, args: &mut [Arg]) -> Result<Vec<Sv>, Failure> {
        let ty = match args.get(3) {
            Some(Arg::Value(v)) => v.clone().defined().map(|v| v.to_text()),
            _ => None,
        };
        let memory = OutFile::mem();
        let (dest, returned) = match args.get(2) {
            Some(Arg::Output(n)) => (Dest::Out(self.output(*n)), None),
            Some(Arg::Value(Sv::Ref(r))) => (Dest::Out(memory.clone()), Some(r.clone())),
            Some(Arg::Value(v)) if v.is_defined() => (Dest::Path(v.to_pstr()), None),
            _ => (Dest::Overwrite, None),
        };
        let source = self.source(args.get(1));
        match (args.get(1), &dest) {
            (Some(Arg::Open(file)), Dest::Overwrite) => {
                return file.edit(et, ty.as_deref()).map(|n| vec![n.into()]).map_err(|e| e.to_string());
            }
            (Some(Arg::Value(Sv::Ref(data))), Dest::Overwrite) => {
                let result = et.write_info(source, Dest::Out(memory.clone()), ty.as_deref());
                if result == 1 {
                    *data.borrow_mut() = Sv::Str(memory.take());
                }
                return Ok(vec![result.into()]);
            }
            _ => {}
        }
        let result = et.write_info(source, dest, ty.as_deref());
        if let Some(r) = returned {
            // (the new contents are added to the ones that the variable has)
            let old = r.borrow().to_pstr();
            *r.borrow_mut() = Sv::from([&old[..], &memory.take()].concat());
        }
        Ok(vec![result.into()])
    }

    /// File name, open file, or reference to the contents of a file.
    fn source(&self, arg: Option<&Arg>) -> Option<Source> {
        match arg? {
            Arg::Contents(d) => Some(Source::from(d.to_vec())),
            Arg::Open(f) => Some(Source::from(f.open().ok()?)),
            Arg::Value(Sv::Ref(r)) => Some(Source::from(r.borrow().to_pstr().to_vec())),
            Arg::Value(v) if v.is_defined() => Some(Source::File(v.to_pstr())),
            _ => None,
        }
    }

    /// File that is open for writing. What is written is kept in memory and sent with the
    /// answer.
    fn output(&mut self, n: u32) -> OutFile {
        self.files.entry(n).or_insert_with(OutFile::mem).clone()
    }

    /// The arguments of `ImageInfo` and similar methods, in any order: the first string is the
    /// name of the file unless `file` is false or the file was given before, others are tags.
    fn request(&mut self, args: &[Arg], first: usize, file: bool) -> Result<Request, Failure> {
        let mut r = Request::default();
        for (i, a) in args.iter().enumerate().skip(first) {
            match a {
                Arg::Options(o) => r.options.extend(o.iter().cloned()),
                Arg::Value(Sv::Hash(h)) => {
                    r.options.extend(h.borrow().iter().map(|(k, v)| (k.clone(), Arg::Value(v.clone()))));
                }
                Arg::Value(Sv::Array(a)) => {
                    r.list = Some(i);
                    r.tags.extend(a.borrow().iter().map(Sv::to_pstr));
                }
                Arg::Value(Sv::Ref(_)) | Arg::Contents(_) | Arg::Open(_) if file => {
                    r.data = r.data.or_else(|| self.source(Some(a)));
                }
                Arg::Value(v) if file && r.name.is_none() && r.data.is_none() => r.name = Some(v.to_pstr()),
                Arg::Value(v) => r.tags.push(v.to_pstr()),
                _ => return Err("don't understand an argument".into()),
            }
        }
        Ok(r)
    }

    /// Options in the arguments of a method.
    fn set_options(&mut self, et: &mut ExifTool, options: &[(PStr, Arg)]) {
        if options.iter().any(|(k, _)| k.starts_with(b"Group")) {
            et.options.remove_groups();
        }
        for (k, v) in options {
            self.set_option(et, k, v);
        }
    }

    fn set_option(&mut self, et: &mut ExifTool, name: &PStr, value: &Arg) -> Sv {
        match value {
            Arg::Output(n) => {
                et.options.text_out = self.output(*n);
                Sv::Undef
            }
            Arg::Value(v) => et.set_option(&name.to_text(), v.clone()),
            _ => Sv::Undef,
        }
    }

    /// `$et->Options($name)` or `$et->Options($name => $value, ...)`
    fn options(&mut self, et: &mut ExifTool, args: &[Arg]) -> Result<Vec<Sv>, Failure> {
        let mut old = Sv::Undef;
        for pair in args.get(1..).unwrap_or_default().chunks(2) {
            let Arg::Value(name) = &pair[0] else { return Err("the name of an option must be a string".into()) };
            old = match pair.get(1) {
                Some(v) => self.set_option(et, &name.to_pstr(), v),
                None => et.option(&name.to_text()),
            };
        }
        Ok(vec![old])
    }
}

impl OpenFile {
    fn open(&self) -> std::io::Result<File> {
        let mut file = File::options().read(true).write(self.write).open(&self.name)?;
        file.seek(SeekFrom::Start(self.pos))?;
        Ok(file)
    }

    /// Change the tags in the file. ExifTool makes the new contents in memory first as well.
    fn edit(&self, et: &mut ExifTool, ty: Option<&str>) -> std::io::Result<i64> {
        let memory = OutFile::mem();
        let result = et.write_info(Some(Source::from(File::open(&self.name)?)), Dest::Out(memory.clone()), ty);
        if result > 0 {
            std::fs::write(&self.name, memory.take())?;
        }
        Ok(result)
    }
}

// ---- conversion of arguments ------------------------------------------------------------

/// (The names of tags are always ASCII.)
fn texts(tags: &[PStr]) -> Vec<&str> {
    tags.iter().filter_map(|t| std::str::from_utf8(t).ok()).collect()
}

fn info_value(info: Info) -> Sv {
    Sv::hash(info.into_iter().collect::<Hv>())
}

fn to_info(v: &Sv) -> Info {
    match v {
        Sv::Hash(h) => h.borrow().iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        _ => Info::new(),
    }
}

/// Replace a list of requested tags with the keys of the tags that were found.
fn update_list(args: &mut [Arg], list: Option<usize>, keys: Vec<PStr>) {
    if let Some(a) = list.and_then(|i| args.get_mut(i)) {
        *a = Arg::Value(Sv::list(keys.into_iter().map(Sv::Str).collect()));
    }
}

/// An argument of `SetNewValuesFromFile`: a tag, or options for the ones that follow.
fn set_args(v: &Sv) -> Result<Vec<SetArg>, Failure> {
    Ok(match v {
        Sv::Hash(h) => {
            let items: Vec<(PStr, Sv)> = h.borrow().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            vec![SetArg::Opts(set_options(items)?)]
        }
        // (a list isn't possible, and becomes a name that no tag has)
        _ => vec![SetArg::Tag(v.to_pstr())],
    })
}

/// The value that a reference to a scalar refers to
fn target(v: &Sv) -> Sv {
    match v {
        Sv::Ref(r) => r.borrow().clone(),
        v => v.clone(),
    }
}

/// Options of `SetNewValue`
fn set_options(items: impl IntoIterator<Item = (PStr, Sv)>) -> Result<SetOpts, Failure> {
    let mut o = SetOpts::default();
    for (name, v) in items {
        let n = v.to_int();
        match &*name.to_text() {
            "Type" => {
                o.ty = match v.to_text().as_str() {
                    "PrintConv" => Some(ValueType::PrintConv),
                    "ValueConv" => Some(ValueType::ValueConv),
                    "Raw" => Some(ValueType::Raw),
                    _ => None,
                }
            }
            "AddValue" => o.add_value = n,
            "DelValue" => o.del_value = n,
            "Group" => o.group = v.defined().map(|v| v.to_pstr()),
            "Replace" => o.replace = v.defined().map(|_| n),
            "Protected" => o.protected = n,
            "EditOnly" => o.edit_only = v.truthy(),
            "EditGroup" => o.edit_group = v.truthy(),
            "Shift" => o.shift = v.defined().map(|_| n),
            "NoFlat" => o.no_flat = v.truthy(),
            "NoShortcut" => o.no_shortcut = v.truthy(),
            "ProtectSaved" => o.protect_saved = v.defined().map(|_| n),
            "IgnorePermanent" => o.ignore_permanent = v.truthy(),
            other => return Err(format!("exifx: option {other} of SetNewValue isn't supported")),
        }
    }
    Ok(o)
}
