# SPDX-License-Identifier: GPL-3.0-or-later
#
# Files made by gzip and RAR.

package Compressed;

use strict;
use warnings;
use Common;

sub write_files {
    gzip_files();
    rar4_files();
    rar5_files();
}

sub gzip_files {
    my $gz = sub {
        my ($flags, $rest, $time, $level, $system) = @_;
        return pack('C4VC2', 0x1f, 0x8b, 8, $flags, $time // 1700000000, $level // 2, $system // 3) . $rest;
    };
    put('gz/short.gz', "\x1f\x8b\x08\0\0");
    put('gz/short9.gz', substr $gz->(8, ''), 0, 9);
    put('gz/plain.gz', $gz->(0, 'abc'));
    put('gz/name.gz', $gz->(8, "name.txt\0data"));
    put('gz/nameend.gz', $gz->(8, 'name.txt'));
    put('gz/comment.gz', $gz->(0x10, "a comment\0data"));
    put('gz/both.gz', $gz->(0x18, "name.txt\0a comment\0data"));
    put('gz/bothend.gz', $gz->(0x18, "name.txt\0a comment"));
    put('gz/bothnone.gz', $gz->(0x18, 'name.txt'));
    put('gz/empty.gz', $gz->(0x18, "\0\0data"));
    put('gz/none.gz', $gz->(0x18, ''));
    put('gz/extra.gz', $gz->(0x1c, "\5\0ab\1\0xname.txt\0a comment\0data"));
    put('gz/extrabad.gz', $gz->(0x1c, "\xf4\1ab\1\0x"));
    put('gz/extrashort.gz', $gz->(0x1c, "\5"));
    put('gz/allflags.gz', $gz->(0xff, "\0\0n\xc3\xa9\0c\xe9\0", 0, 4, 255));
    put('gz/other.gz', $gz->(0xe3, '', 0xffffffff, 9, 77));
    put('gz/long.gz', $gz->(0x18, 'x' x 5000 . "\0comment\0"));
}

sub rar4_files {
    # block: type, data, length of the data after the block, size of the block
    my $block = sub {
        my ($type, $data, $more, $size) = @_;
        my $length = defined $more ? pack('V', $more) : '';
        return pack('vCv2', 0x1234, $type, defined $more ? 0x8000 : 0, $size // 7 + length($length) + length $data) . $length . $data;
    };
    my $file = sub {
        my ($name, $data, $system, $method, $length) = @_;
        return $block->(0x74, pack('VCV2C2vV', 100, $system // 3, 0x11223344, dos_date(2024, 5, 17, 13, 45, 22), 29,
            $method // 0x33, $length // length $name, 0x20) . $name, length $data) . $data;
    };
    my $comment = sub { return $block->(0x75, pack('vC2v', 11, 29, $_[0], 0) . 'the comment') };
    my $start = "Rar!\x1a\x07\0" . $block->(0x73, "\0" x 6);
    my $end = pack('vCv2', 0x1234, 0x7b, 0x4000, 7);
    put('gz/v4.rar', $start . $file->('a.txt', 'data') . $file->('dir\\b.txt', 'more data', 2, 0x30) . $end);
    put('gz/v4one.rar', $start . $file->('a.txt', 'x' x 9000, 7, 0x36) . $end);
    put('gz/v4comment.rar', $start . $comment->(0x30) . $file->('a.txt', ''));
    put('gz/v4comment2.rar', $start . $comment->(0x33) . $file->('a.txt', ''));
    put('gz/v4small.rar', $start . $block->(0x75, 'abcdef') . $file->('a.txt', '') . $block->(0x75, ''));
    put('gz/v4neg.rar', $start . $block->(0x74, '', undef, 3) . $file->('a.txt', ''));
    put('gz/v4trunc.rar', $start . substr $file->('a.txt', 'data'), 0, 20);
    put('gz/v4trunc2.rar', $start . substr $file->('a.txt', 'data'), 0, 9);
    put('gz/v4big.rar', $start . $block->(0x7a, 'abc', 0x90000000) . 'abc' x 40);
    put('gz/v4name.rar', $start . $file->('a.txt', '', undef, undef, 500));
    put('gz/v4null.rar', $start . $file->("a.txt\0unicode", 'data'));
}

# Numbers with 7 bits in each byte, the lowest first
sub leb {
    my $out = '';
    foreach my $n (@_) {
        my $rest = $n;
        for (; $rest > 0x7f; $rest >>= 7) { $out .= chr($rest & 0x7f | 0x80) }
        $out .= chr $rest;
    }
    return $out;
}

sub rar5_files {
    my $block = sub {
        my ($type, $flags, $data) = @_;
        my $block = leb($type, $flags) . $data;
        return 'CRC4' . leb(length $block) . $block;
    };
    # file: name, data (or undef if there is none), other values
    my $file = sub {
        my ($name, $data, %other) = @_;
        my %f = (type => 2, flags => 6, size => 100, system => 1, length => length $name, %other);
        return $block->($f{type}, defined $data ? 2 : 0, leb(0, defined $data ? length $data : (), @f{qw(flags size)}, 0x20) .
            ($f{flags} & 2 ? pack('V', 1700000000) : '') . ($f{flags} & 4 ? 'crc4' : '') .
            leb(0, $f{system}) . chr($f{length}) . $name) . ($data // '');
    };
    my $start = "Rar!\x1a\x07\1\0" . $block->(1, 0, "\0");
    my $end = $block->(5, 0, "\0");
    put('gz/v5.rar', $start . $file->('a.txt', 'data') . $file->('dir/b.txt', 'x' x 300, flags => 0, system => 0) . "$end\0");
    put('gz/v5one.rar', $start . $file->('a.txt', 'data', flags => 12, size => 1 << 40) . $end);
    put('gz/v5nodata.rar', $start . $file->('dir', undef, flags => 1) . $file->("dir2\0\0", undef, flags => 3) . $end);
    put('gz/v5service.rar', $start . $file->('CMT', 'comment', flags => 0, type => 3) . $file->('a.txt', 'data') . $end);
    put('gz/v5service2.rar', $start . $file->('CMT', undef, flags => 0, type => 3) . $file->('a.txt', 'data') . $end);
    put('gz/v5enc.rar', "Rar!\x1a\x07\1\0" . $block->(4, 0, 'abcdefgh') . 'xyz' x 30);
    put('gz/v5zero.rar', "Rar!\x1a\x07\1\0" . "\0" x 20);
    put('gz/v5trunc.rar', $start . substr $file->('a.txt', 'data'), 0, 12);
    put('gz/v5name.rar', $start . $file->('a.txt', 'data', length => 50) . $end);
    put('gz/v5time.rar', $start . $block->(2, 0, leb(0, 2, 5, 0) . 'ab'));
    put('gz/v5bad.rar', "Rar!\x1a\x07\1\1" . $block->(1, 0, "\0"));
    put('gz/v5short.rar', "Rar!\x1a\x07\1");
    put('gz/v5leb.rar', "Rar!\x1a\x07\1\0" . $block->(2, 2, leb(0, 5, 0, (1 << 63) + 5, 0, 0, 0) . "\1a") . 'datasCRC4' . "\xff" x 12 . "\1");
}

1;
