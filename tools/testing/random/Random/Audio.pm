# SPDX-License-Identifier: GPL-3.0-or-later
#
# Random audio files: MP3 with all kinds of tags, FLAC, Ogg, APE, AIFF, DSF, Audible, RealAudio
# and others.

package Random::Audio;

use strict;
use warnings;
use Compress::Zlib ();
use MIME::Base64 ();
use Random;

# ---- ID3 tags ------------------------------------------------------------------------------

my @text_frames = qw(TIT2 TPE1 TALB TRCK TCON TYER TDRC TDTG TLEN TBPM TPOS TCMP TKEY TLAN TDAT TIME TORY TCOP
    TENC TSSE TFLT TMED TSRC TOFN TDLY TSIZ TIPL TMCL TSO2 TSOP TXYZ MVNM MVIN GRP1 PCST IPLS);
# names of frames in version 2.2
my %short_id = qw(TIT2 TT2 TPE1 TP1 TALB TAL TRCK TRK TCON TCO TYER TYE COMM COM APIC PIC TXXX TXX USLT ULT
    UFID UFI WXXX WXX GEOB GEO PCNT CNT POPM POP TBPM TBP TCMP TCP TPOS TPA TLEN TLE RVAD RVA GRP1 GP1 MVNM MVN
    MVIN MVI IPLS IPL SYLT SLT ETCO ETC WCOP WCP);

# Encoding of the text in a frame
# Returns: 0) number of the encoding, 1) function that encodes a text, 2) terminator
sub encoding {
    my $n = pick(0, 0, 1, 1, 2, 3, 5);
    my $latin = sub { Encode::encode('iso-8859-1', Encode::decode('UTF-8', shift)) };
    my $bom = sub { chance(70) ? "\xff\xfe" . utf16le(shift) : "\xfe\xff" . utf16be(shift) };
    my %function = (1 => $bom, 2 => \&utf16be, 3 => sub { shift });
    return ($n, $function{$n} || $latin, $n == 1 || $n == 2 ? "\0\0" : "\0");
}

