#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write test cases for the parts of Perl that are implemented in crates/exifx/src/perl:
# random arguments, and what real Perl does with them.
#
# Usage: perl_cases.pl DIR [COUNT [SEED [NAME...]]]
#
# Creates DIR/NAME.txt for each kind of test, with the special cases listed here and COUNT
# random ones. The files in crates/exifx/tests/data were made with this program. To run the
# tests with more cases:
#
#   tools/perl_cases.pl /tmp/cases 100000 7
#   EXIFX_PERL_CASES=/tmp/cases cargo test --test perl_lib
#
# Each line is a test, with fields separated by tabs: the arguments, "=", the results, and
# "w" with the last warning if there was one. If there was an error, the only result is "!"
# followed by the message. Values are written with their type:
#
#   u         undef
#   i123      integer
#   n400...   floating point number, as 16 hexadecimal digits
#   sTEXT     string: other than printable ASCII characters are written as \xNN

use strict;
use warnings;
use B ();

$^W = 1;
my ($dir, $count, $seed, @names) = @ARGV;
defined $dir or die "Usage: perl_cases.pl DIR [COUNT [SEED [NAME...]]]\n";
$count = 1000 unless defined $count;
srand(defined $seed ? $seed : 1);

my %tests = (
    sprintf => \&sprintf_cases,
);

my ($fh, $warning);
$SIG{__WARN__} = sub { $warning = $_[0] };

foreach my $name (@names ? @names : sort keys %tests) {
    open $fh, '>', "$dir/$name.txt" or die "$dir/$name.txt: $!\n";
    $tests{$name}->();
    close $fh;
}

#------------------------------------------------------------------------------
# writing the cases

sub encode {
    my $v = shift;
    return 'u' unless defined $v;
    my $flags = B::svref_2object(\$v)->FLAGS;
    unless ($flags & B::SVf_POK) {
        return "i$v" if $flags & B::SVf_IOK;
        return 'n' . unpack('H16', pack('d>', $v)) if $flags & B::SVf_NOK;
    }
    utf8::encode($v) if utf8::is_utf8($v);
    $v =~ s/([^\x20-\x5b\x5d-\x7e])/sprintf('\\x%.2x', ord $1)/ge;
    return "s$v";
}

# remove what depends on the source from a message
sub clean {
    my $msg = shift;
    $msg =~ s/ at \S+ line \d+(?:, <\w+> line \d+)?\.\n.*//s;
    $msg =~ s/^(Use of uninitialized value) \S+ in/$1 in/;
    return $msg;
}

# run a test, and write it
sub case {
    my ($sub, @args) = @_;
    my @in = map { encode($_) } @args;
    undef $warning;
    my @out = eval { $sub->(@args) };
    my @res = $@ ? '!' . clean($@) : map { encode($_) } @out;
    push @res, 'w' . encode(clean($warning)) if defined $warning;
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
my @odd_strings = ('', ' ', '0', '00', '0.0', '1.50', '3abc', 'abc', ' 12', '12 ', "12\n", '+5', '-5', '--5', '1e3', '1e',
    '1e+', '.5', '5.', '.', '-.5e-3x', '0x1f', '0 but true', 'inf', '-Infinity', 'info', 'nan', 'nanx', '-nan', '+inf',
    '1_000', '1,5', '9223372036854775807', '9223372036854775808', '18446744073709551615', '18446744073709551616',
    '-9223372036854775808', '-9223372036854775809', '9007199254740993', '1e20', '-1e20', '3.99999999999999999999',
    "1\0", "\0", "\xe9", "a\nb\r\\\x01\x7f", '0' x 30 . '1', '123456789012345678901234567890', '1e400', '1e-400');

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

sub sprintf_cases {
    my $run = sub { my $fmt = shift; sprintf($fmt, @_) };
    # flags and invalid formats
    foreach my $f ('%', 'abc%', '%z', '%y', '%-', '%5', '%.', '%5.3', '%l', '%hf', '%v', '%*', '%.*', '%*1', '%*1d', '%*0$d',
        '%1$', '%0$s', '%v%', '%v%d', '%*z%d', '%-5z%d|', '%*%|', '%h%', '%05%|', '%-5%|', '%.0%|', "%\0", "%\xe9", "a\xe9%d",
        '%n', '%99999999999$d', '%4611686018427387904$d', '%4611686018427387904d', '%.3000000000f', '%2$s %1$s', '%2$s %s',
        '%1$s%s%s', '%3$s', '%1$s', '%s', '%%', '%5d %n', '%2$*1$d|', '%*2$d|', '%2$.*1$f', '%-*d|', '%.*f', '%.*d', '%-+5d|',
        '%#0+ -5d|', '% +d', '%+ d', '%  d', '%00005d', '%hhd', '%hhu', '%hd', '%hu', '%ld', '%lld', '%qd', '%Ld', '%Vd', '%zd',
        '%td', '%jd', '%hc', '%ls', '%lf', '%Lf', '%qf', '%hhf', '%D', '%U', '%O', '%hD', '%i', '%F')
    {
        case($run, $f, @$_) foreach [], [5], [-7, 3.14159], ["65", "2", 9];
    }
    # vectors
    foreach my $f ('%vd', '%v02x', '%*vd', '%0*v8b', '%v-3d|', '%-v3d|', '%-3vd|', '%3vd|', '%v3d|', '%+vd', '%v+d', '%vvd', '%vs',
        '%v.3d', '%vf', '%#vo', '%#vX', '%*v02x', '%*v*d', '%v*d', '%v*2$d', '%*v*vd', '%v00x', '%v0*d', '%v 3d', '%*2$vd', '%2$vd',
        '%0v5d', '%v05.3d', '%#v.0o', '%+v3d', '% v3d', '%vhhd', '%v0-5d', '%v5$d', '%vi', '%vu', '%vB')
    {
        case($run, $f, @$_) foreach ['1.22.333'], [':', "\0AB"], ['', ''], [-6, "\xff"], [undef, 'a', 'b'];
    }
    # characters
    case($run, @$_) foreach ['%c', 65], ['%c', 255], ['%c', 256], ['%c', 300], ['%5c|', 300], ['%-5c|', 0xe9], ['%05c|', 65],
        ['%.0c|', 65], ['%c', -1], ['%c', 1e20], ['%c', 2**62], ['%c', 0x110000], ['%c', 0xd800], ['%c', 9**9**9], ['%c', '65abc'],
        ["\xe9%s%c%s", "\xe9", 300, "\xe8"], ['%5s%c|', "\xe9", 300], ['%c%5s|', 300, "\xe9"], ['%c%-5s|', 300, "\xe9"],
        ['%c%.1s|', 300, "\xe9\xe9"], ['%c%*vd|', 300, "\xe9", "\xe9\xe9"], ['%c%c', 300, 0xe9], ['%c%z', 300], ['%5s|', 'ab'],
        ['%-5s|', 'ab'], ['%05s|', 'ab'], ['%.1s|', 'ab'], ['%5.1s|', 'ab'], ['%.0s|', 'ab'], ['%.s|', 'ab'];
    # each conversion with each kind of number
    foreach my $f ('%d', '%u', '%x', '%#X', '%o', '%#o', '%b', '%#B', '%s', '%e', '%f', '%g', '%G', '%.0f', '%.15g', '%a') {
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
        if ($f =~ /\*/) {   # (don't make fields too long)
            no warnings;
            foreach (@args) { my $n = $_; $_ = int(rand 100) - 50 if abs($n || 0) > 50 }
        }
        case($run, $f, @args);
    }
}
