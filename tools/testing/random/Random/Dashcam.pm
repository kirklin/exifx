# SPDX-License-Identifier: GPL-3.0-or-later
#
# Random videos with the positions and sensor data that dashcams, drones and action cameras store:
# "freeGPS " blocks, text, tracks with binary samples, and boxes and trailers of their own.

package Random::Dashcam;

use strict;
use warnings;
use MIME::Base64 qw(encode_base64);
use Random;

sub float { return pack 'f<*', @_ }
sub double { return pack 'd<*', @_ }
sub cipher { my ($key, $s) = @_; return pack 'C*', map { $_ ^ $key } unpack 'C*', $s }
sub box { my ($type, @data) = @_; my $s = join '', @data; return b32(length($s) + 8) . $type . $s }
sub full { my ($type, @data) = @_; return box($type, "\0\0\0\0", @data) }

# ---- values --------------------------------------------------------------------------------

sub north { return pick('N', 'N', 'S') }
sub east { return pick('E', 'E', 'W') }
sub angle { my $max = shift; return pick(0, 45.5, -12.25, $max, $max + 1, rnd($max * 1000) / 1000,
    -rnd($max * 1000) / 1000) }
# Degrees and minutes in one number
sub minutes { my $max = shift;
    return pick(4922.1431, 5.5, 0, -512.25, map { 100 * rnd($max) + rnd(60000) / 1000 } 1 .. 4) }
sub speed { return pick(0, 26.3, 0.5, -1, 1e9, rnd(20000) / 100) }
sub heading { return pick(0, 359.99, 180, 185.5, -20, rnd(36000) / 100) }
sub acceleration { return map { pick(0, 1, -1, 256, -128, rnd(2000) - 1000) } 1 .. 3 }
# Year, month, day, hour, minute and second
sub moment {
    my $year = shift;
    return ($year, 1 + rnd(12), 1 + rnd(28), rnd(24), rnd(60), rnd(60)) if chance(90);
    return ($year, pick(0, 1, 12, 13, 255), pick(0, 31, 32), pick(0, 23, 24, 60), pick(0, 59, 60), pick(59, 60, 99));
}
sub digits { return sprintf '%04d%02d%02d%02d%02d%02d', moment(@_) }

# ---- NMEA sentences ------------------------------------------------------------------------

sub sentence {
    my $s = shift;
    my $sum = 0;
    $sum ^= $_ foreach unpack 'C*', $s;
    return sprintf "\$%s*%.2X\r\n", $s, $sum;
}

sub clock { return sprintf('%02d%02d%02d', rnd(24), rnd(60), rnd(60)) . pick('', '.', '.000', '.5', '.123') }
sub number { my $s = shift; return pick('', '.', '.5', '5.', '0', '000.0', '1.25', sprintf $s, rnd(100000) / 100) }

sub place {
    return pick(',,,', '30.123,N,15.456,W', '1234567.5,S,5.5,E', '5207,N,505,E',
        '1234567890123456760.0,S,9999999999999999960.0,E') if chance(15);
    return sprintf '%02d%02d.%04d,%s,%03d%02d.%05d,%s', rnd(90), rnd(60), rnd(10000), north(), rnd(180), rnd(60),
        rnd(100000), east();
}

sub rmc {
    my ($y, $m, $d) = moment(pick(18, 21, 70, 99, 5));
    my $date = chance(95) ? sprintf('%02d%02d%02d', $d, $m, $y) : pick('', '1', '010120210');
    return join ',', pick('GP', 'GN', 'GP', 'XY', 'gp') . 'RMC', shift || clock(), pick('A', 'A', 'A', '', 'V', 'x'),
        place(), number('%.2f'), number('%.1f'), $date, '', '', 'A';
}

sub gga {
    return join ',', pick('GP', 'GN') . 'GGA', shift || clock(), place(), pick(1, 1, 2, '', 0, 7),
        pick('08', '', '12'), number('%.1f'), pick(number('%.2f'), '-12.5'), pick('M', 'M', ''), '47.0', 'M', '', '';
}

# Several sentences, often with the same time
sub nmea {
    my $time = clock();
    return join '', map { sentence($_) } times(4, sub { choose(\&rmc, sub { rmc($time) }, sub { gga($time) }, \&gga,
        sub { pick('GPGSV,3,1,11,03,03,111,00,04,15', 'GPGSA,A,3,04', 'GPRMC,080951.000,V,,,,,,,190918,,,N',
            'OTHER,5') }) });
}

# ---- text ----------------------------------------------------------------------------------

sub sensors {
    return join ':', map { sprintf pick('%+.3f', '%+.3f', '%+.3f', '%d'), rnd(4000) / 1000 - 2 } 1 .. pick(3, 3, 3, 2);
}

# Date, name, position and acceleration, as 'Azdome', 'EEEkit' and others store them (without the encryption)
sub plain_record {
    my $label = shift;
    my $place = chance(85) ? sprintf('%s%08d%s%09d', north(), rnd(100000000), east(), rnd(1000000000))
        : pick("\0" x 19, 'N4046435xW00704030');
    my $s = "\0\0XKZD\xfe\xfe" . (chance(95) ? digits(2019) : 'no date') . "\x0c" . pad($label, 15) . $place
        . pick('00000007', '00000120', '+0175011', "\0" x 8, '0000x', '+015700')
        . pick('', '+014+002+026+01', '+014+002+026+017-001+100', '0-000-023-003');
    $s = pad($s, 0x101);
    substr($s, 173, 12) = pick('+093-003-005', '-093+003+005', '+1x0') if chance(50);
    substr($s, 0xba, 40) = float(map { angle(2) } 1 .. 10) if chance(30);
    return $s;
}

sub json_fix {
    my %fix = (gpsStatus => pick('"A"', '"A"', '"V"', 5), datetime => '"2021-03-05T12:34:56.000Z"', lat => angle(90),
        lon => angle(180), speed => speed(), bearing => heading(), xAcc => 0.1, yAcc => -0.2,
            zAcc => pick(1, '"x"', 'null'));
    delete $fix{$_} foreach grep { chance(15) } sort keys %fix;
    return '{' . join(',', map { "\"$_\":$fix{$_}" } sort keys %fix) . '}';
}

