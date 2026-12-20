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
use POSIX ();
use Time::Local ();

$^W = 1;
my ($dir, $count, $seed, @names) = @ARGV;
defined $dir or die "Usage: perl_cases.pl DIR [COUNT [SEED [NAME...]]]\n";
$count = 1000 unless defined $count;
srand(defined $seed ? $seed : 1);

my %tests = (
    sprintf => \&sprintf_cases,
    pack    => \&pack_cases,
    unpack  => \&unpack_cases,
    time    => \&time_cases,
);

POSIX::setlocale(POSIX::LC_ALL(), 'C');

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
    my @res = $@ ? '!' . substr(encode(clean($@)), 1) : map { encode($_) } @out;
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

#------------------------------------------------------------------------------

my @templates = ('', 'a', 'a*', 'a5', 'a0', 'A5', 'A*', 'Z*', 'Z3', 'Z5', 'Z', 'Z0', 'a2 a2', 'b8', 'B8', 'b*', 'B*', 'b3', 'B12',
    'b0', 'H*', 'h*', 'H', 'H2', 'H3', 'h5', 'H8', 'H0', 'c*', 'C*', 'C3', 'C0C*', 'W*', 'U*', 'C0U*', 'U0U*', 'U0C*', 'a U a',
    'a U0 U a', 'U C0 a*', 'U n', 'U C0 n', 'W n', 'a W a', 'n*', 'N*', 'v*', 'V*', 's*', 'S*', 'l*', 'L*', 'q*', 'Q*', 'j*', 'J*',
    'i*', 'I*', 'l!*', 'L!*', 'i!', 's!', 's>l>', '(sl)>', '(s l<)>', '(s)<', 's<>', 'n<', 'a!', 'n!*', 'v!*', 'N!*', 'V!*',
    's!!', 'w*', 'w', 'w2', 'f*', 'd*', 'f>*', 'd>*', 'F*', 'x', 'x3', 'x0', 'x*', 'a x2 a', 'a X a', 'X', 'a2 X3', 'a x!4 a',
    'a5 X!4 a', 'x!', 'a x!0', 'a4 X!0', 'X0', 'X*', '@5', 'a @5 a', 'a5 @2 a', 'a5 @0', '@', '@*', 'a(a@3)2', 'a (a .)2',
    'a5 .', 'a (a5 .2)', 'a (a5 .*)', 'a (a5 .0)', 'a5 .0', '(a2)*', '(a N)*', '(a)3', '(a)0', '(a)', '((a)2 n)2', '(X a)2',
    'n/a*', 'n/a5', 'n/Z*', 'n/A*', 'C/a', 'C/Z', 'n/N*', 'n/N2', 'n/N5', 'n/N', 'n/(a n)*', 'n/(a2)3', 'a/a*', 'A5/a*', 'w/a',
    'n/', 'n/a* a', 'n/a* n/a*', '/a', 'n/x3', 'n/C0', 'n/a0', 'n/@3', 'u/a*', 'n/a3', 'u', 'u*', 'u3', 'u4', 'u100', 'u63', 'u64',
    '%8C', '%32C*', '%C*', '%64N*', '%128N*', '%3b*', '%8a*', '%16n* a', '%32d*', '%16A', '%8w', '%8H*', '%8u', '%3x', '%32W*',
    '%32U*', '%32c*', '%33c*', '%65c*', '%8C/a', 'y', 'N,n', 'N,,n', 'a[2]a', 'a[N]a', 'x[N n]a', 'x[N', '(a', 'a)', 'a[2x]',
    'a[x!8]a', 'x[U]a', 'x[w]a', 'x[@2]a', 'x[a*]a', 'x[C2(n)2]a', 'x[u]', 'x[X]', 'x[N X2]a', '(2)', '(a)(2)', 'a-1',
    'a999999999999999999', 'a9999999999999999999', "a#comment\na", 'a#comment', ' a a ', 'C / a', "C#x\n/ a", 'C2/a', '(C/a)2',
    'C/@', 'C/x a', 'C/(a2)', 'C/(a2)*', 'c/a', 'x/a', '@1/a', 'C/a C/a', '(a2 x)*', 'a* a', '.', 'a2 .', 'a2 .*', 'x(a .)2 .',
    'x(a .2)2', 'x(a @0 a)2', 'x(a @3 a)2', '.!', '@!2 a', 'x!4 a', 'a3 X!2 a', 'a3 x0 a', 'a@a', 'b3a', 'H3a', 'H2' x 5, 'nCC',
    'VVvaa8aa8a', 'x5Nn', 'H8H4H4H4H12', 'NCnNnN', 'Na4Nnn', 'x4vx4v', 'C6c', 'nnn*', 'v2C*', 'QQx', 'a4CCn', 'C[*]', '(C)[x2]');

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
        case($run, $t, @$_) foreach [], ['abc', 2, 'def'], [1, 2, 3, 4, 5, 6], [65, 200, 300, -1], ["\xe9", 300, "\xe8"], ['01110110011'];
    }
    foreach my $t (qw(c C n N v V s S l L q Q j J i I w f d F U C0U W a A5 H* b*)) {
        case($run, $t, $_) foreach @odd_numbers, @odd_strings, undef, '123456789012345678901234567890', '1' x 40;
    }
    for (my $i = 0; $i < $count; ++$i) {
        my $t = random_template(0);
        # (numbers used as an offset must be small)
        case($run, $t, map { my $v = random_scalar(); $t =~ /\./ ? int(rand 20) - 4 : $v } 1 .. rand(7));
    }
}

