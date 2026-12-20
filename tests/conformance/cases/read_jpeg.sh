# Unusual segments of JPEG files: several parts, damaged ones, and segments that only few cameras write.
# The files are made by blocks.pl.

### thumbnails-in-jfif
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(0, "JFIF\0\x01\x02\x01\0\x48\0\x48\0\0"), app(0, "JFXX\0\x10abcdef"))'
perl $TOOLS/blocks.pl b.jpg 'jpeg(app(0, "JFXX\0\x11\x03\x02", bytes(768), "\0\x01\x02\x03\x04\x05"))'
perl $TOOLS/blocks.pl c.jpg 'jpeg(app(0, "JFXX\0\x13\x03\x02", bytes(18)))'
perl $TOOLS/blocks.pl d.jpg 'jpeg(app(0, "JFXX\0\x11\x03"), app(0, "JFXX\0\x13"), app(0, "JFXX\0\x12\0"), app(0, "JFXX\0"))'
sh $TOOLS/read_file.sh a.jpg b.jpg c.jpg d.jpg
exiftool -b -a -ThumbnailImage -ThumbnailTIFF -JFXX:all b.jpg c.jpg
for i in b c d; do exiftool -b -a -JFXX:all $i.jpg > $i.tif; exiftool -s -G1 -x System:all $i.tif; done

### exif-in-several-segments
x='exif("MM", 0x10f => "Canon", 0x131 => "abcdefgh" x 40, 0x13b => "x" x 100)'
perl $TOOLS/blocks.pl a.jpg "jpeg(app(1, EXIF, part($x, 0, 200)), app(1, EXIF, part($x, 200)))"
perl $TOOLS/blocks.pl b.jpg "jpeg(app(1, EXIF, part($x, 0, 60)), app(1, EXIF, part($x, 60, 100)), app(1, EXIF, part($x, 160)))"
perl $TOOLS/blocks.pl c.jpg "jpeg(app(1, EXIF, part($x, 0, 200)), app(1, EXIF, part($x, 200, 5)), app(15, 'x'), app(1, EXIF, part($x, 205)))"
perl $TOOLS/blocks.pl d.jpg "jpeg(app(1, 'ab', EXIF, part($x, 0, 200)), app(1, EXIF, part($x, 200)), app(1, EXIF, $x))"
for i in a b c d; do
  sh $TOOLS/read_file.sh $i.jpg; exiftool -b -exif $i.jpg > $i.exif; exiftool -htmldump3 $i.jpg | tail -c 2000
done

### headers-of-segments
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(1, "EXIF\0\0", exif("MM", 0x10f => "Canon")), app(1, "abc", EXIF, exif("II", 0x10f => "Nikon")),
  app(1, EXIF, "junk"), app(1, "other"), app(1, "http://example.com/", xmp("<dc:format>x</dc:format>")),
  app(1, "XMP\0", xmp("<dc:format>y</dc:format>")), app(1, "http://nothing"))'
sh $TOOLS/read_file.sh a.jpg

### extended-xmp
G=0123456789ABCDEF0123456789ABCDEF
H=0123456789abcdef0123456789abcdeg
main="<xmpNote:HasExtendedXMP>$G</xmpNote:HasExtendedXMP>"
ext='xmp("<dc:format>extended</dc:format>")'
perl $TOOLS/blocks.pl a.jpg "jpeg(app(1, XMP, xmp('$main')), xmpext('$G', length($ext), 0, part($ext, 0, 200)), xmpext('$G', length($ext), 200, part($ext, 200)))"
perl $TOOLS/blocks.pl b.jpg "jpeg(app(1, XMP, xmp('$main')), xmpext('$G', length($ext), 0, part($ext, 0, 200)), xmpext('$G', 1 + length($ext), 200, part($ext, 200)))"
perl $TOOLS/blocks.pl c.jpg "jpeg(app(1, XMP, xmp('$main')), xmpext('$G', length($ext), 0, part($ext, 0, 200)), xmpext('$H', length($ext), 0, $ext))"
perl $TOOLS/blocks.pl d.jpg "jpeg(app(1, XMP, xmp('$main')), xmpext('${G%F}-', length($ext), 0, $ext), app(1, XMPEXT, 'short'))"
perl $TOOLS/blocks.pl e.jpg "jpeg(xmpext('$H', length($ext), 0, $ext), xmpext('$G', length($ext), 0, $ext))"
for i in a b c d e; do
  exiftool -a -G1 -s -XMP:all -warning $i.jpg; exiftool -api ExtendedXMP=0 -a -XMP:all -warning $i.jpg
  exiftool -api ExtendedXMP=2 -a -XMP:all -warning $i.jpg; exiftool -api ExtendedXMP=$H -a -XMP:all -warning $i.jpg
  exiftool -b -xmp $i.jpg; sh $TOOLS/read_file.sh $i.jpg
