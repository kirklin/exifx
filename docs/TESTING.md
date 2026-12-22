# Testing

exifx has to give the same results as ExifTool, so most tests compare the two. They need a copy
of the ExifTool version that is being ported, in `target/exiftool` or the directory given by
the environment variable `EXIFTOOL_DIR`, and Perl. The results of ExifTool are kept in
`target/conform` or the directory given by `EXIFX_CONFORM`, so only the first run is slow.

| Command | What it compares |
|---|---|
| `cargo test` | unit tests, all tags in the test images with stored results, and files that are made to cause trouble; needs neither Perl nor ExifTool |
| `cargo xtask conform` | output of the command line for the test images of ExifTool, with many sets of options |
| `cargo xtask tables` | conversions of all tags in the tag tables for many values, and binary data |
| `cargo xtask synth` | all tags found in files that are generated from the tag tables |
| `cargo xtask random` | all tags found in audio and video files with random parts and values, and what is written to them |
| `cargo xtask damage` | all tags found in damaged files; also finds crashes, hangs and excessive use of memory |
| `cargo xtask photos` | all tags found in photos of real cameras, which aren't part of the repository |
| `cargo xtask upstream` | the test scripts of ExifTool, which then run exifx |
| `cargo xtask api` | the methods and functions of the library, with all kinds of arguments |
| `cargo xtask geolocation` | databases of cities made by `build_geolocation`, and its messages |
| `cargo xtask definitions` | attributes of all tags and tag tables, after all modules are loaded |
| `cargo xtask write` | files that are written, byte by byte, and combinations of options |
| `cargo xtask windows` | output and files for commands that depend on the system, on Windows |

`cargo xtask TASK --help` lists the options of a task.

On GitHub, `cargo test` runs on Linux for each change. All systems are tested and compared with ExifTool for tags with
a new version (`v*`). "Run workflow" on the page of the workflow does this for Windows, and for the rest if it is
selected there: the complete comparison takes hours.

exifx always has the functions of the optional Perl modules that ExifTool uses, but few installations
of Perl have all of these modules. For the ones that don't come with Perl, there are small
replacements in `tools/testing/perl`. They leave compression (Brotli and LZMA) to exifx, so this
is only tested by comparing the results with the programs `brotli` and `xz`.

Another module in this directory, `ExifxTagOrder`, changes ExifTool in one place while it runs. When it
puts the fields of structures together again, it goes through all tags in the order of the keys of a
hash, which is different each time. The order of the fields depends on it, and also the result if the
parts of a structure contradict each other. With this module it is the order in which the
tags were found, as in exifx.

## Perl and the functions of ExifTool

Some tests of `cargo test` run a function with many arguments and compare the results, including
warnings and errors, with those of Perl. The cases are in `crates/exifx/tests/data`. They were
written by programs that call the original function with special values and random ones. A
different number in the place of the seed gives other cases, so that much more can be tested than
what is in these files:

```sh
export EXIFTOOL_DIR=target/exiftool
tools/perl_cases.pl /tmp/cases 100000 7    # number of random cases, and the seed
EXIFX_PERL_CASES=/tmp/cases cargo test --test perl_lib
```

| Test | Functions |
|---|---|
| `num` | conversion of strings to numbers, and the operators |
| `sprintf`, `pack`, `unpack` | |
| `time`, `strptime` | `localtime`, `gmtime`, Time::Local, `POSIX::strftime`, and `strptime` of Time::Piece |
| `convert`, `date`, `shift`, `inverse`, `values` | conversions of ExifTool: numbers and names, dates, shifts of dates, new dates, and values in binary data |
| `makers` | conversions for maker notes of Canon, Nikon and Sony |

The results for times are those of the C library of macOS, so some cases are left out on other systems. To test
them all there, make the cases with the Perl of that system, as above.

## Modules that come with Perl

Configuration files can use the modules that are installed with Perl. Those that are written in Perl
run from their original source (`crates/exifx/data/perl`), without documentation and comments, in the
interpreter of exifx. `tools/perl_modules.pl` copies them from the Perl that runs it. With `--check` it
compares the code of the copies with that of the originals:

