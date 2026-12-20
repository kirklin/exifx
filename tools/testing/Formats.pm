# SPDX-License-Identifier: GPL-3.0-or-later
#
# More functions of Build.pm: formats of cameras and programs that aren't as common as those
# in Media.pm.

package Build;

use strict;
use warnings;
use Gen;
use Media;

our %builder;

# Text as UTF-16
# Inputs: 0) text, 1) 'v' (little-endian) or 'n'
sub utf16 { my ($s, $c) = @_; $s =~ s/[^\x20-\x7e]//g; return pack "$c*", unpack 'C*', $s }

# Number in one of the integer formats, from the keys of the print conversion if there are any
sub some_number {
    my ($info, $max) = @_;
    my @keys = ref $$info{PrintConv} eq 'HASH' ? grep { /^\d{1,10}$/ and $_ <= $max } Gen::sort_ids(keys %{$$info{PrintConv}}) : ();
    return Gen::pick(@keys) if @keys and Gen::rnd(6);
    return Gen::pick(0, 1, 2, 3, 10, 100, $max > 1000 ? (1000, 30000) : (), $max);
}

# The tags of a table that have been used least often, in the order of the table
# Inputs: 0) self, 1) table, 2) maximum number, 3-N) tag IDs
sub rare {
    my ($self, $table, $max, @ids) = @_;
    return @ids if @ids <= $max;
    my %used;
    foreach my $id (@ids) {
        my @n = sort { $a <=> $b } map { $$self{used}{$_} || 0 } defs($table, $id);
        $used{$id} = ($n[0] || 0) + Gen::rnd(1000) / 1000;
    }
    my %keep = map { $_ => 1 } (sort { $used{$a} <=> $used{$b} or $a cmp $b } @ids)[0..$max-1];
    return grep $keep{$_}, @ids;
}

# Block with a TIFF header
$builder{ProcessTIFF} = sub {
    my ($self, $table, $pos, $o) = @_;
    return $self->small_exif(20) if table_name($table) eq 'Exif::Main';
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder(Gen::pick('II', 'MM'));
    my $data = $self->tiff(sub { $self->ifd($table, $_[0], name => $$o{info}{Name}) });
    Image::ExifTool::SetByteOrder($order);
    return $data;
};

# Value with a conversion for a number or text
sub is_text {
    my $info = shift;
    return 1 if ref $$info{PrintConv} eq 'HASH' and grep /[A-Za-z]/, grep !/^(OTHER|BITMASK|Notes|Print\w+|SeparateTable)$/, keys %{$$info{PrintConv}};
    return ($$info{Name} || '') =~ /Name|Model|Version|Serial|Comment|Title|Date|Artist|Author|Copyright|Description/;
}

#------------------------------------------------------------------------------
# GoPro

# Items with an ID, a format and a number of values, nested
$builder{'GoPro::ProcessGoPro'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('MM');
    my $item = sub {
        my ($id, $fmt, $size, $count, $data) = @_;
        $data .= "\0" while length($data) & 3;
        return $id . pack('CCn', $fmt ? ord $fmt : 0, $size, $count) . $data;
    };
    my %fmt = (s => 'int16s', S => 'int16u', l => 'int32s', L => 'int32u', f => 'float', d => 'double', b => 'int8s', B => 'int8u',
               q => 'fixed32s', J => 'int64u', U => undef, F => undef, c => undef);
    my %size = (s => 2, S => 2, l => 4, L => 4, f => 4, d => 8, b => 1, B => 1, q => 4, J => 8);
    my $value = sub {
        my ($id, $info) = @_;
        if (is_text($info) or !Gen::rnd(6)) {
            my $s = $self->text_for($info, $table);
            $s = substr $s, 0, 200;
            return &$item($id, 'c', 1, length $s, $s);
        }
        my $f = Gen::pick(qw(s S l L f B b d L s J q));
        my ($n, $count) = (Gen::pick(1, 1, 3, 4, 5), Gen::pick(1, 1, 2, 4));
        my $data = join '', map {
            my $d = quiet(sub { Image::ExifTool::WriteValue(Gen::pick(0, 1, 2, 5, 100, 1234, $f =~ /[sbflq]/ ? -3 : 7), $fmt{$f}) });
            defined $d ? $d : "\0" x $size{$f};
        } 1..$n*$count;
        return &$item($id, $f, $n * $size{$f}, $count, $data);
    };
    my $level = $$self{gopro} || 0;
    my $data = '';
    my @ids = ids($table, qr/^[-_a-zA-Z0-9 ]{4}$/);
    # (the values in one block that have a table of their own seem to be at the same place, and
    # ExifTool doesn't read the same data twice)
    my @table = grep { my ($i) = defs($table, $_); $$i{SubDirectory} and $_ !~ /^(DEVC|STRM)$/ } @ids;
    my %skip = map { $_ => 1 } qw(DEVC STRM TYPE SCAL SIUN UNIT), @table;
    my @plain = ($self->rare($table, 1, @table), grep !$skip{$_}, @ids);
    if ($level == 0) {
        local $$self{gopro} = 1;
        # a device with streams, and all tags at the first level
        my $device = &$item('DVID', 'L', 4, 1, pack('N', 1)) . &$item('DVNM', 'c', 1, 6, 'Camera');
        while (@plain) {
            my @part = splice @plain, 0, 8;
            foreach my $id (@part) {
                my ($info) = $self->choose($table, $id) or next;
                ++$$self{used}{$info};
                my $stream = &$item('STNM', 'c', 1, 4, 'Name');
                if ($$info{SubDirectory}) {
                    # numbers for the tags of another table
                    my $t = Image::ExifTool::GetTagTable($$info{SubDirectory}{TagTable});
                    my $n = ids($t, qr/^\d+$/);
                    ++$$self{used}{$$_[2]} foreach Gen::tags($t);
                    $stream .= &$item('SCAL', 'l', 4, $n, pack 'N*', map Gen::pick(1, 10, 1000, 10000000), 1..$n);
                    $stream .= Gen::rnd(2) ? &$item('TYPE', 'c', 1, $n, 'l' x $n) . &$item($id, '?', 4 * $n, 2, pack 'N*', map Gen::rnd(1000000), 1..2*$n) :
                        &$item($id, 'l', 4 * $n, 2, pack 'N*', map Gen::rnd(1000000), 1..2*$n);
                    $device .= &$item('STRM', '', 1, length $stream, $stream);
                    next;
                }
                $stream .= &$item('SIUN', 'c', 4, 2, "m/s\0deg\0") if !Gen::rnd(3);
                $stream .= &$item('UNIT', 'c', 3, 2, "degm/s") if !Gen::rnd(5);
                if (!Gen::rnd(4)) {
                    # values with a structure
                    $stream .= &$item('TYPE', 'c', 1, 4, 'Lfsc') . &$item('SCAL', 'l', 4, 1, pack 'N', 10) .
                        &$item($id, '?', 11, 2, pack('Nf>nC', 5, 1.5, 65000, 65) . pack('Nf>nC', 6, 2.5, 3, 66));
                } else {
                    $stream .= &$item('SCAL', 's', 2, Gen::pick(1, 3), pack 'n3', 100, 10, 2) if Gen::rnd(2);
                    $stream .= &$value($id, $info);
                }
                $device .= length($stream) < 65000 ? &$item('STRM', '', 1, length $stream, $stream) : '';
            }
        }
        ++$$self{used}{$_} foreach map defs($table, $_), qw(DEVC STRM TYPE SCAL SIUN UNIT);
        $data = length($device) < 65000 ? &$item('DEVC', '', 1, length $device, $device) : $device;
    }
    Image::ExifTool::SetByteOrder($order);
    return $data;
};

#------------------------------------------------------------------------------
# FLIR

# File with records
$builder{'FLIR::ProcessFLIR'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    my $aff = table_name($table) =~ /AFF/;
    my @ids = ids($table, qr/^\d+$/);
    my ($dir, $data) = ('', '');
    my $start = 0x40 + 0x20 * @ids;
    foreach my $id (@ids) {
        my ($val) = $self->content($table, $id);
        $val = '' unless defined $val;
        $dir .= Image::ExifTool::Set16u($id) . Image::ExifTool::Set16u(Gen::pick(1, 2, 3)) .
            join '', map Image::ExifTool::Set32u($_), 100, 1, $start + length $data, length $val, 0, 0, 0;
        $data .= $val;
    }
    my $header = ($aff ? "AFF\0" : "FFF\0") . pack('a16', 'CAMCTRL') . join '', map Image::ExifTool::Set32u($_), 100, 0x40, scalar @ids, 2, 0, 0, 0, 0, 0, 0, 0;
    return $header . $dir . $data;
};

$builder{'FLIR::ProcessMeasInfo'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = Image::ExifTool::Set16u(1) . "\0" x 10;
    foreach my $n (1..4) {
        my $coord = join '', map Image::ExifTool::Set16u(Gen::rnd(300)), 1..4;
        my $label = join '', map Image::ExifTool::Set16u($_), unpack('C*', "Label $n"), 0;
        my $len = 0x24 + length($coord) + length $label;
        $data .= Image::ExifTool::Set16u($len) . Image::ExifTool::Set16u(0) . Image::ExifTool::Set16u(length $coord) . "\0" x 4 .
            Image::ExifTool::Set16u(Gen::pick(1, 2, 3, 4, 5, 6, 8, 9)) . "\0" x 0x18 . $coord . $label;
    }
    ++$$self{used}{$$_[2]} foreach Gen::tags($table);
    return $data;
};

#------------------------------------------------------------------------------
# Canon CRW

# Directory in a heap
# Inputs: 0) self, 1) IDs, 2) level
sub ciff {
    my ($self, $ids, $level) = @_;
    my $table = table('CanonRaw::Main');
    my %fmt = (0x00 => 'int8u', 0x08 => 'string', 0x10 => 'int16u', 0x18 => 'int32u', 0x20 => 'undef', 0x28 => undef, 0x30 => undef);
    my ($heap, $dir, $n) = ('', '', 0);
    foreach my $id (@$ids) {
        my $type = ($id >> 8) & 0x38;
        my ($info) = $self->choose($table, $id) or next;
        my $data;
        if ($type == 0x28 or $type == 0x30) {
            next;       # (added by the caller)
        } elsif ($id == 0x080a) {
            $data = "Canon\0$$self{et}{Model}\0";
            ++$$self{used}{$_} foreach $info, map $$_[2], Gen::tags(table('CanonRaw::MakeModel'));
        } elsif ($$info{SubDirectory}) {
            ($data) = $self->content($table, $id);
            next unless defined $data;
        } else {
            my $fmt = $$info{Format} || $fmt{$type} || 'undef';
            (undef, undef, $data) = $self->value($table, $id, { Writable => $fmt, %$info });
            ++$$self{used}{$info};
        }
        if ($type != 0x08 and length $data <= 8 and !$$info{SubDirectory}) {
            # value in the directory
            $dir .= Image::ExifTool::Set16u($id | 0x4000) . substr($data . "\0" x 8, 0, 8);
        } else {
            $heap .= "\0" if length($heap) & 1;
            $dir .= Image::ExifTool::Set16u($id) . Image::ExifTool::Set32u(length $data) . Image::ExifTool::Set32u(length $heap);
            $heap .= $data;
        }
        ++$n;
    }
    if (not $level) {
        # the sub-directories with a part of the tags each
        foreach my $id (grep { ($_ >> 8 & 0x38) =~ /^(40|48)$/ } ids($table, qr/^\d+$/), 0x300a) {
            my $sub = $self->ciff([ $self->rare($table, 20, grep { ($_ >> 8 & 0x38) !~ /^(40|48)$/ } ids($table, qr/^\d+$/)) ], 1);
            ++$$self{used}{$_} foreach defs($table, $id);
            $heap .= "\0" if length($heap) & 1;
            $dir .= Image::ExifTool::Set16u($id) . Image::ExifTool::Set32u(length $sub) . Image::ExifTool::Set32u(length $heap);
            $heap .= $sub;
            ++$n;
        }
    }
    $heap .= "\0" if length($heap) & 1;
    return $heap . Image::ExifTool::Set16u($n) . $dir . Image::ExifTool::Set32u(length $heap);
}

sub crw {
    my ($self, $n) = @_;
    local $$self{level} = 1;
    $$self{et}{Make} = 'Canon';
    $$self{et}{Model} = ('Canon EOS 10D', 'Canon EOS D30', 'Canon EOS D60', 'Canon EOS 300D DIGITAL', 'Canon PowerShot G5')[$n % 5];
    my $order = Image::ExifTool::GetByteOrder();
    return $order . Image::ExifTool::Set32u(26) . 'HEAPCCDR' . Image::ExifTool::Set32u(0x10002) . "\0" x 8 .
        $self->ciff([ 0x080a, grep { $_ != 0x080a } ids(table('CanonRaw::Main'), qr/^\d+$/) ], 0);
}

#------------------------------------------------------------------------------
# Panasonic RW2 and other files with the structure of TIFF

sub rw2 {
    my $self = shift;
    my $table = table('PanasonicRaw::Main');
    my $exif = $self->small_exif(20);
    Image::ExifTool::SetByteOrder('II');
    return $self->tiff(sub { $self->ifd($table, $_[0], name => 'IFD0', fixed => { 0x10f => [ 'string', 10, "Panasonic\0" ] }) },
        Image::ExifTool::Set16u(0x55), "\x88\xe7\x74\xd8\xf8\x25\x1d\x4d\x94\x7a\x6e\x77\x82\x2b\x5d\x6a");
}

#------------------------------------------------------------------------------
# JPEG 2000

# Boxes of all types in a table
$builder{'Jpeg2000::ProcessJpeg2000Box'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('MM');
    local $$self{active}{$table} = ($$self{active}{$table} || 0) + 1;
    my @ids = ids($table, qr/^.{4}$/s);
    @ids = $self->rare($table, 6, @ids) if $$self{active}{$table} > 1;
    my $data = '';
    foreach my $id (@ids) {
        next if $id eq 'jP  ' or $id eq "jP\x1a\x1a" or $id eq 'ftyp';
        foreach (1..(defs($table, $id) > 1 ? 3 : 1)) {
            my $val;
            if ($id eq 'colr') {
                # color specification: enumerated, profile
                my $icc = &{$builder{'ICC_Profile::ProcessICC_Profile'}}($self, table('ICC_Profile::Main'), 0, { });
                $val = Gen::pick(pack('CcCN', 1, Gen::rnd(3), Gen::rnd(3), Gen::pick(16, 17, 18, 12)), pack('CcC', 2, 0, 1) . $icc);
                ++$$self{used}{$_} foreach defs($table, $id);
            } else {
                ($val) = $self->content($table, $id);
            }
            $data .= atom($id, $val) if defined $val;
        }
    }
    Image::ExifTool::SetByteOrder($order);
    return $data;
};

# File of a type like "jp2 " or "jxl "
sub jp2 {
    my ($self, $brand) = @_;
    local $$self{level} = 1;
    local $$self{max_level} = 5;
    my $data = &{$builder{'Jpeg2000::ProcessJpeg2000Box'}}($self, table('Jpeg2000::Main'), 0, { });
    my $first = $brand eq 'jxl ' ? "JXL \x0d\x0a\x87\x0a" : "jP  \x0d\x0a\x87\x0a";
    return pack('N', 12) . $first . atom('ftyp', $brand . pack('N', 0) . $brand . 'jpxb') . $data;
}

#------------------------------------------------------------------------------
# ASF

# Object ID in the form of the tag tables
sub asf_id { my @p = split /-/, shift; return pack('VvvnH12', hex $p[0], hex $p[1], hex $p[2], hex $p[3], $p[4]) }

sub asf_object { my ($id, $data) = @_; return asf_id($id) . pack('VV', 24 + length $data, 0) . $data }

# Value with its data type
sub asf_value {
    my ($self, $table, $id, $info) = @_;
    return (1, $self->subdir($info, $table, 0)) if $$info{SubDirectory};
    return (1, Gen::noise(12)) if $$info{Binary};
    return (0, utf16($self->text_for($info, $table), 'v') . "\0\0") if is_text($info) or Gen::rnd(3);
    my $n = some_number($info, 65535);
    return Gen::pick([ 3, pack 'V', $n ], [ 5, pack 'v', $n ], [ 4, pack 'VV', $n, 0 ], [ 2, pack 'V', $n & 1 ]);
}

sub asf_list {
    my ($self, $table, $item) = @_;
    my ($n, $data) = (0, '');
    foreach my $id (ids($table)) {
        my ($info) = $self->choose($table, $id) or next;
        my @v = $self->asf_value($table, $id, $info);
        @v = @{$v[0]} if ref $v[0];
        next unless defined $v[1] and length $v[1] < 60000;
        ++$$self{used}{$info};
        my $name = utf16(Gen::rnd(2) ? $id : "WM/$id", 'v') . "\0\0";
        $data .= &$item($name, @v);
        ++$n;
    }
    return pack('v', $n) . $data;
}

$builder{'ASF::ProcessExtendedContentDescription'} = sub {
    my ($self, $table) = @_;
    return $self->asf_list($table, sub { my ($name, $type, $val) = @_; return pack('v/a*vv', $name, $type, length $val) . $val });
};
$builder{'ASF::ProcessMetadata'} = sub {
    my ($self, $table) = @_;
    return $self->asf_list($table, sub { my ($name, $type, $val) = @_; return pack('v4V', 0, 1, length $name, $type, length $val) . $name . $val });
};
$builder{'ASF::ProcessContentDescription'} = sub {
    my ($self, $table) = @_;
    ++$$self{used}{$$_[2]} foreach Gen::tags($table);
    my @s = map utf16(text(), 'v') . "\0\0", 1..5;
    return pack('v5', map length, @s) . join '', @s;
};
$builder{'ASF::ProcessContentBranding'} = sub {
    my ($self, $table) = @_;
    ++$$self{used}{$$_[2]} foreach Gen::tags($table);
    return pack('V', Gen::rnd(5)) . join '', map pack('V/a*', $_), Gen::noise(20), 'http://example.com/banner', 'http://example.com/copyright';
};
$builder{'ASF::ProcessPicture'} = sub {
    my ($self, $table) = @_;
    ++$$self{used}{$$_[2]} foreach Gen::tags($table);
    return pack('CV', Gen::rnd(20), 16) . utf16('image/jpeg', 'v') . "\0\0" . utf16('Picture', 'v') . "\0\0" . Gen::noise(16);
};
$builder{'ASF::ProcessCodecList'} = sub {
    my ($self, $table) = @_;
    ++$$self{used}{$$_[2]} foreach Gen::tags($table);
    my $s = sub { my $t = utf16(shift, 'v') . "\0\0"; return pack('v', length($t) / 2) . $t };
    return "\0" x 16 . pack('V', 3) . join '', map { pack('v', $_) . &$s("Codec $_") . &$s("Description $_") . pack('v', 2) . 'xx' } 1..3;
};

# Objects of a table
sub asf_objects {
    my ($self, $table) = @_;
    my $data = '';
    foreach my $id (ids($table, qr/^[0-9A-F]{8}-/)) {
        my ($info) = $self->choose($table, $id) or next;
        my $sub = $$info{SubDirectory};
        my $t = $sub && $$sub{TagTable} ? Image::ExifTool::GetTagTable($$sub{TagTable}) : undef;
        my $val;
        if ($t and proc_name($t, $sub) eq 'ASF::ProcessASF') {
            next if $$self{level} > 4;
            local $$self{level} = $$self{level} + 1;
            ++$$self{used}{$info};
            $val = Gen::noise($$sub{Size} || 0) . $self->asf_objects($t);
        } else {
            ($val) = $self->content($table, $id);
            # (audio and video streams have different tags)
            substr($val, 0, 16) = asf_id(Gen::pick('F8699E40-5B4D-11CF-A8FD-00805F5C442B', 'BC19EFC0-5B4D-11CF-A8FD-00805F5C442B'))
                if defined $val and $$info{Name} eq 'StreamProperties' and length $val > 16 and Gen::rnd(5);
        }
        $data .= asf_object($id, $val) if defined $val;
    }
    return $data;
}
$builder{'ASF::ProcessASF'} = sub { my ($self, $table) = @_; return $self->asf_objects($table) };

sub asf {
    my $self = shift;
    Image::ExifTool::SetByteOrder('II');
    local $$self{level} = 1;
    my $data = $self->asf_objects(table('ASF::Main'));
    # (the header must be the first object)
    my $id = asf_id('75B22630-668E-11CF-A6D9-00AA0062CE6C');
    my $pos = index $data, $id;
    return $data if $pos <= 0;
    my $len = unpack 'V', substr $data, $pos + 16, 4;
    return substr($data, $pos, $len) . substr($data, 0, $pos) . substr($data, $pos + $len);
}

#------------------------------------------------------------------------------
# MIE

# Element: format, tag and value
sub mie_element {
    my ($fmt, $tag, $val) = @_;
    my $len = length $val;
    my ($code, $more) = $len <= 252 ? ($len, '') : $len < 65536 ? (255, Image::ExifTool::Set16u($len)) : (254, Image::ExifTool::Set32u($len));
    return '~' . pack('CCC', $fmt, length $tag, $code) . $tag . $more . $val;
}

# Group with all tags of a table
sub mie_group {
    my ($self, $table, $name, $first) = @_;
    my %code = (undef => 0x00, string => 0x20, utf8 => 0x28, int8u => 0x40, int16u => 0x41, int32u => 0x42, int64u => 0x43, int8s => 0x48, int16s => 0x49,
                int32s => 0x4a, int64s => 0x4b, rational32u => 0x52, rational64u => 0x53, rational32s => 0x5a, rational64s => 0x5b, fixed16u => 0x61,
                fixed32u => 0x62, fixed16s => 0x69, fixed32s => 0x6a, float => 0x72, double => 0x73, string_list => 0x30, utf8_list => 0x38);
    my $little = Image::ExifTool::GetByteOrder() eq 'II' ? 8 : 0;
    my $data = $first || '';
    foreach my $id (sort grep !/^0(Type|Vers)$/, ids($table)) {
        my ($info) = $self->choose($table, $id) or next;
        my $sub = $$info{SubDirectory};
        my $t = $sub && $$sub{TagTable} ? Image::ExifTool::GetTagTable($$sub{TagTable}) : undef;
        if ($t and proc_name($t, $sub) eq 'MIE::ProcessMIE') {
            next if $$self{level} > 4;
            local $$self{level} = $$self{level} + 1;
            ++$$self{used}{$info};
            $data .= '~' . pack('CCC', 0x10 | $little, length $id, 0) . $id . $self->mie_group($t, $id);
        } elsif ($sub) {
            my ($val) = $self->content($table, $id);
            $data .= mie_element(0, $id, $val) if defined $val;
        } else {
            my $fmt = $$info{Writable} || $$table{WRITABLE} || 'utf8';
            $fmt = 'utf8' unless exists $code{$fmt};
            my $val;
            if ($fmt =~ /^(utf8|string)/) { $val = $self->text_for($info, $table) }
            else { (undef, undef, $val) = $self->value($table, $id, { %$info, Writable => $fmt }) }
            ++$$self{used}{$info};
            my $unit = ref $$info{Units} eq 'ARRAY' && Gen::rnd(2) ? '(' . Gen::pick(@{$$info{Units}}) . ')' : '';
            my $lang = !$unit && $fmt eq 'utf8' && !Gen::rnd(8) ? '-de_DE' : '';
            $data .= mie_element($code{$fmt}, $id . $unit . $lang, $val);
        }
    }
    return $data . "~\0\0\0";
}
$builder{'MIE::ProcessMIE'} = sub { my ($self, $table) = @_; return $self->mie_group($table, '0MIE') };

sub mie {
    my $self = shift;
    local $$self{level} = 1;
    my $order = Image::ExifTool::GetByteOrder();
    my $first = mie_element(0x20, '0Type', 'TEST') . mie_element(0x20, '0Vers', '1.1');
    return '~' . pack('CCC', $order eq 'II' ? 0x18 : 0x10, 4, 0) . '0MIE' . $self->mie_group(table('MIE::Main'), '0MIE', $first);
}

#------------------------------------------------------------------------------
# Garmin FIT

# File with a definition and data for each message
sub fit {
    my $self = shift;
    my $main = table('Garmin::FIT');
    local $$self{level} = 1;
    my %type = (0 => 'C', 1 => 'c', 2 => 'C', 0x83 => 's', 0x84 => 'S', 0x85 => 'l', 0x86 => 'L', 0x88 => 'f', 0x89 => 'd', 0x8b => 'S', 0x8c => 'L');
    my %size = (0 => 1, 1 => 1, 2 => 1, 0x83 => 2, 0x84 => 2, 0x85 => 4, 0x86 => 4, 0x88 => 4, 0x89 => 8, 0x8b => 2, 0x8c => 4);
    my $data = '';
    my $time = 1000000000;
    foreach my $num (ids($main, qr/^\d+$/)) {
        my ($info) = defs($main, $num);
        next unless $$info{SubDirectory};
        my $table = Image::ExifTool::GetTagTable($$info{SubDirectory}{TagTable}) or next;
        ++$$self{used}{$info};
        my $big = Gen::rnd(2);
        my ($fields, $values, $n) = ('', '', 0);
        my $local = Gen::rnd(4);
        foreach my $id (253, 254, ids($table, qr/^\d+$/)) {
            my ($i) = $id >= 253 ? defs(table('Garmin::Common'), $id) : defs($table, $id);
            next unless $i and $id < 256 and $n < 255;
            ++$$self{used}{$i};
            my ($t, $val);
            if ($id == 253) { ($t, $val) = (0x86, pack($big ? 'L>' : 'L<', $time += Gen::rnd(3))) }
            elsif ($id != 254 and is_text($i)) { ($t, $val) = (7, pack 'a12', $self->text_for($i, $table)) }
            else {
                $t = Gen::pick(ref $$i{PrintConv} eq 'HASH' ? (0, 2, 0x84) : (0, 2, 0x83, 0x84, 0x85, 0x86, 0x86, 0x88, 0x89, 1, 0x8b, 0x8c));
                my $k = Gen::rnd(8) ? 1 : 3;
                my $max = $t == 1 ? 127 : $size{$t} == 1 ? 255 : $size{$t} == 2 ? 32767 : 100000;
                my $f = $type{$t};
                $f .= $big ? '>' : '<' if $size{$t} > 1;
                $val = pack "$f*", map some_number($i, $max), 1..$k;
            }
            $fields .= pack 'CCC', $id, length $val, $t;
            $values .= $val;
            ++$n;
        }
        $data .= pack('CCC', 0x40 | $local, 0, $big) . pack($big ? 'n' : 'v', $num) . pack('C', $n) . $fields;
        $data .= pack('C', $local) . $values foreach 0..(Gen::rnd(3) ? 0 : 1);
    }
    return pack('CCvV', 14, 0x20, 2100, length $data) . '.FIT' . "\0\0" . $data . "\0\0";
}

#------------------------------------------------------------------------------
# MXF

# Key in the form of the tag tables
sub mxf_key { my $id = shift; $id =~ tr/0-9a-fA-F//cd; return pack 'H*', $id }

# Value of one of the types
sub mxf_value {
    my ($self, $table, $id, $info) = @_;
    my $type = $$info{Type} || '';
    my $list = sub { my ($size, @v) = @_; return pack('NN', scalar @v, $size) . join '', @v };
    return utf16($self->text_for($info, $table), 'n') if $type eq 'UTF-16';
    return pack 'n5', map Gen::rnd(8), 1..5 if $type eq 'ProductVersion';
    return pack 'CC', 1, 2 if $type eq 'VersionType';
    return pack 'nC6', 2023, 5, 17, 12, 34, 56, 100 if $type eq 'Timestamp';
    return pack 'NN', 0, Gen::pick(0, 25, 1000, 90000) if $type =~ /^(Position|Length)$/;
    return pack 'C', Gen::rnd(2) if $type eq 'Boolean';
    return pack 'V', hex Gen::pick('a0012345', 'd0000100', '04551234', 'f1234567', 'e0123456') if $type =~ /^(Alt|Lat|Lon)$/;
    return &$list(16, map Gen::noise(16), 0..Gen::rnd(3)) if $type =~ /(Array|Batch)/;
    return mxf_key('060e2b34040101010101010101010100') if $type =~ /^(UL|WeakReference|Label)$/;
    return Gen::noise(32) if $type =~ /^(PackageID|UMID)$/;
    return Gen::noise(16) if $type and not $$info{Format};
    my (undef, undef, $val) = $self->value($table, $id, $info);
    return $val;
}

# File with a primer pack and sets with all tags
sub mxf {
    my $self = shift;
    my $table = table('MXF::Main');
    Image::ExifTool::SetByteOrder('MM');
    my $klv = sub { my ($key, $val) = @_; return $key . pack('CN', 0x84, length $val) . $val };
    my (@sets, @tags, @other);
    foreach my $id (ids($table)) {
        my ($info) = defs($table, $id);
        if ($id =~ /^060e2b34\.0253/) { push @sets, $id }
        elsif ($id =~ /^060e2b34\.01/) { push @tags, $id }
        elsif ($id =~ /^060e2b34\./) { push @other, $id }
    }
    my $n = 0;
    my %local = map { $_ => 0x8000 + $n++ } @tags;
    my $primer = pack('NN', $n, 18) . join '', map pack('n', $local{$_}) . mxf_key($_), @tags;
    my ($uid) = grep { my ($i) = defs($table, $_); $$i{Name} eq 'InstanceUID' } @tags;
    my $data = '';
    my $header = Gen::noise(88);
    foreach my $id (@other) {
        my ($info) = $self->choose($table, $id) or next;
        ++$$self{used}{$info};
        next if $$info{Name} eq 'Primer';
        my ($val) = $$info{SubDirectory} ? $self->content($table, $id) : $self->mxf_value($table, $id, $info);
        $data .= &$klv(mxf_key($id), $val) if defined $val;
    }
    my ($primer_id) = grep { my ($i) = defs($table, $_); $$i{Name} eq 'Primer' } @other;
    my $sets = '';
    my $size = @sets ? int(@tags / @sets) + 1 : 1;
    foreach my $id (@sets) {
        my ($info) = $self->choose($table, $id) or next;
        ++$$self{used}{$info};
        my $set = $uid ? pack('nn', $local{$uid}, 16) . Gen::noise(16) : '';
        foreach my $tag (splice @tags, 0, $size) {
            next if $uid and $tag eq $uid;
            my ($i) = $self->choose($table, $tag) or next;
            ++$$self{used}{$i};
            my $val = $self->mxf_value($table, $tag, $i);
            $set .= pack('nn', $local{$tag}, length $val) . $val if defined $val and length $val < 65000;
        }
        $sets .= &$klv(mxf_key($id), $set);
    }
    my $partition = pack('nnN', 1, 2, 1) . "\0" x 8 . "\0" x 16 . pack('NN', 0, 100000) . "\0" x 16 . "\0" x 4 . Gen::noise(16) . pack('NN', 0, 16);
    return &$klv(mxf_key('060e2b34.0205.0101.0d010201.01020400'), $partition) .
        &$klv(mxf_key($primer_id || '060e2b34.0205.0101.0d010201.01050100'), $primer) . $sets . $data;
}

#------------------------------------------------------------------------------
# Nikon user settings

$builder{'NikonSettings::ProcessNikonSettings'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my ($n, $data) = (0, '');
    foreach my $id (ids($table, qr/^\d+$/)) {
        my ($info) = $self->choose($table, $id) or next;
        ++$$self{used}{$info};
        $data .= Image::ExifTool::Set16u($id) . chr(Gen::rnd(3)) . "\4" . Image::ExifTool::Set32u(some_number($info, 4294967295));
        ++$n;
    }
    return '0100' . Image::ExifTool::Set32u(Gen::pick(1, 2)) . '0100' . Image::ExifTool::Set32u(1 + Gen::rnd(5)) . Gen::pick('0110', '0200', '0301') .
        Image::ExifTool::Set32u($n) . $data;
};

#------------------------------------------------------------------------------
# Microsoft tags in QuickTime files

$builder{'Microsoft::ProcessXtra'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = '';
    foreach my $id (ids($table), 'WM/Other') {
        my ($info) = $self->choose($table, $id);
        ++$$self{used}{$info} if $info;
        $info ||= { };
        my $name = $$info{Name} || $id;
        my $value = sub {
            # (time in units of 100 ns)
            return pack('v', 21) . pack('Q<', Gen::pick(0, 133287572961234567, 116444736000000000)) if $name =~ /Date|Time$|Release/ and Gen::rnd(4);
            return pack('v', 19) . pack('Q<', some_number($info, 4294967295)) if ref $$info{PrintConv} eq 'HASH' and Gen::rnd(4) or !Gen::rnd(4);
            return pack('v', 72) . Gen::noise(16) if $name =~ /ID$/ and Gen::rnd(2);
            return pack('v', 65) . pack('VV', @{Gen::pick([ 3, 5 ], [ 2, 7 ], [ 11, 1 ])}) if !Gen::rnd(12);
            return pack('v', 77) . 'odd' if !Gen::rnd(40);
            return pack('v', 8) . utf16($self->text_for($info, $table), 'v') . "\0\0";
        };
        my $n = Gen::rnd(5) ? 1 : 2 + Gen::rnd(2);
        my $val = pack('N', $n) . join '', map pack('N', 4 + length $_) . $_, map &$value(), 1..$n;
        $data .= pack('NN', 8 + length($id) + length $val, length $id) . $id . $val;
    }
    return $data;
};

#------------------------------------------------------------------------------
# Canon VRD and DR4

# Edit records: version 1, stamp tool and version 2 data, or DR4 data
$builder{'CanonVRD::ProcessEditData'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $rec = '';
    foreach my $id (ids($table, qr/^\d+$/)) {
        my ($data, $info) = $self->content($table, $id);
        $data = '' unless defined $data;
        if ($$info{Size}) { $data = substr($data . "\0" x $$info{Size}, 0, $$info{Size}) }
        elsif (defined $$info{Size}) { $data = Image::ExifTool::Set32u(length $data) . $data }
        $rec .= $data;
    }
    my $end = table_name($table) =~ /Edit4/ ? "\0\0\0\0" : Image::ExifTool::Set32u(12) . Gen::noise(12);
    return Image::ExifTool::Set32u(length $rec) . $rec . $end;
};

$builder{'CanonVRD::ProcessIHL'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = '';
    foreach my $id (ids($table, qr/^\d+$/)) {
        my ($info) = $self->choose($table, $id);
        ++$$self{used}{$_} foreach defs($table, $id);
        my $val = $id == 1 ? $self->small_exif(12) : Gen::noise(30);
        $data .= pack('a36V3', 'IHL Created Optional Item Data', $id, length $val, 4 + length $val) . $val . "\0" x 4;
    }
    return $data;
};

# Directory with entries of 28 bytes
$builder{'CanonVRD::ProcessDR4'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('II');
    my @ids = ids($table, qr/^\d+$/);
    my ($dir, $data, $start) = ('', '', 36 + 28 * @ids);
    my %num = (int32u => 1, string => 2, int32s => 9, double => 13);
    foreach my $id (@ids) {
        my ($info) = $self->choose($table, $id);
        my ($fmt, $val) = (255);
        if ($$info{SubDirectory}) {
            ($val) = $self->content($table, $id);
        } else {
            my $f = $$info{Writable} || Gen::pick(qw(int32u int32s double));
            $f = 'int32u' unless $num{$f};
            (undef, undef, $val) = $self->value($table, $id, { %$info, Writable => $f, Format => $f });
            $fmt = $num{$f};
            $fmt = Gen::pick(1, 8, 33) if $f eq 'int32u' and length $val > 4;
            $fmt = 38 if $f eq 'double' and length $val > 8;
            ++$$self{used}{$info};
        }
        $val = '' unless defined $val;
        $dir .= pack 'V7', $id, $fmt, Gen::rnd(2), Gen::rnd(2), Gen::rnd(2), $start + length $data, length $val;
        $data .= $val;
        $data .= "\0" while length($data) & 3;
        ++$$self{used}{$_} foreach map defs($table, sprintf('0x%x.%d', $id, $_)), 0..2;
    }
    my $header = $self->binary(table('CanonVRD::DR4Header'), 0, { len => 28, sub => { }, info => { } });
    # (it begins with the byte order and version number)
    substr($header, 0, 8) = "IIII\4\0\4\0";
    Image::ExifTool::SetByteOrder($order);
    return $header . pack('V', scalar @ids) . "\0" x 4 . $dir . $data . "\0" x 8;
};

# Trailer or file with one block of each kind
sub vrd {
    my $self = shift;
    local $$self{level} = $$self{level} + 1;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('MM');
    my $table = table('CanonVRD::Main');
    my $data = '';
    foreach my $id (ids($table, qr/^\d+$/)) {
        my ($val) = $self->content($table, $id);
        $data .= pack('NN', $id, length $val) . $val if defined $val;
    }
    $data .= pack('NN', 0xffff00f1, 4) . 'test';
    Image::ExifTool::SetByteOrder($order);
    return "CANON OPTIONAL DATA\0\0\1\0\0" . pack('N', length $data) . $data . "CANON OPTIONAL DATA\0" . pack('N', length $data) . "\0" x 38 . "\xff\xd9";
}

#------------------------------------------------------------------------------
# DJI: protocol buffers

sub varint {
    my $n = shift;
    my $s = '';
    while ($n >= 128) { $s .= chr($n & 0x7f | 0x80); $n >>= 7 }
    return $s . chr $n;
}

# Message with fields that are given by a path like 1-2-3
# Inputs: 0) hash reference: path => [ type, data ]
sub protobuf {
    my $fields = shift;
    my (%sub, $data);
    $data = '';
    foreach my $path (sort { ($a =~ /^(\d+)/)[0] <=> ($b =~ /^(\d+)/)[0] or $a cmp $b } keys %$fields) {
        my ($id, $rest) = $path =~ /^(\d+)(?:-(.*))?$/ or next;
        if (defined $rest) { $sub{$id}{$rest} = $$fields{$path}; next }
        my ($type, $val) = @{$$fields{$path}};
        $data .= varint($id << 3 | $type) . ($type == 2 ? varint(length $val) : '') . $val;
    }
    foreach my $id (sort { $a <=> $b } keys %sub) {
        my $val = protobuf($sub{$id});
        $data .= varint($id << 3 | 2) . varint(length $val) . $val;
    }
    return $data;
}

# Field for a tag
sub protobuf_field {
    my ($self, $table, $id, $info) = @_;
    ++$$self{used}{$info};
    if ($$info{SubDirectory}) {
        my $t = Image::ExifTool::GetTagTable($$info{SubDirectory}{TagTable});
        my %f = map { my ($i) = $self->choose($t, $_); $i ? ($_ => $self->protobuf_field($t, $_, $i)) : () } ids($t, qr/^\d+(-\d+)*$/);
        return [ 2, protobuf(\%f) ];
    }
    my $f = $$info{Format} || '';
    my $n = some_number($info, 100000);
    return [ 5, pack 'f<', Gen::pick(0, 1, -1.5, 45.25, 1e6) ] if $f eq 'float';
    return [ 1, pack 'd<', Gen::pick(0, 1, -1.5, 45.25, 179.999) ] if $f eq 'double';
    return [ 0, varint($n) ] if $f eq 'unsigned' or $f =~ /^int\d+u$/;
    return [ 0, varint(Gen::pick(2 * $n, 2 * $n + 1)) ] if $f eq 'signed';
    return [ 0, varint(Gen::pick($n, 18446744073709551615 - $n)) ] if $f =~ /^int\d+s$/;
    return [ 2, varint(Gen::pick(1, 10, 28)) . varint(Gen::pick(0, 1, 10, 125, 8000)) ] if $f eq 'rational';
    return [ 2, $self->text_for($info, $table) ] if $f eq 'string' or not $f and Gen::rnd(3);
    return [ 0, varint($n) ];
}

# Fields by the name of the protocol, which the IDs begin with
sub protocols {
    my $table = shift;
    my %proto;
    foreach my $id (ids($table, qr/^\w.*_\d+(-\d+)*$/)) { $id =~ /^(.*)_(\d[-\d]*)$/ and push @{$proto{$1}}, [ $2, $id ] }
    return %proto;
}

# (member of the builder: number => number of the protocol)
$builder{'Protobuf::ProcessProtobuf'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my %proto = protocols($table);
    my @names = sort keys %proto or return Gen::noise(20);
    my $n = defined $$self{number} ? $$self{number} : Gen::rnd(scalar @names);
    my $name = $names[$n % @names];
    my %f = ('1-1-1' => [ 2, "$name.proto" ]);
    ++$$self{used}{$_} foreach defs($table, 'Protocol');
    foreach (@{$proto{$name}}) {
        my ($path, $id) = @$_;
        my ($info) = $self->choose($table, $id) or next;
        $f{$path} = $self->protobuf_field($table, $id, $info);
    }
    # (and some that aren't known)
    $f{'3-9-1'} = [ 5, pack 'f<', 2.5 ];
    $f{'3-9-2'} = [ 0, varint(300) ];
    return protobuf(\%f);
};

#------------------------------------------------------------------------------
# more QuickTime formats

# Text in the formats of several dashcams and drones
# Inputs: 0) self, 1) number of the sample
sub text_sample {
    my ($self, $n) = @_;
    my $num = sub { my ($max, $digits) = @_; return sprintf "%.${digits}f", Gen::rnd($max * 1000) / 1000 };
    my $sign = sub { return Gen::pick('+', '-') };
    my @t = (Gen::rnd(24), Gen::rnd(60), Gen::rnd(60), 1 + Gen::rnd(28), 1 + Gen::rnd(12), 15 + Gen::rnd(10));
    my ($h, $m, $s, $day, $month, $year) = map { sprintf '%.2d', $_ } @t;
    my ($ns, $ew) = (Gen::pick('N', 'S'), Gen::pick('E', 'W'));
    my $lat = sprintf '%.2d%.2d.%.4d', Gen::rnd(90), Gen::rnd(60), Gen::rnd(10000);
    my $lon = sprintf '%.3d%.2d.%.4d', Gen::rnd(180), Gen::rnd(60), Gen::rnd(10000);
    my $rmc = "RMC,$h$m$s.00,A,$lat,$ns,$lon,$ew," . &$num(90, 1) . ',' . &$num(360, 2) . ",$day$month$year,,,A*5C";
    my $deg = "\xc2\xb0";
    my $angles = sub { return '(' . join(', ', map { ($_ = &$num(90, 1)) && Gen::pick('', '-') . "$_$deg" } 1..3) . ')' };
    my @samples = (
        sub { "\$GP$rmc\r\n\$GPGGA,$h$m$s.00,$lat,$ns,$lon,$ew,1,08,1.2," . &$num(900, 1) . ",M,,,,*47\r\n" },
        sub { "\$GPRMC,$h$m$s.00,V,,,,,,,$day$month$year,,,N*7C\r\n" },
        sub { "\$G:20$year-$month-$day $h:$m:$s-$ns" . &$num(89, 5) . "-$ew" . &$num(179, 5) . '-S' . Gen::rnd(120) . "\$GS:+100,-20,+3708" },
        sub { "\$BEGINGSENSOR:" . join(':', map { &$sign() . &$num(2, 3) } 1..3) . "\$TIME:" . Gen::rnd(100000) . "\$END" },
        sub { 'F/' . &$num(11, 1) . ', SS ' . (1 + Gen::rnd(4000)) . '.0, ISO ' . 100 * (1 + Gen::rnd(16)) . ', EV ' . Gen::pick('0', '-0.3', '+0.7') .     # (ExifTool dies for a fraction)
            ', GPS (' . &$num(179, 4) . ', ' . &$num(89, 4) . ', ' . Gen::rnd(20) . '), D ' . &$num(900, 2) . 'm, H ' . &$num(120, 2) .
            'm, H.S ' . &$num(20, 2) . 'm/s, V.S ' . Gen::pick('', '-') . &$num(5, 2) . "m/s \n" },
        sub { "A,$day$month$year,$h$m$s.000,$lat,$ns,$lon,$ew," . sprintf('%05.1f', Gen::rnd(100)) . ',' . &$num(900, 1) . 'M,+01.84,-09.80,-00.61;' . "\n" },
        sub { 'gsensori,4,512,-' . Gen::rnd(100) . ',-12,100;GN' . $rmc . ';CAR,0,0,0,0.0,0,0,0,0,0,0,0,0' },
        sub { "HOME($ew: " . &$num(179, 6) . ", $ns: " . &$num(89, 6) . ") 20$year-$month-$day $h:$m:$s\nGPS($ew: " . &$num(179, 6) . ", $ns: " . &$num(89, 6) .
            ', ' . &$num(3000, 2) . "m)\nHDR ISO:" . 100 * (1 + Gen::rnd(16)) . ' SHUTTER:' . (1 + Gen::rnd(4000)) . ' EV:' . Gen::pick('0.0', '-0.7', '1.3') .
            ' F-NUM:' . &$num(11, 1) . "\nF.PRY " . &$angles() . ', G.PRY ' . &$angles() . "\n" },
        sub { 'Lat:' . &$num(89, 6) . ' Lon:-' . &$num(179, 6) . ' Alt:' . &$num(900, 1) . 'm Yaw:' . &$num(180, 1) . ' Pitch:-' . &$num(90, 1) .
            ' Roll:' . &$num(90, 1) . ' GimYaw:' . &$num(180, 1) . ' GimPitch:' . &$num(90, 1) . ' GimRoll:0 ' },
        sub { Gen::pick('Mon', 'Tue') . " 20$year-$month-$day $h:$m:$s" . Gen::pick(' +01:00', '-0500') },
        sub { "\0\0\0\0" . "20$year$month$day$h$m$s" . "\0\0\x29\0" . pack('v', 3) . Gen::noise(36 + 8) . "\$GPRMC,x" },
        sub { my $t = pack 'C*', map { $_ ^ 0xaa } unpack 'C*', "20$year$month$day$h$m$s"; Gen::pick("\0\0\x11\x22\xaa\xaa", "\0\0\xf2\xe1\xf0\xee") . 'TT' . $t . Gen::noise(16) .
            pack('C*', map { $_ ^ 0xaa } unpack 'C*', $ns . '48515873E002197769+0157045') . "\xaa" x 40 . Gen::noise(200) },
        sub { 'Just a text ' . Gen::rnd(1000) },
    );
    return &{$samples[$n % @samples]}();
}


# Records of the sensors of 360Fly cameras (after the 16 bytes of the UUID)
$builder{'QuickTime::Process360Fly'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = defined $$o{head} ? substr($$o{head} . "\0" x 16, 0, 16) : Gen::noise(16);
    foreach my $id ((ids($table, qr/^\d+$/)) x 2, 7) {
        my ($info) = $self->choose($table, $id);
        my $rec = $info && $$info{SubDirectory} ? $self->subdir($info, $table, 0, undef, 32) : Gen::noise(32);
        ++$$self{used}{$info} if $info;
        $rec = substr $rec . "\0" x 32, 0, 32;
        substr($rec, 0, 1) = chr $id;
        # (microseconds)
        substr($rec, 2, 8) = pack 'NN', 0x5a000, Gen::rnd(100000) * 1000;
        $data .= $rec;
    }
    return $data;
};

# QuickTime image file
sub qtif {
    my $self = shift;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('MM');
    my $table = table('QuickTime::ImageFile');
    my $data = $self->atoms($table, { only => [ 'idsc', 'iicc' ] });
    ++$$self{used}{$_} foreach defs($table, 'idat');
    Image::ExifTool::SetByteOrder($order);
    return Gen::rnd(2) ? $data . atom('idat', Gen::noise(100)) : atom('idat', Gen::noise(100)) . $data;
}

1;