done

### parts-of-profiles
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(2, ICC, "\x01\x02", part(icc(300), 0, 200)), app(2, ICC, "\x02\x02", part(icc(300), 200)))'
perl $TOOLS/blocks.pl b.jpg 'jpeg(app(2, ICC, "\x02\x02", part(icc(300), 200)), app(2, ICC, "\x01\x02", part(icc(300), 0, 200)))'
perl $TOOLS/blocks.pl c.jpg 'jpeg(app(2, ICC, "\x01\x02", part(icc(300), 0, 200)), app(2, ICC, "\x01\x02", part(icc(300), 200)))'
perl $TOOLS/blocks.pl d.jpg 'jpeg(app(2, ICC, "\x01\x03", part(icc(300), 0, 200)), app(2, ICC, "\x02\x03", part(icc(300), 200)))'
perl $TOOLS/blocks.pl e.jpg 'jpeg(app(2, ICC, "\x01\x02", part(icc(300), 0, 200)), app(2, ICC, "\x02\x03", part(icc(300), 200)), app(2, ICC, "\x02\x02", "x"))'
perl $TOOLS/blocks.pl f.jpg 'jpeg(app(2, ICC, "\0\0", icc(300)), app(2, ICC, "\0\0", icc(200)), app(2, ICC, "\x01"))'
for i in a b c d e f; do
  exiftool -b -icc_profile $i.jpg; sh $TOOLS/read_file.sh $i.jpg
done

### parts-of-flir
fff='"FFF\0" . "test" . "\0" x 12 . be32(100, 64, 1, 0) . "\0" x 24 . be16(0x20, 1) . be32(0, 1) . be32(96, 40) . "\0" x 12 . "abc" x 20'
perl $TOOLS/blocks.pl a.jpg "jpeg(app(1, 'FLIR', \"\0\1\0\1\", part($fff, 0, 70)), app(1, 'FLIR', \"\0\1\1\1\", part($fff, 70)))"
perl $TOOLS/blocks.pl b.jpg "jpeg(app(1, 'FLIR', \"\0\1\0\1\", part($fff, 0, 70)), app(1, 'FLIR', \"\0\1\0\1\", part($fff, 70)))"
perl $TOOLS/blocks.pl c.jpg "jpeg(app(1, 'FLIR', \"\0\1\0\2\", part($fff, 0, 70)), app(1, 'FLIR', \"\0\1\1\1\", part($fff, 70)), app(1, 'FLIR', \"\0\1\2\2\", 'x'))"
perl $TOOLS/blocks.pl d.jpg "jpeg(app(1, 'FLIR', \"\0\1\1\1\", part($fff, 70)), app(1, 'FLIR', \"\0\1\2\"))"
sh $TOOLS/read_file.sh a.jpg b.jpg c.jpg d.jpg

