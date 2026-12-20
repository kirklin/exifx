# SPDX-License-Identifier: GPL-3.0-or-later
#
# Directories that are only found in raw images, for synth.pl: what DNG files keep of the
# original file, the encrypted directories of Sony, and the formats of Minolta and Fujifilm.

package Build;

use strict;
use warnings;
use Gen;
use Build;
use Media;

our %builder;

*Set16u = \&Image::ExifTool::Set16u;
*Set32u = \&Image::ExifTool::Set32u;

# Run something with another byte order
sub with_order {
    my ($order, $code) = @_;
    my $old = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder($order);
    my @result = &$code();
    Image::ExifTool::SetByteOrder($old);
    return wantarray ? @result : $result[0];
}

#------------------------------------------------------------------------------
# DNG

# Record in the private data of a DNG file
sub adobe_record { my ($id, $data) = @_; return $id . pack('N', length $data) . $data . (length($data) & 1 ? "\0" : '') }

# Record with the maker notes of the original file
# Inputs: 0) self, 1) index of the definition in the list of all types of maker notes
sub adobe_maker_notes {
    my ($self, $index) = @_;
    my $table = table('DNG::AdobeData');
    # (this table has copies of the definitions)
    my $info = $$table{MakN}[$index] or return undef;
    my $sub = $$info{SubDirectory} or return undef;
    my $order = $$sub{ByteOrder} || '';
    $order = $order =~ /^(Little|II)/i ? 'II' : $order =~ /^(Big|MM)/i ? 'MM' : Image::ExifTool::GetByteOrder();
    # (offsets are relative to the position in the original file)
    my $original = 2 * Gen::rnd(20000);
    my $e = with_order($order, sub { local $$self{sub_order} = $order; return $self->entry_for($table, 'MakN', $info, $original) }) or return undef;
    return adobe_record('MakN', $order . pack('N', $original) . $$e[2]);
}

$builder{'DNG::ProcessAdobeData'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = "Adobe\0";
    # (some of the maker notes)
    my $notes = Gen::rnd(3) ? undef : $self->adobe_maker_notes(Gen::rnd(scalar @{$$table{MakN}}));
    $data .= $notes if defined $notes;
    foreach my $id (grep { $_ ne 'MakN' } ids($table, qr/^\w.{3}$/)) {
        my ($val) = $self->content($table, $id);
        $data .= adobe_record($id, $val) if defined $val;
    }
    return $data;
};

# Tags of a CRW file, without its directories
$builder{'DNG::ProcessAdobeCRW'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my ($data, $n) = ('', 0);
    foreach my $id (grep { ($_ >> 8 & 0x38) < 0x28 } ids($table, qr/^\d+$/)) {
        my ($info) = $self->choose($table, $id) or next;
        my $val;
        if ($$info{SubDirectory}) {
            ($val) = $self->content($table, $id);
            next unless defined $val;
        } else {
            my $fmt = $$info{Format} || $Image::ExifTool::CanonRaw::crwTagFormat{$id >> 8 & 0x38} || 'undef';
            (undef, undef, $val) = $self->value($table, $id, { Writable => $fmt, %$info });
            ++$$self{used}{$info};
        }
        # (values that were in the directory have a flag)
        my $flag = length $val <= 8 && !$$info{SubDirectory} && Gen::rnd(4) ? 0x4000 : 0;
        $data .= pack('nN', $id | $flag, length $val) . $val;
        ++$n;
    }
    return Image::ExifTool::GetByteOrder() . pack('n', $n) . $data;
};

$builder{'DNG::ProcessAdobeMRW'} = sub {
    my $self = shift;
    return "MM\0\0" . with_order('MM', sub { $self->mrw_segments() });
};

$builder{'DNG::ProcessAdobeRAF'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = Image::ExifTool::GetByteOrder();
    # (the first one isn't used)
    foreach my $dir (Gen::noise(20), map $self->raf_directory($table), 1..2) {
        $data .= Set32u(length $dir) . $dir;
    }
    return $data . Set32u(0);
};

# The directory is always big-endian, but the values aren't
$builder{'DNG::ProcessAdobeIFD'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my ($data, $n) = ('', 0);
    foreach my $id (grep { $_ <= 0xffff } ids($table, qr/^\d+$/)) {
        my ($fmt, $count, $val, $more) = @{$self->entry($table, $id, 0)};
        next if defined $more;
        $data .= pack('nnN', $id, $Image::ExifTool::Exif::formatNumber{$fmt} || 7, $count) . $val;
        ++$n;
    }
    return Image::ExifTool::GetByteOrder() . pack('n', $n) . $data;
};

$builder{'DNG::ProcessAdobeSR2'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $original = 2 * Gen::rnd(20000);
    return Image::ExifTool::GetByteOrder() . pack('N', $original) . $self->sony_private($table, $original);
};

