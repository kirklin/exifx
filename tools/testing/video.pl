#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write small audio and video files for the parts of the code that no test image of ExifTool
# reaches: all kinds of streams, chunks and values, and damaged files.
#
# Usage: video.pl DIRECTORY FORMAT...

use strict;
use warnings;
use Compress::Zlib ();
use Encode ();

my %formats = (
    ts => \&transport_streams, gps => \&gps_streams, misb => \&misb_streams, h264 => \&h264_streams,
    mpeg => \&mpeg_files, flv => \&flv_files, swf => \&swf_files, real => \&real_files, asf => \&asf_files,
    wtv => \&wtv_files, mxf => \&mxf_files, mkv => \&matroska_files, dv => \&dv_files, pfm => \&pfm_files,
    boxes => \&box_files, chunks => \&chunk_files, audio => \&audio_files, images => \&image_files,
);
my ($dir, @names) = @ARGV;
@names or die 'Usage: video.pl DIRECTORY FORMAT... (formats: ' . join(' ', sort keys %formats) . ")\n";
-d $dir or mkdir $dir or die "Can't create $dir: $!\n";

# ---- parts that several formats use --------------------------------------------------------

# Write a file
sub put {
    my ($name, $data) = @_;
    open my $fh, '>:raw', "$dir/$name" or die "Can't write $dir/$name: $!\n";
    print $fh $data or die;
    close $fh or die;
}

# Write a file, and shorter versions of it that end at the given lengths
sub put_cut {
    my ($name, $data, @len) = @_;
    put($name, $data);
    my ($base, $ext) = $name =~ /(.*)(\.\w+)$/;
    put(sprintf('%s_cut%04d%s', $base, $_, $ext), substr($data, 0, $_)) foreach @len;
}

# Integers in big-endian and little-endian order
sub b16 { return pack 'n*', map { $_ & 0xffff } @_ }
sub b32 { return pack 'N*', map { $_ & 0xffffffff } @_ }
sub b64 { return pack 'Q>*', @_ }
sub l16 { return pack 'v*', map { $_ & 0xffff } @_ }
sub l32 { return pack 'V*', map { $_ & 0xffffffff } @_ }
sub l64 { return pack 'Q<*', @_ }

# Strings with a length of 8 or 16 bits, and UTF-16 text (the text is UTF-8)
sub s8 { return join '', map { pack('C', length) . $_ } @_ }
sub s16 { return join '', map { b16(length) . $_ } @_ }
sub u16be { return Encode::encode('UTF-16BE', Encode::decode('UTF-8', shift)) }
sub u16le { return Encode::encode('UTF-16LE', Encode::decode('UTF-8', shift)) }