### jumbf
# (ExifTool stops at a box with a 64-bit size)
box='be32(33) . "jumd" . "cbor\0\x11\0\x10\x80\0\0\xaa\0\x38\x9b\x71\x03test\0\0\0"'
perl $TOOLS/blocks.pl a.jpg "jpeg(app(11, \"JP\0\1\", be32(1), be32(8 + 33 + 12), 'jumb', $box, be32(12), 'cbor', \"\x83\1\2\3\"))"
perl $TOOLS/blocks.pl c.jpg "jpeg(app(11, \"JP\0\1\", be32(1), le32(8 + 33 + 12), 'bmuj', $box, be32(12), 'cbor', \"\x83\1\2\3\"))"
perl $TOOLS/blocks.pl d.jpg "jpeg(app(11, \"JP\0\1\", be32(0), be32(8 + 33 + 12), 'jumb', $box), app(11, \"JP\0\1\", be32(1), be32(8 + 33 + 12), 'jumb', be32(12), 'cbor', \"\x83\1\2\3\"))"
perl $TOOLS/blocks.pl e.jpg "jpeg(app(11, \"JP\0\1\", be32(1), be32(8 + 33 + 12), 'jumb', $box), app(11, \"JP\0\1\", be32(1), be32(8 + 33 + 12), 'jumb', be32(12), 'cbor', \"\x83\1\2\3\"))"
perl $TOOLS/blocks.pl f.jpg "jpeg(app(11, \"JP\0\1\", be32(1), be32(4), 'jumb', $box), app(11, \"JP\0\1\", be32(10001), be32(80), 'jumb', $box), app(11, \"JP\0\1\", be32(3), be32(80), 'other', 'x'), app(11, 'JPshort'))"
perl $TOOLS/blocks.pl g.jpg "jpeg(app(11, \"JP\0\1\", be32(2), be32(8 + 33 + 12), 'jumb', be32(12), 'cbor', \"\x83\1\2\3\"), app(11, \"JP\0\1\", be32(1), be32(8 + 33 + 12), 'jumb', $box))"
sh $TOOLS/read_file.sh a.jpg c.jpg d.jpg e.jpg f.jpg g.jpg

### jpeg-hdr
h='"HDR_RI ver=11 ln0=1.2 ln1=3.4 s2n=5 alp=1.0 bet=1.0 cor=0 ~\0"'
perl $TOOLS/blocks.pl a.jpg "jpeg(app(11, $h, 'image1'))"
perl $TOOLS/blocks.pl b.jpg "jpeg(app(11, $h, 'image1'), app(11, \"HDR_RI ext=2~\0\", 'image2'), app(11, \"HDR_RI ext=3~\0\", 'image3'))"
perl $TOOLS/blocks.pl c.jpg "jpeg(app(11, $h, 'image1'), app(11, 'HDR_RI ext=2', 'image2'), app(11, 'HDR_RI '))"
perl $TOOLS/blocks.pl d.jpg "jpeg(app(11, 'HDR_RI ver=11 without an end'), app(1, 'x'), app(11, 'HDR_RI ~'))"
for i in a b c d; do exiftool -b -JPEG-HDR:all $i.jpg; sh $TOOLS/read_file.sh $i.jpg; done

### photoshop
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(13, PS, part(photoshop(0x404, iptc(25, "key"), 0x3ed, be32(0x480000, 0x10001, 0x480000, 0x10001)), 0, 20)), app(13, PS, part(photoshop(0x404, iptc(25, "key"), 0x3ed, be32(0x480000, 0x10001, 0x480000, 0x10001)), 20)))'
perl $TOOLS/blocks.pl b.jpg 'jpeg(app(13, "Adobe_Photoshop2.5:", photoshop(0x404, iptc(25, "key"))), app(13, "Adobe_Photoshop2.5:\0\0\x01\0\0\0\0\0", photoshop(0x404, iptc(25, "old"))))'
perl $TOOLS/blocks.pl c.jpg 'jpeg(app(13, "Adobe_CM\0\x01"), app(13, "Adobe_CM"), app(13, "Other\0abc"), app(13, PS))'
sh $TOOLS/read_file.sh a.jpg b.jpg c.jpg

