# Rare branches of the code that writes EXIF data. Most of these files are made by tiff.pl.

### out-of-order
perl $TOOLS/tiff.pl a.tif 'MM
ifd IFD0
0x131 string software
0x100 int16u 4
0x10f string first
0x111 int32u @one
0x10f string second
0x117 int32u 1
0 int16u 5
data one x'
exiftool -o b.tif -Artist=x a.tif
exiftool -o c.tif -v2 -Make=x a.tif
perl $TOOLS/tiff.pl d.tif 'MM
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x117 int32u 1
0xf000 string x
0 int16u 5
data one x'
exiftool -o e.tif -Artist=x d.tif

### nikon-out-of-order
perl $TOOLS/tiff.pl a.jpg 'MM
jpeg
ifd IFD0
0x10f string "NIKON CORPORATION"
0x110 string "NIKON D1"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0210
0x927c !undef[@end-@Nikon] @Nikon
ifd Nikon
0x1 undef 0200
0x4 string "FINE   "
0x84 rational64u 24 85 2.8 4
0x2 int16s 0 200
0xe0e string "old text"
0x80 string AUTO
0xe09 string 1.0
0x3 string COLOR
hex end'
exiftool -o b.jpg -v2 -NikonCaptureVersion='a new version' -Nikon:Quality=RAW a.jpg
exiftool -o c.jpg -v2 -Nikon:ColorMode=MODE1 -NikonCaptureVersion= -Nikon:Lens= a.jpg
exiftool -o d.jpg -v2 -NikonCaptureData= -NikonCaptureOffsets=x a.jpg

### nikon-bad-preview
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string "NIKON CORPORATION"
0x110 string "NIKON D70"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0210
0x927c !undef[@end-@Head] @Head
hex Head 4e696b6f6e00 02100000
hex Tiff 49492a0008000000
ifd Nikon base=@Tiff
0x1 undef 0210
0x4 string "FINE   "
0x11 int32u @Preview-@Tiff
0xe10 int32u @Scan-@Tiff
ifd Preview base=@Tiff
0x103 int16u 6
0x201 77 5
ifd Scan base=@Tiff count=50
0x2 string "a film"
hex end'
exiftool -v3 a.jpg | grep -v 'File.*Date'
exiftool -o b.jpg -v2 -Nikon:Quality=RAW a.jpg
exiftool -o c.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg
sed 's/NIKON D70/NIKON D71/' a.jpg > d.jpg
exiftool -o e.jpg -m -Nikon:Quality=RAW d.jpg
perl $TOOLS/tiff.pl f.jpg 'II
jpeg
ifd IFD0
0x10f string "NIKON CORPORATION"
0x110 string "NIKON D70"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0210
0x927c !undef[@end-@Head] @Head
hex Head 4e696b6f6e00 02100000
hex Tiff 49492a0008000000
ifd Nikon base=@Tiff
0x1 undef 0210
0x4 string "FINE   "
0x11 int32u 50000
hex end'
exiftool -o g.jpg -v2 -Nikon:Quality=RAW f.jpg

### nikon-preview
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string "NIKON CORPORATION"
0x110 string "NIKON D70"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0210
0x927c !undef[@end-@Head] @Head
hex Head 4e696b6f6e00 02100000
hex Tiff 49492a0008000000
ifd Nikon base=@Tiff
0x1 undef 0210
0x4 string "FINE   "
0x11 int32u @Preview-@Tiff
0x1d string 12345
ifd Preview base=@Tiff
0x103 int16u 6
0x201 int32u @preview-@Tiff
0x202 int32u #preview
hex preview ffd8ffdb0004000100000000ffd9
hex end'
exiftool -o b.jpg -v2 -Nikon:Quality=RAW a.jpg
exiftool -o c.jpg -v2 '-PreviewImage<=p.jpg' a.jpg
exiftool -o d.jpg -v2 -PreviewImage= a.jpg
exiftool -o e.jpg -tagsfromfile a.jpg -all:all -unsafe $IMAGES/Writer.jpg
exiftool -o f.jpg -tagsfromfile a.jpg -makernotes -exif:all $IMAGES/Writer.jpg
exiftool -o g.jpg -exif:all= -tagsfromfile @ -makernotes -exif:all a.jpg
exiftool -b -MakerNoteNikon a.jpg | cksum
exiftool -a -G1 -s -b -PreviewImage a.jpg b.jpg c.jpg d.jpg e.jpg f.jpg g.jpg | cksum

