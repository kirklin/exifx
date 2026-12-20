// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests with photos of real cameras: the changes that people make most often and those that are
//! the most difficult for maker notes, and output in formats that show everything.

use crate::util;
use std::fmt::Write;

/// Name and arguments of each test. FILE is the photo, OTHER is another one in the same directory,
/// and TO is the file to be written.
const TESTS: &str = "\
maker notes moved: -o TO '-Artist=A name that is longer than before' -XPTitle=x -GPSLatitude=12.3 -GPSLatitudeRef=N FILE
maker notes moved with fixes: -F -m -o TO '-Software=A name that is longer than before' FILE
maker notes set to their values: -o TO -tagsFromFile @ -MakerNotes:all FILE
maker notes set to those of another: -n -o TO -tagsFromFile OTHER -MakerNotes:all FILE
maker notes deleted: -o TO -MakerNotes:all= FILE
new XMP and IPTC: -o TO -Title=x -Description=y -Keywords=a -Keywords=b -XMP:Rating=5 FILE
dates shifted: -o TO '-AllDates+=1:2:3 4:5:6' FILE
everything deleted: -o TO -all= FILE
groups deleted: -o TO -IFD1:all= -XMP:all= -JFIF:all= -GPS:all= FILE
images deleted: -o TO -ThumbnailImage= -PreviewImage= -MPF:all= -Trailer:all= FILE
images replaced: -o TO '-ThumbnailImage<=images/Writer.jpg' '-PreviewImage<=images/Canon.jpg' FILE
rebuilt: -o TO -all= -tagsFromFile @ -all:all -unsafe -ICC_Profile FILE
copied from another: -o TO -tagsFromFile OTHER -all:all FILE
copied to JPEG: -o out/x.jpg -tagsFromFile FILE -all:all images/Writer.jpg
copied to TIFF: -o out/x.tif -tagsFromFile FILE -MakerNotes -EXIF:all src/min.tif
copied to XMP: -tagsFromFile FILE '-XMP:all<all' out/x.xmp
copied to MIE: -tagsFromFile FILE -all:all out/x.mie
printed as XML: -X -a FILE
printed as JSON: -j -G4:1 -a -struct -all -ImageDataHash FILE
printed as HTML dump: -htmlDump -u FILE
checked: -validate -warning -error -a -G1 -s FILE";

/// Make the tests, in the format of the files from tools/testing/write.pl. The names of the photos
/// are relative to the directory `photos`.
///
/// The order of tags depends on the modules that have been loaded for other files, so there is a
/// new process for each photo.
pub fn make(names: &[String]) -> String {
    let directory = |n: &str| n.rsplit_once('/').map_or("", |(d, _)| d).to_string();
    let words = |l: &'static str| l.split_once(": ").map(|(test, args)| (test, util::shell_words(args)));
    let tests: Vec<(&str, Vec<String>)> = TESTS.lines().filter_map(words).collect();
    let mut out = String::new();
    let mut first = 0;
    for (i, name) in names.iter().enumerate() {
        let dir = directory(name);
        if directory(&names[first]) != dir {
            first = i;
        }
        // the next file in this directory, or the first one
        let other = names.get(i + 1).filter(|n| directory(n) == dir).unwrap_or(&names[first]);
        let ext = name.rsplit_once('.').map_or("", |(_, e)| e).to_lowercase();
        out.push_str("S\n");
        for (test, args) in &tests {
            let _ = write!(out, "F\t{test}\t{dir}\nV\t{name}, {test}\t-");
            for a in args {
                let a = match a.as_str() {
                    "FILE" => format!("photos/{name}"),
                    "OTHER" => format!("photos/{other}"),
                    "TO" => format!("out/x.{ext}"),
                    _ => a.clone(),
                };
                let _ = write!(out, "\t{}", a.replace('\\', "\\\\"));
            }
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_make() {
        let names = ["A/1.JPG", "A/2.JPG", "B/3.JPG"].map(String::from);
        let text = super::make(&names);
        assert!(text.starts_with("S\nF\tmaker notes moved\tA\nV\tA/1.JPG, maker notes moved\t-\t-o\tout/x.jpg\t-Artist=A name"));
        let others: Vec<&str> = text.lines().filter(|l| l.contains("those of another")).collect();
        let start = |n| format!("V\t{n}, maker notes set to those of another\t-\t-n\t-o\tout/x.jpg\t-tagsFromFile\tphotos/");
        assert_eq!(others[1], start("A/1.JPG") + "A/2.JPG\t-MakerNotes:all\tphotos/A/1.JPG");
        assert_eq!(others[3], start("A/2.JPG") + "A/1.JPG\t-MakerNotes:all\tphotos/A/2.JPG");
        assert_eq!(others[5], start("B/3.JPG") + "B/3.JPG\t-MakerNotes:all\tphotos/B/3.JPG");
    }
}
