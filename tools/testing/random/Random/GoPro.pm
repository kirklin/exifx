# SPDX-License-Identifier: GPL-3.0-or-later
#
# Random metadata of GoPro cameras (GPMF), in JPEG images and videos.

package Random::GoPro;

use strict;
use warnings;
use Random;

my @tags = qw(
    ABSC ACCL ALLD APTO ARUW ARWA ATTD ATTR AUBT AUDO AUPT BITR BPOS CASN CDAT CDTM CLDP CPIN CSEN CTRL CYTS
    DEVC DUST DVID DVNM DZOM DZMX DZST EISA EISE EMPT ESCS EXPT FACE FCNM FMWR FWVS GLPI GPRI GPS5 GPS9 GPSF
    GPSP GPSU GYRO LOGS HCTL HDRV HSGT ISOE ISOG KBAT LNED MAGN MAPX MAPY MINF MMOD MXCF MYCF ORDP OREN PHDR
    PIMD PIMN PIMX POLY PRES PRJT PRTN PTCL PTEV PTSH PTWB PWPR PYCF RAMP RATE RMRK SCAL SCAP SCPR SCTM SHUT
    SIMU SIUN SMTR SROT STMP STRM STNM SYST TMPC TSMP TIMO TYPE TZON UNIT VERS VFOV VFPS VFRH VRES WBAL WRGB
    ZFOV ZMPL MUID MTRX ORIN ORIO UNIF CORI AALP GPSA GRAV HUES IORI MWET SCEN WNDM YAVG
);
# sizes of the formats
my %size = (b => 1, B => 1, c => 1, s => 2, S => 2, l => 4, L => 4, f => 4, d => 8, F => 4, G => 16, j => 8, J => 8,
    q => 4, Q => 8, U => 16);
my @formats = sort keys %size;

# Record: tag, format, size of one value, number of values, and data
sub record {
    my ($tag, $format, $size, $count, $data) = @_;
    return $tag . $format . pack('Cn', $size & 0xff, $count) . $data . "\0" x (-length($data) % 4);
}