```sh
tools/perl_modules.pl --check
```

Functions that are written in C in Perl are in `crates/exifx/src/perl/modules`. `modules.txt` and
`integer.txt` in `tools/testing/snippets` have at least one use of the modules.

Modules can also be installed next to exifx, in the directories of `PERL5LIB`, or in those of
`use lib`, like for ExifTool. If they are written in C, they don't work.

These modules of Perl 5.34 are left out:

| Modules | Reason |
|---|---|
| `B`, `B::*`, `O`, `Devel::*`, `ops`, `Opcode`, `Safe`, `perl5db.pl`, `dumpvar.pl` | They show or restrict the compiled code of Perl itself, which exifx doesn't have. |
| `threads`, `Thread` | There is only one interpreter. (`threads::shared` and `Thread::Queue` work without threads.) |
| `DB_File`, `SDBM_File`, `NDBM_File`, `AnyDBM_File`, `DBM_Filter`, `Memoize::*_File` | They need libraries for databases that are written in C. |
| `IPC::SysV`, `IPC::Msg`, `IPC::Semaphore`, `IPC::SharedMem`, `Sys::Syslog` | They are written in C, for special purposes. |
| `Filter::*`, `encoding`, `PerlIO::*`, `Attribute::Handlers` | They change how Perl reads source code and files. |
| `Tie::Hash::NamedCapture`, `Hash::Util::FieldHash`, `Math::BigInt::FastCalc` | They are written in C. (`%+` and `Math::BigInt` don't need them.) |
| `Socket`, `IO::Socket`, and with them `HTTP::Tiny` | They need the functions for sockets, which the interpreter doesn't have. |
| `Unicode::Collate`, `Unicode::UCD`, `unicore` | Their tables would make the program larger by several megabytes. |
| `CPAN`, `ExtUtils::*`, `Module::CoreList`, `App::*`, `TAP::*`, `Test::Harness`, `Pod::*`, `perlfaq`, `diagnostics`, `AutoSplit`, `Config_heavy.pl` | They install, test and document modules. |
| `Compress::Raw::*`, `IO::Compress::*`, `IO::Uncompress::*` | They need the libraries zlib and bzip2, which are written in C. |
| `autodie`, `Fatal`, `File::Fetch`, `Archive::Tar`, `Net::*` for the internet | They are not useful for ExifTool. |

Some functions are missing in modules that exist:

| Module | What is missing |
|---|---|
| `IPC::Open2`, `IPC::Open3` | They can be loaded, but a call fails: they need `fcntl` and standard files that are replaced for the new process. |
| `POSIX` | `SigSet`, `SigAction`, `Termios` and their functions (`sigaction`, `tcflush`...). `strcoll` only knows the order of the C locale. |
| `Time::HiRes` | `alarm`, `ualarm`, `setitimer`, `getitimer`, `clock_nanosleep`, `stat`, `lstat`, `utime` |
| `Scalar::Util` | References are never weak, values are never read-only, and `dualvar` returns only the text. |
| `Hash::Util` | Functions about the memory of a hash (`bucket_*`, `used_buckets`, `hash_seed`...) |
| `re`, `mro`, `Internals` | `regmust`, `regnames`, `regname`, `optimization`, `get_isarev`, `V` |
| `Compress::Zlib` | It only has its version. |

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

All tests use the same images, and their dates are part of the results. So copy an image before you compare
it with `cmp` or `diff`: these programs change the time of the last access on macOS.

`$TOOLS` is `tools/testing`. `perl $TOOLS/tiff.pl a.tif 'DESCRIPTION'` makes TIFF files, or JPEG
files with EXIF data, from a list of their directories and entries. It is used for structures that
aren't in any of the images, and for damaged ones. `perl $TOOLS/video.pl DIRECTORY FORMAT` writes
a set of small audio or video files in one format, with all kinds of streams and values that the
test images don't have. `perl $TOOLS/timed.pl DIRECTORY PART` does the same for the timed metadata of
dashcams, drones and action cameras.

The configuration files in `$TOOLS/functions` call operators and functions with thousands of unusual values
and print the results with all warnings, or define tables whose expressions don't work.

Those in `$TOOLS/configs` are programs as people write them: maker notes of an unknown camera with an XMP
namespace, new types of files, a report of all photos. The cases in `config_programs.sh` run them.

`perl $TOOLS/blocks.pl a.jpg 'jpeg(com("text"), app(1, EXIF, exif("MM", 0x10f => "Make")))'` makes
JPEG, PNG and GIF files from Perl expressions for their segments, chunks and blocks. It is used for
unusual sequences of blocks, damaged blocks, and data after the end of the image.

The cases in `manual.sh` run the statements and examples of the manual (`docs/exifx.pod`), one command per
line. `tools/testing/manual.sh` makes the files for them, and prints which files a command has changed.

The cases in `perl_code.sh` are for the interpreter of configuration files. They evaluate the
snippets of code in `tools/testing/snippets`, which are separated by lines with `----`, in list and
in scalar context, and print the values, the warnings and the errors. (Those in `files.txt` are
whole configuration files with mistakes.) To test other code, put it into a file, and compare the
output of both programs:

```sh
export SNIPPETS=/tmp/code.txt
exiftool -config tools/testing/snippets/run.config -ver
target/debug/exifx -config tools/testing/snippets/run.config -ver
```

Strings of characters (with the flag of Perl for UTF-8) are printed as `u'...'`. `encodings.config` in the same
directory converts random strings from and to all encodings of the module Encode, with all ways to treat mistakes,
and makes their normal forms. `SEED=8 N=20000` in the environment gives other cases, and more of them.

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

## Track logs, places and plots: `cargo test --test geo`

`crates/exifx/tests/data/geo.txt` has track logs in all formats, searches in the geolocation
database, and plots. The lines after each command are the results of ExifTool, written into the
file by `tools/geo_cases.pl`. This program can also make random cases from the file, such as damaged
track logs:

```sh
export EXIFTOOL_DIR=target/exiftool
perl tools/geo_cases.pl --random 1000 7 < crates/exifx/tests/data/geo.txt > target/geo.txt
perl tools/geo_cases.pl target/geo.txt
EXIFX_GEO_CASES=$PWD/target/geo.txt cargo test --test geo
```

## Written files and combinations of options: `write`

Written files must be the same as those of ExifTool, byte by byte, and so must the messages. The
tests are made from the tag tables by `tools/testing/write.pl`, in four kinds:

| Kind | Tests |
|---|---|
| `tags` | Every writable tag of every table, in files that have it or can hold it. The values are entries of its lookup, zero, small and large, negative and fractional numbers, the wrong number of items, dates with and without time zone, special characters, an empty value, and values that aren't valid, with and without `-n`. Items are added to lists and removed, dates and numbers are shifted. |
| `types` | Every type of file with every kind of change: new tags in each metadata format, deleting each group or everything, copying from other files, shifting dates, options and API options that change writing, `-o` with other types, several changes after each other, trailers, and damaged files. Documents with an unusual structure from `cargo xtask synth` (encrypted, compressed, repaired, updated) are changed, changed again, and reverted. |
| `options` | Each option for reading, and all pairs of them (about 3000 commands). |
| `input` | Values from CSV, JSON, argument files, track logs, other files with `-tagsFromFile`, and formats for `-p`. |
| `photos` | Common changes of the photos in the directory `EXIFX_PHOTOS`, and their output in several formats. These tests only run if this kind is given. |

```sh
cargo xtask write                          # the normal run
cargo xtask write --all                    # with all values
cargo xtask write -k types -f .png         # one kind of test, for some files
cargo xtask write 'Canon::ShotInfo' --show # tests whose name contains a text, with differences
cargo xtask write --group -n 50            # the most common differences, with an example for each
cargo xtask write --view '#1a2b3c4d'       # everything about one test
cargo xtask write --sessions               # what earlier commands of the same process change
```

The number of a test is in the list of failures. `--view` runs its commands with both programs,
keeps the files in `target/write`, and compares what `exiftool -v3` shows for them.

There are several hundred thousand tests, so the first tags of each kind of conversion get all
values, and for the other tags some of the values are selected by `--seed`. `--all` uses all of
them. The programs run with `-stay_open`, and only checksums of the results of ExifTool are kept
(`$EXIFX_CONFORM/write`), so the first run is slow and the others are fast.

A result must not depend on the commands before it in the same process. ExifTool therefore runs
each test twice, in a different order and with another order of its hashes. If the results aren't
the same, the test gets a process of its own, and if they still aren't, it isn't used (`--list alone`
and `--list unstable` show these tests). Values that are always different are replaced by names such as
`NOW` before the results are compared: the current time, new identifiers, inode numbers, the time that
was needed to read a file, and what the programs print about themselves. `--list unwritten` shows tags that no test changes, and
`--list missing` those for which there is no file.

Some of these results depend on the modules that other tests have loaded, and are the same both times. So
if a test fails, ExifTool runs it once more in a new process, and this result replaces the stored one.

exifx has to do the same after the same commands, though, because programs such as Lightroom plugins run one
process for thousands of files. With `--sessions`, both programs run all tests in processes with 500 commands,
and each result is compared. For the first difference of a process, it finds out which of the earlier
commands are the reason. (Results that change with the order of hashes are left out.)

Some results of ExifTool are random because they depend on the order of its hashes: if a photo has
two entries with maker notes, for example, it isn't predictable which of them is copied. For a
test that fails, ExifTool therefore runs again with twelve other orders. If they give different
results and that of exifx is one of them, the test passes. The report says how many tests this
applies to, and `--show` lists them.

## New values: `cargo test --test new_values`

`crates/exifx/tests/data/new_values.txt` is a transcript of commands that set new values, such as
`> set EXIF:Artist x`. Each one is followed by what ExifTool returned, and what it printed with
the `Verbose` option. Every part ends with a list of all values that will be written. The test runs
the commands with exifx, and expects the same output. To add a test, write the commands into this
file, and let ExifTool fill in the output:

```sh
EXIFTOOL_DIR=target/exiftool perl tools/new_values.pl crates/exifx/tests/data/new_values.txt
```

The commands are described in `tools/new_values.pl`.

## Files with all tags: `synth`

This test generates files with EXIF data and maker notes of each type and manufacturer, with
several camera models (those that the conditions in the tables name) and entries for all known
tags. The values fit the formats and lookups of the tags, and if a table depends on the version
of the firmware there are files for each range of versions. There are also files with all tags of
XMP, IPTC, Photoshop, ICC profiles, GeoTiff, JPEG segments, QuickTime and HEIC (with timed
metadata), JPEG 2000, RIFF, ASF, ID3, Matroska, MXF, PNG, DICOM, MIE, CRW, RW2, Canon VRD, FLIR,
GoPro and Garmin FIT. All tags that the two programs find in a file are compared, one by one:
value, value after print conversion, groups and order.

```sh
cargo xtask synth                          # everything
cargo xtask synth -p Nikon3 -n 50          # one directory of files
cargo xtask synth -p QuickTime -p XMP      # two of them
cargo xtask synth ShotInfo --show 3        # tags whose TABLE::NAME contains a text
cargo xtask synth -f Canon/12 --verbose    # some files, with the output of -v3
cargo xtask synth --images                 # the test images of ExifTool instead
cargo xtask synth -p Nikon3 --set all:Unknown=2    # other options than the usual ones
```

The report lists the tags with the most differences first, with the name of a file, the result of
ExifTool (`-`) and that of exifx (`+`), and the groups in brackets. All unknown tags of a table are
together (`Canon_0x*`), and so are messages that differ only in numbers and quoted values. It ends with
the directory of the files. The command line is tested with some of them by
`cargo xtask conform --extra`.

Lines with `(Perl)` are warnings of Perl about the code of ExifTool, such as "Use of uninitialized value
$val in split", with the line in ExifTool. Users see them on standard error, and the conditions of
`-if` fail if there is one while the file is read, so exifx has to give the same ones
(`num::warn_undef_var`, `num::numify_warn`). Those in conversions aren't listed. ExifTool makes normal
warnings of them.

`tools/testing/synth.pl` makes the files, with the functions in `Build.pm` (IFDs and maker notes),
`Media.pm` and `Formats.pm` (other formats) for the structure of the data and those in `Gen.pm`
for the values. With `--coverage` it lists the definitions that ExifTool finds in none of the
files. The scripts `formats.pl`, `documents.pl`, `archives.pl` (with a module for each kind of file in
`archives/`), `canon_nikon.pl`, `raw.pl`, `cameras.pl` and `damaged.pl` add files for special cases (in
directories whose names start with `more-`): other versions of a format, unusual structures, and
typical errors. The files are only made again if one of these scripts changes.

## Random audio and video files: `random`

These formats are made of parts that contain other parts, in any order and number, and what a value means often
depends on another part of the file. `tools/testing/random.pl` makes files with a valid structure, but
with random parts and values, and now and then an error. The modules in `random/` know the structure of
MP3, FLAC, Ogg, APE, AIFF, AVI, WAV, WebP, MOV, MP4, HEIC, JPEG 2000, JPEG XL, Matroska, ASF, MXF,
transport streams and others, and what dashcams, action cameras, drones and phones store in their videos and
photos. The files of the formats `heif` and `movie` are made for writing: their boxes have positions of the media
data in all places where ExifTool changes them. Each file has a number, and is the same each time.

```sh
cargo xtask random                         # 60 files of each format
cargo xtask random -p mov -c 1000          # more of one format
cargo xtask random --first 5001            # other files
cargo xtask random -p mkv --verbose        # also compare the output of -v3
cargo xtask random --write                 # what is written to them
```

The report is the same as that of `synth`. `cargo xtask conform -c` tests a few files of each format with
the command line. A new kind of record in one of these formats is best added to the module for the
format: a function in it that returns the data, with `pick` for one of several values, `num` for a number with
some bits and `chance` for something that only happens in a part of the files.

## Damaged files: `damage`

This test makes copies of the test images and of the generated files with errors that are always
the same: cut off, single bytes or numbers changed, blocks removed, repeated or overwritten.
Both programs have to find the same tags and warnings in them. A file for which exifx crashes,
takes more than 30 seconds or uses more than 512 MB is listed at the end of the report.

```sh
cargo xtask damage                         # everything
cargo xtask damage --images -f Canon       # copies of some of the test images
cargo xtask damage -f PNG.png/03 -n 50     # one copy
cargo xtask damage --images --write        # what is written to them
```

With `--write`, tags are added to each copy, changed and deleted, and the size and checksum of the
new file, the result and the messages have to be the same. ExifTool runs twice with different seeds
for its hashes, and tags for which it doesn't give the same result are left out. The report tells
their number, and the number of files for which one of the programs gave no result at all.

Random errors don't lead to files with directories that are nested thousands of times, that contain
themselves, or that have a million tiny items. The integration test `extreme` makes such files, one or
more for each way in which a format can be nested, and reads and writes them in a thread with
little stack, with limits for time and memory.

```sh
cargo test --test extreme
EXIFX_EXTREME=DIR cargo test --test extreme    # keep the files, for a comparison with ExifTool
```

ExifTool needs many gigabytes for some of them, so better limit its memory.

## Photos of real cameras: `photos`

The best test for maker notes are photos from as many cameras as possible. They can't be part of
the repository because of their size and because nobody has given permission to distribute them, so this
test reads all files below the directory given by the environment variable `EXIFX_PHOTOS`. The page
<https://exiftool.org/sample_images.html> has archives with the metadata of photos from more than
7000 models (152 MB).

```sh
export EXIFX_PHOTOS=~/photos
cargo xtask photos                         # all tags in all files
cargo xtask photos --verbose -f Canon/     # some files, also with the output of -v3
cargo xtask write -k photos -f Canon/      # change these files, and compare the results
cargo xtask write -k photos --all          # every change of every file; takes hours the first time
```

Without `--all`, a fifth of the changes is selected by `--seed`. The changes are listed in
`xtask/src/write/photos.rs`: new tags that move the maker notes, all maker notes set to their own values
or to those of another photo from the same manufacturer, deleted groups, metadata that is rebuilt or
copied to other formats, and so on.

## Expected differences

exifx does what ExifTool does with all optional Perl modules installed. These differences are intended:

- **Random results.** Where the result of ExifTool depends on the order of a hash, it is different from
  one run to the next. exifx always gives one of the possible results, and always the same.
- **Options for old programs.** These options are deprecated in ExifTool, or work around errors in old
  modules of Perl. exifx ignores them, like all unknown options:

  | Option | Use instead |
  |---|---|
  | `List`, `ListSep` | `ListJoin`, `ListSplit` |
  | `XMPShorthand` | `Compact=Shorthand` |
  | `IPTCCharset` | `CharsetIPTC` |
  | `EncodeHangs` | (not needed) |

  Configuration files can't use the function `GetNewValues` (now `GetNewValue`) and the variable
  `$Image::ExifTool::noConfig` (now `configFile`).
- **Code for old versions of Perl.** ExifTool has other ways to convert text with Perl 5.6 and 5.8. They give
  the same result, so there is only one here.
- **The sign of a text.** If `$val` is a text that begins with a negative number, such as "-1 -1", the number that
  Perl uses for `-$val` depends on the values that the same statement had before: `GPS::ToDMS` returns
  "1 deg 0' 0.00" S" for the first of these texts, and "-1 deg 0' 0.00" S" for the same text after that. exifx
  gives one of the two results, and always the same.
- **Addresses.** For some structures and lists with unusual contents, ExifTool gives values such as
  `HASH(0x7f8a1b2c)`, with an address in the memory of Perl that is another one each time.
- **Warnings of Perl in a library.** `exiftool` runs with `perl -w`, and exifx always gives the same warnings.
  A Perl script that uses the library without this option doesn't get the ones about values that aren't numbers
  and the like. For ExifTool some of them are errors: `SetNewValue("FocalLength", "x")` sets one tag with `-w`,
  which is a string, but without it also 15 others to 0.
- **Dates in other languages.** If the language of the system isn't English and its character set is UTF-8, Perl marks
  the names of months and days (`-d %B`) as Unicode text, and ExifTool isn't prepared for this. It prints them in
  Latin-1, with question marks in JSON, or in UTF-8 with the message "Wide character in print". What it writes to
  files is right. exifx always gives UTF-8, or the character set of `-charset`.
- **Characters that don't fit into bytes.** If Perl code of a configuration file returns text with such characters,
  exifx prints it like ExifTool, but without the message "Wide character in print at .../exiftool line ...".
- **Text that isn't valid UTF-8.** Perl code can mark any bytes as UTF-8 text (`Encode::_utf8_on`, or a file with the
  layer `:utf8`). For the most common functions the results are the same if these bytes are invalid, but not for
  `reverse`, `index`, `chop`, `tr`, `sprintf("%vd")` and regular expressions.
