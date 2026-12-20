# Files whose type isn't supported or can't be found, and unusual variants of TIFF files. Most of them are
# made by blocks.pl.

### types-without-a-reader
make() { perl $TOOLS/blocks.pl "$@"; }
make a.alias '"book\0\0\0\0mark\0\0\0\0abc"'; make a_AU.avc '"+A+V+C+abc"'; make a.bz2 '"BZh91AY&SYabc"'
make a.dex '"dex\n035\0abc"'; make a.dcx '"\xb1\x68\xde\x3aabc"'; make a.dwf '"(DWF V06.00)abc"'; make a.dwg '"AC1027\0abc"'
make a.dxf '"  0\nSECTION\n  2\nHEADER\n"'; make a.lri '"LELR \0abc"'; make a.php '"<?php echo 1;"'
make a.tar '"x" x 257, "ustar\0", "00"'; make a.wmf '"\x01\0\x09\0\0\x03abc"'; make b.wmf '"\xd7\xcd\xc6\x9a\0\0abc"'
cp a.php b.txt; cp a.tar c.jpg; cp a.dwg d; printf 'no such file' > e.dxf; printf 'no such file' > f.php
printf '\0\0\0\0' > g.dxf; printf 'ID3' > h.php; printf '\377\373\220\144' > i.php
for f in a.* a_* b.* c.* d e.* f.* g.* h.* i.*; do
  echo "== $f"; exiftool -a -G1 -s -x System:all $f; exiftool -fast3 -G1 -s -x System:all $f; exiftool -fast4 -G1 -s -x System:all $f
  exiftool -v0 -artist=me -o new_$f $f
done

### types-by-extension
cat > c.config <<'END'
%Image::ExifTool::UserDefined::FileTypes = ( QQQ => { Description => 'Q files', MIMEType => 'x/qqq' }, WWW => { Magic => 'WWW', Description => 'W files' } );
1;
END
printf 'abc' > a.dir; perl -e 'print "\xff\xfb\x90\x64" . "\0" x 413, "\xff\xfb\x90\x64" . "\0" x 413' > b.dir; cp b.dir b.mp3; cp b.dir b.xyz; : > c.dir; cp $IMAGES/Writer.jpg d.dir
printf 'abc' > a.qqq; cp b.dir b.qqq; cp $IMAGES/Writer.jpg d.qqq; printf 'WWW' > a.www; printf 'WWW' > b; printf 'abc' > b.www; : > c.qqq; : > c.www
for f in *.dir b b.* *.qqq *.www; do
  for o in '' -fast3 -fast4; do echo "== $f $o"; exiftool -config c.config $o -G1 -s -x System:all $f; done; exiftool -config c.config -v0 -artist=me -o new.$f $f
done

### resource-fork
# (only file systems of macOS have them)
cp $IMAGES/Writer.jpg a.jpg; cp a.jpg b.jpg; cp a.jpg c.jpg; cp a.jpg d.jpg
cp $IMAGES/Font.dfont b.jpg/..namedfork/rsrc 2> /dev/null; cp $IMAGES/GIF.gif c.jpg/..namedfork/rsrc 2> /dev/null; printf 'no resources' 2> /dev/null > d.jpg/..namedfork/rsrc
for f in ?.jpg; do
  echo "== $f"; exiftool -a -G1:3 -s -x FileModifyDate -x FileAccessDate -x FileInodeChangeDate -x Directory $f; exiftool -ee -a -G1:3 -s -x System:all $f
  exiftool -ee -v3 $f | grep -v 'Date = ' | tail -100; exiftool -ee -validate -warning -error -a $f; exiftool -s -ResourceForkSize -FileSize $f
done
exiftool -s -G1 -a -x System:all b.jpg/..namedfork/rsrc c.jpg/..namedfork/rsrc
exiftool -artist=me b.jpg; exiftool -s -ResourceForkSize -artist b.jpg; exiftool -rsrc:all= b.jpg; exiftool -s -ResourceForkSize b.jpg
exiftool -o e.jpg -artist=me c.jpg; exiftool -s -ResourceForkSize e.jpg; exiftool -overwrite_original_in_place -artist=you c.jpg; exiftool -s -ResourceForkSize c.jpg; exiftool -overwrite_original -artist=we c.jpg; exiftool -s -ResourceForkSize c.jpg
exiftool -all= -o f.jpg c.jpg; exiftool -s -ResourceForkSize f.jpg; exiftool -tagsfromfile c.jpg -all:all -o g.jpg a.jpg; exiftool -s -ResourceForkSize g.jpg

