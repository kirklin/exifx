# Porting code from ExifTool

The goal is that nobody can tell the output of exifx from that of ExifTool: the same tags
in the same order, the same values, warnings, verbose messages and written files, including
what looks like a mistake in ExifTool.

## Rules

1. **Read the Perl code of the version being ported while porting it.** Never write a
   function from memory, or from what the format specification says.
2. **Keep the order of operations.** The order in which tags are found is visible, and so
   is what happens when something fails half way.
3. **Port everything in a subroutine**, including the branches for `Verbose`, `HTML_DUMP`,
   `Validate`, `FastScan`, `RequestAll` and writing.
4. **Messages are identical**, down to the capitalization.
5. Mark the function that does the job of a subroutine with its Perl name:
   `/// @perl Image::ExifTool::PNG::ProcessPNG`. One function may have several markers
   separated by commas. If a subroutine isn't needed in Rust, say so in a comment with the
   marker: `// @perl Image::ExifTool::SwapBytes (not needed)`.
6. Write `// TODO(port)` in a function that isn't finished. `cargo xtask ledger -v FILE`
   lists what is missing.
7. Keep the comments of the original that explain why something is done.
8. Damaged files must not crash the program. Reading outside the data gives zeros or
   an empty string, as in Perl. Don't index slices with values from a file.

## Where things go

`lib/Image/ExifTool/Foo.pm` goes to `formats/foo.rs`, `WriteFoo.pl` to `write/foo.rs`. If a
module of ExifTool contains functions for reading and writing, they stay together. Functions
have the name of the subroutine in snake case. Subroutines with `$self` or `$et` as first
argument become methods of `ExifTool` if they are part of the core, otherwise functions
with a parameter `et: &mut ExifTool`.

Functions that tag tables or expressions refer to by name are listed in the `SUBS` table
of their module:

```rust
crate::subs! { "Image::ExifTool::Canon" =>
    Process ProcessSerialData = process_serial_data;   // PROCESS_PROC
    Write WriteCanon = write_canon;                    // WRITE_PROC
    Both ProcessFoo = (process_foo, write_foo);        // used as both
    Check CheckCanon = check_canon;                    // CHECK_PROC
    Val CanonEv = |_, a| canon_ev(&a[0]);              // called from an expression
    List UnpackLens = |et, a| unpack_lens(et, &a[0]);  // returns a list
    Mut Decode = |et, a| decode(et, a);                // changes its arguments
}
```

Functions that only configuration files call can stay in Perl: those of ExifTool are in
`perl/library.pl`. The modules that come with Perl are in `crates/exifx/data/perl`: this is their
original source, copied by `tools/perl_modules.pl`. Only the functions that are written in C in
Perl are in Rust, in `perl/modules`. (A few modules have an own version, in `perl/lib`.)
`perl/undefined.rs` lists
what the conversion functions do if a configuration file calls them with an undefined value.

The arguments of functions called from expressions are those of the Perl call, so
`Image::ExifTool::Foo::Bar($self, $val)` has the object as `a[0]` (`Sv::Et`; use the `et`
parameter instead) and the value as `a[1]`. Missing arguments: use `a.get(1)`.

## Perl to Rust

