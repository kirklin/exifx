# Directories in unusual places, and what follows after them.

### illegal-size-of-ifd
# An IFD with 1 or 3 bytes after the entries isn't read.
for o in II MM; do
  for n in '' 00 0000 000000 00000000 0000000000; do
    for j in '' jpeg; do
      perl $TOOLS/tiff.pl a.tif "$o
$j
ifd A next=none
0x10f string ab
0x110 int16u 5
raw $n"
      echo "== $o $j '$n'"
      exiftool -a -G1 -s -x System:all -x File:all a.tif; exiftool -v2 a.tif | grep -v 'File.*Date'; exiftool -htmlDump a.tif; exiftool -v2 -Artist=x -o b.tif a.tif; exiftool -validate -warning -a a.tif; rm -f b.tif
      perl $TOOLS/tiff.pl a.tif "$o
$j
ifd A
0x10f string ab
0x8769 int32u @E
ifd E next=none
0x9000 undef 0230
raw $n"
      exiftool -a -G1 -s -x System:all -x File:all a.tif; exiftool -v2 -Artist=x -o b.tif a.tif; rm -f b.tif
    done
  done
done

### too-many-directories
# Only some of the offsets are used if there are many.
for o in II MM; do
  for v in '0x14a int32u @S @S1 @S @S1 @S @S1 @S @S1 @S @S1 @S @S1' '0x14a int32u @S @S1 @S2' '0x8769 int32u @S @S1' '0x8825 int32u @S @S1 @S2' '0xa005 int32u @S @S1' '0x14a int32u 0 0 0 0 0 0 0 0 0 0 0' '0x14a int32u 100000 @S' '0x14a ifd @S @S1' '0x14a int16u @S @S1' '0x14a int32s -5 @S' '0xc6f5 int32u @S @S1' '0xfe00 int32u @S @S1'; do
    for m in '' jpeg; do
      # (ExifTool can't read a camera profile in a JPEG file at all)
      [ "$m" = jpeg ] && [ "${v%% *}" = 0xc6f5 ] && continue
      perl $TOOLS/tiff.pl a.tif "$o
$m
ifd A
0x10f string Test
$v
ifd S
0x100 int16u 1
0xfe int32u 1
ifd S1 next=S2
0x100 int16u 2
ifd S2 next=BAD
0x100 int16u 3
0x101 int16u 4
raw 00000000
data BAD \"no directory here\""
      echo "== $o $m $v"
      exiftool -a -G1:4 -s -x System:all -x File:all a.tif; exiftool -v3 a.tif | grep -v 'File.*Date'; exiftool -validate -warning -a a.tif
      exiftool -v2 -Artist=x -o b.tif a.tif; exiftool -a -G1 -s -x System:all -x File:all b.tif; rm -f b.tif
      exiftool -htmlDump a.tif
    done
  done
done

### chained-ifd-after-subifd
# The pointer after a SubIFD is only used if there is a good IFD.
for o in II MM; do
  for m in '' jpeg; do
    for n in 'ifd X
0x100 int16u 1
0x101 int16u 2' 'ifd X
0x100 int16u 1' 'ifd X
0x101 int16u 1
0x100 int16u 2' 'ifd X
0x100 int16u 1
0x101 0 2' 'ifd X
0x100 int16u 1
0x101 14 2' 'ifd X
0x100 int16u 1
0x101 int16u[0] 2' 'ifd X count=64
0x100 int16u 1
0x101 int16u 2' 'ifd X count=5
0x100 int16u 1
0x101 int16u 2' 'data X "x"' 'ifd X next=S
0x100 int16u 1
0x101 int16u 2' 'ifd X next=A
0x100 int16u 1
0x101 int16u 2'; do
      perl $TOOLS/tiff.pl a.tif "$o
