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
