#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Evaluate the expressions and conversion functions in all tag tables of ExifTool with many
# values, and write what Perl makes of them. crates/exifx/examples/expr_diff.rs compares this
# with the results of exifx (see there how to run both).
#
# Usage: expr_cases.pl EXIFTOOL_DIR [-n COUNT] [-s SEED] [-e CODE | -f FILE]... > FILE
#
#   -n COUNT   number of values for each expression (default 60)
#   -s SEED    another selection of values
#   -e CODE    evaluate this expression (as a conversion) instead of those in the tables
#   -f FILE    the same for a file with expressions, which are separated by lines with ----
#
# The output has these lines, with fields separated by tabs. Values are written as described at
# encode() below.
#
#   x KIND CODE PLACES       an expression, and some tags that use it. KIND says which variables
#                            it can use.
#   f KIND PLACE             a function: TABLE, TAG, INDEX (in a list of definitions), ATTRIBUTE,
#                            and further keys, separated by "|"
#   m NAME...                members of the ExifTool object to compare
#   c SETUP ARGS RESULT      a case: code to prepare the object, values of the variables, and the
#                            result: "=VALUE" or "!ERROR"
#   w WARNING...             warnings of the last case, if any
#   s STATE                  members, changed variables and extracted tags after the last case, if
#                            they aren't as before
use strict;
use warnings;
no warnings qw(once redefine);
use B ();
use Scalar::Util qw(reftype blessed refaddr looks_like_number);

my $dir = shift;
defined $dir and -d "$dir/lib/Image" or die "Usage: expr_cases.pl EXIFTOOL_DIR [OPTIONS]\n";
my ($count, $seed, @code) = (60, 1);
while (@ARGV) {
    my ($opt, $arg) = (shift, shift);
    defined $arg or die "Missing argument of $opt\n";
    if ($opt eq '-n') { $count = $arg }
    elsif ($opt eq '-s') { $seed = $arg }
    elsif ($opt eq '-e') { push @code, $arg }
    elsif ($opt eq '-f') {
        open my $fh, '<:raw', $arg or die "$arg: $!\n";
        local $/ = "\n----\n";
        while (<$fh>) { chomp; push @code, $_ }
    } else { die "Unknown option $opt\n" }
}
# (code that is evaluated may print something as well)
open my $out, '>&', \*STDOUT or die;
binmode $out;
open STDOUT, '>', '/dev/null' or die;
srand($seed);

# the test must give the same results everywhere
$ENV{TZ} = 'America/New_York';
unshift @INC, "$dir/lib";
$Image::ExifTool::configFile = '';
require Image::ExifTool;
Image::ExifTool::LoadAllTables();
{
    opendir my $dh, "$dir/lib/Image/ExifTool" or die;
    foreach (sort readdir $dh) {
        require "Image/ExifTool/$_" if /\.pl$/ and not /^(Shift|Validate)\.pl$/;
    }
    require Image::ExifTool::Validate;
}
# (the application does this)
$^W = 1;

#------------------------------------------------------------------------------
# encoding of values:
#   u  undef        s  scalar, as a string      i  integer      n  floating point number
#   r(VALUE)  reference to a scalar     a(VALUE,...)  array     h(KEY,VALUE,...)  hash
#   c  code         o(CLASS)  object    t(NAME)  tag definition
# Strings are encoded like in URLs. (In results all scalars are written as strings.)

sub text {
    my $s = shift;
    utf8::encode($s) if utf8::is_utf8($s);
    $s =~ s/([%,()|\0-\x1f\x7f-\xff])/sprintf('%%%02x', ord $1)/ge;
    return $s;
}

