// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading of GPS track logs.

use super::*;
use crate::engine::raf::Raf;
use crate::formats::gps::to_degrees;
use crate::perl::num::numify_warn;
use crate::perl::regex::split_words;
use crate::perl::{Captures, Regex};
use rustc_hash::FxHashSet;

/// Maximum time jitter in seconds.
/// @perl Image::ExifTool::Geotag::JITTER
pub(super) const JITTER: f64 = 2.0;

/// Format of a track log.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Unknown,
    Xml,
    Nmea,
    Igc,
    Winplus,
    Bramor,
    Csv,
    Json,
    Mai70,
}

impl Format {
    fn name(self) -> &'static str {
        match self {
            Format::Unknown => "unknown",
            Format::Xml => "XML",
            Format::Nmea => "NMEA",
            Format::Igc => "IGC",
            Format::Winplus => "Winplus",
            Format::Bramor => "Bramor",
            Format::Csv => "CSV",
            Format::Json => "JSON",
            Format::Mai70 => "70Mai",
        }
    }
}

/// What to do with a line whose format was unknown.
enum Line {
    /// It is part of the track.
    Use,
    /// Go on with the next line.
    Skip,
    /// This isn't a text file.
    Stop,
}

/// `split /\Q$delim/, $line`
fn split_delim(line: &[u8], delim: &[u8]) -> Vec<PStr> {
    let mut items: Vec<PStr> = Vec::new();
    let mut rest = line;
    let width = delim.len().max(1);
    while let Some(i) = if delim.is_empty() {
        (rest.len() > 1).then_some(1) // (split into characters)
    } else {
        rest.windows(width).position(|w| w == delim)
    } {
        items.push(rest[..i].into());
        rest = &rest[i + delim.len()..];
    }
    items.push(rest.into());
    // (empty items at the end are removed)
    let n = items.iter().rposition(|v| !v.is_empty()).map_or(0, |i| i + 1);
    items.truncate(n);
    items
}