# Random frame of an ID3v2 tag
# Returns: 0) name, 1) data
sub frame {
    my ($n, $encode, $end) = encoding();
    my $e = pack 'C', $n;
    my $s = sub { $encode->(@_ ? pick(@_) : text()) };
    my $language = sub { pick('eng', 'XXX', "\0\0\0", 'jpn', 'DEU') };
    my $time = sub { pick(num(24), 84030, 3600000, 7384999, 59996, 7199996, num(32)) };
    my @frames = (
        [ 42, sub { (pick(@text_frames), $e . join($end, map { $s->() } 1 .. pick(1, 1, 1, 2, 3)) . pick('', $end)) } ],
        [ 10, sub { ('TXXX', $e . $s->('Purchase Date', 'replaygain_track_gain', 'XMP', 'a b', 'MY_TAG', 'iTunNORM', '')
            . pick($end, $end, $end, '') . $s->()) } ],
        [ 10, sub { (pick('COMM', 'USLT'), $e . $language->() . $s->('', 'iTunNORM', 'desc', 'ID3v1 Comment') . $end
            . $s->()) } ],
        [ 5, sub { ('WXXX', $e . $s->('', 'My link', 'a url', 'X') . pick($end, $end, $end, '')
            . "http://example.com/" . pick('', "\0x")) } ],
        [ 4, sub { (pick('WCOP', 'WOAR', 'WPUB', 'WCOM'), pick("http://example.com/a\0", "http://\xe9/", '')) } ],
        [ 8, sub { ('APIC', $e . pick('image/jpeg', 'image/png', '-->', '', 'PNG') . "\0" . pack('C', num(5))
            . $s->() . pick($end, $end, $end, $end, '') . pick($jpeg, $png, '')) } ],
        [ 5, sub { ('GEOB', pick($e . pick('application/octet-stream', 'application/xml', 'application/vnd.xmp', '')
            . "\0"
            . $s->() . $end . $s->() . $end . pick(random_bytes(8), xmp()), 'abc', $e . 'abcdef')) } ],
        [ 6, sub { ('PRIV', pick('XMP', 'WM/MediaClassPrimaryID', 'AverageLevel', 'PeakValue', 'WM/Provider', 'x',
            'a tag',
            'com.apple.streaming.transportStreamTimestamp', 'WM/UniqueFileIdentifier', "\xe9")
            . pick("\0", "\0", "\0", '') . pick(xmp(), random_bytes(16), l32(num(32)), b64(num(33)), utf16le()
                . "\0\0")) } ],
        [ 2, sub { ('UFID', "http://www.cddb.com/id3/taginfo1.html\0" . random_bytes(6)) } ],
        [ 3, sub { ('POPM', pick('a@b.c', '') . pick("\0", "\0", '') . pack('C', num(8))
            . pick(b32(num(32)), '', random_bytes(9))) } ],
        [ 3, sub { ('PCNT', pick(b32(num(32)), b32(1) . "\2", 'ab', random_bytes(12))) } ],
        [ 2, sub { ('CHAP', "ch0\0" . b32(0, num(24), 0xffffffff, 0xffffffff)) } ],
        [ 5, sub { ('SYLT', pick($e . $language->() . pack('CC', pick(1, 2, 2, 0, 3), num(4)) . $s->('desc', '') . $end
            . join('', map { $s->("line\n", ' word', '') . $end . b32($time->()) } 1 .. rnd(4)) . pick('', 'x'),
                'abc')) } ],
        [ 2, sub { ('OWNE', $e . pick('USD1.50', '', 'EUR') . pick("\0", '') . pick('20240506', 'x') . $s->()) } ],
        [ 4, sub { ('RVA2', pick('normalize', 'abc', '') . "\0"
            . join('', map { pack('Cs>C', num(4), rnd(65536) - 32768, pick(0, 8, 16, 24, 255))
                . random_bytes(rnd(4)) } 1 .. rnd(4))) } ],
        [ 4, sub { ('RVAD', pack('CC', num(6), pick(8, 16, 24, 0, 12)) . random_bytes(pick(4, 8, 12, 20, 40))) } ],
        [ 2, sub { ('USER', pick($e . $language->() . $s->(), "\0en")) } ],
        [ 3, sub { (pick('ETCO', 'MCDI', 'XHD3', 'ABCD', 'GRID', 'A-1 ', 'RBUF', 'PCST', 'ATXT', 'UFI', 'TT2 '),
            random_bytes(rnd(14))) } ],
    );
    my $total = 0;
    $total += $$_[0] foreach @frames;
    my $k = rnd($total);
    foreach (@frames) { return $$_[1]->() if ($k -= $$_[0]) < 0 }
}

# Numbers with 7 bits in each byte
sub sync_safe { my $n = shift; return pack 'C4', map { ($n >> $_) & 0x7f } 21, 14, 7, 0 }

