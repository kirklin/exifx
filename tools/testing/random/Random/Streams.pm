# SPDX-License-Identifier: GPL-3.0-or-later
#
# Random transport streams with H.264 video, MISB and other metadata, and MXF, MPEG and DV files.

package Random::Streams;

use strict;
use warnings;
use Random;

# ---- H.264 video ---------------------------------------------------------------------------

# Bits of numbers: with a fixed size, and unsigned and signed Exp-Golomb codes
sub bits { my ($n, $val) = @_; return sprintf "%0${n}b", $val & ((1 << $n) - 1) }
sub ue { my $s = sprintf '%b', $_[0] + 1; return '0' x (length($s) - 1) . $s }
sub se { my $n = shift; return ue($n > 0 ? 2 * $n - 1 : -2 * $n) }

# NAL unit, with bytes that prevent start codes in the data
sub escape { my $s = shift; $s =~ s/\0\0(?=[\0-\x03])/\0\0\x03/g; return $s }

sub hypothetical_decoder {
    my $count = pick(0, 0, 1, 3);
    return ue($count) . bits(8, num(8)) . join('', map { ue(num(16)) . ue(num(8)) . num(1) } 0 .. $count)
        . bits(20, num(20));
}

# Video usability information
sub usability {
    my $s = '';
    my $optional = sub { my $f = shift; my $is_present = num(1); return $is_present . ($is_present ? $f->() : '') };
    $s .= $optional->(sub { my $ratio = pick(1, 2, 14, 255); bits(8, $ratio)
        . ($ratio == 255 ? bits(16, num(16)) . bits(16, num(16)) : '') });
    $s .= $optional->(sub { num(1) });
    $s .= $optional->(sub { bits(4, num(4)) . $optional->(sub { bits(24, num(24)) }) });
    $s .= $optional->(sub { ue(num(2)) . ue(num(2)) });
    $s .= $optional->(sub { bits(32, pick(1001, 0, num(32))) . bits(32, pick(60000, 0, num(32))) . num(1) });
    my ($nal, $vcl) = (num(1), num(1));
    $s .= $nal . ($nal ? hypothetical_decoder() : '') . $vcl . ($vcl ? hypothetical_decoder() : '')
        . ($nal || $vcl ? num(1) : '');
    return $s . num(1) . $optional->(sub { num(1) . join '', map { ue(num(4)) } 1 .. 6 });
}

sub parameter_set {
    my $profile = pick(66, 77, 88, 100, 110, 122, 244, num(8));
    my $s = bits(8, $profile) . bits(8, num(8)) . bits(8, pick(30, 40, 51)) . ue(0);
    if (grep { $_ == $profile } 100, 110, 122, 244, 44, 83, 86, 118, 128) {
        my $chroma = pick(1, 1, 0, 3);
        $s .= ue($chroma) . ($chroma == 3 ? '0' : '') . ue(0) . ue(0) . '00';
    }
    my $order = pick(0, 1, 2);
    $s .= ue(pick(0, 4)) . ue($order);
    $s .= ue(4) if $order == 0;
    $s .= '1' . se(-3) . se(4) . ue(2) . se(1) . se(-1) if $order == 1;
    my $is_frame = num(1);
    $s .= ue(4) . '0' . ue(pick(119, 79, 39, num(10))) . ue(pick(67, 44, 29, num(10))) . $is_frame
        . ($is_frame ? '' : '1') . '1';
    $s .= num(1) ? '1' . ue(0) . ue(num(3)) . ue(0) . ue(pick(4, 2, 0)) : '0';
    $s .= num(1) ? '1' . usability() : '0';
    return "\x67" . escape(bits_to_bytes("${s}1"));
}

# Supplemental information of camcorders
sub camera_data {
    my @tags = grep { chance(15) } 0x13 .. 0x1a, 0x70, 0x71, 0x7f .. 0x88, 0xa0 .. 0xaa, 0xb0 .. 0xd1, 0xe0 .. 0xe8,
        0xee;
    my $data = join '', map {
        my $val = $_ == 0x18 ? pick("\x4a\x20\x24\5", random_bytes(4)) : $_ == 0x19 ? "\6\7\x08\x09" : $_ == 0xe0
            ? pick("\1\3\0\0", "\0\x11\0\0")
            : $_ == 0xb1 ? "N\0\0\0" : $_ == 0xb5 ? "W\0\0\0" : $_ == 0x7f ? b16(num(4), num(8)) : '';
        pack('C', $_) . ($val || pick(random_bytes(4), b16(num(8), pick(1, 10, 100, 0)), b16(num(16), num(16)),
            "\0\0\0\0", 'text'));
    } @tags;
    $data = hex_data('17ee8c60f84d11d98cd60800200c9a66') . 'MDPM' . pack('C', @tags + (chance(5) ? 3 : 0)) . $data;
    $data = substr $data, 0, 17 + rnd(length($data) - 16) if chance(10);
    my $size = length $data;
    return "\6\5" . "\xff" x int($size / 255) . pack('C', $size % 255) . escape($data) . "\x80";
}

