#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write small raw images and other files of cameras for which ExifTool has no test image, or
# only one that doesn't reach all of the code: other versions, encrypted data, trailers, and
# damaged files.
#
# Usage: cameras.pl EXIFTOOL_DIR OUTPUT_DIR [TEXT...]     (only files whose name contains a TEXT)

use strict;
use warnings;

@ARGV >= 2 or die "Usage: cameras.pl EXIFTOOL_DIR OUTPUT_DIR [TEXT...]\n";
my ($exiftool, $out, @only) = @ARGV;
unshift @INC, "$exiftool/lib";
{ no warnings 'once'; $Image::ExifTool::configFile = '' }
require Image::ExifTool;
require Image::ExifTool::Sony;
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
    open my $fh, '<:raw', "$exiftool/t/images/$name" or die "Can't read $name: $!\n";
    local $/;
    return scalar <$fh>;
}

# ---- parts that several formats use --------------------------------------------------------

my %size = (1 => 1, 2 => 1, 3 => 2, 4 => 4, 5 => 8, 6 => 1, 7 => 1, 8 => 2, 9 => 4, 10 => 8, 11 => 4, 12 => 8, 13 => 4);

# Pack numbers in one of the formats of EXIF data
sub numbers {
    my ($order, $format, @val) = @_;
    my $end = $order eq 'II' ? '<' : '>';
    my %letter = (3 => 'S', 4 => 'L', 5 => 'L', 8 => 's', 9 => 'l', 10 => 'l', 11 => 'f', 12 => 'd', 13 => 'L');
    return pack($format == 6 ? 'c*' : $format =~ /^[127]$/ ? 'C*' : "$letter{$format}$end*", @val);
}

# Data of an IFD.
# Inputs: 0) byte order, 1) position relative to the base of the offsets,
#         2) list of [ tag, format, value... ], 3) offset of the next IFD,
#         or a function that makes it
# A value is a number, a string for formats 1, 2 and 7, or a function that gets the position
# where its data will be, and returns this data. With format 'ifd', the value is a list of
# tags, or a function that gets the position and returns the data of the IFD.
sub ifd {
    my ($order, $pos, $tags, $next) = @_;
    my @tags = sort { $$a[0] <=> $$b[0] } @$tags;
    my $dir = numbers($order, 3, scalar @tags);
    my $start = $pos + 2 + 12 * @tags + 4;
    my $rest = '';
    foreach (@tags) {
        my ($id, $format, @val) = @$_;
        $rest .= "\0" if length($rest) & 1;
        my $at = $start + length $rest;
        my $data;
        if ($format eq 'ifd') {
            my @at;
            foreach my $sub (@val) {
                $rest .= "\0" if length($rest) & 1;
                push @at, $start + length $rest;
                $rest .= ref $sub eq 'CODE' ? $sub->($at[-1]) : ifd($order, $at[-1], $sub);
            }
            ($format, $data) = (4, numbers($order, 4, @at));
            $at = $start + length $rest;
        } elsif (ref $val[0] eq 'CODE') {
            $data = $val[0]->($at);
        } else {
            $data = $format =~ /^[127]$/ && @val == 1 ? $val[0] : numbers($order, $format, @val);
        }
        $dir .= numbers($order, 3, $id, $format) . numbers($order, 4, int(length($data) / $size{$format}));
        if (length $data > 4) {
            $dir .= numbers($order, 4, $at);
            $rest .= $data;
        } else {
            $dir .= pack 'a4', $data;
        }
    }
    if (ref $next) {
        $rest .= "\0" if length($rest) & 1;
        my $at = $start + length $rest;
        $rest .= $next->($at);
        $next = $at;
    }
    return $dir . numbers($order, 4, $next || 0) . $rest;
}

# TIFF data. Inputs: 0) byte order, 1) data at offset 8, 2) tags of the first IFD, 3) next IFD
sub tiff {
    my ($order, $first, $tags, $next) = @_;
    $first .= "\0" if length($first) & 1;
    my $pos = 8 + length $first;
    return $order . numbers($order, 3, 42) . numbers($order, 4, $pos) . $first . ifd($order, $pos, $tags, $next);
}

# Tags of a raw image with 100 bytes of data at offset 8
my $raw = 'raw image ' x 10;
sub image_tags {
    my %set = @_;
    my %tag = (0x100 => [ 3, 10 ], 0x101 => [ 3, 10 ], 0x102 => [ 3, 8 ], 0x103 => [ 3, 1 ], 0x106 => [ 3, 1 ],
        0x111 => [ 4, 8 ], 0x115 => [ 3, 1 ], 0x116 => [ 3, 10 ], 0x117 => [ 4, 100 ], %set);
    return map { [ $_, @{$tag{$_}} ] } sort { $a <=> $b } grep { $tag{$_} } keys %tag;
}

# A JPEG file with the given segments: [ number of APP, data ]
sub jpeg {
    my $data = "\xff\xd8" . join '', map { pack('CCn', 0xff, 0xe0 + $$_[0], length($$_[1]) + 2) . $$_[1] } @_;
    return $data . "\xff\xdb" . pack('nC65', 67, 0, map { 1 + $_ % 50 } 0 .. 63) . "\xff\xc0" .
        pack('nCnnC', 17, 8, 16, 16, 3) . "\1\x22\0\2\x11\1\3\x11\1" . "\xff\xda" .
        pack('nC', 12, 3) . "\1\0\2\x11\3\x11\0\x3f\0" . "image data\xff\xd9";
}

# A JPEG file with EXIF data. Inputs: 0) byte order, 1) tags of IFD0, 2) tags of ExifIFD, 3-N) other segments
sub exif_jpeg {
    my ($order, $ifd0, $exif, @more) = @_;
    return jpeg([ 1, "Exif\0\0" . tiff($order, '', [ @$ifd0, [ 0x8769, 'ifd', $exif ] ]) ], @more);
}

my $thumb = jpeg();
my @date = ([ 0x9003, 2, "2020:01:02 03:04:05\0" ]);

# Bytes that look random, but are always the same
sub bytes {
    my ($count, $n) = @_;
    return pack 'C*', map { $n = ($n * 1103515245 + 12345) % 2147483648; ($n >> 16) & 0xff } 1 .. $count;
}

# An atom of a QuickTime file
sub atom {
    my ($type, @data) = @_;
    my $data = join '', @data;
    return pack('N', 8 + length $data) . $type . $data;
}

# A QuickTime file with the given atoms
sub mp4 {
    my ($brand, @atoms) = @_;
    return atom('ftyp', $brand, "\0\0\2\0", $brand, 'isom') . join('', @atoms) . atom('mdat', 'media data');
}

# A QuickTime file with a track of timed metadata.
# Inputs: 0) brand, 1) format of the samples, 2) data of the sample description, 3-N) samples
sub timed {
    my ($brand, $format, $more, @samples) = @_;
    my $ftyp = atom('ftyp', $brand, "\0\0\2\0", $brand, 'isom');
    my $at = length($ftyp) + 8;
    my $table = atom('stbl', atom('stsd', pack('NN', 0, 1), pack('Na4x6n', 16 + length $more, $format, 1) . $more),
        atom('stts', pack 'N4', 0, 1, scalar @samples, 500),
        atom('stsc', pack 'N5', 0, 1, 1, scalar @samples, 1), atom('stsz', pack 'N*', 0, 0, scalar @samples,
        map { length } @samples), atom('stco', pack 'N3', 0, 1, $at));
    my $media = atom('mdia', atom('mdhd', pack 'N5nn', 0, 0, 0, 1000, 500 * @samples, 0x55c4, 0),
        atom('hdlr', pack 'NNa4x12a5', 0, 0, 'meta', 'meta'), atom('minf', $table));
    return $ftyp . atom('mdat', @samples) . atom('moov', atom('mvhd', pack('N5', 0, 0, 0, 1000, 500 * @samples) .
        "\0" x 80), atom('trak', $media));
}

# Protobuf data
sub varint {
    my $n = shift;
    my $data = '';
    while ($n > 127) {
        $data .= chr($n & 127 | 128);
        $n = $n >> 7;
    }
    return $data . chr $n;
}

# A record with the given number and type. For type 2 the value is the data or a list of records.
sub record {
    my ($id, $type, $val) = @_;
    $val = join '', map { record(@$_) } @$val if ref $val;
    return varint($id << 3 | $type) . ($type == 0 ? varint($val) : $type == 2 ? varint(length $val) . $val : $val);
}

# Protobuf data with a value for each tag ID (such as "1-2-3") of a tag table that starts with the prefix
sub protobuf {
    my ($table, $prefix) = @_;
    my %tree;
    my $n = 0;
    foreach my $id (sort grep { /^\Q$prefix\E(\d+-)*\d+$/ } keys %$table) {
        my $info = $$table{$id};
        $info = $$info[0] if ref $info eq 'ARRAY';
        my @path = split /-/, substr $id, length $prefix;
        my $last = pop @path;
        my $node = \%tree;
        $node = $$node{$_} ||= {} foreach @path;
        my $format = ref $info ? $$info{Format} || '' : '';
        ++$n;
        if (ref $info and $$info{SubDirectory}) {
            my $sub = Image::ExifTool::GetTagTable($$info{SubDirectory}{TagTable});
            $$node{$last} = [ 2, protobuf($sub, '') ];
        } else {
            $$node{$last} = $format =~ /^(unsigned|signed)$/ ? [ 0, $n * 1000 + 7 ] : $format eq 'int64s'
                ? [ 0, $n & 1 ? 0xffffffff << 32 | 0xfffff000 : 5000 ] :
                $format eq 'float' ? [ 5, pack 'f<', $n * 0.75 ] : $format eq 'double'
                ? [ 1, pack 'd<', 0.75 * ($n % 80) ] : $format eq 'rational' ? [ 2, varint($n) . varint(10) ] :
                $format eq 'string' ? [ 2, '2024-05-06 07:08:09' ] : [ 2, "text $n" ];
        }
    }
    my $write;
    $write = sub {
        my $node = shift;
        return join '', map { ref $$node{$_} eq 'HASH' ? record($_, 2, $write->($$node{$_}))
            : record($_, @{$$node{$_}}) } sort { $a <=> $b } keys %$node;
    };
    return $write->(\%tree);
}

# ---- Sony ----------------------------------------------------------------------------------

