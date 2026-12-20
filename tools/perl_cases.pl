#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write test cases for the parts of Perl that are implemented in crates/exifx/src/perl, and
# for functions of ExifTool that are called from tag tables: random arguments, and what real
# Perl does with them.
#
# Usage: perl_cases.pl [-s N] DIR [COUNT [SEED [NAME...]]]
#
# Creates DIR/NAME.txt for each kind of test, with the special cases listed here and COUNT
# random ones. -s writes only one of N cases, selected at random. The original ExifTool must be in
# the directory EXIFTOOL_DIR. To run the tests with more cases:
#
#   tools/perl_cases.pl /tmp/cases 100000 7
#   EXIFX_PERL_CASES=/tmp/cases cargo test --test perl_lib
#
# The files in crates/exifx/tests/data were made with:
#
#   tools/perl_cases.pl -s 10 crates/exifx/tests/data 1000
#
# Each line is a test, with fields separated by tabs: the arguments, "=", the results, and
# "w" with the last warning if there was one. If there was an error, the only result is "!"
# followed by the message. Values are written with their type:
#
#   u         undef
#   i123      integer
#   n400...   floating point number, as 16 hexadecimal digits
#   sTEXT     string: other than printable ASCII characters are written as \xNN
#   rVALUE    reference to a value
#   a\(V\,V\)   reference to an array, and h\(K\,V\,K\,V\) to a hash
#   o         the ExifTool object
#
# For functions of ExifTool, the arguments start with the name of the function and a hash of
# options, and if the function changes its arguments, "~" and all of them follow the results.

use strict;
use warnings;
use B ();
use POSIX ();
use Scalar::Util qw(looks_like_number);
use Time::Local ();

$^W = 1;
my $one_of = 1;
@ARGV > 1 and $ARGV[0] eq '-s' and (undef, $one_of) = splice(@ARGV, 0, 2);
my ($dir, $count, $seed, @names) = @ARGV;
defined $dir or die "Usage: perl_cases.pl [-s N] DIR [COUNT [SEED [NAME...]]]\n";
$count = 1000 unless defined $count;
srand(defined $seed ? $seed : 1);

my %tests = (
    num     => \&num_cases,
    sprintf => \&sprintf_cases,
    pack    => \&pack_cases,
    unpack  => \&unpack_cases,
    time    => \&time_cases,
    convert => \&convert_cases,
    date    => \&date_cases,
    shift   => \&shift_cases,
    strptime => \&strptime_cases,
    inverse => \&inverse_cases,
    values  => \&values_cases,
    makers  => \&makers_cases,
    cameras => \&cameras_cases,
);

my $dir_of_exiftool = $ENV{EXIFTOOL_DIR};
if (defined $dir_of_exiftool) {
    unshift @INC, "$dir_of_exiftool/lib";
    require Image::ExifTool;
}

POSIX::setlocale(POSIX::LC_ALL(), 'C');

my ($fh, $warning);
$SIG{__WARN__} = sub { $warning = $_[0] };

#------------------------------------------------------------------------------
# writing the cases

sub encode {
    my ($v, $untyped) = @_;
    return 'u' unless defined $v;
    if (my $type = ref $v) {
        return 'r' . encode($$v, $untyped) if $type eq 'SCALAR';
        return 'a\\(' . join('\\,', map { encode($_, $untyped) } @$v) . '\\)' if $type eq 'ARRAY';
        return 'h\\(' . join('\\,', map { encode($_), encode($$v{$_},
            $untyped) } sort keys %$v) . '\\)' if $type eq 'HASH';
        return 'o';
    }
    my $flags = $untyped ? B::SVf_POK : B::svref_2object(\$v)->FLAGS;
    # the result of a comparison is both a string and a number
    return 'i1' if $v eq '1' and $flags & B::SVf_POK and $flags & B::SVf_IOK and $flags & B::SVf_NOK;
    unless ($flags & B::SVf_POK) {
        return "i$v" if $flags & B::SVf_IOK;
        return 'n' . unpack('H16', pack('d>', $v)) if $flags & B::SVf_NOK;
    }
    utf8::encode($v) if utf8::is_utf8($v);
    $v =~ s/([^\x20-\x5b\x5d-\x7e])/sprintf('\\x%.2x', ord $1)/ge;
    return "s$v";
}

sub is_number {
    my $v = \$_[0];
    return (defined $$v and not ref $$v and not B::svref_2object($v)->FLAGS & B::SVf_POK);
}

# remove what depends on the source from a message
sub clean {
    my ($msg, $keep_name) = @_;
    $msg =~ s/ at (?:\(eval \d+\)|\S+) line \d+(?:, <\w+> line \d+)?\.\n.*//s;
    $msg =~ s/^(Use of uninitialized value) \S+ in/$1 in/ unless $keep_name;
    return $msg;
}

# run a test, and write it
sub case {
    my ($sub, @args) = @_;
    return if rand($one_of) >= 1;
    my @in = map { encode($_) } @args;
    undef $warning;
    my @out = eval { $sub->(@args) };
    my @res = $@ ? '!' . substr(encode(clean($@)), 1) : map { encode($_) } @out;
    push @res, 'w' . encode(clean($warning)) if defined $warning;
    print $fh join("\t", @in, '=', @res), "\n";
}

# run a function of ExifTool. "$et" stands for the ExifTool object in the arguments, and "@" before
# the name for list context.
sub call {
    my ($name, $options, @args) = @_;
    return if rand($one_of) >= 1;
    my $et = Image::ExifTool->new;
    $et->Options(KeepUTCTime => undef, SystemTimeRes => 0);
    $et->Options($_ => $$options{$_}) foreach sort keys %$options;
    Image::ExifTool::SetByteOrder($$options{ByteOrder}) if $$options{ByteOrder};
    foreach (@args) {
        my $copy = $_; # (a number becomes a string if it is compared)
        $_ = $et if defined $copy and $copy eq '$et';
    }
    my @in = map { encode($_) } $name, $options, @args;
    my @before = map { encode($_, 1) } map { my $copy = $_ } @args;
    my @numbers = map { my $copy = $_; is_number($_) ? 0 + $copy : undef } @args;
    undef $warning;
    Image::ExifTool::SetWarning(undef);
    no strict 'refs';
    # (the second date uses the offset from the first one)
    my @out = eval {
        $name eq 'ConvertDateTime2' ? map { scalar $et->ConvertDateTime($_) } @args[1, 2] :
            $name =~ /^\@(.*)/ ? &{"Image::ExifTool::$1"}(@args) : scalar &{"Image::ExifTool::$name"}(@args)
    };
    # (exifx returns what it has read before that)
    return if $@ and $@ =~ /^'x' outside of string in unpack/;
    my @res = $@ ? '!' . substr(encode(clean($@)), 1) : map { encode($_) } @out;
    $warning = Image::ExifTool::GetWarning() unless defined $warning;
    # (it isn't a change if a number becomes a string or an integer because it is used as one)
    push @res, '~', map { encode($_) } @args if grep {
        my $same = (defined $numbers[$_] and defined $args[$_] and $numbers[$_] == $args[$_]);
        !$same and encode($args[$_], 1) ne $before[$_]
    } 0 .. $#args;
    push @res, 'w' . encode(clean($warning, 1)) if defined $warning;
    print $fh join("\t", @in, '=', @res), "\n";
}

#------------------------------------------------------------------------------
# random values

sub pick { return $_[rand @_] }

sub random_bytes {
    my $n = shift;
    return join '', map { chr rand 256 } 1 .. $n;
}

my @odd_numbers = (0, 1, -1, 0.5, -0.5, 1.5, 2.5, 255, 256, 65535, 65536, 2**31, 2**32, 2**53, 2**63, 2**64, 1e15,
    1e16, 1e20, -1e20, 1e100, 1e-5, 1e-7, 9223372036854775807, 9223372036854775808, 18446744073709551615,
    -9223372036854775808, 9**9**9, -9**9**9, -sin(9**9**9), 0.1 + 0.2, 1/3, 5e-324, 1.7976931348623157e308, -0.0 * 1);
my @odd_strings = ('', ' ', '0', '00', '0.0', '1.50', '3abc', 'abc', ' 12', '12 ', "12\n", '+5', '-5', '--5', '1e3',
    '1e', '1e+', '.5', '5.', '.', '-.5e-3x', '0x1f', '0 but true', 'inf', '-Infinity', 'info', 'nan', 'nanx', '-nan',
    '+inf', '1_000', '1,5', '9223372036854775807', '9223372036854775808', '18446744073709551615',
    '18446744073709551616', '-9223372036854775808', '-9223372036854775809', '9007199254740993', '1e20', '-1e20',
    '3.99999999999999999999', "1\0", "\0", "\xe9", "a\nb\r\\\x01\x7f", '0' x 30 . '1',
    '123456789012345678901234567890', '1e400', '1e-400');

