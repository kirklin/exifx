// SPDX-License-Identifier: GPL-3.0-or-later
//! Metadata in the segments of JPEG files.

use super::*;
use crate::engine::binary::{get32u, get64u, put32, put_bytes, set_order};
use crate::engine::convert::is_int;
use crate::engine::table::require;
use crate::perl::pstr::index;

/// The segment being processed.
struct App {
    marker: u8,
    name: PStr,
    data: PStr,
    /// Position of the data in the file.
    pos: i64,
}

impl App {
    fn len(&self) -> i64 {
        self.data.len() as i64
    }

    fn identify(&self) -> Option<AppType> {
        AppType::identify(self.marker, &self.data)
    }

    /// Directory with some other data in this segment. The data starts at the position of
    /// the segment.
    fn dir_of(&self, data: PStr) -> DirInfo {
        DirInfo { parent: Some(self.name.clone()), data_pos: Some(self.pos), base: Some(0), ..DirInfo::from_data(data) }
    }

    /// Directory after a header, with offsets relative to a position in this segment (or
    /// to the start of the file).
    fn dir_at(&self, start: i64, base: Option<i64>) -> DirInfo {
        let mut dir = self.dir_of(self.data.clone());
        dir_start(&mut dir, start, base);
        dir
    }

    /// Process the data after a header.
    fn process(&self, et: &mut ExifTool, table: Table, start: i64) -> i64 {
        et.process_directory(&mut self.dir_at(start, None), table)
    }
}

/// How a segment is described in the HTML dump.
#[derive(Default)]
struct Report {
    /// What it contains (empty if it wasn't recognized).
    kind: PStr,
    desc: Option<String>,
    tip: Option<String>,
    /// Is there a definition for this segment in the JPEG table?
    in_table: bool,
}

impl Report {
    fn new(kind: impl Into<PStr>) -> Option<Report> {
        Some(Report { kind: kind.into(), ..Report::default() })
    }

    fn unknown() -> Option<Report> {
        Some(Report::default())
    }
}

/// A report, or `None` if there is nothing more to do for a segment (it was skipped, or
/// is in the HTML dump already).
type Outcome = Option<Report>;

impl Chunks {
    /// Add a chunk. Returns all data after the last one.
    fn add(&mut self, et: &mut ExifTool, name: &str, num: i64, total: i64, data: &[u8]) -> Option<PStr> {
        match self.total {
            // abort parsing if the total chunk count is inconsistent
            Some(t) if t != total => self.count = None,
            Some(_) => {}
            None => {
                self.count = Some(0);
                self.total = Some(total);
                if total == 0 {
                    et.warn(format!("{name} chunk count is zero"));
                }
            }
        }
        let Some(count) = &mut self.count else {
            et.warn(format!("Invalid or extraneous {name} chunk(s)"));
            return None;
        };
        *count += 1;
        let complete = *count >= total;
        if self.parts.contains_key(&num) {
            et.warn(format!("Duplicate {name} chunk number(s)"));
        }
        self.parts.entry(num).or_default().extend_from_slice(data);
        if !complete {
            return None;
        }
        self.count = None; // prevent reprocessing
        Some(std::mem::take(&mut self.parts).into_values().collect::<Vec<_>>().concat().into())
    }
}

impl Reader {
    /// Process a segment with data (all but SOF).
    pub(super) fn segment(&mut self, et: &mut ExifTool, marker: u8, data: PStr, pos: i64) {
        let is_app = marker & 0xf0 == 0xe0;
        // save the DQT data only if JPEGDigest has been requested
        // (Note: since we aren't checking the API RequestAll option here, the application
        //  must use the RequestTags option to generate these tags if they have not been
        //  specifically requested.  The reason is that there is too much overhead involved
        //  in the calculation of this tag to make this worth the CPU time.)
        if marker == DQT
            && (et.is_requested("jpegdigest")
                || et.is_requested("jpegqualityestimate")
                || et.options.request_all.to_int() > 2)
        {
            let num = data.first().map(|b| usize::from(b & 0x0f)); // get table index
            if let Some(d) = num.and_then(|n| self.dqt.get_mut(n)) {
                *d = Some(data.clone()); // save for hash calculation
            }
        }
        // handle all other markers
        let app = App { marker, name: jpeg_marker_name(marker), data, pos };
        let len = app.len();
        if is_app {
            self.app_bytes += len + 4; // total size of APP segments
        }
        if self.verbose != 0 {
            let max_len = if self.verbose == 4 { 128 } else { self.dump_opts.max_len };
            self.print_segment(et, &app.name, &app.data, pos, max_len);
        }
        let outcome = match marker {
            0xe0 => self.app0(et, &app),
            0xe1 => self.app1(et, &app),
            0xe2 => self.app2(et, &app),
            0xe3 => self.app3(et, &app),
            0xe4 => self.app4(et, &app),
            0xe5 => self.app5(et, &app),
            0xe6 => self.app6(et, &app),
            0xe7 => self.app7(et, &app),
            0xe8 | 0xe9 => self.app8_and_9(et, &app),
            0xea => self.app10(et, &app),
            0xeb => self.app11(et, &app),
            0xec..=0xef => self.app12_to_15(et, &app),
            _ => self.other_segment(et, &app),
        };
        let Some(report) = outcome else { return };
        if report.in_table {
            et.handle_tag(table("JPEG::Main"), &app.name, &app.data);
        }
        if report.kind.is_empty() && (et.options.unknown.truthy() || et.options.validate.truthy()) {
            let n = app.data.iter().take_while(|b| (0x20..0x7f).contains(*b)).count();
            let text = match app.data.get(n) {
                Some(0) if (1..=20).contains(&n) => format!(" '{}'", app.data.slice(..n)),
                _ => String::new(),
            };
            et.warn_minor(format!("Unknown {}{text} segment", app.name), 1);
        }
        if et.is_dump() {
            let desc = report.desc.unwrap_or_else(|| {
                let space = if report.kind.is_empty() { "" } else { " " };
                format!("{}{space}{} segment", app.name, report.kind)
            });
            et.hdump(pos - 4, len + 4, &desc, report.tip.as_deref(), 0x08, None);
            self.dump_end = pos + len;
        }
    }

