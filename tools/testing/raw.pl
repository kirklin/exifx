#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write small files with structures that no test image of ExifTool has: MIE elements of all
# formats, CRW directories, recipe data of Canon DPP, the records that the Adobe DNG
# Converter makes from raw files, IPTC datasets, and Photoshop resources. Some are damaged.
#
# Usage: raw.pl IMAGE_DIR OUTPUT_DIR [TEXT...]     (only files whose name contains a TEXT)

use strict;
use warnings;
use Compress::Zlib ();

@ARGV >= 2 or die "Usage: raw.pl IMAGE_DIR OUTPUT_DIR [TEXT...]\n";
my ($images, $out, @only) = @ARGV;
-d $out or mkdir $out or die "Can't create $out: $!\n";

# Write a file. The data may be a function, which is only called if the file is wanted.
sub put {
    my ($name, $data) = @_;
    return if @only and not grep { index($name, $_) >= 0 } @only;
    $data = $data->() if ref $data;
    open my $fh, '>:raw', "$out/$name" or die "Can't write $out/$name: $!\n";
    print $fh $data or die;
    close $fh or die;
}

# Contents of a test image of ExifTool
sub image {
    my $name = shift;
    open my $fh, '<:raw', "$images/$name" or die "Can't read $name: $!\n";
    local $/;
    return scalar <$fh>;
}

# Data with a few bytes changed: [ POSITION, BYTES ]... (a negative position counts from the end)
sub patch {
    my ($data, @changes) = @_;
    substr($data, $$_[0], length $$_[1]) = $$_[1] foreach @changes;
    return $data;
}

# ---- JPEG and TIFF -------------------------------------------------------------------------

# A JPEG image with these segments: [ MARKER, DATA ]...
sub jpeg {
    my $data = "\xff\xd8";
    $data .= "\xff" . chr($$_[0]) . pack('n', 2 + length $$_[1]) . $$_[1] foreach @_;
    return $data . "\xff\xdb\0\x04\0\x01\xff\xda\0\x04\0\0\0\xff\xd9";
}

my %formatCode = (
    int8u => 1, string => 2, int16u => 3, int32u => 4, rational64u => 5, int8s => 6, undef => 7,
    int16s => 8, int32s => 9, rational64s => 10, float => 11, double => 12, ifd => 13,
);

# Bytes of values in a byte order
sub values_of {
    my ($order, $format, @val) = @_;
    my ($s, $l) = $order eq 'II' ? ('v', 'V') : ('n', 'N');
    return $val[0] if $format =~ /^(string|undef)$/;
    return pack 'C*', map { $_ & 0xff } @val if $format =~ /^int8/;
    return pack "$s*", map { $_ & 0xffff } @val if $format =~ /^int16/;
    return pack "$l*", map { $_ & 0xffffffff } @val if $format =~ /^(int32|ifd)/;
    return pack "$l*", map { $_ & 0xffffffff } map { /(.*)\/(.*)/ ? ($1, $2) : ($_, 1) } @val if $format =~ /^rat/;
    my $data = join '', map { my $v = pack($format eq 'float' ? 'f' : 'd', $_); $v = reverse $v if $order eq 'MM'; $v } @val;
    return $data;
}

my %formatSize = (int8u => 1, string => 1, undef => 1, int8s => 1, int16u => 2, int16s => 2, rational64u => 8,
                  rational64s => 8, double => 8);

# An IFD at this offset: [ TAG, FORMAT, VALUE... ]...
sub ifd {
    my ($order, $pos, @tags) = @_;
    my ($s, $l) = $order eq 'II' ? ('v', 'V') : ('n', 'N');
    my $dir = pack $s, scalar @tags;
    my $rest = '';
    my $end = $pos + 2 + 12 * @tags + 4;
    foreach (@tags) {
        my ($tag, $format, @val) = @$_;
        my $data = values_of($order, $format, @val);
        $dir .= pack "$s$s$l", $tag, $formatCode{$format}, length($data) / ($formatSize{$format} || 4);
        if (length $data > 4) {
            $dir .= pack $l, $end + length $rest;
            $rest .= $data . (length($data) & 1 ? "\0" : '');
        } else {
            $dir .= $data . "\0" x (4 - length $data);
        }
    }
    return $dir . "\0\0\0\0" . $rest;
}

# TIFF data with one IFD
sub tiff {
    my ($order, @tags) = @_;
    return $order . ($order eq 'II' ? pack('vV', 42, 8) : pack('nN', 42, 8)) . ifd($order, 8, @tags);
}

# A DNG image with private data or other tags
sub dng {
    my ($order, $make, $model, @tags) = @_;
    return tiff($order, [ 0xfe, 'int32u', 1 ], [ 0x10f, 'string', "$make\0" ], [ 0x110, 'string', "$model\0" ],
                [ 0xc612, 'int8u', 1, 4, 0, 0 ], @tags);
}

# Maker notes of a JPEG image with their offset in the EXIF data, and the byte order
sub maker_notes {
    my $data = image(shift);
    my $pos = index $data, "Exif\0\0";
    my $exif = substr $data, $pos + 6;
    my $order = substr $exif, 0, 2;
    my ($s, $l) = $order eq 'II' ? ('v', 'V') : ('n', 'N');
    my $dir = unpack "x4$l", $exif;
    foreach my $want (0x8769, 0x927c) {
        my $n = unpack "x$dir$s", $exif;
        for my $i (0 .. $n - 1) {
            my ($tag, undef, $len, $offset) = unpack 'x' . ($dir + 2 + 12 * $i) . "$s$s$l$l", $exif;
            next unless $tag == $want;
            return ($order, $offset, substr($exif, $offset, $len)) if $tag == 0x927c;
            $dir = $offset;
            last;
        }
    }
    die "No maker notes\n";
}

# ---- MIE -----------------------------------------------------------------------------------

# A MIE element. The length is stored in a number of 2**(256-SIZE) bytes if SIZE is given.
sub mie {
    my ($format, $tag, $data, $size) = @_;
    my $len = length $data;
    $size ||= $len > 65535 ? 254 : $len > 255 ? 255 : $len > 252 ? 256 : 0;
    my $head = pack 'aC3', '~', $format, length $tag, $size ? $size & 0xff : $len;
    $head = pack 'aC3', '~', $format, length $tag, 256 - 1 if $size == 256;    # (an int16u is used for these as well)
    my $more = $size == 255 || $size == 256 ? pack('n', $len) : $size == 254 ? pack('N', $len) : $size == 253 ? pack('NN', 0, $len) : '';
    return $head . $tag . $more . $data;
}

# A group of elements. A length is added at the end if TRAILER is true.
sub mie_group {
    my ($tag, @elements) = @_;
    my $format = $tag =~ s/^<// ? 0x18 : 0x10;
    return pack('aC3', '~', $format, length $tag, 0) . $tag . join('', @elements) . "~\0\0\0";
}

# The main group of a MIE file
sub mie_file {
    my @elements = @_;
    return mie_group('0MIE', mie(0x20, '0Type', 'MIE'), mie(0x20, '0Vers', '1.1'), @elements);
}

# The main group as a trailer
sub mie_trailer {
    my $data = mie_group('0MIE', mie(0x20, '0Type', 'JPEG'), @_, mie(0, 'zmie', ''));
    substr($data, -4) = "~\0\0\x06" . pack('NCC', 0, 0x10, 4);
    substr($data, -6, 4) = pack 'N', length $data;
    return $data;
}