# Data from hexadecimal digits, which may be separated by other characters
sub hex_data { my $s = shift; $s =~ tr/0-9a-fA-F//cd; return pack 'H*', $s }

# Value padded with zeros
sub zeros { my ($s, $len) = @_; return length $s < $len ? $s . "\0" x ($len - length $s) : $s }

# Random number below a limit, which is the same for each run
my $seed = 1;
sub rnd {
    my $n = shift;
    $seed = ($seed * 1103515245 + 12345) & 0x7fffffff;
    return ($seed >> 8) % $n;
}
sub pick { return $_[rnd(scalar @_)] }
sub random_bytes { my $n = shift; return pack 'C*', map { rnd(256) } 1 .. $n }

# Copies of a file with a few changed bytes after the given position
sub put_damaged {
    my ($name, $data, $start, $count) = @_;
    my ($base, $ext) = $name =~ /(.*)(\.\w+)$/;
    foreach my $n (1 .. $count) {
        my $copy = $data;
        foreach (1 .. pick(1, 2, 5, 20)) {
            substr($copy, $start + rnd(length($copy) - $start), 1) = pack 'C', pick(0, 1, 0x80, 0xff, rnd(256));
        }
        put(sprintf('%s_dmg%02d%s', $base, $n, $ext), $copy);
    }
}

my $xmp = '<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/">' .
    '<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about=""' .
    ' xmlns:dc="http://purl.org/dc/elements/1.1/" dc:format="video/x-test"><dc:title><rdf:Alt>' .
    '<rdf:li xml:lang="x-default">A title</rdf:li></rdf:Alt></dc:title></rdf:Description></rdf:RDF>' .
    '</x:xmpmeta><?xpacket end="w"?>';
my $jpeg = "\xff\xd8\xff\xe0\0\x10JFIF\0\1\1\0\0\1\0\1\0\0\xff\xd9";

# ---- MPEG-2 transport streams --------------------------------------------------------------

# Add a packet
# Inputs: 0) stream, 1) PID, 2) payload, 3) true at the start of a table or PES packet,
#         4) adaptation field, 5) true to put the padding after the payload
sub packet {
    my ($t, $pid, $payload, $start, $adapt, $raw) = @_;
    my $count = $$t{count}{$pid}++ & 15;
    my $field = defined $adapt ? s8($adapt) : '';
    my $fill = 184 - length($field) - length $payload;
    if (length $payload and $fill > 0 and not $raw) {
        if (length $field) {
            $field = pack('C', length($adapt) + $fill) . $adapt . "\xff" x $fill;
        } else {
            $field = pack('C', $fill - 1) . ($fill > 1 ? "\0" . "\xff" x ($fill - 2) : '');
        }
    }
    my $flags = (length $field ? 0x20 : 0) | (length $payload ? 0x10 : 0) | $count;
    my $data = pack('CnC', 0x47, ($start ? 0x4000 : 0) | $pid, $flags) . $field . $payload;
    $data = substr($data . "\xff" x 188, 0, 188);
    $data = b32($$t{number} * 1000 + 0x1000000) . $data if $$t{timecode};
    ++$$t{number};
    $$t{data} .= $data;
}

# Add data that may need several packets
sub packets {
    my ($t, $pid, $data, $fill) = @_;
    while (length $data) {
        my $part = substr $data, 0, 184, '';
        packet($t, $pid, $fill ? $part . "\xff" x (184 - length $part) : $part);
    }
}

# Program tables
# Inputs: 0) table ID, 1) number, 2) content, 3) length, 4) flags for the length
sub psi {
    my ($id, $num, $data, $len, $flags) = @_;
    $len = length($data) + 9 unless defined $len;
    return pack('Cnn', $id, (defined $flags ? $flags : 0xb0) << 8 | $len, $num) . "\xc1\0\0" . $data . "\1\2\3\4";
}
sub section {
    my ($t, $pid, $data, $pointer) = @_;
    $data = pack('C', $pointer || 0) . "\xff" x ($pointer || 0) . $data;
    my $part = substr $data, 0, 184, '';
    packet($t, $pid, $part . "\xff" x (184 - length $part), 1);
    packets($t, $pid, $data, 1);
}
sub pat { my ($t, @programs) = @_; section($t, 0, psi(0, 1, join '', map { b16($$_[0], 0xe000 | $$_[1]) } @programs)) }

# Inputs: 0) stream, 1) PID, 2) program number, 3) list of [ stream type, PID, descriptors ], 4) descriptors
sub pmt {
    my ($t, $pid, $program, $streams, $info) = @_;
    $info = '' unless defined $info;
    my $data = b16(0xf001, 0xf000 | length $info) . $info;
    foreach (@$streams) {
        my ($type, $id, $desc) = (@$_, '');
        $data .= pack('Cnn', $type, 0xe000 | $id, 0xf000 | length $desc) . $desc;
    }
    section($t, $pid, psi(2, $program, $data));
}

# PES packet
# Inputs: 0) stream, 1) PID, 2) data, 3) stream ID, 4) header
sub pes {
    my ($t, $pid, $data, $id, $header) = @_;
    $id ||= 0xe0;
    $header = "\x80\x80\5\x21\0\1\0\1" unless defined $header;
    $header = '' if grep { $id == $_ } 0xbc, 0xbe, 0xbf, 0xf0, 0xf1, 0xf2, 0xf8, 0xff;
    $data = "\0\0\1" . pack('Cn', $id, length($header . $data) & 0xffff) . $header . $data;
    packet($t, $pid, substr($data, 0, 184, ''), 1);
    packets($t, $pid, $data);
}

# Time stamp (program clock reference)
sub pcr {
    my ($t, $base, $ext) = @_;
    packet($t, 0x1001, '', 0, "\x10" . b32($base >> 1) . b16(($base & 1) << 15 | 0x7e00 | ($ext || 0)));
}
sub null { my ($t, $n) = @_; packet($t, 0x1fff, "\xff" x 184) foreach 1 .. $n }

# Data of a file with one program
# Inputs: 0) streams, 1) function that adds the packets, 2-N) options: timecode, info (descriptors)
sub program {
    my ($streams, $fill, %opt) = @_;
    my $t = { data => '', number => 0, timecode => $opt{timecode} };
    pat($t, [ 1, 0x100 ]);
    pmt($t, 0x100, 1, $streams, $opt{info});
    pcr($t, 900000);
    &$fill($t);
    null($t, 8);
    pcr($t, 900000 + 90000 * 5, 200);
    return $$t{data};
}

# Parts of video and audio streams
my $mpeg2 = hex_data('000001b3 2d024023 ffffe018 000001b5 148a0001 0000 000001b8 00080040') . "\0" x 300;
my $mp2 = "\xff\xfd\xa4\x04" . "\x55" x 600;
my $mp3 = "\xff\xfb\x90\x64" . "\0" x 400;
my $ac3 = "\x0b\x77\xab\xcd\x54\x40\x43" . "\1" x 300;

sub transport_streams {
    # all stream types, and types of audio and video data
    put('types.ts', program([ map { [ $_, 0x200 + $_ ] } 0 .. 59 ], sub { },
        info => "\5\4HDMV\x88\2\0\xff\x09\1\x7f\5\x99"));
    put('types2.ts', program([ map { [ $_, 0x200 + $_, $_ & 1 ? "\5\4KLVA" : "\x81\2\1\2" ] } 0x78 .. 0xa7 ], sub { }));
    put('types3.ts', program([ map { [ $_, 0x200 + $_ ] } 0xa8 .. 0xff ], sub { }));
    foreach my $timecode (0, 1) {
        put("audio$timecode.ts", program([ [ 2, 0x111 ], [ 4, 0x112 ], [ 0x81, 0x113, "\x81\3\x08\x3a\4" ],
            [ 3, 0x114, "\x0a\4eng\0" ] ], sub {
            pes($_[0], 0x111, $mpeg2);
            pes($_[0], 0x112, $mp2, 0xc0);
            pes($_[0], 0x113, $ac3, 0xbd);
            pes($_[0], 0x114, $mp3, 0xc1);
        }, timecode => $timecode));
    }
    my $streams = [ [ 1, 0x111 ], [ 4, 0x112 ] ];
    my $body = sub { my $t = shift; pes($t, 0x111, $mpeg2); pes($t, 0x112, $mp2, 0xc0) };
    put('late_headers.ts', program($streams, sub {
        my $t = shift;
        foreach (1 .. 5) { pes($t, 0x111, "\1" x 300); pes($t, 0x112, "\2" x 300, 0xc0) }
        &$body($t);
    }));

    # where the packets are
    my $data = program($streams, $body);
    put('ok.ts', $data);
    put('start.ts', "\x47junk" x 7 . $data);
    put('start2.ts', "\0" x 100 . "\x47" . "\0" x 50 . $data);
    put('lost_sync.ts', substr($data, 0, 188 * 9) . 'x' . substr $data, 188 * 9);
    put_cut('cut.ts', $data, 767, 960, length($data) - 100);
    my $timecode = program($streams, $body, timecode => 1);
    put('timecode_start2.ts', substr $timecode, 2);
    put('timecode_start4.ts', substr $timecode, 4);
    foreach my $code ("\x47\x47\x47\x47", "\0\x47\0\x47") {
        my $copy = '';
        for (my $i = 0; $i < length $timecode; $i += 192) { $copy .= $code . substr $timecode, $i + 4, 188 }
        put('timecode_' . unpack('H*', $code) . '.ts', $copy);
    }

    # program tables
    my $file = sub {
        my ($name, $fill) = @_;
        my $t = { data => '', number => 0 };
        &$fill($t);
        null($t, 4);
        put("$name.ts", $$t{data});
    };
    &$file('late_tables', sub {
        my $t = shift;
        &$body($t);
        pmt($t, 0x100, 1, $streams);
        pat($t, [ 1, 0x100 ]);
        foreach (1, 2) { &$body($t); pmt($t, 0x100, 1, $streams) }
        &$body($t);
    });
    &$file('programs', sub {
        my $t = shift;
        section($t, 0, psi(0, 1, b16(0, 0xe010, 1, 0xe100, 2, 0xe200)), 5);
        pmt($t, 0x200, 2, [ [ 0x1b, 0x211 ] ]);
        pmt($t, 0x100, 1, $streams);
        section($t, 0x10, psi(0x40, 1, 'nit'));
        &$body($t);
    });
    my $long = [ map { [ 0x80 + $_, 0x500 + $_, "\5\4HDMV\x81\3\1\2\3" ] } 0 .. 39 ];
    &$file('long_table', sub { my $t = shift; pat($t, [ 1, 0x100 ]); pmt($t, 0x100, 1, $long, "\5\4HDMV") });
    my $table = "\0" . psi(2, 1, b16(0xe001, 0xf000) . join '', map { pack('Cnn', 2, 0xe500 + $_, 0xf000) } 0 .. 59);
    &$file('long_table2', sub {
        my $t = shift;
        pat($t, [ 1, 0x100 ]);
        packet($t, 0x100, substr($table, 0, 184), 1);
        packet($t, 0x111, "\1" x 184);
        packet($t, 0x100, substr($table, 184) . "\xff" x 20);
    });
    my $entry = b16(1, 0xe100);
    foreach (
        [ syntax => 1, $entry, undef, 0x30 ], [ too_long => 1, $entry, 1022 ], [ incomplete => 1, $entry, 900 ],
        [ other_id => 0x42, $entry ], [ info => 2, "\xe0\1\xf0\xff" ],
        [ stream_info => 2, "\xe0\1\xf0\0\2\xe1\x11\xf0\xff" ])
    {
        my ($name, $id, @rest) = @$_;
        &$file("pat_$name", sub { section($_[0], 0, psi($id == 1 ? 0 : $id, 1, @rest)); &$body($_[0]) });
        &$file("pmt_$name", sub {
            my $t = shift;
            pat($t, [ 1, 0x100 ]);
            section($t, 0x100, psi($id == 1 ? 2 : $id, 1, @rest));
            &$body($t);
        });
    }
    &$file("pointer$_", sub { packet($_[0], 0, pack('C', $_) . "\0" x 183, 1); &$body($_[0]) }) foreach 178, 184;

    # headers of PES packets, and adaptation fields
    &$file('pes', sub {
        my $t = shift;
        pat($t, [ 1, 0x100 ]);
        pmt($t, 0x100, 1, [ @$streams, [ 2, 0x115 ] ]);
        packet($t, 0x111, $_, 1) foreach "\1\2\3\4\5\6\7" . "\0" x 177, "\0\0\1\xe0\0\0\0\0\0" . "\0" x 175,
            "\0\0\1\xe0\0\0\x80\0\xff" . "\0" x 175, "\0\0\1\xe0", "\0\0\1\xe0\0\0\x80";
        &$body($t);
        pes($t, 0x115, $mpeg2, 0xbe);
    });
    &$file('adaptation', sub {
        my $t = shift;
        pat($t, [ 1, 0x100 ]);
        pmt($t, 0x100, 1, $streams);
        packet($t, 0x1001, "\1" x 80, 0, "\0" x 3, 1);
        substr($$t{data}, -184, 1) = pack 'C', 200;
        &$body($t);
    });
    # (the time stamps start again at zero)
    &$file('pcr', sub {
        my $t = shift;
        pat($t, [ 1, 0x100 ]);
        pmt($t, 0x100, 1, $streams);
        pcr($t, (1 << 33) - 90000, 299);
        &$body($t);
        packet($t, 0x1001, '', 0, $_) foreach "\0", '', "\x10\0\0";
        null($t, 2);
        pcr($t, 90000 * 3, 17);
    });
    # the last time stamp is searched from the end of the file
    foreach ([ 1, 200 ], [ 2, 4000 ], [ 3, 2600, 1 ], [ 4, 3000, 0, 2719 ]) {
        my ($num, $n, $timecode, $more) = @$_;
        my $t = { data => '', number => 0, timecode => $timecode };
        pat($t, [ 1, 0x100 ]);
        pmt($t, 0x100, 1, $streams);
        pcr($t, 90000, 5);
        &$body($t);
        pcr($t, 180000);
        null($t, 10);
        pcr($t, 900000, 7);
        null($t, $n);
        if ($more) { pcr($t, 1900000, 7); null($t, $more) }
        put("long$num.ts", $$t{data} . ($timecode ? 'x' x 50 : ''));
    }
}

# ---- GPS data of dashcams in transport streams ---------------------------------------------

# Write a file with an audio stream, and packets of another one
# Inputs: 0) name, 1) list of data for the packets, 2-N) options: type, pid, id (stream ID), desc
#         (descriptors), header (of the PES packets), raw (true for packets without PES header)
sub private_stream {
    my ($name, $data, %opt) = @_;
    my $pid = $opt{pid} || 0x300;
    my @streams = ([ 0x81, 0x113 ]);
    push @streams, [ $opt{type}, $pid, $opt{desc} || '' ] if $opt{type};
    put("$name.ts", program(\@streams, sub {
        my $t = shift;
        pes($t, 0x113, $ac3, 0xbd);
        foreach (@$data) {
            $opt{raw} ? packets($t, $pid, $_) : pes($t, $pid, $_, $opt{id} || 0xbd, $opt{header} || "\x80\0\0");
        }
    }));
}

sub gps_streams {
    # records of NOVATEK cameras
    my $novatek = sub {
        my ($i, $ref) = @_;
        return l32(21, 16, 27 + $i, 21, 1, 9) . "A$ref\0" . pack('f<4', 3449.625 + $i, 12346.75, 28.55, 148.89) .
            l16(1 .. 6);
    };
    private_stream('novatek', [ map { &$novatek($_, $_ & 1 ? 'SE' : 'NW') } 0 .. 4 ]);
    private_stream('novatek_raw', [ map { &$novatek($_, 'NW') . "\0" x 120 } 0 .. 4 ], raw => 1);
    private_stream('novatek_long', [ map {
        "\1\0\xff\0" . "01234578abcdefg\n" . "\0" x 44 . zeros("01234578qwertyuiop\n", 64) .
        zeros('c8aa25cf45eea9e2442faeb5e09907d4', 36) . &$novatek($_, 'NW')
    } 0 .. 3 ]);

    # INNOVV, with accelerometer data
    my $innovv = sub {
        my ($i, $refs) = @_;
        return "$refs\0" . pack('f<4', -4212.6855 + $i, 8819.2585, 10.5, 90.25) . l32($i, -$i, 1000);
    };
    private_stream('innovv', [
        &$innovv(1, 'ANW') . "V00\0" . "\0" x 16 . l32(5, -6, 7) . &$innovv(2, 'ASE'), "V00\0" . "\0" x 28,
        &$innovv(3, 'ANE') x 7, 'junk' x 10, &$innovv(4, 'ANW') ]);
    private_stream('innovv2', [ 'junk' x 10, &$innovv(1, 'ANW'), 'junk' x 10, &$innovv(2, 'ANW') ]);

    # text
    my $info = '$GPSINFO,0x0004,2021.08.09 13:27:37,2341.54561,12031.70135,8.0,51,153,0,0,';
    private_stream('gpsinfo', [
        "$info\r\$GSNRINFO,0.01,0.04,0.25\0", "$info\r\n$info\r\$GSNRINFO,1,2,3\r\$GSNRINFO",
        "\$GSNRINFO,0.5,0.6,0.7\r\$GPSINFO,1,2,3", "\$GSNRINFO,\0\0\r", '$GPSINFO,a,,b,c,d,e,f' ]);
    my @rmc = map { "\$$_" } (
        'GPRMC,172255.00,A,:985.95194,N,17170.14674,W,029.678,170.68,240822,,,D*7B',
        'GPRMC,002816.00,A,6820.67273,N,13424.26599,W,000.045,000.00,261122,,,A*79',
        'GNRMC,005241.5,A,:987.70873,S,17171.81293,E,,,141199,,,A*7F',
        'GPRMC,172255.00,A,zz85.95194,N,17170.14674,W,029.678,170.68,240822,,,D*7B',
        'GPRMC,172255.00,A,:985.95194,N,17170.14674,W,029.678,170.68,320822,,,D*7B',
        'GPRMC,172255,,:985.95194,N,17170.14674,W,1,2,011300,,,D*7B', 'GPRMC,1' );
    private_stream("nmea$_", [ "xx$rmc[$_]\r\n$rmc[0]", $rmc[2] ], pid => 0xe1b) foreach 0 .. $#rmc;
    put('gsensor.ts', program([ [ 0x81, 0x113 ] ], sub {
        my $t = shift;
        pes($t, 0x113, $ac3, 0xbd);
        foreach ('$GSENSORD, 1, 22,333,abc', '$GSENSORD,4,5,6,abc') {
            pes($t, 0xe1b, $rmc[0], 0xbd, "\x80\0\0");
            pes($t, 0xe1a, $_, 0xbd, "\x80\0\0");
        }
    }));

    # other binary formats
    my $viofo = sub {
        my ($i, @ref) = @_;
        return "\0" x 32 . l32(12, 34, 56) . "A\0\0\0" . pack('f<a4f<a4f<2', -34.5 + $i, $ref[0], 120.25, $ref[1],
            55.5, 180) . l32(22, 3, 4);
    };
    private_stream('viofo', [
        &$viofo(0, 'N', 'W') . "\0" x 50, &$viofo(1, 'S', 'E'), substr(&$viofo(1, 'S', 'E'), 0, 80) ], pid => 0x1e4);
    my $dod = sub {
        my ($sec, $is_bad) = @_;
        return '$S' . b16(1000 + $sec, $is_bad ? 0x8123 : 4500, 2019) . pack('C4', 10, 9, 8, 7) . b16($sec * 10) .
            "\1" . b32(451234567, -1221234567) . "\0" x 7;
    };
    my $start = "\0" x 32;
    private_stream('dod', [
        $start . join('', map { &$dod($_, $_ & 1) } 5, 6, 1 .. 4) . "\xfd\xff\0\0\xff\xff\0\0\1\0", 'other' x 20,
        $start . join('', map { &$dod($_) } 0 .. 6) . 'x' x 31 ]);
    private_stream('dod2', [ $start . &$dod(1) . "\0" x 64 . &$dod(2), $start . &$dod(9) . $start, $start . &$dod(9) ]);

    # LigoGPS and similar text
    my $ligo = '2024/03/02 12:13:14 N:47.12345 W:122.54321 35.5 km/h x:0.010 y:-0.020 z:1.000';
    $ligo = "LIGOGPSINFO\0" . "\0" x 8 . zeros('####' . b32(1, 0x54) . $ligo, 0x84);
    private_stream('ligo160', [ ($ligo) x 2 ], type => 6, id => 0xbf);
    private_stream('ligo200', [ (zeros($ligo, 200)) x 2 ], type => 6, id => 0xbf);
    private_stream('ligo_skip', [ 'skip' . b32(160) . zeros($ligo, 200), 'zzz' ], id => 0xbf);
    my $viidure = 'Viidure2026/04/16 01:01:02 N:42.211424 W:88.320975 89.1 km/h 267.38 237.80 10' .
        ' x:-0.001 y:-0.001 z:-0.001';
    (my $viidure2 = $viidure) =~ s/N:(.*) W:/S:$1 E:/;
    private_stream('viidure', [ zeros($viidure, 170), zeros($viidure2, 170), 'Viidure2026', 'none' ], type => 6,
        id => 0xbf);
    private_stream('viidure2', [ 'none', zeros($viidure, 170) ], type => 6, id => 0xbf);
    my $data = program([ [ 0x81, 0x113 ] ], sub { pes($_[0], 0x113, $ac3, 0xbd) }) . "\0" x 8 . $ligo;
    put('trailer1.ts', $data . '&&&&' . b32(length($ligo) + 16));
    put('trailer2.ts', $data . '####' . b32(length($ligo) + 16));
    put('trailer3.ts', $data . '####' . b32(1 << 30));
    put('trailer4.ts', $data . '&&&&' . b32(8));
}

# ---- MISB metadata in transport streams ----------------------------------------------------

sub misb_streams {
    # lengths and tag IDs have a variable size
    my $len = sub {
        my $n = shift;
        return $n < 128 ? pack('C', $n) : $n < 256 ? "\x81" . pack('C', $n) : "\x82" . b16($n);
    };
    my $id = sub {
        my $n = shift;
        my @c = $n & 0x7f;
        unshift @c, 0x80 | ($n & 0x7f) while $n >>= 7;
        return pack 'C*', @c;
    };
    my $items = sub { return join '', map { &$id($$_[0]) . &$len(length $$_[1]) . $$_[1] } @_ };
    my $record = sub { my ($key, $data) = @_; return hex_data($key) . &$len(length $data) . $data };
    my %metadata = (type => 0x15, pid => 0x1f1, id => 0xfc, desc => "\5\4KLVA");
    my $uas = '060e2b34020b01010e01030101000000';
    my $time = b64(1245257585099653);

    my $first = &$record($uas, &$items([ 2, $time ], [ 3, 'MISSION01' ], [ 5, b16(0x71c2) ], [ 10, 'Predator' ],
        [ 12, 'Geodetic WGS84' ], [ 13, b32(0x5595b66d) ], [ 14, b32(0x5b5360c4) ], [ 15, b16(0xc221) ], [ 65, "\2" ],
        [ 1, b16(0x1234) ]));
    my $second = &$record($uas, &$items([ 2, $time ], [ 48, "\1\1\2\2\1\1\3\5//CAN\4\0\5\0\6\2CA\x16\2\5\3" ],
        [ 74, "\1\1\2" ], [ 94, "\1\2\3" ], [ 120, "\1\2" ], [ 127, "\1" ], [ 1, "\0\0" ]));
    private_stream('type06', [ $first, $second, $first ], %metadata, type => 6, desc => '');
    private_stream('type15', [ "\0\0\0\0\0$first", "\1\2\3\4\5$second" ], %metadata, desc => '');
    private_stream('klva', [ $first, 'junk' x 20, $second, 'junk' x 30, $first ], %metadata, type => 6);
    private_stream('long', [ &$record($uas, &$items([ 2, $time ], [ 3, 'M' x 600 ], [ 10, 'P' x 500 ], [ 1, "\0\0" ])),
        $first ], %metadata);

    # each kind of value for each tag
    my @values = ('', "\0", "\x7f", "\x80", "\xff", "\0\0", "\0\1", "\x7f\xff", "\x80\0", "\x83\xff", "\x7c\0",
        "\xfc\0", "\x7e\0", "\xc8\0", "\xe8\0", "\xd0\0", "\xf0\0", "\1\2\3", "\xff\xff\xff", "\0\0\0\1",
        "\x7f\xff\xff\xff", "\x80\0\0\0", "\xff\xff\xff\xff", 'text', "a\0b", "\xe9t\xe9", "\xff\xff\xff\xff\xff\x7f",
        "\x80\1\2\3\4\5\6\7", pack('d>', -12345.678), "\1" x 9);
    my %tables = (
        nav => '060e2b3402030101434e415644494147', georegistration => '060e2b34020b01010e01030301000000',
        imaging => '060e2b34020b01010e01030302000000', vmti => '060e2b34020b01010e01030306000000',
        range => '060e2b34020b01010e0103030c000000', sar => '060e2b34020b01010e0103030d000000',
        position => '060e2b34020b01010e01030322000000', security => '060e2b34030101010e01030302000000',
    );
    foreach my $n (0 .. $#values) {
        # (at most 1024 bytes of a packet are used)
        my @records = map { my $start = $_; &$record($uas,
            &$items(map { [ $_, $values[$n] ] } $start .. $start + 47)) } 1, 49, 97;
        push @records, map { my $i = $_; &$record($tables{$_},
            &$items(map { [ $_, $values[($n + length($i) + $_) % @values] ] } 1 .. 45)) } sort keys %tables;
        # (directories in a directory)
        push @records, &$record($uas,
            &$items(map { [ $_, &$items(map { [ $_, $values[($n + $_) % @values] ] } 1 .. 24) ] } 48, 73, 95, 97, 98,
            99));
        private_stream(sprintf('value%02d', $n), \@records, %metadata);
    }

    # unknown keys and damaged records
    my $small = &$items([ 2, $time ], [ 3, 'M' ], [ 65, "\2" ]);
    my $good = &$record($uas, $small);
    my $unknown = substr($uas, 0, -2) . '99';
    private_stream('unknown', [
        &$record($unknown, "\1\2\3\2" . &$items([ 1, 'abc' ], [ 2, "\1\2" ], [ 200, "\5" ])),
        &$record($unknown, "\1\2\3\3"), &$record($unknown, "abc\5defgh") . $good,
        $good . &$record($unknown, 'abcdefgh'), &$record($unknown, '') . $good,
        $good . &$record('60010200010202000103020001040200', 'a number') ], %metadata);
    my $key = hex_data($uas);
    private_stream('lengths', [ (map { $key . $_ . $small } "\x7f", "\x84\xff\xff\xff\xff", "\xff", "\x80"), $good ],
        %metadata);
    private_stream('cut', [ map { &$record($uas, substr $small, 0, $_) } 0 .. length($small) - 1 ], %metadata);
    private_stream('ids', [
        &$record($uas, &$items([ 300, 'x' ], [ 20000, 'yy' ]) . "\xff\xff\xff\xff\xff\x7f\1z\3\1M"),
        &$record($uas, "\3\x82\0\1M\3\x81"), &$record($uas, "\3\xff\1") ], %metadata);
    # (without time stamps in the other table: their group would be that of the table that is used first)
    private_stream('ends', [ &$record($tables{range}, &$items([ 11, "\1" ], [ 11, '' ])),
        &$record($tables{range}, &$items([ 11, "\1" ], [ 12, "\x81" ])), &$record($uas, "$small\x83\1"),
        $good . &$record($unknown, 'ab') ], %metadata);
    private_stream('after_header', [ $good, "\1\2\3\4\5$good", "\1\2\3\4$good", 'none' x 20, $good ], %metadata,
        type => 6, desc => '');
}

# ---- H.264 video ---------------------------------------------------------------------------

# Bits of a sequence parameter set: numbers with a fixed size, and unsigned and signed Exp-Golomb codes
sub bits { my ($n, $val) = @_; return substr unpack('B32', b32($val)), 32 - $n }
sub ue { my $s = sprintf '%b', $_[0] + 1; return '0' x (length($s) - 1) . $s }
sub se { my $n = shift; return ue($n > 0 ? 2 * $n - 1 : -2 * $n) }

# Sequence parameter set with random values
sub parameter_set {
    my $profile = pick(66, 77, 100, 110, 122, 244);
    my $s = bits(8, $profile) . bits(16, rnd(65536)) . ue(rnd(4));
    if ($profile >= 100) {
        my $chroma = pick(0, 1, 2, 3, 3);
        $s .= ue($chroma) . ($chroma == 3 ? bits(1, rnd(2)) : '') . ue(rnd(3)) . ue(rnd(3)) . '0';
        my $has_scaling = rnd(2);
        $s .= $has_scaling;
        foreach my $i ($has_scaling ? 0 .. 7 : ()) {
            my $is_present = rnd(2);
            $s .= $is_present;
            next unless $is_present;
            my $next = 8;
            foreach my $j (0 .. ($i < 6 ? 15 : 63)) {
                my $delta = pick(0, 1, -1, 2, -8, 30, -50);
                $next = (8 + $delta) & 0xff;
                $s .= se($delta);
                last unless $next;
            }
        }
    }
    my $order = rnd(3);
    $s .= ue(rnd(9)) . ue($order);
    $s .= ue(rnd(5)) if $order == 0;
    if ($order == 1) {
        my $n = rnd(6);
        $s .= '1' . se(-3) . se(4) . ue($n) . join '', map { se(rnd(18) - 9) } 1 .. $n;
    }
    my $is_frame = rnd(2);
    $s .= ue(rnd(5)) . rnd(2) . ue(8 + rnd(292)) . ue(6 + rnd(194)) . $is_frame . ($is_frame ? '' : rnd(2)) . '1';
    my $is_cropped = rnd(2);
    $s .= $is_cropped . ($is_cropped ? join '', map { ue(rnd(12)) } 1 .. 4 : '') . '01';
    return pack 'B*', $s;
}

sub h264_streams {
    # NAL unit, with bytes that prevent start codes in the data
    my $escape = sub { my $s = shift; $s =~ s/\0\0(?=[\0-\x03])/\0\0\x03/g; return $s };
    # supplemental enhancement information
    # Inputs: 0-N) [ type, data ]
    my $sei = sub {
        my $data = '';
        foreach (@_) {
            foreach my $n ($$_[0], length $$_[1]) { $data .= "\xff" x int($n / 255) . pack 'C', $n % 255 }
            $data .= $$_[1];
        }
        return "\0\0\0\1\6" . &$escape("$data\x80");
    };
    my $guid = hex_data('17ee8c60f84d11d98cd60800200c9a66') . 'MDPM';
    # information of the camera
    # Inputs: 0-N) [ tag ID, four bytes ]
    my $mdpm = sub { return [ 5, $guid . pack('C', scalar @_) . join '', map { pack('C', $$_[0]) . $$_[1] } @_ ] };
    my @gps = (
        [ 0xb0, "\2\2\0\0" ], [ 0xb1, "N\0\0\0" ], [ 0xb2, b16(47, 1) ], [ 0xb3, b16(21, 1) ],
        [ 0xb4, b16(8000, 1000) ], [ 0xb5, "W\0\0\0" ], [ 0xb6, b16(122, 1) ], [ 0xb7, b16(5, 1) ],
        [ 0xb8, b16(100, 10) ], [ 0xb9, "\0\0\0\0" ], [ 0xba, b16(100, 2) ], [ 0xbb, b16(12, 1) ],
        [ 0xbc, b16(34, 1) ], [ 0xbd, b16(56, 1) ], [ 0xbe, "A\0\0\0" ], [ 0xbf, "3\0\0\0" ], [ 0xc0, b16(15, 10) ],
        [ 0xc1, "K\0\0\0" ], [ 0xc2, b16(100, 5) ], [ 0xc3, "T\0\0\0" ], [ 0xc4, b16(100, 7) ], [ 0xc5, "T\0\0\0" ],
        [ 0xc6, b16(100, 3) ], [ 0xc7, 'WGS-' ], [ 0xc8, "84\0\0" ], [ 0xca, '2020' ], [ 0xcb, ':01:' ],
        [ 0xcc, "02\0\0" ] );
    my @camera = (
        [ 0x13, "\x12\x34\x56\1" ], [ 0x18, "\xc2\x20\x20\7" ], [ 0x19, "\x21\x13\x45\x50" ], [ 0x70, "\0\1\2\3" ],
        [ 0x71, "\xf0\1\2\3" ], [ 0xa0, b16(1, 60) ], [ 0xa1, b16(28, 10) ], [ 0xa2, "\1\2\3\4" ],
        [ 0xe0, "\1\3\x20\x20" ], [ 0xe1, "\1\2\3\4" ], [ 0xe4, 'HDR-' ], [ 0xe5, 'CX11' ], [ 0xe6, "0\0\0\0" ],
        [ 0xee, "\1\2\3\4" ], [ 0x7f, "\1\2\3\4" ] );
    my ($delimiter, $picture) = ("\0\0\0\1\x09\x10", "\0\0\0\1\x65" . "\x88" x 900);
    my $size = hex_data('00000001 67640028acd100780227e5c04400000fa40002ee023c60c448 00000001 68ee3c80');
    my $video = sub {
        my ($name, @frames) = @_;
        put("$name.ts", program([ [ 0x1b, 0x1011 ] ], sub { pes($_[0], 0x1011, $_) foreach @frames }));
    };
    my @frames = (
        $delimiter . $size . &$sei([ 0, "\1" ], &$mdpm(@camera)) . $picture,
        $delimiter . &$sei([ 1, "\2\3" ], &$mdpm(@gps)) . $picture,
        $delimiter . &$sei([ 5, "\x45\xb5\x57\xc7" . 'zz' x 20 ], [ 4, "\1\2\3" ], &$mdpm(@gps[0 .. 11], @camera)) .
        $picture );
    &$video('frames', @frames[0, 1, 2, 0]);
    &$video('late', "\0\0\1\x65" . "\1" x 2000, @frames[2, 1, 0]);

    # all tags of the camera with several values
    my $n = 0;
    foreach my $val ("\0\1\0\2", "\xff\xff\xff\xff", "\1\0\0\0", "\x12\x34\x56\x78", "A\0\0\0") {
        ++$n;
        &$video("tags$n", map { my $i = $_; $delimiter . &$sei(&$mdpm(map { [ $_, $val ] } $i .. $i + 127)) .
            $picture } 0, 128);
    }
    &$video('order', $delimiter . &$sei(&$mdpm([ 0x70, "\1\2\3\4" ], [ 0x18, "\1\x20\x20\1" ])) . $picture);
    &$video('short', $delimiter . &$sei([ 5, "$guid\x0a\x18\1\2" ]) . $picture);

    # sequence parameter sets, and NAL units
    foreach my $i (1 .. 40) {
        my $data = parameter_set();
        $data = substr $data, 0, rnd(length $data) if $i > 32;
        &$video(sprintf('size%02d', $i), "$delimiter\0\0\0\1\x67" . &$escape($data) . $picture);
    }
    $n = 0;
    &$video('unit' . ++$n, $_ . "\x88" x 1200) foreach "\0\0\1\x86ab\0\0\1\x65", "\0\0\1\x65\0\0\1", 'nothing',
        "\0\0\1", "\0\0\1\0\0\1\0\0\1\6\0\0\1\7\0\0\3\0\0\3\1", "\0\0\0\1\x67\xff$picture";
}

# ---- MPEG audio and video ------------------------------------------------------------------

sub mpeg_files {
    # header of an audio frame
    my $audio = sub {
        my %f = (version => 3, layer => 1, protection => 1, bitrate => 9, rate => 0, padding => 0, private => 0,
            mode => 0, extension => 0, copyright => 0, original => 0, emphasis => 0, @_);
        return b32(0x7ff << 21 | $f{version} << 19 | $f{layer} << 17 | $f{protection} << 16 | $f{bitrate} << 12 |
            $f{rate} << 10 | $f{padding} << 9 | $f{private} << 8 | $f{mode} << 6 | $f{extension} << 4 |
            $f{copyright} << 3 | $f{original} << 2 | $f{emphasis});
    };
    my $rest = "\0" x 500;
    foreach my $version (0, 2, 3) {
        foreach my $layer (1, 2, 3) {
            foreach my $n (1 .. 14) {
                put("audio_v${version}_l${layer}_b$n.mp3", &$audio(version => $version, layer => $layer, bitrate => $n,
                    rate => $n % 3, mode => $n % 4, extension => ($n >> 1) % 4, copyright => $n & 1,
                    original => ($n >> 1) & 1, emphasis => (0, 1, 3)[$n % 3], protection => $n & 1,
                    private => ($n >> 2) & 1, padding => ($n >> 1) & 1) . $rest);
            }
        }
    }
    foreach ([ version => 1 ], [ layer => 0 ], [ bitrate => 0 ], [ bitrate => 15 ], [ rate => 3 ], [ emphasis => 2 ],
        [ layer => 3 ]) {
        my $name = "invalid_$$_[0]$$_[1]";
        put("$name.mp3", &$audio(@$_) . $rest);
        put("${name}_then.mp3", &$audio(@$_) . "\xff\xff" . &$audio() . $rest);
        put("$name.mus", &$audio(@$_) . "\xff" . &$audio() . $rest);
    }

    # Xing header
    # Inputs: 0) data after it, 1-N) options: version, mode, tag, flags, scale
    my $xing = sub {
        my ($after, %opt) = (@_);
        my ($version, $mode) = (defined $opt{version} ? $opt{version} : 3, $opt{mode} || 0);
        my $side = $version == 3 ? ($mode == 3 ? 17 : 32) : ($mode == 3 ? 9 : 17);
        my $flags = defined $opt{flags} ? $opt{flags} : 0xf;
        return &$audio(version => $version, mode => $mode) . "\0" x $side . ($opt{tag} || 'Xing') . b32($flags) .
            ($flags & 1 ? b32(1000) : '') . ($flags & 2 ? b32(500000) : '') . ($flags & 4 ? pack 'C*', 0 .. 99 : '') .
            ($flags & 8 ? b32(defined $opt{scale} ? $opt{scale} : 78) : '') . $after;
    };
    my $lame = sub {
        my ($method, $lowpass, $flag, $bitrate, $misc) = @_ ? @_ : (4, 195, 0x24, 128, 0x5a);
        return 'LAME3.99r' . pack('C2', $method, $lowpass) . "\0\0\0\0\1\2\3\4" . pack('C2', $flag, $bitrate) .
            "\x24\5\x78" . pack('C', $misc) . "\0" x 210;
    };
    foreach ([ 3, 0 ], [ 3, 1 ], [ 3, 3 ], [ 2, 0 ], [ 2, 3 ], [ 0, 2 ]) {
        my ($version, $mode) = @$_;
        put("xing_v${version}_m${mode}_$_.mp3", &$xing(&$lame(), version => $version, mode => $mode,
            tag => $_)) foreach qw(Xing Info VBRI);
    }
    foreach (0 .. 31) {
        put("flags$_.mp3", &$xing(&$lame() . "\0" x 300, flags => $_));
        put("flags${_}_cut.mp3", &$xing(substr(&$lame(), 0, 40), flags => $_));
    }
    put("xing_cut$_.mp3", substr &$xing(&$lame()), 0, 36 + 5 * $_) foreach 0 .. 27;
    put("scale$_.mp3", &$xing(&$lame(), scale => $_)) foreach 0, 1, 9, 10, 57, 99, 100, 101, 0xffffffff;
    my $n = 0;
    foreach ('LAME3.90.', 'LAME3.89 (beta)     xyz', 'LAME3.100', 'LAME3.8  ', 'LAME     ', 'GOGO3.13b', 'GOGO',
        'LAME', 'LAMEZZZZZ', 'Lavf58.29', 'RCA mp3PRO Encoder', 'xxTHOMSON mp3PRO Encoder1.0.12345',
        'xxTHOMSON mp3PRO Encoder1.0', 'zzMPGE', "LAME3.90\xff")
    {
        ++$n;
        put("encoder$n.mp3", &$xing($_ . "\0" x 100));
        put("encoder${n}_cut.mp3", &$xing($_));
        put("encoder${n}_info.mp3", &$xing($_ . "\0" x 30, tag => 'Info'));
    }
    put("lame$_.mp3", &$xing(&$lame($_ * 17, $_ * 17, $_ * 17, $_ * 17, $_ * 17))) foreach 0 .. 15;
    put("lame_cut$_.mp3", &$xing(substr &$lame(), 0, $_)) foreach 9 .. 12, 18, 20 .. 25;

    # video headers, and files with both
    my $video = sub {
        my %f = (width => 720, height => 576, aspect => 2, rate => 3, bitrate => 0x3ffff, @_);
        return "\0\0\1\xb3" . b32($f{width} << 20 | $f{height} << 8 | $f{aspect} << 4 | $f{rate}, $f{bitrate} << 14);
    };
    foreach (0 .. 15) {
        put("aspect$_.mpg", &$video(aspect => $_) . $rest);
        put("rate$_.mpg", &$video(rate => $_) . $rest);
    }
    put("bitrate$_.mpg", &$video(bitrate => $_) . $rest) foreach 0, 1, 2500, 0x3ffff, 0x3fffe;
    my $pack = "\0\0\1\xba";
    my $stream = "\0\0\1\xc0\1\2\x81\x80\5\0\0\0\0\0";
    my $layer2 = &$audio(layer => 2, bitrate => 12) . $rest;
    my %files = (
        'video_audio.mpg' => $pack . "\x44" x 10 . &$video() . $rest . $stream . $layer2,
        'audio_video.mpg' => $pack . $stream . $layer2 . &$video() . $rest,
        'video_video.mpg' => &$video(aspect => 0) . &$video(aspect => 1) . $rest . &$video(),
        'audio_audio.mpg' => "$pack$stream\xff\xff\xff" . &$audio(layer => 2) . $rest . $stream . &$audio(),
        'none.mpg' => $pack . $rest, 'mp3_first.mpg' => $pack . &$audio() . $rest . &$video() . $rest,
        'end_code.mpg' => "\0\0\1\xb9" . &$video() . $rest, 'only_audio.mpg' => $stream . $rest,
        'xing.mpg' => "$pack\0\0\1\xc0" . &$xing(&$lame()), 'late.mpg' => $pack . "\0" x 262130 . &$video() . $rest,
        'late2.mpg' => $pack . "\0" x 262144 . &$video() . $rest, 'mp2.mp2' => $layer2,
        'mpa.mpa' => &$audio(layer => 3) . $rest, 'a.dat' => &$video() . $rest, 'vob.vob' => $pack . &$video() . $rest,
        'mpga.mpga' => &$audio() . $rest );
    put($_, $files{$_}) foreach sort keys %files;
    put_cut('short.mpg', &$video(), 7 .. 11);
    foreach (1 .. 40) {
        my $data = join '', map { pack 'C', pick(0xff, 0xfb, 0xf3, 0xe0 | rnd(32), rnd(256), 0x90, 0) } 1 .. 300;
        put(sprintf('random%02d.mp3', $_), ($_ % 3 ? '' : "ID3\3\0\0\0\0\0\0") . $data);
    }
}

# ---- Flash ---------------------------------------------------------------------------------

# Values of the Action Message Format
sub double { return "\0" . pack 'd>', shift }
sub boolean { return "\1" . pack 'C', shift }
sub string { return "\2" . s16(shift) }
sub amf_date { my ($time, $zone) = @_; return "\x0b" . pack('d>', $time) . b16($zone) }
sub array { return "\x0a" . b32(scalar @_) . join '', @_ }
sub members {
    my $s = '';
    while (@_) { $s .= s16(shift) . shift }
    return "$s\0\0\x09";
}
sub object { return "\3" . members(@_) }
sub mixed { return "\x08" . b32(@_ / 2) . members(@_) }

sub flv_files {
    # Inputs: 0) list of packets: [ type, data, length ], 1-N) options: flags, offset, padding
    my $flv = sub {
        my ($packets, %opt) = @_;
        my $data = "FLV\1" . pack('CN', defined $opt{flags} ? $opt{flags} : 5, defined $opt{offset} ? $opt{offset}
            : 9) . ($opt{padding} || '');
        my $last = 0;
        foreach (@$packets) {
            my ($type, $content, $len) = @$_;
            $len = length $content unless defined $len;
            $data .= b32($last, $type << 24 | $len) . "\0" x 7 . $content;
            $last = length($content) + 11;
        }
        return $data . b32($last);
    };
    my @streams = ([ 8, "\x2f\0" . 'a' x 30 ], [ 9, "\x17\0" . 'v' x 40 ]);
    my $file = sub {
        my ($name, @meta) = @_;
        put("$name.flv", &$flv([ (map { [ 0x12, $_ ] } @meta), @streams ]));
    };
    my $meta = sub { return string('onMetaData') . join '', @_ };

    my @basic = (
        duration => double(12.345), width => double(640), height => double(480), videodatarate => double(512.5),
        audiodatarate => double(128), framerate => double(29.97002997), videocodecid => double(7),
        stereo => boolean(1), canSeekToEnd => boolean(0), hasVideo => boolean(7),
        creationdate => string("Thu Aug 05 10:11:12 2010  \n"), metadatadate => amf_date(1281003072123, -330),
        filesize => double(123456789), totaldatarate => double(1.2345), totalduration => double(3725.5),
        starttime => double(-5), purl => string('http://x/'), audiocodecid => string('mp4a') );
    &$file('mixed', &$meta(mixed(@basic)));
    &$file('object', &$meta(object(@basic)));
    &$file('typed', &$meta("\x10" . s16('com.x.Y') . members(@basic)));
    my $cue = sub {
        my $i = shift;
        return object(name => string("cue$i"), type => string('event'), time => double($i * 1.5), parameters => object(
            first => string("x$i"), 'second thing' => double(2), third => array(double(1), double(2), string('z')),
            fourth => object(inner => "\5", more => boolean(1))));
    };
    &$file('cue_points', &$meta(mixed(cuePoints => array(map { &$cue($_) } 0 .. 11), keyframes => object(
        times => array(map { double($_ / 3) } 0 .. 19), filepositions => array(map { double(1000 * $_) } 0 .. 19)))));
    &$file('cue_points2', &$meta(mixed(cuePoints => &$cue(1), cuePoints => mixed(0 => &$cue(2), 1 => &$cue(3)))));

    # all types of values
    my $inf = 9 ** 9 ** 9;
    my $long = sub { my ($type, $s) = @_; return $type . b32(length $s) . $s };
    &$file('types', &$meta(mixed(
        aNull => "\5", undefined => "\6", reference => "\7\0\5", longString => &$long("\x0c", 'long' x 100),
        anXML => &$long("\x0f", '<a>b</a>'), empty => array(), nested => array(array(double(1), double(2)),
        array(string('a'), boolean(1)), "\5", object(k => double(3))), unsupported => "\x0d", date0 => amf_date(0, 0),
        date1 => amf_date(-1000.5, 60), date2 => amf_date(1e15, 720), date3 => amf_date($inf, 0), inf => double($inf),
        negative => double(-$inf), nan => "\0\x7f\xf8" . "\0" x 6, big => double(1e300), small => double(1.5e-300),
        third => double(1 / 3), zero => "\0\x80" . "\0" x 7, int53 => double(2 ** 53 + 2), e15 => double(1e15),
        e16 => double(1e16), e20 => double(1e20), bool2 => boolean(2), bool255 => boolean(255))));
    &$file('names', &$meta(mixed(
        '' => double(1), 'with space' => double(2), 'dash-ed' => double(3), "\xc3\xa9t\xc3\xa9" => double(4),
        '1digit' => double(5), under_score => double(8), x => double(9), X => double(10), width => string('wide'),
        duration => string('long'), framerate => string('fast'), metadatadate => string('Now'), Warning => string('w'),
        Error => string('e'), FileName => string('f'), "end\n" => double(1))));
    &$file('text', &$meta(mixed(a => string("\xc3\xa9\xe4\xb8\xad\xf0\x9f\x98\x80"), b => string("\xff\xfe\x80"),
        c => string("a\0b"), d => string("\1\2\x7f"))));
    &$file('single', &$meta(double(5), string('string'), boolean(1), "\5\6\7\0\3", amf_date(1e12, 0),
        &$long("\x0c", 'll'), &$long("\x0f", '<x/>'), array(double(1)), object(a => double(1)), "\x0d\x09"));
    &$file("unknown$_", &$meta(mixed(a => double(1), b => pack('C', $_) . 'xxxx', c => double(2))),
        &$meta(pack 'C', $_)) foreach 4, 14, 17, 18, 127, 255;
    &$file('packets', string('onCuePoint') . object(name => string('x')), string('onXMPData') .
        mixed(liveXML => string($xmp)), &$meta(mixed(width => double(5))), double(1) . object(width => double(6)),
        object(height => double(7)), '', "\2", "\2\0\0");
    &$file('xmp', string('onXMPData') . mixed(liveXML => &$long("\x0c", $xmp), other => double(1)));

    # damaged data
    my $full = &$meta(mixed(duration => double(12.5), cuePoints => array(&$cue(0), &$cue(1)), stereo => boolean(1),
        d => amf_date(1281003072123, 60), r => "\7\0\1", l => &$long("\x0c", 'abc'), s => string('abc')));
    for (my $i = 0; $i < length $full; $i += 7) { &$file("cut$i", substr $full, 0, $i) }
    &$file('deep', &$meta(("\3" . s16('a')) x 30 . double(1) . "\0\0\x09" x 30));
    &$file('deep_array', &$meta(mixed(x => ("\x0a" . b32(1)) x 50 . double(1))));
    &$file('large_array', &$meta(mixed(x => "\x0a\xff\xff\xff\xff" . double(1) x 10)));

    # audio and video packets, and the headers
    foreach (0 .. 15) {
        put("stream$_.flv", &$flv([ [ 8, pack('C', $_ << 4 | $_) . 'x' x 20 ], [ 9, pack('C', 0x10 | $_) . 'y' x 5 ],
            [ 8, "\0" x 10 ] ]));
    }
    my @video = ([ 9, "\x17" ]) x 3;
    put("flags$_.flv", &$flv(\@video, flags => $_)) foreach 0, 1, 5;
    put('empty_audio.flv', &$flv([ [ 8, '' ], [ 9, "\x17" ] ]));
    put('missing_audio.flv', &$flv([ [ 9, "\x17" ], [ 8, '', 1280 ] ]));
    put('missing_meta.flv', &$flv([ [ 0x12, &$meta(mixed(a => double(1))), 500 ] ]));
    my @all = ([ 0x12, &$meta(mixed(@basic)) ], @streams);
    put('offset20.flv', &$flv(\@all, offset => 20, padding => "\0" x 11));
    put("offset$_.flv", &$flv(\@all, offset => $_)) foreach 0, 0xffffffff;
    put('other_types.flv', &$flv([ [ 15, 'abc' ], [ 31, '' ], [ 0, 'zz' ], [ 0x32, &$meta(mixed(a => double(1))) ],
        [ 0x28, "\x2f" x 4 ], @streams ]));
    put_cut('header.flv', "FLV\1\5\0\0\0\x09", 8);
    put('version2.flv', "FLV\2\5\0\0\0\x09" . "\0" x 50);
}

sub swf_files {
    # Header: rectangle with the given number of bits, frame rate and number of frames
    my $header = sub {
        my %opt = (x => 0, y => 0, x2 => 11000, y2 => 8000, bits => 15, rate => 12 * 256, frames => 100, @_);
        my $s = bits(5, $opt{bits}) . join '', map { bits($opt{bits}, $opt{$_}) } qw(x x2 y y2);
        return pack('B*', $s) . l16($opt{rate}, $opt{frames});
    };
    # Tag, with an extended size if it's necessary or wanted
    my $tag = sub {
        my ($type, $data, $extended) = @_;
        my $len = length $data;
        return ($extended || $len >= 0x3f ? l16($type << 6 | 0x3f) . l32($len) : l16($type << 6 | $len)) . $data;
    };
    my $file = sub {
        my ($body, $version) = @_;
        return pack('C', defined $version ? $version : 9) . l32(length($body) + 8) . $body;
    };
    my $compress = sub {
        my ($body, @opt) = @_;
        return 'CWS' . substr(&$file($body), 0, 5) . Compress::Zlib::compress($body, @opt);
    };
    my $attributes = &$tag(69, "\x19\0\0\0");
    my ($meta, $end) = (&$tag(77, $xmp), &$tag(0, ''));
    my $huge = $header->() . $attributes . l16(77 << 6 | 0x3f);
    my %body = (
        attributes => $header->() . $attributes . $meta . &$tag(9, "\1\2\3") . $end, no_metadata => $header->() .
        &$tag(69, "\1\0\0\0") . $meta, no_attributes => $header->() . &$tag(9, "\1\2\3") . $meta,
        metadata => $header->() . $meta . $end, short => $header->() . &$tag(77, '<xmp/>') . $end,
        extended => $header->() . &$tag(69, "\x10\0\0\0", 1) . &$tag(9, "\1\2\3", 1) . $meta . $end,
        empty => $header->() . &$tag(69, ''), rate0 => &$header(rate => 0) . &$tag(69, "\0"),
        bits0 => &$header(bits => 0), bits31 => &$header(bits => 31, x2 => 0x7fffffff, rate => 0x1234,
        frames => 65535) . &$tag(69, "\x10\0\0\0"), negative => &$header(x => 12000, y => 9000), long => $header->() .
        $attributes . &$tag(9, 'z' x 200) . &$tag(10, "\0" x 5000) .
            &$tag(77, $xmp . ' ' x 9000) . $end,
        huge => $huge . l32(1000001) . 'x' x 100, huge2 => $huge . l32(1000000) . 'x' x 100, end1 => $header->() .
            &$tag(69, "\x10") . "\1",
        end2 => $header->() . &$tag(69, "\x10\0\0\0") . "\1\2", end3 => "$huge\1\2\3", exact => $header->() .
            l16(77 << 6 | 0x3e) . 'x' x 20,
        exact2 => $header->() . &$tag(77, 'y' x 0x3e), zeros => $header->() . $attributes . "\0" x 20 . $meta );
    foreach (sort keys %body) {
        put("$_.swf", 'FWS' . &$file($body{$_}));
        put("${_}_compressed.swf", &$compress($body{$_}));
    }
    my $body = $body{attributes};
    put('stored.swf', &$compress($body, 0));
    put("version$_.swf", 'FWS' . &$file($body, $_)) foreach 0, 1, 255;
    my $data = &$compress($body);
    put_cut('part.swf', 'FWS' . &$file($body), 7, 8, 10, 12, 20, 40, 71 .. 73, 100, 136, 200);
    put_cut('part_compressed.swf', $data, 8, 9, 10, 12, 20, 40, 71 .. 73, 100, 136, 200);
    foreach (8, 9, 10, 15, 40, 80, 150) {
        my $copy = $data;
        substr($copy, $_, 1) = substr($copy, $_, 1) ^ "\x55";
        put("damaged$_.swf", $copy);
    }
}

# ---- RealAudio and RealMedia ---------------------------------------------------------------

sub real_files {
    my $chunk = sub { my ($id, $data, $size) = @_; return $id . b32(defined $size ? $size : length($data) + 10) .
        "\0\0" . $data };
    my $media = sub { my ($size, @chunks) = @_; return '.RMF' . b32($size) . "\0\0" . b32(0, scalar @chunks) . join '',
        @chunks };
    my $properties = sub { return &$chunk('PROP', b32(450000, 350500, 1000, 777, 1234, 65432, 1500, 7777, 888) .
        b16(3, @_ ? shift : 11)) };
    my $stream = sub {
        my ($num, $mime, $name, $info) = @_;
        $info = '' unless defined $info;
        return &$chunk('MDPR', b16($num) . b32(64000, 32100, 600, 555, 0, 4000, 65432) . s8($name || 'Audio Stream',
            $mime) . b32(length $info) . $info);
    };
    my $content = sub { return &$chunk('CONT', s16(@_)) };
    # Properties of the file: name, type, value, version, size
    my $property = sub {
        my ($name, $type, $val, $version, $size) = @_;
        my $data = s8($name) . b32($type) . s16($val);
        return b32(defined $size ? $size : length($data) + 6) . b16($version || 0) . $data;
    };
    my $info = sub {
        my ($props, @streams) = @_;
        my $data = b16(0, scalar @streams, @streams) . b32(map { 1000 + $_ } @streams) . b16(@streams + 1, 0,
            @streams) . b16(scalar @$props) . join '', @$props;
        return b32(length($data) + 4) . $data;
    };
    my $file_info = sub { return &$stream(2, 'logical-fileinfo', 'File info', $_[0]) };
    my @props = (
        &$property('Indexable', 0, b32(1)), &$property('Keywords', 2, "one, two\0"), &$property('Description', 2,
        'desc'), &$property('File ID', 2, 'abc-def'), &$property('Content Rating', 0, b32(3)),
        &$property('Content Rating', 0, b32(9)), &$property('audioMode', 2, "music\0"), &$property('Creation Date', 2,
        '17/8/2006 9:05:07'), &$property('Modification Date', 2, 'not a date'), &$property('Generated By', 2,
        'Some program 1.0'), &$property('New Tag', 2, 'new'), &$property('other', 0, b32(5, 6)),
        &$property('binary', 1, "\1\2\3"), &$property('bad-name!', 2, 'zzz'), &$property('afterwards', 2, 'x'),
        &$property('version1', 2, 'skipped', 1), &$property('Audiences', 2, '') );
    my $audio = &$stream(0, 'audio/x-pn-realaudio');
    my $after = &$content('after', 'data', '', '');
    put('all.rm', &$media(18, &$properties(), $audio, &$stream(1, 'video/x-pn-realvideo', 'Video Stream'),
        &$file_info(&$info(\@props, 0, 1)), &$content('Title', "Aut\xe9r", '(c)', "Comment\0")));
    put('single.rm', &$media(18, &$properties(), &$stream(0, "audio/x-pn-realaudio\0zz"),
        &$file_info(&$info([ @props[0 .. 2] ], 0, 1)), $after));
    put('no_mime.rm', &$media(18, &$properties(0), &$stream(0, '')));
    put('twice.rm', &$media(18, (map { &$properties($_) } 0 .. 4), (map { &$stream($_, "a/b$_") } 0 .. 3), $after,
        &$content(5 .. 8)));
    put('data.rm', &$media(18, &$properties(), &$chunk('DATA', "\0" x 20), $after));
    put('unknown.rm', &$media(18, &$chunk('XXXX', '1234'), &$chunk("ab\0c", '1234'), &$properties(), "\0" x 10,
        $after));
    my $n = 0;
    put('chunk' . ++$n . '.rm', &$media(18, $_, $after)) foreach &$chunk('PROP', '', 1 << 31), &$chunk('PROP', '', 9),
        &$chunk('PROP', '', 10), &$chunk('PROP', '123', 100), &$chunk('XXXX', '123', 100),
        &$chunk('XXXX', '123', 0x7fffffff);
    put("header$_.rm", &$media($_, &$properties())) foreach 0, 7, 8, 9, 17, 30, 0x7fffffff, 0x80000000, 0xffffffff;
    my $x = &$property('a', 2, 'x');
    $n = 0;
    foreach ([ &$property('a', 2, 'x', 0, 5) ], [ &$property('a', 2, 'x', 0, 6) ], [ substr $x, 0, -3 ],
        [ substr $x, 0, 9 ], [ substr $x, 0, -1 ], [ ], [ &$property('', 2, 'empty name') ],
        [ &$property('a', 0, "\1\2") ], [ &$property('a', 0, '') ], [ &$property('a', 2, "\0") ],
        [ map { &$property("n$_", 2, "v$_") } 0 .. 39 ], [ &$property('a', 2, 'x', 7, 1 << 20) ],
        [ &$property('a', 3, 'xyz'), &$property('b', 0xffffffff, 'xyz') ], [ substr $x, 0, 6 ],
        [ $x, substr $x, 0, 6 ])
    {
        put('properties' . ++$n . '.rm', &$media(18, &$file_info(&$info($_, 0, 1))));
    }
    put('streams0.rm', &$media(18, &$file_info(&$info([ @props[0, 1] ]))));
    put('streams99.rm', &$media(18, &$file_info(b32(50) . b16(0, 999) . "\0" x 40)));

    # Metadata at the end: name, type, value, and options: flags, sub (list of others), size,
    # len (of the value), at (offset of the value), count (number of others), gap
    my $meta = sub {
        my ($name, $type, $val, %opt) = @_;
        my $gap = "\xee" x ($opt{gap} || 0);
        my @sub = @{$opt{sub} || [ ]};
        my $data = $name . $gap . b32(defined $opt{len} ? $opt{len} : length $val) . $val;
        my $at = defined $opt{at} ? $opt{at} : 28 + length "$name$gap";
        my $pos = 28 + length $data;
        $data .= "\0" x 8 x @sub . join '', @sub;
        return b32(defined $opt{size} ? $opt{size} : 28 + length $data, $type, $opt{flags} || 0, $at, $pos,
            defined $opt{count} ? $opt{count} : scalar @sub, length $name) . $data;
    };
    my @meta = (
        &$meta("Album\0", 9, '', sub => [ &$meta("Name\0", 1, "The album\0"), &$meta('Number', 4, b32(7),
        flags => 1) ]), &$meta('Track', 9, '', flags => 2, sub => [ &$meta('Category', 2, "a\tb"),
        &$meta('Comments', 1, 'c', sub => [ &$meta('DataSize', 4, b32(3), flags => 4) ]),
            &$meta('Lyrics', 1, "la\0la") ]),
        &$meta('Flag1', 3, "\1", flags => 7), &$meta('Flag4', 3, b32(1)), &$meta('Flag2', 3, "\1\2"),
            &$meta('Bin', 5, "\0\1\2\3"),
        &$meta('Link', 6, 'http://x/'), &$meta('Date', 7, "20060817090507\0"), &$meta('Date2', 7, 'yesterday'),
            &$meta('File', 8, 'a.txt'),
        (map { &$meta("Type$_", $_, 'xyz') } 0, 10, 11), &$meta('Odd-name x/1', 1, 'v'), &$meta('', 1, 'no name'),
            &$meta('Empty', 1, ''),
        &$meta('Number0', 4, ''), &$meta('Number2', 4, "\1\2"), &$meta('Gap', 1, 'gap', gap => 5) );
    my $id3 = 'TAG' . join '', map { zeros(@$_) } [ 'Title', 30 ], [ 'Artist', 30 ], [ 'Album', 30 ], [ '1999', 4 ],
        [ 'Comment', 28 ], [ "\0\7\x11", 3 ];
    my $start = &$media(18, &$properties(), $audio, &$chunk('DATA', "\0" x 20));
    my $file = sub {
        my ($name, $data, $len, $end) = @_;
        put("$name.rm", $start . $data . 'RMJE' . b32(1, defined $len ? $len : length $data) . ($end || $id3));
    };
    my $header = 'RJMD' . b32(1);
    &$file('metadata', $header . join '', @meta);
    put('metadata_chunk.rm', &$media(18, &$chunk('RJMD', "\0\1\2\3" . join '', @meta),
        &$chunk('RJMD', join '', @meta)));
    &$file('metadata_only', $header . $meta[0], undef, 'x' x 128);
    &$file('footer1', "XXXX$header$meta[0]");
    &$file("footer_length$_", $header . $meta[0], $_) foreach 0, 1 << 30;
    &$file('footer3', $header);
    &$file('footer4', "RJMD\0\0\0");
    $n = 0;
    foreach ([ size => 0 ], [ size => 1000 ], [ size => 35 ], [ at => 5 ], [ at => 28 ], [ at => 1000 ],
        [ len => 1000 ], [ len => 20 ], [ count => 1 ], [ count => 1000 ], [ count => 0xffffffff ])
    {
        &$file('metadata' . ++$n, $header . &$meta('a', 1, 'x', @$_) . $meta[3]);
    }
    &$file('metadata' . ++$n, "$header$_") foreach 'junk' x 5, $meta[3] . 'junk' x 20, "$meta[3]z";
    my $deep = &$meta('x', 1, 'deep');
    $deep = &$meta("d$_", 9, '', sub => [ $deep ]) foreach 1 .. 30;
    &$file('metadata_deep', $header . $deep);

    # RealAudio
    my $version3 = b16(1, 1, 1, 1, 0x7a8) . b32(123456) . s8('Title3', 'Artist3', '(c)', 'Comment3') . "\1\4lpcJ";
    my $start4 = sub { my $v = shift; return ".ra$v" . b32(5000) . b16($v) . b32(78) . b16(1) . b32(40, 100000, 9000,
        5) . b16(12, 240, 20) };
    my $version4 = &$start4(4) . b16(0, 8000, 0, 16, 1) . s8('sipr', 'sipr') . "\1" . b16(7) . s8('Title4', 'Artist4',
        '', "c\0d");
    my $version5 = &$start4(5) . b16(44100, 44101) . b32(16) . b16(2) . 'genrcook';
    my $magic = ".ra\xfd";
    put_cut('version3.ra', $magic . b16(3, 0) . $version3, map { 8 + $_ } 0, 1, 2, 8, 14, 15, 20, 22, 30);
    put_cut('version4.ra', $magic . b16(4, 0) . $version4, map { 8 + $_ } 3, 30, 50, 60, 66, 70, 75);
    put_cut('version5.ra', $magic . b16(5, 0) . $version5 . "\0" x 50, map { 8 + $_ } 3, 30, 50, 60, 66, 70, 75);
    put("version$_.ra", $magic . b16($_, 58) . $version3 . "\0" x 600) foreach 6, 33;

    # files with URLs
    my @lines = ('http://example.com/a.rm', 'text line', 'rtsp://example.com/b', 'pnm://x/y.ra', 'https://z', '',
        '  indented', 'last');
    foreach ([ lf => "\n" ], [ crlf => "\r\n" ], [ cr => "\r" ], [ double => "\n\n" ]) {
        my ($name, $end) = @$_;
        put("$name.ram", join $end, @lines);
        put("${name}2.ram", join $end, @lines, '');
        put("$name.rpm", join $end, @lines[2 .. 7, 0, 1]);
    }
    my %files = (
        no_end => 'rtsp://example.com/b', html => "http://example.com/index.html\nx\n",
        second => "rtsp://a/b\nhttp://example.com/index.html\n",
        extension => "http://example.com/a.RMVB\nhttp://x/y.smil\n", extension2 => "http://example.com/a.rmx\n",
        long => "rtsp://a/b\n" . 'x' x 254 . "\nafter\n" . 'x' x 256 . "\nnever\n", long2 => 'rtsp://' . 'x' x 300 .
        "\nafter\n", late => 'rtsp://' . 'x' x 200 . "\r\n\r\na\nb", bytes => "pnm://a\0b\n\xff\xfe\n\xc3\xa9\n",
        zero => "pnm://a\n0\n0\n" );
    put("$_.ram", $files{$_}) foreach sort keys %files;
    put('upper.RPM', "rtsp://a/b\nx");
}

# ---- ASF -----------------------------------------------------------------------------------

sub asf_files {
    no warnings 'portable';
    my $id = sub {
        my @p = split /-/, shift;
        return l32(hex $p[0]) . l16(hex $p[1], hex $p[2]) . hex_data($p[3] . $p[4]);
    };
    my $text = sub { return u16le(shift) . "\0\0" };
    # Object: ID, data, size (if it isn't right)
    my $object = sub { my ($guid, $data, $size) = @_; return &$id($guid) .
        l64(defined $size ? $size : 24 + length $data) . $data };
    my %guid = (
        header => '75B22630-668E-11CF-A6D9-00AA0062CE6C', data => '75B22636-668E-11CF-A6D9-00AA0062CE6C',
        extension => '5FBF03B5-A92E-11CF-8EE3-00C00C205365', properties => '8CABDCA1-A947-11CF-8EE4-00C00C205365',
        stream => 'B7DC0791-A9B7-11CF-8EE6-00C00C205365', content => '75B22633-668E-11CF-A6D9-00AA0062CE6C',
        branding => '2211B3FA-BD23-11D2-B4B7-00A0C955FC6E', attributes => 'D2D0A440-E307-11D2-97F0-00A0C95EA850',
        metadata => 'C5F8CBEA-5BAF-4877-8467-AA8C44FA4CCA', library => '44231C94-9498-49D1-A141-1D134E457054',
        codecs => '86D15240-311D-11D0-A3A4-00A0C90348F6', xmp => 'BE7ACFCB-97A9-42E8-9C71-999491E3AFAC',
        audio => 'F8699E40-5B4D-11CF-A8FD-00805F5C442B', video => 'BC19EFC0-5B4D-11CF-A8FD-00805F5C442B',
        spread => 'BFC3CD50-618F-11CF-8BB2-00AA00B4E220', none => '00000000-0000-0000-0000-000000000000',
        unknown => '00112233-4455-6677-8899-AABBCCDDEEFF', file => '01234567-89AB-CDEF-0123-456789ABCDEF',
    );
    my $header = sub { return &$object($guid{header}, l32(scalar @_) . "\1\2" . join '', @_) };
    my $extension = sub {
        my $data = join '', @_;
        return &$object($guid{extension}, &$id('ABD3D211-A9BA-11CF-8EE6-00C00C205365') . l16(6) . l32(length $data) .
            $data);
    };
    my $properties = sub {
        my ($time, $duration) = @_ ? @_ : (128166372003061629, 123456789);
        return &$object($guid{properties}, &$id($guid{file}) . l64(987654321, $time, 1234, $duration, $duration,
            3000) . l32(2, 1400, 1500, 256000));
    };
    my $stream = sub {
        my ($type, $correction, $num, $data) = @_;
        return &$object($guid{stream}, &$id($type) . &$id($correction) . l64(1500000) . l32(length $data, 0) .
            l16($num) . l32(0) . $data);
    };
    my $audio = l16(0x161, 2) . l32(44100, 16000) . l16(1, 16);
    my $video = l32(640, 480) . "\2" . l16(40);
    my $content = sub { return &$object($guid{content}, l16(map { length } @_) . join '', @_) };
    my $branding = sub { my $type = shift; return &$object($guid{branding}, l32($type) . join '',
        map { l32(length) . $_ } @_) };
    # Attributes: number, and lists with name, data type and value
    my $attributes = sub {
        my $n = shift;
        return &$object($guid{attributes}, l16($n) . join '', map {
            my ($name, $type, $val) = @$_;
            $name = &$text($name);
            l16(length $name) . $name . l16($type, length $val) . $val;
        } @_);
    };
    my $library = sub {
        my ($kind, $n, @list) = @_;
        my $num = 0;
        return &$object($guid{$kind}, l16($n) . join '', map {
            my ($name, $type, $val) = @$_;
            $name = &$text($name);
            l16(1, $num++, length $name, $type) . l32(length $val) . $name . $val;
        } @list);
    };
    my $codecs = sub {
        my $n = shift;
        return &$object($guid{codecs}, "\0" x 16 . l32($n) . join '', map {
            my ($type, $name, $desc, $info) = @$_;
            l16($type, length($name) / 2) . $name . l16(length($desc) / 2) . $desc . l16(length $info) . $info;
        } @_);
    };
    my $picture = sub { my ($type, $mime, $desc, $data) = @_; return pack('C', $type) . l32(length $data) .
        &$text($mime) . &$text($desc) . $data };
    my @list = (
        [ 'WM/AlbumTitle', 0, &$text('The Album') ], [ 'WM/Track', 3, l32(5) ], [ 'WM/WM/Double', 0, &$text('x') ],
        [ 'IsVBR', 2, l32(1) ], [ 'Seekable', 2, l32(0) ], [ 'PeakValue', 3, l32(1, 2) ],
        [ 'Duration', 4, l64(12345678901234567890) ], [ 'Rating', 5, l16(99) ], [ 'WM/MediaClassPrimaryID', 1,
        &$id($guid{file}) ], [ 'WM/MediaClassSecondaryID', 1, 'short' ],
        [ 'WM/Picture', 1, &$picture(3, 'image/jpeg', 'A cover', $jpeg) ],
        [ 'WM/EncodingTime', 0, &$text('2006:01:02 03:04:05') ], [ 'New Tag', 0, &$text('unknown one') ],
        [ "\xc3\x9cn\xc3\xafcode", 0, &$text("\xe2\x82\xac \xf0\x9f\x98\x80") ], [ "\xe6\x97\xa5\xe6\x9c\xac", 0,
        &$text("\xe6\x97\xa5\xe6\x9c\xac") ], [ 'empty', 0, '' ], [ 'empty1', 1, '' ], [ 'empty2', 3, '' ],
        [ 'raw', 1, "\0\1\2\3" x 30 ], [ 'type6', 6, &$id($guid{audio}) ], [ 'type9', 9, 'abc' ], [ 'odd', 0, "a\0b" ],
        [ 'short32', 3, "\1\2" ], [ 'a/b c-d', 0, &$text('strange name') ], [ '', 0, &$text('no name') ],
        [ 'GROUPS', 0, &$text('groups') ], [ 'Author', 0, u16le('An author') ],
        [ 'Title', 0, &$text('T1') . &$text('T2') ] );
    my @codecs = ([ 1, &$text('Windows Media Video 9'), &$text('Professional'), 'WMV3' ],
        [ 2, &$text('Windows Media Audio 9'), &$text('64 kbps'), "\x61\1" ], [ 0xffff, &$text('Other'), &$text(''),
        '' ], [ 3, '', '', '' ]);
    my @main = (&$properties(), &$stream($guid{audio}, $guid{spread}, 1, $audio),
        &$stream($guid{video}, '20FB5700-5B55-11CF-A8FD-00805F5C442B', 0x8002, $video),
        &$content(map { &$text($_) } qw(Title Author Copyright Description Rating)), &$attributes(scalar @list, @list),
        &$codecs(4, @codecs), &$branding(2, $jpeg, 'http://banner/', 'http://copyright/'));
    my $more = &$extension(&$library('metadata', scalar @list, @list), &$library('library', scalar @list,
        map { [ $$_[0], $$_[1], $$_[2] x 3 ] } @list), map { &$object($_, 'abcd') } $guid{header}, $guid{unknown},
        '14E6A5CB-C672-4332-8399-A96952065B5A', 'D4FED15B-88D3-454F-81F0-ED5C45999E24');
    my ($data, $xmp_object) = (&$object($guid{data}, "\0" x 50), &$object($guid{xmp}, $xmp));
    my $all = &$header(@main, $more) . $data;
    put('all.asf', $all . $xmp_object);
    put("all.$_", $all) foreach qw(wmv wma DIVX xyz);
    put('extension.asf', &$header($more, @main) . $data . $xmp_object);
    put('empty.asf', &$header());
    put('empty_extension.asf', &$header(&$extension(), &$properties()) . $data);
    put('nested.asf', &$header(&$header(&$properties()),
        &$extension(&$extension(&$library('library', 3, @list[0 .. 2])))) . $xmp_object);
    put('small_header.asf', &$object($guid{header}, l32(1) . "\1\2" . &$properties(), 30) . $data . $xmp_object);
    put('data_first.asf', $data . $all);
    put_cut('part.asf', $all, 15, 23 .. 25, 29 .. 31, 50, 54, 100, 140, 500, 1000, length($all) - 60,
        length($all) - 10);

    # each of these in a file of its own, before other properties
    my %objects = (
        stream => [ (map { &$stream($guid{none}, $guid{spread}, $_, $video) } 0x7f, 0x80, 0xffff),
            (map { &$object($guid{stream}, substr &$id($guid{audio}) . &$id($guid{spread}) . "\1" x 18 . l32(0) .
            $audio, 0, $_) } 0, 16, 20, 32, 40, 48, 54, 56, 58, 60) ],
        properties => [ map { &$properties(@$_) } [ 0, 0 ], [ 1, 1 ], [ ~0, ~0 ], [ 1 << 63, 1 << 62 ],
            [ 116444736000000000, 360000000000 ], [ 116444736000000001, 600000000 ],
            [ 264000000000000000, 863999999999999 ] ],
        content => [ &$content(('') x 5), &$content(&$text('T'), '', '', '', u16le('R')),
            &$content('a', 'bcd', "\0", "\0\0", "\xd8\0"), &$object($guid{content}, "\1" . "\0" x 8),
            &$object($guid{content}, "\2\0\xff" . "\0" x 7 . "a\0b\0") ],
        branding => [ &$branding(0, '', '', ''), &$branding(1, 'x' x 40, 'u', ''),
            &$branding(5, '', 'http://banner/' x 3, ''),
            map { &$object($guid{branding}, l32(3, $$_[0]) . 'x' x $$_[1]) } [ 1000, 50 ], [ 32, 32 ], [ 33, 35 ] ],
        attributes => [ &$attributes(0), &$attributes(5), &$attributes(9, [ 'a', 0, &$text('b') ]),
            &$object($guid{attributes}, "\1"), &$object($guid{attributes}, l16(1, 500) . 'x' x 20),
            &$object($guid{attributes}, l16(1, 2) . "x\0" . l16(0, 99) . 'abc') ],
        library => [ map { &$extension($_) } &$library('library', 3), &$library('library', 4, [ 'a', 0, &$text('b') ]),
            &$object($guid{library}, ''), &$object($guid{library}, l16(1, 0, 0, 500, 0) . l32(5) . 'x' x 20),
            &$object($guid{library}, l16(1, 0, 0, 2, 0) . l32(-1) . 'x' x 20) ],
        codecs => [ &$codecs(0), &$codecs(3), &$codecs(0xffffffff, $codecs[0]), &$object($guid{codecs}, 'x' x 19),
            &$object($guid{codecs}, 'x' x 16 . l32(1) . l16(1, 5) . "a\0b\0"),
            &$object($guid{codecs}, 'x' x 16 . l32(1) . l16(1, 1) . "a\0" . l16(9) . 'z' x 6),
            &$codecs(2, [ 1, &$text('a') x 200, &$text('b'), 'x' x 50 ], [ 2, &$text('c'), &$text('d'), '' ]) ],
        picture => [ map { &$attributes(2, [ 'WM/Picture', 1, $_ ], [ 'After', 0, &$text('x') ]) } '', "\3" . "\0" x 8,
            "\3" . "\0" x 9, &$picture(3, 'm', 'd', 'abcd'), "\3" . l32(4) . &$text('m') . &$text('d') . 'abcde',
            "\3" . l32(100) . &$text('m') . &$text('d') . 'abcd', "\3" . l32(-1) . &$text('m') . &$text('d') . 'abcd',
            "\x15" . l32(4) . u16le('mime') . &$text('d') . 'abcd', &$picture(255, 'mime', 'd', ''), "\3" . l32(3) .
            "m\0\0\0\0a\0\0abc", &$picture(3, "a\nb", "c\nd", 'abc') ],
        size => [ map { my $size = $_; map { &$object($guid{$_}, 'abc', $size) } 'unknown', 'attributes' } 5, 0,
            0x80000018, 0x80000017, 0x7fffffffffffffff, ~0, 0x7fffffff00000018, 0x7fffffff00000019 ],
    );
    foreach my $name (sort keys %objects) {
        my $n = 0;
        put(sprintf('%s%02d.asf', $name, ++$n), &$header($_, &$properties()) . $data) foreach @{$objects{$name}};
    }
}

# ---- WTV -----------------------------------------------------------------------------------

sub wtv_files {
    my $entry = sub {
        my ($name, $sector, $flag, %opt) = @_;
        $name = u16le($name);
        my $len = 0x30 + length($name) + ($opt{padding} || 0);
        return hex_data('92b774915970704488df063b82cc213d') . l32(defined $opt{len} ? $opt{len} : $len) . "\0" x 12 .
            l32(defined $opt{count} ? $opt{count} : length($name) / 2, 0) . $name . l32($sector, $flag) .
            "\0" x ($opt{padding} || 0);
    };
    my $item = sub {
        my ($name, $type, $val, $len) = @_;
        return hex_data('5afed76dc81d8f4a9922fab11c381453') . l32($type, defined $len ? $len : length $val) .
            u16le($name) . "\0\0" . $val;
    };
    # File: hash with the data of sectors, and options: size (of a sector), shown (size in the header),
    # directory (list of sectors)
    my $file = sub {
        my ($sectors, %opt) = @_;
        my $size = $opt{size} || 0x100;
        my @dir = @{$opt{directory} || [ 1 ]};
        my $data = "\0" x ($size * (1 + (sort { $b <=> $a } keys %$sectors)[0]));
        substr($data, 0, 16) = hex_data('b7d800203749da11a64e0007e95ead8d');
        substr($data, 0x28, 4) = l32(defined $opt{shown} ? $opt{shown} : $size);
        substr($data, 0x38, 4 * @dir) = l32(@dir);
        substr($data, 0x58, 4) = l32(100);
        substr($data, $_ * $size, $size) = zeros(substr($$sectors{$_}, 0, $size), $size) foreach keys %$sectors;
        return $data;
    };
    # Put data into sectors starting at the given one
    my $split = sub {
        my ($data, $first, $size) = @_;
        my %sectors;
        do { $sectors{$first++} = substr $data, 0, $size, '' } while length $data;
        return %sectors;
    };
    my $name = 'table.0.entries.legacy_attrib';

    my @items = (
        [ 'Duration', 4, l64(36012345678) ], [ 'Title', 1, u16le("The Title\0") ], [ 'WM/Genre', 1, u16le("News\0") ],
        (map { [ $$_[0], 3, l32($$_[1]) ] } [ 'WM/MediaIsDelay', 0 ], [ 'WM/MediaIsLive', 1 ],
        [ 'WM/MediaIsMovie', 2 ], [ 'WM/MediaIsRepeat', -1 ]), [ 'WM/MediaOriginalBroadcastDateTime', 1,
        u16le("2006-01-02T03:04:05Z\0") ], [ 'WM/MediaOriginalRunTime', 4, l64(18000000000) ],
        [ 'WM/WMRVEncodeTime', 4, l64(633800000000000000) ], [ 'WM/WMRVEndTime', 4, l64(0) ],
        [ 'WM/WMRVExpirationDate', 4, l64(~0 >> 1) ], [ 'WM/WMRVEndTime', 4, l64(~0) ], [ 'WM/MediaClassPrimaryID', 6,
        pack 'C*', 0 .. 15 ], [ 'WM/WMRVBitrate', 4, l64(1 << 53) ], [ 'WM/WMRVQuality', 0, l32(1 << 31) ],
        [ 'WM/WMRVNewThing', 0, l32(3) ], [ 'WTV_Metadata_WM/WMRVThird', 0, l32(3) ],
        [ 'WTV_Metadata_Fourth', 0, l32(4) ], [ 'no prefix at all', 1, u16le('x') ],
        [ "\xc3\x9cn\xc3\xaf", 1, u16le("\xc3\xa9\xf0\x9f\x98\x80") ], [ 'WM/Strange-Name.1', 2, "\0\1\2\3" ],
        [ 'WM/WMRVFormat7', 7, 'text' ], [ 'WM/WMRVFormat5', 5, "\0" ], [ 'empty', 1, '' ],
        [ 'GROUPS', 1, u16le('g') ], [ '', 1, u16le('no name') ], [ 'WM/OriginalReleaseTime', 1, u16le('0') ],
        [ 'WM/WMRVSeriesUID', 1, u16le("a\nb") ] );
    my $all = join '', map { &$item(@$_) } @items;
    foreach ([ 'all', 0x100 ], [ 'all4k', 0x1000 ], [ 'other_size', 0x1000, 0x800 ], [ 'no_size', 0x1000, 0 ]) {
        my ($base, $size, $shown) = @$_;
        my %data = &$split($all, 10, $size);
        my %table = &$split(l32(sort { $a <=> $b } keys %data), 5, $size);
        my $data = &$file({ 1 => &$entry('timeline', 3, 2) . &$entry($name, 5, 1) . &$entry('table.0.entries.time', 99,
            1), %table, %data }, size => $size, shown => $shown);
        put("$base.wtv", $data);
        put_cut('part.wtv', $data, 0x5f .. 0x61, 0xff, 0x100, 0x1ff, 0x200, 0x5ff, 0x600, 0xa80,
            length($data) - 1) if $base eq 'all';
    }

    my $data = &$item('Title', 1, u16le('abc')) . &$item('WM/Genre', 1, u16le('def'));
    my $good = &$entry($name, 5, 0);
    my %directories = (
        flag2 => &$entry($name, 5, 2), flag0 => $good, negative => &$entry($name, -2, 1), other => &$entry('other', -1,
        1) . $good, sector0 => &$entry($name, 0, 0) . $good, sector_invalid => &$entry($name, 0xffff, 0) . $good,
        sector_missing => &$entry($name, 1000, 0) . $good, wrong_place => 'x' x 200, second => $good . 'x' x 100,
        length50 => &$entry($name, 5, 0, len => 50), length0 => &$entry($name, 5, 0, len => 0),
        length1000 => &$entry($name, 5, 0, len => 1000), name_length => &$entry($name, 5, 0, count => 0x7fffffff),
        name_length2 => &$entry($name, 5, 0, count => 1 << 31), padding => &$entry($name, 5, 0, padding => 6) .
        &$entry('zz', 1, 0), twice => $good x 2, unicode => &$entry("\xc3\x9cn\xc3\xaf\xf0\x9f\x98\x80", 5, 0) . $good,
        odd => &$entry("a\nb", 5, 0, padding => 1) . $good, table_invalid => &$entry($name, 4, 1) . $good );
    put("directory_$_.wtv", &$file({ &$split($directories{$_}, 1, 0x100), 4 => l32(0xffff),
        5 => $data })) foreach sort keys %directories;
    put('table_empty.wtv', &$file({ &$split($directories{table_invalid}, 1, 0x100), 4 => '', 5 => $data }));
    put('table_missing.wtv', &$file({ &$split($directories{table_invalid}, 1, 0x100), 4 => l32(5, 1000), 5 => $data }));
    my $long = join('', map { &$entry("entry $_", 5, 0) } 0 .. 3) . $good;
    foreach ([ 1, 2 ], [ 0 ], [ 0xffff ], [ 1000 ], [ 1, 2, 0, 3 ]) {
        put('sectors' . join('_', @$_) . '.wtv', &$file({ &$split($long, 1, 0x100), 5 => $data }, directory => $_));
    }
    my %metadata = (
        cut1 => substr($data, 0, -3), cut2 => substr($data, 0, 0x18), cut3 => substr($data, 0, 0x19),
        cut4 => substr($data, 0, 0x1f), long => &$item('Title', 1, u16le('abc'), 1000),
        empty => &$item('Title', 1, ''), number2 => &$item('WM/WMRVQuality', 0, "\1\2"),
        number0 => &$item('WM/WMRVQuality', 0, '') . $data, number5 => &$item('Duration', 4, "\1\2\3\4\5") . $data,
        id5 => &$item('WM/WMRVProgramID', 6, "\1\2\3\4\5") . $data, junk => $data . 'junk' x 10,
        no_end => substr(&$item('Title', 1, ''), 0, -2) . "\1" );
    put("metadata_$_.wtv", &$file({ 1 => $good, 5 => $metadata{$_} })) foreach sort keys %metadata;
}

# ---- MXF -----------------------------------------------------------------------------------

sub mxf_files {
    my %set = (
        OpenHeader => '0205.0101.0d010201.01020100', ClosedHeader => '0205.0101.0d010201.01020200',
        OpenCompleteHeader => '0205.0101.0d010201.01020300', ClosedCompleteHeader => '0205.0101.0d010201.01020400',
        Primer => '0205.0101.0d010201.01050100', Component => '0253.0101.0d010101.01010200',
        Sequence => '0253.0101.0d010101.01010f00', Timecode => '0253.0101.0d010101.01011400',
        Storage => '0253.0101.0d010101.01011800', Preface => '0253.0101.0d010101.01012f00',
        Material => '0253.0101.0d010101.01013600', Source => '0253.0101.0d010101.01013700',
        Track => '0253.0101.0d010101.01013b00', Metadata => '0253.0101.0d010400.00000000',
        Titles => '0253.0101.0d010401.01100100', Unknown => '0253.0101.0d0e0101.01010100',
        Essence => '0102.0101.0d010301.15010500', Footer => '0205.0101.0d010201.01040400' );
    my %tag = (
        InstanceUID => '0101.0101.01011502.00000000', TrackID => '0101.0102.01070101.00000000',
        EditRate => '0101.0102.05300405.00000000', Storage => '0101.0102.06010104.02010000',
        Sequence => '0101.0102.06010104.02040000', Packages => '0101.0102.06010104.05010000',
        Tracks => '0101.0102.06010104.06050000', Components => '0101.0102.06010104.06090000',
        Origin => '0101.0102.07020103.01030000', Start => '0101.0102.07020103.01050000',
        Modified => '0101.0102.07020110.02040000', Duration => '0101.0102.07020201.01030000',
        Language => '0101.0104.03010102.02010000', FrameworkLanguage => '0101.0105.03010102.02030000',
        URL => '0101.0101.01020101.01000000', PackageName => '0101.0101.01030302.01000000',
        UserName => '0101.0101.02080101.01000000', Password => '0101.0101.02080102.01000000',
        Altitude => '0101.0101.07010201.02020100', Latitude => '0101.0101.07010201.02040100',
        Longitude => '0101.0101.07010201.02060100' );
    my $label = sub { return hex_data('060e2b34' . shift) };
    my $ber = sub { my ($n, $bytes) = @_; return defined $bytes ? pack('C', 0x80 | $bytes) .
        substr(b32($n), 4 - $bytes) : pack 'C', $n };
    my $klv = sub { my ($key, $data) = @_; return $key . &$ber(length $data, 3) . $data };
    # (the ID of a set, and lists of them)
    my $uid = sub { return "\x10\x20\x30\x40" . pack('C*', ($_[0]) x 2) . "\x50\x60\x70\x80" . pack 'C*', ($_[0]) x 6 };
    my $list = sub { return b32(scalar @_, 16) . join '', map { &$uid($_) } @_ };

    # tags are stored with a short number, which the primer pack explains
    my (%number, @labels);
    my $value = sub {
        my ($name, $val) = @_;
        my $key = &$label($tag{$name});
        push @labels, $key unless $number{$key};
        $number{$key} ||= 0x7fff + @labels;
        return b16($number{$key}, length $val) . $val;
    };
    my $set = sub {
        my ($name, $id, @tags) = @_;
        my $data = defined $id ? &$value('InstanceUID', &$uid($id)) : '';
        while (@tags) { $data .= &$value(shift @tags, shift @tags) }
        return &$klv(&$label($set{$name}), $data);
    };
    # Inputs: size of an entry, number of entries
    my $primer = sub {
        my ($size, $count) = (@_, 18);
        my $data = join '', map { b16($number{$_}) . $_ . "\0" x ($size > 18 ? $size - 18 : 0) } @labels;
        return &$klv(&$label($set{Primer}), b32(defined $count ? $count : scalar @labels, $size) . $data);
    };
    my $header = sub {
        my ($name, $size, $footer) = @_;
        return &$klv(&$label($set{$name || 'ClosedCompleteHeader'}), b16(1, 2) . b32(1) . b64(0, 0, $footer || 0,
            $size || 0, 0) . b32(0) . b64(0) . b32(1) . &$uid(9) . b32(0, 16));
    };
    my $file = sub {
        my $data = &$primer() . join '', @_;
        return &$header(undef, length $data) . $data;
    };
    # Sets for packages with two tracks each
    my $tree = sub {
        my ($rates, $packages) = @_;
        my @sets = (&$set('Preface', 1, Storage => &$uid(2), Modified => b16(2006) . "\1\2\3\4\5\6"),
            &$set('Storage', 2, Packages => &$list(3, 4)));
        my $n = 5;
        foreach my $package (@{$packages || [ 'Material', 'Source' ]}) {
            push @sets, &$set($package, $package eq 'Material' ? 3 : 4, Tracks => &$list($n, $n + 1));
            foreach my $track (0, 1) {
                push @sets, &$set('Track', $n, TrackID => b32($n), EditRate => b32(@{$$rates[$track]}),
                    Origin => b64(50), Sequence => &$uid($n + 10)),
                    &$set('Sequence', $n + 10, Duration => b64(1000 * $n), Components => &$list($n + 20)),
                    &$set($track ? 'Component' : 'Timecode', $n + 20, Duration => b64(1500 * $n), Start => b64(90000));
                ++$n;
            }
        }
        return @sets;
    };
    my $rates = [ [ 25, 1 ], [ 30000, 1001 ] ];
    my @sets = &$tree($rates);
    my $good = &$file(@sets);
    put('tree.mxf', $good);
    put('tree_reverse.mxf', &$file(reverse @sets));
    put('tree_order.mxf', &$file(map { $sets[$_ * 5 % @sets] } 0 .. $#sets)) if @sets % 5;
    put('tree_twice.mxf', &$file(@sets, @sets));
    put('one_package.mxf', &$file(&$tree($rates, [ 'Material' ])));
    put('no_rate.mxf', &$file(&$tree([ [ 0, 1 ], [ 1, 0 ] ])));
    put_cut('part.mxf', $good, map { $_ * 97 } 0 .. length($good) / 97);

    # several partitions
    foreach my $name (qw(OpenHeader ClosedHeader OpenCompleteHeader ClosedCompleteHeader)) {
        my $body = &$primer() . join '', @sets;
        my $essence = &$klv(&$label($set{Essence}), "\0" x 3000);
        my $pos = length(&$header($name)) + length($body . $essence);
        my $last = &$primer() . join '', &$tree([ [ 50, 1 ], [ 24, 1 ] ]);
        my $footer = &$klv(&$label($set{Footer}), "\0" x 88) . $last;
        put("$name.mxf", &$header($name, length $body, $pos) . $body . $essence . $footer);
        put("${name}_start.mxf", 'run-in data ' x 20 . &$header($name, length $body, $pos) . $body . $essence .
            $footer);
        put("${name}_wrong.mxf", &$header($name, length $body, 1 << 40) . $body . $essence);
    }

    # languages apply to a set and to those that it contains
    my @text = (
        &$set('Preface', 1, Language => 'fra', Packages => &$list(2, 3), URL => u16be('preface')),
        &$set('Metadata', 2, URL => u16be('zwei'), Packages => &$list(4), Language => 'deu'),
        &$set('Metadata', 3, PackageName => u16be('drei')), &$set('Titles', 4, UserName => u16be('vier'),
        Password => '', FrameworkLanguage => "\0\0") );
    put('language.mxf', &$file(@text));
    put('language_reverse.mxf', &$file(reverse @text));
    put('language_twice.mxf', &$file((map { ($_, $_) } @text), $text[0]));

    # positions, whose digits are stored with the last two first
    put('position.mxf', &$file(&$set('Preface', 1), map { &$set('Metadata', $_ + 2,
        Altitude => l32($_ << 28 | 0x2801234), Latitude => l32($_ << 28 | 0x2345678),
        Longitude => l32($_ << 28 | 0x9345678)) } 0 .. 15));
    put('position_size.mxf', &$file(&$set('Metadata', 1, Altitude => 'abc', Latitude => 'abcde', Longitude => '')));

    # structure
    my $start = &$header();
    my $sets = join '', @sets;
    put('no_primer.mxf', $start . $sets);
    put('late_primer.mxf', $start . $sets . &$primer());
    put('primer20.mxf', $start . &$primer(20) . $sets);
    put('primer17.mxf', $start . &$primer(17) . $sets);
    put('primer500.mxf', $start . &$primer(18, 500) . $sets);
    put("start$_.mxf", "\0" x $_ . $good) foreach 1000, 65535, 65600;
    put('start_key.mxf', "\6\x0e\x2b\x34" x 9 . $good);
    put('header.mxf', $start);
    put('keys.mxf', $start . &$primer() . (map { &$set('Unknown', undef, TrackID => b32($_)) } 9) .
        &$klv(hex_data('112233445566778899aabbccddeeff00'), 'unknown') . join '',
        map { &$klv(&$label($tag{$$_[0]}), $$_[1]) } [ InstanceUID => &$uid(5) ], [ EditRate => b32(1, 2) ],
        [ TrackID => b32(4) ], [ URL => u16be('text') ]);
    put('loop.mxf', &$file(&$set('Preface', 1, Packages => &$list(1, 1, 2)),
        &$set('Metadata', 2, Packages => &$list(1, 2), TrackID => b32(3), Duration => b64(100))));
    put('no_id.mxf', &$file(&$set('Preface', undef, Packages => &$list(1)),
        &$set('Metadata', undef, Duration => b64(5))));
    put('deep.mxf', &$file(&$set('Preface', 0, Packages => &$list(1)),
        map { &$set('Metadata', $_, Packages => &$list($_ + 1), TrackID => b32($_)) } 1 .. 89));
    my $id = &$value('InstanceUID', &$uid(1));
    put('short_sets.mxf', &$file(map { &$klv(&$label($set{Metadata}), $_) } $id . substr(&$value(TrackID => b32(1)), 0,
        -1), "$id\1\2\0\0", "$id\1\2\0\1x", ''));
    my $n = 0;
    foreach my $len ("\x80", "\x81\5", "\x84\0\0\0\5", "\x89" . "\0" x 8 . "\5", "\x88" . "\xff" x 8, "\x87\1" .
        "\0" x 6, "\xff" . "\0" x 30, "\x84\0\x98\x96\x80", "\x84\x7f\xff\xff\xff", "\x90" . "\xff" x 16)
    {
        ++$n;
        put("length$n.mxf", $start . &$primer() . &$label($set{Metadata}) . $len . "\0" x 5 . $sets);
        put("length${n}_unknown.mxf", $start . &$primer() . hex_data('112233445566778899aabbccddeeff00') . $len .
            "\0" x 5 . $sets);
    }
    put_damaged('changed.mxf', $good, length $start, 40);
}

# ---- Matroska ------------------------------------------------------------------------------

sub matroska_files {
    # number with a variable length: value, and number of bytes if it isn't as short as possible
    my $size = sub {
        my ($n, $len) = @_;
        unless ($len) { $len = 1; ++$len while $n >= (1 << 7 * $len) - 1 }
        return substr b64($n | 1 << 7 * $len), 8 - $len;
    };
    my $id = sub { my $n = shift; my $len = $n < 0x80 ? 1 : $n < 0x4000 ? 2 : $n < 0x200000 ? 3
        : 4; return substr b32($n | 0x80 << 7 * ($len - 1)), 4 - $len };
    my $element = sub { my ($type, $data, $len) = @_; return &$id($type) . &$size(length $data, $len) . $data };
    my $endless = sub { my ($type, $data) = @_; return &$id($type) . "\1" . "\xff" x 7 . $data };
    my $numbers = sub { my ($type, @data) = @_; return join '', map { &$element($type, $_) } @data };
    my $header = &$element(0xa45dfa3, join '', map { &$element(@$_) } [ 0x286, "\1" ], [ 0x2f7, "\1" ],
        [ 0x2f2, "\4" ], [ 0x2f3, "\x08" ], [ 0x282, 'matroska' ], [ 0x287, "\2" ], [ 0x285, "\2" ]);
    my $file = sub { my ($name, @data) = @_; put("$name.mkv", $header . &$element(0x8538067, join '', @data)) };

    # Tag: name, value, options: sub (tags in it), lang, country (BCP 47), binary, last (value after the others)
    my $tag = sub {
        my ($name, $val, %opt) = @_;
        my $sub = $opt{sub} || '';
        my $data = join '', map { defined $$_[1] ? &$element(@$_) : '' } [ 0x5a3, $name ], [ 0x47a, $opt{lang} ],
            [ 0x47b, $opt{country} ], [ 0x487, $val ], [ 0x485, $opt{binary} ];
        return &$element(0x27c8, $opt{last} ? $sub . $data : $data . $sub);
    };
    my $tags = sub { my ($uid, @list) = @_; return &$element(0x3373,
        ($uid ? &$element(0x23c0, &$element(0x23c5, $uid) . &$element(0x28ca, "\x32")) : '') . join '', @list) };
    my $track = sub {
        my ($n, $uid, $type, @more) = @_;
        return &$element(0x2e, &$element(0x57, pack 'C', $n) . &$element(0x33c5, $uid) . &$element(3, pack 'C',
            $type) . join '', @more);
    };
    my $info = &$element(0x549a966, join '', map { &$element(@$_) } [ 0xad7b1, "\x0f\x42\x40" ],
        [ 0x489, pack 'd>', 12345.678 ], [ 0x461, b64(300000000000000000) ], [ 0x3ba9, "T\xc3\xaftle" ],
        [ 0xd80, 'mux' ], [ 0x1741, "app\0junk" ], [ 0x33a4, pack 'C*', 1 .. 16 ]);
    my $tracks = &$element(0x654ae6b,
        &$track(1, "\x11\x22\x33", 1, &$element(0x3e383, b32(41708333)), &$element(6, 'V_TEST'),
        &$element(0x60, &$element(0x30, b16(640)) . &$element(0x3a, b16(480)))) . &$track(2, "\x44\x55", 2,
        &$element(0x3e383, b32(21333333)), &$element(6, 'A_AAC'), &$element(0x61, &$element(0x35, pack 'f>', 48000) .
        &$element(0x1f, "\6"))) . &$track(3, "\0\1", 0x11, &$element(0x3e383, "\1"), &$element(6, 'S_TEXT'),
        &$element(0x136e, 'name'), &$element(0x2b59c, 'eng'), &$element(0x2b59d, 'en-US')));

    # tags in tags, and languages
    my $nested = &$element(0x254c367,
        &$tags(undef, &$tag('TITLE', 'Main title'), &$tag('TITLE', 'Titre', lang => 'fre'),
        &$tag('TITLE', 'Titel', lang => 'ger', country => 'de-AT'),
            &$tag('CUSTOM_tag_one', 'x'), &$tag('_x', 'y'), &$tag('9', 'z'), &$tag('a-b c/d', 'q'),
            &$tag('', 'empty name'), &$tag(undef, 'no name'), &$tag('BINARY', undef, binary => "\1\2\3"),
            &$tag('NO_VALUE'), &$tag('ACTOR', 'Actor 1', sub => &$tag('CHARACTER', 'Role 1')),
            &$tag('ACTOR', 'Actor 2', sub => &$tag('CHARACTER', 'Role 2',
            sub => &$tag('NESTED', 'a', sub => &$tag('DEEP', 'b')))),
            &$tag('COUNTRY', 'US', sub => &$tag('LAW_RATING', 'PG', sub => &$tag('RATING_X', 'r'))),
            &$tag('OUTER', 'o', sub => &$tag('COUNTRY', 'CA', sub => &$tag('LAW_RATING', '18A', lang => 'fre',
            sub => &$tag('MORE', 'm'))))) .
        &$tags("\x11\x22\x33", &$tag('BPS', '1000'), &$tag('_STATISTICS_WRITING_DATE_UTC', '2020-01-02 03:04:05'),
            &$tag('DURATION', '00:01:02.000000000')) .
        &$tags("\x44\x55", &$tag('BPS', '2000')) . &$tags("\x99", &$tag('BPS', '3000')) .
            &$tags("\0\1", &$tag('BPS', '4000')));
    &$file('tags', $info, $tracks, $nested);
    &$file('tags_last', $info, $tracks,
        &$element(0x254c367,
        &$tags(undef, &$tag('A', 'a', last => 1, sub => &$tag('B', 'b', last => 1, sub => &$tag('C', 'c'))),
        &$tag('A', 'a2', sub => &$tag('B', 'b2', last => 1, sub => &$tag('C', 'c2', sub => &$tag('D', 'd2'))) .
        &$tag('B3', 'b3', sub => &$tag('C3', 'c3')) . &$tag('B4', 'b4')))));
    # (names that have a meaning in tag tables)
    my $n = 0;
    foreach my $name (qw(TABLE_NAME PROCESS_PROC WRITE_PROC FORMAT FIRST_ENTRY TAG_PREFIX WRITABLE NOTES NAMESPACE
            PRIORITY LANG_INFO DATAMEMBER),
        '0', '', '1.5', '_', 'A B', "\xc3\xa9t\xc3\xa9", 'TITLE/x', 'TITLE-fra', "a\nb", '__', 'a__b', 'a_1b')
    {
        &$file('name' . ++$n, &$element(0x254c367, &$tags(undef, &$tag($name, 'one', sub => &$tag('SUB', 'two')),
            &$tag('ARTIST', 'three', sub => &$tag($name, 'four', lang => 'fre')),
            &$tag($name, 'five', country => 'de'))));
    }

    # which tracks there are
    my $one = sub { return $info, &$element(0x654ae6b, join '', @_) };
    &$file('audio', &$one(&$track(1, "\1", 2)));
    &$file('subtitle', &$one(&$track(1, "\1", 0x11)));
    &$file('no_track', $info);
    &$file('complex', &$one(&$track(1, "\1", 3), &$track(2, "\2", 2), &$track(3, "\3", 0x12)));
    put('webm.mkv', &$element(0xa45dfa3, &$element(0x282, "webm\0xx")) . &$element(0x8538067, join '',
        &$one(&$track(1, "\1", 2))));

    # chapters
    my $chapter = sub {
        my ($num, $start, @more) = @_;
        return &$element(0x36, &$element(0x33c4, pack 'C', $num) . &$element(0x11, b64($start * 10 ** 9)) .
            &$element(0x12, b64(($start + 5) * 10 ** 9)) . &$element(0, &$element(5, "Chapter $num") .
            &$element(0x37c, 'eng') . &$element(0x37e, 'us')) . join '', @more);
    };
    my $chapters = &$element(0x43a770, &$element(0x5b9, &$element(0x5bc, "\7\7") . &$element(0x5bd, "\0") .
        &$chapter(1, 0) . &$chapter(2, 5, &$chapter(3, 6), &$chapter(4, 7)) . &$chapter(5, 100)));
    &$file('chapters', $info, $tracks, $chapters);

    # elements without a size, and tags after the video data, which are found with a list of positions
    my $cluster = &$element(0x67, "\5") . &$element(0x2b, "\x64") . &$element(0x23, "\x81\0\0\0abc") .
        &$element(0x20, &$element(0x21, 'xyz') . &$element(0x7b, "\xff\xfe") . &$element(0x1b, "\x28"));
    put('no_size.mkv', $header . &$endless(0x8538067, $info . $tracks . &$endless(0xf43b675, $cluster) x 2 . $nested));
    put('no_size2.mkv', $header . &$endless(0x8538067, &$endless(0x549a966, &$element(0x489, pack 'd>', 5)) . $tracks .
        &$element(0xf43b675, $cluster) . $nested));
    put('no_size3.mkv', $header . &$endless(0x8538067, $info . &$endless($_, 'title') . $tracks)) foreach 0x3ba9;
    my $seek = sub {
        my ($name, $len, $delta, @positions) = @_;
        my $clusters = &$element(0xf43b675, $cluster . &$element(0x23, "\0" x $len), 8);
        my $attached = &$element(0x941a469, &$element(0x21a7, join '', map { &$element(@$_) } [ 0x66e, 'a.txt' ],
            [ 0x660, 'text/plain' ], [ 0x65c, 'data!' ], [ 0x6ae, "\5" ]));
        @positions = ([ 0x254c367 ]) unless @positions;
        my $list = sub {
            my $pos = shift;
            return &$element(0x14d9b74, join('', map {
                &$element(0xdbb, &$element(0x13ab, &$id($$_[0])) .
                    &$element(0x13ac, b64(defined $$_[1] ? $$_[1] : $pos)))
            } @positions), 8);
        };
        my $pos = length(&$list(0)) + length($info . $tracks . $clusters) + $delta;
        put("$name.mkv", $header . &$element(0x8538067, &$list($pos) . $info . $tracks . $clusters . $nested .
            $attached, 8));
    };
    &$seek('seek', 70000, 0);
    &$seek('seek_wrong', 70000, 3);
    &$seek('seek_near', 100, 0);
    &$seek('seek_several', 70000, 0, [ 0x549a966, 60 ], [ 0x254c367, 5 ], [ 0xc53bb6b ], [ 0x1234, 8 ], [ 0x254c367 ]);
    &$seek('seek_back', 70000, 0, [ 0x254c367, 5 ]);
    &$seek('seek_far', 70000, 0, [ 0x254c367, 1 << 62 ]);

    # large elements, and invalid sizes
    &$file('large_unknown', $info, &$element(0x3b8, "\x55" x 200000), $tracks);
    &$file('large_known', $info, &$element(0x65c, "\x55" x 200000), $tracks, &$element(0x3ba9, 'x' x 70000));
    &$file('large_void', $info, &$element(0x6c, "\0" x 131072), $tracks);
    &$file('large_missing', $info, &$id(0x3ba9), &$size(300000), 'abc');
    put('huge1.mkv', $header . &$endless(0x8538067, $info . &$id(0x65c) . &$size(0x90000000) . 'abc'));
    put('huge2.mkv', $header . &$endless(0x8538067, $info . &$id(0x3b8) . &$size((1 << 56) - 2) . 'abc'));
    put('huge3.mkv', $header . &$id(0x8538067) . &$size((1 << 56) - 2) . $info . &$id(0x654ae6b) .
        &$size((1 << 56) - 100) . $tracks);
    &$file('invalid1', $info, &$id(0x654ae6b), &$size(50), &$id(0x2e), &$size(100), "\0" x 100, $tracks);
    &$file('invalid2', &$element(0x549a966, &$id(0x3ba9) . &$size(1000) . 'xx'), $tracks, $nested);
    &$file('zeros', $info, "\0" x 50, $tracks);
    &$file('id1', $info, "\xff", $tracks);
    &$file('id2', $info, "\0\x80\x81", $tracks);
    put('header1.mkv', substr $header, 0, 20);
    put('header2.mkv', "\x1a\x45\xdf\xa3");
    put('header3.mkv', "\x1a\x45\xdf\xa3\x80$info");
    put('header4.mkv', "\x1a\x45\xdf\xa3\xff$info");
    put('header5.mkv', $header);

    # numbers of any size, and text
    my @numbers = (
        &$numbers(0x489, pack('f>', 1.5), pack('d>', -3.25), '', "\1\2", "\0" x 10, "\x7f\xf0" . "\0" x 6, "\x7f\xf8" .
        "\0" x 6, pack 'f>', 1e30), &$numbers(0x461, '', "\0", "\x80", "\xff" x 8, b64(~0 >> 1, ), b64(1 << 63),
        b64(123456789012345678), b64(5 * 10 ** 8), "\1" . "\0" x 8), &$numbers(0x57, '', "\xff", "\xff" x 8,
        b64(1 << 63), "\1" . "\0" x 8, "\xff" x 20), &$numbers(0x7b, '', "\xff", "\x7f", "\x80\0", "\xff" x 8,
        b64(1 << 63), "\xff" x 9, "\1" x 12), &$numbers(0x137f, "\xff\0", "\0\xff"), &$numbers(0x282, '', "\0abc",
        "ab\0c", "\xff\xfe", 'webm'), &$numbers(0x3ba9, "\xc3\xa4\xe2\x82\xac\xf0\x9f\x98\x80", "\xff\xfe\xe4", "\xc3",
        "a\0b") );
    &$file('numbers', @numbers);
    &$file('numbers_scale', &$element(0xad7b1, "\x0f\x42\x40"), @numbers, &$element(0xad7b1, "\0"), $numbers[0],
        &$element(0x67, "\x09"));

    # projection of the video, and a signature
    &$file('projection', $info,
        &$element(0x654ae6b,
        &$track(1, "\1", 1, &$element(0x60, &$element(0x7670, &$element(0x3671, "\1") . &$element(0x3672, 'abc') .
        join '', map { &$element(0x3672 + $_, pack 'f>', $_ + 0.5) } 1 .. 3)))),
        &$element(0x5345414c, '<seal seal="1" kv="1" ka="rsa" d="example.com" s="abc"/>'));
    put_damaged('changed.mkv', $header . &$element(0x8538067, $info . $tracks . $chapters . &$element(0xf43b675,
        $cluster) . $nested), length $header, 50);
}

# ---- raw digital video (DV), and Portable FloatMap images ----------------------------------

sub dv_files {
    # Options: dsf and type (which kind of video this is), apt (kind of the tracks), packs (data in
    # the blocks with information about the video: for each block a list of [ type, four bytes ]),
    # audio (first bytes of the audio data), start (of the file), other (another start of the data)
    my $dv = sub {
        my %opt = (dsf => 0, type => 0, apt => 0, start => '', packs => [ ], @_);
        my $data = "\x1f\x07\0" . pack('CC', $opt{dsf} ? 0xbf : 0x3f, $opt{apt}) . "\x78" x 11995;
        my $n = 0;
        foreach my $packs (@{$opt{packs}}) {
            my $block = join '', map { pack('C', $$_[0]) . $$_[1] } @$packs;
            ++$n;
            substr($data, 80 * $n, 3 + length $block) = "\x5f\x07\0$block";
        }
        substr($data, 80 * 5 + 48 + 3, 1) = pack 'C', 0xe0 | $opt{type};
        substr($data, 80 * 6 + 80 * 16 * 3 + 3, length $opt{audio}) = $opt{audio} if defined $opt{audio};
        if ($opt{other}) {
            substr($data, 0, 3) = 'abc';
            substr($data, 79, 4) = "\0\x3f\x07\0";
            substr($data, 159, 4) = "\xff\x3f\x07\1";
        }
        return $opt{start} . $data;
    };
    my ($control, $date, $time) = ([ 0x61, "\0\0\x10\0" ], [ 0x62, "\xff\x05\x12\x07" ], [ 0x63, "\0\x59\x58\x23" ]);
    my %info = (packs => [ [ ], [ $control, $date, $time ] ], audio => "\x50\0\0\0\0");
    foreach my $type (0, 1, 2, 4, 0x14, 0x18, 0x1f) {
        put("profile${type}_$_.dv", &$dv(%info, type => $type, dsf => $_)) foreach 0, 1;
    }
    put("tracks$_.dv", &$dv(%info, dsf => 1, apt => $_)) foreach 1, 7, 8;
    put('start.dv', &$dv(%info, start => "junk\7\7", dsf => 1));
    put('start_late.dv', &$dv(%info, start => 'x' x 11519));
    put('start_too_late.dv', &$dv(%info, start => 'x' x 11521));
    put('other.dv', &$dv(%info, other => 1));
    put('other_start.dv', &$dv(%info, other => 1, start => "\0\x3f\x07\0" . 'x' x 76 . "\xff\x3f\x07\1" . 'x' x 200));
    put('other_only.dv', "\0\x3f\x07\0" . 'x' x 76 . "\xff\x3f\x07\1" . 'x' x 9000);

    # information about the video
    my $n = 0;
    foreach ([ ], [ $control ], [ $date, $time ], [ $control, $date ], [ $control, $time ], [ $date, $control, $time ],
        [ $time, $date, $time, $control ], [ $date, $time, [ 0x62, "\0\1\1\1" ], $time ],
        [ [ 0x62, "\0\x0a\1\1" ], $time ],
        [ [ 0x62, "\0\x31\x1f\1" ], $time ], [ [ 0x62, "\0\xf1\xf2\x90" ], [ 0x63, "\xff\xff\xff\xff" ] ],
        [ [ 0x62, "\0\x11\x12\x89" ], $time ], [ $date, [ 0x63, "\1\2\3\xc4" ], $control ],
        (map { [ [ 0x61, "\0$_\0" ], $date, $time ] } "\2\0", "\7\x10", "\3\xef", "\x0a\x10"),
        [ ([ 0xff, 'abcd' ]) x 12, $control, $date, $time ], [ ([ 0xff, 'abcd' ]) x 13, $control, $date, $time ])
    {
        put('video' . ++$n . '.dv', &$dv(packs => [ [ ], $_ ]));
        put("video${n}_twice.dv", &$dv(packs => [ $_, [ ], $_ ], apt => 1));
    }
    put('video_blocks.dv', &$dv(packs => [ [ $control ], [ $date ], [ $time ] ]));

    # and about the audio
    foreach my $type (0 .. 4, 0xe1) {
        put("audio${type}_$_.dv", &$dv(audio => "\x50\x12\0" . pack 'CC', $type, $_)) foreach 0, 8, 0x11, 0x18, 0xd2;
    }
    put_cut('cut.dv', &$dv(%info), 3, 4, 5, 100, 479, 480, 481, 4323, 4326 .. 4328);
}

sub pfm_files {
    my $n = 0;
    foreach ("PF\n10 20\n-1.0\n", "Pf\n1 2\n1\n", "PF\n0 0\n0\n", "Pf\n007 99999999999999999999\n+2.5\n",
        "PF\n1 2\n-\n", "PF\n1 2\n.\n", "PF\n1 2\n1-2\n", "PF\n1 2\n-0\n", "PF\n1 2\n1e5\n", "PF\n1 2\n1",
        "PF\r\n1 2\r\n1\r\n", "PF 1 2 1\n", "pf\n1 2\n1\n", "PF\n1  2\n1\n", "PF\n-1 2\n1\n", "PF\n1 2\n\n", 'PF', '', "PF\n1 2\n" . '0' x 246 . "1\n", "PF\n1 2\n" . '0' x 247 . "1\n")
    {
        put(sprintf('%02d.pfm', ++$n), $_ . "\0\1\2\3" x 20);
        put(sprintf('%02d.xyz', $n), $_);
    }
}

# ---- what is rare in other formats ---------------------------------------------------------

# Box of a QuickTime file, or a chunk of a RIFF or AIFF file
sub atom { my ($type, @data) = @_; my $s = join '', @data; return b32(8 + length $s) . $type . $s }
sub riff_chunk { my ($type, $s) = @_; return $type . l32(length $s) . $s . (length($s) & 1 ? "\0" : '') }

sub box_files {
    my $ftyp = atom('ftyp', "qt  \0\0\2\0qt  ");
    my $mvhd = atom('mvhd', b32(0, 3700000000, 3700000000, 600, 6000, 65536), b16(256), "\0" x 10,
        b32(65536, 0, 0, 0, 65536, 0, 0, 0, 0x40000000), "\0" x 24, b32(2));
    my $movie = sub { return $ftyp . atom('moov', $mvhd, @_) };
    my $text = sub { my $s = shift; return atom("\xa9xyz", b16(length $s, 0x15c7), $s) };
    # coordinates in all formats of ISO 6709
    put('coordinates.mov', $movie->(atom('udta', (map { $text->($_) } '+27.5916+086.5640+8850/', '-27.5-086.25-10/',
        '+2735.50+08633.84+8850/', '-2735.5-08633.8/', '+273530.5+0863350.4+8850/', '-273530-0863350/',
        '-273530.5-0863350.4-5.5/', '+27-086', '+27.+086.', '+12345-1234567', '+27.5+086.5+0/', 'abc', ''))));
    # times of chapters that are rounded up to a minute or an hour
    my $chapters = join '', map { b64($$_[0] * 1e4) . s8($$_[1]) } [ 0, 'Start' ], [ 59999.6, 'A minute' ],
        [ 3599999.9, 'An hour' ], [ 7259999.7, "Two hours and a minute\r" ], [ 36000000, '' ];
    my $start = "\1" . "\0" x 7;
    put('chapters.mp4', $movie->(atom('udta', atom('chpl', $start, "\5", $chapters))));
    put('chapters_short.mp4', $movie->(atom('udta', atom('chpl', $start, "\x09", $chapters, "\0" x 8))));
    # boxes with 64-bit sizes, and boxes that are too large
    my %large = (huge => b32(1) . 'mdat' . b32(0x80000000, 0), large => b32(1) . 'mdat' . b32(1, 100) . 'abc',
        large_free => b32(1) . 'free' . b32(0, 0x80000010) . 'abc', small => b32(1) . 'mdat' . b32(0, 7),
        cut => b32(1) . 'mdatabc', tiny => b32(7) . 'mdat', to_end => b32(0) . 'mdat' . 'x' x 30,
        unknown => b32(0x2000009) . "ab\xffd" . 'data', html => '<br />' . "\nText of a page" x 3,
        bold => '<b>Fatal error</b>' x 3, html_data => atom('mdat', 'abc') . "<br>\n" x 5);
    put("size_$_.mov", $movie->() . $large{$_}) foreach sort keys %large;
    put('size_32.mov', $ftyp . b32(0x2000009) . 'moov' . $mvhd);
    put('size_128.mov', $ftyp . b32(0x8000009) . 'moov' . $mvhd);
    # keys whose name is the reversed code of another tag
    my @keys = ("yad\xa9", "TRA\xa9", 'zzz' . "\xa9", 'com.apple.quicktime.artist', "\xa9nam", 'com.example.key');
    my $n = 0;
    put('reversed_keys.mov', $movie->(atom('meta', atom('hdlr', "\0" x 8, 'mdta', "\0" x 13), atom('keys',
        b32(0, scalar @keys), map { atom('mdta', $_) } @keys),
        atom('ilst', map { b32(26) . b32(++$n) . atom('data', b32(1, 0), "v$n") } @keys))));
    # text with a language and an encoding
    my $item = sub { my ($id, $language, $encoding, $s) = @_; return b16(10 + length $s) . b32($id)
        . b16($language, $encoding) . $s };
    my @items = ($item->(1, 0x55c4, 1, u16be('A title')), $item->(1, 0x1a29, 1, u16be("Titre \xc3\xa9")),
        $item->(3, 0, 0, 'binary'), $item->(3, 0, 1, u16be('text')), $item->(11, 0x7fff, 1, u16be('?')),
        $item->(4, 0, 0, 'Encoder'), $item->(99, 0, 0, 'unknown'), $item->(99, 0, 2, 'x'));
    my $usmt = "USMT!\xd2\x4f\xce\xbb\x88\x69\x5c\xfa\xc9\xc7\x40";
    my $list = sub { return $movie->(atom('uuid', $usmt, atom('MTDT', @_))) };
    put('metadata.mp4', $list->(b16(8), @items));
    put('metadata_cut.mp4', $list->(b16(8), $items[0], b16(9), 'x' x 20));
    put('metadata_end.mp4', $list->(b16(20), @items[0, 1], b16(200), 'x' x 12));
    # descriptions of samples that are longer than the table
    put("sample_table_$_.mov", $movie->(atom('trak', atom('mdia', atom('hdlr', "\0\0\0\0mhlrvide", "\0" x 12),
        atom('minf', atom('stbl', atom('stsd', b32(0, 2), b32(86), 'avc1', "\0" x 6, b16(1), "\0" x 70,
            b32($_), 'avc1')))))))
        foreach 4, 8, 9, 200;
    # samples (at a distance to their real position)
    my $samples = sub {
        my ($kind, $format, $data, $shift, $size) = @_;
        my $table = sub { return atom('stbl', atom('stsd', b32(0, 1), $format), atom('stts', b32(0, 1, 1, 600)),
            atom('stsc', b32(0, 1, 1, 1, 1)), atom('stsz', b32(0, 0, 1, $size || length $data)),
            atom('stco', b32(0, 1, $_[0]))) };
        my $moov = sub { return $movie->(atom('trak', atom('mdia', atom('mdhd', b32(0, 0, 0, 600, 600, 0)),
            atom('hdlr', "\0\0\0\0mhlr$kind", "\0" x 12), atom('minf', $table->($_[0]))))) };
        return $moov->(8 + length($moov->(0)) + ($shift || 0)) . atom('mdat', $data);
    };
    my $video = sub { return atom(shift, "\0" x 6, b16(1), "\0" x 70, @_) };
    put('jpeg_samples.cr3', $samples->('vide', $video->('CRAW', atom('JPEG', "\1")), "\xff\xd8\xff\xd9"));
    put('jpeg_samples_empty.cr3', $samples->('vide', $video->('CRAW', atom('JPEG', '0')), "\xff\xd8\xff\xd9"));
    # samples that begin before the media data, or end after it
    foreach ([ 0, 0 ], [ -9, 0 ], [ 9, 0 ], [ 0, 21 ], [ 40, 0 ], [ -400, 0 ]) {
        my $end = atom('free', 'x' x 30);
        put("place_$$_[0]_$$_[1].mov", $samples->('vide', $video->('avc1'), 'Data of the image', @$_) . $end);
        put("sound_$$_[0]_$$_[1].mov", $samples->('soun', atom('mp4a', "\0" x 6, b16(1), "\0" x 20), 'Some sound', @$_)
            . $end);
    }
    # records of the drone Parrot, with and without a name, and those of phones with several lengths
    my $drone = sub {
        my ($type, $data) = @_;
        return $samples->('meta', atom('mett', "\0" x 6, b16(1), "\0application/$type\0"), $data);
    };
    my $parrot = 'octet-stream;type=com.parrot.videometadata1';
    my $numbers = join '', map { b16($_ * 1000) } 1 .. 40;
    put('drone_60.mp4', $drone->($parrot, b32(1, 2) . substr $numbers, 0, 52));
    put('drone_59.mp4', $drone->($parrot, "\0" x 59));
    my $record = sub { my ($type, $n, $len) = @_; return $type . b16($n) . substr $numbers, 0, $len };
    put('drone_1.mp4', $drone->($parrot, $record->('P1', 14, 56)));
    put('drone_2.mp4', $drone->($parrot, $record->('P2', 20, 52) . $record->('E1', 6, 24)));
    put('drone_3.mp4', $drone->($parrot, $record->('P3', 25, 68) . $record->('E2', 4, 16) . $record->('E3', 9, 1)));
    foreach (qw(accel gyro video-0 custom-event)) {
        put("phone_$_.mp4", $drone->("arcore-$_", "\x0a\x12" . substr($numbers, 0, 18) . "\x0a\x40abc"));
        put("phone_all_$_.mp4", $drone->("arcore-$_", "\x0a\0" . substr $numbers, 0, 40));
    }
}

sub chunk_files {
    my $avi = sub { my $s = join '', @_; return 'RIFF' . l32(4 + length $s) . 'AVI ' . $s };
    my $head = riff_chunk('LIST', 'hdrl' . riff_chunk('avih', l32(40000, 9, 0, 16, 25, 0, 1, 0, 64, 32, 0, 0, 0, 0)));
    # time codes that are rounded up
    put("time_$_.avi", $avi->($head, riff_chunk('Tdat', 'junk'), riff_chunk('LIST', 'Tdat' . riff_chunk('rn_O', $_)
        . riff_chunk('tc_O', '01:02:03:04')), riff_chunk('LIST', 'INFO' . riff_chunk('TCOD', $_ . '0000')
        . riff_chunk('TCDO', $_ . '0000')))) foreach 59996, 3599999, 7259999, 12340;
    # movie data with a large size, and something that isn't a chunk in it
    my $format = riff_chunk('fmt ', l16(1, 2) . l32(44100, 176400) . l16(4, 16));
    foreach my $len (0x7ffffff0, 0x80000010, 0xfffffff0) {
        put(sprintf('movie_%x.avi', $len), $avi->($head) . 'LIST' . l32($len) . 'movi' . riff_chunk('01wb', 'abcd')
            . riff_chunk('00dc', 'x' x 9));
        put(sprintf('junk_%x.avi', $len), $avi->($head) . 'JUNK' . l32($len) . 'abcd');
        put(sprintf('sound_%x.wav', $len), 'RIFF' . l32(100) . 'WAVE' . $format . 'data' . l32($len) . 'abcd');
        put(sprintf('sound_%x.aiff', $len), 'FORM' . b32(100) . 'AIFF' . atom('COMM', '') . 'SSND' . b32($len)
            . 'abcd');
    }
    put('sound.rf64', 'RF64' . l32(0xffffffff) . 'WAVE' . riff_chunk('ds64', l64(5e9, 4e9, 1000) . l32(0)) . $format
        . 'data' . l32(0xffffffff) . 'abcd');
    put('empty_chunks.aiff', 'FORM' . b32(2000) . 'AIFF' . ('ABCD' . b32(0)) x 120 . 'NAME' . b32(4) . 'Name');
    put('empty_chunks.avi', $avi->($head, ('ABCD' . l32(0)) x 120, riff_chunk('LIST', 'INFO'
        . riff_chunk('INAM', 'x'))));
    # chunks of WebP images that are damaged
    my $webp = sub { my $s = join '', @_; return 'RIFF' . l32(4 + length $s) . 'WEBP' . $s };
    my $picture = riff_chunk('VP8 ', "\x30\1\0\x9d\1\x2a\x40\0\x20\0" . "\0" x 10);
    my $extended = sub { return riff_chunk('VP8X', pack('V', shift) . "\x3f\0\0\x1f\0\0") };
    my %image = (null => [ $picture, "\0" x 40 ], empty => [ $picture, 'ABCD' . l32(0), riff_chunk('XMP ', 'x') ],
        short_header => [ riff_chunk('VP8X', 'abcd'), $picture ], cut_header => [ 'VP8X' . l32(10) . 'abc' ],
        two_headers => [ $extended->(0), $extended->(4), $picture ], no_header => [ $picture,
        riff_chunk('EXIF', "II\x2a\0\x08\0\0\0\0\0\0\0\0\0") ], rest => [ $picture, 'abc' ], long => [ $picture,
        'EXIF' . l32(999) . 'II' ], late_header => [ $picture, $extended->(8) ], odd => [ $extended->(4), $picture,
        riff_chunk('XMP ', '<x:xmpmeta/>x') ], old_name => [ $extended->(4), $picture, riff_chunk("XMP\0", '<a/>') ]);
    put("$_.webp", $webp->(@{$image{$_}})) foreach sort keys %image;
}

sub audio_files {
    my $sync_safe = sub { my $n = shift; return pack 'C4', map { $n >> $_ & 0x7f } 21, 14, 7, 0 };
    my $audio = "\xff\xfb\x90\x64" . "\0" x 60;
    my $id3 = sub {
        my ($version, $s, $flags) = @_;
        return 'ID3' . pack('C3', $version, 0, $flags || 0) . $sync_safe->(length $s) . $s . $audio;
    };
    my $frame = sub { my ($id, $s, $flags) = @_; return $id . b32(length $s) . b16($flags || 0) . $s };
    my $safe = sub { my ($id, $s) = @_; return $id . $sync_safe->(length $s) . "\0\0" . $s };
    # lyrics whose times are rounded up
    my $lyrics = "\0eng\2\1desc\0" . join '', map { $$_[1] . "\0" . b32($$_[0]) } [ 7199996, 'one' ],
        [ 3599999, 'two' ], [ 59996, 'three' ], [ 4294967295, 'four' ];
    put('lyrics.mp3', $id3->(3, $frame->('SYLT', $lyrics)));
    # version 2.4 has a size with 7 bits in each byte, but iTunes has written a normal number
    my $long = "\0" . 'x' x 299;
    put('frame_at_end.mp3', $id3->(4, $safe->('TIT2', $long)));
    put('frame_then_junk.mp3', $id3->(4, $safe->('TIT2', $long) . '????' . 'y' x 200));
    put('frame_itunes.mp3', $id3->(4, $frame->('TIT2', $long) . $frame->('TPE1', "\0Artist") . "\0" x 20));
    put('frame_too_long.mp3', $id3->(4, $safe->('TIT2', $long) . 'abc'));
    # frames that aren't known, with all flags
    put("unknown_$_.mp3", $id3->($_, join('', map { $frame->('ZZZ' . chr(65 + $_), "\1\0\0\0\5" . 'abcde', 1 << $_) }
        0 .. 7) . join('', map { $frame->('ZZ??', 'abcd', $_) } 0, 0x20, 0x43, 0) . $frame->("T\1I2", "\0x")
        . $frame->('TIT2', "\0Title"))) foreach 2 .. 5;
    put("sorted_$_.mp3", $id3->($_, $frame->('XDOR', "\0002020") . $frame->('XSOA', "\0Album")
        . join '', map { $frame->('POPM', $_) } "a\@b\0", 'a@b', "a\@b\0\xff\0\1\2")) foreach 3, 4;
    put('objects.mp3', $id3->(3, join '', map { $frame->('GEOB', $_) } "\0application/x-c2pa-manifest-store\0"
        . "name\0text\0" . atom('jumb', atom('jumd', 'c2pa' . "\0" x 12 . "\3c2pa\0")), "\0image/x\0a\0b\0data",
        "\1image/x\0\xff\xfea\0\0\0\xff\xfeb\0\0\0data", "\0a", 'abc', "\0" x 4));
    # older lyrics
    put('lyrics3_v1.mp3', $audio . 'LYRICSBEGIN' . "[00:02]Line one\r\n[00:12]Line \xe9 ..." . 'LYRICSEND');
    put('lyrics3_v1_tag.mp3', $audio . 'junkLYRICSBEGIN' . "[00:02]Line one\r\n......" . 'LYRICSEND' . 'TAG'
        . zeros('Title', 125));
    put('lyrics3_v2.mp3', $audio . 'LYRICSBEGININD0000211LYR00003abcXYZ00002de' . '000042LYRICS200');
    # APE files
    my $item = sub { my ($key, $s) = @_; return l32(length $s, 0) . "$key\0$s" };
    my $tags = $item->('Artist', 'Name') . $item->('Year', '2020') . $item->('Other key', 'x');
    my $ape = sub { my ($size, $n) = @_; return 'APETAGEX' . l32(2000, $size, $n, 0) . "\0" x 8 };
    put('starts_with_tag.ape', $ape->(32 + length $tags, 3) . $tags . 'audio');
    put('starts_with_large_tag.ape', $ape->(9999, 3) . $tags);
    put('starts_with_negative_tag.ape', $ape->(3, 3) . $tags);
    put('ends_with_large_tag.ape', 'MAC ' . l16(3990, 0) . l32(52, 24) . "\0" x 60 . $tags . $ape->(99999, 3));
    put("version_$_.mpc", 'MP+' . pack('C', $_) . "\1" x 60 . $tags . $ape->(32 + length $tags, 3)) foreach 7, 8, 0x17;
    # pages of an Ogg file: some are missing, or the last one ends before the data is complete
    my $page = sub {
        my ($flag, $stream, $n, $s) = @_;
        my @len = ((255) x int(length($s) / 255), length($s) % 255);
        return 'OggS' . pack('CC', 0, $flag) . l32(0, 0, $stream, $n, 0) . pack('C*', scalar @len, @len) . $s;
    };
    my $comments = "\3vorbis" . l32(4) . 'Name' . l32(2) . l32(7) . 'TITLE=x' . l32(400) . 'COMMENT=' . 'y' x 392;
    my $info = "\1vorbis" . l32(0) . "\2" . l32(44100, 0, 128000, 0) . "\xb8\1";
    put('all_pages.ogg', $page->(2, 1, 0, $info) . $page->(0, 1, 1, substr $comments, 0, 255)
        . $page->(1, 1, 2, substr $comments, 255) . $page->(4, 1, 3, 'audio'));
    put('missing_page.ogg', $page->(2, 1, 0, $info) . $page->(0, 1, 1, substr $comments, 0, 255)
        . $page->(1, 1, 5, substr $comments, 255) . $page->(4, 1, 6, 'audio'));
    put('last_page.ogg', $page->(2, 1, 0, $info) . $page->(4, 1, 1, $comments));
    put('two_streams.ogg', $page->(2, 1, 0, $info) . $page->(2, 2, 0, 'OpusHead' . "\1\2" . l16(312) . l32(48000)
        . "\0\0\0") . $page->(4, 2, 1, 'OpusTags' . l32(4) . 'Name' . l32(1) . l32(7) . 'TITLE=z')
        . $page->(4, 1, 1, $comments));
    # DSF file whose tags are at the end
    my $tag = substr $id3->(3, $frame->('TIT2', "\0Title")), 0, 26;
    foreach my $size (118, 117, 119, 92) {
        put("tags_$size.dsf", 'DSD ' . l64(28, $size, 92) . 'fmt ' . l64(52) . l32(1, 0, 2, 2, 2822400, 1) . l64(1000)
            . l32(4096, 0) . 'data' . l64(12) . $tag);
    }
    # Audible: table of contents, dictionary and number of chapters
    my $dictionary = b32(3) . join '', map { "\0" . b32(length $$_[0], length $$_[1]) . $$_[0] . $$_[1] }
        [ 'title', 'A book' ], [ 'HeaderSeed', '123' ], [ 'NEWKEY', 'x' ];
    foreach my $chapters (4, 3) {
        my @parts = ([ 2, $dictionary ], [ 6, b32(12, 3) ], [ 3, 'abc' ]);
        my ($toc, $data) = ('', '');
        foreach (@parts) {
            my $len = $$_[0] == 6 ? $chapters : length $$_[1];
            $toc .= b32($$_[0], 16 + 36 + length $data, $len);
            $data .= $$_[1];
        }
        put("chapters_$chapters.aa", b32(52 + length $data) . "\x57\x90\x75\x36" . b32(3, 0) . $toc . $data);
    }
    my $entry = sub { my ($id, $s) = @_; return "\x80" . s16($id) . b16(1) . b32(length $s) . $s };
    my @entries = ($entry->('author', 'Name'), $entry->('NEW_TAG', "caf\xc3\xa9"), $entry->('newTag', 'x'),
        $entry->('provider', 'y'));
    my $book = sub { return atom('ftyp', "M4A \0\0\0\0M4A ") . atom('moov', atom('udta', @_)) };
    put('tags.m4b', $book->(atom('meta', b32(scalar @entries), @entries), atom('tags', atom('meta',
        b32(scalar @entries), @entries), atom('cvrx', "\0" x 8, s16('image/jpeg'), b16(1), b32(4), "\xff\xd8\xff\xe0"),
        atom('cvrx', "\0" x 8, s16('image/png'), b16(1), b32(400), 'abc'), atom('nav ', 'abcd'))));
}

sub image_files {
    my $start = "\0\0\0\x0cjP  \r\n\x87\n" . atom('ftyp', "jp2 \0\0\0\0jp2 ");
    my $size = atom('ihdr', b32(16, 32) . b16(3) . "\7\7\0\0");
    my $color = atom('colr', "\1\0\0", b32(16));
    my $header = atom('jp2h', $size, $color);
    my $stream = "\xff\x4f\xff\x51" . b16(41, 0) . b32(32, 16, 0, 0, 32, 16, 0, 0) . b16(1) . "\7\1\1" . "\xff\x64"
        . b16(6) . "\0\1ab" . "\xff\x93" . "\0" x 9 . "\xff\xd9";
    my $image = atom('jp2c', $stream);
    my $exif = "MM\0\x2a" . b32(8) . b16(1, 0x10f, 2) . b32(4) . "Abc\0" . b32(0);
    my $xmp = '<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">'
        . '<rdf:Description xmlns:dc="http://purl.org/dc/elements/1.1/" dc:format="a/b"/></rdf:RDF></x:xmpmeta>';
    # the image without a size at the end, and boxes that no program knows
    put('last_box.jp2', $start . $header . b32(0) . 'jp2c' . $stream);
    put('last_unknown.jp2', $start . $header . $image . b32(0) . 'abcd' . 'data');
    put('last_xml.jp2', $start . $header . $image . b32(0) . 'xml ' . $xmp);
    put('unknown_boxes.jp2', $start . atom('jp2h', $size, atom('abcd', 'x'), $color) . atom('abcd', 'data') . $image);
    # colors that come too early, more than once, or outside of the header
    put('color_first.jp2', $start . atom('jp2h', $color, $size, $color) . $image);
    put('color_last.jp2', $start . atom('jp2h', $size, $color, $color, atom('res ', '')) . $image);
    put('color_outside.jp2', $start . $header . $color . $image);
    put('color_missing.jp2', $start . atom('jp2h', $size) . $image);
    # sizes that are wrong, or have 64 bits
    put('box_too_long.jp2', $start . atom('jp2h', $size, b32(200) . 'colr' . "\1\0\0") . $image);
    put('box_too_short.jp2', $start . atom('jp2h', $size, b32(7) . 'colr' . "\1\0\0") . $image);
    put('box_to_end.jp2', $start . atom('jp2h', $size, b32(0) . 'colr' . "\1\0\0" . b32(17)) . $image);
    put('size_64.jp2', $start . $header . b32(1) . 'xml ' . b64(16 + length $xmp) . $xmp . b32(1) . 'jp2c'
        . b64(16 + length $stream) . $stream);
    put('size_64_large.jp2', $start . $header . b32(1) . 'jp2c' . b32(1, 100) . $stream);
    put('size_64_cut.jp2', $start . $header . b32(1) . 'jp2c' . "\0\0");
    put('size_64_inside.jp2', $start . atom('jp2h', $size, b32(1) . 'colr' . b64(23) . "\1\0\0" . b32(17)) . $image);
    put('fragments.jpx', $start . $header . atom('ftbl', atom('flst', b16(1) . b64(100) . b32(20) . b16(0))) . $image);
    # metadata that ExifTool reads but doesn't change
    my @id = ("\5\x37\xcd\xab\x9d\x0c\x44\x31\xa7\x2a\xfa\x56\x1f\x2a\x11\x3e", 'JpgTiffExif->JP2' . "Exif\0\0",
        'JpgTiffExif->JP2', "\xb1\x4b\xf8\xbd\x08\x3d\x4b\x43\xa5\xae\x8c\xd7\xd5\xa6\xce\x03");
    put("exif_$_.jp2", $start . $header . atom('uuid', $id[$_], $exif) . $image) foreach 0 .. $#id;
    put('stream.j2c', $stream);
    put('several_xml.jp2', $start . $header . atom('xml ', $xmp) . atom('xml ', '<a>b</a>') . $image);
    my $content = sub { my ($id, $label, @boxes) = @_; return atom('jumb', atom('jumd', $id
        . "\0\x11\0\x10\x80\0\0\xaa\0\x38\x9b\x71\3$label\0"), @boxes) };
    my $claim = $content->('c2pa', 'c2pa', $content->('json', 'text', atom('json', '{"a":[1,2]}')),
        $content->('cbor', 'binary', atom('cbor', "\xa1\x61b\x18\x64")), $content->("\x40\xcb\x0c\x32", 'thumbnail',
        atom('bfdb', "\0image/jpeg\0"), atom('bidb', "\xff\xd8\xff\xd9")));
    put('content.jp2', $start . $header . $claim . $image);
    # JPEG XL with all forms of metadata, and with the parts of an image
    my $xl = "\0\0\0\x0cJXL \r\n\x87\n" . atom('ftyp', "jxl \0\0\0\0jxl ");
    my $picture = atom('jxlc', "\xff\x0a\x7f\0" . "\0" x 8);
    put('plain.jxl', "\xff\x0a\x7f\0" . "\0" x 8);
    put('boxes.jxl', $xl . $picture . atom('Exif', b32(0), $exif) . atom('xml ', $xmp));
    put('packed.jxl', $xl . atom('brob', 'Exif', brotli(b32(0) . $exif)) . atom('brob', 'xml ', brotli($xmp))
        . $picture);
    put('packed_case.jxl', $xl . atom('brob', 'exif', brotli(b32(0) . $exif)) . atom('brob', 'XML ', brotli($xmp))
        . $picture . atom('brob', 'JUMB', brotli($claim)) . atom('brob', 'abcd', brotli('x')));
    put('packed_damaged.jxl', $xl . atom('brob', 'Exif', "\xff" x 9) . atom('brob', 'xml ') . $picture);
    put('parts.jxl', $xl . atom('jxlp', b32(0), "\xff\x0a\x7f\0\0\0") . atom('Exif', b32(0), $exif)
        . atom('jxlp', b32(0x80000001), 'more') . atom('jxli', 'index'));
    put('last.jxl', $xl . atom('Exif', b32(0), $exif) . b32(0) . 'jxlc' . "\xff\x0a\x7f\0" . "\0" x 8);
    # HEIC images whose items have EXIF data with all kinds of headers, property lists and previews
    my $jpeg = sub { return "\xff\xd8" . "\0" x 554 . "\xff\xc0\0\x11\x08" . b16(@_) . "\0" x 50 };
    my %items = (exif => [ [ 'Exif', '', b32(6) . "Exif\0\0$exif" ] ], exif_only => [ [ 'Exif', '', b32(0) . $exif ] ],
        no_header => [ [ 'Exif', '', $exif ] ], no_size => [ [ 'Exif', '', "Exif\0\0$exif" ] ],
        segment => [ [ 'Exif', '', b32(10) . "\xff\xe1" . b16(8 + length $exif) . "Exif\0\0$exif" ] ],
        too_large => [ [ 'Exif', '', b32(300) . $exif ] ],
        list => [ [ 'uri ', "tag:apple.com,2023:photo\0", "bplist00\xd1\1\2\x51a\x51b\x08\x0b\x0d" . "\0" x 6 . "\1\1"
            . b32(0, 3, 0, 0, 0, 15) ], [ 'uri ', "abc\0", 'other data' ] ],
        previews => [ map { [ 'jpeg', '', $_ ] } $jpeg->(120, 160), $jpeg->(1920, 1080), $jpeg->(640, 480), 'abc' ],
        texts => [ [ 'mime', "application/rdf+xml\0", $xmp ], [ 'mime', "text/xml\0", '<a/>' ] ]);
    put("$_.heic", heic_image([ 'hvc1', '', 'x' x 20 ], @{$items{$_}})) foreach sort keys %items;
}

# HEIC image with items, each with a type, more information and data. All of them describe the first one
sub heic_image {
    my @items = @_;
    my $ftyp = atom('ftyp', "heic\0\0\0\0mif1heic");
    my $n = @items;
    my $meta = sub {
        my $pos = shift;
        my @places = map { my $start = $pos; $pos += length $items[$_ - 1][2]; b16($_, 0, 1)
            . b32($start, $pos - $start) } 1 .. $n;
        return atom('meta', b32(0), atom('hdlr', b32(0, 0), 'pict', "\0" x 13), atom('pitm', b32(0), b16(1)),
            atom('iinf', b32(0), b16($n), map { my ($type, $more) = @{$items[$_ - 1]};
                atom('infe', b32(2 << 24), b16($_, 0), "$type\0$more") } 1 .. $n),
            atom('iref', b32(0), atom('dimg', b16(1, 6, 2 .. 4, 9, 6, 7)), map { atom('cdsc', b16($_, 1, 1)) } 2 .. $n),
            atom('iloc', b32(0), "\x44\0", b16($n), @places));
    };
    return $ftyp . $meta->(length($ftyp . $meta->(0)) + 8) . atom('mdat', map { $$_[2] } @items);
}

# Brotli stream with data that isn't compressed
sub brotli {
    my $data = shift;
    my @bits = (1, 1, 0, 1, 0, 0, 0, (map { length($data) - 1 >> $_ & 1 } 0 .. 15), 1);
    return pack('b*', join '', @bits) . $data . "\3";
}

# --------------------------------------------------------------------------------------------

foreach (@names) {
    my $format = $formats{$_} or die "Unknown format: $_\n";
    &$format();
}
