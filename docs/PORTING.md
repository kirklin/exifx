# Adding tags, and moving to a new version of ExifTool

The goal is that nobody can tell the output of exifx from that of ExifTool: the same tags in the same order, the same
values, warnings, verbose messages and written files, including what looks like a mistake in ExifTool.

## Rules

1. Read the code of the version of ExifTool that exifx corresponds to. Don't write a function from memory, or from what
   the specification of a format says.
2. Keep the order of operations. The order in which tags are found is visible, and so is what happens when something
   fails half way.
3. Include what is for `-v`, `-htmlDump`, `-validate`, `-fast` and writing.
4. Messages are identical, down to the capitalization.
5. Damaged files must not crash the program. Reading outside the data gives zeros or an empty string. Don't index
   slices with values from a file.

## Where things are

`Foo.pm` of ExifTool is in two modules: its tables in `tables/foo.rs`, and its functions in `formats/foo.rs`. Those
of `WriteFoo.pl` are in `write/foo.rs`. The beginning of each file names the one it comes from. Functions have the
name of the subroutine in snake case.

## A tag

```rust
tag(0x829a, "ExposureTime", &[
    Writable("rational64u"),
    PrintConv(|v, _| print_exposure_time(v)),
    PrintConvInv(|v, _| v.clone()),
]),
```

- `tag` is for numbers, and `key` for texts as ID. If an ID has several definitions with conditions, use `choice`.
- Names of values are a `PrintMap` for numbers or `PrintText` for texts. They must be sorted: this is what makes them
  fast, and the order of `-listx`.
- All attributes with their descriptions are in `tables/def.rs`, and what a formula can use in `tables/context.rs`.
- A new table must be in the list in `tables/index.rs`, and a new Composite tag in the table `COMPOSITE` of its module.
- Tags that are searched by their name when they are written are found automatically.

## Values

`Value` has operators and methods that do the same as those of Perl:

| Perl | Rust |
|---|---|
| `$val / 10`, `$val + 1` | `v / 10`, `v + 1` |
| `"$val mm"` | `cat![v, " mm"]` |
| `$val ? a : b` | `if v.truthy() { a } else { b }` |
| `$a \|\| $b` | `a.truthy_or(b)` |
| `sprintf("%.1f", $val)` | `sprintf!("%.1f", v)` |
| `$val =~ /^\d+$/` | `re!(r"^\d+$").is_match(v)` |
| `$val =~ s/ +$//` | `re!(" +$").replace(v, "")` |
| `$$self{Model}` | `cx.get("Model")` |
| `$val[0]`, `$prt[0]` | `cx.val[0]`, `cx.prt[0]` |
| `undef` | `Value::Undef` |

Things that are easy to get wrong:

- `if ($x)` is false for `undef`, `""`, `0` and `"0"`, but true for `"0.0"` and `" "`.
- `$x || $y` and `defined $x ? $x : $y` are different if `$x` is 0 or empty.
- `$` in a regular expression also matches before a newline at the end. `.` doesn't match a newline.
- `substr` with a position outside the string gives `undef`.
- Integers above 2^64 turn into floating point, and so do divisions.
- `keys %hash` has no defined order. If the order is visible, ExifTool sorts.

## Moving to a new version

1. Compare the two versions of ExifTool (`git diff 13.70 13.71 -- lib exiftool` in its repository), and make the same
   changes here, to the tables as well as to the functions.
2. Update `EXIFTOOL_VERSION` in `crates/exifx/src/lib.rs`, and the manual.
3. Run the new version of ExifTool with the commands of the tests that have another result now, and compare. If the
   results are the same, they can be stored. [Testing](TESTING.md) describes the files.
