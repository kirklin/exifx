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

### zip-names
# Verbose output shows characters above 0xff in decoded names, but not those below.
perl -MArchive::Zip -e '
    my $zip = Archive::Zip->new;
    foreach (@ARGV) {
        utf8::decode(my $name = $_);
        $zip->addString("text", $name)->setLastModFileDateTimeFromUnix(1700000000);
    }
    $zip->writeToFileNamed("names.zip");
' "a.txt" "café.txt" "中文.txt" "café 中文 ÿĀ.txt" "$(printf '中%.0s' $(seq 100))"
exiftool -a -G3 -ZipFileName names.zip
exiftool -v1 names.zip | grep -v "File.*Date ="
exiftool -v4 names.zip | grep -v "File.*Date ="

### zip64-signatures
# Archive::Zip doesn't look at the signatures of the zip64 records in front of the end.
perl -e '
    my $entry = pack("v5V3v2", 20, 0, 0, 0x6dab, 0x58b1, 0, 0, 0, 5, 0);
    my $local = pack("V", 0x04034b50) . $entry . "a.txt";
    my $central = pack("Vv", 0x02014b50, 20) . $entry . pack("v3V2", 0, 0, 0, 0, 0) . "a.txt";
    my ($pos, $size) = (length($local), length($central));
    foreach ([ 0x06064b50, 0x07064b50 ], [ 0x06064b50, 0x07024b50 ], [ 0x06054b50, 0x07064b50 ],
             [ 0, 0 ], [ 3, 0x07064b50 ], [ 0x06064b50, 3 ], [ 4, 0x07064b50 ], [ 0x06064b50, 4 ])
    {
        my $record = pack("VQ<v2V2Q<4", $$_[0], 44, 45, 45, 0, 0, 1, 1, $size, $pos);
        my $locator = pack("VVQ<V", $$_[1], 0, $pos + $size, 1);
        my $end = pack("Vv4V2v", 0x06054b50, 0, 0, 1, 1, $size, $pos, 0);
        open my $fh, ">:raw", sprintf("%x-%x.zip", @$_) or die;
        print $fh $local, $central, $record, $locator, $end;
    }
'
exiftool -s -G1 -FileType -Warning -ZipFileName -r .

### zip-names-combined
# Perl prints a text with a character above 0xff as UTF-8, but without one the characters above 0x7f
# as single bytes. So it matters which names are in the same line, or in the same value.
perl -MArchive::Zip -e '
    my @names = map { utf8::decode($_); $_ } "caf\xc3\xa9.txt", "\xe4\xb8\xad.txt";
    push @names, "raw\xc3\xa9.txt", "\xe4.txt", "a&b.txt";
    foreach my $first (0 .. $#names) {
        my $zip = Archive::Zip->new;
        $zip->addString("text", $names[($first + $_) % @names])->setLastModFileDateTimeFromUnix(1700000000) foreach 0 .. 2;
        $zip->writeToFileNamed("$first.zip");
    }
'
exiftool -a -G3 -ZipFileName ?.zip
exiftool -a -G3 -X -ZipFileName ?.zip
exiftool -a -G3 -X -l -ZipFileName 0.zip 1.zip
exiftool -a -G3 -j -ZipFileName ?.zip
exiftool -a -G3 -csv -ZipFileName ?.zip
exiftool -a -G3 -csv -csvDelim "é" -ZipFileName 0.zip 1.zip
exiftool -a -T -ZipFileName ?.zip
exiftool -a -h -ZipFileName ?.zip
exiftool -a -E -ZipFileName ?.zip
exiftool -a -S -ec -ZipFileName 0.zip 1.zip
exiftool -a -G3 -php -ZipFileName 0.zip 1.zip
exiftool -p '$ZipFileName: $Doc2:ZipFileName - $Doc3:ZipFileName' ?.zip
exiftool -p '${ZipFileName;s/t/é/}' -p '${ZipFileName;$_=length}' ?.zip
printf '#[HEAD]start $ZipFileName\n#[SECT]section $ZipFileName\n#[BODY]é $ZipFileName\n#[ENDS]end\n#[TAIL]stop $ZipFileName\n' > names.fmt
exiftool -p names.fmt ?.zip
exiftool -v3 1.zip | grep -v 'File.*Date ='

### zip-mime-type
# The type of an open document may be anything.
perl -MArchive::Zip -e '
    foreach ([ 1, "application/vnd.oasis.opendocument.text" ], [ 2, "Application/X-\x85\xc3\xa9 z" ], [ 3, "0" ], [ 4, " " ]) {
        my $zip = Archive::Zip->new;
        $zip->addString($$_[1], "mimetype")->setLastModFileDateTimeFromUnix(1700000000);
        $zip->writeToFileNamed("$$_[0].odt");
    }
'
exiftool -s -G1 -FileType -FileTypeExtension -MIMEType -Warning *.odt
exiftool -b -MIMEType 2.odt

### short-mach-header
# The flags are missing at the end of the file.
perl -e '
    foreach (24 .. 28) {
        open my $fh, ">:raw", "$_.o" or die;
        print $fh substr(pack("V7", 0xfeedfacf, 0x0100000c, 0, 1, 2, 56, 0x85), 0, $_);
    }
'
exiftool -s -G1 -EXE:all -FileType -Warning *.o