my @mieNumbers = (
    [ 0x40, 'C', 1, 200 ], [ 0x41, 'n', 1, 40000 ], [ 0x42, 'N', 1, 4000000000 ], [ 0x43, 'N', 1, 2, 0, 3 ],
    [ 0x48, 'c', 1, -2 ], [ 0x49, 'n', 1, 65534 ], [ 0x4a, 'N', 1, 4294967294 ], [ 0x4b, 'N', 4294967295, 4294967290 ],
    [ 0x52, 'n', 1, 3, 65535, 0, 0, 0 ], [ 0x53, 'N', 10, 4, 7, 0 ], [ 0x5a, 'n', 65535, 3 ], [ 0x5b, 'N', 4294967295, 3 ],
    [ 0x61, 'n', 384, 65535 ], [ 0x62, 'N', 98304, 1 ], [ 0x69, 'n', 65408, 128 ], [ 0x6a, 'N', 4294934528, 65536 ],
    [ 0x72, 'N', 0x3fc00000, 0xc0490fdb ], [ 0x73, 'N', 0x400921fb, 0x54442d18, 0xbff00000, 0 ],
);

put 'mie_formats.mie', sub {
    mie_file(mie_group('Meta',
        mie_group('Camera', map { my ($f, $p, @v) = @$_; my $t = sprintf 'Test%.2x', $f; (mie($f, $t, pack("$p*", @v)), mie($f, "${t}A", ''), mie($f, "${t}B(km/h)", pack("$p*", @v)), mie($f, "${t}C", "\1")) } @mieNumbers),
        mie_group('Document', mie(0x20, 'Author', "Andr\xe9"), mie(0x28, 'Comment', "Andr\xc3\xa9"), mie(0x29, 'Copyright', "\0A\0B\x20\xac"),
            mie(0x2a, 'EMail', "\0\0\0A\0\x01\xf6\0"), mie(0x30, 'Keywords', "one\0two\0\0four"), mie(0x38, 'References', "\xc3\xa9\0b"),
            mie(0x39, 'References2', "\0a\0\0\0b"), mie(0x3a, 'References3', "\0\0\0a\0\0\0\0\0\0\0b"), mie(0x80, 'Spare', 'free space'),
            mie(0x20, 'Title', "plain\0with null\0"), mie(0x28, 'URL', "bad \xff\xc3(")),
        mie(0, 'Raw', "\0\1\2\3"), mie(0x77, 'Strange', 'unknown format'), mie(0x33, 'Strange2', 'unknown string'), mie(0x40, 'Zero', '')));
};
put 'mie_lengths.mie', sub {
    mie_file(mie(0, 'data', 'in 2 bytes', 255), mie(0, 'more', 'in 4 bytes', 254), mie(0x20, 'nore', 'in 8 bytes', 253), mie(0x20, 'pore', 'x' x 300),
             mie(0x20, 'qore', 'y' x 253), mie_group('zz', mie(0x20, 'Title', 'z' x 70000)));
};
put 'mie_names.mie', sub {
    mie_file(mie_group('Meta', mie_group('Document', mie(0x20, 'Title', 'default'), mie(0x20, 'Title-de_DE', 'deutsch'), mie(0x20, 'Title-xx', 'bad code'),
        mie(0x20, 'Unknown-de_DE', 'no such tag'), mie(0x20, 'a b', 'space'), mie(0x20, "\xc3\xa9", 'letter'), mie(0x41, 'q(', "\0\1"), mie(0x41, 'r(a)(b)', "\0\1"), mie(0x41, 's()', "\0\1"))));
};
put 'mie_order.mie', sub {
    mie_file(mie_group('Meta', mie_group('Document', mie(0x20, 'Title', 'second'), mie(0x20, 'Author', 'first'), mie(0x20, 'Title', 'third')), mie_group('Audio', mie(0x42, 'SampleRate', pack 'N', 8000))));
};
put 'mie_groups.mie', sub {
    my $doc = mie_group('Document', mie(0x20, 'Title', 'doc'));
    my $little = mie_group('<Camera', mie(0x41, 'ISO', "\x64\0"), mie_group('Lens', mie(0x53, 'FNumber', pack 'N2', 28, 10)), mie(0x53, 'ZTest', pack 'V2', 28, 10));
    mie_file(mie_group('Meta', $doc, $doc, $little, mie_group('Strange', mie(0x20, 'Title', 'unknown group'), mie_group('More', mie(0x40, 'x', "\5"))),
        mie_group('Thumbnail', mie(0x20, '0Type', 'JPEG'), mie(0x20, '2MIME', 'image/jpeg'), mie(0x41, 'ImageSize', pack 'n3', 160, 120, 3), mie(0, 'data', "\xff\xd8\xff\xd9")))) .
    mie_group('0MIE', mie(0x20, '0Type', 'JPEG'), mie(0x20, '2MIME', 'image/jpeg'), mie_group('Meta', $doc, $doc), mie(0, 'data', image('Writer.jpg'))) . mie_group('0MIE');
};
put 'mie_compressed.mie', sub {
    my $z = \&Compress::Zlib::compress;
    mie_file(mie(0x24, '1Name', $z->('name')), mie(0x14, 'Meta', $z->(mie_group('Document', mie(0x20, 'Title', 'inside')) . "~\0\0\0")),
        mie(0x14, 'More', $z->(mie(0x20, 'a', 'unknown group') . "~\0\0\0")), mie(4, 'data', 'not compressed'), mie(0x24, 'rsrc', substr($z->('resource' x 20), 0, 10)));
};
put 'mie_embedded.mie', sub {
    my $jpg = image('ExifTool.jpg');
    my $exif = substr $jpg, index($jpg, "Exif\0\0") + 6, unpack('x4n', substr($jpg, index($jpg, "Exif\0\0") - 4, 6) . "\0\0\0\0") || 8;
    $exif = tiff('MM', [ 0x10f, 'string', "Maker\0" ], [ 0x112, 'int16u', 6 ], [ 0x11a, 'rational64u', '300/1' ]);
    my $xmp = "<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description xmlns:dc='http://purl.org/dc/elements/1.1/' dc:format='image/x'/></rdf:RDF></x:xmpmeta>";
    mie_file(mie_group('Meta', mie(0, 'EXIF', $exif), mie(0, 'ICCProfile', image('ICC_Profile.icc')), mie(0, 'IPTC', iptc([ 2, 5, 'in MIE' ])),
        mie_group('MakerNotes', mie_group('Canon', mie(0, 'VRD', image('CanonVRD.vrd')))), mie(4, 'XMP', Compress::Zlib::compress($xmp))));
};
put 'mie_cut.mie', sub { substr mie_file(mie_group('Meta', mie_group('Document', mie(0x20, 'Title', 'a title')))), 0, 60 };
put 'mie_sync.mie', sub { mie_file(mie_group('Meta', mie_group('Document', 'x' . mie(0x20, 'Title', 'a title')))) };
put 'mie_huge.mie', sub { mie_file(mie_group('Meta', "~\0\x04\xfeHuge\x80\0\0\0", mie(0x20, 'Title', 'a title'))) };
put 'mie_end.mie', sub { my $d = mie_file(mie_group('Meta')); substr($d, -4) = "~\0\0\x03abc"; $d . 'more data' };
put 'mie_trailer.jpg', sub { jpeg([ 0xe0, "JFIF\0\1\2\1\0\x48\0\x48\0\0" ]) . mie_trailer(mie_group('Meta', mie_group('Document', mie(0x20, 'Title', 'trailer')))) };
put 'mie_trailers.jpg', sub { jpeg() . mie_trailer(mie_group('Meta')) . 'between' . mie_trailer(mie_group('Meta', mie_group('Document', mie(0x20, 'Title', 'last')))) };

# ---- CIFF ----------------------------------------------------------------------------------

