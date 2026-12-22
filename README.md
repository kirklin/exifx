# exifx

Read, write and edit meta information in image, audio, video and document files.

exifx is [ExifTool](https://exiftool.org/) by Phil Harvey, rewritten in Rust. It has the same tags, the same
options and the same output, and the files that it writes are the same byte by byte. It is a single program
that needs no Perl. It corresponds to ExifTool 13.70.

```sh
exifx photo.jpg                                       # show everything
exifx -json -G1 -n -GPS:all -CreateDate dir           # some tags of all files in a directory, as JSON
exifx -Artist="Ada Example" -Copyright="2026 Ada Example" photo.jpg
exifx "-AllDates+=1:30" dir                           # the clock of the camera was wrong by 1.5 hours
exifx "-FileName<CreateDate" -d %Y%m%d_%H%M%S%%-c.%%e dir
exifx -tagsFromFile a.jpg -all:all b.jpg              # copy the information to another file
exifx -gps:all= -o clean/ dir                         # copies without the position
```

What works with `exiftool` works with `exifx`, too: configuration files with Perl code, expressions in `-if` and
`-p`, argument files, `-stay_open`. Programs that use ExifTool can start `exifx` instead of it.

## Installation

exifx is built with [Rust](https://rustup.rs/) 1.90 or later:

```sh
cargo install --path crates/exifx
```

`docs/exifx.1` is the manual page.

## Documentation

The [manual](docs/exifx.pod) describes all options, with many examples. It is also what
`exifx` shows when it is run without a file name. The directories `arg_files`, `config_files`
and `fmt_files` have files that can be used with the options `-@`, `-config` and `-p`.

The pages of [exiftool.org](https://exiftool.org/) about [tag names](https://exiftool.org/TagNames/),
geotagging, structured information and so on are valid for exifx, too. The few intended differences are
listed [here](docs/TESTING.md#expected-differences).

`build_geolocation` makes a larger or smaller [database of cities](docs/GEOLOCATION.md) for the Geolocation option.

## In your own programs

exifx is also a library for Rust. Its functions have the names of those of the
[Perl library](https://exiftool.org/ExifTool.html), and `cargo doc --open` shows the documentation.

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

There are [example programs](crates/exifx/examples) for groups, copying tags, renaming files, own tags and more.

## How it is tested

Nearly all tests run ExifTool and exifx with the same arguments and compare the results byte by byte:

| | Compared | The same |
|---|---:|---:|
| Output for the test images of ExifTool, with 85 sets of options and many special cases | 18,144 | 18,144 |
| Tags in 7,121 photos of real cameras and phones | 1,688,189 | 1,688,189 |
| Tags in generated files for all tables of tags | 2,192,316 | 2,192,316 |
| Changes to files: each writable tag with many values | 719,598 | 719,596 |
| Changes to files: each type of file with each kind of change | 119,044 | 119,043 |
| Changes to photos of real cameras | 149,493 | 149,493 |

[Testing](docs/TESTING.md) describes these and other tests, such as the ones with damaged files.

## Development

- [How exifx is built](docs/ARCHITECTURE.md)
- [Porting code from ExifTool](docs/PORTING.md)
- [Testing](docs/TESTING.md)

## License

[GPL-3.0-or-later](LICENSE). See [NOTICE](NOTICE) for the parts that come from ExifTool. exifx is an
independent project, and not affiliated with ExifTool or its author.