sub text_sample {
    my $degree = "\xc2\xb0";
    my $angles = sub { join ', ', map { sprintf "%.1f$degree", rnd(3600) / 10 - 180 } 1 .. 3 };
    return choose(\&nmea, \&nmea,
        sub { sprintf '$GPS:%d-%02d-%02d %02d:%02d:%02d-%s%.5f-%s%.5f-S%d$GS:%d,%d,%+d', moment(2022), north(),
            rnd(9000000) / 1e5, east(),
            rnd(18000000) / 1e5, rnd(100), map { rnd(5000) - 2500 } 1 .. 3 },
        sub { sprintf '$G:%d-%02d-%02d %02d:%02d:%02d-%s%.5f-%s%.5f-S%d', moment(2022), north(), rnd(9000000) / 1e5,
            east(), rnd(18000000) / 1e5, rnd(100) },
        sub { '$BEGIN' . pick('', ' some text') . pick('', '$TIME:' . rnd(1000000), '$TIME:x')
            . pick('', '$BEGINGSENSOR:' . sensors()) . pick('$END', '', '$ab') },
        sub { sprintf 'F/%s, SS %s, ISO %d, EV %s, GPS (%.4f, %.4f, %d), D %.2fm, H %.2fm, H.S %.2fm/s, V.S %.2fm/s ',
            pick('2.8', '3.5', 4),
            pick('1000', '206.14', '30'), 100 * (1 + rnd(8)), pick('0', '-0.3', '+1'), angle(180), angle(90), rnd(50),
                rnd(9999) / 100, rnd(9999) / 100 - 50,
            rnd(999) / 100, rnd(999) / 100 - 5 },
        sub { sprintf 'A,%02d%02d%02d,%s,%s,%s,%s,%s;%s', (moment(21))[2, 1, 0], clock(), place(), number('%.1f'),
            pick('331.0M', 'M', '', '-5M'),
            pick('+01.84,-09.80,-00.61', '1,2,3', ',,', 'a,b'), pick("\n", '', ' ', 'x') },
        sub { 'gsensori,' . pick('4,512,-67,-12,100', '', '1') . pick(';', '') . rmc() . '*52..;'
            . pick('  CAR,0,0,0,0.0,0,0,0,0,0,0,0,0', 'CAR,;x', '') },
        sub { my $s = 'X0000.2340Y-000.0720Z0000.9900G0001.0400$' . rmc();
            $s =~ tr/\-I8XQWRVNZOYPUTA0B1C2SJ9K.L,M$D3E4F5G6H7/+-R/; "$s*6F~" },
        sub { "\0\0\0\0" . digits(2022) . "\0\0" . pick(l16(2) . l16(map { rnd(5000) - 2500 } 1 .. 12), l16(200, 1),
            l16(0)) . pick('$X', '', '$GPRMC,1$', nmea()) },
        sub {
            my $s = plain_record(pick('', '119101607085', "Name\0x")) . pick("\0" x 63, '', "\0" x 24);
            substr($s, 2, 4) = "\0" x 4 if chance(60);
            return "\0\0" . substr(cipher(0xaa, $s), 2);
        },
        sub { my $n = pick(5, 250, rnd(256)); "\0" . pack('C*', map { ($_ - $n) & 0xff } unpack 'C*',
            "\t123\t-45\t6 \$" . rmc() . '*12') . "\x0a" },
        sub { 'PNDM' . b32(5) . b16(rnd(200)) . "\0\0" . b32(map { rnd(1 << 32) } 1, 2) },
        sub { sprintf "HOME(%s: %.6f, %s: %.6f)%s\x0aGPS(%s: %.6f, %s: %.6f, %.2fm)\x0a"
            . "HDR ISO:%d SHUTTER:1000 EV:%s F-NUM:1.8\x0aF.PRY (%s), G.PRY (%s)",
            east(), rnd(180), north(), rnd(90), pick('', ' 2023-09-12 10:28:07'), east(), rnd(180), north(), rnd(90),
                rnd(10000), 100 * rnd(9),
            pick('-0.7', '0', ''), $angles->(), $angles->() },
        sub { sprintf 'Lat:%.6f Lon:%.6f Alt:%.1f m Yaw:%.1f Pitch:%d Roll:0.5 GimYaw:1 GimPitch:-90 GimRoll:0',
            angle(90), angle(180), rnd(500), rnd(360), rnd(90) },
        sub { sprintf 'Tue %d-%02d-%02d %02d:%02d:%02d%s', moment(2023), pick(' -0400', '+01:30', '', ' x') },
        sub { pick('plain text', 'plain $ text', "a null\0inside", '', 'a', '$', "\$\$\$\0\$x", 'a:b c: d e:f:g',
            'x' x 300) });
}

# Samples with text, and often its length
sub with_length { my $s = shift; return chance(75) ? b16(length($s) + (chance(3) ? 5 : 0)) . $s : $s }

# ---- "freeGPS " blocks ---------------------------------------------------------------------

my @lucky = ('luckychip gps', map { "customer $_$_ gps" } 'a' .. 't');

# Encrypt the text of a 'lucky' chip (RC4)
sub lucky {
    my ($text, $key) = @_;
    my @text = unpack 'C*', $text;
    my @key = unpack 'C*', $key;
    my @enc = (0 .. 255);
    my ($j, $k) = (0, 0);
    foreach my $i (0 .. 255) {
        $j = ($j + $enc[$i] + $key[$i % @key]) & 0xff;
        @enc[$i, $j] = @enc[$j, $i];
    }
    ($j, $k) = (0, 0);
    foreach (@text) {
        $j = ($j + 1) & 0xff;
        $k = ($k + $enc[$j]) & 0xff;
        @enc[$j, $k] = @enc[$k, $j];
        $_ ^= $enc[($enc[$j] + $enc[$k]) & 0xff];
    }
    return encode_base64(pack('C*', @text), '');
}

# A block with data at some offsets
sub block {
    my ($size, %at) = @_;
    my $data = b32($size) . 'freeGPS ' . l32(0x3f0) . ("\0" x ($size - 16));
    substr($data, $_, length $at{$_}) = $at{$_} foreach sort { $a <=> $b } keys %at;
    return $data;
}

# Encrypted record of a ring buffer
sub ring_record {
    my ($n, $year, $month, $day, $hour, $min, $sec) = @_;
    my $data = pack('CCCC', 1, $n, $n, 0) . l32($year << 9 | $month << 5 | $day, $hour << 12 | $min << 6 | $sec)
        . pack('CCCC', 1, ($hour - 1) & 0xff, $min, $sec) . l32(angle(90) * 1e7) . "\0ATC" . l32(angle(180) * 1e7)
            . "\x00001"
        . l32(rnd(5000)) . l16(rnd(36000) - 18000, 0) . l32(rnd(1000000)) . l16($year)
            . pack('CCCCv', $month, $day, 7, 0, 0x1234);
    my @a = unpack 'C*', $data;
    my ($key1, $key2) = (rnd(256), rnd(256));
    $a[$_] ^= $key1 foreach 0x00 .. 0x14, 0x18 .. 0x1b;
    $a[$_] ^= $key2 foreach 0x1c, 0x20 .. 0x32;
    return pack 'C*', @a;
}

