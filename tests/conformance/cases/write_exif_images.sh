# Writing of image data, thumbnails and unusual tags in EXIF data.

### tags-without-format
# Tags of a configuration file that can't be written, or have the format utf8.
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
        0xd009 => [ { Name => 'Uses1', Condition => '$$self{Member1} and $$self{Member1} eq "1 0 2 0"', Writable => 'string', WriteGroup => 'IFD0' },
            { Name => 'Uses2', Condition => '$$self{Member2} and $$self{Member2} eq "<a>"', Writable => 'string', WriteGroup => 'IFD0' },
            { Name => 'Uses3', Condition => '$$self{Member3} and $$self{Member3} eq "code 5"', Writable => 'string', WriteGroup => 'IFD0' },
            { Name => 'UsesValue', Condition => '$$valPt =~ /^x/', Writable => 'string', WriteGroup => 'IFD0' },
            { Name => 'UsesNone', Writable => 'string', WriteGroup => 'IFD0' } ],
    },
);
1;
END
for f in $CORPUS/Writer.jpg $CORPUS/ExifTool.tif; do
  n=1
  while read -r args; do
    echo "== $args"
    n=$((n+1)); eval "exiftool -config c.txt $args -o $n.jpg $f"
    exiftool -config c.txt -a -G1 -s -IFD0:all $n.jpg | grep -i 'format\|utf\|member\|uses\|other'
    test -f $n.jpg && for a in '-Uses1=' '-Uses2=' '-Uses3=' '-UsesValue=' '-UsesNone=' '-Uses1=new' '-UsesNone=new' '-ExifIFD:UsesValue=new' '-wm w -UsesValue=y' '-Member2=b' '-Member3=6'; do
      echo "-- $a"; exiftool -config c.txt $a -o - $n.jpg | exiftool -config c.txt -a -G1 -s -Uses* -Member* -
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
-UsesNone=none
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
0x100 int16u 4;0x101 int16u 4;0x102 int16u 8 8 8;0x115 int16u 3;0x111 int32u @D;0x117 int32u 48
0x100 int16u 4;0x101 int16u 4;0x102 int16u 8 8 8;0x115 int16u 3;0x111 int32u @D;0x117 int32u 47
0x100 int16u 4;0x101 int16u 4;0x111 int16u @D;0x117 int16u 16
0x100 int16u 4;0x101 int16u 4;0x111 int16u @D @D @D;0x117 int16u 16 8 4
0x100 int16u 4;0x101 int16u 4;0x111 int16u @D @D @D;0x117 int8u 16 8 4
0x100 int16u 4;0x101 int16u 4;0x111 double @D;0x117 double 16
0x100 int16u 4;0x101 int16u 4;0x111 double inf;0x117 double 16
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
