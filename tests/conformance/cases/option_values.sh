# Values of options, and what configuration files can add to them.

### global-time-shift
cat > a.xmp <<'END'
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
<rdf:Description rdf:about='' xmlns:xmp='http://ns.adobe.com/xap/1.0/' xmlns:exif='http://ns.adobe.com/exif/1.0/' xmlns:photoshop='http://ns.adobe.com/photoshop/1.0/'
 xmp:CreateDate='2024-01-31T23:59:59.96+02:00' xmp:ModifyDate='2024-02-29T12:00:00' xmp:MetadataDate='2024-03' exif:DateTimeOriginal='2023-12-31T23:59:59.999Z' photoshop:DateCreated='2024'/>
</rdf:RDF></x:xmpmeta>
END
for s in 1 -1 +1:30 '1:0 0' '-0:1:0 0' 'CreateDate+1' 'CreateDate-1' 'XMP:CreateDate-0:1:0 0' 'XMP-xmp:ModifyDate+0:1:0 0' '0XMP:1XMP-xmp:ModifyDate+0:1:0 0' \
  'EXIF:CreateDate+0:1:0 0' 'NoSuchTag+1' 'CreateDate' 'createdate+0:1:0 0' 'Create-Date+1' abc '1:2:3 4:5:6.5' '0:0:0 0:0:0' 'CreateDate+' '-' '+'; do
  echo "== $s"; exiftool -globalTimeShift "$s" -a -s -G1 -time:all -x System:all a.xmp
  exiftool -globalTimeShift "$s" -d '%Y-%m-%d %H:%M:%S%.2f' -s -time:all -x System:all a.xmp
done
exiftool -globalTimeShift 'CreateDate+0:1:0 0' -s -time:all -x System:all a.xmp $IMAGES/Canon.jpg $IMAGES/XMP.jpg a.xmp
cp a.xmp b.xmp; exiftool -globalTimeShift 'CreateDate+0:1:0 0' -tagsfromfile a.xmp '-xmp-dc:title<createdate' '-xmp-dc:source<modifydate' b.xmp; exiftool -s -xmp-dc:all b.xmp
exiftool -globalTimeShift '0:1:0 0' -tagsfromfile a.xmp '-xmp-dc:title<$modifydate $createdate' b.xmp; exiftool -s -xmp-dc:all b.xmp
exiftool -globalTimeShift '0:1:0 0' -tagsfromfile a.xmp '-xmp-dc:source<nodate' '-xmp-dc:title<createdate' '-xmp:date<modifydate' b.xmp; exiftool -s -xmp-dc:all b.xmp

### fractional-seconds
cat > a.xmp <<'END'
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
<rdf:Description rdf:about='' xmlns:xmp='http://ns.adobe.com/xap/1.0/' xmlns:exif='http://ns.adobe.com/exif/1.0/' xmlns:photoshop='http://ns.adobe.com/photoshop/1.0/'
 xmp:CreateDate='2024-01-31T23:59:59.96+02:00' xmp:ModifyDate='2024-02-29T23:59:59.999' xmp:MetadataDate='2024-12-31T23:59:59.9999' exif:DateTimeOriginal='2023-06-15T10:20:30.449Z' photoshop:DateCreated='2023-06-15T10:59:59.95'/>
</rdf:RDF></x:xmpmeta>
END
for f in '%f' '%.f' '%.0f' '%.1f' '%.2f' '%.3f' '%.6f' '%-f' '%-.1f' '%-3f' '%3f' '%.1f%.3f' '%%f' '%%%.1f' '%.1f %z' '%.1f %s' '%-.6f %:z' '%.20f' '%-.0f' '%S%.1f'; do
  echo "== $f"; exiftool -d "%Y-%m-%d %H:%M:%S$f" -s3 -time:all -x System:all a.xmp
done
exiftool -d %f -s3 -createdate $IMAGES/Canon.jpg; exiftool -api StrictDate -d %Y.%f -s -time:all $IMAGES/Canon.jpg -x System:all

