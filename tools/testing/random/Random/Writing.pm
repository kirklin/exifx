# SPDX-License-Identifier: GPL-3.0-or-later
#
# HEIC images and movies in which tags can be changed: the items of an image refer to each other, and there
# are positions of the media data in many places. Some of the files have an error or something that ExifTool
# can't write.

package Random::Writing;

use strict;
use warnings;
use Compress::Zlib ();
use Random;

sub box { my ($type, @data) = @_; my $s = join '', @data; return b32(length($s) + 8) . $type . $s }
sub full { my ($type, $version, @data) = @_; return box($type, pack('C', $version) . "\0\0\0", @data) }

my $xmp_id = "\xbe\x7a\xcf\xcb\x97\xa9\x42\xe8\x9c\x71\x99\x94\x91\xe3\xaf\xac";
my $end_of_records = '8db42d694ccc418790edff439fe026bf';
sub records { return box('inst', 'abc' . "\0" x 32 . l32(75, 3) . $end_of_records) }

# Number with some bytes
sub number {
    my ($size, $n) = @_;
    return $size == 0 ? '' : $size == 8 ? b64($n) : $size == 4 ? b32($n) : substr b32($n), -$size;
}

# ---- images --------------------------------------------------------------------------------

# Data of an item with EXIF, which usually starts with the length of a header
sub exif_item {
    my $tiff = tiff();
    return choose((sub { b32(6) . "Exif\0\0$tiff" }) x 6, sub { b32(0) . $tiff }, sub { $tiff }, sub { '' },
        sub { b32(10) . "\xff\xe1" . b16(length($tiff) + 8) . "Exif\0\0$tiff" }, sub { b32(200) . 'abc' });
}

# Item with XMP: MIME type, compression and data
sub xmp_item {
    my $encoding = pick(undef, undef, undef, '', 'deflate', 'deflate', 'gzip');
    my $data = xmp();
    $data = chance(90) ? Compress::Zlib::compress($data) : 'damaged' if ($encoding || '') eq 'deflate';
    return ("application/rdf+xml\0" . (defined $encoding ? "$encoding\0" : ''), $data);
}

