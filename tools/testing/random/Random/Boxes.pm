# SPDX-License-Identifier: GPL-3.0-or-later
#
# Random files that consist of boxes: QuickTime movies with timed metadata, HEIC images, JPEG 2000
# and JPEG XL.

package Random::Boxes;

use strict;
use warnings;
use Compress::Zlib ();
use Random;

# ---- boxes ---------------------------------------------------------------------------------

sub small_box { my ($type, @data) = @_; my $s = join '', @data; return b32(length($s) + 8) . $type . $s }

# Box with a size of 32 or 64 bits
sub box {
    my ($type, @data) = @_;
    return small_box($type, @data) if chance(97);
    my $s = join '', @data;
    return b32(1) . $type . b64(length($s) + 16) . $s;
}

# Box with version and flags
sub full { my ($type, $data, $version, $flags) = @_; return box($type, b32(($version || 0) << 24 | ($flags || 0)),
    $data) }

# Box that has too few or too many bytes now and then
sub maybe_cut { my $s = shift; return $s if chance(97); return chance(50) ? $s . random_bytes(3) : substr $s, 0,
    rnd(length $s) }

# ---- JPEG 2000 and JPEG XL -----------------------------------------------------------------

my $iptc = "\x1c\1\x5a\0\3\x1b%G\x1c\2\0\0\2\0\4\x1c\2\5\0\5Title\x1c\2\x19\0\2kw";
my %uuid = (
    exif => 'JpgTiffExif->JP2', exif2 => hex_data('0537cdab9d0c4431a72afa561f2a113e'),
        iptc => hex_data('33c7a4d2b81d4723a0baf1a3e097ad38'),
    iptc2 => hex_data('09a14e97c0b442e0bebf36df6f0ce36f'), xmp => hex_data('be7acfcb97a942e89c71999491e3afac'),
    geo => hex_data('b14bf8bd083d4b43a5ae8cd7d5a6ce03'), photoshop => hex_data('2c4c0100850440b9a03e562148d6dfeb'),
    signature => hex_data('cc2be6c1b2b444a49a1ec9a3d3b8a9b0'),
);

sub photoshop {
    return "8BIM\4\4\0\0" . b32(length $iptc) . $iptc . "\0" x (length($iptc) % 2) . "8BIM\3\xed\0\0" . b32(16)
        . b32(72 << 16) . b16(1, 1)
        . b32(72 << 16) . b16(1, 1);
}

sub uuid_box {
    my $kind = pick('exif', 'exif2', 'iptc', 'iptc2', 'xmp', 'xmp', 'geo', 'photoshop', 'signature', 'x');
    my $data = $kind =~ /^exif|^geo/ ? pick(tiff(), "Exif\0\0" . tiff(), "EXIF\0\0" . tiff(), random_bytes(20))
        : $kind =~ /^iptc/ ? pick($iptc, photoshop(), random_bytes(5))
        : $kind eq 'xmp' ? xmp() : $kind eq 'photoshop' ? photoshop() : random_bytes(rnd(30));
    return box('uuid', $uuid{$kind} || random_bytes(16), $data);
}

# JUMBF box, which may contain others
sub jumbf {
    my $depth = shift || 0;
    my $label = pick('c2pa', 'c2pa.assertions', 'test', 'cbor.x');
    my $type = pick('c2pa', 'json', 'cbor') . hex_data('00110010800000aa00389b71');
    $type = pick('bfdb' . random_bytes(12), hex_data('6579d6fbdba2446bb2ac1b82feeb89d1')) if chance(40);
    my $s = box('jumd', maybe_cut($type . pick("\3$label\0", "\0", "\7$label\0" . random_bytes(4), "\x0b$label\0"
        . random_bytes(32), "\x13$label\0" . box('free', 'x'))));
    foreach (1 .. pick(1, 1, 2)) {
        $s .= chance(30) && $depth < 3 ? jumbf($depth + 1) : pick(box('json', '{"a":1,"b":["x","y"],"c":{"d":true}}'),
            box('cbor', hex_data('a2616101616283010203')),
            box('bidb', random_bytes(10)), box('bfdb', "\0image/jpeg\0"),
                box('bidb', "\xff\xd8\xff" . random_bytes(5)), box('xxxx', random_bytes(3)),
                box('jp2c', random_bytes(5)));
    }
    return box('jumb', $s);
}

sub icc_profile {
    my $desc = 'desc' . "\0" x 4 . b32(5) . "sRGB\0" . "\0" x 79;
    my $s = "ADBE\2\x10\0\0mntrRGB XYZ " . b16(2020, 1 .. 5) . "acspAPPL\0\0\0\0nonenone" . "\0" x 12
        . b32(0xf6d6, 0x10000, 0xd32d) . 'ADBE' . "\0" x 44;
    $s .= b32(1) . 'desc' . b32(144, length $desc) . $desc;
    return b32(4 + length $s) . $s;
}

sub color {
    my $method = pick(1, 1, 2, 3, 4, 5, num(8));
    my $data = $method == 1 ? b32(pick(16, 17, 18, 3, 12, num(32))) . pick('', random_bytes(4)) : $method == 2
        || $method == 3 ? pick(random_bytes(20), icc_profile())
        : random_bytes(pick(16, 4));
    return box('colr', maybe_cut(pack('CCC', $method, num(8), num(8)) . $data));
}

sub jp2_header {
    my $resolution = sub { my ($type, @exponent) = @_; box($type, b16(map { num(16) } 1 .. 4) . pack 'cc', @exponent) };
    return box('jp2h', box('ihdr', b32(num(32), num(32)) . b16(pick(1, 3, 4, num(16)))
        . pack('C4', pick(7, 15, 255, 135, num(8)), pick(7, 0, 1, 5, num(8)), num(8), num(8))),
        times(6, sub { choose(\&color, \&color, \&uuid_box, sub { box('bpcc', random_bytes(3)) },
            sub { box('pclr', random_bytes(9)) }, sub { box('cmap', random_bytes(8)) },
            sub { box('cdef', b16(1, 0, 0, 1)) }, sub { box('res ', pick('',
                $resolution->('resc', pick(0, 1, 2, -1, 127), pick(0, 1, 2, -3))),
                $resolution->('resd', pick(0, 1, 4, -1), 2)) },
            sub { box('xxxx', random_bytes(4)) }, sub { box('xml ', xmp()) }) }));
}

