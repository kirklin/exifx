#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Make a TIFF file, or another file with IFDs, from a description. This is used by the
# conformance cases for structures that aren't in any of the test images.
#
# Usage: tiff.pl OUTFILE [DESCRIPTION]         (or the description from standard input)
#
# Each line of the description is one of these ("#" starts a comment):
#
#   MM | II               byte order (II by default)
#   big                   make a BigTIFF file: numbers of entries, counts and offsets have 64 bits
#   magic NUMBER|TEXT     identifier after the byte order (42 by default, 43 for BigTIFF)
#   header HEX            data between the TIFF header and the first IFD
#   jpeg                  make a JPEG file with the TIFF data in the EXIF segment
#   webp                  make a WebP file with the TIFF data in the EXIF chunk
#   trailer               the parts that follow are after the end of the JPEG image
#   raw HEX               more data at the current position
#   align N               continue at a multiple of N bytes
#   ifd NAME [OPTION...]  an IFD with the entries that follow; the first one is IFD0. Options:
#                         next=NAME    the next IFD, or "next=none" for no pointer at all
#                         base=OFFSET  subtract this from the offsets of the values ("@NAME" for
#                                      offsets that are relative to a part)
#                         order=MM     another byte order
#                         count=N      a wrong number of entries
#                         values=NAME  put long values there instead of after the IFD
#                         key=N        encrypt the IFD with its values, like the SR2SubIFD of Sony
#   ID FORMAT VALUE...    an entry; the format may have a different count, "int16u[3]"
#   data NAME TEXT [xN]   a block of data, repeated N times
#   hex NAME HEX [xN]
#
# Values are numbers, fractions (1/2), text for the formats string and undef (with or without
# quotes; "hex:00ff" and "data:NAME" stand for binary data), or:
#
#   @NAME      offset of an IFD or block
#   #NAME      its size
#   @A-@B+4    sum of offsets, sizes and numbers
#
# The values with more than 4 bytes (8 in BigTIFF files) come after their IFD. An entry with a format like
# "!int16u[100]" has the value itself as an offset: this one is for 100 numbers that are
# somewhere else. The count may also be a sum. A format may be a number.

use strict;
use warnings;
no warnings 'portable';     # (hexadecimal numbers with more than 32 bits)

my %format = (
    int8u => 1, string => 2, int16u => 3, int32u => 4, rational64u => 5, int8s => 6,
    undef => 7, int16s => 8, int32s => 9, rational64s => 10, float => 11, double => 12,
    ifd => 13, unicode => 14, complex => 15, int64u => 16, int64s => 17, ifd64 => 18, utf8 => 129,
);
my %size = (1 => 1, 2 => 1, 3 => 2, 4 => 4, 5 => 8, 6 => 1, 7 => 1, 8 => 2, 9 => 4, 10 => 8,
            11 => 4, 12 => 8, 13 => 4, 14 => 2, 15 => 8, 16 => 8, 17 => 8, 18 => 8, 129 => 1);

