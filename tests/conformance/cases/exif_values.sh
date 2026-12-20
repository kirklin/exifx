# Values in IFDs: text with a header, large and unreadable values, and wrong formats.

### text-headers
# The header of UserComment tells how the text is stored.
while read -r h; do
  for m in II MM; do
    perl $TOOLS/tiff.pl a.tif "$m
ifd A
0x100 int16u 10
0x8769 int32u @E
0x8825 int32u @G
0x9286 undef hex:$h
ifd E
0x9286 undef hex:$h
ifd G
0x1b undef hex:$h"
    echo "== $m $h"
    exiftool -a -G1 -s -UserComment -GPS:all -Warning a.tif; exiftool -validate -warning -a -s -G1 a.tif; exiftool -b -UserComment a.tif | od -An -tx1
    exiftool -charset EXIF=Latin2 -charset cp1251 -a -G1 -s -UserComment -Warning a.tif
  done
done <<'END'
41534349490000000074657874202020
415343494920202074657874
4153434949002000c3a4e96100626364
0000000000000000c3a4e96100626364
2020202020202020746578742020
0000002000000000746578740020
2000000000000000746578740020
00123456789abcde74657874
554e49434f44450074006500780074002000
554e49434f44452000740065007800740020
554e49434f444500fffe740065007800
554e49434f444500feff007400650078
556e69636f6465006173636969
4a4953000000000082b182f182c982bf
4a4953202020202082b182f182c982bf
4a49530000000000242224241b2442
4a495300000000001b244224331b284a
4a49530020202000616263
7878787878787878616263
61626364
4153434949000000
4153434949000000ff
415343494900000020202020
END

### photoshop-raw-tags
# Tags with an ID above 0xf000 may have the name of the tag in the value.
for o in II MM; do
  perl $TOOLS/tiff.pl a.tif "$o
ifd A
0x10f string Canon
0xf001 string \"Too low? No: it works\"
0xfde8 string \"Owner's Name: Some One\"
0xfde9 string \"Serial Number: 12345\"
0xfdea string \"no name\"
0xfe4c string \"Lens: a: b: c\"
0xfe51 string \": empty\"
0xfe52 string \"---: only signs\"
0xfe53 string \"Make: other make\"
0xfe54 int16u 5
0xfe55 !string[100] 100000
0xfffe string \"Last-Tag's's: äöü\""
  exiftool -a -G1 -s -x System:all -x File:all a.tif; exiftool -a -u -v3 a.tif | grep -v 'File.*Date'; exiftool -a -H -D -t a.tif | grep -v File
  exiftool -a -G1 -s -OwnerName -SerialNumber -Lens -Warning a.tif $IMAGES/Canon.jpg a.tif
  exiftool -v2 -Artist=x -o b.tif a.tif; exiftool -a -G1 -s -x System:all -x File:all b.tif; exiftool -v2 -tagsFromFile a.tif -all:all -unsafe -o c.jpg $IMAGES/Writer.jpg; rm -f b.tif c.jpg
  exiftool -htmlDump a.tif
done