# A CIFF block: [ TAG, DATA or [ RECORDS... ] ]... A tag with 0x4000 has its value in the directory.
sub ciff_block {
    my ($order, @records) = @_;
    my ($s, $l) = $order eq 'II' ? ('v', 'V') : ('n', 'N');
    my ($heap, $dir) = ('', pack $s, scalar @records);
    foreach (@records) {
        my ($tag, $data, $size, $offset) = @$_;
        $data = ciff_block($order, @$data) if ref $data;
        if ($tag & 0x4000) {
            $dir .= pack($s, $tag) . substr($data . "\0" x 8, 0, 8);
        } else {
            $dir .= pack "$s$l$l", $tag, defined $size ? $size : length $data, defined $offset ? $offset : length $heap;
            $heap .= $data . (length($data) & 1 ? "\0" : '');
        }
    }
    return $heap . $dir . pack $l, length $heap;
}

# CIFF data
sub ciff {
    my ($order, $type, @records) = @_;
    return $order . pack($order eq 'II' ? 'V' : 'N', 26) . "HEAP$type" . "\0\1\0\0\0\0\0\0" . "\0" x 4 . ciff_block($order, @records);
}

my %ciffShort = (II => 'v', MM => 'n');
my %ciffLong = (II => 'V', MM => 'N');

# Records of all kinds
sub ciff_records {
    my $order = shift;
    my ($s, $l) = ($ciffShort{$order}, $ciffLong{$order});
    return (
        [ 0x300a, [
            [ 0x080a, "Canon\0Canon PowerShot G3\0" ], [ 0x5814, pack("${l}2", 7, 9) ], [ 0x4801, 'in dir' ],
            [ 0x2804, [ [ 0x0805, "comment\0" . 'x' x 20 ], [ 0x0815, "CRW:Type\0" ], [ 0x0805, 'x' x 32 ] ] ],
            [ 0x2807, [ [ 0x0810, "Owner\0" . "\0" x 26 ], [ 0x080b, "Firmware Version 1.00\0" ] ] ],
            [ 0x3003, [ [ 0x5034, pack("${l}2", 0x01150000, 0) ], [ 0x5029, pack("${s}4", 2, 1450, 890, 670) ], [ 0x1031, pack("${s}*", 34, 3152, 2068, 1, 1, 80, 14, 3151, 2061, (0) x 8) ] ] ],
        ] ],
        [ 0x0000, 'null record' ], [ 0x4000, "\1\2\3\4\5\6\7\x08" ], [ 0x0123, pack 'C5', 1 .. 5 ], [ 0x4123, pack 'C8', 1 .. 8 ],
        [ 0x0999, "string\0rest" ], [ 0x4999, "str\0more" ], [ 0x1123, pack "${s}3", 1 .. 3 ], [ 0x5123, pack "${s}4", 1 .. 4 ],
        [ 0x1923, pack "${l}3", 1 .. 3 ], [ 0x5923, pack "${l}2", 1, 2 ], [ 0x2123, 'undefined' ], [ 0x6123, 'undef' ],
        [ 0x5803, pack "${l}2", 0x00010003, 0x41200000 ], [ 0x580e, pack "${l}3", 1076355596, -18000 & 0xffffffff, 0 ],
        [ 0x180e, pack "${l}3", 1076355596, -18000 & 0xffffffff, 1 ], [ 0x5818, pack 'a8', 'xyz' ], [ 0x1818, pack "${l}3", 0, 0x40c00000, 0x40a00000 ],
        [ 0x2005, 'raw data' x 80 ], [ 0x2007, "\xff\xd8" . 'big image' x 70 . "\xff\xd9" ], [ 0x2008, "\xff\xd8thumbnail\xff\xd9" ],
    );
}

put 'crw_types.crw', sub { ciff('II', 'CCDR', ciff_records('II')) };
put 'crw_big_endian.crw', sub { ciff('MM', 'CCDR', ciff_records('MM')) };
put 'crw_camera.crw', sub {
    # (tables that depend on the model)
    ciff('II', 'CCDR', [ 0x300a, [ [ 0x080a, "Canon\0Canon EOS 10D\0" ], [ 0x300b, [
        [ 0x102d, pack 'v*', 92, 2, 0, 3, 4, 1, 0, 3, (0) x 12, 65535, (1 .. 26) ], [ 0x102a, pack 'v*', 66, 0, 160, 224, 128, 192, 0, 0, 3, (0) x 24 ],
        [ 0x1033, pack 'v*', 36, 0x0100, 0x0201, 0x0300, 0x0401, 0x0502, 0x0600, 0x0701, 0x0800, 0x0901, 0x0a00, 0x0b01, 0x0c00, 0x0d01, 0x0e00, 0x0f01, 0x1000, 0x1101 ],
        [ 0x1038, pack 'v*', 32, 45, 45, 2048, 1360, 2048, 1360, 100, 100, (1 .. 7) ], [ 0x1093, pack 'v*', 10, 1, 2, 3, 4 ], [ 0x10a9, pack 'v*', 82, (1000 .. 1039) ],
        [ 0x10b4, pack 'v*', 10, 1, 2, 3, 4 ], [ 0x10b5, pack 'v*', 10, 3, 1, 2048, 1360, 0 ], [ 0x10c1, pack 'v*', 28, (1 .. 13) ],
        [ 0x1817, pack 'V', 1021234 ], [ 0x5834, pack 'V2', 0x80000168, 0 ], [ 0x5817, pack 'V2', 1021234, 0 ], [ 0x183b, pack 'V', 0x90000000 ],
        [ 0x1028, pack 'v*', 0, 1, 2, 3 ], [ 0x1029, pack 'v*', 2, 50, 907, 605 ], [ 0x1032, pack 'v*', 6, 1, 2 ], [ 0x10ad, pack 'v*', 1 ], [ 0x10ae, pack 'v*', 5200 ],
        [ 0x1835, pack 'V4', 1, 0, 514, 300 ], [ 0x1804, pack 'V', 5 ], [ 0x1806, pack 'V', 10000 ], [ 0x1807, pack 'V', 65535 ],
        [ 0x1010, pack 'v', 0 ], [ 0x1011, pack 'v', 2 ], [ 0x5010, pack 'v4', 1, 2, 3, 4 ], [ 0x5011, pack 'v4', 1, 0, 0, 0 ], [ 0x5016, pack 'v4', 3, 0, 0, 0 ], [ 0x501c, pack 'v4', 100, 0, 0, 0 ] ] ] ] ]);
};
put 'crw_custom_D30.crw', sub { ciff('II', 'CCDR', [ 0x300a, [ [ 0x080a, "Canon\0Canon EOS D30\0" ], [ 0x1033, pack 'v*', 32, map { $_ << 8 | 1 } 1 .. 15 ] ] ]) };
put 'crw_custom_D60.crw', sub { ciff('II', 'CCDR', [ 0x300a, [ [ 0x080a, "Canon\0Canon EOS D60\0" ], [ 0x1033, pack 'v*', 34, map { $_ << 8 | 2 } 1 .. 16 ] ] ]) };
put 'crw_custom_1D.crw', sub { ciff('II', 'CCDR', [ 0x300a, [ [ 0x080a, "Canon\0Canon EOS-1D\0" ], [ 0x1033, pack 'v*', 44, map { $_ << 8 | $_ & 3 } 0 .. 20 ] ] ]) };
put 'crw_custom_bad.crw', sub { ciff('II', 'CCDR', [ 0x300a, [ [ 0x080a, "Canon\0Canon EOS 10D\0" ], [ 0x1033, pack 'v*', 99, 0x0100, 0x0201 ], [ 0x102d, pack 'v*', 4, 1 ] ] ]) };
put 'crw_double.crw', sub { ciff('II', 'CCDR', [ 0x300a, [ [ 0x0810, "Owner\0" ] ] ], [ 0x300b, '', length(ciff_block('II', [ 0x0810, "Owner\0" ])), 0 ]) };
put 'crw_bad_entry.crw', sub { ciff('II', 'CCDR', [ 0x0810, "Owner\0" ], [ 0x8810, "bad\0" ], [ 0x0816, "file\0" ]) };
put 'crw_bad_offset.crw', sub { ciff('II', 'CCDR', [ 0x0810, "Owner\0" ], [ 0x0815, '', 100, 100000 ], [ 0x2007, '', 1000, 100000 ], [ 0x300a, '', 10, 100000 ], [ 0x0816, "file\0" ]) };
put 'crw_bad_directory.crw', sub { my $d = ciff('II', 'CCDR', [ 0x0810, "Owner\0" ]); substr($d, -4) = pack 'V', 5000; $d };
put 'crw_short_directory.crw', sub { my $d = ciff('II', 'CCDR', [ 0x0810, "Owner\0" ]); substr($d, -4) = pack 'V', 0; $d };
# (the pointer to the directory replaces the last 4 bytes of a trailer)
sub crw_trailer { my ($d, $trailer) = @_; return $d . substr($trailer, 0, -4) . substr $d, -4 }
put 'crw_trailer.crw', sub { crw_trailer(ciff('II', 'CCDR', ciff_records('II')), image('CanonVRD.vrd')) };
put 'crw_mie_trailer.crw', sub { crw_trailer(ciff('II', 'CCDR', [ 0x0810, "Owner\0" ]), mie_trailer(mie_group('Meta', mie_group('Document', mie(0x20, 'Title', 'trailer'))))) };
# all tags with values of different sizes, in the file and in the directory (the first number is
# the size in half of them, as in valid data of cameras)
my @crwTags = (0x0001, 0x0032, 0x0805, 0x080b, 0x080c, 0x080d, 0x0810, 0x0815, 0x0816, 0x0817, 0x100a, 0x1010, 0x1011, 0x1016, 0x101c, 0x1028, 0x1029, 0x102a, 0x102c, 0x102d, 0x1030,
    0x1031, 0x1033, 0x1038, 0x1093, 0x10a9, 0x10ae, 0x10b4, 0x10b5, 0x1123, 0x1803, 0x1804, 0x1806, 0x1807, 0x180b, 0x180e, 0x1810, 0x1813, 0x1814, 0x1817, 0x1818, 0x1834, 0x1835, 0x183b,
    0x2005, 0x2007, 0x2008, 0x2123);
