// SPDX-License-Identifier: GPL-3.0-or-later
//! Plot tag values in SVG format. Port of `Plot.pm`.

use crate::{rx, strf, tables, EXIFTOOL_VERSION};
use crate::engine::info::Info;
use crate::engine::out::OutFile;
use crate::regex::Variable;
use crate::value::{Hv, LookUp, Str, Value};
use crate::value::num::{fmt_g, fmt_num};
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

/// Optimal number of grid lines in X and Y for a plot of 800x600.
const GRID_LINES: [f64; 2] = [20.0, 15.0];
/// Nominal width of a character (measured at 7.92).
const CHAR_WIDTH: f64 = 8.0;
/// The error for data that can't be plotted.
const DIVISION_BY_ZERO: &str = "Illegal division by zero";

/// Default size of the plot.
const SIZE: [i64; 2] = [800, 600];
/// Default margins: left, top, right and bottom.
const MARGIN: [i64; 4] = [60, 15, 15, 30];
/// Default colors of the lines.
const COLORS: [&str; 20] = [
    "red", "green", "blue", "black", "orange", "gray", "fuchsia", "brown", "turquoise", "gold", "lime", "violet",
    "maroon", "aqua", "navy", "pink", "olive", "indigo", "silver", "teal",
];
/// Default markers.
const MARKS: [&str; 10] =
    ["circle", "square", "triangle", "diamond", "star", "plus", "pentagon", "left", "down", "right"];

/// What is drawn (`type` setting).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Line,
    Scatter,
    Histogram,
}

/// A plot of the values of tags.
pub struct Plot {
    /// Why the plot couldn't be drawn.
    pub error: Option<&'static str>,
    /// A problem that didn't prevent this.
    pub warning: Option<&'static str>,
    /// Sub-document number of the tags in the information for [`Plot::add_points`].
    pub doc_num: FxHashMap<Str, i64>,
    /// Plot tags of sub-documents too (ExtractEmbedded option).
    pub extract_embedded: bool,
    /// The settings by their lower-case names. Some are lists.
    settings: Hv,
    /// Names of the variables, in the order they were found.
    names: Vec<Str>,
    /// The values of each variable.
    data: FxHashMap<Str, Vec<Option<f64>>>,
    /// First and last index of the data.
    index_range: Option<(i64, i64)>,
    /// Smallest and largest value.
    range: Option<(f64, f64)>,
    /// A warning was given because there are too many variables.
    max_tags: bool,
    /// Generator for more colors.
    random: Random,
}

/// The random number generator `drand48`.
struct Random(u64);

impl Random {
    /// The start of a sequence.
    fn new(seed: u32) -> Random {
        Random((u64::from(seed) << 16) + 0x330e)
    }

    /// A number from 0 to `max`.
    fn next(&mut self, max: u32) -> i64 {
        self.0 = (self.0.wrapping_mul(0x5_deec_e66d) + 0xb) & 0xffff_ffff_ffff;
        (f64::from(max) * (self.0 as f64 / (1u64 << 48) as f64)) as i64
    }
}

/// Append strings to the output.
macro_rules! put {
    ($out:expr, $($part:expr),+ $(,)?) => {
        $( $out.extend_from_slice(::std::convert::AsRef::<[u8]>::as_ref(&$part)); )+
    };
}

/// The text of a number.
fn n(v: f64) -> String {
    fmt_num(v + 0.0) // (no negative zero)
}

/// The integer part.
fn int(v: f64) -> f64 {
    v.trunc() + 0.0
}

/// Round a coordinate to one decimal.
fn round1(v: f64) -> f64 {
    int(v * 10.0 + 0.5) / 10.0
}

/// The default if the value is empty or zero.
fn or(val: Value, default: impl Into<Value>) -> Value {
    if val.truthy() { val } else { default.into() }
}

impl Default for Plot {
    /// A plot with the default settings.
    fn default() -> Plot {
        let settings: [(&str, Value); 16] = [
            ("cols", list(COLORS)),
            ("grid", "darkgray".into()),
            ("legend", list([0, 0])),
            ("linespacing", 20.into()),
            ("margin", list(MARGIN)),
            ("marks", list(MARKS)),
            ("nbins", 20.into()),
            ("size", list(SIZE)),
            ("stroke", 1.into()),
            ("style", "".into()),
            ("text", "black".into()),
            ("title", "".into()),
            ("txtpad", list([10, 10])),
            ("type", "line".into()),
            ("xlabel", "".into()),
            ("ylabel", "".into()),
        ];
        Plot {
            error: None,
            warning: None,
            doc_num: FxHashMap::default(),
            extract_embedded: false,
            settings: settings.into_iter().map(|(name, val)| (name.into(), val)).collect(),
            names: Vec::new(),
            data: FxHashMap::default(),
            index_range: None,
            range: None,
            max_tags: false,
            random: Random::new(141),
        }
    }
}

fn list<T: Into<Value>>(items: impl IntoIterator<Item = T>) -> Value {
    Value::list(items.into_iter().map(Into::into).collect())
}

impl Plot {
    fn get(&self, name: &str) -> Value {
        self.settings.get(name.as_bytes()).cloned().unwrap_or_default()
    }

    fn num(&self, name: &str) -> f64 {
        self.get(name).to_num()
    }

    /// Value of a setting that is only used if it is defined.
    fn limit(&self, name: &str) -> Option<f64> {
        self.get(name).defined().map(|v| v.to_num())
    }

    fn list(&self, name: &str) -> Vec<Value> {
        self.get(name).as_list().map_or_else(Vec::new, |l| l.clone())
    }

