# Segments of JPEG and EXV files: the order of new ones, large and damaged ones, and everything
# that can be deleted as a group. Most of these files are made by blocks.pl.

### deleted-segments
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(0, "JFIF\0\x01\x02\x01\0\x48\0\x48\0\0"), app(0, "JFXX\0\x10abc"),
  app(1, EXIF, exif("MM", 0x10f => "Canon", 0x112 => "#6")), app(1, XMP, xmp("<dc:format>x</dc:format>")),
  app(2, ICC, "\x01\x01", icc(200)), app(2, "FPXR\0\0\x01abc"), app(2, "MPF\0abc"), app(3, "META\0\0", exif("II", 0xc350 => "#5")),
  app(4, "unknown"), app(5, "RMETA\0abc"), app(8, "SEAL\0abc"), app(9, "SEAL\0def"), app(10, "AROT\0\0abc"),
  app(11, "JPabc"), app(12, "Ducky\0\x01\0\x04\0\0\0\x32\0\0"), app(13, PS, photoshop(0x404, iptc(25, "key"))),
  app(14, "Adobe\0\x64\0\0\0\0\x01"), app(15, "abc"), com("text"))'
for group in JFIF JFXX CIFF EXIF IFD0 XMP ICC_Profile FlashPix MPF Meta RMETA SEAL AROT JUMBF Ducky Photoshop IPTC \
  Adobe File APP4 APP11 APP15 Trailer; do
  echo "-- $group"; exiftool -v0 -o $group.jpg -$group:all= a.jpg
done
exiftool -v2 -o all.jpg -all= a.jpg
exiftool -v2 -o all2.jpg -all= -Adobe:all= a.jpg
exiftool -v2 -o some.jpg -all= --EXIF:all --APP11:all --Ducky:all a.jpg

### new-segments
perl $TOOLS/blocks.pl profile.icc 'icc(300)'
perl $TOOLS/blocks.pl adobe.dat '"Adobe\0\x64\0\0\0\0\x01"'
new="-JFIF:XResolution=96 -EXIF:Artist=a -IPTC:City=b -XMP:Title=c -ICC_Profile<=profile.icc -Ducky:Quality=50 -Comment=d"
perl $TOOLS/blocks.pl none.jpg 'jpeg()'
perl $TOOLS/blocks.pl app0.jpg 'jpeg(app(0, "other"))'
perl $TOOLS/blocks.pl exif.jpg 'jpeg(app(15, "x"), app(1, EXIF, exif("II", 0x10f => "Canon")))'
perl $TOOLS/blocks.pl photoshop.jpg 'jpeg(app(15, "x"), app(13, PS, photoshop(0x40a => "\x01")))'
perl $TOOLS/blocks.pl xmp.jpg 'jpeg(app(15, "x"), app(1, XMP, xmp("<dc:format>x</dc:format>")))'
perl $TOOLS/blocks.pl icc.jpg 'jpeg(app(15, "x"), app(2, ICC, "\x01\x01", icc(200)))'
perl $TOOLS/blocks.pl ducky.jpg 'jpeg(app(15, "x"), app(12, "Ducky\0\x01\0\x04\0\0\0\x32\0\0"))'
perl $TOOLS/blocks.pl adobe.jpg 'jpeg(app(15, "x"), app(14, "Adobe\0\x64\0\0\0\0\x01"))'
perl $TOOLS/blocks.pl com.jpg 'jpeg(app(15, "x"), com("old"))'
for f in none app0 exif photoshop xmp icc ducky adobe com; do
  echo "-- $f"; exiftool -v2 -o ${f}_new.jpg $new "-Adobe<=adobe.dat" $f.jpg
done
exiftool -v2 -o jfif.jpg $new adobe.jpg
exiftool -v2 -o jfif2.jpg -Adobe= $new adobe.jpg

### replaced-groups
perl $TOOLS/blocks.pl profile.icc 'icc(300)'
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(0, "JFIF\0\x01\x02\x01\0\x48\0\x48\0\0"), app(1, EXIF, exif("MM", 0x10f => "Canon")),
  app(1, XMP, xmp("<dc:format>x</dc:format>")), app(2, ICC, "\x01\x01", icc(200)),
  app(12, "Ducky\0\x01\0\x04\0\0\0\x32\0\0"), app(13, PS, photoshop(0x404, iptc(25, "key"))), com("text"), com("more"))'