| Perl | Rust |
|---|---|
| `$$et{Model}`, `$$et{Model} = $x` | `et.get("Model")` (also `.str()`, `.int()`, `.flag()`), `et.set("Model", x)` |
| `$$et{VALUE}`, `$$et{DOC_NUM}`, `$$et{INDENT}`... | fields of `ExifTool` in lower case: `et.value`, `et.doc_num` |
| `$$et{OPTIONS}{Unknown}`, `$et->Options('Unknown')` | `et.options.unknown`, `et.option("Unknown")` |
| `$$dirInfo{DataPt}`, `$$dirInfo{DirStart} \|\| 0` | `dir.data()`, `dir.start()`; fields are `Option`s |
| `GetTagTable('Image::ExifTool::PNG::Main')` | `table("PNG::Main")` |
| `require Image::ExifTool::PNG` | `require("Image::ExifTool::PNG")` (it adds Composite tags) |
| `$$tagTablePtr{$id}` | `table.entry(id)`, `table.info(id)` |
| `$$tagInfo{Name}`, `$$tagInfo{Foo}` | `tag.name()`, `tag.get("Foo")` |
| `$et->GetTagInfo($table, $id, \$val)` | `et.get_tag_info(table, id)`, `et.find_tag_info(..)` |
| `$et->FoundTag($tagInfo, $val)` | `et.found_tag(&tag, val)` |
| `$et->FoundTag(Comment => $val)` | `et.found_tag("Comment", val)` |
| `$et->HandleTag($table, $id, $val)` | `et.handle_tag(table, id, val)` |
| `$et->HandleTag($table, $id, undef, DataPt => ..., Start => ...)` | `et.handle_tag_with(table, id, Sv::Undef, Parms { .. })` |
| `AddTagToTable($table, $id, { Name => ... })` | `add_tag_to_table(table, id, taginfo! { .. }, false)` |
| `$et->ProcessDirectory(\%dirInfo, $table)` | `et.process_directory(&mut dir, table)` |
| `$et->Warn($s)`, `$et->Warn($s, 1)` | `et.warn(s)`, `et.warn_minor(s, 1)` |
| `$et->VPrint(0, $s)`, `$et->VerboseDir('PNG', undef, $len)` | `et.vprint(0, s)`, `et.verbose_dir("PNG", None, Some(len))` |
| `print $out "..."` | `outf!(out, "...")` |
| `$raf->Read($buff, 8) == 8 or return 0` | `let Some(buff) = raf.read_exact(8) else { return 0 };` |
| `$raf->Seek($pos, 0)`, `$raf->Tell()`, `$raf->ReadLine($s)` | `raf.seek(pos, 0)`, `raf.tell()`, `raf.read_line()` |
| `Get16u(\$data, $pos)`, `Set32u($n)` | `get16u(&data, pos)`, `set32(n)` |
| `SetByteOrder('MM')`, `GetByteOrder()` | `set_byte_order("MM")`, `byte_order()` |
| `ReadValue(\$data, $pos, $fmt, $count, $size)` | `read_value(&data, pos, fmt, Some(count), Some(size))` |
| `substr($data, $pos, $len)` | `data.substr(pos, len)` |
| `unpack('N2', $data)`, `pack('n', $x)` | `unpack("N2", &data)`, `pack("n", &[x.into()])` |
| `sprintf('%.2f', $x)` | `psprintf!("%.2f", x)`; `format!` for simple cases |
| `$s =~ /^(\w+)/i` | `rx!(r"^(\w+)"; "i").captures(&s)` |
| `$s =~ s/ +$//` | `rx!(r" +$").replace(&s, \|_\| "".into())` |
| `$s =~ tr/a-z//dc` | `tr::keep(&s, b"a-z")` |
| `Compress::Zlib::inflateInit()`, `deflateInit()` | `zlib::inflate(&data, Wrap::Zlib)`, `zlib::Inflate` (in parts), `zlib::deflate(&data)` |
| `my %lookup = (...)` in `Foo.pm` | `pdata!("Foo.pm/lookup").lookup(key)` |
| `$val + 0`, `$val == 1`, `$val eq 'x'`, `if ($val)` | `num::add(..)`, `val.to_int() == 1`, `val.str_eq("x")`, `val.truthy()` |
| `undef`, `defined $x` | `Sv::Undef` or `None`; `x.is_defined()` |
| `eval { ... }` around code that may `die` | functions that can fail return `Result<_, PStr>` |
| `eval { ... }` around code of the user | `perl::catch_death`; without it, an error in this code ends the program |
| `local $$et{X} = ...` | save the old value and restore it |

Things that are easy to get wrong:

- `if ($x)` is false for `undef`, `""`, `0` and `"0"`, but true for `"0.0"` and `" "`.
- `$x || $y` and `defined $x ? $x : $y` are different if `$x` is 0 or empty.
- `$` in a regular expression also matches before a newline at the end. `.` doesn't match
  a newline.
- `substr` with a position outside the string gives `undef`, and `length(undef)` is `undef`.
- Numbers read by `unpack` or `Get32u` are integers, but a division gives a floating
  point number. Integers above 2^64 turn into floating point.
- `keys %hash` has no defined order. If the order is visible, ExifTool sorts.
- A list assigned in scalar context gives the number of items, `return` without a value
  gives an empty list, and `return undef` in list context gives one undefined item.
- `last`, `next` and `return` inside `if` and `foreach` blocks. Nested loops may need
  labels.

## Testing

`cargo xtask conform` needs a copy of the ExifTool version being ported, in
`target/exiftool` or the directory given by `EXIFTOOL_DIR`.

```sh
cargo xtask conform -f PNG --show          # files with PNG in their name, with differences
cargo xtask conform -s verbose3 -f .png    # one option set
cargo xtask conform -c                     # the cases in tests/conformance/cases
cargo xtask ledger -v PNG.pm               # what is missing
```

To see both outputs for something that isn't in the tests, run `exiftool` and
`target/debug/exifx` with the same arguments. [TESTING.md](TESTING.md) describes the other tests.

## Moving to a new version of ExifTool

1. Get the new version, and run `cargo xtask extract`. This updates all tables. Run
   `tools/manual.pl DIR` for the manual, `tools/prototypes.pl DIR` for the prototypes of the
   functions (`crates/exifx/src/perl/prototypes.txt`), and copy `arg_files`, `config_files` and
   `fmt_files`.
2. Compare the subroutines of the two versions (`git diff 13.70 13.71 -- lib exiftool` in the
   ExifTool repository) and port the changes.
3. Update `EXIFTOOL_VERSION` in `crates/exifx/src/lib.rs`.
4. Run the conformance tests.