    fn kind(&self) -> Kind {
        match self.get("type").to_str().first() {
            Some(b's') => Kind::Scatter,
            Some(b'h') => Kind::Histogram,
            _ => Kind::Line,
        }
    }

    /// Change settings ("name=value,name=value...").
    pub fn settings(&mut self, set: &Value) {
        if !set.truthy() {
            return;
        }
        for item in rx!(r",\s*").split(&set.to_str(), 0) {
            let Some(m) = rx!(r"^([a-z].*?)(=(.*))?$"; "i").captures(&item) else { continue };
            let name = m[1].to_ascii_lowercase();
            let val = m.get(3);
            if let Some(Value::Array(list)) = self.settings.get(&name[..]).cloned() {
                if let Some(val) = val {
                    self.set_list(&name, &mut list.borrow_mut(), val);
                }
                continue;
            }
            let val = match val {
                None => Value::Int(1), // default to 1 if no "="
                Some(b"") => Value::Undef,
                Some(v) => escape(v).into(),
            };
            self.settings.insert(name.into(), val);
        }
    }

    /// Change the items of a setting that is a list. Items without a value aren't changed.
    fn set_list(&mut self, name: &[u8], list: &mut Vec<Value>, val: &[u8]) {
        let is_num = list.first().is_some_and(|v| rx!(r"^\d+$").is_match(&v.to_str()));
        // allow numbers to also be separated by 'x'
        let sep = if is_num { rx!(r"\s*[x\s\/+]\s*") } else { rx!(r"\s*[\s\/+]\s*") };
        for (i, val) in sep.split(val, 0).into_iter().enumerate() {
            let mut val = Str::from(val.to_ascii_lowercase());
            if val.is_empty() {
                continue;
            }
            if name == b"marks" {
                match marker(&val, i) {
                    Some(mark) => val = mark,
                    None => {
                        self.warning = Some("Invalid marker name");
                        continue;
                    }
                }
            }
            if list.len() <= i {
                list.resize(i + 1, Value::Undef);
            }
            list[i] = val.into();
        }
    }

    /// Add the values of these tags from the information of a
    /// file.
    pub fn add_points(&mut self, info: &Info, tags: &[Str]) {
        if !self.get("type").truthy() {
            self.settings.insert("type".into(), "line".into());
        }
        let is_scatter = self.kind() == Kind::Scatter;
        let split = self.get("split");
        let mut tags: VecDeque<Str> = tags.iter().cloned().collect();
        let mut lists: FxHashMap<Str, Value> = FxHashMap::default(); // values that were split
        let mut vals: VecDeque<Str> = VecDeque::new();
        let (mut tag, mut name) = (Str::EMPTY, Str::EMPTY);
        let mut index: Option<usize> = None;
        let mut group_len = 0; // number of items in each part of the list
        let mut num: FxHashMap<Str, i64> = FxHashMap::default();
        loop {
            let mut val = if let Some(val) = vals.pop_front() {
                if !rx!(r"^[+-]?(?=\.?\d)\d*\.?\d*(?:e[+-]?\d+)?$").is_match(&val) {
                    continue;
                }
                val
            } else {
                let Some(next) = tags.pop_front().filter(Str::truthy) else { break };
                tag = next;
                // remove index number
                name = tag.slice(..tag.iter().position(u8::is_ascii_whitespace).unwrap_or(tag.len()));
                match lists.get(&tag).or_else(|| info.get(&tag)).cloned().unwrap_or_default() {
                    Value::Array(list) => {
                        let i = index.map_or(0, |i| i + 1);
                        let Some(item) = list.borrow().get(i).cloned().and_then(Value::defined) else {
                            index = None;
                            group_len = 0;
                            continue;
                        };
                        index = Some(i);
                        let shown = if group_len > 0 { i % group_len } else { i };
                        name = [&name[..], format!("[{shown}]").as_bytes()].concat().into();
                        tags.push_front(tag.clone()); // will continue with this tag later
                        item.to_str()
                    }
                    Value::Undef => continue,
                    val if val.is_ref() && !val.is_scalar_ref() => continue,
                    val => val.data(), // (handles binary values)
                }
            };
            // ignore non-floating-point values
            let m = rx!(r"^[+-]?(?=\.?\d)\d*\.?\d*(?:e[+-]?\d+)?([ ,;\t\n\r]+|$)"; "i").captures(&val);
            let Some(m) = m else { continue };
            if !m[1].is_empty() {
                // split a string of numbers into separate plot points (eg. histogram tags)
                let items = rx!(r"[ ,;\t\n\r][\n\r]? *").split(&val, 0);
                if split.truthy() {
                    // make an array
                    lists.insert(tag.clone(), Value::list(items.into_iter().map(Value::Str).collect()));
                    tags.push_front(tag.clone());
                    // split into lists of 'split' elements if split > 1
                    if split.to_num() > 1.0 {
                        group_len = split.to_int().max(0) as usize;
                    }
                    continue;
                }
                vals = items.into();
                val = vals.pop_front().unwrap_or_default();
            }
            let doc = self.doc_num.get(&tag).copied().unwrap_or(0);
            if doc != 0 && !self.extract_embedded {
                continue;
            }
            let val = Value::Str(val).to_num();
            if !self.data.contains_key(&name) {
                if !self.add_name(&name) {
                    continue;
                }
                let (_, last) = *self.index_range.get_or_insert((doc, doc));
                num.insert(name.clone(), last);
            } else {
                let last = self.index_range.map_or(0, |r| r.1);
                num.entry(name.clone())
                    // keep documents synchronized if some tags are missing
                    .and_modify(|n| *n = if doc != 0 && *n < doc { doc } else { *n + 1 })
                    .or_insert(last + 1);
            }
            let first = self.index_range.map_or(0, |r| r.0);
            if let Ok(i) = usize::try_from(num[&name] - first) {
                let data = self.data.entry(name.clone()).or_default();
                if data.len() <= i {
                    data.resize(i + 1, None);
                }
                data[i] = Some(val);
            }
            if !(is_scatter && self.names.first() == Some(&name)) {
                let (min, max) = self.range.get_or_insert((val, val));
                *min = min.min(val);
                *max = max.max(val);
            }
        }
        // start next file at x value so far
        if let Some((_, last)) = &mut self.index_range {
            *last = num.values().copied().fold(*last, i64::max);
        }
    }