exiftool -v2 -o b.jpg -all= -JFIF:XResolution=96 -EXIF:Artist=a -IPTC:City=b -XMP:Title=c '-ICC_Profile<=profile.icc' \
  -Ducky:Quality=50 -Comment=d a.jpg
exiftool -v2 -o c.jpg -JFIF:all= -JFIF:YResolution=50 -ICC_Profile:all= a.jpg
exiftool -v2 -o d.jpg -EXIF:all= -ExifByteOrder=II -EXIF:Artist=a -File:all= -Comment=new a.jpg
exiftool -v2 -o e.jpg -Photoshop:all= -Photoshop:XResolution=100 -Ducky:all= -Ducky:Comment=z a.jpg

### several-of-a-kind
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(0, "JFIF\0\x01\x02\x01\0\x48\0\x48\0\0"), app(0, "JFIF\0\x01\x01\x01\0\x40\0\x40\0\0"),
  app(1, EXIF, exif("MM", 0x10f => "Canon")), app(15, "x"), app(1, EXIF, exif("II", 0x10f => "Nikon")),
  app(12, "Ducky\0\x01\0\x04\0\0\0\x32\0\0"), app(12, "Ducky\0\x01\0\x04\0\0\0\x20\0\0"),
  app(13, PS, photoshop(0x404, iptc(25, "key"))), app(15, "y"), app(13, PS, photoshop(0x404, iptc(25, "other"))),
  app(3, "Meta\0\0", exif("II", 0xc350 => "#5")), app(3, "Exif\0\0", exif("II", 0xc350 => "#6")), com("one"), com("two"))'
exiftool -v2 -o b.jpg -JFIF:XResolution=96 -Artist=a -IPTC:Keywords=b -Ducky:Quality=50 -Meta:SerialNumber=5 -Comment=c a.jpg
exiftool -v2 -o c.jpg -Photoshop:all= -IPTC:City=x a.jpg
exiftool -v2 -o d.jpg -Comment= -IFD0:Make= -IPTC:Keywords= -Meta:all= a.jpg
exiftool -v2 -o e.jpg -Comment-=one -Comment=x a.jpg
exiftool -v2 -o f.jpg -Comment-=two -Comment=x a.jpg

### exif-in-several-segments
perl -e 'print "x" x 70000' > long.txt
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(1, EXIF, exif("MM", 0x10f => "Canon")))'
exiftool -v2 -o b.jpg '-UserComment<=long.txt' a.jpg | cut -c1-200
exiftool -v2 -o c.jpg -Artist=x b.jpg | cut -c1-200
exiftool -v2 -o d.jpg -UserComment= c.jpg | cut -c1-200
exiftool -v2 -o e.jpg -EXIF:all= -Artist=x b.jpg
exiftool -v2 -o f.jpg -XMP:Title=x b.jpg
exiftool -api NoMultiExif -o g.jpg -Artist=x b.jpg; echo $?
perl $TOOLS/blocks.pl none.jpg 'jpeg()'
exiftool -o h.jpg '-UserComment<=long.txt' none.jpg; exiftool -m -o i.jpg '-UserComment<=long.txt' none.jpg
exiftool -api NoMultiExif -o j.jpg '-UserComment<=long.txt' none.jpg; echo $?
# the second segment would start with the header of a TIFF file
perl $TOOLS/blocks.pl k.jpg 'jpeg(app(1, EXIF, exif("II", 0x10f => "y" x 65517 . "MM\0\x2a" . "z" x 100, 0x110 => "x")))' 2>/dev/null
perl $TOOLS/blocks.pl value.txt '"y" x (65527 - 8 - 2 - 5 * 12 - 4 - 2 - 16) . "MM\0*II*\0" . "z" x 100'
exiftool -v3 -o l.jpg '-Artist<=value.txt' none.jpg | tail -5; ls -s l.jpg > /dev/null