foreach my $size (0 .. 9, 13, 32, 100) {
    foreach my $order ('II', 'MM') {
        put "crw_size_${size}_$order.crw", sub {
            my $data = join '', map { chr($_ * 37 % 101 + 1) } 1 .. $size;
            substr($data, 0, 2) = pack $ciffShort{$order}, $size if $size > 1 and $order eq 'II';
            my @tags = map { ([ $_, $data ], [ $_ | 0x4000, $data ]) } @crwTags;
            ciff($order, 'CCDR', [ 0x300a, [ [ 0x080a, "Canon\0Canon EOS 10D\0" ], $size & 1 ? @tags : reverse @tags ] ]);
        };
    }
}
foreach my $model ('EOS D30', 'EOS 10D', 'PowerShot G3') {
    put 'crw_serial_' . lc($model =~ tr/ /_/r) . '.crw', sub {    # (the meaning of a number depends on the model)
        ciff('II', 'CCDR', [ 0x300a, [ [ 0x080a, "Canon\0Canon $model\0" ], [ 0x180b, pack 'V', 0x01230045 ],
            [ 0x580b, pack 'V2', 0x01230045, 0 ] ] ]);
    };
}
put 'ciff.jpg', sub { jpeg([ 0xe0, ciff('II', 'JPGM', (ciff_records('II'))[0 .. 11]) ], [ 0xe1, "Exif\0\0" . tiff('MM', [ 0x10f, 'string', "Canon\0" ]) ]) };
put 'ciff_big_endian.jpg', sub { jpeg([ 0xe0, ciff('MM', 'JPGM', (ciff_records('MM'))[0, 3, 4]) ]) };
put 'ciff_bad.jpg', sub { jpeg([ 0xe0, substr ciff('II', 'JPGM', (ciff_records('II'))[0]), 0, 80 ]) };

# ---- recipe data of Canon DPP --------------------------------------------------------------

# VRD data with these blocks: [ TYPE, DATA ]...
sub vrd {
    my $data = join '', map { pack('NN', $$_[0], length $$_[1]) . $$_[1] } @_;
    return "CANON OPTIONAL DATA\0\0\1\0\0" . pack('N', length $data) . $data . "CANON OPTIONAL DATA\0" . pack('N', length $data) . "\0" x 38 . "\xff\xd9";
}

# Edit data of the test image without its container
sub vrd_edit { my $d = image('CanonVRD.vrd'); return substr $d, 36, unpack 'x32N', $d }

# A record of the "IHL" block
sub ihl {
    my ($tag, $data, $size, $next) = @_;
    $next = length $data unless defined $next;
    return "IHL Created Optional Item Data\0\0" . "\0" x 4 . pack('V3', $tag, defined $size ? $size : length $data, $next) . $data;
}

my $canonExif;
sub canon_exif { $canonExif ||= tiff('II', [ 0x10f, 'string', "Canon\0" ], [ 0x110, 'string', "Canon EOS 5D\0" ], [ 0x112, 'int16u', 8 ]) }

put 'vrd_blocks.vrd', sub {
    vrd([ 0xffff00f4, vrd_edit() ], [ 0xffff00f5, ihl(1, canon_exif()) . ihl(3, "\xff\xd8thumb\xff\xd9") . ihl(4, "\xff\xd8preview\xff\xd9\0\0\0", 11, 14) . ihl(5, pack 'V', 0x01020300) . ihl(6, 'params' x 20) . ihl(7, 'unknown') ],
        [ 0xffff00f6, "<?xpacket begin='' id=''?><x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description xmlns:dc='http://purl.org/dc/elements/1.1/' dc:format='image/x'/></rdf:RDF></x:xmpmeta><?xpacket end='w'?>" ],
        [ 0xffff00f3, 'unknown block' ]);
};
put 'vrd_dr4.vrd', sub { vrd_with_dr4(image('CanonVRD.dr4')) };
put 'vrd_dr4_and_vrd.vrd', sub { vrd_with_dr4(image('CanonVRD.dr4'), [ 0xffff00f4, vrd_edit() ]) };
put 'vrd_empty.vrd', sub { vrd() };
put 'vrd_empty_blocks.vrd', sub { vrd([ 0xffff00f4, '' ], [ 0xffff00f5, '' ], [ 0xffff00f6, '' ], [ 0xffff00f7, '' ]) };
put 'vrd_records.vrd', sub { my $e = vrd_edit(); vrd([ 0xffff00f4, $e . pack('N', 5) . 'more ' . pack('N', 0) ]) };
put 'vrd_version2_long.vrd', sub {    # (the record with the newest tags, which are at its end)
    my $e = vrd_edit();
    my $n = unpack 'N', $e;
    vrd([ 0xffff00f4, pack('N', $n + 400) . substr($e, 4, $n) . pack('n*', (0) x 136, 1 .. 64) . substr($e, 4 + $n) ]);
};
put 'vrd_records_bad.vrd', sub { my $e = vrd_edit(); vrd([ 0xffff00f4, $e . pack('N', 500) . 'more' ]) };
put 'vrd_records_cut.vrd', sub { my $e = vrd_edit(); vrd([ 0xffff00f4, $e . 'mo' ]) };
put 'vrd_ihl_bad.vrd', sub { vrd([ 0xffff00f5, ihl(5, 'abcd') . 'x' x 60 ]) };
put 'vrd_ihl_size.vrd', sub { vrd([ 0xffff00f5, ihl(5, 'abcd') . ihl(6, 'abcd', 8) ]) };
put 'vrd_ihl_next.vrd', sub { vrd([ 0xffff00f5, ihl(5, 'abcd') . ihl(6, 'abcd', 4, 80) ]) };
put 'vrd_block_size.vrd', sub { patch(vrd([ 0xffff00f4, vrd_edit() ], [ 0xffff00f3, 'x' x 10 ]), [ -78, pack 'N', 999 ]) };
put 'vrd_block_rest.vrd', sub { my $d = vrd([ 0xffff00f3, 'x' x 10 ]); my $n = length($d) - 0x5c + 3; substr($d, -0x40, 0) = 'abc'; patch($d, [ 24, pack 'N', $n ], [ -44, pack 'N', $n ]) };
put 'vrd_footer.vrd', sub { patch(vrd([ 0xffff00f4, vrd_edit() ]), [ -44, pack 'N', 99999 ]) };
put 'vrd_header.vrd', sub { patch(vrd([ 0xffff00f4, vrd_edit() ]), [ 0, 'XX' ]) };
# versions of the edit data (the first part has a length, the second one contains a length too)
foreach my $v (100, 200, 210, 300, 330, 340, 350, 351) {
    put "vrd_version_$v.vrd", sub {
        my $e = vrd_edit();
        my $len = unpack 'N', $e;
        my $rest = join '', map { chr(($_ * 7 + $v) % 5) } 1 .. 700;
        $e = substr($e, 4, $len);
        substr($e, 2, 2) = pack 'n', $v if $v > 200;
        $e = substr($e, 0, 0x272) . pack('N', 0) if $v == 100;
        substr($e, 2, 2) = pack 'n', $v;
        $e .= $rest if $v > 200;
        vrd([ 0xffff00f4, pack('N', length $e) . $e . "\0" x 4 ]);
    };
}
put 'vrd_trailer.jpg', sub { jpeg() . vrd([ 0xffff00f4, vrd_edit() ], [ 0xffff00f5, ihl(1, canon_exif()) ]) };