    /// Add a variable, unless there are too many.
    fn add_name(&mut self, name: &Str) -> bool {
        let (kind, multi) = (self.kind(), self.get("multi").truthy());
        let one = kind == Kind::Histogram && !multi;
        if self.names.len() >= if one { 1 } else { 20 } + usize::from(kind == Kind::Scatter) {
            if !self.max_tags {
                self.warning = Some(if one {
                    "Use the Multi setting to make a separate histogram for each dataset"
                } else {
                    "Too many variables to plot all of them"
                });
                self.max_tags = true;
            }
            return false;
        }
        self.names.push(name.clone());
        true
    }

    /// `Draw`: write the SVG file. The output isn't valid if this sets `error`.
    pub fn draw(&mut self, out: &OutFile) {
        let mut svg = Vec::new();
        self.error = self.draw_all(&mut svg).err();
        if !out.write(svg) && self.error.is_none() {
            self.error = Some("Error writing output plot file");
        }
    }

    fn draw_all(&mut self, svg: &mut Vec<u8>) -> Result<(), &'static str> {
        let (Some(range), Some(index_range)) = (self.range, self.index_range) else {
            return Err("Nothing to plot");
        };
        let kind = self.kind();
        let is_scatter = usize::from(kind == Kind::Scatter);
        let default_style = if kind == Kind::Histogram { "line+fill" } else { "line" };
        let style = or(self.get("style"), default_style).to_str();
        if !(rx!(r"\b[mpl]").is_match(&style) || kind == Kind::Histogram && rx!(r"\bf").is_match(&style)) {
            return Err("Invalid plot Style setting");
        }
        // number of columns, followed by the number of variables in each plot
        let multi = self.get("multi").to_str();
        let mut multi = rx!(r"\d+").captures_iter(&multi).map(|m| m.int(0).max(0) as usize);
        let columns = multi.next().unwrap_or(0);
        let counts: Vec<usize> = multi.map(|n| n.max(1)).collect();
        let mut num_plots = 0;
        let mut is_grouped = false;
        if columns > 0 {
            let mut n = 0;
            while n + is_scatter < self.names.len() {
                let count = counts.get(num_plots).copied().unwrap_or(1);
                n += count;
                is_grouped |= count > 1;
                num_plots += 1;
            }
        } else {
            num_plots = 1;
        }
        let full_size = self.list("size");
        let mut size = [0, 1].map(|i| full_size.get(i).map_or(0.0, Value::to_num));
        let mut full_height = full_size.get(1).cloned().unwrap_or_default();
        if columns > 0 {
            let columns = columns as f64;
            full_height = Value::Num(size[1] * int((num_plots as f64 + columns - 1.0) / columns) / columns);
            size = size.map(|s| s / columns);
        }
        let (width, height) = (full_size.first().map_or(Str::EMPTY, Value::to_str), full_height.to_str());
        let title = or(self.get("title"), format!("Plot by ExifTool {}", EXIFTOOL_VERSION));
        put!(svg, "<?xml version=\"1.0\" standalone=\"no\"?>\n");
        put!(svg, "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 20010904//EN\"");
        put!(svg, " \"http://www.w3.org/TR/2001/REC-SVG-20010904/DTD/svg10.dtd\">\n");
        put!(svg, "<svg version=\"1.1\" xmlns=\"http://www.w3.org/2000/svg\"");
        put!(svg, " width=\"", width, "\" height=\"", height, "\"\n preserveAspectRatio=\"xMidYMid meet\"");
        put!(svg, " viewBox=\"0 0 ", width, " ", height, "\">\n<title>", title.to_str(), "</title>");

        // loop through all plots
        let mut names: VecDeque<Str> = self.names.iter().skip(is_scatter).cloned().collect();
        let mut drawing = Drawing {
            svg,
            kind,
            style,
            size,
            is_multi: columns > 0,
            is_grouped,
            x: Axis { min: index_range.0 as f64, max: index_range.1 as f64, spacing: 0.0 },
            y: Axis { min: range.0, max: range.1, spacing: 0.0 },
        };
        for i in 0..num_plots {
            let x_name = self.names.first().filter(|_| is_scatter > 0).cloned();
            let plot_names = if num_plots > 1 {
                let (x, y) = ((i % columns) as f64 * size[0], (i / columns) as f64 * size[1]);
                put!(drawing.svg, "\n<g transform='translate(", n(x), ",", n(y), ")'>");
                // (undefined names are added if there aren't enough)
                let count = counts.get(i).copied().unwrap_or(1);
                let list: Vec<Str> = (0..count).map(|_| names.pop_front().unwrap_or_default()).collect();
                let vals = list.iter().filter_map(|n| self.data.get(n)).flatten().flatten();
                if let Some((min, max)) = min_max(vals) {
                    (drawing.y.min, drawing.y.max) = (min, max);
                }
                list
            } else {
                names.iter().cloned().collect()
            };
            drawing.draw(self, x_name, &plot_names)?;
            if num_plots > 1 {
                put!(drawing.svg, "\n</g>");
            }
        }
        put!(svg, "</svg>\n");
        Ok(())
    }
}