### files-of-one-character
fill() { perl -e 'binmode STDOUT; print chr(shift) x shift, shift' "$@"; }
fill 0 20 '' > a.jpg; fill 0 20 '' > a.unknown; fill 32 16 '' > b.dat; fill 32 15 '' > b2.dat; fill 97 100 '' > c.dat; fill 1 100 '' > d.tif
fill 0 70000 x > e.jpg; fill 32 2000000 y > f.raw; fill 255 1500 '' > g.raw; fill 0 1023 1 > h.cr2; fill 48 65536 '' > i.mov; fill 48 131072 1 > j.xyz
: > k.jpg; : > k; printf abc > l.raw; printf abc > l.jpg; printf abc > l.xyz; printf '\0' > m.raw; printf aaaaaaaaaaaaaaaab > n.raw
for f in *; do
  echo "== $f"; exiftool -a -G1 -s -x System:all $f; exiftool -fast -G1 -s -error $f; exiftool -fast2 -error -filetype $f
  exiftool -fast3 -error -filetype $f; exiftool -fast4 -error -filetype $f; exiftool -api ByteUnit=Binary -error $f
  exiftool -v0 -artist=me -o new_$f $f
done
for f in a.jpg b.dat f.raw k.jpg; do exiftool -error -filetype - < $f; cat $f | exiftool -error -filetype -; done

### after-an-unknown-header
perl $TOOLS/blocks.pl a.dat '"some header", jpeg(app(1, EXIF, exif("II", 0x10f => "Canon")))'
perl $TOOLS/blocks.pl b.dat '"\0" x 100, exif("MM", 0x10f => "Canon")'
perl $TOOLS/blocks.pl c.dat '"header", exif("II", 0x10f => "Canon"), "MM\0*"'
perl $TOOLS/blocks.pl d.dat '"header\xff\xd8\xff", "x" x 100'
perl $TOOLS/blocks.pl e.dat '"x" x 1030, exif("II", 0x10f => "Canon")'
for i in a b c d e; do
  sh $TOOLS/read_file.sh $i.dat; exiftool -v0 -artist=me -o new_$i.dat $i.dat; exiftool -fast3 -filetype $i.dat
  exiftool -api ScanForXMP -all $i.dat -x System:all
done

### xmp-in-any-file
perl $TOOLS/blocks.pl a.dat '"some data\n" x 20, xmp("<dc:format>x</dc:format>"), "more"'
perl $TOOLS/blocks.pl b.dat '"some data" x 9000, "<?xpacket begin=", "x" x 100000, xmp("<dc:format>x</dc:format>"), xmp("<dc:format>y</dc:format>")'
perl $TOOLS/blocks.pl c.txt '"text\n", xmp("<dc:format>x</dc:format>")'
perl $TOOLS/blocks.pl d.jpg 'jpeg(app(1, EXIF, exif("II", 0x10f => "Canon"))), xmp("<dc:format>x</dc:format>")'
perl $TOOLS/blocks.pl e.jpg 'jpeg(app(1, XMP, xmp("<dc:format>x</dc:format>"))), xmp("<dc:format>y</dc:format>")'
perl $TOOLS/blocks.pl f.dat '"no xmp <?xpacket begin="'
for f in a.dat b.dat c.txt d.jpg e.jpg f.dat; do
  echo "== $f"; exiftool -api ScanForXMP -a -G1 -s -x System:all $f; exiftool -scanForXMP -fast -a -G1 -s -x System:all $f; exiftool -xmp:all $f
  exiftool -b -xmp -api scanforxmp $f; exiftool -scanForXMP -v3 $f | grep -v 'Date = '
done

### types-of-tiff-files
# (the number after the byte order is another one than 42)
tiff() { perl $TOOLS/blocks.pl "$1" "\$t = exif('$2', 0x10f => 'Make', 0x110 => 'Model', 0x100 => '#16', 0x101 => '#8'); substr(\$t, 2, 2) = pack('H*', '$3'); \$t"; }
for id in 2a00 2b00 524f 5253 4352 bc00 bc01 bc02 5500 5400 0000 4d4d; do
  tiff a.tif II $id; for ext in orf wdp dcp raw rwl dat; do cp a.tif a.$ext; done; echo "== II $id"
  exiftool -G1 -s -a -x System:all -x ExifTool:ExifToolVersion a.*; mkdir new; exiftool -v0 -o new/ -artist=me a.*; exiftool -G1 -s -x System:all new; rm -rf new
