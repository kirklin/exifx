# SPDX-License-Identifier: GPL-3.0-or-later
#
# Tests for writing every writable tag: which files can be used, and which values.

package Tags;

use strict;
use warnings;
use B ();
use Gen;

our @all;           # all writable tags, each a hash with table, info, group...
my (%found, %tables, %value, %size);
our %notes;         # files for each kind of maker notes
my $et;

#------------------------------------------------------------------------------
# writable tags

# Get all writable tags. (The rules are those of BuildTagLookup.pm.)
sub find_tags {
    $et = Image::ExifTool->new;
    my @tables = map Image::ExifTool::GetTagTable($_), sort keys %Image::ExifTool::allTables;
    foreach my $table (@tables) {
        my $proc = $$table{WRITE_PROC} or next;
        no strict 'refs';
        unless (ref $proc) { my $module = $proc; $module =~ s/::\w+$// and eval "require $module" }
        &$proc();       # (this loads the code for writing, which can add tags)
        Image::ExifTool::XMP::AddFlattenedTags($table) if $$table{GROUPS} and $$table{GROUPS}{0} eq 'XMP';
    }
    foreach my $table (@tables) {
        next unless $$table{WRITE_PROC};
        (my $name = $$table{TABLE_NAME}) =~ s/^Image::ExifTool:://;
        foreach (Gen::tags($table)) {
            my ($id, $index, $info) = @$_;
            my $w = $$info{Writable};
            $w = $$table{WRITABLE} unless defined $w or $$info{SubDirectory};
            next unless $w;
            my @g = $et->GetGroup($info);
            my $group = $$info{WriteGroup} || $$table{WRITE_GROUP} || '';
            # (only EXIF tags are written to other groups than they are read from)
            $group = $g[1] unless $g[0] eq 'EXIF' and $group and $group ne 'All';
            $group = 'Track1' if $group eq 'Track#';
            # (these directories are only made if the group isn't given)
            $group = 'MIE' if $group =~ /^MIE-(GPS|UTM)$/;
            my ($format, $count) = Gen::format_of($info, $table);
            push @all, {
                table => $table, name => $name, info => $info, id => $id, index => $index, g0 => $g[0], g1 => $g[1],
                    group => $group,
                tag => $$info{Name}, writable => $w, format => $format, count => $count,
            };
        }
    }
}

# Find out which tags are in which files
# Inputs: list of files
sub scan {
    my $et = Image::ExifTool->new;
    $et->Options(Duplicates => 1, Unknown => 1, RequestAll => 1);
    local $SIG{__WARN__} = sub { };
    foreach my $file (sort { -s $a <=> -s $b or $a cmp $b } @_) {
        next unless Image::ExifTool::CanWrite($file);
        push @{$notes{$1}}, $file if $file =~ m{^extra/(\w+)/};
        $size{$file} = -s $file;
        $et->ImageInfo($file);
        next if $$et{VALUE}{Error};
        my %seen;
        foreach my $key (sort keys %{$$et{TAG_INFO}}) {
            my $info = $$et{TAG_INFO}{$key};
            my $table = $$info{Table} or next;
            push @{$tables{$$table{TABLE_NAME}}}, $file unless $seen{$table}++;
            push @{$found{$info}}, $file unless $seen{$info}++;
            my $val = $et->GetValue($key);
            $value{$info}{$file} = $val if defined $val and not ref $val;
        }
    }
}

#------------------------------------------------------------------------------
# files

# Files where tags of a group can be created: by table, by family 1 or by family 0 group.
# The second one usually has some of the tags already.
my %create = (
    EXIF => [ 'images/Writer.jpg', 'src/exif.tif' ],
    GPS => [ 'images/Writer.jpg', 'src/gps.jpg' ],
    IFD1 => [ 'src/exif.jpg', 'images/Writer.jpg' ],
    SubIFD => [ 'src/subifd.tif' ], SubIFD1 => [ 'src/subifd.tif' ], SubIFD2 => [ 'src/subifd.tif' ],
    IPTC => [ 'images/Writer.jpg', 'src/iptc.jpg' ],
    Photoshop => [ 'src/photoshop.jpg', 'images/Writer.jpg' ],
    JFIF => [ 'images/Writer.jpg', 'src/rich.jpg' ],
    Ducky => [ 'images/Writer.jpg', 'src/rich.jpg' ],
    PNG => [ 'src/min.png', 'src/rich.png' ],
    PDF => [ 'src/min.pdf', 'src/rich.pdf' ],
    PostScript => [ 'src/min.ps', 'src/rich.eps' ],
    MIE => [ 'src/rich.mie', 'images/Writer.jpg' ],
    ItemList => [ 'src/min.mp4', 'src/rich.m4a' ],
    UserData => [ 'src/min.mp4', 'src/rich.mov' ],
    Keys => [ 'src/min.mp4', 'src/rich.mov' ],
    AudioKeys => [ 'src/min.m4a' ], VideoKeys => [ 'src/min.mp4' ],
    Microsoft => [ 'src/min.mp4', 'src/rich.mp4' ],
    'CanonVRD::Ver2' => [ 'images/CanonVRD.vrd' ],
    'Kodak::Meta' => [ 'images/Kodak.jpg' ],
);

# Files for a tag
# Returns: list of [ file, 1 if it has the tag, 0 if it can be created, -1 if probably not ]
sub files_for {
    my $t = shift;
    my $info = $$t{info};
    my @have = grep { usable($t, $_) } @{$found{$info} || []};
    if ($$t{g0} eq 'XMP') {
        (my $ns = lc $$t{g1}) =~ s/^xmp-//;
        my $own = "src/xmp-$ns.xmp";
        return ([ 'images/Writer.jpg', 0 ], -e $own ? [ $own, $value{$info}{$own} ? 1 : 0 ] : ());
    }
    my $list = $create{$$t{name}} || $create{$$t{group}} || ($$t{g0} ne 'MakerNotes' && $create{$$t{g0}});
    if ($list) {
        my %has = map { $_ => 1 } @have;
        my @out = map [ $_, $has{$_} ? 1 : 0 ], grep { -e } @$list;
        # another one that contains it
        push @out, [ $have[0], 1 ] if @have and not grep { $$_[1] } @out;
        return @out;
    }
    # the smallest file, and one of another type
    my @out = map [ $_, 1 ], @have ? $have[0] : ();
    my ($other) = grep { ext($_) ne ext($have[0]) } @have;
    $other = $have[1] unless $other;
    push @out, [ $other, 1 ] if $other;
    return @out if @out;
    my @table = grep { usable($t, $_) } @{$tables{$$t{table}{TABLE_NAME}} || []};
    return @table ? [ $table[0], -1 ] : ();
}

# (files that take too long, or where writing isn't possible)
sub usable {
    my ($t, $file) = @_;
    return 0 if $size{$file} > 60000;
    return 0 if $file =~ /\.(3fr|arq|cr3|crm)$/i and $$t{g0} eq 'EXIF';
    return 1;
}

sub ext { my $file = shift; return $file =~ /\.(\w+)$/ ? lc $1 : '' }

#------------------------------------------------------------------------------
# values

# Convert a raw value as it is done for reading
sub printed {
    my ($info, $raw, $type) = @_;
    local $SIG{__WARN__} = sub { };
    $$et{VALUE} = { Tag => $raw };
    $$et{TAG_INFO} = { Tag => $info };
    $$et{TAG_EXTRA} = { };
    $$et{WARNED_FALSE} = $$et{WARNED_ONCE} = { };
    my $val = eval { $et->GetValue('Tag', $type || 'PrintConv') };
    return undef if not defined $val or ref $val eq 'SCALAR' or ref $val eq 'HASH';
    if (ref $val eq 'ARRAY') {
        return undef if grep { ref or not defined } @$val;
        $val = join ', ', @$val;
    }
    return length $val > 1000 ? undef : $val;
}

# Something that is the same for tags with the same conversions
sub conversion {
    my $conv = shift;
    return '' unless defined $conv;
    return $conv unless ref $conv;
    if (ref $conv eq 'HASH') { return join ' ', 'HASH', map { $$conv{$_} ? conversion_key($_, $$conv{$_})
        : () } qw(OTHER BITMASK) }
    return 'ARRAY ' . join ' ', map conversion($_), @$conv if ref $conv eq 'ARRAY';
    return conversion_key('', $conv);
}

sub conversion_key {
    my ($key, $value) = @_;
    return $key unless ref $value eq 'CODE';
    my $code = B::svref_2object($value);
    my $start = $code->START;
    my $line = $start->can('line') ? $start->line : 0;
    return "$key " . Gen::sub_name($value) . ' ' . $code->FILE . " $line";
}

my @string = (
    'abc', 'A longer text with numbers 12345 and "quotes"',
        "Zo\xc3\xab & <b>'s</b> \xe6\x97\xa5\xe6\x9c\xac \xf0\x9f\x98\x80", ' x ', "line 1\nline 2",
    "\xe9\xff", 'x' x 300, '0', '-1', '12:34', "a\tb", "tr\xc3\xa8s ", '1,2;3|4', '$x @y %d \\n',
);
my @date = (
    '2024:02:29 12:34:56', '2024:02:29 12:34:56.789', '2024:02:29 12:34:56-05:00', '2024:02:29 12:34:56.5Z',
        '2024:02:29', '2024-02-29T12:34:56+0530',
    '12:34:56', '20240229123456', '2024:02', '2024', '1960:01:01 00:00:00', '0000:00:00 00:00:00',
        '2024:13:45 25:61:61', '2024:02:29 12:34',
    'Feb 29, 2024', '2050:12:31 23:59:59+14:00', 'x', '    :  :     :  :  ',
);
my @shift = ([ '+', '1:2:3 4:5:6' ], [ '-', '1' ], [ '+', '0:0:1 0' ], [ '-', '1:30' ], [ '+', '10000:0:0 0:0:0' ],
    [ '+', 'x' ], [ '+', '1.5' ]);
my %range = (int8u => [ 0, 255 ], int8s => [ -128, 127 ], int16u => [ 0, 65535 ], int16s => [ -32768, 32767 ],
    int32u => [ 0, 4294967295 ],
    int32s => [ -2147483648, 2147483647 ]);

# Raw values for a format: [ valid ones ], [ special ones and errors ]
sub raw_samples {
    my ($format, $count) = @_;
    my (@good, @other);
    if ($format =~ /^u?int(\d+)([us])?|^ifd/ or $format =~ /^(digits|integer)/) {
        my $r = $range{$format} || [ $format =~ /s/ ? -9000000000 : 0, 9000000000 ];
        $r = [ 0, 99999999 ] if $format =~ /digits/;
        @good = (5 + Gen::rnd(20), 100, 1, 0, $$r[1]);
        @other = ($$r[0], $$r[1] + 1, $$r[0] - 1, '1.5', '2.4', '0x1f', '+3', 'abc', '1 2 3', '007', '1e3', ' 4 ');
    } elsif ($format =~ /^rational/) {
        @good = ((10 + Gen::rnd(100)) / 10, 2.8, 1, 0, 0.004);
        @other = ('1/3', '-1/3', -2.5, 1e10, 3.14159265358979, 'inf', 'undef', '1e-9', 'abc', '1 2', 4294967296,
            '10/', '7/0');
    } elsif ($format =~ /^(float|double|extended|real|fixed)/) {
        @good = (1.5, 100, -2.25, 0, 0.001);
        @other = (3.14159265358979, 1e10, -1e-7, '1/3', 'inf', 'abc', '1 2', '1e400');
    } elsif ($format =~ /^date/) {
        @good = @date[0, 2];
        @other = @date[1, 3..$#date];
    } elsif ($format eq 'boolean') {
        @good = ('True', 'False');
        @other = qw(true false 1 0 yes no x);
    } elsif ($format =~ /^(undef|binary)/) {
        @good = ('abcd', "\0\1\2\3", '0230');
        @other = ("\xff\xfe\0\0abc\n", 'x' x 40, ' ', '1 2 3 4');
    } else {
        @good = @string[0, 1];
        @other = @string[2..$#string];
    }
    if ($count > 1 and $format !~ /^(string|undef|binary|date|boolean|digits)/) {
        my $n = $count > 1024 ? 40 : $count;
        my @list = @good;
        my $row = sub { my ($k, $n) = @_; return join ' ', map $list[($_ + $k) % @list], 0..$n-1 };
        @good = (&$row(0, $n), &$row(1, $n), &$row(2, $n));
        @other = (&$row(0, $n - 1), &$row(0, $n + 1), '1', join(' ', (0) x $n), join(',', (1) x $n),
            join(' ', (1) x ($n - 1), 'x'), join('  ', (2) x $n));
    } elsif ($count > 1 and $format =~ /^(string|undef)/) {
        # as long as possible, and longer
        push @good, 'y' x ($count - 1);
        push @other, 'y' x $count, 'y' x ($count + 1), 'z' x (2 * $count);
        # (some binary data must have the right size)
        unshift @good, pop @good, shift @other if $format =~ /^undef/ and $count > 8;
    }
    return (\@good, \@other);
}

# Printed entries of a lookup that can be converted back
sub entries {
    my $conv = shift;
    return () unless ref $conv eq 'HASH';
    my @keys = Gen::sort_ids(grep !/^(OTHER|BITMASK|Notes|PrintHex|PrintString|PrintInt|PrintSort|SeparateTable)$/,
        keys %$conv);
    return map [ $_, $$conv{$_} ], grep { defined $$conv{$_} and not ref $$conv{$_} } @keys;
}

# Get values for a tag
# Returns: list of [ level, operator, value, options ]: level 1=used for each tag,
#          2=only for the first ones with the same conversions, or for a part of the tags.
#          The operator is "=", "#=", "+=", "-=", "^=" or "<=".
sub values_for {
    my $t = shift;
    my $info = $$t{info};
    my ($format, $count) = @$t{'format', 'count'};
    my $xmp = $$t{g0} eq 'XMP';
    return struct_values($t) if $xmp and $$info{Struct};
    my (@good, @raw, @other, @rawother);
    my $print = $$info{PrintConv};
    my $converts = defined $print || defined $$info{ValueConv} || defined $$info{PrintConvInv}
        || defined $$info{ValueConvInv};
    if ($$info{Binary} and $$t{tag} =~ /(Image|Thumbnail|Preview|Art)/
        or $$t{tag} =~ /^(ThumbnailImage|PreviewImage|CoverArt|JpgFromRaw|OtherImage)/) {
        return ([ 1, '<=', 'src/thumb.jpg' ], [ 1, '=', '' ], [ 2, '<=', 'src/preview.jpg' ], [ 2, '=', 'abc' ],
            [ 2, '<=', 'src/empty.txt' ], [ 2, '<=', 'src/none.jpg' ],
            [ 2, '<=', 'src/preview.jpg', '-m' ], [ 2, '=', 'abc', '-m' ]);
    }
    # lookups
    my @entries = entries($print);
    if (@entries) {
        my @pick = map $entries[Gen::rnd(scalar @entries)], 1..4;
        push @good, map $$_[1], @pick;
        push @raw, map { my $v = printed($info, $$_[0], 'Raw'); $$_[0] } @pick[2, 3, 0];
        push @other, lc($pick[0][1]), substr($pick[1][1], 0, 1 + length($pick[1][1]) / 2), 'Unknown (3)',
            'Unknown (0x1f)', $pick[0][0], 'none of these', "$pick[2][1] ";
        push @rawother, 77, 'abc', -1;
    }
    if (ref $print eq 'HASH' and my $bits = $$print{BITMASK}) {
        my @bits = map $$bits{$_}, grep /^\d+$/, Gen::sort_ids(keys %$bits);
        @bits = grep { not ref } @bits;
        if (@bits) {
            push @good, $bits[Gen::rnd(scalar @bits)], join ', ', map $bits[Gen::rnd(scalar @bits)], 1..3;
            push @other, '(none)', '[5]', "$bits[0], [7]", 'x', join(',', @bits[0, -1]), lc $bits[0];
            push @raw, 5, 0;
        }
    }
    my ($ok, $special) = raw_samples($format, $count);
    if (ref $print eq 'ARRAY') {
        my @keys = Gen::lookup_keys($print, 6);
        push @raw, @keys;
        push @good, grep { defined } map printed($info, $_), @keys;
        push @other, map { my $v = $_; $v =~ s/; .*//; $v } @good;
    }
    # what is printed for typical raw values
    my @seen = values %{$value{$info} || {}};
    if ($converts) {
        push @good, grep { defined } map printed($info, $_), @$ok unless @good > 1;
        push @good, (sort @seen)[0] if @seen;
        push @raw, @$ok unless @raw > 1;
        push @other, grep { defined } map printed($info, $_), grep { /^[-+.\d ]+$/ } @$special;
        push @other, @$ok[0, 1], 'abc', -1;
        push @rawother, @$special;
    } else {
        push @good, @$ok;
        push @other, @$special;
    }
    if (is_date($t)) {
        unshift @good, @date[0, 2];
        push @other, @date;
        push @other, map $_, @seen;
    }
    if ($$info{Name} =~ /(Latitude|Longitude)$/) {
        unshift @good, '43.5 N', '118.25 W' if $xmp;
        push @other, '43 deg 30\' 12.00" N', '-33.456', '33.5 S', 'W 118 30 15.5', '43 30 12.5', '43,30.5N', '91',
            '0', '-180.5';
    }
    if ($$info{Name} =~ /GPSCoordinates$/) {
        unshift @good, '43.5 N, 118.25 W, 120 m', '-12.5, 34.25';
        push @other, '43.5 -118.25 -20', '12.5', '43 deg 30\' 12.00" N, 118 deg 15\' W', '91, 181, x';
    }
    push @good, sample_text($t) unless @good > 1;
    # remove those that would be a problem for others, and duplicates
    my @out;
    my %seen;
    my $add = sub {
        my ($level, $op, @values) = @_;
        foreach my $v (@values) {
            next unless defined $v and not ref $v and length $v;
            next if $seen{"$op$v"}++;
            push @out, [ $level, $op, $v ];
        }
    };
    &$add(1, '=', @good[0, 1]);
    &$add(1, '#=', $raw[0]) if $converts;
    push @out, [ 1, '=', '' ];
    &$add(2, '=', @good[2..$#good], @other);
    &$add(2, '#=', @raw, @rawother) if $converts;
    push @out, [ 2, '^=', '' ];
    if (is_date($t)) {
        push @out, map [ 2, "$$_[0]=", $$_[1] ], @shift;
        # as for other tags, one of these must always be used
        $_->[0] = 1 foreach grep { $$_[1] eq '+=' and $$_[2] eq '0:0:1 0' } @out;
    } else {
        push @out, [ 2, '+=', $format =~ /^(string|undef|lang|1)/ ? 'abc' : 1 ],
            [ 2, '-=', $format =~ /^(string|undef|lang|1)/ ? 'abc' : 1 ];
        push @out, [ 2, '+=', -1.5 ] if $format !~ /^(string|undef|lang|1)/;
    }
    if (my ($v) = sort @seen) { push @out, [ 2, '-=', $v ], [ 2, '=', $v ] if length $v }
    return @out;
}

sub is_date {
    my $t = shift;
    my $info = $$t{info};
    return 1 if ($$info{Shift} || '') eq 'Time' or $$t{format} =~ /^date/;
    my $inv = $$info{PrintConvInv};
    return defined $inv && !ref $inv && $inv =~ /InverseDateTime/;
}

sub sample_text { my $t = shift; return $$t{format} =~ /^(string|undef|lang|1)?$/ ? ('text', 'other text') : (3, 4) }

#------------------------------------------------------------------------------
# lists, languages and structures

# Printed values for an XMP tag or for the field of a structure
sub xmp_samples {
    my ($info, $n) = @_;
    return map serialize($info, $_), 1..$n if $$info{Struct};
    my @entries = grep { $$_[1] !~ /^\s*$/ } entries($$info{PrintConv});
    return map $entries[Gen::rnd(scalar @entries)][1], 1..$n if @entries;
    my $w = $$info{Writable} || 'string';
    $w = 'string' if $w eq '1' or $w eq 'lang-alt';
    my ($good) = raw_samples($w, 1);
    my @out;
    foreach (@$good[0..$n-1]) {
        my $v = $$info{ValueConv} || $$info{PrintConv} ? printed($info, $_) : $_;
        push @out, defined $v ? $v : $_;
    }
    @out = map 43.5 - $_ . ($$info{Name} =~ /Lat/ ? ' N' : ' W'), 1..$n if $$info{Name} =~ /(Latitude|Longitude)$/;
    return @out;
}

sub serialize {
    my ($info, $k) = @_;
    require 'Image/ExifTool/XMPStruct.pl';
    return Image::ExifTool::XMP::SerializeStruct($et, struct_sample($$info{Struct}, 0, $k));
}

# Make a structure
# Inputs: 0) definition, 1) nesting level, 2) variant (changes the selection of the fields)
sub struct_sample {
    my ($struct, $level, $k) = @_;
    my %val;
    my $special = qr/^(NAMESPACE|TYPE|STRUCT_NAME|NOTES|GROUPS|SORT_ORDER)$/;
    my @fields = grep { ref $$struct{$_} eq 'HASH' and not $_ =~ $special } sort keys %$struct;
    return { Name => 'x' } unless @fields;
    my $max = $level > 1 ? 2 : $level ? 3 : 5;
    if (@fields > $max) {
        my $first = Gen::rnd(scalar @fields);
        @fields = map $fields[($first + $_ * 3 + $k) % @fields], 0..$max-1;
    }
    foreach my $field (@fields) {
        my $info = $$struct{$field};
        my $v;
        if ($$info{Struct}) {
            next if $level > 2;
            $v = struct_sample($$info{Struct}, $level + 1, $k);
        } else {
            ($v) = xmp_samples({ Name => $field, %$info }, 1);
        }
        $val{$field} = $$info{List} && Gen::rnd(2) ? [ $v, $v ] : $v;
        $val{"$field-de"} = 'Text' if ($$info{Writable} || '') eq 'lang-alt' and not Gen::rnd(3);
    }
    return \%val;
}

sub struct_values {
    my $t = shift;
    my $info = $$t{info};
    my ($a, $b, $c) = map serialize($info, $_), 1..3;
    my ($field) = $a =~ /^\{([-\w]+)=/;
    $field = 'x' unless defined $field;
    my @out = ([ 1, '=', $a ], [ 1, '=', '' ], [ 2, '=', $b ], [ 2, '=', '{}' ], [ 2, '=', substr $a, 0, -1 ],
        [ 2, '=', '{NoSuchField=1}' ],
        [ 2, '=', "{NoSuchField=1,$field=x}" ], [ 2, '=', 'abc' ], [ 2, '=', "{$field=}" ], [ 2, '=', "[$a]" ],
            [ 2, '+=', $b ], [ 2, '-=', $a ], [ 2, '-=', '{}' ],
        [ 2, '-=', "{$field=x}" ], [ 2, '#=', $c ], [ 2, '=', "{" . lc($field) . "=abc}" ],
            [ 2, '=', "{ $field = a|,b|}c , }" ]);
    push @out, [ 1, '=', "[$a,$b]" ], [ 2, '=', "$a,$c" ], [ 2, '=', "$a,x" ] if $$info{List};
    return @out;
}

# Tests with several arguments for a tag
# Returns: list of [ level, arguments... ]; "TAG" at the start stands for "-GROUP:TAG"
sub more_values {
    my $t = shift;
    my $info = $$t{info};
    return () if $$info{Struct};
    my @out;
    my ($a, $b, $c) = $$t{g0} eq 'XMP' ? xmp_samples($info, 3) : map $$_[2],
        grep { $$_[1] eq '=' and length $$_[2] } values_for($t);
    return () unless defined $a;
    $b = $a unless defined $b;
    $c = $b unless defined $c;
    if ($$info{List}) {
        push @out, [ 1, "TAG=$a", "TAG=$b" ], [ 2, "TAG+=$a", "TAG+=$c" ], [ 2, "TAG-=$a", "TAG+=$b" ],
            [ 2, '-sep', ', ', "TAG=$a, $b, $c" ],
            [ 2, '-sep', '+', "TAG+=$a+$b" ], [ 2, "TAG=$a", "TAG=", "TAG=$b" ], [ 2, "TAG-=$b" ],
                [ 2, "TAG=", "TAG+=$c" ], [ 2, '-wm', 'c', "TAG=$a" ];
        push @out, [ 2, "TAG=$a", "TAG=$a", "TAG=$b", "TAG=$a" ], [ 2, '-api', 'NoDups', "TAG=$a", "TAG=$a", "TAG=$b" ];
    }
    push @out, [ 2, "TAG=$a", "TAG=$b" ], [ 2, '-n', "TAG=$a" ], [ 2, '-wm', 'w', "TAG=$a" ],
        [ 2, '-wm', 'cg', "TAG=$b" ], [ 2, "TAG-=", "TAG=$a" ], [ 2, "TAG-=$a", "TAG=$b" ],
        [ 2, '-E', "TAG=&lt;$a&#233;" ], [ 2, '-q', "TAG=$b" ], [ 2, '-v2', "TAG=$a" ];
    if (($$info{Writable} || '') eq 'lang-alt') {
        push @out, [ 1, "TAG-de=Text" ], [ 2, "TAG-x-default=$a" ], [ 2, "TAG-fr-CA=$a", "TAG=$b" ], [ 2, "TAG-de=" ],
            [ 2, "TAG-de-DE=a", "TAG-de=b" ], [ 2, "TAG-=$a", "TAG-en=$b" ],
            [ 2, "TAG-de+=x" ], [ 2, "TAG-de-=x" ], [ 2, "TAG-123=x" ];
    }
    return @out;
}

#------------------------------------------------------------------------------
# tests

# Do these arguments change the results of the commands after them in the same process?
# (They load own definitions or the MWG module, or set user parameters or the time zone.)
sub keeps_state { return scalar grep /^-(use|config|srcfile\d*|userparam)$|MWG:|^TimeZone=/i, @_ }

# Make all tests
# Inputs: 0) function that is called for each test: kind of metadata, file type, name, level,
#         setup, arguments. Without arguments it starts a new process.
sub make_all {
    my $add = shift;
    my (%classes, @missing);
    my $table = '';
    foreach my $t (@all) {
        my $info = $$t{info};
        next if $$t{g0} eq 'File' or $$t{g0} eq 'Trailer' or $$t{g0} eq '*'
            or $$t{g0} eq 'Composite';     # (see Types.pm)
        my $name = "$$t{name}:$$t{tag}";
        Gen::seed('write', $$t{name}, $$t{id}, $$t{index});
        # (structures and flattened tags of XMP tables can depend on those that were used before)
        &$add() if $$t{g0} eq 'XMP' and $table ne $$t{table};
        $table = $$t{table};
        my @files = files_for($t);
        unless (@files) {
            # (directories aren't in the list of tags that were found)
            push @missing, $name unless $$info{SubDirectory};
            next;
        }
        # blocks of maker notes are copied from a file that has them
        if ($$t{tag} =~ /^MakerNote(\w+)/ and my ($from) = grep /\.jpg$/, @{$notes{$1} || []}) {
            foreach (@files) {
                my $ext = ext($$_[0]);
                &$add('EXIF', uc $ext, $name, 1, '-', '-o', "out/x.$ext", '-tagsFromFile', $from,
                    "-$$t{group}:$$t{tag}", $$_[0]);
            }
        }
        my $kind = $$t{g0} eq 'MakerNotes' ? 'MakerNotes ' . ($$t{name} =~ /^(\w+)::/ ? $1 : $$t{g1}) : $$t{g0};
        my $class = join '|', $$t{g0}, $$t{format}, $$t{count} > 1 ? 'n' : 1, $$info{List} || '', ref $$info{Struct},
            $$info{Protected} || 0,
            map conversion($_), @$info{qw(PrintConv PrintConvInv ValueConv ValueConvInv WriteCheck DelCheck
                RawConvInv)};
        my $first = $classes{$class}++ < 2;
        my @values = values_for($t);
        # (these tags are the same as those of XMP::crs)
        my $basic = $$t{name} eq 'XMP::crd';
        my $prefix = "-$$t{group}:$$t{tag}";
        for (my $i = 0; $i < @files; ++$i) {
            my ($file, $has) = @{$files[$i]};
            my $ext = ext($file);
            my @out = ('-o', "out/x.$ext");
            my $test = sub { my ($level, @args) = @_; &$add($kind, uc $ext, $name, $level, '-', @out, @args, $file) };
            my $n = 0;
            foreach (@values) {
                my ($level, $op, $v, @more) = @$_;
                # deleting is only useful if there is something
                $level = 2 if $v eq '' and not $has;
                next if $level > 1 and $basic;
                # all values with one file, but only some with others
                if ($level > 1 and $i) { next if ++$n % 3 }
                last if $has < 0 and ++$n > 2;
                &$test($first || $level == 1 ? 1 : 2, @more, "$prefix$op$v");
            }
            next if $has < 0 or $basic;
            foreach (more_values($t)) {
                my ($level, @args) = @$_;
                if ($level > 1 and $i) { next if ++$n % 3 }
                &$test($first || $level == 1 ? 1 : 2, map { my $s = $_; $s =~ s/^TAG/$prefix/; $s } @args);
            }
        }
    }
    return @missing;
}

1;