/// `SplitCSV($line, $delim)`: split a line of CSV.
///
/// @perl Image::ExifTool::Geotag::SplitCSV
pub(super) fn split_csv(line: &[u8], delim: &[u8]) -> Vec<PStr> {
    let mut toks = split_delim(line, delim).into_iter();
    let mut vals = Vec::new();
    while let Some(tok) = toks.next() {
        // remove leading spaces
        let tok = tok.slice(tok.iter().position(|&b| b != b' ').unwrap_or(tok.len())..);
        let Some(quoted) = tok.strip_prefix(b"\"") else {
            vals.push(tok);
            continue;
        };
        // quoted value must end in an odd number of quotes
        let mut val = quoted.to_vec();
        while !rx!(r#"("+)\s*$"#).captures(&val).is_some_and(|m| m[1].len() % 2 == 1) {
            let Some(next) = toks.next() else { break };
            val.extend_from_slice(delim);
            val.extend_from_slice(&next);
        }
        // remove trailing quote and whitespace
        let val = rx!(r#""\s*$"#).replace(&val, |_| PStr::EMPTY).unwrap_or(val.into());
        // un-escape quotes
        vals.push(rx!(r#""""#).replace_all(&val, |_| "\"".into()).unwrap_or(val));
    }
    vals
}

/// Is this the start of an XML or GPX file (which may have a UTF-8 BOM)?
fn is_xml(data: &[u8]) -> bool {
    rx!(r"^(\xef\xbb\xbf)?<(\?xml|gpx)[\s>]").is_match(data)
}

/// `$1 $2/60...` with the sign of a hemisphere: a coordinate in degrees and minutes.
fn coordinate(degrees: &[u8], minutes: impl Into<Sv>, positive: bool) -> Sv {
    let minutes = num::div(&minutes.into(), &Sv::Int(60)).unwrap_or_default();
    num::mul(&num::add(&degrees.into(), &minutes), &Sv::Int(if positive { 1 } else { -1 }))
}

/// Seconds since midnight for three groups with hours, minutes and seconds.
fn day_seconds(m: &Captures, i: usize) -> f64 {
    let n = |i: usize| Sv::from(&m[i]).to_num();
    (n(i) * 60.0 + n(i + 1)) * 60.0 + n(i + 2)
}

/// Year with two digits.
fn full_year(year: &[u8]) -> String {
    let year = Sv::from(year).to_int();
    (year + if year >= 70 { 1900 } else { 2000 }).to_string()
}

/// Numeric value, with Perl's warning if it isn't a number.
fn number(val: &Sv, op: &str) -> f64 {
    numify_warn(val, op).to_num()
}

/// Is this a decimal number, maybe followed by something else?
fn is_decimal(val: &Sv) -> bool {
    rx!(r"^[+-]?\d+\.?\d*").is_match(&val.to_pstr())
}

/// `GetTime($timeStr)`: floating point UTC time from an XML time string. `None` if the format is
/// wrong.
///
/// @perl Image::ExifTool::Geotag::GetTime
pub(super) fn get_time(s: &[u8]) -> Result<Option<f64>, PStr> {
    let Some(m) = rx!(r"^(\d{4})-(\d+)-(\d+)T(\d+):(\d+):(\d+)(\.\d+)?(.*)").captures(s) else { return Ok(None) };
    let mut time = time_gm([&m[6], &m[5], &m[4], &m[3], &m[2], &m[1]])?;
    time += Sv::from(&m[7]).to_num(); // add fractional seconds
    // adjust for time zone (otherwise assume UTC)
    // - allow timezone of +-HH:MM, +-H:MM, +-HHMM or +-HH since
    //   the spec is unclear about timezone format
    let zone = rx!(r"^([-+])(\d+):(\d{2})\b").captures(&m[8]);
    if let Some(z) = zone.or_else(|| rx!(r"^([-+])(\d{2})(\d{2})?\b").captures(&m[8])) {
        let secs = (z.int(2) * 60 + z.int(3)) as f64 * 60.0;
        time += if &z[1] == b"+" { -secs } else { secs }; // opposite sign to change back to UTC
    }
    Ok(Some(time))
}

/// The state of [`load_track_log`].
struct Loader<'a> {
    et: &'a mut ExifTool,
    points: HashRef,
    has: HashRef,
    format: Format,
    /// Where the data comes from: "data" or the name of the file.
    from: PStr,
    /// Name of the file (`$trackFile`).
    file: Option<PStr>,
    /// Line terminator (`$/`)
    terminator: PStr,
    /// The fix that is being read.
    fix: HashRef,
    /// Time of the fix. This is a string if it was copied from the file.
    time: Sv,
    /// The fix is complete.
    done_fix: bool,
    /// Times of all fixes in the order they were read.
    fix_times: Vec<Sv>,
    num_points: i64,
    /// The fixes may not be in order.
    sort_fixes: bool,
    /// Some fixes have a date, some have none.
    is_date: bool,
    no_date: bool,
    /// There is information for the quality cuts.
    can_cut: bool,
    /// Number of lines skipped because the format wasn't recognized.
    skipped: i64,
    xml: XmlState,
    nmea: NmeaState,
    csv: CsvState,
    /// Start time of a segment (JSON).
    start_time: Option<f64>,
}

/// State for reading XML files.
#[derive(Default)]
struct XmlState {
    /// The fix of the container that is open.
    last_fix: Option<HashRef>,
    /// Longitude, latitude and altitude of other fixes with the same time.
    save_fix: Vec<[Sv; 3]>,
    /// Times of the following fixes.
    save_time: std::collections::VecDeque<PStr>,
    /// Number of the last TimeSpan.
    time_span: i64,
    /// Errors that were reported.
    coordinate_error: bool,
    time_error: bool,
}

/// State for reading NMEA and IGC files.
#[derive(Default)]
struct NmeaState {
    /// Type of the first sentence of each fix.
    start: PStr,
    /// Types of the sentences that were read.
    found: FxHashSet<PStr>,
    /// Time of day for the current fix.
    fix_secs: Option<f64>,
    no_date_changed: bool,
    /// Date and time of day of the last sentence with a date.
    last_date: Option<f64>,
    last_secs: f64,
    /// Date from the header of an IGC file.
    date_flarm: Option<f64>,
}

/// State for reading CSV files.
#[derive(Default)]
struct CsvState {
    delim: PStr,
    /// Name of the information in each column, empty if it is ignored.
    headings: Vec<PStr>,
    /// Factor for the speed.
    scale_speed: Option<f64>,
    /// Start time of the log (DJI).
    track_time: Sv,
}

/// `LoadTrackLog($et, $val)`: load a GPS track log, or read the GPS information of an image or
/// video. `val` is the track log data or a file name. The new data is added to the track data in
/// the new value of the Geotag tag. Returns this hash or an error message.
///
/// @perl Image::ExifTool::Geotag::LoadTrackLog
pub fn load_track_log(et: &mut ExifTool, val: &PStr) -> Result<Sv, PStr> {
    init_user_tags(et);

    // add data to existing track
    let geotag = new_value_hash(et, "Geotag").unwrap_or_default();
    let member = |key: &'static str, default: Hv| match get(&geotag, key) {
        Sv::Hash(h) => h,
        _ => {
            let h = Rc::new(RefCell::new(default));
            set(&geotag, key, Sv::Hash(h.clone()));
            h
        }
    };
    // initialize track points lookup
    let points = member("Points", Hv::new());
    // get lookup for available information types
    let has = member("Has", Hv::from([("pos".into(), Sv::Int(1))]));

    let mut format = Format::Unknown;
    let mut file = None;
    let new_line = rx!(r"(\x0d\x0a|\x0d|\x0a)");
    // is $val track log data?
    let (raf, terminator) = if is_xml(val) {
        format = Format::Xml;
        (Raf::from_data(val), ">".into())
    } else if let Some(m) = new_line.captures(val) {
        (Raf::from_data(val), m.pstr(1))
    } else if let Ok(raf) = et.open_raf(val) {
        // $val is track file name
        let header = raf.read(256);
        if header.is_empty() {
            return Ok(join!("Empty track file '", val, "'").into());
        }
        // look for XML or GPX header (might as well allow UTF-8 BOM)
        let terminator = if is_xml(&header) {
            format = Format::Xml;
            ">".into() // set input record separator to '>' for XML/GPX data
        } else if let Some(m) = new_line.captures(&header) {
            m.pstr(1)
        } else {
            return Ok(join!("Invalid track file '", val, "'").into());
        };
        raf.seek(0, 0);
        file = Some(val.clone());
        (raf, terminator)
    } else if *val == "DATETIMEONLY" {
        set(&geotag, "DateTimeOnly", 1);
        set(&geotag, "IsDate", 1);
        et.vprint(0, "Geotagging date/time only");
        return Ok(Sv::Hash(geotag));
    } else {
        return Ok(join!("Error opening GPS file '", val, "'").into());
    };
    let delim = et.option("CSVDelim").or(",").to_pstr();
    let mut l = Loader {
        et,
        points,
        has,
        format,
        from: file.as_ref().map_or("data".into(), |f| join!("file '", f, "'")),
        file,
        terminator,
        fix: HashRef::default(),
        time: Sv::Undef,
        done_fix: false,
        fix_times: Vec::new(),
        num_points: 0,
        sort_fixes: false,
        is_date: false,
        no_date: false,
        can_cut: false,
        skipped: 0,
        xml: XmlState::default(),
        nmea: NmeaState::default(),
        csv: CsvState { delim, ..CsvState::default() },
        start_time: None,
    };
    if let Some(error) = l.read_lines(&raf)? {
        return Ok(error.into());
    }
    if l.format == Format::Unknown && !l.read_metadata(&raf)? {
        raf.close();
        return Ok(join!("Unrecognized file format '", val, "'").into());
    }
    raf.close();
    l.finish(&geotag);
    if l.num_points == 0 {
        return Ok(join!("No track points found in GPS ", &l.from).into());
    }
    // reset timestamp list to force it to be regenerated
    geotag.borrow_mut().swap_remove(&b"Times"[..]);
    // set flags for available information
    let found = |types: &[&str]| types.iter().any(|t| l.nmea.found.contains(t.as_bytes()));
    if found(&["GGA", "PMGNTRK", "B"]) {
        set(&l.has, "alt", 1);
    }
    if found(&["RMC"]) {
        set(&l.has, "track", 1); // track, speed
    }
    if found(&["PTNTHPR"]) {
        set(&l.has, "orient", 1); // dir, pitch, roll
    }
    Ok(Sv::Hash(geotag)) // success!
}

impl Loader<'_> {
    /// Read all fixes of a text file. Returns an error message if the file can't be used.
    fn read_lines(&mut self, raf: &Raf) -> Result<Option<PStr>, PStr> {
        loop {
            // store our fix if complete
            if self.done_fix {
                self.is_date = true;
                self.store_fix();
                self.done_fix = false;
            }
            let Some(mut line) = raf.read_line_sep(&self.terminator) else { return Ok(None) };
            // determine file format
            if self.format == Format::Unknown {
                if line.starts_with(b"\xef\xbb\xbf") {
                    line = line.slice(3..); // remove leading BOM if it exists
                }
                if line.starts_with(b"\xff\xfe") || line.starts_with(b"\xfe\xff") {
                    return Ok(Some("ExifTool doesn't yet read UTF16-format track logs".into()));
                }
                match self.detect_format(&line, raf)? {
                    Ok(Line::Use) => {}
                    Ok(Line::Skip) => continue,
                    Ok(Line::Stop) => return Ok(None),
                    Err(error) => return Ok(Some(error.into())),
                }
            }
            match self.format {
                Format::Xml => self.read_xml(&line)?,
                Format::Winplus => self.read_winplus(&line)?,
                Format::Bramor => self.read_bramor(&line)?,
                Format::Mai70 => self.read_70mai(&line),
                Format::Csv => self.read_csv(&line)?,
                Format::Json => self.read_json(&line)?,
                Format::Nmea | Format::Igc => self.read_nmea(&line)?,
                Format::Unknown => {}
            }
        }
    }

    /// Add the current fix to our lookup, and start a new one.
    fn store_fix(&mut self) {
        let fix = std::mem::take(&mut self.fix);
        self.add_point(fix);
        self.num_points += 1;
    }

    /// `$$points{$time} = $fix; push @fixTimes, $time`
    fn add_point(&mut self, fix: HashRef) {
        set(&self.points, self.time.to_pstr(), Sv::Hash(fix));
        self.fix_times.push(self.time.clone());
    }

    /// Remember that the track has some kind of information.
    fn set_has(&self, key: &[u8]) {
        if let Some(category) = key_category(key) {
            set(&self.has, category, 1);
        } else if matches!(key, b"atemp" | b"err") {
            set(&self.has, key, 1);
        }
    }

    /// Find out the format from a line. An error message is returned if the file can't be used.
    fn detect_format(&mut self, line: &PStr, raf: &Raf) -> Result<Result<Line, &'static str>, PStr> {
        // look for XML or GPX header
        if rx!(r"^<(\?xml|gpx)[\s>]").is_match(line) {
            self.format = Format::Xml;
        // check for NMEA sentence
        // (must ONLY start with ones that have timestamps! eg. not GSA or PTNTHPR!)
        } else if let Some(m) = rx!(r"^.*\$([A-Z]{2}(RMC|GGA|GLL|ZDA)|PMGNTRK),").captures(line) {
            self.format = Format::Nmea;
            self.nmea.start = m.pstr(if m.get(2).is_some() { 2 } else { 1 }); // save type of first sentence
        } else if rx!(r"^A(FLA|XSY|FIL)").is_match(line) {
            // (don't set format yet because we want to read HFDTE first)
            self.nmea.start = "B".into();
            return Ok(Ok(Line::Skip));
        } else if let Some(m) = rx!(r"^HFDTE(?:DATE:)?(\d{2})(\d{2})(\d{2})").captures(line) {
            self.nmea.date_flarm = Some(time_gm([b"0", b"0", b"0", &m[1], &m[2], full_year(&m[3]).as_bytes()])?);
            self.nmea.start = "B".into();
            self.format = Format::Igc;
            return Ok(Ok(Line::Skip));
        } else if !self.nmea.start.is_empty() && line.starts_with(b"B") {
            // parse IGC fixes without a date
            self.format = Format::Igc;
        } else if line.starts_with(b"TP,D,") {
            self.format = Format::Winplus;
        } else if rx!(r"^\s*\d+\s+.*\sypr\s*$").is_match(line) && split_words(line).len() == 12 {
            self.format = Format::Bramor;
        } else if self.is_csv_heading(line) {
            self.format = Format::Csv;
            return Ok(self.read_csv_headings(line)?.map(|()| Line::Skip));
        } else if rx!(r#""(timelineObjects|placeVisit|activitySegment|latitudeE7)"\s*:"#).is_match(line) {
            // Google Takeout JSON format
            self.format = Format::Json;
            self.sort_fixes = true; // (fixes are not all in order for this format)
        } else if rx!(r#""(durationMinutesOffsetFromStartTime|startTime)"\s*:"#).is_match(line) {
            self.format = Format::Json; // new Google Takeout JSON format (fixes seem to be in order)
            raf.seek(0, 0); // rewind to start of file
            return Ok(Ok(Line::Skip));
        } else if rx!(r"^\$V02\w*$").is_match(line) {
            self.format = Format::Mai70; // 70Mai .txt file starts with "$V02"
            set(&self.has, "track", 1);
            return Ok(Ok(Line::Skip));
        } else if line.contains(&0) {
            return Ok(Ok(Line::Stop)); // (could be an image file)
        } else {
            // search only first 50 lines of file for a valid fix
            self.skipped += 1;
            return Ok(Ok(if self.skipped > 50 { Line::Stop } else { Line::Skip }));
        }
        Ok(Ok(Line::Use))
    }

    // ---- XML format (GPX, KML, Garmin XML/TCX etc) ----------------------------------------------

    fn read_xml(&mut self, line: &PStr) -> Result<(), PStr> {
        let mut line = line.clone();
        let args = if rx!(r"^([^<]+<\/[^>]+>)").is_match(&line) {
            // handle simple property
            // remove whitespace if only whitespace before "<"
            line = rx!(r"^\s+<").replace(&line, |_| "<".into()).unwrap_or(line);
            // Workaround for KML generated by Google Location History:
            // lat/lon/alt are space-separated; we want commas.
            let coord = rx!(r"(\S+)\s+(\S+)\s+(\S+)(</gx:coord>)");
            line = coord.replace(&line, |m| join!(&m[1], ",", &m[2], ",", &m[3], &m[4])).unwrap_or(line);
            vec![line.clone()]
        } else {
            // handle property with attributes
            // remove unnecessary white space in attributes
            let quote = rx!(r#"\s*=\s*(['"])\s*"#);
            line = quote.replace_all(&line, |m| join!("=", &m[1])).unwrap_or(line);
            split_words(&line)
        };
        let mut is_cell = false; // found an empty table cell
        for arg in &args {
            // parse attributes (eg. GPX 'lat' and 'lon')
            // (note: ignore namespace prefixes if they exist)
            let mut pos = 0;
            if let Some(m) = rx!(r#"^(\w+:)?(\w+)=(['"])(.*?)\3"#).captures(arg) {
                if let Some(tag) = self.xml_name(&m[2].to_ascii_lowercase()).filter(|t| !t.is_empty()) {
                    set(&self.fix, &tag, &m[4]);
                    self.set_has(&tag);
                }
                pos = m.end();
            }
            // loop through XML elements
            while let Some(m) = rx!(r"([^<>]*)<(/)?(\w+:)?(\w+)(>|$)").captures_at(arg, pos) {
                pos = m.end();
                self.read_element(&m, &mut is_cell)?;
            }
        }
        // last ditch check KML description for timestamp (assume it is UTC)
        if is_cell && !get(&self.fix, "time").truthy() {
            let date_time = rx!(r"[\s>](\d{4}-\d{2}-\d{2})[T ](\d{2}:\d{2}:\d{2}(\.\d+)?)");
            if let Some(m) = date_time.captures(&line) {
                set(&self.fix, "time", join!(&m[1], "T", &m[2], "Z"));
            }
        }
        Ok(())
    }

    /// Name of the information in an XML element or attribute.
    fn xml_name(&self, lc_name: &[u8]) -> Option<PStr> {
        xml_tag(lc_name).map(PStr::from).or_else(|| user_tag(lc_name))
    }

    /// Handle an opening or closing tag and the text in front of it.
    fn read_element(&mut self, m: &Captures, is_cell: &mut bool) -> Result<(), PStr> {
        let (text, is_closing, name) = (&m[1], m.get(2).is_some(), m[4].to_ascii_lowercase());
        let tag = self.xml_name(&name);
        // parse as a simple property if this element has a value
        if tag.as_ref().is_some_and(|t| t.is_empty()) {
            // a containing property was opened or closed
            if !is_closing {
                // opened: start a new fix
                self.fix = HashRef::default();
                self.xml.last_fix = Some(self.fix.clone());
                self.xml.save_fix.clear();
                return Ok(());
            }
            if !self.fix.borrow().is_empty() {
                if let Some(last) = self.xml.last_fix.take() {
                    // closed: transfer additional tags from current fix
                    self.add_to(&last);
                }
            }
        }
        if !text.is_empty() {
            if let Some(tag) = tag.filter(|t| !t.is_empty()) {
                self.read_property(&name, &tag, text);
            }
            return Ok(());
        }
        if name == b"td" {
            *is_cell = true;
        }
        self.end_xml_fix()
    }

    /// Copy the information of the current fix that is missing in another one.
    fn add_to(&self, other: &HashRef) {
        if Rc::ptr_eq(other, &self.fix) {
            return;
        }
        let mut other = other.borrow_mut();
        for (key, val) in self.fix.borrow().iter() {
            let old = other.entry(key.clone()).or_default();
            if old.is_undef() {
                *old = val.clone();
            }
        }
    }

    /// Longitude, latitude and altitude of the current fix.
    fn coordinates(&self) -> [Sv; 3] {
        ["lon", "lat", "alt"].map(|key| get(&self.fix, key))
    }

    /// Store the text of an XML element.
    fn read_property(&mut self, name: &[u8], tag: &PStr, text: &[u8]) {
        if *tag == "coords" {
            // save other fixes if there are more than one
            let last = self.coordinates();
            if last.iter().all(Sv::is_defined) {
                self.xml.save_fix.push(last);
            }
            // read KML "Point" coordinates
            let mut items = split_delim(text, b",").into_iter().map(Sv::Str);
            for key in ["lon", "lat", "alt"] {
                set(&self.fix, key, items.next().unwrap_or_default());
            }
            if get(&self.fix, "alt").truthy() {
                set(&self.has, "alt", 1);
            }
            return;
        }
        if name == b"when" && get(&self.fix, "time").truthy() {
            self.xml.save_time.push_back(text.into()); // flightaware KML stores times in array
        } else {
            set(&self.fix, tag, text);
        }
        self.set_has(tag);
    }

    /// Validate and store GPS fix.
    fn end_xml_fix(&mut self) -> Result<(), PStr> {
        let [lon, lat, _] = self.coordinates();
        if lat.is_undef() || lon.is_undef() {
            return Ok(());
        }
        let time = match get(&self.fix, "time") {
            Sv::Undef => {
                // get next time in flightaware KML list
                let Some(time) = self.xml.save_time.pop_front() else { return Ok(()) };
                set(&self.fix, "time", &time);
                time
            }
            time => time.to_pstr(),
        };
        if !(is_decimal(&lat) && is_decimal(&lon)) {
            if !std::mem::replace(&mut self.xml.coordinate_error, true) {
                self.et.vprint(0, join!("Coordinate format error in ", &self.from, "\n"));
            }
            return Ok(());
        }
        let Some(time) = get_time(&time)? else {
            if !std::mem::replace(&mut self.xml.time_error, true) {
                self.et.vprint(0, join!("Timestamp format error in ", &self.from, "\n"));
            }
            return Ok(());
        };
        self.is_date = true;
        self.can_cut |= ["pdop", "hdop", "nsats"].iter().any(|key| get(&self.fix, key).is_defined());
        // generate extra fixes assuming an equally spaced track
        let begin = get(&self.fix, "begin");
        if begin.truthy() {
            let begin = get_time(&begin.to_pstr())?;
            set(&self.fix, "begin", Sv::Undef);
            if let Some(begin) = begin.filter(|begin| *begin < time) {
                self.add_time_span(begin, time);
            }
        }
        self.time = Sv::Num(time);
        self.store_fix();
        self.xml.save_fix.clear();
        Ok(())
    }

    /// Add the other fixes of a KML TimeSpan.
    fn add_time_span(&mut self, begin: f64, end: f64) {
        self.xml.time_span += 1;
        let span = self.xml.time_span;
        set(&self.fix, "span", span);
        // duplicate the fix if there is only one so we will have
        // a fix and the start and end of the TimeSpan
        if self.xml.save_fix.is_empty() {
            self.xml.save_fix.push(self.coordinates());
        }
        let fixes = std::mem::take(&mut self.xml.save_fix);
        let count = fixes.len() as f64;
        for (i, values) in fixes.into_iter().enumerate() {
            let mut time = begin + (end - begin) * (i as f64 / count);
            if i == 0 && fix_at(&self.points, &Sv::Num(time)).is_some() {
                time += 0.001; // (avoid duplicates)
            }
            let fix = HashRef::default();
            for (key, val) in ["lon", "lat", "alt"].into_iter().zip(values) {
                set(&fix, key, val);
            }
            set(&fix, "span", span);
            self.time = Sv::Num(time);
            self.add_point(fix);
        }
    }

    // ---- other text formats ---------------------------------------------------------------------

    /// Winplus Beacon text file
    fn read_winplus(&mut self, line: &[u8]) -> Result<(), PStr> {
        // TP,D, 44.933666667, -93.186555556, 10/26/2011, 19:07:28, 0
        //       latitude      longitude      date        time
        let re = rx!(r"^TP,D,\s*([-+]?\d+\.\d*),\s*([-+]?\d+\.\d*),\s*(\d+)\/(\d+)\/(\d{4}),\s*(\d+):(\d+):(\d+)");
        if let Some(m) = re.captures(line) {
            set(&self.fix, "lat", &m[1]);
            set(&self.fix, "lon", &m[2]);
            self.time = time_gm([&m[8], &m[7], &m[6], &m[4], &m[3], &m[5]])?.into();
            self.done_fix = true;
        }
        Ok(())
    }

    /// Bramor gEO log file
    fn read_bramor(&mut self, line: &[u8]) -> Result<(), PStr> {
        //   1 0015   18.723675   50.672752  149 169.31 22/04/2015 07:06:55 169.31    8.88   28.07 ypr
        //   ? index  latitude    longitude  alt track  date       time     dir       pitch  roll
        let parts = split_words(line);
        if parts.len() != 12 || parts[11] != "ypr" {
            return Ok(());
        }
        let d = split_delim(&parts[6], b"/"); // date (dd/mm/YYYY)
        let t = split_delim(&parts[7], b":"); // time (HH:MM:SS)
        let ([day, month, year], [hour, min, sec]) = (&d[..], &t[..]) else { return Ok(()) };
        let keys = ["lat", "lon", "alt", "track", "dir", "pitch", "roll"];
        for (key, i) in keys.into_iter().zip([2, 3, 4, 5, 8, 9, 10]) {
            set(&self.fix, key, &parts[i]);
        }
        // (add the seconds afterwards in case some models have decimal seconds)
        let time = time_gm([b"0", min, hour, day, month, year])?;
        self.time = (time + number(&sec.into(), "addition (+)")).into();
        // set necessary flags for extra available information
        for key in ["alt", "track", "orient"] {
            set(&self.has, key, 1);
        }
        self.done_fix = true; // save this fix
        Ok(())
    }

    /// 70Mai dashcam text file
    fn read_70mai(&mut self, line: &[u8]) {
        let re = rx!(r"^(\d{10}(?:\.\d*)?),A,(-?\d+\.\d+),(-?\d+\.\d+),(\d+),(\d+)"; "i");
        if let Some(m) = re.captures(line) {
            self.time = Sv::from(&m[1]);
            set(&self.fix, "lat", &m[2]);
            set(&self.fix, "lon", &m[3]);
            set(&self.fix, "track", num::div(&Sv::from(&m[4]), &Sv::Int(100)).unwrap_or_default());
            // (convert speed from cm/s to km/h)
            set(&self.fix, "speed", num::mul(&Sv::from(&m[5]), &Sv::Num(0.036)));
            self.done_fix = true;
        }
    }

    /// Google Takeout JSON format
    fn read_json(&mut self, line: &[u8]) -> Result<(), PStr> {
        let re = rx!(r#""(latitudeE7|longitudeE7|latE7|lngE7|timestamp|startTime|point|
            durationMinutesOffsetFromStartTime|time)"\s*:\s*"?(.*?)"?,?\s*[\x0d\x0a]"#; "x");
        let Some(m) = re.captures(line) else { return Ok(()) };
        let scaled = |v: &[u8]| num::mul(&numify_warn(&v.into(), "multiplication (*)"), &Sv::Num(1e-7));
        let time = match &m[1] {
            b"timestamp" | b"time" => get_time(&m[2])?,
            b"startTime" => {
                self.start_time = get_time(&m[2])?; // (new format)
                return Ok(());
            }
            // note: this assumes that "point" comes first, which it does in my sample
            b"durationMinutesOffsetFromStartTime" => match self.start_time {
                Some(start) => Some(start + number(&Sv::from(&m[2]), "multiplication (*)") * 60.0), // (new format)
                None => return Ok(()),
            },
            b"latitudeE7" | b"latE7" => {
                set(&self.fix, "lat", scaled(&m[2]));
                return Ok(());
            }
            b"longitudeE7" | b"lngE7" => {
                set(&self.fix, "lon", scaled(&m[2]));
                return Ok(());
            }
            _ => {
                // "point" (new format)
                let coords: Vec<PStr> = rx!(r"[-+]?\d+\.\d+").captures_iter(&m[2]).map(|c| c.pstr(0)).collect();
                if let [lat, lon] = &coords[..] {
                    set(&self.fix, "lat", lat);
                    set(&self.fix, "lon", lon);
                }
                return Ok(());
            }
        };
        self.time = time.map_or(Sv::Undef, Sv::Num);
        self.done_fix = [&self.time, &get(&self.fix, "lat"), &get(&self.fix, "lon")].iter().all(|v| v.truthy());
        Ok(())
    }

    // ---- CSV format -----------------------------------------------------------------------------
    //
    // CSV format output of GPS/IMU POS system
    //   Date*           - date in DD/MM/YYYY format
    //   Time*           - time in HH:MM:SS.SSS format
    //   [Pos]Lat*       - latitude in decimal degrees
    //   [Pos]Lon*       - longitude in decimal degrees
    //   [Pos]Alt*       - altitude in m relative to sea level
    //   [Angle]Heading* - GPSTrack in degrees true
    //   [Angle]Pitch*   - pitch angle in degrees
    //   [Angle]Roll*    - roll angle in degrees
    // (ExifTool enhancements allow for standard tag names or descriptions as the column headings,
    //  add support for time zones and flexible coordinates, and allow new DateTime and Shift columns)

    fn is_csv_heading(&self, line: &[u8]) -> bool {
        let has_date = || rx!(r"\b(GPS)?Date"; "i").is_match(line) && rx!(r"\b(GPS)?(Date)?Time"; "i").is_match(line);
        let has_run_time = || rx!(r"\bTime\(seconds\)"; "i").is_match(line);
        let delim = &self.csv.delim;
        let has_delim = || delim.is_empty() || line.windows(delim.len()).any(|w| *w == **delim);
        (has_date() || has_run_time()) && has_delim()
    }

    /// `chomp`
    fn chomp<'a>(&self, line: &'a [u8]) -> &'a [u8] {
        line.strip_suffix(self.terminator.as_bytes()).unwrap_or(line)
    }

    /// Convert recognized headings to our parameter names.
    fn read_csv_headings(&mut self, line: &[u8]) -> Result<Result<(), &'static str>, PStr> {
        let headings = split_csv(self.chomp(line), &self.csv.delim);
        let is_columbus = headings.first().is_some_and(|h| *h == "INDEX"); // (Columbus GPS logger)
        for heading in headings {
            let is = |re: &Regex, name: &[u8]| re.is_match(name);
            // remove leading "GPS" to simplify regex patterns
            let name = rx!(r"^GPS ?").replace(&heading, |_| PStr::EMPTY).unwrap_or_else(|| heading.clone());
            let mut extra = String::new();
            let param: PStr = if is(rx!(r"^Time ?\(seconds\)$"; "i"), &name) {
                // DJI CSV log files have a column "Time(seconds)" which is seconds since
                // the start of the flight.  The date/time is obtained from the file name.
                if !self.read_dji_start_time()? {
                    return Ok(Err("Error getting start time from file name for DJI CSV track file"));
                }
                "runtime".into()
            } else if is(rx!(r"^Date ?Time"; "i"), &name) {
                "datetime".into() // ExifTool addition
            } else if is(rx!(r"^Date"; "i"), &name) {
                "date".into()
            } else if is(rx!(r"^Time(?! ?\(text\))"; "i"), &name) {
                "time".into() // (ignore DJI "Time(text)" column)
            } else if is(rx!(r"^(Pos)?Lat"; "i"), &name) {
                if is(rx!(r"ref$"; "i"), &name) { "latref".into() } else { "lat".into() }
            } else if is(rx!(r"^(Pos)?Lon"; "i"), &name) {
                if is(rx!(r"ref$"; "i"), &name) { "lonref".into() } else { "lon".into() }
            } else if is(rx!(r"^(Pos)?(Alt|Height)"; "i"), &name) {
                "alt".into()
            } else if is(rx!(r"^Speed"; "i"), &name) {
                extra = self.speed_heading(&name, is_columbus);
                "speed".into()
            } else if is(rx!(r"^(Angle)?(Heading|Track|Bearing)"; "i"), &name) {
                "track".into()
            } else if is(rx!(r"^(Angle)?Pitch"; "i"), &name) || is(rx!(r"^Camera ?Elevation ?Angle"; "i"), &name) {
                "pitch".into()
            } else if is(rx!(r"^(Angle)?Roll"; "i"), &name) {
                "roll".into()
            } else if is(rx!(r"^Img ?Dir"; "i"), &name) {
                "dir".into()
            } else {
                user_tag(&name.to_ascii_lowercase()).unwrap_or_default()
            };
            // (columns that aren't recognized are ignored)
            let msg = if param.truthy() { join!("is ", &param, extra) } else { "ignored".into() };
            self.et.vprint(2, join!("CSV column '", heading, "' ", msg, "\n"));
            self.csv.headings.push(param);
        }
        Ok(Ok(()))
    }

    /// Get the units of the speed from the heading (in brackets). Returns the text for the
    /// verbose message.
    fn speed_heading(&mut self, name: &[u8], is_columbus: bool) -> String {
        let unit = match rx!(r"\((mph|km/h|m/s)\)").captures(name) {
            Some(m) => m.text(1).into_owned(),
            None if is_columbus => "km/h".to_string(), // (Columbus GPS logger)
            None => return " in knots".to_string(),
        };
        // (all recognized speed conversion factors, non-EXIF included)
        self.csv.scale_speed = Some(match &unit[..] {
            "km/h" => 1.852,
            "mph" => 1.150779448,
            _ => 0.514444,
        });
        format!(" in {unit}")
    }

    /// Get the start time of a DJI log from the name of the file.
    fn read_dji_start_time(&mut self) -> Result<bool, PStr> {
        let re = rx!(r"(\d{4})-(\d{2})-(\d{2})[^\/]+(\d{2})-(\d{2})-(\d{2})[^\/]*$");
        let Some(file) = self.file.clone().filter(PStr::truthy) else { return Ok(false) };
        let Some(m) = re.captures(&file) else { return Ok(false) };
        let fields = [&m[6], &m[5], &m[4], &m[3], &m[2], &m[1]];
        let time = time::timelocal(local_args(fields))?;
        let zone = time_zone_at(fields, time.to_num());
        let utc = print_fix_time(&time);
        self.csv.track_time = time;
        self.et.vprint(2, join!("  DJI start time:  ", utc, " (local timezone is ", zone, ")\n"));
        Ok(true)
    }

    fn read_csv(&mut self, line: &[u8]) -> Result<(), PStr> {
        let vals = split_csv(self.chomp(line), &self.csv.delim);
        let (mut date, mut secs) = (Sv::Undef, Sv::Undef);
        let mut negative: Vec<&str> = Vec::new();
        let headings = std::mem::take(&mut self.csv.headings);
        let columns = headings.iter().zip(vals).take_while(|(_, val)| !val.is_empty());
        let result: Result<(), PStr> = columns.into_iter().try_for_each(|(param, val)| {
            match &param[..] {
                b"" => {}
                b"datetime" => {
                    if let Some(time) = self.csv_date_time(val)? {
                        (date, secs) = (time, Sv::Int(0));
                    }
                }
                b"date" => {
                    if let Some(time) = csv_date(&val)? {
                        date = time.into();
                    }
                }
                b"time" => {
                    if let Some(time) = csv_time(&val) {
                        secs = time.into();
                    }
                }
                b"lat" | b"lon" => set(&self.fix, param, to_degrees(&val, true, None)),
                b"latref" if matches!(val[0], b'S' | b's') => negative.push("lat"),
                b"lonref" if matches!(val[0], b'W' | b'w') => negative.push("lon"),
                b"latref" | b"lonref" => {}
                b"runtime" => (date, secs) = (self.csv.track_time.clone(), val.into()),
                [b'_', ..] => set(&self.fix, param, val),
                _ => {
                    let mut val = Sv::Str(val);
                    if let (Some(scale), b"speed") = (self.csv.scale_speed, &param[..]) {
                        val = (number(&val, "division (/)") / scale).into();
                    }
                    set(&self.fix, param, val);
                    if is_separate(param) {
                        set(&self.has, param, 1);
                    }
                }
            }
            Ok(())
        });
        self.csv.headings = headings;
        result?;
        // make coordinate negative according to reference direction if necessary
        for param in negative {
            let val = get(&self.fix, param);
            if val.is_defined() {
                set(&self.fix, param, num::neg(&num::abs(&numify_warn(&val, "abs"))));
            }
        }
        let is_set = |key: &str| get(&self.fix, key).is_defined();
        if date.truthy() && secs.is_defined() && is_set("lat") && is_set("lon") {
            self.time = (date.to_num() + number(&secs, "addition (+)")).into();
            for (key, category) in [("alt", "alt"), ("track", "track"), ("pitch", "orient")] {
                if is_set(key) {
                    set(&self.has, category, 1);
                }
            }
            self.done_fix = true;
        }
        Ok(())
    }

    /// Unix time for a date and time column.
    fn csv_date_time(&mut self, val: PStr) -> Result<Option<Sv>, PStr> {
        // (fix formats like "24.07.2016 13:47:30")
        let re = rx!(r"^(\d{2})[^\d](\d{2})[^\d](\d{4}) ");
        let val = re.replace(&val, |m| join!(&m[3], ":", &m[2], ":", &m[1], " ")).unwrap_or(val);
        // (ignore the warnings)
        let inverse = crate::engine::registry::find_code("Image::ExifTool::InverseDateTime");
        let warning = globals::get_warning();
        let mut args = [Sv::Et, Sv::from(&val)];
        let date_time = crate::perl::catch_warnings(|| self.et.call_code(&inverse, &mut args));
        globals::set_warning(warning);
        // (the date is undefined if it hasn't the format of ExifTool)
        if date_time?.truthy() { Ok(Some(unix_time(&val, 2)?.unwrap_or_default())) } else { Ok(None) }
    }

    // ---- NMEA-like formats (fix is split between lines) -----------------------------------------

    fn read_nmea(&mut self, line: &[u8]) -> Result<(), PStr> {
        let mut line = line;
        let mut kind = PStr::from("B");
        if self.format == Format::Nmea {
            // ignore unrecognized NMEA sentences
            // (first 2 characters: GP=GPS, GL=GLONASS, GA=Gallileo, GN=combined, BD=Beidou)
            let re = rx!(r"^(.*)\$([A-Z]{2}(RMC|GGA|GLL|GSA|ZDA)|PMGNTRK|PTNTHPR),");
            let Some(m) = re.captures(line) else { return Ok(()) };
            kind = m.pstr(if m.get(3).is_some() { 3 } else { 2 });
            line = &line[m[1].len()..];
        }
        let mut s = Sentence::default();
        let ok = match &kind[..] {
            b"RMC" => s.read_rmc(line)?,
            b"GGA" => s.read_gga(line),
            b"GLL" => s.read_gll(line),
            b"GSA" => s.read_gsa(line),
            b"ZDA" => s.read_zda(line)?,
            b"PMGNTRK" => s.read_pmgntrk(line)?,
            b"PTNTHPR" => s.read_ptnthpr(line),
            _ => s.read_igc(line),
        };
        // (an unrecognized sentence is skipped)
        let Some(()) = ok else { return Ok(()) };
        let date = self.nmea.date_flarm.filter(|date| *date != 0.0);
        if let (Some(date), Some(secs), Format::Igc) = (date, s.secs, self.format) {
            // wrap to next day if necessary
            let wrap = secs < self.nmea.last_secs - JITTER;
            let date = if wrap { date + SECS_PER_DAY } else { date };
            self.nmea.date_flarm = Some(date);
            s.date = Some(date);
        }
        self.can_cut |= matches!(&kind[..], b"GGA" | b"GSA");
        self.add_sentence(kind, s);
        Ok(())
    }

    /// Add NMEA/IGC fix to our lookup.
    /// (this is much more complicated than it needs to be because
    ///  the stupid NMEA format provides no end-of-fix indication)
    fn add_sentence(&mut self, kind: PStr, s: Sentence) {
        let Sentence { fix, secs, mut date } = s;
        let n = &mut self.nmea;
        // use last date if necessary (and appropriate)
        if let (Some(secs), None, Some(last)) = (secs, date, n.last_date) {
            let mut last = last;
            // wrap to next day if necessary
            if secs < n.last_secs - JITTER {
                n.last_secs -= SECS_PER_DAY;
                last += SECS_PER_DAY;
            }
            // use earlier date only if we are within 10 seconds
            if secs - n.last_secs < 10.0 {
                // last date is close, use it for this fix
                date = Some(last);
                n.last_date = Some(last);
            } else {
                // last date is old, discard it
                n.last_date = None;
                n.last_secs = 0.0;
            }
        }
        // save our last date/time
        if date.is_some() {
            n.last_date = date;
            n.last_secs = secs.unwrap_or(0.0);
        }
        // assumptions for each NMEA sentence:
        // - we only parse a time if we get a lat/lon
        // - we always get a time if we have a date
        let is_new = kind == n.start
            || secs.is_some_and(|secs| match n.fix_secs {
                None => true,
                // don't combine sentences that are outside 10 seconds apart
                Some(old) if secs >= old => secs - old >= 10.0,
                Some(old) => secs + SECS_PER_DAY - old >= 10.0,
            });
        // remember the NMEA formats we successfully read
        n.found.insert(kind);
        if is_new {
            // start a new fix
            self.fix = Rc::new(RefCell::new(fix));
            n.fix_secs = secs;
            n.no_date_changed = false;
            // does this fix have a date/time or time stamp?
            match (date, secs) {
                (Some(date), secs) => {
                    set(&self.fix, "isDate", 1);
                    self.is_date = true;
                    self.time = (date + secs.unwrap_or(0.0)).into();
                }
                (None, Some(secs)) => {
                    self.time = secs.into();
                    self.no_date = true;
                    n.no_date_changed = true;
                }
                (None, None) => return, // wait until we have a time before adding to lookup
            }
        } else {
            // add new data to existing fix (but don't overwrite earlier values to
            // keep the coordinates in sync with the fix time)
            for (key, val) in fix {
                let mut fix = self.fix.borrow_mut();
                let old = fix.entry(key).or_default();
                if old.is_undef() {
                    *old = val;
                }
            }
            match (date, secs, n.fix_secs) {
                (Some(date), secs, fix_secs) => {
                    if get(&self.fix, "isDate").truthy() {
                        return;
                    }
                    let secs = secs.unwrap_or(0.0);
                    let time = if let Some(old) = fix_secs {
                        // move this fix to the proper date
                        self.points.borrow_mut().swap_remove(fmt_num(old).as_bytes());
                        if self.fix_times.last().is_some_and(|t| t.to_num() == old) {
                            self.fix_times.pop();
                        }
                        self.num_points -= 1;
                        // if we wrapped to the next day since the start of this fix,
                        // we must shift the date back to the day of $fixSecs
                        old + if secs < old { date - SECS_PER_DAY } else { date }
                    } else {
                        n.fix_secs = Some(secs);
                        date + secs
                    };
                    self.time = time.into();
                    set(&self.fix, "isDate", 1);
                    self.is_date = true;
                    if n.no_date_changed {
                        self.no_date = false; // revert noDate flag if it was set for this fix
                    }
                }
                (None, Some(secs), None) => {
                    self.time = secs.into();
                    n.fix_secs = Some(secs);
                    self.no_date = true;
                    n.no_date_changed = true;
                }
                _ => return, // wait until we have a time
            }
        }
        // add fix to our lookup
        let fix = self.fix.clone();
        self.add_point(fix);
        self.num_points += 1;
    }

    // ---- metadata -------------------------------------------------------------------------------

    /// If the file wasn't a recognized track log, it could be one of the file types supported for
    /// reading metadata, so try to extract GPS tags from it. Returns false if it isn't.
    fn read_metadata(&mut self, raf: &Raf) -> Result<bool, PStr> {
        raf.seek(0, 0);
        // load track from metadata in file
        let mut et2 = ExifTool::new();
        for (name, val) in [
            ("Sort", "File".into()),
            ("IgnoreTags", "All".into()),
            ("RequestTags", TAG_KEYS.map(|(tag, _)| tag).join(",").into()),
            ("PrintConv", 0.into()),
            ("KeepUTCTime", 1.into()),
            ("ExtractEmbedded", 3.into()),
            ("QuickTimeUTC", self.et.option("QuickTimeUTC")),
        ] as [(&str, Sv); 7]
        {
            et2.set_option(name, val);
        }
        if !et2.extract_file(raf.clone(), &[]) {
            return Ok(false);
        }
        let mut tags = et2.get_found_tags(None, None);
        if let Some(last) = tags.last().cloned() {
            tags.push(last); // duplicate last tag to act as an end marker
            self.is_date = true;
            self.sort_fixes = true; // (fixes may not be in order)
        }
        self.fix = HashRef::default();
        self.time = Sv::Undef;
        let (mut last_group, mut last_tag) = (PStr::EMPTY, PStr::EMPTY);
        for tag in tags {
            let group = et2.get_group(&tag, 3);
            if group != last_group || tag == last_tag {
                self.store_metadata_fix(); // add fix to our lookup
                last_group = group;
            }
            let name = tag.slice(..tag.iter().position(|&b| b == b' ').unwrap_or(tag.len()));
            last_tag = tag.clone();
            let Some((_, key)) = TAG_KEYS.iter().find(|(t, _)| name == *t) else {
                self.et.warn(join!("Internal error with tag name  ", &name, " (", &tag, ")"));
                continue;
            };
            if key.is_empty() {
                continue;
            }
            let val = et2.get_value(&tag, None);
            if *key == "time" {
                if !self.time.truthy() {
                    self.time = unix_time(&val.to_pstr(), 0)?.unwrap_or_default();
                }
            } else if get(&self.fix, key).is_undef() {
                set(&self.fix, *key, val);
                if let Some(category) = key_category(key.as_bytes()) {
                    set(&self.has, category, 1);
                }
            }
        }
        Ok(true)
    }

    /// Add the fix of one document to our lookup if it is complete, and start a new one.
    fn store_metadata_fix(&mut self) {
        let fix = std::mem::take(&mut self.fix);
        let time = std::mem::take(&mut self.time);
        if !(time.truthy() && get(&fix, "lat").truthy() && get(&fix, "lon").truthy()) {
            return;
        }
        if let Some(old) = fix_at(&self.points, &time) {
            // could possibly happen if time jumps around
            for (key, val) in fix.borrow().iter() {
                set(&old, key, val.clone());
            }
            return;
        }
        // convert speed to knots
        let speed = get(&fix, "speed");
        if speed.truthy() {
            set(&fix, "speed", speed.to_num() / 1.852);
        }
        self.time = time;
        self.add_point(fix);
        self.time = Sv::Undef;
        self.num_points += 1;
    }

    // ---- finish ---------------------------------------------------------------------------------

    fn finish(&mut self, geotag: &HashRef) {
        // set date flags
        if self.no_date && !get(geotag, "NoDate").truthy() {
            self.et.warn(if self.is_date {
                "Fixes are date-less -- will use time-only interpolation"
            } else {
                "Some fixes are date-less -- may use time-only interpolation"
            });
            set(geotag, "NoDate", 1);
        }
        if self.is_date {
            set(geotag, "IsDate", 1);
        }
        let cuts = self.cut_fixes();
        // sort fixes if necessary
        if self.sort_fixes {
            self.fix_times.sort_by(|a, b| a.to_num().total_cmp(&b.to_num()));
        }
        // mark first fix of the track
        let first = self.fix_times.iter().position(|t| fix_at(&self.points, t).is_some());
        self.fix_times.drain(..first.unwrap_or(self.fix_times.len()));
        if let Some(fix) = self.fix_times.first().and_then(|t| fix_at(&self.points, t)) {
            set(&fix, "first", 1);
        }
        let verbose = self.et.verbose();
        if verbose == 0 {
            return;
        }
        let out = self.et.options.text_out.clone();
        let count = self.num_points;
        let format = self.format.name();
        out.write(join!(format!("Loaded {count} points from {format}-format GPS track log "), &self.from, "\n"));
        for (num, name) in cuts.into_iter().zip(["GeoMaxPDOP", "GeoMaxHDOP", "GeoMinSats"]) {
            if num != 0 {
                out.write(format!("Ignored {num} points due to {name} cut\n"));
            }
        }
        if count == 0 || verbose <= 1 {
            return;
        }
        let first = self.fix_times.first().cloned().unwrap_or_default();
        let last = self.fix_times.last().cloned().unwrap_or_default();
        let mut labels = ["start:", "end:  "];
        // (fixes may be in reverse order in GPX files)
        if first.to_num() > last.to_num() {
            labels.reverse();
        }
        out.write(join!("  GPS track ", labels[0], " ", print_fix_time(&first), "\n"));
        if verbose > 3 {
            for time in &self.fix_times {
                out.write(print_fix(&self.points, &[time]));
            }
        }
        out.write(join!("  GPS track ", labels[1], " ", print_fix_time(&last), "\n"));
    }

    /// Cut bad fixes if necessary. Returns the number of fixes that were removed because of their
    /// PDOP, HDOP and number of satellites.
    fn cut_fixes(&mut self) -> [i64; 3] {
        let o = &self.et.options;
        let [max_pdop, max_hdop, min_sats] = [&o.geo_max_pdop, &o.geo_max_hdop, &o.geo_min_sats].map(Sv::clone);
        let mut cuts = [0; 3];
        if !self.can_cut || ![&max_pdop, &max_hdop, &min_sats].iter().any(|v| v.truthy()) {
            return cuts;
        }
        let points = &self.points;
        self.fix_times.retain(|time| {
            let Some(fix) = fix_at(points, time) else { return false };
            let is_above = |key: &str, max: &Sv| {
                let val = get(&fix, key);
                max.truthy() && val.truthy() && number(&val, "numeric gt (>)") > max.to_num()
            };
            let sats = get(&fix, "nsats");
            let cut = if is_above("pdop", &max_pdop) {
                0
            } else if is_above("hdop", &max_hdop) {
                1
            } else if min_sats.truthy()
                && sats.is_defined()
                && !sats.str_eq("")
                && number(&sats, "numeric lt (<)") < min_sats.to_num()
            {
                2
            } else {
                return true;
            };
            points.borrow_mut().swap_remove(&time.to_pstr());
            cuts[cut] += 1;
            false
        });
        self.num_points -= cuts.iter().sum::<i64>();
        cuts
    }
}

