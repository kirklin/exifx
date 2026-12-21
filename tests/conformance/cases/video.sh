# Audio and video files with streams, values and errors that none of the test images has

### transport-streams
perl $TOOLS/video.pl d ts
exiftool -a -G1 -s -u --system:all d/*
exiftool -v3 d/[!l]* | grep -av 'File.*Date ='
exiftool -a -G1 -s -Duration -validate -warning d/long*
rm -r d

### dashcam-streams
perl $TOOLS/video.pl d gps
exiftool -a -G1 -s --system:all d/*
exiftool -a -G3:1 -s -n -ee --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
rm -r d

### misb-streams
# (the order of warnings about values is random, and so are the addresses of binary data)
perl $TOOLS/video.pl d misb
exiftool -a -G3:1 -s -U -H -ee --system:all d/* | sed 's/(0x[0-9a-f]*)//g'
exiftool -v3 -ee d/* | grep -av 'File.*Date =\|^  Warning = '
exiftool -v3 -ee d/value* | grep -a '^  Warning = ' | sort
rm -r d

### misb-numbers
perl $TOOLS/video.pl d misb
exiftool -j -struct -G1 -ee -n -D --system:all d/* | sed 's/(0x[0-9a-f]*)//g'
rm -r d

### h264-streams
perl $TOOLS/video.pl d h264
exiftool -a -G3:1 -s -u -ee --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
exiftool -j -n -U -ee3 -G3 -H --system:all d/*
rm -r d

### mpeg
perl $TOOLS/video.pl d mpeg
exiftool -a -G1 -s -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
exiftool -j -n -D --system:all d/*
rm -r d

### flash-video
# (lists in lists are shown with their random addresses)
perl $TOOLS/video.pl d flv
exiftool -a -G1 -s -u --system:all d/* | sed 's/(0x[0-9a-f]*)//g'
exiftool -v3 d/* | grep -av 'File.*Date =' | sed 's/(0x[0-9a-f]*)//g'
exiftool -j -n -struct --system:all d/*
rm -r d

### shockwave-flash
perl $TOOLS/video.pl d swf
exiftool -a -G1 -s -u --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### real-media
perl $TOOLS/video.pl d real
exiftool -a -G1 -s -u --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
exiftool -fast3 -s -filetype -mimetype -title d/*
exiftool -j -n -D --system:all d/*
rm -r d

### asf
perl $TOOLS/video.pl d asf
exiftool -a -G1 -s -u --system:all d/*
exiftool -v3 -api LargeFileSupport=2 d/* | grep -av 'File.*Date ='
exiftool -j -n -b -D --system:all -api LargeFileSupport=0 d/*
rm -r d

### wtv
perl $TOOLS/video.pl d wtv
exiftool -a -G1 -s -u --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
exiftool -j -n -D --system:all d/*
rm -r d

### mxf
# (the order of warnings about values is random)
perl $TOOLS/video.pl d mxf
exiftool -a -G1 -s -u --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date =\|^  Warning = '
exiftool -j -n -G5 -ee3 --system:all d/*
rm -r d

### matroska
perl $TOOLS/video.pl d mkv
exiftool -a -G1 -s -u --system:all d/*
exiftool -a -G5 -s -ee --system:all d/*
exiftool -v3 -api LargeFileSupport=2 d/* | grep -av 'File.*Date ='
exiftool -j -struct -n -U --system:all d/*
rm -r d

### dv
perl $TOOLS/video.pl d dv
exiftool -a -G1 -s --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
exiftool -n -s -duration -framerate -totalbitrate - < d/start.dv
# (the size of the second file isn't known, so the duration of the first one is shown)
cat d/start.dv | exiftool -s -duration -framerate d/profile0_1.dv -execute -s -duration -framerate -
rm -r d

### float-map
perl $TOOLS/video.pl d pfm
exiftool -a -G1 -s --system:all d/*
exiftool -n -s -j --system:all d/*
exiftool -fast3 -s -filetype -mimetype d/*
rm -r d

### empty-chapter-list
perl -e 'print pack("N", 16), "ftypmp42\0\0\0\0", pack("N", 33), "moov", pack("N", 25), "udta", pack("N", 17), "chpl\1", "\0" x 8' > a.mp4
exiftool -a -G1 -s -UserData:all -warning a.mp4

### keywords-in-user-data
# (one string with zeros between the words, as an iPhone writes it, and the format of the specification)
perl -e 'sub atom { my $d = join "", @_[1..$#_]; pack("N", 8 + length $d) . $_[0] . $d }
my $words = join "", map pack("C/a", $_), qw(one two), "a b";
foreach (["a.mp4", "one\0two\0\0three"], ["b.mp4", pack("NnC", 0, 0x15c7, 3) . $words]) {
    open my $fh, ">:raw", $$_[0] or die;
    print $fh atom("ftyp", "mp42\0\0\0\0"), atom("moov", atom("udta", atom("kywd", $$_[1]))) }'
exiftool -s -G1 -UserData:all a.mp4 b.mp4
exiftool -s -G1 -UserData:all -sep " | " a.mp4 b.mp4
exiftool -s -G1 -UserData:all -api ListJoin=/ a.mp4 b.mp4
exiftool -p '$Keywords ${Keywords;$_ = join "+", $self->Options("ListSep"), $$self{OPTIONS}{ListSep}}' -sep "; " a.mp4 b.mp4
exiftool -j -UserData:all a.mp4 b.mp4

### user-data-of-tracks
# (the descriptions of these tags depend on whether the ones of a file were made before)
perl -e 'sub atom { my $d = join "", @_[1..$#_]; pack("N", 8 + length $d) . $_[0] . $d }
my $text = atom("\xa9swr", pack("nn", 3, 0), "1.5") . atom("\xa9nam", pack("nn", 5, 0), "Title");
foreach (["a.mp4", atom("udta", $text)], ["b.mp4", atom("trak", atom("udta", $text))]) {
    open my $fh, ">:raw", $$_[0] or die; print $fh atom("ftyp", "mp42\0\0\0\0"), atom("moov", $$_[1]) }'
exiftool -a -G1 --system:all b.mp4
exiftool -j --system:all a.mp4 -execute -a -G1 --system:all b.mp4
exiftool -X --system:all a.mp4 -execute -a -G1 --system:all b.mp4
exiftool -s --system:all a.mp4 -execute -a -G1 --system:all b.mp4
exiftool -csv --system:all a.mp4 -execute -a -G1 --system:all b.mp4

### rotation
# The matrix isn't changed if the angle is missing or isn't a number
for v in 90 '' abc 90x; do cp $IMAGES/QuickTime.mov a.mov; exiftool -v3 "-Rotation=$v" a.mov 2>&1 | grep -v '^  File\|^Rewriting' | grep 'Rotation\|Matrix\|image files'; exiftool -G1 -s -Rotation -MatrixStructure -a a.mov; done

### unusual-boxes
# (the order of warnings about values is random)
perl $TOOLS/video.pl d boxes
exiftool -a -G1 -s --system:all d/*
exiftool -a -G1 -s -n -U -ee3 --system:all d/*
exiftool -v3 -ee -U d/* | grep -av 'File.*Date =\|^  Warning = '
for n in 0 1 2; do echo "-- $n"; exiftool -s -a -ee -warning -error -api LargeFileSupport=$n d/size*; done
exiftool -s -a -G1 -ImageDataHash -warning d/place* d/sound*
exiftool -s -a -G1 -ImageDataHash -warning -ee d/place* d/sound*
exiftool -s -a -validate -warning d/*
rm -r d

### unusual-chunks
perl $TOOLS/video.pl d chunks
exiftool -a -G1 -s --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
for n in 0 1 2; do echo "-- $n"; exiftool -s -a -ee -warning -error -api LargeFileSupport=$n d/*_*; done
exiftool -s -a -G1 -ImageDataHash -warning d/*
exiftool -s -a -validate -warning d/*
rm -r d

### unusual-audio
perl $TOOLS/video.pl d audio
exiftool -a -G1 -s --system:all d/*
exiftool -a -G1 -s -n -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
exiftool -v3 -U d/unknown* | grep -av 'File.*Date ='
rm -r d

### unusual-images
perl $TOOLS/video.pl d images
exiftool -a -G1 -s --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
exiftool -a -G1 -s -JUMBF d/*
exiftool -b -JUMBF d/content.jp2 > content
for n in 1 2; do exiftool -a -G1 -s -api BlockExtract=$n --system:all d/content.jp2 d/several* d/*.jxl; done
exiftool -htmldump d/*.heic
exiftool -s -a -G1 -ImageDataHash -validate -warning d/*
rm -r d
