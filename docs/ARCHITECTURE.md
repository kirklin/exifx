# How exifx is built

exifx does everything ExifTool does, the same way ExifTool does it. The two halves of
ExifTool are handled differently:

- **Tag tables** (about 1,570 tables with 33,000 tags) are data. They are extracted from
  ExifTool by `tools/extract.pl` into `crates/exifx/data`, and compiled into the program.
- **Subroutines** (about 1,300) are ported by hand to Rust, one Rust module for each Perl
  module.

The tables contain Perl expressions to convert values (`$val / 100`,
`$self->ConvertDateTime($val)`). These stay as they are in the data, and are run by an
interpreter for the necessary subset of Perl. The same interpreter runs the expressions
a user can give on the command line (`-if`, `-p`, `-api Filter`) and in configuration files.

## Layout

| Path | Contents |
|---|---|
| `crates/exifx/data` | tag tables and other data extracted from ExifTool, as JSON lines |
| `crates/exifx/build.rs` | packs the data into one binary file |
| `crates/exifx/src/data.rs` | access to the packed data (`Node`, `pdata!`) |
| `crates/exifx/src/perl` | what Perl provides: byte strings, scalars, number formatting, regular expressions, `sprintf`, `pack`, time, and the interpreter with its parser (after an error, `parser/recovery.rs` reads the source again in the way of Perl's own parser to find all messages) |
| `crates/exifx/src/engine` | the core of ExifTool (`ExifTool.pm`): tables, options, processing of directories, storing and converting tags |
| `crates/exifx/src/formats` | one module for each `lib/Image/ExifTool/*.pm` that has code |
| `crates/exifx/src/write` | writing: `Writer.pl` and the `Write*.pl` files |
| `crates/exifx/src/cli` | the `exiftool` script |
| `xtask` | development tasks: conformance tests and the porting ledger |
| `tests/conformance` | what the conformance tests run |

## Values

Perl has one kind of value where Rust has many, and ExifTool depends on how it converts
between them (`"1.50" + 0`, `"3 apples" * 2`, `0.1 + 0.2` printed with 15 digits). So
values of tags are of type `Sv`, which behaves like a Perl scalar. Strings are
`PStr`: immutable, reference counted, and cheap to slice. Offsets and sizes are `i64`
because ExifTool computes with offsets from damaged files that may be negative.

A string of Perl is a list of characters. Nearly always these are bytes, and the values
of ExifTool are UTF-8 as bytes. Code of users can make strings with other characters
(`decode('UTF-8', $val)`, `"\x{2019}"`), which have a flag and are stored as UTF-8.
`length`, `substr`, regular expressions and so on count characters then, and the rules
for characters from 0x80 to 0xff are other ones. Whatever joins strings or takes a part
of one must keep the flag: use `pcat!`, `Joined`, `slice` and `chars()` instead of
`concat()` and the bytes of `PStr`. Native code of formats needs none of this. Regular
expressions exist for both kinds of text (`Text` in `perl/regex`), so that bytes don't
become slower.

## Tables and tags

`Table` is a handle to a tag table, and `TagRef` a reference to a tag definition. They
are created from the static data when first used, and they are mutable because ExifTool
changes them while it runs: unknown tags are added to tables, tags for other languages are
created, flags are set. As in Perl, that state is global (one set for each thread), so what
was read before can influence what is read later.

Loading a module has effects too: its Composite tags are added. That is why
`require("Image::ExifTool::Canon")` exists, and is called where the Perl code does.

## Processing a file

`ExifTool::extract_info` identifies the file type and calls the function for it, which
finds directories and calls `process_directory`. This looks up the function that
processes the table (`PROCESS_PROC`) by its Perl name in the `SUBS` table of a module.
Tags are stored with `found_tag` or `handle_tag`. Raw values are converted when they are
requested, by `get_value`.

## Checking the result

`cargo xtask conform` runs ExifTool and exifx with the same arguments on the same files, and
compares the output byte by byte. `cargo xtask ledger` lists the subroutines of ExifTool
that have a counterpart in exifx.