- **Layers of files that don't make sense.** Files of Perl code have the same layers as in Perl, with the same buffers.
  These combinations are different: `:unix` above an encoding (Perl writes the older text last), two encodings above each
  other for text that is invalid, and no layer at all (`:pop:pop`). `:via(...)` is ignored. Perl dies with "Close with
  partial character" if a text of more than 1024 bytes is written with the encodings UTF-7 or MIME-Header, exifx
  only warns. After `ungetc`, Perl can't write to a file that is open for both; exifx can.
- **Windows.** The Perl of the official `exiftool.exe` uses an old library of C. It gives an empty text for dates with
  the codes `%C`, `%D`, `%e`, `%F`, `%G`, `%g`, `%h`, `%n`, `%R`, `%r`, `%T`, `%t`, `%u` and `%V` (such as `-d %F`), and
  the name of the time zone for `%z`. It sometimes rounds the last digit of a number in another way. ExifTool also
  can't get arguments with characters that aren't in the code page of the system, and doesn't look into directories
  whose path has more than 260 characters. With exifx all this works as on other systems.
- **Options for a single call.** Where the methods of the Perl library have options in their arguments, there is
  `ExifTool::with_options`, which sets them before the call. `ExtractInfo` reads its arguments after it has looked
  at `FastScan`, `RequestAll` and `HtmlDump`, so they only work there if they are set before.