### unusual-exif-headers
perl $TOOLS/blocks.pl junk.jpg 'jpeg(app(1, "abc", EXIF, exif("MM", 0x10f => "Canon")))'
perl $TOOLS/blocks.pl case.jpg 'jpeg(app(1, "EXIF\0\0", exif("MM", 0x10f => "Canon")))'
perl $TOOLS/blocks.pl short.jpg 'jpeg(app(1, "Exif\0\0"), app(1, "Exif\0"))'
perl $TOOLS/blocks.pl bad.jpg 'jpeg(app(1, EXIF, "MM\0\x2b\0\0\0\x08"), app(1, EXIF, "garbage"))'
perl $TOOLS/blocks.pl empty.jpg 'jpeg(app(1, EXIF, exif("MM")))'
for f in junk case short bad empty; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.jpg -Artist=x $f.jpg; echo $?
  exiftool -m -v2 -o ${f}_m.jpg -Artist=x $f.jpg; echo $?
  exiftool -o ${f}_d.jpg -EXIF:all= $f.jpg; echo $?
  exiftool -o ${f}_x.jpg -XMP:Title=x $f.jpg; echo $?
done

### comments
perl $TOOLS/blocks.pl nulls.jpg 'jpeg(com("text\0\0"), com("text\0\n"), com())'
exiftool -v2 -o a.jpg -Comment-=text -Comment=new nulls.jpg
exiftool -v2 -o b.jpg -Comment= nulls.jpg
exiftool -v2 -o c.jpg -Comment-=other nulls.jpg; echo $?
perl $TOOLS/blocks.pl none.jpg 'jpeg(app(15, "x"))'
exiftool -v2 -o d.jpg -Comment= none.jpg; echo $?
perl -e 'print "comment " x 9000' > long.txt
exiftool -o e.jpg '-Comment<=long.txt' none.jpg; echo $?
exiftool -o f.jpg -Comment=short e.jpg; echo $?
exiftool -o g.jpg -Comment^= none.jpg; echo $?
exiftool -o h.jpg -File:all= -Comment=x nulls.jpg; echo $?

### too-large
perl -e 'print "x" x 70000' > long.txt
perl $TOOLS/blocks.pl adobe.dat '"Adobe", "x" x 66000'
perl $TOOLS/blocks.pl a.jpg 'jpeg()'
exiftool -o b.jpg '-Ducky:Comment<=long.txt' a.jpg; echo $?
exiftool -o c.jpg '-Adobe<=adobe.dat' a.jpg; echo $?
perl $TOOLS/blocks.pl ducky.jpg 'jpeg(app(12, "Ducky\0\x01\0\x04\0\0\0\x32\0\0"))'
exiftool -o d.jpg '-Ducky:Comment<=long.txt' ducky.jpg; echo $?

### icc-profile-chunks
perl $TOOLS/blocks.pl two.jpg '$p = icc(400); jpeg(app(2, ICC, "\x01\x02", part($p, 0, 250)), app(2, ICC, "\x02\x02", part($p, 250)))'
perl $TOOLS/blocks.pl swapped.jpg '$p = icc(400); jpeg(app(2, ICC, "\x02\x02", part($p, 250)), app(2, ICC, "\x01\x02", part($p, 0, 250)))'
perl $TOOLS/blocks.pl missing.jpg '$p = icc(400); jpeg(app(2, ICC, "\x01\x02", part($p, 0, 250)))'
perl $TOOLS/blocks.pl other.jpg '$p = icc(400); jpeg(app(2, ICC, "\x01\x03", part($p, 0, 250)), app(2, ICC, "\x02\x02", part($p, 250)))'
perl $TOOLS/blocks.pl zero.jpg 'jpeg(app(2, ICC, "\0\0", icc(200)))'
perl $TOOLS/blocks.pl twice.jpg '$p = icc(400); jpeg(app(2, ICC, "\x01\x02", part($p, 0, 250)), app(2, ICC, "\x01\x02", part($p, 250)))'
perl $TOOLS/blocks.pl more.jpg 'jpeg(app(2, ICC, "\x01\x01", icc(200)), app(2, ICC, "\x01\x01", icc(300)), app(2, ICC, "\x01"))'
perl $TOOLS/blocks.pl new.icc 'icc(500)'
perl $TOOLS/blocks.pl large.icc 'icc(150000)'
for f in two swapped missing other zero twice more; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.jpg '-ICC_Profile<=new.icc' $f.jpg; echo $?
  exiftool -m -o ${f}_m.jpg '-ICC_Profile<=new.icc' $f.jpg; echo $?
  exiftool -o ${f}_d.jpg -ICC_Profile:all= $f.jpg; echo $?
  exiftool -o ${f}_x.jpg -Artist=x $f.jpg; echo $?
