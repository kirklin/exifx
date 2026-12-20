// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs `build_geolocation` with the small input files in `tests/geonames`. The expected files were written
//! by the program of ExifTool, with another date.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The directory of the input files.
fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/geonames")
}

/// Run a program in this directory.
fn run(program: &str, args: &[&str]) -> Output {
    Command::new(program).args(args).current_dir(directory()).stdin(Stdio::null()).output().unwrap()
}

/// Printed text, with the same line ends on all systems.
fn text(output: &[u8]) -> String {
    String::from_utf8_lossy(output).replace("\r\n", "\n")
}

/// Replace the date in the second line of the database.
fn without_date(mut data: Vec<u8>) -> Vec<u8> {
    let start = data.iter().position(|b| *b == b'\n').map_or(0, |i| i + 3);
    data[start..start + 10].copy_from_slice(b"YYYY-MM-DD");
    data
}

#[test]
fn same_files_as_exiftool() {
    let out_dir = std::env::temp_dir().join(format!("exifx-geolocation-{}", std::process::id()));
    let out = out_dir.to_str().unwrap().replace('\\', "/");
    let expected = |name: &str| std::fs::read(directory().join("expected").join(name)).unwrap();

    let result = run(env!("CARGO_BIN_EXE_build_geolocation"), &["-v", "-c", "+LK", "-o", &out, "input"]);
    assert_eq!(result.status.code(), Some(0));
    assert_eq!(text(&result.stderr), "");
    assert_eq!(text(&result.stdout), text(&expected("output.txt")).replace("expected/", &format!("{out}/")));

    assert_eq!(without_date(std::fs::read(out_dir.join("Geolocation.dat")).unwrap()), expected("Geolocation.dat"));
    assert_eq!(std::fs::read(out_dir.join("AltNames.dat")).unwrap(), expected("AltNames.dat"));
    let languages = |dir: &Path| {
        let files = std::fs::read_dir(dir.join("GeoLang")).unwrap();
        let mut names: Vec<_> = files.map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    };
    let names = languages(&out_dir);
    assert_eq!(names, languages(&directory().join("expected")));
    for name in names {
        let name = format!("GeoLang/{name}");
        assert_eq!(text(&std::fs::read(out_dir.join(&name)).unwrap()), text(&expected(&name)), "{name}");
    }

    // the database can be used
    let geo_dir = format!("geodir={out}");
    let args = ["-config", "", "-api", &geo_dir, "-listgeo", "-sort", "-lang", "fr"];
    let list = run(env!("CARGO_BIN_EXE_exifx"), &args);
    assert_eq!(text(&list.stdout), text(&expected("list-fr.txt")));
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn errors() {
    let run = |args: &[&str]| {
        let out = run(env!("CARGO_BIN_EXE_build_geolocation"), args);
        (out.status.code().unwrap_or(-1), text(&out.stderr))
    };
    assert_eq!(run(&["-x"]), (255, "Unknown option '-x'\n".into()));
    assert_eq!(run(&["-p", "abc"]), (255, "Expecting number for -p option\n".into()));
    assert_eq!(run(&["nosuch"]), (2, "Error opening database nosuch\n".into()));
    assert_eq!(run(&["-p", "CA.Nowhere=5", "input"]), (255, "No matching region for CA.NOWHERE\n".into()));
}