sub unpack_cases {
    my $run = sub { my ($t, $data, $scalar) = @_; $scalar ? scalar(unpack($t, $data)) : unpack($t, $data) };
    my @data = ('', 'a', 'abcdefghijklmnop', "\1\2\3\4\5\6\7\x08\x09\x0a\x0b", "\xff" x 17, "3abcdef \0 \n", "\3ab \0\2\xe9\xc3\xa9",
        "\0\0\x80?\0\0\0\0\0\0\xf0?", "\x81\0\x7f\x81", "\xff\xff\xff\xff\xff\xff\xff\xff\xff\x7f\1", "#86)C\n#9&5F\n!9P``\n",
        "\xc3\xa9\xe2\x98\xba\xe9abc\xc0\x80\xed\xa0\x80\xe2\x98");
    foreach my $t (@templates) {
        case($run, $t, pick(@data), $_) foreach 0, 0, 0, 0, 1;
    }
    # malformed UTF-8
    case($run, 'C0U*', $_) foreach "\xc3\xa9", "\xe9", "\xe9abc", "\xe2\x98", "\xe2\x98a", "\x80\x80a", "\xc0\x80a", "\xe0\x80\x80a",
        "\xed\xa0\x80a", "\xf4\x90\x80\x80a", "\xf8\x88\x80\x80\x80a", "\xfe\x80\x80\x80\x80\x80\x80a", "\xfe\x82\x80\x80\x80\x80\x80a",
        "\xff" . "\x80" x 12 . 'a', "\xff\x80\x81" . "\x80" x 10, "\xff\x81" . "\x80" x 11, "\xff\x90" . "\x80" x 11, "\xef\xbf\xbfa",
        "\xc1\xbfa", "\xf0\x8f\xbf\xbfa", "\xf0\x90", "\xfe\x83", "\xe2\x98\xe2\x98\xbax", "\xff" x 20;
    for (my $i = 0; $i < $count; ++$i) {
        my $t = random_template(0);
        next if is_endless($t);
        my $data = pick(random_bytes(rand 40), random_bytes(rand 40), join('', map { chr rand 4 } 1 .. rand 40), 'some text  ', "text\0 \n \0",
            pack('C0U*', map { pick(65, 0xe9, 0x263a, 0x1f600) } 1 .. rand 10));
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
    my @zones = ('America/New_York', 'Europe/London', 'Asia/Kolkata', 'Australia/Lord_Howe', 'America/St_Johns', 'UTC',
        'America/Sao_Paulo', 'Asia/Kathmandu', 'EST5EDT,M3.2.0,M11.1.0', 'XYZ-3:30', '<+07>-7', 'NZST-12NZDT,M9.5.0,M4.1.0/3', '');
    foreach my $t (0, 1.5, -1.5, -1, 2**31, 2**33, 1e12, 253402300799, 253402300800, -62135596800, -62167104000,
        -62167104001, -62167219200, -62167219201, -1e11, -1e12, 1e15, -1e15, 67767976233316800, 67767976233316808, 1e17,
        -1e17, -67768100567755208, 'abc', undef, 9**9**9, -9**9**9, -sin(9**9**9), '12abc', '1e9')
    {
        case($run, 'gmtime', '', $t);
        case($run, $_, 'America/New_York', $t) foreach 'localtime', 'text';
    }
    my @day = (0, 0, 0, 1, 0);
    # (what is done with a year above 75 depends on the current year)
    foreach my $a ([@day, 1970], [@day, 70], [@day, 20], [@day, 0], [@day, 100], [@day, 999], [@day, 1000], [@day, -1],
        [@day, 40000], [@day, 2**31], [@day, '9999999999'], [@day, '2000 '], [@day, '0000'],
        [0, 0, 0, 29, 1, 2023], [0, 0, 0, 29, 1, 2024], [0, 0, 0, 29, 1, 2100], [0, 0, 0, 29, 1, 2000],
        ['00', '00', '00', '00', '00', '0000'], [0, 0, 0, '00', 0, 2000], [0, 0, 0, 32, 0, 2000], [0, 0, 0, 31, 3, 2000],
        [0, 0, 0, 1, -1, 2000], [0, 0, 0, 1, 12, 2000], [0, 0, 24, 1, 1, 2000], [0, 60, 0, 1, 1, 2000], [60, 0, 0, 1, 1, 2000],
        [59.5, 0, 0, 1, 1, 2000], ['59.75', 0, 0, 1, 1, 2000], [-1, 0, 0, 1, 1, 2000], [0, 0, -1, 1, 1, 2000],
        [0, 30, 2, 10, 2, 2024], [0, 30, 1, 3, 10, 2024], [0, 30, 2, 3, 10, 2024], [0, 0, 0, 6, 3, 2025], [0, 45, 1, 6, 9, 2024])
    {
        case($run, 'timegm', '', @$a);
        case($run, 'timelocal', $_, @$a) foreach 'America/New_York', 'Australia/Lord_Howe', 'UTC';
    }
    my $all = '%Y-%m-%d %H:%M:%S %a %A %b %B %C %D %e %F %h %I %j %M %p %R %r %T %U %u %V %W %w %X %x %y %G %g %c %n%t%%|';
    foreach my $a ([70, 70, 30, 40, 13, 100], [-1, -1, -1, 0, -1, 100], [60, 59, 23, 31, 11, 99], [61, 59, 23, 31, 11, 99],
        [0, 0, 0, 29, 1, 101], [0, 0, 0, 29, 1, 100], [0, 0, 0, 31, 11, 100], [0, 0, 12, 1, 0, 100, 5, 5, 1],
        [1.9, 0, 0, '1x', 0, 100], [0, 0], [0, 0, 0, 1, 0, 100, 0, 0, 0, 0])
    {
        case($run, 'strftime', 'UTC', $all, @$a);
    }
    case($run, 'strftime', 'UTC', $_, 0, 0, 0, 1, 0, 100) foreach '', "a\0b", 'x' x 100, '%A' x 40, '%%', 'abc';
    for (my $i = 0; $i < $count; ++$i) {
        my $tz = pick(@zones);
        my $t = pick(int(rand(2**32)), int(rand(2**32)), int(rand(2**34)) - 2**33, int(rand 2**38) - 2**37, random_number());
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