sub encode {
    my ($v, $typed, $depth) = @_;
    $depth = ($depth || 0) + 1;
    return 'u' unless defined $v;
    if (not ref $v) {
        if ($typed) {
            my $flags = B::svref_2object(\$v)->FLAGS;
            return "i$v" if $flags & B::SVf_IOK and not $flags & B::SVf_POK;
            return sprintf('n%.17g', $v) if $flags & B::SVf_NOK and not $flags & B::SVf_POK;
        }
        return 's' . text($v);
    }
    return '...' if $depth > 6;
    return 'o(' . ref($v) . ')' if blessed $v;
    my $type = reftype $v;
    return 'r(' . encode($$v, $typed, $depth) . ')' if $type eq 'SCALAR' or $type eq 'REF';
    return 'a(' . join(',', map encode($_, $typed, $depth), @$v) . ')' if $type eq 'ARRAY';
    return 'c' if $type eq 'CODE';
    if ($type eq 'HASH') {
        return "t($$v{Name})" if exists $$v{Table} and defined $$v{Name};
        return 't(table)' if exists $$v{TABLE_NAME};
        return 'h(' . join(',', map { text($_) . ',' . encode($$v{$_}, $typed, $depth) } sort keys %$v) . ')';
    }
    return "($type)";
}

#------------------------------------------------------------------------------
# collect expressions and functions

my @attributes = qw(Condition RawConv ValueConv PrintConv RawConvInv ValueConvInv PrintConvInv
    WriteCheck DelCheck WriteCondition Hook Format IsOffset);
my (%exprs, @exprs, @funcs, %seen);

sub add_expr {
    my ($kind, $code, $place) = @_;
    $exprs{$kind}{$code} or push @exprs, $exprs{$kind}{$code} = { kind => $kind, code => $code, places => [] };
    push @{$exprs{$kind}{$code}{places}}, $place;
}

sub add_func {
    my ($kind, $code, $place) = @_;
    return if $seen{$kind}{refaddr $code}++;
    push @funcs, { kind => $kind, sub => $code, place => $place };
}

