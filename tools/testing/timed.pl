#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write small videos and other files with timed metadata in all the formats that dashcams, drones
# and action cameras use. There are no sample files for nearly all of them: the layout of the data
# is from the comments in QuickTimeStream.pl, LigoGPS.pm, GM.pm, Garmin.pm, Kandao.pm, Protobuf.pm
# and Mini.pm.
#
# Usage: timed.pl DIRECTORY PART...

use strict;
use warnings;
use Compress::Zlib ();
use MIME::Base64 qw(encode_base64);

my ($dir, @names) = @ARGV;
my %parts = (
    freegps => \&freegps, text => \&text, samples => \&samples, boxes => \&boxes, trailers => \&trailers,
    ligo => \&ligo, gm => \&gm, gopro => \&gopro, fit => \&fit, kandao => \&kandao, protobuf => \&protobuf,
    mini => \&mini,
);
@names or die 'Usage: timed.pl DIRECTORY PART... (parts: ' . join(' ', sort keys %parts) . ")\n";
-d $dir or mkdir $dir or die "Can't create $dir: $!\n";

my $secs = 3345678901;      # creation time of the videos (2010-01-06 21:15:01)

# Write a file
# Inputs: 0) name with extension, 1-N) content
sub save {
    my ($name, @data) = @_;
    die "Duplicate name $name\n" if -e "$dir/$name";
    open my $fh, '>:raw', "$dir/$name" or die "Can't write $dir/$name: $!\n";
    print $fh @data;
    close $fh or die "Can't write $dir/$name: $!\n";
}

#------------------------------------------------------------------------------
# atoms

sub atom {
    my ($type, @data) = @_;
    my $data = join '', @data;
    return pack('Na4', length($data) + 8, $type) . $data;
}

# Atom with a version number and flags
sub full {
    my ($type, $ver, $flags, @data) = @_;
    return atom($type, pack('N', $ver << 24 | $flags), @data);
}

sub uuid { my ($id, @data) = @_; return atom('uuid', pack('H*', $id), @data) }

my $ftyp = atom('ftyp', 'isom', pack('N', 0x200), 'isomiso2avc1mp41');
my $mdat_start = length($ftyp) + 8;     # position of the first byte in the mdat atom

sub mvhd {
    my ($duration) = @_;
    return full('mvhd', 0, 0, pack('NNNN', $secs, $secs + 100, 1000, $duration || 20000), pack('Nn', 0x10000, 0x100),
        "\0" x 10, pack('N9', 0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000), "\0" x 24, pack('N', 5));
}

# Sample description of a track for metadata
# Inputs: 0) format, 1-N) child atoms
sub desc { my ($format, @atoms) = @_; return atom($format, "\0" x 6, pack('n', 1), @atoms) }

# A track with its media data
# Inputs: 0) reference to the media data of the file,
#         1-N) options:
#   handler, desc (sample description), samples (list of data), delta (sample duration, or list
#   for the stts table), scale, chunk (samples per chunk), sizes (kind of sample size table: stsz,
#   same, 4, 8 or 16), co64, stbl (tables to use instead), offset (change of the first offset)
my $tracks = 0;
sub track {
    my ($mdat, %t) = @_;
    my @samples = @{$t{samples} || []};
    my $scale = $t{scale} || 1000;
    my $per = $t{chunk} || 1;
    my (@offset, @size);
    foreach my $i (0..$#samples) {
        push @offset, $mdat_start + length $$mdat if $i % $per == 0;
        push @size, length $samples[$i];
        $$mdat .= $samples[$i];
    }
    $offset[0] += $t{offset} if $t{offset};
    my $handler = $t{handler} || 'meta';
    my $rest = @samples % $per;
    my @stsc = $rest && @samples > $per ? (1, $per, 1, scalar @offset, $rest, 1) : (1, $per > @samples ? scalar @samples : $per, 1);
    my $delta = defined $t{delta} ? $t{delta} : 1000;
    my @stts = ref $delta ? @$delta : (scalar @samples, $delta);
    my $kind = $t{sizes} || 'stsz';
    my $sizes;
    if ($kind eq 'stsz') {
        $sizes = full('stsz', 0, 0, pack('NNN*', 0, scalar @size, @size));
    } elsif ($kind eq 'same') {
        $sizes = full('stsz', 0, 0, pack('NN', $size[0], scalar @size));
    } else {
        my $data = $kind == 4 ? pack('H*', join '', map({ sprintf '%x', $_ } @size), @size % 2 ? '0' : '') : pack($kind == 8 ? 'C*' : 'n*', @size);
        $sizes = full('stz2', 0, 0, pack('NN', $kind, scalar @size), $data);
    }
    my %tables = (
        stsd => full('stsd', 0, 0, pack('N', 1), $t{desc}),
        stts => full('stts', 0, 0, pack('N', @stts / 2), pack('N*', @stts)),
        stsc => full('stsc', 0, 0, pack('N', @stsc / 3), pack('N*', @stsc)),
        stsz => $sizes,
        stco => $t{co64} ? full('co64', 0, 0, pack('N', scalar @offset), map { pack('NN', 0, $_) } @offset) :
            full('stco', 0, 0, pack('NN*', scalar @offset, @offset)),
        %{$t{stbl} || {}},
    );
    my $duration = @samples * 1000 || 1000;
    my $n = ++$tracks;
    return atom('trak',
        full('tkhd', 0, 15, pack('N5', $secs, $secs + 5, $n, 0, $duration), "\0" x 16, pack('N9', 0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000), "\0" x 8),
        atom('mdia',
            full('mdhd', 0, 0, pack('N4', $secs, $secs + 7, $scale, $duration), pack('nn', 0x55c4, 0)),
            full('hdlr', 0, 0, 'mhlr', $handler, "\0" x 12, 'Test', "\0"),
            atom('minf', full('nmhd', 0, 0), atom('stbl', map { $tables{$_} } qw(stsd stts stsc stsz stco)))));
}

# A video
# Options: tracks (list of the options of tracks), blocks (data for the 'gps ' table),
#   mdat (other media data), moov, before and after (other atoms), duration
sub movie {
    my %m = @_;
    $tracks = 0;
    my $mdat = $m{mdat} || '';
    my @moov;
    if ($m{blocks}) {
        my @list;
        foreach (@{$m{blocks}}) {
            push @list, $mdat_start + length $mdat, length $_;
            $mdat .= $_;
        }
        push @moov, atom('gps ', pack('NNN*', 0x101, @list / 2, @list));
    }
    push @moov, track(\$mdat, %$_) foreach @{$m{tracks} || []};
    return join '', $ftyp, atom('mdat', $mdat), $m{before} || '', atom('moov', mvhd($m{duration}), @moov, $m{moov} || ''), $m{after} || '';
}