sub ligo_record {
    my $text = l32(7) . sprintf('%d/%02d/%02d %02d:%02d:%02d %s:%s %s:%s %.2f km/h x:-0.000 y:0.990 z:-0.010%s',
        moment(2022), north(), angle(90),
        east(), angle(180), rnd(20000) / 100, pick('', ' A:269.2 H:245.5'));
    return pack 'a132', '####' . l32(length $text) . $text;
}

sub free_gps {
    my $kind = 1 + rnd(20);
    my $ref = north() . east();
    my @date = moment(pick(18, 21, 2019, 2024, 2024));
    my $date = l32(@date[3 .. 5, 0 .. 2]);
    my @acc = acceleration();
    my @fix = (minutes(90), minutes(180), speed(), heading());
    my %at;
    my $size = pick(0x60, 0x90, 0x90, 0xb0, 0xc0, 0x100, 0x140, 0x200);
    if ($kind == 1) {
        ($size, %at) = (0x140, 18 => cipher(0xaa, plain_record(pick('5567GP   ', "ABC\0DEF", '0020051916233600',
            'x  '))));
    } elsif ($kind == 2) {
        ($size, %at) = (0x140, 52 => digits(2018), 68 => l32(@acc), 80 => ' ' . pad(nmea(), 200));
    } elsif ($kind == 3) {
        my $shift = pick(0, 0, 0, 48);
        # (a month that doesn't exist stops ExifTool if the time has to be converted)
        $date[1] = 1 + rnd(12), $date[2] = 1 + rnd(28), $date[3] = rnd(24), $date[4] = rnd(60),
            $date[5] = rnd(60) if $date[0] >= 2000;
        %at = (16 + $shift => l32(@date[3 .. 5, 0 .. 2]), 40 + $shift => "A$ref\0", 44 + $shift => float(@fix),
            60 + $shift => pick("\0" x 12, l16(1 .. 6), l32(@acc)));
        $size += $shift;
    } elsif ($kind == 4) {
        my $key = pick(@lucky, 'other key');
        my @pos = map { sprintf '%.4f', abs $_ } @fix[0, 1];
        @pos = map { lucky($_, $key) } @pos if chance(80);
        $pos[rnd(2)] = pick('5209.0344', 'no number', lucky('x', $key)) if chance(10);
        ($size, %at) = (0x90, 16 => $date, 40 => "A$ref\0", 44 => pack('a20a20', @pos), 0x54 => float(@fix[2, 3]),
            92 => l32(@acc));
    } elsif ($kind == 5) {
        my $pos = pick(16, 48, 80, 116);
        ($size, %at) = ($pos + 0x210, $pos => "LIGOGPSINFO\0\0\0\0" . pick("\x01", "\x00") . l32(num(32)) . join '',
            map { ligo_record() } 1 .. 3);
    } elsif ($kind == 6) {
        %at = (16 => pick('x.xx', '20130325A'), 48 => l32(@date[3 .. 5]), 60 => 'A', 64 => float($fix[0]),
            68 => substr($ref, 0, 1), 72 => float($fix[1]),
            76 => substr($ref, 1), 80 => float(@fix[2, 3]), 88 => l32(@date[0 .. 2], @acc));
    } elsif ($kind == 7) {
        ($size, %at) = (0xd0, 60 => pack 'C*', map { $_ < 240 ? $_ + 16 : $_ } unpack 'C*', '$'
            . pick(rmc(), rmc(), 'GPRMC,145111.200,A,4115.0137,N,04798.4.'));
        $at{60} = '4W`b]S<' . substr($at{60}, 7) if chance(90);
    } elsif ($kind == 8) {
        %at = (48 => $date, 72 => "A$ref\0", 0x50 => double(@fix[0, 1]), 0x60 => float(@fix[2, 3]));
    } elsif ($kind == 9) {
        %at = (12 => l32(0xac), 60 => 'something');
    } elsif ($kind == 10) {
        ($size, %at) = (0x90, 48 => 'horsontech', 64 => "A$ref\0", 68 => l32(@date), 0x5c => float(@fix, 141.7),
            0x70 => l32(@acc));
    } elsif ($kind == 11) {
        my $n = pick(1, 3, 6, 12);
        my @time = moment(2015);
        ($size, %at) = (0x30 + 52 * $n + pick(0, 1, 40), 16 => 'IQS20130306B', 48 => join '',
            map { $time[5] = ($time[5] + pick(1, 1, 1, 2, -5)) % 60;
            ring_record($_, chance(90) ? @time : moment(2016)) } 1 .. $n);
        $size = 48 + 52 * $n + 1 if $size < 82;
    } elsif ($kind == 12) {
        ($size, %at) = (0x90, 48 => l32(@date[3 .. 5]), 60 => 'A', 64 => double($fix[0]), 72 => substr($ref, 0, 1),
            80 => double($fix[1]),
            88 => substr($ref, 1), 96 => double(@fix[2, 3]), 112 => l32(@date[0 .. 2], @acc));
    } elsif ($kind == 13) {
        %at = (16 => join '', map { 'A' . north() . east() . "\0" . float(minutes(90), minutes(180), speed(),
            heading()) . l32(acceleration()) } 1 .. 2);
    } elsif ($kind == 14) {
        %at = (16 => join '', map { "\0" . pack('C7', moment(23), rnd(10)) . 'A' . north() . east() . 'd'
            . l32(0x3f83, rnd(900000000), rnd(1800000000), 991, rnd(200))
            . "\0" x 5 } 1 .. 3);
    } elsif ($kind == 15) {
        ($size, %at) = (pick(0x60, 0x70, 0xc0), 16 => l32(@date[3 .. 5]) . 'A', 32 => double($fix[0]),
            40 => substr($ref, 0, 1), 48 => double($fix[1]),
            56 => substr($ref, 1), 64 => double(@fix[2, 3]), 80 => l32(@date[0 .. 2], @{pick([], \@acc)}));
    } elsif ($kind == 16) {
        %at = (16 => 'IQS_A7_20150417', 48 => $date, 72 => "A$ref\0", 76 => l32(rnd(1800000000) - 900000000,
            rnd(1800000000) - 900000000, rnd(10000)) . float(234567));
    } elsif ($kind == 17) {
        my @pos = chance(30) ? (angle(90), angle(180)) : @fix[0, 1];
        %at = (0 => b32(pick($size, 0x4000)), 48 => $date, 72 => "A$ref\0", 76 => float(@pos, @fix[2, 3]));
        @at{0x70, 0x80, 0xa0} = map { double($_) } $pos[0] + pick(0, 0.0001, 1), $pos[1], 123.25 if $size >= 0xb0
            and chance(50);
    } elsif ($kind == 18) {
        ($size, %at) = (0xd0, 16 => sprintf('normal:%d/%02d/%02d %02d:%02d:%02d ', moment(2024)) . pick('', '| ')
            . join ' ', times(12, sub { pick('N:42.382470', 'S:12.5', 'W:83.389570', 'E:+5', '53.6', '7', 'km/h',
                'x:-0.02', 'y:0.99', 'z:0.10',
                'A:269.2', 'H:245.5', 'Q:-1', 'n:5', 'AB:3', 'X:1.5', 'B:', 'b:2') }));
        $at{16} .= 'N' if length $at{16} < 29;
    } elsif ($kind == 19) {
        %at = (12 => l32(0x1ed), 16 => random_bytes(14) . 'A' . l32(rnd(1800000000) - 900000000, rnd(1800000000))
            . "\1\0\0\1" . l32(rnd(200)) . "\0" x 4 . 'VV');
        $at{16} =~ tr/\n/ /;
    } else {
        %at = (16 => 'x.xx', 48 => join '', map { my @t = moment(pick(2018, 2018, 1999)); '$S'
            . b16(rnd(10000), rnd(65536), $t[0]) . pack('C4n', @t[1 .. 4], 10 * $t[5])
            . "\2" . b32(rnd(1800000000) - 900000000, rnd(3600000000) - 1800000000) . "\x10" . "\0" x 8 } 1, 2);
    }
    my $data = block($size, %at);
    # (some kinds stop ExifTool if a part is missing)
    $data = substr $data, 0, 82 + rnd(60) if chance(10) and $kind != 6 and $kind != 10;
    substr($data, 16 + rnd(length($data) - 16), 1) = random_bytes(1) if chance(5);
    return $data;
}


