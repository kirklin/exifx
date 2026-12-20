# Unusual and damaged IFDs. Most of these files are made by tiff.pl.

### conversions
exiftool -o a.jpg -OffsetTime=+1:00 -OffsetTimeOriginal=-0530 -OffsetTimeDigitized=Z $IMAGES/Writer.jpg
exiftool -o b.jpg -OffsetTime=xx -CFAPattern='[Red,Green][Green,Blue]' -LensInfo='18-55mm f/3.5-5.6' $IMAGES/Writer.jpg
exiftool -o c.jpg -CFAPattern='[Red,Green][Green]' -CFAPattern='[Red,Pink]' -LensInfo=xx $IMAGES/Writer.jpg
exiftool -o d.jpg -UserComment='Größe' -ExifUnicodeByteOrder=II $IMAGES/Writer.jpg
exiftool -o e.jpg -UserComment='Größe' -charset exif=latin -Artist='Müller' -XPTitle='Größe' $IMAGES/Writer.jpg
exiftool -o f.jpg -charset exif=cp1250 -Artist='Müller, Žižka' -IFD0:Software='' -UserComment= $IMAGES/Writer.jpg
exiftool -a -G1 -s -EXIF:all a.jpg b.jpg c.jpg d.jpg e.jpg f.jpg

### unsorted
perl $TOOLS/tiff.pl a.tif 'MM
ifd IFD0
0x100 int16u 4
0x101 int16u 2
0x131 string software
0x10f string "a make"
0x111 int32u @one
0x117 int32u 1
0x110 string model
0x8825 int32u @GPS
0x8769 int32u @Exif
ifd Exif
0x9004 string 2020:01:01
0x829a rational64u 1/30
0x9000 undef 0220
0xa001 int16u 1
ifd GPS
2 rational64u 1 2 3
1 string N
0 int8u 2 3 0 0
data one x'
exiftool -o b.tif -Artist=x a.tif
exiftool -o c.tif -v2 -Model=y -ISO=100 -GPSLatitudeRef=S a.tif
exiftool -o d.tif -Software= -ExposureTime= -GPSLatitude= a.tif

### duplicates
perl $TOOLS/tiff.pl a.tif 'II
ifd IFD0
0x100 int16u 4
0x101 int16u 2
0x10f string "first"
0x10f string "second"
0x111 int32u @one
0x117 int32u 1
0x131 string soft
0x131 string ware
0xf000 string unknown
0xf000 string "unknown too"
data one x'
exiftool -o b.tif -Artist=x a.tif
exiftool -o c.tif -v2 -Make=y -Software= a.tif

### bad-pointers
perl $TOOLS/tiff.pl a.tif 'II
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x117 int32u 1
0x8769 int32u 100000
data one x'
exiftool -o b.tif -Artist=x a.tif
exiftool -o c.tif -m -Artist=x a.tif
perl $TOOLS/tiff.pl d.tif 'II
ifd IFD0 next=Other
0x100 int16u 4
0x111 int32u @one
0x117 int32u 1
data one x
ifd Other count=100
0x10f string x'
exiftool -o e.tif -Artist=x d.tif
exiftool -o f.tif -m -v2 -Artist=x d.tif
printf 'II*\000\000\020\000\000' > g.tif
exiftool -o h.tif -Artist=x g.tif
printf 'II*\000\010\000\000\000\020\000aaaa' > i.tif
exiftool -o j.tif -Artist=x i.tif
printf 'II*\000\010\000\000\000\020\000aaaaaaaaaaaaaaaaaaa' > k.tif
exiftool -o l.tif -m -Artist=x k.tif

