# Changing tags in TIFF files

### change-tags
exiftool -o a.tif -Artist='A. Nonymous' -Orientation#=3 -XResolution=300 $IMAGES/ExifTool.tif
exiftool -o b.tif -v2 -ImageDescription='a longer description than before' -Software= $IMAGES/ExifTool.tif
exiftool -o c.tif -v3 -all:Copyright='(C)' -ExifIFD:DateTimeOriginal='2020:01:02 03:04:05' $IMAGES/ExifTool.tif

### add-directories
exiftool -o a.tif -ExifIFD:FNumber=2.8 -GPSLatitude=12.5 -GPSLatitudeRef=S -InteropIndex=R98 $IMAGES/GeoTiff.tif
exiftool -a -G1 -s a.tif | grep -v 'File.*Date'
exiftool -o b.tif -v2 -ExifIFD:all= -GPS:all= a.tif
exiftool -o c.tif -v2 -InteropIFD:all= -IFD0:Make=x a.tif
exiftool -o d.tif -exif:all= a.tif
exiftool -o e.tif -all= a.tif
exiftool -o f.tif -IFD0:all= a.tif

### thumbnail
printf '\377\330\377\333\000\004\000\001\377\331' > thumb.jpg
exiftool -o a.tif '-ThumbnailImage<=thumb.jpg' $IMAGES/GeoTiff.tif
exiftool -o b.jpg -v2 '-ThumbnailImage<=thumb.jpg' $IMAGES/Writer.jpg
exiftool -o c.jpg -v2 -ThumbnailImage= b.jpg
exiftool -o d.jpg -IFD1:all= b.jpg
exiftool -o e.jpg -IFD1:XResolution=100 -IFD1:Compression= b.jpg

### copy-all
exiftool -o a.tif -tagsfromfile $IMAGES/Canon.jpg -all:all $IMAGES/GeoTiff.tif
exiftool -o b.tif -tagsfromfile @ -all:all -Software=x $IMAGES/ExifTool.tif
exiftool -o c.tif -all= -tagsfromfile @ -all:all -unsafe $IMAGES/ExifTool.tif
exiftool -o d.tif -tagsfromfile $IMAGES/ExifTool.jpg -exif:all -xmp -iptc $IMAGES/GeoTiff.tif
exiftool -o e.exif -tagsfromfile $IMAGES/ExifTool.jpg -exif:all

### force-write
exiftool -o a.tif -ForceWrite=EXIF $IMAGES/ExifTool.tif
exiftool -o b.jpg -ForceWrite=EXIF $IMAGES/Canon.jpg
exiftool -o c.jpg -ForceWrite=FixBase -v $IMAGES/Casio2.jpg
exiftool -o d.jpg -ForceWrite=all $IMAGES/Nikon.jpg

### pages
perl $TOOLS/tiff.pl a.tif 'MM
ifd IFD0 next=IFD1
0x100 int16u 4
0x101 int16u 2
0x103 int16u 1
0x111 int32u @one @one+4
0x117 int32u 4 4
0x131 string first
0x14a int32u @SubIFD @SubIFD1
ifd IFD1 next=IFD2
0x100 int16u 4
0x101 int16u 2
0x111 int32u @two
0x117 int16u 8
0x131 string second
ifd IFD2
0x100 int16u 4
0x101 int16u 2
0x10d string "the third page"
0x144 int32u @three @three+3
0x145 int32u 3 5
ifd SubIFD
0xfe int32u 1
0x111 int32u @four
0x117 int32u #four
ifd SubIFD1
0xfe int32u 1
0x111 int32u @five
0x117 int32u #five
data one 11112222
data two 22222222
data three 33333333
data four 4 x7
data five 5 x9'
exiftool -o b.tif -IFD0:Software=x a.tif
exiftool -o c.tif -v3 -IFD2:DocumentName=page -IFD1:Software= a.tif
exiftool -o d.tif -SubIFD:Software=sub -SubIFD1:Make=sub1 a.tif
exiftool -o e.tif -IFD1:all= a.tif
exiftool -o f.tif -m -v -IFD1:all= a.tif
exiftool -o g.tif -IFD2:all= -m a.tif
exiftool -o h.tif -SubIFD1:all= -v a.tif
exiftool -o i.tif -SubIFD:all= -m a.tif
exiftool -o j.tif -all:Software=all a.tif
exiftool -o k.tif -m -all= -tagsfromfile @ -all:all a.tif
exiftool -a -G1 -s -ee k.tif | grep -v 'File.*Date'