### file-size-units
fill() { perl -e 'print "a" x shift' "$1"; }
for n in 0 1 999 1000 1023 1024 2047 2048 9999 10000 10239 10240 99999 1048575 1048576 2097151 2097152 9999999 10485759 10485760; do
  fill $n > a.txt; exiftool -s3 -fileSize a.txt; exiftool -s3 -api ByteUnit=Binary -fileSize a.txt; exiftool -s3 -api ByteUnit=SI -fileSize# a.txt
done
perl -e 'open F, ">", "b.txt"; binmode F; print F "x"; for (2000000000, 2147483647, 2147483648, 9999999999, 10737418239, 10737418240, 50000000000) { truncate F, $_; print "$_\n"; system "exiftool", "-s3", "-fast5", "-fileSize", "b.txt"; system qw(exiftool -s3 -fast5 -fileSize -api ByteUnit=Binary b.txt) }'
rm b.txt

### time-spans
for t in 0 1 5 59 59.5 60 61 119 120 3599 3600 3661 7200 86399 86400 90000 1000000 -5 abc 1e5 ''; do
  printf '<html xmlns:o="x"><head><!--[if gte mso 9]><xml><o:DocumentProperties><o:TotalTime>%s</o:TotalTime><o:Pages>3</o:Pages></o:DocumentProperties></xml><![endif]--></head></html>' "$t" > a.html
  printf '{\\rtf1{\\info{\\edmins%s}{\\title x}}}' "$t" > a.rtf; exiftool -s3 -TotalEditTime a.html a.rtf
done

### filter
cp $IMAGES/XMP.jpg a.jpg; exiftool -q -overwrite_original '-XMP-iptcExt:LocationShown={City=Bern,CountryName=Switzerland,Sublocation=[a|,b]}' -XMP:Subject=one -XMP:Subject=two -XMP-exif:Flash='{Fired=true,Mode=Auto}' a.jpg
for f in 's/e/E/g' 'uc' '$_ = uc' 'tr/a-z/A-Z/' 'undef $_' '$_ = undef if /^o/' '$_ = "x"' '$_ = length' 'die' '$_ .= "!" x 2' 's/(\d+)/<$1>/g' 'syntax error(' '$_ = $self->Options("Filter")'; do
  echo "== $f"; exiftool -api "filter=$f" -a -G1 -s -XMP-iptcExt:all -XMP:Subject -XMP:Flash -FNumber -ThumbnailImage a.jpg
  exiftool -api "filter=$f" -struct -j -XMP-iptcExt:all -XMP:Subject -XMP:Flash -FNumber# -ThumbnailImage a.jpg
done
exiftool -api 'filter=s/e/E/g' -b -ThumbnailImage a.jpg | cksum; exiftool -api 'filter=s/e/E/g' -p '$xmp:subject $flash $locationshown' a.jpg
exiftool -api 'filter=s/e/E/g' -api 'filter=' -xmp:subject a.jpg; exiftool -api 'filter=s/x/E/g' -if '$subject =~ /E/' -xmp:subject a.jpg
exiftool -api 'filter=s/n/N/g' -o b.xmp -tagsfromfile a.jpg -xmp:all; exiftool -xmp:all -a -s b.xmp

### escaped-values
exiftool -E -api filter='$_ .= "<é&\">"' -s -a -make -shutterspeed -aperture -lens -fov -subject $IMAGES/Canon.jpg $IMAGES/XMP.jpg
exiftool -ex -struct -a -xmp:all $IMAGES/XMP5.xmp; exiftool -E -j -struct -a -xmp:all $IMAGES/XMP5.xmp; exiftool -ec -n -xmp:all $IMAGES/XMP5.xmp

### no-warning
for i in 'x' 'Warning' 'unknown' '.' 'IFD0|IFD1' '^\[minor\]' '[' '(' ''; do
  exiftool -api "NoWarning=$i" -validate -warning -a $IMAGES/Canon.jpg; exiftool -api NoWarning=x -api "NoWarning=+$i" -validate -warning -a $IMAGES/Canon.jpg
  exiftool -api "NoWarning+=$i" -validate -warning -a $IMAGES/Canon.jpg; exiftool -api "NoWarning=$i" -v0 -o b.jpg -ISO=x -Model=y $IMAGES/Canon.jpg; rm -f b.jpg