sub add_conv {
    my ($kind, $conv, @place) = @_;
    my $place = join '|', @place;
    if (not ref $conv) {
        add_expr($kind, $conv, $place) if defined $conv and $conv =~ /[\$\@&(]|::/;
    } elsif (ref $conv eq 'CODE') {
        add_func($kind, $conv, $place);
    } elsif (ref $conv eq 'ARRAY') {
        add_conv($kind, $$conv[$_], @place, $_) foreach 0 .. $#$conv;
    } elsif (ref $conv eq 'HASH' and ref $$conv{OTHER} eq 'CODE') {
        add_func('other', $$conv{OTHER}, "$place|OTHER");
    }
}

sub walk_tag {
    my ($info, $composite, @place) = @_;
    foreach my $attr (@attributes) {
        my $conv = $$info{$attr};
        next unless defined $conv;
        my $kind = $composite && $attr =~ /^(Raw|Value|Print)Conv$/ ? 'composite'
            : $attr eq 'Condition' ? 'condition'
            : $attr eq 'Format' ? 'format'
            : $attr eq 'Hook' ? 'hook'
            : $attr eq 'RawConv' ? 'raw'
            : $attr eq 'IsOffset' ? 'offset' : 'conv';
        next if $kind eq 'format' and not $conv =~ s/^.*\[(.*)\]$/$1/s;
        next if $kind eq 'offset' and $conv !~ /\$/;
        add_conv($kind, $conv, @place, $attr);
    }
    my $also = $$info{WriteAlso};
    if ($also) {
        add_expr('also', $$also{$_}, join '|', @place, 'WriteAlso', $_) foreach sort keys %$also;
    }
    my $subdir = $$info{SubDirectory};
    if ($subdir) {
        foreach my $attr (qw(Start Base)) {
            my $code = $$subdir{$attr};
            next unless defined $code and $code =~ /\$/;
            add_expr(lc $attr, $code, join '|', @place, $attr);
        }
        add_expr('validate', $$subdir{Validate}, join '|', @place, 'Validate') if $$subdir{Validate};
    }
}

if (@code) {
    add_expr('conv', $_, 'command line') foreach @code;
} else {
    foreach my $name (sort keys %Image::ExifTool::allTables) {
        my $table = $Image::ExifTool::allTables{$name};
        (my $short = $name) =~ s/^Image::ExifTool:://;
        add_conv('conv', $$table{PRINT_CONV}, $short, '', 0, 'PRINT_CONV') if $$table{PRINT_CONV};
        foreach my $id (sort keys %$table) {
            next if $Image::ExifTool::specialTags{$id};
            my @infos = ref $$table{$id} eq 'ARRAY' ? @{$$table{$id}} : $$table{$id};
            foreach my $i (0 .. $#infos) {
                next unless ref $infos[$i] eq 'HASH';
                walk_tag($infos[$i], $short eq 'Composite', $short, text($id), $i);
            }
        }
    }
}

#------------------------------------------------------------------------------
# values to try

my @common = (
    undef, '', 0, 1, -1, 2, 3, 5, 7, 8, 10, 16, 33, 100, 128, 255, 256, 1000, 32767, 32768, 65535, 65536,
    2147483647, 2147483648, 4294967295, -32768, 1.5, -0.5, 0.001, 1e10, 3.14159, 1e20, '0', '1', '12', '007',
    '2.50', '-7', 'inf', 'undef', 'nan', 'abc', 'Abc Def', ' 12 ', '1 2', '1 2 3', '0 0 0', '1 0 2 3', '255 255 255',
    '1 2 3 4 5 6 7 8', '10 20 30 40 50 60 70 80 90 100 110 120', '0.5 1.25 -3', '2023:05:12 14:33:05',
    '2023:05:12 14:33:05.25-05:00', '20230512', '2023-05-12T14:33:05Z', '14:33:05', '143305', '0000:00:00 00:00:00',
    '    :  :     :  :  ', 'n/a', 'none', '12/5', '1/0', '5.0 m', 'f/2.8', "a\0b", "abc\0\0", "\0\0\0\1", "\1\0\0\0\2\0",
    "\xff\xfe\x01\x02", "\x00\x10\x20\x30\x40\x50\x60\x70\x80\x90", 'N', 'W', q{45 deg 30' 15.50" N}, '45,30.5N',
    '-12.5', 'Yes', 'Off', 'On', 'Unknown (12)', 'Auto', "caf\xc3\xa9", "x=1;y=2", 'a,b;c', '+3', '0x1f', '1.2.3',
    '00:00:01.5', '3 s', '1:02:03', '1023', '4096', '-1 -1', '99999', '5 100 200 300', 'Canon EF 50mm f/1.8', "\n", '10%',
    \ "binary\0data", [ 1, 'b', 3 ], "0100", "0230", 'ASCII', "ASCII\0\0\0text", "II*\0\x08\0\0\0", "MM\0*\0\0\0\x08",
);
my @members = (undef, 0, 1, 2, '5', 100, 'Canon', 'JPEG', 'TIFF', '1 2 3', 'II', 'abc', "\1\2\3\4");
my @setups = (
    '',
    q{SetByteOrder('II'); $$self{Make} = 'Canon'; $$self{Model} = 'Canon EOS 5D Mark II'; $$self{FILE_TYPE} = 'JPEG'},
    q{SetByteOrder('MM'); $$self{Make} = 'NIKON CORPORATION'; $$self{Model} = 'NIKON D300'; $$self{TIFF_TYPE} = 'NEF'},
    q{SetByteOrder('II'); $$self{Make} = 'SONY'; $$self{Model} = 'ILCE-7RM4'; $$self{TIFF_TYPE} = 'ARW'; $$self{FILE_EXT} = 'ARW'},
    q{SetByteOrder('MM'); $$self{Model} = 'DMC-GH4'; $$self{VALUE}{ImageWidth} = 4000; $$self{VALUE}{ImageHeight} = 3000},
    q{SetByteOrder('II'); $$self{OPTIONS}{Unknown} = 1; $$self{OPTIONS}{Verbose} = 0; $$self{DOC_NUM} = 2},
);
my @formats = qw(int8u int16u int32u int8s int16s int32s rational64u rational64s string undef float double utf8 int64u);
my @tags = ('Exposure', 'DateTimeOriginal', 'Test (1)', 'GPSLatitude');

sub pick { return $_[rand @_] }

# make a string that is matched by a regular expression (this only knows simple ones)
sub sample {
    my ($re, $flags) = @_;
    my $pos = 0;
    $re =~ s/\s+|(?<!\\)#.*//g if $flags =~ /x/;
    my ($alternatives, $sequence);
    my %class = (
        d => [ '0' .. '9' ], w => [ 'a' .. 'f', 'A', '0' .. '3', '_' ], s => [ ' ' ],
        D => [ 'a', ' ', '-' ], W => [ ' ', '-', '.' ], S => [ 'a' .. 'e', '1', '2' ],
        h => [ ' ' ], v => [ "\n" ],
    );
    my %char = (n => "\n", t => "\t", r => "\r", f => "\f", e => "\e", a => "\a", 0 => "\0");
    my $escape = sub {      # returns a list of characters
        my $c = substr($re, $pos++, 1);
        return @{$class{$c}} if $class{$c};
        if ($c eq 'x') {
            if (substr($re, $pos) =~ /^\{([0-9a-f]+)\}|^([0-9a-f]{1,2})/i) {
                $pos += length $&;
                return chr(hex(defined $1 ? $1 : $2) & 0xff);
            }
            return "\0";
        }
        if ($c =~ /[0-7]/ and substr($re, $pos - 1) =~ /^(0[0-7]{0,2}|[1-3][0-7]{2})/) {
            $pos += length($1) - 1;
            return chr oct $1;
        }
        return '' if $c =~ /[bBAzZG1-9KE]/;
        return defined $char{$c} ? $char{$c} : $c;
    };
    my $class = sub {
        my (@set, $not);
        if (substr($re, $pos, 1) eq '^') { $not = 1; ++$pos }
        my $first = 1;
        while ($pos < length $re) {
            my $c = substr($re, $pos++, 1);
            last if $c eq ']' and not $first;
            $first = 0;
            my @c = $c eq '\\' ? $escape->() : $c;
            if (substr($re, $pos, 1) eq '-' and substr($re, $pos + 1, 1) ne ']' and @c == 1) {
                ++$pos;
                my $d = substr($re, $pos++, 1);
                $d = ($escape->())[0] if $d eq '\\';
                @c = map chr, ord($c[0]) .. ord($d);
            }
            push @set, @c;
        }
        return @set unless $not;
        my %no = map { $_ => 1 } @set;
        return grep !$no{$_}, 'a' .. 'e', '0' .. '9', ' ', '-', '.', "\0", 'X';
    };
    $sequence = sub {
        my @parts;
        while ($pos < length $re) {
            my $c = substr($re, $pos, 1);
            last if $c eq '|' or $c eq ')';
            ++$pos;
            my $item;
            if ($c eq '(') {
                if (substr($re, $pos) =~ /^\?(?:[a-z^]*:|<\w+>|=|<?!|<=|[a-z]+\))/) {
                    $pos += length $&;
                    my $what = $&;
                    if ($what =~ /\)$/) { next }
                    $item = $alternatives->();
                    ++$pos;
                    $item = '' if $what =~ /[=!]/;
                } else {
                    $item = $alternatives->();
                    ++$pos;
                }
            } elsif ($c eq '[') {
                my @c = $class->();
                $item = sub { @c ? pick(@c) : '' };
            } elsif ($c eq '\\') {
                my @c = $escape->();
                $item = sub { pick(@c) };
            } elsif ($c eq '.') {
                $item = sub { pick('a', '1', ' ', 'Z') };
            } elsif ($c eq '^' or $c eq '$') {
                next;
            } else {
                $item = $flags =~ /i/ ? sub { rand() < 0.5 ? lc $c : uc $c } : $c;
            }
            my ($min, $max) = (1, 1);
            if (substr($re, $pos) =~ /^(?:([*+?])|\{(\d+)(,?)(\d*)\})[?+]?/) {
                $pos += length $&;
                if ($1) { ($min, $max) = $1 eq '*' ? (0, 3) : $1 eq '+' ? (1, 4) : (0, 1) }
                else { ($min, $max) = ($2, $3 ? (length $4 ? $4 : $2 + 2) : $2) }
            }
            $max = $min + 5 if $max > $min + 5;
            push @parts, [ $item, $min, $max ];
        }
        return sub {
            my $s = '';
            foreach (@parts) {
                my ($item, $min, $max) = @$_;
                foreach (1 .. $min + int rand($max - $min + 1)) {
                    my $c = ref $item ? $item->() : $item;
                    $s .= $c if defined $c;
                }
            }
            return $s;
        };
    };
    $alternatives = sub {
        my @list = $sequence->();
        while ($pos < length $re and substr($re, $pos, 1) eq '|') { ++$pos; push @list, $sequence->() }
        return sub { pick(@list)->() };
    };
    my $s = eval { local $SIG{__WARN__} = sub { }; $alternatives->()->() };
    return defined $s && length $s < 5000 ? $s : ();
}

