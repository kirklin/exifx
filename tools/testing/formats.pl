#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write small files in formats for which ExifTool has no test image, or only one that
# doesn't reach all of the code: other versions, all kinds of values, and damaged files.
#
# Usage: formats.pl EXIFTOOL_DIR OUTPUT_DIR [TEXT...]     (only files whose name contains a TEXT)
#
# Test cases use the directory of the corpus instead of the first one. Then there are no PICT files.

use strict;
use warnings;
use Encode ();
use MIME::Base64 ();

@ARGV >= 2 or die "Usage: formats.pl EXIFTOOL_DIR OUTPUT_DIR [TEXT...]\n";
my ($exiftool, $out, @only) = @ARGV;
unshift @INC, "$exiftool/lib";
{ no warnings 'once'; $Image::ExifTool::configFile = '' }
my $has_library = -d "$exiftool/lib";
my ($images) = grep { -d $_ } "$exiftool/t/images", "$exiftool/images";
$ENV{TZ} = 'America/Toronto';
-d $out or mkdir $out or die "Can't create $out: $!\n";

# Write a file
sub put {
    my ($name, $data) = @_;
    return if @only and not grep { index($name, $_) >= 0 } @only;
    open my $fh, '>:raw', "$out/$name" or die "Can't write $out/$name: $!\n";
    print $fh $data or die;
    close $fh or die;
}

# Write a file, and shorter versions of it that end at some of the given lengths
sub put_cut {
    my ($name, $data, @len) = @_;
    put($name, $data);
    my ($base, $ext) = $name =~ /(.*)(\.\w+)$/;
    put("${base}_cut$_$ext", substr($data, 0, $_)) foreach @len;
}

# Contents of a test image of ExifTool
sub image {
    my $name = shift;
    open my $fh, '<:raw', "$images/$name" or die "Can't read $name: $!\n";
    local $/;
    return scalar <$fh>;
}

# ---- parts that several formats use --------------------------------------------------------

# TIFF data with a few tags
sub tiff {
    my $order = shift;
    my ($s, $l) = $order eq 'II' ? ('v', 'V') : ('n', 'N');
    my @tags = (
        [ 0x10f, 2, "Maker\0" ], [ 0x110, 2, "Model 1\0" ], [ 0x112, 3, pack($s, 6) ],
        [ 0x11a, 5, pack("$l$l", 300, 1) ], [ 0x11b, 5, pack("$l$l", 300, 1) ], [ 0x128, 3, pack($s, 2) ],
        [ 0x132, 2, "2020:01:02 03:04:05\0" ],
    );
    my $data = $order . pack("$s$l", 42, 8);
    my $dir = pack($s, scalar @tags);
    my $pos = 8 + 2 + 12 * @tags + 4;
    my $rest = '';
    foreach (@tags) {
        my ($id, $type, $val) = @$_;
        my $count = length($val) / (1, 1, 1, 2, 4, 8)[$type];
        $dir .= pack("$s$s$l", $id, $type, $count);
        if (length $val > 4) {
            $dir .= pack($l, $pos + length $rest);
            $val .= "\0" if length($val) & 1;
            $rest .= $val;
        } else {
            $dir .= $val . "\0" x (4 - length $val);
        }
    }
    return $data . $dir . pack($l, 0) . $rest;
}

# XMP with a few tags
sub xmp {
    my $title = shift || 'A title';
    return "<?xpacket begin='\xef\xbb\xbf' id='W5M0MpCehiHzreSzNTczkc9d'?>\n" .
        "<x:xmpmeta xmlns:x='adobe:ns:meta/'>\n<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\n" .
        "<rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:xmp='http://ns.adobe.com/xap/1.0/'" .
        " xmp:Rating='3'>\n<dc:title><rdf:Alt><rdf:li xml:lang='x-default'>$title</rdf:li></rdf:Alt></dc:title>\n" .
        "</rdf:Description>\n</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end='w'?>";
}

# IPTC with a few tags
sub iptc {
    return join '', map { pack('CCCn', 0x1c, 2, $$_[0], length $$_[1]) . $$_[1] }
        [ 5, 'Object name' ], [ 25, 'one' ], [ 25, 'two' ], [ 80, 'By-line' ];
}

# Photoshop resource block
sub photoshop {
    my ($id, $data) = @_;
    return '8BIM' . pack('nnN', $id, 0, length $data) . $data . (length($data) & 1 ? "\0" : '');
}

my $jpeg = image('Writer.jpg');
my $png = image('PNG.png');
my $icc = image('ICC_Profile.icc');

# ---- BMP -----------------------------------------------------------------------------------

{
    # the header and what follows it
    my $bmp = sub {
        my ($header, $rest) = @_;
        $rest = "\0" x 16 unless defined $rest;
        return 'BM' . pack('VVV', 14 + length($header) + length $rest, 0, 14 + length $header) . $header . $rest;
    };
    # fields: version, width, height, compression, length of the image, number of colors, important colors
    my $v3 = sub {
        my ($ver, $w, $h, $comp, $len, $n, $important) = @_;
        return pack('VVl<vvVVVVVV', $ver, $w, $h, 1, 24, $comp, $len, 2835, 11811, $n, $important);
    };
    put('BMP_os2.bmp', $bmp->(pack('Vv4', 12, 100, 50, 1, 8)));
    put('BMP_os2_16.bmp', $bmp->(pack('VV2vv', 16, 100, 50, 1, 8)));
    put('BMP_os2_v2.bmp', $bmp->(pack('Vv4', 64, 100, 50, 1, 8) . "\0" x 52));
    put('BMP_v3_flipped.bmp', $bmp->($v3->(40, 20, -10, 1, 0, 0, 0)));
    put('BMP_v3_bitfields.bmp', $bmp->($v3->(40, 20, 10, 3, 0, 16, 7)));
    put('BMP_v3_jpg.bmp', $bmp->($v3->(40, 20, 10, 4, length $jpeg, 0, 0), $jpeg));
    put('BMP_v3_png.bmp', $bmp->($v3->(40, 20, 10, 5, length $png, 0, 0), $png));
    put('BMP_v3_png_cut.bmp', $bmp->($v3->(40, 20, 10, 5, length $png, 0, 0), substr $png, 0, 100));
    put('BMP_v3_codec.bmp', $bmp->($v3->(40, 20, 10, unpack('V', 'MJPG'), 0, 0, 0)));
    put('BMP_v3_codec2.bmp', $bmp->($v3->(40, 20, 10, unpack('V', "\x01A\xff\x7f"), 0, 0, 0)));
    put('BMP_v3_codec3.bmp', $bmp->($v3->(40, 20, 10, 300, 0, 0, 0)));
    put('BMP_v3_codec4.bmp', $bmp->($v3->(40, 20, 10, unpack('V', "AB \0"), 0, 0, 0)));
    put('BMP_avi.bmp', $bmp->($v3->(68, 20, 10, 0, 600, 1, 2) . pack('V7', 1 .. 7)));
    put('BMP_56.bmp', $bmp->($v3->(56, 20, 10, 3, 600, 1, 2) . pack('V4', 0xff0000, 0xff00, 0xff, 0xff000000)));
    my $masks = pack('V4', 0xff0000, 0xff00, 0xff, 0xff000000);
    my $points = pack('V9', map { int($_ * 0x40000000) } 0.64, 0.33, 0.03, 0.3, 0.6, 0.1, 0.15, 0.06, 0.79) .
        pack('V3', 0x23333, 0x10000, 0x8000);
    foreach ([ rgb => pack('V', 0) ], [ device => pack('V', 1) ], [ cmyk => pack('V', 2) ], [ other => pack('V', 77) ],
        [ srgb => 'BGRs' ], [ win => ' niW' ], [ link => 'KNIL' ], [ text => 'dcba' ])
    {
        put("BMP_v4_$$_[0].bmp", $bmp->($v3->(108, 20, 10, 3, 600, 0, 0) . $masks . $$_[1] . $points));
    }
    my $v5 = sub {
        my ($space, $intent, $pos, $size, $rest) = @_;
        return $bmp->($v3->(124, 20, 10, 0, 64, 0, 0) . $masks . $space . $points . pack('V4', $intent, $pos, $size, 0),
            "\0" x 64 . $rest);
    };
    put('BMP_v5_srgb.bmp', $v5->('BGRs', 4, 0, 0, ''));
    put('BMP_v5_rgb.bmp', $v5->("\0" x 4, 8, 188, 5, 'extra'));
    my $path = "C:\\Profil\xe9 1.icc\0\0";
    put('BMP_v5_link.bmp', $v5->('KNIL', 1, 188, length $path, $path));
    put('BMP_v5_mbed.bmp', $v5->('DEBM', 2, 188, length $icc, $icc));
    put('BMP_v5_mbed_cut.bmp', $v5->('DEBM', 3, 188, length $icc, substr $icc, 0, 300));
    put('BMP_v5_link_cut.bmp', $v5->('KNIL', 1, 188, 99, $path));
    put('BMP_v5_zero.bmp', $v5->('DEBM', 2, 188, 0, ''));
    put_cut('BMP_cut.bmp', $bmp->($v3->(40, 20, 10, 0, 16, 0, 0)), 17, 30, 54);
    put('BMP_bad.bmp', $bmp->($v3->(39, 20, 10, 0, 16, 0, 0)));
}

# ---- BPG -----------------------------------------------------------------------------------

{
    my $number = sub {      # 7 bits in each byte, with a bit for more in all but the last one
        my $n = shift;
        my @bytes = $n & 0x7f;
        unshift @bytes, $n & 0x7f | 0x80 while $n >>= 7;
        return pack 'C*', @bytes;
    };
    # Inputs: 0) flags, 1) data after the header, 2-N) width, height and length of the image data
    my $bpg = sub {
        my ($flags, $data, @size) = @_;
        @size = (100, 50, 0) unless @size;
        return pack('a4n', "BPG\xfb", $flags) . join('', map { $number->($_) } @size) . $data;
    };
    my $extension = sub { my ($type, $data) = @_; return chr($type) . $number->(length $data) . $data };
    my $list = sub { my $data = join '', @_; return $number->(length $data) . $data };
    my $image = 'image' x 5;
    my $n = 0;
    put('BPG_flags' . $n++ . '.bpg', $bpg->($_, $image)) foreach 0, 0x1004, 0x1000, 4, 0x3f51, 0x5f02, 0x7003, 0x9010, 0xb020, 0xc030, 0xe040, 0xf0f0;
    put('BPG_size.bpg', $bpg->(0x2000, $image, 127, 128, 16383));
    put('BPG_size2.bpg', $bpg->(0x2000, $image, 16384, 0xffffffff, 0x7fffffff));
    put('BPG_size3.bpg', "BPG\xfb\x20\0\x80\1" . $image);          # (a number can't start with 0x80)
    put('BPG_size4.bpg', "BPG\xfb\x20\0" . "\xff" x 30);
    put('BPG_size5.bpg', "BPG\xfb\x20\0\x9f\xff\xff\xff\x7f\1\1$image");   # (more than 32 bits)
    put_cut('BPG_short.bpg', $bpg->(0x2000, $image), 5, 9, 20, 21);
    my @all = ($extension->(1, tiff('II')), $extension->(2, substr image('ICC_Profile.icc'), 0, 128), $extension->(3, xmp()),
        $extension->(4, "BPG\xfbthumbnail"), $extension->(5, 'animation'), $extension->(6, 'unknown'), $extension->(1, ''));
    put('BPG_ext.bpg', $bpg->(8, $list->(@all) . $image));
    put('BPG_ext_long.bpg', $bpg->(8, $list->(@all) . $image, 300, 70000, 3000000));
    put('BPG_ext_pad.bpg', $bpg->(8, $list->($extension->(1, "\0" . tiff('MM')), $extension->(1, "\0\0" . tiff('MM'))) . $image));
    my $data = $bpg->(8, $list->(@all));
    put("BPG_ext_cut$_.bpg", substr $data, 0, $_) foreach 21, 100, length($data) - 1;
    put('BPG_ext_none.bpg', $bpg->(8, '', 0xfffffff, 0xfffffff, 0xfffffff) . 'xxxx');
    put('BPG_ext_empty.bpg', $bpg->(8, "\0$image"));
    put('BPG_ext_huge.bpg', $bpg->(8, $number->(10000001) . $image));
    put('BPG_ext_bad.bpg', $bpg->(8, "\x80\1$image"));
    put('BPG_ext_bad_size.bpg', $bpg->(8, $list->("\1\x80\1" . 'x' x 30) . $image));
    put('BPG_ext_too_long.bpg', $bpg->(8, $list->("\3\x7f" . 'x' x 30) . $image));
    put('BPG_ext_only_type.bpg', $bpg->(8, $list->($extension->(5, 'x' x 20), "\3") . $image));
}

# ---- ICO and CUR ---------------------------------------------------------------------------

{
    my $entry = sub { pack('C4v2V2', @_) };
    my @icons = map { $entry->(@$_) } [ 16, 16, 16, 0, 1, 4, 296, 54 ], [ 0, 0, 0, 0, 1, 32, 5000, 350 ],
        [ 48, 32, 0, 0, 7, 9, 1000, 5350 ];
    put('ICO.ico', pack('v3', 0, 1, 3) . join('', @icons) . "\0" x 40);
    put('ICO_none.ico', pack('v3', 0, 1, 0) . "\0" x 40);
    put('ICO_zero_char.ico', pack('v3', 0, 1, 48) . join('', @icons) . "\0" x 400);
    put('ICO_cut.ico', pack('v3', 0, 1, 3) . join('', @icons[0, 1]) . 'abc');
    put('CUR.cur', pack('v3', 0, 2, 2) . join('', @icons[1, 2]));
    put('CUR_as_ico.cur', pack('v3', 0, 1, 1) . $icons[2]);
    put('ICO_as_cur.ico', pack('v3', 0, 2, 1) . $icons[2]);
}

# ---- PCX -----------------------------------------------------------------------------------

{
    my $pcx = sub {
        my ($version, $bits, $margins, $mode, $screen) = @_;
        return pack('C4v6', 10, $version, 1, $bits, @$margins, 72, 96) . "\0" x 48 .
            pack('CCvvv2', 0, 3, 100, $mode, @$screen) . "\0" x 60;
    };
    put('PCX_0.pcx', $pcx->(0, 1, [ 0, 0, 99, 49 ], 0, [ 0, 0 ]));
    put('PCX_2.pcx', $pcx->(2, 4, [ 10, 20, 109, 69 ], 1, [ 640, 0 ]));
    put('PCX_4.pcx', $pcx->(4, 8, [ 10, 20, 5, 5 ], 2, [ 640, 480 ]));
    put('PCX_bad_mode.pcx', $pcx->(5, 8, [ 0, 0, 9, 9 ], 3, [ 640, 480 ]));
    put('PCX_bad_version.pcx', $pcx->(6, 8, [ 0, 0, 9, 9 ], 1, [ 640, 480 ]));
    put('PCX_cut.pcx', substr($pcx->(3, 2, [ 0, 0, 9, 9 ], 1, [ 640, 480 ]), 0, 0x4f));
}

# ---- PICT ----------------------------------------------------------------------------------