my $out = shift or die "Usage: tiff.pl OUTFILE [DESCRIPTION]\n";
my @lines = @ARGV ? map(split(/\n/, $_), @ARGV) : <STDIN>;
our $order = 'II';
my ($magic, $header, $container, $big) = (undef, '', '');
my @parts;      # IFDs and blocks in the order of the file
my %part;
foreach (@lines) {
    s/(^|\s)#\s.*//;
    s/^\s+|\s+$//g;
    next unless length;
    my ($word, $rest) = split ' ', $_, 2;
    $rest = '' unless defined $rest;
    if ($word =~ /^(II|MM)$/) {
        $order = $word;
    } elsif ($word eq 'big') {
        $big = 1;
    } elsif ($word eq 'magic') {
        $magic = $rest =~ /^0x/ ? hex($rest) : $rest;
    } elsif ($word eq 'header') {
        $header = pack 'H*', $rest;
    } elsif ($word =~ /^(jpeg|webp)$/) {
        $container = $word;
    } elsif ($word eq 'trailer') {
        push @parts, { trailer => 1 };
    } elsif ($word eq 'raw') {
        push @parts, { data => pack('H*', $rest) };
    } elsif ($word eq 'align') {
        push @parts, { align => $rest };
    } elsif ($word eq 'ifd') {
        my ($name, @opts) = split ' ', $rest;
        my %opts = map { split /=/, $_, 2 } @opts;
        push @parts, $part{$name} = { %opts, ifd => [] };
    } elsif ($word =~ /^(data|hex)$/) {
        my ($name, $data) = split ' ', $rest, 2;
        $data = "" unless defined $data;
        my $n = $data =~ s/\s+x(\d+)$// ? $1 : 1;
        $data =~ s/^"(.*)"$/$1/;
        $data = pack 'H*', $data =~ s/\s+//gr if $word eq 'hex';
        push @parts, $part{$name} = { data => $data x $n };
    } else {
        my ($format, $val) = split ' ', $rest, 2;
        push @{$parts[-1]{ifd}}, [ $word =~ /^0x/ ? hex($word) : $word, $format, defined $val ? $val : '' ];
    }
}

sub u16 { return pack $order eq 'II' ? 'v' : 'n', $_[0] & 0xffff }
sub u32 { return pack $order eq 'II' ? 'V' : 'N', $_[0] & 0xffffffff }
sub u64 { return $order eq 'II' ? u32($_[0]) . u32($_[0] >> 32) : u32($_[0] >> 32) . u32($_[0]) }
sub offset { return $big ? u64($_[0]) : u32($_[0]) }
sub swapped { return $order eq 'II' ? $_[0] : scalar reverse $_[0] }