sub id3v2 {
    my $version = pick(2, 3, 3, 4, 4);
    my $data = '';
    foreach (1 .. rnd(9)) {
        my ($id, $val) = frame();
        $val = '' if chance(2);
        if ($version == 2) {
            $id = $short_id{$id} or next;
            # (pictures have a format instead of a type)
            $val =~ s/^(.).*?\0/$1 . pick('JPG', 'PNG', 'xyz')/es if $id eq 'PIC';
            $data .= $id . b24(length $val) . $val;
            next;
        }
        my $flags = pick(0, 0, 0, 0, 0, 0x4000, chance(20) ? num(16) : 0);
        my $size = length $val;
        if (chance(4)) {
            my $packed = Compress::Zlib::compress($val);
            ($flags, $val) = $version == 3 ? (0x80, b32($size) . $packed) : (9, sync_safe($size) . $packed);
            substr($val, -3) = '' if chance(20);
        } elsif ($version == 4 and chance(10)) {
            $flags |= 1;    # with the length of the data
            $val = pick(sync_safe($size), sync_safe($size), b32(0xffffffff), b32($size + 1)) . $val;
        } elsif ($version == 4 and chance(5)) {
            $flags |= 2;    # unsynchronised
            $val =~ s/\xff/\xff\0/g;
        } elsif (chance(3)) {
            ($flags, $val) = ($version == 3 ? 0x20 : 0x40, "\5$val");    # in a group
        }
        $size = length $val;
        $size += pick(1, -1, 200) if chance(2);
        $data .= $id . ($version == 4 && chance(90) ? sync_safe($size) : b32($size)) . b16($flags) . $val;
    }
    my $flags = pick(0, 0, 0, 0, 0x80, $version > 2 ? 0x40 : 0, $version == 4 ? 0x10 : 0, chance(10) ? num(8) : 0);
    if ($flags & 0x40) {
        my $head = $version == 4 ? pick((sync_safe(6)) x 4, sync_safe(9999), b32(0x86)) . "\1\0"
            : pick((b32(6)) x 4, "\0", b32(0xffffffff)) . "\0\0" . b32(0);
        $data = $head . $data;
    }
    $data .= "\0" x rnd(12);
    $data =~ s/\xff(?=[\0\xe0-\xff])/\xff\0/g if $flags & 0x80 and $version < 4;
    my $size = sync_safe(length $data);
    my $footer = $flags & 0x10 && $version == 4 ? '3DI' . pack('CCC', $version, 0, $flags) . $size : '';
    $version = pick(5, 1) if chance(1);
    $size = pick(sync_safe(1 << 20), "\0\0\x80\0") if chance(2);
    return 'ID3' . pack('CCC', $version, pick(0, 0, 1), $flags) . $size . $data . $footer;
}

sub id3v1 {
    my $fill = pick("\0", ' ');
    my $comment = pick(pad(raw(), 28) . "\0" . pack('C', num(8)), pad(raw(), 30, ' '));
    return 'TAG' . join('', map { pad(raw(), $_, $fill) } 30, 30, 30, 4) . $comment . pack('C', num(8));
}

sub enhanced_tag {
    return 'TAG+' . join('', map { pad(raw(), 60) } 1 .. 3) . pack('C', num(3)) . pad(raw(), 30) . '001:02' . '003:04';
}

# Lyrics3 block of version 1 or 2
sub lyrics3 {
    my $line = "[00:02]Line one\r\n[00:12]Line \xe9\r\n";
    return "LYRICSBEGIN${line}LYRICSEND" if chance(25);
    my $data = 'LYRICSBEGIN' . join '', times(5, sub {
        my $val = pick(raw(), $line);
        return pick(qw(IND LYR INF AUT EAL EAR ETT IMG CRC XYZ)) . sprintf('%05d', length($val) + (chance(5) ? 9 : 0))
            . $val;
    });
    my $size = sprintf '%06d', length($data) + (chance(5) ? 5 : 0);
    return $data . pick('', '', '', 'abc') . pick(($size) x 9, 'abcdef') . 'LYRICS200';
}

sub mpeg_audio {
    my $head = 0xffe00000 | pick(3, 3, 2, 0) << 19 | pick(1, 1, 2,
        3) << 17 | 1 << 16 | (1 + rnd(14)) << 12 | rnd(3) << 10
        | num(2) << 8 | num(8);
    my $flags = pick(15, 15, num(4), num(5));
    my $s = b32($head) . "\0" x pick(32, 17, 9) . pick('', 'Xing', 'Xing', 'Info', 'VBRI') . b32($flags);
    $s .= b32(num(16)) if $flags & 1;
    $s .= b32(num(24)) if $flags & 2;
    $s .= random_bytes(100) if $flags & 4;
    $s .= b32(num(7)) if $flags & 8;
    return $s . pick('LAME3.99r', 'LAME3.100', 'LAME3.10', 'GOGO', 'xRCA mp3PRO Encoder',
        'THOMSON mp3PRO Encoder v1.2.3',
        'THOMSON mp3PRO Encoder', 'MPGE', '') . random_bytes(pick(30, 400, 5));
}