/// `%tagKey`: tags used when geotagging from image/video files, and the corresponding fix
/// information key.
const TAG_KEYS: [(&str, &str); 9] = [
    ("GPSDateTime", "time"),
    ("GPSLatitude", "lat"),
    ("GPSLongitude", "lon"),
    ("GPSTrack", "track"),
    ("GPSSpeed", "speed"),
    ("GPSAltitude", "alt"),
    ("TimeStamp", "time"),
    // the following are needed to generate Composite GPSDateTime tag
    // since any tag not listed here is ignored
    ("GPSTimeStamp", ""),
    ("GPSDateStamp", ""),
];

/// Unix time of the date in a CSV file.
fn csv_date(val: &[u8]) -> Result<Option<f64>, PStr> {
    let (year, m, month, day) = if let Some(m) = rx!(r"^(\d{2})/(\d{2})/(\d{4})$").captures(val) {
        (m.text(3).into_owned(), m, 2, 1)
    } else if let Some(m) = rx!(r"(\d{4}).*?(\d{2}).*?(\d{2})").captures(val) {
        (m.text(1).into_owned(), m, 2, 3)
    } else if let Some(m) = rx!(r"^(\d{2})(\d{2})(\d{2})$").captures(val) {
        ((m.int(1) + 2000).to_string(), m, 2, 3) // (Columbus GPS logger)
    } else {
        return Ok(None);
    };
    time_gm([b"0", b"0", b"0", &m[day], &m[month], year.as_bytes()]).map(Some)
}

