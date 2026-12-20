#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write small files with information of Canon and Nikon cameras that no test image has: all
# versions of encrypted data and of AF information, custom functions, videos, trailers, and
# damaged data.
#
# Usage: canon_nikon.pl EXIFTOOL_DIR OUTPUT_DIR [TEXT...]     (only files whose name contains a TEXT)
#
# The files are the same each time, although most values in them are random numbers.

use strict;
use warnings;
no warnings 'once';

@ARGV >= 2 or die "Usage: canon_nikon.pl EXIFTOOL_DIR OUTPUT_DIR [TEXT...]\n";
my ($exiftool, $out, @only) = @ARGV;
unshift @INC, "$exiftool/lib";
$Image::ExifTool::configFile = '';
require Image::ExifTool;
Image::ExifTool->import(':DataAccess');
require Image::ExifTool::Canon;
require Image::ExifTool::Nikon;
-d $out or mkdir $out or die "Can't create $out: $!\n";

# Write a file. The numbers of the next one don't depend on whether this is written.
sub put {
    my ($name, $data) = @_;
    srand(unpack '%32C*', $name);
    return if @only and not grep { index($name, $_) >= 0 } @only;
    mkdir "$out/$1" if $name =~ m{(.*)/};
    open my $fh, '>:raw', "$out/$name" or die "Can't write $out/$name: $!\n";
    print $fh $data or die;
    close $fh or die;
}
srand(1);

# Contents of a test image of ExifTool
sub image {
    my $name = shift;
    open my $fh, '<:raw', "$exiftool/t/images/$name" or die "Can't read $name: $!\n";
    local $/;
    return scalar <$fh>;
}

# ---- numbers and directories ----------------------------------------------------------------

my ($s, $l) = ('n', 'N');    # 16- and 32-bit numbers in the current byte order

sub order {
    my $order = shift;
    ($s, $l) = $order eq 'II' ? ('v', 'V') : ('n', 'N');
    return $order;
}

my $small;       # half of the random bytes are less than this, if there is a value
my $turn = 0;    # number of the values that decide about others

# Bytes that are often zero
sub bytes {
    my ($n, $zeros) = @_;
    $zeros = 0.3 unless defined $zeros;
    return join '', map { rand() < $zeros ? "\0" : chr int rand($small && rand() < 0.5 ? $small : 256) } 1 .. $n;
}

# Bytes with few bits
sub bits {
    my ($n, $part) = @_;
    return join '', map { rand() < ($part || 0.15) ? chr(1 << int rand 8) : "\0" } 1 .. $n;
}

# Put data at a position
sub at {
    my ($data, $pos, $val) = @_;
    $data .= "\0" x ($pos + length($val) - length $data) if length $data < $pos + length $val;
    substr($data, $pos, length $val) = $val;
    return $data;
}

my %format = (
    byte => 1, string => 2, short => 3, long => 4, rational => 5, sbyte => 6, undef => 7,
    sshort => 8, slong => 9, srational => 10, float => 11, double => 12, ifd => 13,
);
my @size = (0, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8, 4);

# An IFD with its values
# Inputs: 0) position, 1) offset of the next IFD (true if it is right behind), 2-N) tags: [ ID, format, values... ]
# A value may be a function that gets its position and returns the data. The count of values can be changed with a
# reference to it as the last value.
sub ifd {
    my ($pos, $next, @tags) = @_;
    my $dir = pack $s, scalar @tags;
    my $end = $pos + 2 + 12 * @tags + 4;
    my $rest = '';
    foreach (sort { $$a[0] <=> $$b[0] } @tags) {
        my ($id, $type, @vals) = @$_;
        my $count = ref $vals[-1] eq 'SCALAR' ? ${ pop @vals } : undef;
        my $code = $format{$type} || $type;
        $rest .= "\0" if length($rest) & 1;
        my $data;
        if (ref $vals[0] eq 'CODE') {
            $data = $vals[0]->($end + length $rest);
        } elsif ($type =~ /^(string|undef|byte|\d+)$/) {
            $data = $vals[0] =~ /^\d+$/ && $type eq 'byte' ? pack('C*', @vals) : $vals[0];
        } elsif ($size[$code] == 2) {
            $data = pack "$s*", map { $_ & 0xffff } @vals;
        } else {
            $data = pack "$l*", map { $_ & 0xffffffff } @vals;
        }
        if ($type eq 'ifd') {    # (a sub-directory is written as its offset)
            $dir .= pack "$s$s$l$l", $id, 4, 1, $end + length $rest;
            $rest .= $data;
            next;
        }
        $count = length($data) / ($size[$code] || 1) unless defined $count;
        $dir .= pack "$s$s$l", $id, $code, $count;
        if (length $data > 4) {
            $dir .= pack $l, $end + length $rest;
            $rest .= $data;
        } else {
            $dir .= $data . "\0" x (4 - length $data);
        }
    }
    $rest .= "\0" if length($rest) & 1;
    return $dir . pack($l, $next ? $end + length $rest : 0) . $rest;
}

# TIFF data with one IFD for each camera
# Inputs: 0) byte order, 1-N) cameras: [ make, model, maker notes, tags of the ExifIFD... ]
sub cameras {
    my $data = order(shift) . pack "$s$l", 42, 8;
    while (my $camera = shift) {
        my ($make, $model, $note, @tags) = @$camera;
        push @tags, [ 0x927c, 'undef', ref $note eq 'ARRAY' ? @$note : $note ];
        $data .= ifd(length $data, scalar(@_),
            [ 0x10f, 'string', "$make\0" ], [ 0x110, 'string', "$model\0" ],
            [ 0x8769, 'ifd', sub { ifd(shift, 0, @tags) } ]);
    }
    return $data;
}

# Write files for a long list of cameras: NAME1.tif, NAME2.tif...
# (tests for writing only use small files)
sub put_cameras {
    my ($name, $order, @cameras) = @_;
    my ($i, $size, @part) = (0, 0);
    foreach my $camera (@cameras) {
        my $len = length cameras($order, $camera);
        if (@part and $size + $len > 50000) {
            put($name . ++$i . '.tif', cameras($order, @part));
            ($size, @part) = (0);
        }
        $size += $len;
        push @part, $camera;
    }
    put($name . ++$i . '.tif', cameras($order, @part));
}

# JPEG image with EXIF data, and with something behind it
sub jpeg {
    my ($exif, $trailer) = @_;
    my $jpeg = image('Writer.jpg');
    substr($jpeg, 2, 0) = "\xff\xe1" . pack('n', length($exif) + 8) . "Exif\0\0$exif" if defined $exif;
    return $jpeg . (defined $trailer ? $trailer : '');
}

# ---- Nikon ----------------------------------------------------------------------------------

# Maker notes of type 3, which have their own TIFF header
sub nikon_note {
    my $order = shift;
    return "Nikon\0\x02\x11\0\0" . $order . pack("$s$l", 42, 8) . ifd(8, 0, @_);
}

# Encrypt data from a position to its end
sub encrypt {
    my ($data, $start, $serial, $count) = @_;
    return Image::ExifTool::Nikon::Decrypt(\$data, $start, undef, $serial, $count);
}

# All definitions of the tags in a table: [ ID, definition ]
sub definitions {
    my $table = shift;
    my @ids = sort { $a <=> $b } grep /^\d+(\.\d+)?$/, keys %$table;
    return map { my $id = $_; map [ $id, $_ ], ref $$table{$id} eq 'ARRAY' ? @{$$table{$id}} : $$table{$id} } @ids;
}

# Give the tags of a table that decide whether there are others one of the values that these need
# Inputs: 0) table, 1) data, 2) position of the table, 3) number of the value
sub decide {
    my ($table, $data, $start, $turn) = @_;
    my %values;
    foreach (definitions($table)) {
        my $condition = $$_[1]{Condition} || '';
        $values{$1}{$2} = 1 while $condition =~ /\$\$self\{(\w+)\} == (\d+)/g;
    }
    foreach (definitions($table)) {
        my ($id, $info) = @$_;
        my $pos = $start + int $id;
        my $subdir = $$info{SubDirectory};
        $data = decide(Image::ExifTool::GetTagTable($$subdir{TagTable}), $data, $pos, $turn)
            if $subdir and $$subdir{TagTable} and not $$subdir{Start};
        my ($name) = ($$info{RawConv} || '') =~ /^\$\$self\{(\w+)\} = \$val/ or next;
        my @values = sort { $a <=> $b } keys %{$values{$name}} or next;
        my $mask = $$info{Mask} || 0xff;
        my $val = $values[$turn % @values] * ($mask & -$mask);    # (move it to the bits of the mask)
        substr($data, $pos, 1) = chr(ord(substr $data, $pos, 1) & ~$mask & 0xff | $val & $mask) if $pos < length $data;
    }
    return $data;
}