    /// Is the next segment of the same type, with data that meets a condition?
    fn next_is(&self, app: &App, test: impl Fn(&[u8]) -> bool) -> bool {
        self.next.as_ref().is_some_and(|s| s.marker == Some(app.marker) && s.data.as_ref().is_some_and(|d| test(d)))
    }

    /// Add the headers of a segment to the HTML dump.
    fn dump_headers(&mut self, et: &mut ExifTool, app: &App, name: &str, size: i64) {
        if et.is_dump() {
            let (tip, kind) = (format!("Data size: {} bytes", app.len()), format!("{} data type: {name}", app.name));
            et.hdump(app.pos - 4, 4, &format!("{} header", app.name), Some(&tip), 0, None);
            et.hdump(app.pos, size, &format!("{name} header"), Some(&kind), 0, None);
            self.dump_end = app.pos + app.len();
        }
    }

    /// Store the preview, unless it continues in a segment of the given type.
    fn finish_preview(&mut self, et: &mut ExifTool, more: u8) {
        if self.next.as_ref().is_none_or(|s| s.marker != Some(more)) {
            if let Some(p) = self.preview.take() {
                et.found_tag("PreviewImage", PStr::from(p));
            }
        }
    }

    /// APP0: JFIF, JFXX, CIFF, AVI1, Ocad
    fn app0(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        match app.identify() {
            Some(AppType::Jfif) => {
                set_order(Order::Big);
                app.process(et, table("JFIF::Main"), 5); // start at byte 5
                Report::new("JFIF")
            }
            Some(AppType::Jfxx(tag)) => {
                if let Some(info) = et.get_tag_info(table("JFIF::Extension"), i64::from(tag)) {
                    et.found_tag(&info, app.data.slice(6..));
                }
                Report::new("JFXX")
            }
            Some(AppType::Ciff) => {
                if self.fast > 1 {
                    return None; // skip processing for very fast
                }
                let mut dir = DirInfo::from_raf(&Raf::from_data(app.data.clone()));
                et.set_group1 = Some("CIFF".into());
                et.path.push("CIFF".into());
                let crw = table("CanonRaw::Main");
                et.call_process(&find_code("Image::ExifTool::CanonRaw::ProcessCRW"), &mut dir, crw);
                et.path.pop();
                et.set_group1 = None;
                Report::new("CIFF")
            }
            Some(AppType::Avi1) => {
                set_order(Order::Big);
                app.process(et, table("JPEG::AVI1"), 4);
                Report::new("AVI1")
            }
            Some(AppType::Ocad) => {
                set_order(Order::Big);
                app.process(et, table("JPEG::Ocad"), 4);
                Report::new("Ocad")
            }
            _ => Report::unknown(),
        }
    }

    /// APP1: EXIF, XMP, QVCI, FLIR, PARROT
    fn app1(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        let len = app.len();
        match app.identify() {
            Some(AppType::Exif(junk)) => {
                self.exif(et, app, junk);
                None // (was dumped already)
            }
            Some(AppType::ExtendedXmp) => {
                let tip = self.extended_xmp_chunk(et, app);
                Some(Report { kind: "Extended XMP".into(), tip: Some(tip), ..Report::default() })
            }
            Some(AppType::Qvci) => {
                app.process(et, table("Casio::QVCI"), 0);
                Report::new("QVCI")
            }
            Some(AppType::Flir) => {
                // must concatenate FLIR chunks (note: handle the case where
                // some software erroneously writes zeros for the chunk counts)
                let num = get8u(&app.data, 6);
                let total = get8u(&app.data, 7) + 1; // (note the "+ 1"!)
                if self.verbose != 0 {
                    self.print(et, format!("FLIR chunk {} of {total}\n", num + 1));
                }
                // process the FLIR information if we have all of the chunks
                if let Some(data) = self.flir.add(et, "FLIR", num, total, &app.data.slice(8..)) {
                    let mut dir = DirInfo {
                        data_pt: Some(data),
                        parent: Some(app.name.clone()),
                        dir_name: Some("FLIR".into()),
                        ..DirInfo::default()
                    };
                    et.process_directory(&mut dir, table("FLIR::FFF"));
                }
                Report::new("FLIR")
            }
            Some(AppType::Parrot) => {
                // (don't know if this could span multiple segments)
                et.handle_tag(table("JPEG::Main"), "APP1", &app.data);
                Report::new("Parrot")
            }
            kind => {
                // Hmmm.  Could be XMP, let's see
                let is_xmp = kind == Some(AppType::Xmp);
                let mut processed = false;
                if is_xmp {
                    // also try to parse XMP with a non-standard header
                    // (note: this non-standard XMP is ignored when writing)
                    let standard = has_header(&app.data, XMP_HEADER);
                    let mut dir = app.dir_at(if standard { XMP_HEADER.len() as i64 } else { 0 }, None);
                    dir.dir_name = Some(if standard { "XMP" } else { "XML" }.into());
                    processed = et.process_directory(&mut dir, table("XMP::Main")) != 0;
                    if processed && !standard {
                        et.warn("Non-standard header for APP1 XMP segment");
                    }
                }
                if self.verbose != 0 && !processed {
                    et.warn(format!("Ignored APP1 segment length {len} (unknown header)"));
                }
                Report::new(if is_xmp { "XMP" } else { "" })
            }
        }
    }