sub codestream {
    my $s = "\xff\x4f\xff\x51" . b16(49, 0) . b32(num(32), num(32), 0, 0, num(32), num(32), 0, 0) . b16(3) . "\7\1\1"
        x 3;
    $s .= "\xff\x52" . b16(12) . random_bytes(10);
    my $comment = pick("\0\1Creator: abc", "\0\0" . random_bytes(4), "\0\1Latin \xe9 text\0", "\0");
    $s .= "\xff\x64" . b16(length($comment) + 2) . $comment if chance(60);
    $s .= "\xff\x5c" . b16(pick(5, 300)) . random_bytes(3) if chance(20);
    return $s . pick("\xff\x90" . b16(10) . random_bytes(8) . "\xff\x93" . random_bytes(20) . "\xff\xd9",
        random_bytes(30), '');
}

sub other_box {
    return choose(\&uuid_box, \&uuid_box, \&jumbf, sub { box('xml ', pick(xmp(),
        '<?xml version="1.0"?><a><b>c</b></a>', '<gml:x/>')) },
        sub { box('uinf', box('ulst', b16(1) . random_bytes(16)), box('url ', "\0\0\0\0http://x\0")) },
        sub { box('asoc', box('nlst', random_bytes(4)), box('lbl ', 'label'), box('xml ', xmp())) },
        sub { box('Exif', b32(pick(0, 0, 6)), pick(tiff(), "Exif\0\0" . tiff())) },
            sub { box(pick('free', 'prfl', 'gtso', 'UUID', 'ABCD', "a\1b\2"), random_bytes(rnd(9))) },
        sub { box('jpch', color(), box('lbl ', 'x')) }, sub { box('jplh', box('cgrp', color()),
            box('opct', "\0\1\1")) }, sub { box('rreq', "\1\x80\x80\0\1\0\5\x80\0\0") });
}

# Data at the end that isn't a box
sub rest { return chance(95) ? '' : pick(random_bytes(5), "\0" x 8, "\0\0\0\4abcd", "\0\0\0") }

sub jpeg2000 {
    return (codestream(), pick('j2c', 'jpc', 'jp2')) if chance(12);
    my @boxes = times(5, \&other_box);
    splice @boxes, chance(30) ? rnd(@boxes + 1) : 0, 0, jp2_header() if chance(90);
    my $image = chance(20) ? b32(0) . 'jp2c' . codestream() : box('jp2c', codestream())
        . (chance(20) ? other_box() : '');
    return ("\0\0\0\x0cjP  \r\n\x87\n" . box('ftyp', pick('jp2 ', 'jpx ', 'jpm ', 'jph ', 'xxxx') . "\0\0\0\0"
        . pick('jp2 ', 'jpx ', 'jpxb')) . join('', @boxes) . $image . rest(),
        pick('jp2', 'jpx', 'jpm', 'jph'));
}

# Bits of a number, with the lowest one first
sub low_bits { my ($n, $val) = @_; return $n ? scalar reverse sprintf "%0${n}b", $val & ((1 << $n) - 1) : '' }

# Number that is written with one of four numbers of bits, each of which has another first value
sub ranged {
    my ($val, @ranges) = @_;
    my ($i) = grep { my ($n, $first) = @{$ranges[$_]}; $val >= $first && $val < $first + (1 << $n) } 0 .. 3;
    return low_bits(2, $i || 0) . low_bits($ranges[$i || 0][0], $val - $ranges[$i || 0][1]);
}

# Brotli stream with data that isn't compressed
sub brotli {
    my $data = shift;
    return "\x3b" unless length $data;
    return pack('b*', low_bits(5, 0x0b) . '00' . low_bits(16, length($data) - 1) . '1') . $data . "\3";
}