{
    my @sony = ([ 0x10f, 2, "SONY\0" ], [ 0x110, 2, "DSC-R1\0" ]);
    my $crypt = sub { my ($data, $key) = @_; Image::ExifTool::Sony::Decrypt(\$data, 0, length $data, $key);
        return $data };
    my @sub_tags = (
        [ 0x7300, 3, 512 ], [ 0x7302, 3, 100, 200, 300, 400 ], [ 0x7303, 3, 2000, 1024, 1024, 1500 ],
        [ 0x7310, 3, 511, 511, 511, 511 ],
        [ 0x7313, 8, -5, 1024, 1024, 2000 ], [ 0x74a0, 5, 28, 10 ], [ 0x74a1, 5, 45, 10 ], [ 0x74a2, 5, 143, 10 ],
        [ 0x74a3, 5, 715, 10 ],
        [ 0x7800, 8, 1229, -87, -118, -230, 1386, -132, 10, -326, 1340 ], [ 0x787f, 3, 16300, 16300, 16300 ],
        [ 0x7999, 3, 5 ],
    );
    # Tags with the encrypted directories.
    # Inputs: 0) key, 1) parts (idc => tags...) and those to leave out (key => 0...), 2-N) tags
    my $private = sub {
        my ($key, $set, @subs) = @_;
        my %set = (key => 1, offset => 1, length => 1, more => 0, %$set);
        return sub {
            my $pos = shift;
            my $n = grep { $set{$_} } qw(offset length key idc idc2 mrw);
            my $at = $pos + 2 + 12 * $n + 4;
            my ($list, $rest) = ('', '');
            my $more = @subs > 1 ? 4 * @subs : 0;
            my @at;
            foreach my $sub (@subs) {
                push @at, $at + $more + length $rest;
                $rest .= ifd('II', $at[-1], $sub);
                $rest .= "\0" while length($rest) & 3;
            }
            my $len = length $rest;
            $list = pack('V*', @at) if $more;
            my $data = $list . $crypt->($rest, $key);
            my $end = $at + length $data;
            my @tags;
            push @tags, [ 0x7200, 4, @subs > 1 ? sub { $list } : $at[0] ] if $set{offset};
            push @tags, [ 0x7201, 4, $len + $set{more} ] if $set{length};
            push @tags, [ 0x7221, 4, $key ] if $set{key};
            my $idc = '';
            if ($set{idc}) {
                push @tags, [ 0x7240, 4, $end ];
                $idc = ifd('II', $end, $set{idc});
            }
            if ($set{idc2}) {
                push @tags, [ 0x7241, 4, $end + length $idc ];
                $idc .= ifd('II', 0, $set{idc2});
            }
            if ($set{mrw}) {
                push @tags, [ 0x7250, 1, pack('V', $end + length $idc) ];
                $idc .= $set{mrw};
            }
            my $dir = pack('v', scalar @tags);
            foreach (@tags) {
                my ($id, $format, $val) = @$_;
                my $n = ref $val ? scalar @subs : $format == 1 ? 4 : 1;
                $dir .= pack('vvV', $id, $format, $n) . (ref $val ? pack('V', $at) : $format == 1 ? $val
                    : pack('V', $val));
            }
            return $dir . pack('V', 0) . $data . $idc;
        };
    };
    my $sr2 = sub {
        my ($private, @more) = @_;
        if (not $private) {
            my $ifd1 = sub { return ifd('II', $_[0], [ image_tags(0x111 => 0, 0x117 => 0), [ 0x201, 4, 8 ],
                [ 0x202, 4, 50 ] ]) };
            return tiff('II', $raw, [ image_tags(), @sony, @more, [ 0x8769, 'ifd', [ @date ] ] ], $ifd1);
        }
        # (the pointer has the format int8u)
        my $data = tiff('II', $raw, [ image_tags(), @sony, @more, [ 0xc634, 'ifd', $private ],
            [ 0x8769, 'ifd', [ @date ] ] ]);
        $data =~ s/\x34\xc6\x04\0\x01\0\0\0/\x34\xc6\x01\0\x04\0\0\0/;
        return $data;
    };
    my $key = 0x12345678;
    my @idc = ([ 0x201, 4, 10 ], [ 0x8000, 9, 1 ], [ 0x8002, 9, 5 ], [ 0x8013, 9, 2 ], [ 0x801e, 10, 5, 2 ],
        [ 0xd000, 9, 1 ]);
    put('Sony_plain.sr2', $sr2->());
    put('Sony_one.sr2', $sr2->($private->($key, {}, \@sub_tags)));
    put('Sony_three.sr2', $sr2->($private->(0xfedcba98, {}, \@sub_tags, [ @sub_tags[0, 1] ], [ $sub_tags[2] ])));
    put('Sony_idc.sr2', $sr2->($private->($key, { idc => \@idc, idc2 => \@idc }, \@sub_tags)));
    put('Sony_no_key.sr2', $sr2->($private->($key, { key => 0 }, \@sub_tags)));
    put('Sony_no_length.sr2', $sr2->($private->($key, { length => 0 }, \@sub_tags)));
    put('Sony_no_offset.sr2', $sr2->($private->($key, { offset => 0 }, \@sub_tags)));
    put('Sony_too_long.sr2', $sr2->($private->($key, { more => 100000 }, \@sub_tags)));
    put('Sony_odd_length.sr2', $sr2->($private->($key, { more => -3 }, \@sub_tags)));
    put('Sony_data_ifd.sr2', $sr2->($private->($key, {}, [ @sub_tags, [ 0x74c0, 4, 8 ] ])));
    put('Sony_empty.sr2', $sr2->($private->($key, {}, [])));
    # (these numbers must have four bytes when the file is written)
    foreach ([ offset => 0x7200 ], [ length => 0x7201 ]) {
        my ($name, $id) = @$_;
        my ($data, $long, $short) = ($sr2->($private->($key, {}, \@sub_tags)), map { pack 'v2', $id, $_ } 4, 3);
        $data =~ s/\Q$long\E/$short/;
        put("Sony_short_$name.sr2", $data);
    }
    # the same as ARW
    (my $arw = $sr2->($private->($key, {}, \@sub_tags))) =~ s/DSC-R1/DSLR-A/;
    put('Sony_one.arw', $arw);

    # DSLR-A100: MRW data instead of an IFD, and the raw image after it
    my $prd = '27730001' . pack('nnnnCCCCnn', 2608, 3880, 2600, 3872, 12, 12, 89, 0, 0, 1);
    my $rif = pack('C*', map { $_ % 7 } 0 .. 169);
    my $mrw = sub {
        my ($order, @blocks) = @_;
        my $n = $order eq 'II' ? 'V' : 'N';
        my $data = join '', map { $$_[0] . pack($n, length $$_[1]) . $$_[1] } @blocks;
        return "\0MR" . substr($order, 0, 1) . pack($n, length $data) . $data;
    };
    my $a100 = sub {
        my ($offset, $block) = @_;
        my $build = sub {
            my ($at, $start) = @_;
            my @tags = ([ 0x10f, 2, "SONY\0" ], [ 0x110, 2, "DSLR-A100\0" ], [ 0x112, 3, 1 ],
                [ 0xc634, 1, pack('V', $start) ]);
            push @tags, [ 0xfe, 4, 1 ], [ 0x103, 3, 6 ], [ 0x14a, 4, $at ] if $offset;
            return tiff('II', '', \@tags);
        };
        my $len = length $build->(0, 0);
        my $data = $build->($len + length($block) + ($offset > 1 ? $offset : 0), $len);
        return $data . $block . $raw;
    };
    my $block = $mrw->('MM', [ "\0PRD", $prd ], [ "\0WBG", pack('C4n4', 2, 2, 2, 2, 100, 200, 300, 400) ],
        [ "\0RIF", $rif ]);
    put('Sony_a100.arw', $a100->(1, $block));
    put('Sony_a100_little.arw', $a100->(1, $mrw->('II', [ "\0PRD", $prd ], [ "\0RIF", $rif ])));
    put('Sony_a100_no_offset.arw', $a100->(0, $block));
    put('Sony_a100_after_end.arw', $a100->(5000, $block));
    put('Sony_a100_cut.arw', $a100->(1, substr $block, 0, 60));
    # the offset with a normal directory, and the MRW data in the file of another model
    put('Sony_a100_directory.arw', $a100->(1, ifd('II', 0, [ [ 0x7221, 4, 5 ] ])));
    foreach my $offset (0, 1) {
        (my $other = $a100->($offset, $block)) =~ s/DSLR-A100/DSLR-A200/;
        put("Sony_a200_mrw_$offset.arw", $other);
    }

    # MRW files
    my $ttw = tiff('MM', '', [ [ 0x10f, 2, "Minolta Co., Ltd.\0" ], [ 0x110, 2, "DiMAGE A2\0" ],
        [ 0x8769, 'ifd', [ @date, [ 0x829a, 5, 1, 100 ] ] ] ]);
    my @blocks = ([ "\0PRD", $prd ], [ "\0TTW", $ttw ], [ "\0WBG", pack('C4n4', 1, 1, 1, 1, 1000, 512, 512, 900) ],
        [ "\0RIF", $rif ], [ "\0PAD", "\0" x 30 ]);
    put_cut('Minolta_big.mrw', $mrw->('MM', @blocks) . $raw, 7, 8, 12, 20, 60, 200);
    put('Minolta_little.mrw', $mrw->('II', @blocks[0, 2, 3, 4]) . $raw);
    put('Minolta_empty.mrw', $mrw->('MM') . $raw);
    put('Minolta_other.mrw', $mrw->('MM', [ "\0XYZ", 'unknown' ], [ "\0PRD", $prd ]));
    put('Minolta_wrong_length.mrw', $mrw->('MM', @blocks) =~ s/^(.{4})..../$1 . pack('N', 100)/ser . $raw);
    put("Minolta_wb_$_.mrw", $mrw->('MM', [ "\0PRD", $prd =~ s/27730001/$_/r ],
        [ "\0WBG", pack('C4n4', 1, 1, 1, 1, 1000, 512, 600, 900) ], [ "\0RIF", chr($_ % 200) x 170 ]) . $raw)
        foreach qw(21810002 21820001 21860002 17820001 27820001 27660001 27200001);

    # SRF: a chain of encrypted directories in the maker notes
    my $srf = sub {
        my %set = @_;
        my ($key1, $key2) = (0x11223344, 0x55667788);
        my $build = sub {
            my $pos = shift;
            my @dir = (ifd('II', $pos, [ [ 3, 4, 1234 ] ]));
            my @tags = ([ [ 0, 4, $key2 ], [ 1, 4, 0x99aabbcc ] ],
                [ [ 2, 4, 5000 ], [ 3, 4, 6000 ], [ 4, 4, 7000 ], [ 5, 4, 800 ], [ 0x43, 5, 28, 10 ],
                [ 0x44, 5, 20, 10 ], [ 0x45, 5, 71, 10 ], [ 0x46, 5, 51, 1 ], [ 0xc0, 3, 500 ] ],
                [ [ 0xc1, 3, 256 ], [ 0xc2, 3, 400 ] ], [ [ 0xc3, 3, 510 ] ], [ [ 0xc4, 3, 256 ] ],
                [ [ 0x10f, 2, "SONY\0" ], [ 0x110, 2, "DSC-F828\0" ] ]);
            splice @tags, $set{dirs} if defined $set{dirs};
            my $all = $dir[0];
            my @at = (0);
            foreach (@tags) {
                push @at, length $all;
                $all .= ifd('II', $pos + $at[-1], $_);
            }
            $all .= "\0" while length($all) & 3;
            # pointers to the next directory
            foreach my $i (0 .. $#at) {
                my $n = unpack 'v', substr $all, $at[$i], 2;
                my $next = $i < $#at ? $pos + $at[$i + 1] : 0;
                substr($all, $at[$i] + 2 + 12 * $n, 4) = pack('V', $next);
            }
            # the position of the first key is given by a byte at a fixed place
            my $cp = 0x8ddc;
            $all .= "\0" x ($cp + 200 - length $all) unless $set{short};
            if (length $all > $cp + 100) {
                substr($all, $cp, 1) = chr(defined $set{index} ? $set{index} : 5);
                substr($all, $cp + 20, 4) = pack('N', $key1);
            }
            if (@at > 2) {
                my $rest = substr $all, $at[2];
                Image::ExifTool::Sony::Decrypt(\$rest, 0, length $rest, $key2);
                substr($all, $at[2]) = $rest;
            }
            # (everything up to the byte is encrypted with the first key)
            if (@at > 1) {
                Image::ExifTool::Sony::Decrypt(\$all, $at[1], $cp + $at[1], $key1) if length $all >= $cp + 2 * $at[1];
                # (this has changed the key as well)
                if (length $all > $cp + 100) {
                    substr($all, $cp, 1) = chr(defined $set{index} ? $set{index} : 5);
                    substr($all, $cp + 20, 4) = pack('N', $key1);
                }
            }
            return $all;
        };
        return tiff('II', $raw, [ image_tags(), [ 0x10f, 2, "SONY\0" ], [ 0x110, 2, "DSC-F828\0" ],
            [ 0x8769, 'ifd', [ @date, [ 0x927c, 7, $build ] ] ] ]);
    };
    put('Sony_f828.srf', $srf->());
    # (ExifTool never ends if the last directory points to itself, so there is no file for that)
    put('Sony_f828_two.srf', $srf->(dirs => 1));
    put('Sony_f828_one.srf', $srf->(dirs => 0));
    put('Sony_f828_short.srf', $srf->(short => 1));
    put('Sony_f828_index.srf', $srf->(index => 200));

    # DSC-F1
    my $pmp = "\0" x 8 . "\0\0\0\x7c" . pack('C10', 97, 10, 5, 13, 1, 2, 98, 1, 3, 4) .
        pack('C102', map { $_ * 7 % 256 } 1 .. 102) . $thumb;
    put('Sony_f1.pmp', $pmp);
    put('Sony_f1_cut.pmp', substr $pmp, 0, 127);
    put('Sony_f1_header.pmp', substr $pmp, 0, 128);

    # maker notes with text
    my $long = join ' ', 'BarCode:1234ABC;', 'barcode:x12', 'BC:77', 'FV:1.05',
        'LN:33 more text that makes this long enough';
    foreach ([ text => "\0" x 16 . "$long\0\0AFLOG 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16\0" ], [ short => "\0" x 8 ],
        [ ifd => ifd('II', 100, [ [ 0xb020, 2, "Standard\0" ], [ 0xb041, 3, 1 ] ]) . "\0\0$long" ],
        [ other => ifd('MM', 100, [ [ 0xb041, 3, 1 ] ]) . $long ],
        [ codes => "\0" x 16 . "BC:12345IP1A Temp:-5 Temp:Clbt:31 Capt:22;VR Enable C:1 FWVer:1.07\0" .
            "BC:7 and a second text that is long enough\0Temp:warm and a third text that is long enough\0" ])
    {
        put("Sony_pic_$$_[0].jpg", exif_jpeg('II', [ [ 0x10f, 2, "SONY\0" ], [ 0x110, 2, "DSC-H200\0" ] ],
            [ @date, [ 0x927c, 7, "SONY PIC\0\0\0\0$$_[1]" ] ]));
    }

    # Enciphered data. Its table depends on the model, and some tags on the mount of the lens or the number of faces.
    foreach ([ 0x2010, '2010b', 'SLT-A77V' ], [ 0x2010, '2010d', 'DSC-HX20V' ], [ 0x2010, '2010e', 'ILCE-3000' ],
        [ 0x2010, '2010e', 'DSC-RX100' ], [ 0x2010, '2010f', 'DSC-RX100M2' ], [ 0x2010, '2010g', 'ILCE-7' ],
        [ 0x2010, '2010g', 'DSC-RX10' ], [ 0x2010, '2010h', 'ILCE-6500' ], [ 0x2010, '2010i', 'ILCE-7M3' ],
        [ 0x940e, '940e', 'ILCE-7M3' ], [ 0x940e, '940e', 'ILCE-9' ], [ 0x9416, '9416', 'ILCE-7M5' ],
        [ 0x9416, '9416', 'ILCE-1' ])
    {
        my ($id, $name, $model) = @$_;
        my $table = Image::ExifTool::GetTagTable("Image::ExifTool::Sony::Tag$name");
        my ($last) = sort { $b <=> $a } grep /^\d+$/, keys %$table;
        foreach my $mount (1, 2) {
            my $data = bytes($last + 2700, $id + $mount);
            my %set = (LensMount => chr $mount, FacesDetected => pack 'v', 7 + $mount);
            foreach my $at (sort { $a <=> $b } grep /^\d+$/, keys %$table) {
                foreach my $info (ref $$table{$at} eq 'ARRAY' ? @{$$table{$at}} : $$table{$at}) {
                    my $val = $set{$$info{Name}};
                    substr($data, $at, length $val) = $val if defined $val;
                }
            }
            Image::ExifTool::Sony::Decipher(\$data, 1);
            put("Sony_enciphered_${name}_${model}_$mount.jpg", exif_jpeg('II', [ [ 0x10f, 2, "SONY\0" ],
                [ 0x110, 2, "$model\0" ], [ 0x131, 2, "$model v$mount.0\0" ] ], [ @date, [ 0x927c, 7, sub {
                return "SONY DSC \0\0\0" . ifd('II', $_[0] + 12, [ [ $id, 7, $data ] ]) } ] ]));
        }
    }

    # enciphered data whose first byte isn't known
    put('Sony_enciphered_unknown.jpg', exif_jpeg('II', [ [ 0x10f, 2, "SONY\0" ], [ 0x110, 2, "ILCE-99\0" ] ], [ @date,
        [ 0x927c, 7, sub { return "SONY DSC \0\0\0" . ifd('II', $_[0] + 12, [ map { [ $_, 7, "\x03" . bytes(300, $_) ] }
            0x2010, 0x9050, 0x9400 .. 0x9407, 0x940a .. 0x940e, 0x9416 ]) } ] ]));

    # positions of faces: they have 32 or 37 bytes each
    foreach ([ 0x48, 0x20 ], [ 0x5e, 0x25 ]) {
        my ($at, $len) = @$_;
        foreach my $n (1, 5, 8) {
            my $data = 'II' . pack('v', $at) . bytes(0x2c, $at + $n) . pack('v2', $n, $len) . "DC7303320222000\0" .
                bytes(0x200, $n);
            put("Sony_faces_${len}_$n.jpg", exif_jpeg('II', [ [ 0x10f, 2, "SONY\0" ], [ 0x110, 2, "DSC-HX7V\0" ] ],
                [ @date, [ 0x927c, 7, sub { return "SONY DSC \0\0\0" . ifd('II', $_[0] + 12, [ [ 0x3000, 7, $data ] ]) }
                ] ]));
        }
    }

    # hidden data after the image: right and wrong offset, damaged
    my $hidden = "\x55\x26\x11\x05\0" . 'hidden data' x 5;
    foreach ([ ok => 0 ], [ moved => 20 ], [ lost => 5000 ], [ far => 100, "\1" x 5000 ]) {
        my ($name, $shift, $before) = @$_;
        my $build = sub {
            my $at = shift;
            return exif_jpeg('II', [ [ 0x10f, 2, "SONY\0" ], [ 0x110, 2, "ILCE-7M3\0" ] ],
                [ @date, [ 0x927c, 7, sub { my $pos = shift;
                return "SONY DSC \0\0\0" . ifd('II', $pos + 12, [ [ 0x2044, 4, $at ], [ 0x2045, 4, length $hidden ],
                    [ 0xb020, 2, "Standard\0" ] ]) } ] ]);
        };
        my $len = length $build->(0);
        $before = '' unless defined $before;
        put("Sony_hidden_$name.jpg", $build->($len + length($before) - 12 + ($name eq 'ok' ? 0 : $shift)) . $before .
            $hidden);
    }

    # MoreInfo: number of blocks and size of everything, then the ID and the offset of each block. Some blocks
    # aren't known, and the size, the offsets or the number may be wrong.
    my $more_info = sub {
        my ($add, @blocks) = @_;
        my ($dir, $data, $start) = ('', '', 4 + 4 * @blocks);
        foreach (@blocks) {
            my ($id, $size, $shift) = @$_;
            $dir .= pack 'v2', $id, $start + length($data) + ($shift || 0);
            $data .= bytes($size, $id);
            substr($data, 6 - $size, 2) = "\x08\0" if $id == 2;    # (number of faces)
        }
        return pack('v2', scalar @blocks, $start + length($data) + $add) . $dir . $data;
    };
    my @known = ([ 1, 256 ], [ 0x101, 20 ], [ 2, 256 ], [ 0x106, 0 ], [ 0x201, 368 ], [ 0x401, 160 ], [ 0x306, 30 ],
        [ 0xffff, 10 ]);
    my %more_info = (
        ok => $more_info->(0, @known), long => $more_info->(100, @known), short => $more_info->(-300, @known),
        reverse => $more_info->(0, reverse @known), many => $more_info->(0, map { [ $_, 2 ] } 1 .. 51),
        moved => $more_info->(0, map { [ @$_[0, 1], $$_[0] == 2 ? 5000 : $$_[0] == 0x401 ? -160 : 0 ] } @known),
        cut => substr($more_info->(0, @known), 0, 30), tiny => "\1\0\1", empty => $more_info->(0),
    );
    foreach my $name (sort keys %more_info) {
        foreach my $model ('DSLR-A500', 'NEX-5') {
            put("Sony_more_${name}_$model.jpg", exif_jpeg('II', [ [ 0x10f, 2, "SONY\0" ], [ 0x110, 2, "$model\0" ] ],
                [ @date, [ 0x927c, 7, sub {
                    return "SONY DSC \0\0\0" . ifd('II', $_[0] + 12, [ [ 0x20, 7, $more_info{$name} ],
                        [ 0xb020, 2, "Standard\0" ] ]);
                } ] ]));
        }
    }
}

# ---- FujiFilm ------------------------------------------------------------------------------