    /// EXIF, which may continue in the next segments.
    fn exif(&mut self, et: &mut ExifTool, app: &App, junk: usize) {
        // get the data block (into a common variable)
        let hdr_len = (EXIF_HEADER.len() + junk) as i64;
        if junk != 0 {
            et.warn_minor("Unknown garbage at start of EXIF segment", 1);
        } else if !app.data.starts_with(b"Exif\0") {
            et.warn_minor("Incorrect EXIF segment identifier", 1);
        }
        self.dump_headers(et, app, "Exif", hdr_len);
        let mut data = app.data.clone();
        let mut pos = app.pos;
        if let Some(all) = &mut self.combined {
            self.skip.push(Sv::list(vec![(pos - 4).into(), (pos + hdr_len).into()]));
            all.extend_from_slice(&data.slice(hdr_len as usize..));
            pos = self.first_pos;
        }
        // peek ahead to see if the next segment is extended EXIF
        if self.next_is(app, |d| d.strip_prefix(EXIF_HEADER).is_some_and(|d| !is_tiff(d))) {
            // initialize combined data if necessary
            if self.combined.is_none() {
                self.combined = Some(data.into_vec());
                self.first_pos = pos;
                et.warn_minor("File contains multi-segment EXIF", 1);
                et.set("ExtendedEXIF", 1);
            }
            return;
        }
        if let Some(all) = self.combined.take() {
            data = all.into();
        }
        let mut dir = DirInfo { data_pos: Some(pos), ..app.dir_of(data.clone()) };
        dir_start(&mut dir, hdr_len, Some(hdr_len));
        let skipping = !self.skip.is_empty();
        if skipping {
            et.set("SkipData", Sv::list(std::mem::take(&mut self.skip)));
        }
        // extract the EXIF information (it is in standard TIFF format)
        if et.process_tiff(&mut dir, Some(table("Exif::Main"))) == 0 {
            et.warn("Malformed APP1 EXIF segment");
        }
        // scan for Vivo HiddenData if necessary
        // (stored as UserComment by some models)
        if et.str("Make") == "vivo" && !et.raw_value("UserComment").to_pstr().starts_with(b"filter:") {
            let start = index(&data, b"filter: ", 0);
            if let Some((a, b)) = start.and_then(|a| Some((a, index(&data, b"; \n\0", a + 8)? + 3))) {
                et.hdump(pos + a as i64, (b + 1 - a) as i64, "[Vivo HiddenData]", None, 0x08, None);
                et.handle_tag(table("Trailer::Vivo"), "HiddenData", data.slice(a..b));
            }
        }
        self.check_preview(et);
        if skipping {
            et.delete("SkipData");
        }
    }

    /// Find out if there may be a preview image behind the image.
    fn check_preview(&mut self, et: &mut ExifTool) {
        // avoid looking for preview unless necessary because it really slows
        // us down -- only look for it if we found pointer, and preview is
        // outside EXIF, and PreviewImage is specifically requested
        let mut start = et.get_value("PreviewImageStart", Some(ValueType::ValueConv));
        let mut len = et.get_value("PreviewImageLength", Some(ValueType::ValueConv));
        if !start.truthy() || (!len.truthy() && et.flag("PreviewError")) {
            start = et.get("PreviewImageStart");
            len = et.get("PreviewImageLength");
        }
        let valid = |v: &Sv| v.truthy() && is_int(&v.to_pstr());
        let exif_end = et.exif_pos.unwrap_or(0) + et.exif_data.as_ref().map_or(0, |d| d.len() as i64);
        if valid(&start)
            && valid(&len)
            && start.to_int() + len.to_int() > exif_end
            && (et.is_requested("previewimage")
                // (extracted normally, so check Binary option)
                || (et.options.binary.truthy() && !et.excl_tag_lookup.contains(&b"previewimage"[..])))
        {
            et.set("PreviewImageStart", start);
            et.set("PreviewImageLength", len);
            self.want_trailer = true;
        }
    }

