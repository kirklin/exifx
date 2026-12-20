# SPDX-License-Identifier: GPL-3.0-or-later
#
# Metadata made from ExifTool's own tag tables, for synth.pl.
#
# A builder makes the data of a directory with entries for all tags of a table. The values
# fit the formats and lookups of the tags, and sub-directories are built the same way. The
# builder has an ExifTool object with the members that conditions depend on (such as the
# camera model), so that it can check which of several definitions ExifTool will use.

package Build;

use strict;
use warnings;
use Gen;

*Set16u = \&Image::ExifTool::Set16u;
*Set32u = \&Image::ExifTool::Set32u;

# Make a builder
# Options: used => hash reference with the number of times a definition has been used,
#          max => maximum length of binary data
sub new {
    my ($class, %opt) = @_;
    my $self = bless { used => { }, max => 6000, %opt }, $class;
    $$self{et} = Image::ExifTool->new;
    # (some conditions depend on this option)
    $$self{et}->Options(ExtractEmbedded => 3);
    return $self;
}

# Start a new file
# Inputs: 0) self, 1) byte order, 2-N) members of the ExifTool object
sub start {
    my ($self, $order, %member) = @_;
    $$self{level} = 0;
    Gen::set_state($$self{et}, { FILE_TYPE => 'TIFF', TIFF_TYPE => 'TIFF', FileType => 'TIFF', PATH => [ ], %member });
    Image::ExifTool::SetByteOrder($order);
}

# Name of the function that processes a directory, without the common part
# Inputs: 0) table, 1) optional SubDirectory, 2) name of the default function
sub proc_name {
    my ($table, $sub, $default) = @_;
    my $proc = $sub && $$sub{ProcessProc} || $$table{PROCESS_PROC};
    return $default if $default and not $proc;
    $proc ||= \&Image::ExifTool::Exif::ProcessExif;
    my $name = Gen::sub_name($proc);
    $name =~ s/^Image::ExifTool:://;
    return $name;
}

# Definitions for a tag ID
my %defs;
sub defs {
    my ($table, $id) = @_;
    unless ($defs{$table}) {
        my %h;
        push @{$h{$$_[0]}}, $$_[2] foreach grep { ref $$_[2] eq 'HASH' } Gen::tags($table);
        $defs{$table} = \%h;
    }
    return @{$defs{$table}{$id} || []};
}