# values that make a difference for an expression: those that occur in it
sub special_values {
    my $code = shift;
    my (@values, %have);
    my $add = sub { foreach (@_) { push @values, $_ unless $have{$_}++ } };
    while ($code =~ m{(?<![\w\$\\.])(0x[\da-f]+|\d+(?:\.\d+)?)\b}gi) {
        my $n = $1;
        $n = hex $n if $n =~ /^0x/i;
        $add->($n + 0, $n + 1, $n - 1);
    }
    while ($code =~ m{'([^'\\]*)'|"([^"\\\$\@]*)"}g) {
        my $s = defined $1 ? $1 : $2;
        $add->($s) if length $s;
    }
    while ($code =~ m{(?:=~|!~|split|and|or|\?|\(|^)\s*(?:m|qr|s)?/((?:[^/\\\n]|\\.)+)/(?:(?:[^/\\\n]|\\.)*/)?([a-z]*)}g) {
        my ($re, $flags) = ($1, $2);
        next if $re =~ /[\$\@]\w/;
        $add->(sample($re, $flags)) foreach 1 .. 4;
    }
    while ($code =~ m[(?:=~|!~|split)\s*(?:m|qr|s)?\{((?:[^\}\\\n]|\\.)+)\}([a-z]*)]g) {
        my ($re, $flags) = ($1, $2);
        $add->(sample($re, $flags)) foreach 1 .. 4;
    }
    # numbers in strings
    my @lists = grep { defined and /^\d+$/ } @values;
    $add->(join ' ', map { pick(@lists) } 1 .. 1 + rand 4) foreach 1 .. (@lists ? 4 : 0);
    return grep { not /\n.*\n/s } @values;
}