sub value {
    my $format = shift;
    my $n = rnd(2000) - 1000;
    return pack 'C', pick(0 .. 4, 65, 255, rnd(256)) if $format =~ /[bB]/;
    return pick(split //, "YN 0123456789ABCabc\0.-:_\xe9") if $format eq 'c';
    return b16(pick(0, 1, 2, 100, 1000, 65535, 32768, rnd(65536))) if $format =~ /[sS]/;
    return b32(pick(0, 1, 2, 1000, 1500000000, 0xffffffff, num(32))) if $format =~ /[lL]/;
    return pack 'f>', pick(0, 1, 0.5, -1.25, $n / 7) if $format eq 'f';
    return pack 'd>', pick(0, 1, 0.5, -1.25, 1544123456.789, $n / 7) if $format eq 'd';
    return b64(pick(0, 1, 1000000, 1544123456789, num(40), ~4)) if $format =~ /[jJ]/;
    return b32(num(32)) if $format eq 'q';
    return b64(pick(1 << 32, 3 << 31, num(64))) if $format eq 'Q';
    return pad(pick('GPS5', 'BACK', 'N', 'WIDE', 'SNOW', 'Y   '), 4) if $format eq 'F';
    return sprintf '%02d%02d%02d%02d%02d%02d.%03d', rnd(30), 1 + rnd(12), 1 + rnd(28), rnd(24), rnd(60), rnd(60),
        rnd(1000) if $format eq 'U';
    return random_bytes(16);
}

sub simple {
    my $tag = shift;
    my $format = pick(@formats);
    my ($width, $count) = ($format eq 'c' ? pick(1, 3, 8, 14) : pick(1, 1, 1, 2, 3, 4, 5, 9),
        pick(0, 1, 1, 1, 2, 3, 7));
    return record($tag, $format, $size{$format} * $width, $count, join '', map { value($format) } 1 .. $width * $count);
}

# Texts with the same length
sub texts {
    my ($tag, @texts) = @_;
    my ($width) = sort { $b <=> $a } map { length } @texts;
    return record($tag, 'c', $width, scalar @texts, join '', map { pad($_, $width) } @texts);
}

# Structures, for which another record has the types of the members
sub structure {
    my ($tag, $types, $count) = @_;
    my @types = split //, $types;
    my $size = 0;
    $size += $size{$_} foreach @types;
    return texts('TYPE', $types) . record($tag, '?', $size, $count, join '',
        map { map { value($_) } @types } 1 .. $count);
}

# Factors for the values that follow. (Text that isn't a number gives warnings in ExifTool.)
sub scale {
    my $n = shift;
    return texts('SCAL', pick('10', 'B', '2 3x')) if chance(3);
    my $format = pick('s', 'l', 'L');
    return record('SCAL', $format, $size{$format}, $n, pack(($format eq 's' ? 'n*' : 'N*'),
        map { pick(1, 10, 100, 1000, 10000, 0) } 1 .. $n));
}

sub fixed_scale { return record('SCAL', 'l', 4, scalar @_, b32(@_)) }

sub stream {
    my $s = chance(50) ? texts('STNM', 'Name of stream') : '';
    my $place = sub { b32(rnd(1800000000) - 900000000, rnd(3600000000) - 1800000000, rnd(100000)) };
    $s .= choose(
        sub { join '', map { texts('UNIT', 's', 's') . texts('TYPE', 'JJ') . fixed_scale(1000000, 1000)
            . record('SYST', '?', 16, 1, b64(pick(1000000, 2000000, 7000000, rnd(20000000)),
            1544123456000 + rnd(100000))) } 1 .. pick(1, 2, 3, 4) },
        sub { my $n = pick(1, 2, 3);
            texts('UNIT', 's', 'deg', 'deg', 'm', 'm', 'm', 'm/s', 'deg') . texts('TYPE', 'JlllSSSSBB')
                . fixed_scale(1000000, 10000000, 10000000, 1000, 100, 100, 100, 100, 1, 1)
                . record('GPRI', '?', 30, $n, join '', map { b64(rnd(20000000)) . $place->()
                    . random_bytes(10) } 1 .. $n) },
        sub { my $n = pick(1, 2);
            texts('TYPE', 'JllllsssS') . fixed_scale(1000000, 10000000, 10000000, 1000, 1000, 100, 100, 100, 100)
                . record('GLPI', '?', 32, $n, join '', map { b64(rnd(20000000)) . $place->() . b32(rnd(1000))
                    . b16(map { rnd(6000) - 3000 } 1 .. 4) } 1 .. $n) },
        sub { texts('TYPE', 'JlllssssSSSSSSSB') . fixed_scale((1000) x 16)
            . record('KBAT', '?', 43, 1, random_bytes(43)) },
        sub { my $n = pick(1, 2, 4); fixed_scale(10000000, 10000000, 1000, 1000, 100)
            . record('GPS5', 'l', 20, $n, join '', map { value('l') } 1 .. 5 * $n) },
        sub { structure('GPS9', 'lllllllSS', pick(1, 2, 3)) },
        sub { texts('TYPE', join '', map { pick(@formats, 'x', '?') } 0 .. rnd(6))
            . record(pick(@tags), '?', 1 + rnd(40), 1 + rnd(3), '') . random_bytes(rnd(200)) },
        (sub { '' }) x 4);
    return $s . join '', times(6, sub { choose(
        sub { scale(pick(1, 2, 3, 5)) }, sub { scale(pick(1, 2, 3, 5)) },
            sub { texts(pick('UNIT', 'SIUN'), map { pick("m/s\xb2", 'rad/s', "\xb5T", '', 'deg') } 1 .. pick(1, 2, 3,
            5)) },
        sub { structure(pick(@tags, 'XYZW'), join('', map { pick(split //, 'bBsSlLfdFjJ') } 0 .. rnd(5)),
            pick(1, 2, 3)) }, sub { texts(pick(@tags), 'abc', 'de ', "\0fgh") },
        sub { record(pick('ABCD', 'WXYZ', 'a_b-', 'A B '), pick("\0", 'c', 'l', 'S'), 4, pick(1, 3),
            'ABCDEFGHIJKL') }, (sub { simple(pick(@tags)) }) x 7) });
}

sub container { my ($tag, $s) = @_; $s .= "\0" x (-length($s) % 4); return length $s < 65536
    ? record($tag, "\0", 1, length $s, $s) : '' }

sub gopro {
    my $s = join '', map { container('DEVC', record('DVID', 'L', 4, 1, b32(rnd(10)))
        . texts('DVNM', pick('Hero6 Black', 'Karma', 'GoPro')) . join '',
        map { container('STRM', stream()) } 1 .. pick(1, 2, 4, 6)) } 1 .. pick(1, 1, 2);
    $s = substr $s, 0, rnd(1 + length $s) if chance(10);
    if (chance(10)) { substr($s, rnd(1 + length $s), 1) = random_bytes(1) foreach 1 .. 3 }
    my $box = sub { my ($type, @data) = @_; my $data = join '', @data; b32(8 + length $data) . $type . $data };
    return ("\xff\xd8\xff\xe6" . b16(length($s) + 8) . "GoPro\0$s\xff\xd9", 'jpg') if length $s < 65000 and chance(35);
    my ($head, $movie) = ($box->('ftyp', "mp41\0\0\0\0mp41"), $box->('mvhd', "\0" x 100));
    return ($head . $box->('moov', $movie, $box->('udta', $box->('GPMF', $s))) . $box->('mdat'), 'mp4') if chance(50);
    return ($head . $box->('mdat', "GP\6\0" . b32(length $s, 0, 0) . $s) . $box->('moov', $movie), 'mp4');
}

our %formats = (gopro => \&gopro);

1;