### stereo-and-huawei
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(3, "Stim\0\0", exif("II", 0 => "0100", 1 => "#2", 0xa => "x")), app(3, "_JPSJPS_", be16(4), be32(0x20101), be16(7), "comment"))'
perl $TOOLS/blocks.pl b.jpg 'jpeg(app(7, "HUAWEI\0\0", exif("II", 0 => "#1", 5 => "abcdef")), app(7, "HUAWEI\0\0\0\0\0\0\0\0\0\0", exif("II", 0 => "#1", 5 => "abcdef")), app(7, "HUAWEI\0\0\0\0\0\0\0\0\0\0", part(exif("II", 0 => "#1", 5 => "abcdef"), 8)))'
perl $TOOLS/blocks.pl c.jpg 'jpeg(app(3, "Meta\0\0", exif("II", 0xc350 => "#5", 0xc357 => "x")), app(3, "META\0\0", "II"), app(3, "Exif\0\0", exif("MM", 0xc350 => "#6")))'
sh $TOOLS/read_file.sh a.jpg b.jpg c.jpg

### scalado
s='be32(8) . "SPMO" . be32(5) . "WDTH" . le32(16) . "HGHT" . le32(8)'
perl $TOOLS/blocks.pl a.jpg "jpeg(app(4, \"SCALADO\0\", be16(1, 0), be32(length($s)), $s))"
perl $TOOLS/blocks.pl b.jpg "jpeg(app(4, \"SCALADO\0\", be16(2, 0), be32(length($s)), part($s, 0, 10)), app(4, \"SCALADO\0\", be16(2, 1), be32(length($s)), part($s, 10)))"
perl $TOOLS/blocks.pl c.jpg "jpeg(app(4, \"SCALADO\0\", be16(1, 0), be32(5), $s), app(4, \"SCALADO\0\", be16(2, 0), be32(5), $s), app(4, \"SCALADO\0\"))"
sh $TOOLS/read_file.sh a.jpg b.jpg c.jpg

### dji
make='app(1, EXIF, exif("II", 0x10f => "DJI", 0x110 => "FC1"))'
perl $TOOLS/blocks.pl a.jpg "jpeg($make, app(3, bytes(100)), app(3, bytes(50)), app(4, \"\xaa\x55\x12\x06\", bytes(200)))"
perl $TOOLS/blocks.pl b.jpg "jpeg($make, app(4, bytes(32), \"\x2c\x01\x20\0\", bytes(200)), app(4, bytes(64), \"\x2c\x01\x20\0\", bytes(200)))"
perl $TOOLS/blocks.pl c.jpg "jpeg($make, app(4, bytes(32), \"\xaa\x55\x38\0\", bytes(200)), app(7, \"DJI-DBG\0\", '[a:1][b:2]'), app(5, 'x'))"
perl $TOOLS/blocks.pl d.jpg "jpeg($make, app(4, \"\xaa\x55\x12\x06\"), app(4, bytes(32), \"\xaa\x55\x38\0\"), app(3), app(7, \"DJI-DBG\0\"))"
sh $TOOLS/read_file.sh a.jpg b.jpg c.jpg d.jpg

### previews-in-segments
p='"\xff\xd8\xff\xdb" . bytes(40)'
perl $TOOLS/blocks.pl a.jpg "jpeg(app(2, $p), app(2, 'more'), app(2, 'and more'), app(3, $p), app(4, 'more'), app(5, 'end'))"
perl $TOOLS/blocks.pl b.jpg "jpeg(app(2, \"QVGA\0\", $p), app(3, $p), app(2, 'BGTH', $p))"
perl $TOOLS/blocks.pl c.jpg "jpeg(app(2, 'urn:iso:std:iso:ts:21496:-1', \"\0abc\"), app(2, 'other'), app(5, $p), app(4, 'x'))"
for i in a b c; do exiftool -b -previewimage $i.jpg; sh $TOOLS/read_file.sh $i.jpg; done

