# SPDX-License-Identifier: GPL-3.0-or-later
#
# Random RIFF, Matroska, ASF and Flash files.

package Random::Video;

use strict;
use warnings;
use Random;
use Random::Audio ();

# ---- RIFF ----------------------------------------------------------------------------------

# Chunk of a RIFF file. The length is wrong now and then.
sub chunk {
    my ($id, $data) = @_;
    my $len = chance(99) ? length $data : num(16);
    return $id . l32($len) . $data . "\0" x (length($data) % 2);
}

sub list { my ($type, @chunks) = @_; return chunk('LIST', $type . join '', @chunks) }

sub wave_format {
    return l16(pick(1, 2, 3, 0x55, 0xff, 0xfffe, num(16)), pick(1, 2, 6))
        . l32(pick(44100, 48000, 0), pick(176400, num(24), 0))
        . l16(pick(4, 0), pick(16, 24, 8, 0))
        . pick('', l16(0), l16(22, 24) . l32(3) . hex_data('0100000000001000800000aa00389b71'));
}

# Header of a stream in an AVI file
sub stream {
    my $type = pick('vids', 'auds', 'vids', 'auds', 'txts', 'mids', 'iavs');
    my $codec = pick('XVID', 'mjpg', 'H264', "\0\0\0\0", 'DX50', "\1\0\0\0", 'GPRM', random_bytes(4));
    my $head = $type . $codec . l32(num(32)) . l16(0, 0) . l32(0, pick(1, 1001, 0, num(32)),
        pick(25, 30000, 48000, 0, num(32)), 0,
        num(32), 0, num(32), num(32)) . l16(0, 0, 640, 480);
    my $format = $type eq 'vids' ? l32(40, num(16), pick(480, -480)) . l16(1, 24) . pick(l32(0), 'MJPG', l32(3))
        . l32((0) x 5) : wave_format();
    my @chunks = (chunk('strh', substr $head, 0, pick(56, 56, 56, 40)), chunk('strf', $format));
    push @chunks, chunk('strn', raw()) if chance(40);
    push @chunks, chunk('strd', pick(random_bytes(12), "Pentax\0\0" . random_bytes(20), "AVIF\1\0\0\0" . tiff(),
        'CASI' . random_bytes(30),
        "\1\0\0\0" . tiff(), 'AVIF12', "Zora\0", 'abc', "\0\0\0\0x")) if chance(30);
    push @chunks, chunk('indx', random_bytes(24)) if chance(20);
    push @chunks, chunk('vprp', l32(0, 0, 60, 1, 1, num(32), 720, 480, 1) . random_bytes(4)) if chance(20);
    return list('strl', @chunks);
}

my @info = qw(IART ICMT ICOP ICRD IGNR INAM ISFT ITCH ISRC IPRD IKEY IDIT ILNG IRTD ITRK TAPE TCOD TCDO VMAJ VMIN YEAR
    STAT CODE IENC LOCA DTIM TLEN ISMP IMP3 RATE ICNT IDPI xxxx TURL IFRM IPRO);
my @dates = ("Mon Mar 10 15:04:43 2003\n\0", "mon mAR 1 1:2:3 99", "Mon Mar xx 15:04 abc", "2005/12/30 15:04\0",
    "2001/ 1/27  1:42PM\0",
    '2005/11/28/ 09:19', "2002-12-16  15:35:01\0\0", '2002-12-16', "2001/1/27 99999999999999999999:42",
        "130 1234567890\0");

sub info { return list('INFO', times(8, sub { chunk(pick(@info), pick(raw() . "\0", raw(), pick(@dates), "(1.5,3)\0",
    "a\0\0\n")) })) }

