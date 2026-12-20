# SPDX-License-Identifier: GPL-3.0-or-later
#
# MPEG-2 transport streams for synth.pl: H.264 video of camcorders with metadata, metadata of
# drones (MISB), and positions in the videos of dashcams.

package Build;

use strict;
use warnings;
use Gen;
use Build;
use Media;
use Formats;
use Raw;

our %builder;

#------------------------------------------------------------------------------
# packets

# Packets with some data for a stream
# Inputs: 0) stream ID, 1) data, 2) what comes before each packet
sub ts_packets {
    my ($pid, $data, $before) = @_;
    my ($out, $start, $count) = ('', 0x40, 0);
    while (length $data) {
        my $part = substr $data, 0, 184, '';
        my $flags = 0x10 | $count++ & 15;
        if (my $fill = 184 - length $part) {
            # an adaptation field fills the packet
            $flags |= 0x20;
            $part = chr($fill - 1) . ($fill > 1 ? "\0" . "\xff" x ($fill - 2) : '') . $part;
        }
        $out .= $before . "\x47" . pack('n', $start << 8 | $pid) . chr($flags) . $part;
        $start = 0;
    }
    return $out;
}

# Packet with a clock reference
sub ts_clock {
    my ($pid, $time, $before) = @_;
    return $before . "\x47" . pack('n', $pid) . "\x20" . chr(183) . "\x10" . pack('Nn', $time * 45000, 0x7e00) . "\xff" x 176;
}

# Table with a header, in one section
sub ts_section { my ($table, $id, $data) = @_; return "\0" . pack('Cn', $table, 0xb000 | 9 + length $data) . pack('nC', $id, 0xc1) . "\0\0" . $data . "\1\2\3\4" }

# Packet of a stream (PES)
sub ts_stream { my ($id, $data) = @_; return "\0\0\1" . chr($id) . pack('n', length($data) + 3 > 65535 ? 0 : length($data) + 3) . "\x80\0\0" . $data }

#------------------------------------------------------------------------------
# metadata in H.264 video

sub h264_video {
    my $self = shift;
    my $table = table('H264::MDPM');
    my @ids = grep { $_ < 256 } sort { $a <=> $b } ids($table, qr/^\d+$/);
    my ($data, $n, $last) = ('', 0, 0);
    foreach my $id (@ids) {
        # (a value may be in the entries for several IDs)
        next if $id <= $last;
        my ($val, $info) = $self->content($table, $id);
        next unless defined $val;
        my $parts = 1 + ($$info{Combine} || 0);
        $val = join '', map { chr(16 * Gen::rnd(6) + Gen::rnd(10)) } 1..4*$parts if $$info{ValueConv} and not $$info{Format};
        $val = substr $val . "\0" x (4 * $parts), 0, 4 * $parts;
        foreach (0..$parts-1) {
            $last = $id + $_;
            $data .= chr($last) . substr $val, 4 * $_, 4;
            ++$n;
        }
    }
    $data = "\x17\xee\x8c\x60\xf8\x4d\x11\xd9\x8c\xd6\x08\0\x20\x0c\x9a\x66MDPM" . chr($n) . $data;
    my $size = length $data;
    my $sei = "\x06" . "\5" . "\xff" x int($size / 255) . chr($size % 255) . $data . "\x80";
    # (three bytes that look like the start of a unit are separated)
    $sei =~ s/\0\0(?=[\0-\3])/\0\0\x03/g;
    my $sps = pack 'H*', Gen::pick('67640028acd9407802', '67420029e2900800c2') . '27e58400000300040000030' . '0f03c60c658';
    ++$$self{used}{$_} foreach map $$_[2], grep { ref $$_[2] eq 'HASH' } Gen::tags(table('H264::Main'));
    return "\0\0\0\1\x09\xf0" . join '', map { "\0\0\0\1$_" } $sps, $sei, $sei, "\x65" . Gen::noise(400);
}

#------------------------------------------------------------------------------
# metadata of drones: keys, lengths and values

# Number with 7 bits in each byte, the highest ones first
sub ber_oid { my $n = shift; my $s = chr($n & 0x7f); while ($n >>= 7) { $s = chr(0x80 | $n & 0x7f) . $s } return $s }

sub ber_length { my $n = shift; return $n < 128 ? chr $n : $n < 256 ? pack('CC', 0x81, $n) : pack('Cn', 0x82, $n) }

sub klv_value {
    my ($self, $table, $id, $info) = @_;
    return ($self->content($table, $id))[0] if $$info{SubDirectory};
    my $f = $$info{Format} || '';
    if ($f eq 'IMAPB') {
        # (large values have a special meaning)
        return chr(Gen::pick(0xc8, 0xe8, 0xd0, 0xf0, 0xc9)) . "\0" unless Gen::rnd(8);
        return pack('n', Gen::rnd(0xc800)) . Gen::noise(Gen::rnd(4));
    }
    return ber_oid(Gen::pick(5, 127, 128, 300, 70000)) if $f eq 'BER-OID';
    return pack('n', Gen::pick(0, 0x8000, 0x3c00, 0xc500, 0x0001, 0x7c00, 0x7e00)) if $f eq 'float16';
    return Gen::pick("\x3c\0", pack('f>', 12.5), pack('d>', -1234.5678)) if $f eq 'float';
    if (not $f and $$info{Signed} || defined $$info{Min}) {
        my $n = Gen::pick(0, 1, 0x7fff, 0x8000, 0x8001, 0xffff, Gen::rnd(65536));
        return Gen::pick(pack('n', $n), pack('n', $n), pack('nn', $n, Gen::rnd(65536)), chr($n & 255));
    }
    return ($self->value($table, $id, $info))[2] if $f;
    my $conv = $$info{PrintConv};
    my @keys = ref $conv eq 'HASH' ? grep { /^\d+$/ and $_ < 256 } keys %$conv : ();
    return chr Gen::pick(sort { $a <=> $b } @keys), 200 if @keys and Gen::rnd(5);
    return is_text($info) ? text() : Gen::pick(chr(Gen::rnd(256)), pack('n', Gen::rnd(65536)), pack('N', Gen::rnd(1 << 31)), text(), "\0\1\2");
}