### font-metrics-from-pipe
# without a line feed in the first 256 bytes, ExifTool finds no lines if the data comes from a pipe
printf 'StartFontMetrics 2.0' > one.afm
printf 'StartFontMetrics 2.0\nFontName Test\nVersion 1' > lines.afm
printf 'StartFontMetrics 2.0 %0300d\nFontName Test\n' 0 > long.afm
for f in one lines long; do
    exiftool -G1 -s --System:all $f.afm
    cat $f.afm | exiftool -G1 -s --System:all -
    exiftool -G1 -s --System:all - < $f.afm
done

### link-items-without-id
# After an item without ID, the next one is shown with the ID of an earlier file.
perl -e '
    sub link_file {
        my ($name, $items) = @_;
        open my $fh, ">:raw", $name or die;
        print $fh pack("VH32Vx52", 0x4c, "0114020000000000c000000000000046", 1), pack("va*", length $items, $items), "\0" x 4;
    }
    sub item { return pack("vCa*", 3 + length $_[1], @_) }
    link_file("known.lnk", item(0x2e, "\x80abc") . "\0\0");
    link_file("unknown.lnk", item(0x51, "abc") . "\0\0");
    link_file("cut.lnk", "\x05\0");
    link_file("cut2.lnk", item(0x51, "abc") . "\x05\0");
'
for f in *.lnk; do exiftool -v3 -u $f | grep -v Date; done
exiftool -v3 cut.lnk unknown.lnk known.lnk cut.lnk cut2.lnk | grep -v Date
exiftool -a -u -G1 -s -LNK:all known.lnk cut2.lnk unknown.lnk cut.lnk

### dos-postscript-to-output
# The header of a file from a DOS program is changed at the end, which isn't possible in a pipe.
perl -e '
    my $ps = "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n%%Creator: me\n%%EndComments\n%%Page: 1 1\nshowpage\n%%EOF\n";
    print pack("H8V6v", "c5d0d3c6", 30, length $ps, 0, 0, 0, 0, 0xffff), $ps;
' > a.eps
cp a.eps b.eps
exiftool -XMP:Title=t -o - a.eps | od -c | head -3
exiftool -XMP:Title=t -o - a.eps > out1
cat a.eps | exiftool -XMP:Title=t - > out2
(printf 'abc\n'; exiftool -XMP:Title=t -o - a.eps) > out3
printf 'abc\n' > out4
exiftool -XMP:Title=t -o - a.eps >> out4
exiftool -XMP:Title=t -o - a.eps b.eps > out5
for f in out?; do od -c $f | head -3; cksum < $f; done

### unusual-content
# Hot keys of links, reserved codes in PICT files, profiles of MIFF files, comments and seals in PPM files
perl -e '
    sub file { my $name = shift; open my $fh, ">:raw", $name or die; print $fh @_ }
    foreach (0, 0x30, 0x41, 0x5a, 0x5b, 0x70, 0x87, 0x88, 0x90, 0x91, 0x92, 0xff, 0x100, 0x141, 0x241, 0x441, 0x741, 0x770, 0xf41, 0x8041) {
        file(sprintf("%04x.lnk", $_), pack("VH32V2x24V3vx10", 0x4c, "0114020000000000c000000000000046", 0, 0x20, 5, 0, 1, $_), "\0" x 4);
    }
    my $start = "\0" x 512 . pack("n5", 0, 0, 0, 10, 10);
    my $data = pack("n", 2) . "\0\0ab" . "\0" x 300;
    foreach (0x17, 0x24, 0x27, 0x2f, 0x35, 0x3d, 0x72, 0x92, 0x9a, 0x9f, 0xa2, 0xaf, 0xb0, 0xcf, 0xd0, 0xfe, 0xff, 0x100, 0x1ff, 0x200,
             0x2ff, 0xbff, 0xc01, 0x7eff, 0x7f00, 0x7fff, 0x8000, 0x80ff, 0x8100, 0x8201, 0xffff) {
        file(sprintf("%04x.pct", $_), $start, pack("n4x22", 0x11, 0x2ff, 0xc00, 0xffff), pack("n", $_), $data, "\0\xff");
        file(sprintf("%02x.pct", $_), $start, "\x11\1", chr, $data, "\xff") if $_ < 0x100;
    }
    file("a.miff", "id=ImageMagick\ncolumns=1 rows=1 depth=8\nprofile-abc=5\nprofile-exif=4\nprofile-icc=3\nprofile-xmp=2\n\x0c\n:\x1a", "x" x 20);
    file("b.miff", "id=ImageMagick\nprofile=5 profile-=3 profile-APP1=100\n:\x1a", "x" x 20);
    my $seal = "<seal seal=1 d=\"x.com\" ka=\"rsa\" s=\"abc\"/>";
    file("a.ppm", "P6\n# a comment\n# another\n1 1\n255\nabc");
    file("b.pgm", "P5 # c\n1 1 # d\n65535\nab");
    file("c.pgm", "P5\n# $seal\n1 1\n255\na");
    file("d.pgm", "P5\n1 1\n255\na$seal");
'
for ext in lnk pct miff ppm pgm; do
    exiftool -a -G1 -s --system:all *.$ext
    exiftool -v3 -a -u *.$ext | grep -v Date
    exiftool -b -a -u --system:all *.$ext | cksum
done
