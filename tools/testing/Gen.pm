# SPDX-License-Identifier: GPL-3.0-or-later
#
# Deterministic test data made from ExifTool's own tag tables, for the other
# scripts in this directory.
#
# The conditions and conversions in the tables say which values matter: camera
# models are named in regular expressions, numbers are compared with constants, and
# lookups list the possible values. This module collects them.

package Gen;

use strict;
use warnings;
use B ();

our @maker = (      # common beginning of the model names for some modules
    Canon => 'Canon EOS ', Nikon => 'NIKON ', Pentax => 'PENTAX ', Olympus => 'E-M', FujiFilm => 'FinePix ',
    Panasonic => 'DMC-', Sony => 'DSC-', Samsung => 'SAMSUNG ', Kodak => 'KODAK ', Casio => 'EX-',
    Minolta => 'DiMAGE ', Sigma => 'SIGMA ', Ricoh => 'RICOH ', Leica => 'LEICA ', Apple => 'iPhone ',
);

#------------------------------------------------------------------------------
# loading ExifTool

# Load ExifTool with all its tag tables
# Inputs: 0) directory of ExifTool
sub load {
    my $dir = shift;
    unshift @INC, "$dir/lib";
    no warnings 'once';
    $Image::ExifTool::configFile = '';      # no configuration file
    require Image::ExifTool;
    $Image::ExifTool::VERSION eq '13.69' or warn "This is ExifTool $Image::ExifTool::VERSION, not 13.69\n";
    Image::ExifTool::LoadAllTables();
    # (this adds some tags)
    require Image::ExifTool::Validate;
    # (the time zone of the test machine doesn't matter)
    $ENV{TZ} = 'America/Toronto';
}

# Get names of all tables, by module
# Returns: hash reference: module name => list of table names
sub tables_by_module {
    my %mod;
    no warnings 'once';
    foreach (sort keys %Image::ExifTool::allTables) {
        /^Image::ExifTool::(\w+)/ or next;
        push @{$mod{/^Image::ExifTool::\w+$/ ? 'ExifTool' : $1}}, $_;
    }
    return \%mod;
}

# Get all tag definitions of a table in a fixed order. The list is made only once, since
# definitions of unknown tags are added later.
# Inputs: 0) table reference
# Returns: list of [ tag ID, index, definition, number of definitions with this ID ]
my %tags;
sub tags {
    my $table = shift;
    unless ($tags{$table}) {
        my @out;
        foreach my $id (sort_ids(Image::ExifTool::TagTableKeys($table))) {
            my @list = Image::ExifTool::GetTagInfoList($table, $id);
            push @out, [ $id, $_, $list[$_], scalar @list ] foreach 0..$#list;
        }
        $tags{$table} = \@out;
    }
    return @{$tags{$table}};
}

# Sort tag IDs: numbers first
sub sort_ids {
    my %num = map { $_ => /^-?\d+(\.\d+)?$/ ? 1 : 0 } @_;
    return sort { $num{$b} <=> $num{$a} or ($num{$a} ? $a <=> $b || $a cmp $b : $a cmp $b) } @_;
}

# Name of a subroutine ('' if it is anonymous)
sub sub_name {
    my $code = shift;
    return $code || '' unless ref $code;
    my $gv = B::svref_2object($code)->GV;
    my $name = $gv->STASH->NAME . '::' . $gv->NAME;
    return $name =~ /__ANON__$/ ? '' : $name;
}

#------------------------------------------------------------------------------
# pseudo-random numbers (the same on all computers)

my $state = 1;

sub seed {
    my $h = 5381;
    $h = ($h * 33 + ord $_) & 0xffffffff foreach split //, join '/', @_;
    $state = $h & 0x7fffffff | 1;
    rnd(2) for 1..3;
}

# Get a number from 0 to N-1
sub rnd {
    my $n = shift;
    $state = ($state * 1103515245 + 12345) & 0x7fffffff;
    return +($state >> 8) % $n;
}

sub pick { return $_[rnd(scalar @_)] }

# Random bytes. Small values are more likely since these are more often valid.
sub noise {
    my $len = shift;
    my $d = '';
    while (length $d < $len) {
        my $kind = rnd(8);
        my $n = 1 + rnd(12);
        if    ($kind < 2) { $d .= "\0" x $n }
        elsif ($kind < 4) { $d .= pack 'C*', map { rnd(2) ? rnd(12) : 0 } 1..$n }
        elsif ($kind < 5) { $d .= pack 'C*', map { 32 + rnd(95) } 1..$n }
        elsif ($kind < 6) { $d .= pack rnd(2) ? 'n*' : 'v*', map { rnd(300) } 1..$n }
        else              { $d .= pack 'C*', map { rnd(256) } 1..$n }
    }
    return substr $d, 0, $len;
}