sub h264 {
    my @units = ("\x09\x10", parameter_set(), "\x68\xee\x3c\x80", times(6, sub {
        return camera_data() if chance(70);
        return pick("\6\1\1\x20\x80", "\6\0\2ab\6\1c\x80", "\x65" . random_bytes(20), "\x41" . random_bytes(10), "\6",
            "\6\5\x18" . hex_data('dc45e9bde6d948b7962cd820d923eeef') . "x264 - \x80", "\6\xff\xff", "\6\5\x20"
                . random_bytes(10));
    }));
    return join '', map { pick("\0\0\0\1", "\0\0\1") . $_ } @units;
}

# ---- transport streams ---------------------------------------------------------------------

# Packetized elementary stream
sub elementary_stream {
    my ($id, $data) = @_;
    return "\0\0\1" . pack('C', $id) . b16(length $data) . $data if $id == 0xbf;
    my $time = num(32);
    my $head = pack('C', 0x21 | ($time >> 29 & 14)) . b16(($time >> 14 & 0xfffe) | 1, ($time << 1 & 0xfffe) | 1);
    $head = "\x80" . ($head ? "\x80" : "\0") . pack('C', length $head) . $head;
    my $size = length($head) + length $data;
    return "\0\0\1" . pack('C', $id) . b16($size < 65000 && chance(80) ? $size : 0) . $head . $data;
}

# MISB metadata: records with a key and a length
sub misb {
    my @keys = ('060e2b34020b01010e01030101000000') x 4;
    push @keys, '060e2b3402030101434e415644494147', '060e2b34020b01010e01030306000000',
        '060e2b34020b01010e0103030c000000',
        '060e2b34030101010e01030302000000', '060e2b34020b01010e01030199000000';
    my $length = sub { my $n = shift; return $n < 128 ? pack('C', $n) : pick($n < 256 ? "\x81" . pack('C', $n) : (),
        "\x82" . b16($n)) };
    # (a set with an unknown key is only read if there is a 2 or 3 at this place)
    my $start = pick('', '', '', "\1\2ab\2\2cd", "\3\2ab\3\1c");
    my $items = $start . join '', times(12, sub { my $val = random_bytes(pick(0, 1, 1, 2, 2, 4, 4, 8, 3, 9, 130));
        my $id = pick(1 + rnd(50), 1 + rnd(126));
        return ($id < 128 ? pack 'C', $id : "\x81" . pack 'C', $id & 0x7f) . $length->(length $val) . $val });
    return hex_data(pick(@keys)) . $length->(length($items) + (chance(3) ? 5 : 0)) . $items;
}

# Text of a number, which is sometimes damaged
sub number {
    my ($format, $max) = @_;
    my $s = sprintf $format, rnd($max) + rnd(100000) / 100000;
    return chance(3) ? pick('.', "$s.5", substr($s, 0, 1) . 'x', '') : $s;
}

