# SPDX-License-Identifier: GPL-3.0-or-later
#
# 7z archives with all properties of the header, compressed headers, and damaged ones.

package SevenZip;

use strict;
use warnings;
use Compress::Zlib qw(crc32);
use MIME::Base64 qw(decode_base64);
use Common;

# A date in units of 100 ns
my $time = 133500000000000000;

# Number: the first byte has as many high bits set as there are bytes after it
sub num {
    my $n = shift;
    foreach my $k (0 .. 7) {
        next if $n >> 7 * ($k + 1);
        return chr(0xff << 8 - $k & 0xff | $n >> 8 * $k) . substr(pack('Q<', $n), 0, $k);
    }
    return "\xff" . pack('Q<', $n);
}

# Flags for all files or streams. There is only one byte if all of them are set.
sub flags { return pack 'B*', join '', map { $_ ? 1 : 0 } @_ }
sub all_flags { return grep({ !$_ } @_) ? "\0" . flags(@_) : "\1" }

# Property of the files: ID and data
sub property { return chr($_[0]) . num(length $_[1]) . $_[1] }
sub names { return "\0" . join '', map { utf16("$_\0") } @_ }

# Numbers for the files, which may be undefined
sub numbers {
    my ($format, @values) = @_;
    return all_flags(map { defined } @values) . "\0" . pack "($format)*", grep { defined } @values;
}

