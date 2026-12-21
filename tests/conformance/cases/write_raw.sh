# Changing raw files. There is one image of most formats, the others are made by tiff.pl.

### change-tags
ln -s "$IMAGES" i
exiftool -o a/ -Artist='A. Nonymous, with a longer name' -ExposureTime=1/30 i/CanonRaw.cr2 i/DNG.dng i/KyoceraRaw.raw i/Minolta.mrw i/Nikon.nef i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o b/ -v2 -Artist=x -GPSLatitude=10 -GPSLatitudeRef=N i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o c/ -Artist='A. Nonymous' -ISO=100 i/FujiFilm.raf i/CanonRaw.cr3 i/CanonRaw.crw i/Sigma.x3f i/SigmaDP2.x3f
rm i

### sigma-line-ends
# a newline at the end of the name of a property, and after the null bytes that follow the preview
perl -0777 -ne 's/A\0P\0E\0R\0T\0U\0R\0E\0\0/A\0P\0E\0R\0T\0U\0R\0\n\0\0/; print' $IMAGES/SigmaDP2.x3f > a.x3f
exiftool -u -a -G1 -s -SigmaRaw:all a.x3f
perl -0777 -ne '
    my $dir = unpack "V", substr($_, -4);
    my ($pos, $len) = unpack "V2", substr($_, $dir + 12);
    my $image = substr($_, $pos, $len) . "\0\0\0\n";
    substr($_, $dir + 12, 8) = pack "V2", $dir, length $image;
    print substr($_, 0, $dir), $image, substr($_, $dir, -4), pack "V", $dir + length $image;
' $IMAGES/SigmaDP2.x3f > b.x3f
exiftool -o c.x3f -Artist=me b.x3f

### nikon
ln -s "$IMAGES" i
exiftool -o a.nef -Artist=x i/Nikon.nef
exiftool -o b.nef -m -v2 -Artist='A. Nonymous, with a longer name' -GPSLatitude=10 -GPSLatitudeRef=N i/Nikon.nef
exiftool -o c.nef -m -tagsfromfile i/ExifTool.jpg -all:all i/Nikon.nef
exiftool -o d.nef -m -all= i/Nikon.nef
exiftool -o e.nef -m -v -exififd:all= -makernotes:all= i/Nikon.nef
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o f.nef -m -v2 '-PreviewImage<=p.jpg' '-JpgFromRaw<=p.jpg' '-ThumbnailImage<=p.jpg' i/Nikon.nef
exiftool -o g.nef -m -v2 -PreviewImage= -JpgFromRaw= -ThumbnailImage= i/Nikon.nef
exiftool -o h.nef -m -v2 -Nikon:SerialNumber=1234 -Nikon:Quality=x i/Nikon.nef
rm i

### copy-tags
ln -s "$IMAGES" i
exiftool -o a/ -tagsfromfile i/ExifTool.jpg -all:all i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o b/ -tagsfromfile i/Canon.jpg -all:all i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o c/%f.jpg -tagsfromfile @ -all:all -srcfile i/Writer.jpg i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
for f in CanonRaw.cr2 DNG.dng Minolta.mrw Nikon.nef Panasonic.rw2 PhaseOne.iiq KyoceraRaw.raw FujiFilm.raf Sigma.x3f; do
    echo "-o d/$f.jpg -tagsfromfile i/$f -all:all -unsafe -makernotes i/Writer.jpg -execute" | tr ' ' '\n'
done > args
exiftool -@ args
rm i args

### delete-tags
ln -s "$IMAGES" i
exiftool -o a/ -all= i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o b/ -m -exif:all= i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o c/ -v -exififd:all= i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o d/ -v -makernotes:all= i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o e/ -m -ifd1:all= -subifd:all= i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
rm i

### previews
ln -s "$IMAGES" i
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o a/ '-PreviewImage<=p.jpg' i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o b/ '-JpgFromRaw<=p.jpg' i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o c/ '-ThumbnailImage<=p.jpg' i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o d/ -PreviewImage= -JpgFromRaw= -v2 i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -o e/ -ThumbnailImage= i/CanonRaw.cr2 i/DNG.dng i/Minolta.mrw i/Panasonic.rw2 i/PhaseOne.iiq
exiftool -a -G1 -s -b -PreviewImage -JpgFromRaw -ThumbnailImage a b c | cksum
rm i