{
    my $jpg = exif_jpeg('II', [ [ 0x10f, 2, "FUJIFILM\0" ], [ 0x110, 2, "X-T1\0" ] ], [ @date ]);
    my $dir = sub { return pack('N', scalar @_) . join '', map { pack('nn', $$_[0], length $$_[1]) . $$_[1] } @_ };
    my @tags = ([ 0x100, pack('nn', 3296, 4992) ], [ 0x110, pack('nn', 0, 16) ], [ 0x111, pack('nn', 3264, 4912) ],
        [ 0x115, pack('nn', 3, 2) ], [ 0x121, pack('nn', 3264, 4912) ],
        [ 0x130, pack('C4', 1, 12, 0, 0) ], [ 0x131, pack('C36', map { $_ % 3 } 0 .. 35) ],
        [ 0x2000, pack('n4', 300, 400, 300, 600) ], [ 0x2100, pack('n4', 1, 2, 3, 4) ],
        [ 0x9200, pack('n*', 1 .. 8) ], [ 0x9650, pack('n2', -72 & 0xffff, 100) ],
        [ 0xc000, pack('V*', 1, 2, 3, 0xffffffff) ], [ 0x4321, pack 'N', 77 ], [ 0x4322, 'other' ]);
    # Inputs: hash of the parts at each of the offsets, and fields of the header
    my $raf = sub {
        my (%part) = @_;
        my $head = pack('a16 a4 a8 a32 a4', 'FUJIFILMCCD-RAW ', '0201', 'FF383501', $part{model} || 'X-T1',
            $part{version} || '0100');
        $head .= "\0" x (0x94 - length $head);
        my $data = '';
        foreach my $at (0x48, 0x54, 0x5c, 0x64, 0x78, 0x80) {
            my $part = $part{$at};
            next unless defined $part;
            my $pos = 0x94 + length $data;
            $part = $part->($pos) if ref $part eq 'CODE';
            my $len = length $part;
            $pos = $part{"pos$at"} if defined $part{"pos$at"};
            substr($head, $at, 8) = pack('NN', $pos, defined $part{"len$at"} ? $part{"len$at"} : $len);
            $data .= $part;
        }
        return $head . $data;
    };
    my $fuji_ifd = sub { return tiff('II', $raw, [ [ 0xf000, 'ifd',
        [ [ 0xf001, 4, 4992 ], [ 0xf002, 4, 3296 ], [ 0xf003, 4, 14 ], [ 0xf007, 4, 8 ], [ 0xf008, 4, 100 ],
        [ 0xf00a, 4, 1, 2, 3, 4 ],
        [ 0xf00b, 10, 1, 2, 3, 4, -5, 6 ], [ 0xf00d, 4, 500, 300, 600 ] ] ] ]) };
    put_cut('Fuji_all.raf', $raf->(0x54 => $jpg, 0x5c => $dir->(@tags), 0x64 => $fuji_ifd->(),
        0x78 => $dir->(@tags[0 .. 3]), 0x80 => $fuji_ifd->()), 0x6f, 0x70, 0x90, 0x200, 0x300);
    put('Fuji_raw.raf', $raf->(0x54 => $jpg, 0x5c => $dir->(@tags), 0x64 => $raw));
    put_cut('Fuji_no_jpeg.raf', $raf->(0x5c => $dir->(@tags), 0x64 => $raw), 0x74, 0x7c);
    put('Fuji_bad_jpeg.raf', $raf->(0x54 => 'not a JPEG', 0x5c => $dir->(@tags)));
    put('Fuji_jpeg_offset.raf', $raf->(0x54 => $jpg, 'pos84' => 0x8094));
    put('Fuji_jpeg_length.raf', $raf->(0x54 => $jpg, 'len84' => 50000));
    put('Fuji_many.raf', $raf->(0x54 => $jpg, 0x5c => pack('N', 300)));
    put('Fuji_short_dir.raf', $raf->(0x54 => $jpg, 0x5c => substr($dir->(@tags), 0, 4 + 3 * 8)));
    put('Fuji_bad_offset.raf', $raf->(0x54 => $jpg, 0x5c => $dir->(@tags), 'pos100' => 90000, 0x64 => $raw));
    # the layout of the pixels changes the size
    put('Fuji_layout.raf', $raf->(0x54 => $jpg, 0x5c => $dir->([ 0x130, pack('C4', 0x8c, 12, 0, 0) ], @tags[0 .. 4])));
    # several images
    my $mraw = sub {
        my ($images, %set) = @_;
        return sub {
            my $pos = shift;
            my @entries = ([ 0x2000, pack 'n4', 1, 2, 3, 4 ], [ 0x2f00, pack 'N*', 1, 500, 600, 700, 800 ],
                [ 0x9200, pack('n*', 5 .. 8) ], [ 0x9650, pack('n2', 10, 100) ]);
            my $entries = join '', map { pack('nn', $$_[0], length $$_[1]) . $$_[1] } @entries;
            my $head = pack('a16 a4', 'FUJIFILMM-RAW  ', '0100') . "\0" x 20 .
                pack('nn', length $entries, scalar @entries);
            $head = $set{head} . substr $head, length $set{head} if $set{head};
            my $len = length($head) + $images * (16 + length $entries);
            my $single = $raf->(0x54 => $jpg, 0x5c => $dir->(@tags[0 .. 5]), 0x64 => $raw);
            foreach my $i (0 .. $images - 1) {
                my $at = $set{loop} ? 0 : $pos + $len + $i * length $single;
                $at = 0 if not $i and not $set{loop};
                $head .= pack('NNNN', 0, $at, 0, length $single) . $entries;
            }
            return $set{cut} ? substr $head, 0, $set{cut} : $head . $single x $images;
        };
    };
    my $m_file = sub { my $m = $mraw->(@_); return $raf->(0x48 => $m, 'len72' => 44 + $_[0] * (16 + 52), 0x54 => $jpg,
        0x5c => $dir->(@tags)) };
    put('Fuji_mraw_1.raf', $m_file->(1));
    put('Fuji_mraw_3.raf', $m_file->(3));
    put('Fuji_mraw_bad.raf', $m_file->(2, head => 'FUJIFILMX'));
    put('Fuji_mraw_short.raf', $raf->(0x48 => $mraw->(1, cut => 40), 0x54 => $jpg));
    put('Fuji_mraw_long.raf', $raf->(0x48 => $mraw->(1), 'len72' => 90000, 0x54 => $jpg));
    # Files whose header is changed when the preview is replaced: the header of the images must have 284 bytes.
    # Inputs: hash of 4-byte numbers to change at some positions, and "layout" => length of the header of the images,
    #         padding => bytes after the preview, cut => length of the file
    my $m_write = sub {
        my (%set) = @_;
        my $entries = join '', map { pack('nn', $$_[0], length $$_[1]) . $$_[1] } [ 0x2000, pack 'n4', 1, 2, 3, 4 ],
            [ 0x2f00, pack 'N*', 1, 500, 600, 700, 800 ], [ 0x9200, pack 'n*', 5 .. 8 ], [ 0x9650, pack 'n2', 10, 100 ],
            [ 0x9999, 'abcd' ];
        my $single = $raf->(0x54 => $jpg, 0x5c => $dir->(@tags[0 .. 5]), 0x64 => $raw);
        my $len = length $single;
        my $preview = $jpg . (defined $set{padding} ? $set{padding} : "\0" x (4 - length($jpg) % 4));
        my $dir_data = $dir->(@tags);
        my $end = 0x94 + 0x11c + length($preview) + length $dir_data;
        my $head = pack('a16 a4 a8 a32 a4', 'FUJIFILMCCD-RAW ', '0201', 'FF383501', 'X-T1', '0100') . "\0" x 8 .
            pack('N6', 0x94, 0x11c, 0, 0x94 + 0x11c, length $jpg, $end - length $dir_data) . pack('N', length $dir_data);
        $head .= "\0" x (0x94 - length $head) . pack('a16 a4', 'FUJIFILMM-RAW  ', '0100') . "\0" x 20 . pack('nn', 64, 5) .
            join '', map { pack('N4', 0, $_ ? $end + $_ * $len : 0, 0, $_ ? $len : $end + $len) . $entries } 0 .. 2;
        my $data = $head . $preview . $dir_data . $single x 3;
        substr($data, $_, 4) = pack('N', $set{$_}) foreach grep /^\d/, sort keys %set;
        return defined $set{cut} ? substr $data, 0, $set{cut} : $data;
    };
    put('Fuji_write.raf', $m_write->());
    put('Fuji_write_length.raf', $m_write->(0x4c => 0x200));
    put('Fuji_write_short.raf', $m_write->(0x4c => 0x100));
    put('Fuji_write_layout.raf', $m_write->(0xc4 => 5));
    put('Fuji_write_layout2.raf', $m_write->(0x114 => 5));
    put('Fuji_write_cut.raf', $m_write->(0x54 => 0x94, 0x58 => 100, cut => 0x94 + 200));
    put('Fuji_write_padding.raf', $m_write->(padding => "\0\0x"));
    put('Fuji_write_no_padding.raf', $m_write->(padding => ''));
    put('Fuji_write_long_padding.raf', $m_write->(padding => "\0" x 1001));
    put('Fuji_write_pointer.raf', $m_write->(0x5c => 0x100));
    put('Fuji_write_far.raf', $m_write->(0x5c => 5_000_000));
    put('Fuji_write_end.raf', $m_write->(0x5c => 500_000, cut => 0x94 + 0x11c + length $jpg));
    put('Fuji_write_high.raf', $m_write->(0x64 => 0xfffffffc));
    put('Fuji_write_low.raf', $m_write->(0x64 => 4));
    # (the numbers after 0xc8 have 64 bits, and the first two must be the same)
    put('Fuji_write_high64.raf', $m_write->(0xcc => 0xfffffffc, 0x114 => 0xfffffffc, 0x160 => 1, 0x164 => 0xfffffff0));
    put('Fuji_write_low64.raf', $m_write->(0xc8 => 1, 0xcc => 4, 0x110 => 1, 0x114 => 4, 0x160 => 2, 0x164 => 4));
    put('Fuji_write_negative.raf', $m_write->(0xcc => 4, 0x114 => 4));
    # atoms of movies
    put('Fuji_video.mov', mp4('qt  ', atom('moov', atom('udta',
        atom('MVTG', "FUJIFILM\0" . "\0" x 7 . pack('N3', 0x01000000, 0, 0) . pack('n', 2) .
        pack('nnN', 0x10f, 2, 5) . pack('N', 40) . pack('nnNN', 0x829a, 5, 1, 48) . 'FUJI' . "\0" . "\0" x 40)))));
}

# ---- Sigma ---------------------------------------------------------------------------------

