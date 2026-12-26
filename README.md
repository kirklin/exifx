# exifx

Read, write and edit meta information in image, audio, video and document files.

exifx is [ExifTool](https://exiftool.org/) by Phil Harvey, written again in Rust. It has the same tags, the same
options and the same output, except that the group of its own tags, such as warnings, is called `ExifX`. The files that it
writes are the same byte by byte. It is a single program, and all of it is Rust, including the formulas that convert
values. It corresponds to ExifTool 13.71.

```sh
exifx photo.jpg                                       # show everything
exifx -json -G1 -n -GPS:all -CreateDate dir           # some tags of all files in a directory, as JSON
exifx -Artist="Ada Example" -Copyright="2026 Ada Example" photo.jpg
exifx "-AllDates+=1:30" dir                           # the clock of the camera was wrong by 1.5 hours
exifx "-FileName<CreateDate" -d %Y%m%d_%H%M%S%%-c.%%e dir
exifx -tagsFromFile a.jpg -all:all b.jpg              # copy the information to another file
exifx -gps:all= -o clean/ dir                         # copies without the position
```

What works with `exiftool` works with `exifx`, too: conditions with `-if`, formats with `-p`, argument files,
`-stay_open`. Programs that use ExifTool can start `exifx` instead of it, with `EXIFX_LIKE_EXIFTOOL=1` in the environment
if they need the group name `ExifTool`. The exception is what needs Perl: configuration files, and expressions that are
complete programs. These and a few small differences are [listed here](https://github.com/kirklin/exifx/blob/main/docs/DIFFERENCES.md).

## Installation

Programs for Linux, macOS and Windows are on the [releases page](https://github.com/kirklin/exifx/releases). Unpack
the archive and move `exifx` to a directory of your `PATH`. On macOS, a program that was downloaded with a browser has
to be allowed once with `xattr -d com.apple.quarantine exifx`.

With [Rust](https://rustup.rs/) 1.90 or later, exifx can also be built from the source:

```sh
cargo install exifx
```

`exifx.1` is the manual page.

## Documentation

The [manual](https://github.com/kirklin/exifx/blob/main/crates/exifx/data/manual.txt) describes all options, with many examples. It is also what `exifx` shows
when it is run without a file name. The directories `arg_files` and `fmt_files` have files that can be used with
the options `-@` and `-p`.

The pages of [exiftool.org](https://exiftool.org/) about [tag names](https://exiftool.org/TagNames/),
geotagging, structured information and so on are valid for exifx, too.

`build_geolocation` makes a larger or smaller [database of cities](https://github.com/kirklin/exifx/blob/main/docs/GEOLOCATION.md) for the Geolocation option.

## WebAssembly

exifx also runs as WebAssembly, for example in the browser. The archive `wasm32-wasip1` on the
[releases page](https://github.com/kirklin/exifx/releases) has the program `exifx.wasm`, and a script that runs it with
Node.js:

```sh
node exifx.mjs photo.jpg
```

Other programs that run it have to give it the functions of WASI preview 1, for files, arguments and so on. This builds
it from the source:

```sh
rustup target add wasm32-wasip1
cargo build --profile wasm --target wasm32-wasip1 --package exifx --bin exifx
```

The program is `target/wasm32-wasip1/wasm/exifx.wasm`, 17 MB large and 5 to 7 MB if it is compressed. It has all
functions except those that need other programs, and has been compared with the usual one: more than 50,000 commands
that read or write files, 35,000 of them with damaged ones, have the same results.

## In your own programs

exifx is also a library for Rust. Its functions have the names of those of the
[Perl library](https://exiftool.org/ExifTool.html). `cargo add exifx` adds it to a program, and
[docs.rs](https://docs.rs/exifx) has the documentation.

```rust
use exifx::ExifTool;

let mut et = ExifTool::new();
et.set_option("DateFormat", "%Y-%m-%d");
let info = et.image_info("photo.jpg", &["CreateDate", "GPS:all"]);
for (tag, val) in &info {
    println!("{tag}: {val}");
}
```

New values are set first, and then written to as many files as necessary:

```rust,no_run
use exifx::{Dest, ExifTool, SetOpts};

let mut et = ExifTool::new();
et.set_new_value("Artist", "Ada Lovelace", &SetOpts::default());
et.write_info(Some("photo.jpg".into()), Dest::Overwrite, None);
```

There are [example programs](https://github.com/kirklin/exifx/tree/main/crates/exifx/examples) for groups, copying tags, renaming files and more.

## How it is tested

ExifTool and exifx were run with the same arguments, and the results compared byte by byte, with the group `ExifX`
called `ExifTool` as there:

| | Compared | The same |
|---|---:|---:|
| Output for the test images of ExifTool with 97 sets of options | 17,089 | 17,089 |
| Tags in 7,121 photos of real cameras | 1,688,202 | 1,688,202 |
| Changes of tags in these photos | 149,495 | 149,495 |
| New values for each writable tag | 724,478 | 724,478 |
| Changes in each type of file | 120,036 | 120,036 |
| Options for writing, and tags from files | 5,621 | 5,621 |
| Formulas of all tags, with valid and invalid values | 1,357,392 | 1,355,267 |
| Tags in 28,527 damaged files | 28,527 | 28,497 |

The names of variables in messages are ignored for the formulas. What is still different are formulas with values that
don't occur in files, and damaged files that stop ExifTool or have random results. [Differences](https://github.com/kirklin/exifx/blob/main/docs/DIFFERENCES.md) lists them.

A part of these results is stored in this repository, so `cargo test` compares them again after each change, without
ExifTool. [Testing](https://github.com/kirklin/exifx/blob/main/docs/TESTING.md) describes how this works.

## Development

- [How exifx is built](https://github.com/kirklin/exifx/blob/main/docs/ARCHITECTURE.md)
- [Adding tags, and moving to a new version of ExifTool](https://github.com/kirklin/exifx/blob/main/docs/PORTING.md)
- [Testing](https://github.com/kirklin/exifx/blob/main/docs/TESTING.md)
- [Differences to ExifTool](https://github.com/kirklin/exifx/blob/main/docs/DIFFERENCES.md)

## License

[GPL-3.0-or-later](https://github.com/kirklin/exifx/blob/main/LICENSE). See [NOTICE](https://github.com/kirklin/exifx/blob/main/NOTICE) for the parts that come from ExifTool. exifx is an
independent project, and not affiliated with ExifTool or its author.