### image-data-hash
exiftool -G1 -s -v -ImageDataHash $IMAGES/CanonRaw.cr2 $IMAGES/DNG.dng $IMAGES/Nikon.nef $IMAGES/Panasonic.rw2 $IMAGES/Minolta.mrw $IMAGES/PhaseOne.iiq $IMAGES/ExifTool.tif | grep -v 'File.*Date'

### sony-a100
perl $TOOLS/tiff.pl a.arw 'II
ifd IFD0
0xfe int32u 1
0x103 int16u 6
0x10f string "SONY "
0x110 string DSLR-A100
0x14a int32u @RawData
0x201 int32u @preview
0x202 int32u 5
0x8769 int32u @Exif
0xc634 !int8u[4] @MRW
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Sony] @Sony
ifd Sony
0x1000 string "some text"
0xb020 string Standard
0xb028 int32u @Minolta
ifd Minolta
0x0 undef MLT0
0x88 int32u @preview
0x89 int32u #preview
hex end
hex preview ffd8ffdb0004000100000000ffd9
hex MRW 004d524938000000 0050524418000000 3231383630303032 0004000600040006 0c0c590010000000 0057424710000000 02020202000100010001000100000000
data padding 1234
data RawData "raw image data"'
exiftool -v3 a.arw | grep -v 'File.*Date'
exiftool -o b.arw -v2 -Artist=x a.arw
exiftool -v3 b.arw | grep -v 'File.*Date'
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o c.arw -v2 '-PreviewImage<=p.jpg' a.arw
exiftool -o d.arw -SubIFD:Artist=x a.arw
exiftool -o e.jpg -tagsfromfile a.arw -all:all $IMAGES/Writer.jpg
exiftool -v -ImageDataHash a.arw | grep -v 'File.*Date'

### sony-a100-edited
perl $TOOLS/tiff.pl a.arw 'II
ifd IFD0 next=IFD1
0xfe int32u 1
0x103 int16u 6
0x10f string "SONY "
0x110 string DSLR-A100
0x14a int32u @SubIFD
0x201 int32u @preview
0x202 int32u #preview
0x8769 int32u @Exif
ifd SubIFD
0xfe int32u 0
0x103 int16u 32767
0x111 int32u @raw
0x117 int32u #raw
ifd IFD1
0xfe int32u 1
0x103 int16u 6
0x201 int32u 5000
0x202 int32u 14
ifd Exif
0x9000 undef 0221
hex preview ffd8ffdb0004000100000000ffd9
data raw "the raw image"
raw 00000000'
exiftool -o b.arw -v2 -Artist=x a.arw
perl -e 'open F, "a.arw"; local $/; $_ = <F>; $_ .= "\0" x (0x10000 + 5000 - length) . "\xff\xd8\xff\xdb\0\4\0\1\0\0\0\0\xff\xd9"; print' > c.arw
exiftool -o d.arw -v2 -Artist=x c.arw
exiftool -v3 d.arw | grep -v 'File.*Date'
rm c.arw