# Information that is needed to get the original JPEG file back
sub jpeg_reconstruction {
    my ($payload, $comments, $sizes, $comment_sizes) = ('') x 4;
    my @markers = times(5, sub {
        my $kind = rnd(9);
        if ($kind < 2) {
            my $text = pick('A comment', "\xe9", '');
            $comments .= "\xfe" . b16(length($text) + 2) . $text;
            $comment_sizes .= low_bits(16, length($text) + 2);
            return 0x3e;
        }
        if ($kind < 6) {
            # (these are in boxes of their own)
            $sizes .= ranged(pick(1, 2, 3, 4), [ 0, 0 ], [ 0, 1 ], [ 1, 2 ], [ 2, 4 ]) . low_bits(16, num(9));
            return pick(0x21, 0x22, 0x2e);
        }
        my $data = pick("Exif\0\0" . random_bytes(20), "http://ns.adobe.com/xmp/extension/\0" . 'A' x 32 . b32(60, 0)
            . xmp(), "Adobe\0\x64\0\0\0\0\1", "JFIF\0\1\1\0\0\1\0\1\0\0", random_bytes(9));
        my $marker = $data =~ /^(Exif|http)/ ? 0xe1 : $data =~ /^Adobe/ ? 0xee : $data =~ /^JFIF/ ? 0xe0
            : 0xe0 + num(4);
        $payload .= pack('Cn', $marker, length($data) + 2) . $data;
        $sizes .= '00' . low_bits(16, length($data) + 2);
        return $marker - 0xc0;
    });
    my $scans = pick(1, 1, 1, 2);
    my ($has_restart, $has_more) = (chance(20), chance(20));
    push @markers, 0x1b, 0x00, ($has_restart ? 0x1d : ()), 0x04, (0x1a) x $scans, ($has_more ? 0x3f : ());
    my $s = num(1) . join('', map { low_bits(6, $_) } @markers) . low_bits(6, 0x19) . $sizes . $comment_sizes;
    my $bits = sub { join '', map { num(1) } 1 .. shift };
    # quantization tables, components, and Huffman tables
    my ($tables, $kind, $components) = (rnd(4), rnd(4), 1 + rnd(4));
    $s .= low_bits(2, $tables) . $bits->(4 * ($tables + 1)) . low_bits(2, $kind);
    $s .= low_bits(2, $components - 1) . $bits->(8 * $components) if $kind == 3;
    $s .= $bits->(2 * ($kind == 3 ? $components : $kind ? 3 : 1));
    my $huffman = pick(4, 4, 2, 10);
    $s .= ranged($huffman, [ 0, 4 ], [ 3, 2 ], [ 4, 10 ], [ 6, 26 ]);
    foreach (1 .. $huffman) {
        my @counts = map { pick(0, 1, 2, 5) } 1 .. 17;
        $s .= $bits->(4) . join('', map { ranged($_, [ 0, 0 ], [ 0, 1 ], [ 3, 2 ], [ 8, 0 ]) } @counts);
        $s .= ranged(num(4), [ 2, 0 ], [ 2, 4 ], [ 4, 8 ], [ 8, 1 ]) foreach map { 1 .. $_ } @counts;
    }
    # scans
    foreach (1 .. $scans) {
        my $n = rnd(4);
        $s .= low_bits(2, $n) . $bits->(20 + 6 * ($n + 1)) . ranged(num(3), [ 0, 0 ], [ 0, 1 ], [ 0, 2 ], [ 3, 3 ]);
    }
    $s .= $bits->(16) if $has_restart;
    my @counts = ([ 0, 0 ], [ 2, 1 ], [ 4, 4 ], [ 16, 20 ]);
    my @runs = ([ 0, 0 ], [ 3, 1 ], [ 5, 9 ], [ 28, 41 ]);
    foreach (1 .. $scans) {
        my ($resets, $extra) = (pick(0, 0, 2, 5), pick(0, 0, 1, 4));
        $s .= ranged($resets, @counts) . join '', map { ranged(num(6), @runs) } 1 .. $resets;
        $s .= ranged($extra, @counts) . join '', map { ranged(1 + num(5), [ 0, 1 ], [ 2, 2 ], [ 4, 5 ], [ 8, 20 ])
            . ranged(num(6), @runs) } 1 .. $extra;
    }
    my $more = $has_more ? random_bytes(pick(0, 3, 9)) : '';
    my $tail = pick('', '', 'a trailer', random_bytes(300));
    $s .= low_bits(16, length $more) if $has_more;
    $s .= ranged(length $tail, [ 0, 0 ], [ 8, 1 ], [ 16, 257 ], [ 22, 65793 ]);
    my $free = pick(0, 0, 3);
    $s .= $free ? '1' . low_bits(24, $free) . '0' x $free : '0';
    $payload .= "$comments$more$tail" . (chance(4) ? 'abc' : '');
    return pack('b*', $s) . (chance(5) ? random_bytes(9) : brotli($payload));
}

sub jpeg_xl {
    my $image = sub { pick("\xff\x0a" . random_bytes(20), "\xff\x0a\x7f\0" . random_bytes(8), "\xff\x0a\xfa\x7f\1\x90"
        . random_bytes(9), random_bytes(12)) };
    return ($image->() . random_bytes(rnd(20)), 'jxl') if chance(10);
    my @image = choose(sub { box('jxlc', $image->()) }, sub { (box('jxlp', b32(0), $image->()),
        box('jxlp', b32(0x80000001), random_bytes(9))) },
        sub { (box('jxlc', $image->()), box('jxll', "\5")) });
    my @boxes = times(6, sub { choose(\&other_box, sub {
        my ($type, $data) = @{pick([ 'Exif', b32(pick(0, 0, 0, 6, 99)) . tiff() ], [ 'xml ', xmp() ],
            [ 'Exif', 'ab' ], [ 'jumb', jumbf() ], [ 'abcd', 'abc' ])};
        return chance(50) ? box($type, $data) : box('brob', $type . pick(brotli($data), brotli($data), brotli($data),
            $data, ''));
    }) });
    if (chance(40)) {
        splice @boxes, rnd(@boxes + 1), 0, box('jbrd', chance(3) ? "\xd9" . random_bytes(30) : jpeg_reconstruction());
        # (it should be in front of the image)
        push @boxes, @image;
        push @boxes, box('Exif', b32(0), tiff()), box('xml ', xmp()) if chance(30);
        @boxes = sort { rnd(2) ? 1 : -1 } @boxes if chance(20);
    } else {
        splice @boxes, rnd(@boxes + 1), 0, @image;
    }
    return ("\0\0\0\x0cJXL \r\n\x87\n" . box('ftyp', "jxl \0\0\0\0jxl ") . join('', @boxes) . rest(), 'jxl');
}

# ---- QuickTime -----------------------------------------------------------------------------

my $position;       # of the media data in the file
my $media;          # the media data

my @matrices = map { b32(@$_) } [ 1 << 16, 0, 0, 0, 1 << 16, 0, 0, 0, 1 << 30 ],
    [ 0, 1 << 16, 0, -1 << 16, 0, 0, 0, 0, 1 << 30 ],
    [ -1 << 16, 0, 0, 0, -1 << 16, 0, 0, 0, 1 << 30 ], [ 0, -1 << 16, 0, 1 << 16, 0, 0, 0, 0, 1 << 30 ], [ (0) x 9 ];
sub matrix { return chance(80) ? pick(@matrices) : random_bytes(36) }
sub date { my $is_long = shift; return $is_long ? b64(num(64)) : b32(pick(0, 3600000000, 3700000000, num(32))) }
sub duration { my $is_long = shift; return $is_long ? b64(num(64)) : b32(num(32)) }
sub language { return b16(pick(0, 0x55c4, 0x15c7, 1, 11, 0x7fff, num(16))) }
sub text_be { return Encode::encode('UTF-16BE', Encode::decode('iso-8859-1', shift)) }

sub movie_header {
    my $v = pick(0, 0, 1);
    return full('mvhd', maybe_cut(date($v) . date($v) . b32(pick(0, 600, 1000, 90000, num(32))) . duration($v)
        . b32(num(32)) . b16(num(16)) . "\0" x 10 . matrix()
        . b32(map { num(32) } 1 .. 7)), $v);
}

sub track_header {
    my $v = pick(0, 0, 1);
    return full('tkhd', date($v) . date($v) . b32(shift, 0) . duration($v) . "\0" x 8
        . b16(num(16), num(16), num(16), 0) . matrix()
        . b32(pick(1920 << 16, 640 << 16, num(32)), pick(1080 << 16, 480 << 16, 0, num(32))), $v, num(24));
}