sub image {
    my ($version, $is_long, $info_version) = (pick(0, 1, 1, 2, 2), pick(0, 0, 1), pick(0, 0, 0, 1));
    $version = pick(3, 9) if chance(3);
    # number of bytes of an offset, a length, a base and an index
    my ($offset_size, $length_size, $base_size) = (pick(4, 4, 4, 8, 0), pick(4, 4, 4, 8), pick(0, 0, 4, 8));
    ($offset_size, $base_size) = (4, 0) if !$offset_size and chance(30);
    $offset_size = pick(2, 3) if chance(3);
    my $index_size = $version ? pick(0, 0, 0, 4) : 0;
    my $primary = pick(1, 1, 1, 49, $is_long && $version == 2 ? 70000 : 2);
    my @items = ([ $primary, 'hvc1', '', random_bytes(40) ]);
    my $next = sub { my $id = $items[-1][0] + pick(1, 1, 1, 7); return $id };
    my @links;
    my $add = sub {
        my ($link, $type, $mime, $data) = @_;
        push @items, [ $next->(), $type, $mime, $data ];
        push @links, [ $link, $items[-1][0], $primary ] if chance(95);
    };
    $add->(pick('thmb', 'auxl', 'dimg'), 'hvc1', '', random_bytes(30)) if chance(40);
    $add->('dimg', 'tmap', '', random_bytes(20)) if chance(20);
    $add->('cdsc', 'Exif', '', exif_item()) if chance(65);
    $add->('cdsc', 'mime', xmp_item()) if chance(50);
    $items[-1][0] = 65534 + rnd(2) if chance(3) and !$is_long;
    my $method = chance(4) ? 1 : 0;
    my $odd = pick(('') x 30, 'protected', 'elsewhere', 'many', 'many places', 'nothing');
    @items = () if $odd eq 'nothing';
    my $id = sub { return $is_long ? b32($_[0]) : b16($_[0]) };

    my $handler = full('hdlr', 0, "\0\0\0\0", 'pict', "\0" x 13);
    my $data_info = pick('', '', box('dinf', full('dref', 0, b32(1), full(pick('url ', 'alis', 'rsrc'), 0))));
    my $link = $primary > 0xffff ? full('pitm', 1, b32($primary)) : full('pitm', 0, b16($primary));
    $link = '' if chance($primary > 0xffff || $odd eq 'nothing' ? 60 : 12);
    my $count = $odd eq 'many' ? 0xffff : scalar @items;
    my $info = full('iinf', $info_version, $info_version ? b32($count) : b16($count), map {
        my ($n, $type, $mime) = @$_;
        my $is_big = $is_long || $n > 0xffff;
        full('infe', $is_big ? 3 : 2, $is_big ? b32($n) : b16($n), b16($odd eq 'protected' && $type ne 'hvc1' ? 1 : 0),
            $type, "\0", $mime);
    } @items);
    # (if a new "iref" box gets the position of the "iloc" box, the result of ExifTool depends on the order of a hash)
    my $references = @links ? full('iref', $is_long, map { box($$_[0], $id->($$_[1]), b16(1), $id->($$_[2])) } @links)
        : box('free', 'x');
    my $groups = chance(20) && @items ? box('grpl', full('altr', 0, b32($items[-1][0] + pick(1, 1, 5), 2, 1, 2)),
        pick('', box('free', 'abc'), box('uuid', random_bytes(32)), b32(1) . 'altr' . b64(32) . b32(0, 60, 1, 1),
            b32(4) . 'altr', 'abc')) : '';
    my $properties = chance(40) ? box('iprp', box('ipco', full('ispe', 0, b32(64, 32)), box('irot', pack 'C', rnd(4)),
        full('ispe', 0, b32(16, 8))), full('ipma', 0, b32(1), b16($primary & 0xffff), "\2\1\2")) : '';
    # positions of the items, as they are in the file
    my $locations = sub {
        my $start = shift;
        my ($media, $local, $list) = ('', '', '');
        foreach my $item (@items) {
            my ($n, $type, undef, $data) = @$item;
            my $is_local = $method && $type ne 'hvc1' && $version;
            my $parts = chance(6) ? 2 : 1;
            my $base = $is_local ? 0 : $start;
            my $offsets = '';
            my $base_value = $offset_size == 0 ? $base + length $media : $base_size && chance(50) ? $base : 0;
            foreach my $i (1 .. $parts) {
                my $part = $i == 1 ? substr($data, 0, int(length($data) / $parts))
                    : substr($data, int(length($data) / $parts));
                my $to = $is_local ? \$local : \$media;
                $offsets .= number($index_size, 0) . number($offset_size, $base + length($$to) - $base_value)
                    . number($length_size, length $part);
                $$to .= $part;
            }
            $list .= ($version >= 2 ? b32($n) : b16($n)) . ($version ? b16($is_local ? 1 : 0) : '')
                . b16($odd eq 'elsewhere' && $type ne 'hvc1' ? 1 : 0) . number($base_size, $base_value) . b16($parts)
                . $offsets;
        }
        my $box = full('iloc', $version, pack('CC', $offset_size << 4 | $length_size, $base_size << 4 | $index_size),
            ($version >= 2 ? \&b32 : \&b16)->($odd eq 'many places' ? 0xffff : scalar @items), $list);
        return ($box, $media, length $local ? box('idat', $local) : '');
    };
    my $missing = chance(3) ? pick('iinf', 'iloc') : '';
    my ($order, $is_last) = (rnd(3), chance(70));
    my $head = box('ftyp', pick('heic', 'mif1', 'avif'), "\0\0\0\0", 'mif1', 'heic')
        . pick('', '', '', '', box('free', 'x'), box('free', 'x'), box('uuid', $xmp_id, xmp()));
    my $has_large_size = chance(10);
    my $build = sub {
        my ($n, @last) = @_;
        my $start = length($head) + ($has_large_size ? 16 : 8) + ($is_last && @last ? length $last[0] : 0);
        my ($box, $media, $local) = $locations->($start);
        $box = '' if $missing eq 'iloc';
        my $list = $missing eq 'iinf' ? '' : $info;
        my @parts = $order == 0 ? ($data_info, $link, $box, $list, $references, $properties)
            : $order == 1 ? ($link, $list, $references, $properties, $data_info, $box)
            : ($data_info, $link, $list, $references, $properties, $box);
        return (full('meta', 0, $handler, @parts, $local, $groups), $has_large_size ? b32(1) . 'mdat'
            . b64(length($media) + 16) . $media : box('mdat', $media));
    };
    my ($meta, $media) = Random::again($build, 1, 2);
    # (the media data continues in another box)
    $media .= box('mdat', random_bytes(9)) if chance(5);
    # (these boxes of phones and cameras have to be the last ones)
    my @last = choose((sub { () }) x 8, sub { box('mpvd', box('ftyp', 'mp42')) }, sub { (box('mpvd', 'video'),
        box('sefd', "SEFH\x69\0\0\0\0\0\0\0\x0c\0\0\0SEFT")) }, sub { box('uuid', 'vivoMediaExtInfo{"a":"b"}') },
        \&records);
    return (join('', $head, $is_last ? ($meta, $media) : ($media, $meta), chance(20) ? reverse @last : @last),
        pick('heic', 'heic', 'avif'));
}