### bad-pointers-jpeg
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string Canon
0x8769 int32u 10000'
exiftool -o b.jpg -Artist=x a.jpg
exiftool -o c.jpg -m -v2 -ISO=100 a.jpg
exiftool -o d.jpg -all= -tagsfromfile @ -all:all -unsafe -icc_profile a.jpg
perl $TOOLS/tiff.pl e.jpg 'II
jpeg
ifd IFD0 next=IFD1
0x10f string Canon
ifd IFD1 count=5
0x103 int16u 6
0x11a rational64u 72/1'
exiftool -o f.jpg -Artist=x e.jpg
exiftool -o g.jpg -m -Artist=x e.jpg
exiftool -o h.jpg -m -v2 -IFD1:YResolution=72 e.jpg
perl $TOOLS/tiff.pl i.jpg 'II
jpeg
ifd IFD0
0x10f string Canon
0x8769 int32u @Exif
ifd Exif count=30
0x9000 undef 0220'
exiftool -o j.jpg -Artist=x i.jpg
exiftool -o k.jpg -m -Artist=x i.jpg
exiftool -o l.jpg -exif:all= -Artist=x i.jpg
perl $TOOLS/tiff.pl m.jpg 'II
jpeg
ifd IFD0 next=IFD1
0x10f string Canon
hex IFD1 05'
exiftool -o n.jpg -Artist=x m.jpg
exiftool -o o.jpg -m -Artist=x m.jpg
printf '\377\330\377\341\000\020Exif\000\000II*\000\100\000\000\000\377\331' > p.jpg
exiftool -o q.jpg -Artist=x p.jpg
exiftool -o r.jpg -m -Artist=x p.jpg

### bad-formats
perl $TOOLS/tiff.pl a.tif 'II
ifd IFD0
0x100 int16u 4
0 0[0]
0x101 int16u 2
0x111 int32u @one
0x117 int32u 1
0 0[0]
0 0[0]
data one x'
exiftool -o b.tif -Artist=x a.tif
exiftool -o c.tif -m -Artist=x a.tif
perl $TOOLS/tiff.pl d.tif 'II
ifd IFD0
0x100 int16u 4
0x101 int16u 2
0x111 int32u @one
0x117 int32u 1
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0220
0x9209 99[1] 5
data one x'
exiftool -o e.tif -Artist=x d.tif
exiftool -o f.tif -m -Artist=x d.tif
perl $TOOLS/tiff.pl g.tif 'II
ifd IFD0
0x100 int16u 4
0x131 utf8 "Sömething"
0x13b utf8 "Müller"
0x111 int32u @one
0x117 int32u 1
data one x'
exiftool -o h.tif -Artist=x g.tif
exiftool -o i.tif -v2 -Software='Grün' g.tif
exiftool -o j.tif -charset exif=latin -Artist='Grün' g.tif
perl $TOOLS/tiff.pl k.tif 'II
ifd IFD0
0x100 int16u 4
0x102 13 8
0x111 int32u @one
0x117 int32u 1
data one x'
exiftool -o l.tif -Artist=x k.tif
exiftool -o m.tif -m -Artist=x k.tif
perl $TOOLS/tiff.pl n.tif 'II
ifd IFD0
0x100 int16u 4
0x111 string xyzzy
0x117 int32u 1
0x14a string xyz
data one x'
exiftool -o o.tif -Artist=x n.tif
exiftool -o p.tif -m -Artist=x n.tif

### bad-values
perl $TOOLS/tiff.pl a.tif 'MM
ifd IFD0
0x100 int16u 4
0x10e !string[10] 2
0x10f !string[10] @IFD0+4
0x111 int32u @one
0x117 int32u 1
0x131 string software
data one x'
exiftool -o b.tif -Artist=x a.tif
exiftool -o c.tif -m -Artist=x a.tif
perl $TOOLS/tiff.pl d.tif 'MM
ifd IFD0
0x100 int16u 4
0x110 !string[10] 5000
0x111 int32u @one
0x117 int32u 1
0xf123 !string[10] 5000
data one x'
exiftool -o e.tif -Artist=x d.tif
exiftool -o f.tif -m -Artist=x d.tif
exiftool -o g.tif -m -Model=x a.tif
perl $TOOLS/tiff.pl h.jpg 'MM
jpeg
ifd IFD0
0x10e !string[10] 2
0x10f !string[10] @IFD0+4
0x131 string software'
exiftool -o i.jpg -Artist=x h.jpg
exiftool -o j.jpg -m -Artist=x h.jpg
exiftool -o k.jpg -all= -tagsfromfile @ -all:all -unsafe h.jpg
perl $TOOLS/tiff.pl l.jpg 'MM
jpeg
ifd IFD0
0x110 !string[10] 5000
0x131 string software
0xf123 !string[10] 5000'
exiftool -o m.jpg -Artist=x l.jpg
exiftool -o n.jpg -m -Artist=x l.jpg
exiftool -o o.jpg -all= -tagsfromfile @ -all:all -unsafe l.jpg