# GPS records of dashcams
sub dashcam {
    my @time = (2000 + rnd(40), 1 + rnd(12), 1 + rnd(28), rnd(24), rnd(60), rnd(60));
    my ($ns, $ew) = (pick('N', 'S'), pick('E', 'W'));
    my $floats = sub { return pack 'f<*', map { chance(3) ? -$_ : $_ } map { rnd($_) + rnd(1000) / 1000 } @_ };
    my $ligo = sub {
        my $text = sprintf('%.4d/%.2d/%.2d %.2d:%.2d:%.2d ', @time) . "$ns:" . pick('', '', '-')
            . number('%.5f', pick(90, 100, 9000))
            . " $ew:" . pick('', '', '-') . number('%.5f', pick(180, 200, 18000)) . ' ' . number('%.2f', 99)
            . pick(' km/h x:-0.000 y:0.990 z:-0.010 A:269.2 H:245.5', ' km/h x:1 y:2 z:3 M:12.5', ' km/h', '');
        return pad("\1\0\0\0" . $text, 132);
    };
    my $header = sub { "LIGOGPSINFO\0" . pick("\0\0\0\1", "\0\0\0\x14", "\0\0\0\5", '') . l32(1) };
    my $nmea = sub {
        my $degrees = pick('::', ':9', '68', '9x') . pick('9', '8', '2') . rnd(9) . '.' . rnd(99999);
        return sprintf('$%sRMC,%.2d%.2d%.2d%s,A,', pick('GP', 'GP', 'GN'), @time[3..5], pick('.00', '', '.'))
            . pick(':9', '68', 'a9', '99') . rnd(9) . rnd(9) . '.' . rnd(99999) . ",$ns,"
                . pick('171', '134', '17a', '999')
            . rnd(9) . rnd(9) . '.' . rnd(99999) . ",$ew," . pick(number('%.3f', 99), '') . ','
                . pick(number('%.2f', 360), '')
            . sprintf(',%.2d%.2d%.2d', $time[2], $time[1], pick(rnd(100), 24, 100)) . ',,,D*7B'
                . pick("\r\n", '', "\0");
    };
    my $sample = sub {
        my $n = shift;
        return '$S' . b16(rnd(9000), num(16), $time[0]) . pack('C4', @time[1..4]) . b16($n * 10) . pack('C', 0)
            . b32(num(32), num(32)) . "\0" x 9;
    };
    return choose(
        sub { $header->() . join('', map { $ligo->() } 0 .. rnd(2)) },
        sub { 'skip' . random_bytes(4) . $header->() . $ligo->() },
        sub { sprintf('Viidure%.4d/%.2d/%.2d %.2d:%.2d:%.2d ', @time) . "$ns:" . (number('%.6f', 90) || 0) . " $ew:"
            . (number('%.6f', 180) || 0)
            . ' ' . (number('%.1f', 99) || 0) . ' km/h 267.38 237.80 10 x:-0.001 y:-0.001 z:-0.001' . "\0" x 8 },
        sub { pick('', "\1\0\xff\0" . random_bytes(160)) . l32(@time[3..5], $time[0] - 2000, @time[1,2]) . "A$ns$ew\0"
            . $floats->(9000, 18000, 100, 360) . l16(1 .. 6) },
        sub { join '', times(5, sub { pick("V00\0" . "\0" x 16, "A$ns$ew\0" . $floats->(9000, 18000, 100, 360))
            . l32(num(32), num(32), num(32)) }) },
        sub { '$GPSINFO,' . pick('0x0004', '0x0001') . sprintf(',%.4d.%.2d.%.2d %.2d:%.2d:%.2d,', @time)
            . number('%.5f', 9000) . ','
            . number('%.5f', 18000) . pick(',8.0,51,153,0,0', ',,,', ',1') . ",\r"
                . pick('', '$GSNRINFO,0.01,0.04,0.25' . "\0\r") . pick('', "\0") },
        sub { '$GSNRINFO,0.01,0.04,0.25' . pick("\r", "\0") },
        sub { $nmea->() . pick('', $nmea->()) },
        sub { '$GSENSORD, ' . join(',', map { rnd(7) } 1 .. 3) . pick(',', ',4', '') },
        sub { "\0" x 32 . l32(@time[3..5]) . "A\0\0\0" . $floats->(90) . "$ns\0\0\0" . $floats->(180) . "$ew\0\0\0"
            . $floats->(100, 360)
            . l32($time[0] - 2000, @time[1,2]) . pick('', random_bytes(9)) },
        sub { my $k = rnd(6); my @n = map { $_ + 10 } 0 .. 5; "\0" x 32
            . join('', map { $sample->($_) } @n[$k .. 5], @n[0 .. $k - 1])
            . pick('', "\0" x 32) . "\xfd\xff\0\0\xff\xff\0\0\1\0" . "\0" x rnd(24) },
        sub { random_bytes(rnd(200)) },
    );
}