    /// Save a chunk of extended XMP. Returns a description of it.
    ///
    /// The header has 75 bytes: 35 bytes signature, 32 bytes GUID (MD5 hash of full
    /// extended XMP data in ASCII), 4 bytes total size of extended XMP data, 4 bytes
    /// offset for this XMP data portion.
    fn extended_xmp_chunk(&mut self, et: &mut ExifTool, app: &App) -> String {
        if app.len() <= 75 {
            let msg = "Invalid extended XMP segment";
            et.warn(msg);
            return msg.into();
        }
        let guid = app.data.slice(35..67);
        // (the byte order may not be big-endian here)
        let word = |i: usize| app.data[i..i + 4].iter().fold(0, |n, b| n << 8 | i64::from(*b));
        let (size, off) = (word(67), word(71));
        if !guid.iter().all(u8::is_ascii_alphanumeric) {
            // (technically, should be uppercase)
            let msg = "Invalid extended XMP GUID";
            et.warn(msg);
            return msg.into();
        }
        if self.extended_xmp.get(&guid).is_some_and(|x| x.size != size) {
            et.warn("Inconsistent extended XMP size");
        }
        let tip =
            format!("Full length: {size}\nChunk offset: {off}\nChunk length: {}\nGUID: {guid}", app.len() - 75);
        // (delay processing extended XMP until after reading all segments)
        let xmp = self.extended_xmp.entry(guid).or_default();
        xmp.size = size;
        xmp.chunks.insert(off, app.data.slice(75..));
        tip
    }

    /// APP2: ICC Profile, FPXR, MPF, InfiRay, URN, PreviewImage
    fn app2(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        let report = match app.identify() {
            Some(AppType::IccProfile) => {
                self.icc_chunk(et, app);
                Report::new("ICC_Profile")
            }
            Some(AppType::FlashPix) => {
                self.flash_pix(et, app)?;
                Report::new("FPXR")
            }
            Some(AppType::Mpf) => {
                let mut dir = app.dir_at(4, Some(4));
                dir.multi = Some(1); // the MP Attribute IFD will be MPF1
                self.dump_headers(et, app, "MPF", 4);
                // extract the MPF information (it is in standard TIFF format)
                et.process_tiff(&mut dir, Some(table("MPF::Main")));
                None // (was dumped already)
            }
            Some(AppType::InfiRayVersion) => {
                et.set("HasIJPEG", 1);
                set_order(Order::Little);
                app.process(et, table("InfiRay::Version"), 0);
                Report::new("InfiRay Version")
            }
            Some(AppType::Preview(start)) => {
                self.preview = Some(app.data.slice(start..).into_vec());
                Report::new("Preview Image")
            }
            Some(AppType::XiaomiPreview) => self.xiaomi_preview(et, app),
            Some(AppType::Urn) => {
                // (found in Apple HDR images)
                Some(Report { kind: "URN".into(), in_table: true, ..Report::default() })
            }
            _ => match &mut self.preview {
                Some(p) => {
                    p.extend_from_slice(&app.data);
                    Report::new("Preview Image")
                }
                None => Report::unknown(),
            },
        };
        self.finish_preview(et, app.marker);
        report
    }

    fn icc_chunk(&mut self, et: &mut ExifTool, app: &App) {
        // must concatenate profile chunks (note: handle the case where
        // some software erroneously writes zeros for the chunk counts)
        let (num, total) = (get8u(&app.data, 12), get8u(&app.data, 13));
        if self.verbose != 0 {
            self.print(et, format!("ICC_Profile chunk {num} of {total}\n"));
        }
        // process profile if we have all of the chunks
        if let Some(profile) = self.icc.add(et, "ICC_Profile", num, total, &app.data.slice(14..)) {
            let mut dir = DirInfo { data_pos: Some(app.pos + 14), base: None, ..app.dir_of(profile) };
            et.process_directory(&mut dir, table("ICC_Profile::Main"));
        }
    }

    /// FlashPix information in APP2 or APP4. `None` if it was skipped.
    fn flash_pix(&mut self, et: &mut ExifTool, app: &App) -> Option<()> {
        if self.fast > 1 {
            return None; // skip processing for very fast
        }
        // set flag if this is the last FPXR segment
        let last = !self.next_is(app, |d| d.starts_with(b"FPXR\0"));
        let mut dir = app.dir_at(0, None).with("LastFPXR", Sv::bool(last));
        et.process_directory(&mut dir, table("FlashPix::Main"));
        Some(())
    }

    /// APP2 XMTH segment in XiaomiMess of HEIC file
    fn xiaomi_preview(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        if let Some(x) = &mut self.xmth {
            self.combined.get_or_insert_default().extend_from_slice(&app.data.slice(4..));
            x.count += 1;
        } else if app.data.get(9..13) == Some(b"\xff\xd8\xff\xe1") {
            self.combined = Some(app.data.slice(9..).into_vec());
            // Size includes JUNK (preview image trailer?)
            let size = app.data[4..8].iter().fold(0, |n, b| n << 8 | i64::from(*b));
            self.xmth = Some(XiaomiPreview { size, num: get8u(&app.data, 8), count: 1 });
        } else {
            return Report::new("Xiaomi Junk");
        }
        let mut tip = None;
        if let Some(XiaomiPreview { size, num, count }) = &self.xmth {
            tip = Some(format!("Segment {count} of {num}\nTotal Size: {size}"));
            if count == num {
                let data = self.combined.take().unwrap_or_default();
                if data.len() as i64 != *size {
                    et.warn("Size error reding Xiaomi Preview");
                } else {
                    et.found_tag("PreviewImage", PStr::from(data));
                }
                self.xmth = None;
            }
        }
        Some(Report { kind: "Xiaomi Preview".into(), tip, ..Report::default() })
    }

