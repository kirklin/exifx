# Writing of image data, thumbnails and unusual tags in EXIF data.

### tags-without-format
# Tags of a configuration file that can't be written, have the format utf8, or are used in the conditions of others.
cat > c.txt <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Exif::Main' => {
        0xd001 => { Name => 'NoFormat', Writable => 1 },
        0xd002 => { Name => 'NoFormatIFD0', Writable => 1, WriteGroup => 'IFD0' },
        0xd003 => { Name => 'UtfText', Writable => 'utf8', WriteGroup => 'IFD0' },
        0xd004 => { Name => 'UtfText2', Writable => 'string', Format => 'utf8', WriteGroup => 'IFD0' },
        0xd005 => { Name => 'OtherFormat', Writable => 'int32u', Format => 'int8u', Count => 4, WriteGroup => 'IFD0' },
        0xd006 => { Name => 'Member1', Writable => 'int16u', Format => 'int8u', Count => -1, WriteGroup => 'IFD0', DataMember => 'Member1' },
        0xd007 => { Name => 'Member2', Writable => 'string', WriteGroup => 'IFD0', DataMember => 'Member2', RawConv => '$$self{Member2} = "<$val>"; $val' },
        0xd008 => { Name => 'Member3', Writable => 'int16u', WriteGroup => 'IFD0', DataMember => 'Member3', RawConv => sub { my ($val, $et) = @_; $$et{Member3} = "code $val"; return $val; } },
        0xd009 => { Name => 'Uses1', Condition => '$$self{Member1} and $$self{Member1} eq "1 0 2 0"', Writable => 'string', WriteGroup => 'IFD0' },
        0xd00a => { Name => 'Uses2', Condition => '$$self{Member2} and $$self{Member2} eq "<a>"', Writable => 'string', WriteGroup => 'IFD0' },
        0xd00b => { Name => 'Uses3', Condition => '$$self{Member3} and $$self{Member3} eq "code 5"', Writable => 'string', WriteGroup => 'IFD0' },
        0xd00c => { Name => 'UsesValue', Condition => '$$valPt =~ /^x/', Writable => 'string', WriteGroup => 'IFD0' },
    },
);
1;
END
for f in $IMAGES/Writer.jpg $IMAGES/ExifTool.tif; do
  n=1; e=${f##*.}
  while read -r args; do
    echo "== $e $args"
    n=$((n+1)); eval "exiftool -config c.txt $args -o $n.$e $f"
    test -f $n.$e || continue
    exiftool -config c.txt -a -G1 -s -IFD0:all $n.$e | grep -i 'format\|utf\|member\|uses\|other'
    for a in '-Uses1=' '-Uses2=' '-Uses3=' '-UsesValue=' '-Uses1=new' '-ExifIFD:UsesValue=new' '-wm w -UsesValue=y' '-Member2=b' '-Member3=6'; do
      echo "-- $a"; exiftool -config c.txt $a -o - $n.$e | exiftool -config c.txt -a -G1 -s -Uses* -Member* -
    done
  done <<'END'
-NoFormat=1
-NoFormatIFD0=1 -IFD0:NoFormat#=2
-UtfText=Größe -UtfText2=Größe
-charset EXIF=Latin -UtfText=Größe -UtfText2=Größe -Artist=Größe
-OtherFormat='1 2 3 4'
-Member1='1 0 2 0' -Uses1=x
-Member2=a -Uses2=x2
-Member3=5 -Uses3=text
-UsesValue=xyz
-UsesValue=none
END
done

### tag-conditions-with-values
# To delete a tag, its value may be needed to find out which tag it is.
for o in II MM; do
  while read -r d v; do
    perl $TOOLS/tiff.pl a.tif "$o
ifd A
0x10f string PENTAX
0x110 string K10D
0xc634 $v
0x8769 int32u @E
ifd E
0x9000 undef 0220
0xc634 $v"
    for a in -DNGAdobeData= -DNGPrivateData= -MakerNotePentax= -MakerNotePentax5= -SR2Private= -ExifIFD:DNGAdobeData= -IFD0:DNGAdobeData= -IFD0:DNGPrivateData= \
        -ExifIFD:DNGPrivateData= '-wm cg -DNGPrivateData=' -DNGPrivateData=x '-DNGPrivateData=x -DNGAdobeData=' -MakerNotes:all= '-m -EXIF:DNG*=' '-ExifIFD:DNGPrivateData=y -v3'; do
      echo "== $o $d $a"
      exiftool $a -o b.tif a.tif 2>&1 | grep -v 'File.*Date'; test -f b.tif && { exiftool -a -G1 -s -DNG* -MakerNotes* -SR2* -Warning b.tif; od -An -tx1 b.tif; rm -f b.tif; }
    done
  done <<'END'
adobe undef hex:41646f62650000112233445566778899
private undef hex:00112233445566778899aabbccddeeff
pentax undef hex:50454e54415820004d4d0001000600020000000461626300
END
done

### image-data-errors
# Too many samples, no sizes, both strips and tiles.
i=0
while read -r t; do
  i=$((i+1))
  for o in $([ $((i % 2)) = 0 ] && echo II || echo MM); do
    { echo $o; echo "ifd A"; echo "$t" | tr ';' '\n'; echo "hex D 00112233445566778899aabbccddeeff x8"; } > d.txt
    perl $TOOLS/tiff.pl a.tif "$(cat d.txt)"; perl $TOOLS/tiff.pl a.jpg "$(sed '1a\
jpeg' d.txt)"; cp a.tif a.arw; cp a.tif a.dng
    for f in a.tif $(echo a.jpg a.arw a.dng | cut -d' ' -f$((i % 3 + 1))); do
      echo "== $o $t $f"
      exiftool -validate -a -G1 -s -Warning -Error -Validate $f; exiftool -s -ImageDataHash $f; exiftool -api requesttags=imagedatahash -s -v3 $f | grep -i 'hash\|image data'
      exiftool -Artist=x -o b.tif $f; test -f b.tif && { od -An -tx1 b.tif; rm -f b.tif; }
      exiftool '-ThumbnailImage<=a.jpg' -o b.tif $f; test -f b.tif && { exiftool -a -G1 -s -ThumbnailImage -Warning b.tif; rm -f b.tif; }
      exiftool -XResolution=5 -ImageWidth=7 -o b.tif $f; test -f b.tif && rm -f b.tif
    done
  done
done <<'END'
0x100 int16u 4;0x101 int16u 4;0x103 int16u 1;0x111 int32u @D;0x115 int16u 1001;0x117 int32u 32
0x100 int16u 4;0x101 int16u 4;0x103 int16u 1;0x111 int32u @D
0x100 int16u 4;0x101 int16u 4;0x103 int16u 1;0x117 int32u 32
0x100 int16u 4;0x101 int16u 4;0x111 int32u @D;0x117 int32u 16;0x144 int32u @D;0x145 int32u 16
0x100 int16u 4;0x101 int16u 4;0x111 int32u @D @D;0x117 int32u 16
0x100 int16u 4;0x101 int16u 4;0x111 int32u @D;0x117 int32u 16 16
0x100 int16u 4;0x101 int16u 4;0x111 int32u 9000 @D;0x117 int32u 16 16
END

### image-data-sizes
# Sizes that are wrong, and offsets with 16 bits.
i=0
while read -r t; do
  i=$((i+1))
  for o in $([ $((i % 2)) = 0 ] && echo II || echo MM); do
    { echo $o; echo "ifd A"; echo "$t" | tr ';' '\n'; echo "hex D 00112233445566778899aabbccddeeff x8"; } > d.txt
    perl $TOOLS/tiff.pl a.tif "$(cat d.txt)"; perl $TOOLS/tiff.pl a.jpg "$(sed '1a\
jpeg' d.txt)"; cp a.tif a.arw; cp a.tif a.dng
    for f in a.tif $(echo a.jpg a.arw a.dng | cut -d' ' -f$((i % 3 + 1))); do
      echo "== $o $t $f"
      exiftool -validate -a -G1 -s -Warning -Error -Validate $f; exiftool -s -ImageDataHash $f; exiftool -api requesttags=imagedatahash -s -v3 $f | grep -i 'hash\|image data'
      exiftool -Artist=x -o b.tif $f; test -f b.tif && { od -An -tx1 b.tif; rm -f b.tif; }
      exiftool '-ThumbnailImage<=a.jpg' -o b.tif $f; test -f b.tif && { exiftool -a -G1 -s -ThumbnailImage -Warning b.tif; rm -f b.tif; }
      exiftool -XResolution=5 -ImageWidth=7 -o b.tif $f; test -f b.tif && rm -f b.tif
    done
  done
done <<'END'
0x100 int16u 4;0x101 int16u 4;0x102 int16u 8 8 8;0x115 int16u 3;0x111 int32u @D;0x117 int32u 48
0x100 int16u 4;0x101 int16u 4;0x102 int16u 8 8 8;0x115 int16u 3;0x111 int32u @D;0x117 int32u 47
0x100 int16u 4;0x101 int16u 4;0x111 int16u @D;0x117 int16u 16
0x100 int16u 4;0x101 int16u 4;0x111 int16u @D @D @D;0x117 int16u 16 8 4
0x100 int16u 4;0x101 int16u 4;0x111 int16u @D @D @D;0x117 int8u 16 8 4
0x100 int16u 4;0x101 int16u 4;0x111 double @D;0x117 double 16
0x100 int16u 4;0x101 int16u 4;0x111 double inf;0x117 double 16
END

### image-data-formats
# Offsets and sizes with formats that are not allowed.
i=0
while read -r t; do
  i=$((i+1))
  for o in $([ $((i % 2)) = 0 ] && echo II || echo MM); do
    { echo $o; echo "ifd A"; echo "$t" | tr ';' '\n'; echo "hex D 00112233445566778899aabbccddeeff x8"; } > d.txt
    perl $TOOLS/tiff.pl a.tif "$(cat d.txt)"; perl $TOOLS/tiff.pl a.jpg "$(sed '1a\
jpeg' d.txt)"; cp a.tif a.arw; cp a.tif a.dng
    for f in a.tif $(echo a.jpg a.arw a.dng | cut -d' ' -f$((i % 3 + 1))); do
      echo "== $o $t $f"
      exiftool -validate -a -G1 -s -Warning -Error -Validate $f; exiftool -s -ImageDataHash $f; exiftool -api requesttags=imagedatahash -s -v3 $f | grep -i 'hash\|image data'
      exiftool -Artist=x -o b.tif $f; test -f b.tif && { od -An -tx1 b.tif; rm -f b.tif; }
      exiftool '-ThumbnailImage<=a.jpg' -o b.tif $f; test -f b.tif && { exiftool -a -G1 -s -ThumbnailImage -Warning b.tif; rm -f b.tif; }
      exiftool -XResolution=5 -ImageWidth=7 -o b.tif $f; test -f b.tif && rm -f b.tif
    done
  done
done <<'END'
0x100 int16u 4;0x101 int16u 4;0x111 double nan @D;0x117 double 16 16
0x100 int16u 4;0x101 int16u 4;0x111 rational64u @D/1;0x117 rational64u 16/1
0x100 int16u 4;0x101 int16u 4;0x111 rational64u 1/0;0x117 rational64u 16/1
0x100 int16u 4;0x101 int16u 4;0x111 string text;0x117 string 16
0x100 int16u 4;0x101 int16u 4;0x111 int32s -5;0x117 int32s 16
0x100 int16u 4;0x101 int16u 4;0x111 int32u @D;0x117 int32s -16
END

### thumbnail-with-unusual-offsets
# Replace, add and delete an image when the old tags have several values or another format.
perl $TOOLS/tiff.pl t.jpg "II
jpeg
ifd A
0x10e string thumb"
i=0
while read -r a b; do
  i=$((i + 1))
  for h in $(echo II MM,jpeg MM II,jpeg | cut -d' ' -f$((i % 4 + 1))); do
    perl $TOOLS/tiff.pl a.tif "$(echo $h | tr , '\n')
ifd A next=B
0x10f string Canon
0x110 string TEST
ifd B
0x103 int16u 6
0x201 $(echo $a | tr , ' ')
0x202 $(echo $b | tr , ' ')
hex P ffd8ffdb x20"
    for x in '-ThumbnailImage<=t.jpg' -ThumbnailImage= -Artist=x '-IFD1:XResolution=5 -m' '-IFD1:all= -IFD1:Make=x' '-IFD1:all= -m'; do
      echo "== $h $a $b $x"
      exiftool $x -o b.tif a.tif; test -f b.tif && { od -An -tx1 b.tif; rm -f b.tif; }
    done
  done
done <<'END'
int32u,@P int32u,80
int32u,@P int16u,80
int16u,@P int16u,80
int32u,@P,@P int32u,40,40
int32u,@P,@P int16u,40,40
int16u,@P,@P int16u,40,40
int32u,@P,@P int32u,80
int32u,@P int32u,40,40
int8u,@P int8u,80
int32u,@P int8u,80
int32s,@P int32s,80
double,@P double,80
float,@P float,80
rational64u,@P/1 rational64u,80/1
int32u,@P undef,80
string,900 string,80
int32u,100000 int32u,80
int32u,@P int32u,100
int32u,@P int32u,0
int32u,0 int32u,80
int32u[0], int32u[0],
END

### mandatory-tags-without-format
# A configuration file may replace a tag that must exist in a new directory.
for t in 0x0128 0x011a 0x0213 0x9000 0xa001 0x9101 0xa000 0x0103 0x0000 0x0001; do
  for d in "Name => 'Other'" "Name => 'Other', Writable => 'string'" "Name => 'Other', Writable => 'int8u', Format => 'int16u'" "Name => 'Other', Writable => 'int16u', Condition => 0" "Name => 'Other', Writable => 'float'"; do
    cat > c.txt <<END
%Image::ExifTool::UserDefined = ('Image::ExifTool::Exif::Main' => { $t => { $d } }, 'Image::ExifTool::GPS::Main' => { $t => { $d } });
1;
END
    echo "== $t $d"
    exiftool -config c.txt -Artist=x -ISO=5 -GPSAltitude=3 -InteropIndex=R98 -IFD1:Make=x -o a.exif; exiftool -a -G1 -s -H -EXIF:all a.exif; rm -f a.exif
  done
done

### panasonic-raw-data
# The raw data of Panasonic goes to the end of the file, and may have to stay at its place.
while read -r o space t; do
  perl $TOOLS/tiff.pl a.rw2 "$o
magic 0x55
header 88e774d8f8251d4d947a6e77822b5d6a
ifd A
0x1 int8u 48 51 48 48
0x2 int16u 4
$(echo "$t" | tr ';' '\n')
0x10f string Panasonic
0x110 string DC-GH6
0x8769 int32u @E
ifd E
0x9000 undef 0230
data F filler x20
align $space
hex D 00112233445566778899aabbccddeeff x80" 2>&1
  echo "== $o $space $t"
  exiftool -Artist=x -o b.rw2 a.rw2
  exiftool -m -Artist=a_longer_text_that_needs_more_space -Copyright=another_text -XMP:Title=x -o c.rw2 a.rw2
  exiftool -a -G1 -s -Strip* -Raw* -Warning -ImageDataHash -validate ?.rw2
  for f in b c; do test -f $f.rw2 && cksum <$f.rw2; rm -f $f.rw2; done
done <<'END'
II 4096 0x118 int32u @D
MM 4096 0x118 int32u @D
II 64 0x118 int32u @D
II 4096 0x118 int32u @D @D
MM 4096 0x118 int32u @D;0x117 int32u 0
II 4096 0x111 int32u 4294967295;0x117 int32u 0;0x118 int32u @D
MM 64 0x111 int32u 4294967295;0x117 int32u 1280;0x118 int32u @D
II 64 0x111 int32u @D;0x117 int32u 0;0x118 int32u @D
MM 64 0x111 int32u @D;0x117 int32u 1280
II 64 0x111 int32u 0;0x117 int32u 0;0x118 int32u @D
II 64 0x111 int32u @D @D;0x117 int32u 0 0;0x118 int32u @D
II 64 0x118 int32u 100000
MM 64 0x118 int32u 0
II 4096 0x118 int16u @D
MM 64 0x111 int32u @D
END

### sizes-with-special-code
# The writer uses 0xfeedfeed as the size of new data. A file may have this number too.
while read -r t; do
  for h in II MM,jpeg; do
    perl $TOOLS/tiff.pl a.tif "$(echo $h | tr , '\n')
ifd A next=B
0x10f string Canon
$(echo "$t" | tr ';' '\n')
0x8769 int32u @E
ifd E
0x9000 undef 0230
0x201 int32u @P
0x202 int32u 80
ifd B
0x103 int16u 6
$(echo "$t" | tr ';' '\n')
hex P ffd8ffdb x20"
    for x in -Artist=x '-ThumbnailImage<=a.tif' -ThumbnailImage= '-PreviewImage<=a.tif' '-OtherImage<=a.tif' '-JpgFromRaw<=a.tif'; do
      echo "== $h $t $x"
      cp a.tif a.cr2
      for f in a.tif a.cr2; do exiftool $x -o b.tif $f; test -f b.tif && { exiftool -a -G1 -s -Warning -*Image* b.tif; rm -f b.tif; }; done
    done
  done
done <<'END'
0x201 int32u @P;0x202 int32u 4277010157
0x201 int32u @P @P;0x202 int32u 4277010157 4277010157
0x201 int32u @P;0x202 double 4277010157
0x111 int32u @P;0x117 int32u 4277010157
0x111 int32u @P @P;0x117 int32u 80 4277010157
0x111 int32u @P;0x117 int32u 80;0x201 int32u @P;0x202 int32u 80
END

### preview-sizes-that-are-no-numbers
# If the size of a preview is a text, it is 0 as a number, but the preview is still moved to the end
# (so there must be other data after the maker notes).
while read -r h size; do
  perl $TOOLS/tiff.pl a.jpg "$(echo $h | tr , '\n')
ifd A
0x10f string CASIO
0x110 string EX-Z750
0x8769 int32u @E
ifd E next=T
0x9000 undef 0220
0x927c !undef[#MH+#M] @MH
0xa420 string 0123456789abcdef0123456789abcdef
ifd T
0x201 int32u @J
0x202 int32u #J
hex J ffd8ffdb x9
hex MH 515643000000
ifd M
0x3 $size
0x4 int32u @P
hex P ffd8ffdb x10"
  echo "== $h $size"
  exiftool -Artist=x -o b.jpg a.jpg
  exiftool '-PreviewImage<=a.jpg' -o c.jpg a.jpg
  exiftool -PreviewImage= -o d.jpg a.jpg
  exiftool -m -ISO=5 -o e.jpg a.jpg
  exiftool -a -G1 -s -Warning -Preview* ?.jpg
  for f in b c d e; do test -f $f.jpg && cksum <$f.jpg; rm -f $f.jpg; done
done <<'END'
II,jpeg undef hex:7b
MM,jpeg undef hex:7b
II undef hex:7b
II,jpeg undef hex:30
MM,jpeg undef hex:00
II,jpeg undef hex:3430
II,jpeg string text
MM string text
II,jpeg string 40
MM,jpeg string[0]
II,jpeg int8u 40
MM,jpeg int16u 40
II,jpeg int32u 40 40
II,jpeg double 40
MM,jpeg double 40.5
II double 40.5
MM,jpeg int32u 0
END

### dng-data-out-of-order
# Tags with a condition on the value can only be deleted after the value has been read, if the entries are not in
# order, or if there are several with the same ID.
n=0
while read -r o where t; do
  n=$((n+1)); mkdir $n; cd $n
  a=""; e=""; body="$(echo "$t" | tr ';' '\n')"
  if [ $where = IFD0 ]; then a="$body"; else e="$body"; fi
  perl $TOOLS/tiff.pl a.dng "$o
ifd A
0x10f string X
$a
0x8769 int32u @E
0xc612 int8u 1 4 0 0
ifd E
0x9000 undef 0220
$e
0xa001 int16u 1"
  echo "== $o $where $t"
  exiftool -DNGAdobeData= -o b.dng a.dng
  exiftool -DNGPrivateData= -Artist=x -o c.dng a.dng
  exiftool -DNGPrivateData= -DNGAdobeData= -o d.dng a.dng
  exiftool -MakerNotes:all= -o e.dng a.dng
  exiftool -a -G1 -s -u -Warning -DNG* -Artist ?.dng
  cd ..
done <<'END'
II IFD0 0xc634 undef hex:41646f62650000000000
MM IFD0 0xc634 undef hex:41646f62650000000000;0xc634 undef hex:41646f62650000000000
II IFD0 0xc640 undef abcdefgh;0xc634 undef hex:41646f62650000000000
MM IFD0 0xc634 undef abcdefgh;0xc634 undef hex:41646f62650000000000
II IFD0 0xc634 undef hex:41646f62650000000000;0xc634 undef abcdefgh
MM ExifIFD 0xc634 undef hex:41646f62650000000000
II ExifIFD 0xc640 undef abcdefgh;0xc634 undef hex:41646f62650000000000
MM ExifIFD 0xc634 undef hex:41646f62650000000000;0xc634 undef abcdefgh
END

### previews-with-several-offsets
# The offset of a preview in maker notes of Pentax is relative to the EXIF data, and it may have several values.
n=0
while read -r h start size; do
  n=$((n+1)); mkdir $n; cd $n
  perl $TOOLS/tiff.pl a.jpg "$h
jpeg
ifd A
0x10f string PENTAX
0x110 string K10D
0x8769 int32u @E
ifd E next=T
0x9000 undef 0220
0x927c !undef[#MH+#M] @MH
0xa420 string 0123456789abcdef0123456789abcdef
ifd T
0x201 int32u @J
0x202 int32u #J
hex J ffd8ffdb x9
hex MH 414f43004d4d
ifd M order=MM
0x2 int16u 640 480
0x3 $(echo $size | tr _ ' ')
0x4 $(echo $start | tr _ ' ')
hex P ffd8ffdb x10"
  echo "== $h $start $size"
  exiftool -Artist=x -o b.jpg a.jpg
  exiftool '-PreviewImage<=a.jpg' -o c.jpg a.jpg
  exiftool -PreviewImage= -o d.jpg a.jpg
  exiftool -m -Copyright=a_longer_text_than_before -o e.jpg a.jpg
  exiftool -a -G1 -s -Warning -Preview* -Copyright ?.jpg
  cd ..
done <<'END'
II int32u_@P int32u_40
MM int32u_@P int32u_40
MM int32u_@P_@P int32u_20_20
II int32u_@P_@P int32u_40
MM int32u_@P int32u_20_20
MM undef_data:P int32u_40
END