#------------------------------------------------------------------------------
# evaluation, with the variables that are visible in ExifTool

my @warnings;
my $error;

package Image::ExifTool;

sub main::evaluate {
    # (names that the code doesn't use, because it can see these variables)
    my ($KIND, $CODE, $self, $ARGS) = @_;
    my $RESULT;
    local $SIG{'__WARN__'} = sub { push @warnings, $_[0] };
    if ($KIND eq 'conv') {
        my ($val, $tag, $tagInfo, $wantGroup) = @$ARGS;
        #### eval PrintConv/ValueConv ($val, $self)
        $RESULT = eval $CODE;
        $error = $@;
        $$ARGS[0] = $val;
    } elsif ($KIND eq 'composite') {
        my ($v, $p, $r, $tag) = @$ARGS;
        my @val = @$v;
        my @prt = @$p;
        my @raw = @$r;
        my $val = $val[0];
        $RESULT = eval $CODE;
        $error = $@;
    } elsif ($KIND eq 'raw') {
        my ($val, $tag, $tagInfo, $priority) = @$ARGS;
        my @grps;
        $RESULT = eval $CODE;
        $error = $@;
        $$ARGS[3] = $priority;
        $$ARGS[4] = \@grps;
    } elsif ($KIND eq 'condition') {
        my ($valPt, $format, $count, $tagID) = @$ARGS;
        $RESULT = eval $CODE;
        $error = $@;
    } elsif ($KIND eq 'format') {
        my ($values, $size, $varSize) = @$ARGS;
        my %val = map { $_ => $$values[$_] } 0 .. $#$values;
        $RESULT = eval $CODE;
        $error = $@;
    } elsif ($KIND eq 'hook') {
        my ($format, $varSize, $size, $dataPt, $pos) = @$ARGS;
        $RESULT = eval $CODE;
        $error = $@;
        @$ARGS[0, 1] = ($format, $varSize);
    } elsif ($KIND eq 'offset') {
        my ($val) = @$ARGS;
        my $et = $self;
        $RESULT = eval $CODE;
        $error = $@;
    } elsif ($KIND eq 'also') {
        my ($val) = @$ARGS;
        my %opts;
        $RESULT = eval $CODE;
        $error = $@;
    } elsif ($KIND eq 'start') {
        my ($val, $dirStart) = @$ARGS;
        my $valuePtr = $val;
        $RESULT = eval $CODE;
        $error = $@;
    } elsif ($KIND eq 'base') {
        my ($start, $base) = @$ARGS;
        $RESULT = eval $CODE;
        $error = $@;
    } elsif ($KIND eq 'validate') {
        my ($data, $subdirStart, $size, $tag) = @$ARGS;
        my $val = $data;
        my $dirData = \$data;
        my %subdirInfo = (DataPt => \$data, DirStart => $subdirStart, DirLen => $size);
        $RESULT = eval $CODE;
        $error = $@;
    }
    return $RESULT;
}