    /// APP3: Kodak "Meta", Stim, JPS, thermal data
    fn app3(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        let infiray = et.flag("HasIJPEG");
        let report = match app.identify() {
            Some(AppType::KodakMeta) => {
                self.dump_long_header(et, app, "Meta");
                et.process_tiff(&mut app.dir_at(6, Some(6)), Some(table("Kodak::Meta")));
                None // (was dumped already)
            }
            Some(AppType::Stim) => {
                self.dump_headers(et, app, "Stim", 5);
                // extract the Stim information (it is in standard TIFF format)
                et.process_tiff(&mut app.dir_at(6, Some(6)), Some(table("Stim::Main")));
                None // (was dumped already)
            }
            Some(AppType::Jps) => {
                if et.file_type == "JPEG" {
                    et.override_file_type("JPS", None, None);
                }
                set_order(Order::Big);
                app.process(et, table("JPEG::JPS"), 0);
                Report::new("JPS")
            }
            _ if infiray || et.str("Make") == "DJI" => {
                // add this data to the combined data if it exists
                if let Some(all) = &mut self.combined {
                    all.extend_from_slice(&app.data);
                }
                if self.next_is(app, |_| true) {
                    self.combined.get_or_insert_with(|| app.data.to_vec());
                } else {
                    // process InfiRay/DJI thermal data
                    let data = self.combined.take().map_or_else(|| app.data.clone(), PStr::from);
                    et.handle_tag(table("JPEG::Main"), "APP3", data);
                }
                Report::new(if infiray { "InfiRay ImagingData" } else { "DJI ThermalData" })
            }
            Some(AppType::Preview(_)) => {
                self.preview = Some(app.data.to_vec()); // (Samsung, HP, BenQ)
                Report::new("PreviewImage")
            }
            _ => Report::unknown(),
        };
        self.finish_preview(et, 0xe4); // this preview continues in APP4
        report
    }

    /// Header of a segment in the HTML dump, including the first bytes of the data.
    fn dump_long_header(&mut self, et: &mut ExifTool, app: &App, name: &str) {
        if et.is_dump() {
            et.hdump(app.pos - 4, 10, &format!("{} {name} header", app.name), None, 0, None);
            self.dump_end = app.pos + app.len();
        }
    }

    /// APP4: InfiRay, "SCALADO", FPXR, DJI, PreviewImage
    fn app4(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        let is_dji = et.str("Make") == "DJI";
        let has = |i: usize, s: &[u8]| app.data.get(i..i + s.len()) == Some(s);
        let params2 = [64, 32].into_iter().find(|n| has(*n, b"\x2c\x01\x20\0"));
        let report = match app.identify() {
            Some(AppType::Scalado) => {
                self.scalado_chunk(et, app);
                Report::new("SCALADO")
            }
            Some(AppType::QualcommDualCamera) => {
                let mut dir = app.dir_at(31, None);
                dir.dir_name = Some("Qualcomm Dual Camera".into());
                et.process_directory(&mut dir, table("Qualcomm::DualCamera"));
                Report::new("Qualcomm Dual Camera")
            }
            Some(AppType::FlashPix) => {
                self.flash_pix(et, app)?;
                Report::new("FPXR")
            }
            _ if is_dji && has(0, b"\xaa\x55\x12\x06") => {
                et.process_directory(&mut app.dir_at(0, Some(0)), table("DJI::ThermalParams"));
                Report::new("DJI ThermalParams")
            }
            _ if is_dji && params2.is_some() => {
                let start = params2.map_or(0, |n| n - 32) as i64;
                let params = table("DJI::ThermalParams2");
                et.process_directory(&mut app.dir_at(start, Some(0)), params);
                Report::new("DJI ThermalParams2")
            }
            _ if is_dji && has(32, b"\xaa\x55\x38\0") => {
                et.process_directory(&mut app.dir_at(32, Some(0)), table("DJI::ThermalParams3"));
                Report::new("DJI ThermalParams3")
            }
            _ if et.flag("HasIJPEG") && app.len() >= 120 => {
                set_order(Order::Little);
                app.process(et, table("InfiRay::Factory"), 0);
                Report::new("InfiRay Factory")
            }
            _ => match &mut self.preview {
                Some(p) => {
                    // continued Samsung S1060 preview from APP3
                    p.extend_from_slice(&app.data);
                    Report::new("PreviewImage")
                }
                None => Report::unknown(),
            },
        };
        // (also seen "QTI Debug Metadata\0" segment in some newer Samsung images)
        // BenQ DC E1050 continues preview in APP5
        self.finish_preview(et, 0xe5);
        report
    }