sub media_header {
    my $v = pick(0, 0, 1);
    return full('mdhd', date($v) . date($v) . b32(pick(0, 600, 1000, 48000, num(32))) . duration($v) . language()
        . b16(num(16)), $v);
}

sub handler {
    my ($type, $class) = @_;
    return full('hdlr', pick($class || 'mhlr', "\0\0\0\0") . $type . pick("\0" x 12, 'appl' . random_bytes(8))
        . pick('', "VideoHandler\0", "\x0cVideoHandler", "Name \xc3\xa9\0", 'Core Media Video'));
}

sub video_format {
    my ($type, @more) = @_;
    return small_box($type, "\0" x 6 . b16(1) . "\0" x 16 . b16(pick(1920, 640, num(16)), pick(1080, num(16)))
        . b32(72 << 16, num(32), 0) . b16(1)
        . pick(pad("\4Test", 32), "\0" x 32, pad('H.264', 32, ' '), random_bytes(32)) . b16(24, -1), @more);
}

sub audio_format {
    my ($type, @more) = @_;
    my $version = pick(0, 0, 1);
    return small_box($type, "\0" x 6 . b16(1, $version, 0, 0, num(4), 16, 0, 0)
        . b32(pick(48000 << 16, 44100 << 16, num(32))) . ($version ? random_bytes(16) : ''), @more);
}

sub other_format { my ($type, @more) = @_; return small_box($type, "\0" x 6 . b16(1), @more) }

my @sample_texts = ('$GPRMC,082954.849,A,2237.2700,N,11403.2600,E,000.0,000.0,110820,,,A*6C',
    '2020/08/11 08:29:54 N:22.62 E:114.05 35 km/h x:-0.02 y:+0.99 z:0.1',
    'GPS (113.9, 22.5, 19) F/2.8, SS 100.0, ISO 100, EV 0, GPS (8.6, 53.2, 18), D 24.2m, H 6.0m, H.S 2.1m/s, '
        . 'V.S 0.1m/s',
    '[iso : 100] [shutter : 1/8000.0] [fnum : 280] [latitude: 45.1] [longtitude: 7.6]', "plain text \xc3\xa9", '',
        "WGS84 45.1\nF.PRY (1.0\xc2\xb0, -2.5\xc2\xb0, 3.0\xc2\xb0), G.PRY (4.0\xc2\xb0, 5.0\xc2\xb0, 6.0\xc2\xb0)",
    "HOME(E: 114.05, N: 22.62)\nGPS(E: 114.05, N: 22.62, 12.5m)", 'Tue 2020-08-11 08:29:54 +08:00',
        '$BEGIN:1;$GS:12,-34,56;$END', 'SrtCnt : 1, DiffTime : 33ms', '{"DV":"1","SW":"2"}');

# Samples of the Camera Motion Metadata
sub motion_sample {
    my $type = rnd(9);
    my $angle = sub { rnd(18000) / 100 - 90 };
    my @floats = map { $angle->() } 1 .. ($type == 6 ? 7 : $type == 8 ? 1 : 3);
    my $data = $type == 1 ? l32(num(16), num(16)) : $type == 5 ? pack('d<3', map { $angle->() } 1 .. 3)
        : $type == 6 ? pack('d<', pick(1.3e9, 1.6e9, 0)) . l32(pick(0, 2, 3)) . pack('d<2 f<6', @floats, $angle->())
            : pack 'f<*', @floats;
    return l16(0, $type) . $data;
}

# NAL units with a size
sub nal_sample {
    my $size = shift;
    my $gps = "\6\5\x1e" . hex_data('17ee8c60f84d11d98cd60800200c9a66') . "MDPM\2\x18\1\x20\x12\5\x19\x12\x34\x56\7";
    return join '', map { my $s = pick($gps, "\x09\xf0", "\x67" . random_bytes(20), "\6" . random_bytes(12), "\x65"
        . random_bytes($size % 50), random_bytes($size % 20)); b32(length $s) . $s } 1 .. pick(1, 2, 3);
}

# Samples that start with the GPS data of dashcams
sub gps_sample {
    my $sentence = $sample_texts[0];
    return pick(random_bytes(60), "\0" x 4 . 'freeGPS ' . b32(0x4c) . random_bytes(120), b32(0x8000) . 'freeGPS '
        . l32(0x4c) . "\0" x 36
        . l32(8, 29, 54, 20, 8, 11) . 'ANE' . "\0" . pack('f<4', 2237.27, 11403.26, 10, 90) . "\0" x 60,
            "$sentence\r\n");
}

# Kinds of tracks: handler, function for the sample description, and function for a sample
my @kinds = (
    [ 'vide', sub { video_format('avc1', small_box('avcC', "\1\x64\0\x2a" . pick("\xff", "\xfd", "\xfc") . "\xe1"
        . b16(24) . hex_data('6764002aacb200a00b7602d4040405000003000100000300') . "\1" . b16(4)
        . random_bytes(4))) }, \&nal_sample ],
    [ 'vide', sub { video_format(pick('avc1', 'mp4v', 'hvc1', 'jpeg', 'apcn', 'xxxx'),
        pick('', box('pasp', b32(1, 1)), box('colr', "nclx\0\1\0\1\0\1\x80"), box('btrt', random_bytes(12)),
        box('JPEG', ''))) }, \&random_bytes ],
    [ 'soun', sub { audio_format(pick('mp4a', 'sowt', 'lpcm', 'ac-3'), pick('', box('chan', random_bytes(20)),
        box('wave', box('frma', 'mp4a')))) }, \&random_bytes ],
    [ 'camm', sub { other_format('camm') }, \&motion_sample ], [ 'meta', sub { other_format('camm') },
        \&motion_sample ],
    [ 'text', sub { other_format(pick('text', 'tx3g'), random_bytes(20)) }, sub { text_sample() } ],
        [ 'sbtl', sub { other_format('tx3g', random_bytes(30)) }, sub { text_sample() } ],
    [ 'subp', sub { other_format('mp4s', random_bytes(30)) }, sub { text_sample() } ],
    [ 'meta', sub { other_format(pick('gpmd', 'rtmd', 'CTMD', 'fdsc', 'NMEA', 'tmcd', 'djmd', 'dbgi')) },
        \&random_bytes ],
    [ 'meta', sub { other_format('mett', "\0" . pick('application/octet-stream;type=com.parrot.videometadata1',
        'application/arcore-accel', 'application/arcore-gyro', 'application/arcore-video-0',
        'application/arcore-custom-event', 'application/meta', 'x', '') . "\0") }, sub { parrot_sample() } ],
    [ 'tmcd', sub { other_format('tmcd', random_bytes(18)) }, sub { random_bytes(4) } ],
        [ 'data', sub { other_format('gpmd') }, sub { gps_sample() } ],
    [ 'ctbx', sub { other_format('marl') }, \&random_bytes ], [ 'url ', sub { other_format('xxxx') },
        \&random_bytes ], [ 'hint', sub { other_format('rtp ') }, \&random_bytes ],
);