sub transport_stream {
    my $has_time = chance(60);
    my (@packets, %counter);
    my $clock = num(20);
    my $packets = sub {
        my ($pid, $data, $is_table, $record) = @_;
        # (one of the dashcams doesn't set the flag for the start)
        my $start = defined $record && $data !~ /^\0\0\x01/ ? 0 : 0x4000;
        $data = "\0$data" if $is_table;
        while (length $data or $start) {
            my $is_clock = $pid == 0x1011 && chance(20);
            my $part = substr $data, 0, $is_clock ? 176 : 184, '';
            my ($free, $control, $field) = (184 - length $part, 1, '');
            if ($free and $is_table) {
                $part .= "\xff" x $free;
            } elsif ($free) {
                $clock += rnd(2000000);
                my ($base, $extension) = (int($clock / 300), $clock % 300);
                $field = $is_clock ? "\x10" . b32($base >> 1) . b16(($base & 1) << 15 | 0x7e00 | $extension) : "\0";
                ($control, $field) = (3, pack('C', $free - 1) . substr $field . "\xff" x 200, 0, $free - 1);
            }
            my $n = $counter{$pid}++ & 15;
            push @packets, ($has_time ? b32(num(30)) : '') . "\x47" . b16($start | $pid)
                . pack('C', $control << 4 | $n) . $field . $part;
            $start = 0;
        }
    };
    my $section = sub { my ($id, $data) = @_; pack('C', $id) . b16(0xb000 | length($data) + 4) . $data . "\0\0\0\0" };
    my @streams = ([ pick(0x1b, 0x1b, 0x02, 0x24, 0x10, 0xea), 0x1011, 0xe0 ],
        [ pick(0x81, 0x0f, 0x03, 0x83, 0x80, 0x06, 0x04, 0x90, 0x84), 0x1100, pick(0xbd, 0xc0, 0xfd) ]);
    push @streams, [ pick(0x06, 0x15, 0x90), 0x1200, pick(0xbf, 0xbd, 0xfc) ] if chance(60);
    push @streams, [ 0x06, 0x0300, pick(0xbd, 0xbf, 0xfc) ] if chance(15);
    my $list = join '', map {
        my $text = pick('', "\5\4HDMV", "\5\4AC-3", "\x81\6" . random_bytes(6), "\x28\4" . random_bytes(4),
            "\5\4KLVA", "\x0a\4eng\0");
        pack('C', $$_[0]) . b16(0xe000 | $$_[1], 0xf000 | length $text) . $text;
    } @streams;
    my $program = pick(1, 1, num(16));
    my $text = pick('', "\5\4HDMV\x88\4\x0f\xff\xfc\xfc");
    $packets->(0, $section->(0, b16(1) . "\xc1\0\0" . pick('', b16(0, 0xe01f)) . b16($program, 0xe100)), 1);
    $packets->(0x100, $section->(2, b16($program) . "\xc1\0\0" . b16(0xf001, 0xf000 | length $text) . $text . $list),
        1);
    $packets->(0x1f, $section->(0x7f, random_bytes(12)), 1) if chance(50);
    foreach (0 .. rnd(4)) {
        foreach my $stream (@streams) {
            my ($type, $pid, $id) = @$stream;
            my $gps = "\$GPRMC,082138,A,5330.6683,N,00641.9749,W,012.5,87.86,050213,002.1,A\r\n";
            my $data = $pid == 0x1011
                ? $type == 0x1b ? h264() : $type == 2 ? "\0\0\1\xb3" . random_bytes(8) . "\0\0\1\xb8"
                    . random_bytes(4) : random_bytes(50)
                : $pid == 0x1100
                ? pick("\x0b\x77" . random_bytes(2) . pack('CCC', pick(0x14, 0x1c, num(8)), 0x40, num(8))
                    . random_bytes(60),
                    "\xff\xf1" . random_bytes(40), random_bytes(40), "\xff\xfb" . random_bytes(40))
                : $pid == 0x0300 ? dashcam() : pick(random_bytes(30), misb(), misb(), $gps . random_bytes(5));
            $packets->($pid, elementary_stream($id, $data));
        }
        # streams of dashcams that aren't in the program map
        foreach my $pid (0x0300, 0x01e4, 0x0e1b, 0x0e1a) {
            my $data = dashcam();
            $packets->($pid, chance(80) ? elementary_stream(0xbf, $data) : pad($data, 184 * pick(1, 2)), 0,
                $data) if chance(15);
        }
    }
    @packets = sort { rnd(2) ? 1 : -1 } @packets if chance(20);
    my $s = join '', @packets;
    $s .= pick(random_bytes(50), "\x47" . random_bytes(100), "\0" x 192) if chance(15);
    return ($s, $has_time ? pick('m2ts', 'mts', 'ts') : pick('ts', 'm2t'));
}

# ---- MXF -----------------------------------------------------------------------------------

# Item with a key and a length, which is written in different ways
sub mxf_item {
    my ($key, $data) = @_;
    my $n = length $data;
    return hex_data($key) . pick($n < 128 ? pack('C', $n) : "\x83" . b24($n), "\x83" . b24($n), "\x84" . b32($n),
        "\x87\0\0\0" . b32($n)) . $data;
}