### junk-between-segments
perl $TOOLS/blocks.pl a.jpg '"\xff\xd8", app(15, "x"), "junk", app(1, EXIF, exif("II", 0x10f => "Canon")), "more\n", com("x"), "\0" x 10, "\xff" x 5, com("y\0\0"), sof(8, 8), "z", sos()'
perl $TOOLS/blocks.pl b.jpg '"\xff\xd8", app(1, EXIF, exif("II", 0x10f => "Canon")), "\xff\xd9"'
perl $TOOLS/blocks.pl c.jpg '"\xff\xd8", app(1, EXIF, exif("II", 0x10f => "Canon")), "\xff"'
perl $TOOLS/blocks.pl d.jpg '"\xff\xd8", com("x"), "\xff\xfe\0"'
perl $TOOLS/blocks.pl e.jpg '"\xff\xd8", com("x"), "\xff\xfe\0\x01"'
perl $TOOLS/blocks.pl f.jpg '"\xff\xd8", com("x"), "\xff\xfe\0\x10abc"'
perl $TOOLS/blocks.pl g.jpg '"\xff\xd8\xff"'
for i in a b c d e f g; do
  sh $TOOLS/read_file.sh $i.jpg
  exiftool -api ImageHashType=MD5 -ImageDataHash -JPEGImageLength -JPEGDigest -Trailer -a -G1 -s $i.jpg
done

### trailers
perl $TOOLS/blocks.pl a.jpg 'jpeg(app(1, EXIF, exif("II", 0x10f => "Canon"))), be32(20), "ftypmp42", bytes(100)'
perl $TOOLS/blocks.pl b.jpg 'jpeg(app(1, EXIF, exif("II", 0x10f => "Sony"))), "x" x 2000, "\xff\xd8\xff\xe0", bytes(100)'
perl $TOOLS/blocks.pl c.jpg 'jpeg(app(1, EXIF, exif("II", 0x10f => "Minolta"))), "x" x 20, "\0\xd8\xff\xdb", bytes(100)'
perl $TOOLS/blocks.pl d.jpg 'jpeg(app(1, EXIF, exif("II", 0x10f => "vivo", 0x9286 => "abc", 0x131 => "filter: abc; \n"))), "trailer"'
for i in a b c d; do
  sh $TOOLS/read_file.sh $i.jpg; exiftool -ee -a -G1 -x System:all $i.jpg; exiftool -ee -b -EmbeddedVideo $i.jpg
  exiftool -b -PreviewImage -Trailer $i.jpg; exiftool -v3 -ee $i.jpg | grep -v 'Date = '; exiftool -v2 -PreviewImage $i.jpg | grep -v 'Date = '
done

### image-data
# (0xff between the parts of the image data, and stand-alone markers)
perl $TOOLS/blocks.pl a.jpg 'jpeg(), "x"' && perl -0777 -pi -e 's/\xff\xd0/\xff\xff\xff\xd0\x12\xff\xd1/' a.jpg
perl $TOOLS/blocks.pl b.jpg '"\xff\xd8", com("x"), "\xff\x01", com("y"), "\xff\xd0", image()'
for i in a b; do
  exiftool -api ImageHashType=SHA256 -api RequestAll=3 -ImageDataHash -JPEGImageLength -JPEGDigest $i.jpg
  exiftool -v3 -ImageDataHash $i.jpg | grep -v 'Date = '; sh $TOOLS/read_file.sh $i.jpg
done

### jpeg-2000-codestream
perl $TOOLS/blocks.pl a.j2c 'j2c(seg(0x64, be16(1), "Latin \xe9"), seg(0x64, be16(0), "\0\1\2"), seg(0x64, be16(0xffff), "extension"), seg(0x64, be16(2), "other"))'
perl $TOOLS/blocks.pl b.j2c 'j2c(seg(0x64, be16(1)), "\xff\x74", be32(10), "abcdef", seg(0x64, be16(1), "x"), "\xff\x30", app(1, EXIF, exif("II", 0x10f => "Canon")))'
perl $TOOLS/blocks.pl c.j2c 'j2c("\xff\x75", be32(100000), "abc")'
perl $TOOLS/blocks.pl d.j2c 'j2c("\xff\x77", be32(3), "abc")'
perl $TOOLS/blocks.pl e.j2c '"\xff\x4f\xff\x51"'
perl $TOOLS/blocks.pl f.j2c '"\xff\x4f\xff\x51\0\x04ab\xff\x77\0"'
sh $TOOLS/read_file.sh a.j2c b.j2c c.j2c d.j2c e.j2c f.j2c
exiftool -b -a -Comment a.j2c; exiftool -o new.j2c -Comment=x a.j2c