- **Text of the last match.** If an expression such as `${filename;$_ = $1}` uses `$1` or `$&` without a match of its
  own, ExifTool gives a text that its own code has found, here `$_ = $1`. In exifx these variables have no value then.
- **Messages about the program.** Perl prints some messages with the file and line in a module of
  ExifTool, and "Deep recursion on subroutine". They are about the program and not about the file, and
  only go to standard error.
- **Files of the program.** The database of cities, the languages and the tables of characters are built into
  exifx. So `-v` says "Loaded Geolocation.dat" without a directory, unless a configuration file has set
  `$Image::ExifTool::Geolocation::geoDir`.
- **Several errors in Perl code.** After a syntax error in a configuration file or an expression, Perl goes on and
  prints more messages. exifx reads the source again with Perl's grammar to give the same ones
  (`perl/parser/recovery.rs`), but doesn't check the types of operands and arguments after the first error, so messages
  like "Can't modify ... in ..." can be missing there. In real configuration files with one wrong, missing or additional
  character (`tools/testing/damaged_configs.txt` has some), about one of a hundred gives other messages.
- **Internal functions of ExifTool.** Perl code can call every subroutine of ExifTool's modules. Here, about 350 that
  are only used inside of a module don't exist under their Perl name, and calling one gives "Undefined subroutine":
  most readers of single structures (`PDF::ReadToNested`, `XMP::ParseXMPElement`), the parts of AES, 7Z and JXL, and
  `Fixup`. `tools/testing/snippets/functions.config` compares some of those that exist.
