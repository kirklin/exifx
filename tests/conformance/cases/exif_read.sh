# Rare branches of the code that reads EXIF data. These files are made by tiff.pl.

### names-of-private-data
# The names of the records in DNGPrivateData can have any bytes.
perl $TOOLS/tiff.pl a.dng 'II
ifd IFD0
0x10f string x
0xc612 int8u 1 4 0 0
0xc634 undef hex:41646f6265004352fffe0000000464617461e5205b28000000026162
0xc6f8 string name'
exiftool -htmlDump -U a.dng > a.html
exiftool -v3 -U a.dng | grep -v 'File.*Date'