### loops
perl $TOOLS/tiff.pl a.tif 'MM
ifd IFD0 next=IFD1
0x100 int16u 4
0x111 int32u @one
0x117 int32u 1
ifd IFD1 next=IFD0
0x100 int16u 4
data one x'
exiftool -o b.tif -Artist=x a.tif
exiftool -o c.tif -m -Artist=x a.tif
perl $TOOLS/tiff.pl d.tif 'MM
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x117 int32u 1
0x14a int32u @Sub
ifd Sub next=Bad
0x100 int16u 4
ifd Bad
0x101 int16u 2
0x100 int16u 4
data one x'
exiftool -o e.tif -Artist=x d.tif
exiftool -o f.tif -m -Artist=x d.tif
perl $TOOLS/tiff.pl g.jpg 'MM
jpeg
ifd IFD0 next=IFD1
0x10f string Canon
0x14a int32u @Sub
0x8769 int32u @Exif
ifd IFD1 next=IFD1
0x100 int16u 4
ifd Exif next=IFD0
0x9000 undef 0220
0x8769 int32u @Exif
ifd Sub next=Bad
0x100 int16u 4
ifd Bad
0x101 int16u 2
0x100 int16u 4'
exiftool -o h.jpg -Artist=x g.jpg
exiftool -o i.jpg -m -v -Artist=x g.jpg

### image-size
perl $TOOLS/tiff.pl a.tif 'MM
ifd IFD0 next=IFD1
0x100 int16u 4
0x101 int16u 2
0x102 int16u 8
0x103 int16u 1
0x111 int32u @one
0x115 int16u 3
0x117 int32u 4
data one 1234
ifd IFD1
0x100 int16u 4
0x101 int16u 2
0x102 int16u 8 40 8
0x111 int32u @one
0x115 int16u 2
0x117 int32u #one'
exiftool -o b.tif -Artist=x a.tif
exiftool -o c.tif -m -Artist=x a.tif
perl $TOOLS/tiff.pl d.tif 'MM
ifd IFD0
0x100 int16u 4
0x101 int16u 2
0x102 int16u 8 8
0x111 int32u @one
0x115 int16u 5000
0x117 int32u #one
data one 12345678901234567890'
exiftool -o e.tif -Artist=x d.tif
exiftool -o f.tif -m -Artist=x d.tif
perl $TOOLS/tiff.pl g.jpg 'MM
jpeg
ifd IFD0 next=IFD1
0x100 int16u 4
0x101 int16u 2
0x102 int16u 8
0x111 int32u @one
0x115 int16u 3
0x117 int32u 4
ifd IFD1
0x100 int16u 4
0x101 int16u 2
0x102 int16u 8
0x111 int32u @one
0x115 int16u 5000
0x117 int32u 4
data one 1234'
exiftool -o h.jpg -Artist=x g.jpg
exiftool -o i.jpg -m -Artist=x g.jpg

