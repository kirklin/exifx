# Differences to ExifTool

exifx corresponds to ExifTool 13.71 with all optional modules installed. Everything that isn't listed here should have
the same result.

## The group `ExifX`

What comes from the program and not from the file is in the group `ExifTool` there, and in the group `ExifX` here: the
version of ExifTool that exifx corresponds to, `Warning`, `Error`, `Validate`, the tags of the Geolocation option, `Now`,
`NewGUID`, `NewUUID`, `FileSequence` and `ProcessingTime`. The tag `ExifXVersion`, which ExifTool doesn't have, is the
version of exifx.

- In arguments and expressions, `ExifTool` is another name for this group: `-ExifTool:Warning`, `--ExifTool:all`,
  `$ExifTool:Error`.
- In the output, the name is always `ExifX`. Programs that look for `ExifTool:Warning` in the output of `-G` have to be
  changed. Without group names, only `ExifXVersion` is new.
- With the environment variable `EXIFX_LIKE_EXIFTOOL=1`, the group is called `ExifTool`, and `ExifXVersion` doesn't exist.

## Names in Chinese

ExifTool has Chinese names for about 230 tags. With `-lang zh_cn`, exifx has them for about 2,070, which are nearly all
tags of usual photos, and replaces some that are wrong or unclear: `LensType` is "镜头类型" and not "未设置", `Copyright`
is "版权" and not "专利拥有者". This also changes `-listx`. Tags in the output of `-s`, `-j` and `-X`, and the names of
values, are the same. With `EXIFX_LIKE_EXIFTOOL=1`, only the names of ExifTool are used.

## What needs Perl

- **Configuration files.** `.ExifTool_config` and the files of `-config` are programs in Perl. They aren't loaded, so
  there are no user-defined tags, shortcuts and file types. `-config ""` is accepted, other files give a message. Default
  options can be in an argument file (`-@`), and `-userParam` works as usual.
- **Expressions.** The conditions of `-if`, the expressions in braces (`${model;tr/ /_/}`), and the options `Filter`,
  `FilterW` and `GeoHPosErr` are in a [small language](../crates/exifx/data/manual.txt) with the syntax of Perl. It has
  variables, operators, conditions, regular expressions, and functions for text, numbers, lists and dates. Loops, own
  functions, modules, `eval`, `print`, and whatever starts programs or changes files are an error.
- **The last match.** If an expression uses `$1` or `$&` without a match of its own (`${filename;$_ = $1}`), ExifTool
  gives a text that its own code has found. Here these variables have no value then.

## Old options

These options are deprecated in ExifTool, or work around errors in old modules of Perl. exifx ignores them, like
all unknown options:

| Option | Use instead |
|---|---|
| `List`, `ListSep` | `ListJoin`, `ListSplit` |
| `XMPShorthand` | `Compact=Shorthand` |
| `IPTCCharset` | `CharsetIPTC` |
| `EncodeHangs` | (not needed) |

## Messages

- The name of the program in the help is `exifx`.
- Warnings of Perl about the code of ExifTool, such as "Use of uninitialized value $val[1] in ... at ... line 123", only go
  to standard error. exifx prints a part of them, and the names of variables can be different.
- The messages of Perl when it starts (`perl: warning: Setting locale failed.`) don't exist.
- `-v` says "Loaded Geolocation.dat" without a directory, because the database is a part of the program.
- If a value for a structure begins with `{namespace=x}`, the message about the wrong field is another one.

## Values

- **Random results.** Where the result of ExifTool depends on the order of a hash, it is different from one run to the
  next. exifx always gives one of the possible results, and always the same. The order of a few verbose messages,
  and of tags in `-listg7` whose IDs only differ in case, is an example.
- **Encrypted PDF files.** Text that is written to files with AES encryption begins with random bytes, as the format
  demands, so it is different each time with both programs.
- **Results that depend on earlier values.** Some formulas of ExifTool use what is left from an earlier value: the
  number for `-$val` if `$val` is a text such as "-1 -1", and names of bits that another command of `-execute` has
  translated. In exifx each value only depends on the file and the options.
- **Addresses.** For some structures and lists with unusual contents, ExifTool gives values such as
  `HASH(0x7f8a1b2c)`, with an address in the memory of Perl that is another one each time.
- **Groups.** The times of MISB data are always in the group UASDatalink. In ExifTool it depends on which table was
  used first. The position in `.kvar` files of Kandao is in the group of the file.
- **Dates in other languages.** If the language of the system isn't English, ExifTool prints the names of months and days
  (`-d %B`) in Latin-1, or with the message "Wide character in print". exifx always gives UTF-8, or the character set
  of `-charset`.
- **Extreme numbers.** A few formulas give another text for infinity.

## Damaged files

- **Files that stop ExifTool.** For a few damaged or unusual files it ends with an error of Perl, such as "Illegal
  division by zero" if one of the scale factors of a GoPro record is 0. exifx gives the tags that it has found.
- **Endless loops.** ExifTool never ends for some damaged files, for example if the records of `ARDroneTelemetry` have
  a length of 0 (with `-b`). exifx stops at the end of the data.
- **Endless nesting.** If directories, structures or lists contain themselves or are nested thousands of times,
  ExifTool goes on until there is no memory left, except in PLIST files. exifx gives a warning after 1000 levels (200 for
  some formats such as PDF, about 100 if it is used as a library with a small stack, and 100 for files in files) and
  ignores the rest. When writing it is an error, so nothing gets lost.
- **Damaged compressed data.** After an error in the data, the library zlib of Apple sometimes has used one byte more
  than the original, and the rest is what ExifTool shows for such data. In damaged PNG images this rest can be different.

## The library

- Where the methods of the Perl library have options in their arguments, there is `ExifTool::with_options`, which sets
  them before the call.
- `AddUserDefinedTags` doesn't exist.
- The values and warnings are those of the program, which runs with `perl -w`. In a Perl script without this option,
  ExifTool accepts a few more values that aren't numbers.

## Windows

The Perl of the official `exiftool.exe` uses an old library of C. It gives an empty text for dates with the codes `%C`,
`%D`, `%e`, `%F`, `%G`, `%g`, `%h`, `%n`, `%R`, `%r`, `%T`, `%t`, `%u` and `%V` (such as `-d %F`), and the name of the
time zone for `%z`. It rounds the last digit of some numbers in another way. ExifTool also can't get arguments with
characters that aren't in the code page of the system, doesn't look into directories whose path has more than 260
characters, and can't open files with such a path if the option `WindowsLongPath` is 0. With exifx all this works as on
other systems.