# DR4 data: [ TAG, FORMAT, DATA, FLAGS... ]...
sub dr4 {
    my ($order, @entries) = @_;
    my ($s, $l) = ($ciffShort{$order}, $ciffLong{$order});
    my $dir = $order x 2 . pack("${s}2${l}7", 4, 4, 6, 0x80000289, 3, 4, 5, scalar @entries, 0);
    my $pos = length($dir) + 28 * @entries;
    my $data = '';
    foreach (@entries) {
        my ($tag, $format, $val, @flags) = @$_;
        $dir .= pack "${l}7", $tag, $format, @flags ? @flags : (0, 0, 0), $pos + length $data, length $val;
        $data .= $val . "\0" x (-length($val) & 3);
    }
    return $dir . $data . "\0\0\0\0";
}
sub double { my ($order, @v) = @_; return join '', map { my $d = pack 'd', $_; $order eq 'MM' ? scalar reverse $d : $d } @v }
# DR4 data as the edit data of a VRD file
sub vrd_with_dr4 { my $d = shift; return vrd(@_, [ 0xffff00f7, pack('N', length $d) . $d . "\0\0\0\0" ]) }
sub dr4_entries {
    my $o = shift;
    my $l = $ciffLong{$o};
    return ([ 0x10002, 1, pack $l, 90 ], [ 0x10003, 13, double($o, 1.5) ], [ 0x10021, 2, "Style\0" ], [ 0x10101, 1, pack $l, 5 ], [ 0x20001, 13, double($o, 1e-200) ], [ 0x20101, 1, pack $l, 65535 ],
        [ 0x20125, 1, pack "${l}4", 1024, 2048, 2048, 1500 ], [ 0x20301, 1, pack $l, 0x99 ], [ 0x20302, 254, "\1\2\3\4" ], [ 0x20303, 9, pack $l, -2 & 0xffffffff ], [ 0x20304, 13, double($o, 0.25, -3) ],
        [ 0x20310, 255, 'unknown format' ], [ 0x20400, 255, pack "${l}*", 1, 0, 1, 2, 0, 0, 65535, 65535, (0) x 20 ], [ 0x20500, 1, pack($l, 1), 1, 0, 0 ], [ 0x20600, 13, double($o, 0.5), 0, 1, 1 ], [ 0x20670, 1, pack($l, 1), 1, 1, 1 ],
        [ 0x20702, 13, double($o, 2), 1, 2, 3 ], [ 0x20900, 2, "text\0" ], [ 0x99999, 8, pack "${l}2", 5, 6 ], [ 0x20a00, 24, pack "${l}4", 1, 2, 3, 4 ], [ 0x20910, 13, '' ], [ 0x30101, 33, pack "${l}*", 1 .. 12 ]);
}
put 'dr4_formats.dr4', sub { dr4('II', dr4_entries('II')) };
put 'dr4_version_5.dr4', sub { patch(dr4('II', dr4_entries('II')), [ 4, "\5" ]) };
put 'dr4_big_endian.vrd', sub { vrd_with_dr4(dr4('MM', dr4_entries('MM'))) };
put 'dr4_bad_count.dr4', sub { patch(dr4('II', [ 0x10002, 1, "\1\0\0\0" ]), [ 28, pack 'V', 500 ]) };
put 'dr4_bad_offset.dr4', sub { patch(dr4('II', [ 0x10002, 1, "\1\0\0\0" ], [ 0x10101, 1, "\1\0\0\0" ]), [ 36 + 20, pack 'V', 50000 ]) };
put 'dr4_short.vrd', sub { vrd_with_dr4('II' . 'x' x 20) };
put 'dr4_bad_order.vrd', sub { vrd_with_dr4('XX' . "\0" x 40) };
put 'dr4_cut.dr4', sub { substr image('CanonVRD.dr4'), 0, 1500 };

# ---- private data of the Adobe DNG Converter -----------------------------------------------

# DNGPrivateData with these records: [ TYPE, DATA ]...
sub adobe {
    return [ 0xc634, 'int8u', unpack 'C*', "Adobe\0" . join '', map { $$_[0] . pack('N', length $$_[1]) . $$_[1] . (length($$_[1]) & 1 ? "\0" : '') } @_ ];
}

# Maker notes of a JPEG image as such a record
sub adobe_notes {
    my ($order, $offset, $data) = maker_notes(@_);
    return [ 'MakN', $order . pack('N', $offset) . $data ];
}

foreach (qw(Canon Nikon Olympus Pentax Sony Panasonic FujiFilm Minolta Casio2 Sanyo Sigma Ricoh Kodak Leica1 Samsung GE)) {
    my $name = $_;
    -e "$images/$name.jpg" or next;
    put "adobe_makn_$name.dng", sub {
        my $jpg = image("$name.jpg");
        my ($make, $model) = ($name, 'Model');
        if ($jpg =~ /Exif\0\0(II|MM)/g) {
            my ($order, $exif) = ($1, substr $jpg, pos($jpg) - 2);
            my ($s, $l) = ($ciffShort{$order}, $ciffLong{$order});
            for my $i (0 .. unpack("x8$s", $exif) - 1) {
                my ($tag, undef, $len, $pos) = unpack 'x' . (10 + 12 * $i) . "$s$s$l$l", $exif;
                $make = substr $exif, $pos, $len - 1 if $tag == 0x10f and $len > 4;
                $model = substr $exif, $pos, $len - 1 if $tag == 0x110 and $len > 4;
            }
        }
        dng('MM', $make, $model, adobe(adobe_notes("$name.jpg")));
    };
}
# (Camera Raw puts 12 more bytes before maker notes from JPEG images)
put 'adobe_makn_12.dng', sub { my $n = adobe_notes('Canon.jpg'); substr($$n[1], 6, 0) = "\0\0\0\1" . 'x' x 8; dng('II', 'Canon', 'Canon EOS DIGITAL REBEL', adobe($n)) };
put 'adobe_makn_bad.dng', sub { dng('II', 'Canon', 'Canon EOS', adobe([ 'MakN', 'II' . pack('N', 100) . 'no maker notes at all' ], [ 'MakN', 'xx' ], [ 'MakN', 'XX' . 'y' x 20 ])) };