### preview-in-trailer
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string SONY
0x110 string DSLR-A700
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 534f4e592044534320000000
ifd Sony
0xb000 int8u 0 0 0 2
0x2001 !undef[#preview] @preview
0xb020 string Standard
hex end
trailer
hex preview 00ffffffd8ffdb000400010000000000ffd9'
exiftool -v3 a.jpg | grep -v 'File.*Date'
exiftool -o b.jpg -v2 -Artist=x a.jpg
exiftool -o c.jpg -v2 -PreviewImage= a.jpg
exiftool -o d.jpg -trailer:all= a.jpg
exiftool -o e.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg
sed 's/Standard/STANDARD/' a.jpg | perl -pe 's/\x00\xff\xff\xff\xd8\xff\xdb/ABCDEFG/' > f.jpg
exiftool -o g.jpg -v2 -Artist=x f.jpg
perl $TOOLS/tiff.pl h.jpg 'II
jpeg
ifd IFD0
0x10f string "PENTAX Corporation"
0x110 string "PENTAX K10D"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 414f43004d4d
ifd Pentax order=MM
0x1 int16u 1
0x2 int16u 640 480
0x3 int32u #preview
0x4 int32u @preview
0x5 int32u 76830
hex end
trailer
hex preview ffd8ffdb000400010000000000ffd9'
exiftool -o i.jpg -v2 -Artist=x h.jpg
exiftool -o j.jpg -v2 '-PreviewImage<=p.jpg' h.jpg
exiftool -o k.jpg -all= -tagsfromfile @ -all:all -unsafe h.jpg
exiftool -a -G1 -s -b -PreviewImage a.jpg b.jpg c.jpg d.jpg e.jpg f.jpg g.jpg h.jpg i.jpg j.jpg k.jpg | cksum

### preview-inside
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string "Leica Camera AG"
0x110 string S2
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 4c454943410002ff
ifd Leica
0x300 !undef[#preview] @preview-@Head
0x303 string "Summarit-S 1:2.5/70 CS"
0x304 int32u 1000
hex preview ffd8ffdb000400010000000000ffd9
hex end'
exiftool -v3 a.jpg | grep -v 'File.*Date'
exiftool -o b.jpg -v2 -Artist=x a.jpg
exiftool -o c.jpg -v2 '-PreviewImage<=p.jpg' a.jpg
exiftool -o d.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg
perl $TOOLS/tiff.pl e.jpg 'II
jpeg
ifd IFD0
0x10f string "PENTAX Corporation"
0x110 string "PENTAX K10D"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 414f43004d4d
ifd Pentax order=MM
0x1 int16u 1
0x2 int16u 640 480
0x3 int32u #preview
0x4 int32u @preview
0x5 int32u 76830
hex preview ffd8ffdb000400010000000000ffd9
hex end'
exiftool -o f.jpg -v2 -Artist=x e.jpg
exiftool -o g.jpg -v2 '-PreviewImage<=p.jpg' e.jpg
exiftool -o h.jpg -v2 -PreviewImage= e.jpg
exiftool -o i.jpg -all= -tagsfromfile @ -all:all -unsafe e.jpg
exiftool -a -G1 -s -b -PreviewImage a.jpg b.jpg c.jpg d.jpg e.jpg f.jpg g.jpg h.jpg i.jpg | cksum

### preview-in-webp
perl $TOOLS/tiff.pl a.webp 'II
webp
ifd IFD0
0x10f string SONY
0x110 string DSLR-A700
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 534f4e592044534320000000
ifd Sony
0xb000 int8u 0 0 0 2
0x2001 !undef[40] 5000
0xb020 string Standard
hex end'
exiftool -v3 a.webp | grep -v 'File.*Date'
exiftool -o b.webp -v2 -Artist=x a.webp
exiftool -v3 b.webp | grep -v 'File.*Date'

### conditional-tags
exiftool -o a.dng -v2 -DNGAdobeData= $IMAGES/DNG.dng
perl $TOOLS/tiff.pl b.dng 'MM
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x117 int32u 1
0x8769 int32u @Exif
0xc612 int8u 1 1 0 0
0xc634 undef hex:41646f62650000
ifd Exif
0x9000 undef 0221
0xc634 undef hex:41646f62650000
data one x'
exiftool -o c.dng -v2 -DNGAdobeData= b.dng
exiftool -o d.dng -v2 -IFD0:DNGAdobeData= b.dng
exiftool -o e.dng -v2 -DNGPrivateData= -DNGPentaxData= b.dng
exiftool -o f.dng -v2 -DNGAdobeData=xyz b.dng

### wrong-directory
perl $TOOLS/tiff.pl a.tif 'MM
ifd IFD0
0x100 int16u 4
0x10e string description
0x111 int32u @one
0x117 int32u 1
0x829a rational64u 1/30
0x8769 int32u @Exif
0x9003 string "2020:01:01 00:00:00"
ifd Exif
0x10e string "description in ExifIFD"
0x132 string "2020:01:01 00:00:00"
0x829a rational64u 1/30
0x9000 undef 0221
data one x'
exiftool -o b.tif -v2 -ImageDescription=x -ExposureTime=1/40 a.tif
exiftool -o c.tif -v2 -ImageDescription= -ExposureTime= a.tif
exiftool -o d.tif -v2 -IFD0:ExposureTime=1/40 -ExifIFD:ImageDescription=x a.tif
exiftool -o e.tif -v2 -ModifyDate+=1 -DateTimeOriginal+=1 a.tif
exiftool -o f.tif -v2 -ImageDescription-=description -ExposureTime-=1/50 a.tif
exiftool -o g.tif -v2 -wm w -ImageDescription=x -ExposureTime=1/40 a.tif

### formats
exiftool -o a.tif -XPTitle=title -GPSProcessingMethod=GPS -UserComment=comment -LensInfo='1 2 3 4' $IMAGES/GeoTiff.tif
exiftool -o b.tif -v2 -XPTitle='new title' -GPSProcessingMethod=MANUAL -UserComment='new comment' a.tif
exiftool -o c.tif -v2 -UserComment^= -Artist^= -XPTitle^= -GPSProcessingMethod^= a.tif
exiftool -o d.tif -v2 -tagsfromfile $IMAGES/ExifTool.tif -icc_profile -photoshop:all -iptc:all -xmp $IMAGES/GeoTiff.tif
exiftool -o e.tif -v2 -ICC_Profile:all= -Photoshop:all= -iptc:all= d.tif
perl $TOOLS/tiff.pl f.tif 'II
ifd IFD0
0x100 int32u 4
0x10e undef "a description"
0x111 int16u @one
0x112 int32u 1
0x117 int16u 1
0x11a int16u 72
0x8769 int32u @Exif
0x9c9b undef hex:41004200
ifd Exif
0x8827 int32u 100
0x9000 string 0221
0x9291 undef 123
data one x'
exiftool -o g.tif -v2 -ImageDescription=text -Orientation#=2 -XResolution=300 -ISO=200 -SubSecTimeOriginal=4 -XPTitle=x f.tif
exiftool -o h.tif -Artist=x f.tif

### long-values
perl -e 'print "0123456789" x 6550' > long
exiftool -o a.jpg '-Artist<=long' $IMAGES/Writer.jpg
exiftool -o b.jpg -v2 '-Artist<=long' '-Copyright<=long' $IMAGES/Writer.jpg
exiftool -o a.tif -v2 '-Artist<=long' '-Copyright<=long' $IMAGES/GeoTiff.tif
exiftool -o b.tif -v2 -Artist= -Copyright=x a.tif
exiftool -o c.jpg '-Artist<=long' $IMAGES/Canon.jpg
exiftool -o d.jpg '-UserComment<=long' -Artist=x $IMAGES/Nikon.jpg

### huge-values
perl $TOOLS/tiff.pl a.tif 'II
ifd IFD0 next=IFD1
0x100 int16u 4
0x111 int32u @one
0x117 int32u 1
0x131 !string[10000003] @big
0x14a int32u @Sub
0x8769 int32u @Exif
0xf000 !undef[10000001] @big
0xf001 !int32u[2500002] @big
ifd IFD1
0x131 !string[10000001] @big
0xf000 !undef[10000001] @big
ifd Sub
0xfe int32u 1
0x111 int32u @one
0x117 int32u 1
0xf000 !undef[10000001] @big
ifd Exif
0x9000 undef 0221
0xf000 !undef[10000001] @big
data one x
data big 12345678 x1250010'
exiftool -o b.tif -v2 -Artist=x a.tif
exiftool -o c.tif -v2 -Software=x a.tif
exiftool -o d.tif -v2 -Software= -IFD1:Software=y a.tif
exiftool -o e.tif -m -v2 -all= -tagsfromfile @ -all:all a.tif
exiftool -a -G1 -s b.tif c.tif d.tif e.tif | grep -v 'File.*Date'
for f in *.tif; do cksum $f; done
rm *.tif

### maker-note-types
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
for note in ffd8ffdb000400010000000000ffd9 4c5349310012345678 74657874206e6f746573 01f1020001000100010001000100010002000300 000102030405060708090a0b0c0d0e0f1011; do
perl $TOOLS/tiff.pl $note.jpg "MM
jpeg
ifd IFD0
0x10f string Unknown
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c undef hex:$note"
exiftool -a -G1 -s -ExifIFD:all -MakerNotes:all $note.jpg
exiftool -o a/ -v2 -Artist=x $note.jpg
exiftool -o b/ -v2 '-PreviewImage<=p.jpg' -Artist=x $note.jpg
exiftool -o c/ -all= -tagsfromfile @ -all:all -unsafe $note.jpg
exiftool -o d/ -v -makernotes:all= $note.jpg
exiftool -o e/$note.tif -tagsfromfile $note.jpg -makernotes $IMAGES/GeoTiff.tif
exiftool -o f/ -Artist=x e/$note.tif
done

### bad-sub-directories
perl $TOOLS/tiff.pl a.tif 'II
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x117 int32u 1
0x14a int32u[0] 0
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
data one x'
exiftool -o b.tif -Artist=x a.tif
exiftool -o c.tif -m -Artist=x a.tif
perl $TOOLS/tiff.pl d.tif 'II
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x117 int32u 1
0x14a int32u @Sub @Empty @Sub1
0x8769 int32u @Exif
0x8773 undef[0] 0
0x83bb undef[0] 0
0x8649 undef[0] 0
ifd Sub
0x131 string x
ifd Empty
ifd Sub1
0x131 string y
ifd Exif
0x9000 undef 0221
data one x'
exiftool -o e.tif -v2 -Artist=x d.tif
exiftool -o f.tif -v2 -SubIFD:Software= d.tif
exiftool -o g.tif -v2 -SubIFD:Software= -SubIFD2:Software= d.tif
perl $TOOLS/tiff.pl h.jpg 'II
jpeg
ifd IFD0
0x10f string "OLYMPUS IMAGING CORP. "
0x110 string "E-M5"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 4f4c594d5055530049490300
ifd Olympus base=@Head
0x207 string E-M5
0x2010 ifd @Equipment-@Head
0x2020 ifd 0
0x2030 ifd 60000
0x2050 ifd @Focus-@Head
0x2060 ifd[0] 0
ifd Equipment base=@Head count=20
0x0 undef 0100
0x100 string "E-M5"
ifd Focus base=@Head
0x209 string "one two"
hex end'
exiftool -o i.jpg -v2 -Artist=x h.jpg
exiftool -o j.jpg -m -v2 -Artist=x h.jpg
exiftool -o k.jpg -m -v2 -Olympus:AFFineTune=On -Olympus:SerialNumber=1 h.jpg

### delete-ifd1
exiftool -o a.jpg -v2 -IFD1:all= -IFD1:Make=x $IMAGES/Canon.jpg
exiftool -o b.jpg -v2 -IFD1:all= -IFD1:Make=x $IMAGES/Writer.jpg
exiftool -o c.jpg -v2 -IFD0:all= -IFD0:Make=x $IMAGES/Canon.jpg
exiftool -o d.jpg -v2 -ExifIFD:all= -ISO=100 $IMAGES/Canon.jpg
exiftool -o e.jpg -v2 -InteropIFD:all= -InteropIndex=R98 $IMAGES/Canon.jpg
exiftool -o f.jpg -v2 -GPS:all= -GPSAltitude=5 $IMAGES/GPS.jpg
exiftool -o g.jpg -v2 -EXIF:all= -Artist=me $IMAGES/Canon.jpg

### bad-offsets
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string "PENTAX Corporation"
0x110 string "PENTAX Optio WP"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 414f43004949
ifd Pentax base=30
0x1 int16u 1
0x2 int16u 640 480
0x3f int8u 3 4
0x5 int32u 76830
0x20c int8u 1 2 3 4 5 6
0x21e string "some text"
hex end'
exiftool -o b.jpg -v2 -Artist=x a.jpg
exiftool -o c.jpg -m -v2 -Artist=x a.jpg
exiftool -o d.jpg -F -v2 -Artist=x a.jpg
exiftool -o e.jpg -F10 -v2 -Artist=x a.jpg
for base in -200 -20 20 50 100 200; do
for make in PENTAX CASIO; do
[ $make = CASIO ] && head=51564300 || head=414f4300
perl $TOOLS/tiff.pl $make$base.jpg "MM
jpeg
ifd IFD0
0x10f string $make
0x110 string EX-S5
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head ${head}4d4d
ifd Notes base=$base
0x1 int16u 1
0x9 int16u 640 480 5
0x21e string 'some text'
0x220 int32u 1 2 3
hex end"
exiftool -o a/ -v2 -Artist=x $make$base.jpg
exiftool -o b/ -F -v2 -Artist=x $make$base.jpg
exiftool -o c/ -m -v2 -Artist=x $make$base.jpg
exiftool -o d/ -all= -tagsfromfile @ -all:all -unsafe $make$base.jpg
done; done

### canon-vrd
exiftool -b -CanonVRD $IMAGES/CanonVRD.vrd > a.vrd
exiftool -o a.jpg -v2 '-CanonVRD<=a.vrd' $IMAGES/Canon1DmkIII.jpg
exiftool -o b.jpg -v2 -Artist=x a.jpg
exiftool -o c.jpg -v2 -CanonVRD:all= a.jpg
exiftool -o d.jpg -v2 -CanonVRD= a.jpg
exiftool -o e.jpg -v2 -trailer:all= a.jpg
exiftool -o f.cr2 -v2 '-CanonVRD<=a.vrd' $IMAGES/CanonRaw.cr2
exiftool -o g.cr2 -v2 -Artist=x f.cr2
exiftool -v3 b.jpg | grep -i vrd

### original-decision-data
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string Canon
0x110 string "Canon EOS-1D Mark III"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Canon] @Canon
ifd Canon
0x6 string "Canon EOS-1D Mark III"
0x83 int32u @odd+12
0x9 string owner
hex end
hex odd ffffffff01000000 0102030405060708090a0b0c0d0e0f1011121314 01000000 00000000 10000000 20000000 0102030405060708090a0b0c0d0e0f1011121314'
exiftool -v3 a.jpg | grep -v 'File.*Date'
exiftool -o b.jpg -v2 -Artist=x a.jpg
exiftool -o c.jpg -v2 -OriginalDecisionData= a.jpg
sed 's/owner/OWNER/' b.jpg > d.jpg
exiftool -o e.jpg -v2 -tagsfromfile a.jpg -OriginalDecisionData d.jpg
exiftool -o f.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg
# (a wrong offset, and one with several values)
for offset in 20 "0 0" "100 200"; do
    perl $TOOLS/tiff.pl g.jpg "MM
jpeg
ifd IFD0
0x10f string Canon
0x8769 int32u @Exif
ifd Exif
0x927c !undef[@end-@Canon] @Canon
ifd Canon
0x83 int32u $offset
hex end"
    exiftool -a -G1 -s -OriginalDecisionData* -Warning g.jpg
done

### minolta-raw
perl $TOOLS/tiff.pl ttw 'MM
ifd IFD0
0x100 int16u 4
0x103 int16u 1
0x10f string "KONICA MINOLTA"
0x110 string "DiMAGE A200"
0x111 int32u @end+20
0x117 int32u 0x0e000000
0x201 int32u @thumb+48
0x202 int32u #thumb
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
hex thumb ffd8ffdb000400010000000000ffd9
hex end'
perl -e 'undef $/; $_ = <STDIN>; $_ .= "\0" x (-length($_) & 3); my $p = "\0PRD" . pack("N", 24) . "27820001" . "\1\2" x 8;
  $_ = "$p\0TTW" . pack("N", length) . $_ . "\0PAD\0\0\0\4abcd"; print "\0MRM", pack("N", length), $_, "raw image data"' < ttw > a.mrw
exiftool -v3 a.mrw | grep -v 'File.*Date'
exiftool -o b.mrw -v2 -Artist=x a.mrw
exiftool -v3 b.mrw | grep -v 'File.*Date'
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o c.mrw -v2 '-ThumbnailImage<=p.jpg' a.mrw
exiftool -o d.jpg -tagsfromfile a.mrw -all:all $IMAGES/Writer.jpg

### panasonic-raw
for tags in "0x111 int32u 0xffffffff|0x117 int32u 0|0x118 int32u @raw" "0x111 int32u @raw|0x117 int32u 0|0x118 int32u @raw" "0x118 int32u @raw" "0x111 int32u @raw|0x117 int32u #raw" "0x111 int32u @raw|0x117 int32u #raw|0x118 int32u @raw"; do
perl $TOOLS/tiff.pl a.rw2 "II
magic 0x55
header 88e774d8f8251d4d947a6e77822b5d6a
ifd IFD0
0x1 undef 0310
0x2 int16u 4000
$(echo "$tags" | tr '|' '\n')
0x10f string Panasonic
0x110 string DC-GH6
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0230
data raw 'raw data' x200"
exiftool -G1 -s a.rw2 | grep -v File
exiftool -o b.rw2 -v2 -Artist=x a.rw2
cksum b.rw2
exiftool -o c.rw2 -v2 -Artist='a very long name of an artist' b.rw2
exiftool -v3 c.rw2 | grep -v 'File.*Date'
rm c.rw2 b.rw2
done

### sony-hidden-data
perl $TOOLS/tiff.pl a.arw 'II
ifd IFD0
0xfe int32u 1
0x103 int16u 6
0x10f string SONY
0x110 string ILCE-7M3
0x14a int32u @SubIFD
0x8769 int32u @Exif
ifd SubIFD
0xfe int32u 0
0x103 int16u 7
0x111 int32u @raw
0x117 int32u #raw
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Sony] @Sony
ifd Sony
0xb000 int8u 4 0 0 0
0xb020 string Standard
0x2044 int32u @hidden #hidden
hex end
data raw "the raw image"
hex hidden 552611050001020304050607'
exiftool -v3 a.arw | grep -v 'File.*Date'
exiftool -o b.arw -v2 -Artist=x a.arw
exiftool -v3 b.arw | grep -v 'File.*Date'
exiftool -o c.jpg -tagsfromfile a.arw -all:all $IMAGES/Writer.jpg
exiftool -o d.arw -v2 -Sony:HiddenDataOffset=5 a.arw
exiftool -o e.jpg -v2 -tagsfromfile a.arw -makernotes $IMAGES/Writer.jpg
perl -pe 's/\x55\x26\x11\x05/abcd/' a.arw > f.arw
exiftool -o g.arw -v2 -Artist=x f.arw
exiftool -o h.arw -m -v2 -Artist=x f.arw
perl -e 'print "\0" x 10' >> b.arw
exiftool -o i.arw -v2 -CreativeStyle=Vivid b.arw

### profile-ifd
for magic in 49495243 4949524d 58585243; do
perl $TOOLS/tiff.pl a.dng "II
ifd IFD0
0xfe int32u 0
0x111 int32u @one
0x117 int32u 1
0xc612 int8u 1 4 0 0
0xc6f5 int32u @Profile1 @Profile2
hex Profile1 $magic
raw 08000000
ifd ProfileIFD base=@Profile1
0xc614 string 'a model'
0xc6f8 string 'name of the profile'
hex Profile2 $magic
raw 08000000
ifd ProfileIFD1 base=@Profile2
0xc6f8 string 'name of the second profile'
data one x"
exiftool -a -G1 -s -v3 a.dng | grep -v 'File.*Date'
exiftool -o b.dng -v2 -Artist=x a.dng
exiftool -o c.dng -v2 -ProfileName='another profile' a.dng
exiftool -htmldump a.dng | sed 's/<!-- Hex.*//' | cksum
[ -e b.dng ] && cksum b.dng c.dng
rm -f b.dng c.dng
done