### big-tiff
exiftool -o a.btf -Artist=me $IMAGES/BigTIFF.btf
exiftool -o b.btf -all= $IMAGES/BigTIFF.btf
exiftool -o a.tif -tagsfromfile $IMAGES/BigTIFF.btf -all:all $IMAGES/GeoTiff.tif

### big-tiff-odd-values
# a huge number of entries, offsets that are negative or not a number, and texts with any bytes
perl $TOOLS/tiff.pl a.btf 'MM
big
ifd IFD0 count=0x8000000000000000
0x10f string Make'
exiftool -v -a -G1 -s -Make -Warning a.btf | grep -v 'File.*Date'
perl $TOOLS/tiff.pl b.btf 'II
big
ifd IFD0 next=IFD1
0x100 int64u 4
0x10e unicode 0x4d 0xfc
0x10f utf8 hex:4dc3bc6cc3bc00
0x110 utf8 hex:4dfc6cff206c6f6e676572207468616e2065696768742062797465732100
0x8769 rational64u 330/0
0x8825 int64s -1
ifd IFD1
0x131 string "a software with a long name"
0x14a ifd64 @Sub
ifd Sub
0x10f string "in a SubIFD"'
exiftool -a -G1 -s b.btf | grep -v 'File.*Date'
exiftool -v3 -U b.btf | grep -v 'File.*Date'
exiftool -htmlDump b.btf
exiftool -v3 -api LargeFileSupport=0 b.btf | grep -v 'File.*Date'
exiftool -o c.btf -Artist=me -GPSLatitude=12 b.btf

### thumbnail-tiff-odd-values
# reduced-resolution images: ThumbnailTIFF and PreviewTIFF are only made of proper numbers
perl $TOOLS/tiff.pl a.tif 'II
ifd IFD0 next=IFD1
0xfe int32u 1
0x100 int16u 4
0x101 int16u 4 0
0x102 int16u 8
0x103 int16u 1
0x106 int16u 1
0x111 int32u @one
0x115 int16u 1
0x116 int16u 4
0x117 int32u 16
ifd IFD1 next=IFD2
0xfe int32u 1
0x100 int16u 4
0x101 int16u 4
0x102 int16u 8
0x103 int16u 1
0x106 int16u 1
0x111 int32u @one
0x115 int16u 1
0x116 string "4 rows"
0x117 int32u 16
ifd IFD2 next=IFD3
0xfe int32u 1
0x100 string "4 pixels"
0x101 int16u 4
0x102 int16u 8
0x103 int16u 1
0x106 int16u 1
0x111 int32u @one
0x115 int16u 1
0x116 int16u 4
0x117 int32u 16
ifd IFD3
0xfe int32u 1
0x100 int16u 4
0x101 int16u 4
0x102 int16u 8
0x103 int16u 1
0x106 int16u 1
0x111 int32u @one
0x115 int16u 1
0x116 int16u 4
0x117 int32u 16
data one abcdefghijklmnop'
exiftool -a -G1 -s -ThumbnailTIFF -PreviewTIFF -Warning a.tif
exiftool -b -ThumbnailTIFF a.tif > thumbnail.tif
exiftool -b -PreviewTIFF a.tif > preview.tif
# (an empty SubfileType gives only one warning)
perl $TOOLS/tiff.pl b.tif 'II
ifd IFD0
0xfe string ""
0x100 int16u 4
0x101 int16u 4
0x102 int16u 8
0x103 int16u 1
0x106 int16u 1
0x111 int32u @one
0x115 int16u 1
0x116 int16u 4
0x117 int32u 16
data one abcdefghijklmnop'
exiftool -a -G1 -s b.tif | grep -v 'File.*Date'