/// Smallest and largest value, if there are any.
fn min_max<'a>(vals: impl Iterator<Item = &'a f64>) -> Option<(f64, f64)> {
    vals.fold(None, |range, &v| match range {
        None => Some((v, v)),
        Some((min, max)) => Some((if min > v { v } else { min }, if max < v { v } else { max })),
    })
}

/// Escape necessary XML characters, but allow a numerical entity.
fn escape(val: &[u8]) -> Str {
    let escaped = rx!(r"[&><]").replace_all(val, |m| {
        Str::from(match &m[0] {
            b"&" => "&amp;",
            b"<" => "&lt;",
            _ => "&gt;",
        })
    });
    let Some(val) = escaped else { return val.into() };
    let entity = rx!(r"&amp;(#(\d+|x[0-9a-fA-F]+);)").replace(&val, |m| [b"&", &m[1]].concat().into());
    entity.unwrap_or(val)
}

/// Full specification of a marker ("name-fill-color-opacity"), where the name may be shortened.
/// `None` if there is no such marker.
fn marker(val: &[u8], i: usize) -> Option<Str> {
    let mut parts = rx!(r"-").split(val, 0);
    match parts.first_mut().filter(|p| !p.is_empty() && **p != "0") {
        Some(name) if name.starts_with(b"n") => *name = "none".into(),
        Some(name) => {
            thread_local!(static NAME: Variable = const { Variable::new() });
            let re = NAME.with(|v| v.compile(&[b"^", &name[..]].concat(), "")).ok()?;
            *name = MARKS.iter().find(|m| re.is_match(m.as_bytes())).copied()?.into();
        }
        None => {
            // cycle through default markers if none specified
            let name = Str::from(MARKS[i % MARKS.len()]);
            if parts.is_empty() {
                parts.push(name);
            } else {
                parts[0] = name;
            }
        }
    }
    Some(parts.join(&b'-').into())
}

/// Calculate a nice round number for grid spacing: 1, 2 or 5 * 10^x. With `next`, this is the
/// next number after the given one, otherwise the nearest.
fn grid_spacing(nominal: f64, next: bool) -> f64 {
    let s = strf!("%.3e", nominal);
    let digit = s.first().filter(|d| d.is_ascii_digit()).map_or(0, |d| d - b'0');
    let exp = s.iter().rposition(|&b| b == b'e').map_or(0, |i| Value::Str(s.slice(i + 1..)).to_int());
    let (digit, exp) = match digit {
        0 | 1 if next => (2, exp),
        2..=4 if next => (5, exp),
        _ if next => (1, exp + 1),
        3..=7 => (5, exp),
        8.. => (1, exp + 1),
        _ => (digit, exp),
    };
    let text = if exp >= 0 {
        format!("{digit}{}", "0".repeat(exp as usize))
    } else {
        format!(".{}{digit}", "0".repeat((-exp - 1) as usize))
    };
    Value::from(text).to_num()
}

/// Range and grid spacing of an axis.
#[derive(Clone, Copy)]
struct Axis {
    min: f64,
    max: f64,
    spacing: f64,
}

impl Axis {
    /// The range, which is adjusted if necessary to make the difference positive.
    fn range(&mut self) -> f64 {
        if self.min >= self.max {
            self.min = (self.min + self.max) / 2.0;
            if self.min != 0.0 {
                self.min -= 0.5;
            }
            self.max = self.min + 1.0;
        }
        self.max - self.min
    }

    /// Leave a bit of a margin but don't pass 0.
    fn add_margin(&mut self, lines: f64) {
        let margin = (self.max - self.min) / (lines * 2.0);
        self.min = if self.min >= 0.0 && self.min < margin { 0.0 } else { self.min - margin };
        self.max = if self.max <= 0.0 && -self.max < margin { 0.0 } else { self.max + margin };
    }

    /// Expand to the nearest even multiple of our grid spacing.
    fn round_min(&mut self) {
        let n = self.min / self.spacing;
        self.min = int(if self.min > 0.0 { n } else { n - 0.9999 }) * self.spacing;
    }

    fn round_max(&mut self) {
        let n = self.max / self.spacing;
        self.max = int(if self.max > 0.0 { n + 0.9999 } else { n }) * self.spacing;
    }

    /// Set the grid spacing. It must be possible to divide by it.
    fn set_spacing(&mut self, nominal: f64) -> Result<(), &'static str> {
        self.spacing = grid_spacing(nominal, false);
        if self.spacing > 0.0 && self.spacing.is_finite() { Ok(()) } else { Err(DIVISION_BY_ZERO) }
    }

    /// Use the limits that were set by the user.
    fn set_limits(&mut self, min: Option<f64>, max: Option<f64>) {
        self.min = min.unwrap_or(self.min);
        self.max = max.unwrap_or(self.max);
    }
}

/// State for drawing one plot after the other.
struct Drawing<'a> {
    svg: &'a mut Vec<u8>,
    kind: Kind,
    style: Str,
    /// Width and height of each plot.
    size: [f64; 2],
    /// Each plot has only some of the variables.
    is_multi: bool,
    /// There are plots with more than one variable.
    is_grouped: bool,
    x: Axis,
    y: Axis,
}

/// Texts of a plot.
struct Labels {
    title: Value,
    x: Value,
    y: Value,
    has_legend: bool,
}

/// Dimensions and settings of the plot that is being drawn.
struct Layout {
    /// Left, top, right and bottom margins around plot area.
    margin: Vec<Value>,
    /// Size of the plot area.
    width: f64,
    height: f64,
    /// Size of a unit of the axes.
    x_scale: f64,
    y_scale: f64,
    line_spacing: f64,
    /// Padding between text and x,y scale.
    text_pad: [f64; 2],
    stroke: f64,
    /// Colour of the grid, and of the text and frame.
    grid: Str,
    text: Str,
    /// Spacing of the labels at the x axis if it isn't the grid spacing.
    x_label_spacing: Option<f64>,
}

