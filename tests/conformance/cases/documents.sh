# Images, documents and archives with structures and errors that none of the test images has

### tags-without-value
# (the size of an XISF image may be incomplete, but the groups of all three tags are known)
xml='<?xml version="1.0"?><xisf version="1.0"><Image geometry="100" sampleFormat="UInt8"/></xisf>'
perl -e 'print "XISF0100", pack("VV", length $ARGV[0], 0), @ARGV' "$xml" > a.xisf
exiftool -f -G1 -s -ImageWidth -ImageHeight -NumPlanes a.xisf
exiftool -f -G0:1:2 -s '-Image*' '-NumPlanes#' a.xisf
exiftool -f -j -G1 -ImageHeight -Nothing -File:NumPlanes a.xisf
exiftool -a -G1 -s --system:all a.xisf
rm a.xisf

### thumbnails-without-image
# (the image starts after a header of 28 bytes)
perl -e '
    my $data = join "", map "8BIM" . pack("nnNa*", $$_[0], 0, length $$_[1], $$_[1]), [0x409, "BGR "], [0x40c, "x" x 28], [0x40c, "x" x 30];
    print "8BPS", pack("nx6nNNnnNN", 1, 3, 1, 1, 8, 3, 0, length $data), $data, pack("NN", 0, 0)' > a.psd
exiftool -a -G1 -s --system:all a.psd
exiftool -a -j '-*Thumbnail' -b a.psd
exiftool -PhotoshopThumbnail -b a.psd | wc -c
exiftool -m -a -X '-*Thumbnail' a.psd | grep -v File:
rm a.psd
