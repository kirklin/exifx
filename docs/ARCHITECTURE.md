# How exifx is built

exifx does everything that ExifTool does, in the same order and with the same results. All of it is Rust:

- **Tag tables** say what the values in each format mean: about 1,600 tables with 33,000 tags, their names, and the
  formulas that convert the values.
- **Functions** find these values in files and write them.
- **The program** has the options of the command line and prints the results.

## Layout

| Path | Contents |
|---|---|
| `crates/exifx/src/tables` | the tag tables, one module for each format or maker of cameras |
| `crates/exifx/src/engine` | the core: reading files, finding tags in tables, converting and storing values, options, expressions |
| `crates/exifx/src/formats` | reading of each format, and larger formulas that belong to it |
| `crates/exifx/src/write` | setting new values, and writing files |
| `crates/exifx/src/cli` | the command line |
| `crates/exifx/src/value` | values, and how they are converted between text and numbers |
| `crates/exifx/src/regex` | regular expressions |
| `crates/exifx/src/unicode` | properties and names of characters |
| `crates/exifx/src/codec` | compressed data: zlib, bzip2, LZMA, Brotli |
| `crates/exifx/src/lang` | names and values in other languages |
| `crates/exifx/src/sys` | what is different between operating systems. `wasi.rs` is for WebAssembly |
| `crates/exifx/src/build_geolocation` | the program that makes [databases of cities](GEOLOCATION.md) |
| `tests` | test images, and the recorded results of ExifTool |

## Tables

A table is a constant, and a tag is one line of it:

```rust
pub static CAMERA_SETTINGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    first_entry: Some(1),
    tags: &[
        tag(1, "MacroMode", &[PrintMap(&[(1, "Macro"), (2, "Normal")])]),
        tag(2, "SelfTimer", &[
            PrintConv(|v, _| if v.truthy() { cat![v / 10, " s"] } else { "Off".into() }),
        ]),
    ],
    ..TableDef::binary("Canon::CameraSettings")
};
```

There are up to three steps from the bytes in a file to what is printed, as in ExifTool. Each can be a formula or a
list of names:

| Step | Result | Example |
|---|---|---|
| `RawConv` | the raw value, or nothing if the tag should be ignored | `[1, 60]` |
| `ValueConv` | the value for calculations (`-n`) | `0.0166666666666667` |
| `PrintConv` | the value that is easy to read | `1/60` |

`ValueConvInv` and `PrintConvInv` do the opposite when a value is written. A formula is a function or a closure. It
gets the value and a `Cx`: the file that is being read, the values of other tags, and what else ExifTool lets formulas
use. All parts of a definition are described in `tables/def.rs`.

`Table` is a handle to a tag table, and `TagRef` a reference to the definition of a tag. They are made from the
constants when they are first used, and they can be changed, because ExifTool does so while it runs: unknown tags are
added to tables, and tags for other languages are created. There is one set of them for each thread, so what was read
before can influence what is read later.

ExifTool loads its modules when they are needed, which has effects as well: the Composite tags of a module are added.
That is why `require("Canon")` exists (`engine/modules.rs`).

## Values

ExifTool depends on how Perl converts between text and numbers (`"1.50" + 0`, `"3 apples" * 2`, `0.1 + 0.2` printed
with 15 digits). So the values of tags are of type `Value`, whose operators and methods do this in the same way.
Strings are `Str`: bytes, immutable, reference counted, and cheap to slice. Offsets and sizes are `i64`, because
ExifTool computes with offsets from damaged files that may be negative.

Nearly all strings are bytes, and text is UTF-8. Only expressions of the user and a few formats have strings of
characters, which have a flag. `length`, `substr`, regular expressions and so on count characters then. Whatever joins
strings or takes a part of one must keep the flag: use `cat!`, `slice` and `chars()`.

## Expressions

The conditions of `-if`, and what can change a value (`${model;tr/ /_/}`, the options `Filter`, `FilterW` and
`GeoHPosErr`), are given by the user. ExifTool runs them as Perl code. Here, `engine/expression` has a parser and an
evaluator for a small language with the same syntax. The manual describes it. It isn't used for anything else: no
formula of a tag table is an expression.

## Processing a file

`ExifTool::extract_info` identifies the file type and calls the function for it, which finds directories and calls
`process_directory`. This calls the function that processes the table (`process`). Tags are stored with `found_tag` or
`handle_tag`. Raw values are converted when they are requested, by `get_value`.

When files are written, `write_info` copies the file and replaces what has changed. Directories are rebuilt by the
function in the `write` field of their table.