$m
ifd A next=X
0x10f string Test
0x14a int32u @S
ifd S next=X
0x100 int16u 1
0xfe int32u 1
$n"
      echo "== $o $m $n"
      exiftool -a -G1:4 -s -x System:all -x File:all a.tif; exiftool -v3 a.tif | grep -v 'File.*Date'; exiftool -validate -warning -a a.tif
      exiftool -v2 -Artist=x -o b.tif a.tif; exiftool -a -G1 -s -x System:all -x File:all b.tif; rm -f b.tif
      exiftool -SubIFD:all= -o b.tif a.tif; exiftool -a -G1 -s -x System:all -x File:all b.tif; rm -f b.tif
      exiftool -IFD1:all= -o b.tif a.tif; exiftool -a -G1 -s -x System:all -x File:all b.tif; rm -f b.tif
      exiftool -htmlDump a.tif
    done
  done
done

### bad-start-of-directory
# Directories that are outside of the EXIF segment of a JPEG, and maker notes that are too short.
for o in II MM; do
  for v in '0x8769 int32u 100000' '0x8769 int32u 4294967000' '0x8825 int32u @Z' '0x8825 int32u @Z-1' '0x8825 int32u @Z-2' '0x8825 int32u 0' '0x14a int32u 65000' '0x8769 int32u @F' '0x8769 int32u @F1' '0x8769 int32u @F2' '0x8769 int32u @F3' '0x8769 int32u @F4' '0x8769 int32u @F5'; do
    for m in '' jpeg; do
      perl $TOOLS/tiff.pl a.tif "$o
$m
ifd A
0x10f string Test
0x110 string $v
$v
ifd F
0x9000 undef 0230
0x927c undef FUJIFILM
ifd F1
0x927c undef hex:46554a4946494c4d0c0000
ifd F2
0x927c undef hex:46554a4946494c4d0c000000
ifd F3
0x927c undef hex:46554a4946494c4d64000000010000100200040000003031323300000000
ifd F4
0x927c undef hex:46554a4946494c4d0c000000010000000700040000003031323300000000
ifd F5
0x927c undef hex:46554a4946494c4dffffffff010000000700040000003031323300000000
hex Z 0000"
      echo "== $o $m $v"
      exiftool -a -G1:4 -s -x System:all -x File:all a.tif; exiftool -v3 a.tif | grep -v 'File.*Date'; exiftool -v0 a.tif | grep -v 'File.*Date'; exiftool -validate -warning -a a.tif
      exiftool -v2 -Artist=x -o b.tif a.tif; exiftool -a -G1 -s -x System:all -x File:all b.tif; rm -f b.tif
      exiftool -m -MakerNotes= -Artist=x -o b.tif a.tif; exiftool -a -G1 -s -x System:all -x File:all b.tif; rm -f b.tif
      exiftool -htmlDump a.tif
    done
  done
done

### cr3-maker-notes-in-exif
# Maker notes belong to another part of CR3 files.
for o in II MM; do
  for o2 in II MM; do
    perl $TOOLS/tiff.pl a.tif "$o
