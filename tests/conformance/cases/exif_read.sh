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

### big-tiff-damaged
# Damaged IFDs of BigTIFF files, with and without the HTML dump.
show() {
  exiftool -a -G1 -s -ee -Warning -Error -IFD0:all -IFD1:all -SubIFD:all -ExifIFD:all -ExifOffset:all $1
  exiftool -u -v3 $1 | grep -v 'File.*Date'; exiftool -htmlDump $1; exiftool -api LargeFileSupport=0 -a -G1 -s -Warning -Error $1
}
perl $TOOLS/tiff.pl a.btf 'MM
big
ifd A next=B
0x100 int16u 10
0x101 int32u 20
0x103 int16u 1
0x10e string "Some text with more than eight characters"
0x111 int64u 0x100
0x117 int64u 1 2 3
0x11a rational64u 72/1
0x14a ifd64 @S @T
0x201 int64u 0xfffffffffffffff0
0x202 int64u 16
0x828e int8u 0 1 1 2
0x8769 ifd64 @E
0x8825 int64u @E
0xc634 undef "PENTAX \0 private data"
0xc6d2 int16u 4
0xa301 undef "\x01"
0x1234 int16u 7
ifd B next=A
0x100 int16u 11
0x10e string "IFD1"
ifd S
0x100 int16u 12
ifd T next=S
0x100 int16u 13
ifd E
0x829a rational64u 1/30
0x927c undef "Some maker notes that are not known"
0xa001 int16u 1
0xa210 int16u 2'
show a.btf
exiftool -artist=x a.btf; exiftool -artist=x -o b.tif a.btf; cp a.btf c.tif; exiftool -v2 -artist=x c.tif; exiftool -all= c.tif
exiftool -artist=x -o c.dng c.tif; exiftool -tagsFromFile a.btf -all:all -unsafe -o d.jpg $IMAGES/Writer.jpg; exiftool -a -G1 -s d.jpg | grep -v File
# sizes of the file
perl -e 'open F, "a.btf"; binmode F; local $/; $_ = <F>; foreach my $n (8, 15, 16, 20, 23, 24, 30, 60, 370, 384, 390, 400, 500) {
  open O, ">cut$n.btf"; binmode O; print O substr($_, 0, $n); close O }'
for i in 8 15 16 20 23 24 30 60 370 384 390 400 500; do echo "== $i"; show cut$i.btf; done

### big-tiff-large-numbers
# Counts and offsets above 2 GB, unknown formats and offsets that aren't integers.
show() {
  exiftool -a -G1 -s -ee -Warning -Error -IFD0:all -IFD1:all -SubIFD:all $1
  exiftool -a -u -v3 $1 | grep -v 'File.*Date'; exiftool -htmlDump $1; exiftool -api LargeFileSupport=0 -a -G1 -s -Warning -Error $1
}
for i in '0x10e !string[0x80000000] 100' '0x10e !string[0x7fffffff] 100' '0x10e !string[0x100000000] 100' '0x10e !string[0xffffffffffffffff] 100' \
  '0x10e !string[20] 0x80000000' '0x10e !string[20] 0x7fffffff' '0x10e !string[20] 0xffffffffffffffff' '0x111 !int64u[0x2000000000000001] 100' \
  '0x10e 0 1' '0x10e 19 1' '0x10e 129 "utf-8 text"' '0x10e 200 1' '0x14a string "16 x 40.7 -5 1e3 inf nan 0x10"' '0x14a double 16.5 -3.5' '0x14a int64s -1 -16' \
  '0x14a int64u 0x80000000 0xffffffffffffffff 0' '0x14a int8u 16' '0x201 int64s -1' '0x202 double 7.5' '0x10e string ""' '0x10e !string[0] 0' '0x14a !ifd64[0] 0'; do
  for o in II MM; do
    echo "== $o $i"
    perl $TOOLS/tiff.pl a.btf "$o
big
ifd A
0x100 int16u 10
$i
0x131 string Software"
    show a.btf
  done
done
for i in 0x80000000 0xffffffff 0xffffffffffffffff 0x7ffffffffffffff0 5000 0; do
  echo "== next $i"
  perl $TOOLS/tiff.pl a.btf "MM
big
ifd A next=$i
0x100 int16u 10"
  show a.btf
  perl $TOOLS/tiff.pl a.btf "MM
big
ifd A count=$i
0x100 int16u 10"
  show a.btf
done

### gps-times-that-are-rounded
# Times in GPS IFDs that would have 60 seconds, and values that aren't valid.
n=0
while read -r i; do
  n=$((n+1)); echo "== $i"
  perl $TOOLS/tiff.pl a.tif "MM
ifd A
0x8825 int32u @G
ifd G
1 string N
2 $i
3 string W
4 $i
5 int8u 1
6 rational64u 1234/10
7 $i
0x11 rational64u 100/3
0x14 $i
0x1d string 2024:01:02"
  exiftool -a -G1 -s -ee -x System:all a.tif; exiftool -a -n -G1 -s -Composite:all -gps:all a.tif; exiftool -c %d,%d,%d,%d -a -s -gps:all a.tif; exiftool -c '%.3f %%' -s -gps:all a.tif
  exiftool -c "%.5s %-d" -a -s -gps:all a.tif; exiftool -c %+d,%+.2f -a -s -gps:all -Composite:all a.tif; exiftool -c %x -a -s -gps:all a.tif
done <<'END'
rational64u 59/1 59/1 5999999999/100000000
rational64u 23/1 59/1 599999999/10000000
rational64u 23/1 599999999/10000000 0/1
rational64u 72/1 59/1 59999999/1000000
rational64u 1/0 0/0 5/0
rational64u 0/0 0/0 0/0
rational64u 12/1 0/0 5/1
rational64s -12/1 30/1 0/1
rational64u 12/1
rational64u 12/1 30/1
rational64u 12/1 30/1 15/1 7/1
double 12.5 30.5 59.99999999999
double 23 59 59.99999999999
double 12 30 59.99999999999
double 12 59.99999999999999 59.99999999999
double 1e300 1 1
double nan 1 1
double -0.0 0 0
string "12:30:59.99999999"
string "12 30 59.99999999"
string "12,5 30"
string ""
undef "\x00\x00"
int32u 4294967295 4294967295 4294967295
int8u 23 59 60
END

### geotiff-unknown-location
# The values of GeoTIFF keys are in one of three tags.
while read -r i; do
  echo "== $i"
  perl $TOOLS/tiff.pl a.tif "MM
ifd A
0x100 int16u 10
0x87af int16u 1 1 0 4 $i
0x87b0 double 1.5 -2.25 3e300
0x87b1 string \"First|Second|Third|\""
  exiftool -a -G1 -s -GeoTiff:all -Warning a.tif; exiftool -v3 a.tif | grep -v 'File.*Date'; exiftool -a -u -n -b -GeoTiff:all -GeoTiffAsciiParams a.tif
done <<'END'
1024 5 1 2 1025 34735 1 0 2049 34736 1 0 3072 34737 1 0
1024 0 1 2 1025 0 5 1 2049 34737 7 6 2048 34736 1 2
1024 34735 1 40 1025 34735 2 3 2049 34737 7 100 2048 34736 2 2
1024 34735 0 0 2049 34737 0 0 2048 34736 3 0 2050 0 1 9001
1026 34737 6 0 3073 34737 14 6 60000 0 1 1 1 0 1 7
1026 34737 5 0 3073 34737 14 6
END