done
for id in 002a 002b 4f52 5352 4352 bc00 0055; do
  tiff b.tif MM $id; for ext in orf wdp raw; do cp b.tif b.$ext; done; echo "== MM $id"
  exiftool -G1 -s -a -x System:all -x ExifTool:ExifToolVersion b.*; mkdir new; exiftool -v0 -o new/ -artist=me b.*; exiftool -G1 -s -x System:all new; rm -rf new
done

### large-exif-file
perl $TOOLS/blocks.pl a.exif 'exif("II", 0x10f => "Make", 0x131 => "x" x 100)'
perl $TOOLS/blocks.pl b.exif 'exif("II", 0x10f => "Make", 0x131 => "x" x 600000)'
for i in a b; do exiftool -b -exif $i.exif | cksum; exiftool -G1 -s -warning -make $i.exif; exiftool -v2 $i.exif | grep -v 'Date = ' | cut -c1-200; done
exiftool -o a.jpg -tagsfromfile a.exif -exif $IMAGES/Writer.jpg; exiftool -o b.jpg -tagsfromfile b.exif -exif $IMAGES/Writer.jpg
exiftool -o c.exif -artist=x b.exif

### trailers-with-errors
# (damaged trailers after others, and where they can't be found from the end of the file)
bytes() { perl -e 'local $/; open F, shift; binmode F; binmode STDOUT; $_ = <F>; print substr($_, shift)' "$@"; }
bytes $IMAGES/AFCP.jpg $(perl -e 'local $/; open F, shift; $_ = <F>; print index($_, "\xff\xd9AXS") + 2' $IMAGES/AFCP.jpg) > afcp
exiftool -b -trailer:all $IMAGES/AFCP.jpg | cksum; printf 'vrdt' > x
mie() { exiftool -q -o - -tagsfromfile $IMAGES/Writer.jpg -mie:all -mie:title=t -ext mie x.mie; }
exiftool -q -o t.mie -mie:title=t -trailer:all=; exiftool -q -o a.jpg '-trailer:all=' -mie:title='in a trailer' $IMAGES/Writer.jpg
cat $IMAGES/Writer.jpg afcp > b.jpg; cat b.jpg afcp > c.jpg; cat a.jpg afcp > d.jpg; cat b.jpg > e.jpg; perl -e 'print "junk" x 10' >> e.jpg
perl -e 'local $/; open F, shift; binmode F; binmode STDOUT; $_ = <F>; $i = rindex $_, "AXS!"; substr($_, $i + 6, 2) = "\x7f\xff"; print' b.jpg > f.jpg
perl -e 'local $/; open F, shift; binmode F; binmode STDOUT; $_ = <F>; $i = rindex $_, "AXS!"; substr($_, $i - 12, 12) = "AXS!\x7f\xff\xff\xff\0\0\0\0"; print' b.jpg > g.jpg
cat $IMAGES/ExifTool.tif afcp > h.tif; cat f.jpg | tail -c 200 | cat $IMAGES/ExifTool.tif - > i.tif; cat $IMAGES/ExifTool.tif t.mie > j.tif 2> /dev/null; (cat $IMAGES/ExifTool.tif; printf '\0junk that is long enough') > k.tif
(cat $IMAGES/ExifTool.tif; perl -e 'print "\0" x 200') > l.tif
for f in a.jpg b.jpg c.jpg d.jpg e.jpg f.jpg g.jpg h.tif i.tif j.tif k.tif l.tif; do
  echo "== $f"; exiftool -a -G1 -s -x System:all -trailer:all -warning -error $f; exiftool -v2 $f | grep -A8 -i trailer | head -40; exiftool -htmldump $f | grep -i 'trailer\|afcp\|unknown' | head -20
  exiftool -v2 -artist=me -o new1.$f $f; exiftool -m -v2 -artist=me -o new2.$f $f; exiftool -v2 -trailer:all= -o new3.$f $f; exiftool -v2 -all= -o new4.$f $f; exiftool -v2 -afcp:all= -o new5.$f $f
done
