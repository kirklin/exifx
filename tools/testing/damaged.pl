#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Make TIFF and EXIF data with all kinds of errors and rare features. The test images of
# ExifTool have only few of them, but much of the code that reads IFDs deals with nothing else.
#
# usage: damaged.pl OUTPUT_DIR [NAME...]
#
# Each file is made in both byte orders.

use strict;
use warnings;

our $big;    # the current byte order

sub u16 { return pack $big ? 'n*' : 'v*', @_ }
sub u32 { return pack $big ? 'N*' : 'V*', @_ }
sub u64 { return join '', map { $big ? u32(int($_ / 2**32), $_ % 2**32) : u32($_ % 2**32, int($_ / 2**32)) } @_ }

my @size = (0, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8, 4, 2, 8, 8, 8, 8);
my %format = (
    byte => 1, string => 2, short => 3, long => 4, rational => 5, sbyte => 6, undef => 7,
    sshort => 8, slong => 9, srational => 10, float => 11, double => 12, ifd => 13,
    unicode => 14, complex => 15, long8 => 16, slong8 => 17, ifd8 => 18, utf8 => 129,
);

# Values as they are in a file
sub values_of {
    my ($format, @vals) = @_;
    return $vals[0] if $format =~ /^(string|undef|utf8)$/;
    return pack 'C*', map { $_ & 0xff } @vals if $format =~ /byte$/;
    return u16(map { $_ & 0xffff } @vals) if $format =~ /short$/;
    return join '', map { u32(map { $_ & 0xffffffff } m{(-?\d+)/(-?\d+)}) } @vals if $format =~ /rational$/;
    return pack $big ? 'f>*' : 'f<*', @vals if $format eq 'float';
    return pack $big ? 'd>*' : 'd<*', @vals if $format eq 'double';
    return u64(@vals) if $format =~ /8$/;
    return u32(map { $_ & 0xffffffff } @vals);
}

# Entry of an IFD
# Inputs: 0) tag ID, 1) name or number of the format, 2) value or list of values,
#         3-N) options: count => number of values in the entry
#                       offset => stored in the place of the value or its offset
sub entry {
    my ($id, $format, $val, %opts) = @_;
    my @vals = ref $val eq 'ARRAY' ? @$val : $val;
    my $data = $format =~ /^\d+$/ ? $vals[0] : values_of($format, @vals);
    my $number = $format{$format} || $format;
    my $size = $size[$number > 18 ? 1 : $number] || 1;
    return { id => $id, format => $number, data => $data, count => length($data) / $size, %opts };
}

# Build an IFD followed by its values
# Inputs: 0) position, 1) list of entries, 2) offset of the next IFD (undef for none at all),
#         3) true for BigTIFF
# A value may be a function that gets its position and returns the data (for sub-directories).
sub ifd {
    my ($pos, $entries, $next, $big_tiff) = @_;
    my ($field, $entry_size) = $big_tiff ? (8, 20) : (4, 12);
    my $offset = $big_tiff ? \&u64 : \&u32;
    my $ifd = $big_tiff ? u64(scalar @$entries) : u16(scalar @$entries);
    my $end = $pos + length($ifd) + $entry_size * @$entries + (defined $next ? $field : 0);
    my $data = '';
    foreach my $e (@$entries) {
        $data .= "\0" if ($end + length $data) & 1;
        my $value = $$e{data};
        my $where = $end + length $data;
        my $count = $$e{count};
        if ($$e{sub}) {
            # sub-directory: the offset is the value
            my $sub = $$e{sub}->($where);
            $count = length $sub unless defined $count;
            $data .= $sub;
            $value = $offset->($where);
        } elsif (length $value > $field) {
            $data .= $value;
            $value = $offset->($where);
        }
        $value = $offset->($$e{offset}) if defined $$e{offset};
        $value .= "\0" x ($field - length $value);
        $ifd .= u16($$e{id}, $$e{format}) . $offset->($count) . $value;
    }
    $ifd .= $offset->($next) if defined $next;
    return $ifd . $data;
}

# Entry for a sub-directory with some entries
sub sub_ifd {
    my ($id, $entries, %opts) = @_;
    return { id => $id, format => 4, count => 1, sub => sub { ifd($_[0], $entries, 0) }, %opts };
}

