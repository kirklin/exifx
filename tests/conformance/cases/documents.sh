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
