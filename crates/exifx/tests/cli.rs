// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the program, for what can't be tested by comparing its output with that of ExifTool:
//! signals, broken pipes and sessions where the next command depends on the previous answer.
//! (All other tests of the command line are in `commands.rs`.)

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
#[cfg(unix)]
use std::process::Child;
use std::process::{Command, Output, Stdio};

/// The program with these arguments, without a configuration file of the user.
fn exifx(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_exifx"));
    cmd.args(["-config", ""]).args(args);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd
}

fn run(args: &[&str]) -> Output {
    exifx(args).output().unwrap()
}

/// A new directory that is deleted at the end of the test.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("exifx-cli-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn file(&self, name: &str, text: &str) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path.to_str().unwrap().into()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Text that the program has written. The lines end with "\r\n" on Windows.
fn text(data: &[u8]) -> String {
    let text = String::from_utf8(data.to_vec()).unwrap();
    if !cfg!(windows) {
        return text;
    }
    assert!(!text.replace("\r\n", "").contains('\n'), "{text:?}");
    text.replace("\r\n", "\n")
}

/// Read the output up to the line `end`.
fn read_until(out: &mut impl BufRead, end: &str) -> String {
    let mut data = Vec::new();
    while !text(&data).ends_with(end) && out.read_until(b'\n', &mut data).unwrap() > 0 {}
    text(&data)
}