impl Layout {
    fn margin(&self, i: usize) -> f64 {
        self.margin.get(i).map_or(0.0, Value::to_num)
    }

    fn margin_text(&self, i: usize) -> Str {
        self.margin.get(i).map_or(Str::EMPTY, Value::to_str)
    }
}

impl Drawing<'_> {
    fn draw(&mut self, plot: &mut Plot, x_name: Option<Str>, names: &[Str]) -> Result<(), &'static str> {
        let labels = self.labels(plot, x_name.as_ref(), names);
        // make room for title/labels
        let mut margin = plot.list("margin");
        margin.resize(4, Value::Undef);
        let line_spacing = plot.num("linespacing");
        for (i, text, lines) in [(1, &labels.title, 1.5), (3, &labels.x, 1.0), (0, &labels.y, 1.0)] {
            if text.truthy() {
                margin[i] = Value::Num(margin[i].to_num() + line_spacing * lines);
            }
        }
        // calculate optimal number of X/Y grid lines
        let inner = |size: f64, margin: &[Value], i: usize| size - margin[i].to_num() - margin[i + 2].to_num();
        let mut lines = [0.0; 2];
        let default_margin = MARGIN.map(Value::Int);
        for i in 0..2 {
            lines[i] = GRID_LINES[i] * inner(self.size[i], &margin, i) / inner(SIZE[i] as f64, &default_margin, i);
            if lines[i] <= 0.0 {
                return Err("Invalid plot size");
            }
        }
        let x_data = x_name.and_then(|n| plot.data.get(&n).cloned()).unwrap_or_default();
        self.set_ranges(plot, lines, &x_data)?;
        // generate random colors if we need more
        let mut colors = plot.list("cols");
        while colors.len() < names.len() + usize::from(self.kind == Kind::Scatter) {
            let [r, g, b] = [(); 3].map(|()| plot.random.next(220));
            colors.push(format!("#{r:02x}{g:02x}{b:02x}").into());
        }
        plot.settings.insert("cols".into(), Value::list(colors.clone()));
        let colors: Vec<Str> = colors.iter().map(Value::to_str).collect();

        let bins = self.set_grid(plot, lines, names)?;
        let (width, height) = (inner(self.size[0], &margin, 0), inner(self.size[1], &margin, 1));
        let y_range = self.y.range();
        let x_range = self.x.range();
        let pad = plot.list("txtpad");
        let mut layout = Layout {
            margin,
            width,
            height,
            x_scale: width / x_range,
            y_scale: height / y_range,
            line_spacing,
            text_pad: [0, 1].map(|i| pad.get(i).map_or(0.0, Value::to_num)),
            stroke: plot.num("stroke"),
            grid: plot.get("grid").to_str(),
            text: plot.get("text").to_str(),
            x_label_spacing: None,
        };
        let marks = self.definitions(plot, &layout, names, &colors);
        self.labels_and_x_axis(&mut layout, &labels);
        self.y_axis(&layout);
        self.legend(plot, &layout, &labels, names, &colors, &marks);
        self.datasets(plot, &layout, names, &colors, &marks, &x_data, bins.as_deref());
        Ok(())
    }

    /// Set reasonable default titles and labels.
    fn labels(&self, plot: &Plot, x_name: Option<&Str>, names: &[Str]) -> Labels {
        let is_default = |v: &Value| v.is_defined() && !v.truthy();
        let mut l = Labels { title: plot.get("title"), x: plot.get("xlabel"), y: plot.get("ylabel"), has_legend: true };
        let is_histogram = self.kind == Kind::Histogram;
        if let (Some(x), [y], false) = (x_name, names, self.is_multi) {
            if is_default(&l.title) {
                l.title = [&y[..], b" vs ", x].concat().into();
            }
        }
        if (x_name.is_some() || is_histogram) && is_default(&l.x) {
            l.x = x_name.or(names.first()).cloned().unwrap_or_default().into();
            l.has_legend = !is_histogram;
        }
        if let ([name], true, false) = (names, is_default(&l.y), self.is_grouped) {
            l.y = if is_histogram { "Count".into() } else { name.into() };
            l.has_legend &= is_histogram;
        }
        l.has_legend &= !is_histogram;
        l
    }

    /// Determine the range of the axes.
    fn set_ranges(&mut self, plot: &Plot, lines: [f64; 2], x_data: &[Option<f64>]) -> Result<(), &'static str> {
        let (x_min, x_max) = (plot.limit("xmin"), plot.limit("xmax"));
        if self.kind == Kind::Scatter {
            if x_min.is_none() || x_max.is_none() {
                if let Some((min, max)) = min_max(x_data.iter().flatten()) {
                    (self.x.min, self.x.max) = (min, max);
                }
                self.x.add_margin(lines[0]);
            }
            self.x.set_limits(x_min, x_max);
        } else {
            // shift x range to correspond with index in data list
            self.x.max -= self.x.min;
            self.x.min = 0.0;
        }
        if self.kind == Kind::Histogram {
            if plot.num("nbins") <= 0.0 {
                return Err("Invalid number of histogram bins");
            }
            // y axis becomes histogram x axis after binning
            self.y.set_limits(x_min, x_max);
        } else {
            // leave a bit of a margin above/below data when autoscaling
            self.y.add_margin(lines[1]);
            // adjust to user-defined range if specified
            self.y.set_limits(plot.limit("ymin"), plot.limit("ymax"));
        }
        Ok(())
    }

    /// Determine the grid spacing (nice even numbers), and round the range of the axes to
    /// multiples of it. Returns the contents of the bins for a histogram.
    fn set_grid(&mut self, plot: &Plot, lines: [f64; 2], names: &[Str]) -> Result<Option<Vec<f64>>, &'static str> {
        let range = self.y.range();
        let x_range = self.x.range();
        let is_histogram = self.kind == Kind::Histogram;
        self.y.set_spacing(range / if is_histogram { plot.num("nbins") } else { lines[1] })?;
        self.y.round_min();
        self.y.round_max();
        let mut bins = None;
        if is_histogram {
            let hist = self.bin_histogram(names.first().and_then(|n| plot.data.get(n)))?;
            self.x = self.y;
            (self.y.min, self.y.max) = (0.0, 0.0);
            let y_max = plot.get("ymax");
            if y_max.truthy() {
                self.y.max = y_max.to_num();
            } else if let Some((_, max)) = min_max(hist.iter()) {
                self.y.max = max; // find max count
            }
            let range = self.y.range();
            self.y.set_spacing(range / lines[1])?;
            self.y.round_max();
            bins = Some(hist);
        } else {
            self.x.set_spacing(x_range / lines[0])?;
        }
        if self.kind == Kind::Scatter {
            self.x.round_min();
            self.x.round_max();
        }
        Ok(bins)
    }

    /// Count the values in each interval of the y axis.
    fn bin_histogram(&self, data: Option<&Vec<Option<f64>>>) -> Result<Vec<f64>, &'static str> {
        let Axis { min, max, spacing } = self.y;
        let num = int((max - min) / spacing + 0.5);
        if num < 1.0 {
            return Err(DIVISION_BY_ZERO);
        }
        let mut bins = vec![0.0; num as usize];
        for val in data.into_iter().flatten().flatten() {
            let i = (val - min) / spacing;
            if i >= 0.0 && i <= num + 0.00001 {
                bins[(i as usize).min(num as usize - 1)] += 1.0;
            }
        }
        Ok(bins)
    }

    /// Write the definitions of the clipping area and the markers, and the style. Returns the ID
    /// of the marker for each variable.
    fn definitions(&mut self, plot: &Plot, l: &Layout, names: &[Str], colors: &[Str]) -> Vec<Option<String>> {
        let svg = &mut *self.svg;
        put!(svg, "\n<!-- Definitions -->\n<defs>\n<clipPath id='plot-area'>");
        let border = 6.0 * l.stroke;
        put!(svg, "<rect x='", n(l.margin(0) - border), "' y='", n(l.margin(1) - border));
        put!(svg, "' width='", n(l.width + 12.0 * l.stroke), "' height='", n(l.height + 12.0 * l.stroke));
        put!(svg, "'/></clipPath>");
        let mut ids = vec![None; names.len()];
        // 'm' for 'marker' or 'p' for 'point' (undocumented)
        if rx!(r"\b[mp]").is_match(&self.style) {
            let markers = plot_markers(plot, &self.style, names.len(), colors);
            for (i, mark) in markers.iter().enumerate() {
                let Some(mark) = mark else { continue }; // skip 'none' or unrecognized marker name
                // don't re-define mark if it is the same as a previous one
                if let Some(same) = markers[..i].iter().position(|m| m.as_ref() == Some(mark)) {
                    ids[i] = ids[same].clone();
                    continue;
                }
                put!(svg, format!("\n<marker id='mark{i}' markerWidth='8' markerHeight='8' refX='4' refY='4'>\n"));
                put!(svg, mark, "\n</marker>");
                ids[i] = Some(format!("mark{i}"));
            }
            put!(svg, "\n</defs>\n<style>");
            for (i, _) in ids.iter().enumerate().filter(|(i, id)| **id == Some(format!("mark{i}"))) {
                put!(svg, format!("\n  path.mark{i} {{ marker: url(#mark{i}) }}"));
            }
        } else {
            put!(svg, "\n</defs>\n<style>");
        }
        put!(svg, "\n  text { fill: ", l.text, " }\n</style>");
        let background = plot.get("bkg");
        if background.truthy() {
            put!(svg, "\n<rect x='0' y='0' width='", n(self.size[0]), "' height='", n(self.size[1]));
            put!(svg, "' fill='", background.to_str(), "'/>");
        }
        ids
    }

    /// Write the title, the labels of the axes, and the x axis with its grid lines.
    fn labels_and_x_axis(&mut self, l: &mut Layout, labels: &Labels) {
        let svg = &mut *self.svg;
        put!(svg, "\n<!-- X axis -->\n<g dominant-baseline='hanging' text-anchor='middle'>");
        let y = round1(l.margin(1) + l.height + l.text_pad[1]);
        let x = round1(l.margin(0) + l.width / 2.0);
        if labels.title.truthy() {
            put!(svg, "\n<text x='", n(x), "' y='14' font-size='150%'>", labels.title.to_str(), "</text>");
        }
        if labels.x.truthy() {
            put!(svg, "\n<text x='", n(x), "' y='", n(y + l.line_spacing), "'>", labels.x.to_str(), "</text>");
        }
        if labels.y.truthy() {
            let y = n(l.margin(1) + l.height / 2.0);
            put!(svg, "\n<text x='10' y='", y, "' transform='rotate(-90,10,", y, ")'>", labels.y.to_str(), "</text>");
        }
        l.x_label_spacing = self.x_label_spacing(l.width);
        let mut grid = Grid::default();
        let x_range = self.x.max - self.x.min;
        let mut val = int(self.x.min / self.x.spacing - 1.0) * self.x.spacing;
        loop {
            let x = round1(l.margin(0) + (val - self.x.min) * l.width / x_range);
            if x > l.margin(0) + l.width + 0.5 {
                break;
            }
            if x >= l.margin(0) - 0.5 {
                let mut height = l.height;
                let has_label = l.x_label_spacing.is_none_or(|s| {
                    let n = val / s;
                    (n - int(n + if val > 0.0 { 0.5 } else { -0.5 })).abs() < 0.01
                });
                if has_label {
                    put!(self.svg, "\n<text x='", n(x), "' y='", n(y), "'>", fmt_g(val, 6, false, false), "</text>");
                    height += l.text_pad[1] / 2.0;
                }
                grid.add(&[b"M", n(x).as_bytes(), b" ", &l.margin_text(1), b" v", n(height).as_bytes(), b" "].concat());
            }
            if !advance(&mut val, self.x.spacing) {
                break;
            }
        }
        put!(self.svg, "\n<path stroke='", l.grid, "' stroke-width='0.5' d='\n", grid.path, "'/>");
    }

    /// Increase the spacing of the labels at the x axis until they fit. `None` if every grid line
    /// can have a label.
    fn x_label_spacing(&self, width: f64) -> Option<f64> {
        let mut spacing = self.x.spacing;
        let mut changed = None;
        loop {
            // find longest label at current spacing
            let mut val = int(self.x.max / spacing + 0.5) * spacing; // get value of last x label
            let mut len = 0;
            for _ in 0..3 {
                len = len.max(fmt_g(val, 6, false, false).len());
                val -= spacing;
            }
            if spacing >= (len as f64 + 1.0) * CHAR_WIDTH * (self.x.max - self.x.min) / width || !spacing.is_finite() {
                return changed;
            }
            // increase label spacing by one increment and try again
            spacing = grid_spacing(spacing, true);
            changed = Some(spacing);
        }
    }

    /// Write the y axis with its grid lines, and the x axis if it is within the plot.
    fn y_axis(&mut self, l: &Layout) {
        let svg = &mut *self.svg;
        put!(svg, "\n</g>\n<!-- Y axis -->\n<g dominant-baseline='middle' text-anchor='end'>");
        let x = n(round1(l.margin(0) - l.text_pad[0]));
        let (grid_x, grid_width) = (l.margin(0) - l.text_pad[0] / 2.0, l.width + l.text_pad[0] / 2.0);
        let mut grid = Grid::default();
        let mut has_zero = false;
        let half = self.y.spacing / 2.0;
        let mut val = self.y.min;
        loop {
            let y = round1(l.margin(1) + l.height - (val - self.y.min) * l.y_scale);
            if y < l.margin(1) - 0.5 {
                break;
            }
            if val < half && val > -half {
                val = 0.0; // (avoid round-off errors)
                has_zero = true; // redraw x axis later
            }
            put!(svg, "\n<text x='", x, "' y='", n(y), "'>", fmt_g(val, 6, false, false), "</text>");
            grid.add(format!("M{} {} h{} ", n(grid_x), n(y), n(grid_width)).as_bytes());
            if !advance(&mut val, self.y.spacing) {
                break;
            }
        }
        if has_zero && self.y.min != 0.0 {
            let y = l.margin(1) + l.height + self.y.min * l.y_scale;
            put!(svg, "\n<path stroke='", l.text, "' d='M", l.margin_text(0), " ", n(y), " h", n(l.width), "'/>");
        }
        put!(svg, "\n<path stroke='", l.grid, "' stroke-width='0.5' d='\n", grid.path, "'/>");
    }

    /// Write the frame of the plot and the legend.
    fn legend(
        &mut self,
        plot: &Plot,
        l: &Layout,
        labels: &Labels,
        names: &[Str],
        colors: &[Str],
        ids: &[Option<String>],
    ) {
        let svg = &mut *self.svg;
        put!(svg, "\n</g>\n<!-- Plot box and legend -->\n<g dominant-baseline='middle' text-anchor='start'>");
        let (width, height) = (n(l.width), n(l.height));
        put!(svg, "\n<path stroke='", l.text, "' fill='none' d='M", l.margin_text(0), " ", l.margin_text(1));
        put!(svg, " l0 ", height, " ", width, " 0 0 -", height, " z'/>");
        if !labels.has_legend {
            return;
        }
        let offset = plot.list("legend");
        let offset = |i: usize| offset.get(i).map_or(0.0, Value::to_num);
        let line = if rx!(r"\bl").is_match(&self.style) {
            " l-20 0".into()
        } else {
            strf!(" m%.4g 0", -5.0 * l.stroke)
        };
        // (wider for line-only style so colour is more visible)
        let stroke = n(if rx!(r"\bm").is_match(&self.style) { 1.5 } else { 2.0 } * l.stroke);
        for (i, name) in names.iter().enumerate() {
            let x = n(self.size[0] - l.margin(2) - 175.0 + offset(0));
            let y = n(l.margin(1) + offset(1) + 15.0 + l.line_spacing * (i as f64 + 0.5));
            put!(svg, "\n<path");
            if let Some(id) = &ids[i] {
                put!(svg, " marker-end='url(#", id, ")' fill='none'");
            }
            put!(svg, " stroke-width='", stroke, "' stroke='", colors[i], "' d='M", x, " ", y, " m-7 -1", line, "'/>");
            put!(svg, "\n<text x='", x, "' y='", y, "'>", name, "</text>");
        }
    }

    /// Write the data.
    fn datasets(
        &mut self,
        plot: &Plot,
        l: &Layout,
        names: &[Str],
        colors: &[Str],
        ids: &[Option<String>],
        x_data: &[Option<f64>],
        bins: Option<&[f64]>,
    ) {
        let svg = &mut *self.svg;
        let y0 = l.margin(1) + l.height + self.y.min * l.y_scale;
        let has_lines = rx!(r"\bl").is_match(&self.style);
        let mut fill = Vec::new();
        let (x0, x_scale, first, last) = match (self.kind, bins) {
            (Kind::Scatter, _) => (l.margin(0) - self.x.min * l.x_scale, l.x_scale, 0, x_data.len() as i64 - 1),
            (_, Some(bins)) => {
                if rx!(r"\bf").is_match(&self.style) {
                    let marks = plot.list("marks");
                    let opacity = rx!(r"-").split(&marks.first().cloned().unwrap_or_default().to_str(), 0);
                    let default = if has_lines { "20" } else { "50" };
                    let opacity = or(opacity.get(3).cloned().unwrap_or_default().into(), default).to_str();
                    put!(fill, " fill='", colors[0], "'");
                    if colors[0] != "none" {
                        put!(fill, " style='fill-opacity: ", opacity, "%'");
                    }
                }
                (l.margin(0), l.width / bins.len() as f64, 0, bins.len() as i64 - 1)
            }
            _ => {
                let first = (self.x.min as i64 - 1).max(0);
                (l.margin(0) - self.x.min * l.x_scale, l.x_scale, first, self.x.max as i64 + 1)
            }
        };
        put!(svg, "\n</g>\n<!-- Datasets -->\n<g fill='none' clip-path='url(#plot-area)'");
        put!(svg, " stroke-linejoin='round' stroke-linecap='round' stroke-width='", n(1.5 * l.stroke), "'>");
        let bar_width = n(int(x_scale * 100.0 + 0.5) / 100.0);
        for name in names {
            // (names are unique, except for empty ones)
            let i = names.iter().rposition(|n| n == name).unwrap_or(0);
            let stroke = if bins.is_some() && !has_lines { "none".into() } else { colors[i].clone() };
            let bars = bins.filter(|_| names[0] == *name).map(|b| b.iter().map(|v| Some(*v)).collect());
            let data: Vec<Option<f64>> = bars.or_else(|| plot.data.get(name).cloned()).unwrap_or_default();
            put!(svg, "\n<!-- ", name, " -->\n<path");
            if let Some(id) = &ids[i] {
                put!(svg, " class='", id, "'");
            }
            put!(svg, fill, " stroke='", stroke, "' d='", if has_lines { "M" } else { "" });
            let mut before = if has_lines { "" } else { " M" };
            for i in first..=last.min(data.len() as i64 - 1) {
                let Some(val) = data[i as usize] else { continue };
                let y = n(round1(y0 - val * l.y_scale));
                let x = if self.kind == Kind::Scatter {
                    let Some(Some(x)) = x_data.get(i as usize) else { continue };
                    n(round1(x0 + x * x_scale))
                } else {
                    n(round1(x0 + i as f64 * x_scale))
                };
                let per_line = if bins.is_some() { 5 } else { 10 };
                put!(svg, before, if i % per_line == 0 { "\n" } else { " " }, x, " ", y);
                if bins.is_some() {
                    put!(svg, " h", bar_width);
                    before = " L"; // (draw lines after the first point)
                }
            }
            if bins.is_some() && !fill.is_empty() {
                put!(svg, " V", n(l.margin(1) + l.height), " H", l.margin_text(0), " z");
            }
            put!(svg, "'/>");
        }
        put!(svg, "\n</g>");
    }
}