# Other chunks that may be in all kinds of RIFF files
sub extra_chunk {
    my $labels = sub { my $n = 0; return map { my $i = ++$n; choose(
        sub { chunk('labl', l32($i) . raw() . "\0") }, sub { chunk('note', l32($i) . raw() . "\0") },
        sub { chunk('ltxt', l32($i, num(16)) . 'rgn ' . l16(1, 2, 3, 4) . raw() . "\0") }) } 1 .. rnd(3) };
    my $exif = sub { chunk(pick(qw(ever erel etim ecor emdl emnt eucm xxxx)),
        pick(raw() . "\0", "ASCII\0\0\0text", "UNICODE\0" . utf16le(), '0220')) };
    my $nikon = sub {
        my $tags = join '', times(5, sub { my $val = pick(raw(), "2024:05:06 07:08:09\0", l32(num(16), num(16)));
            return l16(pick(1, 3, 4, 5, 6, 8, 9, 11, 14, 19, 20, 21, 22, 24, 0x13, 0x16, 99), length $val) . $val });
        return pick(chunk('nctg', $tags), chunk('ncvr', '1.00'), chunk('nctg', random_bytes(9)),
            chunk('xxxx', random_bytes(3)));
    };
    my $sampler = sub { my $n = rnd(3); return chunk('smpl', l32(num(32), num(32), num(32), num(7), num(32),
        pick(0, 24, 25, 29, 30, num(8)),
        num(32), $n, pick(0, 4)) . join('', map { l32(map { num(32) } 1 .. 6) } 1 .. $n) . pick('', random_bytes(4))) };
    my $broadcast = sub { chunk('bext', pad('Desc', 256) . pad(raw(), 32) . pad('ref', 32)
        . pick('2024-05-06', '2024:05:06', "\0" x 10)
        . pick('07:08:09', '07-08-09', "\0" x 8) . l32(num(32), num(8)) . l16(pick(0, 1, 2, num(16)))
            . random_bytes(64) . "\0" x 190
        . pick('', "A=PCM,F=48000\r\n\0")) };
    my $cues = sub { my $n = rnd(3); return chunk('cue ', l32($n) . join '',
        map { l32($_, num(16)) . 'data' . l32(0, 0, num(16)) } 1 .. $n) };
    my $gps = "GPRMC,082138,A,5330.6683,N,00641.9749,W,012.5,87.86,050213,002.1,A\r\n";
    return choose((\&info) x 4, $broadcast, $sampler, $cues,
        sub { list('adtl', $labels->()) }, sub { list('exif', times(4, $exif)) },
            sub { list('ncdt', times(3, $nikon)) },
        sub { chunk('acid', l32(num(8)) . l16(num(8), num(8)) . pack('f<', pick(0, 1.5)) . l32(num(8)) . l16(4, 4)
            . pack('f<', 120.25)) },
        sub { chunk('inst', pack('CccCCCC', num(7), pick(0, -5, 127), pick(-3, 0), map { num(7) } 1 .. 4)) },
        sub { chunk('ds64', l64(num(40), num(40), num(40)) . l32(0)) }, sub { chunk('_PMX', xmp()) },
        sub { chunk(pick('id3 ', 'ID3 '), Random::Audio::id3v2()) }, sub { chunk('CSET',
            l16(pick(0, 1252, 1251, 932, 65001), 1, 9, 1)) },
        sub { chunk('JUNK', pick(random_bytes(8), 'IDIT' . random_bytes(10), 'OLYMDigital Camera' . random_bytes(100),
            "CASIO\0" . random_bytes(20),
            'Samsung' . random_bytes(30), 'MjolnirData', "NIKON\0", "ucmt" . random_bytes(80), "\0" x 30)) },
        sub { chunk('fact', l32(num(32))) }, sub { chunk(pick('IDIT', 'ICRD', 'DTIM'), pick(@dates)) },
        sub { chunk(pick('xxxx', "a\1b\2", "\1\2\3\4", "\xff\0 a"), random_bytes(5)) },
            sub { chunk(pick('axml', 'aXML'), '<a><b>1</b></a>') },
        sub { chunk('iXML', '<?xml version="1.0"?><BWFXML><PROJECT>p</PROJECT><SCENE/></BWFXML>') },
            sub { chunk('olym', random_bytes(200)) },
        sub { list('hydt', chunk('hymn', pick(random_bytes(8), random_bytes(200)))) },
            sub { list('pntx', chunk('mknt', "PENTAX \0MM" . random_bytes(20))) },
        sub { chunk('SGLT', random_bytes(pick(19, 20, 40, 65))) }, sub { chunk('SLLT',
            random_bytes(pick(29, 30, 60))) },
        sub { chunk('guan', text() . "\0") }, sub { chunk('mark', random_bytes(8)) },
            sub { chunk('bTRK', random_bytes(6)) },
        sub { chunk('afsp', "AFspdate: 2003-01-30 UTC\0user: x\0") }, sub { chunk('bmd ', random_bytes(8)) },
        sub { chunk(pick('gps0', 'gsen', '01gs', 'JUNK', 'GPS ', 'gps '), lucas()) }, sub { chunk('gps ', "\$$gps") },
        sub { chunk('VP8X', random_bytes(10)) }, sub { chunk('ICCP', random_bytes(8)) });
}