# ---- samples of a track --------------------------------------------------------------------

sub kingslim {
    my @date = moment(2021);
    my $s = l32(@date[3 .. 5, 0 .. 2]) . 'A' . north() . east() . pick('1', "\0")
        . float(minutes(90), -8142.5, speed(), heading(), -0.41, 0.0039, 0.168);
    return pad($s, 76) . '&&&&' . "LIGOGPSINFO\0\0\0\0\1" . l32(1) . join '', times(3, \&ligo_record);
}

sub vantrue {
    my @date = moment(2021);
    my $s = "FMAS\0\0\0\0" . "\0" x 72 . 'SAMM' . l32(1, 0, 0) . l16($date[0]) . pack('C5', @date[1 .. 5]) . "\0"
        . l32(2) . float(-1.08, -0.069, -0.0107) . pick('A', 'A', 'V')
        . east() . north() . 'Q' . pack('CCCvCCvvv', rnd(180), rnd(60), 1, rnd(6000), rnd(90), rnd(60), rnd(6000),
            rnd(200), rnd(360));
    return pad($s, pick(180, 160, 159));
}

sub wolfbox {
    my @date = moment(2024);
    my $value = sub { my ($max, $scale) = @_; return l64(rnd($max * $scale), chance(5) ? 0 : $scale) };
    my $s = random_bytes(0x48) . $value->(20000, 100) . $value->(360, 1) . l32(@date[2, 1, 0]) . "\0" x 20
        . pad(pick('0' x 16 . 'HYTH', 'https://www.redtiger'), 24)
        . l32(@date[3 .. 5]) . "\0" x 4 . $value->(9000, 100000) . $value->(18000, 100000) . l64(1, 8)
            . $value->(3000, 10) . l64(10, 77);
    return substr $s, 0, pick(1000, 1000, 1000, 0xf8, 0xf0);
}

sub motion {
    my ($type) = pick(0 .. 7, 6, 5, 9);
    return l16(rnd(3), $type) . ($type == 1 ? l32(num(32), num(32)) : $type == 5
        ? double(angle(90), angle(180), rnd(9000)) : $type == 6
        ? double(pick(1278281701.25, 4000000000.5, 0, -1)) . l32(rnd(4)) . double(angle(90), angle(180))
            . float(map { angle(100) } 1 .. 7) : float(map { angle(4) } 1 .. 3));
}

# Kinds of samples: handler, format, and function for a sample
my @kinds = (
    [ 'text', 'text', sub { with_length(text_sample()) } ], [ 'text', 'text', sub { with_length(nmea()) } ],
        [ 'sbtl', 'tx3g', sub { with_length(text_sample()) } ],
    [ 'text', 'text', \&text_sample ], [ 'data', 'gpmd', sub { choose(\&kingslim, \&vantrue, \&wolfbox,
        sub { text_sample() }) } ],
    [ 'meta', 'gpmd', sub { choose(\&kingslim, \&vantrue, \&wolfbox, sub { "\0\0"
        . substr cipher(0xaa, plain_record('Rove')), 2 }) } ],
    [ 'camm', 'camm', sub { join '', motion(), times(3, \&motion) } ], [ 'meta', 'camm',
        sub { pick('', 'X0000.1000Y0000.2000Z-000.3000G0001.0400', 'X0Y0Z0G0.5', 'Xother') . nmea() } ],
    [ 'data', 'RVMI', sub { pick('gReV' . l32(rnd(90000000), rnd(180000000), 0) . l16(rnd(2000), rnd(360)), 'sReV'
        . l16(acceleration()), 'tReV12345678', 'gReV' . l32(1)) } ],
    [ 'meta', 'ssmd', sub { choose(sub { double(minutes(90), minutes(180)) . l32(0) . l16(rnd(200))
        . pack('C6', moment(23)) . "\xff\1\1\0" }, sub { double(4294967295, 0) . "\0" x 16 },
        sub { float(map { angle(2) } 1 .. 3) }, sub { $jpeg }, sub { random_bytes(rnd(40)) }) } ],
    [ 'text', 'text', sub { free_gps() } ], [ 'meta', 'mebx', \&mebx, \&mebx_keys ],
        [ 'meta', 'mebx', \&mebx, \&mebx_keys ],
    [ 'ctbx', 'marl', \&marlin, \&marlin_box ],
);