ifd A next=none
0x9000 undef 0230
0x927c !undef[#N] @N
ifd N order=$o2 next=none
0x6 string Canon maker notes"
    perl $TOOLS/tiff.pl n.tif "$o2
ifd A next=none
0x6 string Canon"
    perl $TOOLS/tiff.pl i.tif "$o
ifd A next=none
0x10f string Canon
0x110 string EOS R5"
    perl -e 'binmode STDOUT; local $/; sub atom { my ($t, @d) = @_; my $d = join "", @d; pack("N", 8 + length $d) . $t . $d }
      sub file { open my $f, "<", shift; binmode $f; <$f> }
      print atom("ftyp", "crx \0\0\0\1crx isom"), atom("moov", atom("uuid", pack("H*", "85c0b687820f11e08111f4ce462b6a48"), atom("CNCV", "CanonCR3_001/00.09.00/00.00.00"), atom("CMT1", file("i.tif")), atom("CMT2", file("a.tif")), atom("CMT3", file("n.tif")))), atom("mdat", "data")' > a.cr3
    exiftool -a -G1 -s -x System:all a.cr3; exiftool -v3 a.cr3 | grep -v 'File.*Date'; exiftool -validate -warning -a a.cr3
    exiftool -v2 -Artist=x -o b.cr3 a.cr3; exiftool -a -G1 -s -x System:all b.cr3; rm -f b.cr3
  done
done 2>&1

### mwg-ignores-other-exif
# With -use MWG, EXIF in the Photoshop data is ignored.
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(13, PS, photoshop(0x422 => exif("MM", 0x10e => "from Photoshop", 0x13b => "Art"))), app(1, EXIF, exif("II", 0x10e => "from EXIF")))'
perl $TOOLS/blocks.pl b.jpg 'jpeg(app(13, PS, photoshop(0x422 => exif("MM", 0x10e => "from Photoshop"))))'
perl $TOOLS/blocks.pl c.jpg 'jpeg(app(1, EXIF, exif("II", 0x10e => "first")), app(1, EXIF, exif("II", 0x10e => "second")))'
perl $TOOLS/blocks.pl d.jpg 'jpeg(app(1, EXIF, exif("II", 0x10e => "from EXIF")), app(13, PS, photoshop(0x422 => exif("MM", 0x10e => "from Photoshop"), 0x423 => exif("MM", 0x10e => "again"))))'
for f in a.jpg b.jpg c.jpg d.jpg; do
  echo "== $f"
  exiftool -a -G1 -s -EXIF:all -Warning $f; exiftool -use MWG -a -G1:2 -s -EXIF:all -MWG:all -Warning $f; exiftool -validate -warning -a $f; exiftool -use MWG -validate -warning -a $f
  exiftool -v2 -use MWG $f | grep -v 'File.*Date'
  exiftool -use MWG -Description=new -o n$f $f; exiftool -a -G1 -s -ImageDescription -Warning n$f
  exiftool -Artist=new -v2 -o m$f $f; exiftool -a -G1 -s -Artist -ImageDescription -Warning m$f
done

### leica-trailer
# The maker notes of some Leica cameras are after the image.
for m in 'S2' 'LEICA M (Typ 240)' 'LEICA M MONOCHROM (Typ 246)' 'x'; do
  for h in 4c4549434100 4c454943410002ff; do
    perl $TOOLS/tiff.pl a.jpg "II
jpeg
ifd A
0x10f string Leica Camera AG
0x110 string $m
0x8769 int32u @E
ifd E
0x9000 undef 0230
0x927c !undef[200] @H
0x9286 undef x
trailer
hex H 4c454943410002ff
ifd N
0x300 undef preview
0x303 string lens of the camera
0x304 int32u 5
0x311 !int32u[1] 55
hex P 00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000"
    echo "== $m $h"
    exiftool -a -G1 -s -x System:all -x File:all a.jpg; exiftool -fast -a -G1 -s -x System:all -x File:all a.jpg; exiftool -v a.jpg | grep -v 'File.*Date'; exiftool -v3 a.jpg | grep -v 'File.*Date'; exiftool -v -fast a.jpg | grep -v 'File.*Date'
    exiftool -validate -warning -a a.jpg; exiftool -htmlDump a.jpg
    exiftool -v3 -Artist=x -o b.jpg a.jpg; exiftool -a -G1 -s -x System:all -x File:all b.jpg; cksum b.jpg; rm -f b.jpg
    exiftool -trailer= -o b.jpg a.jpg; exiftool -a -G1 -s -x System:all -x File:all b.jpg; rm -f b.jpg
    exiftool -MakerNotes= -o b.jpg a.jpg; exiftool -a -G1 -s -x System:all -x File:all b.jpg; rm -f b.jpg
    exiftool -b -MakerNotes a.jpg | cksum
  done
done

### negative-offsets-of-maker-notes
# The -F option may move the offsets before the start of the file.
for o in II MM; do
  perl $TOOLS/tiff.pl a.tif "$o