done
exiftool -api NoWarning=Rating -api NoWarning+=ISO -api NoWarning+= -Rating=x -ISO=y -Make+=z -o d.jpg $IMAGES/Writer.jpg; exiftool -api NoWarning=xyz -api 'NoWarning+=[' -Rating=x -o e.jpg $IMAGES/Writer.jpg
exiftool -api NoWarning=+Rating -api NoWarning=+ISO -api NoWarning=+ -Rating=x -ISO=y -o c.jpg $IMAGES/Writer.jpg

### shortcuts-with-groups
cat > c.config <<'END'
%Image::ExifTool::UserDefined::Shortcuts = (
    Mine => ['EXIF:Make', '-Model', 'ISO', 'File:FileType'],
    Only => ['-ISO', '-Model'],
    One => 'Artist',
    Nested => ['Mine', 'Common'],
    Empty => [],
);
1;
END
for t in -Mine -XMP:Mine -EXIF:Mine '-Mine#' '-EXIF:Mine#' --Mine --EXIF:Mine -Only --Only -EXIF:Only -One -EXIF:One --One -Nested -EXIF:Nested -Empty --Empty -MINE '-1EXIF:ISO:Mine'; do
  echo "== $t"; exiftool -config c.config -a -G1 -s "$t" $IMAGES/Canon.jpg; exiftool -config c.config -a -G1 -s -EXIF:all "$t" $IMAGES/Canon.jpg | cksum
done
cp $IMAGES/Writer.jpg a.jpg
for t in '-x XMP:Mine' '-x EXIF:Mine' '-x Mine' '-x *:ISO' '-x all:Make' '-x EXIF:all' '-x IFD0:M*' '-x b=d:ISO' '-x only' '-x *:mine'; do
  echo "== $t"; exiftool -config c.config -a -G1 -s -exif:all $t $IMAGES/Canon.jpg; exiftool -config c.config -a -G1 -s -mine -iso -model $t $IMAGES/Canon.jpg
done
for t in '-One<Make' '-XMP-dc:Title<One' '-Mine<Make' '-Make>Mine' '-Make>XMP:Mine' '-Make>One#' '-Make>Only' '-Mine>One' '-Mine<$Make' '-One<$Make' '-XMP:Mine>EXIF:Mine' '-Only<Make' '-Empty<Make' '-Make>Empty' '-One+<Make' '-Make+>One' '-Make->One' \
  '-EXIF:One<XMP:Mine#' '-Mine' '-XMP:Mine' '--Mine' '-One#<ISO'; do
  echo "== $t"; exiftool -config c.config -v2 -o - -tagsfromfile $IMAGES/Canon.jpg "$t" a.jpg | head -c 600 | strings | grep -v '^\*' | head -30
  exiftool -config c.config -o b.jpg -tagsfromfile $IMAGES/Canon.jpg "$t" a.jpg; exiftool -a -G1 -s -exif:all -xmp:all b.jpg; rm -f b.jpg
done
for t in -Mine=1 -One=x -XMP:One=x -Only=5 -Empty= '-EXIF:Mine=2' '-One+=y' '-Mine#=3'; do
  echo "== $t"; exiftool -config c.config -o b.jpg "$t" a.jpg; exiftool -a -G1 -s -exif:all -xmp:all b.jpg; rm -f b.jpg
done

### purge
for o in -purge -purge1 -purge2 -purge0 -PURGE3; do
  exiftool $o -u -a -G1 -s -maker*:all $IMAGES/Canon.jpg $IMAGES/Nikon.jpg | cksum; exiftool $o -U -a -G1 -s -x System:all $IMAGES/Canon.jpg $IMAGES/Canon.jpg $IMAGES/PNG.png $IMAGES/GoPro.jpg | cksum
  exiftool $o -u -ID3:all -a -G1 -s $IMAGES/MP3.mp3 -execute -u -a -G1 -s -x System:all $IMAGES/Matroska.mkv | cksum; exiftool $o -u -a -artist=me -o - $IMAGES/Writer.jpg | cksum
  echo "== $o"; exiftool $o -s -make -iso $IMAGES/Canon.jpg
done