sub random_number {
    my $type = int rand 9;
    return pick(@odd_numbers) if $type == 0;
    return int(rand 20) - 5 if $type <= 2;
    return int(rand(2**32)) - 2**31 if $type == 3;
    return unpack('q', random_bytes(8)) if $type == 4;
    return unpack('Q', random_bytes(8)) if $type == 5;
    return rand(1000) - 200 if $type == 6;
    return (rand(2) - 1) * 10**(rand(60) - 30) if $type == 7;
    my $n = unpack('d', random_bytes(8)); # any double
    return $n == $n ? $n : 0;
}

sub random_scalar {
    my $type = int rand 12;
    return random_number() if $type < 7;
    return pick(@odd_strings) if $type == 7;
    return '' . random_number() if $type == 8;
    return sprintf('%.*g%s', 1 + rand(20), random_number(), pick('', '', '', ' ', 'x', "\n", 'e5')) if $type == 9;
    return random_bytes(rand 12) if $type == 10;
    return undef;
}

#------------------------------------------------------------------------------

my %operators = (
    (map { $_ => "\$_[0] $_ \$_[1]" } qw(+ - * / % ** << >> & | ^ == != < > <= >= <=>)),
    neg => '-$_[0]',
    not => '~$_[0]',
    int => 'int($_[0])',
    abs => 'abs($_[0])',
    hex => 'hex($_[0])',
    oct => 'oct($_[0])',
    inc => 'my $v = $_[0]; ++$v; $v',
    dec => 'my $v = $_[0]; --$v; $v',
    num => '0 + $_[0]',
    str => '"$_[0]"',
    is_number => 'Scalar::Util::looks_like_number($_[0]) ? 1 : 0',
);
my @unary = grep /[a-z]/, sort keys %operators;
my @binary = grep !/[a-z]/, sort keys %operators;

# arguments: name of the operator, operands
sub num_cases {
    require Scalar::Util;
    my $run = sub {
        my $op = shift;
        # (the code is compiled every time, because Perl reuses the result of the previous
        # negation if the operand is a strange string)
        my $code = eval "sub { $operators{$op} }" or die $@;
        my $res = $code->(@_);
        # (these warnings aren't given by the tested functions)
        undef $warning if $op =~ /^(neg|not|inc|dec)$/ and defined $warning and $warning !~ /^Lost/;
        undef $warning if $op eq 'str';
        return $res;
    };
    # The result for an undefined value and a large integer depends on the kind of assignment, and
    # "info" gives a warning only the first time that it is used.
    my $unlike_perl = sub {
        my ($op, @args) = @_;
        return 1 if $op =~ /^[-+*]$/ and grep !defined, @args;
        return grep { defined and /^\s*[-+]?(inf|nan)\S/i and !/^-?infinity$/i } @args;
    };
    my @values = (@odd_numbers, @odd_strings, undef, '10.0', '1e1', '1.5e1', '-0', '-0.0', '0e0', '1e18', '1.0e18',
        '1e19', '-1e19', 'Az', 'zz', 'a9', 'Zz', 'zZ9', 'a-b', '0x1F', '0b101', '0o17', 'x1f', 'b11', '1F', '017',
        '0b', '0x', '08', '1__0', '1_', '0xffffffffffffffffff', '0b12', ' 0x1f', '-0x1f', '1.#INF', '1.#IND', 'nanq',
        'nan(123)', 'infinite', 'infinity', 'INF ', "\t12", "\x0b12", "12\t ", "1 2", '- 5', '+-5', '-+5', '- -5',
        '1e5x', '1.e5', '.e5', '1e5.5', '1e99999', '-1e-99999', '0.1', '0.30000000000000004', 9007199254740993,
        -9007199254740993, 2**62, 4611686018427387904, -1e18);
    foreach my $v (@values) {
        case($run, $_, $v) foreach @unary;
    }
    my @few = (0, 1, -1, 2, 3, -3, 0.5, 7.9, -7.9, 63, 64, 65, 1e19, -1e19, 9223372036854775807,
        -9223372036854775808, 18446744073709551615, 9**9**9, -sin(9**9**9), 1e300, '3abc', '10.0', '1e1', '-7', '',
        undef, 'nan', '0.1');
    foreach my $a (@few) {
        foreach my $b (@few) {
            foreach (@binary) {
                next if $unlike_perl->($_, $a, $b) or $count < 1000 && rand(12) > 1;
                case($run, $_, $a, $b);
            }
        }
    }
    for (my $i = 0; $i < $count; ++$i) {
        case($run, pick(@unary), random_scalar());
        my @args = (pick(@binary), random_scalar(), random_scalar());
        case($run, @args) unless $unlike_perl->(@args);
        case($run, pick(qw(+ - *)), unpack('q', random_bytes(8)) >> rand(64), unpack('q',
            random_bytes(8)) >> rand(64));
        @args = (pick(qw(% ** << >>)), random_scalar(), pick(int(rand 80) - 10, rand(80) - 10, random_number()));
        case($run, @args) unless $unlike_perl->(@args);
        case($run, 'str', random_number());
        # doubles with integer values
        case($run, pick(qw(+ - * / % **)), map { pick(1, -1) * int(2 ** rand(66)) * pick(1, 1, 0.5) } 0, 1);
    }
}

sub sprintf_cases {
    my $run = sub { my $fmt = shift; sprintf($fmt, @_) };
    # flags and invalid formats
    foreach my $f ('%', 'abc%', '%z', '%y', '%-', '%5', '%.', '%5.3', '%l', '%hf', '%v', '%*', '%.*', '%*1', '%*1d',
        '%*0$d', '%1$', '%0$s', '%v%', '%v%d', '%*z%d', '%-5z%d|', '%*%|', '%h%', '%05%|', '%-5%|', '%.0%|', "%\0",
        "%\xe9", "a\xe9%d", '%n', '%99999999999$d', '%4611686018427387904$d', '%4611686018427387904d',
        '%.3000000000f', '%2$s %1$s', '%2$s %s', '%1$s%s%s', '%3$s', '%1$s', '%s', '%%', '%5d %n', '%2$*1$d|',
        '%*2$d|', '%2$.*1$f', '%-*d|', '%.*f', '%.*d', '%-+5d|', '%#0+ -5d|', '% +d', '%+ d', '%  d', '%00005d',
        '%hhd', '%hhu', '%hd', '%hu', '%ld', '%lld', '%qd', '%Ld', '%Vd', '%zd', '%td', '%jd', '%hc', '%ls', '%lf',
        '%Lf', '%qf', '%hhf', '%D', '%U', '%O', '%hD', '%i', '%F')
    {
        case($run, $f, @$_) foreach [], [5], [-7, 3.14159], ["65", "2", 9];
    }
    # vectors
    foreach my $f ('%vd', '%v02x', '%*vd', '%0*v8b', '%v-3d|', '%-v3d|', '%-3vd|', '%3vd|', '%v3d|', '%+vd', '%v+d',
        '%vvd', '%vs', '%v.3d', '%vf', '%#vo', '%#vX', '%*v02x', '%*v*d', '%v*d', '%v*2$d', '%*v*vd', '%v00x',
        '%v0*d', '%v 3d', '%*2$vd', '%2$vd', '%0v5d', '%v05.3d', '%#v.0o', '%+v3d', '% v3d', '%vhhd', '%v0-5d',
        '%v5$d', '%vi', '%vu', '%vB')
    {
        case($run, $f, @$_) foreach ['1.22.333'], [':', "\0AB"], ['', ''], [-6, "\xff"], [undef, 'a', 'b'];
    }
    # characters
    case($run, @$_) foreach ['%c', 65], ['%c', 255], ['%c', 256], ['%c', 300], ['%5c|', 300], ['%-5c|', 0xe9],
        ['%05c|', 65], ['%.0c|', 65], ['%c', -1], ['%c', 1e20], ['%c', 2**62], ['%c', 0x110000], ['%c', 0xd800],
        ['%c', 9**9**9], ['%c', '65abc'], ["\xe9%s%c%s", "\xe9", 300, "\xe8"], ['%5s%c|', "\xe9", 300], ['%c%5s|',
        300, "\xe9"], ['%c%-5s|', 300, "\xe9"], ['%c%.1s|', 300, "\xe9\xe9"], ['%c%*vd|', 300, "\xe9", "\xe9\xe9"],
        ['%c%c', 300, 0xe9], ['%c%z', 300], ['%5s|', 'ab'], ['%-5s|', 'ab'], ['%05s|', 'ab'], ['%.1s|', 'ab'],
        ['%5.1s|', 'ab'], ['%.0s|', 'ab'], ['%.s|', 'ab'];
    # each conversion with each kind of number
    foreach my $f ('%d', '%u', '%x', '%#X', '%o', '%#o', '%b', '%#B', '%s', '%e', '%f', '%g', '%G', '%.0f', '%.15g',
        '%a') {
        case($run, $f, $_) foreach @odd_numbers, @odd_strings, undef;
    }
    for (my $i = 0; $i < $count; ++$i) {
        my $f = '';
        for (;;) {
            $f .= pick('', '', '', ' ', 'x', "\xe9\n") . '%';
            $f .= int(rand 4) . '$' if rand(12) < 1;
            $f .= join '', map { pick('-', '+', ' ', '0', '#') } 1 .. pick(0, 0, 0, 1, 1, 2, 3);
            $f .= pick('v', '*v', '*1$v') if rand(20) < 1;
            $f .= pick('', '', '', int(rand 30), int(rand 30), '*', '*2$');
            $f .= '.' . pick('', '0', '00', '*', int(rand 5), int(rand 20), int(rand 40), '05') if rand(2) < 1;
            $f .= pick('h', 'hh', 'l', 'll', 'q', 'L', 'V', 'z', 't', 'j') if rand(8) < 1;
            $f .= pick(qw(d d d i u x X o b B e E f f f g g G a A s s c %), chr rand 128);
            last if rand(3) < 2;
        }
        next if $f =~ /%[^%]*p/;    # (the address isn't predictable)
        my @args = map { random_scalar() } 1 .. pick(1, 1, 1, 1, 2, 2, 3, 0);
        next if $f =~ /\$/ and grep { defined and $_ eq '1e400' } @args; # (this changes when it is used)
        if ($f =~ /\*/) {   # (don't make fields too long)
            no warnings;
            foreach (@args) { my $n = $_; $_ = int(rand 100) - 50 if abs($n || 0) > 50 }
        }
        case($run, $f, @args);
    }
}