# CRW file as a flat list of its records
sub flat_ciff {
    my ($data, $start, $len) = @_;
    my $dir = $start + unpack 'V', substr $data, $start + $len - 4, 4;
    my @list;
    for my $i (0 .. unpack('v', substr $data, $dir, 2) - 1) {
        my ($tag, $size, $pos) = unpack 'vVV', substr $data, $dir + 2 + 10 * $i, 10;
        if ($tag & 0x4000) {
            push @list, pack('nN', $tag, 8) . substr $data, $dir + 4 + 10 * $i, 8;
        } elsif (($tag & 0x3800) == 0x2800 or ($tag & 0x3800) == 0x3000) {
            push @list, flat_ciff($data, $start + $pos, $size);
        } elsif ($tag != 0x2005 and $tag != 0x2007 and $tag != 0x2008) {
            push @list, pack('nN', $tag, $size) . substr $data, $start + $pos, $size;
        }
    }
    return @list;
}
sub adobe_crw { my $d = shift; my @l = flat_ciff($d, 26, length($d) - 26); return 'II' . pack('n', scalar @l) . join '', @l }
put 'adobe_crw.dng', sub { dng('II', 'Canon', 'Canon EOS DIGITAL REBEL', adobe([ 'CRW ', adobe_crw(image('CanonRaw.crw')) ])) };
put 'adobe_crw_types.dng', sub { dng('MM', 'Canon', 'Canon PowerShot G3', adobe([ 'CRW ', adobe_crw(ciff('II', 'CCDR', ciff_records('II'))) ])) };
put 'adobe_crw_extra.dng', sub { dng('MM', 'Canon', 'Canon PowerShot G3', adobe([ 'CRW ', adobe_crw(ciff('II', 'CCDR', ciff_records('II'))) . 'extra' ])) };
put 'adobe_crw_cut.dng', sub { my $d = adobe_crw(image('CanonRaw.crw')); dng('II', 'Canon', 'Canon EOS DIGITAL REBEL', adobe([ 'CRW ', substr $d, 0, length($d) - 30 ])) };
put 'adobe_crw_bad.dng', sub { dng('II', 'Canon', 'Canon EOS DIGITAL REBEL', adobe([ 'CRW ', 'XX' . 'y' x 10 ], [ 'CRW ', 'II' ])) };

sub adobe_mrw { my $d = image('Minolta.mrw'); return "MM\0\4" . substr $d, 8, unpack('x4N', $d) }
put 'adobe_mrw.dng', sub { dng('MM', 'Minolta Co., Ltd.', 'DiMAGE A2', adobe([ 'MRW ', adobe_mrw() ])) };
put 'adobe_mrw_bad.dng', sub { dng('MM', 'Minolta Co., Ltd.', 'DiMAGE A2', adobe([ 'MRW ', substr adobe_mrw(), 0, 50 ])) };

put 'adobe_raf.dng', sub {
    my $raf = image('FujiFilm.raf');
    my ($offset, $len) = unpack 'x92N2', $raf;
    my $dir = substr $raf, $offset, $len;
    my $second = pack 'Nn2n2n2N', 2, 0x100, 4, 3024, 4032, 0x9999, 4, 77;
    dng('II', 'FUJIFILM', 'FinePix S5Pro', adobe([ 'RAF ', 'MM' . pack('N', 5) . 'table' . pack('N', length $dir) . $dir . pack('N', length $second) . $second . pack('N', 0) ]));
};
put 'adobe_raf_bad.dng', sub { dng('II', 'FUJIFILM', 'FinePix S5Pro', adobe([ 'RAF ', 'MM' . pack('N', 5) . 'table' . pack('N', 8) . "\0\0\0\3abcd" . pack('N', 6) . "\0\0\4\0xx" ], [ 'RAF ', 'XX' ])) };

# The private IFD of Sony raw files with an encrypted IFD
sub adobe_sr2 {
    my ($order, $key) = @_;
    my $pos = 5000;    # (offset in the original file)
    my $idc = ifd($order, 0, [ 0x201, 'int32u', 100 ], [ 0x8000, 'int32u', 5 ]);
    my $sub = ifd($order, 0, [ 0x7300, 'int16u', 1, 2, 3, 4 ], [ 0x7303, 'int16s', 2400, 1024, 1024, 1700 ], [ 0x7310, 'int16u', 512, 512, 512, 512 ]);
    my $n = 6;
    my $rest = $pos + 2 + 12 * $n + 4;
    $sub = ifd($order, $rest, [ 0x7300, 'int16u', 1, 2, 3, 4 ], [ 0x7303, 'int16s', 2400, 1024, 1024, 1700 ], [ 0x7310, 'int16u', 512, 512, 512, 512 ]);
    my $sublen = length $sub;
    encrypt(\$sub, $key) if $key;
    my $l = $ciffLong{$order};
    my $dir = ifd($order, $pos, [ 0x7200, 'int32u', $rest ], [ 0x7201, 'int32u', $sublen ], [ 0x7221, 'undef', pack $l, $key ],
                  [ 0x7240, 'int32u', $rest + $sublen ], [ 0x7241, 'int32u', 0 ], [ 0x7250, 'int32u', 0 ]);
    return $order . pack('N', $pos) . $dir . $sub . ifd($order, $rest + $sublen, [ 0x201, 'int32u', 100 ], [ 0x8000, 'int32u', 5 ]);
}

# Encrypt data like the SR2SubIFD of Sony
sub encrypt {
    my ($dataPt, $key) = @_;
    my @pad;
    for (0 .. 3) {
        my $lo = ($key & 0xffff) * 0x0edd + 1;
        my $hi = ($key >> 16) * 0x0edd + ($key & 0xffff) * 0x02e9 + ($lo >> 16);
        $pad[$_] = $key = (($hi & 0xffff) << 16) + ($lo & 0xffff);
    }
    $pad[3] = ($pad[3] << 1 | ($pad[0] ^ $pad[2]) >> 31) & 0xffffffff;
    $pad[$_] = (($pad[$_ - 4] ^ $pad[$_ - 2]) << 1 | ($pad[$_ - 3] ^ $pad[$_ - 1]) >> 31) & 0xffffffff foreach 4 .. 0x7e;
    my $words = int(length($$dataPt) / 4);
    my @data = unpack "N$words", $$dataPt;
    for my $j (0 .. $words - 1) {
        my $i = 0x7f + $j;
        $data[$j] ^= $pad[$i & 0x7f] = $pad[($i + 1) & 0x7f] ^ $pad[($i + 65) & 0x7f];
    }
    substr($$dataPt, 0, 4 * $words) = pack 'N*', @data;
}
put 'adobe_sr2.dng', sub { dng('II', 'SONY', 'DSC-R1', adobe([ 'SR2 ', adobe_sr2('II', 0x12345678) ])) };
put 'adobe_sr2_big.dng', sub { dng('MM', 'SONY', 'DSC-R1', adobe([ 'SR2 ', adobe_sr2('MM', 0x12345678) ])) };
put 'adobe_sr2_bad.dng', sub { dng('II', 'SONY', 'DSC-R1', adobe([ 'SR2 ', 'II' ], [ 'SR2 ', 'XX' . 'y' x 10 ], [ 'SR2 ', "II\0\0\0\0\xff\xff" ])) };