sub mxf {
    my $time = sub { b16(pick(2024, 0, 1999)) . pack 'C6', pick(5, 0), pick(6, 0), 7, 8, 9, num(8) };
    my $string = sub { utf16be() . pick('', "\0\0") };
    my $id = sub { random_bytes(16) };
    my $ids = sub { my $n = rnd(3); return b32($n, 16) . random_bytes(16 * $n) };
    my $number = sub { my $bits = shift; return sub { b32(num($bits)) } };
    # local tags: ID in the primer pack, and a function for values
    my %tags = (
        0x3b02 => [ '0702011002040000', $time ], 0x3b05 => [ '0301020105000000', sub { b16(num(16)) } ],
            0x3b03 => [ '0601010402010000', $id ],
        0x3b06 => [ '0601010406040000', $ids ], 0x3b08 => [ '0601010401080000', $id ],
            0x3b09 => [ '0102020300000000', $id, 5 ],
        0x3b0a => [ '0102021002010000', $ids, 5 ], 0x3c01 => [ '0520070102010000', $string ],
            0x3c02 => [ '0520070103010000', $string ],
        0x3c03 => [ '0520070104000000', sub { b16(1, 2, 3, 4, pick(0, 1, 2, 3, 4, 5, 9)) } ],
            0x3c04 => [ '0520070105010000', $string ],
        0x3c06 => [ '0702011002030000', $time ], 0x3c08 => [ '0520070106010000', $string ],
        0x4401 => [ '0101151000000000', sub { hex_data('060a2b340101010501010d0013000000') . random_bytes(16) }, 1 ],
        0x4402 => [ '0103030201000000', $string, 1 ], 0x4403 => [ '0601010406050000', $ids ],
            0x4404 => [ '0702011002050000', $time ],
        0x4405 => [ '0702011001030000', $time ], 0x4b01 => [ '0530040500000000',
            sub { b32(pick(25, 30000, 0), pick(1, 1001, 0)) } ],
        0x4b02 => [ '0702010301030000', sub { b64(num(20)) } ], 0x4801 => [ '0107010100000000', $number->(4) ],
            0x4802 => [ '0107010201000000', $string ],
        0x4804 => [ '0104010300000000', $number->(8) ],
        0x0201 => [ '0407010000000000', sub { hex_data('060e2b34040101010103020' . pick(1, 2) . pick('10', '01')
            . '000000') } ],
        0x0202 => [ '0702020101030000', sub { b64(pick(0, 250, ~0, num(40))) } ],
            0x1501 => [ '0702010301050000', sub { b64(num(30)) } ],
        0x1502 => [ '0404010102060000', sub { b16(pick(25, 30, 0)) } ],
            0x1503 => [ '0404010105000000', sub { pack 'C', num(1) }, 1 ],
        0x3203 => [ '0401050202000000', $number->(16), 1 ], 0x3202 => [ '0401050201000000', $number->(16), 1 ],
            0x3001 => [ '0406010100000000', sub { b32(25, 1) }, 1 ],
        0x3004 => [ '0601010401020000', $id ], 0x320e => [ '0401010101000000', sub { b32(16, 9) }, 1 ],
            0x320c => [ '0401030104000000', sub { pack 'C', num(3) }, 1 ],
        0x3d03 => [ '0402030101010000', sub { b32(48000, 1) }, 5 ], 0x3d07 => [ '0402010104000000', $number->(4), 5 ],
            0x3d01 => [ '0402030304000000', $number->(5), 4 ],
        0x3301 => [ '0401050303000000', $number->(5) ], 0x1001 => [ '0601010406090000', $ids ],
            0x1901 => [ '0601010405010000', $ids ], 0x1902 => [ '0601010405020000', $ids ],
        0x9999 => [ 'ffff010100000000', sub { random_bytes(4) } ],
        0x8001 => [ '0701020103030000', sub { pick('493055N', '0493055S', 'abc', '') }, 1 ],
            0x8002 => [ '0701020103050000', sub { pick('1234501W', '0011530E', 'x') }, 1 ],
        0x8003 => [ '0701020103060000', sub { pick('493055N1234501W', '0493055S0011530E', '12N') }, 1 ],
    );
    # kinds of sets
    my @sets = map { "060e2b34025301010d0101010101${_}00" } qw(2f 30 18 23 36 37 3b 0f 11 14 28 47 51 48 44);
    my @known = grep { chance(90) } sort keys %tags;
    my $primer = mxf_item('060e2b34020501010d01020101050100', b32(@known + 1, 18)
        . join('', map { my ($key, undef, $version) = @{$tags{$_}}; b16($_)
            . hex_data(sprintf('060e2b340101010%d', $version || 2) . $key) } @known)
        . b16(0x3c0a) . hex_data('060e2b34010101010101150200000000'));
    my $metadata = join '', map {
        my $data = b16(0x3c0a, 16) . random_bytes(16) . join '', times(10, sub {
            my $tag = pick(sort keys %tags);
            my $val = chance(97) ? $tags{$tag}[1]->() : random_bytes(rnd(20));
            return b16($tag, length($val) + (chance(1) ? 50 : 0)) . $val;
        });
        (mxf_item(pick(@sets), $data), chance(20) ? mxf_item('060e2b34010101010301021001000000', "\0" x rnd(20)) : ());
    } 1 .. 1 + rnd(13);
    my $partition = sub { my ($kind, $size) = @_; mxf_item("060e2b34020501010d01020101${kind}00", b16(1, 2) . b32(1)
        . b64(0, 0, num(30), $size, 0) . b32(0)
        . b64(0) . b32(0) . hex_data('060e2b34040101010d01020101010900') . b32(1, 16)
            . hex_data('060e2b34040101020d01030102046001')) };
    my $size = length "$primer$metadata";
    my $s = $partition->(pick('0204', '0203', '0201'), pick($size, $size, 0, num(16))) . $primer . $metadata;
    $s .= $partition->('0304', 0) if chance(40);
    $s .= mxf_item('060e2b34025301010d01030104010100', random_bytes(40)) if chance(50);
    $s .= mxf_item('060e2b34010201010d01030115010500', random_bytes(50)) if chance(50);
    $s .= $partition->('0404', pick(0, $size)) . (chance(30) ? "$primer$metadata" : '');
    $s .= hex_data('060e2b34020501010d01020101110100') . "\x83" . b24(16) . b32(1) . b64(0) . b32(36) if chance(40);
    return ((chance(25) ? "\0" x rnd(100) : '') . $s, 'mxf');
}