# Names and attributes of the files
# Inputs: 0) reference to a list of names, 1-N) times, attributes and empty: a value for each file;
#         dummy => size of a property without a meaning, order => sequence of the properties
sub files {
    my ($names, %o) = @_;
    my %part = (
        e => $o{empty} && property(14, flags(@{$o{empty}})) . property(15, flags(1)),
        n => property(17, names(@$names)),
        t => $o{times} && property(20, numbers('Q<', @{$o{times}})),
        a => $o{attributes} && property(21, numbers('V', @{$o{attributes}})),
        d => $o{dummy} && property(25, "\0" x $o{dummy}),
    );
    return "\5" . num(scalar @$names) . join('', map { $part{$_} || '' } split //, $o{order} || 'entad') . "\0";
}

# Methods: LZMA with the usual properties, uncompressed, encrypted, and one with several streams
my $lzma = "\x23\x03\x01\x01" . num(5) . "\x5d\0\0\x80\0";
my $copy = "\1\0";
my $aes = "\x24\x06\xf1\x07\x01" . num(2) . "\x53\x07";
my $bcj2 = "\x14\x03\x03\x01\x1b" . num(4) . num(1);

sub folder {
    my ($coders, @more) = @_;
    return join '', num(scalar @$coders), @$coders, @more;
}

# Information about the compressed data
# Inputs: 0) its position, 1) sizes, 2) folders, 3) uncompressed sizes, 4-N) crc, pack_crc and
#         folder_crc: flags for checksums; sub => data after the folders, external, count => number
#         of folders
sub streams {
    my ($pos, $packed, $folders, $sizes, %o) = @_;
    my @crc = @{$o{folder_crc} || [ (1) x @$folders ]};
    return join '', "\6", num($pos), num(scalar @$packed), "\x09", map({ num($_) } @$packed),
        ($o{pack_crc} ? "\x0a" . all_flags(@{$o{pack_crc}}) . pack('V*', map { 0x1234 } grep { $_ } @{$o{pack_crc}}) : ''),
        "\0\x07\x0b", num($o{count} // scalar @$folders), $o{external} // "\0", @$folders,
        "\x0c", map({ num($_) } @$sizes),
        (grep({ $_ } @crc) ? "\x0a" . all_flags(@crc) . pack('V*', map { 0x5678 } grep { $_ } @crc) : ''),
        "\0", $o{sub} // '', "\0";
}

# The complete file
# Inputs: 0) compressed data, 1) header, 2-N) other values for offset, version and tail
sub archive {
    my ($data, $header, %o) = @_;
    my $start = pack 'Q<2V', $o{offset} // length $data, length $header, crc32($header);
    return "7z\xbc\xaf\x27\x1c" . ($o{version} // "\0\4") . pack('V', crc32($start)) . $start . $data . $header . ($o{tail} // '');
}

# Compress data with LZMA, but only with literals
sub lzma {
    my $data = shift;
    my ($low, $range, $cache, $pending, $out) = (0, 0xffffffff, 0, 0, '');
    my $shift = sub {
        if ($low < 0xff000000 or $low > 0xffffffff) {
            my $carry = $low >> 32;
            $out .= pack 'C*', map({ $_ + $carry & 0xff } $cache, (0xff) x $pending);
            ($cache, $pending) = ($low >> 24 & 0xff, 0);
        } else {
            ++$pending;
        }
        $low = ($low & 0xffffff) << 8;
    };
    my $encode = sub {
        my ($prob, $bit) = @_;
        my $bound = ($range >> 11) * $$prob;
        if ($bit) {
            $low += $bound;
            $range -= $bound;
            $$prob -= $$prob >> 5;
        } else {
            $range = $bound;
            $$prob += 2048 - $$prob >> 5;
        }
        for (; $range < 1 << 24; $range <<= 8) { &$shift }
    };
    my (@match, @literal);
    my $last = 0;
    foreach my $pos (0 .. length($data) - 1) {
        my $byte = ord substr $data, $pos, 1;
        $match[$pos & 3] //= 1024;
        $encode->(\$match[$pos & 3], 0);
        my $probs = $literal[$last >> 5] ||= [ (1024) x 256 ];
        my $symbol = 1;
        foreach my $i (reverse 0 .. 7) {
            my $bit = $byte >> $i & 1;
            $encode->(\$$probs[$symbol], $bit);
            $symbol = $symbol << 1 | $bit;
        }
        $last = $byte;
    }
    &$shift foreach 1 .. 5;
    return $out;
}

# Header of 40 files, compressed by a real encoder with matches
my $matches = decode_base64('
    AACBgMlOLuwKeDdq2eraFkoWW16qZNiigBUDX1l8E/Htk3Ecw5UE/7SVC5c2rhyzS9gpOMi97kFZMC+Pnk4SVwHrSKG2IDCrJOrQ9CGQbzxLn2
    OERr/YvWlJtjAhOHcNr8ob3Rlh7wZDaAZOkcIMpOJjniliphI0EYu7cEXYsE0e1plwi5eTDUQ6XUbUoRW6OReaNilyhkw5rB/bswBF0lwCuwP9
    GbXZjQUd0rTbdkLrtJKrLkZklyU4ddfmNhooVPcmnJWux3sYjN4sbrDkAn79GzDW/7J1Kw7qJQU3yxpYv6cM2pP3rQLcJceAsjmhIGARBmSrLT
    1Saf6rdd8+0YA0CUhp1SWRedWSFZi0++VRE4qV3MggO+cmKlbQLZ61hWw5pW0bsutcax3ljahXqU4qAgGFr/ZSS/0jAi3xVqUg7ftf//BW8bE=
');

sub write_files {
    my $data = random(1, 150);
    my @data = (length $data);
    my $main = sub { return "\1" . ($_[0] ne '' ? "\4$_[0]" : '') . ($_[1] // '') . "\0" };
    my $only = sub { return "\1" . files(@_) . "\0" };
    my $one = files([ 'hello.txt' ], times => [ $time + 1234567 ], attributes => [ 0x20 ]);
    my $three = files([ 'a.txt', "dir/b\x{e9}\x{20ac}.txt", 'empty' ], times => [ $time, $time + 98765432101, $time + 5 ],
        attributes => [ 0x20, 0x81a48020, 0x10 ], empty => [ 0, 0, 1 ]);
    my $folder = folder([ $lzma ]);
    my $stream = streams(0, \@data, [ $folder ], [ 240 ]);
    # (two files in the same stream)
    my $streams = streams(0, \@data, [ $folder ], [ 240 ],
        sub => "\x08\x0d" . num(2) . "\x09" . num(100) . "\x0a" . all_flags(1, 1) . "\0" x 9);
    my $put = sub { my ($name, $header, @more) = @_; put("7z/$name.7z", archive($data, $header, @more)) };
    my $empty = sub { my ($name, $header) = @_; put("7z/$name.7z", archive('', $header)) };

    $put->('one', $main->($stream, $one));
    $put->('two', $main->($streams, $three));
    $empty->('empty', $only->([ 'e1', 'e2' ], times => [ $time, $time ], empty => [ 1, 1 ]));
    $put->('nofiles', $main->($stream));
    $empty->('nothing', "\1\0");
    $empty->('zerofiles', $only->([]));
    $put->('notime', $main->($streams, files([ 'a.txt', 'b.txt' ])));
    $put->('sometime', $main->($streams, files([ 'a.txt', 'b.txt', 'c' ], times => [ $time, undef, $time + 7 ])));
    $put->('noname', $main->($stream, files([ 'a.txt' ], times => [ $time ], order => 't')));
    my @hello = ([ 'hello.txt' ], times => [ $time ], attributes => [ 0x20 ]);
    $put->('dummy', $main->($stream, files(@hello, dummy => 5, order => 'dnta')));
    $put->('dummylast', $main->($stream, files(@hello, dummy => 3)));
    $put->('attrfirst', $main->($stream, files(@hello, order => 'ant')));
    $put->('attrsome', $main->($streams, files([ 'a', 'b' ], times => [ $time, $time ], attributes => [ 0x20, undef ])));
    # properties in other places, or stored outside of the header
    my $raw = sub { return $main->($_[0], "\5" . num($_[1]) . join('', @_[2 .. $#_]) . "\0") };
    my $times = sub { return property(20, numbers('Q<', @_)) };
    $put->('extname', $raw->($stream, 1, property(17, "\1\0"), $times->($time)));
    $put->('exttime', $raw->($stream, 1, property(17, names('x')), property(20, "\1\1" . "\0" x 8)));
    $put->('ctime', $raw->($stream, 1, property(18, numbers('Q<', $time)), property(17, names('x')), $times->($time + 10000000)));
    $put->('trunctime', $raw->($streams, 2, property(17, names('x', 'y')), property(20, "\1\0" . "\0" x 8 . "\1\2")));
    $put->('truncname', $raw->($streams, 3, property(17, substr names('x', 'y'), 0, -3), $times->(($time) x 3)));
    $put->('oddname', $raw->($stream, 1, property(17, "\0a\0b\0\0\0\0\0\0")));
    # incomplete numbers with 8 bytes
    put("7z/cuthead$$_[0].7z", substr archive($data, $main->($stream, $one)), 0, $$_[1]) foreach [ 1, 14 ], [ 2, 22 ], [ 3, 26 ];
    $empty->('cutfiles', "\1\5\xff\1\2");
    $empty->('cutstreams', "\1\4\6\0\xff");
    $empty->('cutcoders', "\1\4\7\x0b\1\0\xff\1");
    # too many files
    $empty->('many', "\1\5" . num(100001) . "\0\0");
    $empty->('many2', "\1\5" . num(100001) . "\x11\0");
    $empty->('huge', "\1\5" . "\xff" x 9 . "\0\0");
    $empty->('many3000', $only->([ map { "f$_" } 0 .. 2999 ]));
    $put->('time0', $main->($streams, files([ qw(a b c) ], times => [ 0, 1, (1 << 63) + 12345 ])));
    $put->('timeint', $main->($streams, files([ qw(a b c) ],
        times => [ 133515551999999999, 133515552000000000, 133515551999999990 ])));
    # damaged headers
    my $file = archive($data, $main->($stream, $one));
    put('7z/trunc.7z', substr $file, 0, -30);
    put("7z/trunc$_.7z", substr $file, 0, $_) foreach 20, 30, 60;
    # (offsets without a sign for the program, but with one for the system)
    put("7z/back$_.7z", archive($data, $main->($stream, $one), offset => ~0 - $_)) foreach 0, 19, 31, 32;
    $put->('notend', "\1$one\7");
    $put->('props', "\1\2\x19\0\0$one\0");
    $put->('badpack', "\1\4\6\0\1\7$one\0");
    $put->('badfolder', "\1\4\6\0\1\x09\5\0\7\x0c$one\0");
    $put->('nomethod', $main->(streams(0, \@data, [ folder([ "\0" ]) ], [ 240 ]), $one));
    $put->('nomethod2', $main->(streams(0, \@data, [ folder([ "\x20" . num(2) . 'ab' ]) ], [ 240 ]), $one));
    $put->('badcoder', "\1\4\6\0\1\x09\5\0\7\x0b\1\0$folder\x0d$one\0");
    $put->('badcrc', "\1\4\6\0\1\x09\5\0\7\x0b\1\0$folder\x0c\5\x0a\1\0\0\0\0\7$one\0");
    $put->('badsub', "\1\4" . substr($stream, 0, -1) . "\x08\7$one\0");
    $put->('badstream', "\1\4\x09$one\0");
    $put->('nopack', "\1\4\0$one\0");
    # several folders and streams
    my @two = (0, [ 100, 50 ], [ $folder, folder([ $copy ]) ], [ 240, 100 ]);
    $put->('packcrc', $main->(streams(@two, pack_crc => [ 1, 0 ]), $three));
    $put->('foldercrc', $main->(streams(@two, folder_crc => [ 0, 1 ], sub => "\x08\x0a" . all_flags(0) . "\0" x 5), $three));
    $put->('bcj2', $main->(streams(0, [ 50, 30, 20, 10 ],
        [ folder([ $bcj2, ($lzma) x 3 ], map { num($_) } 0, 1, 1, 2, 2, 3, 4, 5, 6, 3) ], [ 240, 100, 80, 60 ]), $one));
    $put->('emptysub', $main->(streams(0, \@data, [ $folder ], [ 240 ], sub => "\x08\0"), $one));
    $put->('sub0', $main->(streams(0, \@data, [ $folder ], [ 240 ], sub => "\x08\x0d\0\0"), $one));
    $put->('nofolders', $main->(streams(0, \@data, [], [], count => 0), $one));
    $put->('version', $main->($stream, $one), version => "\1\xff");
    $put->('tail', $main->($stream, $one), tail => 'garbage');
    $put->('badoff', $main->($stream, $one), offset => 10000);
    $put->('hugeoff', $main->($stream, $one), offset => (1 << 63) + 5);
    $put->('other', "\2");

    # compressed headers (ExifTool never ends if there is less data than expected, or more than one
    # method except for encryption)
    # Inputs: 0) name of the file, 1) header, 2-N) packed => compressed header, coders, binds => connections
    #         of the coders, size, packed_size and pos: other values
    my $encoded = sub {
        my ($name, $header, %o) = @_;
        my $packed = $o{packed} // lzma($header);
        my $coders = $o{coders} || [ $lzma ];
        my $info = streams($o{pos} // length $data, [ $o{packed_size} // length $packed ],
            [ folder($coders, map { num($_) } @{$o{binds} || []}) ], [ ($o{size} // length $header) x @$coders ]);
        put("7z/$name.7z", archive($data . $packed, "\x17$info"));
    };
    my $header = $main->($stream, $one);
    $encoded->('enc', $header);
    $encoded->('enc2', $main->($streams, $three));
    $encoded->('encmatches', '', packed => $matches, size => 2319);
    $encoded->('encaes', $header, coders => [ $aes, $lzma ], binds => [ 1, 0 ]);
    $encoded->('encsize', $header, size => 20);
    $encoded->('encsize0', $header, size => 0);
    $encoded->('encnot1', "\4$one");
    $encoded->('encheaderbad', "\1\4\x09");
    # (more than one block of input)
    $encoded->('encbig', $only->([ map { unpack 'H*', random($_, 20) } 1 .. 1200 ]));
    $put->('encstreambad', "\x17\6\0\1\7");
}

1;