# ---- movies --------------------------------------------------------------------------------

# Track whose samples are in the file or in another one
sub track {
    my ($n, $position) = @_;
    my ($kind, $format) = @{pick([ 'vide', 'avc1' ], [ 'soun', 'mp4a' ], [ 'meta', 'mebx' ])};
    # data references: 1 is a flag for data in this file
    my @flags = pick([ 1 ], [ 1 ], [ 1 ], [ 1 ], [ 1 ], [ 0 ], [ 1, 0 ]);
    @flags = @{$flags[0]};
    my $references = box('dinf', full('dref', 0, b32(scalar @flags), map { b32(12)
        . pick('url ', 'alis', 'alis', 'rsrc')
        . b32($_) } @flags));
    my $formats = full('stsd', 0, b32(scalar @flags), map { box($format, "\0" x 6 . b16($_) . "\0" x 70) }
        1 .. @flags);
    my $offsets = chance(80) ? full('stco', 0, b32(2, $position, $position + 10))
        : full('co64', 0, b32(1) . b64($position));
    my @table = ($formats, full('stts', 0, b32(1, 2, 100)), full('stsc', 0, b32(1, 1, 1, 1)), full('stsz', 0,
        b32(10, 2)), $offsets);
    @table = reverse @table if chance(10);
    my @info = ($references, box('stbl', @table));
    @info = reverse @info if chance(8);
    return box('trak', full('tkhd', 0, b32(3700000000, 3700000000, $n, 0, 600), "\0" x 16,
        b32(65536, 0, 0, 0, 65536, 0, 0, 0, 0x40000000), b32(64 << 16, 32 << 16)),
        box('mdia', full('mdhd', 0, b32(3700000000, 3700000000, 600, 600), b16(pick(0, 0x55c4, 0x15c7), 0)),
        full('hdlr', 0, 'mhlr', $kind, "\0" x 12, "\5Media"), box('minf', @info)));
}

# Text with a language, in the format of QuickTime
sub translated { my ($type, @text) = @_; return box($type, map { b16(length($$_[1]), $$_[0]) . $$_[1] } @text) }

sub user_data {
    my @languages = (0x55c4, 0x15c7, 0, 0x11, 0x1a29);
    my $some = sub { my $type = shift; return translated($type, map { [ pick(@languages), "Text $_" ] } 0 .. rnd(3)) };
    return box('udta', (map { choose(sub { $some->("\xa9nam") }, sub { $some->("\xa9ART") },
        sub { $some->("\xa9cmt") }, sub { translated("\xa9xyz", [ 0x15c7, '+27.5916+086.5640+8850/' ]) },
        sub { translated("\xa9nam", [ 0, 'abc' ]) . 'x' }, sub { box("\xa9nam", b16(200, 0) . 'short') },
        sub { full('titl', 0, b16(pick(0x15c7, 0x55c4)), "3GP title\0") }, sub { full('auth', 0, b16(0x15c7),
            "\xfe\xff\0A\0b\0\0") }, sub { box('XMP_', xmp()) }, sub { box('name', 'Track name') },
        sub { box('TAGS', 'maker data') }) } 1 .. rnd(6)), pick('', '', "\0\0\0\0"));
}

# Values with a language and a country, and lists
sub item_list {
    my $data = sub { my ($flags, $s, $country, $language) = @_;
        return box('data', b32($flags), b16($country || 0, $language || 0), $s) };
    my $text = sub { return $data->(1, pick('A text', "caf\xc3\xa9", ''), pick(0, 0, 0, 0x5553, 0x4652),
        pick(0, 0, 0x15c7, 0x1a29)) };
    return box('ilst', map { choose(sub { box("\xa9nam", $text->()) }, sub { box("\xa9ART", $text->(), $text->()) },
        sub { box("\xa9day", $text->()) }, sub { box("\xa9nam", box('data', b32(1))) },
        sub { box('trkn', $data->(0, b16(0, 3, 12, 0))) }, sub { box('tmpo', $data->(21, b16(120))) },
        sub { box('covr', $data->(pick(13, 14, 0), $jpeg)) }, sub { box('----', full('mean', 0, 'com.apple.iTunes'),
            full('name', 0, 'iTunNORM'), $data->(1, ' 0001 0002')) }) } 1 .. rnd(6));
}