# GPS and accelerometer data of Lucas dashcams
sub lucas {
    my $sentence = sub {
        my $time = pick('052350', '052350', '052351', '52', '0523500');
        my $date = pick(",180914,0000955,1,08,1.1,0017,,A*45", ',180914,,,3,-1.1,17,5,A', ',0,,,3,-1.1,17,5,A',
            ',,,1,08*45');
        my $place = pick(',A,0949.6626,07635.4439,049,N,E,*4C', ',A,949.6,7635,50,S,W,*4C', ',V,,,*4C',
            ',A,0.0,0,0,S,W');
        return pick("\$GC,$time$date\r\n\0", "\$GA,$time$place\r\n\0");
    };
    my $data = join '', times(6, sub {
        my $time = l64(pick(1409961230123, num(64)));
        return '0GDA' . $time . l32(map { pick(num(32), num(8)) } 1 .. 4) if chance(30);
        my $text = join '', times(5, $sentence);
        return '0GPS' . $time . l32(length($text) + pick(0, 0, 0, 0, 50)) . "\0" x 36 . $text;
    });
    return chance(80) ? $data : substr $data, 0, rnd(1 + length $data);
}

sub one_avi {
    my $main = chunk('avih', substr l32(pick(33366, 40000, 0, num(32)), num(32), 0, num(32), pick(100, num(16)), 0,
        num(4), num(32), 640, 480,
        (0) x 4), 0, pick(56, 56, 40));
    my $data = list('hdrl', $main, times(4, \&stream), choose(sub { '' },
        sub { list('odml', chunk('dmlh', l32(num(32)))) },
        sub { chunk('IDIT', pick(@dates)) }));
    $data .= join '', times(4, \&extra_chunk);
    my $sample = sub { chunk(pick('00dc', '01wb', '00db', '00tx', '01tx', '02tx', 'gps0'),
        pick(random_bytes(rnd(16)), 'gps:123', lucas(),
        "\$GPRMC,082138,A,5330.6683,N,00641.9749,W,012.5,87.86,050213,002.1,A\r\n")) };
    $data .= list('movi', times(5, $sample), chance(3) ? "00\0" : '');
    $data .= chunk('idx1', random_bytes(16)) if chance(50);
    $data .= join '', times(3, \&extra_chunk);
    return chunk('RIFF', pick(('AVI ') x 12, 'ABCD') . $data);
}

sub avi { return (join('', map { one_avi() } 1 .. pick(1, 1, 1, 1, 2, 3)), 'avi') }

sub wav {
    my $type = pick('RIFF', 'RIFF', 'RIFF', 'RF64');
    my $data = $type eq 'RF64' ? chunk('ds64', l64(num(40), num(40), num(40)) . l32(0)) : '';
    $data .= chunk('fmt ', wave_format()) . join('', times(5, \&extra_chunk));
    my $sound = random_bytes(rnd(9));
    $data .= $type eq 'RF64' && chance(50) ? 'data' . l32(0xffffffff) . $sound : chunk('data', $sound);
    $data .= join '', times(4, \&extra_chunk);
    $data .= "\0" x 16 if chance(5);
    return ($type . l32($type eq 'RIFF' ? length($data) + 4 : 0xffffffff) . 'WAVE' . $data, 'wav');
}

sub webp {
    my $data = chance(70) ? chunk('VP8X', l32(num(8)) . l24(num(24), num(24))) : '';
    $data .= choose(sub { chunk('VP8 ', "\x30\1\0\x9d\1\x2a" . l16(num(16), num(16))) },
        sub { chunk('VP8L', "\x2f" . random_bytes(8)) },
        sub { chunk('ANIM', random_bytes(6)) . chunk('ANMF', l24(0, 0, 0, 0, num(24)) . random_bytes(4)) x pick(1, 2) },
        sub { chunk('ALPH', random_bytes(5)) . chunk('VP8 ', random_bytes(12)) });
    $data .= join '', times(3, sub { choose(sub { chunk('EXIF', pick('', "Exif\0\0") . tiff()) },
        sub { chunk(pick('XMP ', "XMP\0"), xmp()) },
        sub { chunk('ICCP', random_bytes(9)) }, sub { chunk('xxxx', random_bytes(3)) }) });
    return (chunk('RIFF', "WEBP$data"), 'webp');
}
sub l24 { return join '', map { substr pack('V', $_ & 0xffffff), 0, 3 } @_ }