# Entry with maker notes
# Inputs: 0) header, 1) list of entries, 2-N) options:
#         own => true if offsets are relative to the start of the maker notes
#         shift => error of all offsets, order => byte order if it isn't that of the file,
#         footer => function that gets the position of the maker notes and returns more data
sub maker_notes {
    my ($header, $entries, %opts) = @_;
    return { id => 0x927c, format => 7, sub => sub {
        my $pos = shift;
        local $big = $opts{order} eq 'MM' if $opts{order};
        my $base = ($opts{own} ? 0 : $pos) + ($opts{shift} || 0);
        my $footer = $opts{footer} ? $opts{footer}->($pos) : '';
        $header = $header->() if ref $header;
        return $header . ifd($base + length $header, $entries, 0) . $footer;
    } };
}

# EXIF data of a camera with maker notes
sub camera {
    my ($make, $model, $notes) = @_;
    return tiff([
        entry(0x10f, 'string', "$make\0"), entry(0x110, 'string', "$model\0"),
        sub_ifd(0x8769, [ $notes, entry(0x9286, 'undef', "ASCII\0\0\0A comment"), entry(0xa001, 'short', 1) ]),
    ]);
}

sub header { return ($big ? 'MM' : 'II') . u16($_[0] || 42) . u32($_[1] || 8) }

# TIFF file with one IFD
sub tiff { my ($entries, $next) = @_; return header() . ifd(8, $entries, @_ > 1 ? $next : 0) }

# JPEG image with an EXIF segment
sub jpeg {
    my ($tiff, $after) = @_;
    my $exif = "Exif\0\0$tiff";
    return "\xff\xd8\xff\xe1" . pack('n', length($exif) + 2) . $exif .
        "\xff\xc0\0\x0b\x08\0\x10\0\x10\x01\x01\x11\0\xff\xda\0\x08\x01\x01\0\0\x3f\0\x12\x34\xff\xd9" .
        ($after || '');
}

# Tags that every TIFF image has
sub image {
    my %more = @_;
    my %tags = (
        0x100 => entry(0x100, 'short', 16),
        0x101 => entry(0x101, 'short', 4),
        0x102 => entry(0x102, 'short', 8),
        0x103 => entry(0x103, 'short', 1),
        0x106 => entry(0x106, 'short', 1),
        0x111 => entry(0x111, 'undef', 'x' x 64, format => 4, count => 1),
        0x115 => entry(0x115, 'short', 1),
        0x116 => entry(0x116, 'short', 4),
        0x117 => entry(0x117, 'long', 64),
        0x11a => entry(0x11a, 'rational', '72/1'),
        0x11b => entry(0x11b, 'rational', '72/1'),
        0x128 => entry(0x128, 'short', 2),
        %more,
    );
    return map { $tags{$_} || () } sort { $a <=> $b } keys %tags;
}

my $make = entry(0x10f, 'string', "Test Camera\0");
my $model = entry(0x110, 'string', "Model with a long name\0");
my $software = entry(0x131, 'string', "Test 1.0\0");