{
    my $wide = sub { return join '', map { pack('v', ord) } split //, "$_[0]\0" };
    my $properties = sub {
        my ($format, @pairs) = @_;
        my ($dir, $text) = ('', '');
        foreach (@pairs) {
            $dir .= pack('V', length($text) / 2);
            $text .= $wide->($_);
        }
        return "SECp" . pack('V5', 0x20000, @pairs / 2, $format, 0, length($text) / 2) . $dir . $text;
    };
    my @prop = (AEMODE => 'P', AFMODE => 'AF-S', APERTURE => '5.6', AP_DESC => '5.7', BURST => 1, CAMMANUF => 'SIGMA',
        CAMMODEL => 'SIGMA SD14', CAMNAME => 'x', CAMSERIAL => '1234',
        COLORSPACE => 'sRGB', DRIVE => 'SINGLE', EVAL_STATE => 'POST', EXPCOMP => '-0.3', EXPNET => '0.0',
        EXPTIME => '10000', FIRMVERS => '1.0', FLASH => 'OFF', FLENGTH => '50', FLEQ35MM => '85',
        FOCUS => 'AF', IMAGERBOARDID => '5', IMAGERTEMP => '30', IMAGEBOARDID => '7', ISO => '100',
        LENSARANGE => '2.8 to 22', LENSFRANGE => '18 to 50', LENSMODEL => '145', PMODE => 'A', RESOLUTION => 'HI',
        SENSORID => '9', SH_DESC => '1/100', SHUTTER => '0.01', TIME => '1577934245', WB_DESC => 'Auto',
        VERSION_BF => '1', NEWTAG => 'something', 'Not a tag!' => 'x');
    my $preview = sub { my ($version, $type, $format, $data) = @_;
        return 'SECi' . pack('V6', $version, $type, $format, 160, 120, 0) . $data };
    # Inputs: version, extended header, sections
    my $x3f = sub {
        my ($version, $extra, @sections) = @_;
        my $data = 'FOVb' . pack('V', $version) . pack('C16', 1 .. 16) . pack('V4', 0, 2640, 1760, 90);
        if ($version >= 0x40000) {
            $data .= pack('V*', 5, 6, 7, 8) . pack 'f<*', map { $_ / 4 } 1 .. 200;
            $data = substr $data, 0, 0x300;
        } elsif ($version > 0x20000) {
            $data .= pack('a32', 'Daylight');
            $data .= pack('a32', 'Standard') if $version > 0x20002;
            $data .= $extra;
        }
        my $dir = '';
        foreach (@sections) {
            my ($type, $content) = @$_;
            $dir .= pack('VVa4', length $data, length $content, $type);
            $data .= $content;
            $data .= "\0" while length($data) & 3;
        }
        return $data . 'SECd' . pack('VV', 0x20000, scalar @sections) . $dir . pack('V', length $data);
    };
    my $extra = pack('C32', 1 .. 9, 0, 11, 12, 0, 77, (0) x 18) . pack('f<32', map { $_ / 3 } -5 .. 26);
    my $jpg = exif_jpeg('II', [ [ 0x10f, 2, "SIGMA\0" ], [ 0x110, 2, "SIGMA DP2\0" ] ], [ @date ]);
    my @sections = ([ PROP => $properties->(0, @prop) ], [ IMAG => $preview->(0x20000, 2, 18, $thumb) ],
        [ IMA2 => $preview->(0x20000, 2, 18, $jpg) ],
        [ IMAG => $preview->(0x20000, 1, 6, $raw) ], [ CAMF => 'SECc' . $raw ]);
    put('Sigma_2.x3f', $x3f->(0x20000, '', @sections));
    put("Sigma_2_$_.x3f", $x3f->(0x20000 + $_, $extra, @sections)) foreach 1 .. 3;
    put_cut('Sigma_3.x3f', $x3f->(0x30000, $extra, @sections), 39, 41, 100, 300);
    put('Sigma_4.x3f', $x3f->(0x40001, '', @sections));
    put('Sigma_6.x3f', $x3f->(0x60000, '', @sections[0, 1]));
    put('Sigma_unicode.x3f', $x3f->(0x20003, $extra, [ PROP => $properties->(1, @prop) ]));
    put('Sigma_truncated.x3f', $x3f->(0x20003, $extra, [ PROP => substr $properties->(0, @prop), 0, 200 ]));
    put('Sigma_pointer.x3f', $x3f->(0x20003, $extra, [ PROP => $properties->(0,
        @prop[0 .. 3]) =~ s/^(.{24})..../$1\xff\xff\0\0/sr ]));
    put('Sigma_bad_prop.x3f', $x3f->(0x20003, $extra, [ PROP => 'XXXX' . "\0" x 30 ]));
    put('Sigma_bad_preview.x3f', $x3f->(0x20003, $extra, [ IMAG => 'short' ]));
    put('Sigma_bad_dir.x3f', $x3f->(0x20003, $extra, @sections[0, 1]) . pack('V', 50));
    put('Sigma_no_dir.x3f', $x3f->(0x20003, $extra, @sections[0, 1]) . pack('V', 5_000_000));
    # directories that are damaged: too many entries, positions after the end of the file, and the same position twice
    my $start = sub { return unpack 'V', substr $_[0], -4 };
    my $good = $x3f->(0x20003, $extra, @sections);
    my $dir = $start->($good);
    my $change = sub { my ($name, $code) = @_; my $data = $good; $code->() for $data; put("Sigma_$name.x3f", $data) };
    $change->(many => sub { substr($_, $dir + 8, 4) = pack 'V', 15 });
    $change->(few => sub { substr($_, $dir + 8, 4) = pack 'V', 2 });
    $change->(too_many => sub { substr($_, $dir + 8, 4) = pack 'V', 20 });
    $change->(far => sub { substr($_, $dir + 12, 4) = pack 'V', 0x7f000000 });
    $change->(all_far => sub { my $data = \$_; substr($$data, $dir + 12 * $_, 4) = pack('V', 0x7f000000 + $_) for 1 .. 5 });
    $change->(double => sub { substr($_, $dir + 24, 4) = substr $_, $dir + 12, 4 });
    $change->(empty => sub { substr($_, $dir + 28, 4) = "\0" x 4 });
    $change->(section => sub { substr($_, $dir, 4) = 'SECx' });
}

# ---- Samsung -------------------------------------------------------------------------------

{
    # a trailer with blocks: [ type, name, data ]
    my $trailer = sub {
        my (%set) = @_;
        my @blocks = @{$set{blocks}};
        my $data = '';
        my @dir;
        foreach (@blocks) {
            my ($type, $name, $val) = @$_;
            push @dir, [ $type, length $data, 8 + length($name) + length $val ];
            $data .= pack('vvV', 0, $type, length $name) . $name . $val;
        }
        my $len = length $data;
        my $dir = 'SEFH' . pack('VV', 101, scalar @dir) . join '',
            map { pack('vvVV', 0, $$_[0], $len - $$_[1], $$_[2]) } @dir;
        $data .= $dir . pack('V', length $dir) . ($set{type} || 'SEFT');
        return $data;
    };
    my $qdio = sub { my ($start, $end) = @_; return 'QDIO' . pack('V4', 101, 1, $start, $end) . pack('V', 20) .
        'QDIOBS' };
    my $sound = "\xff\xf1" . 'sound' x 10;
    my @more = ([ 0x0a01, 'Image_UTC_Data', '1577934245123' ], [ 0x0a30, 'MotionPhoto_Data', mp4('mp42') ],
        [ 0x0aa1, 'MCC_Data', '234' ], [ 0x0800, 'SoundShot_Meta_Info', 'x' x 20 ],
        [ 0x0001, 'EmbeddedImage', $thumb ], [ 0x0001, 'OriginalPath_Hash_Key', 'abc' ],
        [ 0x0ab1, 'DualShot_Core_Info', 'x' x 40 ], [ 0x0b11, 'Watermark_Info', '{"a":1}' ],
        [ 0x7777, 'New_Data', "\1\2\3" ], [ 0x0910, 'Front_Cam_Selfie_Info', 'info' ],
        [ 0x0ab3, 'DualShot_Extra_Info', pack('V*', 1 .. 40) ],
        [ 0x0b51, 'Intelligent_PhotoEditor_Data', '{"b":[1,2],"c":"text"}' ],
        [ 0x0b41, 'SingleShot_Meta_Data', pack('V*', 1 .. 60) ], [ 0x0b40, 'SingleShot_DepthMap_1', 'DEPTH' x 4 ],
        [ 0x0bc1, 'Camera_Capture_Mode_Info', '1' ], [ 0x0bd1, 'ProCam_Info', 'x' ],
        [ 0x0a20, 'Dual_Relighting_Bokeh_Info', "\1" x 20 ], [ 0x0bf1, 'Camera_Scene_Info', '0,1' ]);
    my @exif = ([ 0x10f, 2, "SAMSUNG\0" ], [ 0x110, 2, "SM-G950F\0" ]);
    my $jpg = exif_jpeg('II', \@exif, [ @date ]);
    put('Samsung_trailer.jpg', $jpg . $trailer->(blocks => \@more));
    my @audio = ([ 0x0100, 'SoundShot_000', $sound ], [ 0x0800, 'SoundShot_Meta_Info', 'y' x 12 ]);
    my $before = $trailer->(blocks => \@audio);
    my $start = length($jpg) + 8 + length 'SoundShot_000';
    put('Samsung_sound.jpg', $jpg . $before . $qdio->($start, $start + length $sound));
    put('Samsung_no_audio.jpg', $jpg . $trailer->(blocks => [ @more[0, 2] ]) . $qdio->(1, 2));
    put('Samsung_only_qdio.jpg', $jpg . $qdio->(1, 2));
    put('Samsung_qdio_size.jpg', $jpg . $before . 'QDIO' . pack('V5', 101, 1, 1, 2, 3) . pack('V', 24) . 'QDIOBS');
    my $t = $trailer->(blocks => [ @more[0, 2] ]);
    put('Samsung_junk.jpg', $jpg . $t . 'junk' . pack('V', 60) . 'SEFT');
    put('Samsung_bad_count.jpg', $jpg . $t =~ s/(SEFH....)..../$1\xff\0\0\0/sr);
    put('Samsung_bad_size.jpg', $jpg . $t =~ s/(SEFH.{8}\0\0..)(........)/$1\xff\xff\0\0\xff\xff\0\0/sr);
    put('Samsung_name_length.jpg', $jpg . $t =~ s/^(....)..../$1\xff\xff\0\0/sr);
    put('Samsung_only_sound.jpg', $jpg . $before);
    # information about the depth of field: a list of names and values
    my $dofs = sub {
        my ($name, $version, $count, $more, @tags) = @_;
        my $data = join '', map { pack('CC', 1, length $$_[0]) . $$_[0] . pack('v', length $$_[1]) . $$_[1] } @tags;
        $data = 'DOFS' . pack('V3v', $version, 5, 18 + length($data) + $more, $count) . $data;
        put("Samsung_dofs_$name.jpg", $jpg . $trailer->(blocks => [ [ 0x0b40, 'SingleShot_Meta_Data', $data ] ]));
    };
    my @meta = ([ inputWidth => pack 'V', 4000 ], [ 'new tag-x' => 'abc' ], [ isArtBokeh => pack 'V', 1 ]);
    $dofs->(all => 3, 3, 0, @meta);
    $dofs->(version => 4, 3, 0, @meta);
    $dofs->(length => 3, 3, 1, @meta);
    $dofs->(count => 3, 9, 0, @meta);
    $dofs->(none => 3, 0, 0);
    put('Samsung_dofs_other.jpg', $jpg . $trailer->(blocks => [ [ 0x0b40, 'SingleShot_Meta_Data', 'BOKEH_INFO' ] ]));
    # as an atom of a video
    put('Samsung_video.mp4', mp4('mp42', atom('sefd', $trailer->(blocks => [ @more[0, 2, 8] ]))));
    # user data of videos
    my $sec = pack('a32', "SAMSUNG") . "\0" x (0x20c - 32) . $thumb;
    substr($sec, 0x200, 12) = pack('V3', 160, 120, length $thumb);
    my $sec_data = sub { return atom('moov', atom('udta', atom('@sec', $_[0]))) };
    put('Samsung_sec.mp4', mp4('mp42', $sec_data->($sec)));
    put('Samsung_sec_exif.mp4', mp4('mp42', $sec_data->(substr($sec, 0, 0x208) . pack('V', length $jpg) . $jpg)));
    put('Samsung_sec_cut.mp4', mp4('mp42', $sec_data->(substr($sec, 0, 0x20c + 50))));
    put('Samsung_info.mp4', mp4('mp42', atom('moov', atom('udta',
        atom('INFO', 'EFCT' . pack('N', 3) . 'UNKN' . pack('N', 77) . 'x'),
        atom('smta', "\0\0\0\0", atom('svss', "\0" x 8), atom('saut', "\0" x 4))))));
    put('Samsung_old.mp4', mp4('mp42', atom('moov', atom('udta', atom('SMNV', 'x'), atom('@xyz', 'y'),
        atom('TAGS', pack('a32 a32', "SAMSUNG\0", "\0SAMSUNG DIGITAL CAMERA\0") . pack('C200', 1 .. 200))))));
    # embedded documents of maker notes
    my $stmn = sub {
        my $count = shift;
        my $entries = pack('vvVV', 1, 7, 4, 0) . pack('vvVV', 4, 3, 1, 5);
        return sub {
            my $pos = shift;
            my $data = pack('a8', 'STMN100') . "\0" x 36 . pack('V', $count) . $entries . pack('V', 0) . 'data';
            my $preview = $pos + length $data;
            substr($data, 8, 8) = pack('VV', $preview, length $thumb);
            return $data . $thumb;
        };
    };
    foreach ([ ifd => 2 ], [ text => unpack 'V', 'Park' ], [ none => 0 ]) {
        put("Samsung_stmn_$$_[0].jpg", exif_jpeg('II', [ [ 0x10f, 2, "SAMSUNG\0" ], [ 0x110, 2, "EX1\0" ] ],
            [ @date, [ 0x927c, 7, $stmn->($$_[1]) ] ]));
    }
    put('Samsung_id.jpg', exif_jpeg('II', \@exif, [ @date ], [ 5, "ssuniqueid\0" . 'ABCDEF123' ]));
}

# ---- Leaf ----------------------------------------------------------------------------------

{
    my $pkts = sub { my ($tag, $val, $size) = @_; return 'PKTS' . pack('N', 1) . pack('a40', $tag) .
        pack('N', defined $size ? $size : length $val) . $val };
    my $setup = $pkts->(CameraObj_ISO_speed => "ISO 100\n\0") . $pkts->(CameraObj_strobe => "On\0") .
        $pkts->(CameraObj_lens_ID => "Lens X\0") . $pkts->(CameraObj_new_thing => 'abc');
    my @parts = ($pkts->(CameraObj_version => "1.0\0"), $pkts->(camera_profile => $pkts->(CamProf_version => "2\0") .
        $pkts->(CamProf_type => "Aptus\0") . $pkts->(CamProf_back_type => "Aptus 22\0")),
        $pkts->(CameraObj_setup => $setup), $pkts->(ShootObj_setup => $pkts->(ShootObj_name => "Shoot\0")),
        $pkts->(PDA_histogram_data => pack('V*', 1 .. 20)),
        $pkts->(JPEG_preview_data => $thumb), $pkts->(PreviewImage => 'PREVIEW' . $thumb),
        $pkts->(icc_camera_profile => 'profile'), $pkts->(icc_camera_to_tone_matrix => pack('N9', 1 .. 9)),
        $pkts->(back_serial_number => "AB001234 x\0"), $pkts->(image_offset => pack('N', 8)),
        $pkts->(new_directory => $pkts->(entry_one => "1\0") . $pkts->(entry_two => "2\0")),
        $pkts->('' => 'no name'), $pkts->(unknown_value => 'value'));
    my $mos = sub { my ($leaf, @more) = @_; return tiff('MM', $raw,
        [ image_tags(), [ 0x10f, 2, "Leaf\0" ], [ 0x110, 2, "Leaf Aptus 22(LI300020   )/Hasselblad H1\0" ],
        [ 0x8606, 7, $leaf ], @more ]) };
    put('Leaf_all.mos', $mos->(join '', @parts));
    put('Leaf_cut.mos', $mos->($parts[0] . $pkts->('camera_profile', 'abc', 500)));
    put('Leaf_bad.mos', $mos->('NOT PKTS' x 20));
    put('Leaf_short.mos', $mos->('PKTS'));
}

# ---- Kodak ---------------------------------------------------------------------------------

{
    my @kodak = ([ 0x10f, 2, "EASTMAN KODAK COMPANY\0" ], [ 0x110, 2, "KODAK P880\0" ]);
    my $text = join "\n", 'Image Number:1234', "Camera body:DCS Pro\r", 'ISO Speed: 100', 'White balance: Daylight',
        'Time of day: 12:00', 'A New Tag:  5',
        'no colon here', '', 'more text', "??: x\0hidden";
    my $dcr = sub { my ($ext, @more) = @_; return tiff('II', $raw,
        [ image_tags(), @kodak, [ 0x8769, 'ifd', [ @date ] ], @more ]) };
    my $coeffs = pack('f<*', map { $_ / 7 } 1 .. 12);
    my @wb = ([ 0x0851, 2, "abc\0" ], [ 0x0903, 3, 1 ], [ 0x0904, 3, 5000 ], [ 0x0848, 3, 5000 ], [ 0x0849, 3, 1 ],
        [ 0x084a, 4, 1000, 1024, 1500 ], [ 0x0855, 10, 1, 2, 3, 4, 5, 6 ]);
    put('Kodak_text.dcr', $dcr->('dcr', [ 0x8290, 'ifd', [ @wb ] ], [ 0x8ac0, 2, $text ]));
    put('Kodak_sub.dcr', $dcr->('dcr', [ 0xfe00, 'ifd', [ @wb, [ 0x1024, 5, 1, 2 ], [ 0xfa02, 3, 5 ],
        [ 0x03f1, 2, "$text\0" ], [ 0x0408, 2, "x\0" ] ] ]));
    # the numbers for the levels don't have the names that the Composite tag needs, so give them in XMP
    foreach my $i (0 .. 4) {
        my $n = 0;
        my $xmp = join '', (map { "<x:WB_RGBMul$_>" . join(' ', $_ + 1.25, 1, 0.77, 5) . "</x:WB_RGBMul$_>" } 0 .. 3),
            map { my $c = $_; my $data = pack 'u', join ' ', map { $_ / 7 + $c } 1 .. ($c == 3 ? 11 : 12);
                $data =~ s/^.//mg; $data =~ s/\n//g; $data =~ tr{` -_}{AA-Za-z0-9+/};
                "<x:WB_RGBCoeffs$c rdf:datatype='http://www.w3.org/2001/XMLSchema#base64Binary'>$data</x:WB_RGBCoeffs$c>" } 0 .. 3;
        $xmp = "<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>" .
            "<rdf:Description rdf:about='' xmlns:x='http://example.com/x/'>$xmp</rdf:Description></rdf:RDF></x:xmpmeta>";
        put("Kodak_levels_$i.dcr", $dcr->('dcr', [ 700, 7, $xmp ], [ 0x8290, 'ifd', [ [ 0x03fc, 3, $i ],
            $i == 1 ? [ 0x0846, 3, 5000 ] : () ] ]));
        next if $i;
        # (values that aren't numbers, and coefficients that aren't binary data)
        put('Kodak_levels_balance.dcr', $dcr->('dcr', [ 700, 7, $xmp ], [ 0x8290, 'ifd', [ [ 0x03fc, 2, "0 x\0" ] ] ]));
        put('Kodak_levels_kelvin.dcr', $dcr->('dcr', [ 700, 7, $xmp ], [ 0x8290, 'ifd', [ [ 0x03fc, 3, 0 ],
            [ 0x0846, 2, "5000K\0" ] ] ]));
        put('Kodak_levels_text.dcr', $dcr->('dcr', [ 700, 7, $xmp =~ s/ rdf:datatype='[^']*'//gr ],
            [ 0x8290, 'ifd', [ [ 0x03fc, 3, 0 ] ] ]));
        put('Kodak_levels_zero.dcr', $dcr->('dcr', [ 700, 7, $xmp =~ s/(WB_RGBMul0>)[^<]*/${1}1 0 1/r ],
            [ 0x8290, 'ifd', [ [ 0x03fc, 3, 0 ] ] ]));
        put('Kodak_levels_few.dcr', $dcr->('dcr', [ 700, 7, $xmp =~ s/(WB_RGBMul0>)[^<]*/${1}1 2/r ],
            [ 0x8290, 'ifd', [ [ 0x03fc, 3, 0 ] ] ]));
    }
    # maker notes with directories that start with the byte order
    my $kodak8 = sub { return exif_jpeg('II', [ [ 0x10f, 2, "EASTMAN KODAK COMPANY\0" ],
        [ 0x110, 2, "KODAK Z1012\0" ] ],
        [ @date, [ 0x927c, 7, $_[0] ] ]) };
    foreach ([ sub => 'II' ], [ sub_mm => 'MM' ], [ sub_bad => 'XX' ]) {
        my ($name, $mark) = @$_;
        my $dir = $mark . ifd($mark eq 'MM' ? 'MM' : 'II', 2, [ [ 0x1000, 3, 5 ], [ 0x1001, 2, "text value\0" ] ]);
        put("Kodak_$name.jpg", $kodak8->(tiff('II', '', [ map([ $_, 7, $dir ], 0xfc00 .. 0xfc06),
            [ 0xfcff, 7, $dir ] ])));
        put("Kodak_offset_$name.jpg", $kodak8->(tiff('II', $dir, [ map([ $_, 4, 8 ], 0xfc00 .. 0xfc06),
            [ 0xfcff, 4, 8 ],
            [ 0x9000, 3, 1 ] ])));
    }
    put('Kodak_no_text.dcr', $dcr->('dcr', [ 0x8290, 'ifd', [ [ 0x03f1, 2, "nothing here\0" ] ] ]));
    put('Kodak_kdc_text.dcr', $dcr->('dcr', [ 0xfe00, 'ifd', [ [ 0x03f1, 2, "nothing here\0" ] ] ]));
    put('Kodak_kdc.kdc', $dcr->('kdc', [ 0xfe00, 'ifd', [ [ 0xfa00, 2, "ABC123\0" ], [ 0xfa0d, 3, 1 ],
        [ 0xfa13, 3, 5 ], [ 0xfa19, 2, "DC50\0" ], [ 0xfa25, 4, 1000, 1024, 1500 ] ] ]));
    # APP3
    my $meta = tiff('MM', '', [ [ 0xc350, 3, 1 ], [ 0xc353, 2, "Capture\0" ], [ 0xc418, 1, "\1\2\3\4" ],
        [ 0xc51b, 2, "script\0" ],
        [ 0xc36e, 'ifd', [ [ 0, 3, 1 ], [ 1, 7, "ASCII\0\0\0Sepia" ], [ 2, 3, 5 ] ] ],
        [ 0xc36f, 'ifd', [ [ 0, 3, 2 ], [ 1, 7, "UNICODE\0\0b\0o" ], [ 8, 3, 1 ] ] ] ]);
    put('Kodak_meta.jpg', jpeg([ 1, "Exif\0\0" . tiff('MM', '', [ @kodak ]) ], [ 3, "Meta\0\0$meta" ]));
    put('Kodak_meta_exif.jpg', jpeg([ 3, "Exif\0\0$meta" ]));
    # user data of videos
    my $frea = atom('frea', atom('tima', pack 'N', 5), atom('ver ', '1.0'), atom('thma', $thumb),
        atom('scra', "\0\0\0\5$thumb"));
    put('Kodak_video.mp4', mp4('mp42', $frea));
    my $seri = atom('Seri', "\x0c\0KSEV12345678");
    my $free = atom('free', $seri, atom('SVer', "\3\0001.0"), atom('Expc', pack 'n', -2 & 0xffff),
        atom('Expo', pack 'nn', 1, 60), atom('FNum', pack 'n', 280), atom('ISOS', pack 'n', 400),
        atom('StSV', pack 'n', 17), atom('AprV', pack 'n', 2970), atom('BrtV', pack 'N', -1500 & 0xffffffff),
        atom('FoLn', pack 'n', 6), atom('FL35', pack 'n', 35),
        atom('Scrn', pack('nnN', 640, 480, length $thumb) . $thumb), atom('Clor', "\0\1"));
    put('Kodak_free.mp4', mp4('mp42', $free));
    put('Kodak_free_cut.mp4', mp4('mp42', atom('free', $seri, "\0\0\1\0SVer\3\0001.0")));
    my $rational = sub { return pack 'N*', map { $_ * 100 & 0xffffffff, 1000 } @_ };
    my $pose = sub { my ($n, $m) = @_; return "\0" x 16 . pack('N', $n) . $rational->(map { $_ - 3 } 1 .. 3 * $n) .
        "\0" x 12 . pack('N', $m) . $rational->(map { $_ * 2 - 5 } 1 .. 3 * $m) };
    my $dcmd = atom('DcMD', atom('Cmbo', 'II'), atom('CMbo', 'MM'),
        atom('DcME', atom('Keyw', "\0" x 6), atom('Rate', "\0\0")), atom('DcEM', atom('Csat', "\0\6\0\0b\0a\0")));
    put('Kodak_user.mov', mp4('qt  ', atom('moov', atom('udta', $dcmd, atom('pose', $pose->(3, 2)),
        atom('SNum', '1234'), atom('ptch', $rational->(5)), atom('lvlm', $rational->(1)),
        atom('_cx_', $rational->(2))))));
    put('Kodak_pose_cut.mov', mp4('qt  ', atom('moov', atom('udta', atom('pose', substr $pose->(3, 2), 0, 110)))));
    put('Kodak_pose_short.mov', mp4('qt  ', atom('moov', atom('udta', atom('pose', substr $pose->(3, 2), 0, 50)))));
}

# ---- FLIR ----------------------------------------------------------------------------------

{
    my $two = sub { return $_[0] eq 'II' ? ('v', 'V', 'f<') : ('n', 'N', 'f>') };
    # FFF data with records: [ type, data ]
    my $fff = sub {
        my ($order, $type, $version, @records) = @_;
        my ($s, $l) = $two->($order);
        my $pos = 0x40 + 0x20 * @records;
        my $head = pack('a4 a16', "$type\0", "MTX IR\0") . pack("$l$l$l$l", $version, 0x40, scalar @records, 2);
        $head .= "\0" x (0x40 - length $head);
        my ($dir, $data) = ('', '');
        foreach (@records) {
            my ($id, $val, $len) = @$_;
            $dir .= pack("$s$s$l*", $id, 1, 100, 1, $pos + length $data, defined $len ? $len : length $val, 0, 0, 0);
            $data .= $val;
        }
        return $head . $dir . $data;
    };
    my $raw_data = sub { my ($order, $w, $h, $data) = @_; my ($s) = $two->($order);
        return pack("$s*", 2, $w, $h, (0) x 13) . $data };
    # (no gain map, for which ExifTool prints the address of the data)
    my $records = sub {
        my $order = shift;
        my ($s, $l, $f) = $two->($order);
        my $camera = pack("$s", 2) . "\0" x 30 . pack("$f*", 0.95, 1.5, 293.15, 293.15, 293.15, 1) . "\0" x 32;
        $camera .= "\0" x (0x376 - length $camera);
        substr($camera, 0xd4, 32) = pack('a32', 'FLIR E40');
        substr($camera, 0xf4, 16) = pack('a16', '49001-0601');
        my $meas = sub { my ($type, $label, @coord) = @_; my $len = 0x24 + 2 * @coord + 2 * length($label) + 2;
            return pack("$s*", $len, 0, 2 * @coord, 0, 0, $type, (0) x 12) . pack("$s*", @coord) .
                join('', map { pack $s, ord } split //, $label) . "\0\0" };
        my $image = sub { return pack("$s*", 2, 4, 3, (0) x 13) . $_[0] };
        my $palette = pack('C*', 224, 0, 0, 0, 0, 0) . pack('C18', 1 .. 18) . "\0" x 24 .
            pack('a32 a32', 'rainbow.pal', 'Rainbow') . pack('C*', 1 .. 224) . "\0" x 672;
        return ([ 1, $raw_data->($order, 4, 3, "\1\2" x 12) ], [ 0x0e, $image->("\xff\xd8\xff\xe0xx") ],
            [ 0x20, $camera ],
            [ 0x21, pack($s, 1) . "\0" x 10 . $meas->(1, 'Sp1', 10, 20) . $meas->(2, 'Area 1', 10, 20, 30, 40) .
            $meas->(3, '', 1, 2, 3, 4) . $meas->(77, 'X', 5) ],
            [ 0x22, $palette ], [ 0x23, join "\n", "\0" x 12 . '# Generated at 2015-03-05 13:01:02',
            '.1.label unicode "Temp \\00e9\\\\"', '.1.value text "5 C"', '.2.label text "Second"', '' ],
            [ 0x2a, pack($s, 2) . pack("$s*", 0, 160, 5, 120, 6, (0) x 3) . pack("$s*", 1 .. 8) . "\0" x 8 ],
            [ 0x2b, pack('C4', 0, 1, 0, 0) . 'NW' . "\0\0" . pack("${f}*", 1, 2, 3) . pack('d<2', 45.5, 170.25) .
            "\0" x 60 ],
            [ 0x2c, "\0" x 12 . 'Model E40 SN 1234' ], [ 0x2e, "\0" x 12 . qq(.1.param unicode "Param"\n) ],
            [ 0x99, 'unknown record' ], [ 0, '' ]);
    };
    foreach my $order ('II', 'MM') {
        my $all = $fff->($order, 'FFF', 101, $records->($order));
        put("Flir_$order.fff", $all);
        # in several segments of a JPEG file
        my @parts = unpack '(a900)*', $all;
        my $head = sub { my ($i, $n) = @_; return "FLIR\0\1" . pack('CC', $i, $n) };
        put("Flir_$order.jpg", jpeg(map { [ 1, $head->($_, $#parts) . $parts[$_] ] } 0 .. $#parts));
        next if $order eq 'MM';
        put('Flir_order.jpg', jpeg(map { [ 1, $head->($_, $#parts) . $parts[$_] ] } reverse 0 .. $#parts));
        put('Flir_missing.jpg', jpeg(map { [ 1, $head->($_, $#parts) . $parts[$_] ] } 0 .. $#parts - 1));
        put('Flir_double.jpg', jpeg(map { [ 1, $head->($_, $#parts) . $parts[$_] ] } 0, 0 .. $#parts - 1));
        put('Flir_counts.jpg', jpeg(map { [ 1, $head->($_, $_) . $parts[$_] ] } 0 .. $#parts));
        put('Flir_zero.jpg', jpeg(map { [ 1, $head->(0, 0) . $_ ] } @parts));
        put_cut('Flir_cut.fff', $all, 0x3f, 0x40, 0x80, 0x300);
    }
    my @frame = ([ 0x20, ($records->('II'))[3][1] ], [ 1, $raw_data->('II', 4, 3, "\1\2" x 12) ]);
    put('Flir_two.seq', $fff->('II', 'FFF', 100, @frame) x 2);
    put('Flir_three.seq', $fff->('II', 'AFF', 100, @frame) x 3);
    put('Flir_version.fff', $fff->('II', 'FFF', 300, @frame));
    put('Flir_bad_record.fff', $fff->('II', 'FFF', 100, [ 0x20, 'abc', 5000 ]));
    put('Flir_second_bad.seq', $fff->('II', 'AFF', 100, @frame) . $fff->('II', 'AFF', 100, [ 0x20, 'abc', 5000 ]));
    foreach ([ png => "\x89PNG\r\n\x1a\n" . 'x' x 20 ], [ jpg => "\xff\xd8\xff" . 'x' x 20 ], [ wrong => 'x' x 23 ],
        [ exact => 'xy' x 12 ])
    {
        put("Flir_raw_$$_[0].fff", $fff->('II', 'FFF', 100, [ 1, $raw_data->('II', 4, 3, $$_[1]) ]));
        put("Flir_raw_be_$$_[0].fff", $fff->('MM', 'FFF', 100, [ 1, $raw_data->('MM', 4, 3, $$_[1]) ]));
    }
    # public image format
    my $fpf = sub {
        my $order = shift;
        my ($s, $l, $f) = $two->($order);
        my $data = pack('a32', 'FPF Public Image Format') . pack("$l$l", 1, 892) . pack("$s$s", 0, 0) .
            pack("$s$s", 4, 3) . pack("$l*", 0, 1, 1) . "\0" x 60 .
            pack('a32 a32 a32 a32', 'ThermaCAM', 'PN1', 'SN1', 'V1');
        $data .= "\0" x (0xf8 - length $data) . pack('a32 a32 a32', 'Lens', 'LP', 'LS');
        $data .= pack("$f*", 253.15, 773.15) . "\0" x (0x140 - length($data) - 8) if length $data < 0x140;
        $data .= pack("$f*", map { $_ * 1.5 } 1 .. 140);
        return substr($data . "\0" x 892, 0, 892) . pack("$f*", 1 .. 12);
    };
    put("Flir_$_.fpf", $fpf->($_)) foreach 'II', 'MM';
    put('Flir_cut.fpf', substr $fpf->('II'), 0, 891);
    my @uuid = ([ '43c3993b0f94424b82056b66513f485d', join '', map { pack 'a40', $_ } "bahpver\0one\0two",
        "balpver\0x", "battery\0abc\0d", "bavpver\0v", "camcore\0y" ],
        [ '57f5b93e51e448afa0d9c3ef1b37f712', join '', "\0" x 12,
        pack('a33a33a33a12a3a9', 'serial1', 'serial2', 'serial3', 'serial4', '5', '123456789') ],
        [ '41e5dcf9e80a41ceadfe7f0c58082c19', pack 'f>*', 0, 293.15, 294.15, 0.95, 1.5, 0.5, 0.99, 293.15, 1 ],
        [ '574520502cbb44adae5415e9b839d903', pack 'f>*', 1 .. 8 ],
        [ '7f2e21008b464918afb1de709a74f6f5', pack 'f>*', 45.5, -75.25, 100.126 ],
        [ '2b452fdc74354094baee22a6b23a7cf8', bytes(5, 5) . 'FOL18' . "\0" . pack 'f<*', 258.25, 333.15 ],
        [ '783fc7830c954b008cc7acf1ecb4d39a', "\0\0\0\1" . pack('N5', 1 .. 5) . "Name 1.0\0" ],
        [ '52aeda45171e48b1924793a4214e43f5', "\0\0\0\1\2\3\4" ],
        [ 'f8ab721e847344a0b8c81b04826e0724', "\0\0\0\1C\0m\0F\0" ],
        [ '91af9b93459b445698d15e76ea0104ac', "\0\0\0\1$thumb" ], [ '00112233445566778899aabbccddeeff', 'unknown' ]);
    foreach my $i (0 .. $#uuid) {
        my ($id, $data) = @{$uuid[$i]};
        put("Flir_user_$i.mp4", mp4('mp42', atom('udta', atom('uuid', pack('H*', $id) . $data))));
    }
}

# ---- Red -----------------------------------------------------------------------------------

{
    my $entry = sub { my ($tag, $val) = @_; return pack('nn', 4 + length $val, $tag) . $val };
    my @tags = ($entry->(0x1000, "2020010\0\0\0\0"), $entry->(0x1001, "GMT\0"), $entry->(0x1006, "123-456\0"),
        $entry->(0x1019, "RED ONE\0"), $entry->(0x101a, "1\0"), $entry->(0x1023, "20200102\0"),
        $entry->(0x1024, "030405\0"), $entry->(0x1025, "20200102\0"), $entry->(0x1026, "030405\0"),
        $entry->(0x106e, "Lens\0"), $entry->(0x2000, pack 'f>', 24), $entry->(0x200d, pack 'f>', 1.5),
        $entry->(0x4037, pack 'n4', 0, 0, 4096, 2160), $entry->(0x403b, pack 'n', 320), $entry->(0x600a, pack 'l>', 5),
        $entry->(0x5000, "\1"), $entry->(0x3000, 'abc'), $entry->(0x106f, 'x' x 250));
    my $dir = sub { my $data = join '', @_; return pack('n', length $data) . $data };
    my $red2 = sub {
        my ($n, $dir) = @_;
        my $head = pack('N', 0) . 'RED2' . "\0" x 0x38 . pack('C4', @$n, 0) .
            "\0" x (24 * $$n[0] + 20 * $$n[1] + 16 * $$n[2]) . $dir;
        substr($head, 0x4c - 0x20, 8) = pack('n4', 1, 24000, 0, 1001);
        $head .= "\0" x (0x1000 - length $head);
        substr($head, 0, 4) = pack('N', length $head);
        return $head . 'REDV' . $raw;
    };
    put_cut('Red_2.r3d', $red2->([ 1, 2, 1 ], $dir->(@tags)), 7, 8, 100, 2000);
    put('Red_2_none.r3d', $red2->([ 0, 0, 0 ], $dir->(@tags)));
    put('Red_2_search.r3d', $red2->([ 1, 1, 1 ], 'xy' . pack('n', 5) . $entry->(0x1000, "2020010\0\0\0\0") . join '',
        @tags[1 .. 5]));
    put('Red_2_nothing.r3d', $red2->([ 1, 1, 1 ], ''));
    # (a block that ends before the position of the directory)
    my $short = pack('N', 0x44 + 40) . 'RED2' . "\0" x 0x38 . pack('C4', 9, 9, 9, 0) . join '', @tags[0, 3, 4];
    put('Red_2_short.r3d', $short . "\0" x 40);
    put('Red_2_short_none.r3d', $short =~ s/\0\x0f\x10/\0\x0f\x11/r . "\0" x 40);
    put('Red_2_format.r3d', $red2->([ 0, 0, 0 ], $dir->(@tags[0 .. 11], $entry->(0xb000, 'abcd'), $tags[17])));
    my $head1 = pack('N', 0x100) . 'RED1' . pack('C*', map { $_ % 100 } 1 .. 0xf8);
    put('Red_1.r3d', $head1 . pack('N', 0x1000) . 'REOB' . "\0" x 26 . $dir->(@tags));
    put('Red_1_cut.r3d', $head1);
    put('Red_1_short.r3d', substr $head1, 0, 50);
}

# ---- Google --------------------------------------------------------------------------------

{
    # what ExifTool decrypts: gzip data that has been changed with a sequence of keys
    my $encrypt = sub {
        my ($version, $data, $damage) = (@_, sub { });
        require IO::Compress::Gzip;
        my $zip;
        IO::Compress::Gzip::gzip(\$data, \$zip, -Minimal => 1);
        $damage->() for $zip;
        $zip .= "\0" while length($zip) % 8;
        my $key = (0x2515606b << 32 | 0x4a7791cd);
        my @words = unpack 'Q<*', $zip;
        foreach (@words) {
            $key ^= $key >> 12;
            $key ^= $key << 25;
            $key ^= $key >> 27;
            { use integer; $key *= 0x2545f491 << 32 | 0x4f6cdd1d }
            $_ ^= $key;
        }
        # (the rest of the last word is random for ExifTool, so keep all of it)
        return "HDRP" . chr($version) . pack 'Q<*', @words;
    };
    my $text = join "\n", 'HDR+ makernote', 'InitParams', 'field: 5', 'other: 6', 'Logging metadata: abc',
        'ShotLogData (base64): SFhY', 'Time log', '  1 ms', '  2 ms', 'ShotParams: x: 5', 'Merged image', 'something';
    my $proto = protobuf(Image::ExifTool::GetTagTable('Image::ExifTool::Google::HDRPlusMakerNote'), '') .
        record(20, 2, [ [ 1, 0, 5 ], [ 2, 2, 'unknown' ] ]) . record(21, 5, "\1\2\3\4");
    my @google = ([ 0x10f, 2, "Google\0" ], [ 0x110, 2, "Pixel 4\0" ]);
    foreach ([ text => $encrypt->(2, $text) ], [ proto => $encrypt->(3, $proto) ], [ bad => 'HDRP' . "\2" . 'x' x 32 ],
        [ short => "HDRP\3" ], [ damaged => $encrypt->(2, $text, sub { substr($_, 20, 30) = "\xff" x 30 }) ],
        [ cut => $encrypt->(2, $text, sub { $_ = substr $_, 0, 64 }) ],
        [ checksum => $encrypt->(2, $text, sub { substr($_, -8) = 'x' x 8 }) ],
        [ header => $encrypt->(3, $proto, sub { substr($_, 2, 1) = "\1" }) ]) {
        put("Google_$$_[0].jpg", exif_jpeg('II', \@google, [ @date, [ 0x927c, 7, $$_[1] ] ]));
        my $base64 = pack 'u', $$_[1];
        $base64 =~ s/^.//mg;
        $base64 =~ s/\n//g;
        $base64 =~ tr{` -_}{AA-Za-z0-9+/};
        my $xmp = "<x:xmpmeta xmlns:x='adobe:ns:meta/'>" .
            "<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>" .
            "<rdf:Description rdf:about='' xmlns:GCamera='http://ns.google.com/photos/1.0/camera/' " .
            "GCamera:HdrPlusMakernote='$base64' GCamera:MicroVideo='1'/></rdf:RDF></x:xmpmeta>";
        put("Google_xmp_$$_[0].jpg", jpeg([ 1, "http://ns.adobe.com/xap/1.0/\0$xmp" ]));
    }
}

# ---- other cameras -------------------------------------------------------------------------

{
    # KYOCERA Contax N Digital: strings are stored backwards
    my $n_digital = pack('C156', map { $_ * 3 % 256 } 1 .. 156);
    substr($n_digital, 0x19, 7) = 'ARECOYK';
    substr($n_digital, 1, 23) = reverse pack('a23', 'N DIGITAL');
    substr($n_digital, 0x21, 20) = reverse pack('a20', '2020:01:02 03:04:05');
    put('Kyocera.raw', $n_digital);
    put('Kyocera_cut.raw', substr $n_digital, 0, 155);

    # voice recorder
    my $dss = "\2dss" . "\0" x 8 . pack('a16 a10', 'DM-20', '') . '200102030405' . '200102030505' . '000100' .
        "\0" x 700 . "a comment\0" . "\0" x 200;
    put('Olympus_voice.dss', $dss);
    put('Olympus_voice.ds2', "\3ds2" . substr $dss, 4);
    put("Olympus_voice_$_.dss", substr $dss, 0, $_) foreach 68, 69, 300;

    # Ricoh APP5
    my $rmeta = sub {
        my ($order, $num, %set) = @_;
        my $s = $order eq 'II' ? 'v' : 'n';
        my @sections = @{$set{sections}};
        my $body = join '', map { pack("$s$s", $$_[0], 2 + length $$_[1]) . $$_[1] } @sections;
        return "RMETA\0" . ($set{mark} || $order) . pack("$s*", 1, $num, 0, 10) . pack("$s", $set{count}) . "\0" x 8 .
            $body . "\0" x 4;
    };
    my @names = ('Sign type', 'location', 'Lit', 'new tag', '', '');
    my @vals = ('Stop', '', 'Yes', 'value', 'no name', '');
    my $names = join("\0", @names) . "\0";
    my $vals = join("\0", @vals) . "\0";
    foreach my $order ('II', 'MM') {
        my $nums = pack(($order eq 'II' ? 'v' : 'n') . '*', 1, 2, 0xffff, 3, 4, 0);
        my @s = ([ 1, $names ], [ 2, $vals ], [ 3, $nums ]);
        put("Ricoh_rmeta_$order.jpg", jpeg([ 5, $rmeta->($order, 0, count => 6, sections => \@s) ]));
        put("Ricoh_rmeta_text_$order.jpg", jpeg([ 5, $rmeta->($order, 0, count => 6, sections => [ @s[0, 1] ]) ]));
        put("Ricoh_rmeta_18_$order.jpg", jpeg([ 5, $rmeta->($order, 0, count => 6,
            sections => [ $s[0], [ 18, $vals ], $s[2], [ 16, 'x' ], [ 99, 'yy' ] ]) ]));
        next if $order eq 'MM';
        put('Ricoh_rmeta_short.jpg', jpeg([ 5, substr $rmeta->('II', 0, count => 6, sections => \@s), 0, 20 ]));
        put('Ricoh_rmeta_count.jpg', jpeg([ 5, $rmeta->('II', 0, count => 101, sections => \@s) ]));
        put('Ricoh_rmeta_nums.jpg', jpeg([ 5, $rmeta->('II', 0, count => 50, sections => \@s) ]));
        put('Ricoh_rmeta_order.jpg', jpeg([ 5, $rmeta->('II', 0, count => 6, sections => \@s, mark => 'XX') ]));
        put('Ricoh_rmeta_no_order.jpg', jpeg([ 1, "Exif\0\0" . tiff('II', '', [ [ 0x10f, 2, "RICOH\0" ] ]) ],
            [ 5, $rmeta->('II', 0, count => 6, sections => \@s, mark => "\0\0") ]));
        put('Ricoh_rmeta_cut.jpg', jpeg([ 5, substr $rmeta->('II', 0, count => 6, sections => \@s), 0, 60 ]));
        # sound in several segments
        my $audio = sub { my ($n, $data, $len) = @_; return [ 5, "RMETA\0II" .
            pack('v*', 1, $n, 0, 0, 0, defined $len ? $len : length $data) . $data ] };
        put('Ricoh_sound.jpg', jpeg($audio->(1, 'RIFF' . 'a' x 50), $audio->(2, 'b' x 50)));
        put('Ricoh_sound_cut.jpg', jpeg($audio->(1, 'RIFF' . 'a' x 50, 100)));
        put('Ricoh_sound_other.jpg', jpeg($audio->(1, 'abcdefgh')));
        put('Ricoh_barcode.jpg', jpeg([ 5, "RMETA\0II" . pack('v*', 1, 1, 0, 0, 0, 0) . 'BARCODE01,02,5,ABCDE,3,xyz,' .
            "\0" ], [ 5, "RMETA\0II" . pack('v*', 1, 1, 0, 0, 0) . 'ASCII' . "\0" x 10 ]));
    }
    # Ricoh Theta: timed data in videos
    my $rdt = sub { my ($order, $len, $count, @records) = @_; my ($s, $l) = $order eq 'II' ? ('v', 'V') : ('n', 'N');
        return pack($l, $count) . pack("$s$s", 1, $len) . ($order eq 'II' ? "\x23\1" : "\1\x23") . "\0" x 6 . join '',
            @records };
    foreach my $order ('II', 'MM') {
        my $end = $order eq 'II' ? '<' : '>';
        my $sensor = sub { return pack("f$end*", map { $_ / 4 } @_[0 .. 2]) . pack("Q$end", 1000 + $_[0]) };
        my @atoms = (atom('RDTA', $rdt->($order, 20, 2, $sensor->(1 .. 3), $sensor->(4 .. 6))),
            atom('RDTB', $rdt->($order, 20, 1, $sensor->(1 .. 3))),
            atom('RDTC', $rdt->($order, 20, 1, $sensor->(7 .. 9))),
            atom('RDTG', $rdt->($order, 8, 2, pack("Q$end*", 5, 6))),
            atom('RDTL', $rdt->($order, 32, 1, pack("d$end*", 1577934245, 45.5, -75.25, 100))));
        put("Ricoh_theta_$order.mp4", mp4('mp42', atom('moov', atom('udta', @atoms))));
        put("Ricoh_theta_cut_$order.mp4", mp4('mp42', atom('moov',
            atom('udta', atom('RDTA', $rdt->($order, 20, 5, $sensor->(1 .. 3))),
            atom('RDTG', $rdt->($order, 16, 1, 'x' x 16)), atom('RDTB', 'short')))));
    }

    # HP APP6
    my $tdhd = sub { my ($tag, $type, $val) = @_; return $tag . pack('VV', $type, length $val) . $val };
    my @tdhd = ($tdhd->('CSRN', 1, "SN123\0"), $tdhd->('LSLV', 1, pack 'C', 5),
        $tdhd->('ONE ', 1, "\5"),
        $tdhd->('GDEV', 0x10001, $tdhd->('CSRN', 1, 'inner') . $tdhd->('AB-1', 1, pack 'v', 7) . ' ' x 13),
        $tdhd->('NEW2', 1, pack 'V', -3 & 0xffffffff),
        $tdhd->('BIG ', 1, 'x' x 90), ' ' x 13);
    put('HP_tdhd.jpg', jpeg([ 6, 'TDHD' . pack('VV', 1, 12) . join '', @tdhd ]));
    put('HP_tdhd_cut.jpg', jpeg([ 6, 'TDHD' . pack('VV', 1, 12) . substr join('', @tdhd), 0, 40 ]));

    # JVC text
    put("JVC_text_$_.jpg", exif_jpeg('II', [ [ 0x10f, 2, "$_\0" ], [ 0x110, 2, "GR-DV700\0" ] ],
        [ @date, [ 0x927c, 7, "VER:0100QTY:STNDABC:12345NEW:\n\0\1X:ab" ] ])) foreach 'JVC', 'Victor';

    # Panasonic: times that are rounded to a full minute
    foreach ([ 1, 11, 5999.9 ], [ 2, 11, 359999.75 ], [ 3, 12, 8640000 * 3 + 5999.9999 ], [ 4, 4, 8639999 ],
        [ 5, 4, 86400000 ]) {
        my ($name, @time) = @$_;
        my $notes = sub { return "Panasonic\0\0\0" . ifd('II', $_[0] + 12, [ [ 0x29, @time ] ]) };
        put("Panasonic_time_$name.jpg", exif_jpeg('II', [ [ 0x10f, 2, "Panasonic\0" ], [ 0x110, 2, "DMC-FZ50\0" ] ],
            [ @date, [ 0x927c, 7, $notes ] ]));
    }

    # Leica maker notes in videos: the number of entries is in front of the size of the directory
    my $leica_tags = [ [ 0x303, 2, "Lens name that is long\0" ], [ 0x305, 4, 1234567 ], [ 0x407, 2, "L1000001.JPG\0" ],
        [ 0x412, 2, "STD\0" ] ];
    my $leic = sub {
        my ($name, $count, $more, $make) = @_;
        my $dir = substr ifd('II', 4, $leica_tags), 2;
        put("Leica_video_$name.mp4", mp4('mp42', atom('moov', atom('udta', atom('LEIC', pack('a22 a30 a10 a18 vV',
            $make || 'LEICA', 'LEICA T (Typ 701)', '1.0', '1.1', $count, length($dir) + $more) . $dir)))));
    };
    $leic->(all => 4, 0);
    $leic->(less => 3, -20);
    $leic->(long => 4, 1);
    $leic->(small => 100, 0);
    $leic->(none => 0, 0);
    $leic->(count => 256, 0);
    $leic->(other => 4, 0, 'Panasonic');
    put('Leica_video_short.mp4', mp4('mp42', atom('moov', atom('udta', atom('LEIC', pack 'a80 a5', 'LEICA', 'abcde')))));

    # Multi-Picture Format: the images are in the trailer, and their offsets relative to the TIFF header at position 10
    my $mpf = sub {
        my ($order, $shift, @images) = @_;
        my $l = $order eq 'II' ? 'V' : 'N';
        my $s = $order eq 'II' ? 'v' : 'n';
        my $build = sub {
            my $pos = shift;
            my $list = join '', map { my $at = $pos - 10; $pos += length $$_[1];
                pack("$l$l$l$s$s", $$_[0], length $$_[1], $$_[1] eq $images[0][1] ? 0 : $at + $shift, 0, 0) } @images;
            return jpeg([ 2, "MPF\0" . tiff($order, '', [ [ 0xb000, 7, '0100' ], [ 0xb001, 4, scalar @images ],
                [ 0xb002, 7, $list ], [ 0xb201, 4, 0x02030201 ] ]) ], [ 1, "Exif\0\0" . tiff('II', '', [
                    [ 0x10f, 2, "Me\0" ] ]) ]);
        };
        return $build->(length $build->(0)) . join '', map { $$_[1] } @images[1 .. $#images];
    };
    my $small = sub { return exif_jpeg('MM', [ [ 0x10f, 2, "Maker $_[0]\0" ], [ 0x110, 2, "Model $_[0]\0" ] ],
        [ @date ]) };
    foreach my $order ('II', 'MM') {
        my @images = ([ 0x20030000, 'main' ], [ 0x010001, $small->(1) ], [ 0x010002, $small->(2) ],
            [ 0x020001, $small->(3) ]);
        put("MPF_$order.jpg", $mpf->($order, 0, @images));
        put("MPF_shift_$order.jpg", $mpf->($order, 5, @images));
        put("MPF_far_$order.jpg", $mpf->($order, 50000, @images));
        put("MPF_one_$order.jpg", $mpf->($order, 0, @images[0, 3]));
        put("MPF_nested_$order.jpg", $mpf->($order, 0, $images[0], [ 0x030000, $mpf->('II', 0, @images[0, 1, 2]) ],
            $images[3]));
    }

    # trailers of phones: Google (listed in XMP), Vivo and OnePlus
    my $google = sub {
        my ($data, @items) = @_;    # items: semantic, type, length, padding
        my $list = join '',
            map { "<rdf:li rdf:parseType='Resource'><Container:Item Item:Mime='$$_[1]' Item:Semantic='$$_[0]'" .
            (defined $$_[2] ? " Item:Length='$$_[2]'" : '') . (defined $$_[3] ? " Item:Padding='$$_[3]'" : '') .
                "/></rdf:li>" } @items;
        my $xmp = "<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>" .
            "<rdf:Description rdf:about='' xmlns:Container='http://ns.google.com/photos/1.0/container/' " .
            "xmlns:Item='http://ns.google.com/photos/1.0/container/item/'><Container:Directory><rdf:Seq>$list</rdf:Seq>" .
            "</Container:Directory></rdf:Description></rdf:RDF></x:xmpmeta>";
        return jpeg([ 1, "http://ns.adobe.com/xap/1.0/\0$xmp" ]) . $data;
    };
    my $clip = mp4('mp42', atom('moov', atom('mvhd', "\0" x 100)));
    my @first = ('Primary', 'image/jpeg');
    my ($small1, $n1, $n2) = ($small->(1), length $small->(1), length $clip);
    put('Google_map.jpg', $google->($small1 . $clip, [ @first ], [ 'GainMap', 'image/jpeg', $n1 ],
        [ 'MotionPhoto', 'video/mp4', $n2 ]));
    put('Google_gap.jpg', $google->("some data$small1$clip", [ @first, 0 ], [ 'GainMap', 'image/jpeg', $n1 ],
        [ 'MotionPhoto', 'video/mp4', $n2 ]));
    put('Google_padding.jpg', $google->("${small1}1234567$clip", [ @first, 0, 0 ], [ 'my-new_map.x', 'image/jpeg',
        $n1, 7 ],
        [ 'my clip', 'video/mp4', $n2, 0 ]));
    put('Google_second_gap.jpg', $google->("${small1}1234567$clip", [ @first ], [ 'GainMap', 'image/jpeg', $n1 ],
        [ 'MotionPhoto', 'video/mp4', $n2 ]));
    put('Google_other.jpg', $google->($small1 . $clip, [ @first, 0 ], [ 'Audio', 'audio/mp4', 10 ],
        [ 'Depth', 'image/jpeg', $n1 ], [ 'More', 'x', $n2 ], [ 'Clip', 'video/mp4', $n2 ], [ 'End', 'y', 99 ]));
    put('Google_no_length.jpg', $google->($small1 . $clip, [ @first ], [ 'Audio', 'audio/mp4', 10 ],
        [ 'Depth', 'image/jpeg', $n1 ],
        [ 'NoLength', 'image/jpeg' ], [ 'Clip', 'video/mp4', $n2 ]));
    put('Google_long.jpg', $google->($small1, [ @first ], [ 'GainMap', 'image/jpeg', $n1 + 1 ]));
    put('Google_gap_long.jpg', $google->("data$small1", [ @first ], [ 'GainMap', 'image/jpeg', $n1 + 1 ]));
    put('Google_gap_other.jpg', $google->('data' x 10, [ @first ], [ 'GainMap', 'image/jpeg', 20 ]));
    put('Google_numbers.jpg', $google->($small1 . $clip, [ @first ], [ 'GainMap', 'image/jpeg', 'abc' ],
        [ 'Clip', 'image/jpeg', -5 ]));
    put('Google_fraction.jpg', $google->($small1 . $clip, [ @first ], [ 'GainMap', 'image/jpeg', $n1 ],
        [ 'Clip', 'video/mp4', 9.5 ]));
    put("Google_length_$_.jpg", $google->("data$small1", [ @first ], [ 'GainMap', 'image/jpeg', $_ ]))
        foreach -5, 'abc', '1e2', '0x10', 'inf', '0', '00';
    # (padding that isn't a number, is a fraction, or is only there for some items)
    my @pads = ([ 0, '7x', 0 ], [ 0, 'abc', 1 ], [ 0, 7.9, 0 ], [ 0, -1, 'x' ], [ 0, 7 ], [ undef, 0 ]);
    foreach my $n (0 .. $#pads) {
        my ($first, $second, $third) = @{$pads[$n]};
        put("Google_padding$n.jpg", $google->("${small1}1234567$clip", [ @first, 0, $first ],
            [ 'GainMap', 'image/jpeg', $n1, $second ], [ 'Clip', 'video/mp4', $n2, $third ]));
    }
    put('Google_one.jpg', $google->($small1, [ @first ]));
    put('Google_none.jpg', $google->('', [ @first ], [ 'GainMap', 'image/jpeg', $n1 ]));
    put('Google_exif.jpg', exif_jpeg('II', [ [ 0x10f, 2, "Google\0" ], [ 0x110, 2, "Pixel 8\0" ] ], [ @date ],
        [ 1, substr($google->('', [ @first ], [ 'Depth', 'image/jpeg', $n1 ], [ 'MotionPhoto', 'video/mp4', $n2 ]),
            6) =~
        s/<\/x:xmpmeta>.*/<\/x:xmpmeta>/sr ]) . $small1 . $clip);

    my $vivo_end = "\xff\xff\xff\xff\x1b*9HWfu\x84\x93\xa2\xb1";
    my $vivo_json = 'vivo{"a":{"b":1},"c":[1,2]}' . "\0";
    put('Vivo.jpg', $thumb . "streamdata${small1}streaminfo$vivo_json..$vivo_end");
    put('Vivo_count.jpg', $thumb . "junk streamdata${small1}streamcoun$vivo_json$vivo_end");
    put('Vivo_json.jpg', $thumb . "$vivo_json$vivo_end");
    put('Vivo_open.jpg', $thumb . 'vivo{"a":1' . $vivo_end);
    put('Vivo_image.jpg', $thumb . "streamdata${small1}stream$vivo_end");
    put('Vivo_none.jpg', $thumb . "nothing$vivo_end");
    my $plus = sub {
        my ($json, $data, $len) = @_;
        return $thumb . $data . $json . "\0\0jxrs" . pack 'V', defined $len ? $len : 10 + length $json;
    };
    my $items = join ',', map { sprintf '{"name":"%s","length":%s,"offset":%s,"version":1}',
        @$_ } [ 'watermark.device', 9, 30 ],
        [ 'private.emptyspace', 4, 21 ], [ 'other.name', 5, 17 ], [ 'zero', 0, 5 ], [ 'far', 5, 5000 ],
            [ 'long', 500, 4 ];
    my $plus_data = "\1\2\3\4\5dev\0" . pack('N', 30) . 'value' . 'rest of data';
    put('OnePlus.jpg', $plus->("[$items]", $plus_data));
    put('OnePlus_near.jpg', $plus->('[' . $items =~ s/,\{"name":"far".*//r . ']', $plus_data));
    put('OnePlus_empty.jpg', $plus->('[]', ''));
    put('OnePlus_object.jpg', $plus->('{"name":"watermark.device"}', $plus_data));
    put('OnePlus_error.jpg', $plus->('[{"name":', $plus_data));
    put('OnePlus_length.jpg', $plus->("[$items]", $plus_data, 100_000));
    put('OnePlus_small.jpg', $plus->("[$items]", $plus_data, 8));

    # PhotoMechanic trailer
    my $iptc = sub { my ($id, $val) = @_; return "\x1c\2" . pack('Cn', $id, length $val) . $val };
    my $pm = $iptc->(209, pack 'N', 1) . $iptc->(210, pack 'N', 100) . $iptc->(216, pack 'N', 1) . $iptc->(221,
        pack 'N', 3);
    put('PhotoMechanic.jpg', $thumb . $pm . pack('N', length $pm) . 'cbipcbbl');
    put('PhotoMechanic_bad.jpg', $thumb . $pm . pack('N', 50000) . 'cbipcbbl');
    put('PhotoMechanic_negative.jpg', $thumb . $pm . pack('N', 0x80000001) . 'cbipcbbl');

    # Qualcomm
    my $q = sub { my ($name, $format, $val) = @_; return pack('vC', length $val, length $name) . $name .
        pack('Cvv', $format, 1, 1) . $val };
    put('Qualcomm.jpg', jpeg([ 7, "\x1aQualcomm Camera Attributes" . $q->('aec_current_sensor_luma', 2, pack 'V', 5) .
        $q->('af_position', 1, pack 'v', 7) . $q->('made_up_tag[3]', 5, pack 'f<', 1.5) .
        $q->('another.one', 9, 'abc') . $q->('text_value', 0, "\1\2\3") . $q->('cut', 1, 'ab') ]));
    put('Qualcomm_cut.jpg', jpeg([ 7, "\x1aQualcomm Camera Attributes" .
        substr $q->('aec_current_sensor_luma', 2, pack 'V', 5), 0, 20 ]));
    put('Qualcomm_dual.jpg',
        jpeg([ 4, "Qualcomm Dual Camera Attributes\nLens = 5\nmade_up_name = a b\nno value\nlast = 1\n" ]));
    put('Qualcomm_dual2.jpg', jpeg([ 4, "Qualcomm Dual Camera AttributesLens = 5\nmade_up_name = a b\n= x\n0=1\n" .
        "with space  =  2  \nT\xc3\xa9l=\xe9\nno value\nlast = 1\n" ]));

    # DJI
    my @dji = ([ 0x10f, 2, "DJI\0" ], [ 0x110, 2, "MAVIC2-ENTERPRISE-ADVANCED\0" ]);
    my $params = pack 's<*', map { $_ * 3 } 1 .. 100;
    foreach ([ 1 => "\xaa\x55\x12\x06$params" ], [ 2 => 'x' x 32 . "\x2c\1\x20\0$params" ],
        [ '2b' => 'x' x 64 . "\x2c\1\x20\0$params" ], [ 3 => 'x' x 32 . "\xaa\x55\x38\0$params" ],
        [ other => 'nothing' ]) {
        put("DJI_thermal_$$_[0].jpg", exif_jpeg('II', \@dji, [ @date ], [ 4, $$_[1] ], [ 5, 'calibration' ]));
    }
    put('DJI_info.jpg', exif_jpeg('II', \@dji, [ @date ], [ 7, "DJI-DBG\0" . '[ae_dbg_info:1 2 3][af_dbg_info:' .
        "\1\2" . '][no value][new_info:abc' . "\0\0" . '][gps_info:x[y]z]' ]));
    put('DJI_info_makernote.jpg', exif_jpeg('II', \@dji, [ @date,
        [ 0x927c, 7, '[ae_dbg_info:1 2 3][sensor_id:abc]' ] ]));

    # Leica S2: maker notes after the image
    foreach ([ S2 => 0, 'S2' ], [ S2_moved => 30, 'S2' ], [ M => 0, 'LEICA M (Typ 240)' ], [ S2_lost => 9000, 'S2' ]) {
        my ($name, $shift, $model) = @$_;
        my $notes = sub { my $pos = shift; return "LEICA\0\x02\xff" .
            ifd('II', $pos + 8, [ [ 0x300, 4, 5 ], [ 0x303, 2, "Lens name that is long\0" ], [ 0x304, 3, 1 ],
            [ 0x311, 2, "text value here\0" ] ]) . "\0" x 300 };
        my $build = sub {
            my ($at, $len) = @_;
            my $exif = exif_jpeg('II', [ [ 0x10f, 2, "Leica Camera AG\0" ], [ 0x110, 2, "$model\0" ] ],
                [ @date, [ 0x927c, 7, "\0" x 8 ] ]);
            $exif =~ s/(\x7c\x92\x07\0)..../$1 . pack('V', $len)/se;
            $exif =~ s/(\x7c\x92\x07\0....)..../$1 . pack('V', $at)/se;
            return $exif;
        };
        my $len = length $build->(0, 0);
        # (the offset is relative to the TIFF header at position 12)
        my $data = $notes->($len - 12 + $shift);
        put("Leica_$name.jpg", $build->($len - 12 + ($name eq 'S2_lost' ? $shift : 0), length $data) . $data);
    }
    # The same with a preview image. The offset of this one is relative to the start of the notes, and all others are
    # positions in the file. Inputs: name, model, byte order, data between directory and values, data in front, text of lens
    my $trailer = sub {
        my ($name, $model, $order, $gap, $junk, $lens, %set) = @_;
        my $l = $order eq 'II' ? 'V' : 'N';
        my $build = sub {
            my ($at, $len) = @_;
            my $exif = exif_jpeg('II', [ [ 0x10f, 2, "Leica Camera AG\0" ], [ 0x110, 2, "$model\0" ] ],
                [ @date, [ 0x927c, 7, "\0" x 8 ] ]);
            $exif =~ s/(\x7c\x92\x07\0)......../$1 . pack('VV', $len, $at)/se;
            return $exif;
        };
        my $pos = length $build->(0, 0);
        my $size = 0;
        my $notes = sub {
            my $start = $pos + length($junk) + 8;
            # (the values start after a directory of four entries)
            my $gap_size = length $gap;
            my $dir = ifd($order, $start + $gap_size, [ [ 0x300, 7, $thumb ], [ 0x303, 2, "$lens\0" ], [ 0x304, 4, 1500 ],
                [ 0x311, 10, -3, 2 ] ]);
            my $at = 8 + 2 + 48 + 4 + $gap_size;
            my $id = $order eq 'II' ? "\0\3\7\0" : "\3\0\0\7";
            $dir =~ s/(\Q$id\E....)..../$1 . pack($l, $set{preview} || $at)/se;
            substr($dir, 54, 0) = $gap;
            return $junk . "LEICA\0\x02\xff" . $dir;
        };
        my $data = $set{data} // $notes->();
        put("Leica_trailer_$name.jpg", $build->($pos - 12 + ($set{lost} || 0), length($data) + ($set{more} || 0)) . $data .
            ($set{end} || ''));
    };
    my $long = 'SUMMARIT-S 1:2.5/70mm ASPH. CS and a lot of other text';
    my $zeros = "\0" x 282;
    foreach my $order ('II', 'MM') {
        $trailer->("S2_$order", 'S2', $order, $zeros, '', $long);
        $trailer->("S2_rewritten_$order", 'S2', $order, '', '', $long);
        $trailer->("M_$order", 'LEICA M (Typ 240)', $order, "\1" x 114, '', $long);
        $trailer->("S_$order", 'LEICA S (Typ 006)', $order, "\1" x 114, '', $long);
        $trailer->("S2_junk_$order", 'S2', $order, $zeros, 'junk' x 20, $long);
    }
    $trailer->('M_short', 'LEICA M (Typ 240)', 'II', "\1" x 114, '', 'Lens');
    $trailer->('S2_all_zero', 'S2', 'II', $zeros, '', "\0" x 80, preview => 5000);
    $trailer->('S2_garbage', 'S2', 'II', '', '', '', data => 'something else' x 9);
    $trailer->('S2_far_junk', 'S2', 'II', $zeros, 'x' x 300, $long);
    $trailer->('S2_missing', 'S2', 'II', '', '', '', data => '', more => 500);
    $trailer->('S2_lost', 'S2', 'II', $zeros, '', $long, lost => 77);
    $trailer->('S2_long', 'S2', 'II', $zeros, '', $long, more => 5000);
    $trailer->('S2_no_preview', 'S2', 'II', $zeros, '', $long, preview => 90000);
    # (the trailer of PhotoMechanic says that it starts before the end of the image)
    my $large = pack('C2Cn N', 0x1c, 2, 209, 4, 1) . pack('N', 300) . 'cbipcbbl';
    $trailer->('S2_negative', 'S2', 'II', '', '', '', data => '', more => 500, end => $large);
    $trailer->('S2_photo_mechanic', 'S2', 'II', $zeros, '', $long, end => pack('C2Cn N', 0x1c, 2, 209, 4, 1) .
        pack('N', 9) . 'cbipcbbl');

    # tags of the Windows Explorer in videos
    my $wide = sub { return join('', map { pack 'v', ord } split //, $_[0]) . "\0\0" };
    my $value = sub { my ($type, $data) = @_; return pack('Nn', 6 + length $data, $type) . $data };
    my $xtra = sub { my ($name, @vals) = @_; my $data = pack('N', length $name) . $name . pack('N', scalar @vals) .
        join '', @vals; return pack('N', 4 + length $data) . $data };
    my @xtra = ($xtra->('WM/Category', $value->(8, $wide->('one')), $value->(8, $wide->('two'))),
        $xtra->('WM/SharedUserRating', $value->(19, pack 'VV', 75, 0)),
        $xtra->('Title', $value->(8, $wide->("T\xe9st"))),
        $xtra->('WM/EncodingTime', $value->(21, pack 'VV', 0x9c4ac400, 0x1d5c119)),
        $xtra->('NewText', $value->(8, $wide->('abc'))), $xtra->('WM/NewID', $value->(72, pack 'C16', 1 .. 16)),
        $xtra->('Other', $value->(65, 'binary')), $xtra->('not a name!', $value->(8, $wide->('x'))),
        $xtra->('WM/PeriodDate', $value->(9999, 'abc')), $xtra->('Other2', $value->(65, pack('V2V', 64, 0, 0x1d5c119))),
        $xtra->('Other3', $value->(65, pack('V3', 31, 4, 0x620061) . "c\0\0\0")), $xtra->('Other4', $value->(65,
            'abc')),
        $xtra->('WM/Time', $value->(21, "\0" x 8), $value->(21, "\xff" x 8)), $xtra->('Number', $value->(19,
            "\xff" x 8)),
        $xtra->('Number2', $value->(19, 'abc')), $xtra->('New ID', $value->(72, 'abc')),
        # (lengths that don't match the data: the first is little-endian)
        $xtra->('Length', pack('Vv', 10, 8) . $wide->('a')), $xtra->('Length2', pack('Nn', 0, 8) . $wide->('a')),
        pack('NNa7Na10', 29, 7, 'Length3', 3, 'abcd'), pack('NNa7Na10', 29, 7, 'Length4', 3, "\0\0\0\7\0\x08abcd"),
        pack('NNa7Na10', 29, 7, 'Length5', 0, "\0\0\0\3\0\x08abcd"),
        pack('NNa7Na10', 29, 7, 'Length6', 3, "\0\0\0\0\0\x08abcd"),
        pack('NNa7Na10', 29, 7, 'Length7', 9, "\0\0\0\1\0\x08abcd"));
    put('Microsoft_xtra.mp4', mp4('mp42', atom('moov', atom('udta', atom('Xtra', @xtra)))));
    foreach my $i (0 .. $#xtra) {
        put("Microsoft_xtra_$i.mp4", mp4('mp42', atom('moov', atom('udta', atom('Xtra', $xtra[$i])))));
        put("Microsoft_xtra_cut_$i.mp4", mp4('mp42', atom('moov',
            atom('udta', atom('Xtra', substr $xtra[$i], 0, -3)))));
    }
}

# ---- movies --------------------------------------------------------------------------------

{
    my $user = sub { return atom('moov', atom('udta', @_)) };
    # one binary table for each maker
    my %tags = (Fuji => 'FUJIFILM DIGITAL CAMERA', Kodak => 'EASTMAN KODAK COMPANY',
        Konica => 'KONICA MINOLTA DIGITAL CAMERA', Minolta => 'MINOLTA DIGITAL CAMERA', Nikon => 'NIKON DIGITAL CAMERA',
        Olympus2 => 'OLYMPUS DIGITAL CAMERA', Pentax => 'PENTAX DIGITAL CAMERA', Samsung => 'SAMSUNG DIGITAL CAMERA',
        Sanyo => 'SANYO DIGITAL CAMERA', Unknown => 'SOME CAMERA');
    foreach my $maker (sort keys %tags) {
        my $data = pack('a30', $tags{$maker}) . 'X' . bytes(400, length $maker);
        put("Tags_$maker.mov", mp4('qt  ', $user->(atom('TAGS', $data))));
        put("Tags_$maker.mp4", mp4('mp42', $user->(atom('TAGS', $data)))) if $maker eq 'Sanyo';
        put("Tags_${maker}_short.mov", mp4('qt  ', $user->(atom('TAGS', substr $data, 0, 0x55))));
    }
    put('Tags_Olympus1.mov', mp4('qt  ', $user->(atom('TAGS', "OLYMPUS DIGITAL CAMERA\0" . "\1" x 9 . "\1\0" .
        bytes(300, 1)))));
    put('Tags_Olympus3.mov', mp4('qt  ', $user->(atom('TAGS', "OLYMPUS DIGITAL CAMERA\0" . "\1" x 21 . "\x0a\0\0\0" .
        bytes(300, 2)))));
    put('Tags_Olympus4.mov', mp4('qt  ', $user->(atom('TAGS', "\0" x 16 . "OLYM\0" . bytes(300, 3)))));
    my $exif_ifd = sub { return ifd(@_[0, 1], [ [ 1, 3, 5 ], [ 2, 3, 640, 480 ], [ 8, 3, 2 ], [ 0x12, 4, 1000 ],
        [ 0x14, 3, 9 ], [ 0x23f, 2, "a longer text\0" ] ]) };
    my @atoms = (MMA0 => pack('a20 a16', 'MINOLTA', 'V1.0'), MMA1 => bytes(60, 4), FFMV => pack('a34', '\\DCIM\\100') .
        "\0", scrn => pack('V', length $thumb) . $thumb, thmb => pack('V', length $thumb) . $thumb,
        PXTH => pack('V', length $thumb) . $thumb, PENT => pack('a24 a24', 'PENTAX', 'Optio WG-2') . bytes(200, 6),
        PXMN => "PENTAX \0MM" . $exif_ifd->('MM', 10), uuid => "PROF!\xd2\x4f\xce\xbb\x88\x69\x5c\xfa\xc9\xc7\x40" .
        pack('NN', 0, 1) . atom('OLYM', pack('a26 a24', 'OLYMPUS', 'TG-810') . bytes(300, 7)),
        PANA => pack('a22 a16', 'Panasonic', 'DMC-FT20') . bytes(20000, 8), LEIC => pack('a22 a16', 'LEICA', 'V-LUX') .
        bytes(17000, 9), RICO => "\xff\xe1\0\x40Exif\0\0" . tiff('II', '', [ [ 0x10f, 2, "RICOH\0" ] ]) . "\0" x 20,
        RTHU => $thumb, RMKN => tiff('II', '', [ [ 0x10f, 2, "RICOH\0" ] ]),
        btec => 'beauty_enable=1;smoother=5;new_one=2;nothing;lipstick=', '@sec' => bytes(100, 10));
    while (@atoms) {
        my ($type, $data) = splice @atoms, 0, 2;
        (my $name = $type) =~ tr/@//d;
        # (the profile is at the top level)
        my $where = $type eq 'uuid' ? sub { return @_ } : $user;
        put("Atom_$name.mp4", mp4('mp42', $where->(atom($type, $data))));
        put("Atom_${name}_cut.mp4", mp4('mp42', $where->(atom($type, substr $data, 0, 40))));
    }
    put('Atom_thmb_pentax.mov', mp4('qt  ', $user->(atom('thmb', "PENTAX \0II" . $exif_ifd->('II', 10)))));
    put('Atom_PXMN_little.mov', mp4('qt  ', $user->(atom('PXMN', "PENTAX \0II" . $exif_ifd->('II', 10)))));
    put('Atom_PXMN_ricoh.mov', mp4('qt  ', $user->(atom('PXMN', "RICOH\0II" . $exif_ifd->('II', 8)))));
    put('Atom_PXMN_other.mov', mp4('qt  ', $user->(atom('PXMN', 'something else'))));
    # Panasonic: the directory of maker notes is at one of several places
    my $leic = sub { my $dir = ifd('II', 4, [ [ 0x25, 2, "serial\0" ], [ 0x303, 2, "Lens name\0" ],
        [ 0x311, 2, "x\0" ] ]); return substr($dir, 0, 2) . pack('V', length($dir) + 4 - 2) . substr($dir, 0, 2) .
        substr($dir, 2) };
    foreach my $make (qw(Panasonic LEICA)) {
        my $data = pack('a22 a16', $make, 'DMC-FT20') . "\0" x (17000 - 38);
        foreach my $at ($make eq 'LEICA' ? (0x3e, 0x40, 0x5e, 0x7e, 0x86, 0x4000, 0x4036)
            : (0x4000, 0x4080, 0x200080)) {
            next if $at > length $data;
            my $block = $data;
            substr($block, $at, 200) = $leic->() . "\0" x (200 - length $leic->());
            put(sprintf('Atom_%s_%x.mp4', $make, $at), mp4('mp42', $user->(atom('PANA', $block))));
        }
    }

    # timed metadata
    my $rtmd = sub { return pack('n', 0x1c) . "\0" x 26 . join '', @_ };
    my $tag = sub { my ($id, $val) = @_; return pack('nn', $id, length $val) . $val };
    my @sony = ($tag->(0x8000, pack 'n', 0x9c40), $tag->(0x8109, pack 'NN', 1, 50), $tag->(0x810b, pack 'n', 400),
        $tag->(0x810a, pack 'n', 200), $tag->(0x8114, 'ILCE-7SM3 1234567'), $tag->(0x8500, "\2\3\0\0"),
        $tag->(0x8501, "N\0"),
        $tag->(0x8502, pack 'N6', 45, 1, 30, 1, 1500, 100), $tag->(0x8503, "W\0"),
        $tag->(0x8504, pack 'N6', 75, 1, 15, 1, 2500, 100), $tag->(0x8505, "\0"), $tag->(0x8506, pack 'N2', 1234, 10),
        $tag->(0x8507, pack 'N6', 1, 1, 2, 1, 3, 1),
        $tag->(0x850a, "A\0"), $tag->(0x850d, pack 'N2', 5, 2), $tag->(0x8512, "WGS-84\0"),
        $tag->(0x851c, "2024:05:06\0"), $tag->(0xe303, "\3"), $tag->(0xe304, "\x20\x24\5\6\7\x08\x09\0"),
        $tag->(0xe43b, "\1\2\3\4"), $tag->(0xe44b, bytes(120, 11)),
        $tag->(0x7777, 'new'), "\6\x0e" . "\x2b\x34" x 7 . "\5\6");
    put('Sony_rtmd.mp4', timed('mp42', 'rtmd', '', $rtmd->(@sony[0 .. 10]),
        $rtmd->(pack('nn', 0x8300, 100) . join '', @sony), $rtmd->(@sony[4, 5], "\0\0\0\0", $sony[6]),
        $rtmd->(substr $sony[7], 0, 10), "\0"));
    # (tags that aren't known well)
    my %rest = (0x3210 => 1, 0x3219 => 1, 0x321a => 1, 0x8001 => 2, 0x8004 => 2, 0x8005 => 2, 0x800a => 2, 0x800b => 2,
        0x8100 => 1, 0x8101 => 1, 0x8104 => 2, 0x8105 => 2, 0x8106 => 8, 0x810c => 2, 0x810d => 1, 0x8115 => 2,
        0x8509 => 2, 0x851d => 11, 0xe000 => 16, 0xe300 => 1, 0xe301 => 4, 0xe302 => 1, 0xe435 => 4, 0xe437 => 4,
        0xe445 => 4);
    put('Sony_rtmd_rest.mp4', timed('mp42', 'rtmd', '', map { my $seed = $_; $rtmd->(map { $tag->($_,
        $_ == 0x8509 ? "V\0" : $_ == 0x851d ? "2024:05:0$seed\0" : bytes($rest{$_}, $_ + $seed)) } sort keys %rest) } 1 .. 4));

    # drones of Parrot, and phones
    my $mett = sub { my ($type, @samples) = @_; return timed('mp42', 'mett', "\0$type\0", @samples) };
    my $sized = sub { my ($id, $words, $n) = @_; return $id . pack('n', $words) . bytes(4 * $words, $n) };
    my @parrot = ([ P1 => $sized->('P1', 14, 1) ], [ P2 => $sized->('P2', 13, 2) ], [ P3 => $sized->('P3', 17, 3) ],
        [ V1 => bytes(60, 4) ],
        [ E => $sized->('P2', 13, 5) . $sized->('E1', 2, 6) . $sized->('E2', 9, 7) . $sized->('E3', 13, 8) .
        $sized->('E9', 2, 9) ], [ short => "P1\0\x50abc" ]);
    put("Parrot_$$_[0].mp4", $mett->('application/vnd.parrot.videometadata', $$_[1], $$_[1])) foreach @parrot;
    foreach my $type (qw(accel accel-0 gyro gyro-0 video-0 custom-event)) {
        my $records = join '', map { "\x0a" . chr($_) . bytes($_, 20 + $_) } 40, 33, 51;
        put("Parrot_$type.mp4", $mett->("application/arcore-$type", $records, "\x0a\0" . bytes(50, 12), "\x0a\xff" .
            bytes(50, 13), 'other'));
    }

    # drones and cameras of DJI
    my $dji = Image::ExifTool::GetTagTable('Image::ExifTool::DJI::Protobuf');
    my %protocol = map { /^(.*?)_\d+(-\d+)*$/ ? ($1 => 1) : () } keys %$dji;
    foreach my $name (sort keys(%protocol), 'dvtm_new') {
        my $data = record(1, 2, [ [ 1, 2, [ [ 1, 2, "$name.proto" ], [ 2, 2, '02.00.03' ] ] ] ]) .
            protobuf($dji, "${name}_") . record(9, 2, [ [ 1, 0, 5 ],
            [ 2, 2, [ [ 3, 5, "\1\2\3\4" ], [ 4, 2, "a\1b" ], [ 5, 1, "\1\2\3\4\5\6\7\x88" ] ] ] ]) .
            record(10, 2, 'text');
        put("DJI_$name.mp4", timed('mp42', 'djmd', '', $data, substr($data, 0, -3)));
        put("DJI_debug_$name.mp4", timed('mp42', 'dbgi', '', $data)) if $name =~ /203/;
    }

    # chunks of AVI files
    my $chunk = sub { my ($id, $data) = @_; return pack('a4V', $id, length $data) . $data .
        (length($data) & 1 ? "\0" : '') };
    my $riff = sub { my ($type, @chunks) = @_; my $data = join '', $type, @chunks;
        return 'RIFF' . pack('V', length $data) . $data };
    my $list = sub { my ($type, @chunks) = @_; return $chunk->('LIST', join '', $type, @chunks) };
    my $olym = "OLYMDigital Camera\0" . bytes(300, 14);
    foreach ([ olympus => $chunk->('JUNK', $olym) ], [ pentax => $list->('hydt',
        $chunk->('hymn', "PENTAX \0MM" . $exif_ifd->('MM', 0))) ],
        [ pentax2 => $list->('pntx', $chunk->('mknt', "PENTAX \0II" . $exif_ifd->('II', 0))) ],
        [ pentax_junk => $chunk->('JUNK', "IIII\1\0" . "\0" x 6 . pack('a32', 'PENTAX Optio RS1000') . "\0" x 100) ],
        [ pentax_junk2 => $chunk->('JUNK', "PENTDigital Camera\0" . bytes(500, 15)) ],
        [ ricoh => $chunk->('JUNK', $chunk->('ucmt', "ASCII\0\0\0A comment  ") .
        $chunk->('mnrt', "Ricoh\0\0\0" . $exif_ifd->('MM', 8)) . $chunk->('rdc2', "\1\2\3") .
        $chunk->('thum', $thumb)) ],
        [ junk => $chunk->('JUNK', "Some text\0\0") ])
    {
        put("Riff_$$_[0].avi", $riff->('AVI ', $$_[1]));
    }
    put('Riff_olympus.wav', $riff->('WAVE', $chunk->('olym', "\0" x 12 . pack('a16', 'LS-10') . pack('V', 12) .
        "\0" x 26 . '200102030405' . '200102030505' . '000100' . bytes(200, 16))));
}

# ---- Phase One -----------------------------------------------------------------------------

{
    my %type = (string => 1, int16s => 2, int32s => 4);
    # Inputs: byte order, 0 for the main directory or 1 for the calibration data, [ tag, format, data ]
    my $phase = sub {
        my ($order, $calibration, @tags) = @_;
        my $l = $order eq 'II' ? 'V' : 'N';
        my $size = $calibration ? 12 : 16;
        my $data = $order x 2 . ($calibration ? pack($l, 1) : $order eq 'II' ? "\0waR" : 'Raw.');
        my ($dir, $rest) = ('', '');
        foreach (@tags) {
            my ($id, $format, $val) = @$_;
            my $len = length $val;
            my $at = 12 + length $rest;
            $dir .= pack($l, $id) . ($calibration ? '' : pack($l, $format)) . pack($l, $len) .
                ($len > 4 ? pack($l, $at) : pack 'a4', $val);
            $rest .= $val . "\0" x (-$len & 3) if $len > 4;
        }
        return $data . pack($l, 12 + length $rest) . $rest . pack("$l$l", scalar @tags, 0) . $dir;
    };
    my @other = ([ 0x10f, 2, "Phase One A/S\0" ], [ 0x110, 2, "P 45+\0" ]);
    foreach my $order ('II', 'MM') {
        my $end = $order eq 'II' ? '<' : '>';
        my @cal = ([ 0x400, 0, pack "L$end*", 1 .. 10 ], [ 0x401, 0, pack "f$end*", 1.5, 2.5 ], [ 0x404, 0, "text\0" ],
            [ 0x405, 0, bytes(30, 1) ], [ 0x406, 0, bytes(16, 2) ], [ 0x407, 0, "serial\0" ],
            [ 0x408, 0, pack "f$end*", 1 .. 4 ],
            [ 0x40b, 0, bytes(20, 3) ], [ 0x40f, 0, bytes(40, 4) ], [ 0x410, 0, bytes(40, 5) ],
            [ 0x413, 0, pack "d$end*", 1, 2 ], [ 0x414, 0, bytes(40, 6) ], [ 0x416, 0, bytes(40, 7) ],
            [ 0x418, 0, bytes(40, 8) ], [ 0x419, 0, pack "f$end*", 1 .. 6 ],
            [ 0x41a, 0, pack "f$end*", 1 .. 8 ], [ 0x99, 0, 'new' ]);
        my @tags = ([ 0x100, 4, pack "l$end", 5 ], [ 0x102, 1, "SN123456\0" ], [ 0x105, 4, pack "l$end", 100 ],
            [ 0x106, 4, pack "f$end*", map { $_ / 9 } 1 .. 9 ], [ 0x107, 4, pack "f$end*", 1.5, 1, 1.25 ],
            [ 0x108, 4, pack "l$end", 5000 ],
            [ 0x10e, 4, pack "l$end", 3 ], [ 0x10f, 1, bytes(100, 9) ], [ 0x110, 1, $phase->($order, 1, @cal) ],
            [ 0x112, 4, pack "l$end", 1577934245 ], [ 0x203, 1, "Software 1.0\0" ], [ 0x210, 4, pack "f$end", 25.5 ],
            [ 0x21c, 4, pack "l$end*", 1 .. 5 ],
            [ 0x223, 2, pack "s$end*", 1 .. 8 ], [ 0x301, 1, "Fw 1\0" ], [ 0x400, 4, pack "f$end", 6.5 ],
            [ 0x401, 4, pack "f$end", 4 ], [ 0x403, 4, pack "f$end", 80 ], [ 0x412, 1, "Lens\0" ],
            [ 0x999, 4, pack "f$end", 0.5 ], [ 0x998, 7, pack "l$end", 1 ]);
        my $iiq = sub { return tiff($order, $raw, [ image_tags(), @other,
            [ 0x8769, 'ifd', [ @date, [ 0x927c, 7, $_[0] ] ] ] ]) };
        my $all = $phase->($order, 0, @tags);
        put("Phase_$order.iiq", $iiq->($all));
        # (a tag that is stored elsewhere has a wrong position or size)
        my $entry = quotemeta pack $order eq 'II' ? 'V' : 'N', 0x106;
        my $some = $phase->($order, 0, @tags[0 .. 4]);
        put("Phase_offset_$order.iiq", $iiq->($some =~ s/($entry.{8})..../$1\x7f\xff\xff\x7f/sr));
        put("Phase_size_$order.iiq", $iiq->($some =~ s/($entry.{4})..../$1\xff\xff\xff\xff/sr));
        put("Phase_large_$order.iiq", $iiq->($phase->($order, 0, @tags[0 .. 4], [ 0x10f, 1, 'raw data' x 13_000 ],
            [ 0x997, 1, 'abcd' x 25_001 ], [ 0x996, 4, pack "l$end*", (7) x 100_001 ])));
        put("Phase_cut_$order.iiq", $iiq->(substr $all, 0, length($all) - 20));
        put("Phase_calibration_$order.iiq", $iiq->($phase->($order, 0, $tags[0],
            [ 0x110, 1, $order x 2 . "\0\0\0\5" . 'x' x 50 ])));
        put("Phase_one_tag_$order.iiq", $iiq->($phase->($order, 0, $tags[0])));
    }
}

# ---- Reconyx -------------------------------------------------------------------------------

# The last part of the firmware version is a character of 16 bits
foreach my $letter (0, 10, 0x41, 0xe9, 0x100, 0x3000, 0xd800, 0xffff) {
    my $h2 = "RECONYXH2\0" . "\1" x 190;
    substr($h2, 0x2a, 6) = pack 'v3', 1, 2, $letter;
    my $mf = "RECONYXMF\0" . "\1" x 190;
    substr($mf, $_, 6) = pack 'v3', 3, 4, $letter foreach 0x2a, 0x34, 0x3c;
    my %data = (H2 => $h2, MF => $mf);
    foreach my $model (sort keys %data) {
        put(sprintf('Reconyx_%s_%.4x.jpg', $model, $letter), exif_jpeg('II', [ [ 0x10f, 2, "RECONYX\0" ] ],
            [ @date, [ 0x927c, 7, $data{$model} ] ]));
    }
}

# ---- Canon ---------------------------------------------------------------------------------

# A thumbnail before or after EXIF data with another one, which is shorter than it should be
foreach my $order ('first', 'last') {
    my $exif = tiff('II', $thumb, [ [ 0x10f, 2, "Canon\0" ], [ 0x110, 2, "Canon EOS R\0" ], [ 0x201, 4, 8 ], [ 0x202, 4, 5000 ] ]);
    my @parts = (atom('CNTH', atom('CNDA', $thumb)), atom('CMT1', $exif));
    @parts = reverse @parts if $order eq 'last';
    put("Canon_thumbnail_$order.cr3", atom('ftyp', "crx \0\0\0\1crx isom") .
        atom('moov', atom('uuid', pack('H*', '85c0b687820f11e08111f4ce462b6a48'), @parts)) . atom('mdat', 'x' x 40));
}
