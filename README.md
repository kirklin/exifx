# exifx

Read, write and edit meta information in image, audio, video and document files.

exifx is a port of [ExifTool](https://exiftool.org/) by Phil Harvey to Rust. It has the same
tags, the same options and the same output, in one program that needs no Perl.

exifx corresponds to ExifTool 13.69. It is under construction: `cargo xtask ledger` shows
what has been ported, and `cargo xtask conform` compares its output with that of ExifTool.

## Documentation

The [manual](docs/exifx.pod) describes all options, with many examples. It is also what
`exifx` shows when it is run without a file name. The directories `arg_files`, `config_files`
and `fmt_files` have files that can be used with the options `-@`, `-config` and `-p`.

The pages of [exiftool.org](https://exiftool.org/) about tag names, geotagging, structured
information and so on are valid for exifx too.

## Development

- [How exifx is built](docs/ARCHITECTURE.md)
- [Porting code from ExifTool](docs/PORTING.md)

## License

[GPL-3.0-or-later](LICENSE). See [NOTICE](NOTICE) for the parts that come from ExifTool.