- **Files that stop ExifTool.** For a few damaged or unusual files it ends with an error of Perl, such as
  "Can't use an undefined value as a HASH reference" for some tables of QuickTime with `-u`, "Illegal
  division by zero" if one of the scale factors of a GoPro record is 0, or "Can't use string as an ARRAY ref" if
  an item in the list of a Google motion photo has a padding of its own. exifx gives the tags that it has found.
- **Endless loops.** ExifTool never ends if the records of `ARDroneTelemetry` have a length of 0 (with `-b`), or if
  the list of markers in the `jbrd` box of a JPEG XL file has no end. exifx stops a loop in the code of a tag
  table, with a warning, if the variables that it compares stay the same, and other loops at the end of the data.
- **Endless nesting.** If directories, structures or lists contain themselves or are nested thousands
  of times, ExifTool goes on until there is no memory left. exifx gives a warning after 1000 levels (200 for
  some formats such as PDF, about 100 if it is used as a library with a small stack, and 100 for files in
  files) and ignores the rest. When writing it is an error, so nothing gets lost.
- **Damaged compressed data.** Perl on macOS uses zlib of Apple. After an error it sometimes has used one byte
  more than the original, and the rest is what ExifTool shows for such data.

## Lines of ExifTool that are tested: `coverage`

A difference can only be found where some test goes. This shows which lines of ExifTool have run
and which ones haven't, so that more tests can be written:

```sh
export EXIFX_COVERAGE=target/coverage          # record the lines of all following tests
cargo xtask conform -f PNG
cargo xtask write -k types -f png --reference
cargo xtask coverage                           # a summary for all files
cargo xtask coverage PNG.pm WritePNG.pl        # the lines that haven't run
```

While `EXIFX_COVERAGE` is set, all tests keep their files in this directory, too, because ExifTool
doesn't run if its result is known already. The lines of expressions in strings aren't
recorded. They are tested by `tables`.

## The test scripts of ExifTool: `upstream`

ExifTool comes with 117 test scripts. This runs them unchanged, but with a module in place of
`Image::ExifTool` that forwards all calls to exifx (`tools/testing/upstream`). At the other end
of the pipe is the example program `testtools`, whose module `serve.rs` describes the protocol.

```sh
cargo xtask upstream                       # everything
cargo xtask upstream --show Canon XMP      # two scripts, with what they print for failed tests
cargo xtask upstream --keep Writer         # keep the files that the script has written
cargo xtask upstream --perl                # with ExifTool itself
```

A test that a script skips because a test before it has failed counts as failed. Four tests of `PDF.t`
call functions of the module that keep their state in it, which a script can't do with exifx. A unit test
in `formats/pdf/crypt.rs` has the same data.