sub ape_tag {
    my @items = times(5, sub {
        my $key = pick('Title', 'Artist', 'Album', 'Year', 'Track', 'Cover Art (Front)', 'Cover Art (Back)',
            'DISCSTART',
            'replaygain_track_gain', 'Tool Name', 'ISRC', 'my tag', 'x', '');
        my $val = $key =~ /^Cover/ ? "cover.jpg\0$jpeg" : pick(raw(), text() . "\0" . text());
        my $flags = pick(0, 0, 2, 4, num(8));
        return $flags & 1 << 3 ? '' : l32(length($val) + (chance(2) ? 999 : 0), $flags) . "$key\0$val";
    });
    my $data = join '', @items;
    my $head = sub { 'APETAGEX' . l32(pick(2000, 2000, 1000), length($data) + 32, scalar(@items), shift) . "\0" x 8 };
    return pick('', $head->(0xa0000000)) . $data . $head->(0x80000000);
}

sub mp3 {
    my $s = (chance(90) ? id3v2() : '') . pick('', "\0" x 9)
        . choose(sub { mpeg_audio() . random_bytes(20) }, \&mpeg_audio, sub { '' }, sub { random_bytes(30) });
    $s .= ape_tag() if chance(25);
    $s .= lyrics3() if chance(20);
    $s .= enhanced_tag() if chance(10);
    $s .= id3v1() if chance(50);
    return ($s, pick('mp3', 'mp3', 'mp3', 'aac'));
}

# ---- FLAC and Ogg --------------------------------------------------------------------------

sub picture {
    my $type = pick('image/jpeg', 'image/png', '-->', '');
    my $desc = text();
    return b32(num(5), length $type) . $type . b32(length $desc) . $desc . b32(num(16), num(16), 24, 0, length $jpeg)
        . $jpeg;
}

sub vorbis_comments {
    my @items = times(7, sub {
        my $name = pick(qw(TITLE artist DATE TRACKNUMBER REPLAYGAIN_TRACK_GAIN METADATA_BLOCK_PICTURE COVERART
            COVERARTMIME GENRE ENCODER LYRICS ACTOR COMPOSER DIRECTOR), 'my tag', '');
        my $val = $name =~ /PICTURE|COVERART$/ ? MIME::Base64::encode_base64(pick(picture(), $jpeg, 'x'), '')
            : pick(raw(), text());
        return $name . pick('=', '=', '=', '') . $val;
    });
    my $vendor = raw();
    return l32(length $vendor) . $vendor . l32(@items + pick(0, 0, 0, 0, 1)) . join '', map { l32(length) . $_ } @items;
}