done
exiftool -o large.jpg '-ICC_Profile<=large.icc' two.jpg; exiftool -o large2.jpg -Artist=x large.jpg
exiftool -b -ICC_Profile large2.jpg | cmp - large.icc; echo $?

### photoshop-segments
perl $TOOLS/blocks.pl two.jpg '$p = photoshop(0x404 => iptc(25, "key", 90, "city"), 0x40a => "\x01", 0xbb7 => "text");
  jpeg(app(13, PS, part($p, 0, 30)), app(13, PS, part($p, 30)))'
perl $TOOLS/blocks.pl other.jpg 'jpeg(app(13, "Adobe_Photoshop2.5:", photoshop(0x40a => "\x01")), app(13, "other"))'
exiftool -v2 -o a.jpg -IPTC:Keywords=new two.jpg
exiftool -v2 -o b.jpg -IPTC:all= two.jpg
exiftool -v2 -o c.jpg -Photoshop:all= -IPTC:City=x two.jpg
exiftool -v2 -o d.jpg -IPTC:Keywords=new other.jpg
perl -e 'print "long text " x 7000' > long.txt
exiftool -m -o e.jpg '-IPTC:Caption-Abstract<=long.txt' two.jpg; echo $?
exiftool -o f.jpg -IPTC:City=x e.jpg; echo $?

### xmp-in-several-segments
perl $TOOLS/blocks.pl a.jpg '$id = "0123456789ABCDEF0123456789ABCDEF"; $id2 = "F" x 32;
  $main = xmp("<dc:format>x</dc:format><xmpNote:HasExtendedXMP>$id</xmpNote:HasExtendedXMP>");
  $more = xmp("<dc:source>y</dc:source>"); $n = length $more;
  jpeg(app(1, XMP, $main), xmpext($id, $n, 200, part($more, 200)), xmpext($id, $n, 0, part($more, 0, 200)), xmpext($id2, 3, 0, "abc"))'
for o in 0 1 2 0123456789ABCDEF0123456789ABCDEF FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF; do
  echo "-- $o"; exiftool -api ExtendedXMP=$o -o a$o.jpg -XMP:Title=x a.jpg; echo $?
done
exiftool -v2 -o b.jpg -XMP-tiff:Make-=x a.jpg; echo $?
exiftool -o c.jpg -XMP:all= a.jpg; exiftool -o d.jpg -XMP:all= -XMP:Title=x a.jpg

### xmp-with-errors
base='$id = "0123456789ABCDEF0123456789ABCDEF"; $main = xmp("<dc:format>x</dc:format><xmpNote:HasExtendedXMP>$id</xmpNote:HasExtendedXMP>");
  $more = xmp("<dc:source>y</dc:source>"); $n = length $more; '