# Random data that is long enough for all tags of a table, and for the tables in it
# Inputs: 0) table (or undef), 1) code of pack for offsets
sub nikon_section {
    my ($table, $offset) = @_;
    return bytes(20 + int rand 100) unless $table;
    my @tags = definitions($table);
    my $data = bytes(int($tags[-1][0]) * Image::ExifTool::FormatSize($$table{FORMAT} || 'int8u') + 40);
    $data = decide($table, $data, 0, $turn) if $small;
    my %inside;
    foreach (@tags) {
        my ($id, $info) = @$_;
        my $subdir = $$info{SubDirectory} or next;
        push @{$inside{$id}}, $$subdir{TagTable} if ($$subdir{Start} || '') eq '$dirStart + $val';
    }
    foreach my $id (sort { $a <=> $b } keys %inside) {
        # (which one of these tables is used depends on the firmware)
        my @sections = map nikon_section(Image::ExifTool::GetTagTable($_), $offset), @{$inside{$id}};
        substr($data, $id, 4) = pack $offset, length $data;
        $data .= $small ? $sections[$turn % @sections] : (sort { length $b <=> length $a } @sections)[0];
    }
    return $data;
}

# Contents of an encrypted information with one of the definitions of a tag
# Inputs: 0) definition, 1) table, 2) version, 3) number of unknown sections, 4) firmware version
sub nikon_info {
    my ($info, $table, $version, $unknown, $firmware) = @_;
    my $subdir = $$info{SubDirectory};
    my ($len) = ($$info{Condition} || '') =~ /\$count == (\d+)/;
    my $data = $version . bytes(($len || 1500) - 4);
    my $pos = $$table{VARS} && $$table{VARS}{NIKON_OFFSETS};
    if ($pos) {
        my $order = $$subdir{ByteOrder} && $$subdir{ByteOrder} =~ /^Little/ ? 'V' : 'N';
        my %tables;
        foreach (definitions($table)) {
            my ($id, $info) = @$_;
            my $name = $$info{SubDirectory} && $$info{SubDirectory}{TagTable};
            $tables{$id} ||= $name ? Image::ExifTool::GetTagTable($name) : 0 if $id > $pos and $id =~ /^\d+$/;
        }
        my ($last) = sort { $b <=> $a } keys %tables;
        my $n = int(($last - $pos) / 4) + $unknown;
        $data = $version . bytes($pos - 4) . pack($order, $n) . "\0" x (4 * $n);
        foreach my $i (0 .. $n - 1) {
            my $id = $pos + 4 + 4 * $i;
            # (some sections aren't there, and unknown ones are rare)
            next if rand() < (exists $tables{$id} ? 0.1 : 0.8) and $i < $n - $unknown;
            substr($data, $id, 4) = pack $order, length $data;
            $data .= nikon_section($tables{$id}, $order);
        }
    }
    if (defined $firmware) {
        my ($len) = $$table{4}{Format} =~ /(\d+)/;
        substr($data, 4, $len) = pack "a$len", $firmware;
    }
    return $data;
}

# Firmware versions and models that make a difference for a table and for the tables in it: a list of
# [ version, model ], which are undefined if they don't matter
sub nikon_firmware {
    my @tables = shift;
    my $has_version = $tables[0]{4} && ref $tables[0]{4} eq 'HASH' && $tables[0]{4}{Name} eq 'FirmwareVersion';
    my (%seen, %versions, %models);
    while (my $table = shift @tables) {
        next if $seen{$table}++;
        foreach (definitions($table)) {
            my $info = $$_[1];
            my $code = join "\n", map { ref $$info{$_} ? '' : $$info{$_} || '' } qw(Condition Hook RawConv);
            $versions{$1} = 1 while $code =~ /FirmwareVersion\} (?:ge|lt|eq) "([^"]+)"/g;
            $versions{$1 =~ s/\\//gr} = 1 while $code =~ /FirmwareVersion\} [=!]~ \/\^([\w.\\]+)\//g;
            $models{$1} = 1 while $code =~ /Model\} (?:=~ \/|eq ")\^?([^"\/]+)/g;
            push @tables, Image::ExifTool::GetTagTable($$info{SubDirectory}{TagTable})
                if $$info{SubDirectory} and $$info{SubDirectory}{TagTable};
        }
    }
    my @versions = $has_version && %versions ? ($versions{'02.00'} || $versions{'03.00'} ? '01.00' : '1.00',
        sort keys %versions) : undef;
    # (simple regular expressions)
    my @models = map { s/\\b//g; s/\((.*?)\|.*\)/$1/; /NIKON/ ? $_ : "NIKON $_" } sort keys %models;
    return map { my $model = $_; map [ $_, $model ], @versions } undef, @models;
}