package main;

my @kinds = (
    # variables for each kind of expression
    [ conv      => qw($val $tag $tagInfo $wantGroup) ],
    [ composite => qw(@val @prt @raw $tag) ],
    [ raw       => qw($val $tag $tagInfo $priority) ],
    [ condition => qw($valPt $format $count $tagID) ],
    [ format    => qw(%val $size $varSize) ],
    [ hook      => qw($format $varSize $size $dataPt $pos) ],
    [ offset    => qw($val) ],
    [ also      => qw($val) ],
    [ start     => qw($val $dirStart) ],
    [ base      => qw($start $base) ],
    [ validate  => qw($data $subdirStart $size $tag) ],
);

my @members_of_state = qw(VALUE WAS_WARNED);

# messages without what depends on the installation
sub message {
    my $s = shift;
    $s =~ s/ at \S+\/(\S+?\.p[ml]) line \d+/ at $1/g;
    $s =~ s/\(eval \d+\)/(eval)/g;
    $s =~ s/\(\@INC contains: [^)]*\)/(\@INC)/g;
    $s =~ s/0x[0-9a-f]{6,}/0xADDR/g;
    return text($s);
}

sub state_of {
    my ($self, $names) = @_;
    my @state;
    foreach (@$names) {
        push @state, "$_=" . encode($$self{$_}) if exists $$self{$_};
    }
    my $values = $$self{VALUE};
    foreach (sort keys %$values) {
        push @state, "VALUE $_=" . encode($$values{$_}) unless /^(FileModifyDate|Now)$/;
    }
    push @state, 'ORDER=' . Image::ExifTool::GetByteOrder();
    return join ' ', @state;
}