### strips
perl $TOOLS/tiff.pl a.tif 'MM
ifd IFD0 next=IFD1
0x100 int16u 4
0x101 int16u 2
0x111 int16u @one @two @three
0x117 int16u #one #two #three
ifd IFD1 next=IFD2
0x100 int16u 4
0x101 int16u 2
0x144 int32u @two @three
0x145 int32u #two #three
0x201 int32u @thumb
0x202 int32u #thumb
ifd IFD2
0x100 int16u 4
0x111 int32u @three
0x117 int16u #three
data one a
data two bcd
raw 00000000
data three efghi
hex thumb ffd8ffdb0004000100ffd9'
exiftool -o b.tif -Artist=x a.tif
exiftool -o c.tif -v2 -IFD1:Artist=x a.tif

### bad-strips
perl $TOOLS/tiff.pl a.tif 'MM
ifd IFD0
0x100 int16u 4
0x111 int32u @one @two
0x117 int32u #one
data one a
data two bcd'
exiftool -o b.tif -Artist=x a.tif
perl $TOOLS/tiff.pl c.tif 'MM
ifd IFD0
0x111 int32u @one
0x117 int32u 4
0x144 int32u @two
0x145 int32u 1
data one a
data two bcd'
exiftool -o d.tif -Artist=x c.tif
perl $TOOLS/tiff.pl e.tif 'MM
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x117 int32u 1000
data one a'
exiftool -o f.tif -Artist=x e.tif
exiftool -o g.tif -m -Artist=x e.tif
perl $TOOLS/tiff.pl h.tif 'MM
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x144 int32u @one
data one a'
exiftool -o i.tif -Artist=x h.tif
perl $TOOLS/tiff.pl j.tif 'MM
ifd IFD0
0x100 int16u 4
0x111 int32u @one
data one a'
exiftool -o k.tif -Artist=x j.tif
exiftool -o l.tif -m -Artist=x j.tif
perl $TOOLS/tiff.pl m.tif 'MM
ifd IFD0
0x100 int16u 4
0x111 int8u 1
0x117 int32u 1
0x144 int32u[0] 0
0x145 int32u[0] 0'
# (Perl warns about calculating with empty values here)
exiftool -o n.tif -Artist=x m.tif 2>&1 | grep -v "isn't numeric"
exiftool -o o.tif -m -Artist=x m.tif 2>&1 | grep -v "isn't numeric"

### many-directories
perl $TOOLS/tiff.pl a.tif 'II
ifd IFD0 next=IFD1
0x100 int16u 4
0x111 int32u @one
0x117 int32u 1
0x14a int32u @Sub @Sub1 @Sub2
0x190 int32u @Global
0x8769 int32u @Exif
0x8825 int32u @GPS
ifd Sub next=SubNext
0xfe int32u 1
0x111 int32u @sub
0x117 int32u #sub
ifd SubNext
0xfe int32u 2
0x111 int32u @next
0x117 int32u #next
ifd Sub1
0xfe int32u 1
0x201 int32u @thumb
0x202 int32u #thumb
0x8769 int32u @Exif1
ifd Exif1
0x9000 undef 0100
ifd Sub2
0xfe int32u 1
0x131 string software
0x111 int32u @tail
0x117 int32u #tail
0x14a int32u @SubSub
ifd SubSub
0xfe int32u 1
0x111 int32u @sub
0x117 int32u #sub
ifd Global
0x191 int32u 0
0x192 int32u 0
ifd Exif
0x9000 undef 0220
0xa005 int32u @Interop
ifd Interop
1 string R98
2 undef 0100
ifd GPS
0 int8u 2 3 0 0
ifd IFD1
0x103 int16u 6
0x201 int32u @thumb
0x202 int32u #thumb
data one x
data sub "sub image"
data next "image of the next directory"
data tail "the end"
hex thumb ffd8ffdb0004000100ffd9'
exiftool -o b.tif -Artist=x a.tif
exiftool -o c.tif -v2 -SubIFD2:Software= -ExifIFD:ISO=100 -SubIFD:Make=make -SubIFD1:Make=make1 a.tif
exiftool -o d.tif -m -v -SubIFD1:all= -SubIFD2:all= -IFD1:all= a.tif
exiftool -o e.tif -SubIFD:SubfileType=0 -SubIFD2:Software=x -InteropIFD:all= -GlobParamIFD:all= a.tif
exiftool -o f.tif -all= -tagsfromfile @ -all:all -unsafe a.tif
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o g.tif -v2 '-ThumbnailImage<=p.jpg' a.tif
exiftool -o h.tif -v2 '-SubIFD1:PreviewImage<=p.jpg' '-JpgFromRaw<=p.jpg' a.tif