    fn scalado_chunk(&mut self, et: &mut ExifTool, app: &App) {
        let v = unpack("x8n2N", &app.data);
        let at = |i: usize| v.get(i).map_or(0, Sv::to_int);
        // assume that the segments are in order and just concatinate them
        let all = self.scalado.get_or_insert_default();
        all.extend_from_slice(&app.data.slice(16..));
        if at(1) == at(0) - 1 {
            if at(2) != all.len() as i64 {
                et.warn_minor("Possibly corrupted APP4 SCALADO data", 1);
            }
            let mut dir = DirInfo {
                parent: Some(app.name.clone()),
                data_pt: self.scalado.take().map(PStr::from),
                ..DirInfo::default()
            };
            et.process_directory(&mut dir, table("Scalado::Main"));
        }
    }

    /// APP5: InfiRay, Ricoh "RMETA", Samsung
    fn app5(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        match app.identify() {
            Some(AppType::RicohRmeta) => {
                // (NOTE: apparently these may span multiple segments, but I haven't seen
                // a sample like this, so multi-segment support hasn't yet been implemented)
                et.process_directory(&mut app.dir_at(6, Some(6)), table("Ricoh::RMETA"));
                Report::new("Ricoh RMETA")
            }
            Some(AppType::SamsungUniqueId) => {
                et.handle_tag(table("Samsung::APP5"), "ssuniqueid", app.data.slice(11..));
                Report::unknown() // (this is what ExifTool does)
            }
            _ if et.str("Make") == "DJI" => {
                et.handle_tag(table("JPEG::Main"), "APP5", &app.data);
                Report::new("DJI ThermalCal")
            }
            _ if et.flag("HasIJPEG") && app.len() >= 38 => {
                set_order(Order::Little);
                app.process(et, table("InfiRay::Picture"), 0);
                Report::new("InfiRay Picture")
            }
            _ => match self.preview.take() {
                Some(mut p) => {
                    p.extend_from_slice(&app.data);
                    et.found_tag("PreviewImage", PStr::from(p));
                    Report::new("PreviewImage")
                }
                None => Report::unknown(),
            },
        }
    }

    /// APP6: InfiRay, Toshiba EPPIM, NITF, HP_TDHD
    fn app6(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        match app.identify() {
            Some(AppType::Eppim) => {
                self.dump_long_header(et, app, "EPPIM");
                et.process_tiff(&mut app.dir_at(6, Some(6)), Some(table("JPEG::EPPIM")));
                None // (was dumped already)
            }
            Some(AppType::Nitf) => {
                set_order(Order::Big);
                app.process(et, table("JPEG::NITF"), 5);
                Report::new("NITF")
            }
            Some(AppType::HpTdhd) => {
                // HP Photosmart R837 APP6 "TDHD" segment
                // (ignore first TDHD element because size includes 12-byte tag header)
                app.process(et, table("HP::TDHD"), 12);
                Report::new("TDHD")
            }
            Some(AppType::GoPro) => {
                app.process(et, table("GoPro::GPMF"), 6);
                Report::new("GoPro")
            }
            Some(AppType::DjiDtat) => {
                et.handle_tag(table("JPEG::Main"), "APP6", &app.data);
                Report::new("DJI_DTAT")
            }
            _ if et.flag("HasIJPEG") && app.len() >= 129 => {
                set_order(Order::Little);
                app.process(et, table("InfiRay::MixMode"), 0);
                Report::new("InfiRay MixMode")
            }
            _ => Report::unknown(),
        }
    }

    /// APP7: InfiRay, Pentax, Huawei, Qualcomm
    fn app7(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        match app.identify() {
            Some(AppType::Pentax(len, order)) => {
                // found in K-3 and Ricoh GR_IV images (is this multi-segment??)
                set_order(order);
                let mut dir = app.dir_at(len as i64, Some(0));
                dir.dir_name = Some("Pentax APP7".into());
                self.dump_headers(et, app, "Pentax", len as i64);
                et.process_directory(&mut dir, table("Pentax::Main"));
                None // (was dumped already)
            }
            Some(AppType::Huawei(order)) => {
                set_order(order);
                let mut dir = app.dir_at(16, Some(8));
                dir.dir_name = Some("Huawei APP7".into());
                self.dump_headers(et, app, "Huawei", 16);
                et.set_group0 = Some("APP7".into());
                et.set_group1 = Some("Huawei".into());
                et.process_directory(&mut dir, table("Unknown::Main"));
                et.set_group0 = None;
                et.set_group1 = None;
                None // (was dumped already)
            }
            Some(AppType::DjiDebug) => {
                et.set_group0 = Some("APP7".into());
                et.process_directory(&mut app.dir_at(8, Some(0)), table("DJI::Info"));
                et.set_group0 = None;
                Report::new("DJI Info")
            }
            Some(AppType::Qualcomm) => {
                // found in HP iPAQ_VoiceMessenger
                let mut dir = app.dir_at(27, None);
                dir.dir_name = Some("Qualcomm".into());
                et.process_directory(&mut dir, table("Qualcomm::Main"));
                Report::new("Qualcomm")
            }
            _ if et.flag("HasIJPEG") && app.len() >= 32 => {
                set_order(Order::Little);
                app.process(et, table("InfiRay::OpMode"), 0);
                Report::new("InfiRay OpMode")
            }
            _ => Report::unknown(),
        }
    }

