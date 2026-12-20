# Photoshop image resources, IPTC and ICC profiles: damaged data and results of a session.

### photoshop-short-thumbnail
perl -e 'sub irb { my ($t, $d) = @_; $d .= "\0" if length($d) & 1; "8BIM" . pack("nnN", $t, 0, length $_[1]) . $d }
 $b = irb(0x409, "abc") . irb(0x40c, "\0" x 10);
 print "MM\0*\0\0\0\x08\0\1", pack("nnNNN", 0x8649, 1, length $b, 26, 0), $b' > a.tif
exiftool -a -G1 -s -Photoshop:all -Warning a.tif; echo $?
exiftool -PhotoshopThumbnail a.tif; exiftool -m -b -a -Photoshop:all a.tif | od -c
exiftool -m -j -Photoshop:all a.tif; exiftool -X -Photoshop:all a.tif; exiftool -h -Photoshop:all a.tif
exiftool -m -p '[$PhotoshopThumbnail]' a.tif; exiftool -m -b -p '[$PhotoshopThumbnail]' a.tif
exiftool -v2 a.tif | grep -v 'File[A-Za-z]*Date'

### warnings-fail-a-condition
perl -e 'print "MM\0*\0\0\0\x08\0\1", pack("nnNNN", 0x8649, 1, 24, 26, 0), "8BIM", pack("nnN", 0x409, 0, 11), "x" x 12' > a.tif
exiftool -m -if '$PhotoshopBGRThumbnail' -s3 -FileType a.tif; echo $?
# (without the position in the Perl code)
exiftool -m -v -if '$PhotoshopBGRThumbnail' -s3 -FileType a.tif 2> err; echo $?; sed 's, at /.* line [0-9]*\.,,' err; rm err
exiftool -m -v0 -if '$FileType' -if '$FileType < 1' -s3 -FileType a.tif; echo $?
exiftool -m -v0 -if 'warn("own\n"); 1' -s3 -FileType a.tif; echo $?
exiftool -m -if '$FileType' -s3 -FileType a.tif; echo $?

### icc-languages-in-a-session
perl -e 'sub mluc { "mluc\0\0\0\0" . pack("NNa4NNa4NN", 2, 12, "deDE", 4, 40, "frFR", 4, $_[0]) . "\0a\0b" }
 sub profile { my $d = $_[0]; my $h = pack("N", 144 + length $d) . "\0" x 8 . "mntrRGB XYZ " . "\0" x 104;
  $h . pack("Na4NN", 1, "gdb0", 144, length $d) . $d }
 for (["a", mluc(9999)], ["b", "zzzz" . "\0" x 20], ["c", mluc(40)]) {
  open F, ">$$_[0].icc"; print F profile($$_[1]); close F }'
exiftool -a -s '-GamutBoundaryDescription0*' -Warning a.icc b.icc c.icc; echo $?
exiftool -a -s '-GamutBoundaryDescription0*' -Warning b.icc c.icc; echo $?

### icc-without-table
perl -e 'print pack("N", 128), "\0" x 8, "mntrRGB XYZ ", "\0" x 104' > a.icc
exiftool -a -G1 -s -ICC_Profile:all -Warning a.icc; echo $?

### iptc-padding-for-its-digest
# (the IPTC data of IFD0 is padded for the digest, even if it isn't edited)
perl -e '$i = "\x1c\2\0\0\2\0\4\x1c\2\x69\0\3abc\x1c\2\x5a\0\4City"; $r = "8BIM" . pack("nnN", 0x406, 0, 6) . "\0\5\0\0\0\1";
 print "MM\0*\0\0\0\x08\0\2", pack("nnNN", 0x83bb, 7, length $i, 38), pack("nnNN", 0x8649, 1, length $r, 38 + length $i),
 "\0\0\0\0", $i, $r' > a.tif
exiftool -iptc:all -s a.tif; cp a.tif b.tif; cp a.tif c.tif
exiftool -photoshop:iptcdigest=new a.tif; echo $?; exiftool -a -G1 -s -IPTC:all -Photoshop:all -CurrentIPTCDigest -Warning a.tif
exiftool -photoshop:iptcdigest=new -iptc:city=x b.tif; echo $?; exiftool -a -G1 -s -IPTC:all -Photoshop:all -CurrentIPTCDigest -Warning b.tif
exiftool -photoshop:iptcdigest=old -iptc:keywords=x c.tif; echo $?; exiftool -a -G1 -s -IPTC:all -Photoshop:all -CurrentIPTCDigest -Warning c.tif

### blocks-by-condition
# (a block is deleted or replaced only if it has the given value)
cp "$IMAGES/ExifTool.tif" a.tif; cp "$IMAGES/XMP.xmp" a.xmp
exiftool -icc_profile -b a.tif > a.icc; exiftool -iptc -b a.tif > a.iptc; exiftool -xmp -b a.xmp > x.bin
exiftool -icc_profile -b "$IMAGES/ExifTool.jpg" > b.icc
exiftool '-icc_profile-<=b.icc' '-iptc-<=x.bin' a.tif; echo $?
exiftool '-icc_profile-<=a.icc' '-icc_profile<=b.icc' '-iptc-<=a.iptc' a.tif; echo $?; exiftool -G1 -s -ICC_Profile:all -IPTC:all a.tif
exiftool -v2 '-xmp-<=x.bin' -xmp:title=new a.xmp | grep -v value; exiftool -G1 -s -XMP:all a.xmp
rm a.icc b.icc a.iptc x.bin