#------------------------------------------------------------------------------

my @templates = ('', 'a', 'a*', 'a5', 'a0', 'A5', 'A*', 'Z*', 'Z3', 'Z5', 'Z', 'Z0', 'a2 a2', 'b8', 'B8', 'b*', 'B*',
    'b3', 'B12', 'b0', 'H*', 'h*', 'H', 'H2', 'H3', 'h5', 'H8', 'H0', 'c*', 'C*', 'C3', 'C0C*', 'W*', 'U*', 'C0U*',
    'U0U*', 'U0C*', 'a U a', 'a U0 U a', 'U C0 a*', 'U n', 'U C0 n', 'W n', 'a W a', 'n*', 'N*', 'v*', 'V*', 's*',
    'S*', 'l*', 'L*', 'q*', 'Q*', 'j*', 'J*', 'i*', 'I*', 'l!*', 'L!*', 'i!', 's!', 's>l>', '(sl)>', '(s l<)>',
    '(s)<', 's<>', 'n<', 'a!', 'n!*', 'v!*', 'N!*', 'V!*', 's!!', 'w*', 'w', 'w2', 'f*', 'd*', 'f>*', 'd>*', 'F*',
    'x', 'x3', 'x0', 'x*', 'a x2 a', 'a X a', 'X', 'a2 X3', 'a x!4 a', 'a5 X!4 a', 'x!', 'a x!0', 'a4 X!0', 'X0',
    'X*', '@5', 'a @5 a', 'a5 @2 a', 'a5 @0', '@', '@*', 'a(a@3)2', 'a (a .)2', 'a5 .', 'a (a5 .2)', 'a (a5 .*)',
    'a (a5 .0)', 'a5 .0', '(a2)*', '(a N)*', '(a)3', '(a)0', '(a)', '((a)2 n)2', '(X a)2', 'n/a*', 'n/a5', 'n/Z*',
    'n/A*', 'C/a', 'C/Z', 'n/N*', 'n/N2', 'n/N5', 'n/N', 'n/(a n)*', 'n/(a2)3', 'a/a*', 'A5/a*', 'w/a', 'n/',
    'n/a* a', 'n/a* n/a*', '/a', 'n/x3', 'n/C0', 'n/a0', 'n/@3', 'u/a*', 'n/a3', 'u', 'u*', 'u3', 'u4', 'u100',
    'u63', 'u64', '%8C', '%32C*', '%C*', '%64N*', '%128N*', '%3b*', '%8a*', '%16n* a', '%32d*', '%16A', '%8w',
    '%8H*', '%8u', '%3x', '%32W*', '%32U*', '%32c*', '%33c*', '%65c*', '%8C/a', 'y', 'N,n', 'N,,n', 'a[2]a', 'a[N]a',
    'x[N n]a', 'x[N', '(a', 'a)', 'a[2x]', 'a[x!8]a', 'x[U]a', 'x[w]a', 'x[@2]a', 'x[a*]a', 'x[C2(n)2]a', 'x[u]',
    'x[X]', 'x[N X2]a', '(2)', '(a)(2)', 'a-1', 'a999999999999999999', 'a9999999999999999999', "a#comment\na",
    'a#comment', ' a a ', 'C / a', "C#x\n/ a", 'C2/a', '(C/a)2', 'C/@', 'C/x a', 'C/(a2)', 'C/(a2)*', 'c/a', 'x/a',
    '@1/a', 'C/a C/a', '(a2 x)*', 'a* a', '.', 'a2 .', 'a2 .*', 'x(a .)2 .', 'x(a .2)2', 'x(a @0 a)2', 'x(a @3 a)2',
    '.!', '@!2 a', 'x!4 a', 'a3 X!2 a', 'a3 x0 a', 'a@a', 'b3a', 'H3a', 'H2' x 5, 'nCC', 'VVvaa8aa8a', 'x5Nn',
    'H8H4H4H4H12', 'NCnNnN', 'Na4Nnn', 'x4vx4v', 'C6c', 'nnn*', 'v2C*', 'QQx', 'a4CCn', 'C[*]', '(C)[x2]');