    /// APP8: InfiRay, SPIFF, SEAL; APP9: InfiRay, Media Jukebox, SEAL
    fn app8_and_9(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        let infiray = et.flag("HasIJPEG");
        match app.identify() {
            Some(AppType::Spiff) => {
                app.process(et, table("JPEG::SPIFF"), 6);
                Report::new("SPIFF")
            }
            Some(AppType::MediaJukebox) => {
                // (start parsing after the "<MJMD>")
                let mut dir = app.dir_at(22, None);
                dir.dir_name = Some("MediaJukebox".into());
                require("Image::ExifTool::XMP");
                let proc = find_code("Image::ExifTool::XMP::ProcessXMP");
                et.process_directory_with(&mut dir, table("JPEG::MediaJukebox"), Some(&proc));
                Report::new("MediaJukebox")
            }
            _ if infiray && app.marker == 0xe8 && app.len() >= 32 => {
                set_order(Order::Little);
                app.process(et, table("InfiRay::Isothermal"), 0);
                Report::new("InfiRay Isothermal")
            }
            _ if infiray && app.marker == 0xe9 && app.len() >= 768 => {
                set_order(Order::Little);
                app.process(et, table("InfiRay::Sensor"), 0);
                Report::new("InfiRay Sensor")
            }
            Some(AppType::Seal) => {
                app.process(et, table("XMP::SEAL"), 5);
                Report::new("SEAL")
            }
            _ => Report::unknown(),
        }
    }

    /// APP10: PhotoStudio Unicode comments, HDR gain curve
    fn app10(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        match app.identify() {
            Some(AppType::PhotoStudio) => {
                let comment = et.decode_order(&app.data.slice(8..), "UTF16", Some(Order::Big));
                et.found_tag("Comment", comment);
                Report::new("PhotoStudio")
            }
            // (HDR gain curve? PH guess)
            Some(AppType::Arot) => Some(Report { kind: "AROT".into(), in_table: true, ..Report::default() }),
            _ => Report::unknown(),
        }
    }

    /// APP11: JPEG-HDR, JUMBF
    fn app11(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        match app.identify() {
            Some(AppType::JpegHdr) => {
                if let Some(all) = &mut self.combined {
                    match index(&app.data, b"~\0", 0) {
                        Some(i) => all.extend_from_slice(&app.data.slice(i + 2..)),
                        None => {
                            et.warn("Invalid format for JPEG-HDR extended segment");
                        }
                    }
                }
                if self.next_is(app, |d| d.starts_with(b"HDR_RI ")) {
                    self.combined.get_or_insert_with(|| app.data.to_vec());
                } else {
                    let data = self.combined.take().map_or_else(|| app.data.clone(), PStr::from);
                    let mut dir = DirInfo { data_pt: Some(data), ..DirInfo::default() };
                    et.process_directory(&mut dir, table("JPEG::HDR"));
                }
                Report::new("JPEG-HDR")
            }
            Some(AppType::Jumbf) => {
                self.jumbf_chunk(et, app);
                Report::new("JUMBF")
            }
            _ => Report::unknown(),
        }
    }

    /// JUMBF extension marker
    fn jumbf_chunk(&mut self, et: &mut ExifTool, app: &App) {
        set_order(Order::Big);
        let mut data = app.data.clone();
        // (sequence should start from 1, but some software incorrectly writes 0)
        let seq = get32u(&data, 4);
        let mut len = get32u(&data, 8);
        let mut kind = data.slice(12..16);
        // a Microsoft bug writes length and type incorrectly as little-endian
        if kind == "bmuj" {
            et.warn("Wrong byte order in C2PA APP11 JUMBF header");
            kind = "jumb".into();
            len = i64::from((len as u32).swap_bytes());
            // fix the header
            let mut fixed = data.into_vec();
            put32(len, &mut fixed, 8);
            put_bytes(&mut fixed, 12, &kind);
            data = fixed.into();
        }
        let mut hdr_len = 8;
        if len == 1 && data.len() >= 24 {
            // (haven't seen this with the Microsoft bug)
            // (ExifTool stops with an error here since it doesn't pass a reference)
            len = get64u(&data, 16);
            hdr_len = 16;
        }
        let list = self.jumbf.entry(kind.clone()).or_insert_with(|| vec![Some(PStr::EMPTY)]);
        let index = seq as usize;
        if len < hdr_len as i64 {
            et.warn("Invalid JUMBF segment");
        } else if list.get(index).is_some_and(|c| c.as_ref().is_some_and(|c| !c.is_empty())) {
            et.warn("Duplicate JUMBF sequence number");
        } else if seq > 10000 {
            et.warn("Invalid JUMBF sequence number");
        } else {
            if seq == 0 {
                et.warn("Incorrect JUMBF sequence numbering (should start from 1, not 0)");
            }
            // add to list of JUMBF chunks
            if list.len() <= index {
                list.resize(index + 1, None);
            }
            list[index] = Some(data.slice(8 + hdr_len..));
            // check to see if we have a complete JUMBF box
            let mut all = data.slice(8..8 + hdr_len).into_vec();
            for chunk in list.iter() {
                match chunk {
                    Some(c) => all.extend_from_slice(c),
                    None => return,
                }
            }
            if all.len() as i64 == len {
                self.jumbf.remove(&kind);
                // (shows correct offsets for single-segment JUMBF)
                let mut dir = DirInfo { data_pos: Some(app.pos + 8), ..app.dir_of(all.into()) };
                dir.dir_name = Some("JUMBF".into());
                et.process_directory(&mut dir, table("Jpeg2000::Main"));
            }
        }
    }