# Metadata with IDs that the description of the samples explains
my @formats = (1, 23, 24, 65, 66, 67, 70, 74 .. 80, 0, 13, 99);
my @keys = ('com.apple.quicktime.detected-face', 'com.apple.quicktime.still-image-time',
    'com.apple.quicktime.live-photo-info', 'com.apple.quicktime.', 'some-key.with_name', 'other key', 'a--b..c',
    'com.apple.quicktime.detected-face.bounds', '0', '');
sub mebx { return join '', times(5, sub { my $s = random_bytes(4 * rnd(6)) . pick('', '', 'xy');
    b32(length($s) + 8 + (chance(3) ? pick(-8, 5, 1000) : 0), 1 + rnd(5)) . $s }) }

sub mebx_keys {
    return box('keys', map {
        my $id = $_;
        my @entry = (box('keyd', pick('mdta', 'mdta', 'fiel', 'xxxx'), pick(@keys)),
            box('dtyp', pick(b32(0, pick(@formats)), b32(0, pick(@formats)), b32(1) . 'com.apple.x', b32(0),
            b32(7, 1), 'ab')));
        push @entry, box('loca', "\0\0\0\0en_US\0") if chance(20);
        @entry = reverse @entry if chance(10);
        shift @entry if chance(5);
        my $s = join '', @entry;
        b32(length($s) + 8 + (chance(3) ? 100 : 0), $id) . $s;
    } 1 .. 1 + rnd(5)) . pick('', '', 'xx');
}

# Values of channels of a GM car, which have a list of their own in the file
sub marlin {
    my $full = sub { b32(pick(0xc0, 0xc0, 0xd0) << 24 | pick(1 .. 5, 1 .. 5, 9, 0), num(32), 0, rnd(100000000)) };
    # (the first byte has the difference to the number of the previous channel)
    my $difference = sub {
        my $first = pick(0x40, 0x41, 0x41, 0x7f, 0x7e, 0x42, 0x76, 0x5e);
        return b32($first << 24 | pick(1, 5, 0xffffff, rnd(1 << 24)), rnd(1000000));
    };
    my $other = sub { pick("\xff" x 8, "\0" x 8, "\x80" x 8, "\xff\xff") };
    return join '', times(8, sub { choose(($full) x 4, ($difference) x 5, chance(50) ? $other : $difference) });
}

sub channel {
    my $n = shift;
    my $degree = "\xc2\xb0";
    my ($name, $units) = @{pick([ 'Speed', 'kph' ], [ 'RPM', 'rpm' ], [ 'Latitude', $degree ],
        [ 'Longitude', $degree ], [ 'Heading', $degree ], [ 'Gear', '' ], [ 'Coolant Temp', "${degree}C" ],
        [ 'Fuel Level', '%' ], [ 'Oil Pressure', 'kPa' ], [ 'Odd "name"', 'x$y("a")' ], [ 'YawRate', "$degree/sec" ],
            [ 'Distance', 'km' ], [ 'Travel', 'mm' ], [ 'Fuel Capacity', 'ltr' ],
        [ 'LateralAcceleration', 'G' ], [ '', "\xb0" ], [ 'Speed', 'km/h' ], [ 'Altitude', 'm' ])};
    return pack 'NNNa64NQ>l>l>d>d>d>d>a64a64', $n | pick(0, 0x10000000), rnd(5), rnd(9), $units, rnd(8),
        rnd(100000000), rnd(200) - 100, rnd(1000) - 100, -100, 100,
        pick(1, 0.01, 0.5, 0, 1e-7), pick(0, 0, -40, 273.15), $name, "$name channel";
}

sub marlin_box {
    my $list = box('mrld', map { channel($_) } chance(5) ? 0 : 1, times(5, sub { 1 + rnd(6) }));
    my @values = ('strs', pad('text', 64), 'lang', pad('en', 64), 'strl', pad('long text', 256), 'time',
        pad('12:34:56', 32), 'date', pad('2024/01/02', 32), 'tmzn', pad('EST', 32),
        'tstm', b64(num(40)), 'focc', 'abcd', "kvp\0", pad('key', 64) . pad('value', 256));
    my $info = join '', times(6, sub { my $i = 2 * rnd(@values / 2); pick('ltim', 'date', 'time', 'ldat', 'tstm',
        'tstm', 'zone', 'lang', 'unit', 'xxxx') . $values[$i] . $values[$i + 1] });
    $info = substr $info, 0, rnd(1 + length $info) if chance(10);
    my @boxes = (box('mrlh', b16(1, rnd(5))), box('mrlv', $info), $list);
    return join '', chance(90) ? @boxes : pick(@boxes);
}

# ---- boxes of cameras ----------------------------------------------------------------------

sub blackvue_log {
    my $time = 1609459200000;
    return join '', times(8, sub { $time += pick(0, 0, 1000); my $clock = clock();
        map { (chance(80) ? "[$time]" : '') . sentence($_) } chance(50) ? (rmc($clock), gga($clock))
        : choose(\&rmc, \&gga) });
}

sub denver_log {
    return join "\n", times(5, sub { sprintf '%s[%d][%s][%08d][%s][%09d][%s][%s][%s][%s]%s', substr(digits(2021), 2),
        pick(1, 1, 1, 0), north(), rnd(100000000), east(), rnd(1000000000),
        pick('+00152', '', '+', '-7'), pick('100', ''), pick('00140', ''), pick('C000000', '0012', 'C', ''),
            pick('+000+100-020', '+001', '') }), '';
}

sub kenwood_box {
    return 'VIDEO' . 'U' x 22 . join '', times(5, sub { "\xfe\xfe" . pick(digits(2023) . '.' . digits(2023) . '.',
        digits(2023) . '.x', 'x', digits(2023) . 'x' . digits(2023) . 'x')
        . sprintf('%s%08d%s%09d', north(), rnd(90000000), east(), rnd(180000000))
            . pick('+0058000', '-005800', '', 'x', '+005') . pick('+006+009+004+002+009+005', '+006+009+0', '',
            '+1-2+3') });
}

sub tomtom_record {
    my $type = pick(0, 1, 2, 3, 5, 5, 5, 0xff, 0xff);
    $type = pick(4, 77) if chance(3);
    my $data = $type == 1 ? l32(98000) : $type == 5 ? double(1551772378.999 + rnd(100)) . l32(3)
        . double(speed(), 242, angle(90), angle(180), 0, heading(), 13.34, 17.218, 17.218) . l16((0) x 8)
        : $type == 0xff ? l32(pick(0, 100, 200, 9999)) : l32(acceleration());
    return pack('C', $type) . $data;
}

