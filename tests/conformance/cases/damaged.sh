# Files with errors. (Most of these were found by "cargo xtask damage".)

### trailer-partly-readable
# the second entry of the AFCP directory points outside the file, after the first one has been written
perl -e 'local $/; open F, shift; binmode F; $_ = <F>; $i = rindex $_, "AXS!", length($_) - 13; substr($_, $i + 28, 4) = "\x7f\xff\xff\xf0"; print' $IMAGES/AFCP.jpg > a.jpg
exiftool -a -G1 -s -warning -afcp:all -iptc:all a.jpg
exiftool -v2 -o b.jpg -iptc:city='A town' -xmp:subject=word a.jpg
exiftool -o c.jpg -afcp:all= a.jpg
exiftool -m -o d.jpg -all= a.jpg

### invalid-bytes-in-messages
perl -pe 'BEGIN { binmode STDIN; binmode STDOUT } s/rdf:about/rdf\xc4about/g' < $IMAGES/ExtendedXMP.jpg > a.jpg
exiftool -a -G1 -s -warning a.jpg
exiftool -o b.jpg -xmp:subject=word a.jpg
perl -pe 'BEGIN { binmode STDIN; binmode STDOUT } s/(HasExtendedXMP[^0-9A-F]*)[0-9A-F]{4}/$1\xc4\xff\xe9A/' < $IMAGES/ExtendedXMP.jpg > c.jpg
exiftool -a -G1 -s -warning c.jpg
exiftool -a -G1 -s -warning -api extendedxmp=2 c.jpg
exiftool -v -o d.jpg -xmp:subject=word c.jpg
perl -e 'local $/; open F, shift; binmode F; $_ = <F>; s/Subject/Sub\xc4\xffct/; s/Keywords/Ke\xc4\xffords/; print' $IMAGES/MIE.mie > e.mie
exiftool -v e.mie | grep -av '  File[A-Za-z]*Date = '
exiftool -v -o f.mie -author=me e.mie
exiftool -api $(printf 'charset=a\304') -api $(printf 'byteunit=\377') -api $(printf 'structformat=\351') -api $(printf 'compact=\351') -ver
exiftool $(printf -- '-flash=a\304') $(printf -- '-exif:componentsconfiguration=\377, \304') -m -o g.jpg $IMAGES/Writer.jpg