#[test]
fn version_and_status() {
    let out = run(&["-ver"]);
    assert_eq!(text(&out.stdout), "13.71\n");
    assert_eq!(out.status.code(), Some(0));
    let out = run(&["/no/such/file.jpg"]);
    assert_eq!(out.stdout, b"");
    assert_eq!(text(&out.stderr), "Error: File not found - /no/such/file.jpg\n");
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn own_version_and_group() {
    let version = env!("CARGO_PKG_VERSION");
    let image = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/images/Canon.jpg");
    let out = |args: &[&str]| text(&run(&[args, &[image]].concat()).stdout);
    let expected = format!("[ExifX] ExifToolVersion: 13.71\n[ExifX] ExifXVersion: {version}\n");
    assert!(out(&["-G", "-S"]).starts_with(&(expected.clone() + "[File] FileName: Canon.jpg\n")));
    // the name of the group in ExifTool can be used, too
    for group in ["-ExifX:all", "-exifx:all", "-ExifTool:all", "-exiftool:all", "-1ExifTool:all", "-2ExifTool:all"] {
        assert_eq!(out(&["-G", "-S", group]), expected, "{group}");
    }
    assert!(out(&["-G", "-S", "--ExifTool:all"]).starts_with("[File] FileName: Canon.jpg\n"));
    let format = "$ExifTool:ExifToolVersion ${ExifX:ExifXVersion} ${exifx:exifxversion}";
    assert_eq!(out(&["-p", format]), format!("13.71 {version} {version}\n"));
    assert_eq!(out(&["-s3", "-if", "$ExifTool:ExifXVersion", "-FileName"]), "Canon.jpg\n");
    assert_eq!(out(&["-lang", "zh-cn", "-ExifXVersion"]), format!("ExifX 版本                      : {version}\n"));
    for group in ["ExifX", "exifx", "ExifTool", "0ExifTool", "1exiftool"] {
        let option = format!("IgnoreGroups={group}");
        assert!(out(&["-G", "-S", "-api", &option]).starts_with("[File] FileName: Canon.jpg\n"), "{group}");
        // copy the value to another tag
        let rule = format!("-XMP-dc:Source<{group}:ExifXVersion");
        let copy = exifx(&["-tagsFromFile", image, &rule, "-o", "-", image]).output().unwrap();
        let mut read = exifx(&["-s3", "-XMP-dc:Source", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        read.stdin.take().unwrap().write_all(&copy.stdout).unwrap();
        assert_eq!(text(&read.wait_with_output().unwrap().stdout), format!("{version}\n"), "{group}");
    }
    let groups = text(&run(&["-listg1"]).stdout);
    let has = |name: &str| groups.split_whitespace().any(|g| g == name);
    assert!(has("ExifX") && !has("ExifTool"), "{groups}");
    // without the differences
    let out = exifx(&["-G", "-S", "-ExifTool:all", image]).env("EXIFX_LIKE_EXIFTOOL", "1").output().unwrap();
    assert_eq!(text(&out.stdout), "[ExifTool] ExifToolVersion: 13.71\n");
}

#[test]
fn chinese_names() {
    let image = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/images/Canon.jpg");
    let names = |cmd: &mut Command| {
        let out = text(&cmd.output().unwrap().stdout);
        out.lines().map(|l| l.split(" : ").next().unwrap().trim_end().to_owned()).collect::<Vec<_>>()
    };
    let args = ["-lang", "zh-cn", "-Make", "-DateTimeOriginal", "-XResolution", "-WB_RGGBLevelsAuto", "-MeteringMode", image];
    let expected = ["厂商", "拍摄时间", "水平分辨率", "白平衡 RGGB 系数（自动）", "测光模式"];
    assert_eq!(names(&mut exifx(&args)), expected);
    // the names of values are still translated
    assert_eq!(text(&run(&["-lang", "zh-cn", "-s3", "-EXIF:Flash", image]).stdout), "无闪光功能\n");
    // only the names of ExifTool
    let expected = ["厂商", "原始数据产生的日期和时间", "X Resolution", "WB RGGB Levels Auto", "测量方式"];
    assert_eq!(names(exifx(&args).env("EXIFX_LIKE_EXIFTOOL", "1")), expected);
}

#[test]
fn session_through_a_pipe() {
    let dir = Dir::new("session");
    let file = dir.file("a.txt", "one line\n");
    let mut child = exifx(&["-stay_open", "True", "-@", "-"]).stdin(Stdio::piped()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    // the answer must arrive before the next command is sent
    for number in ["", "17"] {
        write!(input, "-s3\n-FileType\n-LineCount\n{file}\n-execute{number}\n").unwrap();
        let ready = format!("{{ready{number}}}\n");
        assert_eq!(read_until(&mut output, &ready), format!("TXT\n1\n{ready}"));
    }
    write!(input, "-stay_open\nFalse\n").unwrap();
    let mut rest = String::new();
    output.read_to_string(&mut rest).unwrap();
    assert_eq!(rest, "");
    assert_eq!(child.wait().unwrap().code(), Some(0));
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use std::time::{Duration, Instant};

    fn send(child: &Child, signal: libc::c_int) {
        // SAFETY: this is a process that was started here and hasn't been waited for
        assert_eq!(unsafe { libc::kill(child.id() as libc::pid_t, signal) }, 0);
    }

    /// Wait for the end of a process. (It is stopped if this takes too long.)
    fn finish(mut child: Child) -> Output {
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
                panic!("the program goes on");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        child.wait_with_output().unwrap()
    }

    #[test]
    fn broken_pipe_ends_the_program_silently() {
        let mut child = exifx(&["-listx"]).spawn().unwrap();
        let mut out = child.stdout.take().unwrap();
        out.read_exact(&mut [0; 10]).unwrap();
        drop(out);
        let out = finish(child);
        assert_eq!(out.status.signal(), Some(libc::SIGPIPE));
        assert_eq!(out.stderr, b"");
    }

    /// The signal that a stopped process gets when it goes on ends a session through a pipe, as in
    /// the script, where the interrupted `sysread` looks like the end of the pipe.
    #[test]
    fn signal_ends_a_session_through_a_pipe() {
        let mut child = exifx(&["-stay_open", "True", "-@", "-"]).stdin(Stdio::piped()).spawn().unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        write!(input, "-ver\n-execute\n").unwrap();
        assert_eq!(read_until(&mut output, "{ready}\n"), "13.71\n{ready}\n");
        // (the program may not be waiting yet, so the signal is sent until it has ended)
        for _ in 0..500 {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            send(&child, libc::SIGCONT);
            std::thread::sleep(Duration::from_millis(10));
        }
        let out = finish(child);
        assert_eq!((out.status.code(), &out.stderr[..]), (Some(0), &b""[..]));
    }

    #[test]
    fn signals_while_waiting_for_arguments() {
        let dir = Dir::new("signals");
        let args = dir.file("args", "-ver\n-execute\n");
        let mut child = exifx(&["-stay_open", "1", "-@", &args]).spawn().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        assert_eq!(read_until(&mut output, "{ready}\n"), "13.71\n{ready}\n");
        // this signal only ends the pause between two attempts to read more arguments
        for _ in 0..3 {
            send(&child, libc::SIGCONT);
        }
        let mut file = std::fs::OpenOptions::new().append(true).open(&args).unwrap();
        write!(file, "-ver\n-execute2\n").unwrap();
        send(&child, libc::SIGCONT);
        assert_eq!(read_until(&mut output, "{ready2}\n"), "13.71\n{ready2}\n");
        send(&child, libc::SIGINT);
        let out = finish(child);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(out.stderr, b"");
    }
}