### iptc-cut-in-a-header
# the file ends inside the header of an IPTC record, or right in front of it
perl -e '
    my $iptc = "\x1c\x02\x05\0\3abc\x1c\x02\x19\0\2de" . "\x1c\x02\x19\0\x01f";
    my $all = "8BIM\x04\x04\0\0" . pack("N", 500) . $iptc;
    my $head = pack("a4nx6nNNnnNN", "8BPS", 1, 3, 1, 1, 8, 3, 0, 512);
    foreach (0 .. 7, 12 .. 21) {
        open my $fh, ">:raw", "$_.psd" or die;
        print $fh $head . substr($all, 0, 12 + $_);
    }
'
for n in 0 1 2 3 4 5 6 7 12 13 14 15 16 17 18 19 20 21; do
  exiftool -v2 -o a$n.psd -IPTC:Keywords=k $n.psd; echo $?
  exiftool -v2 -m -o b$n.psd -IPTC:Keywords-=de -IPTC:ApplicationRecordVersion=2 $n.psd; echo $?
done

### write-photoshop-documents
# (also those with damaged resources, or with less data than there should be)
perl $TOOLS/formats.pl $CORPUS d psd
for f in d/*.ps[db]; do
  exiftool -Title=x -IPTC:City=y -IPTCDigest=new -o a.psd "$f"; exiftool -a -G1 -s a.psd | grep -v 'File[A-Za-z]*Date'; rm -f a.psd
done
exiftool -m -URL=http://x.org/a -CopyrightFlag=0 -EXIF:Make=b -Photoshop:XResolution=99 -XMP:all= -o a.psd d/psd_resources.psd
exiftool -a -G1 -s a.psd | grep -v 'File[A-Za-z]*Date'
exiftool -IPTCDigest-=old -v3 -o b.psd d/psd_resources.psd; exiftool -Photoshop:all= -v2 -o c.psd d/psd_resources.psd
exiftool -a -G1 -s -Photoshop:all b.psd c.psd
exiftool -v2 -Photoshop:WorkflowURL=http://x.org/ -IPTCDigest-=new -IPTCDigest=old -City=c -o e.psd d/psd_resources.psd; exiftool -a -G1 -s -Photoshop:all e.psd
perl $TOOLS/formats.pl $CORPUS d photoshop
exiftool -validate -warning -a -s -ext '*' d; exiftool -use mwg -a -G1 -s -Photoshop:all -IPTC:all -Warning -ext jpg -ext tif d
rm -r d

### write-iptc-documents
# (records of all kinds, with damaged lengths, other character sets or bytes in the wrong order)
perl $TOOLS/formats.pl $CORPUS d iptc_ psd_trailer
s() { exiftool -a -G1 -s -IPTC:all -Photoshop:all -Warning -ext '*' "$@"; }
for o in "-Keywords+=new" "-Keywords+=new -m" "-Keywords-=k -Keywords+=n" "-IPTC:all= -City=c" "-CodedCharacterSet=UTF8" "-CodedCharacterSet=UTF8 -Caption-Abstract=c -m" "-ObjectName=$(printf 'n\303\266')" \
    "-ApplicationRecordVersion=4 -EnvelopeRecordVersion=" "-IPTCDigest=new -City=c" "-IPTCDigest=old" "-IPTCDigest-=old -IPTCDigest=new -m" "-IPTCDigest-=new -IPTCDigest=old -City=" "-City=c -api CharsetIPTC=UTF8"; do
  exiftool $o -ext '*' -o o/ d; echo $?
  s o; rm -f o/*
done
exiftool -use mwg -a -G1 -s -IPTC:all -MWG:all -Warning -ext '*' d
# (warnings about several unknown tags depend on addresses in memory)
rm d/iptc_records.jpg d/iptc_news.jpg
exiftool -validate -warning -a -s -ext '*' d
# values that are too short, and numbers of pictures
exiftool -ContentLocationCode=AB -DateCreated=2020 -IPTC:Urgency=12 -ReferenceNumber=x -LanguageIdentifier=e -o a.jpg d/iptc_zeros.jpg; echo $?; s a.jpg; rm -f a.jpg
exiftool -Urgency^= -RasterizedCaption=abc -o a.jpg d/iptc_zeros.jpg; echo $?; s a.jpg; rm -f a.jpg
exiftool -m -Urgency^= -RasterizedCaption=abc -o a.jpg d/iptc_zeros.jpg; echo $?; s a.jpg; rm -f a.jpg
exiftool -m -ContentLocationCode=AB -LanguageIdentifier=e -By-line="$(printf '%040d' 1)" -o a.jpg d/iptc_zeros.jpg; echo $?; s a.jpg; rm -f a.jpg
for v in "5 (x), equip 7, 2020:01:02, no. 9" Unknown "1 2 3" "1 2 3 4 5" x; do
  exiftool -IPTCPictureNumber="$v" -o a.jpg d/iptc_zeros.jpg; echo $?; exiftool -s3 -IPTCPictureNumber a.jpg; exiftool -b -IPTCPictureNumber a.jpg | od -An -tx1; rm -f a.jpg
done
rm -r d o

### write-icc-files
# (a profile alone, from another file, and nothing that could be written)
exiftool -tagsfromfile $IMAGES/ICC_Profile.icc -icc_profile -o a.icc; echo $?; exiftool -G1 -s -ICC_Profile:all a.icc
exiftool '-icc_profile<=a.icc' -o b.icc; echo $?; cmp a.icc b.icc
exiftool -icc_profile= -o c.icc; echo $?
exiftool -icc_profile= -o c.icc a.icc; echo $?
exiftool -xmp:title=x -o c.icc; echo $?
exiftool -xmp:title=x a.icc; echo $?
exiftool '-icc_profile<filename' -o c.icc a.icc; echo $?
exiftool '-icc_profile<icc_profile' -o c.icc $IMAGES/Photoshop.psd; echo $?
rm -f a.icc b.icc c.icc