# DNG file with private data
# Inputs: 0) self, 1) Make, 2) Model, 3) function that makes the data
sub dng {
    my ($self, $make, $model, $private) = @_;
    my $exif = table('Exif::Main');
    my %basic = map { $_ => 1 } 0x112, 0x131, 0x132, 0xc612, 0xc613, 0xc614;
    return $self->tiff(sub { $self->ifd($exif, $_[0], name => 'IFD0', want => sub { $basic{$_[0]} }, fixed => {
        0x10f => [ 'string', length($make) + 1, "$make\0" ],
        0x110 => [ 'string', length($model) + 1, "$model\0" ],
        0xc634 => sub {
            my $data = &$private();
            $data = "Adobe\0" unless defined $data;
            return [ Gen::pick('int8u', 'undef'), length $data, $data ];
        },
    }) });
}

#------------------------------------------------------------------------------
# Sony SR2, ARW and SRF

# IFD with the key for another one
sub sony_private {
    my ($self, $table, $pos) = @_;
    my $sub = table('Sony::SR2SubIFD');
    my $key = Gen::rnd(0x7fffffff);
    my $length = 0;
    my %fixed = (
        0x7200 => sub {
            # one or more directories that are encrypted together
            my $n = Gen::pick(1, 1, 2, 3);
            my $start = $_[0] + ($n > 1 ? 4 * $n : 0);
            my ($pointers, $data) = ('', '');
            foreach (1..$n) {
                $pointers .= Set32u($start + length $data);
                $data .= $self->ifd($sub, $start + length $data, name => 'SR2SubIFD');
                $data .= "\0" while length($data) & 3;
            }
            $length = length $data;
            Image::ExifTool::Sony::Decrypt(\$data, 0, $length, $key);
            return [ 'int32u', $n, $pointers, $data ];
        },
        0x7201 => sub { return [ 'int32u', 1, Set32u($length) ] },
        0x7221 => [ 'int32u', 1, Set32u($key) ],
    );
    ++$$self{used}{$_} foreach map defs($table, $_), keys %fixed;
    return $self->ifd($table, $pos, fixed => \%fixed, name => 'SR2Private');
}

$builder{'Sony::ProcessSR2'} = sub { my ($self, $table, $pos) = @_; return $self->sony_private($table, $pos) };

# ARW or SR2 file
sub arw {
    my ($self, $model) = @_;
    my $exif = table('Exif::Main');
    my %basic = map { $_ => 1 } 0x112, 0x131, 0x132, 0x14a, 0xc634;
    my %fixed = (
        # (these two identify the type of the file)
        0xfe => [ 'int32u', 1, Set32u(1) ],
        0x103 => [ 'int16u', 1, Set16u(6) ],
        0x10f => [ 'string', 5, "SONY\0" ],
        0x110 => [ 'string', length($model) + 1, "$model\0" ],
    );
    @{$$self{et}}{qw(Make Model)} = ('SONY', $model);
    if ($model eq 'DSLR-A100') {
        # the private data is in the format of Minolta, and the raw data comes after it
        my $start;
        $fixed{0x14a} = sub {
            $start = shift;
            my $data = $self->mrw();
            return [ 'int32u', 1, Set32u($start + length $data), $data . Gen::noise(40) ];
        };
        $fixed{0xc634} = sub { return [ 'int8u', 4, Set32u($start) ] };
    }
    return $self->tiff(sub { $self->ifd($exif, $_[0], name => 'IFD0', want => sub { $basic{$_[0]} }, fixed => \%fixed) });
}

# A chain of directories. The key for the second one is in the block, and that has the key for the rest.
$builder{'Sony::ProcessSRF'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $exif = table('Exif::Main');
    my @tables = ($table, $table, (table('Sony::SRF2')) x 4, $exif);
    my @key = map Gen::rnd(0x7fffffff), 0..2;
    my (@at, $make);
    $make = sub {
        my ($n, $at) = @_;
        push @at, $at - $pos;
        my %opt = (name => "SRF$n", max => 40);
        $opt{fixed} = { 0 => [ 'int32u', 1, Set32u($key[2]) ] } if $n == 1;
        $opt{want} = sub { my ($i) = defs($exif, shift); return !($i && $$i{SubDirectory}) } if $tables[$n] == $exif;
        $opt{next} = sub { &$make($n + 1, shift) } if $n < $#tables;
        return $self->ifd($tables[$n], $at, %opt);
    };
    my $data = &$make(0, $pos);
    # (a byte at a fixed position is the index of the key)
    my $where = 0x8ddc;
    return undef if length $data > $where;
    $data .= "\0" x ($where + 1100 - length $data);
    foreach my $n (2, 1) {
        Image::ExifTool::Sony::Decrypt(\$data, $at[$n], length($data) - $at[$n], $key[$n]);
    }
    my $index = Gen::rnd(256);
    substr($data, $where, 1) = chr $index;
    substr($data, $where + 4 * $index, 4) = pack('N', $key[1]) if $index;
    return $data;
};