/// Seconds for the time in a CSV file.
fn csv_time(val: &[u8]) -> Option<f64> {
    if let Some(m) = rx!(r"^(\d{1,2}):(\d{2}):(\d{2}(\.\d+)?).*?(([-+])(\d{1,2}):?(\d{2}))?").captures(val) {
        // adjust for time zone if specified
        let zone = (m.int(7) * 60 + m.int(8)) * if &m[6] == b"-" { 60 } else { -60 };
        return Some(day_seconds(&m, 1) + zone as f64);
    }
    // (Columbus GPS logger)
    rx!(r"^(\d{2})(\d{2})(\d{2})$").captures(val).map(|m| day_seconds(&m, 1))
}

/// Information from one NMEA or IGC sentence. The functions return `None` if it isn't recognized.
#[derive(Default)]
struct Sentence {
    fix: Hv,
    /// Time of day in seconds.
    secs: Option<f64>,
    /// Unix time of the date.
    date: Option<f64>,
}

impl Sentence {
    fn set(&mut self, key: &'static str, val: Sv) {
        self.fix.insert(key.into(), val);
    }

    /// Set the latitude and longitude from groups with degrees, minutes and direction.
    fn set_position(&mut self, m: &Captures, i: usize) {
        self.set("lat", coordinate(&m[i], &m[i + 1], &m[i + 2] == b"N"));
        self.set("lon", coordinate(&m[i + 3], &m[i + 4], &m[i + 5] == b"E"));
    }

