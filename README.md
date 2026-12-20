# exifx

Read, write and edit meta information in image, audio, video and document files.

exifx is a port of [ExifTool](https://exiftool.org/) by Phil Harvey to Rust. It has the same
tags, the same options and the same output, in one program that needs no Perl.

exifx corresponds to ExifTool 13.69. It is under construction: `cargo xtask ledger` shows
what has been ported, and `cargo xtask conform` compares its output with that of ExifTool.

## Development

- [How exifx is built](docs/ARCHITECTURE.md)
- [Porting code from ExifTool](docs/PORTING.md)

## License

[GPL-3.0-or-later](LICENSE). See [NOTICE](NOTICE) for the parts that come from ExifTool.