#------------------------------------------------------------------------------
# Minolta MRW

sub mrw_segments {
    my $self = shift;
    my $table = table('MinoltaRaw::Main');
    my $data = '';
    foreach my $id (ids($table, qr/^\0/)) {
        my ($val) = $self->content($table, $id);
        next unless defined $val;
        $val .= "\0" while length($val) & 3;
        $data .= $id . Set32u(length $val) . $val;
    }
    return $data . "\0CSA" . Set32u(8) . "\0" x 8;
}

sub mrw {
    my $self = shift;
    local $$self{level} = $$self{level} + 1;
    my $data = $self->mrw_segments();
    return "\0MR" . substr(Image::ExifTool::GetByteOrder(), 0, 1) . Set32u(length $data) . $data . Gen::noise(20);
}

$builder{'MinoltaRaw::ProcessMRW'} = \&mrw;

#------------------------------------------------------------------------------
# Fujifilm RAF

sub raf_directory {
    my ($self, $table) = @_;
    my ($data, $n) = ('', 0);
    with_order('MM', sub {
        foreach my $id (ids($table, qr/^\d+$/)) {
            my ($val) = $self->content($table, $id);
            next unless defined $val;
            $data .= pack('nn', $id, length $val) . $val;
            ++$n;
        }
    });
    return pack('N', $n) . $data;
}

$builder{'FujiFilm::ProcessFujiDir'} = \&raf_directory;

# RAF file
# Inputs: 0) self, 1) camera model, 2) number of raw images (files with several of them have
#         another header)
sub raf {
    my ($self, $model, $images) = @_;
    local $$self{level} = $$self{level} + 1;
    my $exif = table('Exif::Main');
    my $tiff = $self->tiff(sub { $self->ifd($exif, $_[0], name => 'IFD0', max => 12,
        want => sub { my ($i) = defs($exif, $_[0]); return !$$i{SubDirectory} && $_[0] != 0x14a && $_[0] != 0x2bc },
        fixed => { 0x10f => [ 'string', 9, "FUJIFILM\0" ], 0x110 => [ 'string', length($model) + 1, "$model\0" ] }) });
    my $header = substr("FUJIFILMCCD-RAW 0201FA392001$model" . "\0" x 0x40, 0, 0x3c) . '0' . Gen::rnd(4) . '1' . Gen::rnd(10) . "\0" x 0x54;
    my $data = '';
    # (part of the header: offset and length of each block)
    my $add = sub {
        my ($at, $block) = @_;
        substr($header, $at, 8) = pack('NN', length($header) + length $data, length $block);
        $data .= $block . "\0" x (length($block) & 1);
    };
    if ($images) {
        my $raw = table('FujiFilm::MRAW');
        my (@list, $size);
        foreach (0..$images-1) {
            my ($params, $n) = ('', 0);
            with_order('MM', sub {
                foreach my $id (ids($raw, qr/^\d+$/)) {
                    my ($val) = $self->content($raw, $id, 8);
                    next unless defined $val;
                    # (all of them have the same length)
                    $val = substr $val . "\0" x 8, 0, 8;
                    $params .= pack('nn', $id, length $val) . $val;
                    ++$n;
                }
            });
            push @list, [ $params, $n ];
        }
        my $block = 'FUJIFILMM-RAW  ' . "\0" . '0100' . "\0" x 20 . pack('nn', length $list[0][0], $list[0][1]);
        # the raw images are other RAF files at the end
        my $start = length($header) + length($block) + $images * (16 + length $list[0][0]);
        my $more = '';
        foreach my $i (0..$images-1) {
            my $file = $i ? $self->raf("$model $i", 0) : '';
            $block .= pack('NNNN', 0, $i ? $start + length $more : 0, 0, length $file) . $list[$i][0];
            $more .= $file;
        }
        &$add(0x48, $block);
        $data .= $more;
        $data .= "\0" if length($data) & 1;
    }
    &$add(0x54, jpeg([ 0xe1, "Exif\0\0$tiff" ]));
    my $dir = table('FujiFilm::RAF');
    &$add(0x5c, $self->raf_directory($dir));
    my $ifd = sub { my $order = shift; return with_order($order, sub { $self->tiff(sub { $self->ifd(table('FujiFilm::IFD'), $_[0], name => 'FujiIFD') }) }) };
    &$add(0x64, Gen::rnd(4) ? &$ifd('II') : Gen::noise(100));
    if (Gen::rnd(2)) {
        &$add(0x78, $self->raf_directory($dir));
        &$add(0x80, &$ifd('MM'));
    }
    return $header . $data;
}

1;
