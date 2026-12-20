// SPDX-License-Identifier: GPL-3.0-or-later
//! Damaged copies of the test images and of the generated files.

use crate::files::{self, Files};
use crate::{synth, util};
use std::path::{Path, PathBuf};

const USAGE: &str = "\
Usage: cargo xtask damage [OPTIONS] [TEXT]

Makes damaged copies of the test images of ExifTool and of the files from
`cargo xtask synth`, and compares all tags and warnings. exifx must not crash, take more
than 30 seconds or use more than 512 MB for any of them.

  -f, --file TEXT      only files whose name contains this (may be repeated)
      --images         only copies of the test images
      --synth          only copies of the generated files
      --verbose        also compare the verbose output
      --write          change tags of these files, and compare the results";

/// Number of copies of each test image and of each generated file.
const COPIES: [(usize, &str); 2] = [(24, "images"), (3, "synth")];
/// Changed when other copies are made, so that the files are made again.
const VERSION: &str = "1";
const SETS: [&str; 2] = ["default:", "unknown:Unknown=1,ExtractEmbedded=3,Struct=1"];
/// Changes of the files
const CHANGES: [&str; 3] = [
    "write:Artist=An artist,XMP:Subject=a word,IPTC:City=A town,Comment=Some text,PDF:Title=A title",
    "write-one:XMP:Title=A title",
    "write-delete:all=",
];

pub fn main(args: &[String]) -> bool {
    let mut o = files::Opts::new();
    let (mut names, mut kinds) = (Vec::new(), Vec::new());
    let (mut verbose, mut write, mut ok) = (false, false, true);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-f" | "--file" => names.extend(it.next().cloned()),
            "--images" => kinds.push("images/"),
            "--synth" => kinds.push("synth/"),
            "--verbose" => verbose = true,
            "--write" => write = true,
            _ => ok &= o.parse(a, &mut it),
        }
    }
    if !ok {
        eprintln!("{USAGE}\n{}", files::OPTIONS);
        return false;
    }
    let Some(root) = generate(&o) else { return false };
    let mut found: Vec<String> = util::files_below(&root)
        .iter()
        .filter(|f| synth::is_test_file(&root, f))
        .filter_map(|f| Some(f.strip_prefix(&root).ok()?.to_string_lossy().into_owned()))
        .collect();
    found.retain(|n| kinds.is_empty() || kinds.iter().any(|k| n.starts_with(k)));
    found.retain(|n| names.is_empty() || names.iter().any(|t| n.contains(t.as_str())));
    let mut sets: Vec<String> = SETS.map(String::from).to_vec();
    if write {
        sets = CHANGES.map(String::from).to_vec();
    }
    if verbose {
        sets.push(synth::VERBOSE.into());
    }
    files::compare(&o, &Files { root, names: found, sets })
}

/// Make the files, unless they already exist.
fn generate(o: &files::Opts) -> Option<PathBuf> {
    let images = util::exiftool_dir().join("t/images");
    let generated = synth::generate(o)?;
    // (the name of the directory is made from the content)
    let depends = generated.file_name().unwrap_or_default().to_string_lossy().into_owned();
    util::generated_from("damaged", format!("{VERSION} {COPIES:?} {depends}").as_bytes(), o.refresh, |dir| {
        println!("Damaging files (only once)");
        COPIES.iter().zip([&images, &generated]).all(|((copies, kind), root)| {
            util::files_below(root).iter().filter(|f| synth::is_test_file(root, f)).all(|f| {
                let Ok(name) = f.strip_prefix(root) else { return true };
                let to = dir.join(kind).join(name);
                damage(f, &to, *copies).map_err(|e| eprintln!("{}: {e}", to.display())).is_ok()
            })
        })
    })
}

/// Write damaged copies of a file: "Canon.jpg" becomes a directory with "00-cut.jpg"...
fn damage(file: &Path, to: &Path, copies: usize) -> std::io::Result<()> {
    let data = std::fs::read(file)?;
    std::fs::create_dir_all(to)?;
    let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let ext = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut random = Random(util::hash(name.as_bytes()));
    for i in 0..copies {
        // (other kinds for the files that have fewer copies)
        let (kind, copy) = change(&data, i + random.below(if copies < KINDS { KINDS } else { 1 }), &mut random);
        std::fs::write(to.join(format!("{i:02}-{kind}{ext}")), copy)?;
    }
    Ok(())
}

const KINDS: usize = 8;

/// Damage data in one of several ways. Returns a name for the change and the new data.
fn change(data: &[u8], kind: usize, random: &mut Random) -> (&'static str, Vec<u8>) {
    let len = data.len();
    let mut d = data.to_vec();
    if len < 8 {
        return ("cut", d.split_off(len / 2));
    }
    let at = random.below(len);
    let max = random.below(len.min(4096));
    let size = 1 + random.below(max + 1);
    let end = (at + size).min(len);
    let name = match kind % KINDS {
        0 => {
            d.truncate(at);
            "cut"
        }
        1 => {
            // (nearly complete files are different)
            d.truncate(len - 1 - random.below(16.min(len - 1)));
            "end"
        }
        2 => {
            // a few single bytes
            for _ in 0..1 + random.below(4) {
                let i = random.below(len);
                let special = [0, 1, 0x20, 0x7f, 0x80, 0xff, d[i] ^ 1, d[i].wrapping_add(1), d[i].wrapping_sub(1)];
                d[i] = if random.below(3) == 0 { random.below(256) as u8 } else { special[random.below(special.len())] };
            }
            "byte"
        }
        3 | 4 => {
            // offsets, sizes and numbers in both byte orders
            for _ in 0..1 + random.below(3) {
                let width = [2, 4, 4, 8][random.below(4)];
                // (values are aligned in most formats)
                let i = random.below(len - width + 1) & !(random.below(2) * (width.min(4) - 1));
                let special = [0, 1, u64::MAX, u64::MAX >> 1, 1 << 63, 0x7fff_ffff, 0x8000_0000, 0xffff_fff0, 0x1_0000];
                let near = [len as u64, len as u64 - 1, i as u64, random.below(len) as u64, random.below(64) as u64];
                let v = if random.below(2) == 0 { special[random.below(9)] } else { near[random.below(5)] };
                let bytes = if random.below(2) == 0 { v.to_be_bytes()[8 - width..].to_vec() } else { v.to_le_bytes()[..width].to_vec() };
                d[i..i + width].copy_from_slice(&bytes);
            }
            "number"
        }
        5 => {
            d.drain(at..end);
            "removed"
        }
        6 => {
            let block = d[at..end].to_vec();
            let i = if random.below(2) == 0 { end } else { random.below(len) };
            d.splice(i..i, block);
            "repeated"
        }
        _ => {
            let fill = [0, 0xff, b' ', random.below(256) as u8][random.below(4)];
            d[at..end].fill(fill);
            "filled"
        }
    };
    (name, d)
}

/// Pseudo-random numbers that are always the same for a file (xorshift).
struct Random(u64);

impl Random {
    /// A number below `n`, or 0 if `n` is 0.
    fn below(&mut self, n: usize) -> usize {
        self.0 |= 1;
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % n.max(1)
    }
}