perl $TOOLS/blocks.pl short.jpg "$base"'jpeg(app(1, XMP, $main), app(1, XMPEXT, "abc"))'
perl $TOOLS/blocks.pl guid.jpg "$base"'jpeg(app(1, XMP, $main), xmpext("-" x 32, 3, 0, "abc"))'
perl $TOOLS/blocks.pl size.jpg "$base"'jpeg(app(1, XMP, $main), xmpext($id, $n, 0, part($more, 0, 200)), xmpext($id, $n + 1, 200, part($more, 200)))'
perl $TOOLS/blocks.pl gap.jpg "$base"'jpeg(app(1, XMP, $main), xmpext($id, $n, 0, part($more, 0, 200)), xmpext($id, $n, 210, part($more, 210)))'
perl $TOOLS/blocks.pl nomain.jpg "$base"'jpeg(xmpext($id, $n, 0, $more))'
perl $TOOLS/blocks.pl twomain.jpg "$base"'jpeg(app(1, XMP, part($main, 0, 300)), app(1, XMP, part($main, 300)))'
perl $TOOLS/blocks.pl guids.jpg "$base"'jpeg(app(1, XMP, $main), app(1, XMP, "<a xmpNote:HasExtendedXMP=\x27", "A" x 32, "\x27/>"))'
perl $TOOLS/blocks.pl header.jpg 'jpeg(app(1, "http://other/\0", xmp("")), app(1, "x<exif:y>"), app(1, "neither"))'
for f in short guid size gap nomain twomain guids header; do
  echo "-- $f"; exiftool -o ${f}_a.jpg -XMP:Title=x $f.jpg; echo $?
  exiftool -m -o ${f}_m.jpg -XMP:Title=x $f.jpg; echo $?
  exiftool -m -v2 -o ${f}_n.jpg -XMP-tiff:Make-=x $f.jpg; echo $?
done

### large-xmp
perl -e 'print map "line $_ of a long text\n", 1 .. 7000' > long.txt
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(1, XMP, xmp("<dc:format>x</dc:format>")))'
exiftool -o b.jpg '-XMP:Description<=long.txt' a.jpg; echo $?
exiftool -v2 -o c.jpg -XMP:Title=y b.jpg | grep -v '^  [ |+-]'; echo $?
exiftool -o d.jpg -XMP:Description= c.jpg; echo $?
exiftool -o e.jpg '-XMP:Description<=long.txt' -api Compact=NoPadding a.jpg; echo $?
exiftool -b -XMP:Description c.jpg | cmp - long.txt; echo $?

### unusual-structure
perl $TOOLS/blocks.pl padded.jpg '"\xff\xd8\xff\xff\xff", part(app(15, "x"), 1), "junk", app(15, "y"), "\xff\xff", part(com("z"), 1), image()'
perl $TOOLS/blocks.pl markers.jpg 'jpeg("\xff\x01", app(15, "x"), "\xff\xd3", com("y"))'
perl $TOOLS/blocks.pl order.jpg '"\xff\xd8", sof(3, 2), app(1, XMP, xmp("<dc:format>x</dc:format>")), com("y"), sos()'
perl $TOOLS/blocks.pl twice.jpg 'jpeg(com("a")), jpeg(com("b"))'
for f in padded markers order twice; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.jpg -Artist=x -Comment=new -XMP:Title=t $f.jpg; echo $?
  exiftool -v2 -o ${f}_d.jpg -all= $f.jpg; echo $?
done

### damaged
perl $TOOLS/blocks.pl nosos.jpg '"\xff\xd8", com("x")'
perl $TOOLS/blocks.pl eoi.jpg '"\xff\xd8", com("x"), "\xff\xd9"'
perl $TOOLS/blocks.pl noeoi.jpg 'part(jpeg(com("x")), 0, -2)'
perl $TOOLS/blocks.pl short.jpg '"\xff\xd8", part(com("x" x 50), 0, 20)'
perl $TOOLS/blocks.pl length.jpg '"\xff\xd8\xff\xfe\0\x01", image()'
perl $TOOLS/blocks.pl sof.jpg '"\xff\xd8", part(sof(3, 2), 0, 6)'
perl $TOOLS/blocks.pl other.jpg '"\xff\xd9\xff\xd8", image()'
perl $TOOLS/blocks.pl only.jpg '"\xff\xd8"'
perl $TOOLS/blocks.pl one.jpg '"\xff"'
printf '' > empty.jpg
for f in nosos eoi noeoi short length sof other only one empty; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.jpg -Artist=x $f.jpg; echo $?
  exiftool -m -o ${f}_t.jpg -all= $f.jpg; echo $?
done