my %files = (
    'image.tif' => sub { tiff([ image() ]) },

    # ---- the directory

    # (the first entry with an invalid format makes the IFD invalid)
    'format-first.tif' => sub { tiff([ entry(0x10f, 0x1234, 'abc'), $model ]) },
    'format-other.tif' => sub { tiff([ $make, entry(0x110, 77, 'abc'), $software ]) },
    'format-zeros.tif' => sub { tiff([ $make, (entry(0, 0, "\0", count => 0)) x 3, $software ]) },
    'format-many.tif' => sub { tiff([ $make, map({ entry($_, 99, 'abcd') } 0x200 .. 0x210), $software ]) },
    'format-16.tif' => sub { tiff([ $make, entry(0x110, 'long8', 1234567890123), $software ]) },
    'empty.tif' => sub { tiff([]) },
    'no-next.tif' => sub { tiff([ $make, entry(0x112, 'short', 1) ], undef) },
    'no-next-2.tif' => sub { header() . ifd(8, [ entry(0x112, 'short', 1) ], undef) . "\0\0" },
    'no-next-3.tif' => sub { header() . ifd(8, [ entry(0x112, 'short', 1) ], undef) . "\0\0\0" },
    'short-dir.tif' => sub { substr(tiff([ entry(0x112, 'short', 1), map { entry($_, 'short', 1) } 0x200 .. 0x208 ]), 0, 90) },
    'dir-outside.tif' => sub { header(42, 5000) . 'x' x 100 },
    'dir-odd.tif' => sub { header(42, 9) . "\0" . ifd(9, [ $make, $model ], 0) },
    'cut.tif' => sub { substr(tiff([ image() ]), 0, 120) },
    'only-header.tif' => sub { header() },
    'offset-small.tif' => sub { header(42, 4) . 'x' x 50 },

    # ---- several directories

    'loop.tif' => sub { tiff([ $make ], 8) },
    'loop-2.tif' => sub { header() . ifd(8, [ entry(0x112, 'short', 1) ], 26) . ifd(26, [ entry(0x112, 'short', 3) ], 8) },
    'next-outside.tif' => sub { tiff([ $make, $model ], 100000) },
    'next-inside.tif' => sub { tiff([ $make, $model ], 10) },
    'pages.tif' => sub {
        my $data = header();
        foreach my $page (0 .. 3) {
            my $entries = [
                entry(0xfe, 'long', 2), image(), entry(0x129, 'short', [ $page, 4 ]),
                entry(0x131, 'string', "Page $page\0")
            ];
            my $ifd = ifd(length $data, $entries, 0);
            $ifd = ifd(length $data, $entries, length($data) + length $ifd) if $page < 3;
            $data .= $ifd;
        }
        return $data;
    },
    'pages-old.tif' => sub {
        my $first = ifd(8, [ entry(0xff, 'short', 3), $make ], 0);
        my $next = 8 + length $first;
        return header() . ifd(8, [ entry(0xff, 'short', 3), $make ], $next) . ifd($next, [ entry(0xff, 'short', 3), $model ], 0);
    },
    'exif.tif' => sub {
        my $interop = sub_ifd(0xa005, [ entry(1, 'string', "R98\0"), entry(2, 'undef', '0100') ]);
        my $exif = sub_ifd(0x8769, [
            entry(0x829a, 'rational', '1/250'), entry(0x829d, 'rational', '28/10'), entry(0x8827, 'short', [ 100, 200 ]),
            entry(0x9000, 'undef', '0231'), entry(0x9003, 'string', "2003:12:04 06:46:52\0"),
            entry(0x9101, 'undef', "\1\2\3\0"), entry(0x9204, 'srational', '-1/3'),
            entry(0x9286, 'undef', "ASCII\0\0\0A comment  "), entry(0x9290, 'string', "25\0"), $interop,
            entry(0xa300, 'undef', "\3"), entry(0xa302, 'undef', u16(2, 2) . "\0\1\1\2"),
            entry(0xa432, 'rational', [ '24/1', '70/1', '28/10', '0/0' ]),
        ]);
        my $gps = sub_ifd(0x8825, [
            entry(0, 'byte', [ 2, 3, 0, 0 ]), entry(1, 'string', "N\0"), entry(2, 'rational', [ '40/1', '26/1', '463/10' ]),
            entry(3, 'string', "W\0"), entry(4, 'rational', [ '79/1', '58/1', '56/1' ]), entry(5, 'byte', 1),
            entry(6, 'rational', '1234/10'), entry(7, 'rational', [ '14/1', '27/1', '724/100' ]),
            entry(0x1b, 'undef', "ASCII\0\0\0GPS"), entry(0x1d, 'string', "2003:12:04\0"),
        ]);
        return tiff([ $make, $model, $exif, $gps ]);
    },
    'exif-twice.tif' => sub {
        my $data = tiff([ $make, sub_ifd(0x8769, [ entry(0x829d, 'rational', '28/10') ]), entry(0x8825, 'long', 0) ]);
        # (GPS and Exif have the same offset)
        substr($data, 8 + 2 + 24 + 8, 4) = substr($data, 8 + 2 + 12 + 8, 4);
        return $data;
    },
    'sub-outside.tif' => sub { tiff([ $make, entry(0x8769, 'long', 100000), entry(0x8825, 'long', 0), $software ]) },
    'sub-negative.tif' => sub { tiff([ $make, entry(0x8769, 'long', 0xfffffff0), entry(0x8825, 'slong', -5) ]) },
    'sub-format.tif' => sub { tiff([ $make, entry(0x8769, 'float', 1.5), entry(0x8825, 'string', "8\0"), $software ]) },
    'sub-empty.tif' => sub { tiff([ $make, entry(0x8769, 'long', []), entry(0x8825, 'long', [], count => 0, offset => 8) ]) },
    'sub-ifds.tif' => sub {
        my $sub = sub { my $n = shift; [ entry(0xfe, 'long', 1), entry(0x100, 'short', $n), entry(0x103, 'short', 7) ] };
        my $n = 13;    # (more than are allowed)
        my $ifd = sub { ifd(8, [ $make, entry(0x14a, 'long', [ @_ ]) ], 0) };
        my $pos = 8 + length $ifd->((0) x $n);
        my @subs = map { ifd(0, $sub->($_), 0) } 1 .. $n;
        my @offsets = map { $pos + ($_ - 1) * length $subs[0] } 1 .. $n;
        return header() . $ifd->(@offsets) . join '', @subs;
    },
    'sub-ifds-ifd.tif' => sub {
        my $sub = [ entry(0xfe, 'long', 1), image() ];
        return tiff([ $make, sub_ifd(0x14a, $sub, format => 13), sub_ifd(0x190, $sub, format => 13), sub_ifd(0x9c00, $sub, format => 13) ]);
    },
    'sub-ifd-chain.tif' => sub {
        # (the next IFD of a SubIFD)
        my $data = header() . ifd(8, [ $make, sub_ifd(0x14a, [ entry(0x100, 'short', 1) ]) ], 0);
        my $next = ifd(length $data, [ entry(0x100, 'short', 2) ], 0);
        my $pos = length($data) - 4;
        substr($data, $pos, 4) = u32(length $data);
        return $data . $next;
    },
    'sub-ifd-chain-bad.tif' => sub {
        my $data = header() . ifd(8, [ $make, sub_ifd(0x14a, [ entry(0x100, 'short', 1) ]) ], 0);
        substr($data, length($data) - 4, 4) = u32(12);
        return $data;
    },

    # ---- values

    'value-outside.tif' => sub { tiff([ $make, entry(0x110, 'string', "Model name\0", offset => 100000), $software ]) },
    'value-cut.tif' => sub { substr(tiff([ $make, $software, $model ]), 0, -10) },
    'value-in-header.tif' => sub { tiff([ $make, entry(0x110, 'string', "Model name\0", offset => 2), $software ]) },
    'value-in-ifd.tif' => sub { tiff([ $make, entry(0x110, 'string', "Model name\0", offset => 14), $software ]) },
    'value-overlap.tif' => sub { tiff([ $make, entry(0x110, 'string', "Model name\0", offset => 53), $software ]) },
    'value-odd.tif' => sub { tiff([ entry(0x10f, 'string', "Test\0", offset => 27) ]) . 'Camera name' . "\0" },
    'value-same.tif' => sub {
        tiff([ entry(0x10f, 'string', "Test Camera\0", offset => 50), entry(0x110, 'string', "Test Camera\0") ]);
    },
    'size-huge.tif' => sub { tiff([ $make, entry(0x110, 'string', 'abcde', count => 0x80000001), entry(0xc000, 'double', 1, count => 0x20000000), $software ]) },
    'size-large.tif' => sub { tiff([ $make, entry(0x110, 'string', 'abcde', count => 12000000), entry(0xc000, 'undef', 'abcde', count => 12000000), $software ]) },
    'sequence.tif' => sub { tiff([ $software, $make, $make, $model, entry(0x112, 'short', 1), entry(0x100, 'short', 16) ]) },
    'strings.tif' => sub {
        tiff([
            entry(0x10d, 'string', "no terminator"), entry(0x10e, 'string', "two\0strings\0\0"), entry(0x10f, 'undef', "undefined\0"),
            entry(0x110, 'string', "  spaces  \0"), entry(0x131, 'string', "\xe9\xc3\xa9\xff\0"), entry(0x132, 'string', "\0\0\0\0\0\0"),
            entry(0x13b, 'string', "", offset => 0), entry(0x13c, 'string', 'abcd'), entry(0x8298, 'string', "Photographer\0Editor\0"),
            entry(0x9c9b, 'byte', [ unpack 'C*', "T\0i\0t\0l\0e\0\0\0" ]), entry(0xc000, 'string', "a\nb\tc\x7f\0"),
            entry(0xc614, 'utf8', "utf8 \xc3\xa9\0"), entry(0xc615, 'byte', [ unpack 'C*', "caf\xe9\0" ]),
        ]);
    },
    'dates.tif' => sub {
        tiff([
            entry(0x132, 'string', "2003:12:04 06:46:52\0"),
            sub_ifd(0x8769, [
                entry(0x9003, 'string', "2003-12-04T06:46:52\0"), entry(0x9004, 'string', "    :  :     :  :  \0"),
                entry(0x9010, 'string', "+05:00\0"), entry(0x9011, 'string', "Z\0"), entry(0x9290, 'string', "123\0"),
                entry(0x9291, 'string', "   \0"), entry(0x9292, 'string', "5 \0"),
            ]),
            sub_ifd(0x8825, [ entry(7, 'rational', [ '25/1', '61/1', '0/0' ]), entry(0x1d, 'string', "20031204\0") ]),
        ]);
    },
    'numbers.tif' => sub {
        tiff([
            entry(0x100, 'byte', 200), entry(0x101, 'slong', -1), entry(0x102, 'short', [ 8, 8, 8 ]),
            entry(0x112, 'long', 6), entry(0x11a, 'rational', '0/0'), entry(0x11b, 'rational', '5/0'),
            entry(0xc000, 'byte', [ 1, 2, 3, 4, 5 ]), entry(0xc001, 'sbyte', [ -1, -128, 127 ]),
            entry(0xc002, 'sshort', [ -1, -32768, 5 ]), entry(0xc003, 'slong', [ -1, 2147483647, -2147483647 ]),
            entry(0xc004, 'srational', [ '-1/3', '1/-3', '5/0', '0/0' ]), entry(0xc005, 'float', [ 1.1, -0.0, 1e30, 9**9**9 ]),
            entry(0xc006, 'double', [ 1.1, 1e-300, -9**9**9 ]), entry(0xc007, 'undef', "\x05"), entry(0xc008, 'undef', "\1\2\3\4\5\0"),
            entry(0xc009, 'long', 4294967295), entry(0xc00a, 'rational', [ '4294967295/1', '1/4294967295' ]),
            entry(0xc00b, 'ifd', 8), entry(0xc00c, 'short', []), entry(0xc00d, 'long', [ 1, 2 ], count => 1),
        ]);
    },
    'arrays.tif' => sub {
        tiff([
            entry(0x140, 'short', [ (0 .. 255) x 3 ]), entry(0xc000, 'short', [ 1 .. 501 ]), entry(0xc001, 'float', [ 1 .. 600 ]),
            entry(0xc002, 'undef', 'abc' x 200), entry(0xc003, 'byte', [ (1 .. 100) x 7 ]),
        ]);
    },
    'arrays-huge.tif' => sub {
        tiff([
            entry(0x12d, 'short', [ (1) x 196608 ]), entry(0x140, 'short', [ (2) x 196608 ]), entry(0xc000, 'byte', [ (3) x 100001 ]),
            entry(0xc001, 'byte', [ (4) x 2000001 ]), entry(0xc68c, 'byte', [ (5) x 100001 ]),
        ]);
    },
    'photoshop-raw.tif' => sub {
        tiff([
            $make, entry(0xfde8, 'string', "Owner's Name: Fred\0"), entry(0xfde9, 'string', "Serial Number: 123: 4\0"),
            entry(0xfdea, 'string', "no value\0"), entry(0xfe4c, 'string', "Raw File: a.crw\0"), entry(0xfe54, 'string', "?: x\0"),
        ]);
    },
    'binary.tif' => sub {
        tiff([
            $make, entry(0x2bc, 'byte', [ unpack 'C*', '<x:xmpmeta xmlns:x="adobe:ns:meta/"></x:xmpmeta>' ]),
            entry(0x83bb, 'undef', "\x1c\x02\x05\0\x05Title"), entry(0x8649, 'byte', [ unpack 'C*', "8BIM\x04\x0c\0\0\0\0\0\0" ]),
            entry(0x8773, 'undef', 'x' x 40), entry(0x9c00, 'undef', 'x' x 40), entry(0xc4a5, 'undef', "PrintIM\0" . '0300' . "\0\0\0\0"),
        ]);
    },

    # ---- image data

    'strips.tif' => sub {
        my $strips = 'x' x 64;
        tiff([ image(
            0x111 => entry(0x111, 'long', [ 8, 40, 72 ]), 0x116 => entry(0x116, 'short', 2), 0x117 => entry(0x117, 'long', [ 32, 32 ]),
        ) ]) . $strips;
    },
    'strips-outside.tif' => sub {
        tiff([ image(0x111 => entry(0x111, 'long', [ 0, 100000 ]), 0x116 => entry(0x116, 'short', 2), 0x117 => entry(0x117, 'long', [ 32, 0 ])) ]);
    },
    'strips-size.tif' => sub { tiff([ image(0x117 => entry(0x117, 'short', 10)) ]) },
    'strips-missing.tif' => sub { tiff([ image(0x117 => undef) ]) },
    'strips-format.tif' => sub { tiff([ image(0x111 => entry(0x111, 'double', 100), 0x117 => entry(0x117, 'string', "64\0")) ]) },
    'tiles.tif' => sub {
        tiff([ image(
            0x111 => undef, 0x116 => undef, 0x117 => undef, 0x142 => entry(0x142, 'short', 16), 0x143 => entry(0x143, 'short', 16),
            0x144 => entry(0x144, 'undef', 'x' x 256, format => 4, count => 1), 0x145 => entry(0x145, 'long', 256),
        ) ]);
    },
    'thumbnail.tif' => sub {
        my $image = "\xff\xd8\xff\xdb" . 'x' x 50 . "\xff\xd9";
        my $first = ifd(8, [ $make ], 0);
        my $next = 8 + length $first;
        return header() . ifd(8, [ $make ], $next) . ifd($next, [
            entry(0x103, 'short', 6), entry(0x201, 'undef', $image, format => 4, count => 1), entry(0x202, 'long', length $image),
        ], 0);
    },
    'small-tiff.tif' => sub {
        # (an uncompressed preview that can be saved as a file)
        my $first = ifd(8, [ $make, image() ], 0);
        my $next = 8 + length $first;
        return header() . ifd(8, [ $make, image() ], $next) . ifd($next, [ entry(0xfe, 'long', 1), image() ], 0);
    },
    'trailer.tif' => sub { tiff([ image() ]) . 'unknown data after the image' },

    # ---- headers of other formats

    'orf.tif' => sub { header(0x4f52) . ifd(8, [ $make, $model ], 0) },
    'orf-2.tif' => sub { header(0x5352) . ifd(8, [ $make, $model ], 0) },
    'dcp.tif' => sub { header(0x4352) . ifd(8, [ entry(0xc614, 'string', "Test Camera\0"), entry(0xc6f8, 'string', "Profile\0") ], 0) },
    'hdp.tif' => sub { header($big ? 0xbc01 : 0x1bc) . ifd(8, [ entry(0xbc01, 'undef', 'x' x 16), entry(0xbc80, 'long', 16) ], 0) },
    'hdp-2.tif' => sub { header(0x2bc) . ifd(8, [ entry(0xbc80, 'long', 16) ], 0) },
    'panasonic.rw2' => sub { header(0x55) . ifd(8, [ entry(1, 'undef', '0321'), entry(2, 'short', 4000), entry(0x10f, 'string', "Panasonic\0") ], 0) },
    'exif-meta.exif' => sub { header(42, 16) . 'ExifMeta' . ifd(16, [ $make, $model ], 0) },
    'plain.exif' => sub { tiff([ $make, $model ]) },
    'magic.tif' => sub { header(0x1234) . ifd(8, [ $make, $model ], 0) },

    # ---- BigTIFF

    'big.btf' => sub { big_tiff([
        entry(0x100, 'long8', 16), entry(0x101, 'short', 4), $make, entry(0x112, 'short', 1), entry(0x11a, 'rational', '72/1'),
        entry(0xc000, 'ifd8', 5), entry(0xc001, 'slong8', 7), entry(0xc002, 'long', [ 1, 2, 3 ]),
        { id => 0x14a, format => 16, count => 1, sub => sub { ifd($_[0], [ entry(0x100, 'short', 1), $model ], 0, 1) } },
    ], 0) },
    'big-format.btf' => sub { big_tiff([ $make, entry(0x110, 99, 'abc'), $software ], 0) },
    'big-outside.btf' => sub { big_tiff([ $make, entry(0x110, 'string', 'Model of a camera', offset => 100000), $software ], 0) },
    'big-huge.btf' => sub { big_tiff([ $make, entry(0x110, 'string', 'a', count => 3e9), entry(0x131, 'string', 'Software 1.0', offset => 3e9) ], 3e9) },
    'big-loop.btf' => sub { big_tiff([ $make ], 16) },
    'big-no-next.btf' => sub { big_tiff([ entry(0x112, 'short', 1) ], undef) },
    'big-sub-ifds.btf' => sub {
        my $ifd = sub { ifd(16, [ $make, entry(0x14a, 'long8', [ @_ ]) ], 0, 1) };
        my $pos = 16 + length $ifd->(0, 0);
        my $sub = ifd(0, [ entry(0x100, 'short', 1) ], 0, 1);
        return big_header() . $ifd->($pos, $pos + length $sub) . $sub . $sub;
    },

    # ---- EXIF in JPEG images (values can't be read from outside of the segment)

    'exif.jpg' => sub { jpeg(tiff([ $make, sub_ifd(0x8769, [ entry(0x829d, 'rational', '28/10') ]) ])) },
    'value-outside.jpg' => sub { jpeg(tiff([ $make, entry(0x110, 'string', "Model name\0", offset => 5000), entry(0xc000, 'long', [ 1, 2 ], offset => 5000), $software ])) },
    'sub-outside.jpg' => sub { jpeg(tiff([ $make, entry(0x8769, 'long', 5000), $software ])) },
    'cut.jpg' => sub { jpeg(substr(tiff([ $make, $model, $software ]), 0, 60)) },
    'magic.jpg' => sub { jpeg(header(43) . ifd(8, [ $make, $model ], 0)) },
    'preview-outside.jpg' => sub {
        my $image = "\xff\xd8\xff\xdb" . 'x' x 50 . "\xff\xd9";
        my $exif = sub { tiff([ $make, entry(0x927c, 'undef', 'unknown maker notes'), entry(0x201, 'long', $_[0]), entry(0x202, 'long', length $image) ]) };
        return jpeg($exif->(12 + length jpeg($exif->(0))), $image);
    },
    'twice.jpg' => sub {
        my $first = jpeg(tiff([ $make ]));
        my $second = jpeg(tiff([ $make, $model ]));
        return $first =~ /^(\xff\xd8.*?)(\xff\xc0.*)$/s ? $1 . ($second =~ /^\xff\xd8(.*)$/s)[0] : '';
    },
);