# All variants of encrypted information: [ tag, definition, table, version, firmware version, model ]
sub nikon_variants {
    my @variants;
    foreach my $tag (0x91, 0x97, 0x98) {
        foreach my $info (@{ $Image::ExifTool::Nikon::Main{$tag} }) {
            my $subdir = $$info{SubDirectory};
            next unless $subdir and $$subdir{ProcessProc} || $$subdir{DecryptStart};
            my $table = Image::ExifTool::GetTagTable($$subdir{TagTable});
            my $re = ($$info{Condition} || '/^07/') =~ m{/\^([^/]+)/} ? $1 : die;
            # find all versions for which this is the first definition with this condition
            my @versions = grep /^$re/, map { sprintf '%.4d', $_ } 100 .. 999;
            push @versions, "0${1}0" if not @versions and $re =~ /(\d)/;
            my @firmware = nikon_firmware($table);
            foreach my $version (@versions[0 .. ($#versions > 2 ? 2 : $#versions)]) {
                push @variants, map [ $tag, $info, $table, $version, @$_ ], @firmware;
            }
        }
    }
    return @variants;
}

my @nikon_models = (
    'NIKON D40', 'NIKON D3', 'NIKON D850', 'NIKON D6', 'NIKON Z 7', 'NIKON Z 6_2', 'NIKON Z 30', 'NIKON Z 9',
    'NIKON Z 8', 'NIKON Z f', 'NIKON Z6_3', 'NIKON Z50_2', 'NIKON D780', 'NIKON D50',
);

# all versions of encrypted information
foreach my $order ('MM', 'II') {
    order($order);
    my @cameras;
    foreach my $variant (nikon_variants()) {
        my ($tag, $info, $table, $version, $firmware, $model) = @$variant;
        $model = $nikon_models[@cameras % @nikon_models] unless defined $model;
        my ($serial, $count) = (3000000 + int rand 100000, int rand 200000);
        my $start = $$info{SubDirectory}{DecryptStart} || 0;
        my $data = encrypt(nikon_info($info, $table, $version, 3, $firmware), $start, $serial, $count);
        push @cameras, [ 'NIKON CORPORATION', $model, nikon_note($order,
            [ 1, 'undef', '0211' ], [ 0x1d, 'string', "$serial\0" ], [ $tag, 'undef', $data ],
            [ 0xa7, 'long', $count ]) ];
    }
    put_cameras("nikon_encrypted_\L$order\E", $order, @cameras);
}

# more of them for tables where the value of a tag decides whether there is another one, which needs small numbers
{
    order('MM');
    my ($serial, $count) = (3001234, 5678);
    my @offsets = ([ 1, 'undef', '0211' ], [ 0x1d, 'string', "$serial\0" ], [ 0xa7, 'long', $count ]);
    $small = 4;
    my @cameras;
    foreach my $variant (nikon_variants()) {
        my ($tag, $info, $table, $version, $firmware, $model) = @$variant;
        my ($name) = $$info{SubDirectory}{TagTable} =~ /::ShotInfo(D4S|D700|D7000|D800|Z6III|Z9)$/ or next;
        foreach (1 .. 4) {
            my $data = nikon_info($info, $table, $version, 0, $name eq 'D4S' ? '1.10' : $firmware);
            my ($last) = sort { $b <=> $a } grep /^\d+$/, keys %$table;
            $data .= bytes($last + 40 - length $data) if $last + 40 > length $data;
            $data = decide($table, $data, 0, $turn++);
            push @cameras, [ 'NIKON CORPORATION', $model || "NIKON $name", nikon_note('MM', @offsets,
                [ $tag, 'undef', encrypt($data, $$info{SubDirectory}{DecryptStart} || 0, $serial, $count) ]) ];
        }
    }
    undef $small;
    put_cameras('nikon_values', 'MM', @cameras);

    # versions without a table of their own
    @cameras = map { [ 'NIKON CORPORATION', 'NIKON D50', nikon_note('MM', @offsets,
        [ 0x91, 'undef', encrypt($_ . bytes(800), 4, $serial, $count) ]) ] } qw(0204 0205 0207 0211 0299);
    # groups of flashes, whose mode decides what the next number means
    foreach my $version (qw(0100 0101 0102 0103 0104 0105 0106 0107 0108 0300)) {
        my @modes = (0x07, 0x16, 0x61, 0x66, 0x72, 0x77);
        push @cameras, map { [ 'NIKON CORPORATION', 'NIKON D300', nikon_note('MM', @offsets,
            [ 0xa8, 'undef', $version . join '', map { chr $modes[rand @modes] } 1 .. 60 ]) ] } 1 .. 3;
    }
    push @cameras, map { [ 'NIKON CORPORATION', 'NIKON D300S', nikon_note('MM', @offsets,
        [ 0xb7, 'undef', '0101' . pack('C4', 0, $_, 1, 0) . bits(0x60) ]) ] } 8, 9, 13;
    put('nikon_modes.tif', cameras('MM', @cameras));
}

# missing and invalid keys, and data that is too short
{
    order('MM');
    my $lens = '0204' . bytes(60);
    my $shot = '0243' . bytes(8) . pack('V', 40) . bytes(300);
    my @note = ([ 1, 'undef', '0211' ], [ 0x98, 'undef', $lens ]);
    my @serial = [ 0x1d, 'string', "3001234\0" ];
    my @count = [ 0xa7, 'long', 5678 ];
    my @offsets = ([ 0x1d, 'string', "3001234\0" ], [ 0xa7, 'long', 5678 ]);
    my $short = '0243' . bytes(8) . pack('V', 5) . pack('V5', 60, 70, 72, 74, 76) . bytes(60);
    my @notes = (
        [ 'NIKON D3', @serial ],
        [ 'NIKON D3', @count ],
        [ 'NIKON D3' ],
        [ 'NIKON D3', @serial, [ 0xa7, 'string', "abc\0" ] ],
        [ 'NIKON D3', @serial, [ 0xa7, 'sshort', -5 ] ],
        [ 'NIKON D50', [ 0x1d, 'string', "No= 5a\0" ], @count ],
        [ 'NIKON D40X', [ 0x1d, 'string', "No= 5a\0" ], @count ],
        [ 'NIKON D200', [ 0x1d, 'undef', '' ], @count ],
        [ 'NIKON D850', @offsets, [ 0x91, 'undef', encrypt($shot, 4, 3001234, 5678) ] ],
        [ 'NIKON D850', @offsets, [ 0x91, 'undef', encrypt($short, 4, 3001234, 5678) ] ],
        [ 'NIKON D850', @offsets, [ 0x91, 'undef', '0243abc' ] ],
        [ 'NIKON D3', @offsets, [ 0x97, 'undef', '0209' . bytes(100) ] ],
        [ 'NIKON D3', @offsets, [ 0x91, 'undef', '0299' ] ],
    );
    put('nikon_keys.tif', cameras('MM', map {
        my ($model, @tags) = @$_;
        [ 'NIKON CORPORATION', $model, nikon_note('MM', @note, @tags) ]
    } @notes));
    # the size of the maker notes doesn't include the whole IFD
    my $note = nikon_note('MM', @note, @offsets);
    put('nikon_short.tif', cameras('MM', map { [ 'NIKON CORPORATION', 'NIKON D3', [ $note, \$_ ] ] } 60, 30, 19, 12));
}

# all versions of the AF information with all values that select tags
foreach my $version (qw(0100 0101 0200 0201 0300 0301 0400 0401 0402)) {
    my @cameras;
    order('II');
    foreach my $schema (0 .. 9) {
        foreach my $n (0 .. 3) {
            my $model = $nikon_models[@cameras % @nikon_models];
            my @modes = (0, 1, 8, 9, 12, 13, 128, 197, 207);
            my $data = $version . chr($n & 1) . chr($modes[@cameras % @modes]) . chr($schema) . chr($n >> 1);
            $data .= bits(0x60);
            $data = at($data, 0x44, chr(1 + int rand 60)) if $version =~ /^01/;
            $data = at($data, 0x2a, pack 'v6', 6000, 4000, map { int rand 4000 } 1 .. 4) if $version =~ /^03/;
            $data = at($data, 0x3e, pack 'v7', 6000, 4000, map { int rand 4000 } 1 .. 5) if $version =~ /^04/;
            push @cameras, [ 'NIKON CORPORATION', $model, nikon_note('II', [ 1, 'undef', '0211' ],
                [ 0x88, 'undef', chr($n) . chr(int rand 12) . bits(2) ], [ 0xb7, 'undef', $data ]) ];
        }
    }
    put("nikon_af$version.tif", cameras('II', @cameras));
}

# lenses that share an ID, or have changed only a part of it
{
    order('MM');
    my @ids = sort grep /\.1$/, keys %Image::ExifTool::Nikon::nikonLensIDs;
    my @some = (sort grep /^\w\w( \w\w){7}$/, keys %Image::ExifTool::Nikon::nikonLensIDs)[ 3, 50, 120, 300 ];
    push @some, $some[0] =~ s/^(\w\w) \w\w/$1 EE/r, $some[1] =~ s/^\w\w/EE/r, $some[2] =~ s/\w(\w)$/A$1/r;
    push @some, 'EE' . ' 11' x 7;
    my @lenses = map {
        my @b = map hex, split ' ', s/\.1$//r;
        my $data = '0101' . bytes(7) . pack('C*', @b[0 .. 5], $b[6]) . bytes(4);
        [ 'NIKON CORPORATION', 'NIKON D70', nikon_note('MM', [ 1, 'undef', '0210' ],
            [ 0x83, 'byte', $b[7] ], [ 0x84, 'rational', 180, 10, 700, 10, 35, 10, 45, 10 ],
            [ 0x98, 'undef', $data ]) ]
    } @ids, @some;
    put('nikon_lenses.tif', cameras('MM', @lenses));
}

# all user settings of all models, with several values
{
    require Image::ExifTool::NikonSettings;
    order('II');
    my @tags = sort { $a <=> $b } grep /^\d+$/, keys %Image::ExifTool::NikonSettings::Main;
    my @cameras;
    my $settings = sub {
        my ($model, $data) = @_;
        return [ 'NIKON CORPORATION', $model, nikon_note('II', [ 1, 'undef', '0211' ], [ 0x4e, 'undef', $data ]) ];
    };
    foreach my $value (0 .. 9, 20, 255) {
        my $model = $nikon_models[ $value % @nikon_models ];
        my $data = join '0100', '', pack('V', 1 + $value % 2), pack('V', $value % 6);
        $data .= '0110' . pack('V', scalar @tags) . join '', map { pack 'vCCV', $_, 0, 4, $value } @tags;
        push @cameras, $settings->($model, $data);
    }
    my $head = '0100' . pack('V', 1) . '0100' . pack('V', 1) . '0110';
    foreach ($head . pack('V', 3) . pack('vCCV', 1, 0, 4, 1), $head . pack('V', 1) . pack('vCCV', 1, 0, 4, 1) x 2,
        $head . pack('V', 2) . pack('vCCV', 1, 0, 4, 1) . pack('vCCV', 2, 0, 3, 1), substr($head, 0, 20))
    {
        push @cameras, $settings->('NIKON D6', $_);
    }
    put('nikon_settings.tif', cameras('II', @cameras));
}

# data of Nikon Capture, and its history
{
    require Image::ExifTool::NikonCapture;
    order('II');
    my $capture = sub {
        my $body = join '', map {
            my ($id, $data, $unknown) = @$_;
            pack('V', $id) . bytes(14) . pack('V', length($data) + 4 - ($unknown || 0)) . $data
        } @_;
        return pack('V', 0x7a86a940) . bytes(14) . pack('V', length($body) + 4) . $body;
    };
    my %len = (int8u => 1, int16u => 2, int32u => 4, double => 8, string => 12, undef => 40);
    my @entries;
    foreach my $id (sort { $a <=> $b } grep /^\d+$/, keys %Image::ExifTool::NikonCapture::Main) {
        my $info = $Image::ExifTool::NikonCapture::Main{$id};
        $info = {} unless ref $info eq 'HASH';
        my $fmt = $$info{Format} || $$info{Writable} || 'undef';
        my $data = $fmt eq 'double' ? pack('d<', rand 10) : $fmt eq 'string' ? "some text\0ab" :
            bytes($len{$fmt} || 300);
        # (the size of some data is wrong)
        push @entries, [ $id, $data, $$info{AdjustSize} ];
    }
    push @entries, [ 0x12345678, bytes($_) ] foreach 0, 1, 2, 3, 4, 9;
    my @blocks = ($capture->(@entries), $capture->(@entries[0 .. 5]), $capture->());
    my $history = pack('V', scalar @blocks) . join '', map { pack('V', length $_) . $_ } @blocks;
    # (the size may be wrong by its own four bytes)
    my $longer = $blocks[1] . 'abcd';
    substr($longer, 18, 4) = pack 'V', length($longer) - 18;
    my @data = (
        [ 0xe01, 'undef', $blocks[0] ], [ 0xe01, 'undef', $blocks[1] . 'some more data' ],
        [ 0xe01, 'undef', substr($blocks[1], 0, -3) ], [ 0xe01, 'undef', 'x' x 20 ], [ 0xe01, 'undef', 'x' x 60 ],
        [ 0xe01, 'undef', $longer ], [ 0xe01, 'undef', $longer . 'more' ],
        [ 0xe13, 'undef', $history ], [ 0xe13, 'undef', substr($history, 0, -10) ],
        [ 0xe13, 'undef', pack 'V', 1 ], [ 0xe13, 'undef', pack 'V3', 2, 1, 0 ],
    );
    put('nikon_capture.tif', cameras('II', map {
        [ 'NIKON CORPORATION', 'NIKON D70', nikon_note('II', [ 1, 'undef', '0210' ], $_) ]
    } @data));
}

# maker notes of the first cameras, and tags that are rare or depend on their size
{
    order('II');
    my @ids = sort { $a <=> $b } grep /^\d+$/, keys %Image::ExifTool::Nikon::Type2;
    my $type2 = sub { my $pos = shift; "Nikon\0\1\0" . ifd($pos + 8, 0, map [ $_, 'short', $_ * 3 ], @ids) };
    my $output = '0100' . pack 'V5', 1, 3008, 2000, 300, 1;
    my @cameras = [ 'NIKON', 'E950', $type2 ];
    push @cameras, map [ 'NIKON CORPORATION', 'NIKON Z 9', nikon_note('II', [ 1, 'undef', '0211' ], $_) ],
        [ 0x35, 'undef', "0200\1\5" ], [ 0x35, 'undef', "0100\1\5\0\1" ], [ 0xe1e, 'undef', $output ],
        [ 0xe1e, 'undef', "0200$output" ];
    # information about the lens and the sensor in the raw data, with its own TIFF header in both byte orders
    my %tables = (5 => 'DistortionInfo', 6 => 'VignetteInfo', 7 => 'ChromaticAberrationInfo', 8 => 'OpticalCenterShift');
    foreach my $order ('II', 'MM') {
        order($order);
        my @info = [ 1, 'undef', bytes(12) ];
        foreach my $id (sort keys %tables) {
            my $size = (definitions(Image::ExifTool::GetTagTable("Image::ExifTool::Nikon::$tables{$id}")))[-1][0] + 16;
            my @numbers = map { (int(rand 2000000) - 1000000) & 0xffffffff, 1024 } 1 .. $size / 8;
            push @info, [ $id, 'undef', '0100' . bytes($id == 8 ? 0 : 16) . pack("$l*", @numbers) ];
        }
        my $header = $order eq 'II' ? "II\x2a\0\x08\0\0\0" : "MM\0\x2a\0\0\0\x08";
        my $data = "Nikon\0\1\0\0\0$header" . ifd(8, 0, @info);
        push @cameras, map [ 'NIKON CORPORATION', 'NIKON Z 7', "\0", [ 0xc7d5, 'undef', $_ ] ],
            $data, substr($data, 0, 100);
    }
    order('II');
    put('nikon_rare.tif', cameras('II', @cameras));
}

# settings in the file of NX Studio
{
    my $xml = '<?xml version="1.0" encoding="UTF-8"?><Adjustments version="1"><Exposure value="0.5"/>' .
        '<Name>Something</Name></Adjustments>';
    my $head = 'NIKONADJ' . "\0" x 41;
    put('nikon.nka', $head . pack('V', length $xml) . $xml);
    put('nikon_cut.nka', $head . pack('V', 1000) . $xml);
}

# the trailer of a Nikon application
{
    my $xmp = "<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>" .
        "<rdf:Description xmlns:dc='http://purl.org/dc/elements/1.1/' dc:format='image/jpeg'/></rdf:RDF></x:xmpmeta>";
    my $record = sub { pack('N2', shift, length $_[0]) . $_[0] };
    my $trailer = sub {
        my ($data, $size) = @_;
        $data = "NIKON APP\0" . "\0" x 54 . $data unless $data =~ /^NIKON/;
        return $data . pack('N', $size || length($data) + 20) . "\0\0\0\0\0\0/NIKON APP";
    };
    my %trailers = (
        ok        => $trailer->($record->(1, $xmp) . pack 'N2', 0, 0),
        two       => $trailer->($record->(1, $xmp) x 2),
        unknown   => $trailer->($record->(1, $xmp) . $record->(2, 'abc') . pack 'N2', 0, 0),
        length    => $trailer->($record->(1, $xmp) . pack 'N2', 1, 0x80000000),
        truncated => $trailer->($record->(1, $xmp) . pack 'N2', 1, 500),
        size      => $trailer->($record->(1, $xmp), 100000),
        small     => $trailer->('NIKON'),
        header    => $trailer->('NIKON XYZ' . "\0" x 100),
    );
    put("nikon_app_$_.jpg", jpeg(undef, $trailers{$_})) foreach sort keys %trailers;
}

# tags in videos
{
    order('MM');
    my @values = (
        [ 2, "text\0" ], [ 3, pack 'n', 5 ], [ 4, pack 'N', 70 ], [ 5, pack 'N2', 10, 25 ], [ 7, bytes(6) ],
        [ 8, pack 'n', 0xfff0 ], [ 10, pack 'N2', 0xfffffff0, 10 ], [ 1, pack 'C4', 1, 2, 3, 4 ],
    );
    my %known = (
        0x1 => [ 2, "Nikon\0" ], 0x2 => [ 2, "NIKON Z 9\0" ], 0x3 => [ 2, "Ver.01.00\0" ],
        0x11 => [ 2, "2020:01:02 03:04:05\0" ], 0x110a431 => [ 2, "3001234\0" ], 0x20000a7 => [ 4, pack 'N', 5678 ],
    );
    my $entry = sub {
        my ($id, $format, $data) = @_;
        return pack('Nnn', $id, $format, length($data) / $size[$format]) . $data;
    };
    my $tags = sub {
        my $skip = shift;
        my $data = '';
        my $i = 0;
        foreach my $id (sort { $a <=> $b } grep /^\d+$/, keys %Image::ExifTool::Nikon::NCTG) {
            next if grep { $id == $_ } @$skip;
            my $info = $Image::ExifTool::Nikon::NCTG{$id};
            my $val = $known{$id} || $values[ $i++ % @values ];
            if (ref $info eq 'ARRAY' or ref $info eq 'HASH' && $$info{SubDirectory}) {
                foreach my $variant (nikon_variants()) {
                    my ($tag, $def, $table, $version) = @$variant;
                    next unless $tag == ($id & 0xffff) and rand() < 0.3;
                    my $start = $$def{SubDirectory}{DecryptStart} || 0;
                    $data .= $entry->($id, 7, encrypt(nikon_info($def, $table, $version, 0), $start, 3001234, 5678));
                }
                $val = [ 7, '0100' . bytes(100) ];
            }
            $data .= $entry->($id, @$val);
        }
        return $data;
    };
    my $box = sub { pack('N', length($_[1]) + 8) . $_[0] . $_[1] };
    my $mov = sub {
        my $ncdt = join '', map { $box->(@$_) } @_;
        return $box->('ftyp', "qt  \0\0\0\0qt  ") . $box->('moov', $box->('udta', $box->('NCDT', $ncdt)));
    };
    my @other = (
        [ 'NCHD', "Nikon\x02\x10\0" ], [ 'NCTH', "\xff\xd8thumbnail\xff\xd9" ], [ 'NCVW', "\xff\xd8preview\xff\xd9" ],
        [ 'NCM1', '' ], [ 'NCM2', "\xff\xd8more\xff\xd9" ], [ 'NCDB', '' ],
    );
    put('nikon_tags.mov', $mov->(@other, [ 'NCTG', $tags->([]) ]));
    put('nikon_no_count.mov', $mov->([ 'NCTG', $tags->([ 0x20000a7 ]) ]));
    put('nikon_no_serial.mov', $mov->([ 'NCTG', $tags->([ 0x110a431 ]) ]));
    my $first = $entry->(1, 2, "Nikon\0") . $entry->(0x110a431, 2, "3001234\0");
    put('nikon_format.mov', $mov->([ 'NCTG', $first . pack('Nnn', 2, 99, 1) . 'abcd' . $entry->(3, 2, "Ver\0") ]));
    put('nikon_cut.mov', $mov->([ 'NCTG', $first . pack('Nnn', 2, 2, 100) . 'abcd' ]));

    # AVI videos
    my $chunk = sub { $_[0] . pack('V', length $_[1]) . $_[1] . (length($_[1]) & 1 ? "\0" : '') };
    my $avi_entry = sub { pack('vv', shift, length $_[0]) . $_[0] };
    my $data = '';
    my $i = 0;
    foreach my $id (sort { $a <=> $b } grep /^\d+$/, keys %Image::ExifTool::Nikon::AVITags) {
        my $info = $Image::ExifTool::Nikon::AVITags{$id};
        my $fmt = ref $info eq 'HASH' && $$info{Format} || '';
        my $val = $id == 0x11 || $fmt eq '' && $i++ % 3 == 0 ? "text $id\0" : bytes($fmt =~ /rational/ ? 8 : 4, 0.1);
        $data .= $avi_entry->($id, $val);
    }
    my $avi = sub {
        my $list = 'ncdt' . join '', map { $chunk->(@$_) } @_;
        my $body = 'AVI ' . $chunk->('LIST', $list);
        return 'RIFF' . pack('V', length $body) . $body;
    };
    my $version = $avi_entry->(1, "Nikon\0") . $avi_entry->(2, "\0\x01\x01\0");
    put('nikon.avi', $avi->([ 'ncvr', $version ], [ 'nctg', $data ], [ 'ncth', "\xff\xd8thumbnail\xff\xd9" ],
        [ 'ncvw', "\xff\xd8preview\xff\xd9" ]));
    put('nikon_cut.avi', $avi->([ 'nctg', $avi_entry->(3, "Nikon\0") . pack('vv', 4, 100) . 'abc' ], [ 'ncvw', '' ]));
}

# ---- Canon ----------------------------------------------------------------------------------

# Maker notes: an IFD with offsets from the start of the TIFF header
sub canon_note {
    my @tags = @_;
    return sub { ifd(shift, 0, @tags) };
}

# 16-bit numbers after their size in bytes
sub sized {
    return pack "$s*", map { $_ & 0xffff } 2 * @_ + 2, @_;
}

# Records about AF tracking, newest first
# Inputs: 0) kind of record (168, or 0-2 like AFTrackingHistory128), 1) number of records, 2) what is special
sub canon_ring {
    my ($kind, $n, $special) = @_;
    my $size = $kind == 168 ? 168 : $kind == 2 ? 64 : 128;
    my $time = 5000000;
    my $data = '';
    foreach my $i (0 .. $n - 1) {
        my $odd = $i == int($n / 2) && $special;
        my $rec = bytes($size);
        my @area = map { 1 + int rand 6000 } 1 .. 4;
        $area[2] = 0 if $odd eq 'no area';
        $area[3] = 0xcccc if $odd eq 'other area';
        $time -= $odd eq 'later' ? -5000 : $odd eq 'gap' ? 1000001 : 1000 + int rand 30000;
        if ($kind == 168) {
            $rec = at($rec, 0, $odd eq 'other record' ? "\x14\0" : "\x15" . chr($i & 1));
            $rec = at($rec, $_, "\0") foreach 0x57, 0x78;
            $rec = at($rec, 8, pack 'V', $time);
            $rec = at($rec, 0x58, pack 'v', (0, 65535, 65500, 65499, 1234)[ $i % 5 ]);
            $rec = at($rec, 0x8f, chr($i % 7 + 16 * int rand 16));
            $rec = at($rec, 0x92, pack 'v', $i % 3 ? int rand 65536 : 3);
            $rec = at($rec, 0x94, pack 'v4', @area);
            $rec = at($rec, 0x9d, chr $i);
        } else {
            $rec = at($rec, 0, $odd eq 'other record' ? "\x06" : $kind == 2 ? "\x07" : $i & 1 ? "\x05" : "\x0d");
            $rec = at($rec, $kind == 1 ? 0x0c : 8, pack 'V', $time);
            if ($kind == 2) {
                $rec = at($rec, 0x30, pack 'v2', map { (int(rand 8000) - 4000) & 0xffff } 1, 2);
                $rec = at($rec, 0x30, pack 'v', 4001) if $odd eq 'other area';
            } else {
                $rec = at($rec, $kind ? 0x46 : 0x4e, pack 'v4', @area);
                $rec = at($rec, 0x42, chr($i % 7)) unless $kind;
            }
        }
        $data .= $rec;
    }
    return $data;
}

my @canon_models = (
    map("EOS ${_}D", 5, 6, 7, 40, 50, 60, 70, 80, 450, 500, 550, 600, 650, 700, 750, 760, 1000, 1100, 1200, 1500),
    map("EOS $_", '5D Mark II', '5D Mark III', 'R3', 'R1', 'R5m2', 'R5', 'R6', 'R6m2', 'R8', 'R50', 'R6 Mark III', 'R7',
        'R10', 'R50 V', 'R100', 'RP'),
    map("EOS-1D$_", '', ' Mark II', ' Mark II N', ' Mark III', ' Mark IV', ' X', 's'),
    'PowerShot G5 X Mark II', 'PowerShot S90',
);

# information about the camera, with all versions of the firmware for which positions of values change
{
    my $et = Image::ExifTool->new;
    my $main = Image::ExifTool::GetTagTable('Image::ExifTool::Canon::Main');
    my %ring = (R1 => 168, R5m2 => 168, 'R6 Mark III' => 168, R3 => 0, R6m2 => 0, R8 => 0, R50 => 0, R5 => 1, R6 => 1,
        R7 => 2, R10 => 2);
    order('II');
    my (@cameras, @rings);
    foreach my $model (@canon_models) {
        my $data = bytes(4608, 0.5);
        $data = at($data, 0, $model =~ /R100/ ? "\xbb\xbb" : "\xbb\xcc") if $model =~ /EOS R/;
        $$et{Model} = "Canon $model";
        my $info = $et->GetTagInfo($main, 0x0d, \$data, 'undef', length $data) or die "No information for $model\n";
        my $table = Image::ExifTool::GetTagTable($$info{SubDirectory}{TagTable});
        my $conv = ref $$table{0} eq 'HASH' && $$table{0}{RawConv} || '';
        my ($lookup) = $conv =~ /\$lkup = \{(.*?)\}/s;
        my @offsets = $lookup ? map hex, $lookup =~ /(0x[0-9a-f]+) *=>/g : ();
        @offsets = (@offsets, $offsets[0] + 1, 0) if @offsets;
        push @offsets, 0x100 if $conv and not @offsets;
        my $version = 0;
        foreach my $offset (@offsets ? @offsets : (0) x 3) {
            my $firmware = (qw(1.0.1 2.1.5 1.6.0 1.1.3 3.0.0))[ $version++ % 5 ];
            my $processor = (qw(8D(00) A9 4C.a(1b)))[ $version % 3 ];
            my $data = $offset ? at($data, $offset, "$firmware\0$processor\0") : $data;
            push @cameras, [ 'Canon', "Canon $model", canon_note([ 7, 'string', "Firmware Version $firmware\0" ],
                [ 6, 'string', "Canon $model\0" ], [ 0x0d, 'undef', $data ]) ];
        }
        my ($name) = $model =~ /^EOS (R.*)/ or next;
        next unless defined(my $kind = $ring{$name});
        my ($n, $start) = $kind == 168 ? (12, 2) : $kind == 2 ? (32, 0x24) : (16, 0x24);
        foreach my $special ('', 'no area', 'other area', 'later', 'gap', 'other record') {
            my $data = at($data, $start, canon_ring($kind, $n, $special));
            push @rings, [ 'Canon', "Canon $model", canon_note([ 0x0d, 'undef', $data ]) ];
        }
        my $first = canon_ring($kind, $n, 'other record');
        $first = substr($first, length($first) / 2);
        push @rings, [ 'Canon', "Canon $model", canon_note([ 0x0d, 'undef', at($data, $start, $first) ]) ];
    }
    # (information of compact cameras is recognized by the number of values)
    foreach my $count (138, 148, 156, 162, 167, 171, 264, 100) {
        push @cameras, [ 'Canon', 'Canon PowerShot S90', canon_note(
            [ 0x0d, 'long', map { rand() < 0.3 ? 0 : int rand 500 } 1 .. $count ]) ];
    }
    push @cameras, [ 'Canon', 'Canon PowerShot S90', canon_note([ 0x0d, 'short', 1 .. 20 ]) ];
    put_cameras('canon_info', 'II', @cameras);
    put_cameras('canon_tracking', 'II', @rings);
    # (some values are only in JPEG images)
    foreach my $model ('EOS R3', 'EOS R7') {
        my $data = at(bytes(4608, 0.5), 0, "\xbb\xcc");
        put('canon_info_' . lc($model =~ s/.* //r) . '.jpg', jpeg(cameras('II',
            [ 'Canon', "Canon $model", canon_note([ 0x0d, 'undef', $data ]) ])));
    }
}

# both kinds of AF information
foreach my $order ('II', 'MM') {
    order($order);
    my $positions = sub { map { int(rand 4000) - 2000 } 1 .. shift };
    my $mask = sub { map { int rand 65536 } 1 .. int((shift() + 15) / 16) };
    # Inputs: 0) number of points, 1) size of the image, 2) size in the coordinates of AF, 3-N) more values
    my $old = sub {
        my ($n, $size, $af, @more) = @_;
        return pack "$s*", map { $_ & 0xffff } $n, $n, @$size, @$af, 100, 120, $positions->(2 * $n), $mask->($n), @more;
    };
    my $new = sub {
        my ($n, $mode, @more) = @_;
        return sized($mode, $n, $n, 6000, 4000, 6000, 4000, $positions->(4 * $n), $mask->($n), @more);
    };
    my ($eos, $power) = ('Canon EOS 20D', 'Canon PowerShot S90');
    my @infos;
    push @infos, [ $_ & 2 ? $eos : $power, 0x12, $old->($_, [ 3000, 2250 ], [ 3000, 2250 ], 1 .. 8) ]
        foreach 1, 5, 7, 9, 15, 45, 53, 2, 0;
    # shape of the image: 5:3, turned, like that of the AF image, turned AF image, none of them, empty
    push @infos, map { [ $eos, 0x12, $old->(9, @$_, 3) ] } [ [ 3000, 1800 ], [ 1, 1 ] ], [ [ 2250, 3000 ], [ 1, 1 ] ],
        [ [ 1800, 3000 ], [ 1, 1 ] ], [ [ 3000, 2000 ], [ 1500, 1000 ] ], [ [ 3000, 2000 ], [ 1000, 1500 ] ],
        [ [ 3000, 2000 ], [ 3000, 100 ] ], [ [ 3000, 0 ], [ 1, 1 ] ], [ [ 0, 3000 ], [ 1, 1 ] ],
        [ [ 3000, 2000 ], [ 1500, 0 ] ], [ [ 3000, 2000 ], [ 0, 1500 ] ], [ [ 3000, 3000 ], [ 1000, 1000 ] ];
    my $whole = $old->(9, [ 3000, 2250 ], [ 3000, 2250 ], 1 .. 8);
    push @infos, map [ $power, 0x12, substr($whole, 0, $_) ], 22, 24, 30, 51, 60, 72;
    foreach my $model ($eos, $power) {
        foreach my $tag (0x26, 0x3c) {
            push @infos, map { [ $model, $tag, $new->($_, 1 + int rand 22, $mask->($_), 1 .. 3) ] } 0, 7, 9, 11, 19, 61;
        }
    }
    my $cut = sized(2, 9, 9, 6000, 4000, 6000, 4000, 1 .. 12);
    push @infos, [ $eos, 0x26, $cut ], [ $power, 0x3c, $cut ], [ $eos, 0x26, sized(2, 500, 9) ];
    push @infos, [ $eos, 0x26, "\0" x 40 ];
    put("canon_af_\L$order\E.tif", cameras($order, map {
        my ($model, $tag, $data) = @$_;
        [ 'Canon', $model, canon_note([ $tag, 'short', $data =~ /^.{2}/s ? unpack("$s*", $data) : 0 ]) ]
    } @infos));
}

# focus points of the first professional cameras
{
    order('MM');
    my @focus = (0x04, 0x10, 0x21, 0x33, 0x40, 0x4d, 0x54, 0x61, 0x73, 0x84, 0x90, 0, 0xff, 0x05, 0xa0);
    my @data = map { chr($_) . bits(7, 0.6) } @focus;
    push @data, "\x21" . "\xff" x 7, "\x21" . "\0" x 7, "\x21" . "\xff" x 6, '', "\x21" . "\xff" x 8;
    put('canon_1d.tif', cameras('MM', map {
        [ 'Canon', 'Canon EOS-1D', canon_note([ 0x94, 'undef', $_ ], [ 0x0c, 'long', 12345678 ]) ]
    } @data));
}

# original decision data, which is behind the image
foreach my $order ('II', 'MM') {
    order($order);
    my $records = sub { join '', map { pack("$l*", $_, 100 * $_, 100) . bytes(20) } 1 .. shift };
    my $head = "\xff" x 4;
    my $new = sub {
        my ($first, $last) = @_;
        return pack($l, $first) . bytes($first > 100 ? 20 : $first) . pack($l, 20) . bytes(20) .
            pack($l, $last) . bytes(80);
    };
    my $swapped = $l eq 'V' ? 'N' : 'V';
    my %data = (
        1 => $head . pack($l, 1) . bytes(20) . pack($l, 3) . $records->(3),
        2 => $head . pack($l, 2) . bytes(20) . pack($l, 19) . $records->(19),
        swapped => $head . pack($swapped, 1) . bytes(20) . pack($swapped, 2) . $records->(2),
        none => $head . pack($l, 1) . bytes(20) . pack($l, 0) . $records->(1),
        many => $head . pack($l, 1) . bytes(20) . pack($l, 20) . $records->(20),
        cut => $head . pack($l, 1) . bytes(20) . pack($l, 5) . $records->(4),
        short => $head . pack($l, 1) . bytes(10),
        3 => $head . pack($l, 3) . $new->(20, 84),
        3.1 => $head . pack($l, 3) . $new->(20, 3),
        3.2 => $head . pack($l, 3) . $new->(20, 85),
        3.3 => $head . pack($l, 3) . $new->(0x10001, 84),
        4 => $head . pack($l, 4) . bytes(100),
        21 => $head . pack($l, 21) . bytes(100),
        invalid => bytes(200),
        end => '',
    );
    foreach my $name (sort keys %data) {
        my $exif = sub {
            my $note = canon_note([ 0x83, 'long', shift ], [ 0x0c, 'long', 12345678 ]);
            return cameras($order, [ 'Canon', 'Canon EOS 5D', $note ]);
        };
        my $start = length jpeg($exif->(1));
        put("canon_decision_\L$order\E_$name.jpg", jpeg($exif->($start), $data{$name}));
        put("canon_decision_\L$order\E_$name.tif", $exif->(length $exif->(1)) . $data{$name}) if $name =~ /^(3|none)$/;
    }
    put("canon_decision_\L$order\E_zero.jpg",
        jpeg(cameras($order, [ 'Canon', 'Canon EOS 5D', canon_note([ 0x83, 'long', 0 ]) ])));
}

# all layouts of the corrections for lenses
foreach my $order ('II', 'MM') {
    order($order);
    my @cameras;
    # Inputs: 0) model, 1) version, 2) 16-bit values by position, 3) number of 16-bit values, 4) size in the data
    my $packet = sub {
        my ($model, $version, $values, $n, $size) = @_;
        my @data = map { int rand 3000 } 1 .. $n;
        @data[0, 1] = ($order eq 'II' ? 256 * int(rand 3) + $version : $version, defined $size ? $size : 2 * $n);
        $data[$_] = $$values{$_} foreach grep { $_ < $n } keys %$values;
        push @cameras, [ 'Canon', "Canon $model", canon_note([ 0x4015, 'undef', pack "$s*", @data ]) ];
    };
    # positions of a curve of radii with a number of points
    my $axis = sub { my ($pos, $n) = @_; map { $pos + $_ => $_ < $n ? 100 + 50 * $_ : 0 } 0 .. $n };
    my @layouts = (
        # (position of the axis, position of the distortion, most points, other values)
        [ 523, 545, 22, 2, 4 => 5, 2 => 352, 8 => 7 ], [ 183, 366, 40, 80, 2 => 1, 8 => 7 ],
        [ 185, 368, 16, 0, 2 => 1, 8 => 0 ],
    );
    foreach my $layout (@layouts) {
        my ($pos, $center, $max, $version, %values) = @$layout;
        my @points = (1, 3, 4, 12, $max - 1);
        push @points, $max, $max + 1 if $center - $pos > $max + 1;
        foreach my $n (@points) {
            $packet->('EOS R5', $version, { %values, $axis->($pos, $n), $center => 16384 }, 700);
        }
        # not the center, another size, no space for the curve
        $packet->('EOS R5', $version, { %values, $axis->($pos, 12), $center => 16383 }, 700);
        $packet->('EOS R5', $version, { %values, $axis->($pos, 12), $center => 16384 }, 700, 1000);
        $packet->('EOS R5', $version, { %values, $axis->($pos, 12), $center => 16384 }, $center + $_) foreach 1, 12, 13;
    }
    foreach my $n (4, 5, 15, 25, 26) {
        foreach my $gap (0, 3) {
            my %values = (2 => 1, 8 => 7, 415 => $n, map { 415 + $_ => 16000 + $_ } 2 .. $n);
            my $second = 416 + $n + $gap;
            $values{$_} = 0 foreach 416 + $n .. $second - 1, $second + $n .. $second + $n + $gap;
            $values{416} = $values{$second} = 16384;
            $values{ $second + $_ } = 16100 + $_ foreach 1 .. $n - 1;
            my $axis_pos = $second + $n + $gap;
            $values{ $axis_pos + $_ } = 100 + 50 * $_ foreach 0 .. $n - 2;
            $packet->('EOS R6', 96, \%values, 700);
            $packet->('EOS R6', 96, { %values, $second => 16383 }, 700) if $n == 15;
            $packet->('EOS R6', 96, { %values, $axis_pos + 1 => 50 }, 700) if $n == 15;
            $packet->('EOS R6', 96, \%values, $axis_pos + $n - 2) if $n == 15;
            $packet->('EOS R5', 96, \%values, 700) if $n == 15;
        }
    }
    $packet->('EOS R6', 96, { 2 => 1, 8 => 7, map { $_ => 0 } 417 .. 699 }, 700);
    $packet->('EOS R5', 0, {}, $_) foreach 99, 100, 20;
    put_cameras("canon_corrections_\L$order\E", $order, @cameras);
}

# creative filters
{
    order('II');
    my $filter = sub {
        my ($id, @params) = @_;
        my $data = join '', map { pack "$l*", $$_[0], @$_ - 1, map { $_ & 0xffffffff } @$_[1 .. $#$_] } @params;
        return pack("$l*", $id, length($data) + 8, scalar @params) . $data;
    };
    my $data = sub {
        my ($n, $filters, $size) = @_;
        return pack("$l*", (defined $size ? $size : length($filters) + 8), $n) . $filters;
    };
    my @filters = (
        $filter->(1, [ 0x101, -1 ]), $filter->(4, [ 0x401, 3 ], [ 0x402, 1 ], [ 0x403, 100 ], [ 0x404, 1, 2, 3 ]),
        $filter->(5, [ 0x501, 0 ], [ 0x999, 7 ], [ 0x601 ]),
    );
    my $all = join '', @filters;
    my @data = ($data->(3, $all), $data->(4, $all), $data->(0, ''), $data->(1, substr($all, 0, 11)),
        $data->(1, pack "$l*", 1, 1000, 1, 0x101, 1, 5), $data->(1, pack "$l*", 1, 16, 2, 0x101, 1, 5),
        $data->(1, pack "$l*", 1, 20, 1, 0x101, 5, 5, 6), $data->(2, $filters[1] . 'abc'), $data->(1, $all, 9),
        pack("$s*", 6, 0, 0), $data->(2, $filters[0] . pack "$l*", 2, 0, 0));
    my @notes = map canon_note([ 0x4024, 'undef', $_ ]), @data;
    put('canon_filters.tif', cameras('II', map [ 'Canon', 'Canon EOS M2', $_ ], @notes));
}

# lenses that have the same number, also with teleconverters, and with their names (a file for each,
# because a lens is identified only once in a file)
{
    order('II');
    my $types = \%Image::ExifTool::Canon::canonLensTypes;
    my %number;
    # Inputs: 0) type, 1-2) shortest and longest focal length, 3-4) widest apertures, 5) name of the lens
    my $lens = sub {
        my ($type, $short, $long, $wide, $tele, $name) = @_;
        my @settings = (0) x 45;
        my $aperture = sub { int(64 * log(shift) / log(2) + 0.5) };
        @settings[21 .. 26] = ($type, $long, $short, 1, $aperture->($wide || 1), $aperture->(22));
        put(sprintf('canon_lenses/%.5d_%.3d.tif', $type, $number{$type}++), cameras('II', [ 'Canon', 'Canon EOS R5',
            canon_note([ 1, 'undef', sized(@settings) ], defined $name ? [ 0x95, 'string', "$name\0" ] : ()) ]));
    };
    foreach my $id (sort { $a <=> $b } grep /^\d+$/, keys %$types) {
        my @all = map $$types{$_}, $id, grep { $$types{$_} } map "$id.$_", 1 .. 99;
        foreach my $i (0 .. $#all) {
            $all[$i] =~ /(\d+)(?:-(\d+))?mm.*?[fF]\/?(\d+(?:\.\d+)?)(?:-(\d+(?:\.\d+)?))?/ or next;
            my ($sf, $lf, $sa, $la) = ($1, $2 || $1, $3, $4 || $3);
            $lens->($id, $sf, $lf, $sa, $la) if @all > 1 or $id % 10 == 0;
            next unless @all > 1 and $i % 4 == 0;
            my $tc = (1.4, 2, 2.8, 1.7)[ $i / 4 % 4 ];
            $lens->($id, int($sf * $tc + 0.5), int($lf * $tc + 0.5), $sa * $tc, $la * $tc);
            my $extender = (' + 1.4x', ' + RF1.4x', ' + EXTENDER RF2x', ' + 2.0x')[ $i / 4 % 4 ];
            $lens->($id, $sf, $lf, $sa, $la, $all[$i] =~ s/ or .*//r . $extender);
        }
    }
    $lens->(@$_) foreach (
        [ 131, 24, 70, 2.8, 2.8, '24-70mm F2.8 DG OS HSM | Art 017' ],
        [ 131, 50, 50, 1.4, 1.4, '50mm F1.4 DG HSM | Art 014' ],
        [ 137, 18, 200, 3.5, 6.3, '18-200mm F3.5-6.3 DC MACRO OS HSM | Contemporary 014' ],
        [ 137, 18, 200, 3.5, 6.3, '18-200mm' ], [ 137, 18, 200, 3.5, 6.3, '18-200mm f/3.5-6.3 something' ],
        [ 368, 85, 85, 1.4, 1.4, '85mm F1.4 DG HSM | Art 016 + RF1.4x' ],
        [ 368, 85, 85, 1.4, 1.4, '85mm F1.4 DG HSM | Art 016' ],
        [ 65535, 24, 105, 4, 4, 'RF24-105mm F4 L IS USM' ], [ 65535, 24, 105, 4, 4 ], [ 65535, 50, 50, 1.8, 1.8 ],
        [ 65535, 0, 0, 0, 0 ], [ 65535, 50, 50, 1.8, 1.8, 'without number' ],
        [ 65534, 50, 50, 1.8, 1.8, 'EF50mm f/1.8' ],
        [ 9999, 24, 70, 2.8, 2.8 ], [ 9999, 24, 70, 2.8, 2.8, 'Another 24-70mm' ], [ 0, 0, 0, 0, 0, 'n/a' ],
        [ 6, 1, 2, 2.8, 2.8 ], [ 6, 28, 71, 1, 1 ], [ 6, 28, 70, 9, 9 ],
    );
}

# custom functions of all models: the old ones, and the ones in groups
{
    order('II');
    my @old = map [ 'Canon', "Canon $$_[0]", canon_note([ $$_[1], 'undef', $$_[2] ]) ], map {
        my ($model, $tag) = @$_;
        my @values = map { 256 * $_ + int rand 4 } 0 .. 25;
        # (the size of the D60 doesn't include itself)
        [ $model, $tag, sized(@values) ], [ $model, $tag, substr(sized(@values), 0, 2 * @values) ],
            [ $model, $tag, pack "$s*", 2 * @values, @values ]
    } map([ "EOS$_", 0x0f ], '-1D', ' 5D', ' 10D', ' 20D', ' 30D', ' 350D', ' 400D', ' D30', ' D60', ' 300D'),
        map([ 'EOS-1D', $_ ], 0x90, 0x91, 0x92);
    put('canon_functions.tif', cameras('II', @old));

    require Image::ExifTool::CanonCustom;
    my $table = \%Image::ExifTool::CanonCustom::Functions2;
    my @ids = sort { $a <=> $b } grep /^\d+$/, keys %$table;
    # Inputs: 0) number of the group, 1-N) functions: [ ID, values... ]
    my $group = sub {
        my $id = shift;
        my $data = join '', map { pack "$l*", $$_[0], $#$_, @$_[ 1 .. $#$_ ] } @_;
        return pack("$l*", $id, length($data) + 8, scalar @_) . $data;
    };
    my $functions = sub {
        my $data = join '', @_;
        return pack("$s$s$l", length($data) + 8, 0, scalar @_) . $data;
    };
    my @cameras;
    my $add = sub {
        my ($model, $data) = @_;
        push @cameras, [ 'Canon', "Canon EOS $model", canon_note([ 0x99, 'long', unpack "$l*", $data ]) ];
    };
    foreach my $n (1 .. 8) {
        foreach my $value (0 .. 3) {
            my %groups;
            push @{ $groups{ $_ >> 8 } }, [ $_, map { $value + $_ } 0 .. $n - 1 ] foreach @ids;
            my $model = ('40D', '5D Mark II', '7D', '1DX', 'R5', '60D', '70D', '50D')[ $n - 1 ];
            $add->($model, $functions->(map { $group->($_, @{ $groups{$_} }) } sort { $a <=> $b } keys %groups));
        }
    }
    my $one = $group->(1, [ 0x101, 1 ], [ 0x102, 0 ]);
    $add->('40D', $functions->($one) =~ s/^(.{4})./$1\x03/sr);    # more groups than there are
    $add->('40D', $functions->($group->(1, [ 0x101 ])));
    $add->('40D', $functions->(pack "$l*", 1, 100, 1, 0x101, 1, 1));
    $add->('40D', $functions->(pack "$l*", 1, 12, 5, 0x101, 1, 1));
    $add->('40D', $functions->(pack "$l*", 1, 20, 1, 0x101, 9, 1));
    $add->('40D', $functions->(pack "$l*", 1, 4, 1));
    $add->('40D', pack "$s$s$l", 8, 0, 0);
    put_cameras('canon_functions2_', 'II', @cameras);
}

# information of the frames of a video or raw file
{
    order('II');
    my $box = sub { pack('N', length($_[1]) + 8) . $_[0] . $_[1] };
    my $full = sub { $box->($_[0], "\0\0\0\0" . $_[1]) };
    my $record = sub {
        my ($type, $data, $size) = @_;
        return pack('Vv', defined $size ? $size : length($data) + 12, $type) . "\0\0\0\1\xff\xff" . $data;
    };
    my $tiff = sub { "II\x2a\0\x08\0\0\0" . ifd(8, 0, @_) };
    my $exif = $tiff->([ 0x829a, 'rational', 1, 60 ], [ 0x829d, 'rational', 28, 10 ]);
    my $settings = [ 1, 'undef', sized(map { $_ % 7 } 1 .. 40) ];
    my $notes = $tiff->($settings, [ 6, 'string', "Canon EOS M50\0" ]);
    my $entry = sub { my ($tag, $data) = @_; pack('V2', length($data) + 8, $tag) . $data };
    my $time = $record->(1, pack 'x2vC6x2', 2020, 1, 2, 3, 4, 5, 67);
    my $focal = $record->(4, pack 'v2x8', 50, 1);
    my $exposure = $record->(5, pack 'v4Vx16', 28, 10, 1, 60, 400);
    my %samples = (
        all => join('', $time, $record->(3, "\xff" x 4), $focal, $exposure,
            $record->(7, $entry->(0x8769, $exif) . $entry->(0x927c, $notes)), $record->(8, $entry->(0x927c, $notes)),
            $record->(9, $entry->(0x927c, $tiff->([ 7, 'string', "Firmware 1.0\0" ]))),
            $record->(14, pack 'v*', 17, 17, 17, 1 .. 161), $record->(14, "\1\0" x 100),
            $record->(99, 'something else')),
        info => join('', map { $record->(7, $_) }
            $entry->(0x8769, $exif) . $entry->(0x1234, 'abc') . $entry->(0x927c, $notes),
            pack('V2', 7, 0x8769) . $exif, pack('V2', 5000, 0x8769) . $exif, $entry->(0x8769, $exif) . pack('V', 0),
            $entry->(0x8769, 'no TIFF data'), 'short', ''),
        short => $time . $record->(3, '', 11) . $focal,
        cut => $time . $record->(4, pack('v2x8', 50, 1), 100),
        rest => $time . 'abc',
        rest6 => $time . 'abcdef',
        rest7 => $time . "\x0c\0\0\0\3\0\0",
        empty => '',
    );
    # a file with one track, and with the maker notes of the image
    my $cr3 = sub {
        my ($notes, $brand, @samples) = @_;
        my $uuid = $box->('uuid', pack('H*', '85c0b687820f11e08111f4ce462b6a48') . join '',
            $box->('CNCV', 'CanonCR3_001/00.09.00/00.00.00'),
            $box->('CMT1', $tiff->([ 0x10f, 'string', "Canon\0" ], [ 0x110, 'string', "Canon EOS M50\0" ])),
            $box->('CMT2', $exif), $box->('CMT3', $notes), $box->('CMT4', $tiff->([ 0, 'byte', 2, 3, 0, 0 ])));
        my $file = sub {
            my $start = shift;
            my @starts = map { my $pos = $start; $start += length; $pos } @samples;
            my $table = join '', $full->('stsd', pack('N', 1) . $box->('CTMD', "\0" x 6 . pack('n', 1) . "\0" x 8)),
                $full->('stts', pack 'N3', 1, scalar(@samples), 1), $full->('stsc', pack 'N4', 1, 1, 1, 1),
                $full->('stsz', pack 'N*', 0, scalar(@samples), map length, @samples),
                $full->('stco', pack 'N*', scalar(@samples), @starts);
            my $media = $full->('mdhd', pack 'N4n2', 0, 0, 1, scalar(@samples), 0, 0) .
                $full->('hdlr', "\0\0\0\0meta" . "\0" x 13) .
                $box->('minf', $full->('nmhd', '') . $box->('stbl', $table));
            return $box->('ftyp', "$brand\0\0\0\1${brand}isom") .
                $box->('moov', $uuid . $box->('trak', $box->('mdia', $media))) . $box->('mdat', join '', @samples);
        };
        return $file->(length($file->(0)) - length join '', @samples);
    };
    put("canon_frames_$_.cr3", $cr3->($notes, 'crx ', $samples{$_})) foreach sort keys %samples;
    put('canon_frames.cr3', $cr3->($notes, 'crx ', @samples{qw(all short rest)}));
    put('canon_frames.crm', $cr3->($notes, 'crx ', $samples{all}) =~ s/CanonCR3/CanonCRM/r);
    # the maker notes end with an old trailer, or are very short
    put('canon_notes_trailer.cr3', $cr3->("${notes}II\x2a\0" . "\0" x 4, 'crx ', $time));
    put('canon_notes_trailer_mm.cr3', $cr3->("${notes}MM\0\x2a" . "\0" x 10, 'crx ', $time));
    put('canon_notes_zeros.cr3', $cr3->("${notes}II\x2a\0" . "\0" x 11, 'crx ', $time));
    put('canon_notes_short.cr3', $cr3->("II\x2a\0\x08\0\0\0", 'crx ', $time));
}

# colors of the models with another version of the data
{
    order('II');
    my @cameras;
    foreach my $version (-3, -4, -5) {
        foreach my $size (5120, 4000) {
            my @values = map { int rand 9000 } 1 .. $size;
            push @cameras, [ 'Canon', 'Canon EOS M100', canon_note(
                [ 0x4001, 'short', $version & 0xffff, @values[ 1 .. $#values ] ]) ];
        }
    }
    put_cameras('canon_colors', 'II', @cameras);
}

# videos with a small image that has its own information
{
    order('II');
    my $box = sub { pack('N', length($_[1]) + 8) . $_[0] . $_[1] };
    my $exif = cameras('II', [ 'Canon', 'Canon PowerShot S95', canon_note([ 6, 'string', "PowerShot S95\0" ]) ]);
    foreach (
        [ user => 'udta', [ 'CNTH', $box->('CNDA', jpeg($exif)) ], [ 'CNFV', "Firmware Version 1.00\0" ],
            [ 'CNOP', $box->('CNFB', "\0" x 44) ] ],
        [ skip => 'skip', [ 'CNDB', "\0" x 40 ], [ 'CNCV', "Canon0005\0" ] ],
        [ other => 'udta', [ 'CNTH', $box->('CNDA', 'no image') ], [ 'CNMN', "Canon EOS 550D\0" ] ],
    ) {
        my ($name, $type, @boxes) = @$_;
        my $data = $box->($type, join '', map $box->(@$_), @boxes);
        $data = $box->('moov', $data) if $type eq 'udta';
        put("canon_video_$name.mov", $box->('ftyp', "qt  \0\0\0\0qt  ") . $data);
    }
}

# information that depends on the lens, on the version of the data or on its size
{
    order('II');
    my $settings = sub { my ($n, $lens) = @_; my @val = map { int rand 6 } 1 .. $n; $val[21] = $lens; sized(@val) };
    my @cameras;
    # (the lens MP-E 65mm, which has a magnification)
    foreach my $model ('EOS 5D', 'EOS 5D Mark II', 'EOS-1D Mark III', 'EOS 40D', 'EOS 450D', 'EOS 1000D', 'EOS 7D') {
        push @cameras, [ 'Canon', "Canon $model", canon_note([ 1, 'undef', $settings->(50, 124) ],
            [ 0x0d, 'undef', bytes(1536) ], [ 0x93, 'undef', sized(map { int rand 100 } 1 .. 36) ]) ];
    }
    push @cameras, [ 'Canon', 'Canon EOS R5m2', canon_note([ 1, 'undef', $settings->(80, 61182) ]) ];
    # (four versions have their own positions)
    foreach ([ 4, 692 ], [ 5, 702 ], [ 6, 1227 ], [ 7, 1250 ], [ 9, 1346 ], [ 10, 1312 ], [ 10, 1506 ], [ 11, 1312 ],
        [ 11, 1506 ], [ 1, 653 ], [ 1, 796 ])
    {
        my ($version, $n) = @$_;
        push @cameras, [ 'Canon', 'Canon EOS 60D', canon_note([ 0x4001, 'short', $version,
            map { $_ == 587 ? 5000 : rand() < 0.2 ? 0 : int rand 65536 } 2 .. $n ]) ];
    }
    # sizes of the camera information of compact cameras, and firmware versions in it
    push @cameras, map { my $n = $_; [ 'Canon', 'Canon PowerShot A5', canon_note([ 0x0d, 'long', map { int rand 300 }
        1 .. $n ]) ] } 71, 72, 85, 86, 93, 94, 96, 104, 138, 148, 156, 162, 167, 171, 264, 420;
    push @cameras, map { [ 'Canon', "Canon $_", canon_note([ 0x0d, 'undef', at(bytes(1700), 0x5c1, "1.0.3\0") ]) ] }
        'EOS 5DS', 'EOS 5DS R', 'EOS 9000D';
    # (information about the focus with exactly 36 numbers is special)
    push @cameras, map { [ 'Canon', 'Canon PowerShot G7', canon_note([ 0x12, 'short', 9, 9, 3072, 2304,
        map { int rand 500 } 5 .. $_ ]) ] } 30, 36;
    foreach my $lens ('EF100mm f/2.8L Macro IS USM', 'EF50mm f/1.8') {
        push @cameras, map { [ 'Canon', 'Canon EOS R6', canon_note([ 0x95, 'string', "$lens\0" ],
            [ 0x4019, 'undef', bytes(12, 0) . $_ . bytes(10) ]) ] } "\0\0\5", "\0\1\2", "\0\0\0", "\xff\xff\xff";
    }
    put_cameras('canon_values', 'II', @cameras);
    put('canon_g5x2.jpg', jpeg(cameras('II', [ 'Canon', 'Canon PowerShot G5 X Mark II',
        canon_note([ 0x0d, 'undef', bytes(4000, 0.1) ]) ])));
}

# numbers of the camera and of the file, for which the model decides
{
    order('II');
    my @models = ('EOS D30', 'EOS-1D', 'EOS-1Ds Mark II', 'EOS 20D', 'EOS 350D', 'EOS 30D', 'EOS 400D', 'EOS 5D',
        'EOS-1D Mark II N', 'PowerShot S90', 'EOS 40D');
    my @cameras;
    foreach my $model (@models) {
        foreach my $number (0, 1234567, 0x12345678, 0xfffffff0) {
            my @info = (int rand 65536, int rand 65536, map { rand() < 0.4 ? 0 : int rand 1000 } 1 .. 30);
            push @cameras, [ 'Canon', "Canon $model", canon_note(
                [ 8, 'long', $number ], [ 0x0c, 'long', $number ], [ 0x10, 'long', 0x80000001 ],
                [ 0x1e, 'long', $number ], [ 0x23, 'long', $number ? 8 : 4, $number & 255 ],
                [ 0x28, 'byte', bytes(16, $number ? 0.2 : 1) ],
                [ 0x38, 'undef', bytes(4) . "LP-E6\0" . bytes(66) ], [ 0x93, 'undef', sized(@info) ],
                [ 0x96, 'string', "\0" x 9 . "AB012345\0" ]) ];
        }
    }
    put('canon_numbers.tif', cameras('II', @cameras));
}