# An IFD with the values between its entries, all in big-endian order except for the values
sub mutilated_ifd {
    my ($order, @tags) = @_;
    return $order . pack('n', scalar @tags) . join '', map {
        my ($tag, $format, @val) = @$_;
        my $data = values_of($order, $format, @val);
        pack('nnN', $tag, $formatCode{$format}, length($data) / ($formatSize{$format} || 4)) . $data
    } @tags;
}
my @panasonic = ([ 1, 'undef', '0200' ], [ 2, 'int16u', 4330 ], [ 3, 'int16u', 2751 ], [ 4, 'int16u', 5 ], [ 0x11, 'int16u', 256 ], [ 0x17, 'int16u', 100 ], [ 0x24, 'int16u', 500 ], [ 0x25, 'int16u', 256 ], [ 0x26, 'int16u', 400 ], [ 0x9999, 'rational64s', '-1/3' ]);
put 'adobe_pano.dng', sub { dng('II', 'Panasonic', 'DMC-LX3', adobe([ 'Pano', mutilated_ifd('II', @panasonic) ])) };
put 'adobe_pano_big.dng', sub { dng('MM', 'Panasonic', 'DMC-LX3', adobe([ 'Pano', mutilated_ifd('MM', @panasonic) ])) };
put 'adobe_koda.dng', sub {
    dng('MM', 'EASTMAN KODAK COMPANY', 'DCS Pro 14N', adobe([ 'Koda', mutilated_ifd('MM', [ 0, 'int8u', 1, 1, 0, 0 ], [ 3, 'rational64u', '29/8' ], [ 0x3e9, 'string', "file.dcr\0" ], [ 0x3f1, 'string', "Camera model: DCS\nISO speed: 100\n\0" ],
        [ 0x3fc, 'undef', 'x' x 6 . "\2\3" . 'y' x 12 ], [ 0x401, 'string', "12:34:56\0" ], [ 0x9999, 'double', 1.5, -2 ], [ 0x999a, 'float', 0.25 ] ) ]));
};
put 'adobe_leaf.dng', sub { dng('MM', 'Leaf', 'Aptus 22', adobe([ 'Leaf', mutilated_ifd('MM', [ 0x8602, 'undef', 'x' x 30 ], [ 0x8606, 'undef', "PKTS\0\0\0\1" . 'y' x 20 ], [ 0x9999, 'int32s', -5 ]) ])) };
put 'adobe_ifd_bad.dng', sub {
    my $good = mutilated_ifd('II', @panasonic);
    dng('II', 'Panasonic', 'DMC-LX3', adobe([ 'Pano', substr $good, 0, 40 ], [ 'Pano', patch($good, [ 4 + 12 + 2, "\0\x63" ]) ], [ 'Pano', 'II' ], [ 'Pano', 'XX' . 'y' x 20 ], [ 'Pano', "II\0\2" . "\0" x 30 ]));
};
put 'adobe_unknown.dng', sub { dng('II', 'Any', 'Camera', adobe([ 'What', 'some data' ], adobe_notes('Canon.jpg'), [ 'Odd ', 'x' ])) };
put 'adobe_corrupt.dng', sub { my $a = adobe([ 'What', 'some data!' ]); push @$a, 1, 2, 3; dng('II', 'Any', 'Camera', $a) };
put 'adobe_all.dng', sub { dng('II', 'Canon', 'Canon EOS DIGITAL REBEL', adobe(adobe_notes('Canon.jpg'), [ 'CRW ', adobe_crw(image('CanonRaw.crw')) ], [ 'MRW ', adobe_mrw() ], [ 'Pano', mutilated_ifd('II', @panasonic) ])) };

# OriginalRawFileData with these parts (undef for none)
sub original_raw {
    my $data = '';
    for my $i (0 .. $#_) {
        my $part = $_[$i];
        if (not defined $part) {
            $data .= pack 'N', 0;
        } elsif ($i & 2) {
            $data .= $part;
        } else {
            my @blocks = map { Compress::Zlib::compress($_) } unpack '(a65536)*', $part;
            my @pos = (4 * (@blocks + 2));
            push @pos, $pos[-1] + length $_ foreach @blocks;
            $data .= pack('N*', length $part, @pos) . join '', @blocks;
        }
    }
    return [ 0xc68b, 'string', "file.crw\0" ], [ 0xc68c, 'undef', $data ];
}
put 'original_raw.dng', sub { dng('II', 'Canon', 'Canon EOS 10D', original_raw('raw image' x 20000, 'resource', 'CRW ', 'CanR', 'a thumbnail', undef, 'JPEG', 'ogle')) };
put 'original_raw_big.dng', sub { dng('MM', 'Canon', 'Canon EOS 10D', original_raw('raw image', undef, 'CR2 ', undef)) };
put 'original_raw_cut.dng', sub { my @t = original_raw('raw image' x 20000, 'resource'); substr($t[1][2], -20) = ''; dng('II', 'Canon', 'Canon EOS 10D', @t) };
put 'original_raw_bad.dng', sub { my @t = original_raw('raw image', 'resource', 'CRW '); substr($t[1][2], 16, 4) = 'xxxx'; dng('II', 'Canon', 'Canon EOS 10D', @t) };
put 'original_raw_short.dng', sub { dng('II', 'Canon', 'Canon EOS 10D', [ 0xc68c, 'undef', pack 'N2', 100000, 5 ]) };

# ---- IPTC ----------------------------------------------------------------------------------

# IPTC data: [ RECORD, DATASET, DATA, LENGTH_SIZE ]...
sub iptc {
    return join '', map {
        my ($rec, $tag, $data, $size) = @$_;
        my $len = $size ? pack('n', 0x8000 | $size) . substr(pack('N2', 0, length $data), -$size) : pack 'n', length $data;
        pack('C3', 0x1c, $rec, $tag) . $len . $data
    } @_;
}

# A Photoshop resource. The name may have any length.
sub irb {
    my ($id, $data, $name, $type) = @_;
    $name = '' unless defined $name;
    $name = chr(length $name) . $name;
    $name .= "\0" if length($name) & 1;
    return ($type || '8BIM') . pack('n', $id) . $name . pack('N', length $data) . $data . (length($data) & 1 ? "\0" : '');
}
sub photoshop { return [ 0xed, "Photoshop 3.0\0" . join '', @_ ] }