### sony-sr2
perl $TOOLS/tiff.pl a.arw 'II
ifd IFD0 next=IFD1
0xfe int32u 1
0x103 int16u 6
0x10f string "SONY "
0x110 string DSLR-A900
0x14a int32u @SubIFD
0x201 int32u @preview
0x202 int32u #preview
0x8769 int32u @Exif
0xc634 !int8u[4] @SR2
ifd SubIFD
0xfe int32u 0
0x103 int16u 32767
0x111 int32u @raw
0x117 int32u #raw
0x144 int32u @raw @raw+5
0x145 int32u 5 8
ifd IFD1
0xfe int32u 1
0x103 int16u 6
0x201 int32u @thumb
0x202 int32u #thumb
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Sony] @Sony
ifd Sony
0xb000 int8u 3 1 0 0
0xb020 string Standard
0xb028 int32u 0
hex end
ifd SR2
0x7200 int32u @Sub
0x7201 int32u #Sub
0x7221 int32u 0x12345678
0x7240 int32u @IDC
0x7241 int32u @IDC2
0x7250 !undef[#MRW] @MRW
ifd Sub key=0x12345678
0x7303 int16u 1 2 3 4
0x7310 int16u 512 512 512 512
0x7312 int16u 100
ifd IDC
0x201 int32u @idc
0x202 int32u #idc
0x8000 string x
ifd IDC2 base=@IDC2
0x201 int32u @idc2-@IDC2
0x202 int32u #idc2
0x8000 string "version 1"
hex idc ffd8ffdb000400010000ffd9
hex idc2 ffd8ffdb0004000100ffd9
hex MRW 004d524914000000 005742470c000000 020202020001000100010001
hex preview ffd8ffdb0004000100000000ffd9
hex thumb ffd8ffdb0004000100ffd9
data raw "the raw image"'
exiftool -v3 a.arw | grep -v 'File.*Date'
exiftool -o b.arw -v2 -Artist=x a.arw
exiftool -v3 b.arw | grep -v 'File.*Date'
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o c.arw -v2 '-PreviewImage<=p.jpg' '-ThumbnailImage<=p.jpg' a.arw
exiftool -o d.arw -v2 -SR2SubIFD:WB_RGGBLevels='1000 1024 1024 2000' -SR2SubIFDKey=0x11223344 a.arw
exiftool -o e.jpg -tagsfromfile a.arw -all:all $IMAGES/Writer.jpg

### sony-missing-previews
# IDC previews that are outside of the file
perl $TOOLS/tiff.pl a.arw 'II
ifd IFD0
0x103 int16u 6
0x10f string SONY
0x110 string DSLR-A900
0xc634 int32u @SR2
ifd SR2
0x7240 int32u @IDC
ifd IDC
0x201 int32u @idc
0x202 int32u #idc
0x8000 string x
0xd001 int32u @Version0
ifd Version0 base=@Version0
0x201 int32u 100000
0x202 int32u 100
0x8000 string "version 0"
hex idc ffd8ffdb000400010000ffd9'
exiftool -a -G1 -s -IDC* -Warning a.arw
exiftool -a -G1 -s -IDC* -Warning -validate a.arw
exiftool -b -IDCPreviewImage a.arw > preview.jpg

### sony-tiles
perl $TOOLS/tiff.pl a.arw 'II
ifd IFD0 next=IFD1
0xfe int32u 1
0x103 int16u 6
0x10f string SONY
0x110 string ILCE-1
0x14a int32u @SubIFD
0x201 int32u @preview
0x202 int32u #preview
ifd SubIFD
0xfe int32u 0
0x103 int16u 7
0x111 int32u @raw
0x117 int32u #raw
0x144 int32u @raw @raw+5
0x145 int32u 5 8
ifd IFD1
0xfe int32u 1
0x103 int16u 6
0x201 int32u @thumb
0x202 int32u #thumb
hex thumb ffd8ffdb0004000100ffd9
hex preview ffd8ffdb0004000100000000ffd9
data raw "the raw image"'
exiftool -o b.arw -v2 -Artist=x a.arw
exiftool -v3 b.arw | grep -v 'File.*Date'
sed 's/ILCE-1/ILCE-7/' a.arw > c.tif
exiftool -o d.tif -v2 -SubIFD:Artist=x c.tif

### pentax
perl $TOOLS/tiff.pl a.pef 'MM
ifd IFD0 next=IFD1
0xfe int32u 0
0x100 int16u 4
0x103 int16u 65535
0x10f string "PENTAX Corporation"
0x110 string "PENTAX K10D"
0x111 int32u @raw
0x117 int32u #raw
0x8769 int32u @Exif
ifd IFD1 next=IFD2
0x103 int16u 6
0x201 int32u @thumb
0x202 int32u #thumb
ifd IFD2
0x103 int16u 6
0x201 int32u @jpg
0x202 int32u #jpg
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 414f43004d4d
ifd Pentax
0x0 int8u 3 0 0 0
0x1 int16u 1
0x2 int16u 640 480
0x3 int32u #preview
0x4 int32u @preview
0x5 int32u 76830
0x6 undef hex:07e40102
hex end
hex preview ffd8ffdb0004000100000000ffd9
hex jpg ffd8ffdb000400010000000000000000ffd9
hex thumb ffd8ffdb0004000100ffd9
data raw "the raw image"'
exiftool -v3 a.pef | grep -v 'File.*Date'
exiftool -o b.pef -v2 -Artist=x -Pentax:PentaxModelID='K20D' a.pef
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o c.pef -v2 '-PreviewImage<=p.jpg' '-ThumbnailImage<=p.jpg' '-JpgFromRaw<=p.jpg' a.pef
exiftool -v3 c.pef | grep -v 'File.*Date'
exiftool -o d.jpg -tagsfromfile a.pef -all:all $IMAGES/Writer.jpg

### samsung
perl $TOOLS/tiff.pl a.srw 'II
ifd IFD0 next=IFD1
0xfe int32u 1
0x103 int16u 6
0x10f string SAMSUNG
0x110 string NX200
0x14a int32u @SubIFD
0x8769 int32u @Exif
ifd SubIFD
0xfe int32u 1
0x103 int16u 6
0x201 int32u @jpg
0x202 int32u #jpg
ifd IFD1
0xfe int32u 0
0x103 int16u 32769
0x111 int32u @raw
0x117 int32u #raw
0x14a int32u @SubIFD1
0xa101 string x
ifd SubIFD1
0x103 int16u 6
0x201 int32u @thumb
0x202 int32u #thumb
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Samsung] @Samsung
ifd Samsung
0x1 undef 0100
0x2 int32u 0x2000
0x35 int32u @PreviewIFD
0xa001 string 1234567
0xa020 int32u 1 2 3 4 5 6 7 8 9 10 11
ifd PreviewIFD
0x103 int16u 6
0x201 int32u @preview
0x202 int32u #preview
hex end
hex preview ffd8ffdb0004000100000000ffd9
hex jpg ffd8ffdb000400010000000000000000ffd9
hex thumb ffd8ffdb0004000100ffd9
data raw "the raw image"'
exiftool -v3 a.srw | grep -v 'File.*Date'
exiftool -o b.srw -v2 -Artist=x a.srw
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o c.srw -v2 '-PreviewImage<=p.jpg' '-ThumbnailImage<=p.jpg' '-JpgFromRaw<=p.jpg' a.srw
exiftool -v3 c.srw | grep -v 'File.*Date'
exiftool -o d.jpg -tagsfromfile a.srw -all:all $IMAGES/Writer.jpg