### trailers
perl $TOOLS/blocks.pl a.jpg 'jpeg(com("x")), "some data after the image" x 3'
perl $TOOLS/blocks.pl new.dat '"new trailer"'
exiftool -v2 -o b.jpg -Artist=x a.jpg
exiftool -v2 -o c.jpg -Trailer:all= a.jpg
exiftool -v2 -o d.jpg -Trailer= a.jpg
exiftool -v2 -o e.jpg '-Trailer<=new.dat' a.jpg
exiftool -v2 -o f.jpg '-Trailer<=new.dat' f1.jpg a.jpg
perl $TOOLS/blocks.pl none.jpg 'jpeg(com("x"))'
exiftool -v2 -o g.jpg -Trailer= none.jpg; echo $?
exiftool -v2 -o h.jpg -Trailer:all= none.jpg; echo $?
exiftool -v2 -o i.jpg '-Trailer<=new.dat' none.jpg; echo $?
exiftool -v2 -o j.jpg -Trailer=0 a.jpg; echo $?

### trailers-with-others
perl $TOOLS/blocks.pl none.jpg 'jpeg(com("x"))'
exiftool -q -o vrd.jpg "-CanonVRD<=$IMAGES/CanonVRD.vrd" none.jpg
exiftool -q -o dr4.jpg "-CanonDR4<=$IMAGES/CanonVRD.dr4" none.jpg
perl $TOOLS/blocks.pl more.jpg 'part(file("vrd.jpg"), 0, length file("none.jpg")), "unknown data", part(file("vrd.jpg"), length file("none.jpg"))'
for f in vrd dr4 more; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.jpg -Artist=x $f.jpg
  exiftool -v2 -o ${f}_t.jpg -Trailer:all= $f.jpg
  exiftool -v2 -o ${f}_v.jpg -CanonVRD:all= $f.jpg
  exiftool -v2 -o ${f}_d.jpg -all= $f.jpg
  exiftool -v2 -o ${f}_n.jpg -Trailer:all= "-CanonVRD<=$IMAGES/CanonVRD.vrd" $f.jpg
  exiftool -v2 -o ${f}_4.jpg "-CanonDR4<=$IMAGES/CanonVRD.dr4" $f.jpg
done
exiftool -v2 -o both.jpg "-CanonVRD<=$IMAGES/CanonVRD.vrd" "-CanonDR4<=$IMAGES/CanonVRD.dr4" none.jpg

### long-image
# (the end of the image is at the end of a block, and between two blocks)
for n in 65533 65534 65535 65536 65537 131070 200000; do
  perl $TOOLS/blocks.pl a.jpg '"\xff\xd8", com("x"), seg(0xda, "\x01\x01\0\0\x3f\0"), "\x55" x ('$n' - 2), "\xff\xd9", "trailer" x 5'
  exiftool -v0 -o $n.jpg -Trailer:all= -Artist=x a.jpg; cksum $n.jpg; rm $n.jpg
done
perl $TOOLS/blocks.pl b.jpg '"\xff\xd8", seg(0xda, "\x01\x01\0\0\x3f\0"), "\x55" x 65536'
exiftool -o c.jpg -Trailer:all= -Artist=x b.jpg; echo $?

### exv
exiftool -v2 -o a.exv -Artist=x -XMP:Title=y -Comment=z -IPTC:City=c; echo $?
exiftool -v2 -o b.exv -Copyright=new -Comment= a.exv; echo $?
exiftool -v2 -o c.exv -all= a.exv; echo $?
exiftool -v2 -o d.exv -FileName=x; echo $?
exiftool -v2 -o e.exv -Artist= ; echo $?
perl $TOOLS/blocks.pl noend.exv 'part(file("a.exv"), 0, -2)'
perl $TOOLS/blocks.pl more.exv 'file("a.exv"), "trailer"'
perl $TOOLS/blocks.pl image.exv '"\xff\x01Exiv2", com("x"), image()'
perl $TOOLS/blocks.pl other.exv '"\xff\x01Exiv3", com("x"), "\xff\xd9"'
perl $TOOLS/blocks.pl jpeg.exv 'jpeg(com("x"))'
perl $TOOLS/blocks.pl short.exv '"\xff\x01Exiv2", part(com("x" x 50), 0, 20)'
for f in noend more image other jpeg short; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.exv -Artist=new $f.exv; echo $?
done