sub fly_record {
    my $type = pick(1, 2, 3, 5, 5, 6, 250, 9);
    return pack('CC', $type, rnd(17)) . b64(pick(1000000, 2000000, num(40)))
        . pad($type == 5 ? pack('f>3n3', angle(90), angle(180), 100.5, rnd(2000), rnd(36000), 981)
        : pack('f>3', map { angle(9) } 1 .. 3), 22);
}

# Boxes with timed metadata, or for the metadata of a camera
sub camera_box {
    return choose(
        sub { box('gps0', chance(80) ? join('', map { double(minutes(90), minutes(180)) . l32(rnd(3000) - 100)
            . l16(rnd(200)) . pack('C6', moment(23)) . pack('C4', rnd(180), 1, 1, 0) } 1 .. rnd(4))
            . pick('', '', 'xyz') : join '', map { my $s = "\0\0\xf2\xe1\xf0\xeeTT"
                . substr cipher(0xaa, plain_record('Lamax')), 8; pad($s, 311, "\xaa") } 1 .. 1 + rnd(4)) },
        sub { box('gsen', pack('c*', map { rnd(256) - 128 } 1 .. rnd(12))) },
        sub { box('free', box('sttm', b32(374, 3161170688)), box('3gf ', join '',
            times(4, sub { b32(pick(rnd(100000), rnd(100000), 0xffffffff)) . b16(acceleration()) })),
            box('gps ', blackvue_log(), "\0\0"), box('ptnm', "\0\0\0\0name\0")) },
        sub { box('free', box('gps ', pick(blackvue_log(), denver_log(), nmea()))) },
            sub { box('udat', pick(blackvue_log(), denver_log(), nmea(), 'nothing'), pick("\0\0", '')) },
        sub { my $s = encode_base64('{"cameraModel":' . pick('"NBDVR622GW"', '""', '[1]') . ',"gpsData":['
            . join(',', times(4, \&json_fix), pick('5', '"x"', '{}')) . ']}', ''); box('gdat', $s) },
        sub { box('nbmt', pick("\0\0\0\0" . digits(2022) . "\0\0" . l16(1) . l16(map { rnd(5000) - 2500 } 1 .. 6)
            . "\0", ''), nmea(), pick('$OTHER,5', '')) },
        sub { box('udta', kenwood_box()) },
        sub { box('GPS ', join('', times(4, sub { l32(1, 1, rnd(100), rnd(20000)) . north() . l32(rnd(9000000))
            . east() . l32(rnd(18000000)) . "\0" x 10 })), pick("\0" x 40, '')) },
        sub { box('uuid', hex_data('9b630f8d637440ec8204bc5ff5091728'), "\0" x 17,
            times(4, sub { b32(pick(3345678901, num(32))) . b16(rnd(100)) . "\0" x 6
            . pick(b32(num(32), num(32)), b32(1 << 31, 1 << 31), b32(1 << 31, 5)) }), 'rest') },
        sub { box('uuid', hex_data('efe1589abb7749ef809527759eb1dc6f'), times(7, \&fly_record), 'rest') },
        sub { box('moov', box('udta', box('TTMD', box('TTAD', 'x' x 76, pick('', '', 'abc'), pack('CV', 0xff, 0),
            times(12, \&tomtom_record), pick('', 'xx'))))) },
        sub { box('uuid', hex_data('00112233445566778899aabbccddeeff'), random_bytes(20)) },
            sub { box('inst', insta360()) });
}

# ---- trailers ------------------------------------------------------------------------------

sub insta360 {
    my @records = times(8, sub { choose(
        sub { [ 0x200, pick($jpeg, "\0\0\1\x34xyz") ] },
        sub { my $s = l32(1, 0) . "\1" . "\0" x 7 . l32(4, 3) . "\0" x 16 . 'abcdefghijkl';
            substr($s, 4, 4) = l32(length($s) + (chance(10) ? 1 : 0)); [ 0x200, $s ] },
        sub { [ 0x300, join '', map { l64(199000000 + $_ * 1000) . l16(map { rnd(65536) } 1 .. 6) } 1 .. pick(1, 3,
            14) ] },
        sub { [ 0x300, join '', map { l64(194000 + $_ * 1000) . double(map { angle(1) } 1 .. 6) } 1 .. pick(1, 3,
            5) ] },
        sub { [ 0x400, join '', map { l64(1000 + $_) . double(rnd(100) / 1000) } 1 .. rnd(4) ] },
            sub { [ 0x600, l64(map { rnd(10000) } 1 .. rnd(4)) ] },
        sub { [ 0x700, join('', times(5, sub { l32(1551772378 + rnd(9), 5) . l16(pick(0, 0, 7, 250, 120))
            . pick('A', 'A', 'A', 'V') . double(abs angle(90)) . pick('N', 'S', 'N', 'S', ' ')
            . double(abs angle(180)) . pick('E', 'W', 'O', 'E', 'X') . double(speed(), heading(), rnd(9000)) }))
                . pick('', '', 'rest') ] },
        sub { [ 0x101, join '', map { my $s = pick('IAE1234567', 'Insta360 ONE X', 'v1.17.16_build1',
            '2_1000_1520_1520', ''); pack('CC', $_, length($s) + (chance(5) ? 50 : 0)) . $s } 0x0a, 0x12, 0x1a,
            0x2a ] },
        sub { [ pick(0x900, 0xa00, 0x400, 0x600, 0x300), random_bytes(rnd(60)) ] }) });
    if (chance(20)) {
        my $pos = 0;
        push @records, [ 0, join '', "\0" x pick(10, 10, 0), map { my $p = $pos; $pos += length($$_[1]) + 6;
            chance(90) ? l16($$_[0]) . l32(length $$_[1], $p) : l16(0x300) . l32(5, 100000) } @records ];
    }
    my $data = join '', map { $$_[1] . l16($$_[0]) . l32(length $$_[1]) } @records;
    # (the footer of the last record is a part of the end)
    return $data . "\0" x 32 . l32((length $data) + 72 + (chance(5) ? pick(-20, 5, 100000) : 0), 3)
        . '8db42d694ccc418790edff439fe026bf';
}

sub riff_chunk { my ($id, @data) = @_; my $s = join '', @data; return pad($id, 4) . l32(length $s) . $s }