# ---- Matroska ------------------------------------------------------------------------------

# Number with a variable size
sub vint {
    my ($n, $size) = @_;
    unless ($size) { $size = 1; ++$size while $n >= (1 << (7 * $size)) - 1 }
    return substr b64($n | 1 << (7 * $size)), 8 - $size;
}
# Integer without leading zeros
sub uint { my $s = b64(shift); $s =~ s/^\0+(?=.)//s; return $s }

# Element of a Matroska file: the size may be written with more bytes, or unknown
sub element {
    my ($id, @data) = @_;
    my $data = join '', @data;
    my $head = uint($id);
    return $head . pick("\xff", "\x01" . "\xff" x 7) . $data if chance(1);
    return $head . vint(length($data) + (chance(1) ? pick(1, 5000) : 0), length($data) < 100 ? pick(0, 0, 0, 8, 4)
        : 0) . $data;
}
# Element with an unsigned integer
sub uint_element { my ($id, $n) = @_; return element($id, chance(3) ? '' : uint($n)) }
sub float { my $n = shift; return pick(pack('f>', $n), pack('d>', $n), '', "\1") }

sub track {
    my $video = sub { element(0xe0, times(6, sub { choose(
        (map { my $id = $_; sub { uint_element($id, num(16)) } } 0xb0, 0xba, 0x54b0, 0x54ba),
            sub { uint_element(0x54b2, pick(0, 1, 2, 3, 4, 9)) },
        (map { my $id = $_; sub { uint_element($id, num(4)) } } 0x54b3, 0x9a, 0x53b8, 0x54aa, 0x54bb),
            sub { element(0x2eb524, 'YUY2') },
        sub { element(0x2383e3, pack 'f>', 25) }, sub { element(0x55b0, map { uint_element($_, num(5)) } 0x55b1,
            0x55ba, 0x55bb, 0x55b9, 0x55bc) },
        sub { element(0x7670, uint_element(0x7671, num(2)), element(0x7673, float(1.5))) }) })) };
    my $audio = sub { element(0xe1, times(4, sub { choose(sub { element(0xb5, float(48000)) },
        sub { element(0x78b5, float(96000)) },
        sub { uint_element(0x9f, num(4)) }, sub { uint_element(0x6264, num(6)) }) })) };
    my $encoding = sub { element(0x6d80, element(0x6240, uint_element(0x5031, 0), uint_element(0x5032, num(3)),
        uint_element(0x5033, num(1)),
        pick(element(0x5034, uint_element(0x4254, num(2)), element(0x4255, random_bytes(2))),
            element(0x5035, uint_element(0x47e1, num(3)), element(0x47e2, random_bytes(4)))))) };
    return element(0xae, uint_element(0xd7, num(8)), uint_element(0x73c5, num(32)),
        uint_element(0x83, pick(1, 2, 17, 3, 18, num(8))), times(9, sub { choose(
        $video, $video, $audio, $encoding, sub { element(0x86, pick('V_MPEG4/ISO/AVC', 'A_AAC', 'S_TEXT/UTF8',
            'V_VP9', text())) },
        (map { my $id = $_; sub { element($id, text()) } } 0x258688, 0x536e),
            sub { element(0x22b59c, pick('eng', 'jpn', 'und', '')) },
        sub { element(0x22b59d, 'en-US') }, sub { uint_element(0x23e383, pick(41666666, 20000000, 0, 1, num(32))) },
        (map { my $id = $_; sub { uint_element($id, num(1)) } } 0x88, 0x55aa, 0xb9, 0x9c, 0xaa, 0x6de7, 0x6df8,
            0x7446, 0x55ee),
        sub { element(0x23314f, pack 'f>', 1) }, sub { element(0x63a2, random_bytes(9)) },
        sub { element(0x41e4, uint_element(0x41f0, 1), element(0x41a4, 'x'), uint_element(0x41e7, 4)) }) }));
}

my @tag_names = qw(TITLE ARTIST DATE_RELEASED DURATION BPS NUMBER_OF_FRAMES _STATISTICS_WRITING_DATE_UTC ENCODER
    PART_NUMBER COM.APPLE.QUICKTIME.MAKE my-tag SpherIcal location LYRICS spherical-video);

sub simple_tag {
    my $depth = shift;
    return element(0x67c8, element(0x45a3, pick(@tag_names, text())), pick('',
        element(0x447a, pick('eng', 'und', 'jpn'))), pick('', uint_element(0x4484, 1)),
        pick(element(0x4487, pick(text(), '00:01:02.345000000', '2024-05-06 07:08:09', '1.5', xmp())),
            element(0x4485, random_bytes(4))),
        $depth < 2 && chance(20) ? simple_tag($depth + 1) : '');
}

sub chapter {
    my $depth = shift;
    return element(0xb6, uint_element(0x73c4, num(16)), uint_element(0x91, pick(0, 1e9, 3661e9, num(50))),
        pick('', uint_element(0x92, 2e9)),
        uint_element(0x98, 0), uint_element(0x4598, 1),
        times(3, sub { element(0x80, element(0x85, text()), element(0x437c, 'eng'), pick('', element(0x437e, 'us'))) }),
        $depth < 2 && chance(30) ? chapter($depth + 1) : '');
}

sub matroska {
    my $head = element(0x1a45dfa3, uint_element(0x4286, 1), uint_element(0x42f7, 1), uint_element(0x42f2, 4),
        uint_element(0x42f3, 8),
        element(0x4282, pick('matroska', 'webm')), uint_element(0x4287, num(8)), uint_element(0x4285, 2));
    my $info = sub { element(0x1549a966, times(8, sub { choose(sub { uint_element(0x2ad7b1,
        pick(1000000, 1000, 0, num(32))) },
        sub { element(0x4489, float(pick(0, 12345.5, 1e9))) }, sub { element(0x4461,
            pick((map { pack 'q>', $_ } 0, 10 ** 18, -10 ** 17, num(62)), '')) },
        (map { my $id = $_; sub { element($id, text()) } } 0x7ba9, 0x4d80, 0x5741, 0x7384),
            sub { element(pick(0x73a4, 0x3cb923, 0x4444), random_bytes(16)) },
        sub { element(0xec, "\0\0\0") }, sub { element(0x6924, uint_element(0x69fc, 1), uint_element(0x69bf, 0),
            element(0x69a5, random_bytes(2))) }) })) };
    my $tags = sub { element(0x1254c367, times(3, sub { element(0x7373, element(0x63c0,
        pick('', uint_element(0x68ca, pick(10, 20, 30, 40, 50, 60, 70, 99))), pick('', element(0x63ca, 'ALBUM')),
        pick('', uint_element(0x63c5, num(8))), pick('', uint_element(0x63c9, num(16))),
            pick('', uint_element(0x63c4, 3))), times(4, sub { simple_tag(0) })) })) };
    my $chapters = sub { element(0x1043a770, element(0x45b9, uint_element(0x45bc, num(16)), uint_element(0x45bd, 0),
        uint_element(0x45db, 1),
        uint_element(0x45dd, 1), times(4, sub { chapter(0) }))) };
    my $files = sub { element(0x1941a469, times(3, sub { element(0x61a7, element(0x467e, text()),
        element(0x466e, pick('cover.jpg', text())),
        element(0x4660, pick('image/jpeg', 'font/ttf', 'text/xml')), element(0x465c, pick($jpeg, random_bytes(9))),
            uint_element(0x46ae, num(16))) })) };
    my $seek = sub { element(0x114d9b74, times(4, sub { element(0x4dbb,
        element(0x53ab, b32(pick(0x1549a966, 0x1654ae6b, 0x1254c367))),
        uint_element(0x53ac, num(16))) })) };
    my $cluster = sub { element(0x1f43b675, uint_element(0xe7, num(16)), uint_element(0xa7, 9),
        element(0xa3, "\x81\0\0\x80" . random_bytes(5)),
        element(0xa0, element(0xa1, "\x82\0\0\0" . pick(random_bytes(4), 'gps text')), uint_element(0x9b, 40))) };
    my @parts = ($seek->(), $info->(), element(0x1654ae6b, times(4, \&track)),
        times(7, sub { choose($tags, $tags, $tags, $chapters, $files,
        $cluster, sub { element(0x1c53bb6b, element(0xbb, uint_element(0xb3, 0),
            element(0xb7, uint_element(0xf7, 1), uint_element(0xf1, num(16))))) },
        sub { element(0xec, random_bytes(5)) }, sub { element(0xbf, random_bytes(4)) }, sub { element(0x1f43b675) },
            sub { element(0x4fff, random_bytes(3)) }) }));
    @parts = sort { rnd(2) ? 1 : -1 } @parts if chance(30);
    my $data = join '', @parts;
    my $size = chance(15) ? "\xff" : vint(length($data) + (chance(5) ? 500 : 0), 8);
    return ($head . uint(0x18538067) . $size . $data, pick('mkv', 'webm', 'mka', 'mks'));
}

# ---- ASF -----------------------------------------------------------------------------------

sub guid { return pack 'VvvH4H12', map({ hex } (split /-/, $_[0])[0 .. 2]), (split /-/, $_[0])[3, 4] }
sub object { my ($id, $data) = @_; return guid($id) . l64(length($data) + 24 + (chance(1) ? 999 : 0)) . $data }

my @asf_names = ('WM/AlbumTitle', 'WM/Year', 'WM/Genre', 'WM/TrackNumber', 'WM/Picture', 'WM/Picture',
    'WM/EncodingTime', 'WM/Lyrics', 'IsVBR',
    'DeviceManufacturer', 'WMFSDKVersion', 'WM/MediaClassPrimaryID', 'WM/MediaClassSecondaryID', 'WM/MediaIsRepeat',
        'WM/ProviderRating', 'WM/Track',
    'Title', 'Copyright', 'Duration', 'AspectRatioX', 'WM/WMCPDistributorID', 'WM/UniqueFileIdentifier',
        'WM/PartOfSet', 'my tag',
    'WM/SharedUserRating', 'WM/ContentDistributor', 'Peak Value', 'WM/Provider', 'WM/BeatsPerMinute', 'ID3',
        'WM/MediaOriginalBroadcastDateTime',
    'WM/WMRVEncodeTime');

# Name, type and data of a descriptor
sub descriptor {
    my $name = pick(@asf_names);
    my $type = pick(0, 0, 0, 1, 2, 3, 4, 5, 6, 7);
    my $data = ($type == 0 ? utf16le() . "\0\0" : $type == 1 ? random_bytes(7) : $type == 2 ? pick(l32(num(1)), l16(1))
        : $type == 3 ? l32(num(32)) : $type == 4 ? l64(num(60)) : $type == 5 ? l16(num(16)) : random_bytes(16));
    if ($name eq 'WM/Picture') {
        $type = 1;
        $data = pack('CV', num(4), length($jpeg) + (chance(10) ? 999 : 0)) . utf16le('image/jpeg') . "\0\0"
            . utf16le() . "\0\0" . $jpeg;
        $data = substr $data, 0, rnd(length $data) if chance(10);
    }
    return (utf16le("$name\0"), $type, $data);
}

sub asf {
    my $stream = sub {
        my ($type, $data) = @{pick([ 'F8699E40-5B4D-11CF-A8FD-00805F5C442B', wave_format() ],
            [ 'BC19EFC0-5B4D-11CF-A8FD-00805F5C442B',
            l32(640, 480) . "\2" . l16(40) . l32(40, 640, 480) . l16(1, 24) . pick('MJPG', "\0\0\0\0", 'WMV3')
                . l32((0) x 5) ],
            [ '59DACFC0-59E6-11D0-A3AC-00A0C90348F6', random_bytes(8) ])};
        my $correction = pick('20FB5700-5B55-11CF-A8FD-00805F5C442B', 'BFC3CD50-618F-11CF-8BB2-00AA00B4E220',
            '00000000-0000-0000-0000-000000000001');
        return object('B7DC0791-A9B7-11CF-8EE6-00C00C205365', guid($type) . guid($correction) . l64(num(32))
            . l32(length $data, 0)
            . l16(pick(1, 2, 0x8001)) . l32(0) . $data);
    };
    my $description = sub { my @t = map { utf16le() . pick("\0\0", '') } 1 .. 5;
        object('75B22633-668E-11CF-A6D9-00AA0062CE6C', l16(map({ length } @t[0 .. 3]),
            length($t[4]) + (chance(5) ? 50 : 0)) . join '', @t) };
    my $extended = sub { my @list = times(7, sub { my ($name, $type, $data) = descriptor();
            l16(length $name) . $name . l16($type, length($data) + (chance(2) ? 500 : 0)) . $data });
        object('D2D0A440-E307-11D2-97F0-00A0C95EA850', l16(@list + pick(0, 0, 0, 0, 1)) . join '', @list) };
    my $metadata = sub { my @list = times(5, sub { my ($name, $type, $data) = descriptor();
            l16(0, pick(0, 1, 2), length $name, $type) . l32(length($data) + (chance(2) ? 500 : 0)) . $name . $data });
        object(pick('C5F8CBEA-5BAF-4877-8467-AA8C44FA4CCA', '44231C94-9498-49D1-A141-1D134E457054'),
            l16(@list + pick(0, 0, 0, 0, 1)) . join '', @list) };
    my $codecs = sub { my $codec = sub { my ($type, $name, $text) = @_; $_ = utf16le($_)
        . pick("\0\0", '') foreach $name, $text;
            l16($type, length($name) / 2) . $name . l16(length($text) / 2) . $text . l16(2) . random_bytes(2) };
        object('86D15240-311D-11D0-A3A4-00A0C90348F6', random_bytes(16) . l32(pick(2, 2, 2, 9))
            . $codec->(1, 'V', text()) . $codec->(pick(2, 0xffff, 7), text(), 'desc')) };
    my $languages = sub { object('7C4346A9-EFE0-4BFC-B229-393EDE415C85', l16(2) . "\6" . utf16le("en\0") . "\6"
        . utf16le("ja\0")) };
    my $properties = sub { object('14E6A5CB-C672-4332-8399-A96952065B5A', l64(num(40), num(40))
        . l32(map { num(16) } 1 .. 8) . l16(1, 0) . l64(400000) . l16(0, 0)) };
    my $header_extension = sub { my $data = join '', times(4, sub { choose($metadata, $metadata, $languages,
        $properties,
            sub { object('1806D474-CADF-4509-A4BA-9AABCB96AAE8', random_bytes(9)) }) });
        object('5FBF03B5-A92E-11CF-8EE3-00C00C205365', guid('ABD3D211-A9BA-11CF-8EE6-00C00C205365') . l16(6)
            . l32(length $data) . $data) };
    my $file = object('8CABDCA1-A947-11CF-8EE4-00C00C205365', random_bytes(16)
        . l64(num(40), pick(0, 132000000000000000, num(60)), num(32),
        pick(0, 10 ** 8, num(50)), num(40)) . l32(num(16), num(4), num(16), num(16), num(32)));
    my @objects = ($file, $stream->(), times(6, sub { choose($stream, $description, $extended, $extended, $codecs,
        $header_extension,
        sub { object('2211B3FB-BD23-11D2-B4B7-00A0C955FC6E', l32(3) . random_bytes(3) . l32(4) . "DRM\0" . l32(2)
            . "k\0" . l32(3) . 'u:/') },
        sub { object('1EFB1A30-0B62-11D0-A39B-00A0C90348F6', random_bytes(16) . l16(1, 1, 3) . utf16le('URL') . l32(5)
            . l16(0, 3) . utf16le('a/b')) },
        sub { object('D6E229DC-35DA-11D1-9034-00A0C90349BE', random_bytes(9)) },
            sub { object('F487CD01-A951-11CF-8EE6-00C00C205365', l32(0) . l16(1, 0, 5) . random_bytes(24)) },
        sub { object('2211B3FA-BD23-11D2-B4B7-00A0C955FC6E', l32(num(3), 3) . 'abc' . l32(2) . 'cu') },
        sub { object('7BF875CE-468D-11D1-8D82-006097C9A2B2', l16(1, 1) . l32(num(20))) }) }));
    @objects = sort { rnd(2) ? 1 : -1 } @objects if chance(30);
    my $s = object('75B22630-668E-11CF-A6D9-00AA0062CE6C', l32(scalar @objects) . "\1\2" . join '', @objects)
        . object('75B22636-668E-11CF-A6D9-00AA0062CE6C', random_bytes(46));
    $s .= choose(sub { object('33000890-E5B1-11CF-89F4-00A0C90349CB', random_bytes(32)) },
        sub { object('BE7ACFCB-97A9-42E8-9C71-999491E3AFAC', xmp()) },
        sub { random_bytes(9) }) if chance(30);
    return ($s, pick('asf', 'wmv', 'wma'));
}

# ---- Flash ---------------------------------------------------------------------------------

# Value in the Action Message Format
sub amf {
    my $depth = shift || 0;
    my $kind = pick(0, 0, 1, 2, 3, 5, 8, 10, 11, 12, 6, 13, 16);
    my $s = text();
    my $members = sub { join('', map { b16(length) . $_ . amf($depth + 1) } @_)
        . pick("\0\0\x09", "\0\0\x09", "\0\0\x09", '') };
    return "\0" . pack 'd>', pick(0, 1.5, -3.25, 1e10, 25) if $kind == 0;
    return "\1" . pack 'C', num(1) if $kind == 1;
    return "\2" . b16(length $s) . $s if $kind == 2;
    return "\3" . $members->(('a', 'times', 'name')[0 .. rnd(3) - 1]) if $kind == 3 and $depth < 3;
    return "\x08" . b32(2) . $members->('x', 'filepositions') if $kind == 8 and $depth < 3;
    return "\x0a" . b32(2) . amf($depth + 1) . amf($depth + 1) if $kind == 10 and $depth < 3;
    return "\x0b" . pack 'd>s>', pick(1.7e12, 0, 1e20), pick(0, -300, 60) if $kind == 11;
    return "\x0c" . b32(length $s) . $s if $kind == 12;
    return pack 'C', $kind == 6 || $kind == 13 || $kind == 16 ? $kind : 5;
}

sub flash_video {
    my @names = grep { chance(35) } qw(duration width height framerate videocodecid audiocodecid creationdate
        metadatacreator hasVideo stereo keyframes cuePoints my-key audiodatarate canSeekToEnd liveXML xmpdata);
    my $metadata = "\2\0\x0aonMetaData" . pick("\x08" . b32(5), "\3") . join('',
        map { b16(length) . $_ . amf() } @names) . "\0\0\x09";
    my $tag = sub { my ($type, $data) = @_; pack('C', $type) . b24(length $data, num(24)) . "\0\0\0\0" . $data
        . b32(length($data) + 11) };
    my $s = "FLV\1" . pack('C', pick(5, 1, 4, 0)) . b32(9, 0) . $tag->(18, $metadata)
        . $tag->(8, pack('C', num(8)) . random_bytes(3))
        . $tag->(9, pack('C', num(8)) . random_bytes(5));
    my $xmp = xmp();
    $s .= $tag->(18, pick("\2\0\x09onXMPData\x08" . b32(1) . "\0\7liveXML\2" . b16(length $xmp) . "$xmp\0\0\x09",
        "\2\0\x0bonCuePoint\3\0\4name\2\0\1n\0\0\x09", "\2\0\5other\2\0\1x", "\0", '')) if chance(40);
    return ($s, 'flv');
}

sub shockwave {
    my $bits = pick(15, 16, 0, 31);
    my $data = bits_to_bytes(sprintf('%05b', $bits) . join '', map { $bits ? sprintf "%0${bits}b", num($bits)
        : '' } 1 .. 4) . l16(num(16), num(16));
    my $xmp = '<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" '
        . 'xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>a</dc:title></rdf:Description></rdf:RDF>';
    $data .= join '', times(5, sub {
        my ($type, $val) = @{pick([ 69, l32(num(8)) ], [ 77, "$xmp\0" ], [ 9, random_bytes(3) ], [ 1, '' ],
            [ 77, random_bytes(70) ], [ 86, random_bytes(9) ])};
        my $len = length $val;
        return $len < 63 ? l16($type << 6 | $len) . $val : l16($type << 6 | 63) . l32($len) . $val;
    });
    my $kind = pick('F', 'C', 'Z');
    my $version = pack 'C', pick(5, 10, 4, num(8));
    my $size = l32(pick(length($data) + 8, num(32)));
    return ("${kind}WS$version$size" . ($kind eq 'C' ? Compress::Zlib::compress($data) : $data), 'swf');
}

our %formats = (avi => \&avi, wav => \&wav, webp => \&webp, mkv => \&matroska, asf => \&asf, flv => \&flash_video,
    swf => \&shockwave);

1;