### olympus
perl $TOOLS/tiff.pl a.orf 'II
magic RO
ifd IFD0
0x100 int32u 4
0x101 int32u 2
0x10f string "OLYMPUS IMAGING CORP. "
0x110 string "E-M5"
0x111 int32u @raw @raw+16
0x117 int32u 7 5
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 4f4c594d505553004949 0300
ifd Olympus base=@Head
0x207 string E-M5
0x2010 ifd @Equipment-@Head
0x2020 !undef[@Image-@Settings] @Settings-@Head
0x2040 !undef[@end-@Image] @Image-@Head
0x2050 ifd @Focus-@Head
ifd Equipment base=@Head
0x0 undef 0100
0x100 string "E-M5"
0x101 string 1234567890
ifd Settings base=@Head
0x0 undef 0100
0x200 int16u 1
0x101 int32u @preview-@Head
0x102 int32u #preview
ifd Image base=@Head
0x0 undef 0112
0x100 int16u 256 256
0x200 int16u 1 2 3 4 5 6 7 8 9
ifd Focus base=@Head
0x0 undef 0100
0x209 int16u 1 2
hex preview ffd8ffdb000400010000000000ffd9
hex end
data raw "first strip"
raw 0000000000
data more "second"'
exiftool -v3 a.orf | grep -v 'File.*Date'
exiftool -o b.orf -v2 -Artist=x -Olympus:SerialNumber=987 a.orf
exiftool -v3 b.orf | grep -v 'File.*Date'
exiftool -o c.jpg -tagsfromfile a.orf -all:all $IMAGES/Writer.jpg

### dng
perl $TOOLS/tiff.pl a.dng 'II
ifd IFD0
0xfe int32u 1
0x103 int16u 7
0x10f string PENTAX
0x110 string "PENTAX K10D"
0x111 int32u @preview
0x117 int32u #preview
0x14a int32u @SubIFD @SubIFD1 @SubIFD2
0xc612 int8u 1 1 0 0
0xc634 !int8u[@end-@Head] @Head
0xc6f5 int32u @Profile
ifd SubIFD
0xfe int32u 0
0x103 int16u 7
0x144 int32u @raw @raw+5
0x145 int32u 5 8
ifd SubIFD1
0xfe int32u 1
0x103 int16u 7
0x111 int32u @big
0x117 int32u #big
ifd SubIFD2
0xfe int32u 1
0x103 int16u 7
0x111 int32u @jpg
0x117 int32u #jpg
hex Head 50454e544158200049 49
ifd Pentax base=@Head
0x0 int8u 3 0 0 0
0x1 int16u 1
0x2 int16u 640 480
0x3 int32u #pentax
0x4 int32u @pentax-@Head
0x5 int32u 76830
hex pentax ffd8ffdb000400010000000000ffd9
hex end
hex Profile 49495243
raw 08000000
ifd ProfileIFD base=@Profile
0xc614 string "a profile"
0xc6f8 string "name of the profile"
hex preview ffd8ffdb0004000100000000ffd9
hex big ffd8ffdb00040001000000000000ffd9
hex jpg ffd8ffdb000400010000000000000000ffd9
data raw "the raw image"'
exiftool -v3 a.dng | grep -v 'File.*Date'
exiftool -o b.dng -v2 -Artist=x a.dng
exiftool -v3 b.dng | grep -v 'File.*Date'
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o c.dng -v2 '-PreviewImage<=p.jpg' a.dng
exiftool -o d.dng -v2 '-SubIFD1:PreviewImage<=p.jpg' '-JpgFromRaw<=p.jpg' a.dng
exiftool -o e.jpg -tagsfromfile a.dng -all:all -unsafe $IMAGES/Writer.jpg
exiftool -a -G1 -s e.jpg | grep -v File