my @iptc = ([ 1, 0, "\0\4" ], [ 1, 90, "\x1b%G" ], [ 2, 0, "\0\4" ], [ 2, 5, "Titel \xc3\xa9" ], [ 2, 25, 'one' ], [ 2, 25, 'two' ], [ 2, 55, '20200102' ], [ 2, 60, '030405+0100' ], [ 2, 80, 'me' ]);
put 'iptc_utf8.jpg', sub { jpeg(photoshop(irb(0x404, iptc(@iptc)))) };
put 'iptc_latin.jpg', sub { jpeg(photoshop(irb(0x404, iptc([ 2, 0, "\0\4" ], [ 2, 5, "Titel \xe9" ], [ 2, 25, "\xfcber" ])))) };
put 'iptc_charset.jpg', sub { jpeg(photoshop(irb(0x404, iptc([ 1, 90, "\x1b-A" ], [ 2, 5, "Titel \xe9" ], [ 2, 25, "\xfcber" ])))) };
put 'iptc_records.jpg', sub {
    jpeg(photoshop(irb(0x404, iptc(
        [ 1, 0, "\0\4" ], [ 1, 5, 'dest' ], [ 1, 20, "\0\1" ], [ 1, 30, 'service' ], [ 1, 40, '12345678' ], [ 1, 50, 'product' ], [ 1, 60, '5' ], [ 1, 70, '20200102' ], [ 1, 80, '030405' ], [ 1, 100, 'unique' ], [ 1, 120, "\0\2" ],
        [ 2, 0, "\0\4" ], [ 2, 3, '04:Data' ], [ 2, 4, '001:Current' ], [ 2, 8, '01' ], [ 2, 10, '9' ], [ 2, 12, 'IPTC:01000000:subject' ], [ 2, 42, '01' ], [ 2, 47, '20200102' ], [ 2, 63, '030405-0530' ], [ 2, 75, 'b' ], [ 2, 100, 'USA' ],
        [ 2, 125, 'x' x 50 ], [ 2, 130, '3Y' ], [ 2, 131, 'L' ], [ 2, 150, '1M' ], [ 2, 184, 'job' ], [ 2, 200, "\0\1" ], [ 2, 201, "\0\2" ], [ 2, 202, "\xff\xd8\xff\xd9" ], [ 2, 231, 'history' ], [ 2, 255, 'unknown' ],
        [ 3, 0, "\0\4" ], [ 3, 10, "\0\1\0\2\1\3\0\4" ], [ 3, 20, "\2\0" ], [ 3, 55, "\1" ], [ 3, 84, "\0\3" ], [ 3, 120, "\0\5" ],
        [ 7, 10, "\1" ], [ 7, 90, "\0\0\1\0" ], [ 8, 10, 'image data' ], [ 9, 10, "\0\0\0\5" ], [ 240, 1, 'fotostation' ], [ 5, 5, 'unknown record' ], [ 0, 1, 'record 0' ]))));
};
put 'iptc_unordered.jpg', sub { jpeg(photoshop(irb(0x404, iptc([ 2, 80, 'me' ], [ 2, 5, 'title' ], [ 1, 90, "\x1b%G" ], [ 2, 25, "\xc3\xbcber" ], [ 3, 20, "\1\0" ], [ 2, 25, 'two' ])))) };
put 'iptc_long.jpg', sub { jpeg(photoshop(irb(0x404, iptc([ 2, 5, 'one byte', 1 ], [ 2, 80, 'two bytes', 2 ], [ 2, 85, 'four', 4 ], [ 2, 120, 'c' x 40000 ], [ 2, 122, 'eight', 8 ])))) };
put 'iptc_long_bad.jpg', sub { jpeg(photoshop(irb(0x404, iptc([ 2, 5, 'title' ]) . "\x1c\2\x78\x80\x09" . 'x' x 30))) };
put 'iptc_cut.jpg', sub { jpeg(photoshop(irb(0x404, iptc([ 2, 5, 'title' ], [ 2, 80, 'me' ]) . "\x1c\2\x78\0\x50" . 'short'))) };
put 'iptc_marker.jpg', sub { jpeg(photoshop(irb(0x404, iptc([ 2, 5, 'title' ]) . 'garbage' . iptc([ 2, 80, 'me' ])))) };
put 'iptc_padding.jpg', sub { jpeg(photoshop(irb(0x404, iptc([ 2, 5, 'title' ]) . "\0" x 6))) };
put 'iptc_empty.jpg', sub { jpeg(photoshop(irb(0x404, ''))) };
put 'iptc_two.jpg', sub { jpeg(photoshop(irb(0x404, iptc([ 2, 5, 'first' ])), irb(0x404, iptc([ 2, 5, 'second' ])))) };
foreach my $order (qw(II MM)) {
    my $data = iptc([ 2, 5, 'in TIFF' ], [ 2, 25, 'word' ]);
    $data .= "\0" x (-length($data) & 3);
    put "iptc_tiff_$order.tif", sub { tiff($order, [ 0x83bb, 'int32u', unpack $order eq 'II' ? 'V*' : 'N*', $data ]) };
    put "iptc_tiff_swapped_$order.tif", sub { tiff($order, [ 0x83bb, 'int32u', unpack $order eq 'II' ? 'N*' : 'V*', $data ]) };
    put "iptc_tiff_undef_$order.tif", sub { tiff($order, [ 0x83bb, 'undef', $data . "\0\0" ]) };
    put "iptc_tiff_photoshop_$order.tif", sub { tiff($order, [ 0x8649, 'int8u', unpack 'C*', irb(0x404, $data) . irb(0x425, 'x' x 16) ]) };
}
put 'iptc_digest.jpg', sub { require Digest::MD5; my $d = iptc([ 2, 0, "\0\4" ], [ 2, 5, 'title' ]); jpeg(photoshop(irb(0x404, $d), irb(0x425, Digest::MD5::md5($d)))) };
put 'iptc_digest_old.jpg', sub { jpeg(photoshop(irb(0x404, iptc([ 2, 0, "\0\4" ], [ 2, 5, 'title' ])), irb(0x425, 'x' x 16))) };

# ---- Photoshop resources -------------------------------------------------------------------

my $resolution = pack 'Nn2Nn2', 300 << 16, 1, 1, 150 << 16, 2, 1;
my $slices = pack('N*', 6, 0, 0, 100, 200) . pack('N', 5) . "\0p\0i\0c\0t\0." . pack 'N', 3;
put 'irb_types.jpg', sub {
    jpeg(photoshop(irb(0x3ed, $resolution), irb(0x3f3, "\0\1\0\0\0\0\0\0\1"), irb(0x406, pack 'n4', 65535, 0, 0, 1), irb(0x406, pack 'n4', 8, 1, 2, 0), irb(0x40a, "\1", 'copyright'), irb(0x40b, 'http://x.y/'),
        irb(0x40d, pack 'N', 90), irb(0x40c, 'x' x 28 . "\xff\xd8thumb"), irb(0x409, 'x' x 28 . 'raw thumb'), irb(0x414, pack 'N', 7), irb(0x416, pack 'n', 5), irb(0x417, pack 'n', 3), irb(0x419, pack 'N', 30), irb(0x41a, $slices),
        irb(0x41e, pack 'N', 0), irb(0x421, pack('NC', 1, 1) . pack('N', 3) . "\0a\0b\0c" . pack('N', 2) . "\0d\0e" . pack 'N', 1), irb(0x425, "\xab" x 16), irb(0x426, pack 'n', 0), irb(0x428, pack 'N3', 1, 0x3ff00000, 0),
        irb(0x7d1, 'x' x 26, 'clip'), irb(0xbb7, "\4path"), irb(0x2710, 'x' x 9), irb(0x9999, 'unknown'), irb(0x3f3, 'other', 'n', 'PHUT'), irb(0x404, 'x', '', 'AgHg'), irb(0x404, 'x', '', 'DCSR'), irb(0x404, 'x', '', 'MeSa')));
};
put 'irb_names.jpg', sub { jpeg(photoshop(irb(0x40a, "\1", 'a'), irb(0x40a, "\0", 'four'), irb(0x40b, 'odd', 'name with 17 char'), irb(0x40b, 'url', 'n' x 255))) };
put 'irb_bad_type.jpg', sub { jpeg(photoshop(irb(0x40a, "\1"), 'XXXX' . irb(0x40b, 'url'))) };
put 'irb_bad_size.jpg', sub { jpeg(photoshop(irb(0x40a, "\1"), "8BIM\4\x0b\0\0\0\0\1\0url")) };
put 'irb_bad_name.jpg', sub { jpeg(photoshop(irb(0x40a, "\1"), "8BIM\4\x0b\x50name")) };
put 'irb_cut.jpg', sub { jpeg(photoshop(irb(0x40a, "\1"), "8BIM\4")) };
put 'irb_padding.jpg', sub { jpeg(photoshop(irb(0x40a, "\1"), "\0" x 5)) };
put 'irb_odd_end.jpg', sub { my $r = irb(0x40b, 'odd'); chop $r; jpeg(photoshop(irb(0x40a, "\1"), $r)) };
put 'irb_two.jpg', sub { my $r = irb(0x40b, 'http://a/') . irb(0x404, iptc(@iptc)) . irb(0x40a, "\1"); jpeg([ 0xed, "Photoshop 3.0\0" . substr($r, 0, 40) ], [ 0xed, "Photoshop 3.0\0" . substr($r, 40) ]) };
put 'irb_old.jpg', sub { jpeg([ 0xed, 'Adobe_Photoshop2.5:' . "\0" x 5 . irb(0x40a, "\1") ], [ 0xed, 'Adobe_CM' . 'x' x 10 ], [ 0xed, iptc([ 2, 5, 'without header' ]) ]) };