# Bytes of a hexadecimal dump
sub hex { my $s = join '', @_; $s =~ tr/0-9a-fA-F//cd; return pack 'H*', $s }

# Little-endian numbers
sub float { return pack 'f<*', @_ }
sub double { return pack 'd<*', @_ }
sub int32 { return pack 'l<*', @_ }

sub xor_with { my ($key, $data) = @_; return pack 'C*', map { $_ ^ $key } unpack 'C*', $data }

#------------------------------------------------------------------------------
# freeGPS blocks of dashcams

# A block of data
# Inputs: 0) size, 1-N) offsets and data at these places
sub block {
    my ($size, %at) = @_;
    my $data = pack('Na8V', $size, 'freeGPS ', 0x3f0) . "\0" x ($size - 16);
    substr($data, $_, length $at{$_}) = $at{$_} foreach sort { $a <=> $b } keys %at;
    return $data;
}

my @lucky = ('luckychip gps', 'customer ## gps');

# Encrypt (or decrypt) the text of a 'lucky' chip
sub lucky {
    my ($text, $key) = @_;
    my @text = unpack 'C*', $text;
    my @key = unpack 'C*', $key;
    my @enc = (0..255);
    my ($j, $k) = (0, 0);
    foreach my $i (0..255) {
        $j = ($j + $enc[$i] + $key[$i % @key]) & 0xff;
        @enc[$i,$j] = @enc[$j,$i];
    }
    ($j, $k) = (0, 0);
    foreach (@text) {
        $j = ($j + 1) & 0xff;
        $k = ($k + $enc[$j]) & 0xff;
        @enc[$j,$k] = @enc[$k,$j];
        $_ ^= $enc[($enc[$j] + $enc[$k]) & 0xff];
    }
    return pack 'C*', @text;
}

sub base64 { return encode_base64($_[0], "") }

# Text of a dashcam, encrypted by XOR with 0xaa
sub azdome {
    my ($date, $label, $gps, $rest, %more) = @_;
    my $text = "\0\0XKZD\xfe\xfe$date\x0c" . pack('a15', $label) . $gps . $rest;
    $text .= "\0" x (0x101 - length $text);
    substr($text, $_, length $more{$_}) = $more{$_} foreach keys %more;
    return $text;
}

# NMEA sentence with a checksum
sub nmea {
    my $s = shift;
    my $sum = 0;
    $sum ^= ord foreach split //, $s;
    return sprintf "\$%s*%.2X\r\n", $s, $sum;
}

my $rmc = 'GPRMC,080951.000,A,5207.9097,N,00505.5175,E,55.11,125.58,190918,,,A';
my $gga = 'GPGGA,080951.500,5207.9097,S,00505.5175,W,1,08,1.2,34.5,M,47.0,M,,';

# Encrypted record of a ring buffer
# Inputs: 0) number, 1) latitude, 2) longitude, 3) speed, 4) direction, 5) altitude, 6-11) date and time
sub atc_record {
    my ($n, $lat, $lon, $spd, $trk, $alt, $y, $m, $d, $hr, $min, $sec) = @_;
    my $data = pack('CCCC', 1, $n, $n, 0) . pack('VV', $y << 9 | $m << 5 | $d, $hr << 12 | $min << 6 | $sec) .
        pack('CCCC', 1, ($hr - 1) & 0xff, $min, $sec) . pack('l<', $lat * 1e7) . "\0ATC" . pack('l<', $lon * 1e7) . "\x00001" .
        pack('l<s<vl<vCCCCv', $spd * 100, $trk * 100, 0, $alt * 1000, $y, $m, $d, 7, 0, 0x1234);
    my @a = unpack 'C*', $data;
    my ($key1, $key2) = (0x35 + $n, 0xc4 - $n);
    $a[$_] ^= $key1 foreach 0x00..0x14, 0x18..0x1b;
    $a[$_] ^= $key2 foreach 0x1c, 0x20..0x32;
    return pack 'C*', @a;
}

# Blocks for each type of data, in the order of the tests in ProcessFreeGPS
sub gps_blocks {
    my %b;
    my $key = "\xaa";
    my $az = sub { my $text = azdome(@_); return block(0x140, 0 => pack('N', 0x140), 18 => xor_with(0xaa, $text)) };
    $b{'01'} = [
        &$az('20180924224928', '5567GP   ', 'N40464350W007040308', '00000007', 173 => '+093-003-005'),
        &$az('20180924224929', "ABC\0DEF", 'S40464350E007040308', '00000120', 173 => '-093+003+005'),
        &$az('20200519162335', '0020051916233600', 'N37452416W122255009', '+0175011+014+002+026+01'),
        &$az('20200519162336', '', 'N37452416W122255009', '+0175012+014+002+026+017-001+100'),
        # no position
        &$az('20180924224930', 'No GPS', "\0" x 19, '', 173 => '+100+000-020'),
        &$az('20180924224931', 'No GPS', "\0" x 19, ''),
        &$az('no date', '', "\0" x 19, '', 173 => '+100+000-020'),
        # (date of the acceleration only)
        &$az('20180924224932', "\0Label", 'N4046435xW007040308', '', 173 => '+001+002+003'),
        # no speed
        &$az('20180924224933', 'x  ', 'N40464350W007040308', '0000x'),
        substr(&$az('20180924224934', 'short', 'N40464350W007040308', '00000007'), 0, 90),
        # not a possible month
        &$az('20181324224928', '5567GP   ', 'N40464350W007040308', '00000007'),
    ];
    my $nmea = sub { my ($text, @acc) = @_; return block(0x120, 52 => '20180919100959', 68 => int32(@acc ? @acc : (284, 6, -17)), 80 => " $text") };
    $b{'02'} = [
        &$nmea(nmea($rmc)), &$nmea(nmea($rmc) . nmea($gga)), &$nmea(nmea($gga), -256, 128, 1),
        &$nmea(nmea('GPRMC,080952.000,,5207.9097,S,00505.5175,W,,,190995,,,A')), &$nmea(nmea('GPRMC,080951.000,V,,,,,,,190918,,,N')),
        &$nmea(nmea('GNGGA,080951,5207.9097,N,00505.5175,E,1,08,1.2,-3.5,M,47.0,M,,')), &$nmea('nothing'),
        &$nmea(nmea('GNRMC,1.,A,5.1,N,5.1,E,.5,.,190918,,,A')),
    ];
    my $viofo = sub {
        my ($time, $ref, $pos, $acc, $size, $shift) = @_;
        my $o = $shift || 0;
        return block($size || 0x60, 16 + $o => pack('V6', @$time), 40 + $o => "A$ref\0", 0x2c + $o => float(@$pos), 60 + $o => $acc);
    };
    my @rexing = (4922.1431, 12305.9853, 26.3, 16.4);
    $b{'03'} = [
        &$viofo([ 5, 47, 3, 19, 9, 27 ], 'NW', \@rexing, "\0" x 12), &$viofo([ 5, 47, 4, 19, 9, 28 ], 'SE', \@rexing, int32(256, -128, 1)),
        &$viofo([ 15, 7, 9, 2019, 9, 28 ], 'NE', \@rexing, pack('v6', 1..6)), &$viofo([ 5, 47, 5, 19, 9, 27 ], 'NW', \@rexing, int32(1, 2, 3), 0x100),
        &$viofo([ 12, 16, 22, 2026, 2, 28 ], 'NW', [ 5308.4, 210.5, 27.1, 308.3 ], int32(-7, -1, 1), 0x100, 48),
        &$viofo([ 12, 16, 22, 26, 7, 28 ], 'NW', [ 5308.4, 210.5, 27.1, 308.3 ], int32(-7, -1, 1), 0x100, 48),
        # not a possible month
        &$viofo([ 5, 47, 3, 19, 13, 27 ], 'NW', \@rexing, "\0" x 12), &$viofo([ 5, 47, 3, 19, 0, 27 ], 'NW', \@rexing, "\0" x 12),
    ];
    my $eace = sub {
        my ($lat, $lon, $ref) = @_;
        return block(0x90, 16 => pack('V6', 8, 34, 1, 24, 8, 16), 40 => "A$ref\0", 0x2c => pack('a20a20', $lat, $lon),
            0x54 => float(21.52, 157.23), 92 => int32(299, -3, 67), 0x68 => '2J71PpUH7ihf');
    };
    my $enc = sub { my ($ref, $key, @pos) = @_; return &$eace(map({ base64(lucky($_, $key)) } @pos), $ref) };
    (my $key3 = $lucky[1]) =~ s/#/c/g;
    (my $key19 = $lucky[1]) =~ s/#/s/g;
    $b{'04'} = [
        &$enc('NE', $lucky[0], '5209.0344', '459.94321'), &$enc('SW', $key3, '5209.0344', '459.94321'), &$enc('SW', $key19, '5209.0344', '459.94321'),
        &$enc('NE', 'other key', '5209.0344', '459.94321'), &$eace('5209.0344', '459.94321', 'NE'), &$eace('5209.0344', '459.94321', 'SW'),
        &$eace(base64(lucky('5209.0344', $lucky[0])), '459.94321', 'SW'), &$eace('no number', '459.94321', 'SW'),
    ];
    my @texts = map { ligo_text(@$_) } [ 24, 'N:42.382470', 'W:83.389570' ], [ 25, 'S:42.382470', 'E:83.389570' ], [ 26, 'N:-42.382470', 'E:-83.389570' ];
    my $ligo = join '', map { ligo_record(ligo_encrypt(pack('V', 7) . $_)) } @texts;
    $b{'05'} = [
        map({ block(0x200 + $_, $_ => ligo_header("\0\0\0\0\x05", 0x610a) . $ligo) } 16, 48, 80, 116),
        # another scale
        block(0x200, 16 => ligo_header("\0\0\0\0\x05", 0) . $ligo), block(0x200, 12 => pack('V', 0x98), 16 => ligo_header("\0\0\0\0\x05", 0) . $ligo),
        # not fuzzed
        block(0x200, 16 => ligo_header("\0\0\0\0\x01", 1) . $ligo),
        # not enough data for a record
        block(0x94, 16 => ligo_header("\0\0\0\0\x05", 1) . $ligo),
        block(0xa8, 16 => ligo_header("\0\0\0\0\x05", 1) . $ligo),
    ];
    $_ = substr($_, 0, unpack('N', $_)) foreach @{$b{'05'}};
    my $akaso = sub {
        my ($head, $ref, $pos, $date, @acc) = @_;
        return block(0x80, 16 => $head, 48 => pack('V3', 18, 47, 25), 60 => 'A', 0x40 => float($$pos[0]), 68 => substr($ref, 0, 1),
            0x48 => float($$pos[1]), 76 => substr($ref, 1, 1), 0x50 => float(@$pos[2,3]), 0x58 => pack('V3', @$date), 0x64 => int32(@acc));
    };
    $b{'06'} = [
        &$akaso('x.xx', 'NE', [ 1621.6, 8050.27, 22.6, 105.9 ], [ 2020, 1, 12 ], 1, 5, 0), &$akaso('x.xx', 'SW', [ 1621.6, 8050.27, 22.6, 205.9 ], [ 20, 1, 12 ], 1, 5, 0),
        &$akaso('20130325A', 'SE', [ 2630.2, 3118.4, 0.52, 12.17 ], [ 20, 11, 25 ], 6, 5, -10),
    ];
    my $minus16 = sub { my $s = shift; return pack 'C*', map { $_ < 240 ? $_ + 16 : $_ } unpack 'C*', $s };
    my $shifted = sub { my ($size, $text) = @_; return block($size, 60 => &$minus16($text)) };
    $b{'07'} = [
        &$shifted(0xc0, nmea('GPRMC,145111.200,A,4115.0137,N,04798.4.' ) . 'x'), &$shifted(0xc0, nmea('GPRMC,145112.200,A,4115.0137,N,04758.4032,W,0.5,130.1,110519,,,A')),
        &$shifted(0xc0, nmea('GPRMC,145113,,4115.0137,S,4758.4032,E,,,110588,,,A')), &$shifted(0xc0, nmea('GPRMC,145114.200,V,,,,,,,110519,,,A')),
    ];
    $b{'08'} = [
        block(0x90, 48 => pack('V6', 14, 39, 44, 2019, 5, 29) . "ANE\0", 0x50 => double(1.0842e-13, 13759.13), 0x60 => float(25.1, 334.95)),
        block(0x90, 48 => pack('V6', 19, 1, 6, 21, 12, 28) . "ASW\0", 0x50 => double(4521.0842, 5009.13), 0x60 => float(0.08, 206.3)),
    ];
    $b{'09'} = [ block(0xb8, 12 => pack('V', 0xac), 60 => 'something else'), block(0x90, 12 => pack('V', 0xac)) ];
    my $vantrue = sub {
        my ($ref, @date) = @_;
        return block(0x90, 48 => 'horsontech', 64 => "A$ref\0", 68 => pack('V6', @date), 0x5c => float(1235.27, 5134.99, 76.38, 86.37, 141.7), 0x70 => int32(5, 127, -263));
    };
    $b{'10'} = [ &$vantrue('NE', 21, 7, 2, 3, 53, 5), &$vantrue('SW', 2021, 12, 31, 23, 59, 59), &$vantrue('NE', 21, 13, 2, 3, 53, 5), &$vantrue('NE', 21, 1, 32, 3, 53, 5) ];
    my @old = map { atc_record($_, 44.5 + $_ / 100, -76.4 - $_ / 100, 20 + $_, 10 * $_, 100 + $_, 2015, 5, 15, 19, 30, 5 + $_) } 0..9;
    my $ring = sub { return block(0x30 + 52 * 12, 16 => 'IQS20130306B', 32 => 'May 15 2015, 19:', 48 => join '', @_) };
    my $new = atc_record(10, -44.7, 76.6, 31.5, -20.5, -3.25, 2015, 5, 15, 19, 30, 20);
    $b{'11'} = [
        &$ring(@old), &$ring(@old), &$ring(@old[0..3], $new, @old[5..9]), &$ring($new, @old[1..9]),
        &$ring(@old[0..2], atc_record(11, -44.7, 76.6, 31.5, -20.5, -3.25, 2015, 5, 15, 19, 30, 21), @old[4..9]),
        # invalid dates
        &$ring(atc_record(12, 44, 76, 31.5, -20.5, -3.25, 2015, 13, 15, 19, 30, 21), $old[1], atc_record(13, 44, 76, 1, 2, 3, 2015, 5, 32, 19, 30, 21), $old[3]),
        &$ring(atc_record(14, 44, 76, 31.5, -20.5, -3.25, 2016, 1, 1, 0, 0, 0)),
    ];
    my $jun = sub {
        my ($ref, $size) = @_;
        return block($size || 0x90, 48 => pack('V3', 14, 3, 7), 60 => 'A', 0x40 => double(4629.3512), 0x48 => substr($ref, 0, 1),
            0x50 => double(618.1234), 0x58 => substr($ref, 1, 1), 0x60 => double(12.5, 271.25), 0x70 => pack('V3', 17, 6, 10) . int32(-12, 34, 1003));
    };
    $b{'12'} = [ &$jun('NE'), &$jun('SW'), &$jun('NE', 0x80) ];
    my $innovv = sub { my ($ref, @f) = @_; return "A$ref\0" . float(@f) . int32(195, 48, -352) };
    $b{'13'} = [ block(0xb0, 16 => &$innovv('NE', 4810.86, 1621.55, 7.08, 216.2) . &$innovv('SW', -4810.9, -1621.6, 7.83, 214.46) . 'AN'), block(0x90, 16 => &$innovv('NW', 4810.86, 1621.55, 7.08, 216.2)) ];
    my $xbht = sub { my ($ref, @a) = @_; return "\0" . pack('C7', @a) . "A${ref}d" . pack('VV', 0x3f83, 0x2c53d44) . pack('V', 0x7ff6d48) . pack('VV', 991, 107) . "\0" x 5 };
    $b{'14'} = [ block(0x90, 16 => &$xbht('NE', 23, 5, 17, 13, 37, 24, 0) . &$xbht('SW', 23, 5, 17, 13, 37, 24, 1) . &$xbht('NE', 23, 5, 17, 13, 37, 25, 9)) ];
    my $n4 = sub {
        my ($ref, @date) = @_;
        return block(0xc0, 16 => pack('V3', 13, 22, 30) . 'A', 32 => double(4721.352), 40 => substr($ref, 0, 1), 48 => double(830.80859), 56 => substr($ref, 1, 1),
            64 => double(22.519, 199.88), 80 => pack('V3', @date) . int32(-1038, 66, 2), 104 => ' ' . nmea('GNRMC,132230.000,A,4721.35197,N,00830.80859,E,22.519,199.88,141222,,,A'));
    };
    $b{'15'} = [ &$n4('NE', 22, 12, 14), &$n4('SW', 2022, 12, 14), &$n4('NE', 22, 0, 14) ];
    my $a119 = sub {
        my ($ref, $data, %more) = @_;
        return block(0x60, 48 => pack('V6', 16, 45, 20, 17, 12, 31) . "A$ref\0", 0x4c => $data, %more);
    };
    $b{'16'} = [ &$a119('NE', int32(481234567, 161234567, 1234) . float(234567), 16 => 'IQS_A7_20150417'), &$a119('SW', int32(-481234567, -161234567, 5) . float(-3), 16 => 'IQS_A7_20150417') ];
    $b{'17'} = [ &$a119('NE', float(5427.295, 1832.96, 7.51, 330.74)), &$a119('SW', float(5427.295, 1832.96, 7.51, 330.74)), &$a119('NE', float(-1.5, 1832.96, -7.51, -330.74)) ];
    # other position in the same block
    push @{$b{'17'}}, map {
        my $data = &$a119('NW', float(5427.295, 1832.96, 7.51, 330.74));
        $data .= "\0" x (0xb0 - length $data);
        substr($data, 0x70, 24) = double($$_[0], 0, $$_[1]);
        substr($data, 0xa0, 16) = double($$_[2], 5);
        $data;
    } [ 5427.29501, 1832.96001, 123.25 ], [ 5427.3, 1832.97, 123.25 ];
    $b{'17c'} = [ map { pack('V', 0x400000) . substr($_, 4) } &$a119('SE', float(29.79366, 30.888, 8.96, 307.2)), &$a119('NW', float(29.79366, 130.888, 8.96, 307.2)), &$a119('NW', float(2979.366, 130.888, 8.96, 307.2)) ];
    $b{'18'} = [ map { block(0xa8, 0 => pack('N', 0xa8), 16 => $_) }
        'normal:2024/05/22 02:54:29 N:42.382470 W:83.389570 53.6 km/h x:-0.02 y:0.99 z:0.10 A:269.2 H:245.5',
        'normal:2024/05/22 02:54:30 S:42.382470 E:83.389570 53 km/h 7.25 8.5 x:-0.02 y:0.99 z:0.10 A:9 Q:-1.5 q:7 AB:3 H:+1',
        'normal:2024/05/22 02:54:31 | N:-42.382470 E:+83.389570', 'normal:2024/05/22 02:54:32 N',
    ];
    my $mai = sub { my ($lat, $lon, $spd) = @_; return block(0x200, 12 => pack('V', 0x1ed), 16 => &hex('03 00 ed 01 00 00 00 0f 00 00 70 08 00 00') . 'A' . int32($lat, $lon) . "\x01\0\0\x01" . int32($spd) . "\0" x 4 . 'VV') };
    $b{'19'} = [ &$mai(503471974, 1560075281, 35), &$mai(-3347197, 15600752, 35), &$mai(3347197, -15600752, -1) ];
    my $nextbase = sub {
        my ($lat, $lon, $trk, @date) = @_;
        return '$S' . pack('ns>nCCCCnCl>l>C', 633, $trk, @date, 2, $lat * 1e7, $lon * 1e7, 16) . "\0" x 8;
    };
    $b{'20'} = [
        block(0x90, 16 => 'x.xx', 48 => &$nextbase(53.7, -2.3, -11003, 2018, 10, 8, 6, 42, 465) . &$nextbase(53.8, -2.4, 11003, 2018, 10, 8, 6, 42, 466)),
        block(0x90, 16 => 'x.xx', 48 => &$nextbase(-53.7, 2.3, 110, 2018, 13, 8, 6, 42, 465)), block(0x90), block(82),
        block(81), block(0x52, 48 => &$nextbase(53.7, -2.3, 0, 2018, 10, 8, 6, 42, 5)),
    ];
    return \%b;
}

# Change the size of a block to a multiple of 0x100 (other blocks aren't found by a scan)
sub full_block {
    my $data = shift;
    my $size = length($data) + -length($data) % 0x100;
    return $data if unpack('N', $data) > 0x2000;    # (the size has another meaning)
    return pack('N', $size) . substr($data, 4) . "\0" x ($size - length $data);
}

# Media data with blocks at multiples of 0x8000
sub scan_data {
    my ($first, @blocks) = @_;
    my $data = 'x' x $first;
    foreach (map { full_block($_) } @blocks) {
        my $next = length $data ? -(length($data) + $mdat_start) % 0x8000 : 0;
        $data .= 'x' x $next . $_;
    }
    return $data . 'y' x (0x8000 + 100);
}

sub freegps {
    my $b = gps_blocks();
    save("type$_.mp4", movie(blocks => $$b{$_})) foreach sort keys %$b;
    # the version of the camera changes the scale of the position
    my $kodak = atom('frea', atom('tima', pack('N', 20)), atom('ver ', '3.01.054'));
    save('type17b.mp4', movie(blocks => [ map { substr($_, 0, 0x4c) . float(289.98, 2423.39, 50, 266.86) . substr($_, 0x5c) } @{$$b{'17'}}[0..1] ], before => $kodak));
    # blocks that are shorter than they should be
    foreach my $type (sort keys %$b) {
        my $n = 0;
        my @some = @{$$b{$type}};
        $#some = 1 if @some > 2;
        my @short = map { my $len = $_; map { length $_ > $len ? substr($_, 0, $len) : () } @some } 84, 97, 116, 131, 140;
        foreach (@short) {
            ++$n;
            # (ExifTool ends with an error for the short blocks of these types)
            next if $type eq '06' && length $_ < 97 or $type eq '10' && length $_ < 116;
            save("short$type-$n.mp4", movie(blocks => [ $_ ]));
        }
    }
    # without a 'gps ' table: the media data is scanned
    my @all = map { @{$$b{$_}}[0..1] } grep { @{$$b{$_}} > 1 } sort keys %$b;
    save('scan.mp4', movie(mdat => scan_data(100, @all)));
    save('scan_start.mp4', movie(mdat => scan_data(0, @{$$b{'03'}}[0..1], @{$$b{'11'}}[0..2])));
    # blocks that aren't aligned, and one with a bad length
    my ($one, $two, $three) = map { full_block($_) } @{$$b{'03'}}[0..2];
    my $large = pack('N', 0x9000) . substr($three, 4) . "\0" x (0x9000 - length $three);
    save('scan_unaligned.mp4', movie(mdat => 'x' x 5000 . $one . 'x' x 100 . $two . $large . pack('N', 0) . substr($two, 4) . $one . 'x' x 0x8010));
    save('scan_end.mp4', movie(mdat => 'x' x 0x8000 . $one . 'x' x 10 . $two));
    save('scan_truncated.mp4', movie(mdat => 'x' x 0x8000 . $one . 'x' x 0x7f00 . pack('N', 0xa0000) . substr($two, 4)));
    # both: the table is only used if there was no scan
    save('scan_table.mp4', movie(mdat => scan_data(100, $one, $two), blocks => [ $three ]));
    # with metadata in a trailer after the mdat atom
    save('scan_trailer.mp4', movie(mdat => scan_data(100, $one), after => atom('free', 'x' x 1000 . $two . 'x' x 0x8000)));
}

#------------------------------------------------------------------------------
# text

# Records with a text and its length
sub text_samples { return map { pack('n', length $_) . $_ } @_ }

sub text {
    my @nmea = (
        nmea($rmc) . nmea($gga), nmea($gga), nmea('GNGGA,080952.500,5207.9097,N,00505.5175,E,1,,,,M,,M,,'),
        nmea('GNRMC,080953.,A,07.9097,S,5.5175,W,,,190918,,,A') . nmea('GNRMC,080954.0,,07.9097,S,5.5175,W,.5,.,190988,,,A') . nmea('GPGGA,080954.0,5207.9097,N,00505.5175,E,1,08,.5,-1.,M,47.0,M,,'),
        nmea('GPRMC,080955.000,V,,,,,,,190918,,,N'), nmea('GPGSV,3,1,11,03,03,111,00,04,15,270,00,06,01,010,00,13,06,292,00') . nmea($rmc), nmea('GPGGA,080956,,,,,0,,,,M,,M,,'),
    );
    my @other = (
        '$GPS:2022-09-05 16:40:33-N52.12345-W5.54321-S12$GS:123,-45,+6', '$G:2022-09-05 16:40:33-S52.12345-E5.54321-S12', '$G:none',
        '$BEGIN$TIME:123456$BEGINGSENSOR:+0.123:-0.456:+1.000$END', '$BEGIN some text$GPS none$END', '$BEGINGSENSOR:1:2:3', '$TIME:x$END', '$END',
        '$BEGIN', 'plain text', 'plain $ text', "text with a null\0inside", '', 'a',
        "\0\0\0\x0020220905164033\0\0" . pack('v', 2) . pack('v*', map { $_ & 0xffff } 41, -70, -184, 24, 2034, -166, -156, -24, -168, -24, 1985, -189) . '$GPRMC,1$',
        "\0\0\0\x0020220905164034\0\0" . pack('v', 200) . "\x01\x02" . '$X', "\0\0\0\x0020220905164035\0\0\0\0\$X",
        'F/3.5, SS 1000, ISO 100, EV 0, GPS (8.6499, 53.1665, 18), D 24.26m, H 6.00m, H.S 2.10m/s, V.S 0.00m/s ',
        'F/2.8, SS 206.14, ISO 100, EV -0.3, GPS (-8.6499, -53.1665, 18), D 24.26m, H -6.00m, H.S -2.10m/s, V.S -1.50m/s ', 'GPS (8.6499,53.1665)', 'GPS (8, 53)',
        "A,270519,201555.000,3356.8925,N,08420.2071,W,000.0,331.0M,+01.84,-09.80,-00.61;\n", "A,270519,201556,3356.8925,S,08420.2071,E,12.5,M,1,2,3", 'A,270519,201557,,,,,,,,;', 'A,270519,20155',
        'gsensori,4,512,-67,-12,100;GNRMC,161313.00,A,4529.87489,N,07337.01215,W,6.225,35.34,310819,,,A*52..;  CAR,0,0,0,0.0,0,0,0,0,0,0,0,0',
        'gsensori,1,2', 'CAR,;x', 'GNRMC,161313,A,29.87489,S,37.01215,E,,,311299,,,A', 'GNRMC,161313,A,29.87489,S,37.01215,E,,,321299,,,A',
        '.;;;;D?JL;6+;;;D;R?;4;;;;DBB;;O;;;=D;L;;HO71G>F;-?=J-F:FNJJ;DPP-JF3F;;PL=DBRLBF0F;=?DNF-RD-PF;N;?=JF;;?D=F:*6F~', 'abc*6F~',
    );
    my $enc = sub { my ($text, %more) = @_; my $d = "\0\0" . xor_with(0xaa, "\0\0\0\0\xfe\xfe$text"); $d .= "\xaa" x (320 - length $d); substr($d, $_, length $more{$_}) = xor_with(0xaa, $more{$_}) foreach keys %more; return $d };
    my $ambarella = sub { my ($text, @more) = @_; my $d = &$enc($text, @more); substr($d, 2, 6) = "\xf2\xe1\xf0\xeeTT"; return $d };
    my @enciphered = (
        &$enc('20190820075157', 38 => 'N48515873E002197769', 0x3e => '031', 0xad => '+123-045+006', 0xba => float(map { $_ / 7 } 1..24)),
        &$enc('20190820075158', 38 => 'S48515873W002197769', 57 => '-0012'), &$enc('20190820075159', 0xad => '+123-045+06x'), &$enc('no date'),
        &$ambarella("20191116100901\x0c0119101607085", 37 => "\x03N55451167E037430041+015700" . '0-000-023-003-00+100+200-300'), &$ambarella('20191116100902'),
        substr(&$ambarella('20191116100903'), 0, 281),
    );
    save('nmea.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => [ text_samples(@nmea) ] } ]));
    save('nmea_plain.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => \@nmea } ]));
    save('dashcams.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => [ text_samples(@other) ], delta => 333, scale => 600 } ]));
    save('dashcams_plain.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => \@other } ]));
    save('enciphered.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => \@enciphered } ]));
    save('drone.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => [ @other[17..20] ] } ]));
    # the time when GPS isn't valid isn't known
    my @void = map { nmea("GPRMC,0809$_.000,V,,,,,,,190918,,,N") } 10..59;
    save('void.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => [ text_samples(@void, @void, @void, nmea($rmc)) ] } ]));
    # text that isn't known, until ExifTool doesn't look at it any longer
    save('unknown.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => [ (map { "x$_\0y" } 1..99), nmea($rmc), (map { "x$_\0y" } 1..101), nmea($rmc) ] } ]));
    # difference cipher
    my $cipher = sub { my ($n, $text) = @_; return "\0" . pack('C*', map { ($_ - $n) & 0xff } unpack 'C*', $text) . "\x0a" };
    my $prance = "\t123\t-45\t6 " . substr(nmea($rmc), 0, -2);
    save('eprance.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => [ map({ &$cipher($_, $prance) } 5, 250), &$cipher(5, substr(nmea($rmc), 0, -2)), &$cipher(5, 'other text*12'), "\0a\x0a" ] } ]));
    # Garmin dashcam
    my $garmin = sub { my ($spd, $lat, $lon) = @_; return 'PNDM' . pack('Nn', 5, $spd) . "\0\0" . pack('l>l>', map { $_ / 180 * 0x80000000 } $lat, $lon) };
    my @garmin = (&$garmin(35, 45.5, -76.25), &$garmin(0, -45.5, 76.25), 'PNDM short');
    save('garmin.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => [ @garmin, map { pack('N', length $_) . $_ } @garmin ] } ]));
    save('garmin_sbtl.mp4', movie(tracks => [ { handler => 'sbtl', desc => desc('tx3g', "\0" x 30), samples => [ text_samples(@garmin) ] } ]));
    # end of a text with an 'encd' atom
    save('encoding.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => [ map { "$_\0\0\0\x0cencd\0\0\x01\0" } text_samples('Chapter 1', 'Chapter 2', '', nmea($rmc)) ] } ]));
    # the creation date is at the end of videos of DJI drones
    save('duration.mp4', movie(tracks => [ { handler => 'text', desc => desc('text'), samples => [ $other[17], nmea($gga), $other[17] ] } ], duration => 60500));
}

#------------------------------------------------------------------------------
# metadata in the samples of a track

sub key_entry {
    my ($id, @atoms) = @_;
    return atom($id, @atoms);
}

sub samples {
    my $meta = sub {
        my ($name, $format, $samples, %more) = @_;
        my $desc = delete $more{desc} || desc($format);
        save("$name.mp4", movie(tracks => [ { handler => 'meta', desc => $desc, samples => $samples, %more } ]));
    };
    # Apple: tags with keys that are defined in the sample description
    my @keys = (
        [ 1, 'com.apple.quicktime.detected-face', 1, 'com.apple.quicktime.detected-face' ], [ 2, 'com.apple.quicktime.still-image-time', 0, 65 ],
        [ 3, 'com.apple.quicktime.video-orientation', 0, 66 ], [ 4, 'com.apple.quicktime.location.ISO6709', 0, 1 ], [ 5, 'com.apple.quicktime.live-photo.vitality-score', 0, 23 ],
        [ 6, 'com.example.my-value_x.y', 0, 67 ], [ 7, 'com.example.a b', 0, 77 ], [ 8, 'com.apple.quicktime.', 0, 78 ], [ 9, 'com.example.binary', 0, 13 ],
        [ 10, 'com.example.other', 2, 5 ], [ 11, 'com.example.short', 0 ], [ 12, 'com.example.point', 0, 70 ], [ 13, 'com.example.double', 0, 24 ],
    );
    my $keys = join '', map {
        my ($n, $key, $ns, $type) = @$_;
        my $dtyp = pack('N', $ns) . (!defined $type ? '' : $ns == 1 ? $type : pack('N', $type));
        atom(pack('N', $n), atom('keyd', 'mdta', $key), atom('dtyp', $dtyp), $n == 2 ? atom('setu', atom('dims', pack('NN', 640, 480))) : (), $n == 3 ? atom('abcd', 'x') : ());
    } @keys;
    $keys .= atom(pack('N', 20), atom('dtyp', pack('NN', 0, 1))) . atom(pack('N', 21), atom('keyd', 'fielcom.apple.quicktime.title')) . atom(pack('N', 22), atom('dtyp', "\0\0")) . pack('NNNa4', 100, 23, 50, 'keyd');
    my $face = atom('crec', atom('cits', atom(pack('N', 3), pack('n', 1)), atom(pack('N', 5), pack('f>', 0.5))));
    my @mebx = (
        atom(pack('N', 2), "\xff") . atom(pack('N', 3), pack('n', 0x8001)), atom(pack('N', 4), '+45.1234-076.1234+100.000/'), atom(pack('N', 5), pack('f>', 0.75)),
        atom(pack('N', 6), pack('N', 0xfffffffe)) . atom(pack('N', 7), pack('N', 7)), atom(pack('N', 8), pack('NN', 1, 2)), atom(pack('N', 9), "\xff\xd8\xff"), atom(pack('N', 1), $face),
        atom(pack('N', 10), 'other') . atom(pack('N', 99), 'unknown') . atom('abcd', 'unknown'), atom(pack('N', 12), pack('f>2', 0.5, 0.25)) . atom(pack('N', 13), pack('d>', 1 / 3)),
        pack('N', 4) . 'abcdefgh', pack('N', 400) . "\0\0\0\x02x", atom(pack('N', 2), ''), 'short',
    );
    &$meta('apple', 'mebx', \@mebx, desc => desc('mebx', atom('keys', $keys), atom('btrt', pack('NNN', 1, 2, 3))));
    &$meta('apple_nokeys', 'mebx', \@mebx);
    # different formats of 'gpmd'
    my $kingslim = pack('V6', 11, 11, 7, 2021, 6, 3) . 'ANW1' . float(4202.3, -8142.5, 24.4, 87.9, -0.41, 0.0039, 0.168);
    $kingslim .= "\0" x (76 - length $kingslim) . '&&&&' . ligo_header("\0\0\0\0\x05", 1) . ligo_record(ligo_encrypt(pack('V', 1) . ligo_text(10, 'N:42.382470', 'W:83.389570')));
    my $rove = "\0\0\xf2\xe1\xf0\xeeTT" . xor_with(0xaa, "20191116100901\x0c0119101607085" . "9\x03N55451167E037430041+0157000-000-023-003");
    $rove .= "\xaa" x (320 - length $rove);
    my $fmas = sub {
        my ($ref, $status) = @_;
        my $d = "FMAS" . "\0" x 72 . "\0" x 4 . 'SAMM' . pack('V', 1) . "\0" x 8 . pack('vCCCCCC', 2021, 9, 24, 8, 0, 34, 0) . pack('V', 2) . float(-1.08, -0.069, -0.0107) . $status . $ref . 'Q' .
            pack('CCCvCCvvv', 22, 0, 1, 9769, 41, 38, 3111, 75, 73);
        return $d . "\0" x (180 - length $d);
    };
    my $wolfbox = sub {
        my ($tag, @v) = @_;
        my $d = pack('V26', 1, 0, 0, 0, 4, 16, 42, 0) . "\0" x 72;
        substr($d, $$_[0], length $$_[1]) = $$_[1] foreach [ 0x48, pack('q<q<', 8592, 100) ], [ 0x58, pack('q<q<', 18, 1) ];
        $d = substr($d, 0, 0x48) . pack('q<q<', @v[0,1]) . pack('q<q<', @v[2,3]) . pack('V3', 24, 3, 2024) . "\0" x 20 . pack('a20', $tag);
        $d .= "\0" x (0x9c - length $d) . "\0" x 4 . pack('V3', 12, 16, 42) . "\0" x 4 . pack('q<8', @v[4,5], @v[6,7], 1, 8, @v[8,9]) . pack('q<2', 10, 77);
        return $d;
    };
    my @wolf = (8592, 100, 18, 1, 520896335, 100000, -13774977, 100000, 1000, 10);
    &$meta('gpmd', 'gpmd', [
        $kingslim, $rove, &$fmas('WN', 'A'), &$fmas('ES', 'A'), &$fmas('EN', 'V'), substr(&$fmas('EN', 'A'), 0, 150), &$wolfbox('0' x 16 . 'HYTH', @wolf),
        &$wolfbox('https://www.redtiger', 27020, 1000, 18362, 100, 9431952, 10000, 76190752, 10000, 100, 0), substr(&$wolfbox('0' x 16 . 'HYTH', @wolf), 0, 0xf0), 'DEVC' . "\0" x 20,
    ]);
    # Google Street View camera motion metadata
    my @camm = (
        pack('vv', 0, 0) . float(0.1, -0.2, 0.3), pack('vv', 0, 1) . int32(12345678, 87654321), pack('vv', 7, 2) . float(1.5, 2.5, -3.5), pack('vv', 0, 3) . float(0.01, 9.81, -0.5),
        pack('vv', 0, 4) . float(1, 2, 3), pack('vv', 0, 5) . double(45.123456, -76.654321, 123.456789), pack('vv', 0, 6) . double(1278281701.25) . pack('V', 3) . double(-45.5, 76.25) . float(100.5, 1.5, 2.5, 0.1, 0.2, 0.3, 0.4),
        pack('vv', 0, 7) . float(20, -30, 40),
    );
    push @camm, $camm[2] . $camm[3] . $camm[7], $camm[2] . pack('vv', 0, 9) . 'unknown', $camm[2] . substr($camm[5], 0, 20), pack('vv', 0, 6) . double(4000000000.5) . pack('V', 2) . double(-45.5, 76.25) . float(100, 1.5, 2.5, 0.1, 0.2, 0.3, 0.4),
        pack('vv', 1, 8) . 'unknown', 'X0000.1000Y0000.2000Z-000.3000G0001.0400$GPRMC,000125,V,,,,,000.0,,280908,002.1,N*71~, 794021  ' . "\x0a", 'X0Y0Z0G0.5' . nmea($rmc), 'Xother', "\0\0\0\0";
    &$meta('camm', 'camm', \@camm);
    save('camm_handler.mp4', movie(tracks => [ { handler => 'camm', desc => desc('camm'), samples => \@camm } ]));
    # software that writes "RVMI"
    my @rvmi = ('gReV' . int32(45123456, -76654321, 0) . pack('s<v', 505, 90), 'sReV' . pack('s<3', 12, -34, 1003), 'tReV12345678', 'gReV' . int32(1));
    save('rvmi.mov', movie(tracks => [ { handler => 'data', desc => desc('RVMI'), samples => \@rvmi } ]));
    # Rove, Chigee
    my $jpeg = &hex('ffd8ffdb000401020304ffd9');
    my @ssmd = (double(4530.123, 7615.456) . pack('V', 0) . pack('v', 33) . pack('C6', 23, 11, 28, 12, 34, 56) . &hex('ff010100'), double(4294967295, 0) . "\0" x 16, float(0.1, -0.98, 0.25), $jpeg, 'other');
    &$meta('ssmd', 'ssmd', \@ssmd);
    # subtitles of drones
    my $deg = "\xc2\xb0";
    my @tx3g = (
        'Lat:45.123456 Lon:-76.654321 Alt:123.5 m Yaw:12.5 Pitch:-3 Roll:0.5 GimYaw:1 GimPitch:-90 GimRoll:0', 'Tue 2023-09-12 10:28:07 -0400', 'Tue 2023-09-12 10:28:07+01:30', 'plain subtitle', 'a:b c: d e:f:g', '',
        "HOME(W: 109.318642, N: 40.769371) 2023-09-12 10:28:07\x0aGPS(W: 109.339287, N: 40.768574, 2371.76m)\x0aHDR ISO:100 SHUTTER:1000 EV:-0.7 F-NUM:1.8\x0a" .
            "F.PRY (1.0$deg, -3.7$deg, -59.0$deg), G.PRY (-51.1$deg, 0.0$deg, -58.9$deg)",
        "HOME(E: 9.318642, S: 40.769371)\x0aGPS(E: 9.339287, S: 40.768574, 71m)\x0aF.PRY (1.0$deg, -3.7$deg, -59.0$deg)\x0aF.PRY (x)\x0a\x0aISO:200", 'HOME(E: x)',
    );
    save('tx3g.mp4', movie(tracks => [ { handler => 'sbtl', desc => desc('tx3g', "\0" x 30), samples => [ text_samples(@tx3g), 'x' ] } ]));
    # TomTom: preview image
    save('tomtom_preview.mp4', movie(tracks => [ { handler => 'sbtl', desc => desc('text'), samples => [ pack('NN', 5, 8 + length $jpeg) . $jpeg, pack('NN', 5, 7) . $jpeg, 'x' ] } ]));
    # CR3: JPEG image
    my $visual = sub { my ($type, @atoms) = @_; return atom($type, "\0" x 6, pack('n', 1), "\0" x 16, pack('nnNNNn', 640, 480, 0x480000, 0x480000, 0, 1), "\0" x 32, pack('nn', 24, 0xffff), @atoms) };
    save('jpeg.mp4', movie(tracks => [ { handler => 'vide', desc => &$visual('CRAW', atom('JPEG', "\0" x 4)), samples => [ $jpeg, 'no image' ] } ]));
    # H.264 video with a time code in SEI messages
    my $sei = "\x06\x05\x2a" . &hex('17ee8c60f84d11d98cd60800200c9a66') . 'MDPM' . "\x04" . &hex('18 00 20 26 12') . &hex('19 22 14 08 00') . &hex('b1 32 2e 33 30') . &hex('70 02 28 00 0a') . "\x80";
    my $nal = sub { my $n = shift; return join '', map { $n == 4 ? pack('N', length $_) . $_ : $n == 2 ? pack('n', length $_) . $_ : pack('C', length $_) . $_ } @_ };
    my $avcc = sub { my $n = shift; return atom('avcC', pack('C5', 1, 100, 0, 41, 0xfc | $n - 1), "\xe0\0") };
    save("h264_$_.mp4", movie(tracks => [ { handler => 'vide', desc => &$visual('avc1', &$avcc($_)), samples => [ &$nal($_, "\x09\x10", $sei), &$nal($_, $sei, "\x41abc"), &$nal($_, "\x41abc") . pack('N', 1000), 'x' ] } ])) foreach 1, 2, 4;
    save('h264_none.mp4', movie(tracks => [ { handler => 'vide', desc => &$visual('avc1'), samples => [ &$nal(4, $sei) ] } ]));
    # formats that aren't known
    &$meta('unknown', 'abcd', [ 'one', 'two' ]);
    save('unknown_data.mp4', movie(tracks => [ { handler => 'data', desc => desc('priv'), samples => [ 'one', 'two' ] } ]));
    # sound
    save('sound.mp4', movie(tracks => [ { handler => 'soun', desc => atom('mp4a', "\0" x 6, pack('n', 1), "\0" x 8, pack('nnNN', 2, 16, 0, 44100 << 16)), samples => [ 'one', 'three', 'five' ] } ]));

    # tables with the samples
    my @one = map { pack('vv', 0, 2) . float($_, $_ / 2, -$_) } 1..9;
    my %camm = (desc => desc('camm'), samples => \@one);
    save("tables_$$_[0].mp4", movie(tracks => [ { %camm, @$_[1..$#$_] } ])) foreach
        [ 'chunks', chunk => 4 ], [ 'one_chunk', chunk => 20 ], [ 'same', sizes => 'same' ], [ '8bit', sizes => 8, chunk => 2 ], [ '16bit', sizes => 16 ], [ '4bit', sizes => 4, samples => [ map { substr $_, 0, 15 } @one ] ],
        [ 'co64', co64 => 1 ], [ 'times', delta => [ 2, 500, 3, 250, 1, 0 ], scale => 100 ], [ 'no_times', stbl => { stts => '' } ], [ 'zero_time', delta => [ 1, 5, 0, 7, 8, 100 ] ], [ 'scale', scale => 1 ],
        [ 'no_stsc', stbl => { stsc => '' } ], [ 'no_stsz', stbl => { stsz => '' } ], [ 'empty_stsz', stbl => { stsz => full('stsz', 0, 0, pack('NN', 0, 5)) } ], [ 'empty_stz2', stbl => { stsz => full('stz2', 0, 0, pack('NN', 4, 5)) } ],
        [ 'no_stco', stbl => { stco => '' } ], [ 'empty_stsc', stbl => { stsc => full('stsc', 0, 0, pack('N', 0)) } ],
        [ 'few_sizes', stbl => { stsz => full('stsz', 0, 0, pack('NNN*', 0, 3, 16, 16, 16)) } ], [ 'many_sizes', stbl => { stsz => full('stsz', 0, 0, pack('NNN*', 0, 11, (16) x 11)) } ],
        [ 'too_many', stbl => { stsz => full('stsz', 0, 0, pack('NN', 16, 100000001)) } ], [ 'bad_stsc', stbl => { stsc => full('stsc', 0, 0, pack('N*', 5, 1, 1, 1)) } ], [ 'bad_stts', stbl => { stts => full('stts', 0, 0, pack('N*', 5, 1, 1)) } ],
        [ 'large_chunks', stbl => { stsc => full('stsc', 0, 0, pack('N*', 1, 1, 2, 1)) } ], [ 'outside', offset => 1000000 ], [ 'end', offset => 800 ], [ 'short_table', stbl => { stsz => full('stsz', 0, 0, pack('NNN*', 0, 9, 16, 16)) } ];
    # two tracks: the second one gets the format of its own
    save('tracks.mp4', movie(tracks => [ { %camm }, { handler => 'text', desc => desc('text'), samples => [ text_samples(nmea($rmc)) ] }, { handler => 'data', desc => desc('RVMI'), samples => \@rvmi }, { %camm, samples => [ $camm[5] ] } ]));
}

#------------------------------------------------------------------------------
# boxes with a track

sub boxes {
    my @top = map { movie(before => $_) } ();
    my $top = sub { my ($name, @atoms) = @_; save("$name.mp4", movie(before => join '', @atoms)) };
    # places at and near zero (small negative numbers must become 0 and not -0)
    my $loci = sub { my $n = 0; return map { atom('loci', pack('Nn', 0, 0x55c4), 'Place' . ++$n, "\0", pack('Cl>3', $n % 4, @$_), "Earth\0note\0") } @_ };
    &$top('places', atom('moov', atom('udta', &$loci([ 0, 0, 0 ], [ -1, 1, -2 ], [ -0x8000, 0x8000, -0x10000 ]))));
    # Ricoh: records without data, and more records than there are
    my $ricoh = sub { my ($type, $count, $len, $data, $order) = @_; return atom($type, pack('Nnna2', $count, 0, $len, $order || "\x01\x23"), "\0" x 6, $data) };
    save('ricoh_empty.mov', atom('ftyp', "qt  \0\0\0\0qt  "), atom('moov', mvhd(20000), atom('udta', &$ricoh('RDTA', 3, 0, 'x' x 40), &$ricoh('RDTB', 9, 16, pack('n*', 1..16)),
        &$ricoh('RDTG', 2, 8, pack('v*', 1..8), "\x23\x01"))));
    # DuDuBell, VSYS
    my $gps0 = sub { my ($lat, $lon, $alt, $spd, $trk, @date) = @_; return double($lat, $lon) . pack('l<vC6CC3', $alt, $spd, @date, $trk, 1, 1, 0) };
    my @gps0 = (&$gps0(4530.123, -7615.456, 123, 45, 60, 23, 11, 28, 12, 34, 56), &$gps0(-4530.123, 7615.456, -12, 45, 60, 23, 11, 28, 12, 34, 57), &$gps0(9001, 0, 0, 0, 0, (0) x 6), &$gps0(4530, 7615, 0, 0, 0, (0) x 6));
    my @gsen = map { pack('c3', @$_) } [ 16, -8, 1 ], [ 0, 0, -16 ], [ 127, -128, 5 ];
    &$top('gps0', atom('gps0', @gps0), atom('gsen', @gsen));
    &$top('gps0_one', atom('gps0', $gps0[0]), atom('gsen', $gsen[0]));
    &$top('gps0_short', atom('gps0', substr($gps0[0], 0, 30)), atom('gsen', @gsen, 'x'), atom('gps0', @gps0, 'xyz'));
    # Lamax S9
    my $lamax = sub { my $sec = shift; my $d = pack('n', 0x135) . "\xf2\xe1\xf0\xeeTT" . xor_with(0xaa, "201911161009${sec}\x0c011910160708" . "59\x03N55451167E037430041+0157000-000-023-003"); return $d . "\xaa" x (311 - length $d) };
    # (the first two bytes must be 0 for Process_text)
    my @lamax = map { "\0\0" . substr(&$lamax($_), 2) } '01', '02', '03', '04';
    &$top('gps0_text', atom('gps0', @lamax), atom('gps0', @lamax[0..2], 'x' x 311), atom('gps0', &$lamax('05')));
    # Pittasoft
    my @gf = map { pack('Ns>3', @$_) } [ 0, 10, -20, 1000 ], [ 100, 11, -21, 999 ], [ 0xffffffff, 1, 2, 3 ], [ 200, 1, 2, 3 ];
    my $log = join '', map { my ($t, $s) = @$_; "[$t]" . nmea($s) } [ 1609459200000, 'GPRMC,120000.00,A,4530.123,N,07615.456,W,12.5,270.5,010121,,,A' ], [ 1609459200000, 'GPGGA,120000.00,4530.123,N,07615.456,W,1,08,0.9,100.5,M,-30.0,M,,' ],
        [ 1609459201000, 'GPRMC,120001.00,A,4530.124,S,07615.457,E,,,010121,,,A' ], [ 1609459201000, 'GPGSA,A,3,04' ], [ 1609459202000, 'GPRMC,120002.00,V,,,,,,,010121,,,N' ], [ 1609459203000, 'GPGGA,120003.00,4530.123,N,07615.456,W,1,,,,M,,M,,' ],
        [ 1609459204000, 'GPRMC,120004,A,30.123,N,15.456,W,,1.5,010199,,,A' ];
    my $denver = join "\n", '210318073213[1][N][52200970][E][006362321][+00152][100][00140][C000000]+000+000+000+000+000+000', '210318073214[1][S][52200970][W][006362321][-00152][][][0012]+100-020+003', '210318073215[0][N][52200970][E][006362321][+00152][100][00140][C000000]+000',
        '210318073216[1][N][52200970][E][006362321][][005][000][C]+001', '';
    my $sttm = atom('sttm', pack('NN', 374, 3161170688));
    &$top('pittasoft', atom('free', $sttm, atom('3gf ', @gf), atom('gps ', $log, "\0\0"), atom('ptnm', "\0\0\0\0name\0")));
    &$top('pittasoft_order', atom('free', atom('gps ', $log), $sttm), atom('free', atom('3gf ', $gf[0])), atom('free', atom('gps ', $denver)));
    &$top('log', atom('udat', $log, "\0\0"), atom('udat', $denver), atom('udat', "\0\0"), atom('udat', 'nothing'));
    # Nextbase
    my $fix = sub { my %f = @_; return '{' . join(',', map { "\"$_\":" . ($f{$_} =~ /^-?[\d.]+$/ ? $f{$_} : "\"$f{$_}\"") } sort keys %f) . '}' };
    my $json = '{"cameraModel":"NBDVR622GW","gpsData":[' . join(',', &$fix(gpsStatus => 'A', datetime => '2021-03-05T12:34:56.000Z', lat => 51.5, lon => -0.12, speed => 12.5, bearing => 270, xAcc => 0.1, yAcc => -0.2, zAcc => 1),
        &$fix(gpsStatus => 'V', lat => 1), &$fix(gpsStatus => 'A', lat => 1), &$fix(lat => 1), '5', &$fix(gpsStatus => 'A', xAcc => 1, yAcc => 2)) . ']}';
    my $lines = sub { my $s = base64(shift); $s =~ s/(.{76})/$1\n/g; return $s };
    &$top('nextbase', atom('gdat', &$lines($json)), atom('gdat', &$lines('{"gpsData":5}')), atom('gdat', &$lines('{"cameraModel":"x"}')), atom('gdat', 'x'));
    my $nbmt = "\0\0\0\x0020220905164033\0\0" . pack('v', 2) . pack('v*', map { $_ & 0xffff } 41, -70, -184, 24, 2034, -166, -156, -24, -168, -24, 1985, -189);
    &$top('nbmt', atom('nbmt', "$nbmt\0" . nmea($rmc) . nmea('GPGGA,080952.500,5207.9097,S,00505.5175,W,1,08,1.2,34.5,M,47.0,M,,') . '$OTHER,5'), atom('nbmt', nmea($gga)), atom('nbmt', 'nothing'));
    # Kenwood
    my $kenwood = join '', map { "\xfe\xfe$_" } '20230107111914.20230107111915.N47377053W122099014+0058000+006+009+004+002+009+005', '20230107111915.20230107111916.S47377053E122099014+0058000+006+009+0', '20230107111916.x', 'x',
        '20230107111917.20230107111915.x', '20230107111918.20230107111915.N47377053W122099014x', '20230107111919.20230107111915.N47377053W122099014-005800';
    &$top('kenwood', atom('udta', 'VIDEO', 'U' x 22, $kenwood));
    # 70mai
    my $mai = sub { my ($t, $spd, $ns, $lat, $ew, $lon) = @_; return pack('VVVVaVaVa10', 1, 1, $t, $spd, $ns, $lat, $ew, $lon, '') };
    my $end = "\0" x 40;
    save('70mai.mp4', movie(after => atom('GPS ', &$mai(5, 12500, 'N', 4530123, 'W', 7615456), &$mai(6, 0, 'S', 4530123, 'E', 7615456), $end)));
    save('70mai_end.mp4', movie(after => atom('GPS ', &$mai(5, 12500, 'N', 4530123, 'W', 7615456), &$mai(6, 0, 'S', 4530123, 'E', 7615456)), before => atom('GPS ', &$mai(5, 1, 'N', 1, 'E', 2))));
    # TomTom
    my $rec = sub { my ($type, $data) = @_; return pack('C', $type) . $data };
    my $gps = sub { my $n = shift; return &$rec(5, double(1551772378.999 + $n) . pack('V', 3) . double(0.02, 242, 48.0254203, 7.8497567 + $n, 0, 45.69, 13.34, 17.218, 17.218) . pack('v8', 0, 0, 0, 32760, 5, 0, 0, 0)) };
    my @ttad = (&$rec(0xff, pack('V', 0)), &$rec(0, int32(100, -200, 300)), &$rec(1, int32(98000)), &$rec(2, int32(806, 8124, -4323)), &$rec(3, int32(12, 34, -981)), &$gps(0), &$rec(0xff, pack('V', 100)), &$rec(3, int32(13, 35, -982)), &$gps(1));
    my $ttad = sub { return atom('TTAD', 'x' x 76, @_) };
    my $user = sub { return atom('udta', atom('TTMD', @_)) };
    save('tomtom.mp4', movie(moov => &$user(&$ttad(@ttad), atom('TTHL', "\0" x 10))));
    save('tomtom_sync.mp4', movie(moov => &$user(&$ttad('abc', @ttad, &$rec(7, 'junk'), &$rec(0xff, pack('V', 9999)), &$rec(0xff, pack('V', 200)), &$rec(3, int32(1, 2, 3)), &$rec(4, 'xx'), &$gps(2)))));
    save('tomtom_bad.mp4', movie(moov => &$user(&$ttad('x' x 300), &$ttad(), atom('TTAD', 'x' x 75), &$ttad($ttad[0], substr($gps->(1), 0, 50)))));
    save('tomtom_all.mp4', movie(moov => &$user(&$ttad(@ttad, @ttad[1..4]))));
    # Garmin
    my $drive = sub { my ($t, $spd, $lat, $lon) = @_; return pack('Nn', $t, $spd) . "\0" x 6 . pack('l>l>', $lat, $lon) };
    save('garmin.mp4', movie(moov => uuid('9b630f8d637440ec8204bc5ff5091728', "\0" x 17, &$drive($secs, 35, 536870912, -1073741824), &$drive($secs + 1, 36, -536870912, 1073741824), &$drive($secs + 2, 0, -2147483648, -2147483648), 'rest')));
    # 360Fly
    my $fly = sub { my ($type, $mode, $t, $data) = @_; return pack('CC', $type, $mode) . pack('NN', 0, $t) . pack('a22', $data) };
    my @fly = (&$fly(1, 2, 1000000, pack('f>3', 0.1, 0.2, 0.3)), &$fly(2, 1, 1000000, pack('f>3', 1, 2, 3)), &$fly(3, 1, 1000000, pack('f>3', 11, 12, 13)), &$fly(5, 16, 2000000, pack('f>3nnn', 45.5, -76.25, 100.5, 1000, 12345, 981)),
        &$fly(6, 1, 2500000, pack('f>3', 0.1, 0.2, 0.3)), &$fly(250, 0, 2500000, pack('f>3', 0.5, 0.6, 0.7)), &$fly(9, 1, 3000000, 'unknown'), &$fly(5, 16, 3000000, pack('f>3nnn', -45.5, 76.25, 100, 0, 0, 0)));
    &$top('360fly', uuid('efe1589abb7749ef809527759eb1dc6f', @fly, 'rest'));
    # (Kodak also writes these)
    &$top('uuid_unknown', uuid('00112233445566778899aabbccddeeff', 'x' x 20));
}

#------------------------------------------------------------------------------
# trailers

# Trailer of Insta360 cameras: records with their footers, then the magic number
sub insta360 {
    my ($size, @records) = @_;
    my $data = '';
    $data .= $$_[1] . pack('vV', $$_[0], length $$_[1]) foreach @records;
    # (the footer of the last record is a part of the end)
    my $len = length($data) + 72;
    return $data . "\0" x 32 . pack('VV', $size || $len, 3) . '8db42d694ccc418790edff439fe026bf';
}

sub insta_records {
    my @accel20 = map { pack('Q<v6', 199000000 + $_ * 1000, 0x8000 + 100 * $_, 0x7fdf, 0x7ffe, 0x7ffe, 0x8001, 0x8000) } 1..3;
    my @accel56 = map { pack('Q<d<6', 194000 + $_ * 1000, 0.0125 * $_, 0.72, -0.99, -0.13, -0.01, 0.2) } 1..3;
    my $gps = sub { my ($n, $status, $ns, $ew, $ms) = @_; return pack('VVvaa8aa8aa8a8a8', 1551772378 + $n, 5, $ms || 0, $status, double(48.0254), $ns, double(7.8497), $ew, double(10.5), double(123.25), double(456.5)) };
    my $jpeg = &hex('ffd8ffdb000401020304ffd9');
    my @maker = map { pack('CC', $$_[0], length $$_[1]) . $$_[1] } [ 0x0a, 'IAE1234567' ], [ 0x12, 'Insta360 ONE X' ], [ 0x1a, 'v1.17.16_build1' ], [ 0x2a, '2_1000_1520_1520' ];
    my $tiff = pack('VV', 1, 0) . "\x01" . "\0" x 7 . pack('VV', 4, 3) . "\0" x 16 . 'abcdefghijkl';
    substr($tiff, 4, 4) = pack('V', length $tiff);
    return {
        preview => [ 0x200, $jpeg ], tiff => [ 0x200, $tiff ], other => [ 0x200, "\0\0\x01\x34xyz" ], accel20 => [ 0x300, join '', @accel20 ], accel56 => [ 0x300, join '', @accel56 ],
        both20 => [ 0x300, join('', map { pack('Q<v6', $_, (0x8001) x 6) } 1..14) ], both56 => [ 0x300, join('', map { pack('Q<d<6', $_, 0.5, 1..5) } 1..5) ], exposure => [ 0x400, pack('Q<d<', 1000, 0.008) . pack('Q<d<', 1033, 0.0165) ],
        bad => [ 0x400, 'x' x 17 ], times => [ 0x600, pack('Q<Q<', 1000, 1033) ], unknown => [ 0x900, 'unknown' ], maker => [ 0x101, join '', @maker ], short_maker => [ 0x101, $maker[0] . "\x12\x40Insta" ],
        gps => [ 0x700, join '', &$gps(0, 'A', 'N', 'E'), &$gps(1, 'A', 'S', 'O', 250), &$gps(2, 'V', ' ', ' '), &$gps(3, 'V', 'N', 'W'), &$gps(4, 'A', 'N', 'W', 7), 'rest' ], bad_gps => [ 0x700, &$gps(5, 'A', 'N', 'E') . &$gps(6, 'A', 'X', 'E') . &$gps(7, 'A', 'N', 'E') ],
    };
}

# A JPEG image, for trailers
my $image = pack 'H*', 'ffd8ffe000104a46494600010101004800480000ffdb004300' . '01' x 64 . 'ffc0000b080001000101011100ffc40014000100000000000000000000000000000009ffc40014100100000000000000000000000000000000ffda0008010100003f002a9fffd9';

sub trailers {
    my $r = insta_records();
    my @some = @$r{qw(maker preview accel20 exposure times gps)};
    save('insta360.insp', $image, insta360(0, @some));
    save('insta360_all.insp', $image, insta360(0, @$r{qw(short_maker tiff other accel56 both20 both56 bad unknown bad_gps)}));
    save('insta360_size.insp', $image, insta360(100000, @some));
    save('insta360_many.insp', $image, insta360(0, [ 0x300, join '', map { pack('Q<v6', 199000000 + $_, (0x8001) x 6) } 1..20001 ], $some[5]));
    save('insta360_part.insp', $image, insta360(200, @some));
    # with a table of the records
    my $pos = 0;
    my $table = join '', map { my $p = $pos; $pos += length($$_[1]) + 6; pack('vVV', $$_[0], length $$_[1], $p) } @some[0,1,2,4,5];
    save('insta360_table.insp', $image, insta360(0, @some, [ 0, "\0" x 10 . $table . pack('vVV', 0x300, 5, 100000) ]));
    save('insta360_empty.insp', $image, insta360(0, @some, [ 0, '' ]));
    save('insta360.mp4', movie(), insta360(0, @some));
    save('insta360_box.mp4', movie(after => atom('inst', insta360(0, @some))));
    save('insta360_box_after.mp4', movie(after => atom('inst', insta360(0, @some)) . atom('free', 'x' x 10)));

    # Auto-Vox: RIFF chunks
    my $chunk = sub { my ($id, @data) = @_; my $d = join '', @data; return pack('a4V', $id, length $d) . $d };
    my $gps0 = sub { my ($lat, $lon, $ns, $ew, $t) = @_; return 'AITG' . double($lat, $lon) . &hex('ffff0000') . pack('vC6CCCCV', 56, 119, 10, 26, 12, 18, 40, 141, $ns, $ew, 0x40, $t) };
    my $gsen = sub { my ($t, @a) = @_; return 'AITS' . pack('c3', @a) . "\xff" . pack('V', $t) };
    my @riff = (&$chunk('gpsa', &hex('0120000008030208')), &$chunk('gps0', &$gps0(4530.123, 7615.456, 1, 2, 1833), &$gps0(4530.123, 7615.456, 2, 1, 2833), &$gps0(1, 2, 0, 0, 0)), &$chunk('gsen', &$gsen(200, 26, 13, 5), &$gsen(400, -26, -13, -5), &$gsen(0, 0, 0, 0)), &$chunk('gsea', "\0" x 20));
    save('autovox.mov', movie(), @riff);
    save('autovox_end.mov', movie(), @riff, "\0" x 20);
    save('autovox_bad.mov', movie(), @riff[0,1], &$chunk('gps0', &$gps0(9100, 2, 0, 0, 0), 'x' x 40), &$chunk('gps0', 'x' x 100), &$chunk('gsen', 'x' x 100), 'ab' . "\x01" x 6);
    save('autovox_truncated.mov', movie(), @riff[0..1], pack('a4V', 'gsen', 1000), 'x' x 20);

    # Kenwood
    my $ken = sub { my ($sec, $lat, $lon, $spd, @acc) = @_; return "GPSDATA--202407111204$sec" . join '', map { substr("$_" . '0' x 14, 0, 14) } $lat, $lon, $spd, '.0', @acc };
    my @ken = (&$ken('12', 'N50.61238606', 'E8.702718098', '33.0', '0.0199', '-0.0900', '-0.1400'), &$ken('13', 'S50.61238606', 'W8.702718098', '33.0', '0.0199', '-0.0900', '-0.1400'), &$ken('14', 'N50.61238606', 'E8.702718098', 'x', '0.0199', '-0.0900', 'x'));
    save('kenwood.mp4', movie(), 'C' x 22, @ken, 'GPSDATA--none', 'x' x 200);
    save('kenwood_end.mp4', movie(), 'C' x 22, $ken[0], substr($ken[1], 0, 60));
    save('kenwood_none.mp4', movie(), 'C' x 14, @ken);

    # LigoGPS
    my $ligo = ligo_header("\0\0\0\0\x05", 1) . join '', map { ligo_record(ligo_encrypt(pack('V', 7) . ligo_text($_, 'N:42.382470', 'W:83.389570'))) } 10..12;
    my $skip = pack('N', length($ligo) + 16) . 'skip' . $ligo;
    save('ligo.mp4', movie(), $skip, '&&&&', pack('N', length($skip) + 8));
}

#------------------------------------------------------------------------------
# LigoGPS

# Text of a record
sub ligo_text {
    my ($sec, $lat, $lon, $more, $date) = @_;
    return ($date || '2022/09/19 12:45:') . sprintf('%.2d', $sec) . " $lat $lon 46.93 km/h x:-0.000 y:0.990 z:-0.010" . (defined $more ? $more : ' A:269.2 H:245.5');
}

# Header of the records
sub ligo_header { my ($flags, $n) = @_; return "LIGOGPSINFO$flags" . pack('V', $n) }

# Record with a size of 0x84 bytes
sub ligo_record { my $data = shift; return pack 'a132', '####' . pack('V', length $data) . $data }

# Encrypt the text of a record: each group of 4 characters has a byte for the encryption in front
sub ligo_encrypt {
    my @text = unpack 'C*', shift;
    my @masks = ([ undef, 1, 6, 0x18 ], [ 3, undef, 4, 0x18 ], [ 3, 0xc, undef, 0x10 ], [ 1, 6, 0x18, undef ]);
    my @out;
    while (@text >= 4) {
        my @group = splice @text, 0, 4;
        my ($space) = grep { $group[$_] == 0x20 } 0..3;
        my ($byte, @data);
        if (defined $space) {
            $byte = 0x40 + 0x20 * $space;
            foreach (grep { $_ != $space } 0..3) {
                my ($mask, $c) = ($masks[$space][$_], $group[$_] ^ 0x20);
                $byte |= $c & $mask;
                push @data, $c & ~$mask;
            }
        } else {
            $byte = 0xc0;
            foreach ([ 0, 1 ], [ 1, 2 ], [ 2, 0xc ]) {
                my ($i, $mask) = @$_;
                my $c = $group[$i] ^ 0x20;
                $byte |= $c & $mask;
                push @data, $c & ~$mask;
            }
            $byte |= $group[3] & 0x30;
            push @data, ($group[3] & ~0x30) ^ 0x20;
        }
        push @out, $byte, @data;
    }
    push @out, $_ & 0x13, $_ & ~0x13 foreach @text;
    return pack 'C*', @out;
}

# Replace the characters from '0' to '_'
sub ligo_encipher {
    my ($text, $step) = @_;
    $text =~ s/([0-_])/chr(0x30 + (ord($1) - 0x30) * $step % 0x30)/ge;
    return $text;
}

sub ligo {
    my $skip = sub { my ($flags, @records) = @_; return atom('skip', ligo_header($flags, 1), @records) };
    my $file = sub { my ($name, @atoms) = @_; save("$name.mp4", movie(before => join '', @atoms)) };
    my $encrypted = sub { return ligo_record(ligo_encrypt(pack('V', 7) . ligo_text(@_))) };
    my @records = (
        &$encrypted(10, 'N:42.382470', 'W:83.389570'), &$encrypted(11, 'S:42.382470', 'E:83.389570', ''), &$encrypted(12, 'N:-42.382470', 'E:-83.389570', ' M:12.5'), &$encrypted(13, 'N:4238.2470', 'W:8338.9570'),
        &$encrypted(14, '?:42.382470', '?:83.389570'), &$encrypted(15, 'N:92.382470', 'W:83.389570'), &$encrypted(16, 'X:42.382470', 'W:83.389570'), ligo_record("\x20" . 'x' x 20), ligo_record("\xc0abc"), ligo_record("\x41ab"), ligo_record('abc'),
        ligo_record(ligo_encrypt(pack('V', 8) . "2022/09/19 12:45:17 N:42.382470 W:83.389570 46.93 km/h x:1\ty:2\tz:3 H:1")),
    );
    &$file('encrypted', &$skip("\0\0\0\0\x05", @records));
    &$file('encrypted_not_fuzzed', &$skip("\0\0\0\0\x14", @records[0..3]));
    my @plain = map { pack('a132', "\x01\0\0\0" . ligo_text($_, 'N:42.382470', 'W:83.389570')) } 20..22;
    &$file('plain', &$skip("\0\0\0\0\x05", $plain[0], "\0" x 132, @plain[1,2], 'rest'));
    &$file('empty', &$skip("\0\0\0\0\x05"), atom('skip', "LIGOGPSINFO\0"));
    # enciphered: the numbers are found from the changes of the seconds
    my $enciphered = sub { my ($n, $step, @text) = @_; return pack('a132', '####' . pack('vv', $n, 0x34a0) . ligo_encipher(ligo_text(@text), $step)) };
    my $n = 0;
    &$file('enciphered', &$skip("\0\0\0\0\x0d", map { &$enciphered($n++, 5, $_, 'N:42.382470', 'W:83.389570') } 4, 5, 5, 7..20));
    &$file('enciphered_signs', &$skip("\0\0\0\0\x0d", map { &$enciphered($n++, 7, $_, 'N:-42.382470', 'E:-83.389570') } 4..20));
    &$file('enciphered_gaps', &$skip("\0\0\0\0\x0d", map { &$enciphered($n++, 11, $_ % 60, 'S:42.382470', 'E:83.389570') } grep { $_ % 7 } 4..40), &$skip("\0\0\0\0\x0d", &$enciphered(5, 11, 1, 'N:42.382470', 'W:83.389570')));
    &$file('enciphered_few', &$skip("\0\0\0\0\x0d", map { &$enciphered($n++, 5, $_, 'N:42.382470', 'W:83.389570') } 4..9));
    &$file('enciphered_year', &$skip("\0\0\0\0\x0d", map { &$enciphered($n++, 5, $_, 'N:42.382470', 'W:83.389570', '', 'A022/09/19 12:45:') } 4..20));
    # JSON
    my $json = sub { my %j = @_; return 'LIGOGPSINFO {' . join(', ', map { "\"$_\": \"$j{$_}\"" } sort keys %j) . '}' };
    my %fix = (Hour => 23, Minute => 10, Second => 22, Year => 2023, Month => 12, Day => 28, status => 'A', NS => 'N', EW => 'E', Latitude => '45.123456', Longitude => '76.654321', Speed => '12.5', GsensorX => '000', GsensorY => '001', GsensorZ => '-02',
        MHour => 18, MMinute => 10, MSecond => 22, MYear => 2023, MMonth => 12, MDay => 28, OLatitude => '45.1', OLongitude => '76.6');
    my @json = (&$json(%fix), &$json(%fix, status => 'V'), &$json(%fix, Second => 23, NS => 'S', EW => 'W'), &$json(status => 'A'), &$json(Speed => 1), 'LIGOGPSINFO {bad}', &$json(status => 'A', Speed => 0, GsensorX => 1, Year => 1), &$json(status => 'A', Latitude => 1, Longitude => 0));
    my $padded = join '', map { pack 'a512', $_ } @json;
    &$file('json', atom('udta', $padded));
    &$file('gku', atom('udta', pack('V', 36), 'abcd__V35AX_QVDATA__', "\0" x 12, $padded), atom('udta', pack('V', 4000000), 'abcd__V35AX_QVDATA__'), atom('udta', pack('V', 5), 'abcd__V35AX_QVDATA__', $padded));
}

#------------------------------------------------------------------------------
# GM

sub gm {
    my $values = sub { my ($id, $format, $size, $val) = @_; return pack("a4a4a$size", $id, $format, $val) };
    my @mrlv = (&$values('time', 'time', 32, '12-34-56'), &$values('date', 'date', 32, '2020-07-04'), &$values('ltim', 'time', 32, '08-34-56'), &$values('ldat', 'date', 32, '2020-07-04'), &$values('tstm', 'tstm', 8, pack('Q>', 15938660961234567)),
        &$values('zone', 'tmzn', 32, 'EST5EDT'), &$values('lang', 'lang', 64, 'en_US'), &$values('unit', 'strs', 64, 'usim'), &$values('swvs', 'strl', 256, '1.2.3'), &$values('flap', 'focc', 4, 'abcd'), &$values('cntr', "kvp\0", 320, 'x'));
    my $channel = sub {
        my ($n, $name, $units, %c) = @_;
        return pack('NNNa64NQ>l>l>d>d>d>d>a64a64', $n | 0x10000000, $c{type} || 1, $c{num} || 5, $units, 7, $c{interval} || 1000000, $c{min} || 0, defined $c{max} ? $c{max} : 100, 0, 200.5, $c{mult} || 0.5, $c{offset} || 0, $name, "$name description");
    };
    my @names = ([ 'Latitude', "\xc2\xb0", mult => 1e-7 ], [ 'Longitude', "\xc2\xb0", mult => 1e-7 ], [ 'Altitude', 'm', offset => -10 ], [ 'Heading', "\xc2\xb0", mult => 0.0001 ], [ 'Speed', 'kph', mult => 0.01 ], [ 'RPM', 'rpm', mult => 0.25 ], [ 'Gear', '', mult => 1, max => 14 ],
        [ 'Coolant Temp', "\xc2\xb0C", mult => 0.1, offset => 273.15 ], [ 'Oil Pressure', 'kPa', mult => 1000 ], [ 'YawRate', "\xc2\xb0/sec", mult => 0.01, min => -100, max => 150 ], [ 'Fuel Level', '%', mult => 0.01 ], [ 'Fuel Capacity', 'ltr', mult => 0.001 ],
        [ 'LateralAcceleration', 'G', mult => 0.01 ], [ 'New Value', 'km/h ("x")', min => -5, max => 0x8000005 ], [ 'Distance', 'km', mult => 1.5 ], [ 'Travel', 'mm', mult => 0.001 ]);
    my @channels = map { &$channel($_ + 1, @{$names[$_]}) } 0..$#names;
    my $time = sub { return pack('Q>', $_[0] * 10000000) };
    my $abs = sub { my ($n, $val, $t) = @_; return pack('Nl>', 0xc0000000 | $n, $val) . &$time($t) };
    my $diff = sub { my ($n, $val, $t) = @_; return pack('NN', 0x40000000 | ($n & 0x3f) << 24 | ($val & 0xffffff), $t * 10000000) };
    my @marl = (
        join('', &$abs(1, 7853981, 0.5), &$abs(2, -13382300, 0.5), &$abs(3, 250, 0.5), &$diff(1, 12345, 0), &$diff(1, 500, 0.1), &$diff(1, -20, 0), &$diff(1, 3, 0.1), &$diff(1, 5, 0.01), &$diff(1, 1, 0)),
        join('', &$abs(7, 13, 1), &$diff(0, 1, 0.5), &$diff(3, -5, 0), &$diff(2, 7, 0), &$diff(1, 9, 0.25), &$diff(1, 9, 0), &$diff(1, 9, 0), &$abs(5, 1234, 1.5), &$diff(-4, 10, 0), &$diff(-30, 1, 0), &$diff(20, 1, 0), &$abs(99, 1, 5), "\0" x 8, &$abs(14, 5, 2), "\xff" x 8, &$abs(1, 5, 9)),
        &$abs(16, 5, 3) . substr(&$abs(15, 5, 4), 0, 8), &$abs(4, 65535, 4) . 'rest',
    );
    my $desc = sub { my ($dict, @v) = @_; return atom('marl', "\0" x 6, pack('n', 1), atom('mrlh', pack('nn', 1, 2)), atom('mrlv', @v), $dict) };
    my $movie = sub { my ($name, $desc, @samples) = @_; save("$name.mp4", movie(tracks => [ { handler => 'ctbx', desc => $desc, samples => \@samples, delta => 500 } ])) };
    &$movie('pdr', &$desc(atom('mrld', @channels), @mrlv), @marl);
    &$movie('pdr_some', &$desc(atom('mrld', @channels[2,6]), @mrlv[0..3]), @marl);
    &$movie('pdr_none', &$desc('', @mrlv[0,1], substr($mrlv[2], 0, 20)), @marl);
    &$movie('pdr_channel0', &$desc(atom('mrld', $channels[0], &$channel(0, 'Zero', 'm'))), @marl);
}

#------------------------------------------------------------------------------
# GoPro records in the media data

sub gopro {
    my $klv = sub { my ($tag, $type, $size, $n, $data) = @_; return pack('a4aCn', $tag, $type, $size, $n) . $data . "\0" x (-length($data) % 4) };
    my $list = sub { my ($tag, @data) = @_; my $data = join '', @data; return &$klv($tag, "\0", 1, length $data, $data) };
    my $record = sub { my $data = join '', @_; return "GP\x06\0" . pack('N', length $data) . "\0" x 8 . $data };
    my $gps = sub {
        my $n = shift;
        return &$list('DEVC', &$klv('DVID', 'L', 4, 1, pack('N', 1)), &$klv('DVNM', 'c', 1, 11, 'Hero6 Black'), &$list('STRM', &$klv('STNM', 'c', 1, 3, 'GPS'), &$klv('GPSU', 'U', 16, 1, "2101$n" . '120000.000'),
            &$klv('SCAL', 'l', 4, 5, pack('l>*', 10000000, 10000000, 1000, 1000, 100)), &$klv('GPS5', 'l', 20, 2, pack('l>*', 451234567 + $n, -761234567, 100500, 12500, 1300, 451234568 + $n, -761234568, 100600, 12600, 1310))));
    };
    my @records = map { &$record(&$gps($_)) } 10..13;
    my $free = gps_blocks()->{'03'}[0];
    save('mdat.mp4', movie(mdat => 'x' x 1000 . $records[0] . $records[1] . 'x' x 40000 . $records[2] . 'y' x 100));
    # (these are only found if the whole file is scanned)
    save('trailer.mp4', movie(mdat => 'x' x 1000 . $records[0] . 'x' x 200), 'y' x 100, $records[1], 'z' x 40000, $records[2]);
    # something that isn't a record, other data in a record and a block of another type
    save('other.mp4', movie(mdat => "GP\x06\0\0\xff\xff\xff" . 'x' x 1000 . &$record('other data') . 'x' x 100 . $records[0] . 'x' x 1000 . $free . 'x' x 0x8000));
    save('none.mp4', movie(mdat => "GP\x06\0\0\xff\xff\xff" . 'x' x 1000 . "GP\x06\0\0"));
    save('truncated.mp4', movie(mdat => 'x' x 100 . $records[0] . substr($records[1], 0, 100)));
}

#------------------------------------------------------------------------------
# Garmin FIT files

sub fit {
    # Definition message
    # Inputs: 0) local number, 1) message number, 2) list with number, size and type of the fields,
    #         3) list for developer fields, 4) true for big-endian numbers
    my $def = sub {
        my ($local, $num, $fields, $dev, $big) = @_;
        my $data = pack('CCC', 0x40 | ($dev ? 0x20 : 0) | $local, 0, $big ? 1 : 0) . pack($big ? 'n' : 'v', $num) . pack('C*', @$fields / 3, @$fields);
        $data .= pack('C*', @$dev / 3, @$dev) if $dev;
        return $data;
    };
    my $data = sub { my ($local, @data) = @_; return join '', pack('C', $local), @data };
    my $file = sub {
        my ($name, @messages) = @_;
        my $all = join '', @messages;
        save("$name.fit", pack('CCvVa4v', 14, 0x20, 2132, length $all, '.FIT', 0x1234), $all, "\x12\x34");
    };
    my $time = 1000000000;      # 2021-09-08 01:46:40
    my $semi = sub { return map { int($_ / 180 * 0x80000000) } @_ };
    my @head = (&$def(0, 0, [ 0, 1, 0, 1, 2, 0x84, 2, 2, 0x84, 3, 4, 0x8c, 4, 4, 0x86, 5, 2, 0x84, 8, 12, 7 ]), &$data(0, pack('CvvVVva12', 4, 1, 3110, 3987654321, $time, 0xffff, 'Edge 530')));
    # positions, with some values that aren't valid
    my $record = [ 253, 4, 0x86, 0, 4, 0x85, 1, 4, 0x85, 2, 2, 0x84, 3, 1, 2, 4, 1, 2, 5, 4, 0x86, 6, 2, 0x84, 7, 2, 0x84, 13, 1, 1, 78, 4, 0x86, 73, 4, 0x86 ];
    my $pos = sub { my ($t, $lat, $lon, @rest) = @_; return pack('Vl<l<vCCVvvcVV', $time + $t, &$semi($lat, $lon), @rest) };
    my @track = (&$def(1, 20, $record), &$data(1, &$pos(0, 45.5, -76.25, 3000, 120, 80, 12345, 5500, 200, 21, 3005, 5501)), &$data(1, &$pos(1, -45.5, 76.25, 0xffff, 0xff, 0xff, 0xffffffff, 0xffff, 0xffff, 0x7f, 0xffffffff, 0xffffffff)),
        &$data(1, pack('Vl<l<vCCVvvcVV', $time + 1, 0x7fffffff, 0x7fffffff, 3000, 120, 80, 12345, 5500, 200, -5, 3005, 5501)), &$data(1, &$pos(2, 45.6, -76.35, 3001, 121, 81, 12445, 5501, 201, 22, 3006, 5502)));
    &$file('track', @head, @track);
    # other types of messages: GPS metadata, a lap, two that aren't known and one without a description
    my @more = (&$def(2, 160, [ 253, 4, 0x86, 0, 2, 0x84, 1, 4, 0x85, 2, 4, 0x85, 3, 4, 0x86, 4, 4, 0x86, 5, 2, 0x84, 6, 4, 0x86, 7, 6, 0x83 ]), &$data(2, pack('Vvl<l<VVvVs<3', $time + 3, 500, &$semi(45.7, -76.45), 3010, 5510, 9000, $time + 3, 100, -200, 300)),
        &$def(3, 19, [ 254, 2, 0x84, 253, 4, 0x86, 0, 1, 0, 2, 4, 0x86, 3, 4, 0x85, 4, 4, 0x85, 200, 1, 2 ]), &$data(3, pack('vVCVl<l<C', 0, $time + 60, 9, $time, &$semi(45.8, -76.55), 5)),
        &$def(4, 0xff10, [ 253, 4, 0x86, 0, 1, 2, 1, 6, 0x84, 250, 4, 0x86 ]), &$data(4, pack('VCvvvV', $time + 70, 7, 1, 2, 3, 99)), &$data(4, pack('VCvvvV', $time + 70, 8, 1, 2, 3, 99)), &$data(4, pack('VCvvvV', $time + 71, 9, 1, 2, 3, 99)),
        &$def(5, 0xff11, [ 0, 1, 2 ]), &$data(5, 'x'), &$def(6, 14, [ 0, 1, 2 ]), &$data(6, 'x'), &$def(7, 22, [ 253, 4, 0x86 ]), &$data(7, pack('V', $time + 72)));
    &$file('messages', @head, @track[0,1], @more);
    # all types, with one value, several values, invalid values and a bad size
    my @types = ([ 0x00, 'C', 0xff ], [ 0x01, 'c', 0x7f ], [ 0x02, 'C', 0xff ], [ 0x83, 's', 0x7fff ], [ 0x84, 'S', 0xffff ], [ 0x85, 'l', 0x7fffffff ], [ 0x86, 'L', 0xffffffff ], [ 0x88, 'f', 'NaN' ], [ 0x89, 'd', 'NaN' ],
        [ 0x0a, 'C', 0 ], [ 0x8b, 'S', 0 ], [ 0x8c, 'L', 0 ], [ 0x0d, 'C', 0xff ], [ 0x8e, 'q', '9223372036854775807' ], [ 0x8f, 'Q', '18446744073709551615' ], [ 0x90, 'Q', 0 ]);
    foreach my $big (0, 1) {
        my (@fields, $values);
        my $num = 0;
        foreach (@types) {
            my ($type, $format, $invalid) = @$_;
            my $order = $format =~ /c/i ? '' : $big ? '>' : '<';
            $invalid = $format =~ /[fd]/ ? 9**9**9 / 9**9**9 : 0 + $invalid;
            my @v = $format =~ /[clsfdq]/ ? (-5, 6, 7.5) : (5, 6, 7);
            foreach my $data (pack("$format$order", $v[0]), pack("$format$order*", @v), pack("$format$order", $invalid), pack("$format$order*", $v[0], $invalid), pack("$format$order*", $v[0]) . 'x', '') {
                push @fields, $num++, length $data, $type;
                $values .= $data;
            }
            $num = 0, last if $num > 240;
        }
        foreach ("text\0", "text\0more", "\0\0", 'text', '') {
            push @fields, $num++, length $_, 7;
            $values .= $_;
        }
        # (not a type)
        push @fields, $num++, 2, 0x55;
        $values .= 'xx';
        &$file($big ? 'types_big' : 'types', &$def(0, 0xff20, \@fields, undef, $big), &$data(0, $values), &$def(1, 0xff21, [ 253, 4, 0x86, 1, 2, 0x84 ], undef, $big), &$data(1, $big ? pack('Nn', $time, 5) : pack('Vv', $time, 5)));
    }
    # fields of applications
    my @dev = (
        &$def(3, 207, [ 1, 16, 0x0d, 3, 1, 2, 4, 4, 0x86 ]), &$data(3, 'application id A', pack('CV', 0, 12)), &$data(3, 'application id B', pack('CV', 1, 13)), &$def(3, 207, [ 3, 1, 2 ]), &$data(3, "\x02"),
        &$def(4, 206, [ 0, 1, 2, 1, 1, 2, 2, 1, 2, 3, 24, 7, 8, 16, 7, 14, 2, 0x84, 15, 1, 2 ]), map({ &$data(4, pack('CCCa24a16vC', @$_)) } [ 0, 0, 2, 'speed_of_wind', 'km/h', 20, 255 ], [ 1, 0, 0x84, 'elev', 'm', 20, 255 ], [ 1, 1, 7, 'model', '', 0xffff, 255 ],
            [ 1, 2, 0x88, 'speedOfWind', '$x "@{[1]}"', 20, 255 ], [ 1, 3, 2, 'speedOf_wind 1', '%', 20, 255 ], [ 1, 4, 0x55, 'bad type', '', 20, 255 ], [ 2, 0, 2, 'no application', '', 20, 255 ], [ 1, 5, 0xff, 'type', 'm', 0, 0 ]),
        &$def(5, 20, [ 253, 4, 0x86, 3, 1, 2 ], [ 0, 1, 0, 0, 2, 1, 1, 5, 1, 2, 4, 1, 3, 1, 1, 4, 1, 1, 0, 1, 2, 5, 1, 1, 9, 1, 0, 0, 1, 9 ]),
        &$data(5, pack('VCCvZ5f<CC', $time, 120, 25, 1500, 'A380', 12.5, 40, 1), "\x01\x02\x03\x04"), &$data(5, pack('VCCvZ5f<CC', $time + 1, 121, 255, 0xffff, '', 9**9**9 / 9**9**9, 255, 1), "\x01\x02\x03\x04"),
    );
    &$file('developer', @head, @dev);
    # time stamps in the headers of the messages
    my $short = &$def(1, 20, [ 3, 1, 2 ]);
    my @compressed = map { pack('CC', 0x80 | 1 << 5 | $$_[0], $$_[1]) } [ 2, 100 ], [ 5, 101 ], [ 31, 102 ], [ 3, 103 ], [ 3, 104 ], [ 0, 105 ], [ 2, 106 ];
    &$file('compressed', @head, &$def(2, 20, [ 253, 4, 0x86, 3, 1, 2 ]), &$data(2, pack('VC', $time, 99)), $short, @compressed, &$data(2, pack('VC', $time + 100, 98)), @compressed);
    &$file('compressed_first', $compressed[0], $short, @compressed);
    &$file('compressed_offset0', pack('CC', 0x80 | 1 << 5, 5), $short);
    # not complete
    my $all = join '', @head, @track, @more, @dev;
    my $full = pack('CCvVa4v', 14, 0x20, 2132, length $all, '.FIT', 0x1234) . $all;
    save("truncated$_.fit", substr $full, 0, $_) foreach 12, 14, 15, 17, 19, 25, 40, 50, 80, length($full) - 25, length($full) - 5;
    my $start = join '', @dev[0,1,2,3,4,5];
    foreach my $n (0, 1, 3) {
        my $part = $start . substr($dev[-3], 0, 12 + $n);
        save("truncated_dev$n.fit", pack('CCvVa4', 12, 0x20, 2132, length($part) + 100, '.FIT'), $part);
    }
    # a header of 12 bytes, a wrong size and a second file after the first one
    save('header12.fit', pack('CCvVa4', 12, 0x10, 2132, length $all, '.FIT'), $all);
    save('checksum.fit', pack('CCvVa4', 12, 0x10, 2132, length($head[0]) + 6, '.FIT'), $head[0], 'x@1');
    save('size.fit', pack('CCvVa4', 12, 0x10, 2132, length($head[0]), '.FIT'), $all);
    save('chained.fit', $full, "\x12\x34", $full);
    &$file('undefined', @head, "\x05abc");
    &$file('empty');
    save('not.fit', 'x' x 8, '.FITx');
}

#------------------------------------------------------------------------------
# Kandao

sub kandao {
    my $entry = sub { my ($tag, $format, $n, @data) = @_; return pack('a32a8V', $tag, $format, $n), @data };
    my $list = sub { return join '', pack('V', scalar @_), @_ };
    my $imu = sub { my $n = shift; return pack('Q<s<6', 1000000 * $n, $n, -2, 3, 4, -5, 6) };
    my $gps = sub { my ($n, @alt) = @_; return pack('Vd<2', 1000 + $n, 4530.5 + $n, -7615.25) . double(@alt) };
    my $gpsx = sub { my $n = shift; return pack('VQ<d<3', 1000 + $n, 1700000000123 + 1000 * $n, 4530.5 + $n, -7615.25, 100.5) };
    my @kvar = map({ join '', &$entry(@$_) } [ 'CPU_TEMP', 'U32', 1, pack('V', 456) ], [ 'BAT_TEMP', 'U32', 1, pack('V', 38) ], [ 'PTS_UNIT', 'U32', 1, pack('V', 2) ], [ 'TOTAL_FRAME', 'U32', 1, pack('V', 300) ], [ 'TOTAL_TIME_MS', 'U32', 1, pack('V', 10500) ],
        [ 'LENS', 'CHAR', 12, "lens data\0\0\0" ], [ 'DASHBOARD', 'U8', 1, "\x01" ], [ 'PROJECTION', 'CHAR', 16, pack('a16', 'fisheye') ], [ 'CENTER_SHIFT', 'DOUBLE', 1, double(0.25) ], [ 'DISTORTION', 'DOUBLE', 2, double(0.5, -1.5) ],
        [ 'PTS', 'U64', 3, pack('Q<3', 1, 2, 3) ], [ 'IMU', 'U8', 60, map { &$imu($_) } 1..3 ], [ 'GPS', 'U8', 40, &$gps(1), &$gps(2) ], [ 'GPS', 'U8', 60, "\xff" x 4, &$gps(3, 100.25), &$gps(4, 100) ], [ 'GPSX', 'U8', 72, &$gpsx(0), &$gpsx(1) ],
        [ 'EXP', 'U8', 16, pack('Q<2', 1, 2) ], [ 'ISP', 'U8', 10, 'x' x 10 ], [ 'FRAME_ISP', 'U8', 24, map { pack('Vf<2', $_, 0.5 * $_, 2) } 1, 2 ], [ 'GAINMAP0', 'FLOAT', 4, float(1, 1.5, 2, 2.5) ]);
    my @kfix = map({ join '', &$entry(@$_) } [ 'PRODUCT', 'CHAR', 16, pack('a16', 'QooCam 3 Ultra') ], [ 'SN', 'CHAR', 8, 'A1234567' ], [ 'VIDEO_CAPTIME', 'CHAR', 20, "2023-11-28 12:34:56\0" ], [ 'GPS_CAPTIME', 'U64', 1, pack('Q<', 1700000000123) ],
        [ 'LENS_INDEX', 'U8', 4, pack('v2', 1, 2) ], [ 'VIDEO_BITRATE', 'U32', 1, pack('V', 120000000) ], [ 'AWB_CCT', 'S32', 1, pack('l<', -5) ], [ 'EV', 'FLOAT', 1, float(-0.3) ], [ 'ISO', 'U16', 1, pack('v', 400) ], [ 'HDR', 'BOOL', 1, "\0" ],
        [ 'YAW', 'S16', 2, pack('s<2', -30, 30) ], [ 'NEW_TAG_X1', 'S8', 2, "\xff\x01" ], [ 'other', 'S64', 1, pack('q<', -7) ], [ 'A', 'CHAR', 0 ], [ 'B', 'U32', 0 ]);
    save('all.kvar', &$list(@kvar));
    save('kfix.kvar', &$list(@kfix));
    save('atoms.mp4', movie(before => atom('kvar', &$list(@kvar)) . atom('kfix', &$list(@kfix)) . atom('kstb', &$list(@kvar[11,12,0]))));
    my $text = "Extra\0\0\0";
    save('format.kvar', pack('V', 3), $kvar[0], join('', &$entry('BAD', 'U128', 1, 'x' x 16)), $kvar[1]);
    save('truncated.kvar', pack('V', 5), $kvar[0], $kvar[1]);
    save('truncated_tag.kvar', pack('V', 5), $kvar[0], substr($kvar[1], 0, 20));
    save('truncated_value.kvar', pack('V', 2), $kvar[0], substr($kvar[14], 0, 100));
    save('extra.kvar', &$list(@kvar[0,1]), $text);
    save('short.mp4', movie(before => atom('kvar', 'ab') . atom('kfix', pack('V', 0)) . atom('kstb', '')));
    save('imu.kvar', &$list(join '', &$entry('IMU', 'U8', 10001 * 20 + 5, map({ &$imu($_) } 1..10001), 'x' x 5)));
    save('imu_short.kvar', &$list(join('', &$entry('IMU', 'U8', 15, 'x' x 15)), join('', &$entry('GPS', 'U8', 4, "\xff" x 4))));
    save('not.kvar', pack('V', 1), pack('a32a8V', 'low', 'U9', 1), 'x');
}

#------------------------------------------------------------------------------
# protocol buffers of DJI

sub varint {
    my $n = shift;
    my $data = '';
    while ($n > 0x7f or $n < 0) {
        $data .= chr($n & 0x7f | 0x80);
        $n >>= 7;
    }
    return $data . chr $n;
}

sub field { my ($id, $type, $data) = @_; return varint($id << 3 | $type) . ($type == 2 ? varint(length $data) . $data : $data) }

sub protobuf {
    my $video = sub { my ($name, $format, @samples) = @_; save("$name.mp4", movie(tracks => [ { handler => 'meta', desc => desc($format), samples => \@samples } ])) };
    # a camera with all its tags (the samples after the first one don't have the name of the protocol)
    my $record = sub {
        my $n = shift;
        my $rational = field(1, 2, varint($n) . varint(1000));
        my $camera = field(3, 2, field(1, 5, float(100 + $n))) . field(4, 2, $rational) . field(5, 2, field(1, 5, float(1.5))) .
            field(6, 2, field(1, 0, varint(5000 + $n))) . field(9, 2, join '', map { field($_, 5, float($_ / 8 - $n)) } 1..4) .
            field(10, 2, join '', map { field($_, 5, float($_ / 16)) } 1..4) . field(11, 2, field(1, 5, float(-1))) . field(12, 2, field(1, 5, float(2)));
        my $place = field(1, 2, field(1, 0, varint($n & 1)) . field(2, 1, double(45.5 + $n)) . field(3, 1, double(-1.25)));
        my $gps = field(2, 2, $place . field(2, 0, varint(120000 + $n)) . field(6, 2, field(1, 2, sprintf '2024-05-22 02:54:%.2d', $n)));
        return field(3, 2, field(1, 2, field(1, 0, varint($n)) . field(2, 0, varint($n * 40000))) . field(2, 2, $camera) . field(4, 2, $gps));
    };
    my $camera = field(1, 2, field(1, 2, field(1, 2, 'dvtm_ac203.proto') . field(5, 2, '53A1') . field(6, 2, '10.00.35.02') . field(10, 2, 'DJI AC203')));
    my $frame = field(2, 2, field(2, 2, field(1, 0, varint(1))) . field(3, 2, field(1, 0, varint(3840)) . field(2, 0, varint(2160)) . field(3, 5, float(29.97))));
    &$video('dvtm_ac203', 'djmd', $camera . $frame . &$record(1), &$record(2), &$record(3));
    # values without a description
    my $all = join '', map { my $v = $_; map { field($v, 0, varint($_)) } 0, 1, 2, 300, 0xffffffff, -1, -2, -5000000000, ~0 >> 1 } 1, 2;
    $all .= field(3, 1, double(1.5)) . field(3, 1, "\xff" x 8) . field(4, 5, float(1.5)) . field(4, 5, pack('l<', -3)) . field(5, 2, 'text') . field(5, 2, "text\r\n") . field(5, 2, "te\xffxt.") . field(5, 2, "\xff\x01\x02\x03") . field(5, 2, "\xff" . pack('C*', 1..7)) . field(1, 0, "\xff" x 9 . "\x7f") . field(6, 2, varint(25) . varint(1000)) . field(6, 2, varint(25) . varint(0)) .
        field(6, 2, pack 'C*', 1..8, 128) . field(7, 2, '') . field(8, 3, '') . field(8, 4, '') . field(2000, 0, "\x05") . field(5, 2, 'other.proto') . field(5, 2, 'x.protocol');
    my $nested = field(9, 2, $all) . field(9, 2, field(1, 2, field(1, 0, "\x05") . field(2, 2, "\x01\x02\x03"))) . field(9, 2, "\xff\xff") . field(9, 2, field(1, 0, "\x05"));
    my $name = field(1, 2, field(1, 2, field(1, 2, 'dbginfo_wm000.proto') . field(5, 2, 'x')));
    &$video('unknown_dbgi', 'dbgi', $name . $all . $nested, $all);
    (my $other = $name) =~ s/dbginfo_wm000/dvtm_wm999xyz/;
    &$video('unknown_djmd', 'djmd', $other . $all . $nested, $nested);
    &$video('no_protocol', 'djmd', $all . $nested, $all);
    # damaged
    my $good = field(1, 2, field(1, 2, field(1, 2, 'dvtm_ac203.proto') . field(5, 2, '53A1')));
    &$video('damaged', 'djmd', $good . "\x0a", $good . field(3, 2, 'x' x 10) . "\x1a\x20abc", $good . "\x80" x 40, $good . "\x0e", $good . "\x0f\0", $good . "\x0d\0\0", $good . "\x09\0\0\0", '', "\0", "\x80", $good . varint(3 << 3 | 2) . varint(-1) . 'abc');
    # units and time of positions
    my $fix = sub { my ($units, $lat, $lon, $time) = @_; my $gps = field(1, 2, (defined $units ? field(1, 0, varint($units)) : '') . field(2, 1, double($lat)) . field(3, 1, double($lon))) . field(2, 0, varint(123456)); $gps .= field(6, 2, field(1, 2, $time)) if $time; return field(3, 2, field(4, 2, field(2, 2, $gps))) };
    &$video('gps', 'djmd', $good . &$fix(1, 45.5, -76.25, '2024-05-22 02:54:29'), &$fix(1, 45.6, -76.35), &$fix(undef, 0.75, -1.25), &$fix(0, 0.75, -1.25, '2024-05-22 02:54:31'), &$fix(1, 0, 0), field(3, 2, field(1, 2, field(1, 0, "\x05"))));
}

#------------------------------------------------------------------------------
# HEIF and AVIF files with a 'mini' box

# Header of a 'mini' box, a series of numbers that aren't aligned to bytes
sub mini_header {
    my $vars = shift;
    my $bits = '';
    my $put = sub { while (@_) { my ($num, $name) = splice @_, 0, 2; $bits .= substr(unpack('B32', pack('N', $name ? $$vars{$name} || 0 : 0)), -$num) } };
    my $size = $$vars{large_dimensions_flag} ? 15 : 7;
    &$put(2, 'mini_version', map({ (1, $_) } qw(explicit_codec_types_flag float_flag full_range_flag alpha_flag explicit_cicp_flag hdr_flag icc_flag exif_flag xmp_flag)),
        2, 'chroma_subsampling', 3, 'orientation_minus1', 1, 'large_dimensions_flag', $size, 'width_minus1', $size, 'height_minus1');
    # (position of the chroma samples)
    my $position = sub { my $n = shift; &$put(1, undef) if $n == 1 || $n == 2; &$put(1, undef) if $n == 1 };
    &$position($$vars{chroma_subsampling});
    if ($$vars{float_flag}) {
        &$put(2, 'bit_depth_log2_minus4');
    } else {
        &$put(1, 'high_bit_depth_flag');
        &$put(3, 'bit_depth_minus_9') if $$vars{high_bit_depth_flag};
    }
    &$put(1, 'alpha_is_premultiplied') if $$vars{alpha_flag};
    &$put(8, 'colour_primaries', 8, 'transfer_characteristics', $$vars{chroma_subsampling} ? (8, 'matrix_coefficients') : ()) if $$vars{explicit_cicp_flag};
    &$put(32, 'infe_type', 32, 'codec_config_type') if $$vars{explicit_codec_types_flag};
    &$put(1, 'gainmap_flag') if $$vars{hdr_flag};
    if ($$vars{gainmap_flag}) {
        &$put($size, 'gainmap_width_minus1', $size, 'gainmap_height_minus1', 8, 'gainmap_matrix_coefficients', 1, 'gainmap_full_range_flag', 2, 'gainmap_chroma_subsampling');
        &$position($$vars{gainmap_chroma_subsampling} || 0);
        &$put(1, 'gainmap_float_flag');
        if ($$vars{gainmap_float_flag}) {
            &$put(2, 'gainmap_bit_depth_log2_minus4');
        } else {
            &$put(1, 'gainmap_high_bit_depth_flag');
            &$put(3, 'gainmap_bit_depth_minus9') if $$vars{gainmap_high_bit_depth_flag};
        }
        &$put(1, 'tmap_icc_flag', 1, 'tmap_explicit_cicp_flag');
        &$put(8, 'tmap_colour_primaries', 8, 'tmap_transfer_characteristics', 8, 'tmap_matrix_coefficients', 1, 'tmap_full_range_flag') if $$vars{tmap_explicit_cicp_flag};
    }
    &$put(1, 'large_metadata_flag') if grep { $$vars{$_} } qw(icc_flag exif_flag xmp_flag gainmap_flag);
    &$put(1, 'large_codec_config_flag', 1, 'large_item_data_flag');
    my $meta = $$vars{large_metadata_flag} ? 20 : 10;
    my $config = $$vars{large_codec_config_flag} ? 12 : 3;
    my $data = $$vars{large_item_data_flag} ? 28 : 15;
    &$put($meta, 'icc_data_size_minus1') if $$vars{icc_flag};
    &$put($meta, 'tmap_icc_data_size_minus1') if $$vars{tmap_icc_flag};
    if ($$vars{gainmap_flag}) {
        &$put($meta, 'gainmap_metadata_size', $data, 'gainmap_item_data_size');
        &$put($config, 'gainmap_item_codec_config_size') if $$vars{gainmap_item_data_size};
    }
    &$put($config, 'main_item_codec_config_size', $data, 'main_item_data_size_minus1');
    if ($$vars{alpha_flag}) {
        &$put($data, 'alpha_item_data_size');
        &$put($config, 'alpha_item_codec_config_size') if $$vars{alpha_item_data_size};
    }
    &$put(1, 'exif_xmp_compressed_flag') if $$vars{exif_flag} or $$vars{xmp_flag};
    &$put($meta, 'exif_data_size_minus1') if $$vars{exif_flag};
    &$put($meta, 'xmp_data_size_minus1') if $$vars{xmp_flag};
    return pack 'B*', $bits;
}

sub mini {
    # Make a file
    # Inputs: 0) name, 1) brand, 2) fields of the header, 3) data by chunk number, 4) more data
    my $make = sub {
        my ($name, $brand, $vars, $chunks, $extra) = @_;
        my %vars = (mini_version => 0, chroma_subsampling => 1, orientation_minus1 => 0, width_minus1 => 63, height_minus1 => 47, %$vars);
        my %size = map { $_ => length $$chunks{$_} } keys %$chunks;
        my %minus1 = (icc_data_size_minus1 => 4, tmap_icc_data_size_minus1 => 5, main_item_data_size_minus1 => 9, exif_data_size_minus1 => 10, xmp_data_size_minus1 => 11);
        my %plain = (main_item_codec_config_size => 1, alpha_item_codec_config_size => 2, gainmap_item_codec_config_size => 3, gainmap_metadata_size => 6, alpha_item_data_size => 7, gainmap_item_data_size => 8);
        $vars{$_} = $size{$minus1{$_}} - 1 foreach grep { $size{$minus1{$_}} } keys %minus1;
        $vars{$_} = $size{$plain{$_}} || 0 foreach keys %plain;
        $vars{icc_flag} = 1 if $size{4};
        $vars{exif_flag} = 1 if $size{10};
        $vars{xmp_flag} = 1 if $size{11};
        my $head = mini_header(\%vars);
        save($name, atom('ftyp', $brand), atom('mini', $head, map({ defined $$chunks{$_} ? $$chunks{$_} : '' } 1..11), defined $extra ? $extra : ''));
    };
    my @entry = (pack('nnNN', 0x010f, 2, 6, 38), pack('nnNnn', 0x0112, 3, 1, 6, 0));
    my $exif = 'MM' . pack('nNn', 42, 8, 2) . join('', @entry) . pack('N', 0) . "Maker\0";
    my $xmp = q(<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/'><dc:format>image/avif</dc:format></rdf:Description></rdf:RDF></x:xmpmeta>);
    my $text = "text\0\0\0\0Public Domain\0\0\0";
    my $icc = pack('Na4Na4a4a4n6a4a4Na4a4', 0, 'test', 0x02100000, 'mntr', 'RGB ', 'XYZ ', 2020, 1, 2, 3, 4, 5, 'acsp', 'APPL', 0, 'none', 'none') . "\0" x 12 . pack('N3', 0xf6d6, 0x10000, 0xd32d) . 'test' . "\0" x 44 . pack('Na4NN', 1, 'cprt', 144, length $text) . $text;
    substr($icc, 0, 4) = pack('N', length $icc);
    my %data = (1 => 'cfg', 9 => 'x' x 300);
    my $zip = sub { return Compress::Zlib::compress($_[0]) };
    &$make('plain.avif', 'mif3avif', { }, { %data });
    &$make('exif.avif', 'mif3avif', { orientation_minus1 => 5 }, { %data, 10 => $exif });
    &$make('all.heic', 'mif3heic', { orientation_minus1 => 7, chroma_subsampling => 3 }, { %data, 4 => $icc, 10 => $exif, 11 => $xmp });
    &$make('compressed.avif', 'mif3avif', { exif_xmp_compressed_flag => 1, chroma_subsampling => 2 }, { %data, 4 => $icc, 10 => &$zip($exif), 11 => &$zip($xmp) });
    &$make('compressed_bad.avif', 'mif3avif', { exif_xmp_compressed_flag => 1, chroma_subsampling => 0 }, { %data, 10 => substr(&$zip($exif), 0, 20), 11 => $xmp });
    &$make('compressed_extra.avif', 'mif3avif', { exif_xmp_compressed_flag => 1 }, { %data, 11 => &$zip($xmp) . 'extra' });
    &$make('large.avif', 'mif3avif', { map({ $_ => 1 } qw(large_dimensions_flag large_metadata_flag large_codec_config_flag large_item_data_flag float_flag full_range_flag alpha_flag explicit_cicp_flag explicit_codec_types_flag alpha_is_premultiplied)),
        width_minus1 => 8191, height_minus1 => 4095, bit_depth_log2_minus4 => 1, colour_primaries => 9, transfer_characteristics => 16, matrix_coefficients => 9, infe_type => 0x61763031, codec_config_type => 0x61763143 },
        { 1 => 'c' x 100, 2 => 'a' x 20, 4 => $icc, 7 => 'A' x 500, 9 => 'x' x 40000, 10 => $exif, 11 => $xmp });
    my %gain = map { $_ => 1 } qw(hdr_flag gainmap_flag gainmap_full_range_flag gainmap_high_bit_depth_flag tmap_icc_flag tmap_explicit_cicp_flag tmap_full_range_flag high_bit_depth_flag);
    &$make('gainmap.avif', 'mif3avif', { %gain, bit_depth_minus_9 => 1, gainmap_width_minus1 => 31, gainmap_height_minus1 => 23, gainmap_matrix_coefficients => 5, gainmap_chroma_subsampling => 1, gainmap_bit_depth_minus9 => 3, tmap_colour_primaries => 9, tmap_transfer_characteristics => 16, tmap_matrix_coefficients => 9 },
        { %data, 3 => 'gain', 4 => $icc, 5 => $icc, 6 => 'm' x 50, 8 => 'g' x 200, 11 => $xmp });
    &$make('gainmap_float.avif', 'mif3avif', { hdr_flag => 1, gainmap_flag => 1, gainmap_float_flag => 1, gainmap_bit_depth_log2_minus4 => 2, gainmap_chroma_subsampling => 2, gainmap_width_minus1 => 31, gainmap_height_minus1 => 23 }, { %data, 6 => 'm' x 50 });
    &$make('hdr.avif', 'mif3avif', { hdr_flag => 1, chroma_subsampling => 0, explicit_cicp_flag => 1, colour_primaries => 1, transfer_characteristics => 13, alpha_flag => 1 }, { %data });
    &$make('extra.avif', 'mif3avif', { }, { %data, 10 => $exif }, 'extra');
    &$make('sequence.avif', 'msf3avif', { }, { %data });
    # not complete
    open my $fh, '<', "$dir/all.heic" or die "$!\n";
    binmode $fh;
    my $file = do { local $/; <$fh> };
    close $fh;
    my $box = substr($file, 24);
    save("truncated$_.heic", atom('ftyp', 'mif3heic'), atom('mini', substr($box, 0, $_))) foreach 0, 1, 2, 4, 6, 9, 10, 11, 50, 600;
}

#------------------------------------------------------------------------------
# main program

foreach my $name (@names) {
    my $make = $parts{$name} or die "Unknown part $name\n";
    &$make();
}