/// Go to the next grid line. Returns false if there is none because the spacing is too small for
/// the precision of the numbers.
fn advance(val: &mut f64, spacing: f64) -> bool {
    let next = *val + spacing;
    let ok = next > *val;
    *val = next;
    ok
}

/// Path of the grid lines, with newlines to limit the length of the lines.
#[derive(Default)]
struct Grid {
    path: Vec<u8>,
    line_start: usize,
}

impl Grid {
    fn add(&mut self, line: &[u8]) {
        if self.path.len() - self.line_start > 80 {
            self.path.push(b'\n');
            self.line_start = self.path.len();
        }
        self.path.extend_from_slice(line);
    }
}

/// The SVG code of the marker for each variable, or `None` if it has none.
fn plot_markers(plot: &Plot, style: &[u8], count: usize, colors: &[Str]) -> Vec<Option<Vec<u8>>> {
    let marks = plot.list("marks");
    let is_filled = rx!(r"\bf").is_match(style);
    (0..count)
        .map(|i| {
            let mark = or(marks.get(i).cloned().unwrap_or_default(), MARKS[i % MARKS.len()]).to_str();
            // name, fill, color and opacity
            let parts: Vec<Value> = rx!(r"-").split(&mark, 0).into_iter().map(Value::Str).collect();
            let part = |i: usize| parts.get(i).cloned().unwrap_or_default();
            let mut svg = tables::plot::MARKER_DATA.look_up(part(0).to_str())?.as_bytes().to_vec();
            let color = &colors[i];
            let is_filled = if part(1).truthy() { part(1).to_str().starts_with(b"f") } else { is_filled };
            let fill = or(part(2), color).to_str();
            if is_filled && !fill.is_empty() && fill != "0" && fill != "none" {
                let opacity = or(part(3), if *color == "none" { 50 } else { 20 }).to_str();
                put!(svg, " fill=\"", fill, "\" style=\"fill-opacity: ", opacity, "%\"");
            } else {
                put!(svg, " fill=\"none\"");
            }
            // (was using 'context-stroke', but Chrome didn't show this properly)
            put!(svg, " stroke='", color, "'/>");
            Some(svg)
        })
        .collect()
}
