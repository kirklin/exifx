# Testing

exifx has to give the same results as ExifTool, so most tests compare the two. They need a copy
of the ExifTool version that is being ported, in `target/exiftool` or the directory given by
the environment variable `EXIFTOOL_DIR`, and Perl. The results of ExifTool are kept in
`target/conform` or the directory given by `EXIFX_CONFORM`, so only the first run is slow.

| Command | What it compares |
|---|---|
| `cargo test` | unit tests; needs neither Perl nor ExifTool |
| `cargo xtask conform` | output of the command line for the test images of ExifTool, with many sets of options |
| `cargo xtask tables` | conversions of all tags in the tag tables for many values, and binary data |
| `cargo xtask definitions` | attributes of all tags and tag tables, after all modules are loaded |

`cargo xtask TASK --help` lists the options of a task.

## Output for the test images: `conform`

```sh
cargo xtask conform                        # everything
cargo xtask conform -f PNG --show          # files with PNG in their name, with differences
cargo xtask conform -s verbose3 -f .png    # one option set
cargo xtask conform -c                     # the cases in tests/conformance/cases
```

The option sets are in `tests/conformance/sets.txt`. The files in `tests/conformance/cases` are
shell scripts for everything else, such as writing: each part that starts with a line `### name`
is run in an empty directory, where `exiftool` is the program to test, and `$CORPUS` and
`$IMAGES` are the directories with the test files. What is printed and the files that are left in
the directory are compared.

## Conversions of all tags: `tables`

Most of what ExifTool knows is in its tag tables, and there are no sample files for most camera
models. This test takes each tag definition and converts values with it: the keys of its lookup
and some that aren't in it, the limits of its format, numbers, dates, strings, lists and binary
data. The members of the ExifTool object and the options that an expression depends on are set
to values that make a difference, such as the camera models named in a condition.

```sh
cargo xtask tables                         # everything, about 15 seconds
cargo xtask tables -m Canon -n 50          # one module, with more of the conversions that fail
cargo xtask tables 'GPS::ToDMS' --show 5   # tags or conversions that contain a text
cargo xtask tables Exif::Main::FNumber
```

The report lists the conversions with the most failures first, each with an example. Values are
written like this: `u` is undef, `i12` an integer, `n1.5` a floating point number, `sabc` a
string, `&sabc` a reference to one (binary data), `[...]` a list, and `{key=value}` a structure.
The stage tells where the first difference was: the condition, the value after `RawConv`,
`ValueConv` or `PrintConv`, other tags (or warnings) that were found, or changed members.

Tables that are processed by `ProcessBinaryData` or another function are also tested as a whole
(`-k B`): the function gets data in which possible values are at the offsets of the tags, with
both byte orders, incomplete data, and several camera models, and all tags that are found are
compared. The report names the file with the data, which is next to the test cases.

`tools/testing/tables.pl` writes the values with the results of ExifTool to
`$EXIFX_CONFORM/tables`. It describes the format of the files.

## Definitions of all tags: `definitions`

The tag tables are extracted from ExifTool by `tools/extract.pl`, compiled into the library, and
converted to typed definitions when they are used. Modules also change tables when they are
loaded. This test loads all tables in both programs and compares each attribute of each tag.

```sh
cargo xtask definitions                    # everything, about a second
cargo xtask definitions -n 50 XMP::crd     # one table, with more of the differences
```