    /// Set the date from groups with day, month and a year with two digits. Returns false if
    /// they aren't valid.
    fn set_date(&mut self, m: &Captures, i: usize) -> Result<bool, PStr> {
        if m.int(i) > 31 || m.int(i + 1) > 12 || m.int(i + 2) > 99 {
            return Ok(false); // validate day/month/year
        }
        let year = full_year(&m[i + 2]);
        self.date = Some(time_gm([b"0", b"0", b"0", &m[i], &m[i + 1], year.as_bytes()])?);
        Ok(true)
    }

    /// IGC (flarm) (ref 4)
    fn read_igc(&mut self, line: &[u8]) -> Option<()> {
        // B0939564531208N00557021EA007670089100207
        // BHHMMSSDDMMmmmNDDDMMmmmEAaaaaaAAAAAxxyy
        //    HH     MM     SS     DD     MM     mmm          DDD    MM     mmm                aaaaa AAAAA
        //    1      2      3      4      5      6      7     8      9      10     11    12    13    14
        let re = rx!(r"^B(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(\d{3})([NS])
            (\d{3})(\d{2})(\d{3})([EW])([AV])(\d{5})(\d{5})"; "x");
        let m = re.captures(line)?;
        let minutes = |i: usize| {
            num::add(&Sv::from(&m[i]), &num::div(&Sv::from(&m[i + 1]), &Sv::Int(1000)).unwrap_or_default())
        };
        self.set("lat", coordinate(&m[4], minutes(5), &m[7] == b"N"));
        self.set("lon", coordinate(&m[8], minutes(9), &m[11] == b"E"));
        self.set("alt", if &m[12] == b"A" { (&m[14]).into() } else { Sv::Undef });
        self.secs = Some(day_seconds(&m, 1));
        Some(())
    }

    /// NMEA RMC sentence (contains date)
    fn read_rmc(&mut self, line: &[u8]) -> Result<Option<()>, PStr> {
        //  $GPRMC,092204.999,A,4250.5589,S,14718.5084,E,0.00,89.68,211200,,*25
        //  $GPRMC,093657.007,,3652.835020,N,01053.104094,E,1.642,,290913,,,A*0F
        //  $GPRMC,hhmmss.sss,A/V,ddmm.mmmm,N/S,dddmm.mmmm,E/W,spd(knots),dir(deg),DDMMYY,,*cs
        let re = rx!(r"^\$[A-Z]{2}RMC,(\d{2})(\d{2})(\d+(\.\d*)?),A?,(\d*?)(\d{1,2}\.\d+),([NS]),
            (\d*?)(\d{1,2}\.\d+),([EW]),(\d*\.?\d*),(\d*\.?\d*),(\d{2})(\d{2})(\d+)"; "x");
        let Some(m) = re.captures(line) else { return Ok(None) };
        if !self.set_date(&m, 13)? {
            return Ok(None);
        }
        self.set_position(&m, 5);
        for (key, i) in [("speed", 11), ("track", 12)] {
            if !m[i].is_empty() {
                self.set(key, (&m[i]).into());
            }
        }
        self.secs = Some(day_seconds(&m, 1));
        Ok(Some(()))
    }

    /// NMEA GGA sentence (no date)
    fn read_gga(&mut self, line: &[u8]) -> Option<()> {
        //  $GPGGA,092204.999,4250.5589,S,14718.5084,E,1,04,24.4,19.7,M,,,,0000*1F
        //  $GPGGA,093657.000,3652.835020,N,01053.104094,E,,8,,166.924,M,40.9,M,,*77
        //  $GPGGA,hhmmss.sss,ddmm.mmmm,N/S,dddmm.mmmm,E/W,0=invalid,sats,hdop,alt,M,...
        let re = rx!(r"^\$[A-Z]{2}GGA,(\d{2})(\d{2})(\d+(\.\d*)?),(\d*?)(\d{1,2}\.\d+),([NS]),
            (\d*?)(\d{1,2}\.\d+),([EW]),[1-6]?,(\d+)?,(\.\d+|\d+\.?\d*)?,(-?\d+\.?\d*)?,M?"; "x");
        let m = re.captures(line)?;
        self.set_position(&m, 5);
        for (key, i) in [("nsats", 11), ("hdop", 12), ("alt", 13)] {
            self.set(key, m.get(i).map_or(Sv::Undef, Sv::from));
        }
        self.secs = Some(day_seconds(&m, 1));
        Some(())
    }

    /// NMEA GLL sentence (no date)
    fn read_gll(&mut self, line: &[u8]) -> Option<()> {
        //  $GPGLL,4250.5589,S,14718.5084,E,092204.999,A*2D
        //  $GPGLL,ddmm.mmmm,N/S,dddmm.mmmm,E/W,hhmmss.sss,A/V*cs
        let re = rx!(r"^\$[A-Z]{2}GLL,(\d*?)(\d{1,2}\.\d+),([NS]),(\d*?)(\d{1,2}\.\d+),([EW]),
            (\d{2})(\d{2})(\d+(\.\d*)?),A"; "x");
        let m = re.captures(line)?;
        self.set_position(&m, 1);
        self.secs = Some(day_seconds(&m, 7));
        Some(())
    }

    /// NMEA GSA sentence (satellite status, no date)
    fn read_gsa(&mut self, line: &[u8]) -> Option<()> {
        // $GPGSA,A,3,04,05,,,,,,,,,,,pdop,hdop,vdop*HH
        let re = rx!(r"^\$[A-Z]{2}GSA,[AM],([23]),((?:\d*,){11}(?:\d*)),
            (\d+\.?\d*|\.\d+)?,(\d+\.?\d*|\.\d+)?,(\d+\.?\d*|\.\d+)?\*"; "x");
        let m = re.captures(line)?;
        self.set("fixtype", join!(&m[1], "d").into());
        for (key, i) in [("sats", 2), ("pdop", 3), ("hdop", 4), ("vdop", 5)] {
            self.set(key, m.get(i).map_or(Sv::Undef, Sv::from));
        }
        // count the number of acquired satellites
        self.set("nsats", m[2].split(|&b| b == b',').filter(|s| !s.is_empty()).count().into());
        Some(())
    }

    /// NMEA ZDA sentence (date/time, contains date)
    fn read_zda(&mut self, line: &[u8]) -> Result<Option<()>, PStr> {
        //  $GPZDA,093655.000,29,09,2013,,*58
        //  $GPZDA,hhmmss.ss,DD,MM,YYYY,tzh,tzm (hhmmss in UTC)
        let re = rx!(r"^\$[A-Z]{2}ZDA,(\d{2})(\d{2})(\d{2}(\.\d*)?),(\d+),(\d+),(\d+)");
        let Some(m) = re.captures(line) else { return Ok(None) };
        self.secs = Some(day_seconds(&m, 1));
        self.date = Some(time_gm([b"0", b"0", b"0", &m[5], &m[6], &m[7]])?);
        Ok(Some(()))
    }

    /// Magellan eXplorist PMGNTRK (Proprietary MaGellaN TRacK) sentence (optional date)
    fn read_pmgntrk(&mut self, line: &[u8]) -> Result<Option<()>, PStr> {
        // $PMGNTRK,4415.026,N,07631.091,W,00092,M,185031.06,A,,020409*65
        // $PMGNTRK,ddmm.mmm,N/S,dddmm.mmm,E/W,alt,F/M,hhmmss.ss,A/V,trkname,DDMMYY*cs
        let re = rx!(r"^\$PMGNTRK,(\d+)(\d{2}\.\d+),([NS]),(\d+)(\d{2}\.\d+),([EW]),(-?\d+\.?\d*),([MF]),
            (\d{2})(\d{2})(\d+(\.\d*)?),A,(?:[^,]*,(\d{2})(\d{2})(\d+))?"; "x");
        let Some(m) = re.captures(line) else { return Ok(None) };
        self.set_position(&m, 1);
        let alt = Sv::from(&m[7]);
        self.set("alt", if &m[8] == b"M" { alt } else { (alt.to_num() * 12.0 * 0.0254).into() });
        self.secs = Some(day_seconds(&m, 9));
        // optional date is available in PMGNTRK sentence
        if m.get(15).is_some() && !self.set_date(&m, 13)? {
            return Ok(None);
        }
        Ok(Some(()))
    }

    /// Honeywell HMR3000 PTNTHPR (Heading Pitch Roll) sentence (no date)
    /// (ref http://www.gpsarea.com/uploadfile/download/introduce/hmr3000_manual.pdf)
    fn read_ptnthpr(&mut self, line: &[u8]) -> Option<()> {
        // $PTNTHPR,85.9,N,-0.9,N,0.8,N*HH
        // $PTNTHPR,heading,heading status,pitch,pitch status,roll,roll status,*cs
        // status: L=low alarm, M=low warning, N=normal, O=high warning
        //         P=high alarm, C=tuning analog circuit
        // (ignore this information on any alarm status)
        let m = rx!(r"^\$PTNTHPR,(-?[\d.]+),[MNO],(-?[\d.]+),[MNO],(-?[\d.]+),[MNO]").captures(line)?;
        for (key, i) in [("dir", 1), ("pitch", 2), ("roll", 3)] {
            self.set(key, (&m[i]).into());
        }
        Some(())
    }
}