# Number for a value that may refer to other parts
sub number {
    my $sum = 0;
    foreach (split /(?=[-+])/, shift) {
        my ($sign, $what, $val) = /^([-+]?)([@#]?)(\w+)$/ or die "Bad number $_\n";
        if ($what) {
            my $p = $part{$val} or die "Unknown name $val\n";
            $val = $$p{$what eq '@' ? 'pos' : 'size'} || 0;
        } elsif ($val =~ /^0x/) {
            $val = hex $val;
        }
        $sum += $sign eq '-' ? -$val : $val;
    }
    return $sum;
}

# Binary value of an entry
sub value {
    my ($format, $val) = @_;
    if ($format == 2 or $format == 7 or $format == 129) {
        return pack 'H*', $1 if $val =~ /^hex:([\da-f]*)$/i;
        return $part{$1}{data} if $val =~ /^data:(\w+)$/;
        $val =~ s/^"(.*)"$/$1/;
        return $format == 7 ? $val : "$val\0";
    }
    my $data = '';
    foreach (split ' ', $val) {
        if ($format == 5 or $format == 10) {
            my ($n, $d) = split '/';
            $data .= u32($n) . u32(defined $d ? $d : 1);
        } elsif ($format == 11 or $format == 12) {
            $data .= swapped(pack $format == 11 ? 'f' : 'd', $_);
        } elsif ($format >= 16 and $format <= 18) {
            $data .= u64(number($_));
        } else {
            my $n = number($_);
            $data .= $size{$format} == 1 ? pack('C', $n & 0xff) : $size{$format} == 2 ? u16($n) : u32($n);
        }
    }
    return $data;
}

# Binary data of an IFD
sub ifd {
    my $p = shift;
    my $entries = $$p{ifd};
    my $next = $$p{next} || '';
    local $order = $$p{order} || $order;
    my ($max, $len) = $big ? (8, 8 + 20 * @$entries) : (4, 2 + 12 * @$entries);
    my $pos = $$p{pos} + $len + ($next eq 'none' ? 0 : $max);
    $pos = number("\@$$p{values}") if $$p{values};
    $pos -= number($$p{base}) if $$p{base};
    my ($dir, $values) = ('', '');
    foreach (@$entries) {
        my ($id, $name, $val) = @$_;
        my $count = $name =~ s/\[(.*)\]$// ? number($1) : undef;
        my $is_offset = $name =~ s/^!//;
        my $format = $format{$name};
        $format = $name unless defined $format;
        my $size = $size{$format} || 1;
        my $data = $is_offset ? offset(number($val)) : value($size{$format} ? $format : 4, $val);
        $count = int(length($data) / $size) unless defined $count;
        $dir .= u16($id) . u16($format) . offset($count);
        if (length $data > $max) {
            $dir .= offset($pos + length $values);
            $values .= $data;
            $values .= "\0" if length($data) & 1;
        } else {
            $dir .= $data . "\0" x ($max - length $data);
        }
    }
    my $n = defined $$p{count} ? number($$p{count}) : @$entries;
    $next = $next eq 'none' ? '' : offset($next ? number("\@$next") : 0);
    if ($$p{values}) {
        $part{$$p{values}}{data} = $values;
        $values = '';
    }
    my $data = ($big ? u64($n) : u16($n)) . $dir . $next . $values;
    if ($$p{key}) {
        $data .= "\0" while length($data) % 4;
        encrypt(\$data, number($$p{key}));
    }
    return $data;
}

# Encrypt a block like Sony
sub encrypt {
    my ($dataPt, $key) = @_;
    my @pad;
    foreach (0 .. 3) {
        my $lo = ($key & 0xffff) * 0x0edd + 1;
        my $hi = ($key >> 16) * 0x0edd + ($key & 0xffff) * 0x02e9 + ($lo >> 16);
        $pad[$_] = $key = (($hi & 0xffff) << 16) + ($lo & 0xffff);
    }
    $pad[3] = ($pad[3] << 1 | ($pad[0] ^ $pad[2]) >> 31) & 0xffffffff;
    foreach (4 .. 0x7e) {
        $pad[$_] = (($pad[$_ - 4] ^ $pad[$_ - 2]) << 1 | ($pad[$_ - 3] ^ $pad[$_ - 1]) >> 31) & 0xffffffff;
    }
    my @data = unpack 'N*', $$dataPt;
    my $i = 0x7f;
    foreach (@data) {
        $_ ^= $pad[$i & 0x7f] = $pad[($i + 1) & 0x7f] ^ $pad[($i + 65) & 0x7f];
        ++$i;
    }
    $$dataPt = pack 'N*', @data;
}

# (the first times only to find out the positions)
my ($file, $end);
$magic = $big ? 43 : 42 unless defined $magic;
my $image = "\xff\xdb\0\x04\0\x01\xff\xda\0\x04\0\x01abc\xff\xd9";
for (1 .. 3) {
    undef $end;
    $file = $order . ($magic =~ /^\d/ ? u16($magic) : $magic);
    $file .= $big ? u16(8) . u16(0) . u64(16 + length $header) : u32(8 + length $header);
    $file .= $header;
    foreach (@parts) {
        $$_{pos} = length $file;
        if ($$_{align}) {
            $file .= "\0" while length($file) % $$_{align};
            next;
        }
        if ($$_{trailer}) {
            $end = length $file;
            $file .= $image;
            next;
        }
        my $data = $$_{ifd} ? ifd($_) : $$_{data};
        $$_{size} = length $data;
        $file .= $data;
    }
}
if ($container eq 'jpeg') {
    $file .= $image unless defined $end;
    $end = length($file) - length($image) unless defined $end;
    $file = "\xff\xd8\xff\xe1" . pack('n', 8 + $end) . "Exif\0\0$file";
} elsif ($container eq 'webp') {
    $file .= "\0" if length($file) & 1;
    $file = 'WEBPVP8X' . pack('V', 10) . "\x08\0\0\0\x01\0\0\x01\0\0VP8L" . pack('V', 6) . "\x2f\x01\x40\0\0\0" .
            'EXIF' . pack('V', length $file) . $file;
    $file = 'RIFF' . pack('V', length $file) . $file;
}
open my $fh, '>', $out or die "$out: $!\n";
binmode $fh;
print $fh $file;
close $fh or die "$out: $!\n";