sub trailer {
    return choose(\&insta360, \&insta360,
        sub { join('', times(6, sub { choose(
            sub { riff_chunk('gps0', times(4, sub { pick('AITG', 'AITG', 'AITG', 'xxxx')
                . double(map { abs } minutes(90), minutes(180)) . "\xff\xff\0\0" . l16(rnd(200))
                . pack('C6', moment(119))
                . pack('C4', rnd(180), rnd(3), rnd(3), 64) . l32(rnd(10000)) }), pick('', 'x', 'x' x 40)) },
            sub { riff_chunk('gsen', times(4, sub { pick('AITS', 'AITS', 'AITS', 'xxxx')
                . pack('c3', map { rnd(256) - 128 } 1 .. 3) . "\xff" . l32(rnd(10000)) }), pick('', 'x', 'x' x 12)) },
            sub { riff_chunk(pick('gpsa', 'gsea', 'ab'), random_bytes(20)) }) }))
                . pick('', "\0" x 20, 'gsen' . l32(1000), 'x+yz' . "\0" x 4) },
        sub { 'C' x pick(22, 22, 14) . join '', times(4, sub { 'GPSDATA--' . digits(2024) . join '',
            map { pad($_, 14, '0') } pick('N', 'S', '') . '50.61238606', pick('E', 'W', '') . '8.702718098',
            pick('33.0', 'x', '-1.5'), '.0', '0.0199', '-0.0900', pick('-0.1400', 'x') }),
                pick('', 'x' x 200, 'GPSDATA--none') },
        sub { my $s = "LIGOGPSINFO\0\0\0\0\1" . l32(1) . join '', times(4, \&ligo_record); $s = b32(length($s) + 16)
            . 'skip' . $s; $s . '&&&&' . b32(length($s) + 8) });
}

# ---- files ---------------------------------------------------------------------------------

my $ftyp = box('ftyp', 'isom', b32(0x200), 'isomiso2avc1mp41');
my $secs = 3345678901;      # (creation time: 2010-01-06 21:15:01)

sub movie_header {
    return full('mvhd', b32($secs, $secs + 100, chance(3) ? 0 : 1000, pick(20000, 60500)), b32(0x10000), b16(0x100),
        "\0" x 10, b32(0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000), "\0" x 24, b32(5));
}

# Track with samples, each in a chunk of its own
sub track {
    my ($media, $kind) = @_;
    my ($handler, $format, $sample, $description) = @$kind;
    my (@offsets, @sizes);
    foreach (1 .. pick(1, 2, 3, 5, 8)) {
        my $s = $sample->();
        push @offsets, length($ftyp) + 8 + length $$media;
        push @sizes, length $s;
        $$media .= $s;
    }
    my $n = @sizes;
    my $size_table = chance(90) ? full('stsz', b32(0, $n, @sizes)) : full('stz2', b32(16, $n),
        b16(map { $_ & 0xffff } @sizes));
    my $offset_table = chance(90) ? full('stco', b32($n, @offsets)) : full('co64', b32($n), map { b64($_) } @offsets);
    if (chance(3)) {
        # (ExifTool stops with an error if they are shorter than this)
        my $table = pick(\$size_table, \$offset_table);
        $$table = b32(pick(16, 20)) . substr($$table . "\0" x 8, 4);
        $$table = substr $$table, 0, unpack('N', $$table);
    }
    return box('trak', full('tkhd', b32($secs, $secs, 1, 0, 1000), "\0" x 16,
        b32(0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000), "\0" x 8),
        box('mdia', full('mdhd', b32($secs, $secs, 1000, 1000 * $n), b16(0x55c4, 0)),
            full('hdlr', 'mhlr', $handler, "\0" x 12, 'Test', "\0"),
            box('minf', full('nmhd'), box('stbl', full('stsd', b32(1), box($format, "\0" x 6, b16(1), $description
                ? $description->() : "\0" x 30)), full('stts', b32(1, $n, pick(1000, 333, 0))),
                full('stsc', b32(1, 1, 1, 1)), $size_table, $offset_table))));
}

# Files with "freeGPS " blocks, in the box 'gps ' or only in the media data
sub free_gps_file {
    my ($media, @list) = ('');
    my $scan = chance(30);
    foreach (1 .. pick(1, 1, 2, 3, 5)) {
        my $block = free_gps();
        if ($scan) {
            # (only blocks with a size of a multiple of 256 are found)
            my $size = length($block) + -length($block) % 0x100;
            $block = b32($size) . substr($block, 4) . "\0" x ($size - length $block) if chance(95);
            $media .= pick('', 'x' x rnd(5000), "\0" x (-(length($media) + 40) % 0x8000));
        }
        push @list, length($ftyp) + 8 + length $media, length $block;
        $media .= $block;
    }
    $media .= pick("\0", 'y') x (0x8000 + rnd(100)) if $scan;
    my $kodak = chance(10) ? box('frea', box('tima', b32(20)), box('ver ', '3.01.054')) : '';
    return ($ftyp . box('mdat', $media) . $kodak . box('moov', movie_header(), $scan ? ''
        : box('gps ', b32(0x101, @list / 2, @list))), pick('mp4', 'mov'));
}

# XMP in front of the tracks: its date is used instead of the date of the movie
sub xmp_date {
    my $date = pick('2024-01-02T03:04:05', '2024-01-02T03:04:05+02:00', '1700000000', 'abc', '2024', '0', '');
    return box('udta', box('XMP_', '<x:xmpmeta xmlns:x="adobe:ns:meta/">'
        . '<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description'
        . qq( xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:CreateDate="$date"/></rdf:RDF></x:xmpmeta>)));
}

sub samples_file {
    my $media = '';
    my @tracks = map { track(\$media, pick(@kinds)) } 1 .. pick(1, 1, 1, 2, 3);
    unshift @tracks, xmp_date() if chance(10);
    return ($ftyp . box('mdat', $media) . box('moov', movie_header(), @tracks), 'mp4');
}

sub marlin_file {
    my $media = '';
    my $track = track(\$media, [ 'ctbx', 'marl', \&marlin, \&marlin_box ]);
    return ($ftyp . box('mdat', $media) . box('moov', movie_header(), $track), 'mp4');
}

sub boxes_file {
    if (chance(80)) {
        my $header = box('moov', movie_header(), times(3, \&camera_box));
        return ($ftyp . box('mdat', '') . $header . join('', times(4, \&camera_box)) . (chance(40) ? trailer() : ''),
            pick('mp4', 'mov'));
    }
    return (photo() . insta360(), 'insp');
}

# ---- phones --------------------------------------------------------------------------------

sub photo { return "\xff\xd8" . join('', @_) . "\xff\xda\0\x08\1\1\0\0\x3f\0" . 'data' . "\xff\xd9" }
sub video { return b32(24) . 'ftyp' . pick('mp42', 'isom', 'qt  ') . "\0\0\0\0mp42isom" . box('mdat', 'x' x rnd(40)) }