    /// APP12: Ducky, Picture Info; APP13: Photoshop, Adobe_CM; APP14: Adobe;
    /// APP15: GraphicConverter
    fn app12_to_15(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        match app.identify() {
            Some(AppType::Ducky) => {
                app.process(et, table("APP12::Ducky"), 5);
                Report::new("Ducky")
            }
            _ if app.marker == 0xec => {
                let ok = app.process(et, table("APP12::PictureInfo"), 0) != 0;
                Report::new(if ok { "Picture Info" } else { "" })
            }
            Some(kind @ (AppType::Photoshop | AppType::OldPhotoshop)) => {
                self.photoshop(et, app, kind == AppType::OldPhotoshop);
                Report::new("Photoshop")
            }
            Some(AppType::AdobeCm) => {
                set_order(Order::Big);
                app.process(et, table("JPEG::AdobeCM"), 8);
                Report::new("Adobe_CM")
            }
            Some(AppType::Adobe) => {
                // extract as a block if requested, or if copying tags from file
                // (not extracted normally, so check TAGS_FROM_FILE)
                if et.is_requested("adobe")
                    || (et.flag("TAGS_FROM_FILE") && !et.excl_tag_lookup.contains(&b"adobe"[..]))
                {
                    et.found_tag("Adobe", &app.data);
                }
                set_order(Order::Big);
                app.process(et, table("JPEG::Adobe"), 5);
                Report::new("Adobe")
            }
            Some(AppType::GraphicConverter) => {
                et.handle_tag(table("JPEG::GraphConv"), "Q", quality(&app.data));
                Report::new("GraphicConverter")
            }
            _ => Report::unknown(),
        }
    }

    /// Photoshop resources, which may continue in the next segments.
    fn photoshop(&mut self, et: &mut ExifTool, app: &App, is_old: bool) {
        // add this data to the combined data if it exists
        if let Some(all) = &mut self.combined {
            all.extend_from_slice(&app.data.slice(PHOTOSHOP_HEADER.len()..));
        }
        // peek ahead to see if the next segment is photoshop data too
        if self.next_is(app, |d| has_header(d, PHOTOSHOP_HEADER)) {
            // initialize combined data if necessary
            self.combined.get_or_insert_with(|| app.data.to_vec());
            return; // (will handle the Photoshop data the next time around)
        }
        // process APP13 Photoshop record
        let data = self.combined.take().map_or_else(|| app.data.clone(), PStr::from);
        let mut dir = DirInfo { base: None, ..app.dir_of(data) };
        dir_start(&mut dir, if is_old { 27 } else { 14 }, None); // directory starts after identifier
        et.process_directory(&mut dir, table("Photoshop::Main"));
    }

    /// Segments other than APP: comments, and the size of a J2C image
    fn other_segment(&mut self, et: &mut ExifTool, app: &App) -> Outcome {
        match app.marker {
            COM => {
                // some dumb softwares add null terminators
                et.found_tag("Comment", app.data.trim_nulls());
                Report::new("Comment")
            }
            0x64 => {
                // CME (J2C comment and extension)
                if app.len() > 2 {
                    let reg = i64::from(u16::from_be_bytes([app.data[0], app.data[1]])); // get registration value
                    let val = app.data.slice(2..);
                    let val = match reg {
                        1 => Sv::Str(et.decode(&val, "Latin")),
                        // (actually an extension for 65535, but store as binary comment)
                        0 | 65535 => Sv::bin(val),
                        _ => Sv::Str(val),
                    };
                    et.found_tag("Comment", val);
                }
                Report::new("Comment")
            }
            0x51 => {
                // SIZ (J2C)
                if !self.got_size {
                    self.got_size = true;
                    let v = unpack("x2N2", &app.data);
                    et.found_tag("ImageWidth", v.first().cloned().unwrap_or_default());
                    et.found_tag("ImageHeight", v.get(1).cloned().unwrap_or_default());
                }
                Report::unknown()
            }
            _ => Some(Report {
                kind: [&app.name[..], b" segment"].concat().into(),
                desc: Some(format!("[JPEG {}]", app.name)), // (other known JPEG segments)
                ..Report::default()
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_in_any_order() {
        let mut et = ExifTool::new();
        et.init();
        let mut c = Chunks::default();
        assert_eq!(c.add(&mut et, "ICC_Profile", 2, 3, b"b"), None);
        assert_eq!(c.add(&mut et, "ICC_Profile", 3, 3, b"c"), None);
        assert_eq!(c.add(&mut et, "ICC_Profile", 1, 3, b"a").unwrap(), "abc");
        assert_eq!(c.count, None);
        assert!(et.was_warned.is_empty());
        assert_eq!(c.add(&mut et, "ICC_Profile", 1, 3, b"a"), None);
        assert!(et.was_warned.contains_key(&b"Invalid or extraneous ICC_Profile chunk(s)"[..]));
        // some software writes zeros for all chunks
        let mut c = Chunks::default();
        assert_eq!(c.add(&mut et, "ICC_Profile", 0, 0, b"a").unwrap(), "a");
        assert!(et.was_warned.contains_key(&b"ICC_Profile chunk count is zero"[..]));
    }
}