# Maker notes: the positions of values are often wrong, because the notes were moved by
# software, or because the camera counts them from another position
my @values = (
    entry(0x6, 'string', 'type of the image' . "\0" x 15), entry(0x7, 'string', "firmware version 1.0\0"),
    entry(0x9, 'string', "owner of the camera\0"), entry(0xd0, 'long', [ 1 .. 8 ]), entry(0xd1, 'short', 5),
);
my %notes = (
    # (offsets are relative to the TIFF header)
    canon => [ 'Canon', 'Canon EOS 5D', '' ],
    'canon-footer' => [ 'Canon', 'Canon EOS 5D', '', footer => sub { header(42, $_[0]) } ],
    'canon-footer-moved' => [ 'Canon', 'Canon EOS 5D', '', footer => sub { header(42, $_[0] + 50) }, shift => 50 ],
    olympus => [ 'OLYMPUS OPTICAL CO.,LTD', 'C2500L', "OLYMP\0\1\0" ],
    'olympus-new' => [ 'OLYMPUS CORPORATION', 'E-M1', sub { "OLYMPUS\0" . ($big ? 'MM' : 'II') . "\3\0" }, own => 1 ],
    'olympus-moved' => [ 'OLYMPUS CORPORATION', 'E-M1', sub { "OLYMPUS\0" . ($big ? 'MM' : 'II') . "\3\0" } ],
    casio => [ 'CASIO COMPUTER CO.,LTD', 'EX-Z3', "QVC\0\0\0" ],
    sony => [ 'SONY', 'DSC-F828', "SONY DSC \0\0\0" ],
    'sony-other' => [ 'SONY', 'DSC-F828', '' ],
    panasonic => [ 'Panasonic', 'DMC-FZ10', "Panasonic\0\0\0" ],
    pentax => [ 'PENTAX Corporation', 'PENTAX *ist D', "AOC\0MM", order => 'MM' ],
    'pentax-new' => [ 'PENTAX', 'PENTAX K-5', "PENTAX \0MM", order => 'MM', own => 1 ],
    fujifilm => [ 'FUJIFILM', 'FinePix S2', "FUJIFILM\x0c\0\0\0", order => 'II', own => 1 ],
    nikon => [ 'NIKON CORPORATION', 'NIKON D70', '' ],
    'nikon-1' => [ 'NIKON', 'E950', "Nikon\0\1\0" ],
    sanyo => [ 'SANYO Electric Co.,Ltd.', 'SR6', "SANYO\0\1\0" ],
    ricoh => [ 'RICOH', 'Caplio RR30', "Ricoh\0\0\0" ],
    minolta => [ 'Minolta Co., Ltd.', 'DiMAGE 7', '' ],
    kyocera => [ 'KYOCERA', 'FC-S3', 'KYOCERA' . ' ' x 15 ],
    unknown => [ 'Some Company', 'Camera', '' ],
    'unknown-header' => [ 'Some Company', 'Camera', "SOMETHING\0" ],
    'unknown-own' => [ 'Some Company', 'Camera', "SOMETHING\0", own => 1 ],
);
foreach my $type (keys %notes) {
    my ($make, $model, $header, %opts) = @{$notes{$type}};
    foreach my $shift (0, 10, -22, 5000) {
        my $moved = ($opts{shift} || 0) + $shift;
        my $name = "notes-$type" . ($shift ? sprintf('%+d', $shift) : '');
        my $exif = sub { camera($make, $model, maker_notes($header, \@values, %opts, shift => $moved)) };
        $files{"$name.jpg"} = sub { jpeg($exif->()) };
        $files{"$name.tif"} = $exif if $type =~ /^(canon|olympus|unknown|panasonic)$/;
    }
}
my $canon = sub { camera('Canon', 'Canon EOS 5D', maker_notes('', @_)) };
$files{'notes-order.jpg'} = sub { jpeg($canon->(\@values, order => $big ? 'II' : 'MM')) };
$files{'notes-cut.jpg'} = sub {
    # (some values are after the end of the maker notes)
    my $data = $canon->(\@values, shift => 0);
    my $size = pack $big ? 'n n N' : 'v v V', 0x927c, 7, 0;
    my $pos = index $data, substr $size, 0, 4;
    substr($data, $pos + 4, 4) = u32(100);
    return jpeg($data);
};
$files{'notes-text.jpg'} = sub { jpeg(camera('Some Company', 'Camera', entry(0x927c, 'undef', "Only some text\0"))) };
$files{'notes-binary.jpg'} = sub { jpeg(camera('Some Company', 'Camera', entry(0x927c, 'undef', pack 'C*', map { $_ * 7 % 256 } 1 .. 300))) };
$files{'notes-empty.jpg'} = sub { jpeg(camera('Canon', 'Canon EOS 5D', entry(0x927c, 'undef', "\0" x 40))) };
$files{'notes-outside.jpg'} = sub { jpeg(camera('Canon', 'Canon EOS 5D', entry(0x927c, 'undef', 'x' x 40, offset => 5000))) };
$files{'notes-one-bad.jpg'} = sub { jpeg($canon->([ @values[0 .. 2], entry(0xd0, 'long', [ 1 .. 8 ], offset => 60000), $values[4] ])) };
$files{'notes-overlap.jpg'} = sub { jpeg($canon->([ @values[0 .. 2], entry(0xd0, 'long', [ 1 .. 8 ], offset => 150), $values[4] ])) };

sub big_header { return ($big ? 'MM' : 'II') . u16(43, 8, 0) . u64(16) }
sub big_tiff { my ($entries, $next) = @_; return big_header() . ifd(16, $entries, $next, 1) }

my $dir = shift @ARGV or die "usage: damaged.pl OUTPUT_DIR [NAME...]\n";
foreach my $name (@ARGV ? @ARGV : sort keys %files) {
    my $make_file = $files{$name} or die "Unknown file $name\n";
    foreach my $order ('ii', 'mm') {
        $big = $order eq 'mm';
        my $file = $name =~ s/\./-$order./r;
        open my $out, '>', "$dir/$file" or die "$dir/$file: $!\n";
        binmode $out;
        print $out $make_file->();
        close $out;
    }
}