# ---- other formats -------------------------------------------------------------------------

sub mpeg {
    my $s = "\0\0\1\xba\x44\0\4\0\4\1\1\x89\xc3\xf8\0\0\1\xe0" . b16(30) . "\x80\0\0" . random_bytes(3);
    $s .= "\0\0\1\xb3" . b32(num(12) << 20 | num(12) << 8 | num(4) << 4 | num(4), num(32)) if chance(60);
    $s .= "\0\0\1\xc0" . b16(50) . "\x80\0\0\xff" . pick("\xfb", "\xfd", "\xf3", "\xe3")
        . random_bytes(46) if chance(50);
    return ($s . random_bytes(20), pick('mpg', 'vob', 'mpeg'));
}

# DV video: blocks of 80 bytes with subcodes, metadata and audio
sub dv {
    my $is_pal = num(1);
    my $time = sub { pack 'C5', pick(0x62, 0x63, 0xff), pick(0xff, num(8)), pick(5, num(8)), pick(5, num(8)),
        pick(0x24, num(8)) };
    my $data = join '', map {
        my $n = $_ << 4 | 7;
        my $s = pack('C8', 0x1f, $n, 0, ($is_pal ? 0x80 : 0) | 0x3f, pick(0x78, 0x68, 0), 0x78, 0x78, 0x78) . "\xff"
            x 72;
        $s .= pack('C3', 0x3f, $n, $_) . join('', map { "\xff" . pack('C', num(8)) . "\xff" . $time->() } 1 .. 6)
            . "\xff" x 29 foreach 0, 1;
        $s .= pack('C3', 0x5f, $n, $_) . join('', map { pick(pack('C5', pick(0x60, 0x61), map { num(8) } 1 .. 4),
            $time->(), "\xff" x 5) } 1 .. 15) . "\xff" x 2
            foreach 0 .. 2;
        $s . join '', map { pack('C8', 0x7f, $n, 0, pick(0x50, 0x51, 0xff), map { num(8) } 1 .. 4) . "\0" x 72
            . ("\x9f" . "\0" x 79) x 15 } 1 .. 9;
    } 1 .. pick(12, 10);
    return ($data x pick(1, 1, 2), pick('dv', 'dif'));
}

our %formats = (m2ts => \&transport_stream, mxf => \&mxf, mpeg => \&mpeg, dv => \&dv);

1;