sub arguments {
    my ($kind, $values, $i, $code) = @_;
    my $v = $$values[$i % @$values];
    # (copies have the same type)
    my $val = $v;
    my $tag = $tags[$i % @tags];
    if ($kind eq 'conv' or $kind eq 'other') { return ($val, $tag, undef, undef) }
    if ($kind eq 'composite') {
        my $n = 1;
        while ($code =~ /\[(\d+)\]/g) { $n = $1 + 1 if $1 + 1 > $n and $1 < 30 }
        my @val = map { my $x = pick(@$values); $x } 1 .. $n;
        $val[$i % $n] = $val;
        my @prt = map { my $x = rand() < 0.5 ? $_ : pick(@$values); $x } @val;
        my @raw = map { my $x = rand() < 0.5 ? $_ : pick(@$values); $x } @val;
        return (\@val, \@prt, \@raw, $tag);
    }
    if ($kind eq 'raw') { return ($val, $tag, undef, 1, []) }
    if ($kind eq 'condition') {
        my $data = ref $val || !defined $val ? 'test' : rand() < 0.3 ? pack('v*', map { int rand 300 } 1 .. rand 40) : "$val";
        $data .= "\0" x rand(40) if rand() < 0.3;
        my $format = pick(@formats);
        my $n = pick(length $data, 1, 2, 4, 100, grep { defined and not ref and /^\d+$/ and $_ < 1e6 } @$values);
        return (\$data, $format, $n, pick(1, 0x927c, 'abc'));
    }
    if ($kind eq 'format') {
        my @val = map { my $x = pick(@$values); ref $x ? 3 : $x } 0 .. 40;
        return (\@val, pick(0, 1, 10, 100, 1000), pick(0, 0, 2, 10));
    }
    if ($kind eq 'hook') {
        my $data = join '', map chr rand 256, 1 .. 200;
        return (pick('int8u', 'int16u', 'string[4]', 'undef[8]'), pick(0, 0, 4), 200, \$data, pick(0, 8, 40));
    }
    if ($kind eq 'offset' or $kind eq 'also') { return ($val) }
    if ($kind eq 'start' or $kind eq 'base') { return (pick(0, 10, 200, 1234), pick(0, 8, 500)) }
    if ($kind eq 'validate') {
        my $data = pack('v*', map { int rand 300 } 1 .. 20);
        substr($data, 0, 2) = pack('v', length $data) if rand() < 0.5;
        return ($data, pick(0, 0, 2), pick(length $data, 4, 40), $tag);
    }
    die "Unknown kind $kind";
}

# a copy of a value with other addresses
sub clone {
    my $v = shift;
    my $type = reftype $v;
    return $v if not defined $type or blessed $v;
    if ($type eq 'SCALAR' or $type eq 'REF') { my $new = clone($$v); return \$new }
    return [ map clone($_), @$v ] if $type eq 'ARRAY';
    return { map { $_ => clone($$v{$_}) } keys %$v } if $type eq 'HASH';
    return $v;
}