sub text_sample { my $s = pick(@sample_texts); return b16(length $s) . $s . pick('', box('encd', "\0\0\1\0")) }

# Timed metadata of Parrot drones, or of the Google ARCore library
sub parrot_sample {
    return pick("\x0a\x0c" . random_bytes(12) . "\x0a\4" . random_bytes(4), "\x0a\0" . random_bytes(9), "\x0a\x20"
        . random_bytes(4), "\x0b" . random_bytes(6),
        "\x0a\x12\x10" . l64(12345) . "\x0d" . pack('f<', 1.5) . "\x15" . pack('f<', -2.5)) if chance(40);
    my $part = sub { my ($id, $n) = @_; return $id . b16($n) . random_bytes(4 * $n) };
    return pick(random_bytes(60), random_bytes(59), '', $part->('P1', 13), $part->('P2', 13) . $part->('E1', 2),
        $part->('P3', 17) . $part->('E1', 2) . $part->('E2', 8) . $part->('E3', 5),
        'P2' . b16(9) . random_bytes(20), $part->('E1', 2), $part->('P9', 2));
}

sub sample_table {
    my ($format, $sample) = @_;
    my $count = pick(0, 1, 1, 2, 3, 5, 12);
    my @samples = map { $sample->(pick(0, 4, 8, 16, 100, rnd(300))) } 1 .. $count;
    my @sizes = map { length } @samples;
    my $per_chunk = pick(1, 1, 2, 3);
    my (@offsets, @chunks);
    while (@samples) {
        my @chunk = splice @samples, 0, $per_chunk;
        push @chunks, scalar @chunk;
        $media .= random_bytes(rnd(20)) if chance(20);
        push @offsets, $position + length $media;
        $media .= join '', @chunk;
    }
    $sizes[-1] = abs($sizes[-1] + pick(1, -1, 1000)) if @sizes and chance(6);
    $offsets[-1] += pick(100000, -200, 1 << 31) if @offsets and chance(6);
    # time to sample
    my @times;
    for (my $left = $count; $left > 0; ) { my $n = pick(1, 2, 20); $n = $left if $n > $left; push @times,
        b32($n, num(16)); $left -= $n }
    pop @times if chance(5);
    my @runs = [ 1, $per_chunk ];
    push @runs, [ scalar @chunks, $chunks[-1] ] if @chunks and $chunks[-1] != $per_chunk;
    @runs = @{pick([], [ [ 2, 1 ] ], [ [ 1, 9 ] ], [ [ 1, 0 ] ])} if chance(4);
    my $max = (sort { $b <=> $a } @sizes, 0)[0];
    my $kind = rnd(100);
    my $list = b32(scalar @sizes);
    my $sizes = $kind < 15 && $max < 256 ? full('stz2', b32(8) . $list . pack 'C*', @sizes) : $kind < 35 && $max < 16
        ? full('stz2', b32(4) . $list . bits_to_bytes(join '', map { sprintf '%04b', $_ } @sizes))
        : $kind < 35 ? full('stz2', b32(16) . $list . b16(@sizes)) : full('stsz', b32(0) . $list . b32(@sizes));
    $sizes = full('stsz', b32($sizes[0]) . $list) if $kind < 80 and @sizes and not grep { $_ != $sizes[0] } @sizes;
    return box('stbl', full('stsd', b32(1) . $format->()), full('stts', b32(scalar @times) . join '', @times),
        full('stsc', b32(scalar @runs) . join '', map { b32(@$_, 1) } @runs), $sizes,
        chance(20) ? full('co64', b32(scalar @offsets) . b64(map { $_ < 0 ? 0 : $_ } @offsets))
            : full('stco', b32(scalar @offsets) . b32(@offsets)));
}

sub track {
    my $n = shift;
    my ($handler, $format, $sample) = @{chance(30) ? pick(@kinds[0 .. 2]) : pick(@kinds)};
    my $info = pick(full('vmhd', random_bytes(8), 0, 1), full('smhd', random_bytes(4)), full('nmhd', ''),
        box('gmhd', full('gmin', random_bytes(12)), box('tmcd', full('tcmi', random_bytes(12) . "\4Ari "))));
    $info .= box('dinf', full('dref', b32(1) . full(pick('url ', 'alis'), '', 0, 1))) if chance(70);
    $info = handler(pick('url ', 'alis'), 'dhlr') . $info if chance(15);
    my $s = track_header($n);
    $s .= box('edts', full('elst', b32(1) . b32(num(32), pick(0, -1, num(16)), 65536))) if chance(20);
    $s .= box('tref', box(pick('cdsc', 'chap', 'tmcd', 'hint'), b32(pick(1, 2, 9)))) if chance(20);
    $s .= box('mdia', media_header(), chance(10) ? full('elng', pick("en-US\0", 'xx')) : '', handler($handler),
        box('minf', $info, sample_table($format, $sample)));
    $s .= user_data() if chance(20);
    $s .= metadata() if chance(10);
    return box('trak', $s);
}

my @places = ('+48.8584+002.2945/', '+4851.504+00217.67+35.2/', '-485130.24-0021740.2-5/', '+1234.5+0123.4CRSWGS_84/',
    '+48.8584+002.2945+0/', '-0.0+0.0');