# Short name of a table, and the name of its module
sub table_name { my $n = $_[0]{TABLE_NAME} || ''; $n =~ s/^Image::ExifTool:://; return $n }
sub module { my $n = table_name(@_); $n =~ s/::.*//; return $n }

# Run something that may fail for some values
sub quiet {
    my $code = shift;
    local $SIG{__WARN__} = sub { };
    my $order = Image::ExifTool::GetByteOrder();
    my $result = eval { &$code() };
    Image::ExifTool::SetByteOrder($order);
    return $result;
}

#------------------------------------------------------------------------------
# which definition will be used?

my %facts;

# Values that the condition of a definition compares something with
sub condition_facts {
    my ($info, $table) = @_;
    return $facts{$info} ||= $$info{Condition} ?
        Gen::facts({ }, module($table), 60, Gen::sources($$info{Condition})) : { };
}

# Test the condition of a definition, without looking at the other definitions for this tag
# Inputs: 0) ExifTool object, 1) definition, 2) reference to value, 3) format, 4) count
my %condition;
sub condition_ok {
    my ($et, $info, $valPt, $fmt, $count) = @_;
    my $cond = $$info{Condition};
    return 1 unless defined $cond;
    # (much faster than evaluating it each time)
    my $code = $condition{$info} ||= eval "package Image::ExifTool; no strict; no warnings;
        sub { my (\$self, \$valPt, \$format, \$count) = \@_; $cond }" || sub { 0 };
    return eval { &$code($et, $valPt, $fmt, $count) };
}

# Find out if ExifTool uses a definition for a value
sub used_for {
    my ($self, $table, $id, $info, $valPt, $fmt, $count) = @_;
    my $et = $$self{et};
    return 0 unless condition_ok($et, $info, $valPt, $fmt, $count);
    my $got = quiet(sub { $et->GetTagInfo($table, $id, $valPt, $fmt, $count) });
    return $got && $got == $info;
}

# Find the format, number and beginning of a value for which ExifTool will use a definition
# Inputs: 0) self, 1) table, 2) tag ID, 3) definition, 4) format, 5) number of values,
#         6) sample of the value
# Returns: list of format, count and beginning of the value; or an empty list
sub key {
    my ($self, $table, $id, $info, $fmt, $count, $sample) = @_;
    my @list = defs($table, $id);
    return ($fmt, $count, undef) if @list < 2 and not $$info{Condition};
    my $facts = condition_facts($info, $table);
    my @val = (undef, grep { length $_ < 200 } @{$$facts{'$val'} || []});
    my @cnt = (undef, counts($table, @list));
    my @fmt = (undef, @{$$facts{'$format'} || []});
    my @found = $self->try_keys($table, $id, $info, $fmt, $count, $sample, \@val, \@cnt, \@fmt);
    if (not @found and @list > 1) {
        # it may be used for the values that a definition before it excludes
        my %seen;
        @val = grep { length $_ < 200 and not $seen{$_}++ } map { @{condition_facts($_, $table)->{'$val'} || []} } @list;
        @found = $self->try_keys($table, $id, $info, $fmt, $count, $sample, [ @val, map Gen::noise(20), 1..5 ], \@cnt, \@fmt);
    }
    return @found;
}

# Numbers of values that the conditions of some definitions compare something with
sub counts {
    my $table = shift;
    my %seen;
    return grep { $_ > 0 and $_ < 20000 and not $seen{$_}++ } map { @{condition_facts($_, $table)->{'$count'} || []} } @_;
}

# Try all combinations of values, counts and formats, but not too many
sub try_keys {
    my ($self, $table, $id, $info, $fmt, $count, $sample, $val, $cnt, $fmts) = @_;
    # (other values don't help if the condition is about the camera model)
    my $cond = $$info{Condition} || '';
    my $n = @$val * @$cnt * @$fmts;
    if ($cond and $cond !~ /\$(\$?val|count|format)/) {
        return () unless condition_ok($$self{et}, $info, $sample ? \$sample : \ '', $fmt, $count);
    }
    my $first = $n > 1 ? Gen::rnd($n) : 0;
    my $max = $n > 300 ? 300 : $n;
    for (my $i = 0; $i < $max; ++$i) {
        my $k = $n > 300 ? Gen::rnd($n) : ($first + $i) % $n;
        my $v = $$val[$k % @$val];
        my $c = $$cnt[int($k / @$val) % @$cnt];
        my $f = $$fmts[int($k / @$val / @$cnt)];
        $f = $fmt unless defined $f and $Image::ExifTool::Exif::formatNumber{$f};
        $c = $count unless defined $c;
        # (what comes after the given bytes may also matter)
        foreach my $more ("\0" x 48, "\1\2\x80" x 16) {
            my $data = defined $v ? $v . $more : $sample;
            next unless $self->used_for($table, $id, $info, \$data, $f, $c);
            $v .= substr $more, 0, 4 if defined $v and $more !~ /^\0/;
            return ($f, $c, $v);
        }
    }
    return ();
}

# A definition will be used: do what ExifTool does with the value, because later conditions
# may depend on it
sub accept {
    my ($self, $info, $dataPt, $fmt) = @_;
    ++$$self{used}{$info};
    return unless $$info{RawConv} or $$info{DataMember};
    my $et = $$self{et};
    quiet(sub {
        my $size = Image::ExifTool::FormatSize($fmt) || 1;
        my $val = Image::ExifTool::ReadValue($dataPt, 0, $fmt, int(length($$dataPt) / $size), length $$dataPt);
        $et->FoundTag($info, $val) if defined $val;
    });
}

#------------------------------------------------------------------------------
# values

# Format that is used in a file for a tag in an IFD
sub stored_format {
    my ($info, $table) = @_;
    foreach (@$info{qw(Writable)}, $$table{WRITABLE}, $$info{Format}) {
        next unless defined $_ and /^([a-z]\w+)/;
        return $1 if $Image::ExifTool::Exif::formatNumber{$1};
    }
    return 'undef' if $$info{Binary};
    my $conv = $$info{PrintConv};
    if (ref $conv eq 'HASH') {
        my @keys = grep !/^(OTHER|BITMASK|Notes|Print\w+|SeparateTable)$/, keys %$conv;
        return pick(qw(int16u int32u)) if not @keys or not grep !/^\d+$/, @keys;
        return 'int16s' unless grep !/^-?\d+$/, @keys;
    }
    return pick(qw(int16u int32u string undef int16s rational64u int8u int32s string rational64s));
}

sub pick { return Gen::pick(@_) }

# Make the value of a tag that isn't a sub-directory
# Inputs: 0) self, 1) table, 2) tag ID, 3) definition, 4) optional length limit
# Returns: format, count, data, format for reading; or an empty list
sub value {
    my ($self, $table, $id, $info, $max) = @_;
    $max = 400 unless defined $max;
    my $stored = stored_format($info, $table);
    my $read = $stored;
    $read = $1 if $$info{Format} and $$info{Format} =~ /^(\w+)/ and Image::ExifTool::FormatSize($1);
    my @known = $self->key($table, $id, $info, $stored, 1, "\0\0\0\1\0\0\0\0");
    my ($val, $n, $data);
    if (@known) {
        ($stored, $n, my $head) = @known;
        $read = $stored unless $$info{Format};
        $data = $head if defined $head;
    }
    my $count = $$info{Count} && $$info{Count} =~ /^\d+$/ && $$info{Count} < 1000 ? $$info{Count} : undef;
    $count = $1 if $$info{Format} and $$info{Format} =~ /\[(\d+)\]/;
    $count = $n if @known and defined $n and $n != 1;
    my $size = Image::ExifTool::FormatSize($read) || 1;
    unless (defined $data) {
        for (my $try = 0; $try < 5 and not defined $data; ++$try) {
            # (a tag may be binary data because it is long)
            my @raw = grep { defined and not ref } Gen::raw_values({ %$info, Format => $read, Count => $count }, $table, 0);
            $val = @raw ? pick(@raw) : Gen::value_of($read);
            if ($read =~ /^(string|utf8|undef|binary)$/) {
                $data = $$info{Binary} && !Gen::rnd(3) ? Gen::noise(20 + Gen::rnd(200)) : $val;
                $data .= "\0" if $read =~ /^(string|utf8)$/ and Gen::rnd(8);
                next unless length $data;
                $data = substr($data . "\0" x $count, 0, $count) if defined $count;
            } else {
                my @v = split ' ', $val;
                next unless @v;
                if (defined $count) {
                    push @v, split ' ', Gen::value_of($read) while @v < $count;
                    splice @v, $count;
                }
                $data = quiet(sub { Image::ExifTool::WriteValue(join(' ', @v), $read) });
            }
        }
        $data = "\0" x $size unless defined $data and length $data;
    }
    $data = substr $data, 0, $max if length $data > $max;
    my $unit = Image::ExifTool::FormatSize($stored) || 1;
    $data .= "\0" x ($unit - length($data) % $unit) if length($data) % $unit;
    return ($stored, length($data) / $unit, $data, $read);
}

# A small JPEG image
sub image {
    my $len = shift;
    $len = 40 + Gen::rnd(200) unless $len;
    return "\xff\xd8\xff\xd9" if $len < 8;
    my $s = "\xff\xd8\xff\xdb\0\x43\0" . "\x10" x 64;
    return substr($s . "\x11" x $len, 0, $len - 2) . "\xff\xd9";
}

#------------------------------------------------------------------------------
# IFD

# Build an IFD with all its values
# Inputs: 0) self, 1) table, 2) position of the IFD relative to the base of its offsets
# Options: fixed => hash reference of entries by ID: [ format, count, data, more data ] or a
#            function that gets the position of the value and returns this
#          want => function that gets an ID and says if this tag should be included
#          gap => number of bytes between the IFD and the first value (default 4: offset of
#            the next IFD)
#          max => maximum number of entries
#          next => function that makes the next IFD, given its position
#          name => name of the directory
#          count => function that makes the entry count (default 2 bytes)
# Returns: data
sub ifd {
    my ($self, $table, $pos, %o) = @_;
    my $et = $$self{et};
    my $fixed = $o{fixed} || { };
    my $want = $o{want};
    my %ids = map { $_ => 1 } keys %$fixed;
    my @ids = grep { /^\d+$/ and $_ <= 0xffff and not $ids{$_} and (not $want or &$want($_)) }
        Image::ExifTool::TagTableKeys($table);
    @ids = sort { $a <=> $b } @ids;
    my $max = $o{max} || 250;
    # (leave out random ones if there are too many)
    splice @ids, Gen::rnd(scalar @ids), 1 while @ids and @ids + keys(%$fixed) > $max;
    @ids = sort { $a <=> $b } @ids, keys %$fixed;
    my $gap = defined $o{gap} ? $o{gap} : 4;
    my $dir = $o{count} ? &{$o{count}}(scalar @ids) : Set16u(scalar @ids);
    my $start = $pos + length($dir) + 12 * @ids + $gap;
    my $data = '';
    local $$self{pair} = { };
    local $$self{level} = $$self{level} + 1;
    local $$et{DIR_NAME} = $o{name} || $$et{DIR_NAME} || '';
    $$et{Compression} = $$et{SubfileType} = '';
    foreach my $id (@ids) {
        $data .= "\0" if ($start + length $data) & 1;
        my $at = $start + length $data;
        # (some offsets are relative to the entry)
        local $$self{entry} = $pos + length $dir;
        my $e = $$fixed{$id};
        $e = &$e($at) if ref $e eq 'CODE';
        $e = $self->entry($table, $id, $at) unless $e;
        my ($fmt, $count, $val, $more) = @$e;
        my $num = $Image::ExifTool::Exif::formatNumber{$fmt} || 7;
        $dir .= Set16u($id) . Set16u($num) . Set32u($count);
        if (length $val <= 4) {
            $dir .= substr("$val\0\0\0\0", 0, 4);
        } else {
            my $based = ref $$table{$id} eq 'HASH' && $$table{$id}{EntryBased} || $o{based};
            $dir .= Set32u($based ? $at - $$self{entry} : $at);
            $data .= $val;
        }
        $data .= $more if defined $more;
    }
    my $next = 0;
    if ($o{next}) {
        $data .= "\0" if ($start + length $data) & 1;
        $next = $start + length $data;
        $data .= &{$o{next}}($next);
    }
    $dir .= substr(Set32u($next) . "\0" x $gap, 0, $gap);
    return $dir . $data;
}

# Make an entry of an IFD
# Inputs: 0) self, 1) table, 2) tag ID, 3) position of the value if it doesn't fit in the entry
# Returns: reference to list of format, count, data, and more data to be placed after it
sub entry {
    my ($self, $table, $id, $at) = @_;
    my $used = $$self{used};
    # try the definitions that have been used least often first
    my @list = map [ $_, ($$used{$_} || 0) / $self->weight($_), Gen::rnd(1000) ], defs($table, $id);
    @list = map $$_[0], sort { $$a[1] <=> $$b[1] or $$a[2] <=> $$b[2] } @list;
    foreach my $info (@list) {
        my $e = $self->entry_for($table, $id, $info, $at);
        return $e if $e;
    }
    # none of the conditions can be true
    my $e = $self->entry_for($table, $id, $list[0], $at, 1) if @list;
    return $e || [ 'int16u', 1, Set16u(0) ];
}

# Make an entry for a definition of a tag. Fails if ExifTool would use another definition,
# unless the last argument is true.
sub entry_for {
    my ($self, $table, $id, $info, $at, $any) = @_;
    my $sub = $$info{SubDirectory};
    if ($sub) {
        # (this is the beginning of an IFD)
        my $sample = Image::ExifTool::GetByteOrder() eq 'MM' ? "\0\x10\0\1\0\3\0\0\0\1\0\1\0\0" : "\x10\0\1\0\3\0\1\0\0\0\1\0\0\0";
        my $pointer = $$info{SubIFD} || ($$sub{Start} || '') =~ /\$val\b/;
        my $fmt = 'undef';
        $fmt = $$info{Writable} && $$info{Writable} eq 'ifd' || !Gen::rnd(4) ? 'ifd' : 'int32u' if $pointer;
        my $default = $pointer ? 1 : 100;
        # (a pointer needs no special value if the condition is true for any)
        my @key = $pointer && $self->used_for($table, $id, $info, \$sample, $fmt, 1) ? ($fmt, 1, undef) :
            $self->key($table, $id, $info, $fmt, $default, $sample);
        return undef unless @key or $any;
        ($fmt, my $count, my $head) = @key if @key;
        return undef if $$self{level} > 5;
        if ($pointer and $fmt =~ /^(int32u|int32s|ifd|int8u|undef)$/ and not defined $head) {
            my $data = $self->pointed($table, $info, $at);
            $self->accept($info, \ '', 'undef');
            return [ $fmt, 4 / Image::ExifTool::FormatSize($fmt), Set32u($at + $$data[0]), $$data[1] ];
        }
        my $size = Image::ExifTool::FormatSize($fmt) || 1;
        # (the length is known if the condition depends on it)
        my $len = $count && ($count != $default || ($$info{Condition} || '') =~ /\$count\b/) ? $count * $size : undef;
        my $data = $self->subdir($info, $table, $at, $head, $len);
        return undef unless defined $data;
        $data .= "\0" x ($size - length($data) % $size) if length($data) % $size;
        $self->accept($info, \ '', 'undef');
        return [ $fmt, length($data) / $size, $data ];
    }
    if (my $other = $$info{OffsetPair}) {
        # offset and length of something else
        my @key = $self->key($table, $id, $info, 'int32u', 1, "\0\0\0\1");
        return undef unless @key or $any;
        my $pair = $$self{pair};
        my $len = $$pair{$id} || 30 + Gen::rnd(300);
        $$pair{$other} = $len;
        my ($val, $more) = $$info{IsOffset} ? ($at, image($len)) : ($len);
        $self->accept($info, \ '', 'undef');
        return [ 'int32u', 1, Set32u($val), $more ];
    }
    if ($$info{Condition} or defs($table, $id) > 1) {
        my @key = $self->key($table, $id, $info, stored_format($info, $table), 1, "\0\0\0\1\0\0\0\0");
        return undef unless @key or $any;
    }
    my ($fmt, $count, $data, $read) = $self->value($table, $id, $info);
    $self->accept($info, \$data, $read);
    return [ $fmt, $count, $data ];
}

# Make a directory that is given by its offset
# Returns: reference to list: distance of the pointer from the given position, data
sub pointed {
    my ($self, $table, $info, $at) = @_;
    my $sub = $$info{SubDirectory};
    # (the directory may start at some distance from where the pointer says)
    my $shift = ($$sub{Start} || '') =~ /^\$val\s*([-+]\s*\d+)$/ ? $1 : 0;
    $shift =~ s/\s//g;
    my $before = $shift > 0 ? $shift : 0;
    my $data = $self->subdir({ %$info, SubDirectory => { %$sub, Start => undef } }, $table, $at + $before);
    $data = '' unless defined $data;
    return [ $before - $shift, "\0" x $before . $data ];
}

#------------------------------------------------------------------------------
# sub-directories

our %builder;    # functions that build the data, by the name of the function that reads it

# Make the data of a sub-directory
# Inputs: 0) self, 1) tag definition, 2) table with this tag, 3) position of the data relative
#         to the base of the offsets, 4) beginning of the data if it is known,
#         5) length if it is known, 6) name of the function that reads directories by default
sub subdir {
    my ($self, $info, $parent, $pos, $head, $len, $default) = @_;
    my $sub = $$info{SubDirectory};
    my $table = $$sub{TagTable} ? Image::ExifTool::GetTagTable($$sub{TagTable}) : $parent;
    return undef unless $table;
    my $proc = proc_name($table, $sub, $default);
    my $old = Image::ExifTool::GetByteOrder();
    my $order = $$sub{ByteOrder} || $old;
    $order = $order =~ /^(Little|II)/i ? 'II' : $order =~ /^(Big|MM)/i ? 'MM' : Gen::rnd(4) ? $old : $old eq 'MM' ? 'II' : 'MM';
    $order = $$self{sub_order} if $$self{sub_order} and $$sub{ByteOrder} and $$sub{ByteOrder} eq 'Unknown';
    my ($start, $base) = place($sub, $pos);
    my $skip = $start - $pos;
    if (not defined $head and ($$sub{Validate} || '') =~ m{^\$val =~ /(.*)/$}) {
        ($head) = Gen::re_samples($1, '', 1);
    }
    my $header = defined $head ? substr($head, 0, $skip) : '';
    $header .= "\0" x ($skip - length $header);
    Image::ExifTool::SetByteOrder($order);
    if ($$sub{OffsetPt}) {
        # a pointer to the directory, relative to its start
        no warnings;
        my $valuePtr = 0;
        my $at = eval $$sub{OffsetPt};
        $header .= "\0" x ($at - length $header) if length $header < $at;
        $header = substr($head, 0, $at) if defined $head;
        $header .= Set32u($at + 4);
        $start = $pos + $at + 4;
    } elsif ($skip >= 8 and $$sub{Base} and $$sub{Base} =~ /^\$start\s*-\s*8$/ and (not defined $head or length $head <= $skip - 8)) {
        # (the base is a TIFF header)
        substr($header, $skip - 8, 8) = $order . Set16u(42) . Set32u(8);
    }
    my $build = $builder{$proc} || \&unknown;
    my %o = (info => $info, sub => $sub, order => $order, len => defined $len ? $len - $skip : undef, header => $header);
    $o{head} = substr($head, $skip) if defined $head and length $head > $skip;
    my $data = &$build($self, $table, $start - $base, \%o);
    Image::ExifTool::SetByteOrder($old);
    return undef unless defined $data;
    return $header . $data;
}

# Get the position of a directory, and the base of its offsets
# Inputs: 0) SubDirectory, 1) position of the value
sub place {
    my ($sub, $valuePtr) = @_;
    my ($dirStart, $dataPos, $val, $base) = (0, 0, 0, 0);
    no warnings;
    my $data = "\0" x 16;
    my $dataPt = \$data;
    my $start = $valuePtr;
    if (defined $$sub{Start}) {
        $start = $$sub{Start} =~ /^\d+$/ ? $valuePtr + $$sub{Start} : eval $$sub{Start};
        $start = $valuePtr unless defined $start and $start =~ /^\d+$/ and $start >= $valuePtr;
    }
    my $shift = $$sub{Base} ? eval $$sub{Base} : 0;
    return ($start, $shift || 0);
}

# Data that isn't understood
sub unknown {
    my ($self, $table, $pos, $o) = @_;
    my $data = Gen::noise(defined $$o{len} && $$o{len} > 0 ? $$o{len} : 60 + Gen::rnd(80));
    substr($data, 0, length $$o{head}) = $$o{head} if defined $$o{head};
    return $data;
}

$builder{'Exif::ProcessExif'} = \&sub_ifd;
$builder{"MakerNotes::$_"} = \&sub_ifd foreach qw(ProcessCanon FixLeicaBase ProcessUnknownOrPreview ProcessUnknown);
$builder{'Nikon::ProcessNikon'} = \&nikon;

# An IFD in a sub-directory
sub sub_ifd {
    my ($self, $table, $pos, $o) = @_;
    my $info = $$o{info};
    my %opt = (max => 250, name => $$info{MakerNotes} ? 'MakerNotes' : $$info{Groups} && $$info{Groups}{1} || $$info{Name});
    $opt{want} = $$self{want}{table_name($table)};
    if (table_name($table) eq 'Exif::Main' and not $opt{want}) {
        # (without other EXIF directories in it)
        $opt{want} = sub { my ($i) = defs($table, shift); return !($i && $$i{SubDirectory}) };
        $opt{max} = 50;
    }
    $opt{max} = 120 if table_name($table) eq 'Kodak::Type8';
    $opt{based} = $$o{sub}{EntryBased};
    if ($$info{MakerNotes}) {
        # distance of the first value from the IFD
        my ($rel, @gap) = quiet(sub { [ Image::ExifTool::MakerNotes::GetMakerNoteOffset($$self{et}) ] }) || (undef, 4);
        ($rel, @gap) = @$rel if ref $rel;
        $opt{gap} = Gen::rnd(4) ? $gap[0] : pick(@gap, 0, 4, 6, 12, 28);
        $opt{gap} = 4 if not defined $opt{gap} or $opt{gap} < 0;
    }
    my $order = '';
    if ($$info{MakerNotes} and proc_name($table, $$o{sub}) eq 'MakerNotes::ProcessUnknown' and defined $$o{head}) {
        # (the start of the directory is found by looking for an IFD)
        $order = $$o{head};
        $order .= $$o{order} if $order =~ /^AOC\0/ and Gen::rnd(3);
        $order .= "\0" if length($order) & 1;
        $order .= "\0" x (2 * Gen::rnd(3)) if not Gen::rnd(3);
    }
    return $order . $self->ifd($table, $pos + length $order, %opt);
}

# Nikon maker notes: the values of two tags are the key for others
sub nikon {
    my ($self, $table, $pos, $o) = @_;
    my $et = $$self{et};
    my $serial = pick('NO= 12345678', '3002345', '', ' ', '6001234', '0', 'abc');
    my $count = pick(0, 1, 77, 5000, 123456, 4294967295);
    local $$et{NikonSerialKey} = quiet(sub { Image::ExifTool::Nikon::SerialKey($et, length $serial ? $serial : 0) });
    local $$et{NikonCountKey} = $count;
    local $$self{want}{'Nikon::Main'} = $$self{want}{'Nikon::Main'};
    my %fixed = (0xa7 => [ 'int32u', 1, Set32u($count) ]);
    $fixed{0x1d} = [ 'string', length($serial) + 1, "$serial\0" ] if length $serial;
    my %opt = (fixed => \%fixed, max => 250, name => 'MakerNotes', want => sub { return $_[0] != 0x1d });
    $opt{gap} = 4;
    return $self->ifd($table, $pos, %opt);
}

# Nikon tags with a format and a count, in videos
$builder{'Nikon::ProcessNikonMOV'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $et = $$self{et};
    my $serial = pick('NO= 12345678', '3002345', '6001234');
    local $$et{NikonSerialKey} = quiet(sub { Image::ExifTool::Nikon::SerialKey($et, $serial) });
    local $$et{NikonCountKey} = 5000;
    my %fixed = (0x110a431 => [ 'string', length($serial) + 1, "$serial\0" ], 0x20000a7 => [ 'int32u', 1, Set32u(5000) ]);
    my $data = '';
    foreach my $id (sort { $a <=> $b } keys %fixed, grep { /^\d+$/ and not $fixed{$_} } map $$_[0], Gen::tags($table)) {
        my $e = $fixed{$id} || $self->entry($table, $id, 0);
        my ($fmt, $count, $val) = @$e;
        my $num = $Image::ExifTool::Exif::formatNumber{$fmt} || 7;
        next if $count > 65535;
        $data .= Set32u($id) . Set16u($num) . Set16u($count) . $val;
    }
    return $data;
};

# Tags of 16 bits with a size
$builder{'Nikon::ProcessNikonAVI'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = '';
    foreach my $id (grep /^\d+$/, map { $$_[1] ? () : $$_[0] } Gen::tags($table)) {
        my ($val) = $self->content($table, $id);
        $data .= Set16u($id) . Set16u(length $val) . $val if defined $val and length $val < 65536;
    }
    return $data;
};

# Settings of the program Nikon Capture
$builder{'NikonCapture::ProcessNikonCapture'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $old = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('II');
    my $data = Gen::noise(22);
    foreach my $id (grep /^\d+$/, map { $$_[1] ? () : $$_[0] } Gen::tags($table)) {
        my ($val, $info) = $self->content($table, $id);
        next unless defined $val;
        # (the size of some values is wrong)
        $data .= Set32u($id) . Gen::noise(14) . Set32u(length($val) + 4 - ($$info{AdjustSize} || 0)) . $val;
    }
    Image::ExifTool::SetByteOrder($old);
    return $data . Gen::noise(4);
};

$builder{'Nikon::ProcessNikonCaptureEditVersions'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my @part = map &{$builder{'NikonCapture::ProcessNikonCapture'}}($self, $table, 0, { }), 1..2;
    return pack('V', scalar @part) . join '', map pack('V/a*', $_), @part;
};

# IFD with its own TIFF header
$builder{'Exif::ProcessTiffIFD'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $header = $$o{order} . Set16u($$o{sub}{Magic} || 42) . Set32u(8);
    return $header . $self->ifd($table, 8, name => $$o{info}{Name}, max => 60,
        want => sub { my ($i) = defs($table, shift); return !($i && $$i{SubDirectory}) });
};

$builder{'MakerNotes::ProcessKodakPatch'} = sub {
    my ($self, $table, $pos, $o) = @_;
    # the entry count has 4 bytes
    my $first = Gen::rnd(2);
    $first = 1 if defined $$o{head} and $$o{head} =~ /^\0.\0\0/s;   # (count in the first two bytes)
    my $count = sub { my $n = Set16u($_[0]); return $$o{order} eq ($first ? 'MM' : 'II') ? "$n\0\0" : "\0\0$n" };
    $count = sub { return Set16u($_[0]) . "\0\0" } if $$o{order} eq 'II' or ($$o{info}{Condition} || '') =~ /x08\\0\.\\0\\0/;
    $count = sub { return Set32u($_[0]) } if $$o{order} eq 'MM' and ($$o{info}{Condition} || '') =~ /\\0\\0\\0\./;
    return $self->ifd($table, $pos, count => $count, name => 'MakerNotes', max => 120);
};

$builder{'MakerNotes::ProcessGE2'} = sub {
    my ($self, $table, $pos, $o) = @_;
    # always 25 entries, and the count is missing
    return $self->ifd($table, $pos, max => 25, name => 'MakerNotes', count => sub { return "\0\0" });
};

$builder{'Kodak::ProcessKodakIFD'} = sub {
    my ($self, $table, $pos, $o) = @_;
    return $$o{order} . $self->ifd($table, $pos + 2, name => $$o{info}{Name});
};

#------------------------------------------------------------------------------
# binary data

$builder{ProcessBinaryData} = \&binary;
$builder{'Canon::ProcessVignettingCorr'} = \&binary;

# Length of the data that contains all tags of a table
sub binary_length {
    my ($self, $table) = @_;
    my $inc = Image::ExifTool::FormatSize($$table{FORMAT} || 'int8u') || 1;
    my $end = 0;
    foreach (Gen::tags($table)) {
        my ($id, $i, $info) = @$_;
        next unless $id =~ /^\d+(\.\d+)?$/ and ref $info eq 'HASH';
        my $size = $inc;
        if (($$info{Format} || '') =~ /^(\w+)(?:\[(\d+)\])?/) {
            $size = (Image::ExifTool::FormatSize($1) || 1) * ($2 || 1);
        }
        my $n = int($id) * $inc + $size;
        $end = $n if $end < $n and $n < $$self{max};
    }
    return $end || 16;
}

# Data for ProcessBinaryData
sub binary {
    my ($self, $table, $pos, $o) = @_;
    my $len = $$o{len};
    unless (defined $len and $len >= 0) {
        $len = $self->binary_length($table);
        # sometimes incomplete, or with something after it
        $len += pick(0, 0, 0, 2, 4, 16);
        $len = int($len * (20 + Gen::rnd(80)) / 100) unless Gen::rnd(9);
        $len += $len & 1;
    }
    my $order = Image::ExifTool::GetByteOrder();
    my $data = Gen::binary_data($table, $len, $order, $$self{et});
    $self->members($table, \$data);
    my $more = '';
    my $inc = Image::ExifTool::FormatSize($$table{FORMAT} || 'int8u') || 1;
    local $$self{level} = $$self{level} + 1;
    foreach (Gen::tags($table)) {
        my ($id, $i, $info, $n) = @$_;
        next unless ref $info eq 'HASH' and $id =~ /^\d+(\.\d+)?$/;
        next unless $$info{SubDirectory} or ($$info{Condition} || '') =~ /\$\$valPt/;
        last if $$self{level} > 6;
        my $at = int($id) * $inc;
        next if $at + 4 > $len;
        unless ($$info{SubDirectory}) {
            # give the value a beginning that the condition accepts
            my (undef, undef, $start) = $self->key($table, $id, $info, 'undef', 4, "\0" x 16);
            substr($data, $at, length $start) = $start if defined $start and $at + length $start <= $len;
            next;
        }
        if ($n > 1 or $$info{Condition}) {
            my $got = quiet(sub { $$self{et}->GetTagInfo($table, $id) });
            next if $got && $got != $info or not $got and Gen::rnd($n);
        }
        my $sub = $$info{SubDirectory};
        if (($$sub{Start} || '') =~ /\$val\b/) {
            # the value is an offset
            my $nested = $self->subdir({ %$info, SubDirectory => { %$sub, Start => undef } }, $table, 0);
            next unless defined $nested;
            my $off = $len + length $more;
            Image::ExifTool::Set32u($off, \$data, $at);
            $more .= $nested;
        } else {
            my $size = $inc;
            $size = (Image::ExifTool::FormatSize($1) || 1) * ($2 || 1) if ($$info{Format} || '') =~ /^(\w+)(?:\[(\d+)\])?/;
            $size = $len - $at if $size > $len - $at or ($$info{Format} || '') =~ /^(undef|string)$/;
            my $nested = $self->subdir($info, $table, 0, undef, $size);
            next unless defined $nested and length $nested;
            $nested = substr $nested, 0, $size if length $nested > $size;
            substr($data, $at, length $nested) = $nested;
        }
        ++$$self{used}{$info};
    }
    # required length
    if (my $v = $$o{sub}{Validate}) {
        Image::ExifTool::Set16u($len, \$data, 0) if $v =~ /Canon::Validate\(.*\$subdirStart,/ and $len >= 2;
        Image::ExifTool::Set16u($len, \$data, 2) if $v =~ /Canon::Validate\(.*\$subdirStart\+2,/ and $len >= 4;
        Image::ExifTool::Set16u($len / 2, \$data, 0) if $v =~ m{\$size/2} and $len >= 2;
    }
    substr($data, 0, length $$o{head}) = $$o{head} if defined $$o{head};
    $self->simulate($table, \$data);
    return $data . $more;
}

# Values that the conditions in a table and in the tables of its subdirectories compare
# something with (see Gen::facts)
my %table_facts;
sub table_facts {
    my $first = shift;
    return $table_facts{$first} if $table_facts{$first};
    my (%done, @src);
    my @todo = ($first);
    while (my $table = shift @todo) {
        next if $done{$table}++;
        foreach (Gen::tags($table)) {
            my $info = $$_[2];
            next unless ref $info eq 'HASH';
            push @src, @$info{qw(Condition Hook RawConv ValueConv PrintConv)};
            my $sub = $$info{SubDirectory} or next;
            push @src, $$sub{Condition};
            my $t = $$sub{TagTable} && Image::ExifTool::GetTagTable($$sub{TagTable}) or next;
            # (EXIF tables don't depend on the model)
            push @todo, $t unless table_name($t) =~ /^(Exif|XMP|IPTC|Photoshop|ICC_Profile)::/ or keys %done > 400;
        }
    }
    return $table_facts{$first} = Gen::facts({ }, module($first), 200, Gen::sources(@src));
}

# Name of the member of the ExifTool object that is set by a tag
sub sets_member {
    my $info = shift;
    return undef unless ref $info eq 'HASH' and $$info{RawConv} and not ref $$info{RawConv};
    return $$info{RawConv} =~ /\$\$self\{(\w+)\}\s*=(?![=~])/ ? $1 : undef;
}

# How often a definition should be used, compared with others for the same tag
sub weight {
    my ($self, $info) = @_;
    my $sub = $$info{SubDirectory} or return 1;
    my $n = versions($info);
    # more often if the conditions in the subdirectory name the camera model of this file
    my $model = $$self{et}{Model};
    my $table = $$sub{TagTable} && Image::ExifTool::GetTagTable($$sub{TagTable});
    return $n unless $table and defined $model and $$table{PROCESS_PROC};
    return $n * (grep({ defined and $_ eq $model } @{table_facts($table)->{Model} || []}) ? 6 : 1);
}

# Number of versions of the firmware (or something similar) for which conditions in the
# subdirectory of a tag are different
my %versions;
sub versions {
    my $info = shift;
    my $sub = $$info{SubDirectory} or return 1;
    my $table = $$sub{TagTable} && Image::ExifTool::GetTagTable($$sub{TagTable}) or return 1;
    unless ($versions{$table}) {
        $versions{$table} = 1;
        my @names = grep defined, map { sets_member($$_[2]) } Gen::tags($table);
        my $facts = @names ? table_facts($table) : { };
        foreach (@names) {
            my $n = @{$$facts{"<$_"} || []};
            $versions{$table} = $n if $versions{$table} < $n;
        }
    }
    return $versions{$table};
}

# Give the tags that set a member of the ExifTool object values that conditions compare it with
sub members {
    my ($self, $table, $dataPt) = @_;
    my $facts = table_facts($table);
    my $inc = Image::ExifTool::FormatSize($$table{FORMAT} || 'int8u') || 1;
    my $n = 0;
    foreach (Gen::tags($table)) {
        my ($id, $i, $info, $num) = @$_;
        my $name = sets_member($info) or next;
        next unless $id =~ /^\d+(\.\d+)?$/;
        my @values = grep defined, @{$$facts{$name} || []} or next;
        next if $num > 1 or int($id) * $inc >= length $$dataPt;
        my $val = pick(@values);
        if (my $list = $$facts{"<$name"}) {
            # (all of them in turn)
            my @list = sort @$list;
            $val = $list[$$self{turn}{$table}{$name}++ % @list];
        } elsif (!Gen::rnd(10)) {
            next;
        }
        my ($fmt, $count) = Gen::format_of($info, $table);
        Gen::write_value($val, $fmt, $count, $dataPt, int($id) * $inc);
        ++$n;
    }
    $self->simulate($table, $dataPt) if $n;
}

# Find out which members of the ExifTool object are set by the data
my %sets_member;
sub simulate {
    my ($self, $table, $dataPt) = @_;
    unless (defined $sets_member{$table}) {
        $sets_member{$table} = grep { ref $$_[2] eq 'HASH' and ($$_[2]{DataMember} or ($$_[2]{RawConv} || '') =~ /\$\$self/) } Gen::tags($table);
    }
    return unless $sets_member{$table};
    my %dir = (DataPt => $dataPt, DataPos => 0, DataLen => length $$dataPt, DirStart => 0, DirLen => length $$dataPt, Base => 0, DirName => 'Test');
    quiet(sub { $$self{et}->ProcessBinaryData(\%dir, $table) });
}

$builder{'Sony::ProcessEnciphered'} = sub {
    my ($self, $table, $pos, $o) = @_;
    # (the condition refers to the enciphered bytes)
    my $head = delete $$o{head};
    my $data = $self->binary($table, $pos, $o);
    Image::ExifTool::Sony::Decipher(\$data, 1);
    substr($data, 0, length $head) = $head if defined $head;
    return $data;
};

$builder{'Nikon::ProcessNikonCaptureOffsets'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my @ids = grep /^\d+$/, map $$_[0], Gen::tags($table);
    my $data = Set16u(1 + @ids);
    foreach my $id (@ids, 9) {
        $data .= Set32u($id) . Set32u(Gen::rnd(100000)) . Set32u(Gen::rnd(3));
        ++$$self{used}{$_} foreach defs($table, $id);
    }
    return $data;
};

$builder{'Nikon::ProcessNikonEncrypted'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $et = $$self{et};
    my $sub = $$o{sub};
    my $start = $$sub{DecryptStart} || 0;
    my $skip = defined $$sub{DirOffset} ? $$sub{DirOffset} + $start : 0;
    my $head = delete $$o{head};
    my $len = $$o{len};
    $$o{len} = $len - $skip if defined $len;
    my $data;
    if (my $at = $$table{VARS} && $$table{VARS}{NIKON_OFFSETS}) {
        $data = $self->nikon_offsets($table, $at);
    } else {
        $data = Gen::noise($skip) . $self->binary($table, $pos, $o);
    }
    substr($data, 0, length $head) = $head if defined $head;
    my ($serial, $count) = @$et{qw(NikonSerialKey NikonCountKey)};
    if (defined $serial and defined $count and $serial =~ /^\d+$/ and $count =~ /^\d+$/ and length $data > $start) {
        $data = Image::ExifTool::Nikon::Decrypt(\$data, $start, length($data) - $start, $serial, $count);
    }
    return $data;
};

# Data with a table of offsets to other tables
sub nikon_offsets {
    my ($self, $table, $at) = @_;
    my @subs = grep { ref $$_[2] eq 'HASH' and $$_[2]{SubDirectory} and $$_[0] > $at } Gen::tags($table);
    my $last = $at;
    $last < $$_[0] and $last = $$_[0] foreach @subs;
    my $n = int(($last - $at) / 4);
    my $data = Gen::binary_data($table, $at + 4 + 4 * $n + 8, Image::ExifTool::GetByteOrder(), $$self{et});
    $self->members($table, \$data);
    Image::ExifTool::Set32u($n, \$data, $at);
    Image::ExifTool::Set32u(0, \$data, $at + 4 * $_) foreach 1..$n;
    my %done;
    foreach (@subs) {
        my ($id, $i, $info, $num) = @$_;
        next if $done{$id};
        if ($num > 1 or $$info{Condition}) {
            my $got = quiet(sub { $$self{et}->GetTagInfo($table, $id) });
            next if $got && $got != $info or not $got and Gen::rnd($num);
        }
        $done{$id} = 1;
        my $nested = $self->subdir($info, $table, 0);
        next unless defined $nested;
        Image::ExifTool::Set32u(length $data, \$data, $id);
        ++$$self{used}{$info};
        $data .= $nested;
    }
    return $data;
}

#------------------------------------------------------------------------------
# sequential data

$builder{'Canon::ProcessSerialData'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $et = $$self{et};
    # numbers which are used for the length of other values
    my %is_count;
    foreach (Gen::tags($table)) {
        my $f = ref $$_[2] eq 'HASH' && $$_[2]{Format} or next;
        $is_count{$1} = 1 while $f =~ /\$val\{(\d+)\}/g;
    }
    my ($data, %val) = ('');
    my $size = 400;
    for (my $i = 0; $$table{$i}; ++$i) {
        my $info = quiet(sub { $et->Options(Unknown => 1); my $r = $et->GetTagInfo($table, $i); $et->Options(Unknown => 0); $r }) or last;
        my ($fmt, $count) = ($$info{Format} || $$table{FORMAT} || 'int8u', 1);
        if ($fmt =~ /(.*)\[(.*)\]/) {
            no warnings;
            ($fmt, my $expr) = ($1, $2);
            $count = eval $expr;
            $count = 0 unless defined $count and $count =~ /^\d+/ and $count < 2000;
            $count = int $count;
        } elsif ($fmt eq 'string') {
            $count = 20;
        }
        my $unit = Image::ExifTool::FormatSize($fmt) || 1;
        my $val;
        if ($is_count{$i}) {
            $val = pick(1, 2, 5, 9, 11, 45, 61);
            $val = $1 if Gen::rnd(2) and $$info{Name} =~ /Valid|Primary/ and defined $val{$i-1} and $val{$i-1} =~ /^(\d+)$/;
        } else {
            my @v = grep { defined and not ref } Gen::raw_values($info, $table, 0);
            my $r = @v ? pick(@v) : 0;
            $val = join ' ', $r, map Gen::value_of($fmt), 2..$count;
        }
        my $d = quiet(sub { Image::ExifTool::WriteValue($val, $fmt, $count) });
        $d = '' unless defined $d;
        my $len = $unit * $count;
        $d = substr($d . "\0" x $len, 0, $len);
        $data .= $d;
        $val{$i} = Image::ExifTool::ReadValue(\$d, 0, $fmt, $count, length $d) if $count;
        ++$$self{used}{$info};
    }
    # the first value may be the length of all
    my $v = $$o{sub}{Validate} || '';
    Image::ExifTool::Set16u(length $data, \$data, 0) if $v =~ /Canon::Validate(AFInfo)?\(/ and defs($table, 0) and (defs($table, 0))[0]{Name} =~ /Size/;
    return $data;
};

$builder{'CanonCustom::ProcessCanonCustom'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = '';
    foreach (Gen::tags($table)) {
        my ($id, $i, $info) = @$_;
        next unless $id =~ /^\d+$/ and $id < 256;
        my @v = grep { defined and /^\d+$/ and $_ < 256 } Gen::raw_values({ %$info, Format => 'int8u' }, $table, 0);
        $data .= Set16u($id << 8 | (@v ? pick(@v) : 0));
        ++$$self{used}{$info};
    }
    $data .= Set16u(0x7f << 8 | 3);     # (not known)
    return Set16u(2 + length $data) . $data;
};

$builder{'CanonCustom::ProcessCanonCustom2'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my %group;
    foreach my $id (grep /^\d+$/, map $$_[0], Gen::tags($table)) { $group{$id >> 8}{$id} = 1 }
    my ($data, $n) = ('', 0);
    foreach my $g (sort { $a <=> $b } keys %group) {
        my ($rec, $count) = ('', 0);
        foreach my $id (sort { $a <=> $b } keys %{$group{$g}}) {
            my @list = defs($table, $id);
            my $info = @list > 1 ? pick(@list) : $list[0];
            my ($f, $num, $head) = $self->key($table, $id, $info, 'int32s', $$info{Count} || 1, "\0\0\0\0") or next;
            my @v = grep { defined and /^[-\d ]+$/ } Gen::raw_values({ %$info, Format => 'int32s', Count => $num }, $table, 0);
            my @n = split ' ', @v ? pick(@v) : 0;
            push @n, Gen::rnd(5) while @n < $num;
            $rec .= Set32u($id) . Set32u($num) . join '', map { Set32u($_ & 0xffffffff) } @n[0..$num-1];
            ++$count;
            ++$$self{used}{$info};
        }
        $data .= Set32u($g) . Set32u(8 + length $rec) . Set32u($count) . $rec;
        ++$n;
    }
    return Set16u(8 + length $data) . "\0\0" . Set32u($n) . $data;
};

$builder{'Canon::ProcessFilters'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my ($n, $data) = (0, '');
    foreach my $f (1..3) {
        my ($rec, $count) = ('', 0);
        foreach (Gen::tags($table)) {
            my ($id, $i, $info) = @$_;
            next unless $id =~ /^\d+$/ and int($id / 256) == $f or Gen::rnd(4) == 0;
            my @v = grep { defined and /^-?\d+$/ } Gen::raw_values({ %$info, Format => 'int32s' }, $table, 0);
            my @n = map { @v ? pick(@v) : 1 } 1 .. (Gen::rnd(4) ? 1 : 3);
            $rec .= Set32u($id) . Set32u(scalar @n) . join '', map { Set32u($_ & 0xffffffff) } @n;
            ++$count;
            ++$$self{used}{$info};
        }
        $data .= Set32u($f) . Set32u(8 + length $rec) . Set32u($count) . $rec;
        ++$n;
    }
    return Set32u(8 + length $data) . Set32u($n) . $data;
};

$builder{'PrintIM::ProcessPrintIM'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my @ids = grep /^\d+$/, map $$_[0], Gen::tags($table);
    my $data = "PrintIM\0" . pick('0100', '0250', '0300') . "\0\0" . Set16u(@ids + 1);
    $data .= Set16u($_) . Set32u(Gen::rnd(20)) foreach @ids, 0x7000;
    return $data;
};

$builder{'FujiFilm::ProcessFaceRec'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $n = 1 + Gen::rnd(8);
    my ($dir, $data, $start) = ('', '', 8 * ($n + 1));
    foreach my $i (1..$n) {
        my ($name, $date) = (pick('Ann', 'Bob Smith', 'X'), pick('19700102', '20101224'));
        my $at = $start + length $data;
        my $rec = "\0" x 62;
        Image::ExifTool::Set32u(length $name, \$rec, 30);
        Image::ExifTool::Set32u($at + 62, \$rec, 34);
        Image::ExifTool::Set32u(length $date, \$rec, 54);
        Image::ExifTool::Set32u($at + 62 + length $name, \$rec, 58);
        substr($rec, 46, 1) = chr pick(0, 1, 2, 4, 8, 3);
        $dir .= Set32u($at) . Set32u(length $rec);
        $data .= $rec . $name . $date;
    }
    return $dir . "\0" x 8 . $data;
};

$builder{'PhaseOne::ProcessPhaseOne'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $entry = $$table{VARS}{ENTRY_SIZE};
    my $order = $entry == 16 && defined $$o{head} ? substr($$o{head}, 0, 2) : pick('II', 'MM');
    Image::ExifTool::SetByteOrder($order);
    my $header = $entry == 16 ? defined $$o{head} ? substr($$o{head}, 0, 8) : $order eq 'II' ? 'IIIITwaR' : 'MMMMRawT'
                              : $order x 2 . Set32u(1);
    my @ids = grep /^\d+$/, map { $$_[1] ? () : $$_[0] } Gen::tags($table);
    my ($dir, $data) = ('', '');
    my $start = 12 + 8 + $entry * @ids;
    foreach my $id (@ids) {
        my $info = pick(defs($table, $id));
        my $at = $start + length $data;
        my ($fmt, $val);
        if ($$info{SubDirectory}) {
            ($fmt, $val) = ('undef', $self->subdir($info, $table, 0));
            $val = "\0" x 8 unless defined $val;
        } else {
            ($fmt, my $n, $val) = $self->value($table, $id, $info, 200);
        }
        ++$$self{used}{$info};
        my $size = length $val;
        # (the format number is the size of the format)
        my %num = (string => 1, int16s => 2, int32s => 4);
        my $num = $num{$fmt} || ($size == 4 ? 4 : 1);
        $dir .= Set32u($id);
        $dir .= Set32u($num) if $entry == 16;
        $dir .= Set32u($size);
        if ($size > 4) {
            $dir .= Set32u($at);
            $data .= $val;
            $data .= "\0" while length($data) & 3;
        } else {
            $dir .= substr "$val\0\0\0\0", 0, 4;
        }
    }
    return $header . Set32u(12) . Set32u(scalar @ids) . "\0\0\0\0" . $dir . $data;
};

$builder{'Sony::ProcessMoreInfo'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my @list = grep { $$_[0] =~ /^\d+$/ and ref $$_[2] eq 'HASH' } Gen::tags($table);
    my %one = map { $$_[0] => $$_[2] } @list;
    foreach my $id (keys %one) {
        my $got = quiet(sub { $$self{et}->GetTagInfo($table, $id, \ ("\0" x 100), undef, undef) });
        $one{$id} = $got if $got;
    }
    my @ids = sort { $a <=> $b } keys %one;
    my ($dir, $data, $start) = ('', '', 4 + 4 * @ids);
    foreach my $id (@ids) {
        my $info = $one{$id};
        my $val = $$info{SubDirectory} ? $self->subdir($info, $table, 0) : ($self->value($table, $id, $info))[2];
        $val = '' unless defined $val;
        $dir .= Set16u($id) . Set16u($start + length $data);
        $data .= $val;
        ++$$self{used}{$info};
    }
    return Set16u(scalar @ids) . Set16u($start + length $data) . $dir . $data;
};

$builder{'Sony::ProcessSonyPIC'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $text = join ' ', map { "$_" . pick('12', 'abc', '3.5') } grep /:$/, map $$_[0], Gen::tags($table);
    my $data = (defined $$o{head} ? substr($$o{head}, 0, 12) : "SONY PIC\0");
    $data .= "\0" x (12 - length $data);
    if (Gen::rnd(2)) {
        my $sony = Image::ExifTool::GetTagTable('Image::ExifTool::Sony::Main');
        $data .= $self->ifd($sony, $pos + 12, max => 12, name => 'MakerNotes', want => sub { return $_[0] > 0xb000 });
    } else {
        $data .= "\0" x 60;
    }
    return $data . "BarCode:123 $text and some more text to make it long enough\0\0AFLOG 1 2 3 4 5 6 7 8 9 10 11 12 13 14\0";
};

#------------------------------------------------------------------------------
# text

# Values of all tags in a table as text
# Inputs: 0) self, 1) table, 2) function that makes the text for an ID and a value,
#         3) pattern for the IDs
sub text_tags {
    my ($self, $table, $make, $ids) = @_;
    my @out;
    foreach (Gen::tags($table)) {
        my ($id, $i, $info, $n) = @$_;
        next if $ids and $id !~ $ids or $n > 1 and Gen::rnd($n) or ref $info ne 'HASH';
        my @v = grep { defined and not ref and /^[\x20-\x7e]+$/ } Gen::raw_values($info, $table, 0);
        push @out, &$make($id, @v ? pick(@v) : '12', $info);
        ++$$self{used}{$info};
    }
    return @out;
}

$builder{'HP::ProcessHP'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = defined $$o{head} ? $$o{head} : '610 ';
    $data .= join '', $self->text_tags($table, sub { my ($id, $v) = @_; $id =~ s/\\.*|\W+$//; return $id eq 'PreviewImage' ? '' : "$id: $v\0\n" });
    return $data . "\0\0" . ($$table{PreviewImage} ? image() : '');
};

$builder{'JVC::ProcessJVCText'} = sub {
    my ($self, $table, $pos, $o) = @_;
    return 'VER:0100' . join '', $self->text_tags($table, sub { my ($id, $v) = @_; return $id eq 'VER' ? '' : "$id:" . substr("$v   ", 0, 4) });
};

$builder{'Ricoh::ProcessRicohText'} = sub {
    my ($self, $table, $pos, $o) = @_;
    return "\0\0" unless Gen::rnd(10);
    my $first = pick('Rv0103;', 'Rev0210;', 'Rv1000;');
    return $first . join '', $self->text_tags($table, sub { my ($id, $v) = @_; $v = uc $v; $v =~ s/[^0-9A-F]//g; return $id =~ /^Rv|^Rev/ ? '' : "$id" . ($v || '0A') . ';' }, qr/^[A-Z][a-z]{1,2}$/);
};

$builder{'APP12::ProcessAPP12'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $eol = pick("\r\n", ' ', "\n");
    return (defined $$o{head} ? $$o{head} : '[picture info]') . $eol . '[Camera Info]' . $eol .
        join($eol, $self->text_tags($table, sub { my ($id, $v) = @_; return "$id=$v" }), 'NewTag=12', '[Diag]', 'x1=a b c') . "$eol\0";
};

$builder{'DJI::ProcessDJIInfo'} = sub {
    my ($self, $table, $pos, $o) = @_;
    return join '', '[ae_dbg_info:' . pick('1 2 3', "ab\x01c") . ']', $self->text_tags($table, sub { my ($id, $v) = @_; return $id eq 'ae_dbg_info' ? '' : "[$id:$v]" }), '[hyperlapse_debug_info:1]';
};

$builder{'DJI::ProcessSettings'} = sub {
    my ($self, $table, $pos, $o) = @_;
    return join ';', $self->text_tags($table, sub { my ($id, $v) = @_; return "$id=$v" }), 'other_setting=5';
};

$builder{'Kodak::ProcessKodakText'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $eol = pick("\r\n", "\n", "\r");
    return join($eol, 'Kodak text', $self->text_tags($table, sub { my ($id, $v) = @_; return $id =~ /^_/ ? '' : "$id: $v" }), 'Another Tag: 5', 'and something else') . "\0";
};

$builder{'FLIR::ProcessFLIRText'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $n = 0;
    return "\0" x 12 . "# Generated at 2015-03-05 13:01:02.123\n" .
        join '', map { ++$n; qq(.$n.label unicode "Label \\00e9 $n"\n.$n.value text "value $n"\n.$n.param text "p$n"\n) } 1..4;
};

#------------------------------------------------------------------------------
# files

# TIFF structure
# Inputs: 0) self, 1) function that builds IFD0, given its position, 2) optional magic number,
#         3) more header data
sub tiff {
    my ($self, $ifd0, $magic, $more) = @_;
    $more = '' unless defined $more;
    my $order = Image::ExifTool::GetByteOrder();
    my $pos = 8 + length $more;
    return $order . (defined $magic ? $magic : Set16u(42)) . Set32u($pos) . $more . &$ifd0($pos);
}

# JPEG file
# Inputs: list of segments: [ marker, data ]
sub jpeg {
    my $s = "\xff\xd8";
    foreach (@_) {
        my ($marker, $data) = @$_;
        return undef if length $data > 65533;
        $s .= pack('CCn', 0xff, $marker, 2 + length $data) . $data;
    }
    $s .= pack('CCn', 0xff, 0xdb, 67) . "\0" . pack('C*', map { 1 + $_ % 50 } 0..63);
    $s .= "\xff\xc0" . pack('nCnnC', 17, 8, 48, 64, 3) . "\x01\x22\x00\x02\x11\x00\x03\x11\x00";
    $s .= "\xff\xda" . pack('nC', 12, 3) . "\x01\x00\x02\x11\x03\x11\x00\x3f\x00" . "\x12\x34\x56" . "\xff\xd9";
    return $s;
}

1;
