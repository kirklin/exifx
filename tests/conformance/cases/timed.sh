# Timed metadata of dashcams, drones and action cameras, in the formats that none of the test images has

### gps-blocks
perl $TOOLS/timed.pl d freegps
exiftool -a -G3:1 -s -ee3 --system:all d/*
exiftool -a -G1 -s -n --system:all d/*
rm -r d

### gps-blocks-verbose
perl $TOOLS/timed.pl d freegps
exiftool -v3 -ee d/type* | grep -av 'File.*Date ='
exiftool -v2 -U -ee3 d/[!t]* | grep -av 'File.*Date ='
rm -r d

### text-samples
perl $TOOLS/timed.pl d text
exiftool -a -G3:1 -s -ee3 --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
exiftool -j -n -D -ee --system:all d/*
rm -r d

### samples
perl $TOOLS/timed.pl d samples
exiftool -a -G3:1 -s -u -ee3 --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
exiftool -j -n -D -ee2 --system:all d/*
rm -r d

### timed-boxes
perl $TOOLS/timed.pl d boxes
exiftool -a -G3:1 -s -u -ee3 --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
exiftool -a -G1 -s -n --system:all d/*
rm -r d

### trailers
perl $TOOLS/timed.pl d trailers
exiftool -a -G3:1 -s -u -ee3 --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
exiftool -a -G1 -s -n --system:all d/*
rm -r d

### ligogps
perl $TOOLS/timed.pl d ligo
exiftool -a -G3:1 -s -ee3 --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
rm -r d

### gm-telemetry
perl $TOOLS/timed.pl d gm
exiftool -a -G3:1 -s -U -ee --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
exiftool -ee -api PrintCSV=1 d/*
rm -r d

### gopro-samples
perl $TOOLS/timed.pl d gopro
exiftool -a -G3:1 -s -u -ee3 --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
rm -r d

### garmin-fit
perl $TOOLS/timed.pl d fit
exiftool -a -G3:1 -s -U -ee3 --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
exiftool -j -n -D -ee --system:all d/*
rm -r d

### kandao
# (the order of warnings about values is random)
perl $TOOLS/timed.pl d kandao
exiftool -a -G3:1 -s -u -ee3 --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date =\|^  Warning = '
rm -r d

### protobuf
perl $TOOLS/timed.pl d protobuf
exiftool -a -G3:1 -s -U -ee3 --system:all d/*
exiftool -v3 -U -ee d/* | grep -av 'File.*Date ='
exiftool -j -n -D -ee --system:all d/*
rm -r d

### mini-boxes
perl $TOOLS/timed.pl d mini
exiftool -a -G1 -s -U --system:all d/*
exiftool -v3 -ee d/* | grep -av 'File.*Date ='
exiftool -Orientation#=3 -XMP:Title=new -Artist=me -o a/ d; echo $?
exiftool -all= -api Compress=1 -o b/ d; echo $?
exiftool -a -G1 -s --system:all a b
# (the box can't be edited in this type of file, so its header isn't read)
perl -pe 's/ftypmif3heic/ftypqt  qt  /' d/truncated50.heic > a.mov
exiftool -v2 -Mini:Orientation= -o c.mov a.mov; echo $?
rm -r d

### gopro-scale-without-numbers
# Perl gives a warning for these values, so the condition is false.
for scale in 'c 1 1 2' 'c 1 0 -' 'c 1 5 2_3_x' 'S 2 1 AB' 'S 2 0 -'; do
perl -e '
    sub klv { my ($tag, $type, $size, $n, $data) = @_; pack("a4aCn", $tag, $type, $size, $n) . $data . "\0" x (-length($data) % 4) }
    my ($type, $size, $n, $scale) = split " ", shift;
    ($scale = $n ? $scale : "") =~ tr/_/ /;
    my $list = klv("SCAL", $type, $size, $n, $scale) . klv("ACCL", "s", 6, 2, pack("n6", 1, 2, 3, 4, 5, 6))
        . klv("STNM", "c", 1, 3, "abc") . klv("ACCL", "c", 1, 4, "5 xy");
    my $data = "GoPro\0" . klv("DEVC", "\0", 1, length $list, $list);
    print "\xff\xd8\xff\xe6", pack("n", 2 + length $data), $data, "\xff\xd9";
' "$scale" > a.jpg
echo "== $scale"
exiftool -G1 -a -s -GoPro:all -Warning -Error a.jpg 2>&1 | sed 's/ at .*//'
exiftool -q -if '1' -s -b -GoPro:all a.jpg 2> /dev/null
echo "status $?"
exiftool -v3 a.jpg 2> /dev/null | grep -v 'File.*Date'
done
true