### mrw-verbose
# Segments that don't change are written in another way with -v3, because of a mistake
exiftool -o a.mrw -Artist=x $IMAGES/Minolta.mrw
exiftool -v2 -o b.mrw -Artist=x $IMAGES/Minolta.mrw
exiftool -v3 -o c.mrw -Artist=x $IMAGES/Minolta.mrw

### pentax-shutter-count
cp $IMAGES/Pentax.jpg a.jpg
exiftool -o b.jpg -ShutterCount= a.jpg
exiftool -o c.jpg -ShutterCount=1234 a.jpg
exiftool -ShutterCount b.jpg c.jpg

### sony-private-odd-pointers
# The pointer to SR2Private is too short for its format, or it isn't an integer
n=0
for pointer in "int8u 1" "int16u 26" "int16u 8 0" "string abc" "float 8.5" "int32u 100000"; do
    n=$((n+1))
    perl $TOOLS/tiff.pl a.sr2 "II
ifd IFD0
0x10f string SONY
0x110 string DSC-R1
0xc634 $pointer"
    exiftool -a -G1 -s -Warning -SR2:all a.sr2
    exiftool -o b$n.sr2 -v2 -Artist=x a.sr2
    exiftool -o c$n.sr2 -v2 -m -ExifByteOrder=MM -EXIF:all= -Artist=x a.sr2
done

### dng-odd-versions
n=0
for version in "int8u 1 7 1 0" "int8u 1 8 0 0" "int8u 254 1" "int16u 1" "string 1 2 3" "undef hex:fe2031ff00e4"; do
    n=$((n+1))
    perl $TOOLS/tiff.pl a.dng "MM
ifd IFD0
0x110 string camera
0xc612 $version"
    exiftool -a -G1 -s -Warning -DNGVersion a.dng
    exiftool -o b$n.dng -v2 -Artist=x a.dng
    exiftool -o c$n.dng -m -Artist=x a.dng 2>&1 | od -An -c
done

### crw-delete-certain-value-previews
# (in the other order, ExifTool deletes the first image without looking at its value)
export PERL_HASH_SEED=0 PERL_PERTURB_KEYS=0
cp $IMAGES/CanonRaw.crw a.crw; exiftool -Preview:all-=x a.crw; exiftool -G1 -s -JpgFromRaw -ThumbnailImage a.crw

### crw-delete-certain-value-large-image
cp $IMAGES/CanonRaw.crw a.crw; exiftool -CanonRaw:JpgFromRaw-=x a.crw; exiftool -G1 -s -JpgFromRaw -ThumbnailImage a.crw

### crw-delete-certain-value-small-image
cp $IMAGES/CanonRaw.crw a.crw; exiftool -CanonRaw:ThumbnailImage-=x a.crw; exiftool -G1 -s -JpgFromRaw -ThumbnailImage a.crw

### crw-delete-certain-value-all
cp $IMAGES/CanonRaw.crw a.crw; exiftool -CanonRaw:all-=x a.crw; exiftool -G1 -s -JpgFromRaw -ThumbnailImage a.crw

### crw-delete-previews
# (the order of the tags is random in ExifTool, and the first image isn't deleted if it comes last)
export PERL_HASH_SEED=11 PERL_PERTURB_KEYS=0
cp $IMAGES/CanonRaw.crw a.crw; exiftool -Preview:all= a.crw; exiftool -G1 -s -JpgFromRaw -ThumbnailImage a.crw

### crw-replace-previews
# (in the other order, ExifTool adds the first image twice)
export PERL_HASH_SEED=11 PERL_PERTURB_KEYS=0
cp $IMAGES/CanonRaw.crw a.crw
exiftool "-JpgFromRaw<=$IMAGES/Writer.jpg" "-ThumbnailImage<=$IMAGES/ExifTool.jpg" a.crw; exiftool -G1 -s -JpgFromRaw -ThumbnailImage a.crw