#------------------------------------------------------------------------------
# text form of values

# Inputs of tests keep the difference between numbers and strings:
#   u           undef
#   i12  n1.5   integer, floating point number
#   sTEXT       string
#   &VALUE      reference to a scalar
#   [V,V...]    list
#   {K=V,K=V}   hash, sorted by key
# Control characters, bytes above 0x7e and the characters ,=[]{}|\ are escaped.
sub enc {
    my $v = shift;
    return 'u' unless defined $v;
    if (my $r = ref $v) {
        return '&' . enc($$v) if $r eq 'SCALAR' or $r eq 'REF';
        return '[' . join(',', map enc($_), @$v) . ']' if $r eq 'ARRAY';
        return '{' . join(',', map { esc($_) . '=' . enc($$v{$_}) } sort keys %$v) . '}' if $r eq 'HASH';
        return '*';
    }
    my $f = B::svref_2object(\$v)->FLAGS;
    return 's' . esc($v) if $f & B::SVf_POK;
    return "i$v" if $f & B::SVf_IOK;
    return 'n' . num($v) if $f & B::SVf_NOK;
    return 's' . esc("$v");
}

# Results are compared as they would be printed, so numbers are strings here. Long
# strings are abbreviated: length, checksum and beginning.
sub out {
    my ($v, $level) = @_;
    return 'u' unless defined $v;
    if (my $r = ref $v) {
        $level = ($level || 0) + 1;
        return '*' if $level > 6;
        return '&' . out($$v, $level) if $r eq 'SCALAR' or $r eq 'REF';
        return '[' . join(',', map out($_, $level), @$v) . ']' if $r eq 'ARRAY';
        return '{' . join(',', map { esc($_) . '=' . out($$v{$_}, $level) } sort keys %$v) . '}' if $r eq 'HASH';
        return '*';
    }
    my $s = "$v";
    utf8::downgrade($s, 1) or utf8::encode($s) if utf8::is_utf8($s);
    $s =~ s/\b(HASH|ARRAY|SCALAR|CODE|GLOB|REF)\(0x[0-9a-f]+\)/$1(0x0)/g if $s =~ /\(0x/;
    return 's' . esc($s) if length $s <= 300;
    return 'L' . length($s) . ':' . checksum($s) . ':' . esc(substr $s, 0, 40);
}

# Sum of all bytes and all partial sums, in hexadecimal
sub checksum {
    my $s = shift;
    my ($a, $b) = (1, 0);
    foreach (unpack 'C*', $s) { $a += $_; $b += $a }
    return sprintf '%x-%x', $a % 65521, $b % 65521;
}

sub num {
    my $v = shift;
    foreach (15, 17) { my $s = sprintf "%.${_}g", $v; return $s if $s == $v }
    return "$v";
}

sub esc {
    my $s = shift;
    # (print would write characters as UTF-8 only if there is one above 0xff)
    utf8::downgrade($s, 1) or utf8::encode($s) if utf8::is_utf8($s);
    $s =~ s/([^\x20-\x2b\x2d-\x3c\x3e-\x5a\x5e-\x7a\x7e])/$1 eq '\\' ? '\\\\' : $1 eq "\n" ? '\n' : sprintf('\x%.2x', ord $1)/eg;
    return $s;
}

# Get the value for a text made by enc()
sub dec {
    my $s = shift;
    my $v = _dec(\$s);
    die "bad value: $s\n" if length $s;
    return $v;
}

sub _dec {
    my $s = shift;
    $$s =~ s/^(.)//s or die "missing value\n";
    my $t = $1;
    return undef if $t eq 'u';
    if ($t eq '&') { my $v = _dec($s); return \$v }
    if ($t eq '[') {
        my @l;
        until ($$s =~ s/^\]//) { push @l, _dec($s); $$s =~ s/^,// }
        return \@l;
    }
    if ($t eq '{') {
        my %h;
        until ($$s =~ s/^\}//) {
            $$s =~ s/^([^=]*)=// or die "missing key\n";
            my $k = unesc($1);
            $h{$k} = _dec($s);
            $$s =~ s/^,//;
        }
        return \%h;
    }
    $$s =~ s/^([^,\]\}]*)//;
    my $x = $1;
    return unesc($x) if $t eq 's';
    if ($t eq 'i') { my $i = $x =~ /^-/ ? int($x) : $x + 0; return $i }
    if ($t eq 'n') { return $x + 0.0 }
    die "bad value type $t\n";
}