sub user_data {
    my $text = pick('text', "\xe9t\xe9", "\xc3\xa9", '', '2020-01-02T03:04:05+0100', '12345', '2020-01-02', @places);
    my @items = times(6, sub { choose(
        sub { box(pick("\xa9nam", "\xa9xyz", "\xa9xyz", "\xa9day", "\xa9mak", "\xa9mod", "\xa9swr", "\xa9fmt",
            "\xa9zzz"), b16(length $text) . language() . $text . (chance(30) ? b16(3) . language() . 'abc' : '')) },
        sub { full(pick('titl', 'auth', 'dscp', 'cprt', 'perf', 'gnre', 'albm'), language()
            . pick("$text\0", "\xfe\xff" . text_be($text) . "\0\0", $text) . pick('', "\5")) },
        sub { full('yrrc', b16(num(16))) }, sub { full('loci', maybe_cut(language() . "Place\0" . pack('C', num(8))
            . b32(num(31), -num(31), num(31)) . "earth\0notes\0")) },
        sub { full('rtng', 'ABCD' . b32(num(32)) . language() . "text\0") },
            sub { full('clsf', 'ABCD' . b16(num(16)) . language() . "text\0") },
            sub { full('kywd', language() . "\2\3ab\0\4cde\0") },
        sub { full('coll', "$text\0" . random_bytes(2)) }, sub { box('name', $text) },
            sub { box('chpl', b32(1 << 24, 0) . pick("\2", "\5") . b64(num(60)) . "\4Chap" . b64(599999990000)
            . "\3end") },
        sub { box('WLOC', b16(num(16), num(16))) }, sub { box('AllF', "\0") }, sub { box('LOOP', b32(num(32))) },
            sub { box('XMP_', xmp()) }, sub { box(pick('abcd', "ab\1\2"), random_bytes(12)) },
        sub { box('free', random_bytes(4)) }, \&metadata, sub { box('FMAS', random_bytes(30)) },
            sub { box('vndr', 'PIONEER') }, sub { box(pick('manu', 'modl'), "\0\0\0\0$text") },
        sub { box('tags', box('meta', b32(1) . "\x80\0\5Album\0\1" . b32(4) . 'text'),
            box('cvrx', "\0" x 8 . b16(10) . 'image/jpeg' . b16(1) . b32(length $jpeg) . $jpeg)) }) });
    return box('udta', @items, pick('', "\0\0\0\0"));
}

# Value of an item in a list
sub data_box {
    my $format = pick(0, 1, 1, 1, 2, 3, 4, 5, 13, 14, 15, 18, 19, 21, 21, 22, 22, 23, 24, 27, 28, 65, 66, 67, 70,
        74 .. 78, num(24));
    my %data = (1 => "Text \xc3\xa9", 2 => utf16be("T\xc3\xa9"), 4 => 'S text', 5 => "\0T\0e", 13 => $jpeg,
        14 => $png, 15 => 'http://x', 18 => "\0\3", 19 => "\0\3", 23 => pack('f>', pick(1.5, -2.25, 1e9)),
        24 => pack('d>', pick(1.5, -2.25, 1e-9)), 70 => pack('f>2', 1, 2),
            (map { $_ => random_bytes(pick(1, 2, 3, 4, 8)) } 21, 22), 65 => random_bytes(1), 66 => random_bytes(2),
            67 => random_bytes(4),
        74 => random_bytes(8), 75 => random_bytes(1), 76 => random_bytes(2), 77 => random_bytes(4),
            78 => random_bytes(8));
    my $data = $data{$format};
    $data = pick("\0\0\0\5\0\7\0\0", random_bytes(rnd(9)), '2021-02-03', @places,
        '2021-02-03T04:05:06Z') if not defined $data or chance(20);
    return small_box('data', b32($format), pick("\0\0\0\0", "\0\0" . language(), 'US' . language(), random_bytes(4)),
        $data);
}

my @list_items = ("\xa9nam", "\xa9ART", "\xa9alb", "\xa9day", "\xa9gen", "\xa9too", 'gnre', 'trkn', 'disk', 'tmpo',
    'cpil', 'covr', 'rtng', 'stik', 'hdvd', 'pcst', 'purl', 'egid', 'sfID', 'cnID', 'geID', 'plID',
    'atID', 'akID', 'purd', 'ownr', 'apID', "\xa9xyz", 'desc', 'tvsn', 'tves', 'pgap', 'cprt', 'aART', 'soal', 'xid ',
        '----', '----', 'zzzz', "\xa9lyr", 'gshh', '@PST', "\1\2ab");
my @keys = ((map { "com.apple.quicktime.$_" } qw(make location.ISO6709 creationdate live-photo.auto rating.user title
    direction.facing artwork camera.lens_model location.accuracy.horizontal)),
    'com.android.version', 'com.android.capture.fps', 'com.apple.photos.originating.signature', 'my.own-key',
        "\xa9nam", "man\xa9", "\xa9xyz", 'com.apple.proapps.clipID', 'xiaomi.exifInfo.videoinfo',
    'com.xiaomi.capture.fps', 'Encoded_With', 'location.date', "\0", '', "a\1b", "\xe9\xe9");

sub metadata {
    my $handler = pick('mdir', 'mdta', 'mp7t', 'null', 'nrtm');
    my $s = handler($handler, "\0\0\0\0");
    if ($handler eq 'mdta') {
        my @names = map { pick(@keys) } 0 .. rnd(6);
        $s .= full('keys', b32(@names + pick(0, 0, 0, 1)) . join '', map { b32(length($_) + 8)
            . pick('mdta', 'mdta', 'udta') . $_ } @names);
        $s .= box('ilst', times(7, sub { my $data = join '', map { data_box() } 1 .. pick(1, 1, 2);
            box(b32(1 + rnd(@names + pick(0, 0, 1))), $data) }));
        $s .= box('ctry', b32(0, 1) . b16(2, 0x5553, 0x4742)) . box('lang', b32(0, 1) . b16(1, 0x15c7)) if chance(20);
    } else {
        $s .= box('ilst', times(9, sub {
            my $type = pick(@list_items);
            return small_box($type, full('mean', pick('com.apple.iTunes', 'org.me')),
                full('name', pick('iTunSMPB', 'iTunNORM', 'ISRC', 'my tag', 'Encoding Params', 'tool', 'cdec',
                'a_b')), data_box(), chance(10) ? data_box() : '') if $type eq '----';
            return small_box($type, map { data_box() } 1 .. pick(1, 1, 1, 2, 3));
        }));
    }
    $s .= full('xml ', xmp()) if chance(10);
    $s .= full('bxml', random_bytes(20)) if chance(10);
    $s .= items(0) if chance(20);
    return chance(15) ? box('meta', $s) : full('meta', $s);
}