sub keys_box {
    my @keys = map { [ pick('com.apple.quicktime.' . pick('title', 'author', 'make', 'creationdate', 'comment',
        'location.ISO6709'), 'com.example.other'), pick('A value', '2024-05-06T12:34:56+0200',
            '+27.5916+086.5640+8850/') ] } 1 .. 1 + rnd(4);
    my $n = 0;
    return full('hdlr', 0, "\0\0\0\0", 'mdta', "\0" x 13) . full('keys', 0, b32(scalar @keys),
        map { b32(8 + length $$_[0]) . 'mdta' . $$_[0] } @keys) . box('ilst', map { b32(24 + length $$_[1])
            . b32(++$n) . box('data', b32(1, 0), $$_[1]) } @keys);
}

# Something behind the last box
sub ending {
    my $mie = "~\x10\4\xfe0MIE\0\0\0\0~\0\4\0zmie~\0\0\6";
    return choose((sub { '' }) x 20, sub { "\0" x rnd(4) }, sub { random_bytes(5) }, sub { box('free', 'abc') },
        sub { '<br />' . 'HTML text ' x 5 }, sub { b32(5000) . 'abcd' . random_bytes(20) },
        sub { 'CCCCCCCC' . random_bytes(30) }, sub { 'gpsa' . l32(4) . "\0abcd" . "\0" x 9 },
        sub { b32(0x8000000) . 'meta' . random_bytes(70000) },
        sub { $mie . b32(length($mie) + 10) . "\x10\4" }, \&records);
}

sub movie {
    my $odd = pick(('') x 24, 'wide', 'wide', 'sidx', 'saio', 'cmov', 'mdat', 'moof', 'large', 'invalid', 'negative');
    my $head = box('ftyp', pick('qt  ', 'mp42', 'M4A ', '3gp5'), "\0\0\2\0", 'qt  ');
    $head .= $odd eq 'wide' ? box('wide', 'abc') : pick('', '', box('wide'), box('free', 'x' x 9), box('uuid', $xmp_id,
        xmp()));
    my $media = random_bytes(60);
    my ($is_first, $kind) = (rnd(2), pick(0, 0, 0, 0, 0, 1, 2));
    my $media_header = $kind == 1 ? b32(1) . 'mdat' . b64(length($media) + 16) : box('mdat', $media);
    $media_header = substr $media_header, 0, 8 if $kind != 1;
    $media_header = "\0\0\0\0mdat" if $kind == 2 and !$is_first;
    my $build = sub {
        my ($n, $last) = @_;
        my $start = length($head) + length($media_header) + ($is_first ? 0 : length($last || ''));
        my $gps = chance(15) ? box('gps ', "\0\0\0\0", b32(2 + pick(0, 0, 5)), b32($start, 10, $start + 20, 10)) : '';
        my @parts = (full('mvhd', 0, b32(3700000000, 3700000000, 600, 600, 65536), b16(256), "\0" x 10,
            b32(65536, 0, 0, 0, 65536, 0, 0, 0, 0x40000000), "\0" x 24, b32(3)), map { track($_, $start) }
            1 .. pick(1, 1, 2));
        push @parts, user_data() if chance(60);
        push @parts, box('udta', full('meta', 0, full('hdlr', 0, "\0\0\0\0", 'mdir', 'appl', "\0" x 9), item_list()))
            if chance(40);
        push @parts, box('meta', keys_box()) if chance(35);
        push @parts, full('meta', 0, keys_box()) if chance(6);
        push @parts, $gps, chance(10) ? box('free', "\0" x 40) : '';
        push @parts, box('mdat', 'abc') if $odd eq 'mdat';
        push @parts, box('cmov', 'abc') if $odd eq 'cmov';
        push @parts, box($odd, "\0" x 20) if $odd =~ /^(sidx|saio)$/;
        return box('moov', @parts) . (chance(12) ? box('uuid', $xmp_id, xmp()) : '');
    };
    my ($boxes) = Random::again($build, 1, 2);
    my $data = $head . ($is_first ? $media_header . $media . $boxes : $boxes . $media_header . $media);
    $data .= box($odd, "\0" x 12) if $odd eq 'moof';
    $data .= b32(1) . 'free' . b32(pick(1, 9), 100) . 'abc' if $odd eq 'large';
    $data .= b32(1) . 'free' . ($odd eq 'invalid' ? b32(0x80000000, 9) : b32(0, 7)) if $odd =~ /^(invalid|negative)$/;
    return ($data . ending(), pick('mov', 'mp4', 'm4a'));
}

our %formats = (heif => \&image, movie => \&movie);

1;