### heic-of-xiaomi
# the item with the EXIF data has segments of a JPEG file
exif='app(1, EXIF, exif("II", 0x10f => "Xiaomi", 0x110 => "abc"))'
perl $TOOLS/blocks.pl a.heic "heic(Exif => be32(10) . $exif)"
perl $TOOLS/blocks.pl b.heic "heic(Exif => be32(10) . $exif . app(1, XMP, xmp('<dc:format>x</dc:format>')) . app(2, ICC, \"\x01\x01\", icc(200)) . com('text') . \"\0\0\0\")"
p='"\xff\xd8\xff\xe1" . bytes(100)'
perl $TOOLS/blocks.pl c.heic "heic(Exif => be32(10) . $exif . app(2, 'XMTH', be32(length($p)), \"\x02\", part($p, 0, 60)) . app(2, 'XMTH', part($p, 60)) . app(2, 'XMTH', 'abc'))"
perl $TOOLS/blocks.pl d.heic "heic(Exif => be32(10) . $exif . app(2, 'XMTH', be32(5), \"\x01\", $p) . \"\xff\xd9\" . app(2, 'XMTH junk') . com('text') . \"\xff\xd9\")"
perl $TOOLS/blocks.pl e.heic "heic(Exif => be32(10) . $exif . sos() . com('text') . 'junk')"
perl $TOOLS/blocks.pl f.heic "heic(Exif => be32(10) . $exif . 'junk' . com('text') . \"\xff\")"
for i in a b c d e f; do
  sh $TOOLS/read_file.sh $i.heic; exiftool -b -PreviewImage $i.heic
  exiftool -v3 -o new_$i.heic -Artist=me -XMP:Title=title $i.heic; exiftool -a -G1 -s -x System:all new_$i.heic
  exiftool -v2 -o xmp_$i.heic -XMP:Title=title $i.heic; exiftool -v2 -o del_$i.heic -Make= $i.heic
  exiftool -v2 -o none_$i.heic -EXIF:all= $i.heic; exiftool -v2 -o empty_$i.heic -all= $i.heic
done

### headers-in-heic
perl $TOOLS/blocks.pl a.heic 'heic(Exif => exif("II", 0x10f => "Canon"), mime => xmp("<dc:format>x</dc:format>"))'
perl $TOOLS/blocks.pl b.heic 'heic(Exif => EXIF . exif("II", 0x10f => "Canon"))'
perl $TOOLS/blocks.pl c.heic 'heic(Exif => be32(6) . EXIF . exif("II", 0x10f => "Canon"))'
perl $TOOLS/blocks.pl d.heic 'heic(Exif => be32(0) . exif("II", 0x10f => "Canon"))'
perl $TOOLS/blocks.pl e.heic 'heic(Exif => be32(1000) . exif("II", 0x10f => "Canon"))'
perl $TOOLS/blocks.pl f.heic 'heic(Exif => "abc")'
for i in a b c d e f; do
  sh $TOOLS/read_file.sh $i.heic; exiftool -v2 -o new_$i.heic -Artist=me -XMP:Title=title $i.heic; exiftool -v2 -o del_$i.heic -all= $i.heic
done

### preview-after-the-image
for i in Minolta NikonD70 OlympusE1 Pentax Casio2; do
  n=$(exiftool -s3 -PreviewImageLength $IMAGES/$i.jpg)
  perl $TOOLS/blocks.pl $i.jpg "file('$IMAGES/$i.jpg'), 'x' x 40, \"\0\xd8\xff\xdb\", bytes(100), \"\xff\xd8\xff\xdb\", bytes(100)"
  exiftool -v2 -PreviewImage $i.jpg | tail -20 | grep -v 'Date = '; exiftool -b -PreviewImage $i.jpg; exiftool -a -G1 -preview:all $i.jpg
  exiftool -a -G1 -preview:all -ee $i.jpg; exiftool -PreviewImage= -o none_$i.jpg $i.jpg; exiftool -Artist=x -v2 -o new_$i.jpg $i.jpg
done
