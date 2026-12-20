# Files with damaged or unusual values in their IFDs are changed. These files are made by tiff.pl.

### sub-ifd-without-values
perl $TOOLS/tiff.pl a.tif 'MM
ifd IFD0
0x100 int16u 4
0x10f string first
0x131 string software
0x14a !int32u[0] 0
0x8769 !int32u[0] 0'
exiftool -o b.tif -Artist=x a.tif
exiftool -m -o c.tif -Artist=x a.tif

### formats-of-sizes
for f in float double rational64u rational64s int32s int8u int8s int16s int64u string undef; do
perl $TOOLS/tiff.pl $f.tif "MM
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x117 $f 6
data one 123456789"
exiftool -o $f-b.tif -v2 -Artist=x $f.tif
exiftool -m -o $f-c.tif -Artist=x $f.tif
perl $TOOLS/tiff.pl $f.jpg "MM
jpeg
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x117 $f 6
0x201 int32u @two
0x202 $f 7
data one 123456789
data two 1234567891"
exiftool -o $f-b.jpg -v2 -Artist=x $f.jpg
exiftool -m -o $f-c.jpg -Artist=x $f.jpg
done
true

### sizes-that-are-no-whole-numbers
i=0
for v in 'float 3.5' 'double 3.5' 'rational64u 7/2' 'rational64u 7/0' 'rational64u 0/0' 'rational64s -7/2' \
    'int32s -3' 'float -3.5' 'float 1e20' 'double 1e300' 'float nan' 'float inf' 'int8s -1' 'int64s -5'; do
echo "== $v"
i=$((i + 1))
perl $TOOLS/tiff.pl a.tif "II
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x117 $v
data one 123456789"
exiftool -o b$i.tif -v2 -Artist=x a.tif
exiftool -o c$i.tif -v2 -Trailer:all= -Artist=x a.tif
perl $TOOLS/tiff.pl a.jpg "II
jpeg
ifd IFD0
0x100 int16u 4
0x111 int32u @one
0x117 $v
0x201 int32u @two
0x202 $v
data one 123456789
data two 1234567891"
exiftool -o b$i.jpg -v2 -Artist=x a.jpg
exiftool -m -o c$i.jpg -Artist=x a.jpg
done
true

### formats-of-offsets
i=0
for v in 'float 80.5' 'double 80' 'rational64u 80' 'int32s 80' 'int32s -8' 'int16u 80' 'int8u 80' 'int64u 80' \
    'string 80' 'undef 80' 'ifd 80' 'int16s 80' 'int16s -4'; do
echo "== $v"
i=$((i + 1))
perl $TOOLS/tiff.pl a.tif "II
ifd IFD0
0x100 int16u 4
0x111 $v
0x117 int32u 6
data one 12345678 x10"
exiftool -o b$i.tif -v2 -Artist=x a.tif
exiftool -m -o c$i.tif -Artist=x a.tif
done
true

### short-offsets
for f in 'int16u int16u' 'int16u int8u' 'int32u int16u' 'int64u int64u'; do
set -- $f
perl $TOOLS/tiff.pl a.tif "II
ifd IFD0
0x100 int16u 4
0x111 $1 @one @two @three
0x117 $2 3 3 3
data one 123
data two 456
data three 789"
exiftool -o b-$1-$2.tif -v2 -Artist=x a.tif
done
perl $TOOLS/tiff.pl c.tif 'II
ifd IFD0
0x100 int16u 4
0x111 int32u @one @two @three
0x117 int16u 3 3
data one 123
data two 456
data three 789'
exiftool -o d.tif -v2 -Artist=x c.tif
exiftool -o e.tif -v2 -StripOffsets=5 -Artist=x c.tif

### camera-profile-without-header
i=0
for n in @end @end-1 @end+1 @end+100 0 1 0xffffffff @P-10 @P @P-8; do
i=$((i + 1))
perl $TOOLS/tiff.pl a.dng "II
ifd IFD0
0x10f string x
0xc612 int8u 1 4 0 0
0xc6f5 int32u $n
hex PH 4949435208000000
ifd P base=@PH
0xc6f8 string name
hex end 00"
exiftool -o b$i.dng -v2 -Artist=x a.dng
exiftool -m -o c$i.dng -Artist=x a.dng
exiftool -G1 -a a.dng | grep -v 'File.*Date'
done
true

### unsorted-ifd-in-video
# The directory of Casio is sorted before the error (a value that doesn't exist) is found.
# ExifTool then copies the sorted directory.
perl -e '
    sub atom { my ($type, $data) = @_; pack("N", 8 + length $data) . $type . $data }
    my $ifd = pack("n", 4) . pack("n2N2", 0x131, 2, 4, 0x61620000) . pack("n2N2", 0x10f, 2, 4, 0x63640000)
        . pack("n2N2", 0x110, 2, 40, 5000) . pack("n2Nn2", 0x112, 3, 1, 6, 0);
    my $user = atom("udta", atom("QVMI", ("\0" x 10) . $ifd));
    print atom("ftyp", "qt  \0\0\0\0qt  "), atom("moov", atom("mvhd", "\0" x 100) . $user), atom("mdat", "data");
' > a.mov
exiftool -o b.mov -v2 -XMP:Title=x a.mov
exiftool -m -o c.mov -Artist=x -Make=y a.mov