### large-values
# Binary data of more than 10 MB is only loaded if it is needed.
make() {
  perl $TOOLS/tiff.pl $1 "II
ifd A next=none
0x10f string Test
0x2bc !undef[#X] @X
0x8649 !undef[#X] @X
0x83bb !undef[#X] @X
0x8773 !undef[#X] @X
0x935c !undef[#X] @X
0xc634 !undef[#X] @X
0xc6d2 !undef[#X] @X
0xd000 !undef[#X] @X
0xea1c !undef[#X] @X
0x8769 int32u @E
ifd E next=none
0x927c !undef[#X] @X
0x9286 !undef[#X] @X
0xa500 !undef[#X] @X
data X \"$2\" x$3"
}
make a.tif 'abcdefghijklmnop' 655361
make b.tif 'abcdefghijklmnop' 655360
for f in a.tif b.tif; do
  echo "== $f"
  exiftool -a -G1 -s -x System:all $f | cut -c1-150; exiftool -a -u -G1 -s -x System:all $f | cut -c1-150; exiftool -b -a -x System:all $f | cksum; exiftool -b -u -a -x System:all $f | cksum
  exiftool -b -Padding -a $f | cksum; exiftool -b -MakerNoteUnknownBinary -a $f | cksum; exiftool -b -ImageSourceData $f | cksum; exiftool -b -DNGPrivateData -a $f | cksum; exiftool -a -j -b -x System:all -x UserComment $f | cksum
  exiftool -a -v3 $f | grep -v 'File.*Date' | cksum; exiftool -a -v1 $f | grep -v 'File.*Date' | cut -c1-150
  exiftool -a -U -s $f -UserComment -Padding -Exif_0xd000 | cut -c1-100
  exiftool -tagsFromFile $f -all:all -o c.jpg $IMAGES/Writer.jpg; exiftool -a -G1 -s -x System:all c.jpg | cut -c1-120; rm -f c.jpg
  exiftool -tagsFromFile $f '-Artist<UserComment' -Padding -unsafe -o c.jpg $IMAGES/Writer.jpg; exiftool -a -G1 -s -Artist -Padding c.jpg | cut -c1-120; rm -f c.jpg
  exiftool -Artist=x -o c.tif $f; cksum c.tif; rm -f c.tif
  exiftool -htmlDump $f | cksum
done

### unreadable-values
# Values outside of the file, and more data than there is.
for o in II MM; do
  for m in 'jpeg' '' ; do
    for v in '0x9286 !undef[100] 4294967280' '0x9286 !undef[4294967295] 100' '0x935c !undef[100] @X' '0x935c !undef[11000000] @X' '0x935c !undef[100] 100000' '0xc634 !undef[100] @X' '0x83bb !undef[100] @X' '0xd001 !undef[100] @X' '0x9286 !int32u[1073741824] @X' '0x100 !int16u[0] 7' '0x11a !rational64u[2] 5' '0x927c !undef[50] @X' '0x2bc !undef[5000] @X' '0x8649 !undef[30] 3' '0x4746 !string[5] 0' '0x111 !int32u[7] 4'; do
      perl $TOOLS/tiff.pl a.tif "$o
$m
ifd A
0x10f string Test
$v
0xffff string end
data X \"abcdefghij\""
      echo "== $o $m $v"
      exiftool -a -G1 -s -x System:all -x File:all a.tif; exiftool -v3 a.tif | grep -v 'File.*Date'; exiftool -validate -warning -a a.tif
      exiftool -v2 -Artist=x -o b.tif a.tif; exiftool -a -G1 -s -x System:all -x File:all b.tif; rm -f b.tif
      exiftool -htmlDump a.tif
    done
  done
done

### wrong-format-of-offsets
# Offsets must be integers.
for o in II MM; do
  for v in '0x8769 string abc' '0x8769 rational64u 26/1' '0x8769 undef abcd' '0x8769 float 38' '0x14a double 38 38' '0x201 string 100' '0x111 rational64u 8/1' '0x8825 int8u 38' '0x8769 int16u 38' '0x8769 int32s 38' '0x8769 ifd 38' '0x100 ifd 38' '0x8773 ifd 38' '0x927c ifd 38' '0xc634 13 38' '0x8769 14 38' '0x8769 16 38' '0x8769 0 38' '0x8769 99 38'; do
    for m in 'jpeg' '' ; do
      perl $TOOLS/tiff.pl a.tif "$o
$m
ifd A
0x10f string Test
$v
0xffff string end
raw 0100020101000200000001010000000000000000000000000000"
      echo "== $o $m $v"
      exiftool -a -G1 -s -x System:all -x File:all a.tif; exiftool -v3 a.tif | grep -v 'File.*Date'; exiftool -validate -warning -a a.tif; exiftool -validate -v a.tif | grep -v 'File.*Date'
      exiftool -v2 -Artist=x -o b.tif a.tif; exiftool -a -G1 -s -x System:all -x File:all b.tif; rm -f b.tif
      exiftool -htmlDump a.tif
    done
  done
done

### many-values
# Arrays with more than 500, 100000 and 2000000 numbers.
for i in '0x12d int16u 196608 4' '0x12d int16u 196607 4' '0x140 int16u 100001 4' '0x140 int16u 501 4' '0xd002 int16u 500 4' '0xd002 int16u 501 4' '0xd002 int16u 100001 4' '0xd002 int8u 2000001 8' '0x100 int32u 2000001 2' '0x100 int32u 2000000 2' '0xc618 int16u 65536 4' '0xc618 int16u 1000 4' '0x83bb undef 3000000 8' '0xd002 string 3000000 8'; do
  set -- $i
  for m in '' jpeg; do
    [ "$m" = jpeg ] && [ $3 -gt 100000 ] && continue
    perl $TOOLS/tiff.pl a.tif "II
$m
ifd A
0x10f string Test
$1 !$2[$3] @X
0xffff string end
data X \"abcdefgh\" x$(($3 / $4 + 1))"
    echo "== $m $i"
    exiftool -a -G1 -s -x System:all -x File:all a.tif | cut -c1-150; exiftool -m -a -u -G1 -s -x System:all -x File:all a.tif | cksum
    exiftool -v a.tif | grep -v 'File.*Date' | cut -c1-150;  exiftool -v3 -m a.tif | grep -v 'File.*Date' | cksum
    exiftool -validate -warning -a a.tif; exiftool -htmlDump a.tif | cut -c1-500 | cksum
    exiftool -tagsFromFile a.tif -all:all -unsafe -o c.jpg $IMAGES/Writer.jpg; exiftool -a -G1 -s -x System:all c.jpg | cut -c1-120; rm -f c.jpg
    exiftool -Artist=x -o c.tif a.tif; cksum c.tif; rm -f c.tif
  done
done

### several-sizes-of-previews
# A preview or thumbnail has one offset and one length. With more values Perl uses the first
# number of the text, and gives a warning when it does this for the first time.
while read -r head offsets sizes; do
  for tags in '0x201 0x202' '0x111 0x117'; do
    set -- $tags
    perl $TOOLS/tiff.pl a.tif "$(echo $head | tr , '\n')
ifd A next=B
0x10f string Canon
0x110 string TEST
$1 int32u $(echo $offsets | tr , ' ')
$2 int32u $(echo $sizes | tr , ' ')
ifd B
0x103 int16u 6
0x201 int32u $(echo $offsets | tr , ' ')
0x202 int32u $(echo $sizes | tr , ' ')
hex P ffd8ffdb x50"
    echo "== $head $offsets $sizes $tags"
    exiftool -a -G1 -s -Warning -PreviewImage -ThumbnailImage -JpgFromRaw -OtherImage a.tif
    exiftool -validate -a -s -Warning a.tif
    exiftool -b -PreviewImage -ThumbnailImage a.tif | od -An -tx1 | head -3
    exiftool -if '$ThumbnailImage' -s3 -FileType a.tif
  done
done <<'END'
II,jpeg @P 200,200
II,jpeg @P,@P 200
MM,jpeg @P,@P 200,100
MM @P 200,200
MM @P,@P 200,200
II @P,0 100
II,jpeg 100000,5 200,5
MM 100000,5 200,5
END

### bad-resources-of-photoshop-documents
# The document data block of Photoshop in a TIFF file. A wrong type of a resource is reported twice.
for d in 'bad' '8BIM' '8BIMLayr' '8BIMLayr\0\0\0\004\0\0\0\0' '8BIMLayr\0\0\0\004\0\0\0\0junkLayr\0\0\0\0' \
         '8BIMLayr\0\0\0\004\0' 'MIB8ryaL\004\0\0\0\0\0\0\0MIB8\001\002\003\004\0\0\0\0'; do
  for o in II MM; do
    h=$(printf "Adobe Photoshop Document Data Block\\0$d" | od -An -v -tx1 | tr -d ' \n')
    perl $TOOLS/tiff.pl a.tif "$o
ifd A
0x935c undef hex:$h"
    echo "== $o $d"
    exiftool -a -G1 -s -Warning a.tif; exiftool -validate -Warning -a -s a.tif; exiftool -v3 a.tif | grep -v 'File.*Date'
    exiftool -Artist=me -o - a.tif | exiftool -a -G1 -s -Artist -Warning -
  done
done