# evaluate an expression or function, and return the lines for the output
sub run_case {
    my ($item, $setup, $set, $args) = @_;
    my ($kind, $code, $sub) = @$item{qw(kind code sub)};
    my $before = join '|', map encode($_, 1), @$args[0 .. ($kind eq 'raw' ? 3 : $#$args)];
    my $self = Image::ExifTool->new;
    # (otherwise ExtractInfo may guess a file type from the value)
    $$self{FILENAME} = '';
    Image::ExifTool::SetByteOrder('MM');
    if (length $setup) {
        package Image::ExifTool;
        eval $setup;
        die "$setup: $@" if $@;
    }
    my $state = state_of($self, $set);
    my $changed = join '|', map encode($_), @$args;
    @warnings = ();
    $@ = $_ = '';
    $error = '';
    my $result;
    {
        local $SIG{ALRM} = sub { die "too slow\n" };
        alarm 5;
        if ($sub) {
            local $SIG{'__WARN__'} = sub { push @warnings, $_[0] };
            my @a = $kind eq 'other' ? ($$args[0], $$args[-1], {}) : ($$args[0], $self);
            $result = eval { $sub->(@a) };
            $error = $@;
        } else {
            $result = evaluate($kind, $code, $self, $args);
        }
        alarm 0;
    }
    $error = '' unless defined $error;
    my $r = length $error && !defined $result ? '!' . message($error) : '=' . encode($result);
    my $text = join("\t", 'c', text($setup), $before, $r) . "\n";
    $text .= join("\t", 'w', map message($_), @warnings) . "\n" if @warnings;
    my $state2 = state_of($self, $set);
    my $changed2 = join '|', map encode($_), @$args;
    if ($state2 ne $state or $changed2 ne $changed) {
        $state2 .= " ARGS=$changed2" if $changed2 ne $changed;
        $text .= join("\t", 's', $state2) . "\n";
    }
    return $text;
}

sub run_cases {
    my ($item) = @_;
    my ($kind, $source, $sub) = @$item{qw(kind code sub)};
    $source = $$item{source} || '' if $sub;
    my @special = special_values($source);
    my %used;
    $used{$1} = 1 while $source =~ /\$(?:\$(?:self|et)|(?:self|et)->)\{\s*['"]?(\w+)['"]?\s*\}/g;
    my @used = sort keys %used;
    # (these have a structure)
    my %fixed = map { $_ => 1 } qw(OPTIONS VALUE TAG_INFO PATH TAG_EXTRA REQ_TAG_LOOKUP EXCL_XMP_LOOKUP FILE_ORDER GROUP0
        RAF DUPL_TAG NEW_VALUE IsWriting PROCESSED BOTH VALUE_CONV);
    my @set = grep { not $fixed{$_} } @used;
    print $out join("\t", 'm', map(text($_), @set)), "\n" if @set;
    my @values = (@special, @common);
    # (all special values first, and then a selection of the others)
    my $total = $count;
    # (code from the command line may not depend on the value)
    $total = 1 if @code and $source !~ /\$(?:val|tag|self)\b/;
    for my $i (0 .. $total - 1) {
        my $setup = $setups[$i % @setups];
        foreach (@set) {
            next if rand() < 0.15;
            my @choice = grep { defined and not ref } rand() < 0.7 && @special ? @special : @members;
            my $v = pick(@choice);
            $v = '' unless defined $v;
            my $text = $v =~ /^(0|-?[1-9]\d{0,8})$/ ? $v : do {
                (my $t = $v) =~ s/([^ -~]|["\$\@\\])/sprintf('\\x{%x}', ord $1)/ge;
                qq("$t");
            };
            $setup .= '; ' if length $setup;
            $setup .= "\$\$self{$_} = $text";
        }
        my $n = $i < @special && $total > @common / 2 ? $i : @special + int rand @common;
        $n = $i if $total >= @values;
        my @args = map clone($_), arguments($kind, \@values, $n, $source);
        # (the second argument of these functions says if the conversion is inverse)
        push @args, pick(undef, 1) if $kind eq 'other';
        my @copy = map clone($_), @args;
        my $text = run_case($item, $setup, \@set, \@args);
        # leave out results that are different each time, such as addresses of references
        print $out $text if run_case($item, $setup, \@set, \@copy) eq $text;
    }
}

foreach my $kind (@kinds) {
    print $out join("\t", 'k', @$kind), "\n";
}
foreach my $item (@exprs) {
    my @places = @{$$item{places}};
    splice @places, 3 if @places > 3;
    print $out join("\t", 'x', $$item{kind}, text($$item{code}), join(' ', @places)), "\n";
    run_cases($item);
}
my %sources;
foreach my $item (@funcs) {
    # the source is only used to find interesting values
    my $cv = B::svref_2object($$item{sub});
    my ($file, $start) = ($cv->FILE, $cv->START->can('line') ? $cv->START->line : 0);
    if (-f $file and $start) {
        $sources{$file} ||= do { open my $fh, '<', $file or die; [ <$fh> ] };
        my $src = '';
        for (my $i = $start - 1; $i < $start + 60 and $i < @{$sources{$file}}; ++$i) {
            $src .= $sources{$file}[$i];
            last if $sources{$file}[$i] =~ /^\}/;
        }
        $$item{source} = $src;
    }
    print $out join("\t", 'f', $$item{kind}, $$item{place}), "\n";
    run_cases($item);
}