# Trailers that phones write after a photo
sub phone {
    my @parts = ($jpeg, video(), 'other data' x 3);
    return choose(
        sub {
            my $json = 'vivo{"name":' . pick('"x"', '1', '{"a":[1,2]}', '"') . '}' . pick("\0", "\0", '');
            my $image = 'streamdata' . photo() . 'stream' . pick('info', 'coun', 'x');
            return photo() . pick('', 'junk') . pick('', $image, 'streamdata') . pick('', $json) . pick('', 'abc')
                . "\xff\xff\xff\xff\x1b*9HWfu\x84\x93\xa2\xb1";
        },
        sub {
            my @items = times(5, sub { [ pick('watermark.device', 'private.emptyspace', 'other.name', ''),
                pick("\1\2\3\4\5CPH2449\0", "\0\0\1\0", $jpeg, 'text') ] });
            my ($data, $offset, @json) = (join('', map { $$_[1] } @items), 0);
            $offset += length $$_[1], push @json, [ $$_[0], length $$_[1], $offset ] foreach reverse @items;
            my @list = map {
                my ($name, $len, $off) = @$_;
                $len = pick('"4x"', '"abc"', 'null', '""', -1, 0, 1000, '"5"', '" 3"', '1.5', '[]') if chance(10);
                $off = pick('"9x"', '"abc"', 'null', '""', -1, 0, 1000, '"5"', '1.5') if chance(10);
                "{\"name\":\"$name\",\"length\":$len,\"offset\":$off,\"version\":1}";
            } @json;
            my $json = chance(95) ? '[' . join(',', @list) . ']' : pick('{"a":1}', '[', '', 'text');
            $json .= "\0" if chance(80);
            return photo() . pick('', 'junk') . $data . $json . 'jxrs' . l32(length($json) + 8);
        },
        sub {
            my @items = map { my $data = pick(@parts); [ pick('GainMap', 'MotionPhoto', 'some name', 'x-y_z'),
                $data =~ /^\xff\xd8/ ? 'image/jpeg' : $data =~ /^....ftyp/s ? 'video/mp4' : 'text/plain',
                length $data, $data ] } 1 .. pick(1, 1, 2, 3);
            my @list = ([ 'Primary', 'image/jpeg', chance(50) ? 0 : undef ], @items);
            my $data = join '', map { $$_[3] . (chance(10) ? 'pad' : '') } @items;
            my $padding = chance(30);
            my $xml = join '', map {
                my ($tag, $mime, $len) = @$_;
                my $attr = '';
                $len = pick('4x', 'abc', '', ' 5', '-3', '1e2', 100000, '1.5', '0') if defined $len and chance(8);
                $attr .= " Item:Length=\"$len\"" if defined $len;
                $attr .= ' Item:Padding="' . pick(0, 0, 3, 'x', '') . '"' if $padding;
                "<rdf:li rdf:parseType=\"Resource\"><Container:Item Item:Semantic=\"$tag\" Item:Mime=\""
                    . (chance(3) ? '' : $mime) . "\"$attr/></rdf:li>";
            } @list;
            my $xmp = '<x:xmpmeta xmlns:x="adobe:ns:meta/">'
                . '<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about=""'
                . ' xmlns:Container="http://ns.google.com/photos/1.0/container/"'
                . ' xmlns:Item="http://ns.google.com/photos/1.0/container/item/">'
                . "<Container:Directory><rdf:Seq>$xml</rdf:Seq></Container:Directory>"
                . '</rdf:Description></rdf:RDF></x:xmpmeta>';
            my $segment = "http://ns.adobe.com/xap/1.0/\0$xmp";
            return photo("\xff\xe1", b16(length($segment) + 2), $segment) . pick('', '', 'junk' x 5) . $data;
        }), 'jpg';
}

# ---- Kandao --------------------------------------------------------------------------------

my %kandao_size = (CHAR => 1, BOOL => 1, U8 => 1, U16 => 2, U32 => 4, U64 => 8, S8 => 1, S16 => 2, S32 => 4, S64 => 8,
    FLOAT => 4, DOUBLE => 8);

sub kandao_values {
    my $n = 1 + rnd(8);
    my $records = sub { my ($name, $size) = @_; pad($name, 32) . pad('U8', 8)
        . l32($size * pick(0, 1, 2, 3) + pick(0, 0, 16)) };
    my $s = join '', map {
        my $format = pick(sort keys %kandao_size);
        $format = pick('XYZ', '') if chance(3);
        my $name = pick('SN', 'SW_VER', 'PRODUCT', 'CPU_TEMP', 'PTS_UNIT', 'TOTAL_TIME_MS', 'PTS', 'IMU', 'GPS',
            'GPS', 'GPSX', 'EXP', 'FRAME_ISP', 'VIDEO_CAPTIME', 'GPS_CAPTIME', 'LENS_INDEX',
            'VIDEO_BITRATE', 'Some_name', 'unknown_x', '1', '', 'ISP', 'YAW');
        my ($count, $data) = (pick(0, 1, 1, 1, 2, 5, 40, 120));
        if ($name =~ /^(IMU|GPSX?|FRAME_ISP)$/) {
            $data = $name eq 'GPS' ? pick("\xff" x 4, '') : '';
            $data .= $name eq 'IMU' ? l64(rnd(1 << 40)) . l16(map { rnd(65536) } 1 .. 6) : $name eq 'FRAME_ISP'
                ? l32(rnd(100000)) . float(1.5, 0.25)
                : l32(rnd(100000)) . ($name eq 'GPSX' ? l64(1640995200000 + rnd(1 << 40)) : '')
                    . double(angle(90), angle(180)) . ($name eq 'GPSX' || length $data ? double(rnd(9000)) : '')
                foreach 1 .. pick(1, 2, 3, 0);
            ($format, $count) = ('U8', length $data);
        }
        $data = $format eq 'CHAR' ? pad(pick(text(), '2024-05-06 12:34:56'), $count)
            : random_bytes($count * ($kandao_size{$format} || 1)) unless defined $data;
        pad($name, 32) . pad($format, 8) . l32($count) . $data;
    } 1 .. $n;
    return l32($n + (chance(5) ? 1 : 0)) . $s;
}

sub kandao {
    return (kandao_values(), 'kvar') if chance(50);
    return ($ftyp . box('mdat', '') . box('moov', movie_header(), times(3,
        sub { box(pick('kvar', 'kfix', 'kstb'), kandao_values()) })), 'mp4');
}

our %formats = (freegps => \&free_gps_file, samples => \&samples_file, camera => \&boxes_file, marl => \&marlin_file,
    kandao => \&kandao,
    phone => \&phone);

1;
