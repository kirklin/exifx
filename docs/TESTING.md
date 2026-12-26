# Testing

`cargo test` runs all tests. They need neither ExifTool nor Perl: the results of ExifTool 13.71 are stored in this
repository, and those of exifx must be the same, byte by byte. The tests set `EXIFX_LIKE_EXIFTOOL=1`, so that the
[group `ExifX`](DIFFERENCES.md#the-group-exifx) has the name and the tags that it has in ExifTool.

| Test | What is compared |
|---|---|
| `commands` | the output for all test images with 97 sets of options (17,089 results), and 16,300 commands (1,062 tests) that read, write, copy, rename and so on, with all files that they write |
| `formulas` | the formulas of all tags in all tables, for reading and writing (116,459 values) |
| `images` | all tags of the test images, with their groups and values |
| `new_values` | setting and copying new values, with the verbose output |
| `expressions` | expressions of `-if`, `-p` and copied tags, as in ExifTool |
| `geo` | track logs, geotagging, the database of cities, and plots |
| `build_geolocation` | the program that makes databases of cities |
| `regex` | regular expressions |
| `extreme` | files that are nested thousands of times, refer to themselves, or claim to have billions of values: they must not crash, take long or need much memory |
| `cli` | signals, broken pipes, and `-stay_open` |
| `library` | the functions of the library, and streams |

The tests in the source (`cargo test --lib`) are for single functions, and the examples in the documentation are tests,
too (`cargo test --doc`). A release build is much faster:

```sh
cargo test --release
cargo test --release --test commands                      # one of them, about a minute
EXIFX_TEST=write_png cargo test --release --test commands # only the tests whose name contains this
EXIFX_TEST=Canon::ShotInfo cargo test --test formulas
```

`commands` only runs on macOS, where the results were recorded: they contain dates and attributes of files that other
systems don't have. All other tests run on Linux and Windows, too. `formulas` leaves out a few results there: names of
users and groups, and on Windows, which doesn't know the time zone of the recorded results, those that depend on it.

## If a result is different

The tests print the first differences. For more, give them a directory:

```sh
EXIFX_TEST_SAVE=/tmp/results EXIFX_TEST=write_png cargo test --release --test commands
```

The recorded results are mostly checksums. To see what has changed, compare the saved files with those of an
older version of exifx, or run ExifTool with the same arguments.

## Files

| Path | Contents |
|---|---|
| `tests/images` | the test images of ExifTool |
| `tests/images.txt` | their tags; the format is described in `crates/exifx/tests/images.rs` |
| `tests/options.txt` | checksums of the output for each image and set of options |
| `tests/commands.txt`, `commands.z` | commands with checksums of what they print and write, and the files that they need; see `crates/exifx/tests/commands.rs` |
| `tests/formulas.z` | values for all formulas; see `crates/exifx/tests/formulas.rs` |
| `tests/geonames` | a small copy of the files from geonames.org |
| `crates/exifx/tests/data` | commands and results for the other tests, as text |

The two files with the ending `.z` are compressed with zlib.

To add a test for a function, write it in Rust. To add one for a command, add its line to `commands.txt`, run the test,
and compare the result with that of ExifTool before you store its checksum.

## What else was compared

The stored results are a selection. While exifx was written, it was compared directly with ExifTool, for hours at a
time. The numbers in the [README](../README.md#how-it-is-tested) are from these comparisons:

- **Photos of real cameras.** The [sample images](https://exiftool.org/sample_images.html) of ExifTool are 7,121 photos
  from more than a hundred makers. Each was read, and changed in 21 ways. They aren't part of this repository.
- **All formulas.** 1.3 million values for all tags.
- **Changes to files.** Each writable tag with many values, each type of file with each kind of change, and options for
  writing.
- **Generated files.** Files with all tags of all tables, random audio and video files, and 28,000 damaged files.

What is different, and why, is listed in [Differences to ExifTool](DIFFERENCES.md).
