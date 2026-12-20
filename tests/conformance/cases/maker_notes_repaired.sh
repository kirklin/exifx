# Damaged maker notes that ExifTool repairs in memory. The change is also in the EXIF block that is
# extracted or copied as a whole, and in the HTML dump.

### entry-count-of-text
# text in the place of an IFD: the number of entries is changed to what fits into the data
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string DJI
0x110 string ZH20N
0x8769 int32u @ExifIFD
ifd ExifIFD
0x9000 undef 0232
0x927c undef "[sensor_id:4WYAJBB02AA038-----------------]"'
exiftool -a -G1 -s -Make -Warning a.jpg
exiftool -b -EXIF a.jpg > exif.bin
exiftool -b -MakerNotes a.jpg > notes.bin
exiftool -htmlDump a.jpg > dump.html
exiftool -o b.jpg -tagsFromFile a.jpg -EXIF $IMAGES/Writer.jpg
exiftool -o c.jpg -tagsFromFile a.jpg -MakerNotes $IMAGES/Writer.jpg

### padding-after-entry-count
# two more bytes after the number of entries
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string RICOH
0x110 string "RICOH WG-M1"
0x8769 int32u @ExifIFD
ifd ExifIFD
0x9000 undef 0232
0x927c undef hex:5249434f480001000200000004010400010000006400000007020200040000006162630000000000'
exiftool -a -G1 -s -u -Ricoh:all -Warning a.jpg
exiftool -b -EXIF a.jpg > exif.bin
exiftool -b -MakerNotes a.jpg > notes.bin
exiftool -htmlDump a.jpg > dump.html
exiftool -o b.jpg -tagsFromFile a.jpg -EXIF $IMAGES/Writer.jpg