if ($has_library) {
    # get the definitions from the module
    require Image::ExifTool;
    require Image::ExifTool::PICT;
    open my $fh, '<', "$exiftool/lib/Image/ExifTool/PICT.pm" or die;
    my $code = do { local $/; <$fh> };
    my ($text) = $code =~ /^my %structs = \((.*?)^\);/ms;
    my %structs = eval $text;
    $@ and die $@;
    # values of fields that matter
    my %fixed = (
        rowBytes => 16, dataSize => 40, ctSize => 1, matteSize => 0, maskSize => 0, nameLen => 5, polySize => 18,
        rgnSize => 14, count => 6, packType => 0, patType => 1,
        'FontName.size' => 9, 'Int16Data.size' => 4, 'Int32uData.size' => 7, 'LongComment.size' => 10,
        'Point.v' => 1, 'Point.h' => 2,
    );
    our (%val, $n);
    $n = 0;
    # data of a value
    my $value;
    $value = sub {
        my ($format, $count, $name, %set) = @_;
        if (not defined $count) {
            $count = $format =~ s/\[(.+)\]\s*$//s ? eval $1 : 1;
            $@ and die $@;
        }
        $format =~ s/^\s+//;
        return '' if $format eq 'null';
        if ($structs{$format}) {
            my $data = '';
            foreach (1 .. $count) {
                local %val = %val;
                my @fields = @{$structs{$format}};
                while (@fields) {
                    my ($field, $type) = splice @fields, 0, 2;
                    if (ref $type) {
                        # image data: rows with their length, or without
                        my $rows = $val{height} || 2;
                        my $row = $val{pixMap}{rowBytes} & 0x3fff;
                        $data .= $row < 8 || ($val{pixMap}{packType} || 0) == 1 ? 'p' x ($row * $rows) :
                            $val{pixMap}{packType} == 2 ? 'q' x int($row * $rows * 3 / 4 + 0.5) :
                            pack($row > 250 ? 'n/a*' : 'C/a*', 'packed') x $rows;
                        next;
                    }
                    my $set = $set{"$format.$field"};
                    $set = $set{$field} unless defined $set;
                    $set = $fixed{"$format.$field"} unless defined $set;
                    $set = $fixed{$field} unless defined $set;
                    if (defined $set and $type =~ /^int(8|16|32)(u|s)$/) {
                        $val{$field} = $set;
                        $data .= pack({ 8 => 'C', 16 => 'n', 32 => 'N' }->{$1}, $set);
                    } elsif (defined $set) {
                        $data .= $set;
                    } else {
                        local $val{_} = 0;
                        $data .= $value->($type, undef, $field, %set);
                        if ($structs{$type}) {
                            $val{$field} = { %set, map { $_ => $set{$_} // $fixed{$_} } qw(rowBytes packType) };
                            $val{height} = 2 if $field eq 'pixMap';
                        }
                    }
                }
            }
            return $data;
        }
        my %size = (int8 => 1, int16 => 2, int32 => 4, fixed32 => 4, string => 1, binary => 1);
        $format =~ /^(\D+\d*?)([us]?)$/ or die "format $format";
        my $base = $format =~ /^(string|binary)$/ ? $1 : substr $format, 0, -1;
        my $size = $size{$base} or die "format $format";
        return substr('text and more text' x 20, 0, $count) if $base eq 'string';
        return join '', map { $size == 4 ? pack('nn', ++$n % 7, 0x4000) : pack($size == 1 ? 'C' : 'n', ++$n * 3 % 200) } 1 .. $count;
    };
    # all fields have a rectangle of 2 rows and 8 columns
    my $rect = pack('n4', 1, 2, 3, 10);
    my %rects = map { $_ => $rect } 'PixMap.bounds', 'BitMap.bounds';
    my $bounds = pack('n5', 500, 10, 20, 110, 220);
    my $header1 = $bounds . pack('CC', 0x11, 0x01);
    my $header2 = $bounds . pack('nnn', 0x11, 0x02ff, 0x0c00);
    my $v2 = $header2 . pack('nn', 0xffff, 0xffff) . pack('N4', 10 << 16, 20 << 16, 110 << 16, 220 << 16) . pack('N', 0);
    my $x2 = sub { $header2 . pack('nnNN', 0xfffe, 0, @_) . pack('n4N', 10, 20, 110, 220, 0) };
    my $main = Image::ExifTool::GetTagTable('Image::ExifTool::PICT::Main');
    my @ops = sort { $a <=> $b } grep { /^\d+$/ and ref $$main{$_} } keys %$main;
    my %format = map { my $t = $$main{$_}; $_ => (ref $t eq 'ARRAY' ? $$t[0] : $t)->{Format} } @ops;
    # an opcode with its data
    my $op = sub {
        my ($ver, $op, %set) = @_;
        my $format = $format{$op};
        $format =~ s/#$/$ver/;
        my $data = pack($ver == 1 ? 'C' : 'n', $op) . $value->($format, undef, '', %rects, %set);
        $data .= "\0" if $ver == 2 and length($data) & 1;
        return $data;
    };
    my $known = sub { ($format{$_[0]} || 'Unknown') !~ /Unknown/ };
    put('PICT_v1.pict', "\0" x 512 . $header1 . join('', map { $op->(1, $_) } grep { $_ < 0xff and $known->($_) and $_ != 0x8200 } @ops) . "\xff");
    put('PICT_v1_resource.pct', $header1 . $op->(1, 7) . "\xff");
    my @v2 = map { $op->(2, $_) } grep { $_ != 0xff and $known->($_) and $_ != 0x8200 } @ops;
    put('PICT_v2.pict', "\0" x 512 . $v2 . join('', @v2) . pack('n', 0xff));
    put('PICT_v2_resource.pct', $v2 . $v2[1] . pack('n', 0xff));
    put('PICT_v2_no_end.pict', $v2 . join('', @v2[0 .. 9]));
    put_cut('PICT_v2_short.pict', $v2 . join('', @v2[0 .. 4]), 11, 39, 50, 60, 70);
    put('PICT_ext.pict', "\0" x 512 . $x2->(300 << 16, 150 << 16) . $op->(2, 7) . pack('n', 0xff));
    put('PICT_ext_small.pict', $x2->(0x8000, 0xffff0000) . pack('n', 0xff));
    put('PICT_ext_zero.pict', $x2->(0, 72 << 16) . pack('n', 0xff));
    put('PICT_empty_rect.pict', pack('n5CC', 0, 10, 20, 10, 220, 0x11, 1) . "\xff");
    put('PICT_negative.pict', pack('n5CC', 0, 0xfff0, 0xff00, 10, 220, 0x11, 1) . "\xff");
    foreach (0x17, 0x18, 0x24, 0x25, 0x3f, 0x92, 0xd0, 0xfe, 0x100, 0x1ff, 0x2ff, 0x7f12, 0x8001, 0x8101, 0x8201, 0x9000, 0xffff) {
        put(sprintf('PICT_op%.4x.pict', $_), $v2 . pack('nn', $_, 4) . 'data' . pack('n', 0xff));
    }
    # all kinds of image data
    foreach ([ row4 => 4 ], [ unpacked => 16, 1 ], [ nopad => 16, 2 ], [ rows => 16, 0 ], [ long => 0x8000 | 300, 4 ]) {
        my ($name, $row, $pack) = @$_;
        my %set = (rowBytes => $row, packType => $pack || 0);
        put("PICT_data_$name.pict", $v2 . join('', map { $op->(2, $_, %set) } 0x90, 0x91, 0x98, 0x99, 0x9a, 0x9b) . pack('n', 0xff));
    }
    put('PICT_dither.pict', $v2 . $op->(2, 0x12, patType => 2) . $op->(2, 0x13) . pack('n', 0xff));
    put('PICT_odd_polygon.pict', $v2 . join('', map { $op->(2, 0x70, polySize => $_) . 'x' } 10, 11, 12, 13) . pack('n', 0xff));
    # the preview image, which is in compressed QuickTime data
    my $qt = sub {
        my ($compressor, $data, $mask) = @_;
        my $descr = pack('Na4NnnNa4NNnnNNNnCa31nn', 86, 'jpeg', 0, 0, 1, 0, 'appl', 512, 512, 100, 50, 72 << 16, 72 << 16,
            length $data, 1, length $compressor, $compressor, 24, 0xffff);
        # (without a matte, because ExifTool prints a warning of Perl for it)
        my $body = pack('nN9N', 0, 0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000, 0) . $rect . pack('n', 0x40) .
            $rect . pack('NN', 0x200, length $mask) . $mask . $descr . $data;
        return pack('nN', 0x8200, length $body) . $body . (length($body) & 1 ? "\0" : '');
    };
    my $small = substr($jpeg, 0, 700) . "\xff\xd9";
    put('PICT_qt.pict', $v2 . $qt->('Photo - JPEG', $jpeg, '') . pack('n', 0xff));
    put('PICT_qt_mask.pict', $v2 . $qt->('Photo - JPEG', $small, 'mask') . pack('n', 0xff));
    put('PICT_qt_other.pict', $v2 . $qt->('Video', $small, '') . pack('n', 0xff));
    put('PICT_qt_invalid.pict', $v2 . $qt->('Photo - JPEG', 'not a JPEG image', '') . pack('n', 0xff));
    put('PICT_qt_cut.pict', $v2 . substr($qt->('Photo - JPEG', $small, ''), 0, 300));
}

# ---- DPX -----------------------------------------------------------------------------------

{
    # fields: position => [ format, value ]; upper case formats are changed for the byte order
    my $dpx = sub {
        my ($order, %set) = @_;
        my ($s, $l, $f) = $order eq 'MM' ? ('n', 'N', 'N') : ('v', 'V', 'V');
        my $data = "\xff" x 2080;
        my $put = sub { substr($data, $_[0], length $_[1]) = $_[1] };
        $put->(0, $order eq 'MM' ? 'SDPX' : 'XPDS');
        my %int = (4 => 2048, 16 => 9999, 20 => 1, 24 => 1664, 28 => 384, 660 => 0xffffffff, 772 => 20, 776 => 10, 780 => 0,
            1628 => 0xffffffff, 1632 => 0xffffffff, 1920 => 0x01020304);
        my %short = (768 => 0, 770 => 1);
        my %text = (8 => [ 8, 'V2.0' ], 36 => [ 100, 'image.dpx' ], 136 => [ 24, '2020:01:02:03:04:05:EST' ],
            160 => [ 100, "Cr\xe9ator" ], 260 => [ 200, 'Project' ], 460 => [ 200, '(c)' ], 820 => [ 32, 'First' ],
            892 => [ 32, 'Second' ], 1432 => [ 100, 'source.tif' ], 1532 => [ 24, '2019:01:02:03:04:05' ],
            1556 => [ 32, 'Scanner' ], 1588 => [ 32, '12345' ], 1732 => [ 32, 'Frame' ], 1764 => [ 100, 'Slate' ],
            1972 => [ 76, 'reserved' ], 2048 => [ 32, 'User' ]);
        $int{$_} = delete $set{$_} foreach grep { defined $int{$_} } keys %set;
        $short{$_} = delete $set{$_} foreach grep { defined $short{$_} } keys %set;
        $put->($_, pack($l, $int{$_})) foreach keys %int;
        $put->($_, pack($s, $short{$_})) foreach keys %short;
        $put->($_, pack("a$text{$_}[0]", $text{$_}[1])) foreach keys %text;
        $put->(800, pack('C4', 50, 2, 6, 10));
        # (floating point numbers)
        $put->($_, pack($f, unpack('L', pack('f', $$_[1])))) foreach ();
        $put->($_, $order eq 'MM' ? reverse(pack('f<', $set{$_})) . '' : pack('f<', $set{$_})) foreach grep { $_ =~ /^1(724|728|940)$/ } keys %set;
        $put->($_, pack('C', $set{$_})) foreach grep { $_ =~ /^80\d$/ } keys %set;
        return $data . "\0" x 100;
    };
    put('DPX_big.dpx', $dpx->('MM', 1724 => 24, 1728 => 180, 1940 => 23.976));
    put('DPX_little.dpx', $dpx->('II', 1724 => 24, 1728 => 172.8, 1940 => 25, 1628 => 1, 1632 => 1));
    my $n = 0;
    foreach ([ 0, 0 ], [ 3, 0 ], [ 0, 4 ], [ 16, 9 ], [ 1000, 1 ], [ 0xffffffff, 2 ], [ 123456, 7891 ]) {
        put('DPX_aspect' . $n . '.dpx', $dpx->($n & 1 ? 'MM' : 'II', 1628 => $$_[0], 1632 => $$_[1], 768 => $n + 1,
            20 => 0, 660 => $n * 0x1234567, 780 => 1, 800 => (0, 1, 5, 100, 156, 157, 255)[$n], 801 => $n, 802 => $n * 3));
        ++$n;
    }
    put('DPX_length.dpx', $dpx->('MM', 24 => 1000, 28 => 0xffffffff));
    put('DPX_cut.dpx', substr($dpx->('MM'), 0, 2079));
}

# ---- MIFF ----------------------------------------------------------------------------------

{
    my $exif = "Exif\0\0" . tiff('II');
    my $app1 = "http://ns.adobe.com/xap/1.0/\0" . xmp();
    my $irb = photoshop(0x404, iptc()) . photoshop(0x40a, "\1");
    # a file with profiles (the length may be given explicitly)
    my $miff = sub {
        my ($text, @profiles) = @_;
        my $data = '';
        while (@profiles) {
            my ($type, $profile) = splice @profiles, 0, 2;
            my $len = length $profile;
            ($profile, $len) = @$profile if ref $profile;
            $text .= "profile-$type=$len\n";
            $data .= $profile;
        }
        return "id=ImageMagick$text\n\f\n:\x1a" . $data . "\0" x 100;
    };
    my $text = "  version=1.0\nclass=DirectClass colors=0  matte=False\ncolumns=100  rows=50  depth=8\n";
    put('MIFF_text.miff', $miff->($text . "{This is a comment}\n{ one }\ncomment={More than\none line}\nLabel={ab}\n" .
        "resolution=72x72 gamma=0.45 created=2020-01-02T03:04:05 date:create=2020 units=PixelsPerInch\n" .
        "a.b-c=x=y {a b} =z}\n"));
    put('MIFF_unknown.miff', $miff->("$text what is this\nrows=70\n"));
    put('MIFF_value_comment.miff', $miff->("$text software={one {two} three} four=4\n"));
    put('MIFF_old.miff', "id=ImageMagick$text:\nbinary=data");
    put('MIFF_no_end.miff', "id=ImageMagick$text");
    put('MIFF_only_id.miff', 'id=ImageMagick');
    put('MIFF_profiles.miff', $miff->($text, icc => $icc, iptc => $irb, exif => $exif, xmp => $app1));
    put('MIFF_app1.miff', $miff->($text, APP1 => $exif, APP1 => $app1, other => 'abc'));
    put('MIFF_bad_profiles.miff', $miff->($text, iptc => iptc(), exif => tiff('MM'), xmp => xmp(), icc => 'no profile'));
    put('MIFF_length.miff', $miff->($text, iptc => [ $irb, 'long' ], exif => $exif));
    put('MIFF_length2.miff', $miff->($text, iptc => [ $irb, 1000000 ], exif => $exif));
    put('MIFF_length3.miff', $miff->($text, iptc => '', exif => [ $exif, length($exif) . '.0' ]));
}

# ---- Paint Shop Pro ------------------------------------------------------------------------

{
    my $block = sub {
        my ($ver, $id, $data, $len) = @_;
        $len = length $data unless defined $len;
        return "~BK\0" . pack('v', $id) . ($ver > 3 ? '' : pack('V', 0)) . pack('V', $len) . $data;
    };
    my $sub = sub {
        my ($id, $data, $len) = @_;
        return "~FL\0" . pack('vV', $id, defined $len ? $len : length $data) . $data;
    };
    my $psp = sub {
        my ($ver, @blocks) = @_;
        return "Paint Shop Pro Image File\x0a\x1a\0\0\0\0\0" . pack('vv', $ver, 0) . join '', map { $block->($ver, @$_) } @blocks;
    };
    # the EXIF block has offsets relative to the start of the first directory
    my $exif = sub {
        my $order = shift;
        my ($s, $l) = $order eq 'II' ? ('v', 'V') : ('n', 'N');
        my $text = "A description\0";
        return "Exif\0\0$order" . pack("$s$l", 42, 8) . pack("$s$s$s$l$l", 2, 0x10e, 2, length $text, 30) .
            pack("$s$s$l$s$s$l", 0x112, 3, 1, 6, 0, 0) . $text;
    };
    my $image = pack('V2d<Cv3V', 100, 50, 72.5, 2, 1, 8, 3, 256) . "\0" x 10;
    my $creator = join '', map { $sub->(@$_) } [ 0, 'Title' ], [ 1, pack 'V', 1577955845 ], [ 2, pack 'V', 0 ], [ 3, "Art\xefst" ],
        [ 4, "\xa9 me" ], [ 5, 'Description' ], [ 6, pack 'V', 1 ], [ 7, pack 'C4', 1, 0, 2, 9 ], [ 9, 'unknown' ], [ 5, '' ],
        [ 6, pack 'V', 2 ];
    put('PSP_3.psp', $psp->(3, [ 0, $image ], [ 1, $creator ], [ 13, 'xyz' ], [ 10, $sub->(3, $exif->('MM')) . 'x' x 11 ]));
    put('PSP_5.pspimage', $psp->(5, [ 0, pack('V', 46) . $image ], [ 1, $creator ], [ 10, $sub->(3, $exif->('II')) ], [ 2, 'xyz' ]));
    put('PSP_exif_bad.psp', $psp->(7, map { [ 10, $sub->(3, $_) ] } 'Exif', "Exif\0\0XX" . 'x' x 20, "Exif\0\0II" . pack('vV', 42, 8)));
    put('PSP_no_sync.psp', $psp->(7, [ 1, 'x' x 20 ]) . 'x' x 20);
    put('PSP_sub_cut.psp', $psp->(7, [ 1, $sub->(0, 'Title') . $sub->(3, 'Artist', 100) ]));
    put('PSP_cut.psp', $psp->(7, [ 1, $creator, 1000 ]));
    put('PSP_cut_unknown.psp', $psp->(7, [ 0, $image ], [ 99, '', 0x7fffffff ]));
    put_cut('PSP_10.psp', $psp->(10, [ 1, $creator ]), 31, 35, 40, 48);
}

# ---- DV ------------------------------------------------------------------------------------

{
    # fields: DSF bit, video type, byte with the APT, packs in the VAUX blocks, audio pack
    my $dv = sub {
        my ($dsf, $stype, $apt, $packs, $audio, $before) = @_;
        my $data = "\x1f\x07\0" . ($dsf ? "\xbf" : "\x3f") . chr($apt);
        $data .= "\xff" x (80 - length $data);
        foreach my $i (1 .. 5) {
            my $block = chr($i < 3 ? 0x3f : 0x50 + $i) . "\x07\0";
            my $packs = $$packs[$i - 3] if $i >= 3;
            $block .= join '', @{$packs || []};
            $block .= "\xff" x (80 - length $block);
            substr($block, 48, 5) = pack('C5', 0x60, 0xff, 0xff, $stype, 0xff) if $i == 5;
            $data .= $block;
        }
        $data .= "\0" x (80 * 16 * 3 + 3) . ($audio || '');
        return ($before || '') . $data . "\0" x 9000;
    };
    my $control = sub { pack('C5', 0x61, 0x33, $_[0], $_[1], 0xff) };
    my $date = pack('C5', 0x62, 0xff, 0xc2, 0xe1, 0x04);
    my $time = pack('C5', 0x63, 0xff, 0x85, 0x84, 0xc3);
    my $n = 0;
    foreach ([ 0, 0 ], [ 1, 0 ], [ 0, 4 ], [ 1, 4 ], [ 0, 0x14 ], [ 1, 0x14 ], [ 0, 0x18 ], [ 1, 0x18 ], [ 1, 1 ], [ 0, 1 ]) {
        put('DV_type' . $n++ . '.dv', $dv->(@$_, 0x78, [ [ $control->(0xc8 | $n % 8, 0xfc), $date, $time ] ],
            pack('C5', 0x50, 0xd0, 0x30, 0xe0 | $n % 4, 0xc0 | $n)));
    }
    put('DV_pal411.dv', $dv->(1, 0, 0x79, [ [ $date, $time ], [ $control->(0xcf, 0) ] ]));
    put('DV_1994.dv', $dv->(0, 0, 0, [ [], [ $date, $time, pack('C5', 0x62, 0xff, 0x31, 0x12, 0x94), $time, $date ],
        [ $control->(0xcf, 0x10) ] ]));
    put('DV_bad_date.dv', $dv->(0, 0, 0, [ [ pack('C5', 0x62, 0xff, 0x3f, 0x1f, 0xff), $time ] ]));
    put('DV_date_only.dv', $dv->(0, 0, 0, [ [ $date, pack('C5', 0x70, 1 .. 4), $time ] ]));
    put('DV_no_time.dv', $dv->(0, 0, 0, [ [ $time, $date ], [ $date, $time, $control->(2, 0) ], [ $control->(1, 0x10) ] ]));
    put('DV_offset.dv', $dv->(0, 0, 0, [ [ $date, $time ] ], undef, 'some other data'));
    # (the second pattern is in the middle of a DIF sequence)
    my $second = "\0" x 80 . "\xff\x3f\x07\0" . "\xff" x 76 . "\xff\x3f\x07\x01" . "\xff" x 76;
    put('DV_second.dv', $second . "\0" x 5000);
    put('DV_second_short.dv', substr($second, 60) . "\0" x 5000);
    put('DV_short.dv', substr($dv->(0, 0, 0, []), 0, 479));
    put('DV_short_audio.dv', substr($dv->(0, 0, 0, [], pack('C5', 0x50, 1 .. 4)), 0, 80 * 6 + 80 * 16 * 3 + 7));
}

# ---- DICOM ---------------------------------------------------------------------------------

{
    my %long = map { $_ => 1 } qw(OB OW OF SQ UT UN);
    # an element: group, element, VR, value, length if it isn't the actual one
    my $element = sub {
        my ($syntax, $group, $id, $vr, $val, $len) = @_;
        my ($s, $l) = $syntax =~ /big/ ? ('n', 'N') : ('v', 'V');
        $len = length $val unless defined $len;
        my $data = pack("$s$s", $group, $id);
        return $data . pack($l, $len) . $val if $syntax =~ /implicit/ or $group == 0xfffe;
        return $data . $vr . ($long{$vr} ? "\0\0" . pack($l, $len) : pack($s, $len)) . $val;
    };
    my $even = sub { length($_[0]) & 1 ? "$_[0] " : $_[0] };
    # elements of all kinds
    my $elements = sub {
        my $syntax = shift;
        my ($s, $l) = $syntax =~ /big/ ? ('n', 'N') : ('v', 'V');
        my $d = $syntax =~ /big/ ? '>' : '<';
        my $undef = 0xffffffff;
        my @list = (
            [ 0x0008, 0x0000, 'UL', pack $l, 100 ],
            [ 0x0008, 0x0005, 'CS', 'ISO_IR 100' ],
            [ 0x0008, 0x0008, 'CS', 'ORIGINAL\\PRIMARY\\AXIAL ' ],
            [ 0x0008, 0x0016, 'UI', "1.2.840.10008.5.1.4.1.1.2\0" ],
            [ 0x0008, 0x0018, 'UI', "1.2.3.4\0junk" ],
            [ 0x0008, 0x0020, 'DA', '20200102' ],
            [ 0x0008, 0x0021, 'DA', '2020.01.02' ],
            [ 0x0008, 0x002a, 'DT', '20200102030405.123456 ' ],
            [ 0x0008, 0x0030, 'TM', '030405.25 ' ],
            [ 0x0008, 0x0031, 'TM', '0304' ],
            [ 0x0008, 0x0050, 'SH', '  ACC 1  ' ],
            [ 0x0008, 0x0060, 'CS', 'CT' ],
            [ 0x0008, 0x0064, 'CS', '' ],
            [ 0x0008, 0x1030, 'LO', $even->("Descripti\xf3n") ],
            [ 0x0008, 0x1140, 'SQ', '', $undef ],
            [ 0xfffe, 0xe000, '', '', $undef ],
            [ 0x0008, 0x1150, 'UI', "1.2.840.10008.3.1.2.3.3\0" ],
            [ 0xfffe, 0xe00d, '', '' ],
            [ 0xfffe, 0xe000, '', 'an item with a length' ],
            [ 0xfffe, 0xe0dd, '', '' ],
            [ 0x0010, 0x0010, 'PN', 'Doe^John^^Dr. ' ],
            [ 0x0010, 0x0030, 'DA', ' 19700102' ],
            [ 0x0010, 0x1010, 'AS', '050Y' ],
            [ 0x0010, 0x1030, 'DS', ' 72.5 ' ],
            [ 0x0010, 0x21b0, 'LT', '  history  ' ],
            [ 0x0010, 0x4000, 'LT', "line 1\r\nline 2 \n" ],
            [ 0x0018, 0x0050, 'DS', '1.25\\2.5' ],
            [ 0x0018, 0x9087, 'FD', pack "d$d", 1000.5 ],
            [ 0x0020, 0x0013, 'IS', '7 ' ],
            [ 0x0020, 0x0032, 'DS', '-1\\2\\-3.5 ' ],
            [ 0x0020, 0x3102, 'CS', 'wildcard' ],
            [ 0x0020, 0x5000, 'AT', pack "$s$s", 0x18, 0x50 ],
            [ 0x0028, 0x0009, 'AT', pack "$s$s", 0x18, 0x1063 ],
            [ 0x0028, 0x0009, 'AT', pack "$s$s$s$s", 0x18, 0x1063, 0x18, 0x1065 ],
            [ 0x0028, 0x0010, 'US', pack $s, 512 ],
            [ 0x0028, 0x0030, 'DS', '0.5\\0.5 ' ],
            [ 0x0028, 0x0106, 'SS', pack $s, 0xff00 ],
            [ 0x0028, 0x0412, 'US', pack $s, 3 ],
            [ 0x0028, 0x0422, 'US', pack "$s$s", 3, 4 ],
            [ 0x0028, 0x1201, 'OW', pack "$s$s$s", 1, 2, 3 ],
            [ 0x0029, 0x0010, 'LO', 'PRIVATE CREATOR ' ],
            [ 0x0029, 0x1001, 'UN', "\1\2\3" ],
            [ 0x0029, 0x1002, 'UT', 'any text   ' ],
            [ 0x0029, 0x0000, 'UL', pack $l, 77 ],
            [ 0x1000, 0x1230, 'US', pack $s, 1 ],
            [ 0x1010, 0x1234, 'US', pack $s, 2 ],
            [ 0x3004, 0x0012, 'ST', ' text  ' ],
            [ 0x3006, 0x0050, 'DS', '1\\2\\3 ' x 200 ],
            [ 0x5400, 0x0110, 'OB', "\0\1\2\3" ],
            [ 0x5600, 0x0020, 'OF', pack "f$d f$d", 1.5, -0.25 ],
            [ 0x6000, 0x0010, 'US', pack $s, 100 ],
            [ 0x6012, 0x1203, 'US', pack $s, 200 ],
            [ 0x60ff, 0x3000, 'OW', "\1\0" x 600 ],
            [ 0x7fe0, 0x0008, 'OF', pack "f$d", 3 ],
            [ 0x7fe0, 0x0009, 'FL', pack "f$d", 0.1 ],
            [ 0x7fe0, 0x0010, 'OW', "\1\0" x 800 ],
        );
        return join '', map { $element->($syntax, @$_) } @list;
    };
    # the file with its header
    my $dicom = sub {
        my ($uid, $body, $length) = @_;
        $uid .= "\0" if length($uid) & 1;
        my $meta = $element->('explicit', 2, 1, 'OB', "\0\1") . $element->('explicit', 2, 2, 'UI', "1.2.840.10008.5.1.4.1.1.2\0") .
            $element->('explicit', 2, 0x10, 'UI', $uid) . $element->('explicit', 2, 0x13, 'SH', 'TEST');
        $length = $element->('explicit', 2, 0, 'UL', pack 'V', length $meta) unless defined $length;
        return "\0" x 128 . 'DICM' . $length . $meta . $body;
    };
    put('DICOM_explicit.dcm', $dicom->('1.2.840.10008.1.2.1', $elements->('explicit')));
    put('DICOM_jpeg.dcm', $dicom->('1.2.840.10008.1.2.4.50', $elements->('explicit')));
    put('DICOM_implicit.dcm', $dicom->('1.2.840.10008.1.2', $elements->('implicit')));
    put('DICOM_big.dcm', $dicom->('1.2.840.10008.1.2.2', $elements->('explicit big')));
    put('DICOM_no_length.dcm', $dicom->('1.2.840.10008.1.2', $elements->('implicit'), ''));
    require Compress::Zlib;
    my $deflate = sub {
        my $d = Compress::Zlib::deflateInit(-WindowBits => -Compress::Zlib::MAX_WBITS());
        return join '', ($d->deflate($_[0]))[0], ($d->flush)[0];
    };
    my $deflated = $deflate->($elements->('explicit'));
    put('DICOM_deflated.dcm', $dicom->('1.2.840.10008.1.2.1.99', $deflated));
    put('DICOM_deflated_cut.dcm', $dicom->('1.2.840.10008.1.2.1.99', substr $deflated, 0, 400));
    put('DICOM_deflated_bad.dcm', $dicom->('1.2.840.10008.1.2.1.99', substr($deflated, 0, 300) . "\xff" x 300));
    put('DICOM_deflated_short.dcm', $dicom->('1.2.840.10008.1.2.1.99', $deflate->('short')));
    put('DICOM_other_syntax.dcm', $dicom->('1.2.3', $elements->('explicit')));
    put('DICOM_bad_vr.dcm', $dicom->('1.2.840.10008.1.2.1', "\x08\0\x05\0c1\2\0ab"));
    put_cut('DICOM_cut.dcm', $dicom->('1.2.840.10008.1.2.1', $elements->('explicit')), 120, 130, 132, 137, 142, 154, 600);
    # files without a header
    put('ACR_implicit.acr', $element->('implicit', 8, 0, '', pack 'V', 4) . $elements->('implicit'));
    put('ACR_implicit_big.acr', $element->('implicit big', 8, 0, '', pack 'N', 4) . $elements->('implicit big'));
    put('ACR_explicit.dcm', $elements->('explicit'));
    put('ACR_explicit_big.acr', $elements->('explicit big'));
    put('ACR_text.acr', $element->('explicit', 8, 5, 'CS', 'ISO_IR 100') . $elements->('explicit'));
    put('ACR_bytes.acr', $element->('explicit', 4, 0x20, 'OB', 'some data ') . $elements->('explicit'));
    put('ACR_long.acr', $element->('explicit', 4, 0x20, 'LT', 'x' x 66) . $elements->('explicit'));
    put('ACR_not_ul.acr', $element->('explicit', 8, 0, 'US', "\1\0\0\0") . $elements->('explicit'));
    put('ACR_group.acr', $element->('explicit', 7, 0, 'UL', "\1\0\0\0") . $elements->('explicit'));
}

# ---- Lytro ---------------------------------------------------------------------------------

{
    my $segment = sub {
        my ($type, $data, $len) = @_;
        $len = length $data unless defined $len;
        return "\x89LF$type\x0d\x0a\x1a\x0a" . pack('NN', 0, $len) . pack('a80', 'sha1-' . '0123456789abcdef' x 2) . $data .
            "\0" x (-length($data) % 16);
    };
    my $lfp = sub { "\x89LFP\x0d\x0a\x1a\x0a" . pack('NN', 1, 0) . join '', @_ };
    # (without lists in lists and \u, for which ExifTool prints addresses and warnings of Perl)
    my $json = <<'END';
{
  "type" : "lightField", "camera" : { "make" : "Lytro, Inc.", "model":"F01", "firmware": "v1.0",
    "serialNumber": "sha1-abc" },
  "devices" : {
    "clock" : { "zuluTime" : "2020-01-02T03:04:05.678Z" },
    "lens" : { "fNumber": 1.9, "focalLength" : 0.0081, "temperature": 22.5, "new.item" : -5 },
    "sensor" : { "pixelPitch": 1.4e-006, "iso": 80, "sensorSerial": "0x123", "bits per pixel": [ 12, 13 ] },
    "accelerometer" : { "sampleArray" : [ { "x" : 0.1, "y": 1, "z" : -2, "time" : 0 }, { "x": 0.2, "y": 3, "z": 4, "time": 1 } ] },
    "shutter": { "pixelExposureDuration" : 0.004, "frameExposureDuration" : 0.5, "mechanism" : "sensorOpenApertureClose" },
    "soc" : { "temperature" : 30.25 }
  },
  "parameters" : { "vendorContent": { "com.lytro.tags": { "darkFrame" : false, "modulationFrame" : true } } },
  "image" : { "orientation" : 1, "limitExposureBias": 0, "modulationExposureBias" : -0.5, "a_b": null, "empty": [ ],
    "mixed": [ 1, "two", { "b" : [ "x", "y" ] } ], "text": "\"quoted\" \\ \/ \t \n" }
}
END
    put('LFP_all.lfp', $lfp->($segment->('M', $json), $segment->('C', 'raw data'), $segment->('C', $jpeg), $segment->('C', ''),
        $segment->('M', qq({\n"one" : { "two": 2 }}))));
    put('LFP_json_bad.lfp', $lfp->($segment->('M', qq({ "a": [ 1, 2, "b":3)), $segment->('M', qq({ "a" "b"))));
    put('LFP_bad_segment.lfp', $lfp->($segment->('M', $json), 'x' x 100));
    put('LFP_bad_size.lfp', $lfp->($segment->('M', $json, 0x80000000)));
    put('LFP_large.lfp', $lfp->($segment->('C', $json, 20000001)));
    put('LFP_cut.lfp', $lfp->($segment->('M', $json, 5000)));
    put('LFP_cut_id.lfp', $lfp->(substr $segment->('M', $json), 0, 50));
}

# ---- FITS ----------------------------------------------------------------------------------

{
    my $fits = sub { join '', map { pack 'A80', $_ } 'SIMPLE  =                    T', @_ };
    put('FITS.fits', $fits->(
        "BITPIX  =                   16 / bits", "NAXIS   =                    2", "NAXIS1  = 100/no spaces",
        "EXPTIME = 1.5D+02 / exponent", "SCALE   = -2.5E-3", "NUMBER  = +12", "HALF    = .5E2", "POINT   = 5.",
        "NOTNUM  = 1.5D+02X", "WORD    = ABCDE", "BOOL    =                    F",
        "OBJECT  = 'NGC 1234  '         / name", "OBSERVER= 'O''Neill  '' x'  / quotes", "EMPTY   = ''", "UNDEF   =",
        "UNDEF2  =    / only a comment", "TELESCOP= 'no end quote", "DATE    = '2020-01-02T03:04:05'",
        "COMMENT   leading spaces", "COMMENT", "HISTORY one", "HISTORY   two  ", "NOVALUE   anything", "        another",
        "MY_KEY_1= 1", "A-B_C   = 2", "FORMAT  = 'special'", "GROUPS  = 5", "NOTES   = 'n'", "VARS    = 3", "PRIORITY= 1",
        "=       = 3", "        = 4",
        "LONG    = 'first part &'", "CONTINUE  'second part &' / comment", "CONTINUE  'third'",
        "LONG2   = 'not continued&'", "LONG3   = 'x&'", "CONTINUE  5", "CONTINUE  'end&'", "END", "AFTER   = 1"));
    put('FITS_continue.fits', $fits->("CONTINUE  'x'", "A       = 'b&'", "COMMENT c", "B       = 'x&'"));
    put('FITS_continue2.fits', $fits->("LONG    = 'first &' / comment", "CONTINUE  'second ''quoted'' &' / comment", "CONTINUE  'end  ' / comment", "A       = 'a&'",
        "CONTINUE  no quote", "CONTINUE  'b'", "C       = 'c&'", "CONTINUE", "D       = 'd&'", "CONTINUE  ''", "E       = '&'", "CONTINUE  '&'",
        "CONTINUE  'e&f'", "CONTINUE  'g'", "F       = 'f&'", "CONTINUE  no quote", "END"));
    put('FITS_format.fits', $fits->("lower   = 1", "B       = 2"));
    put('FITS_cut.fits', substr $fits->("NAXIS   = 1", "B       = 2"), 0, 200);
    put('FITS_false.fits', pack 'A80', 'SIMPLE  =                    F');
}

# ---- GIMP ----------------------------------------------------------------------------------

{
    my $prop = sub { pack('NN', $_[0], defined $_[2] ? $_[2] : length $_[1]) . $_[1] };
    my $parasite = sub { pack('N/a*NN', "$_[0]\0", 1, defined $_[2] ? $_[2] : length $_[1]) . $_[1] };
    my $xcf = sub {
        my ($ver, @props) = @_;
        return "gimp xcf $ver\0" . pack('N3', 100, 50, 1) . ($ver =~ /[4-9]|1\d/ ? pack('N', 150) : '') . join('', @props);
    };
    my $end = pack('NN', 0, 0);
    my $exif = "Exif\0\0" . tiff('MM');
    my $all = $parasite->('gimp-comment', "Any comment\0") . $parasite->('exif-data', $exif) . $parasite->('iptc-data', iptc()) .
        $parasite->('icc-profile', $icc) . $parasite->('icc-profile-name', "sRGB\0") .
        $parasite->('gimp-metadata', 'GIMP_XMP_1' . xmp()) .
        $parasite->('gimp-image-metadata', "<?xml version='1.0' encoding='UTF-8'?>\n<metadata>\n" .
            "  <tag name=\"Exif.Image.Artist\">Somebody</tag>\n  <tag name=\"b\">2</tag>\n</metadata>\n") .
        $parasite->('gimp-image-grid', "(style solid)\n\0") . $parasite->('jpeg-settings', "\1\2\3") . $parasite->('a', '1') .
        $parasite->('gimp-', '2') . $parasite->('-', '3') . $parasite->("\xff\xfe", '4') . $parasite->('some-other-1a-b', '5');
    put('GIMP_v11.xcf', $xcf->('v011', $prop->(17, "\2"), $prop->(1, pack 'N', 0), $prop->(19, "\x42\x90\0\0\x42\xc0\0\0"),
        $prop->(20, pack 'N', 5), $prop->(22, pack 'N', 1), $prop->(21, $all), $end));
    put('GIMP_file.xcf', $xcf->('file', $prop->(17, "\1"), $prop->(22, pack 'N', 9), $end));
    put('GIMP_v3.xcf', $xcf->('v003', $prop->(17, "\7"), $prop->(21, $parasite->('jpeg-exif-data', $exif)), $end));
    put('GIMP_parasite_cut.xcf', $xcf->('v001', $prop->(21, $parasite->('gimp-comment', 'x', 100)), $prop->(21, pack 'N', 50), $end));
    put('GIMP_cut.xcf', $xcf->('v004', $prop->(23, 'path'), $prop->(17, "\3", 100)));
    put('GIMP_version.xcf', $xcf->('abcd', $end));
}

# ---- OpenEXR -------------------------------------------------------------------------------

{
    my $attr = sub { "$_[0]\0$_[1]\0" . pack('V', defined $_[3] ? $_[3] : length $_[2]) . $_[2] };
    my $exr = sub { "\x76\x2f\x31\x01" . pack('V', $_[0]) . join '', @_[1 .. $#_] };
    my $channel = sub { "$_[0]\0" . pack('VCx3VV', @_[1 .. 4]) };
    my @window = ($attr->('displayWindow', 'box2i', pack('V4', 0, 0, 1919, 1079)),
        $attr->('dataWindow', 'box2i', pack('l<4', -10, -20, 99, 49)));
    my @all = (
        $attr->('channels', 'chlist', $channel->('B', 1, 0, 1, 1) . $channel->('G', 2, 1, 2, 2) . $channel->('R', 0, 0, 1, 1) .
            $channel->('Z', 9, 2, 1, 1) . "\0"),
        $attr->('chromaticities', 'chromaticities', pack 'f<8', 0.64, 0.33, 0.3, 0.6, 0.15, 0.06, 0.3127, 0.329),
        $attr->('compression', 'compression', "\3"), @window, $attr->('envmap', 'envmap', "\1"),
        $attr->('lineOrder', 'lineOrder', "\2"), $attr->('pixelAspectRatio', 'float', pack 'f<', 1),
        $attr->('altitude', 'float', pack 'f<', -12.34), $attr->('latitude', 'float', pack 'f<', 43.5),
        $attr->('longitude', 'float', pack 'f<', -79.25), $attr->('aperture', 'float', pack 'f<', 2.8),
        $attr->('expTime', 'float', pack 'f<', 0.004), $attr->('focus', 'float', pack 'f<', 1.5),
        $attr->('utcOffset', 'float', pack 'f<', 18000), $attr->('capDate', 'string', '2020:01:02 03:04:05'),
        $attr->('framesPerSecond', 'rational', pack 'VV', 24000, 1001), $attr->('keyCode', 'keycode', pack 'V7', 1 .. 7),
        $attr->('timeCode', 'timecode', pack 'VV', 0x01020304, 0), $attr->('worldToCamera', 'm44f', pack 'f<16', 1 .. 16),
        $attr->('matrix3', 'm33f', pack 'f<9', 1 .. 9), $attr->('v2', 'v2f', pack 'f<2', 1.5, 2), $attr->('v2 int', 'v2i', pack 'V2', 1, 2),
        $attr->('v3', 'v3f', pack 'f<3', 1.5, 2, 3), $attr->('v3-int', 'v3i', pack 'V3', 1, 2, 3), $attr->('a double', 'double', pack 'd<', 1.25),
        $attr->('tiles', 'tiledesc', pack 'VVC', 64, 32, 0x11), $attr->('multiView', 'stringvector', pack '(V/a*)*', 'left', 'right', ''),
        $attr->('comments', 'string', "caf\xc3\xa9"), $attr->('empty', 'string', ''), $attr->('preview', 'preview', pack 'VVV', 1, 1, 0x01020304),
        $attr->('some_thing new', 'unknown', 'abc'), $attr->('x', 'int', pack 'l<', -5), $attr->('...', 'int', pack 'V', 6),
        $attr->('box', 'box2f', pack 'f<4', 1 .. 4),
        $attr->('exif', 'blob', pack('V', length tiff('II')) . tiff('II')), $attr->('xmp', 'string', xmp()),
    );
    put('EXR_all.exr', $exr->(2, @all, "\0"));
    put('EXR_values.exr', $exr->(0x0a02, $window[0], $attr->('tiles', 'tiledesc', pack 'VVC', 64, 32, 0x23),
        $attr->('t2', 'tiledesc', 'short'), $attr->('t3', 'tiledesc', pack 'VVC', 1, 1, 0), $attr->('owner', 'stringvector', pack 'V', 50),
        $attr->('dataWindow', 'box2i', ''), $attr->('compression', 'compression', "\x63"), $attr->('y', 'float', 'ab'), "\0"));
    my $long = 'long_name' x 10;
    put('EXR_long.exr', $exr->(0x0402, @window, $attr->($long, 'int', pack 'V', 5), "\0"));
    put('EXR_long_bad.exr', $exr->(2, @window, $attr->($long, 'int', pack 'V', 5), "\0"));
    my @part = map { $attr->('name', 'string', "part $_") . $attr->('dataWindow', 'box2i', pack 'V4', 0, 0, $_ * 10, $_ * 10) } 1 .. 3;
    put('EXR_multi.exr', $exr->(0x1002, map({ "$_\0" } @part), "\0", 'x' x 600));
    put('EXR_cut.exr', $exr->(2, $window[1], $attr->('comments', 'string', 'text', 100)));
    put('EXR_cut_unknown.exr', $exr->(2, $window[1], $attr->('comments', 'thing', 'text', 100)));
    put('EXR_cut_exif.exr', $exr->(2, $window[1], $attr->('exif', 'thing', pack('V', 100) . tiff('II'), 1000)));
    put('EXR_empty.exr', $exr->(2));
}

# ---- Radiance ------------------------------------------------------------------------------

{
    my $hdr = sub { join "\n", @_ };
    put('HDR.hdr', $hdr->('#?RADIANCE', '# a comment', '#', '#another', 'pfilt -1 -e 2 a.hdr', 'EXPOSURE=2.5', 'GAMMA= 1.0', 'SOFTWARE = x y ',
        'FORMAT=32-bit_rle_rgbe', 'VIEW= -vtv -vp 1 2 3', 'PRIMARIES=0.64 0.33', 'My Tag 1=a=b', '$=5', 'a=6', 'GROUPS=7', 'x y z', '',
        '-Y 50 +X 100', 'data'));
    my $n = 0;
    put('HDR_orient' . $n++ . '.hdr', $hdr->('#?RGBE', '', $_, '')) foreach '+Y 5 -X 6', '-X 5 -Y 6', '+X10+Y20', '-Y 5', '+Y 5 +Y 6';
    put('HDR_long.hdr', $hdr->('#?RADIANCE', 'A1=5', 'x' x 4096, '-Y 50 +X 100', ''));
    put('HDR_end.hdr', $hdr->('#?RADIANCE', 'A1=5'));
    put('HDR_other.hdr', $hdr->('#?OTHER', 'A1=5'));
}

# ---- MRC -----------------------------------------------------------------------------------

{
    my $mrc = sub {
        my ($stamp, $depth, $type, $size, $labels, $rest) = @_;
        my $data = pack('V10', 100, 50, $depth, 1, 1, 2, 3, 100, 50, $depth) . pack('f<6', 10.5, 20.5, 30.5, 90, 90, 120) . pack('V3', 1, 2, 3) .
            pack('f<3', -1.5, 2.5, 0.125) . pack('V2', 1, $size) . "\0" x 8 . pack('a4', $type) . pack('V', 20140) . "\0" x 84 .
            pack('f<3', 1, 2, 3) . "MAP $stamp\0\0" . pack('f<', 0.5) . pack('V', $labels);
        $data .= pack('a80', $_ % 3 ? "Label number $_" : ' ') foreach 0 .. 9;
        return $data . ($rest || '');
    };
    put('MRC.mrc', $mrc->("\x44\x44", 1, '', 0, 10));
    put('MRC_big.mrc', $mrc->("\x11\x11", 1, 'CCP4', 100, 3, 'x' x 100));
    # extended headers with all fields, or some of them
    my $frame = sub {
        my ($size, @mask) = @_;
        my $data = pack('V3d<', $size, 0, $mask[0], 43831.5) . join('', map { pack 'a16', $_ } 'Microscope', 'ID 1', 'Application', '1.0') .
            pack('d<11', map { $_ + 0.5 } 1 .. 11);
        $data .= "\0" x (220 - length $data) . pack('d<3V2', 1.5, 2.5, 3.5, 1, 2) . pack('a16a16VCd<V', 'lens', 'mag', 3, 1, 5000, $mask[1]);
        $data .= pack('d<Vd<3a16CCd<7V2a16V4CVCC', 1, 2, 3, 4, 5, 'mode', 1, 0, 1 .. 7, 8, 9, 'camera', 1 .. 4, 1, 77, 0, 1);
        $data .= "\0" x (490 - length $data) . pack('V', $mask[2]) . "\0" x 24 . pack('Ca16d<2', 1, 'detector', 1, 2);
        $data .= "\0" x (571 - length $data) . pack('d<2V4d<2a16d<2VCV3a80', 1, 2, 3 .. 6, 7, 8, 'Fe', 9, 10, 11, 1, 12, 13, 14, 'input.mrc');
        $data .= pack('V', $mask[3] || 0) if @mask > 3;
        return pack "a$size", $data;
    };
    my $all = 0xffffffff;
    my @frames = ($frame->(1000, $all, $all, $all, $all), $frame->(1000, 0x55555555, 0xaaaaaaaa, 0x55555555, 1), $frame->(1000, 0, 0, 0));
    put('MRC_fei1.mrc', $mrc->("\x44\x44", 3, 'FEI1', 3000, 0, join '', @frames));
    put('MRC_fei2.mrc', $mrc->("\x44\x41", 1, 'FEI2', 1000, 1, $frames[1]));
    put('MRC_fei_short.mrc', $mrc->("\x44\x41", 1, 'FEI2', 300, 1, $frame->(300, $all, $all, $all)));
    put('MRC_fei_cut.mrc', $mrc->("\x44\x44", 3, 'FEI1', 3000, 0, $frames[0] . 'abcd'));
    put('MRC_fei_cut2.mrc', $mrc->("\x44\x44", 3, 'FEI1', 3000, 0, 'ab'));
    put('MRC_fei_size.mrc', $mrc->("\x44\x44", 3, 'FEI1', 2999, 0, join '', @frames));
    put('MRC_fei_zero.mrc', $mrc->("\x44\x44", 0, 'FEI1', 2999, 0, pack('V', 0) . 'x' x 50));
    put('MRC_bad_axis.mrc', do { my $d = $mrc->("\x44\x44", 1, '', 0, 0); substr($d, 64, 1) = "\4"; $d });
}

# ---- PGF -----------------------------------------------------------------------------------

{
    my $pgf = sub {
        my ($ver, $mode, $rest, $len) = @_;
        $len = 16 + length $rest unless defined $len;
        return "PGF$ver" . pack('V3C8', $len, 640, 480, 5, 3, 24, 3, $mode, 1, 2, 3) . $rest;
    };
    put('PGF.pgf', $pgf->('6', 3, $png));
    put('PGF_indexed.pgf', $pgf->('6', 2, "\x80" x 1024 . $png));
    put('PGF_indexed_short.pgf', $pgf->('6', 2, 'x' x 100));
    put('PGF_mode.pgf', $pgf->('6', 5, ''));
    put('PGF_version.pgf', $pgf->('5', 3, $png));
    put('PGF_length.pgf', $pgf->('6', 3, $png, 5000));
    put('PGF_huge.pgf', $pgf->('6', 3, $png, 0xfffffff0));
    put('PGF_jpg.pgf', $pgf->('6', 3, $jpeg));
    my $nested = $png;
    $nested = $pgf->('6', 3, $nested) foreach 1 .. 14;
    put('PGF_nested.pgf', $nested);
}

# ---- Photo CD ------------------------------------------------------------------------------

{
    my $pcd = sub {
        my ($n, $sba) = @_;
        my $data = 'PCD_IPI' . ($n ? "\xff\xff\xff\xff" : pack 'C4', 1, 0, 0, 6) . pack('CCNN', 1, 5, $n ? (0xffffffff) x 2 : (700000000, 800000000)) .
            pack('CA20A20A16A4A8', $n % 10, 'Product', "Vendor\0", 'Scanner', '1.0', '01/02/93') . pack('A20', "Serial \0") . "\x11\x38" .
            pack('A20Ca32A60', 'Workstation', $n % 7, "\x1b(B", 'Finisher') . $sba . pack('C3', 2, $n + 1, $n % 5);
        $data .= "\0" x (325 - length $data) . pack('n', $n * 9 + 1);
        $data .= pack 'C*', map { $n * 7 + $_ } 0 .. 20;
        $data .= "\0" x (1538 - length $data) . chr(0xfc | $n % 4) . pack 'C*', 1 .. 30;
        return "\xff" x 2048 . pack('a2048', $data) . "\0" x 100;
    };
    put('PCD.pcd', $pcd->(0, 'SBA'));
    put("PCD_$_.pcd", $pcd->($_, $_ == 3 ? 'ABC' : 'SBA')) foreach 1 .. 9;
    put('PCD_cut.pcd', substr $pcd->(0, 'SBA'), 0, 4000);
}

# ---- Rawzor --------------------------------------------------------------------------------

{
    require IO::Compress::Bzip2;
    my $rwz = sub {
        my ($orig, %set) = @_;
        my $size = length $orig;
        # leave out two parts of the original file
        my ($end0, $pos1, $end1, $pos2) = @{$set{parts} || [ 600, 700, 1000, 1200 ]};
        my $meta = substr($orig, 0, $end0) . substr($orig, $pos1, $end1 - $pos1) . substr($orig, $pos2);
        my $packed;
        IO::Compress::Bzip2::bzip2(\$meta, \$packed, BlockSize100K => $set{block} || 1) or die;
        $packed = $set{packed} if defined $set{packed};
        $packed = $meta if $set{plain};
        # (old versions of bzip2 set this bit in the first block, and changed the byte at 617)
        substr($packed, 14, 1) |= "\x80" if $set{random};
        my $header = pack('Q<4x4VV', $end0, $pos1, $end1, $pos2, defined $set{size} ? $set{size} : length $meta, length $packed);
        my $data = 'rawzor' . pack('vvQ<Q<x12Q<', $set{version} || 199, 201, defined $set{total} ? $set{total} : 1000,
            $set{original} || $size, defined $set{offset} ? $set{offset} : 50) . 'skip';
        return $data . $header . $packed;
    };
    my $tif = tiff('II') . 'x' x 3000;
    put('RWZ.rwz', $rwz->($tif));
    my $len = length $jpeg;
    put('RWZ_jpg.rwz', $rwz->($jpeg, parts => [ $len - 60, $len - 50, $len - 40, $len - 30 ]));
    put('RWZ_random.rwz', $rwz->($jpeg, parts => [ $len - 60, $len - 50, $len - 40, $len - 30 ], random => 1));
    put('RWZ_blocks.rwz', $rwz->($tif . join('', map { chr($_ * $_ % 251) . chr($_ % 7) } 1 .. 80000)));
    put('RWZ_unknown.rwz', $rwz->('no known file ' x 200));
    put('RWZ_version.rwz', $rwz->($tif, version => 200));
    put('RWZ_offset.rwz', $rwz->($tif, offset => 0x80000000));
    put('RWZ_offset2.rwz', $rwz->($tif, offset => 100000));
    put('RWZ_no_size.rwz', $rwz->($tif, total => 0, size => 0));
    put('RWZ_sizes.rwz', $rwz->($tif, size => 77));
    put('RWZ_bad.rwz', $rwz->($tif, packed => 'BZh91AY&SY' . 'x' x 100));
    put('RWZ_not_bzip2.rwz', $rwz->($tif, packed => 'x' x 100));
    # (data that isn't compressed is used as it is)
    put('RWZ_plain.rwz', $rwz->($tif, plain => 1));
    put('RWZ_cut.rwz', substr $rwz->($tif), 0, 150);
}

# ---- TIFF files with any tags --------------------------------------------------------------

# A TIFF file: byte order, data that comes first (at offset 8), and the directories.  A directory is a list
# of [ tag, format, value... ].  Values of format 'ifd' are a sub-directory, and a string for the formats 1, 2, 7
# and 129.  The count of values can be changed with a reference to a hash as the last value: { count => 1 }.
sub any_tiff {
    my ($order, $first, @dirs) = @_;
    my ($s, $l) = $order eq 'II' ? ('v', 'V') : ('n', 'N');
    my $end = $order eq 'II' ? '<' : '>';
    my %pack = (3 => $s, 4 => $l, 5 => $l, 6 => 'c', 8 => "s$end", 9 => "l$end", 10 => "l$end", 11 => "f$end", 12 => "d$end", 13 => $l);
    my %size = (1 => 1, 2 => 1, 3 => 2, 4 => 4, 5 => 8, 6 => 1, 7 => 1, 8 => 2, 9 => 4, 10 => 8, 11 => 4, 12 => 8, 13 => 4, 129 => 1);
    my $write;
    $write = sub {
        my ($pos, $more, @tags) = @_;
        my $dir = pack($s, scalar @tags);
        my $rest = '';
        my $start = $pos + 2 + 12 * @tags + 4;
        foreach (@tags) {
            my ($id, $format, @val) = @$_;
            my $set = ref $val[-1] eq 'HASH' ? pop @val : {};
            my ($val, $count);
            if ($format eq 'ifd') {
                my @subs = map { my $at = $start + length $rest; $rest .= $write->($at, 0, @$_); $at } @val;
                ($format, $count, $val) = (4, scalar @subs, pack "$l*", @subs);
            } elsif ($pack{$format}) {
                $val = pack("$pack{$format}*", @val);
                $count = length($val) / $size{$format};
            } else {
                ($val, $count) = ($val[0], length $val[0]);
            }
            $count = $$set{count} if defined $$set{count};
            $dir .= pack("$s$s$l", $id, $format, $count);
            if (defined $$set{offset}) {
                $dir .= pack($l, $$set{offset});
            } elsif (length $val > 4) {
                $dir .= pack($l, $start + length $rest);
                $rest .= $val . (length($val) & 1 ? "\0" : '');
            } else {
                $dir .= pack 'a4', $val;
            }
        }
        return $dir . pack($l, $more ? $start + length $rest : 0) . $rest;
    };
    $first .= "\0" if length($first) & 1;
    my $data = $order . pack("$s$l", 42, 8 + length $first) . $first;
    while (@dirs) {
        my $dir = shift @dirs;
        $data .= $write->(length $data, scalar @dirs, @$dir);
    }
    return $data;
}

# Tags of an image in a TIFF file with its data at offset 8
sub image_tags {
    my %set = @_;
    my %tag = (0x100 => [ 3, 10 ], 0x101 => [ 3, 10 ], 0x102 => [ 3, 8 ], 0x103 => [ 3, 1 ], 0x106 => [ 3, 1 ], 0x111 => [ 4, 8 ],
        0x115 => [ 3, 1 ], 0x116 => [ 3, 10 ], 0x117 => [ 4, 100 ], 0x11a => [ 5, 72, 1 ], 0x11b => [ 5, 72, 1 ], 0x128 => [ 3, 2 ], %set);
    return map { [ $_, @{$tag{$_}} ] } sort { $a <=> $b } grep { $tag{$_} } keys %tag;
}

# Data that is compressed without a header
sub raw_deflate {
    my ($data) = @_;
    my $d = Compress::Zlib::deflateInit(-WindowBits => -Compress::Zlib::MAX_WBITS());
    my ($out) = $d->deflate($data);
    my ($end) = $d->flush();
    return $out . $end;
}

# A JPEG file with the given APP segments: [ number, data ]
sub any_jpeg {
    my $data = "\xff\xd8" . join '', map { pack('CCn', 0xff, 0xe0 + $$_[0], length($$_[1]) + 2) . $$_[1] } @_;
    return $data . "\xff\xc0" . pack('nCnnC', 17, 8, 16, 16, 3) . "\1\x22\0\2\x11\1\3\x11\1" . "\xff\xda" . pack('nC', 12, 3) . "\1\0\2\x11\3\x11\0\x3f\0" .
        'image data' . "\xff\xd9";
}

# ---- GeoTiff -------------------------------------------------------------------------------

{
    my $geo = sub {
        my ($order, $dir, $doubles, $ascii) = @_;
        return any_tiff($order, 'x' x 100, [ image_tags($dir ? (0x87af => [ 3, @$dir ]) : (), $doubles ? (0x87b0 => [ 12, @$doubles ]) : (),
            $ascii ? (0x87b1 => [ 2, $ascii ]) : (), 0x830e => [ 12, 1.5, 1.5, 0 ], 0x8482 => [ 12, 0, 0, 0, 100, 200, 0 ]) ]);
    };
    my @keys = (1024, 0, 1, 1, 1025, 0, 1, 2, 1026, 0x87b1, 9, 0, 2048, 0, 1, 4326, 2049, 0x87b1, 4, 9, 2057, 0x87b0, 1, 0, 2059, 0x87b0, 3, 1,
        2062, 0x87af, 3, 60, 3072, 0, 1, 32767, 3076, 0, 1, 9001, 4096, 5, 1, 1, 9999, 0, 1, 1, 60000, 0x87b1, 2, 0, 3073, 0x87b1, 100, 0);
    my $n = @keys / 4;
    put("GeoTiff_$_.tif", $geo->($_, [ 1, 1, 0, $n, @keys, 11, 12, 13 ], [ 6378137, 298.25, 0, -1.5 ], "Citation|Geo|more\0")) foreach 'II', 'MM';
    put('GeoTiff_no_data.tif', $geo->('II', [ 1, 1, 2, $n, @keys ]));
    put('GeoTiff_bad.tif', $geo->('II', [ 1, 1, 0, $n + 1, @keys ], [ 1 ], 'a|'));
    put('GeoTiff_short.tif', $geo->('II', [ 1, 1 ]));
    put('GeoTiff_only_data.tif', $geo->('MM', undef, [ 1, 2 ], "text\0"));
    my @tags = (0x87af => [ 3, 1, 1, 0, 1, 1024, 0, 1, 1 ]);
    put('GeoTiff_twice.tif', any_tiff('II', 'x' x 100, [ image_tags(@tags) ], [ image_tags(@tags) ], [ image_tags(0x87af => [ 3, 1, 2, 3, 0 ]) ]));
}

# ---- Scalado -------------------------------------------------------------------------------

{
    my $entry = sub { $_[0] . pack('NN', $_[1], $_[2]) };
    my $segment = sub { [ 4, "SCALADO\0" . pack('nnN', $_[0], $_[1], $_[2]) . $_[3] ] };
    my $new = join '', map { $entry->(@$_) } [ 'SPMO', 5, 96 ], [ 'VERS', 0, 0xfffdff00 ], [ 'WDTH', 1, 640 ], [ 'HGHT', 1, 0xfffffe20 ], [ 'QUAL', 2, 0 ],
        [ 'CSPC', 0, 0 ], [ "A-1\0", 7, 5 ], [ 'MAIN', 0, 60 ], [ 'DATA', 0, 99 ], [ 'LAST', 0, 1 ];
    my $old = join '', map { $entry->(@$_) } [ 'SPMO', 2, 24 ], [ 'WDTH', 1, 0 ], [ "\1\2\3\4", 1, 640 ], [ 'HGHT', 0, 7 ];
    put('Scalado.jpg', any_jpeg($segment->(2, 0, length $new, substr $new, 0, 50), $segment->(2, 1, length $new, substr $new, 50)));
    put('Scalado_old.jpg', any_jpeg($segment->(1, 0, length($old) + 24, $old . 'x' x 24)));
    put('Scalado_length.jpg', any_jpeg($segment->(1, 0, 5, $old . 'x' x 24)));
    put('Scalado_end.jpg', any_jpeg($segment->(1, 0, 24, $entry->('SPMO', 9, 0) . $entry->('WDTH', 1, 0x80000000))));
}

# ---- DjVu ----------------------------------------------------------------------------------

{
    my $chunk = sub { $_[0] . pack('N/a*', $_[1]) . (length($_[1]) & 1 ? "\0" : '') };
    my $djvu = sub { 'AT&T' . $chunk->('FORM', join '', @_) };
    my $info = sub { $chunk->('INFO', pack('n2CCvCC', @_)) };
    my $ant = '(background #ffffff) (zoom d300 ) (metadata (author "Some \"one\"") (Title "A\ttitle \\\\") (year 1999) (my:key* "v") ("$" "x")' .
        ' (CreationDate "2020-01-02T03:04:05+01:00") (Trapped "/True") (note (a b)) single (pages "\q\x")) (maparea "" "" (rect 1 2 3 4))' .
        ' (xmp "' . (xmp() =~ s/"/\\"/gr) . '") (xmp (a)) (metadata) (metadata (month "May")) ((x) y)';
    put('DjVu_page.djvu', $djvu->('DJVU', $info->(100, 200, 24, 0, 300, 22, 1), $chunk->('INCL', 'shared.iff'), $chunk->('ANTa', $ant), $chunk->('BG44', 'x' x 5)));
    put('DjVu_doc.djvu', $djvu->('DJVM', $chunk->('DIRM', 'x'), $chunk->('FORM', 'DJVI' . $chunk->('ANTa', $ant)),
        $chunk->('FORM', 'DJVU' . $info->(10, 20, 16, 0, 0x2c01, 0, 6)), $chunk->('FORM', 'DJVU' . $info->(11, 21, 25, 1, 600, 15, 0xfd)),
        $chunk->('FORM', 'THUM' . $chunk->('TH44', 'x'))));
    put('DjVu_info_short.djvu', $djvu->('DJVU', $chunk->('INFO', pack 'n2C', 100, 200, 16)));
    put('DjVu_other.djvu', $djvu->('ABCD', $info->(100, 200, 24, 0, 300, 22, 3)));
    my $n = 0;
    foreach ('(metadata (a "unterminated', '(metadata (a "b")', '(metadata (a "b") c (d e f))', '(metadata "x"', '(metadata)', 'metadata', '(xmp )',
        ") ) (metadata (a b))", "( metadata\n( a \"\\\\\\\\\" ) (b \"\\\\\\\"\"))", '(metadata () (()) (a) (b ()) (é "x"))')
    {
        put('DjVu_ant' . $n++ . '.djvu', $djvu->('DJVU', $info->(100, 200, 24, 0, 300, 22, 2), $chunk->('ANTa', $_)));
    }
    # compressed annotations: a real one, damaged versions of it, and random data with a small size of the block
    my $real = image('DjVu.djvu');
    my $pos = index $real, 'ANTz';
    my $data = substr $real, $pos + 8, unpack 'N', substr $real, $pos + 4, 4;
    put('DjVu_bzz.djvu', $djvu->('DJVU', $chunk->('ANTz', $data)));
    put("DjVu_bzz_cut$_.djvu", $djvu->('DJVU', $chunk->('ANTz', substr $data, 0, $_))) foreach 0, 1, 2, 3, 10, 50, length($data) - 4, length($data) - 1;
    my $random = 12345;
    my $next = sub { $random = ($random * 1103515245 + 12345) & 0x7fffffff; return $random >> 16 & 0xff };
    foreach my $i (0 .. 29) {
        my $changed = $data;
        substr($changed, ($next->() * 256 + $next->()) % length $data, 1) = chr $next->() foreach 0 .. $i % 3;
        put("DjVu_bzz_changed$i.djvu", $djvu->('DJVU', $chunk->('ANTz', $changed)));
        put("DjVu_bzz_random$i.djvu", $djvu->('DJVU', $chunk->('ANTz', "\xff\xff" . join '', map { chr $next->() } 1 .. 40 * ($i + 1))));
    }
}

# ---- Palm ----------------------------------------------------------------------------------

{
    my $palm = sub {
        my ($type, $records, $dates, $rest) = @_;
        my $head = pack('a32nnN4NNa8NNn', "A database\0with more", 8, 1, @$dates, 7, 0, 0, $type, 1, 0, $records);
        return $head . pack('NN', length($head) + 10, 0) . 'xx' . $rest;
    };
    my @dates = (3660000000, 1577934245, 0);
    foreach ('.pdfADBE', 'TEXtREAd', 'vIMGView', 'DataPlkr', 'BDOCWrdS') {
        put('Palm_' . substr($_, 1, 7) . '.pdb', $palm->($_, 1, \@dates, 'x' x 20));
    }
    put('Palm_unknown.pdb', $palm->('abcdefgh', 1, \@dates, 'x' x 20));
    my $mobi = sub {
        my ($page, $exth, %set) = @_;
        my $name = $set{name} || "Caf\xe9 name";
        # (the length of the header is counted from its name, and doesn't include the 16 bytes before that)
        my $head = pack('nnNnnnn', $set{compression} || 2, 0, 123456, 10, 4096, $set{encryption} || 0, 0) . ($set{id} || 'MOBI') .
            pack('N4', 232, $set{type} || 2, $page, 99) . pack('N', 6) . "\xff" x 44 . pack('N3', 248 + length($exth), length $name, 9);
        $head .= "\0" x (104 - length $head) . pack('N', 6);
        $head .= "\0" x (128 - length $head) . pack('N', $exth eq '' ? 0 : 0x50);
        $head .= "\0" x (248 - length $head);
        return $head . $exth . $name . "\0" x 40;
    };
    my $record = sub { pack('NN', $_[0], defined $_[2] ? $_[2] : 8 + length $_[1]) . $_[1] };
    my $exth = sub { my $d = join '', @_; return 'EXTH' . pack('NN', 12 + length $d, scalar @_) . $d };
    my @records = map { $record->(@$_) } [ 100, "Auth\xf6r" ], [ 105, "Subj\xe9ct one" ], [ 105, "Subj\xe9ct two" ], [ 105, 'three' ], [ 106, '2020-01-02T03:04:05+01:00' ],
        [ 106, '2020' ], [ 115, pack 'N', 1 ], [ 116, pack 'N', 500 ], [ 121, 'unknown' ], [ 204, pack 'N', 201 ], [ 204, pack 'N', 5 ], [ 205, pack 'N', 2 ],
        [ 401, "\5" ], [ 404, "\1" ], [ 404, "\2" ], [ 405, '' ], [ 501, 'EBOK' ], [ 503, "Title \x93x\x94" ], [ 524, 'en' ], [ 115, "\1\2" ];
    put('MOBI_1252.mobi', $palm->('BOOKMOBI', 2, \@dates, $mobi->(1252, $exth->(@records))));
    put('MOBI_utf8.mobi', $palm->('BOOKMOBI', 2, \@dates, $mobi->(65001, $exth->(@records), name => "Caf\xc3\xa9", type => 248, compression => 17480)));
    put('MOBI_1251.mobi', $palm->('BOOKMOBI', 2, \@dates, $mobi->(1251, $exth->(@records), encryption => 2, type => 9, compression => 1)));
    put('MOBI_page.mobi', $palm->('BOOKMOBI', 2, \@dates, $mobi->(12345, $exth->(@records), type => 257)));
    put('MOBI_no_page.mobi', $palm->('BOOKMOBI', 2, \@dates, $mobi->(0, $exth->($record->(100, "\xe9"), $record->(100, '', 4), $record->(101, 'x')))));
    put('MOBI_no_exth.mobi', $palm->('BOOKMOBI', 2, \@dates, $mobi->(1252, '')));
    put('MOBI_no_records.mobi', $palm->('BOOKMOBI', 0, \@dates, $mobi->(1252, '')));
    put('MOBI_bad_id.mobi', $palm->('BOOKMOBI', 1, \@dates, $mobi->(1252, '', id => 'IBOM')));
    put('MOBI_bad_exth.mobi', $palm->('BOOKMOBI', 1, \@dates, $mobi->(1252, 'HTXE' . 'x' x 30)));
    put('MOBI_empty_exth.mobi', $palm->('BOOKMOBI', 1, \@dates, $mobi->(1252, $exth->())));
    my $whole = $palm->('BOOKMOBI', 1, \@dates, $mobi->(1252, $exth->(@records)));
    put_cut('MOBI.mobi', $whole, 85, 90, 300, 372, 400, length($whole) - 45);
}

# ---- WordPerfect Graphics ------------------------------------------------------------------

{
    my $varint = sub { my $n = shift; $n < 0xff ? chr $n : $n < 0x8000 ? "\xff" . pack('v', $n) : "\xff" . pack('vv', $n >> 16 | 0x8000, $n & 0xffff) };
    my $wpg = sub { my ($ver, $rev, $offset, @rec) = @_; return "\xffWPC" . pack('VCCCCvv', $offset, 1, 0x16, $ver, $rev, 0, 0) . join '', @rec };
    my $r1 = sub { chr($_[0]) . $varint->(defined $_[2] ? $_[2] : length $_[1]) . $_[1] };
    my $r2 = sub { pack('CC', 0, $_[0]) . $varint->(0) . $varint->(defined $_[2] ? $_[2] : length $_[1]) . $_[1] };
    my $start1 = $r1->(0x0f, pack 'CCvv', 1, 0, 6000, 3000);
    put('WPG_1.wpg', $wpg->(1, 0, 16, $start1, map({ $r1->($_, 'x' x 3) } 1 .. 0x1c, 1, 1, 1, 2, 3, 3), $r1->(4, 'x' x 300), $r1->(5, 'x' x 40000), $r1->(0x10, '')));
    put('WPG_1_offset.wpg', $wpg->(1, 1, 20, 'skip', $start1, $r1->(0x10, '')));
    put('WPG_1_start.wpg', $wpg->(1, 0, 16, $r1->(0x0f, 'abc'), $r1->(3, ''), $r1->(3, '', 1000)));
    put('WPG_1_cut.wpg', $wpg->(1, 0, 16, $r1->(3, 'x'), $r1->(0x0f, 'abc', 6)));
    my $start2 = sub { my ($res, $prec, @box) = @_; pack('vvC', @$res, $prec) . "\0" x 8 . pack($prec ? 'l<*' : 's<*', @box) . 'x' x 10 };
    put('WPG_2.wpg', $wpg->(2, 1, 16, $r2->(1, $start2->([ 1200, 600 ], 0, -100, 50, 2000, 1000)), map({ $r2->($_, 'x') } 2 .. 0x3f, 0x40, 5, 5, 6), $r2->(0, '')));
    put('WPG_2_int32.wpg', $wpg->(2, 0, 16, $r2->(1, $start2->([ 0, 0 ], 1, -100, 50, 200000, 100000)), $r2->(0x18, ''), $r2->(0x18, '')));
    put('WPG_2_precision.wpg', $wpg->(2, 0, 16, $r2->(1, $start2->([ 0, 0 ], 2, 1 .. 4)), $r2->(0x18, '')));
    put('WPG_2_short.wpg', $wpg->(2, 0, 16, $r2->(1, "\0" x 20), $r2->(1, "\0" x 4 . "\1" . "\0" x 23), $r2->(0x18, '')));
    put('WPG_2_tiny.wpg', $wpg->(2, 0, 16, $r2->(1, "\0" x 4), $r2->(0x18, '')));
    put('WPG_3.wpg', $wpg->(3, 0, 16));
    put('WPG_none.wpg', $wpg->(1, 0, 0));
}

# ---- Mac OS resources ----------------------------------------------------------------------

{
    # resources: [ type, ID, data, name ]
    my $rsrc = sub {
        my ($data, $names, $refs, $types, %type) = ('', '', '', '');
        push @{$type{$$_[0]}}, $_ foreach @_;
        my $n = keys %type;
        foreach my $type (sort keys %type) {
            $types .= $type . pack('nn', scalar(@{$type{$type}}) - 1, 2 + 8 * $n + length $refs);
            foreach (@{$type{$type}}) {
                $refs .= pack('nnNN', $$_[1], length $names, length $data, 0);
                $names .= pack('C/a*', defined $$_[3] ? $$_[3] : '');
                $data .= pack('N', defined $$_[4] ? $$_[4] : length $$_[2]) . $$_[2];
            }
        }
        my $list = pack('n', $n - 1) . $types . $refs;
        my $map = "\0" x 24 . pack('nn', 28, 28 + length $list) . $list . $names;
        return pack('N4', 256, 256 + length $data, length $data, length $map) . "\0" x 240 . $data . $map;
    };
    my @all = ([ '8BIM', 0x404, iptc() ], [ '8BIM', 0x40a, "\1", 'copyright' ], [ '8BIM', 0x9999, 'unknown' ], [ 'usro', 0, pack('N', 10) . "/Apps/X\0y" . 'z' x 3 ],
        [ 'usro', 1, 'other' ], [ 'vers', 1, "\1\x20\x80\0\0\0" . "\0031.2" . "\0141.2, \xa9 2020", 'version' ], [ 'vers', 2, 'x' ],
        [ 'STR ', 0xbff3, "\5Hello!" ], [ 'STR ', 0xbff4, "\7Creator" ], [ 'STR#', 0x80, pack('n', 3) . "\3one\3two\5three" ],
        [ 'TEXT', 0x80, "Any text\r" ], [ 'TEXT', 0x81, 'not extracted' ], [ 'PICT', 128, 'x' x 20, 'picture' ], [ 'icl8', 1, '' ]);
    put('RSRC.rsrc', $rsrc->(@all));
    put('RSRC_values.rsrc', $rsrc->([ 'usro', 0, 'ab' ], [ 'vers', 1, 'abcdefgh' ], [ 'STR ', 0xbff3, "\5Hell" ], [ 'STR ', 0xbff4, 'x' ],
        [ 'STR#', 0x80, pack('n', 5) . "\3one\3tw" ], [ 'TEXT', 0x80, '' ]));
    put('RSRC_values2.rsrc', $rsrc->([ 'usro', 0, pack('N', 100) . 'x' ], [ 'vers', 1, "\0" x 6 . "\xf0abc" ], [ 'STR#', 0x80, "\x10\0abc" ], [ 'STR ', 0xbff3, "\0\0" ]));
    put('RSRC_values3.rsrc', $rsrc->([ 'vers', 1, "\0" x 6 . "\1ax1234" ], [ 'STR#', 0x80, "\0\0" ], [ 'STR#', 0x80, "\0\2\1a" ], [ 'usro', 0, "\0\0\0\2ab" ]));
    put('RSRC_font.dfont', $rsrc->([ 'sfnt', 1, image('Font.ttf') ], [ 'FOND', 1, 'x' ]));
    put('RSRC_font_bad.dfont', $rsrc->([ 'sfnt', 1, 'no font' x 10 ]));
    put('RSRC_post.dfont', $rsrc->([ 'POST', 0x1f5, "\1\0" . image('Font.pfa') ], [ 'POST', 0x1f6, "\2\0rest" ]));
    put('RSRC_too_long.rsrc', $rsrc->([ 'TEXT', 0x80, 'text', '', 1000 ], [ 'STR ', 0xbff4, "\1x", '', 0x7fffffff ]));
    put('RSRC_none.rsrc', do { my $d = $rsrc->([ 'TEXT', 0x80, 'text' ]); substr($d, -23, 2) = "\xff\xff"; $d });
    my $whole = $rsrc->(@all);
    put('RSRC_cut.rsrc', substr $whole, 0, -20);
    put('RSRC_offsets.rsrc', pack('N4', 256, 300, 100, 100) . "\0" x 400);
    put('._sidecar.jpg', pack('N', 0x00051607) . pack('N', 0x20000) . "\0" x 16 . pack('nN3', 1, 2, 38, length $whole) . $whole);
}

# ---- Zeiss, Leica and PixInsight -----------------------------------------------------------

{
    my $czi = sub {
        my ($pos, $id, $xml, $len) = @_;
        my $head = pack('a16', 'ZISRAWFILE') . pack('Q<Q<V4', 512, 512, 1, 0, 0, 0) . pack('a16a16', "\1" x 16, "\2" x 16);
        $head .= "\0" x (92 - length $head) . pack('Q<', $pos);
        $head .= "\0" x (112 - length $head);
        return $head . pack('a16Q<Q<VVx248', $id, 1000, 1000, defined $len ? $len : length $xml, 0) . $xml;
    };
    my $xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ImageDocument><Metadata><Information><Image><SizeX>100</SizeX><SizeY>50</SizeY>" .
        "<AcquisitionDateAndTime>2020-01-02T03:04:05.1234567Z</AcquisitionDateAndTime><Dimensions><Channels><Channel Id=\"Channel:0\" Name=\"C1\">" .
        "<ExposureTime>1500000</ExposureTime><IlluminationType>Epifluorescence</IlluminationType></Channel><Channel Id=\"Channel:1\"/></Channels>" .
        "</Dimensions></Image><Instrument><Microscopes><Microscope Id=\"M:1\"><System>Axio</System></Microscope></Microscopes></Instrument>" .
        "</Information><Scaling><Items><Distance Id=\"X\"><Value>1.5e-07</Value></Distance></Items></Scaling>" .
        "<Experiment Version=\"1.1\"><ExperimentBlocks><AcquisitionBlock IsActivated=\"true\"><MultiTrackSetup><Track Name=\"T\"/></MultiTrackSetup>" .
        "</AcquisitionBlock></ExperimentBlocks></Experiment></Metadata></ImageDocument>";
    put('CZI.czi', $czi->(112, 'ZISRAWMETADATA', $xml));
    put('CZI_no_xml.czi', $czi->(0, 'ZISRAWMETADATA', $xml));
    put('CZI_header.czi', $czi->(112, 'ZISRAWATTACH', $xml));
    put('CZI_large.czi', $czi->(112, 'ZISRAWMETADATA', $xml, 200000000));
    put('CZI_empty.czi', $czi->(112, 'ZISRAWMETADATA', '', 10));
    put('CZI_longer.czi', $czi->(112, 'ZISRAWMETADATA', $xml, 5000));
    put('CZI_position.czi', $czi->(10000, 'ZISRAWMETADATA', $xml));

    my $lif = sub {
        my ($xml, %set) = @_;
        $xml = Encode::encode('UTF-16LE', $xml);
        return pack('VVCV', 0x70, defined $set{size} ? $set{size} : 5 + length $xml, 0x2a, defined $set{len} ? $set{len} : length($xml) / 2) . $xml . 'image';
    };
    my $lms = "<LMSDataContainerHeader Version=\"2\"><Element Name=\"File.lif\" UniqueID=\"abc\"><Data><Experiment Path=\"C:\\x\"/></Data><Memory Size=\"0\"/>" .
        "<Children><Element Name=\"Series1\"><Data><Image><ImageDescription><Channels><ChannelDescription DataType=\"0\" Resolution=\"8\" Max=\"2.55e2\"/>" .
        "<ChannelDescription DataType=\"0\" Resolution=\"12\"/></Channels><Dimensions><DimensionDescription DimID=\"1\" NumberOfElements=\"512\" Unit=\"m\"/>" .
        "</Dimensions></ImageDescription><TimeStampList NumberOfTimeStamps=\"2\">1d5c1a2b3c4d5e6 1d5c1a2b3c4d5f7</TimeStampList><Attachment Name=\"HardwareSetting\">" .
        "<ATLConfocalSettingDefinition Zoom=\"1.5\" UserSettingName=\"caf\x{e9}\"><AotfList><Aotf><LaserLineSetting LaserLine=\"488\"/></Aotf></AotfList>" .
        "<ShutterList><Shutter IsActive=\"1\"/></ShutterList><DetectorList><Detector Name=\"PMT 1\" Gain=\"600\"/></DetectorList>" .
        "<FilterWheel><Wheel><Filter FilterName=\"x\"/></Wheel></FilterWheel></ATLConfocalSettingDefinition></Attachment></Image></Data></Element></Children>" .
        "</Element></LMSDataContainerHeader>";
    put('LIF.lif', $lif->($lms));
    put('LIF_size.lif', $lif->($lms, size => 20));
    put('LIF_large.lif', $lif->($lms, size => 100000001));
    put('LIF_cut.lif', $lif->($lms, size => 90000000, len => 1000000));

    my $xisf = sub { my ($xml, $len) = @_; return 'XISF0100' . pack('VV', defined $len ? $len : length $xml, 0) . $xml . 'data' };
    my $header = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- comment -->\n<xisf version=\"1.0\" xmlns=\"http://www.pixinsight.com/xisf\">" .
        "<Image geometry=\"%s\" sampleFormat=\"UInt16\" bounds=\"0:1\" colorSpace=\"RGB\" location=\"attachment:4096:60000\" id=\"M31\" uuid=\"1-2\" offset=\"0.5\">" .
        "<Resolution horizontal=\"72\" vertical=\"96\" unit=\"inch\"/><Property id=\"Instrument:Telescope:Name\" type=\"String\">Refractor</Property>" .
        "<Property id=\"Observation:Time:Start\" type=\"TimePoint\" value=\"2020-01-02T03:04:05Z\"/><ICCProfile location=\"inline:base64\">" .
        "QUJDREVGRw==</ICCProfile><FITSKeyword name=\"EXPTIME\" value=\"5.0\" comment=\"seconds\"/><Data encoding=\"base64\">AAEC</Data></Image>" .
        "<Metadata><Property id=\"XISF:CreationTime\" type=\"String\">2020-01-02T03:04:05.678Z</Property><Property id=\"XISF:CreatorApplication\" type=\"String\">PixInsight" .
        "</Property><Property id=\"XISF:CompressionLevel\" type=\"Int32\" value=\"5\"/><Property type=\"Int32\" value=\"no ID\"/>" .
        "<Property id=\"XISF:Title\" type=\"String\" value=\"&lt;a&gt; &amp; b\"/></Metadata></xisf>";
    my $n = 0;
    put('XISF_' . $n++ . '.xisf', $xisf->(sprintf $header, $_)) foreach '100:50:3', '100:50', '100', '', '0', ':5:', '1:2:3:4';
    # (the size of an image is only used if the image has no ID)
    (my $no_id = $header) =~ s/ id="M31"//;
    $n = 0;
    put('XISF_size' . $n++ . '.xisf', $xisf->(sprintf $no_id, $_)) foreach '100:50:3', '100:50', '100', '', '0', ':5:', '1:2:3:4', '::', '1::', ' 1 : 2 ';
    put('XISF_cut.xisf', $xisf->(sprintf($header, '1:2:3'), 5000));
    put('XISF_empty.xisf', $xisf->('', 0));
    put('XISF_no_xml.xisf', $xisf->('not XML'));
}

# ---- HTML ----------------------------------------------------------------------------------

{
    my $meta = sub { join '', map { qq(<meta name="$$_[0]" content="$$_[1]">\n) } @_ };
    my $office = "<!--[if gte mso 9]><xml>\n <o:DocumentProperties>\n" . join('', map { "  <o:$$_[0]>$$_[1]</o:$$_[0]>\n" }
        [ Author => 'Ann &lt;x&gt;' ], [ Revision => 3 ], [ TotalTime => 12 ], [ Created => '2009-01-02T03:04:05Z' ], [ LastSaved => '2009-01-02T03:04:05' ],
        [ Version => '11.5606' ], [ my_x0020_own_x00e9_tag => 'z' ], [ wide_x3000_space_x0131_ => 'w' ], [ 'a.b' => 1 ], [ Company => "\n y " ], [ Company => 'x' ]) .
        "  <o:Bad>a</o:Worse>\n </o:DocumentProperties>\n <x:Other><x:Item>5</x:Item></x:Other>\n</xml><![endif]-->\n";
    put('HTML_names.html', qq(<!DOCTYPE HTML PUBLIC "-//W3C//DTD HTML 4.01//EN">\n<html>\n<head lang="en"><!-- comment -->\n) .
        "<title>First\n   title &amp; more &eacute;&#x20ac;&#1078;&unknown;\n</title>\n" . qq(<META NAME="keywords" content="one, two &quot;three&quot;">\n) .
        qq(<meta name=author content=Someone>\n<meta name="description" content='A "quoted"\n      text'>\n) .
        qq(<meta http-equiv="Content-Type" content="text/html; charset=iso-8859-1">\n<meta http-equiv="x-my-own" content="abc">\n<meta http-equiv="refresh" content="5"/>\n) .
        $meta->([ 'DC.Title', 'dublin' ], [ 'dc:creator', 'c' ], [ 'dc.unknown-one', "caf\xe9" ], [ 'foo.bar', 'in unknown group' ], [ 'foo.bar', 'again' ], [ 'my-name.with.dots', 1 ],
            [ 0, 'zero' ], [ 'empty', '' ], [ 't:t', 1 ], [ 'dc.', 2 ], [ '.dc', 3 ], [ 'http-equiv.expires', 4 ], [ 'ncc:totalTime', '1:23' ], [ 'ncc:sourceDate', '2001-02-03' ],
            [ 'prod.producer', 'me' ], [ 'VW96.objecttype', 't' ]) .
        qq(<meta content="no name">\n<meta name="nocontent">\n<meta name="closed">text</meta>\n<meta name="both" content="b" />c</meta>\n) .
        qq(<link rel="stylesheet" href="x.css">\n<base href="y"/>\n<o.p>x</oxp>\n<style>a { b: c }</style>\n$office</head>\n<body><title>not this</title></body></html>\n));
    # character sets and newlines
    put('HTML_charsets.html', (qq(<?xml version="1.0" encoding="utf-8"?>\n<html xmlns="http://www.w3.org/1999/xhtml">\n<head><title>One line</title>\n<title>Two \n\n   lines\n x</title>\n) .
        join('', map { qq(<meta http-equiv="content-type" content="text/html; charset=$_" />\n<meta name="Generator" content="\xe2\x82\xac"/>\n) } qw(windows-1252 koi8-r utf-8)) .
        "</head>\n") =~ s/\n/\r\n/gr);
    put('HTML_cr.html', "<html>\r<HEAD>\r<TITLE>cr\r  only</TITLE>\r<META NAME=Copyright CONTENT=\"(c)\">\r</HEAD>\r<BODY>");
    put('HTML_one_line.html', '<html><head><title>no line breaks</title></head></html>');
    put('HTML_no_head.html', "<html>\n<body>no head</body>\n</html>\n");
    put('HTML_open.html', "\xef\xbb\xbf  \n<html><head>\n<title>bom</title>\n<title/>\n<title >attr</title><meta name=\"x\" content=\"y\"\n/>\n<header>\n<title>open\n<meta name=\"last\" content=z>");
    put('HTML_xml.html', "<?XML version=\"1.0\"?>\n<other>\n<head><title>q</title></head></other>\n");
    # (elements without an end, a name or a value)
    put('HTML_meta.html', "<html><head>\n<meta charset=\"utf-8\">\n<meta content=\"x\">\n<meta name=\"none\">\n<meta name=\"\" content=\"y\">\n<meta name='foo.a.b' content='c'>\n" .
        "<meta name=foo:d content='>'>\n<meta http-equiv='foo' content=5>\n<meta property='og:title' content='z'>\n<meta name='foo.a.b' content=''>\n<meta name='-.-' content='q'>\n<title>t</title>\n</head></html>\n");
    put('HTML_only_xml.html', "<?xml version=\"1.0\"?>\n<other>\n</other>\n");
}

# ---- vCard, iCalendar and vNote ------------------------------------------------------------

{
    my $lines = sub { join '', map "$_\r\n", @_ };
    put('VCard_all.vcf', $lines->('BEGIN:VCARD', 'VERSION:4.0', "FN;CHARSET=UTF-8:Zo\xc3\xab \\n \"x\"\\, y", 'N:Last;First;Mid;Dr.;Jr.', "N;LANGUAGE=fr:Nom;Pr\xc3\xa9nom;;;",
        'ORG:Comp\, Inc.;Unit', 'TEL;TYPE=work,voice;VALUE=uri:tel:+1-111', 'TEL;TYPE="cell,home":555', 'TEL;WORK;FAX:123', 'item1.EMAIL;type=INTERNET;type=pref:a@b.c',
        'item1.X-ABLabel:_$!<Work>!$_', 'item2.URL:http\://x.y', 'item2.X-ABLabel:My label', 'PHOTO;ENCODING=b;TYPE=JPEG:AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwd',
        ' Hh8gISIjJCUmJygpKissLS4vMDEyMzQ1Njc4OTo7', 'LOGO:data:image/png;base64,iVBORw0KGgo=', 'KEY;MEDIATYPE=application/pgp-keys:http://k',
        'NOTE;ENCODING=QUOTED-PRINTABLE;CHARSET=UTF-8:caf=C3=A9 =', 'next=0Aline', 'NOTE:folded', '  line', "\tmore", 'BDAY:19700203', 'BDAY;VALUE=date-and-or-time:--0203',
        'ANNIVERSARY:20090808T1430-0500', 'REV:2008-04-24T19:52:43Z', 'GEO:geo:37.386013,-122.082932', 'GEO:37.386013;-122.082932', 'TZ:-0500',
        'X-SOCIALPROFILE;type=twitter;x-user=me:http://t/me', 'X-UNKNOWN-Thing;PARAM=1:abc', 'ADR;TYPE=home;LABEL="a\nb":;;Street 1;City;St;99999;Country',
        'IMPP;X-SERVICE-TYPE=Skype;type=HOME:skype:abc', 'CATEGORIES:a,b\,c,d', 'badline', 'END:VCARD', 'BEGIN:VCARD', 'VERSION:3.0', 'FN:Second', 'END:VCARD'));
    put('VCard_open.vcf', "BEGIN:VCARD\r\nFN:a\r\nEND:VCARD\r\nBEGIN:VCARD\r\nN;LANGUAGE=en-us:b\r\n!!\r\nNOTE:c");
    put('VCard_all.ics', $lines->('BEGIN:VCALENDAR', 'PRODID:-//A//B 1.0//EN', 'VERSION:2.0', 'METHOD:PUBLISH', 'X-WR-CALNAME:Test', 'BEGIN:VTIMEZONE', 'TZID:America/New_York', 'BEGIN:STANDARD',
        'DTSTART:19701101T020000', 'TZOFFSETFROM:-0400', 'RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU', 'TZNAME:EST', 'END:STANDARD', 'END:VTIMEZONE', 'BEGIN:VEVENT',
        'DTSTART;TZID=America/New_York:20190102T030405', 'DTEND:20190102T040405Z', 'DTSTART;VALUE=DATE:20190102', 'UID:abc@x', 'SUMMARY:Event\, one', 'DESCRIPTION;LANGUAGE=en:D\nE\;F',
        'ATTENDEE;CN="A B";ROLE=REQ-PARTICIPANT;RSVP=TRUE:mailto:a@b', 'DURATION:PT1H30M', 'GEO:1.5;2.5', 'CREATED:20190101T010101Z', 'SEQUENCE:2', 'STATUS:CONFIRMED', 'BEGIN:VALARM',
        'TRIGGER;RELATED=START:-PT10M', 'TRIGGER;VALUE=DATE-TIME:19970317T133000Z', 'END:VALARM', 'BEGIN:VALARM', 'ACTION:AUDIO', 'END:VALARM', 'END:VEVENT', 'BEGIN:VEVENT', 'SUMMARY:Two',
        'END:VEVENT', 'BEGIN:VTODO', 'DUE:20200101', 'END:VTODO', 'BEGIN:X-MY', 'A:1', 'END:X-MY', 'END:VCALENDAR'));
    put('VCard_all.vnt', $lines->('BEGIN:VNOTE', 'VERSION:1.1', 'BODY;ENCODING=QUOTED-PRINTABLE;CHARSET=UTF-8:a=0D=0Ab', 'DCREATED:20090203T040506', 'X-IRMC-LUID:0001', 'END:VNOTE'));
    put('VCard_parameters.vcf', $lines->('BEGIN:VCARD', 'N;LANGUAGE=:b', 'NOTE;X=;Y="";Z=a\\nb:c', 'NOTE;=v:d', 'NOTE;;:e', 'NOTE;TYPE=;W:f', 'TEL;TYPE="a";TYPE=b,c,:g', 'TEL;A B:h', 'TEL;A="b:i', 'TEL;A=b"c:j', 'END:VCARD'));
    put('VCard_newline.vcf', "BEGIN:VCARD\nFN:not recognized\nEND:VCARD\n");
}

# ---- text ----------------------------------------------------------------------------------

{
    my $text = "Hello w\x{f6}rld\nsecond line \x{20ac}\n\nlast";
    my %encoding = (utf8 => 'UTF-8', '1252' => 'cp1252', utf16le => 'UTF-16LE', utf16be => 'UTF-16BE', utf32le => 'UTF-32LE', utf32be => 'UTF-32BE');
    foreach (sort keys %encoding) {
        put("Text_$_.txt", Encode::encode($encoding{$_}, $text));
        put("Text_${_}_bom.txt", Encode::encode($encoding{$_}, "\x{feff}$text")) if /utf/;
    }
    my %other = (cr => "a b\rc d e\r", crlf => "a b\r\nc d e\r\n\r\n", mixed => "a\r\nb\nc\rd", latin => "caf\xe9\n", escape => "abc\e[0m\n", control => "abc\1\2", null => "abc\0def",
        one => 'x', empty => '', spaces => "  a \t b\n\x0b c\n", long => 'word ' x 30000, late => "a b\n" x 20000 . "\0\1", late_utf8 => "a b\n" x 20000 . "\xc3\xa9\n");
    # (the encoding and the newlines may only be known after the first 64 kB)
    my $start = "a b\n" x 20000;
    %other = (%other, late_latin => "${start}caf\xe9\n", late_control => "${start}caf\xe9\n\x85\n", latin_late => "caf\xe9\n$start\x85\n", latin_late_utf8 => "caf\xe9\n$start\xc3\xa9\n",
        utf8_late => "\xc3\xa9\n${start}caf\xe9\n", (map { +"long_$_" => 'word ' x 14000 . { lf => "\n", cr => "\r", crlf => "\r\n" }->{$_} . "a b\n" } qw(lf cr crlf)));
    put("Text_$_.txt", $other{$_}) foreach sort keys %other;
    my %csv = (quotes => "SourceFile,A,B C,\"D \"\"q\"\"\"\n*,1,\"two, 2\",\"x\ny\"\n", semicolon => "a;b;c\n1;2;3\n4;5;6\n", tab => "a\tb\n1\t2\n", bar => "a|b\r\n1|2\r\n3|4\r\n",
        many => "a,b\n" x 1001, 999 => "a,b\n" x 999, 1000 => "'a',b\n" x 1000, one => "one column\n1\n2\n", single => "'a','b'\n'1','2'\n", open => "\"a\",\"b\"\n\"1\",\"2", uneven => "a,b\n1,2\n3\n4,5,6\n");
    put("Text_$_.csv", $csv{$_}) foreach sort keys %csv;
}

# ---- JSON ----------------------------------------------------------------------------------

{
    my %json = (
        all => '{"a":1,"b":[1,2,{"c":"d","e":[]}],"Nested-Name one":{"X y":true,"z":null,"n":-1.5e3},"\u00e9k":"\u20ac\n","":"empty","date":"2020-01-02T03:04:05Z","long":"' . 'x' x 300 .
            '","o":{},"arr":[],"big":12345678901234567890123,"t":[[1,2],[3]],"bin":"base64:AAEC"}',
        list => '[{"a":1},{"a":2,"b":"\"q\"\\\\"}]', numbers => '[1,2,3]', string => '"text"', empty => '{}', trailing => '{"a":1} trailing {"b":2}', bom => "\xef\xbb\xbf{\"a\":1}",
        on1 => "  {\n \"ON1_SettingsData\": \"eyJhIjoxfQ==\", \"ON1Presets\":{\"x\":{\"y\":\"z\"}}}\n", open => '{"a":1', open_string => '{"a":"unterminated}', no_quotes => q({a:1, 'b':2}),
        surrogates => '{"a":"\ud83d\ude00","b":"\u0041\u0000c","c":"\/\b\f\t\r\x"}',
    );
    put("JSON_$_.json", $json{$_}) foreach sort keys %json;
    my $id = '1a2b3c4d-1234-abcd-ef01-123456789abc';
    put('JSON_on1_settings.onp', qq({"settings${id}Data":"eyJhIjoxfQ==","settings${id}MetadataName":"n","settings${id}MetadataOther":[1,{"a":2}],"settings$id":1,"settings${id}data":2}));
}

# ---- property lists ------------------------------------------------------------------------

{
    # Binary format.  An object is its bytes, or a function that gets the numbers of the objects.
    my $binary = sub {
        my ($size, @objects) = @_;
        my ($data, @offset) = ('bplist00');
        foreach (@objects) { push @offset, length $data; $data .= $_ }
        my $table = length $data;
        return $data . pack($size == 1 ? 'C*' : 'n*', @offset) . "\0" x 6 . pack('CCx4Nx4Nx4N', $size, 1, scalar @objects, 0, $table);
    };
    my $long = 'long text ' x 30;
    my @objects = ("\xdc" . pack('C*', 1 .. 12, 13 .. 24), map({ pack('C', 0x50 + length) . $_ } qw(int neg real float date data text wide list dict true uid)), "\x11\x01\x02", "\x13" . "\xff" x 8,
        "\x23" . pack('d>', 2.5), "\x22" . pack('f>', -0.5), "\x33" . pack('d>', 123456789.25), "\x43abc", "\x5f\x11" . pack('n', length $long) . $long, "\x62\0\xe9\x20\xac", "\xa3\x0d\x13\x1a",
        "\xd2\x01\x07\x0d\x19", "\x09", "\x81\1\2", "\x5f\x10\x14" . 'a string of 20 bytes', "\xa1\x0d");
    put('PLIST_all.plist', $binary->(2, @objects));
    put('PLIST_list.plist', $binary->(1, "\xa3\1\2\3", "\x51a", "\x10\5", "\x08"));
    put('PLIST_string.plist', $binary->(1, "\x54only"));
    put('PLIST_itself.plist', $binary->(1, "\xd1\1\0", "\x51a"));
    put('PLIST_bad_key.plist', $binary->(1, "\xd2\1\2\3\3", "\x10\1", "\x51b", "\x52cd"));
    put_cut('PLIST_small.plist', $binary->(1, "\xd1\1\2", "\x51a", "\x51b"), 8, 20, 40);
    # identifiers of all sizes, and data that isn't read because it is too long
    put('PLIST_sizes.plist', $binary->(1, "\xaa" . pack('C*', 1 .. 10), (map { pack('C', 0x7f + $_) . join '', map chr, 0xf0 .. 0xef + $_ } 1 .. 5, 8, 15, 16), "\x14" . "\1" x 16, "\x24" . "\1" x 16));
    put('PLIST_sizes2.plist', $binary->(1, "\xd8" . pack('C*', 1 .. 8, 9 .. 16), map({ "\x51$_" } 'a' .. 'h'), (map { pack('C', 0x7f + $_) . join '', map chr, 0xf0 .. 0xef + $_ } 1 .. 5, 8, 15, 16)));
    put('PLIST_large_data.plist', $binary->(1, "\xd2\1\2\3\4", "\x51a", "\x51b", "\x4f\x12" . pack('N', 1000000), "\x4f\x12" . pack('N', 999999)));
    put('PLIST_old.plist', "\xfe\xff\0<\0p\0l");
    # (offsets of three bytes)
    my $three = "bplist00\xd1\1\2\x51a\x51b";
    put('PLIST_offsets.plist', $three . pack('(xn)*', 8, 11, 13) . "\0" x 6 . pack('CCx4Nx4Nx4N', 3, 1, 3, 0, length $three));
    # XML
    my $xml = sub { qq(<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n) .
        "<plist version=\"1.0\">$_[0]</plist>\n" };
    put('PLIST_xml.plist', $xml->('<dict><key>a b</key><string>x&amp;y</string><key>list</key><array><integer>1</integer><real>2.5</real><true/><false/></array><key>d</key><dict><key>date</key>' .
        '<date>2020-01-02T03:04:05Z</date><key>bin</key><data>AAEC</data></dict><key>dicts</key><array><dict><key>k</key><string>1</string></dict><dict><key>k</key><string>2</string></dict></array>' .
        '<key>empty</key><string/><key>no value</key></dict>'));
put('PLIST_hex.modd', $xml->('<dict><key>MetaDataList</key><array><dict><key>Name</key><data>0001ff</data><key>odd</key><data>abc</data><key>upper</key><data>ABCD</data></dict></array></dict>'));
    # (the data of adjustments may be compressed)
    put("PLIST_adjustment_$$_[0].aae", $xml->('<dict><key>adjustmentBaseVersion</key><integer>0</integer><key>adjustmentData</key><data>' . MIME::Base64::encode_base64($$_[1]) .
        '</data><key>adjustmentFormatIdentifier</key><string>com.apple.photo</string></dict>')) foreach
        [ deflated => raw_deflate($binary->(1, "\xd1\1\2", "\x51a", "\x51b")) ], [ json => raw_deflate('{"a":{"b":[1,2]}}') ], [ plain => 'not compressed' ], [ binary => $binary->(1, "\xd1\1\2", "\x51a", "\x51b") ],
        [ cut => substr raw_deflate('{"a":{"b":[1,2]}}' x 10), 0, 9 ], [ empty => '' ];
    put('PLIST_xml_list.plist', $xml->('<array><string>a</string><integer>2</integer></array>'));
    put('PLIST_xml_binary.plist', $xml->('<dict><key>nested</key><data>' . MIME::Base64::encode_base64($binary->(1, "\xd1\1\2", "\x51a", "\x51b")) . '</data></dict>'));
}

# ---- electronic books -----------------------------------------------------------------------

{
    # An archive without compression: name, data...
    my $zip = sub {
        my ($data, $dir, $n) = ('', '', 0);
        while (my ($name, $body) = splice @_, 0, 2) {
            my $head = pack('v5V3v2', 20, 0, 0, 0, 0x5021, Compress::Zlib::crc32($body), length $body, length $body, length $name, 0);
            $dir .= "PK\1\2" . pack('v', 20) . $head . pack('v3V2', 0, 0, 0, 0, length $data) . $name;
            $data .= "PK\3\4$head$name$body";
            ++$n;
        }
        return $data . $dir . "PK\5\6" . pack('v4V2v', 0, 0, $n, $n, length $dir, length $data, 0);
    };
    my $container = "<?xml version='1.0'?>\n<container><rootfiles><rootfile media-type='application/oebps-package+xml' full-path='OPS/a.opf'/></rootfiles></container>\n";
    my $opf = "<?xml version='1.0' encoding='UTF-8'?>\n<package xmlns='http://www.idpf.org/2007/opf' version='2.0' unique-identifier='id'>\n" .
        "<metadata xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:opf='http://www.idpf.org/2007/opf'>\n <dc:title xml:lang='de'>Titel</dc:title>\n <dc:title>T</dc:title>\n" .
        " <dc:creator opf:role='aut' opf:file-as='B, A'>A B</dc:creator>\n <dc:creator>C</dc:creator>\n <dc:date opf:event=\"publication\">2001-02-03</dc:date>\n <dc:date opf:event=\"creation\">2001</dc:date>\n" .
        " <dc:date>1999</dc:date>\n <dc:identifier id='id' opf:scheme='ISBN'>123</dc:identifier>\n <dc:other>o</dc:other>\n <lastUpdate>2020-01-02T03:04:05Z</lastUpdate>\n <meta name='cover' content='c'/>\n" .
        " <x:y xmlns:x='http://x.org/'>z</x:y>\n</metadata>\n<manifest><item id='a' href='b'/></manifest>\n</package>\n";
    my @type = (mimetype => 'application/epub+zip');
    put('EPUB.epub', $zip->(@type, 'META-INF/container.xml' => $container, 'OPS/a.opf' => $opf));
    put('EPUB_no_opf.epub', $zip->(@type, 'META-INF/container.xml' => $container));
    put('EPUB_no_path.epub', $zip->(@type, 'META-INF/container.xml' => '<container/>', 'OPS/a.opf' => $opf));
    put('EPUB_no_container.epub', $zip->(@type, 'OPS/a.opf' => $opf));
    put('EPUB_meta.epub', $zip->(@type, 'meta.xml' => "<office:meta xmlns:office='o' xmlns:dc='http://purl.org/dc/elements/1.1/'><dc:title>meta</dc:title></office:meta>", 'META-INF/container.xml' => $container, 'OPS/a.opf' => $opf));
}

# ---- RTF -----------------------------------------------------------------------------------

{
    my $info = '{\\info{\\title A \\{title\\} caf\\\'e9 \\u8364? \\emdash x\\par y}{\\author me}{\\*\\copyright (c)}{\\creatim\\yr2020\\mo1\\dy2\\hr3\\min4\\sec5\\x6}{\\revtim\\yr2021}' .
        '{\\version5}{\\nofpages{\\b 7}}{\\myown val}{\\*\\other}{\\keywords a{b}c}}';
    my $props = "{\\*\\userprops {\\propname my own name}\\proptype30{\\staticval v1}{\\linkval l}{\\propname 1}\\proptype3{\\staticval 5}{\\propname ?!}{\\staticval no name}\n{{\\propname in group}\\proptype30{\\staticval v2}}}";
    my $text = '\\pard Hello \\b world\\b0 .';
    my %start = (latin => '\\rtf1\\ansi\\ansicpg1252\\deff0', ansi => '\\rtf1\\ansi\\deff0', mac => '\\rtf1\\mac ', pc => '\\rtf1\\pc ', pca => '\\rtf1\\pca ', none => '\\rtf1 ', unknown => '\\rtf1\\ansi\\ansicpg99999 ',
        utf8 => '\\rtf1\\ansi\\ansicpg65001 ', no_number => '\\rtf1\\ansicpg ', japanese => '\\rtf1\\ansi\\ansicpg932 ');
    put("RTF_$_.rtf", "{$start{$_}\n$info\n$props$text}") foreach sort keys %start;
    my $begin = "\r\n{\r\n$start{latin}";
    put('RTF_open_info.rtf', $begin . substr($info, 0, -1));
    put('RTF_open_info_tag.rtf', $begin . substr($info, 0, 60));
    put('RTF_open_props.rtf', $begin . $info . substr($props, 0, -3));
    put('RTF_only_props.rtf', "$begin$props}");
    # information that starts, continues or ends in the next 64 kB
    foreach (65500, 65536 - length($begin) - 3, 65536 - length($begin) - 8, 65536 - length($begin) - 20, 65536 * 2 - 100) {
        put("RTF_info_at_$_.rtf", $begin . 'x' x $_ . $info . $props . '}');
    }
    put("RTF_long_info_$_.rtf", $begin . '{\\info{\\title ' . 'y' x (65536 - length($begin) - 14 - $_) . '\\\\\\} end}{\\author z}}' . $props . '}') foreach 0 .. 3;
    put('RTF_escaped.rtf', "$begin\\{\\info{\\title no}} \\\\$info}");
}

# ---- CBOR in JUMBF boxes -------------------------------------------------------------------

{
    my $head = sub {
        my ($major, $n) = @_;
        return $n < 24 ? pack('C', $major << 5 | $n) : $n < 0x100 ? pack('CC', $major << 5 | 24, $n) : $n < 0x10000 ? pack('Cn', $major << 5 | 25, $n) :
            $n < 2 ** 32 ? pack('CN', $major << 5 | 26, $n) : pack('CQ>', $major << 5 | 27, $n);
    };
    my $text = sub { my $s = shift; utf8::encode($s) if utf8::is_utf8($s); $head->(3, length $s) . $s };
    my $bytes = sub { $head->(2, length $_[0]) . $_[0] };
    my $list = sub { $head->(4, scalar @_) . join '', @_ };
    my $map = sub { $head->(5, @_ / 2) . join '', map { $_ & 1 ? $_[$_] : $text->($_[$_]) } 0 .. $#_ };
    my $int = sub { $_[0] < 0 ? $head->(1, -1 - $_[0]) : $head->(0, $_[0]) };
    my $tag = sub { $head->(6, $_[0]) . $_[1] };
    my $box = sub { pack('N', 8 + length $_[1]) . $_[0] . $_[1] };
    my $jumb = sub {
        my ($type, $label, @data) = @_;
        return $box->('jumb', $box->('jumd', $type . pack('H*', '00110010800000aa00389b71') . "\3$label\0") . join '', @data);
    };
    my @doc = (
        $map->('dc:title', $text->('My title'), 'dc:format', $text->('image/jpeg'), 'thumbnail', $map->('url', $text->('self#jumbf=c2pa.assertions'), 'hash', $bytes->(pack 'C*', 0 .. 31)),
            'assertions', $list->($map->('url', $text->('a'), 'hash', $bytes->("\1\2\3")), $map->('url', $text->('b'), 'alg', $text->('sha256'), 'hash', $bytes->(''))), 'authorName', $text->('Phil'),
            'actions', $list->($map->('action', $text->('c2pa.created'), 'when', $tag->(0, $text->('2024-05-06T07:08:09Z'))), $map->('action', $text->('c2pa.edited')))),
        $map->('ints', $list->(map $int->($_), 0, 23, 24, 255, 256, 65535, 65536, 4294967295, 4294967296, 9223372036854775807), 'uint', "\x1b" . "\xff" x 8, 'negative', $list->(map $int->($_), -1, -24, -25,
            -256, -65537, -4294967297), 'negative64', "\x3b" . "\xff" x 8, 'floats', $list->(map({ "\xfb" . pack('d>', $_) } 1.5, -0.0, 1e300, 3.14159265358979), map({ "\xfa" . pack('f>', $_) } 1.1, -2.5),
            map { "\xf9" . pack('n', $_) } 0x3c00, 0xc000, 1, 0x8001, 0x7c00, 0xfc00, 0x7e00, 0x3555), 'simple', $list->("\xf6", "\xf5", "\xf4", "\xf7", "\xe5", "\xf0", "\xf8\x20")),
        $map->('date', $tag->(0, $text->('2013-03-21T20:04:00.123+01:00')), 'bad date', $tag->(0, $text->('yesterday')), 'epoch', $tag->(1, $int->(1363896240)), 'epoch text', $tag->(1, $text->('text')),
            'big', $tag->(2, $bytes->(pack 'C*', 1 .. 9)), 'negative big', $tag->(3, $bytes->("\1" . "\0" x 8)), 'decimal', $tag->(4, $list->($int->(-2), $int->(27315))),
            'big float', $tag->(5, $list->($int->(-1), $int->(3))), 'decimal 3', $tag->(4, $list->(map $int->($_), 1 .. 3)), 'uri', $tag->(32, $text->('http://x.y/z')),
            'self', $tag->(55799, $map->('a', $int->(1))), 'nested', $tag->(1, $tag->(0, $text->('2020-01-02'))), 'unknown', $tag->(999, $list->($int->(1), $int->(2)))),
        $map->('text parts', "\x7f" . $text->('strea') . $text->('ming') . "\xff", 'byte parts', "\x5f" . $bytes->('ab') . $bytes->('cd') . "\xff", 'open list', "\x9f\1" . $list->("\2", "\3") . "\x9f\4\5\xff\xff",
            'open map', "\xbf" . $text->('a') . "\1" . $text->('b') . $list->("\2") . "\xff", 'empty', $list->($map->(), $list->(), $text->(''), $bytes->('')),
            'levels', $map->('level one', $map->('Level-Two', $list->($text->('x'), $map->('y', "\1")))), 'unicode', $text->("caf\x{e9} \x{20ac} \x{1f600}"), 'html', $text->('<a & "b">')),
        # keys that aren't text, and the name that ExifTool uses for the order of the keys
        "\xa4" . "\5" . $text->('integer key') . "\x20" . $text->('negative key') . "\xf5" . $text->('simple key') . $tag->(1, $int->(86400)) . $text->('date key'),
        $map->('k', $list->($text->('x'), $map->('a', "\1", '_ordered_keys_', $list->($text->('a'), $text->('id'), $text->('gone')))), 'k2', $map->('a', "\1", '_ordered_keys_', $list->($text->('a'), $text->('gone')))),
        # numbers of elements that are too big, and dates that are out of range
        $map->('early', $tag->(1, "\x3b" . "\xff" x 8), 'late', $tag->(1, "\xfb" . pack('d>', 1e300)), 'half', $tag->(1, "\xfb" . pack('d>', 0.5))) . "\xbb\x80" . "\0" x 7 . $text->('a') . "\1" . $text->('b') . "\2",
    );
    my $json = $jumb->('json', 'stds.info', $box->('json', '{"@context":"http://schema.org","x":[1,2,{"y":"z"}]}'));
    foreach my $i (0 .. $#doc) {
        put("CBOR_$i.c2pa", $jumb->('c2pa', 'c2pa', $jumb->('c2ma', "urn:uuid:$i", $jumb->('cbor', 'c2pa.claim', $box->('cbor', $doc[$i])), $json, $jumb->('cbor', 'c2pa.actions__2', $box->('cbor', $doc[$i - 1])))));
    }
    # several values in a box, padding, incomplete and unexpected data
    my @parts = ($list->($text->('a'), "\1", $map->('k', $list->("\1", "\2"))), "\5" . $text->('text') . $map->('z', "\1"), $map->('p', "\1") . "\0" x 20, $bytes->('bytes') . "\xf6\xff" . $map->('q', "\2"),
        $text->(''), "\xff", "\x9f\1", "\x1c", "\x5f\1\xff" . $map->('r', "\1"), "\xbf\x61a\xff", "\xf8\1", "\xff\xff\xff", "\x1b\1\2", "\x78", "\x65abc", "\x85\1", "\xc1");
    put('CBOR_parts.c2pa', $jumb->('c2pa', 'c2pa', map { $jumb->('cbor', "part$_", $box->('cbor', $parts[$_])) } 0 .. $#parts));
    put('CBOR_signature.c2pa', $jumb->('c2pa', 'c2pa', $jumb->('c2cs', 'c2pa.signature', $box->('cbor', $tag->(18, $list->($bytes->("\xa1\1\x26"), $map->(), "\xf6", $bytes->("\0" x 64))))),
        $jumb->(pack('H*', '40cb0c32'), 'c2pa.thumbnail.claim.jpeg', $box->('bfdb', "\0image/jpeg\0"), $box->('bidb', "\xff\xd8\xff\xdb1234"))));
}

# ---- XMP -----------------------------------------------------------------------------------

{
    my %ns = (dc => 'http://purl.org/dc/elements/1.1/', tiff => 'http://ns.adobe.com/tiff/1.0/', exif => 'http://ns.adobe.com/exif/1.0/',
        aux => 'http://ns.adobe.com/exif/1.0/aux/', exifEX => 'http://cipa.jp/exif/1.0/', xmp => 'http://ns.adobe.com/xap/1.0/', xmpMM => 'http://ns.adobe.com/xap/1.0/mm/',
        xmpTPg => 'http://ns.adobe.com/xap/1.0/t/pg/', stDim => 'http://ns.adobe.com/xap/1.0/sType/Dimensions#',
        stRef => 'http://ns.adobe.com/xap/1.0/sType/ResourceRef#', photoshop => 'http://ns.adobe.com/photoshop/1.0/', zz => 'http://zz.org/a/1.0/',
        'mwg-rs' => 'http://www.metadataworkinggroup.com/schemas/regions/', Iptc4xmpCore => 'http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/');
    my $rdf = "xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'";
    # an rdf:Description with the namespaces that are used in it
    my $desc = sub {
        my ($body, $attrs, $about) = @_;
        $attrs = $attrs ? " $attrs" : '';
        my $ns = join '', map { "\n  xmlns:$_='$ns{$_}'" } grep { "$body$attrs" =~ m{[<\s]$_:} and $attrs !~ /xmlns:$_=/ } sort keys %ns;
        return " <rdf:Description rdf:about='" . ($about || '') . "'$ns$attrs>\n  $body\n </rdf:Description>\n";
    };
    my $begin = "<?xpacket begin='\xef\xbb\xbf' id='W5M0MpCehiHzreSzNTczkc9d'?>\n";
    my $end = "\n<?xpacket end='w'?>";
    my $meta = sub { return "<x:xmpmeta xmlns:x='adobe:ns:meta/'>\n<rdf:RDF $rdf>\n" . join('', @_) . "</rdf:RDF>\n</x:xmpmeta>" };
    my $packet = sub { return $begin . $meta->(@_) . $end };
    my $alt = sub { return "<dc:title><rdf:Alt><rdf:li xml:lang='x-default'>$_[0]</rdf:li></rdf:Alt></dc:title>" };
    my $text = $desc->($alt->("A t\xc3\xaftle \xe2\x82\xac") . '<tiff:Make>Maker</tiff:Make>');
    my $enc = sub { my ($name, $data) = @_; return Encode::encode($name, Encode::decode('UTF-8', $data)) };
    my %bom = ('UTF-16BE' => "\xfe\xff", 'UTF-16LE' => "\xff\xfe", 'UTF-32BE' => "\0\0\xfe\xff", 'UTF-32LE' => "\xff\xfe\0\0", 'UTF-8' => "\xef\xbb\xbf");
    # all encodings, with the different starts of a file
    my %start = (packet => $packet->($text), meta => $meta->($text), rdf => "<rdf:RDF $rdf>\n$text</rdf:RDF>",
        xml => "<?xml version='1.0'?>\n" . $meta->($text), svg => "<?xml version='1.0'?>\n<svg xmlns='http://www.w3.org/2000/svg' width='5'><title>S</title><metadata>" . $meta->($text) . "</metadata></svg>");
    foreach my $e (sort keys %bom) {
        (my $name = lc $e) =~ s/-//;
        foreach (sort keys %start) {
            put("xmp_${name}_$_.xmp", $enc->($e, $start{$_})) unless $e eq 'UTF-8' and /packet/;
            put("xmp_${name}_${_}_bom.xmp", $bom{$e} . $enc->($e, $start{$_}));
        }
        # encoded twice, where each byte became a character
        my $twice = $bom{$e} . Encode::encode($e, Encode::decode('iso-8859-1', $packet->($text)));
        put("xmp_${name}_twice.xmp", $twice);
        put("xmp_${name}_twice.jpg", any_jpeg([ 1, "http://ns.adobe.com/xap/1.0/\0$twice" ]));
        put("xmp_${name}_bom.jpg", any_jpeg([ 1, "http://ns.adobe.com/xap/1.0/\0$bom{$e}" . $enc->($e, $packet->($text)) ]));
        put("xmp_${name}_xml.jpg", any_jpeg([ 1, "http://ns.adobe.com/xap/1.0/\0$bom{$e}" . $enc->($e, $start{xml}) ]));
    }
    # comments before the start
    my %comment = (short => "<!-- by me -->\n", two => "<!-- by me -->\n<!-- and\nyou -->\n\n", medium => '<!--' . ' comment' x 25 . "-->\n",
        long => '<!--' . ' comment' x 500 . "-->\n", longer => '<!--' . ' comment' x 1500 . "-->\n", open => '<!-- no end ', no_space => '<!-- a -->');
    put("xmp_comment_$_.xmp", $comment{$_} . $packet->($text)) foreach sort keys %comment;
    # other kinds of XML
    my %type = (svg => '<svg>', plist => "<plist version='1.0'><dict><key>a</key><string>b</string></dict></plist>", REDXIF => '<a b="c">d</a>',
        fcpxml => '<fcpxml version="1.9"><resources/></fcpxml>', html => '<html/>');
    put("xmp_doctype_$_.xml", "<?xml version='1.0'?>\n<!DOCTYPE $_>\n$type{$_}\n") foreach sort keys %type;
    put('xmp_plist.modd', "<?xml version='1.0'?>\n$type{plist}");
    put('xmp_rdf_in_xml.xml', "<?xml version='1.0'?>\n<rdf:RDF $rdf>\n$text</rdf:RDF>");
    put('xmp_svg.svg', "<svg width='1' height='2'><desc>d</desc><g id='x'><title>t</title></g></svg>");
    put('xmp_cos.cos', "<?xml version='1.0'?>\n<a xmlns='http://www.phaseone.com/' K='v'><b K='x' V='y'/></a>");
    # InDesign files: the packet is in a part of the file which is read in blocks of 64 kB
    (my $r = $packet->($text)) =~ s/end='w'/end="r"/;
    foreach (0, 65470, 65510, 65530, 140000) {
        my $inx = "<?xml version='1.0'?>\n<?aid style='33'?>\n" . '<x/>' x ($_ / 4);
        put("xmp_$_.inx", "$inx<![CDATA[$r]]></x>");
        put("xmp_end_$_.inx", "$inx<![CDATA[" . substr($r, 0, -20) . ' ' x 65500 . substr($r, -20) . ']]></x>') if $_;
    }
    put('xmp_no_end.inx', "<?xml version='1.0'?>\n<?aid style='33'?>\n<![CDATA[$begin");
    put('xmp_no_packet.inx', "<?xml version='1.0'?>\n<?aid style='33'?>\n<x/>");
    # packets in a file of an unknown type
    my %unknown = (0 => "\1\2\3" . $packet->($text), 1 => "\1" . 'x' x 65530 . $packet->($text) . 'more', 2 => "\1" . 'x' x 65000 . $packet->($text),
        null => "\1\2$begin\0" . $packet->($text), nulls => "\1\2$begin\0<x>$end" . $packet->($text), none => "\1\2$begin", bad => "\1\2$begin\0$end more");
    put("xmp_in_unknown_$_.zzz", $unknown{$_}) foreach sort keys %unknown;
    put('xmp_in_unknown', $unknown{0});
    # packets after the end of other files (which are only found with -scanForXMP)
    my $bmp = 'BM' . pack('V v2 V3 V v2 V6', 58, 0, 0, 54, 40, 1, 1, 1, 24, 0, 4, 0, 0, 0, 0) . "\0" x 4;
    put("xmp_after_bmp_$_.bmp", $bmp . $unknown{$_}) foreach sort keys %unknown;
    put('xmp_after_jpeg.jpg', any_jpeg() . $unknown{nulls});
    put('xmp_after_old_plist.plist', "\xfe\xff\0<\0p\0l\0>" . $unknown{0});
    put('xmp_after_jpeg_with_xmp.jpg', any_jpeg([ 1, "http://ns.adobe.com/xap/1.0/\0" . $packet->($desc->('<dc:format>f</dc:format>')) ]) . $unknown{0});
    # namespaces: other prefixes, URIs with a mistake or another version, and prefixes that are used twice
    my @name = (
        $desc->($alt->('x') =~ s/dc:/a:/gr, "xmlns:a='$ns{dc}'"), $desc->("<b:Make>m</b:Make>", "b:Model='before' xmlns:b='$ns{tiff}' b:Artist='after'"),
        $desc->('<dc:other>o</dc:other>', "xmlns:dc='http://other.org/'"), $desc->('<dc:other2>o</dc:other2>', "xmlns:dc='http://other2.org/'"),
        $desc->('<zy:same>o</zy:same><zy:Sub rdf:parseType="Resource"><zy:x>1</zy:x></zy:Sub>', "xmlns:zy='$ns{zz}'"), $desc->('<zz:same2>o</zz:same2>'),
        $desc->('<x-1.y:t>u</x-1.y:t><MicrosoftPhoto:Rating>5</MicrosoftPhoto:Rating>', "xmlns:x-1.y='http://x1.org/' xmlns:MicrosoftPhoto='http://ns.microsoft.com/photo/1.0'"),
        $desc->('<+a:t>u</+a:t><1b:t>u</1b:t>', "xmlns:+a='http://xa.org/' xmlns:1b='http://xb.org/'"), $desc->('<none:t>u</none:t>'),
        $desc->('<crs:Contrast2012>5</crs:Contrast2012><xmpDM:artist>me</xmpDM:artist>', "xmlns:crs='http://ns.adobe.com/camera-raw-settings/1.5/' xmlns:xmpDM='http://ns.adobe.com/xmp/2.0/DynamicMedia/'"),
        $desc->('<t:a><t:b xmlns:t="http://inner.org/">c</t:b></t:a><t:d>e</t:d>', "xmlns:t='http://outer.org/'"),
        $desc->("<tiff:Make xmlns:tiff='http://nottiff.org/'>n<tiff:Model xmlns:tiff='$ns{tiff}'>s</tiff:Model></tiff:Make>"),
    );
    put('xmp_prefixes.xmp', $packet->(@name));
    put('xmp_nxd.nxd', $packet->($desc->('<ast:XMLPackets>PGE+Yjwv</ast:XMLPackets>', "xmlns:ast='http://ns.nikon.com/BASIC_PARAM/1.0/'")));
    # forms of RDF
    my @form = (
        '<dc:subject><rdf:Bag><rdf:_1>one</rdf:_1><rdf:_2>two</rdf:_2></rdf:Bag></dc:subject>', '<zz:list><rdf:Seq>' . "<rdf:li>i</rdf:li>" x 1005 . '</rdf:Seq></zz:list>',
        '<zz:data><![CDATA[<a>&amp;</a>]]></zz:data><zz:data2>&lt;<![CDATA[<b>]]>&gt;<![CDATA[]]>x<!-- no --></zz:data2>', '<dc:source><!-- c -->s<!-- d --></dc:source>',
        "<zz:bin rdf:datatype='http://www.w3.org/2001/XMLSchema#base64Binary'>AAECAw==</zz:bin><zz:bin2 rdf:datatype='http://www.w3.org/2001/XMLSchema#base64Binary'>" . MIME::Base64::encode_base64('text ' x 30) . '</zz:bin2>',
        '<exif:Flash rdf:parseType="Resource"><exif:Fired>true</exif:Fired><exif:RedEyeMode>FALSE</exif:RedEyeMode><exif:Function>yes</exif:Function></exif:Flash>',
        '<zz:entities>&#65;&#x42;&#x1F600;&eacute;&amp;&bogus;&#xffffffffff;&#0;</zz:entities>', "<dc:creator rdf:resource='http://r.org/'/><dc:relation rdf:nodeID='n'/>",
        "<mwg-rs:Regions rdf:parseType='Resource'><mwg-rs:RegionList><rdf:Bag><rdf:li><rdf:Description mwg-rs:Name='n'><mwg-rs:Extensions rdf:parseType='Resource'>" .
            "<Iptc4xmpCore:CreatorContactInfo Iptc4xmpCore:CiAdrCity='c'/><xmpTPg:MaxPageSize stDim:w='1'/><zz:own>1/2</zz:own><xmpMM:DerivedFrom stRef:instanceID='i' zz:a='b'/>" .
            '</mwg-rs:Extensions></rdf:Description></rdf:li></rdf:Bag></mwg-rs:RegionList></mwg-rs:Regions>',
    );
    put('xmp_forms.xmp', $packet->(map { $desc->($_) } @form));
    put('xmp_no_cdata_end.xmp', $begin . $meta->($desc->('<dc:source>a<![CDATA[never ends</dc:source>')));
    put('xmp_no_cdata_end2.xmp', $begin . $meta->($desc->('<dc:source><b/><![CDATA[never ends</dc:source>')));
    put('xmp_microsoft.xmp', "$begin<xmp:xmpmeta xmlns:xmp='adobe:ns:meta/'><rdf:RDF $rdf>$text</rdf:RDF></xmp:xmpmeta>$end");
    put('xmp_microsoft2.xmp', "$begin<xmp:xmpmeta xmlns:xmp='$ns{xmp}'><rdf:RDF $rdf>$text</rdf:RDF></xmp:xmpmeta>$end");
    put('xmp_abouts.xmp', $packet->($desc->('<dc:source>a</dc:source>', '', 'uuid:1'), $desc->('<dc:source>b</dc:source><dc:format>f</dc:format>', '', 'uuid:2')));
    put('xmp_twice.jpg', any_jpeg(map { [ 1, "http://ns.adobe.com/xap/1.0/\0$_" ] } $packet->($text), $packet->($desc->('<dc:source>second</dc:source>'))));
    put('xmp_xml_groups.rdf', "<?xml version='1.0' encoding='UTF-8'?>\n<rdf:RDF $rdf>\n<rdf:Description rdf:about='a' xmlns:et='http://ns.exiftool.org/1.0/' et:toolkit='Image::ExifTool 13.70'" .
        join('', map { my ($g) = m{([^/]+)$}; "\n xmlns:$g='http://ns.exiftool.org/$_/1.0/'" } 'File', 'File/System', 'EXIF/IFD0', 'XML/XML-abc', 'MakerNotes/Nikon', 'File/1st', 'Composite/Composite') . '>' .
        join('', map { "\n <$_>v</$_>" } 'System:FileName', 'File:FileType', 'IFD0:Make', 'XML-abc:Tag', 'Nikon:Lens', '1st:Name', 'Composite:Aperture', 'other:Tag') . "\n</rdf:Description>\n</rdf:RDF>\n");
    put('xmp_long.rdf', "<?xml version='1.0' encoding='UTF-8'?>\n<rdf:RDF $rdf>\n<rdf:Description rdf:about='a.jpg' xmlns:et='http://ns.exiftool.org/1.0/' et:toolkit='x' xmlns:IFD0='http://ns.exiftool.org/EXIF/IFD0/1.0/'>" .
        "\n <IFD0:Orientation et:id='274' et:table='EXIF::Main'>\n  <et:desc>Orientation</et:desc>\n  <et:prt>Rotate 90 CW</et:prt>\n  <et:val>6</et:val>\n </IFD0:Orientation>\n <IFD0:Z et:id='x'><et:val>1/2</et:val></IFD0:Z>\n</rdf:Description>\n</rdf:RDF>\n");
    put('xmp_in_plain_xml.xml', "<?xml version='1.0'?>\n<a xmlns:dc='$ns{dc}' xmlns:q='http://q.org/'><dc:title q:b='c'>t</dc:title><q:d>e</q:d></a>");
    # damaged or missing parts around the RDF, and XMP where it shouldn't be
    put('xmp_cdata_before.xmp', "$begin<![CDATA[ a ]]>" . $meta->($text) . $end);
    put('xmp_cdata_before_no_end.xmp', "$begin<![CDATA[ a " . $meta->($text) . $end);
    put('xmp_comment_inside.xmp', "$begin<!-- a > b -->" . $meta->($text) . $end);
    put('xmp_comment_inside_no_end.xmp', "$begin<!-- a > b " . $meta->($text) . $end);
    put('xmp_no_packet.jpg', any_jpeg([ 1, "http://ns.adobe.com/xap/1.0/\0" . $meta->($text) ]));
    put('xmp_in_photoshop.jpg', any_jpeg([ 1, "http://ns.adobe.com/xap/1.0/\0" . $packet->($text) ], [ 13, "Photoshop 3.0\0" . photoshop(0x0424, $packet->($desc->('<dc:format>f</dc:format>'))) ]));
    # lens: make, ID, focal lengths and apertures of the lens, focal length, maximum aperture
    # (without IDs of Nikon that several lenses have, since these are found in random order)
    my @lens = (
        [ 'Canon', 61182, '24/1 105/1 4/1 4/1', '50/1', '4/1', 'RF24-105mm F4 L IS USM' ], [ 'Canon', 137, '70/1 200/1 0/0 0/0', '100/1' ], [ 'Canon', 5000 ], [ 'NIKON CORPORATION', 147, '24/1 70/1 28/10 28/10' ],
        [ 'NIKON CORPORATION', 1, '50/1 50/1 18/10 18/10' ], [ 'PENTAX', 2045, '18/1 55/1', '20/1', '4/1' ], [ 'RICOH', '4 229' ], [ 'SONY', 128, '18/1 200/1 35/10 63/10', '50/1', '4/1' ],
        [ 'SONY', 128, '18/1 200/1 35/10 63/10', '300/1', '2/1' ], [ 'SONY', 33 ], [ 'SIGMA', 145, '18/1 50/1' ], [ 'samsung', 1 ], [ 'LEICA', 16, '50/1 50/1' ], [ 'Leica Camera AG', '16.1' ], [ 'Olympus', 5 ],
    );
    my $n = 0;
    foreach (@lens) {
        my ($make, $id, $info, $focal, $max, $model) = @$_;
        my $attrs = "tiff:Make='$make' aux:LensID='$id'" . ($info ? " aux:LensInfo='$info'" : '') . ($focal ? " exif:FocalLength='$focal'" : '') .
            ($max ? " exif:MaxApertureValue='$max'" : '') . ($model ? " aux:Lens='$model'" : '');
        put('xmp_lens_' . ++$n . '.xmp', $packet->($desc->('', $attrs)));
    }
}

# ---- ICC profiles --------------------------------------------------------------------------

{
    my @header = (cmm => 'appl', version => 0x02100000, class => 'mntr', space => 'RGB ', pcs => 'XYZ ', magic => 'acsp',
        platform => 'APPL', flags => 3, maker => 'none', model => "\0\1\2\3", attr => 0xffffffff, intent => 1, creator => 'zzzz');
    # a profile: tags in the form [ ID, type, data ], or [ ID, data ] for data without a type
    my $profile = sub {
        my ($set, @tags) = @_;
        my %h = (@header, %$set);
        my $table = pack('N', defined $h{num} ? $h{num} : scalar @tags);
        my $pos = 132 + 12 * @tags;
        my $data = '';
        foreach (@tags) {
            my ($id, @val) = @$_;
            my $val = @val > 1 ? "$val[0]\0\0\0\0$val[1]" : $val[0];
            $table .= pack('a4NN', $id, $pos + length $data, defined $val[2] ? $val[2] : length $val);
            $data .= $val . "\0" x (-length($val) % 4);
        }
        my $size = defined $h{size} ? $h{size} : $pos + length $data;
        my $head = pack('Na4Na4a4a4n6a4a4Na4a4N2N', $size, @h{qw(cmm version class space pcs)}, 2020, 1, 2, 3, 4, 5,
            @h{qw(magic platform flags maker model)}, 0, $h{attr}, $h{intent});
        $head .= pack('N3a4', 0xf6d6, 0x10000, 0xd32d, $h{creator}) . ($h{id} || "\0" x 16);
        return $head . "\0" x (128 - length $head) . $table . $data;
    };
    my $fixed = sub { return pack 'N*', map { int($_ * 65536) & 0xffffffff } @_ };
    my $utf16 = sub { return Encode::encode('UTF-16BE', shift) };
    # text in several languages: [ language, text ]
    my $mluc = sub {
        my ($count, $len, @text) = @_;
        my $pos = 16 + 12 * @text;
        my ($table, $data) = ('', '');
        foreach (@text) {
            my $str = $utf16->($$_[1]);
            $table .= pack('a4NN', $$_[0], $$_[2] || length $str, $pos + length $data);
            $data .= $str;
        }
        return pack('NN', $count, $len) . $table . $data;
    };
    # dictionary: [ name, value ]
    my $dict = sub {
        my ($count, $len, @items) = @_;
        my $pos = 16 + $len * @items;
        my ($table, $data) = ('', '');
        foreach (@items) {
            my ($name, $val) = map { $utf16->($_) } @$_;
            my $entry = pack('NNNN', length $name ? $pos + length $data : 0, length $name, length $val ? $pos + length($data) + length $name : 0, length $val);
            $table .= $entry . "\0" x ($len - 16);
            $data .= $name . $val;
        }
        return pack('NN', $count, $len) . $table . $data;
    };
    my @text = ([ 'enUS', 'English' ], [ 'deDE', "Gr\xfcn" ], [ 'FRca', 'autre' ], [ "\0\0\0\0", 'none' ], [ 'e-US', 'invalid' ], [ 'enUS', '' ]);
    my @types = (
        [ 'clro', 'clro', pack('NC*', 3, 2, 0, 255) ], [ 'targ', 'data', "\0\0\0\0some text\0more" ], [ 'calt', 'dtim', pack 'n6', 2020, 1, 2, 13, 4, 5 ],
        [ 'chad', 'sf32', $fixed->(1.5, -1, 0, 0.25) ], [ 'tech', 'sig ', 'CRT ' ], [ 'cprt', 'text', "Copyright\0" ], [ 'desc', 'desc', pack('N/a*', "Name\0x") . "\0" x 78 ],
        [ 'lumi', 'XYZ ', $fixed->(1, 2, 3) ], [ 'wtpt', 'XYZ ', $fixed->(1, 2, 3, 4, 5, 6, 7) ], [ 'rTRC', 'curv', "\0\0\0\0" ],
        [ 'dmnd', 'mluc', $mluc->(6, 12, @text) ], [ 'dmdd', 'uf32', $fixed->(1.5, 65535) ], [ 'vued', 'ui32', pack 'N2', 1, 0xffffffff ],
        [ 'devs', 'ui64', pack 'Q>2', 1, ~0 ], [ 'pseq', 'ui08', "\1\2\xff" ], [ 'meta', 'dict', $dict->(4, 16, [ 'CMF_product', 'x y' ], [ 'my key (1)', "\xe4" ], [ '', 'x' ], [ 'x', '' ]) ],
        [ 'chrm', 'chrm', pack('nn', 3, 1) . $fixed->(0.625, 0.25, 0.25, 0.5, 0.125, 0.0625) ], [ 'meas', 'meas', pack('N', 1) . $fixed->(1, 2, 3) . pack('N3', 1, 0x10000, 2) ],
        [ 'view', 'view', $fixed->(1, 2, 3, 4, 5, 6) . pack('N', 2) ], [ 'clrt', 'clrt', pack('N(a32n3)2', 2, 'Cyan', 1, 2, 3, 'Magenta', 4, 5, 6) ],
        [ 'Zzz1', 'text', 'unknown' ], [ 'VARS', 'text', 'not a tag' ], [ 'cicp', 'cicp', "\1\2\3\4" ],
    );
    put('icc_types.icc', $profile->({}, @types));
    put('icc_v5.icc', $profile->({ version => 0x05100000, id => pack('C16', 1 .. 16), space => 'nc12', class => 'spac', attr => 0, intent => 2 }, @types[0 .. 5]));
    # (data of another type than usual, too short, or damaged)
    put('icc_other_types.icc', $profile->({}, [ 'clro', 'clro', pack('NC*', 30, 2, 0, 255) ], [ 'targ', 'data', "\0\0\0\1binary" ],
        [ 'calt', 'dtim', 'short' ], [ 'tech', 'sig ', 'CR' ], [ 'desc', 'desc', pack('N', 100) . 'Name' ], [ 'lumi', 'XYZ ', $fixed->(1, 2) ],
        [ 'dmnd', 'mluc', "\0\0\0\1" ], [ 'dmdd', 'mluc', $mluc->(1, 8, @text[0, 1]) ], [ 'vued', 'mluc', $mluc->(9, 12, @text[0, 1]) ],
        [ 'cprt', 'mluc', $mluc->(2, 12, $text[1], [ 'itIT', 'long', 90 ]) ], [ 'chad', 'abc' ], [ 'bkpt', '' ], [ 'wtpt', 'XYZ ' ], [ 'gamt', 'XYZ 123' ],
        [ 'chrm', 'text', 'no numbers' ], [ 'view', 'meas', 'other' ], [ 'meas', 'ui32', '1234' ], [ 'clrt', 'mluc', $mluc->(1, 12, $text[0]) ]));
    put('icc_dict_type.icc', $profile->({}, [ 'meta', 'tcid', $dict->(1, 16, [ 'a', 'b' ]) ]));
    put('icc_dict_short.icc', $profile->({}, [ 'meta', 'dict', '123' ]));
    put('icc_dict_record.icc', $profile->({}, [ 'meta', 'dict', $dict->(1, 16, [ 'a', 'b' ]) =~ s/^(....).../$1\0\0\0/sr =~ s/^(.{7})./$1\x0f/sr ]));
    put('icc_dict_cut.icc', $profile->({}, [ 'meta', 'dict', $dict->(9, 20, [ 'a', 'b' ], [ 'c', 'd' ]) ]));
    put('icc_dict_bad.icc', $profile->({}, [ 'meta', 'dict', $dict->(2, 24, [ 'a', 'b' ], [ 'c', 'd' ]) =~ s/^(.{8}.{24}...)./$1\x04/sr ]));
    put('icc_dict_truncated.icc', $profile->({}, [ 'meta', 'dict', pack('NN', 9, 16) . "\0" x 32 ]));
    put('icc_dict_names.icc', $profile->({}, [ 'meta', 'dict', $dict->(9, 16, map { [ $_, 'value' ] } 'NOTES', 'GROUPS', 'PROCESS_PROC', '+', 'a  b', "a\n b", ' x', 'TABLE_NAME', 'a.b-c_d') ]));
    put('icc_offset.icc', $profile->({ num => 24 }, @types));
    put('icc_no_tags.icc', $profile->({ num => 0 }, $types[0]));
    put('icc_many_tags.icc', $profile->({ num => 256 }, $types[0]));
    put('icc_bad_length.icc', $profile->({ size => 200 }, @types));
    put("icc_length_$_.icc", $profile->({ size => $_ }, @types)) foreach 127, 128, 131, 132, 0x80000000, 5000;
    # in an image, where the length isn't checked before
    my %bad = (short => $profile->({ size => 5000 }, @types), long => $profile->({}, @types[0 .. 3]) . 'more', tiny => "\0\0\0", empty => $profile->({ size => 100 }));
    put("icc_$_.jpg", any_jpeg([ 2, "ICC_PROFILE\0\1\1$bad{$_}" ])) foreach sort keys %bad;
    put('icc_two.jpg', any_jpeg(map { [ 2, "ICC_PROFILE\0\1\1$_" ] } $profile->({}, @types[5, 6]), $profile->({}, @types[0 .. 4])));
}

# ---- Photoshop documents -------------------------------------------------------------------

{
    # Pascal string, padded to a multiple of some bytes
    my $pascal = sub { my ($s, $n) = @_; $s = pack 'C/a*', $s; return $s . "\0" x (-length($s) % ($n || 1)) };
    my $utf16 = sub { return Encode::encode('UTF-16BE', shift) };
    # resource of a layer or of the document: name, data, and changes
    my $res = sub {
        my ($name, $data, %set) = @_;
        my $size = defined $set{size} ? $set{size} : length $data;
        my $head = ($set{type} || '8BIM') . $name . ($set{long} ? pack('Q>', $size) : pack('N', $size));
        $head = join '', map { scalar reverse } unpack '(a4)*', $head if $set{little};
        return $head . $data . "\0" x (-length($data) % 4);
    };
    my $layer = sub {
        my ($name, $more, %set) = @_;
        my $info = pack('N/a* N/a*', $set{mask} || '', $set{ranges} || '') . $pascal->($name, 4) . $more;
        return pack('N4n', 1, 2, 30, 40, 2) . "\0" x ($set{big} ? 20 : 12) . ($set{type} || '8BIM') . 'mul ' .
            "\xc0\0\x02\0" . pack('N/a*', $info);
    };
    my $layers = sub { my $n = shift; return pack('n', $n & 0xffff) . join '', @_ };
    my $luni = sub { my $s = $utf16->(shift); return $res->('luni', pack('N', length($s) / 2) . $s) };
    my @layers = (
        $layer->('Background', $luni->("Hintergr\xfcnd") . $res->('lyid', pack 'N', 1)),
        $layer->('two', $res->('lsct', pack 'N', 1) . $res->('Zzzz', '12345'), mask => 'mask', ranges => 'xx'),
        $layer->('and a third', $res->('shmd', 'abcde') . $luni->('third') . $res->('lsct', pack 'N', 2), type => 'MIB8'),
    );
    # note: type, author, name, date, and text
    my $note = sub {
        my ($type, $author, $name, $date, $text, $size) = @_;
        my $data = $type . pack('nn', 256, 1) . pack('N8', 1, -2 & 0xffffffff, 30, 40, 5, 6, 7, 8) . "\0" x 10;
        $data .= $pascal->($_, 2) foreach $author, $name, $date;
        $data .= pack('N', length($text) + 12) . 'txtC' . pack('N/a*', $text) if defined $text;
        return pack('N', $size || length($data) + 4) . $data;
    };
    my @notes = (
        $note->('txtA', 'Me', 'Note', "D:20240203040506-05'00'", "First line\rsecond"),
        $note->('txtA', "\xc4nne", '', '', "\xfe\xff" . $utf16->("\x{fc}ber \x{1f600}")),
        $note->('sndA', 'x', 'y', 'z'), $note->('abcd', '', '', '', ''),
    );
    my $anno = sub { my $n = shift; return $res->('Anno', pack('nnN', 2, 1, $n) . join '', @_) };
    my $doc = sub {
        my %set = @_;
        my $size = $set{big} ? 'Q>' : 'N';
        my $info = $set{layers};
        my $data = '8BPS' . pack('nx6nNNnn', $set{big} ? 2 : 1, 3, 20, 30, 8, 3) . pack('N/a* N/a*', '', $set{res} || '');
        return $data . pack($size, 0) . "\0\1" unless defined $info;
        $info .= "\0" if length($info) & 1;
        my $all = pack($size, defined $set{size} ? $set{size} : length $info) . $info . pack('N/a*', $set{mask} || '') . ($set{more} || '');
        return $data . pack($size, length $all) . $all . "\0\1";
    };
    my $three = $layers->(3, @layers);
    put('psd_layers.psd', $doc->(layers => $three, mask => 'mask', more => $res->('Patt', 'abcde') . $anno->(4, @notes)));
    put('psd_layers_negative.psd', $doc->(layers => $layers->(-3, @layers), more => $anno->(2, @notes)));
    put('psd_layers_missing.psd', $doc->(layers => $layers->(9, @layers), more => $anno->(9, @notes)));
    put('psd_layers_big.psb', $doc->(big => 1, layers => $layers->(1, $layer->('big', $luni->('big'), big => 1)),
        more => $res->('FXid', 'abc', long => 1) . $anno->(4, @notes)));
    # (the layers are in a resource if there are none where they should be)
    my $lr16 = sub { return $res->(shift, $three, @_) };
    put('psd_lr16.psd', $doc->(layers => '', more => $lr16->('Lr16')));
    put('psd_mt16_lr16.psd', $doc->(layers => '', more => $res->('Mt16', '') . $lr16->('Lr16')));
    put('psd_mt16_lr32.psd', $doc->(layers => '', more => $res->('Mt16', '') . $lr16->('Lr32') . $anno->(4, @notes)));
    put('psd_lr32.psd', $doc->(layers => '', more => $lr16->('Lr32')));
    my $big = $layers->(1, $layer->('sixteen', '', big => 1));
    put('psd_lr16.psb', $doc->(big => 1, layers => '', more => $res->('Lr16', $big, long => 1)));
    put('psd_mt16_lr16.psb', $doc->(big => 1, layers => '', more => $res->('Mt16', '', long => 1) . $res->('Lr16', $big, long => 1)));
    put('psd_size_huge.psb', $doc->(big => 1, layers => $big, size => ~0));
    put('psd_little.psd', $doc->(layers => $three, more => $res->('Patt', 'abcd', little => 1) . $anno->(1, @notes)));
    put('psd_bad_type.psd', $doc->(layers => $three, more => $res->('Patt', 'abcd', type => 'M6B8', little => 0)));
    put('psd_bad_annotation.psd', $doc->(layers => $three, more => $anno->(2, $note->('txtA', 'me', '', '', 'text', 53), $notes[0])));
    put('psd_bad_annotations.psd', $doc->(layers => $three, more => $res->('Anno', "\0\3\0\1\0\0\0\0")));
    put('psd_cut_strings.psd', $doc->(layers => $three, more => $anno->(2, $note->('txtA', 'long name' x 9, 'x', 'y', 'z', 60), $notes[1])));
    # image resources of all kinds
    my $url = $utf16->('http://x.org/');
    my $all = join '', map { photoshop(@$_) } [ 0x041b, pack('N', length($url) / 2) . $url ], [ 0x041b, 'ab' ], [ 0x041b, "\0\0\0\x09ab" ],
        [ 0x041e, pack('N', 3) . join '', map { pack('NNN', 1, 2, length($url) / 2) . $url } 1, 2 ],
        [ 0x0bb7, "\4clip" ], [ 0x07d0, "\0" x 26 . "\0\6" . "\0" x 24 ], [ 0x0404, iptc() ], [ 0x0425, "\1" x 16 ], [ 0x0424, xmp() ],
        [ 0x0422, tiff('MM') ], [ 0x040a, "\1" ], [ 0x0421, pack('NCN', 1, 1, 2) . "\0a\0b" . pack('N', 2) . "\0c\0d" . pack('N', 1) ],
        [ 0x0435, "\0\0\0\1" . "\2" x 13 ], [ 0x03ee, "\5Alpha\5Beta" ], [ 0x03ee, "\5\xc4lpha\4Beta" ], [ 0x7fff, 'zz' ];
    my $named = "8BIM\x03\xed" . $pascal->('name', 2) . pack('N/a*', pack 'NnnNnn', 72 << 16, 1, 1, 72 << 16, 1, 1);
    my $others = join '', map { "$_\x04\x0a\0\0" . pack('N/a*', "\1") . "\0" } qw(PHUT DCSR AgHg MeSa);
    put('psd_resources.psd', $doc->(res => $all . $named . $others, layers => $three));
    put('psd_resources_short.psd', $doc->(res => join '', map { photoshop($_, 'x') } 0x041b, 0x041e, 0x03ed, 0x0404, 0x0424, 0x0422, 0x0421, 0x0425));
    put('psd_resources_bad_type.psd', $doc->(res => $all . "8B\x01-\0\1\0\0\0\0\0\0\0"));
    put('psd_resources_bad_name.psd', $doc->(res => $named . "8BIM\4\4\xff\0\0\0\0\0\0"));
    put('psd_resources_bad_size.psd', $doc->(res => $named . "8BIM\4\4\0\0\0\1\0\0\0"));
    my $whole = $doc->(res => photoshop(0x0404, iptc()) . $named . photoshop(0x0424, xmp()), layers => $three);
    put_cut('psd_whole.psd', $whole, 27, 32, 34, 44, 47, 52, 90, 105, 130, 150, 400);
    # trailers: with a wrong position, without entries, and one that starts in the resources
    put('psd_trailer.psd', $whole . 'more' . 'AXS!' . pack('n4', 256, 0, 0, 0) . 'AXS!' . pack('NN', 4 + length $whole, 0));
    put('psd_trailer_bad.psd', "${whole}moreAXS!" . pack('NN', 1, 0));
    my $over = $doc->(res => photoshop(0x7ffe, 'AXS!' . pack('n4', 256, 0, 0, 0)), layers => $three);
    put('psd_trailer_early.psd', $over . 'AXS!' . pack('NN', index($over, 'AXS!'), 0));
    # the same resources in a tag of a TIFF image
    my %data = (
        layers => 'Block', big => 'V0002', little => 'Block', bad_type => 'Block', cut => 'Block', short => 'V0002', long => 'Block', bad_head => 'Bloc',
    );
    my %more = (
        layers => $res->('Layr', $three) . $res->('Patt', 'abc') . $res->('Lr16', $three) . $res->('Mt16', '') . $anno->(1, @notes),
        big => $res->('Layr', $big, long => 1), little => $res->('Layr', $three, little => 1), bad_type => $res->('Patt', 'x', type => 'M6B8') . 'more',
        cut => $res->('Layr', $three, size => 5000), short => '8BIMLayr' . "\0" x 5, bad_head => "\0" . $res->('Layr', $three),
        long => $res->('Patt', 'abcd', type => '8B64', long => 1) . $res->('Layr', $three, type => '8B64', long => 1),
    );
    foreach (sort keys %data) {
        my @tag = (0x935c => [ 7, "Adobe Photoshop Document Data $data{$_}\0$more{$_}" ]);
        put("tiff_photoshop_$_.tif", any_tiff('MM', 'x' x 100, [ image_tags(@tag) ]));
        # (from memory)
        put("exif_photoshop_$_.jpg", any_jpeg([ 1, "Exif\0\0" . any_tiff('MM', '', [ [ $tag[0], @{$tag[1]} ] ]) ])) if /^[lb]/;
    }
    # (not where it should be)
    put('photoshop_app1.jpg', any_jpeg([ 13, "Photoshop 3.0\0" . photoshop(0x0404, iptc()) ], [ 1, "Exif\0\0" .
        any_tiff('MM', '', [ [ 0x8649, 1, photoshop(0x040a, "\1") . photoshop(0x0404, iptc()) ] ]) ]));
}

# ---- IPTC ----------------------------------------------------------------------------------

{
    # an entry: record, tag, data and length (or number of bytes of the length)
    my $entry = sub { my ($rec, $tag, $data, $len) = @_; return pack('CCCn', 0x1c, $rec, $tag, defined $len ? $len : length $data) . $data };
    my $long = sub { my ($rec, $tag, $data, $n) = @_; return pack('CCCn', 0x1c, $rec, $tag, 0x8000 | $n) . substr(pack('Q>', length $data), 8 - $n) . $data };
    my $name = $entry->(2, 5, "caf\xe9");
    my $picture = pack('nNA8n', 5, 7, '20200102', 9);
    my %iptc = (
        charset_none => $name, charset_empty => $entry->(1, 90, '') . $name, charset_late => $name . $entry->(1, 90, "\e%G") . $name,
        charset_utf8 => $entry->(1, 90, "\e%G") . $name . $entry->(2, 25, "caf\xc3\xa9"), charset_latin => $entry->(1, 90, "\e.A") . $name,
        charset_unsupported => $entry->(1, 90, "\e%A") . $entry->(2, 25, 'plain') . $name x 2, charset_unknown => $entry->(1, 90, "\e(B\e)A") . $name . $entry->(2, 25, "\x0ee\x0f"),
        charset_shift => $entry->(1, 90, "\e(B\e)A") . $entry->(2, 5, "caf\x0ee\x0f\xe9") . $entry->(2, 25, "caf\xe9\x14") . $entry->(2, 25, "\e(A\xe9") . $entry->(2, 25, "\x15"),
        extended => $long->(2, 120, 'caption', 4) . $long->(2, 5, 'name', 1) . $long->(2, 25, 'k', 8) . $long->(2, 80, '', 0) . $entry->(2, 90, 'c'),
        extended_9 => $name . $entry->(2, 25, "\0" x 8 . "\1x", 0x8009), extended_cut => $name . $entry->(2, 25, "\0\0", 0x8004), extended_huge => $name . $entry->(2, 25, "\xff" x 8 . 'x', 0x8008),
        extended_too_long => $name . $entry->(2, 25, "\1\0x", 0x8002), too_long => $name . $entry->(2, 25, 'abc', 100), marker => "$name\x1d\2\5\0\1b" . $entry->(2, 25, 'c'),
        zeros => $name . "\0" x 7, one_zero => "$name\0", cut => "$name\x1c\2\5\0", empty => '', short => "\x1c\2\5", no_zeros => "$name\0\0\0\1",
        order => $name . $entry->(1, 0, "\0\4") . $entry->(3, 0, "\0\4") . $entry->(2, 25, 'b'),
        records => join('', map { $entry->($_, 0, "\0\4") . $entry->($_, 10, 'data') . $entry->($_, 5, 'x') } 0 .. 10, 240, 241, 255),
        several => $name x 2 . $entry->(2, 25, 'k') x 2 . $entry->(2, 110, 'credit') x 2 . $entry->(2, 0, "\0\2") x 2,
        numbers => join('', map { $entry->(2, 0, "\1" x $_) . $entry->(2, 200, "\2" x $_) . $entry->(2, 10, $_ x $_) } 0 .. 4, 8, 9),
        texts => join('', map { $entry->(2, $_, "20200102\0\0") . $entry->(2, $_, '1') . $entry->(2, $_, "120000+0100 \0") . $entry->(2, $_, '') } 30, 35, 55, 60, 62, 63, 5, 26, 100, 101, 130, 131, 150, 183, 185),
        pictures => join('', map { $entry->(3, 10, $_) } $picture, "\0" x 16, 'short', "$picture more", pack('nNA8n', 99, 7, '2020', 9)),
        news => join('', map { my $tag = $_; map { $entry->(3, $tag, $_) } "\1", "\0\2", '3A' } 20, 55, 60, 64, 65, 66, 70, 80, 84, 85, 86, 90, 100, 110, 120, 130, 140, 150),
    );
    put("iptc_$_.jpg", any_jpeg([ 13, "Photoshop 3.0\0" . photoshop(0x0404, $iptc{$_}) ])) foreach sort keys %iptc;
    # integers in a TIFF file, whose bytes may be in the wrong order
    my $four = sub { my ($data) = @_; return $data . "\0" x (-length($data) % 4) };
    put("iptc_$$_[0].tif", any_tiff($$_[1], 'x' x 100, [ image_tags(0x83bb => [ 4, unpack 'N*', $four->($$_[2]) ]) ])) foreach
        [ swapped => 'II', iptc() ], [ integers => 'MM', iptc() ], [ swapped_extended => 'II', $iptc{extended} ], [ swapped_order => 'II', $iptc{order} ];
}

# ---- trailers of JPEG images ---------------------------------------------------------------

{
    my $image = any_jpeg();
    my $vivo_end = "\xff\xff\xff\xff\x1b*9HWfu\x84\x93\xa2\xb1";
    put('Trailer_vivo.jpg', $image . "streamdata\xff\xd8\xff123\xff\xd9streaminfo__vivo{\"a\":{\"b\":1}}\0.." . $vivo_end);
    put('Trailer_vivo_json.jpg', $image . '??vivo{"a":2}' . "\0$vivo_end");
    put('Trailer_vivo_open.jpg', $image . 'streamdata' . "\xff\xd8\xff123vivo{\"a\":2}$vivo_end");
    my $one_plus = sub {
        my ($json, @data) = @_;
        my $size = 0;
        my @list = map { $size += length $$_[1]; sprintf '{"name":"%s","length":%d,"offset":%d,"version":1}', $$_[0], length $$_[1], $size } reverse @data;
        $json = '[' . join(',', reverse @list) . ']' unless defined $json;
        return join('', map $$_[1], @data) . "$json\0jxrs" . pack 'V', 9 + length $json;
    };
    my @items = ([ 'watermark.device', '{"text":"OnePlus 12"}' ], [ 'private.emptyspace', "\0" x 10 ], [ 'other', 'xyz' ]);
    put('Trailer_oneplus.jpg', $image . $one_plus->(undef, @items));
    put('Trailer_oneplus_bad.jpg', $image . $one_plus->('{"a":'));
    put('Trailer_oneplus_object.jpg', $image . $one_plus->('{"name":"x"}'));
    put('Trailer_both.jpg', $image . $one_plus->(undef, @items) . '...' . '??vivo{"a":2}' . "\0$vivo_end");
    # items of Google cameras are described in XMP, in one of two ways
    my $google = sub {
        my ($name, $trailer, @items) = @_;
        my $uri = $name =~ /device/;
        my $ns = 'http://ns.google.com/photos/' . ($uri ? 'dd/' : '') . '1.0';
        my ($start, $end) = $uri ? ("<Device:Container rdf:parseType='Resource'>", '</Device:Container>') : ('', '');
        my $xmp = "<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description rdf:about='' " .
            "xmlns:Device='$ns/device/' xmlns:Container='$ns/container/' xmlns:Item='$ns/" . ($uri ? '' : 'container/') . "item/'>$start<Container:Directory><rdf:Seq>" .
            join('', map { "<rdf:li rdf:parseType='Resource'><Container:Item " . join(' ', map "Item:$$_[0]='$$_[1]'", @$_) . '/></rdf:li>' } @items) .
            "</rdf:Seq></Container:Directory>$end</rdf:Description></rdf:RDF></x:xmpmeta>";
        $xmp =~ s/Item:Semantic/Item:DataURI/g if $uri;
        put("Trailer_google_$name.jpg", any_jpeg([ 1, "http://ns.adobe.com/xap/1.0/\0$xmp" ]) . $trailer);
    };
    my ($jpg, $mp4) = ("\xff\xd8\xff\xdb" . 'j' x 40, "\0\0\0\x18ftypmp42" . 'm' x 50);
    my $item = sub { my @i = ([ Semantic => $_[0] ], [ Mime => $_[1] ]); push @i, [ Length => $_[2] ] if defined $_[2]; push @i, [ Padding => $_[3] ] if defined $_[3]; return \@i };
    my @map = ('GainMap', 'image/jpeg', length $jpg);
    my @video = ('MotionPhoto', 'video/mp4', length $mp4);
    my @first = ('Primary', 'image/jpeg');
    $google->('items', $jpg . $mp4, $item->(@first), $item->(@map), $item->(@video));
    $google->('device', $jpg . $mp4, $item->(@first), $item->(@map), $item->(@video));
    $google->('padding', "$jpg..$mp4", $item->(@first, 0, 0), $item->(@map, 2), $item->(@video, 0));
    $google->('unknown_start', "????$jpg$mp4", $item->(@first), $item->(@map), $item->('my-video', @video[1, 2]));
    $google->('unknown_type', $jpg . $mp4, $item->(@first), $item->(@map), $item->('Other', 'image/x', 10));
    $google->('short', $jpg . substr($mp4, 0, 30), $item->(@first), $item->(@map), $item->(@video));
    $google->('no_length', $jpg . $mp4, $item->(@first), $item->(@map[0, 1]), $item->(@video[0, 1]));
    $google->('vivo', $jpg . $mp4 . 'vivo{"a":2}' . "\0$vivo_end", $item->(@first), $item->(@map), $item->(@video));
    # AFCP and others after each other
    my $afcp = image('AFCP.jpg');
    put('Trailer_unknown.jpg', $image . 'unknown data');
    put('Trailer_zeros.jpg', $image . "\0" x 100);
    put('Trailer_afcp_moved.jpg', $image . substr($afcp, index($afcp, "\xff\xd9") + 2));
    put('Trailer_afcp_cut.jpg', substr($afcp, 0, -10) . substr($afcp, -5));
    my $mechanic = image('PhotoMechanic.jpg') =~ /\xff\xd9(.*)$/s ? $1 : '';
    my $station = image('FotoStation.jpg') =~ /\xff\xd9(.*)$/s ? $1 : '';
    put('Trailer_many.jpg', $image . $mechanic . $station . substr($afcp, index($afcp, "\xff\xd9") + 2) . $one_plus->(undef, @items));
    put('Trailer_many_unknown.jpg', $image . $mechanic . 'unknown' . $station . "\0\0");
    put('Trailer_mechanic_size.jpg', $image . pack('N', 5000) . 'cbipcbbl');
    put('Trailer_station_size.jpg', $image . pack('nNN', 2, 5000, 0xa1b2c3d4));
}

# ---- attributes of macOS -------------------------------------------------------------------

{
    my $attributes = sub {
        my @items = @_;
        my $size = 70;
        $size += (11 + length($$_[0]) + 1 + 3) & ~3 foreach @items;
        my ($entries, $values) = ('', '');
        foreach (@items) {
            my $entry = pack('NNnCa*x', 38 + $size + length $values, length $$_[1], 0, 1 + length $$_[0], $$_[0]);
            $entries .= $entry . "\0" x (-length($entry) & 3);
            $values .= $$_[1];
        }
        return "\0" x 34 . 'ATTR' . "\0" x 28 . pack('N', scalar @items) . $entries . $values;
    };
    my $sidecar = sub {
        my ($version, @records) = @_;
        my $pos = 26 + 12 * @records;
        my $head = "\0\5\x16\7\0" . pack('Cna16n', $version, 0, 'Mac OS X        ', scalar @records);
        foreach (@records) { $head .= pack 'NNN', $$_[0], $pos, length $$_[1]; $pos += length $$_[1] }
        return $head . join '', map $$_[1], @records;
    };
    my $list = 'bplist00' . "\xa2\1\2" . "\x53abc" . "\x52de" . pack('C*', 8, 11, 15) . "\0" x 6 . pack('CCx4Nx4Nx4N', 1, 1, 3, 0, 18);
    my $block = $attributes->([ 'com.apple.quarantine', '0083;5f3b1234;Safari;A-B' ], [ 'com.apple.metadata:kMDItemWhereFroms', $list ], [ 'com.apple.metadata:_kMDItemUserTags', $list ],
        [ 'com.apple.metadata:kMDLabel_ab12', 'x' ], [ 'com.apple.lastuseddate#PS', pack 'VVVV', 1600000000, 0, 5, 0 ], [ 'com.apple.FinderInfo', "\0" x 9 . "\x0c" . "\0" x 22 ], [ 'my.attr_name:x', "v\0" ],
        [ 'com.apple.metadata:com_apple_backup_excludeItem', 'com.apple.backupd' ], [ 'long', 'y' x 300 ], [ 'com.apple.metadata:kMDItemDownloadedDate', 'bplist00bad' ], [ 'empty', '' ]);
    put_cut('MacOS_all.macos', $sidecar->(2, [ 9, $block ], [ 2, 'resource fork' ], [ 77, 'unknown' ]), 20, 30, 100, 200);
    put('MacOS_version.macos', $sidecar->(3, [ 9, $block ]));
    put('MacOS_attr_header.macos', $sidecar->(2, [ 9, "\0" x 80 ]));
    put('MacOS_attr_cut.macos', $sidecar->(2, [ 9, substr($block, 0, 300) ]));
    put('MacOS_attr_offset.macos', $sidecar->(2, [ 9, substr($block, 0, 70) . "\xff\xff" . substr($block, 72) ]));
    put('MacOS_quarantine.macos', $sidecar->(2, [ 9, $attributes->([ 'com.apple.quarantine', "0083;5f3b\xfe;Safari;\xe9" ]) ]));
    # (an offset in front of the block counts from its end)
    put('MacOS_attr_before.macos', $sidecar->(2, [ 9, substr($block, 0, 70) . pack('N', 5) . substr($block, 74) ]));
    put('MacOS_size.macos', "\0\5\x16\7\0\2\0\0Mac OS X        " . pack('nNNN', 1, 9, 38, 200000000));
}

# ---- validation ----------------------------------------------------------------------------

{
    my $exif = sub { [ 1, "Exif\0\0" . any_tiff(@_) ] };
    my @ok = ([ 0x9000, 7, '0232' ], [ 0x9101, 7, "\1\2\3\0" ], [ 0xa001, 3, 1 ], [ 0xa002, 4, 16 ], [ 0xa003, 4, 16 ]);
    my $dirs = sub {
        my ($ifd0, $exif_ifd, $gps, @more) = @_;
        my @dir = (@$ifd0, $exif_ifd ? [ 0x8769, 'ifd', $exif_ifd ] : (), $gps ? [ 0x8825, 'ifd', $gps ] : ());
        return $exif->('II', '', [ sort { $$a[0] <=> $$b[0] } @dir ], @more);
    };
    my @thumb = ([ 0x103, 3, 6 ], [ 0x11a, 5, 72, 1 ], [ 0x11b, 5, 72, 1 ], [ 0x128, 3, 2 ], [ 0x201, 4, 8 ], [ 0x202, 4, 50 ]);
    put('Valid_ok.jpg', any_jpeg($dirs->([ [ 0x10f, 2, "Maker\0" ], [ 0x213, 3, 1 ] ], \@ok)));
    put('Valid_missing.jpg', any_jpeg($dirs->([ [ 0x10f, 2, "Maker\0" ] ], [ [ 0x829a, 5, 1, 100 ] ], [ [ 1, 2, "N\0" ], [ 2, 5, 1, 1, 2, 1, 3, 1 ] ], [ [ 0x103, 3, 1 ] ])));
    put('Valid_not_allowed.jpg', any_jpeg($dirs->([ image_tags() ], \@ok, undef, [ image_tags(0x201 => [ 4, 8 ], 0x202 => [ 4, 50 ]) ])));
    put('Valid_values.jpg', any_jpeg($dirs->([ [ 0x112, 3, 77 ], [ 0x128, 3, 9 ], [ 0x213, 3, 3 ], [ 0x132, 2, "2020:13:02 03:04:05\0" ] ],
        [ [ 0x8822, 3, 99 ], [ 0x9000, 7, '02a0' ], [ 0x9003, 2, "2020:01:32 24:60:61\0" ], [ 0x9004, 2, "    :  :     :  :  \0" ], [ 0x9010, 2, "+15:60\0" ],
          [ 0x9207, 3, 7 ], [ 0xa001, 3, 5 ], [ 0xa002, 4, 16 ], [ 0xa003, 4, 16 ] ],
        [ [ 0, 1, "\2\3\0\0" ], [ 1, 2, "X\0" ], [ 0x1b, 7, "ASCII\0\0\0OTHER" ], [ 0x1d, 2, "2020:01:33\0" ] ])));
    put('Valid_dates.jpg', any_jpeg($dirs->([ [ 0x132, 2, "2020-01-02 03:04:05\0" ] ], [ [ 0x9000, 7, '0221' ], [ 0x9003, 2, "2020:01:02 03:04:05Z\0" ],
        [ 0x9004, 2, "                   \0" ], @ok[1 .. 4] ])));
    put('Valid_versions.jpg', any_jpeg($dirs->([ [ 0x10f, 2, "Maker\0" ] ], [ [ 0x8830, 3, 2 ], [ 0x9000, 7, '0210' ], [ 0x9010, 2, "+01:00\0" ], @ok[1 .. 4], [ 0xa401, 3, 0 ],
        [ 0xa434, 2, "Lens\0" ], [ 0xa460, 3, 2 ] ], [ [ 0, 1, "\2\0\0\0" ], [ 0x1b, 7, "ASCII\0\0\0GPS" ], [ 0x1e, 3, 0 ], [ 0x1f, 5, 1, 1 ] ])));
    put('Valid_formats.jpg', any_jpeg($dirs->([ [ 0x10f, 7, "Maker\0" ], [ 0x112, 4, 1 ], [ 0x11a, 10, 72, 1 ], [ 0x9003, 2, "2020:01:02 03:04:05\0" ] ],
        [ [ 0x10e, 2, "Wrong IFD\0" ], [ 0x829a, 10, 1, 100 ], [ 0x829d, 3, 5 ], @ok[0, 1, 2], [ 0xa002, 2, "16\0" ], [ 0xa003, 9, 16 ], [ 0xa005, 'ifd', [ [ 1, 7, "R98\0" ], [ 2, 2, "0100" ] ] ] ],
        [ [ 0, 7, "\2\3\0\0" ], [ 2, 3, 1, 2, 3 ], [ 5, 3, 0 ] ])));
    put('Valid_counts.jpg', any_jpeg($dirs->([ [ 0x112, 3, 1, 1 ], [ 0x213, 3, 1, 1 ] ], [ [ 0x8827, 3, 100, 200 ], [ 0x9000, 7, '02320' ], [ 0x9101, 7, "\1\2\3" ], [ 0x9214, 3, 1, 2 ],
        @ok[2 .. 4], [ 0xa432, 5, 1, 1 ] ], [ [ 0, 1, "\2\3\0" ], [ 2, 5, 1, 1, 2, 1 ], [ 7, 5, 1, 1 ] ])));
    put('Valid_order.jpg', any_jpeg($exif->('MM', '', [ [ 0x110, 2, "Model\0" ], [ 0x10f, 2, "Maker\0" ], [ 0x10f, 2, "Again\0" ], [ 0x8769, 'ifd', [ @ok[4, 3, 2, 1, 0] ] ] ])));
    put('Valid_unknown.jpg', any_jpeg($dirs->([ [ 0x10f, 2, "Maker\0" ], [ 0x9999, 3, 1 ], [ 0xfe00, 3, 1 ] ], [ @ok, [ 0xc000, 3, 5 ], [ 0xfde8, 2, "text\0" ] ],
        [ [ 0, 1, "\2\3\0\0" ], [ 0x55, 3, 1 ] ])));
    # tags of other directories
    my @other = ([ 0xfe, 4, 0 ], [ 0x107, 3, 1 ], [ 0x11e, 5, 1, 1 ], [ 0x120, 4, 1 ], [ 0x140, 3, 1, 2, 3 ], [ 0x828e, 1, "\1\2\0\1" ], [ 0x830e, 12, 1, 2, 3 ],
        [ 0x9c9b, 1, "a\0\0\0" ], [ 0xc615, 2, "Camera\0" ], [ 0xc640, 3, 1 ], [ 0xcd49, 11, 1.5 ]);
    put('Valid_other_ifd.jpg', any_jpeg($dirs->([ [ 0x10f, 2, "Maker\0" ], [ 0x829a, 5, 1, 100 ], [ 0x1001, 3, 16 ], [ 0xa002, 3, 16 ] ], [ sort { $$a[0] <=> $$b[0] } @ok, @other ])));
    put('Valid_undef.jpg', any_jpeg($dirs->([ [ 0x11a, 5, 0, 0 ], [ 0x11b, 5, 1, 0 ] ], [ [ 0x829a, 5, 0, 0 ], @ok ], [ [ 0, 1, "\2\3\0\0" ], [ 6, 5, 0, 0 ] ])));
    my $n = 0;
    foreach ([ 0, 50 ], [ 8, 0 ], [ 5000, 50 ], [ 0xffffffff, 1 ], [ 100, 5000 ], [ 8, 50 ]) {
        put('Valid_thumb' . $n++ . '.jpg', any_jpeg($dirs->([ [ 0x10f, 2, "Maker\0" ] ], \@ok, undef, [ @thumb[0 .. 3], [ 0x201, 4, $$_[0] ], [ 0x202, 4, $$_[1] ] ])));
    }
    put('Valid_thumb_offset.jpg', any_jpeg($dirs->([ [ 0x10f, 2, "Maker\0" ] ], \@ok, undef, [ @thumb[0 .. 4] ])));
    put('Valid_thumb_size.jpg', any_jpeg($dirs->([ [ 0x10f, 2, "Maker\0" ] ], \@ok, undef, [ @thumb[0 .. 3, 5] ])));
    # TIFF files
    my $data = 'x' x 100;
    my $tiff = sub { any_tiff('MM', $data, [ image_tags(@_) ]) };
    put('Valid_ok.tif', $tiff->());
    put('Valid_wrong_ext.jpg', $tiff->());
    put('Valid_wrong_ext.unknown', $tiff->());
    put('Valid_wrong_ext.png', any_jpeg($dirs->([ [ 0x10f, 2, "Maker\0" ] ], \@ok)));
    $n = 0;
    foreach ({ 0x111 => 0, 0x11a => 0 }, { 0x111 => [ 4, 8, 58 ], 0x117 => [ 4, 50, 50 ], 0x116 => [ 3, 5 ] }, { 0x111 => [ 4, 8, 58 ] }, { 0x111 => [ 4, 5000 ] }, { 0x117 => [ 4, 5000 ] },
        { 0x111 => [ 4, 0 ] }, { 0x117 => [ 4, 0 ] }, { 0x111 => [ 4, 0xffffffff ] }, { 0x117 => 0 }, { 0x103 => [ 3, 2 ] }, { 0x103 => [ 3, 2 ], 0x102 => 0 }, { 0x103 => [ 3, 7 ] },
        { 0x106 => [ 3, 2 ] }, { 0x106 => [ 3, 2 ], 0x115 => [ 3, 4 ], 0x152 => [ 3, 0 ], 0x102 => [ 3, 8, 8, 8, 8 ] }, { 0x106 => [ 3, 5 ], 0x115 => [ 3, 4 ] }, { 0x106 => [ 3, 8 ] },
        { 0x106 => [ 3, 3 ] }, { 0x106 => [ 3, 3 ], 0x140 => [ 3, (1) x 768 ] }, { 0x106 => [ 3, 3 ], 0x140 => [ 3, (1) x 48 ], 0x102 => [ 3, 4 ] }, { 0x140 => [ 3, (1) x 768 ] },
        { 0x201 => [ 4, 8 ], 0x202 => [ 4, 50 ] }, { 0x128 => [ 3, 5 ] }, { 0x116 => 0 }, { 0x142 => [ 3, 16 ], 0x143 => [ 3, 16 ], 0x144 => [ 4, 8 ], 0x145 => [ 4, 100 ], 0x111 => 0, 0x117 => 0 },
        { 0x8769 => [ 'ifd', [ [ 0x9000, 7, '0230' ], [ 0x9101, 7, "\1\2\3\0" ], [ 0xa002, 4, 10 ] ] ] }, { 0xc612 => [ 1, "\1\4\0\0" ], 0xc614 => [ 2, "Camera\0" ], 0xc640 => [ 3, 1 ], 0xc621 => [ 5, 1, 1 ] },
        { 0xa102 => [ 3, 1 ], 0xa101 => [ 3, 2 ] }, { 0x106 => [ 3, 3 ], 0x140 => [ 3, (1) x 30 ] }, { 0x1001 => [ 3, 5 ], 0xa003 => [ 3, 9 ], 0x9000 => [ 7, '0230' ] },
        { 0x14a => [ 'ifd', [ image_tags(0x111 => [ 4, 9000 ]) ], [ image_tags() ] ] }, { 0x8825 => [ 'ifd', [ [ 0, 1, "\2\3\0\0" ] ] ], 0x9c9b => [ 1, "a\0b\0\0\0" ], 0x2bc => [ 7, xmp() ] })
    {
        put('Valid_tiff' . $n++ . '.tif', $tiff->(%$_));
    }
    # dates in XMP, and values that are checked by the definitions
    my $dates = xmp() =~ s{</rdf:Description>}{join('', map { "<xmp:$$_[0]>$$_[1]</xmp:$$_[0]>\n" } [ CreateDate => '2020-13-02T03:04:05' ],
        [ ModifyDate => '2020-01-02T03:04:05.123+15:00' ], [ MetadataDate => 'not a date' ]) . '</rdf:Description>'}er;
    put('Valid_xmp.jpg', any_jpeg([ 1, "http://ns.adobe.com/xap/1.0/\0$dates" ]));
    put('Valid_gps_dates.jpg', any_jpeg($dirs->([ [ 0x10f, 2, "Maker\0" ] ], \@ok, [ [ 0, 1, "\2\3\0\0" ], [ 7, 5, 25, 1, 61, 1, 5, 1 ], [ 0x1d, 2, "2020:1:3\0" ] ])));
}