Three tests use options that exifx doesn't have because they are deprecated (see "Expected differences"). The
module replaces them by the current ones: `ListSep` by `ListJoin`, `XMPShorthand` by `Compact=Shorthand`,
and `IPTCCharset` by `CharsetIPTC`.

## The functions of the library: `api`

The scripts in `tests/api` call the methods and static functions of `Image::ExifTool` with all kinds of
arguments, and print what they return: values in list and in scalar context, warnings and errors. Each one runs
with ExifTool, and with the module described above that forwards all calls to exifx. The output has to be the
same.

```sh
cargo xtask api                            # all scripts
cargo xtask api --show 100 writing         # one script, with up to 100 lines that differ
```

`documentation.pl` has all examples from the documentation of the library (`lib/Image/ExifTool.pod`).
`options.pl` sets every option to many values, and `option_effects.pl` reads real files with each of them.
`writing_files.pl` writes to files, open files and data in memory, together with new names and dates of the files.
The scripts don't print what is random or depends on the computer, such as addresses and the order of names that
only differ in case.

## Databases of cities: `geolocation`

`cargo xtask geolocation` runs `build_geolocation` of ExifTool and the one of exifx with the small files in
`tests/geonames/input` and all arguments in `tests/geonames/arguments.txt`, and then with random files. It compares
the messages, the exit status and all files that they write. `tools/testing/geonames.pl` makes the random files, with
unusual names, missing columns, unknown codes, several cities in the same place and so on. `--seed`, `--count` and
`--cities` give other files, more, and larger ones.