# Is this a template where a large number in the data could give an endless loop?
sub is_endless {
    my $t = shift;
    return ($t =~ m{/\s*[(.]} and ($t =~ tr{/}{} > 1 or $t !~ m{[cC]\S?\s*/}));
}

sub random_template {
    my $level = shift;
    my $t = '';
    foreach (1 .. 1 + rand 4) {
        if ($level < 3 and rand(10) < 1) {
            $t .= '(' . random_template($level + 1) . ')' . pick('', '', '<', '>');
        } else {
            $t .= pick(split //, 'aAZbBhHcCWUsSlLqQjJiInNvVfdFwuxX@.');
            $t .= pick('', '', '', '', '', '', '<', '>', '!');
        }
        $t .= pick('', '', '', '', '*', '*', 0, 1, 1 + int(rand 3), 1 + int(rand 9), '[2]', '[N]', '[a3n]');
        $t .= '/' if rand(20) < 1;
        $t .= ' ' if rand(4) < 1;
    }
    return $t;
}

sub pack_cases {
    my $run = sub { my $t = shift; pack($t, @_) };
    foreach my $t (@templates) {
        next if $t =~ /9999/;
        case($run, $t, @$_) foreach [], ['abc', 2, 'def'], [1, 2, 3, 4, 5, 6], [65, 200, 300, -1], ["\xe9", 300,
            "\xe8"];
        case($run, $t, '01110110011') unless $t =~ /^\./; # (a number used as an offset must be small)
    }
    foreach my $t (qw(c C n N v V s S l L q Q j J i I w f d F U C0U W a A5 H* b*)) {
        case($run, $t, $_) foreach @odd_numbers, @odd_strings, undef, '123456789012345678901234567890', '1' x 40;
    }
    for (my $i = 0; $i < $count; ++$i) {
        my $t = random_template(0);
        case($run, $t, map { my $v = random_scalar(); $t =~ /\./ ? int(rand 20) - 4 : $v } 1 .. rand(7));
    }
}

sub unpack_cases {
    my $run = sub { my ($t, $data, $scalar) = @_; $scalar ? scalar(unpack($t, $data)) : unpack($t, $data) };
    my @data = ('', 'a', 'abcdefghijklmnop', "\1\2\3\4\5\6\7\x08\x09\x0a\x0b", "\xff" x 17, "3abcdef \0 \n",
        "\3ab \0\2\xe9\xc3\xa9", "\0\0\x80?\0\0\0\0\0\0\xf0?", "\x81\0\x7f\x81",
        "\xff\xff\xff\xff\xff\xff\xff\xff\xff\x7f\1", "#86)C\n#9&5F\n!9P``\n",
        "\xc3\xa9\xe2\x98\xba\xe9abc\xc0\x80\xed\xa0\x80\xe2\x98");
    foreach my $t (@templates) {
        case($run, $t, pick(@data), $_) foreach 0, 0, 0, 0;
        case($run, $t, pick(@data), 1) unless $t =~ /^%8w/; # (this returns 2 values in Perl)
    }
    # malformed UTF-8
    case($run, 'C0U*', $_) foreach "\xc3\xa9", "\xe9", "\xe9abc", "\xe2\x98", "\xe2\x98a", "\x80\x80a", "\xc0\x80a",
        "\xe0\x80\x80a", "\xed\xa0\x80a", "\xf4\x90\x80\x80a", "\xf8\x88\x80\x80\x80a",
        "\xfe\x80\x80\x80\x80\x80\x80a", "\xfe\x82\x80\x80\x80\x80\x80a", "\xff" . "\x80" x 12 . 'a',
        "\xff\x80\x81" . "\x80" x 10, "\xff\x81" . "\x80" x 11, "\xff\x90" . "\x80" x 11, "\xef\xbf\xbfa",
        "\xc1\xbfa", "\xf0\x8f\xbf\xbfa", "\xf0\x90", "\xfe\x83", "\xe2\x98\xe2\x98\xbax", "\xff" x 20;
    for (my $i = 0; $i < $count; ++$i) {
        my $t = random_template(0);
        next if is_endless($t);
        my $data = pick(random_bytes(rand 40), random_bytes(rand 40), join('', map { chr rand 4 } 1 .. rand 40),
            'some text  ', "text\0 \n \0", pack('C0U*', map { pick(65, 0xe9, 0x263a, 0x1f600) } 1 .. rand 10));
        utf8::downgrade($data); # ("U*" without arguments is like "U0")
        case($run, $t, $data, pick(1, 0, 0));
    }
}

#------------------------------------------------------------------------------

# arguments: name of the function, time zone, arguments of the function
sub time_cases {
    my $run = sub {
        my ($name, $tz, @args) = @_;
        $ENV{TZ} = $tz;
        POSIX::tzset();
        return gmtime($args[0]) if $name eq 'gmtime';
        return localtime($args[0]) if $name eq 'localtime';
        return scalar localtime($args[0]) if $name eq 'text';
        return Time::Local::timegm(@args) if $name eq 'timegm';
        return Time::Local::timelocal(@args) if $name eq 'timelocal';
        return POSIX::strftime(shift(@args), @args);
    };
    my @zones = ('America/New_York', 'Europe/London', 'Asia/Kolkata', 'Australia/Lord_Howe', 'America/St_Johns',
        'UTC', 'America/Sao_Paulo', 'Asia/Kathmandu', 'EST5EDT,M3.2.0,M11.1.0', 'XYZ-3:30', '<+07>-7',
        'NZST-12NZDT,M9.5.0,M4.1.0/3', '');
    foreach my $t (0, 1.5, -1.5, -1, 2**31, 2**33, 1e12, 253402300799, 253402300800, -62135596800, -62167104000,
        -62167104001, -62167219200, -62167219201, -1e11, -1e12, 1e15, -1e15, 67767976233316800, 67767976233316808,
        1e17, -1e17, -67768100567755208, 'abc', undef, 9**9**9, -9**9**9, -sin(9**9**9), '12abc', '1e9')
    {
        case($run, 'gmtime', '', $t);
        case($run, $_, 'America/New_York', $t) foreach 'localtime', 'text';
    }
    my @day = (0, 0, 0, 1, 0);
    # (what is done with a year above 75 depends on the current year)
    foreach my $a ([@day, 1970], [@day, 70], [@day, 20], [@day, 0], [@day, 100], [@day, 999], [@day, 1000], [@day,
        -1], [@day, 40000], [@day, 2**31], [@day, '9999999999'], [@day, '2000 '], [@day, '0000'], [0, 0, 0, 29, 1,
        2023], [0, 0, 0, 29, 1, 2024], [0, 0, 0, 29, 1, 2100], [0, 0, 0, 29, 1, 2000], ['00', '00', '00', '00', '00',
        '0000'], [0, 0, 0, '00', 0, 2000], [0, 0, 0, 32, 0, 2000], [0, 0, 0, 31, 3, 2000], [0, 0, 0, 1, -1, 2000],
        [0, 0, 0, 1, 12, 2000], [0, 0, 24, 1, 1, 2000], [0, 60, 0, 1, 1, 2000], [60, 0, 0, 1, 1, 2000], [59.5, 0, 0,
        1, 1, 2000], ['59.75', 0, 0, 1, 1, 2000], [-1, 0, 0, 1, 1, 2000], [0, 0, -1, 1, 1, 2000], [0, 30, 2, 10, 2,
        2024], [0, 30, 1, 3, 10, 2024], [0, 30, 2, 3, 10, 2024], [0, 0, 0, 6, 3, 2025], [0, 45, 1, 6, 9, 2024])
    {
        case($run, 'timegm', '', @$a);
        case($run, 'timelocal', $_, @$a) foreach 'America/New_York', 'Australia/Lord_Howe', 'UTC';
    }
    my $all = '%Y-%m-%d %H:%M:%S %a %A %b %B %C %D %e %F %h %I %j %M %p %R %r %T ' .
        '%U %u %V %W %w %X %x %y %G %g %c %n%t%%|';
    foreach my $a ([70, 70, 30, 40, 13, 100], [-1, -1, -1, 0, -1, 100], [60, 59, 23, 31, 11, 99], [61, 59, 23, 31,
        11, 99], [0, 0, 0, 29, 1, 101], [0, 0, 0, 29, 1, 100], [0, 0, 0, 31, 11, 100], [0, 0, 12, 1, 0, 100, 5, 5,
        1], [1.9, 0, 0, '1x', 0, 100], [0, 0], [0, 0, 0, 1, 0, 100, 0, 0, 0, 0])
    {
        case($run, 'strftime', 'UTC', $all, @$a);
    }
    case($run, 'strftime', 'UTC', $_, 0, 0, 0, 1, 0, 100) foreach '', "a\0b", 'x' x 100, '%A' x 40, '%%', 'abc';
    for (my $i = 0; $i < $count; ++$i) {
        my $tz = pick(@zones);
        my $t = pick(int(rand(2**32)), int(rand(2**32)), int(rand(2**34)) - 2**33, int(rand 2**38) - 2**37,
            random_number());
        case($run, pick('gmtime', 'localtime', 'localtime', 'text'), $tz, $t);
        my @a = ((map { int rand 63 } 0 .. 2), int(rand 33), int(rand 13), pick(1900, 1950, 1970) + int(rand 90));
        $a[2] = int rand 25;
        case($run, pick('timegm', 'timelocal', 'timelocal', 'timelocal'), $tz, @a);
        my @b = localtime($t);
        if (@b and rand(2) < 1) {
            case($run, 'strftime', $tz, "$all %z %Z", @b) if abs($t) < 2**31;
        } else {
            my @r = (200, 200, 100, 100, 40);
            my @c = ((map { rand(3) < 2 ? $a[$_] : int(rand $r[$_]) - $r[$_] / 4 } 0 .. 4), $a[5] - 1900);
            case($run, 'strftime', $tz, $all, @c);
        }
    }
}

#------------------------------------------------------------------------------
# functions of ExifTool

sub random_date {
    my $d = sprintf('%.4d:%.2d:%.2d', pick(1970 + rand 80, 1970 + rand 80, 1900 + rand 200, 1 + rand 2500),
        1 + rand 12, 1 + rand 28);
    my $t = sprintf('%.2d:%.2d:%.2d', rand 24, rand 60, rand 60);
    $t = pick('23:59:59', '00:00:00', '12:00:00', '02:30:00', '24:00:00', substr($t, 0, 5)) if rand(5) < 1;
    $t .= sprintf('.%.*d', 1 + rand 9, rand 1000) if rand(4) < 1;
    $t .= pick('Z', '+01:00', '-05:00', '+05:45', '-03:30', '+00:00', '+14', '+0930', ' +02:00') if rand(3) < 1;
    return pick("$d $t", "$d $t", "$d $t", "$d $t", $d, $t, "${d}T$t", "$d:$t");
}

sub random_text {
    my $chars = shift;
    return join '', map { pick(split //, $chars) } 1 .. rand 12;
}

sub change {
    my $s = shift;
    substr($s, rand(length $s), pick(0, 1, 1)) = pick('', '', ' ', '0', '1', ':', '-', '.', '/', 'Z',
        "\n") if length $s;
    return $s;
}

# a date with an error, but without a fraction in year, month or day (Time::Local would give wrong results for
# other dates in this month from then on)
sub change_date {
    my $date = shift;
    for (;;) {
        my $s = change($date);
        return $s unless $s =~ /^(?:\d*:){0,2}\d*\.\d*[ T:]/;
    }
}

sub convert_cases {
    my @values = (@odd_numbers, @odd_strings, undef, '1,5', '-1,5e3', '1/2', "1/2\n", '-1/3', '1/-3', '+1/1',
        "1\n/2", '0x12345678', '0X1f', '0x123456789', 'ABCDEF', '12.5 mm', 'f/2.8', 'x-.5e+2y', '.e5', '-', "12.5\n",
        29.995, 29.996, 30, 59.4, 59.5, 3599.5, 86399.4, 86400, 90000, 89999.4, 1e6, -100, -90061.7, 999.9, 1000,
        99.95, 100.5, 999499, 999500, 1999, 2000, 2047, 2048, 9999, 10000, 10239, 10240, 1999999, 2000000, 2097151,
        2097152, 9999999, 1e7, 1.5e9, 2e9, 5e9, 1e10, 1.5e13, '1999.9', '2000.5abc', 60, 60.04, 3600, 7200);
    foreach my $v (@values) {
        call($_, {}, $v) foreach qw(IsFloat IsInt IsHex IsRational ToFloat ConvertDuration ConvertBitrate
            ConvertFileSize PrintHex ConvertTimeSpan);
        # (the bits of infinity are undefined)
        call('DecodeBits', {}, $v) unless defined $v and $v =~ /inf/i;
        # (Perl confuses the values of different calls if a string with a sign isn't a number)
        call('TimeZoneString', {}, $v) unless defined $v and $v =~ /^\s*[-+].*[^\d]/;
        call('ConvertFileSize', { ByteUnit => $_ }, $v, '$et') foreach 'SI', 'Binary';
        call('ConvertTimeSpan', {}, $v, $_) foreach 60, 0.5, 3600, 0;
        call('Printable', {}, '$et', $v);
    }
    my %lookup = (0 => 'zero', 1 => 'One', 3 => '', 4 => 0, 31 => 'x31', 32 => 'x32', 40 => 'x40');
    foreach my $v ('0', '1', '5 3', '-1', '255 0 2', '65535.7', 'abc 1', '4294967296', '18446744073709551615',
        '1e30', '') {
        call('DecodeBits', {}, $v, $$_[0], $$_[1]) foreach [undef, 8], [\%lookup, 8], [\%lookup, undef], [\%lookup,
            16], [undef, 64], [undef, 70];
    }
    call('ToFloat', {}, '1.5 a', undef, 'x', '-3e2');
    foreach my $n ('', '#', 'a', 'Make', 'Make#', 'EXIF:Make', '*', 'EXIF:*', '1IPTC:Key*', '1*:x', '*:x', 'a*:x',
        ':x', '::x', 'a:b:c?#', '1a', '-a', 'a-1', "a\n", "a\n\n", 'a b', "\xe9", 'a:', 'a#b', 'a:-1:b', '12*:x',
        '*12:x')
    {
        call('ValidTagName', {}, $n);
    }
    foreach my $len (undef, 0, 1, 20, 25, 60, -1) {
        foreach my $v ("abc\0def\x01\xe9\n", 'x' x 61, 'x' x 60, 'x' x 100, \'binary', "\0" x 70, 'y' x 3000) {
            call('Printable', { Verbose => $_ }, '$et', $v, $len) foreach 0, 3, 4, 5;
        }
    }
    foreach my $limit (60, 5, 4, 0, 10) {
        call('LimitLongValues', { LimitLongValues => $limit }, $_, '$et') foreach 'x' x 60, 'x' x 61, 'abcdef',
            undef, 12345678, '';
    }
    foreach my $image ('none', 'Binary data 5 bytes', "\xff\xd8\xff\0", "\0\xd8\xff\xdb\1", "\n\xd8\xff\xdb", 'abc',
        '', "\0\xd8\xff\xe0") {
        call('ValidateImage', {}, '$et', \"$image", $_) foreach 'PreviewImage', 'PreviewImage (1)';
    }
    call('InverseFileName', { CharsetFileName => $$_[0] }, '$et', $$_[1]) foreach ['', 'a\\b/c'], ['Latin',
        "\xc3\xa9\\"], ['', "\xc3\xa9"];
    call('ConvertFileName', { CharsetFileName => $$_[0] }, '$et', $$_[1]) foreach ['', 'a\\b/c'], ['Latin',
        "\xe9\\"], ['', "\xe9"];
    for (my $i = 0; $i < $count; ++$i) {
        my $v = random_scalar();
        my $f = pick(qw(IsFloat IsInt IsHex IsRational ToFloat DecodeBits ConvertDuration ConvertBitrate
            ConvertFileSize ConvertTimeSpan));
        $v = pick($v, $v, 10 ** rand(12), -10 ** rand(12), int(10 ** rand(12)), random_text('0123456789+-.,/eExX'));
        call($f, {}, $v) unless $f eq 'DecodeBits' and defined $v and $v =~ /inf/i; # (no defined result)
        call('TimeZoneString', {}, pick(rand(2000), int(rand 2000)) - 1000);
        call('ValidTagName', {}, random_text('aZ_09-?*:::#'));
        call('ConvertTimeSpan', {}, 10 ** (rand(12) - 4), pick(1, 60, 3600, 0.001, 60 * rand(5)));
    }
}

sub date_cases {
    my @zones = ('America/New_York', 'Europe/London', 'Asia/Kolkata', 'Australia/Lord_Howe', 'America/St_Johns',
        'UTC', 'Asia/Kathmandu');
    my @formats = ('%Y-%m-%d', '%d.%m.%Y %H:%M:%S', '%Y:%m:%d %H:%M:%S%f', '%S%.2f', '%S%-3f', '%-.3f', '%3f %0f',
        '%%f %f%%%f', '%z', '%:z', '%s', '%Y%z%:z %s', '%z%z', '%%z %%%z', '%-1f', '%S%f%z', '', '0', "\xc3\xa9 %Y",
        '%A %e %B', '%.10f', '%s%f', '%Z%:zz', '%-%f');
    my @times = (0, 1, -1, 1.5, -1.5, 0.5, -0.25, 1e9, 1234567890.123456, 1234567890.9999, 1234567890.5, 2**31,
        2**32, 4e9, -2e9, 253402300800, -62135596800, -62167219200, 1e15, 1e17, 1e20, -1e20, 9**9**9, -9**9**9,
        -sin(9**9**9), 'abc', '12abc', '1e9', '', undef, 951782400, 951868799.99999);
    foreach my $t (@times) {
        my %tz = (TimeZone => 'America/New_York');
        call('ConvertUnixTime', \%tz, $t, @$_) foreach [], [1], [0, 0], [1, 3], [0, -6], [0, 6], [1, -2];
        call('ConvertUnixTime', { %tz, SystemTimeRes => 3 }, $t, 1);
        call('ConvertUnixTime', { %tz, KeepUTCTime => 1 }, $t, $_) foreach 0, 1;
    }
    my @dates = ('0000:00:00 00:00:00', '2020:01:02 03:04:05', '2020-01-02 03:04:05', '2020:01:02  3:4:5',
        '2020:1:2 3:4:5.5', '2020:01:02 03:04', '2020:01:02', '2020:01:02 03:04:05Z', '2020:01:02 03:04:05z',
        '2020:01:02 03:04:05.25+05:30', '2020:01:02 03:04:05-05:00', '2020:01:02 03:04:05 -05:00',
        '2020:01:02 03:04:05.5Z', '2020:02:30 03:04:05', '2020:00:00 00:00:00', '2020:13:01 00:00:00',
        '2020:01:02 24:00:00', '2020:01:02 03:60:05', '2020:01:02 03:04:60', '0099:01:01 00:00:00',
        '1:02:03 04:05:06', 'abc', '', undef, "2020:01:02\n03:04:05", "2020:01:02 03:04:05\nZ",
        '2020:01:02 03:04:05+0530', '12020:01:02 03:04:05', '2020:03:08 02:30:00', '2020:11:01 01:30:00',
        '1999:12:31 23:59:59.999999', '2020', '2020:12', '2020/12/31 23:59:59', '2020:12:31:23:59:59.95',
        '3000:01:01', '0999:01:01', '2020:12:31 23:59:59.95-05:00', '2024:02:28 23:59:59.6', '2023:02:28 23:59:59.6',
        '2020:01:02 03:04:05.123.456', '2020:01:02 03:04:05 1 2 3', "2020:01:02 03:04:05Z\n", '20:20:20',
        '2020:01:02 03:04:05.', 'Thu Jan  2 03:04:05 2020', '2020:99:99 99:99:99', '2020:01:00 00:00:00');
    foreach my $d (@dates) {
        my %tz = (TimeZone => 'America/New_York');
        call('GetUnixTime', \%tz, $d, @$_) foreach [], [0], [1], [2];
        foreach my $f (@formats) {
            call('ConvertDateTime', { %tz, DateFormat => $f }, '$et', $d);
        }
        call('ConvertDateTime', { %tz, DateFormat => '%Y', StrictDate => 1 }, '$et', $d);
        call('ConvertDateTime', { %tz, GlobalTimeShift => $_ }, '$et', $d) foreach '1', '-1:30', '0:1:0 0',
            '+1:0:0 0:0:0.5', 'abc', '-CreateDate+1';
    }
    call('TimeZoneString', {}, @$_) foreach [90], [-90], [-30.4], [-30.6], [5999.7], [6000], [[0, 30, 1, 2, 0, 120],
        86400], [[0, 30, 1, 1, 0, 120], 2678400], [[0, 30, 23, 31, 0, 120], 2678400];
    call('GetTimeZone', {}, @$_) foreach [[0, 5, 10, 1], [0, 0, 12, 1]], [[0, 5, 1, 1], [0, 0, 23, 31]], [[0, 5, 23,
        31], [0, 0, 1, 1]];
    for (my $i = 0; $i < $count; ++$i) {
        my %tz = (TimeZone => pick(@zones));
        my $t = pick(int(rand 2**32), rand(2**32), int(rand 2**34) - 2**33, sprintf('%.*f', rand 9, rand(2**32)),
            random_number());
        call('ConvertUnixTime', { %tz, SystemTimeRes => pick(0, 0, 0, 3) }, $t, pick(0, 1), pick(undef, undef, 0, 3,
            -6, 9));
        my $d = random_date();
        $d = change_date($d) if rand(4) < 1;
        call('GetUnixTime', \%tz, $d, pick(0, 1, 2));
        my $fmt = join '', map { pick('%Y', '%m', '%d', '%H', '%M', '%S', '%f', '%z', '%:z', '%s', '%%', ' ', ':',
            '%.3f', '%-2f', '%0f', '%a', 'f', 'z') } 0 .. rand 9;
        call('ConvertDateTime', { %tz, DateFormat => $fmt, StrictDate => pick(undef, 1) }, '$et', $d);
        my $d2 = random_date();
        call('ConvertDateTime2', { %tz, GlobalTimeShift => random_shift(), DateFormat => pick(undef, undef,
            '%Y-%m-%d %H:%M:%S%f%z') }, '$et', $d, $d2);
        call('TimeLocal', \%tz, int(rand 60), int(rand 60), int(rand 24), 1 + int(rand 28), int(rand 12),
            1902 + int(rand 200));
    }
}

sub random_shift {
    my $n = sub { return pick(0, 0, 1, int(rand 40), int(rand 40), int(rand 1000), sprintf('%.*f', 1 + rand 4,
        rand 30), '', '01', '.5') };
    my $time = join ':', map { $n->() } 1 .. pick(1, 2, 3, 3);
    my $date = join ':', map { $n->() } 1 .. pick(1, 2, 3, 3);
    my $s = pick($time, $time, "$date $time", "$date $time", "$date $time", "$date 0");
    $s .= pick('+', '-') . $n->() . pick('', ':' . $n->()) if rand(5) < 1;
    return pick('', '', '+', '-') . $s;
}

sub shift_cases {
    foreach my $d ('2020:01:31 00:00:00', '2020:01:31', '12:30:45.25', '2020:01:31 23:59:59.999-05:00',
        '2020-02-29T12:00:00Z', '2020:02:29 12:00', '0000:01:01', '2020:01', 'abc', '', undef,
        '2020:01:31 10:00:00 +5', "2020:01:31 10:00:00Z\n", '50:01:01 00:00:00', '10000:01:01',
        '2020:01:31 10:20:30 40', '2020:01:31 10:20:30.5+01:00:00', '1:2:3 4:5', '-05:00', '2020:01:31 abc',
        '2020:1:3 4:5:6')
    {
        foreach my $s ('1', '0:0:1 0', '1:0:0 0', '0:1:0 0', '-1:0:0 0', '+0:-1:0 0', '1:30', '0:0:0.001',
            '1.5:0:0 0', '0:1.5:0 0', '1:2:3 4:5:6.7', '::1', ':1:', '0 0+1', '0 0-1:30', '1:2:3:4', '', 'x', undef,
            '100:0:0 0', '-3000:0:0 0', '0:0:100000 0', '0:0:-100000 0', '0 1000000', '1 2 3', '1:1:1 1:1:1+1:1')
        {
            call('ShiftTime', {}, $d, $s);
            call('ShiftTime', {}, $d, $s, $_, {}) foreach 1, -1;
        }
        foreach my $h ({ DateTime => 3600, Timezone => 0 }, { DateTime => -86400.5 }, { DateTime => 0.0004,
            Timezone => 90 }, { Date => 86400, Time => 7200.25 }, { DateTime => 1000000000000000 }, { DateTime => 1,
            Timezone => -600 })
        {
            call('ShiftTime', {}, $d, '1', 1, { %$h });
        }
    }
    call('CheckShift', {}, @$_) foreach ['Time', '1'], ['Time', '+1'], ['Time', '-1:2:3 4'], ['Time', '+x'],
        ['Number', '+1'], ['Time', '+-1'], ['Time', ''];
    foreach my $year (1999, 2000, 1900, 2024, 2100, 0, -4) {
        call('DaysInMonth', {}, $_, $year) foreach -25, -13, -10 .. 15, 26, 38, 50;
    }
    for (my $i = 0; $i < $count; ++$i) {
        my ($d, $s) = (random_date(), random_shift());
        $d = change_date($d) if rand(5) < 1;
        $s = change($s) if rand(5) < 1;
        my @args = ($d, $s, pick([], [pick(0, 1, -1)], [pick(1, -1), {}], [pick(1, -1), {}], [1,
            { DateTime => pick(1, 86400) * rand(100) }]));
        call('ShiftTime', {}, $d, $s, @{$args[2]});
    }
}

# dates in a given format
sub strptime_cases {
    require Time::Piece;
    Time::Piece->use_locale();
    my @codes = ('%Y', '%m', '%d', '%H', '%M', '%S', '%y', '%B', '%b', '%A', '%a', '%p', '%I', '%j', '%e', '%s',
        '%z', '%Z', '%T', '%D', '%F', '%R', '%r', '%c', '%x', '%X', '%n', '%t', '%C', '%U', '%u', '%w', '%k', '%l',
        '%h', '%%', '%Ey', '%Od', '%q', '%+', '%P', '%OB', '%EOY', '%G', '%f', '%:z');
    my @texts = ('2020', '20', '1', '12', '31', '99', '0', '7', '59', '60', '366', 'January', 'jan', 'FEB', 'May',
        'Monday', 'sun', 'AM', 'pm', '+0100', '-0530', 'GMT', 'UTC', '%', '1234567890', '-5', '2020-02-30',
        '12:34:56', '01/02/03', '12:34', '11:22:33 PM', 'Thu', 'Thu 02 Jan 2020', ' 5', ' 12', '.5');
    my $strptime = sub {
        my $t = Time::Piece->strptime(@_);
        return ($t->sec, $t->min, $t->hour, $t->mday, $t->_mon, $t->_year);
    };
    foreach my $c (@codes) {
        case($strptime, $_, $c) foreach @texts, '', "\n", '1a', '12345';
        case($strptime, "2021 $_ x", "%Y $c x") foreach @texts;
        case($strptime, "$_ 2021", "$c %Y") foreach @texts;
    }
    for (my $i = 0; $i < $count; ++$i) {
        my (@f, @t);
        # a date in a random format, with some errors
        my @tm = gmtime(rand(2 ** 32));
        foreach (0 .. rand 6) {
            my $c = rand(20) < 1 ? pick(@codes) : pick(@codes[0 .. 21]);
            push @f, $c;
            push @t, rand(20) < 1 ? pick(@texts) : POSIX::strftime($c, @tm);
            my $sep = pick('', ' ', ' ', '-', ':', '/', ', ', '  ', "\n");
            push @f, $sep;
            push @t, rand(20) < 1 ? pick('', ' ', '-') : $sep;
        }
        case($strptime, join('', @t), join('', @f));
    }
}

# new values of dates
sub inverse_cases {
    my @formats = (undef, undef, undef, '%Y-%m-%d', '%d.%m.%Y %H:%M:%S', '%Y:%m:%d %H:%M:%S%f', '%Y%m%d%H%M%S', '%s',
        '%Y-%m-%d %H:%M:%S%f%z', '%Y-%m-%d%:z', '%%f', '%f', '%z', '%A, %d %B %Y', '%I:%M %p %m/%d/%y', '%c',
        '%S%f %Y', '');
    my @dates = ('2020:01:02 03:04:05', '2020', '2020:1', '2020:1:2', '2020:1:2 3', '2020:1:2 3:4',
        '2020-01-02T03:04:05Z', '2020-01-02T03:04:05z', '20200102030405', '20200102', '2020-01-02 03:04:05.678+0530',
        '2020-01-02 03:04:05.678 -5:30 DST', '2020-01-02 03:04:05-05', '2020:13:02 03:04:05', '2020:00:02 03:04:05',
        '2020:12:32 03:04:05', '2020:12:00 03:04:05', '2020:12:02 25:04:05', '2020:12:02 24:04:05',
        '2020:12:02 23:60:05', '2020:12:02 23:59:60', '2020:12:02 23:59:99', '', 'abc', undef, '12', '02.01.2020',
        '2020:02:30 00:00:00', 'Jan 2 2020 3:04', "2020:01:02 03:04:05\n", "2020:01:02 03:04:05Z\n", '1234567890',
        '-1', '1234567890.5', 'Thursday, 02 January 2020', '11:30 PM 12/31/99', '2020:01:02 03:04:05.',
        '2020:01:02 03:04:05.6 ', '9999:12:31 23:59:59', '0000:01:01 00:00:00', '0000:00:00 00:00:00',
        '2020:03:08 02:30:00', '2020:11:01 01:30:00', '1:2:2020', '2020:01:02 03:04 .5', '2020:01:02 3:4:5+1:00',
        '2020:01:02 03:04:05.6.7', '0099:01:01 00:00:00', '2020:01:02 03:04:05 0:30', '3000:01:01');
    foreach my $d (@dates) {
        my %tz = (TimeZone => 'America/New_York');
        call('InverseDateTime', { %tz }, '$et', $d, @$_) foreach [], [0], [1], [undef, 1], [0, 1], [1, 1], ['', ''];
        call('InverseDateTime', { %tz, DateFormat => $_ }, '$et', $d, pick(undef, 0, 1), pick(undef,
            1)) foreach grep defined, @formats;
        call('InverseDateTime', { %tz, DateFormat => '%Y:%m:%d %H:%M:%S', StrictDate => 1 }, '$et', $d);
    }
    for (my $i = 0; $i < $count; ++$i) {
        my $fmt = pick(@formats);
        my $d = random_date();
        if (defined $fmt and rand(3) > 1) {
            # a date in the format, with some errors
            ($d = $fmt) =~ s/([^%])%f/$1.5/g;
            $d =~ s/%(:?)z/'-05' . $1 . '30'/ge;
            $d = POSIX::strftime($d, gmtime(rand(2 ** 32)));
        }
        $d = change_date($d) if rand(4) < 1;
        my %options = (TimeZone => pick('America/New_York', 'Asia/Kolkata', 'UTC'), DateFormat => $fmt,
            StrictDate => pick(undef, 1));
        call('InverseDateTime', \%options, '$et', $d, @{pick([], [0], [1], [undef, 1], [0, 1], [1, 1])});
    }
}

# encoding of new values, and reading of binary data
sub values_cases {
    require 'Image/ExifTool/Writer.pl';
    my @orders = map { { ByteOrder => $_ } } 'MM', 'II';
    my @set = qw(Set8u Set8s Set16u Set16s Set32u Set32s Set64u Set64s SetRational64u SetRational64s SetRational32u
        SetRational32s SetFixed16u SetFixed16s
        SetFixed32u SetFixed32s SetFloat SetDouble);
    my @get = qw(Get8u Get8s Get16u Get16s Get32u Get32s Get64u Get64s GetRational64u GetRational64s GetRational32u
        GetRational32s GetFixed16u GetFixed16s
        GetFixed32u GetFixed32s GetFloat GetDouble GetExtended);
    my @formats = qw(int8u int8s int16u int16s int16uRev int32u int32s int64u int64s rational32u rational32s
        rational64u rational64s fixed16u fixed16s fixed32u
        fixed32s float double string undef ifd extended unicode);
    # (the last one has another value if it is used as an integer)
    my @values = (@odd_numbers, grep(!/^\s*[-+]?(inf|nan)|^3\.99/i, @odd_strings), '1/3', '-1/3', '+2/4', '1/0', '0/0',
        '0x10', '0xffffffff', '-0x1', '1 2', '1 2 3', ' 1 2 ', 'inf', 'undef', 'inf undef 1/2', 3.14159265358979,
        1e-12, 123456.789, 0.33333333, 1.0000001, -2147483648, 2147483648, 4294967296, -1.5, 1.6, '1,5', '1e39',
        '4276993773', '4276993774', 'NaN', '65536', '-32769', '1.5 2.5');
    foreach my $v (@values) {
        next if defined $v and $v =~ /^nan$/i; # (hangs Rationalize)
        # (Perl's results for the negation of a string that isn't a number aren't always the same)
        my $is_odd = (defined $v and $v =~ /^-/ and not looks_like_number($v));
        foreach my $f (@set) {
            call($f, pick(@orders), $v) unless $is_odd and $f =~ /Rational/;
        }
        call('@Rationalize', {}, $v, @$_) foreach $is_odd ? () : ([], [0xffff], [0xffffffff], [0]);
        foreach my $f (@formats) {
            my $n = pick(undef, 1, 2, 3, -1, 0);
            call('WriteValue', pick(@orders), $v, $f, @$_) foreach [], [$n];
            call('CheckValue', {}, \"$v", $f, @$_) foreach [], [$n];
        }
    }
    for (my $i = 0; $i < $count; ++$i) {
        my $v = pick(random_scalar(), random_number(), rand(100), rand(1), 10 ** rand(12), -rand(1e5), int(rand 1e5),
            int(rand 1e10), '1/' . int(rand 1e3), join(' ', map { int rand 300 } 0 .. rand 4));
        $v = 1 if defined $v and ($v =~ /^[-+]?nan|^3\.99/i or $v =~ /^-/ and not looks_like_number($v));
        call(pick(@set), pick(@orders), defined $v ? $v : 1);
        call('@Rationalize', {}, $v, pick(undef, 0xffff, 0x7fff, 0xffffffff, int(rand(2 ** 32))));
        my ($f, $n) = (pick(@formats), pick(undef, undef, 0, 1, 2, 5, 20, -1));
        call('WriteValue', pick(@orders), $v, $f, $n);
        call('CheckValue', {}, \"$v", $f, $n) if defined $v;
        # (only inside of the data, since the original reads parts of a number otherwise, or stops.
        # ReadValue is also tested with data that ends too early)
        my $data = random_bytes(12);
        my $get = pick(@get);
        call($get, pick(@orders), \"$data", int(rand($get =~ /Ext/ ? 3 : $get =~ /64|Double/ ? 5 : 9)));
        my $pos = int(rand 13);
        my $size = pick(undef, int(rand(13 - $pos)));
        $n = 1 if defined $n and $n < 0 and $pos > 2;
        call(pick('ReadValue', '@ReadValue'), pick(@orders), \"$data", $pos, pick(@formats), $n, $size);
        my $short = substr($data, 0, int(rand 13));
        call(pick('ReadValue', '@ReadValue'), pick(@orders), \"$short", int(rand 13), pick(@formats), int(rand 5), 30);
        call('@UnpackUTF8', {}, pick($data, random_text("a\xc3\xa9\xe2\x82\xac\xf0\x9f\x98\x80")));
        call('PackUTF8', {}, map { int 2 ** rand 21 } 0 .. rand 4);
    }
    my %lookup = (0 => 'zero', 1 => 'One', 2 => 'one', 3 => 'three', 4 => 'Three (x)', 5 => 'Five', 6 => 'Fifty',
        31 => 'x31', 32 => 'x32', 40 => 'x40', a => 'b', Notes => 'n', BITMASK => 'm');
    foreach my $v ('zero', 'one', 'ONE', 'three', 'THREE', 'thr', 'x', 'x3', 'x31', 'fi', 'five, fifty',
        'Unknown (5)', 'unknown (0x1f)', 'Unknown (a)', '[7]', '[40]', '1', '1,2', '1 , 31', '32', '-1', '1.5',
        'abc', '(none)', '', 'b', 'm', 'n', 'five,abc', 'Unknown(33)', '(x)', "one\n", 'one ', ' one', '0,31', '40',
        undef)
    {
        foreach my $name ('EncodeBits', '@EncodeBits') {
            call($name, {}, $v, @$_) foreach [undef], [\%lookup], [\%lookup, 8], [\%lookup, 16, 48], [undef, 8, 16],
                [undef, 64], [undef, 0, 40] ;
        }
        call($_, {}, $v, \%lookup) foreach 'ReverseLookup', '@ReverseLookup';
    }
}

# functions for the maker notes of Canon, Nikon and Sony
sub makers_cases {
    require Image::ExifTool::Canon;
    require Image::ExifTool::CanonCustom;
    require Image::ExifTool::CanonVRD;
    require Image::ExifTool::Nikon;
    require Image::ExifTool::Sony;
    # those with one argument
    my @conversions = qw(Canon::CanonEv Canon::CanonEvInv Canon::CameraISO Canon::SwapWords Canon::PrintAFPoints1D
        CanonCustom::ConvertPfn CanonCustom::ConvertPfnInv CanonVRD::ToneCurvePrint CanonVRD::ToneCurvePrintInv
        Nikon::PrintPC Nikon::PrintPCInv Sony::ConvInvLensSpec Sony::PrintLensSpec Sony::PrintInvLensSpec
        Sony::ConvLensSpec);
    my @values = ('-1 -2 -3', '-1 2', '1 2', '-118.25 W', '-0.67 EV', '-2 1/3', '+2 stops', '0x10', 0x0c, 0x14, 0x2c,
        0x4000, 0x4064, 0x7fff, 'Auto', 'auto high', 'n/a', '1.0.4', 'On', 'Off (0)', 'Disable; 1', 127, 128, -127,
        -128,
        '01 55 0a 0b 0c 02', '1 2 3 4 5 6', '30 55 10 3.5 5.6 11', '11 100 200 abc 4 5', 'a b c d e f',
        '10 18x 55y 3.5z 5.6a 02', '10 18 9 3.5 5.6 02', '10 18 55 3.5 2 02', '00 inf nan 1 2 00', '1 2 3 4 5 6 7',
        '10 5e1 50.0 2 2.0 1', "00 5\xe9 0 2 0 1", 'DT 18-55mm F3.5-5.6 SAM', 'E 30mm F3.5 Macro', '100mm',
        '18-55mm f/3.5-5.6 G ZA OSS', 'FE 50mm F1.4 GM', '18-18mm F2-2', 'Unknown (5 6 7)', '(0,0) (255,255)',
        '(1,2)', '(0,0)(1,1)(2,2)', '2 0 0 255 255' . ' 0' x 16, '2x 0 0 255 255' . ' 0' x 16, '11 0 0' . ' 7' x 18,
        "\x10\x00\x18\x00\x55\x35\x56\x02", "\xab\x0a\xb8\xcd\x55\xb5\xf0\xff", "\0" x 8, '1234567');
    foreach my $name (@conversions) {
        # (floating point numbers with 16 digits become integers if they are used as one)
        my $is_large = sub { is_number($_) and abs($_) == 1e15 };
        call($name, {}, $_) foreach grep { !&$is_large() } undef, @values, @odd_strings, @odd_numbers;
        call($name, {}, $_) foreach grep { !&$is_large() } map random_scalar(), 1 .. $count / 10;
    }
    my @few = (undef, '', '0', '0.0', 5, '18 mm', 'abc', -3.7, 1e20, 9007199254740993, 'inf', 'nan', '-1 2', "\xff");
    my @grid = ('A1', 'a1', 'B12', 'J15', 'K1', 'A0', 'j99999999999999999999', "A1\n", 'A1,B2,C3', 'Z9 A5 (none)');
    my @bits = ('ff 00 01', '01 80 00 00 03 10 07', 'zz', '0x01', 'f', '1 2 3', "\xe9\xff", '00', ' ', '80', undef);
    my %points = map { $_ => ('A' .. 'E')[$_ / 10] . $_ % 10 } 1 .. 49;
    for (my $i = 0; $i < $count; ++$i) {
        my $any = sub { int(rand 2) ? pick(@few) : random_scalar() };
        # (the sign of zero would depend on how the string "0.0" was used before)
        my $scale = abs random_number();
        call('Canon::PrintFocalRange', {}, &$any(), &$any(), pick(undef, 0, 1.6, 'abc', '2x', $scale));
        call('Canon::CameraISO', {}, pick(&$any(), 'Auto', 'auto high', 100, 'n/a'), 1);
        call('Canon::Validate', { ByteOrder => 'II' }, \"\5\0\x12\0", int(rand 4), map &$any(), 0 .. rand 3);
        call('Nikon::PrintPC', {}, &$any(), pick(undef, 'None'), pick(undef, '%.2f', '%+d'), pick(undef, 4, &$any()));
        call('Nikon::PrintPCInv', {}, pick(@few, 'Normal', '+0.25', 'User', &$any()), pick(undef, 4, &$any()));
        # (letters after "Z" would be characters that aren't bytes)
        my $point = pick(undef, '', '0', '18 mm', 'abc', rand 100, int(rand 150));
        call('Nikon::GetAFPointGrid', {}, $point, pick(7, 15, 21));
        call('Nikon::GetAFPointGrid', {}, pick(@grid, &$any()), pick(7, 15, 21), 1);
        call($_, {}, pick(int(rand 30), &$any()), pick(7, 15, 29)) foreach 'Nikon::PrintAFPointsLeftRight',
            'Nikon::PrintAFPointsUpDown';
        call('Nikon::PrintAFPointsGrid', {}, pick(@bits), pick(7, 15, 21));
        call('Nikon::PrintAFPointsGridInv', {}, pick(@grid, &$any()), pick(7, 15, 21), pick(0, 1, 7, 20));
        call('Nikon::PrintAFPoints', {}, pick(@bits), pick(\%points, [ @grid, undef ]));
        call('Nikon::PrintAFPointsInv', {}, pick(@grid), pick(\%points, [ @grid, undef ]));
        my $data = random_bytes(rand 40);
        my @keys = map { pick(int(rand 1e6), int(rand 1e10), '12x', 'abc', '', -5, -1.5, 1e20, '0x10') } 0, 1;
        call('Nikon::Decrypt', {}, \"$data", pick(0, 1, 2, 7), pick(undef, int(rand 40), '5y'), @keys);
    }
    foreach my $v ('NORMAL', 'AF-S', 'VR-ON   x', 'RAW+FINE', 'JPG', 'ABC DEF ', "\xe9A B", 'AF', 'ACTIVE D-LIGHTING',
        '  OFF  ', "A\nB\n", 'AEAF', 'SINGLE  ', "ON\0\0", 'aEIOU BCDF', undef)
    {
        call('Nikon::FormatString', {}, $v, '$et');
    }
}

# functions for the maker notes of other cameras
sub cameras_cases {
    require "Image/ExifTool/$_.pm" foreach qw(Pentax Olympus Panasonic Minolta MinoltaRaw Kodak KyoceraRaw Sanyo);
    my @values = ('1 2 3', '170 85 255 1 2', '170 abc 255', 'inf 85', '1.9 2.9 3.9', '-1 -2 -3', '300 -300', '0 0 0',
        '1 2 ', "\xe9 1", join(' ', 1 .. 21), join(' ', (0) x 30, 5, 6), join(' ', 1 .. 130), '1 2 3 4 5 6 abc', '100%d', '50%s',
        911819397, 911819397.5, 8388608, 8585216, 12713984, 16777216.75, '0 04 5', '0 4', '1 02', 'none',
        'Olympus Zuiko Digital ED 50-200mm F2.8-3.5', '4294967297', '1/3', 0x10203040, 2304, 1792, 0.33, 0.67, -1.33);
    # (the result depends on what is left in memory if "inf" is used as an integer, and on how Perl got the number
    # if a floating point number is too large to be exact)
    my $is_known = sub { not defined $_ or not /^\s*[-+]?(inf|nan)/i and not (is_number($_) and /e\+1[5-9]$/) };
    # those with one argument
    foreach my $name (qw(Pentax::PentaxEv Pentax::PentaxEvInv Olympus::PrintAFAreas Panasonic::LensTypeConvInv
        Panasonic::WhiteBalanceConv Minolta::ConvertWhiteBalance MinoltaRaw::ConvertWBMode KyoceraRaw::ReverseString))
    {
        call($name, {}, $_) foreach grep &$is_known(), undef, @values, @odd_strings, @odd_numbers,
            map random_scalar(), 1 .. $count / 10;
    }
    my %filters = (0 => 'Off', 1 => 'Base', 3 => 'Three', 255 => 'Last');
    for (my $i = 0; $i < $count; ++$i) {
        my $any = sub { my ($v) = grep &$is_known(), int(rand 3) ? pick(@values) : random_scalar(); $v };
        my $small = sub { int(rand 4) ? int(rand 40) : &$any() };
        my $bytes = join ' ', map { int(rand 20) ? int(rand 256) : pick('abc', '-1', '256', '1.5', '') } 0 .. rand 40;
        call('Pentax::DecodeAFPoints', {}, pick($bytes, &$any()), &$small(), int(rand 3) + 1, int(rand 4),
            pick(undef, 0, 1, 2, 3));
        call('Pentax::PrintFilter', {}, pick($bytes, &$any()), 0, \%filters);
        call('Olympus::ExtenderStatus', {}, pick('0 04', '0 04 10', '0 02', '0 00', &$any()),
            pick('Lens F2.8', 'Lens F2-3', 'Lens F.5', 'Lens', &$any()), pick(2.8, 3, 3.01, 4, '4 x', &$any()));
        call('Panasonic::WhiteBalanceConv', {}, &$any(), 1);
        my @levels = map { pick(\&$any(), \ join(' ', map rand 5, 0 .. rand 5), pick(&$any(), 2)) } 0 .. 2;
        call('Kodak::CalculateRGBLevels', {}, @levels);
    }
}

#------------------------------------------------------------------------------
# (this must be at the end, after the lists of special cases)

foreach my $name (@names ? @names : sort keys %tests) {
    open $fh, '>', "$dir/$name.txt" or die "$dir/$name.txt: $!\n";
    $tests{$name}->();
    close $fh;
}