$builder{'MISB::ProcessKLV'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = '';
    my @ids = ids($table, qr/^\d+$/);
    @ids = $self->rare($table, $$self{max_ids}, @ids) if $$self{max_ids};
    foreach my $id (@ids) {
        my ($info) = $self->choose($table, $id) or next;
        my $val = $self->klv_value($table, $id, $info);
        next unless defined $val;
        ++$$self{used}{$info};
        $data .= ber_oid($id) . ber_length(length $val) . $val;
    }
    return $data;
};

# Packets for all kinds of metadata
sub misb_packets {
    my $self = shift;
    my $table = table('MISB::Main');
    my @out;
    foreach my $id (ids($table, qr/^[0-9a-f]{32}$/)) {
        my ($info) = defs($table, $id);
        my $count = ids(Image::ExifTool::GetTagTable($$info{SubDirectory}{TagTable}), qr/^\d+$/);
        # (only the first part of a long packet is read)
        foreach (0..int($count / 40)) {
            local $$self{max_ids} = 40;
            my ($data) = $self->content($table, $id);
            next unless defined $data and length $data < 1000;
            push @out, (Gen::rnd(2) ? "\0\1\2\3\4" : '') . pack('H*', $id) . ber_length(length $data) . $data;
        }
    }
    return @out;
}

#------------------------------------------------------------------------------
# positions in the videos of dashcams

# Returns: stream ID, list of packets
sub dashcam_packets {
    my $n = shift;
    my $f = sub { return pack 'f<*', @_ };
    my @kinds = (
        [ 0x1e4, map { "A" . Gen::pick('N', 'S') . Gen::pick('E', 'W') . "\0" . &$f(4330.5 + $_, 7915.25, 12.5 * $_, 270.5) . pack('V3', 5, 4294967290, 100) } 1..3 ],
        [ 0x300, "V00\0" . "\0" x 16 . pack('V3', 1, 2, 3) ],
        [ 0xe1b, "\$GPSINFO,1,2023/05/17 10.20.30,4330.5,-7915.25,45.5,A,90.5,100\r\n\0\$GSNRINFO,0.1,-0.2,0.98\r\n" ],
        [ 0xe1a, '$GPRMC,102030.00,A,::33.123456,N,>9<15.654321,W,10.5,180.25,170523,,,A*6C' . "\r\n" ],
        [ 0x300, "\0" x 24 . 'ANW' . Gen::noise(90) ],
    );
    return @{$kinds[$n % @kinds]};
}

#------------------------------------------------------------------------------

# Transport stream
# Inputs: 0) self, 1) number of the file, 2) true for packets with a time code
sub m2ts {
    my ($self, $n, $time_code) = @_;
    local $$self{level} = 1;
    my $before = $time_code ? "\0\0\0\1" : '';
    my $data = '';
    my $add = sub { my ($pid, $part) = @_; $data .= ts_packets($pid, $part, $before) };
    with_order('MM', sub {
        &$add(0, ts_section(0, 1, pack('nn', 1, 0xe100)));
        # the streams: video, sound and metadata
        my @streams = ([ 0x1b, 0x1011, '' ], [ 0x81, 0x1100, "\x81\3\x08\x14\5" ], [ Gen::pick(6, 0x15), 0x200, "\5\4KLVA" ]);
        push @streams, [ 6, 0x300, '' ] if $n % 6 == 5;
        &$add(0x100, ts_section(2, 1, pack('nn', 0xf001, 0xf000) . join '', map { pack('Cnn', $$_[0], 0xe000 | $$_[1], 0xf000 | length $$_[2]) . $$_[2] } @streams));
        $data .= ts_clock(0x1001, 10, $before);
        &$add(0x1011, ts_stream(0xe0, $self->h264_video()));
        &$add(0x1100, ts_stream(0xbd, "\x0b\x77\1\2\x14\x40\x43" . Gen::noise(300)));
        &$add(0x200, ts_stream(0xbd, $_)) foreach $self->misb_packets();
        if ($n % 6 == 5) {
            &$add(0x300, ts_stream(0xbd, "Viidure2024/01/0$_ 03:04:05 N:43.5 W:79.25 1$_ km/h 90.5 100 5 x:0.1 y:-0.2 z:0.98 ")) foreach 1..3;
        } else {
            my ($pid, @packets) = dashcam_packets($n);
            &$add($pid, ts_stream(0xbd, $_)) foreach @packets;
        }
        $data .= ts_clock(0x1001, 75, $before);
    });
    # (at least one more packet of an empty stream)
    return $data . ts_packets(0x1fff, "\xff" x 184, $before);
}

1;