### bad-thumbnails
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0 next=IFD1
0x10f string Canon
ifd IFD1
0x103 int16u 6
0x201 int32u @thumb
0x202 int32u 20
hex thumb ffd8ffdb0004000100ffd9'
exiftool -o b.jpg -Artist=x a.jpg
exiftool -o c.jpg -v2 '-ThumbnailImage<=p.jpg' a.jpg
exiftool -o d.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg
perl $TOOLS/tiff.pl e.jpg 'II
jpeg
ifd IFD0 next=IFD1
0x10f string Canon
ifd IFD1
0x103 int16u 6
0x201 int32u @thumb @thumb
0x202 int16u 4 4
hex thumb ffd8ffdb0004000100ffd9'
exiftool -o f.jpg -Artist=x e.jpg
exiftool -o g.jpg -v2 '-ThumbnailImage<=p.jpg' e.jpg
perl $TOOLS/tiff.pl h.jpg 'II
jpeg
ifd IFD0 next=IFD1
0x10f string Canon
ifd IFD1
0x103 int16u 6
0x201 int32u @thumb
0x202 int16u 4
hex thumb ffd8ffdb0004000100ffd9'
exiftool -o i.jpg -Artist=x h.jpg
exiftool -o j.jpg -v2 '-ThumbnailImage<=p.jpg' h.jpg
perl $TOOLS/tiff.pl k.jpg 'II
jpeg
ifd IFD0 next=IFD1
0x10f string Canon
ifd IFD1
0x103 int16u 6
0x201 int32u 5000
0x202 int32u 10'
exiftool -o l.jpg -Artist=x k.jpg
exiftool -o m.jpg -m -Artist=x k.jpg
exiftool -o n.jpg -v2 -ThumbnailImage= k.jpg
exiftool -o o.jpg -v2 '-ThumbnailImage<=p.jpg' k.jpg

### maker-note-count
# A wrong number of entries is corrected in the data, so the EXIF block and copies are correct
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string Canon
0x110 string "Canon EOS 10D"
0x8769 int32u @ExifIFD
ifd ExifIFD
0x927c !undef[38] @maker
ifd maker next=none count=40
0x10 int32u 0x80000001
0x15 int32u 0x90000000
0xc int32u 1234567'
exiftool -a -G1 -s -b -MakerNotes a.jpg | od -An -tx1
exiftool -exif -b a.jpg | od -An -tx1
exiftool -a -G1 -s -warning -MakerNotes:all a.jpg
exiftool -o b.jpg -tagsFromFile a.jpg -MakerNotes -Make -Model $IMAGES/Writer.jpg
exiftool -htmlDump a.jpg

### short-values
# Values that are too short or too small for their conversions
perl $TOOLS/tiff.pl a.tif 'II
ifd IFD0
0x829a rational64u 1/300
0x829d double 1e-300
0x8827 int16u 100
0x8649 undef hex:3842494d040900000000001000000001000000020000000300000004'
exiftool -a -G1 -s -Photoshop:all -Composite:all -warning a.tif
exiftool -v2 a.tif | grep -v 'File.*Date = '
exiftool -b -PhotoshopBGRThumbnail a.tif

### invalid-text-in-dump
perl $TOOLS/tiff.pl a.tif 'MM
ifd IFD0
0x10e utf8 hex:41ffc3a9e942
0x10f string hex:41ffc3a9e94200
0x131 undef hex:80
0xf000 utf8 hex:c3a9c3'
exiftool -htmlDump a.tif