sub flac {
    my @blocks = [ 0, b16(num(16), num(16)) . b24(num(24), num(24))
        . b64(num(20) << 44 | num(3) << 41 | num(5) << 36 | num(36)) . random_bytes(16) ];
    push @blocks, times(5, sub {
        return choose(sub { [ 4, vorbis_comments() ] }, sub { [ 4, vorbis_comments() ] }, sub { [ 6, picture() ] },
            sub { [ 1, "\0" x 5 ] }, sub { [ 2, pick('Exif', 'xmp ', 'riff', 'aiff', 'abcd', 'w64 ')
                . pick(random_bytes(5), tiff()) ] },
            sub { [ 3, random_bytes(18) ] }, sub { [ 5, random_bytes(40) ] },
                sub { [ num(7) % 127, random_bytes(5) ] });
    });
    my $data = 'fLaC';
    foreach my $i (0 .. $#blocks) {
        my ($type, $val) = @{$blocks[$i]};
        $data .= pack('C', $type | ($i == $#blocks ? 0x80 : 0)) . b24(length $val) . $val;
    }
    return ((chance(25) ? id3v2() : '') . $data . random_bytes(9) . choose(sub { '' }, sub { '' }, \&ape_tag,
        \&id3v1), 'flac');
}

# Page of an Ogg file
# Inputs: 0) data, 1) flags, 2) number of the stream, 3) number of the page, 4) position, 5) sizes of the segments
sub ogg_page {
    my ($data, $flags, $stream, $page, $pos, @sizes) = @_;
    @sizes = ((255) x int(length($data) / 255), length($data) % 255) unless @sizes;
    return "OggS\0" . pack('C', $flags) . pack('q<', $pos || 0) . l32($stream, $page, num(32))
        . pack('C*', scalar @sizes, @sizes) . $data;
}

sub ogg {
    my $comments = vorbis_comments();
    my $theora = "\x80theora\3\2\1" . b16(40, 30) . b24(640, 480) . "\0\0" . b32(30000, 1001) . b24(4, 3) . "\0"
        . b24(num(24)) . b16(num(16));
    my ($first, $second) = @{pick(
        [ "\1vorbis" . pack('VCVl<3CC', 0, 2, 44100, pick(0, -1, 320000), pick(192000, 0, -1), pick(-1, 0, 96000),
            0xb8, 1),
            "\3vorbis$comments\1" ],
        [ 'OpusHead' . pack('CCvVs<C', pick(1, 0), 2, 312, 48000, pick(0, -256, 300), 0), "OpusTags$comments" ],
        [ $theora, "\x81theora$comments" ],
        [ "\x7fFLAC\1\0\0\1fLaC\0\0\0\x22" . random_bytes(34), "\4" . b24(length $comments) . $comments ],
        [ pad('Speex   1.2', 28) . l32(map { num(16) } 1 .. 13), $comments ],
        [ random_bytes(20), random_bytes(20) ])};
    my $s = ogg_page($first, 2, 7, 0);
    my $len = length $second;
    if ($len > 255 and chance(40)) {
        # packet that continues on another page
        $s .= ogg_page(substr($second, 0, 255), 0, 7, 1, -1, 255) . ogg_page(substr($second, 255), chance(90) ? 1 : 0,
            7, pick(2, 2, 2, 3));
    } else {
        $s .= ogg_page($second, 0, 7, 1);
    }
    $s .= ogg_page(random_bytes(9), 0, 8, 0) if chance(30);
    $s .= pick('', '', '', 'junk') . ogg_page(random_bytes(30), 4, 7, 3, num(40));
    return ((chance(25) ? id3v2() : '') . $s, pick('ogg', 'ogg', 'opus', 'ogv', 'oga', 'spx'));
}

# ---- other formats -------------------------------------------------------------------------

sub ape {
    my $head = pick(
        l16(3990, 0, 52) . "\0\0" . l32(52, 24, 44, 0, 0, 0) . random_bytes(16) . l16(2000, num(8))
            . l32(73728 * 4, num(16), num(12))
            . l16(16, 2) . l32(44100),
        l16(3950, 2000, 0, 2) . l32(44100, 44, 0, num(12), num(16), 0) . random_bytes(20));
    return ((chance(25) ? id3v2() : '') . "MAC $head" . random_bytes(9) . ape_tag() . (chance(50) ? id3v1() : ''),
        'ape');
}

# Floating point number with 80 bits
sub extended {
    my $n = shift or return "\0" x 10;
    my $bits = length(sprintf '%b', $n) - 1;
    return b16(16383 + $bits) . b64($n << (63 - $bits));
}

sub aiff {
    my $type = pick('AIFF', 'AIFC');
    my $chunk = sub { my ($id, $s) = @_; $id . b32(chance(98) ? length $s : num(32)) . $s . "\0" x (length($s) % 2) };
    my $data = $chunk->('COMM', b16(2) . b32(num(32)) . b16(16) . pick(extended(44100), extended(8000),
        random_bytes(10), extended(0))
        . ($type eq 'AIFC' ? pick('NONE', 'sowt', 'fl32') . "\x0enot compressed\0" : ''));
    my $comment = sub { b32(num(32)) . b16(num(2), length $_[0]) . $_[0] . "\0" x (length($_[0]) % 2) };
    $data .= join '', times(7, sub {
        return choose((map { my $id = $_; sub { $chunk->($id, raw()) } } 'NAME', 'AUTH', '(c) ', 'ANNO'),
            sub { $chunk->('FVER', b32(pick(0xa2805140, num(32)))) }, sub { $chunk->('ID3 ', id3v2()) },
            sub { $chunk->('COMT', b16(pick(2, 2, 3)) . join '', map { $comment->($_) } raw(), 'abc') },
            sub { $chunk->('APPL', pick('pdos', 'stoc', 'XMP ') . pick(random_bytes(8), xmp())) },
            sub { $chunk->(pick('MARK', 'xxxx', 'INST'), random_bytes(9)) },
                sub { $chunk->('SSND', random_bytes(12)) });
    });
    $data .= pick('xxxx', "\0\0\0\0", 'NAME') . b32(0) foreach 1 .. pick((0) x 20, 3, 120);
    return ('FORM' . b32(length($data) + 4) . $type . $data, pick('aif', 'aiff', 'aifc'));
}

# RealAudio, or RealMedia with several kinds of streams
sub real {
    if (chance(30)) {
        my $texts = join '', map { my $s = substr raw(), 0, 200; pack('C', length $s) . $s } 1 .. 4;
        my $version = pick(3, 3, 4, 5, 6);
        return (".ra\xfd" . b16($version) . b16(14 + length $texts) . random_bytes(8) . b32(num(24)) . $texts
            . pick("\0\4lpcJ", '')
            . random_bytes(pick(9, 90)), 'ra');
    }
    my $object = sub { my ($id, $s) = @_; $id . b32(length($s) + 10) . b16(chance(95) ? 0 : 1) . $s };
    my $s = $object->('.RMF', b32(0, 4)) . $object->('PROP', b32(map { num(24) } 1 .. 9) . b16(2, num(4)));
    $s .= $object->('CONT', join '', map { my $t = raw(); b16(length $t) . $t } 1 .. 4);
    my $property = sub { my ($name, $type, $val) = @_;
        b32(length($name) + length($val) + 13) . b16(0) . pack('C', length $name) . $name . b32($type)
            . b16(length $val) . $val };
    $s .= join '', times(4, sub {
        my $name = substr text(), 0, 200;
        my $mime = pick('audio/x-pn-realaudio', 'video/x-pn-realvideo', 'logical-fileinfo', '');
        my $data = pick(random_bytes(20), ".ra\xfd\0\4\0\0.ra4" . random_bytes(60), ".ra\xfd\0\5\0\0.ra5"
            . random_bytes(70));
        if ($mime =~ /^log/) {
            my @list = map { $property->(@$_) } [ 'Title', 2, text() ], [ 'Indexable', 0, b32(1) ],
                [ 'my prop', 1, random_bytes(3) ],
                [ 'Two', 0, b32(1, 2) ], [ '', 2, 'x' ];
            my $list = join '', @list[0 .. rnd(5)];
            $data = b32(length($list) + 16) . b16(0, 0, pick(0, 0, 0, 1)) . pick(b16(0), b16(0) . random_bytes(6))
                . b32(3) . $list;
        }
        return $object->('MDPR', substr(b16(num(4)) . b32((map { num(24) } 1 .. 7), 0), 0, 30)
            . pack('C', length $name) . $name
            . pack('C', length $mime) . $mime . b32(length($data) + (chance(5) ? 99 : 0)) . $data);
    });
    $s .= $object->('DATA', b32(0, 0) . random_bytes(9)) if chance(50);
    my $meta = 'RMMD' . random_bytes(20);
    $s .= $meta if chance(30);
    $s .= pick('RJMD', 'abcd') . b32(num(16), num(16)) . 'RMJE' . b32(length $meta) if chance(20);
    $s .= id3v1() if chance(30);
    return ($s, pick('rm', 'rv', 'rmvb'));
}

# Audible files of the old format, or tags in an M4B file
sub audible {
    if (chance(50)) {
        my $entry = sub { my ($tag, $val) = @_;
            return pack('C', pick(0x80, 0x80, 0x80, 0, 0x40)) . b16(length($tag) + (chance(3) ? 99 : 0)) . $tag
                . b16(pick(1, 1, 1, 1, 2)) . b32(length($val) + (chance(3) ? 99 : 0)) . $val };
        my $atom = sub { my ($type, $s) = @_; b32(length($s) + 8) . $type . $s };
        my $tags = sub {
            my @list = times(5, sub { $entry->(pick('Album', 'my key', 'UPPER', 'narrator', 'title', 'a', ''),
                text()) });
            return $atom->('meta', pick(b32(@list + pick(0, 0, 0, 0, 1)) . join('', @list), b16(0)));
        };
        my $cover = sub { my ($type, $image) = @{pick([ 'image/jpeg', $jpeg ], [ 'image/png', $png ], [ 'x', '' ])};
            my $s = "\0" x 8 . b16(length $type) . $type . b16(1) . b32(length $image) . $image;
            return $atom->('cvrx', chance(80) ? $s : substr $s, 0, rnd(length $s)) };
        my $moov = join '', times(5, sub { choose($tags, $cover,
            sub { $atom->('tseg', $atom->('tshd', b32(4)) . $tags->()) },
                sub { $atom->(pick('mvhd', 'xxxx'), random_bytes(9)) }) });
        return ($atom->('ftyp', "M4B \0\0\0\0M4B ") . $atom->('moov', $atom->('tags', $moov)) . $atom->('mdat', 'x'),
            'm4b');
    }
    my @pairs = times(7, sub {
        my $key = pick(qw(title author pubdate pub_date_start description codec HeaderKey parent_title product_id
            user_alias), 'my key');
        return [ $key, pick(raw(), '01-JAN-2024', '29-FEB-24', "a &amp; b &#39; &eacute; &#x1f600;") ];
    });
    my $dictionary = b32(scalar @pairs) . join '', map { "\0" . b32(length $$_[0], length $$_[1])
        . "$$_[0]$$_[1]" } @pairs;
    my @blocks = ([ 0, "\0" x 10 ], [ 2, $dictionary ], [ 6, b32(pick(num(16), 7)) ], [ 12, random_bytes(9) ]);
    my $start = 16 + 12 * 5;
    my ($index, $data) = ('', '');
    foreach (@blocks) {
        $index .= b32($$_[0], $start + length $data, length($$_[1]) + (chance(3) ? 9999 : 0));
        $data .= $$_[1];
    }
    # (the cover art has the position of the image)
    my $pos = $start + length $data;
    $index .= b32(11, $pos, 8 + length $jpeg);
    return ("\0\0\0\0\x57\x90\x75\x36" . b32(5, 0) . $index . $data . b32(length($jpeg), pick($pos + 8, $pos + 8, 0))
        . $jpeg, 'aa');
}

sub dsf {
    my $s = 'DSD ' . l64(28, 112, pick(112, 112, 112, 0, 1 << 40)) . 'fmt ' . l64(pick(52, 52, 52, 9))
        . l32(1, 0, pick(1, 2, 7, 99), 2, 2822400,
        pick(1, 8)) . l64(num(40)) . l32(4096, 0) . 'data' . l64(20) . random_bytes(8);
    return ($s . id3v2(), 'dsf');
}

sub small {
    return @{choose(
        sub { my $s = pad(raw(), 8); [ '.snd' . b32(24 + length $s, num(32), 1 + rnd(29), 44100, 2) . $s
            . random_bytes(5), 'au' ] },
        sub { [ pick("MP+\x07" . random_bytes(24), 'MPCKSH' . "\x0f" . random_bytes(12) . "EI\7" . random_bytes(4)
            . "SE\3") . ape_tag(), 'mpc' ] },
        sub { [ 'wvpk' . l32(num(16)) . l16(0x410) . "\0\0" . l32(num(32), 0, num(16), num(32), num(32))
            . random_bytes(30)
            . pick('', 'WAVEfmt ', 'RIFF1234WAVEjunk') . pick('', $jpeg) . ape_tag(), 'wv' ] },
        sub { [ "\xff" . pick("\xf1", "\xf9") . random_bytes(35), 'aac' ] },
        sub { my $s = pick('LA02', 'LA03', 'LA04', 'OFR ', 'LPAC') . random_bytes(pick(8, 30))
            . pick('WAVE', 'WAVE1234', 'x')
                . 'fmt ' . l32(16) . l16(1, 2) . l32(44100, 176400) . l16(4, 16) . 'data' . l32(8) . random_bytes(8);
            [ $s, pick('la', 'ofr', 'pac') ] })};
}

our %formats = (mp3 => \&mp3, flac => \&flac, ogg => \&ogg, ape => \&ape, aiff => \&aiff, real => \&real,
    audible => \&audible, dsf => \&dsf, audio => \&small);

1;