# Item information of a HEIC file. The data of the items is in the box itself, or in the media data.
sub items {
    my $in_file = shift;
    my ($version, $info_version) = (pick(0, 1, 1, 2), pick(2, 2, 2, 3, 0, 1));
    my ($offset_size, $length_size, $base_size) = (pick(0, 4, 4, 8), pick(4, 4, 8, 0), pick(0, 0, 4, 8));
    my $index_size = $version ? pick(0, 0, 4) : 0;
    my $number = sub { my ($size, $n) = @_; return $size == 0 ? '' : $size == 4 ? b32($n) : b64($n) };
    my @ids = 1;
    push @ids, $ids[-1] + pick(1, 1, 1, 5) foreach 1 .. pick(0, 1, 2, 4);
    $ids[-1] = pick($ids[0], 1000) if chance(5);
    $ids[-1] = 70000 if $info_version == 3 and chance(30);
    my $id = sub { my ($is_long, $n) = @_; return $is_long ? b32($n) : b16($n) };
    my ($entries, $locations, $local) = ('', '', '');
    foreach my $item (@ids) {
        my $type = pick('Exif', 'mime', 'hvc1', 'av01', 'jpeg', 'uri ', 'grid', 'Exif', 'mime', 'infe', 'hvc1');
        my $preview = "\xff\xd8" . random_bytes(554) . "\xff\xc0\0\x11\x08"
            . b16(pick(120, 480, 1080, 160), pick(160, 640, 1920, 120)) . random_bytes(20);
        my $tiff = tiff();
        my $data = $type eq 'Exif' ? pick(b32(6) . "Exif\0\0$tiff", b32(0) . $tiff, $tiff, "Exif\0\0$tiff", b32(10)
            . "\xff\xe1\0\x28Exif\0\0$tiff", b32(99) . $tiff, 'abc', b32(0) . 'junk junk')
            : $type eq 'mime' ? xmp() : $type eq 'jpeg' ? $preview : $type eq 'uri '
                ? pick("bplist00\xd1\1\2SkeySval\x08\x0b\x0f" . "\0" x 6 . "\1\1" . "\0" x 7 . "\3" . "\0" x 15
                . "\x13", random_bytes(20))
            : random_bytes(rnd(60));
        my $entry = $id->($info_version == 3, $item) . b16(pick(0, 0, 0, 1));
        if ($info_version >= 2) {
            $entry .= $type . pick("name\0", "\0");
            if ($type eq 'mime') {
                my $mime = pick('application/rdf+xml', 'image/jpeg', 'text/plain', 'application/rdf+xml');
                my $encoding = pick(undef, '', 'deflate', 'deflate', 'gzip', 'x');
                $data = $preview if $mime eq 'image/jpeg';
                $data = Compress::Zlib::compress($data) if ($encoding || '') eq 'deflate' and chance(80);
                $entry .= "$mime\0" . (defined $encoding ? "$encoding\0" : '');
            } elsif ($type eq 'uri ') {
                $entry .= pick('tag:apple.com,2023:photo:aux:plist', 'urn:x') . "\0";
            }
        } else {
            $entry .= "name\0" . pick('application/rdf+xml', 'image/jpeg') . "\0" . pick('', "\0");
        }
        $entries .= full('infe', maybe_cut($entry), $info_version, pick(0, 1));
        # location
        my $method = $version ? $in_file ? pick(0, 0, 1) : 1 : 0;
        my $parts = pick(1, 1, 1, 2, 3);
        my $extents = b16($parts);
        foreach my $i (0 .. $parts - 1) {
            my $start = int($i * length($data) / $parts);
            my $part = substr $data, $start, int(($i + 1) * length($data) / $parts) - $start;
            my $to = $method ? \$local : \$media;
            my $offset = ($method ? 0 : $position) + length $$to;
            $$to .= $part . random_bytes(pick(0, 0, 3)) if $method or $in_file;
            $extents .= $number->($index_size, 0) . $number->($offset_size, $offset)
                . $number->($length_size, length $part);
        }
        $locations .= $id->($version == 2, $item) . ($version ? b16($method) : '') . b16(0) . $number->($base_size, 0)
            . $extents;
    }
    my $s = chance(80) ? full('pitm', b16($ids[0])) : full('pitm', b32($ids[0]), 1);
    $s .= full('iinf', $id->($info_version == 3, scalar @ids) . $entries, $info_version == 3 ? 1 : 0);
    $s .= full('iloc', maybe_cut(pack('CC', $offset_size << 4 | $length_size, $base_size << 4 | $index_size)
        . $id->($version == 2, scalar @ids) . $locations), $version);
    if (chance(80)) {
        my $is_long = pick(0, 0, 1);
        $s .= full('iref', join('', map {
            my @to = map { pick(@ids) } 1 .. pick(1, 1, 2, 3);
            box(pick('cdsc', 'cdsc', 'thmb', 'dimg', 'auxl'), $id->($is_long, pick(@ids))
                . b16(@to + pick(0, 0, 0, 0, 1, -1)) . join '', map { $id->($is_long, $_) } @to);
        } 1 .. pick(1, 2, 3)), $is_long);
    }
    if (chance(70)) {
        my @properties = map { choose(sub { full('ispe', b32(num(16), num(16))) },
            sub { full('pixi', "\3\x08\x08\x08") }, sub { box('colr', pick('nclx' . random_bytes(7), 'prof'
            . icc_profile())) }, sub { box('irot', pack 'C', rnd(5)) },
            sub { box('imir', pack 'C', rnd(3)) }, sub { box('pasp', b32(1, 1)) },
                sub { box('hvcC', random_bytes(23)) }, sub { box('av1C', random_bytes(4)) },
                sub { full('auxC', "urn:mpeg:hevc:2015:auxid:1\0") },
            sub { box('xxxx', random_bytes(4)) }, sub { box('clap', random_bytes(32)) },
                sub { box('mdcv', random_bytes(24)) }, sub { box('clli', random_bytes(4)) }) } 0 .. rnd(8);
        my ($is_long, $has_words) = (pick(0, 0, 1), pick(0, 0, 1));
        my $list = b32(scalar @ids) . join '', map { $id->($is_long, $_) . "\2" . join '',
            map { my $n = rnd(@properties + 2); $has_words ? b16($n | pick(0, 0x8000)) : pack 'C',
            $n | pick(0, 0x80) } 1, 2 } @ids;
        $s .= box('iprp', box('ipco', @properties), full('ipma', maybe_cut($list), $is_long, $has_words));
    }
    $s .= box('idat', $local) if length $local;
    return $s . (chance(20) ? box('grpl', full('altr', b32(9, 1, 1))) : '');
}