ifd A
0x10f string Canon
0x110 string Canon EOS
0x8769 int32u @E
ifd E
0x927c !undef[#N] @N
0x9286 undef after
ifd N
0x1 int16u 5 6 7 8 9
0x6 string Canon maker notes
0x7 string Firmware 1.1
0x9 string Owner"
  for i in -100000 -200 -20 -8 -1 0 1 8 100000 ''; do
    echo "== $o $i"
    exiftool -F$i -a -G1 -s -x System:all a.tif; exiftool -v3 -F$i a.tif | grep -v 'File.*Date'; exiftool -F$i -htmlDump a.tif
    exiftool -F$i -v2 -Artist=x -Canon:OwnerName=me -o b.tif a.tif; exiftool -a -G1 -s -x System:all b.tif; rm -f b.tif
    exiftool -F$i -tagsFromFile a.tif -all:all -MakerNotes -o c.jpg $IMAGES/Writer.jpg; exiftool -a -G1 -s -x System:all c.jpg; rm -f c.jpg
  done
done

### directory-names-from-groups
# A directory without a name gets the family 1 group of its tag, but a tag has no default groups until
# somebody asks for them. So in the second file, the maker notes of Pentax in IFD0 may be in "IFD0", and then
# their next directory is IFD1. The test for ${EXIF:all} stops at the first tag that is in the group.
for h in MM II; do
  perl $TOOLS/tiff.pl a.jpg "$h
jpeg
ifd A next=B
0x10f string Pentax
0x110 string K10D
0x8769 int32u @E
0xc634 !int8u[#P] @P
hex P 50454e54415820004d4d0001000600020000000461626300
ifd E
0x829a rational64u 1/125
0xa001 int16u 1
ifd B
0x103 int16u 6"
  for a in '-Artist<${EXIF:all;s/,.*//}' '-Artist<$EXIF:all' '-Artist<EXIF:all' '-Artist<$EXIF:Make' '-Artist<${EXIF:Make;s/,.*//}' '-Artist<$All:Make' '-Artist<$MakerNotes:all' \
      '-Artist<$IFD0:all' '-Artist<$Pentax:all' '-Artist<$All:All' '-Artist<$XMP:all' -Make -all:all -IFD0:all -EXIF:Make; do
    echo "== $h $a"
    exiftool "$a" -tagsFromFile @ -o b.jpg a.jpg; rm -f b.jpg
    exiftool -tagsFromFile @ "$a" -tagsFromFile @ -all:all -o b.jpg a.jpg; rm -f b.jpg
  done
  exiftool -a -G1 -s -Warning a.jpg a.jpg; exiftool -p '$EXIF:all $filename' a.jpg a.jpg; exiftool -p '$pentax:all $filename' a.jpg a.jpg
  exiftool -if '$EXIF:all' -Warning -a a.jpg a.jpg; exiftool -api makernotes=1 -if '$EXIF:Make' -Warning -a a.jpg a.jpg; exiftool -api makernotes=1 -a -G1 -Warning a.jpg a.jpg
done

### maker-notes-at-start-of-file
# If maker notes can't be read completely, the number of entries is corrected in memory. This changes other data
# only if it was read together with the maker notes.
while read -r o n; do
  for f in a.tif a.jpg; do
    perl $TOOLS/tiff.pl $f "$o
$(test $f = a.jpg && echo jpeg)
ifd A
0x10f string SONY
0x110 string DSLR-A100
0x8769 int32u @E
ifd E
0x9000 undef 0220
0x927c !undef[$n] 0
0xa001 int16u 1"
  done
  cp a.tif a.exif
  echo "== $o $n"
  exiftool -a -G1 -s -u -EXIF:all -MakerNotes:all -Warning a.tif a.jpg a.exif
  for f in a.tif a.jpg a.exif; do
    exiftool -htmlDump -U $f; exiftool -b -EXIF -MakerNotes $f | od -An -tx1
    exiftool -Artist=x -o b.tif $f; rm -f b.tif
  done
done <<'END'
II 10
MM 13
II 14
MM 26
II 38
MM 60
END