A test of `cargo test` makes one database and compares it with the stored one in `tests/geonames/expected`.

## Stored results: `cargo test`

`tests/images` has the test images of ExifTool, and `tests/images.txt` all tags that ExifTool
finds in them. The integration test `images` compares them with those of exifx. Images that are
listed in `tests/images-failing.txt` may still have wrong results; the test tells when some of
them are right.

```sh
UPDATE_FAILING=1 cargo test --test images  # write the list again
cargo xtask images                         # get the images and results from ExifTool again
```

## Windows: `windows`

Names of files, their attributes and times, the arguments and the ends of lines are different on Windows, and ExifTool has
other code for some of this. `cargo xtask windows` runs the commands in `tests/windows/commands.txt` in the same directory
with ExifTool and then with exifx. They must print the same, end with the same status, and leave the same files. The
program to compare with is the one for Windows from exiftool.org, which has a Perl of its own:

```sh
cargo xtask windows --exiftool C:\exiftool-13.70_64\exiftool.exe
```

This is the only task that runs on Windows. It also works on other systems, without the commands that are only for
Windows, and then compares with the script in `EXIFTOOL_DIR`.

ExifTool looks at Perl's variable `$^O` when it does something in another way on Windows, and so does exifx, unless it
calls a function of the system. A configuration file can change this variable, so most of the version for Windows
(`windows_exiftool`) is compared on other systems, too: options in the name of the program, wildcards, backslashes in
paths, ends of lines, names that aren't allowed, and messages. The cases in `tests/conformance/cases/windows.sh` do this
with the command `windows_exiftool NAME ARGS...`, which runs the program under a name. The modules of Perl that exist
only on Windows are replaced by those in `tools/testing/windows`.