my @brands = ('mp41', 'mp42', 'isom', 'qt  ', 'M4A ', 'M4V ', 'M4B ', 'heic', 'heix', 'mif1', 'msf1', 'avif', 'avis',
    '3gp4', 'f4v ', 'crx ', 'mif3', 'XXXX', 'hevc', 'heim', 'NDSC', 'jp2 ', 'aax ', 'F4V ', 'mp71', 'avc1');

# Data behind the last box
sub trailer {
    my $end = '8db42d694ccc418790edff439fe026bf';
    my $record = sub { my ($id, $s) = @_; return $s . l16($id) . l32(length $s) };
    my $ligo = "LIGOGPSINFO\0" . l32(1) . random_bytes(pick(4, 132, 264));
    return pick(('') x 24, box('free', random_bytes(3)), random_bytes(5), "\0" x 8, box('uuid', $uuid{xmp}, xmp()),
        "<html>\n<body>", "\n<!DOCTYPE html", b32(length($ligo) + 16) . 'skip' . $ligo . '&&&&'
        . b32(length($ligo) + 16),
        do { my $s = join('', map { $record->(pick(0x101, 0x200, 0x300, 0x400, 0x500, 0x600, 0x700, 0),
            random_bytes(pick(20, 56, 40, 53, 16, 8))) } 0 .. rnd(4)); $s . l32(0, 0) x 4 . l32(length($s) + 72, 3)
            . $end },
        do { my $s = "~\x10\4\xfe0MIE\0\0\0\0"; my $e = "~\0\4\0zmie~\0\0\6"; $s . $e . b32(length($s) + 18)
            . "\x10\4" });
}

# Movie or HEIC file. The media data comes first or last.
sub quicktime {
    my $is_image = shift;
    my $head = chance(5) ? '' : small_box('ftyp', ($is_image && chance(80)
        ? pick('heic', 'mif1', 'avif', 'heix', 'mif3') : pick(@brands)), pick("\0\0\0\0", random_bytes(4), 'avif'),
        times(5, sub { pick(@brands) }));
    $head .= join '', map { choose(sub { box('wide') }, sub { box('free', random_bytes(9)) },
        sub { box('skip', random_bytes(5)) }, sub { box('uuid', $uuid{xmp}, xmp()) },
        sub { box('uuid', random_bytes(20)) }, sub { box('pnot', random_bytes(12)) },
        sub { box('udta') }) } 1 .. pick(0, 0, 1, 2);
    my ($is_first, $has_long_size) = (rnd(2), chance(10));
    my $start = length($head) + ($has_long_size ? 16 : 8);
    my $build = sub {
        # (the size of the other boxes doesn't depend on the position)
        my $first = shift;
        ($position, $media) = ($start + ($is_first ? 0 : $first ? 0 : length $_[0]), '');
        return full('meta', handler(pick('pict', 'pict', 'null'), "\0\0\0\0") . items(1))
            . (chance(15) ? box('moov', movie_header(), track(1)) : '') if $is_image;
        my $tracks = join '', map { track($_) } 1 .. pick(0, 1, 1, 2, 3);
        return box('moov', movie_header(), $tracks, chance(50) ? user_data() : '', chance(40) ? metadata() : '',
            chance(5) ? movie_header() : '');
    };
    my ($boxes) = Random::again($build, 1, 0);
    my $size = length($media) + ($has_long_size ? 16 : 8);
    my $data = ($has_long_size ? b32(1) . 'mdat' . b64($size) : b32(!$is_first && chance(20) ? 0 : $size) . 'mdat')
        . $media;
    return ($head . ($is_first ? $data . $boxes : $boxes . $data) . trailer(), $is_image
        ? pick('heic', 'heic', 'avif') : pick('mov', 'mp4', 'm4a'));
}

# iTunes files with rights, and image files of QuickTime
sub other_quicktime {
    return (box('idsc', video_format('jpeg')) . box('idat', $jpeg), 'qtif') if chance(20);
    my $rights = pick("veID\0\0", '', join('', map { my ($id, $s) = @$_; chance(80) ? $id . $s : '' } [ 'veID',
        b32(7) ], [ 'plat', b32(1) ], [ 'aver', "\1\2\3\4" ], [ 'tran', b32(0x5f5e1000) ], [ 'sing', b32(9) ],
        [ 'song', b32(123456) ], [ 'tool', 'P550' ], [ 'medi', 'abcd' ], [ 'mode', b32(0) ], [ 'abcd', "\0\0\1\2" ],
            [ "\xa9b\1c", 'wxyz' ]) . "\0" x 8);
    my $scheme = box('sinf', box('frma', 'mp4a'), box('schm', "\0\0\0\0itun\0\0\0\0"),
        box('schi', box('user', b32(12345)), box('key ', b32(2)), box('iviv', random_bytes(16)),
        small_box('righ', $rights), box('name', "A Name\0\0"),
        box('priv', random_bytes(20)), box('abcd', random_bytes(6))));
    my $format = chance(70) ? sub { audio_format(pick('drms', 'mp4a'), $scheme) }
        : sub { video_format('drmi', $scheme) };
    ($position, $media) = (0, '');
    return (small_box('ftyp', "M4A \0\0\0\0M4A ") . box('moov', movie_header(),
        box('trak', track_header(1), box('mdia', media_header(), handler(pick('soun', 'vide')),
        box('minf', sample_table($format, sub { 'abcd' }))))) . box('mdat', $media), 'm4p');
}

our %formats = (jp2 => \&jpeg2000, jxl => \&jpeg_xl, mov => sub { quicktime(0) }, heic => sub { quicktime(1) },
    m4p => \&other_quicktime);

1;
