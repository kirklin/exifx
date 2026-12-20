# SPDX-License-Identifier: GPL-3.0-or-later
#
# Files that are changed by the tests, in addition to the test images of ExifTool: small
# files of types that are missing there, and files with metadata in many formats.

package Sources;

use strict;
use warnings;
use Gen;

# Make all files
# Inputs: 0) directory with "images" (it is the current directory), 1) output directory,
#         2) directory of ExifTool
sub make_all {
    my ($dir, $up) = @_;
    mkdir $dir;
    values_from_files($dir);
    simple_types($dir);
    my @commands = (with_exif(), with_metadata(), videos(), with_xmp(), with_trailers());
    run_commands($up, $dir, @commands);
    more_types($dir);
}

sub save {
    my ($file, $data) = @_;
    open my $fh, '>', $file or die "$file: $!\n";
    binmode $fh;
    print $fh $data;
    close $fh;
}

sub load {
    my $file = shift;
    open my $fh, '<', $file or die "$file: $!\n";
    binmode $fh;
    local $/;
    return scalar <$fh>;
}

# Run ExifTool for a list of [ new file, old file (or '' for none), arguments... ]
# Inputs: 0) directory of ExifTool, 1) output directory, 2-N) commands
sub run_commands {
    my ($up, $dir, @commands) = @_;
    my $args = '';
    foreach (@commands) {
        my ($new, $old, @args) = @$_;
        unlink "$dir/$new";
        $args .= join("\n", '-q', '-q', '-m', '-o', "$dir/$new", map(argument($_, $dir), @args),
            $old ? place($old, $dir) : (),
            '-echo2', "($new)", '-execute') . "\n";
    }
    save("$dir/commands", $args);
    my $log = `$^X $up/exiftool -\@ $dir/commands 2>&1`;
    unlink "$dir/commands";
    my @missing = grep { not -s "$dir/$$_[0]" } @commands;
    # (warnings are expected for some of them)
    $log =~ s/^\(.*\)\n(?=\(|\z)//mg;
    warn "Sources: $log\n" if $ENV{WRITE_DEBUG} and $log =~ /\S/;
    warn "$$_[0] could not be made\n" foreach @missing;
}

sub place { my ($name, $dir) = @_; return $name =~ m{^images/} ? $name : "$dir/$name" }

sub argument {
    my ($arg, $dir) = @_;
    $arg =~ s{(<=|^)src/}{$1$dir/};
    if ($arg =~ /^#|[\r\n]|^\s/) {
        $arg =~ s/\\/\\\\/g;
        $arg =~ s/\n/\\n/g;
        $arg =~ s/\r/\\r/g;
        $arg = "#[CSTR]$arg";
    }
    return $arg;
}

#------------------------------------------------------------------------------
# contents of tags

sub values_from_files {
    my $dir = shift;
    save("$dir/abc.txt", 'abc');
    save("$dir/lines.txt", "first line\nsecond line\r\nlast line\n");
    save("$dir/empty.txt", '');
    save("$dir/utf8.txt", "Zo\xc3\xab \xe6\x97\xa5\xe6\x9c\xac\xf0\x9f\x98\x80");
    save("$dir/latin.txt", "Zo\xeb");
    save("$dir/utf16.txt", "\xff\xfeZ\0o\0\xeb\0");
    save("$dir/data.bin", join '', map chr($_ * 7 & 0xff), 0..99);
    save("$dir/long.txt", join '', map "This is line $_ of a long text.\n", 1..2500);
    # a color profile that needs several segments in JPEG files
    my $icc = load('images/ICC_Profile.icc') . join '', map pack('n', $_ * 257 & 0xffff), 0..50000;
    substr($icc, 0, 4) = pack 'N', length $icc;
    save("$dir/big.icc", $icc);
    # a small image for previews and thumbnails
    save("$dir/thumb.jpg", load('images/Writer.jpg'));
    my $preview = load('images/Writer.jpg');
    substr($preview, -2, 0) = "\x55" x 900;
    save("$dir/preview.jpg", $preview);
    save("$dir/plist.xml", <<'END');
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>a</key><integer>1</integer></dict></plist>
END
}

#------------------------------------------------------------------------------
# files without metadata

# Make a TIFF file
# Inputs: 0) byte order, 1) list of directories; each is a list of [ tag, format, value... ]
#         2) header (optional)
# The strips are 4 bytes per directory. A value may be a list of directories.
my %size = (1 => 1, 2 => 1, 3 => 2, 4 => 4, 5 => 8, 6 => 1, 7 => 1, 8 => 2, 9 => 4, 10 => 8, 11 => 4, 12 => 8, 13 => 4);
sub tiff {
    my ($order, $ifds, $header) = @_;
    my ($n, $N) = $order eq 'II' ? ('v', 'V') : ('n', 'N');
    my $data = $order . (defined $header ? $header : pack $n, 42) . pack $N, 0;
    my $link = 4;
    foreach (@$ifds) { $link = add_ifd(\$data, $_, $n, $N, $link) }
    return $data;
}

sub add_ifd {
    my ($data, $ifd, $n, $N, $link) = @_;
    my @values;
    foreach (@$ifd) {
        my ($tag, $format, @v) = @$_;
        my $d;
        if (ref $v[0]) {        # sub-directories
            my @offsets;
            foreach my $sub (@v) {
                my $at = length $$data;
                $$data .= "\0\0\0\0";
                add_ifd($data, $sub, $n, $N, $at);
                push @offsets, unpack $N, substr $$data, $at, 4;
            }
            @v = @offsets;
        }
        if ($v[0] eq 'strip') {
            $d = pack $N, length $$data;
            $$data .= "\x80\x40\x20\x10";
        }
        elsif ($format == 2 or $format == 7 or $format == 1 && $v[0] =~ /\D/) { $d = $v[0] }
        elsif ($size{$format} == 1) { $d = pack 'C*', @v }
        elsif ($size{$format} == 2) { $d = pack "$n*", @v }
        else { $d = pack "$N*", @v }
        my $count = length($d) / $size{$format};
        if (length $d > 4) {
            $$data .= "\0" if length($$data) & 1;
            my $at = length $$data;
            $$data .= $d;
            $d = pack $N, $at;
        }
        push @values, pack("$n$n$N", $tag, $format, $count) . substr "$d\0\0\0\0", 0, 4;
    }
    $$data .= "\0" if length($$data) & 1;
    my $at = length $$data;
    substr($$data, $link, 4) = pack $N, $at;
    $$data .= pack($n, scalar @values) . join('', @values) . pack($N, 0);
    return length($$data) - 4;
}

# Tags of a small image
sub image_tags {
    my ($width, $height, @more) = @_;
    my @tags = (
        [ 0x100, 3, $width ], [ 0x101, 3, $height ], [ 0x102, 3, 8 ], [ 0x103, 3, 1 ], [ 0x106, 3, 1 ],
        [ 0x111, 4, 'strip' ], [ 0x115, 3, 1 ], [ 0x116, 3, $height ], [ 0x117, 4, $width * $height ], @more,
    );
    return [ sort { $$a[0] <=> $$b[0] } @tags ];
}

sub png_chunk { my ($type, $data) = @_; return pack('N', length $data) . $type . $data . pack('N', crc($type . $data)) }

my @crc;
sub crc {
    my $data = shift;
    unless (@crc) {
        foreach my $n (0..255) {
            my $c = $n;
            $c = $c & 1 ? 0xedb88320 ^ ($c >> 1) : $c >> 1 foreach 1..8;
            push @crc, $c;
        }
    }
    my $c = 0xffffffff;
    $c = $crc[($c ^ $_) & 0xff] ^ ($c >> 8) foreach unpack 'C*', $data;
    return $c ^ 0xffffffff;
}

sub atom { my ($type, $data) = @_; return pack('N', 8 + length $data) . $type . $data }

# A video or audio file without samples
# Inputs: 0) content of "ftyp" (undef for none), 1) true to write the index first,
#         2) more atoms for "moov", 3) type of the track
sub movie {
    my ($brand, $first, $more, $type) = @_;
    my $ftyp = defined $brand ? atom('ftyp', $brand) : '';
    my @dates = (3786825600, 3786825601);
    my $matrix = pack 'N9', 0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000;
    my $samples = "\x01\x02\x03\x04\x05\x06\x07\x08";
    my $make = sub {
        my $offset = shift;
        my $entry = atom($type eq 'soun' ? 'mp4a' : 'jpeg',
            ("\0" x 6) . pack('n', 1) . ("\0" x 8) . ($type eq 'soun' ? pack('nnnnN', 2, 16, 0, 0, 44100 << 16)
            : ("\0" x 8) . pack('nnNNNn', 640, 480, 72 << 16, 72 << 16, 0, 1) . ("\0" x 32) . pack('nn', 24, 65535)));
        my $stbl = atom('stbl', atom('stsd', pack('NN', 0, 1) . $entry) . atom('stts', pack('NNNN', 0, 1, 2, 300))
            . atom('stsc', pack('NNNNN', 0, 1, 1, 2, 1)) . atom('stsz', pack('NNN', 0, 4, 2))
                . atom('stco', pack('NNN', 0, 1, $offset)));
        my $minf = atom('minf', atom($type eq 'soun' ? 'smhd' : 'vmhd', "\0" x ($type eq 'soun' ? 8 : 12))
            . atom('dinf', atom('dref', pack('NN', 0, 1) . atom('url ', "\0\0\0\1"))) . $stbl);
        my $mdia = atom('mdia', atom('mdhd', pack('NNNNNnn', 0, @dates, 600, 600, 0x55c4, 0))
            . atom('hdlr', pack('NN', 0, 0) . $type . ("\0" x 12) . "Handler\0") . $minf);
        my $tkhd = atom('tkhd', pack('NNNNNNNNnnnn', 3, @dates, 1, 0, 600, 0, 0, 0, 0, $type eq 'soun' ? 0x100 : 0, 0)
            . $matrix
            . pack('NN', $type eq 'soun' ? (0, 0) : (640 << 16, 480 << 16)));
        my $mvhd = atom('mvhd', pack('NNNNNNn', 0, @dates, 600, 600, 0x10000, 0x100) . ("\0" x 10) . $matrix
            . ("\0" x 24) . pack('N', 2));
        return atom('moov', $mvhd . atom('trak', $tkhd . $mdia) . $more);
    };
    my $size = length &$make(0);
    return $first ? $ftyp . &$make(length($ftyp) + $size + 8) . atom('mdat', $samples)
        : $ftyp . atom('mdat', $samples) . &$make(length($ftyp) + 8);
}

sub simple_types {
    my $dir = shift;
    my $image = image_tags(2, 2);
    save("$dir/min.tif", tiff('II', [ $image ]));
    save("$dir/min-mm.tif", tiff('MM', [ $image ]));
    save("$dir/pages.tif", tiff('II', [ image_tags(2, 2, [ 0xfe, 4, 0 ]), image_tags(1, 4, [ 0xfe, 4, 1 ]),
        image_tags(4, 1, [ 0xfe, 4, 2 ]) ]));
    save("$dir/subifd.tif", tiff('MM', [ image_tags(2, 2, [ 0x14a, 4, image_tags(1, 1), image_tags(2, 1),
        image_tags(1, 3) ],
        [ 0x8769, 4, [ [ 0x829a, 5, 1, 125 ], [ 0x9000, 7, '0230' ], [ 0xa001, 3, 1 ] ] ]) ]));
    # (these tags can only be changed where they exist)
    save("$dir/sony.tif", tiff('II', [ image_tags(2, 2, [ 0x10f, 2, "SONY\0" ], [ 0x110, 2, "ILCE-7M3\0" ],
        [ 0x14a, 4, image_tags(1, 1,
        [ 0x7031, 8, 257 ], [ 0x7032, 8, 16, 1..16 ], [ 0x7034, 8, 0 ], [ 0x7035, 8, 32, 1..32 ], [ 0x7036, 8, 1 ],
            [ 0x7037, 8, 16, 1..16 ],
        [ 0x7038, 4, 6048, 4024 ], [ 0x7310, 3, (512) x 4 ], [ 0x7313, 8, 2000, 1024, 1024, 1500 ],
            [ 0x74c7, 4, 4, 2 ], [ 0x74c8, 4, 6000, 4000 ]) ]) ]));
    # PNG and related
    my $ihdr = png_chunk('IHDR', pack 'NNC5', 1, 1, 8, 0, 0, 0, 0);
    my $idat = png_chunk('IDAT', "\x78\x9c\x63\xf8\x0f\x00\x01\x01\x01\x00");
    my $iend = png_chunk('IEND', '');
    save("$dir/min.png", "\x89PNG\r\n\x1a\n$ihdr$idat$iend");
    save("$dir/text.png", "\x89PNG\r\n\x1a\n$ihdr" . png_chunk('gAMA', pack 'N', 45455)
        . png_chunk('pHYs', pack 'NNC', 2835, 2835, 1)
        . png_chunk('tEXt', "Title\0Old title") . png_chunk('zTXt',
            "Comment\0\0\x78\x9c\x4b\x4c\x4a\x06\x00\x02\x4d\x01\x27")
        . png_chunk('iTXt', "Author\0\0\0en\0Author\0Zo\xc3\xab") . png_chunk('tIME', pack 'nC5', 2020, 1, 2, 3, 4, 5)
        . $idat . png_chunk('tEXt', "Software\0After the image") . $iend);
    save("$dir/min.mng", "\x8aMNG\r\n\x1a\n" . png_chunk('MHDR', pack 'N7', 1, 1, 25, 1, 1, 1, 1) . $ihdr . $idat
        . $iend . png_chunk('MEND', ''));
    save("$dir/min.jng", "\x8bJNG\r\n\x1a\n" . png_chunk('JHDR', pack 'NNC8', 1, 1, 8, 8, 8, 0, 0, 0, 0, 0)
        . png_chunk('JDAT', load('images/Writer.jpg')) . $iend);
    # formats with text headers
    save("$dir/min.pgm", "P5\n2 2\n255\n\x01\x02\x03\x04");
    save("$dir/min.pbm", "P4\n# a comment\n8 2\n\x55\xaa");
    save("$dir/min.ps", "%!PS-Adobe-3.0\n%%Title: Old title\n%%EndComments\n0 0 moveto\nshowpage\n%%EOF\n");
    save("$dir/min.eps", "%!PS-Adobe-3.0 EPSF-3.0\r%%BoundingBox: 0 0 10 10\r%%EndComments\r%%EndProlog\r"
        . "0 0 moveto\rshowpage\r%%Trailer\r%%EOF\r");
    save("$dir/min.jxl", "\0\0\0\x0cJXL \x0d\x0a\x87\x0a" . atom('ftyp', "jxl \0\0\0\0jxl ")
        . atom('jxlc', load('images/JXL.jxl')));
    save("$dir/min.gif", "GIF89a\1\0\1\0\x80\0\0\0\0\0\xff\xff\xff\x2c\0\0\0\0\1\0\1\0\0\x02\x02\x44\1\0\x3b");
    save("$dir/87a.gif", "GIF87a\1\0\1\0\x80\0\0\0\0\0\xff\xff\xff\x2c\0\0\0\0\1\0\1\0\0\x02\x02\x44\1\0\x3b");
    # RIFF
    my $vp8 = pack('v', 0x30) . "\x01\x00\x9d\x01\x2a\x01\x00\x01\x00"
        . "\x02\x00\x34\x25\xa4\x00\x03\x70\x00\xfe\xfb\xfd\x50\x00";
    my $vp8l = "\x2f\0\0\0\x00\x07\xd0\xff\xfe\xf7\xbf\xff\x81\x88\xe8\x7f\0";
    foreach ([ 'lossy.webp', 'VP8 ', $vp8 ], [ 'lossless.webp', 'VP8L', $vp8l ]) {
        my ($name, $type, $data) = @$_;
        my $chunk = $type . pack('V', length $data) . $data . (length($data) & 1 ? "\0" : '');
        save("$dir/$name", 'RIFF' . pack('V', 4 + length $chunk) . 'WEBP' . $chunk);
    }
    # QuickTime
    save("$dir/min.mov", movie(undef, 0, '', 'vide'));
    save("$dir/min.mp4", movie("mp42\0\0\0\0mp42isom", 1, '', 'vide'));
    save("$dir/min.m4a", movie("M4A \0\0\0\0M4A mp42isom", 1, '', 'soun'));
    save("$dir/free.mp4", movie("isom\0\0\2\0isomiso2mp41", 0, '', 'vide') . atom('free', "\0" x 200));
    # Photoshop
    my $psd = sub { my $v = shift; return '8BPS' . pack('nx6nNNnn', $v, 1, 1, 1, 8, 1) . pack('NN', 0, 0)
        . pack('N' x $v, (0) x $v) . "\0\0\x80" };
    save("$dir/min.psd", &$psd(1));
    save("$dir/min.psb", &$psd(2));
    save("$dir/min.pdf", pdf());
}

# A PDF file with a cross-reference table
sub pdf {
    my @objects = (
        '<< /Type /Catalog /Pages 2 0 R >>', '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
        '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] >>',
        "<< /Title (Old title) /Producer (abc) /CreationDate (D:20200102030405+01'00') >>",
    );
    my $d = "%PDF-1.4\n%\xe2\xe3\xcf\xd3\n";
    my @at;
    foreach (0..$#objects) { push @at, length $d; $d .= ($_ + 1) . " 0 obj\n$objects[$_]\nendobj\n" }
    my $xref = length $d;
    $d .= "xref\n0 5\n0000000000 65535 f \n" . join('', map sprintf("%010d 00000 n \n", $_), @at);
    return $d . "trailer\n<< /Size 5 /Root 1 0 R /Info 4 0 R >>\nstartxref\n$xref\n%%EOF\n";
}

#------------------------------------------------------------------------------
# files with metadata

my @exif = (
    '-IFD0:ImageDescription=A small image', '-IFD0:Make=Canon', '-IFD0:Model=Canon EOS 5D', '-IFD0:Orientation#=6',
    '-IFD0:XResolution=72', '-IFD0:YResolution=72', '-IFD0:ResolutionUnit=inches', '-IFD0:Software=Test 1.0',
    '-IFD0:ModifyDate=2020:01:02 03:04:05', '-IFD0:Artist=Someone', '-IFD0:Copyright=(c) 2020 Someone',
        '-IFD0:Rating=3',
    '-ExifIFD:ExposureTime=1/125', '-ExifIFD:FNumber=5.6', '-ExifIFD:ISO=200', '-ExifIFD:ExposureProgram=Manual',
    '-ExifIFD:DateTimeOriginal=2020:01:02 03:04:05', '-ExifIFD:CreateDate=2020:01:02 03:04:06',
        '-ExifIFD:OffsetTime=+02:00',
    '-ExifIFD:OffsetTimeOriginal=+02:00', '-ExifIFD:SubSecTimeOriginal=12', '-ExifIFD:ShutterSpeedValue=1/125',
        '-ExifIFD:ApertureValue=5.6',
    '-ExifIFD:ExposureCompensation=-1/3', '-ExifIFD:Flash=Fired', '-ExifIFD:FocalLength=50',
        '-ExifIFD:SubjectArea=100 200 30 40',
    '-ExifIFD:UserComment=A comment', '-ExifIFD:ColorSpace=sRGB', '-ExifIFD:ExifImageWidth=8',
        '-ExifIFD:ExifImageHeight=8',
    '-ExifIFD:LensModel=EF50mm f/1.8', '-ExifIFD:LensInfo=50mm f/1.8', '-ExifIFD:SerialNumber=1234567',
        '-InteropIFD:InteropIndex=R98',
    '-GPS:GPSLatitude=43.5', '-GPS:GPSLatitudeRef=N', '-GPS:GPSLongitude=118.25', '-GPS:GPSLongitudeRef=W',
        '-GPS:GPSAltitude=120.5',
    '-GPS:GPSAltitudeRef=Above Sea Level', '-GPS:GPSTimeStamp=01:02:03', '-GPS:GPSDateStamp=2020:01:02',
        '-GPS:GPSImgDirection=45.5',
    '-GPS:GPSImgDirectionRef=T',
);
my @thumbnail = ('-IFD1:Compression#=6', '-IFD1:XResolution=72', '-ThumbnailImage<=src/thumb.jpg');
my @iptc = (
    '-IPTC:CodedCharacterSet=UTF8', '-IPTC:ObjectName=A title', '-IPTC:Keywords=one', '-IPTC:Keywords=two',
        '-IPTC:Keywords=three',
    '-IPTC:Caption-Abstract=A caption', '-IPTC:By-line=Someone', '-IPTC:City=Kingston', '-IPTC:DateCreated=2020:01:02',
    '-IPTC:TimeCreated=03:04:05+01:00', '-IPTC:Urgency=5', '-IPTC:CopyrightNotice=(c) 2020',
        '-IPTC:SupplementalCategories=abc',
);
my @xmp = (
    '-XMP-dc:Title=A title', '-XMP-dc:Title-de=Ein Titel', '-XMP-dc:Title-fr-CA=Un titre',
        '-XMP-dc:Description=A description',
    '-XMP-dc:Creator=Someone', '-XMP-dc:Creator=Someone else', '-XMP-dc:Subject=one', '-XMP-dc:Subject=two',
        '-XMP-dc:Subject=three',
    '-XMP-xmp:CreateDate=2020:01:02 03:04:05+01:00', '-XMP-xmp:ModifyDate=2020:01:02 03:04:05', '-XMP-xmp:Rating=3',
        '-XMP-xmp:CreatorTool=Test 1.0',
    '-XMP-photoshop:City=Kingston', '-XMP-photoshop:DateCreated=2020:01:02', '-XMP-exif:ExposureTime=1/125',
        '-XMP-exif:GPSLatitude=43.5 N',
    '-XMP-exif:ExifVersion=0230', '-XMP-tiff:Make=Canon', '-XMP-tiff:Orientation#=6', '-XMP-xmpRights:Marked=True',
    '-XMP-xmpMM:DocumentID=abc', '-XMP-xmpMM:History={Action=saved,When=2020:01:02 03:04:05,SoftwareAgent=Test},'
        . '{Action=edited}',
    '-XMP-iptcCore:CreatorContactInfo={CiAdrCity=Kingston,CiEmailWork=a@b.c}',
    '-XMP-mwg-rs:RegionInfo={AppliedToDimensions={W=8,H=8,Unit=pixel},RegionList=[{Name=A,Type=Face,Area={X=0.5,'
        . 'Y=0.5,W=0.1,H=0.2,Unit=normalized}},{Name=B}]}',
);
my @photoshop = ('-Photoshop:XResolution=300', '-Photoshop:YResolution=300', '-Photoshop:URL=http://example.com/',
    '-Photoshop:PhotoshopQuality=9');

sub with_exif {
    return (
        [ 'exif.jpg', 'images/Writer.jpg', '-ExifByteOrder=II', @exif, @thumbnail ],
        [ 'exif-mm.jpg', 'images/Writer.jpg', '-ExifByteOrder=MM', @exif, @thumbnail ],
        [ 'exif.tif', 'min.tif', @exif ],
        [ 'exif-mm.tif', 'min-mm.tif', @exif ],
        [ 'exif.exif', '', '-ExifByteOrder=II', @exif ],
        [ 'gps.jpg', 'images/Writer.jpg', '-ExifByteOrder=MM', grep /GPS/, @exif ],
    );
}

sub with_metadata {
    my @icc = '-ICC_Profile<=images/ICC_Profile.icc';
    return (
        [ 'iptc.jpg', 'images/Writer.jpg', @iptc ],
        [ 'iptc-latin.jpg', 'images/Writer.jpg', "-IPTC:By-line=Zo\xc3\xab", '-IPTC:Keywords=one',
            '-IPTC:Keywords=two' ],
        [ 'photoshop.jpg', 'images/Writer.jpg', @photoshop, @iptc ],
        [ 'xmp.jpg', 'images/Writer.jpg', @xmp ],
        [ 'rich.jpg', 'exif.jpg', @iptc, @xmp, @photoshop, @icc, '-Comment=A comment', '-JFIF:XResolution=72',
            '-JFIF:YResolution=72',
            '-JFIF:ResolutionUnit=inches', '-Ducky:Quality=80', '-Ducky:Comment=abc', '-Adobe<=images/ExifTool.jpg' ],
        [ 'rich.tif', 'exif.tif', @iptc, @xmp, @photoshop, @icc ],
        [ 'rich.png', 'text.png', @exif, @iptc, @xmp, @icc, '-PNG:Copyright=(c) 2020' ],
        [ 'rich.jng', 'min.jng', @exif, @xmp, '-PNG:Title=abc' ],
        [ 'rich.mng', 'min.mng', @exif, @xmp, '-PNG:Title=abc' ],
        [ 'rich.gif', 'min.gif', @xmp, @icc, '-Comment=A comment' ],
        [ 'rich.webp', 'lossy.webp', @exif, @xmp, @icc ],
        [ 'rich.jp2', 'images/Jpeg2000.jp2', @exif, @iptc, @xmp ],
        [ 'rich.jxl', 'min.jxl', @exif, @xmp ],
        [ 'rich.flif', 'images/FLIF.flif', @exif, @xmp, @icc ],
        [ 'rich.psd', 'min.psd', @exif, @iptc, @xmp, @photoshop, @icc ],
        [ 'rich.psb', 'min.psb', @exif, @iptc, @xmp, @photoshop, @icc ],
        [ 'rich.pdf', 'min.pdf', @xmp, '-PDF:Author=Someone', '-PDF:Keywords=one', '-PDF:Keywords=two',
            '-PDF:Creator=abc' ],
        [ 'rich.ps', 'min.ps', @xmp, @iptc, '-PostScript:Creator=abc', '-PostScript:For=Someone' ],
        [ 'rich.eps', 'min.eps', @xmp, @iptc, @icc, '-PostScript:Title=abc' ],
        [ 'rich.ppm', 'images/PPM.ppm', '-Comment=A comment' ],
        [ 'rich.xmp', '', @xmp ],
        [ 'rich.mie', '', @exif, @xmp, @iptc, @icc, '-MIE-Doc:Title=A title', '-MIE-Doc:Author=Someone',
            '-MIE-Doc:Keywords=one',
            '-MIE-Doc:Keywords=two', '-MIE-Camera:Make=Canon', '-MIE-Geo:City=Kingston', '-MIE-GPS:Latitude=43.5 N',
                '-MIE-Image:ImageSize=8 8',
            '-MIE-Lens:FocalLength=50', '-MIE-Audio:Format=wav', '-MIE-Thumbnail:RelatedImage<=src/thumb.jpg' ],
        [ 'min.mie', '', '-MIE-Doc:Title=A title' ],
        [ 'min.xmp', '', '-XMP-dc:Format=image/jpeg' ],
        [ 'rich.exv', '', @exif, @iptc, @xmp, '-Comment=A comment' ],
        [ 'rich.vrd', 'images/CanonVRD.vrd', '-XMP:Title=A title' ],
        [ 'rich.dr4', 'images/CanonVRD.dr4', '-XMP:Title=A title' ],
        [ 'rich.icc', 'images/ICC_Profile.icc' ],
        [ 'rich.indd', 'images/InDesign.indd', @xmp ],
        [ 'rich.crw', 'images/CanonRaw.crw', '-XMP:Title=A title' ],
        [ 'rich.x3f', 'images/Sigma.x3f' ],
    );
}

sub videos {
    my @itemlist = ('-ItemList:Title=A title', '-ItemList:Artist=Someone',
        '-ItemList:ContentCreateDate=2020:01:02 03:04:05', '-ItemList:TrackNumber=1 of 10',
        '-ItemList:Genre=abc', '-ItemList:Comment=A comment', '-ItemList:CoverArt<=src/thumb.jpg',
            '-ItemList:Rating=None');
    my @userdata = ('-UserData:Title=A title', '-UserData:Author=Someone',
        '-UserData:DateTimeOriginal=2020:01:02 03:04:05', '-UserData:Make=Canon');
    my @keys = ('-Keys:Title=A title', '-Keys:Author=Someone', '-Keys:CreationDate=2020:01:02 03:04:05+01:00',
        '-Keys:GPSCoordinates=43.5 -118.25 120',
        '-Keys:Software=Test');
    return (
        [ 'rich.mov', 'min.mov', @itemlist, @userdata, @keys, @xmp ],
        [ 'rich.mp4', 'min.mp4', @itemlist, @userdata, @keys, @xmp, '-Microsoft:Title=abc', '-Microsoft:Category=abc' ],
        [ 'rich.m4a', 'min.m4a', @itemlist, @xmp ],
        [ 'items.m4a', 'images/QuickTime.m4a', @itemlist, @keys ],
        [ 'rich.heic', 'images/QuickTime.heic', @exif, @xmp ],
        [ 'rich.avif', 'images/QuickTime.avif', @exif, @xmp ],
        [ 'full.mov', 'images/QuickTime.mov', @itemlist, @userdata, @keys, @xmp ],
    );
}

# One file for each XMP namespace, with some of its tags, mainly lists and structures
sub with_xmp {
    my @out;
    my %tags;
    my $et = Image::ExifTool->new;
    foreach my $name (sort keys %Image::ExifTool::allTables) {
        my $table = Image::ExifTool::GetTagTable($name);
        next unless $$table{WRITE_PROC} and $$table{GROUPS} and $$table{GROUPS}{0} eq 'XMP';
        foreach (Gen::tags($table)) {
            my $info = $$_[2];
            my $w = $$info{Writable};
            $w = $$table{WRITABLE} unless defined $w or $$info{SubDirectory};
            my $group = $et->GetGroup($info, 1);
            next if not $w or $group =~ /^XMP(-pdfx)?$/ or $$info{RootTagInfo} or $$info{Protected};
            push @{$tags{$group}}, $info;
        }
    }
    foreach my $group (sort keys %tags) {
        Gen::seed('xmp file', $group);
        my @list = @{$tags{$group}};
        my @special = grep { $$_{Struct} or $$_{List} } @list;
        my @simple = grep { not $$_{Struct} and not $$_{List} } @list;
        @simple = map $simple[$_ * @simple / 24], 0..23 if @simple > 24;
        @special = map $special[$_ * @special / 24], 0..23 if @special > 24;
        my @args;
        foreach my $info (@simple, @special) {
            push @args, map "-$group:$$info{Name}=$_", Tags::xmp_samples($info, 2);
        }
        (my $file = lc $group) =~ s/^xmp-//;
        push @out, [ "xmp-$file.xmp", '', @args ];
    }
    return @out;
}

sub with_trailers {
    return (
        [ 'vrd.jpg', 'exif.jpg', '-CanonVRD<=images/CanonVRD.vrd' ],
        [ 'dr4.jpg', 'exif.jpg', '-CanonDR4<=images/CanonVRD.dr4' ],
    );
}

#------------------------------------------------------------------------------
# other file types which only differ in the header or in the name

sub more_types {
    my $dir = shift;
    my $tif = load("$dir/exif.tif");
    # raw formats based on TIFF, with the manufacturer that they are identified by
    my %make = (arw => 'SONY', sr2 => 'SONY', arq => 'SONY', '3fr' => 'Hasselblad', dcp => 'Canon',
        erf => 'SEIKO EPSON CORP.',
        fff => 'Hasselblad', mef => 'Mamiya', mos => 'Leaf', nef => 'NIKON CORPORATION', nrw => 'NIKON CORPORATION',
            pef => 'PENTAX',
        srw => 'SAMSUNG', gpr => 'GoPro', iiq => 'Phase One', cr2 => 'Canon', dng => 'Leica Camera AG',
            raw => 'Panasonic', tiff => 'Canon');
    foreach my $ext (sort keys %make) {
        my @tags = @{image_tags(2, 2)};
        my %extra = (dng => [ 0xc612, 1, 1, 4, 0, 0 ], gpr => [ 0xc612, 1, 1, 4, 0, 0 ]);
        my @maker = [ 0x927c, 7, "Test\0\1\2\3" . ("\x20" x 20) ];
        push @tags, [ 0x10f, 2, "$make{$ext}\0" ], [ 0x110, 2, "Model 1\0" ], [ 0x132, 2, "2020:01:02 03:04:05\0" ],
            [ 0x8769, 4, [ [ 0x829a, 5, 1, 125 ], [ 0x9003, 2, "2020:01:02 03:04:05\0" ], @maker ] ],
                $extra{$ext} || ();
        my $header = $ext eq 'dcp' ? 'RC' : undef;
        save("$dir/raw.$ext", tiff('II', [ [ sort { $$a[0] <=> $$b[0] } @tags ] ], $header));
    }
    save("$dir/raw.orf", tiff('II', [ image_tags(2, 2, [ 0x10f, 2, "OLYMPUS\0" ]) ], 'RO'));
    save("$dir/raw.ori", tiff('MM', [ image_tags(2, 2, [ 0x10f, 2, "OLYMPUS\0" ]) ], 'OR'));
    foreach (qw(hdp wdp jxr)) {
        save("$dir/min.$_", tiff('II', [ [ [ 0xbc01, 1, map $_, 1..16 ], [ 0xbc80, 4, 2 ], [ 0xbc81, 4, 2 ],
            [ 0xbcc0, 4, 'strip' ], [ 0xbcc1, 4, 4 ] ] ], "\xbc\x01"));
    }
    (my $rw2 = load('images/Panasonic.rw2')) =~ s/Panasonic/LEICA\0\0\0\0/;
    save("$dir/raw.rwl", $rw2);
    save("$dir/raw.crm", load('images/CanonRaw.cr3'));
    save("$dir/raw.ciff", load('images/CanonRaw.crw'));
    # JPEG
    save("$dir/exif.$_", load("$dir/exif.jpg")) foreach qw(jpe jpeg thm insp);
    save("$dir/two.mpo", load("$dir/exif.jpg") . load('images/Writer.jpg'));
    # JPEG 2000
    my $jp2 = load("$dir/rich.jp2");
    foreach ([ 'jpx', 'jpx ' ], [ 'jpm', 'jpm ' ], [ 'jph', 'jph ' ], [ 'j2k', 'jp2 ' ], [ 'jpf', 'jpx ' ]) {
        my ($ext, $brand) = @$_;
        (my $d = $jp2) =~ s/ftypjp2 /ftyp$brand/;
        save("$dir/rich.$ext", $d);
    }
    # QuickTime
    my %brand = (qw(3g2 3g2a 3gp 3gp4 3gp2 3g2a 3gpp 3gp5 aax aax\  dvb dvr1 f4a F4A\  f4b F4B\  f4p F4P\  f4v F4V\
        m4b M4B\  m4p M4P\  m4v M4V\ ),
        360 => "mp41", glv => "mp42", lrf => "mp42", lrv => "mp41", mqv => "mqt ", qt => "qt  ");
    foreach my $ext (sort keys %brand) {
        (my $b = $brand{$ext}) =~ tr/\\//d;
        save("$dir/min.$ext", movie("$b\0\0\0\0$b", 1, '', 'vide'));
    }
    save("$dir/rich.hif", load("$dir/rich.heic"));
    save("$dir/rich.heif", load("$dir/rich.heic"));
    save("$dir/rich.msf3", load("$dir/rich.heic"));
    save("$dir/rich.mif3", load("$dir/rich.heic"));
    # PostScript and others
    save("$dir/ps.ai", load("$dir/rich.ps"));
    save("$dir/pdf.ai", load("$dir/rich.pdf"));
    save("$dir/pdf.ait", load("$dir/rich.pdf"));
    save("$dir/rich.$_", load("$dir/rich.eps")) foreach qw(eps2 eps3 epsf);
    save("$dir/rich.$_", load("$dir/rich.ps")) foreach qw(ps2 ps3);
    save("$dir/rich.$_", load("$dir/rich.psd")) foreach qw(cs1 psdt);
    save("$dir/rich.$_", load("$dir/rich.indd")) foreach qw(ind indt);
    save("$dir/rich.apng", load("$dir/rich.png"));
    save("$dir/rich.icm", load("$dir/rich.icc"));
    save("$dir/rich.nksc", load("$dir/rich.xmp"));
    # all IPTC data
    my ($iptc) = load("$dir/iptc.jpg") =~ /8BIM\x04\x04\0\0\0\0(.*?)\xff\xdb/s;
    save("$dir/iptc.dat", substr $iptc, 2, unpack 'n', $iptc);
    # trailers
    my $jpg = load("$dir/exif.jpg");
    save("$dir/trailer.jpg", $jpg . "unknown data after the image\0\1\2\3");
    save("$dir/zeros.jpg", $jpg . "\0" x 300);
    save("$dir/preview-trailer.jpg", $jpg . load("$dir/preview.jpg"));
    my ($afcp) = load('images/AFCP.jpg') =~ /(AXS!.*)/s;
    my ($fotostation) = load('images/FotoStation.jpg') =~ /\xff\xd9(.*)/s;
    my ($photomechanic) = load('images/PhotoMechanic.jpg') =~ /\xff\xd9(.*)/s;
    save("$dir/fotostation.jpg", $jpg . $fotostation) if defined $fotostation;
    save("$dir/photomechanic.jpg", $jpg . $photomechanic) if defined $photomechanic;
    save("$dir/mie.jpg", $jpg . load("$dir/rich.mie"));
    my $record = sub { my ($tag, $data) = @_; return $data . pack 'nNN', $tag, 10 + length $data, 0xa1b2c3d4 };
    save("$dir/fotostation-previews.jpg", load('images/Writer.jpg') . &$record(3, load("$dir/thumb.jpg"))
        . &$record(4, load("$dir/preview.jpg")));
    save("$dir/trailers.jpg", $jpg . load("$dir/rich.mie") . load('images/CanonVRD.vrd')
        . (defined $photomechanic ? $photomechanic : ''));
    save("$dir/trailer.tif", $tif . "unknown data after the image");
    save("$dir/trailer.png", load("$dir/rich.png") . "unknown data after the image");
    save("$dir/trailer.gif", load("$dir/rich.gif") . "unknown data after the image");
}

1;