sub unesc {
    my $s = shift;
    $s =~ s/\\(x(..)|.)/defined $2 ? chr hex $2 : $1 eq 'n' ? "\n" : $1/seg;
    return $s;
}

#------------------------------------------------------------------------------
# strings that match a regular expression

# Parse a regular expression. Handles what is used in ExifTool's tables.
# Returns: list of alternatives, each a list of [ atom, min, max ]. An atom is a
# reference to a list of characters, or a list of alternatives in a hash.
sub re_parse {
    my ($s, $flags) = @_;
    my @alts = ([]);
    while (length $$s) {
        last if $$s =~ /^\)/;
        if ($$s =~ s/^\|//) { push @alts, []; next }
        next if $flags =~ /x/ and $$s =~ s/^\s+//;
        my ($atom, $skip);
        if ($$s =~ s/^\(\?([!=]|<[!=])//) {     # look-around: ignored (the result is checked)
            re_parse($s, $flags);
            $$s =~ s/^\)//;
            next;
        } elsif ($$s =~ s/^\((?:\?[a-z]*:)?//) {
            $atom = { alts => re_parse($s, $flags) };
            $$s =~ s/^\)//;
        } elsif ($$s =~ s/^\[(\^?)((?:\\.|[^\\\]])(?:\\.|[^\\\]])*)\]//s) {
            $atom = re_class($2, $1);
        } elsif ($$s =~ s/^(\\[bBAZzG]|\^|\$)//) {
            next;
        } elsif ($$s =~ s/^\.//) {
            $atom = [ 'a'..'z', '0'..'9' ];
        } elsif ($$s =~ s/^(\\(?:x[0-9a-fA-F]{2}|[0-7]{1,3}|.)|.)//s) {
            $atom = re_class($1, '');
        }
        my ($min, $max) = (1, 1);
        if    ($$s =~ s/^\*//) { ($min, $max) = (0, 3) }
        elsif ($$s =~ s/^\+//) { ($min, $max) = (1, 4) }
        elsif ($$s =~ s/^\?//) { ($min, $max) = (0, 1) }
        elsif ($$s =~ s/^\{(\d+)(,?)(\d*)\}//) {
            ($min, $max) = ($1, $2 ? length $3 ? $3 : $1 + 3 : $1);
        }
        $$s =~ s/^\?//;     # (not greedy)
        push @{$alts[-1]}, [ $atom, $min, $max ];
    }
    return \@alts;
}

# Characters in a class ("a-z\d", or a single character)
sub re_class {
    my ($c, $not) = @_;
    my %set;
    my $prev;
    # (numbers are octal)
    $c =~ s/\\([0-7]{1,3})/sprintf('\x%.2x', oct $1)/eg;
    while ($c =~ /\G(?:\\x([0-9a-fA-F]{2})|\\(.)|(.))/sg) {
        my ($hex, $esc, $chr) = ($1, $2, $3);
        my $ch;
        if (defined $hex) { $ch = chr hex $hex }
        elsif (defined $esc) {
            my %cls = (d => ['0'..'9'], w => ['A'..'Z','a'..'z','0'..'9','_'], s => [' '],
                       D => ['A'..'Z',' ','-'], W => [' ','-','.'], S => ['A'..'Z','a'..'z','0'..'9']);
            if ($cls{$esc}) { $set{$_} = 1 foreach @{$cls{$esc}}; undef $prev; next }
            my %one = ('0' => "\0", n => "\n", r => "\r", t => "\t", a => "\a", e => "\e", f => "\f");
            $ch = defined $one{$esc} ? $one{$esc} : $esc;
        } else { $ch = $chr }
        if ($ch eq '-' and defined $chr and defined $prev and $c =~ /\G(?:\\x([0-9a-fA-F]{2})|\\?(.))/sgc) {
            my $end = defined $1 ? chr hex $1 : $2;
            $set{chr $_} = 1 foreach ord($prev)..ord($end);
            undef $prev;
            next;
        }
        $set{$ch} = 1;
        $prev = $ch;
    }
    return [ sort keys %set ] unless $not;
    my @ok = grep { not $set{$_} } 'A'..'Z', 'a'..'z', '0'..'9', ' ', "\x01", "\0";
    return \@ok;
}

# Make a string for a parsed expression. The number selects the alternatives, so that
# consecutive numbers give all of them.
sub re_string {
    my ($alts, $num) = @_;
    my $alt = $$alts[$$num % @$alts];
    $$num = int($$num / @$alts);
    my $s = '';
    foreach (@$alt) {
        my ($atom, $min, $max) = @$_;
        my $n = $min;
        if ($max > $min) {
            $n += $$num % 2 ? $max - $min : rnd($max - $min + 1);
            $$num = int($$num / 2);
        }
        while ($n-- > 0) {
            $s .= ref $atom eq 'HASH' ? re_string($$atom{alts}, $num) : @$atom ? pick(@$atom) : '';
        }
    }
    return $s;
}

# Get strings that match a regular expression
# Inputs: 0) regular expression, 1) flags, 2) maximum number, 3) optional prefix to try
sub re_samples {
    my ($re, $flags, $max, $prefix) = @_;
    (my $f = $flags || '') =~ tr/imsx//dc;
    return () if $re =~ /[\$\@][\w\{]/;       # (contains a variable)
    my $qr = eval { no warnings; qr/(?$f:$re)/ } or return ();
    my $src = $re;
    my $alts = re_parse(\$src, $f);
    my (@out, %seen);
    for (my $i = 0; $i < $max * 6 and @out < $max; ++$i) {
        my $num = $i;
        my $s = re_string($alts, \$num);
        if (defined $prefix) {
            # (don't repeat words: "Canon EOS " and "EOS 5D")
            my $p = $prefix;
            $p =~ s/\S+\s*$// while $p =~ /(\S+)\s*$/ and $s =~ /\Q$1/i;
            my ($t) = grep { $_ =~ $qr } map { ("$_$s", "$_$s X") } $p, $prefix;
            $s = $t if defined $t;
        }
        $s = " $s" if $s !~ $qr;
        next if $s !~ $qr or $seen{$s}++;
        push @out, $s;
    }
    return @out;
}

#------------------------------------------------------------------------------
# what expressions depend on

my $member = qr/\$(?:\$self|self->|\$et|et->)\{'?(\w+)'?\}/;
my $value = qr/\$(?:val|\$valPt|\$val|_|v|a)\b(?:\[\d+\])?/;
my $regex = qr{m\{((?:[^{}\\]|\\.|\{[^{}]*\})*)\}([a-z]*)|m?/((?:[^/\\]|\\.)*)/([a-z]*)}s;
my $number = qr/-?(?:0x[0-9a-fA-F]+|\d+(?:\.\d+)?)/;

# options that change conversions, with some values
my %option = (
    DateFormat => [ '%Y/%m/%d %H-%M-%S %z', '%s' ], QuickTimeUTC => [ 1 ], StrictDate => [ 1 ], ByteUnit => [ 'Binary' ],
    Unknown => [ 1, 2 ], ExtractEmbedded => [ 1, 3 ], Binary => [ 1 ], CharsetQuickTime => [ 'UTF8', 'Latin' ],
    CharsetPhotoshop => [ 'MacRoman' ], CoordFormat => [ '%.6f', '%+.4f', q(%d %.3f'), '%d-%d-%.2f' ],
    GlobalTimeShift => [ '-1:2:3 4:5:6' ], ListSep => [ ' + ' ], Validate => [ 1 ], CharsetEXIF => [ 'Latin' ],
);

sub add_value {
    my ($facts, $name, @vals) = @_;
    my $list = $$facts{$name} ||= [];
    foreach my $v (@vals) {
        push @$list, $v unless grep { defined $_ ? defined $v && $_ eq $v : not defined $v } @$list;
    }
}

sub number { my $n = shift; return $n =~ /^(-?)0x(.*)/ ? hex($2) * ($1 ? -1 : 1) : $n + 0 }

# functions that only call others with their arguments, or are too general
my $skip = join '|', qw(
    if unless and or not return my while foreach for local
    Warn HandleTag FoundTag ProcessDirectory ExtractInfo ImageInfo Options VPrint GetTagTable Decode Encode
    HDump GetValue GetTagInfo SetByteOrder AddTagToTable Decompose Recompose DoProcessTIFF GetGroup
);

# Get the source of conversions: the expressions, and the code of subroutines and of
# the functions they call
# Inputs: list of values from a tag definition
sub sources {
    my (@out, %done);
    foreach my $conv (grep defined, @_) {
        if (ref $conv eq 'ARRAY') { push @out, sources(@$conv) }
        elsif (ref $conv eq 'HASH') { push @out, sources($$conv{OTHER}) if $$conv{OTHER} }
        else { push @out, ref $conv eq 'CODE' ? deparse($conv) : ref $conv ? () : $conv }
    }
    for (my $i = 0; $i < @out and $i < 12; ++$i) {
        while ($out[$i] =~ /((?:\w+::)*\w+)\s*\(/g) {
            my $name = $1;
            next if $done{$name}++ or $name =~ /^($skip)$/;
            my $full = $name =~ /::/ ? $name : "Image::ExifTool::$name";
            no strict 'refs';
            push @out, deparse(\&$full) if defined &$full;
        }
    }
    return @out;
}

my ($deparser, %deparsed);

sub deparse {
    my $code = shift;
    unless ($deparser) {
        require B::Deparse;
        $deparser = B::Deparse->new;
        $deparser->ambient_pragmas(strict => 'all');
    }
    $deparsed{$code} = eval { $deparser->coderef2text($code) } || '' unless defined $deparsed{$code};
    return $deparsed{$code};
}

# Collect the values that expressions compare something with
# Inputs: 0) hash reference for the results, 1) module name, 2) maximum number of strings
#         for a regular expression, 3-N) source of the expressions
# The hash gets a list of values for each member of the ExifTool object. Options have
# names like "!DateFormat"; other names are "$val", "$format", "$count" and "!order".
# "<NAME" has only values of a member for which comparisons with lt, gt, le and ge differ.
sub facts {
    my ($facts, $module, $max, @src) = @_;
    my %maker = @maker;
    foreach my $src (grep defined, @src) {
        next if ref $src;
        while ($src =~ /($member|$value|\$format)\s*[=!]~\s*$regex/g) {
            my ($what, $name) = ($1, $2);
            my ($re, $flags) = defined $3 ? ($3, $4) : ($5, $6);
            $name = $what =~ /format/ ? '$format' : '$val' unless defined $name;
            my $alts = 1 + ($re =~ tr/|//) * ($re =~ /\?/ ? 2 : 1);
            my $prefix = $name eq 'Model' ? $maker{$module} || '' : undef;
            add_value($facts, $name, re_samples($re, $flags, $alts >= $max ? $max : $alts + 1, $prefix));
        }
        while ($src =~ /(?:$member|(\$count))\s*(?:[!=]=|[<>]=?|&)\s*($number)(?![\w.])/g) {
            my $n = number($3);
            add_value($facts, defined $1 ? $1 : '$count', $n, $n + 1, $n - 1);
        }
        while ($src =~ /(?:$member|(\$format)|$value)\s*(eq|ne|[lg][te])\s*(?:"([^"]*)"|'([^']*)')/g) {
            my ($name, $op, $s) = (defined $1 ? $1 : $2 || '$val', $3, defined $4 ? $4 : $5);
            next if $s =~ /[\$\@]/;
            $s =~ s/\\(?:0|000)/\0/g;
            add_value($facts, $name, $s);
            # (something before and after it)
            next unless $op =~ /^[lg]/ and $s =~ /[1-8]/;
            my $before = $s =~ s/([1-9])/$1 - 1/er;
            add_value($facts, $name, $before, $s =~ s/([1-8])/$1 + 1/er);
            add_value($facts, "<$name", $before, $s);
        }
        while ($src =~ /$member(?!\s*=[^=~])/g) {
            my $name = $1;
            next if $$facts{$name} or $name !~ /[a-z]/ and $name !~ /^(FILE_TYPE|TIFF_TYPE|DIR_NAME)$/;
            # (an array or hash?)
            next if $src =~ /\$(?:\$self|self->)\{'?$name'?\}\s*(?:->\s*)?[\[\{]/ or $src =~ /[\@%]\{?\$\$self\{$name\}/;
            add_value($facts, $name, 1, 0, 20, 300);
        }
        while ($src =~ /(?:Options\(\s*['"]?|\{'?OPTIONS'?\}\{'?)(\w+)/g) {
            add_value($facts, "!$1", @{$option{$1}}) if $option{$1};
        }
        add_value($facts, '!order', 'II', 'MM') if $src =~ /\b(Get(\d\d[us]|Float|Double|Rational|Byte)|SetByte|ReadValue)/;
        # all constants are possible values
        while ($src =~ /(?<![\w.\$\@%\[\{\\])(0x[0-9a-fA-F]+|\d+(?:\.\d+)?)(?![\w.\]\}])/g) {
            my $n = number($1);
            add_value($facts, '$val', $n, $n + 1, $n - 1) unless @{$$facts{'$val'} || []} > 60;
        }
        while ($src =~ /length\(?\s*\$+\w+\)?\s*(?:[!=]=|[<>]=?)\s*(\d+)/g) {
            add_value($facts, '$val', map noise($_), $1, $1 + 1, $1 > 0 ? $1 - 1 : ()) if $1 < 1000;
        }
    }
    return $facts;
}

# Get combinations of values: each value of each member at least once
# Inputs: 0) result of facts(), 1) maximum number
# Returns: list of hash references. The first one is empty.
sub states {
    my ($facts, $max) = @_;
    my @names = sort grep !/^[\$<]/, keys %$facts;
    my @out = ({});
    return @out unless @names;
    foreach my $name (@names) {
        foreach my $v (@{$$facts{$name}}) {
            my %s = map { $_ => pick(@{$$facts{$_}}) } @names;
            $s{$name} = $v;
            push @out, \%s;
        }
    }
    # (mix them so that all members get their share if there are too many)
    if (@out > $max) {
        my $first = shift @out;
        for (my $i = $#out; $i > 0; --$i) { my $j = rnd($i + 1); @out[$i,$j] = @out[$j,$i] }
        @out = ($first, @out[0..$max-2]);
    }
    my %seen;
    return grep { not $seen{enc($_)}++ } @out;
}

# Set the members of an ExifTool object for a test
sub set_state {
    my ($et, $state) = @_;
    $et->Init();
    $$et{FILE_TYPE} = '';   # (always defined while a file is read)
    Image::ExifTool::SetByteOrder('MM');
    foreach (keys %$state) {
        if ($_ eq '!order') { Image::ExifTool::SetByteOrder($$state{$_}) }
        elsif (/^!(.*)/) { $et->Options($1 => $$state{$_}) }
        else { $$et{$_} = $$state{$_} }
    }
}

# Restore the options changed by set_state()
sub reset_options {
    my ($et, $state) = @_;
    $et->ClearOptions() if grep /^!(?!order)/, keys %$state;
}

#------------------------------------------------------------------------------
# raw values

my %range = (
    int8u => [0, 255], int8s => [-128, 127], int16u => [0, 65535], int16s => [-32768, 32767],
    int32u => [0, 4294967295], int32s => [-2147483648, 2147483647], int64u => [0, 18446744073709551615],
    int64s => [-9223372036854775807, 9223372036854775807], int16uRev => [0, 65535], int32uRev => [0, 4294967295],
    ifd => [0, 4294967295], ifd64 => [0, 4294967295],
);

# Format and count of the raw values of a tag, as far as they are known
# Inputs: 0) definition, 1) table
sub format_of {
    my ($info, $table) = @_;
    my $f = $$info{Format} || $$table{FORMAT};
    unless ($f) {
        $f = $$info{Writable};
        $f = $$table{WRITABLE} if not $f or $f =~ /^[012]$/;
        $f = '' if not $f or $f =~ /^[012]$/;
    }
    my $n = $$info{Count};
    $n = $1 if $f =~ s/\[(.*)\]$// and $1 =~ /^(\d+)$/;
    $f =~ s/^var_//;
    # (the default for binary data)
    $f = 'int8u' if not $f and $$table{PROCESS_PROC} and sub_name($$table{PROCESS_PROC}) =~ /::ProcessBinaryData$/;
    return ($f, defined $n && $n =~ /^\d+$/ && $n < 200 ? $n : 1);
}

# One value for a format, as ReadValue returns it
sub value_of {
    my $fmt = shift;
    if (my $r = $range{$fmt}) {
        my $k = rnd(6);
        return $$r[0] if $k == 0;
        return $$r[1] if $k == 1;
        return rnd(5) if $k < 4;
        return $$r[0] + rnd($$r[1] > 65535 ? 100000 : $$r[1] + 1 - $$r[0]);
    }
    if ($fmt =~ /^rational.*u/) { return pick('0', '1', '0.5', '2.8', '0.004', '72', '300', '1.333333333', '35', 'inf', 'undef') }
    if ($fmt =~ /^rational/) { return pick('0', '-1', '0.3333333333', '-2.5', '1', '100', '-0.004', 'inf', 'undef') }
    if ($fmt =~ /^(float|double|extended|fixed)/) { return pick(0, 1.5, -2.25, 0.001, 1234.5678, 3.14159274101257, 1e10, -1e-7) }
    if ($fmt =~ /^(string|utf8|pstring|Int8uText|unicode|ustring)/) { return pick('abc', 'Test 1', '', '12.5', '2023:05:17 12:34:56', 'N') }
    return noise(1 + rnd(16));
}

my @text = (
    '', ' ', 'abc', 'Abc Def 123', '0', '00', '7', ' 7 ', '-12.5', '0.1', '1/250', '100%', 'N', 'n/a', 'inf', 'undef', '0x1F',
    '1e3', '+3', '1 2', '1 2 3', '1 2 3 4', '0 0 0 0', '12 34 56 78 90 12', '255 128 64 32 16 8 4 2 1 0', '1.5 2.5 3.5', '3, 4',
    '-1 -2 -3', '18 28 3.5 5.6', '10/1 20/3', '1;2;3', 'a=b', "one\0two\0", "abc\0\0\0", "\0\0\0\0", 'Canon EOS 5D', '50 mm f/1.8',
    '2023:05:17 12:34:56', '2023:05:17', '12:34:56', '20230517', '20230517123456', '2023-05-17T12:34:56.78+02:00', '230517',
    '2023:05:17 12:34:56.123Z', '0000:00:00 00:00:00', '2023:13:45 25:61:61', '1970:01:01 00:00:00', '12:34:56.5+01:00', '5/17/2023 3:04 PM',
    "caf\xc3\xa9", "\xe9\xff\x80", "\xff\xfeA\0B\0", "\xfe\xff\0A\0B", "line 1\nline 2\r\n", 'http://a.b/c?d=e&f', '<a b="c">&amp;</a>',
    '33.4567', '-118 30 15.5', '43 deg 30\' 12.00" N', 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/ABCDEFGHIJK',
);
my @numbers = (
    0, 1, 2, 3, 5, 7, 8, 10, 15, 16, 31, 32, 64, 100, 127, 128, 200, 255, 256, 511, 1000, 1024, 3600, 4095, 10000, 32767, 32768, 65535, 65536,
    86400, 100000, 16777215, 2147483647, 2147483648, 4294967295, 1684327696, 3767175296, 1099511627776, 9223372036854775807,
    18446744073709551615, -1, -2, -5, -100, -128, -32768, -2147483648,
    0.5, 0.004, 1.25, 2.8, 3.14159265358979, 123.456, 99.95, 1e10, 1.5e-7, 1e20, -0.75, -33.333333333333336, 0.1 + 0.2, 6.02e23,
);

# Get raw values to test the conversions of a tag with
# Inputs: 0) definition, 1) table, 2) 0=a few values, 1=the values from the tag definition,
#         2=also many others, 3) more values to use
sub raw_values {
    my ($info, $table, $all, $more) = @_;
    my ($fmt, $n) = format_of($info, $table);
    my @v = $all ? map typed($_), @{$more || []} : ();
    # values from the lookup, converted back if there is another conversion before it
    my @keys = lookup_keys($$info{PrintConv}, $all ? 2000 : 4);
    @keys = map { my $k = $_; $k, unvalue($info, $k) } @keys if $$info{ValueConv};
    push @v, map typed($_), @keys;
    push @v, map typed($_), lookup_keys($$info{ValueConv}, $all ? 500 : 4);
    # typical values for the format
    my @one = map value_of($fmt), 1 .. ($all ? 12 : 3);
    push @v, @one if $n == 1;
    push @v, map { my $c = $_; $c > 0 ? join ' ', map value_of($fmt), 1..$c : '' } $all ? ($n, $n, $n, $n - 1, $n + 1) : $n if $n > 1;
    push @v, $range{$fmt}[1], $range{$fmt}[0] if $all and $range{$fmt};
    if ($all > 1) {
        push @v, @numbers, @text;
        push @v, map noise($_), 1, 2, 4, 6, 8, 8, 12, 16, 20, 32, 40, 64, 100;
    }
    my ($bin, $list) = (noise(24), [ 1, 'two', '3.5' ]);
    push @v, \$bin if $all or $$info{ConvertBinary};
    push @v, $list if $$info{List} or $all and ref $$info{PrintConv} ne 'HASH';
    my %seen;
    return grep { not $seen{enc($_)}++ } @v;
}

# Turn strings that look like integers into numbers, as they are when read from a file
sub typed { my $v = shift; return $v =~ /^(0|-?[1-9]\d{0,17})$/ ? $v + 0 : $v }

# Keys of a lookup, or combinations of the keys for the items of a list
sub lookup_keys {
    my ($conv, $max) = @_;
    return () unless ref $conv;
    if (ref $conv eq 'ARRAY') {
        my @lists = map [ ref $_ eq 'HASH' ? lookup_keys($_, 50) : (0, 1, 7, 100, 300) ], @$conv;
        my $n = 0;
        $n < @$_ and $n = @$_ foreach @lists;
        $n = $max if $n > $max;
        return map { my $i = $_; join ' ', map { @$_ ? $$_[$i % @$_] : 0 } @lists } 0..$n-1;
    }
    return () unless ref $conv eq 'HASH';
    my @keys = sort_ids(grep !/^(OTHER|BITMASK|Notes|PrintHex|PrintString|PrintInt|PrintSort|SeparateTable)$/, keys %$conv);
    if (@keys > $max) {
        # (evenly distributed, or some random ones)
        my $step = @keys / $max;
        @keys = map $keys[$max < 10 ? rnd(scalar @keys) : $_ * $step], 0..$max-1;
    }
    if (my $bits = $$conv{BITMASK}) {
        my @bits = sort_ids(keys %$bits);
        push @keys, map { 2 ** $_ } grep { /^\d+$/ and $_ < 53 } @bits[0 .. ($max < @bits ? $max - 1 : $#bits)];
        push @keys, 3, 0xff, 0x55, 0x8001, '1 2', '3 0 5';
    }
    push @keys, 0, 1, 99, -1, 12345, 1.5, 'xyz', '1 2' unless $max < 10;
    return @keys, 77;
}

# Make data for a table that is processed by ProcessBinaryData: noise, with possible values
# of the tags at their offsets
# Inputs: 0) table, 1) length, 2) byte order, 3) optional ExifTool object with the members
#         that conditions depend on
sub binary_data {
    my ($table, $len, $order, $et) = @_;
    my $data = noise($len);
    my $old = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder($order);
    my $default = $$table{FORMAT} || 'int8u';
    my $inc = Image::ExifTool::FormatSize($default) || 1;
    my %bits;
    foreach (tags($table)) {
        my ($id, $i, $info, $n) = @$_;
        next unless $id =~ /^\d+(\.\d+)?$/ and ref $info eq 'HASH' and not $$info{SubDirectory};
        # use one of several definitions, and leave some of the noise
        my $use = 0;
        if ($et and $n > 1) {
            local $SIG{__WARN__} = sub { };
            $use = eval { $et->GetTagInfo($table, $id) } || 0;
            next if $use and $use != $info;
        }
        next if $n > 1 and not $use and rnd($n) or rnd(5) == 0;
        my $pos = int($id) * $inc;
        next if $pos >= $len;
        my ($fmt, $count) = format_of($info, $table);
        my @raw = grep { defined and not ref } raw_values($info, $table, 0) or next;
        my $val = pick(@raw);
        if (my $mask = $$info{Mask}) {
            # (several tags share the same bytes)
            next unless $val =~ /^\d+$/ and Image::ExifTool::FormatSize($fmt);
            $bits{$pos} = [ $fmt, 0 ] unless $bits{$pos};
            $bits{$pos}[1] |= ($val << ($$info{BitShift} || 0)) & $mask;
        } else {
            write_value($val, $fmt, $count, \$data, $pos);
        }
    }
    write_value($bits{$_}[1], $bits{$_}[0], 1, \$data, $_) foreach keys %bits;
    Image::ExifTool::SetByteOrder($old);
    return substr $data, 0, $len;
}

# Write a value if it is possible
sub write_value {
    my ($val, $fmt, $count, $dataPt, $pos) = @_;
    local $SIG{__WARN__} = sub { };
    return eval { Image::ExifTool::WriteValue($val, $fmt, $count, $dataPt, $pos) };
}

# Raw value which gives a value that is converted by PrintConv
sub unvalue {
    my ($info, $val) = @_;
    my $inv = $$info{ValueConvInv};
    return () unless defined $inv and ref $inv ne 'ARRAY';
    local $SIG{__WARN__} = sub { };
    my $raw;
    no warnings;
    if (ref $inv eq 'CODE') {
        $raw = eval { &$inv($val, bless({ OPTIONS => { } }, 'Image::ExifTool')) };
    } else {
        my $self = bless { OPTIONS => { } }, 'Image::ExifTool';
        $raw = eval "package Image::ExifTool; $inv";
    }
    return defined $raw && !ref $raw ? $raw : ();
}

# Make a structure with some value for each field
# Inputs: 0) definition of the structure, 1) nesting level
sub struct_value {
    my ($struct, $level) = @_;
    return 'text' unless ref $struct eq 'HASH';
    my %val;
    foreach my $id (sort keys %$struct) {
        my $info = $$struct{$id};
        next if ref $info ne 'HASH' or $id =~ /^(NAMESPACE|TYPE|STRUCT_NAME|NOTES|GROUPS|SORT_ORDER)$/;
        my $v;
        if ($$info{Struct}) {
            next if $level > 3;
            $v = struct_value($$info{Struct}, $level + 1);
        } else {
            my @v = grep { not ref $_ } raw_values($info, { }, 0), 'some text', '12';
            $v = pick(@v);
        }
        $val{$id} = $$info{List} ? [ $v, $v ] : $v;
        $val{"$id-de"} = "de $v" if $$info{Writable} and $$info{Writable} eq 'lang-alt' and not ref $v;
    }
    return \%val;
}

1;
