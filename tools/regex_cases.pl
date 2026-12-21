#!/usr/bin/perl
# regex_cases.pl: make test cases for regular expressions, with the results of Perl
#
#   regex_cases.pl fixed > FILE
#   regex_cases.pl random SEED COUNT [KIND] > FILE
#   regex_cases.pl patterns SEED COUNT [1] < PATTERNS > FILE
#
# PATTERNS is a list from regex_patterns.pl, COUNT the number of texts for each of them. The
# additional 1 only keeps those that match, which makes a smaller file.
#
# KIND is "simple" or "full", or "chars" for texts and patterns with any characters.
#
# Each line of the output contains fields separated by tabs. Strings are encoded like in
# URLs. "%u" at the start of a string says that it consists of characters (utf8::is_utf8), and
# "%{100}" is a character that doesn't fit into a byte. A result with groups contains the start and
# end of the match and of all groups (u if undefined), and the values of $+ and $^N.
#   re FLAGS PATTERN RESULT     "ok", with the pattern as a string if this isn't (?^FLAGS:PATTERN),
#                               or "error" and the message
#   w WARNINGS                  warnings about this pattern
#   m TEXT - RESULT             first match with groups
#   p TEXT POS RESULT           the same for a match starting at a position
#   g TEXT - RESULT             start and end of all matches
#   r TEXT - RESULT             text with all matches replaced
#   s TEXT LIMIT RESULT         fields of split
use strict;
use warnings;

binmode STDOUT;
binmode STDIN;
my ($mode, @args) = @ARGV;
$mode ||= '';

# another pattern that must give the same results
my $same_re;

sub encode {
    my $s = shift;
    return '~' unless defined $s;
    my $flag = utf8::is_utf8($s) ? '%u' : '';
    $s =~ s/([%,~\0-\x20\x7f-\xff])/sprintf('%%%02x', ord $1)/ge;
    $s =~ s/([^\0-\xff])/sprintf('%%{%x}', ord $1)/ge;
    utf8::encode($s);
    return $flag . $s;
}

# the last match
sub result {
    my @r;
    for my $i (0 .. $#+) {
        push @r, defined $-[$i] && defined $+[$i] ? "$-[$i]-$+[$i]" : 'u';
    }
    return "@r " . encode($+) . '/' . encode($^N);
}

# print a pattern, and return it compiled
sub pattern {
    my ($src, $flags) = @_;
    my @warnings;
    my $re;
    {
        local $SIG{__WARN__} = sub { push @warnings, $_[0] };
        $re = eval "qr/\$src/$flags";
    }
    my $err = $@;
    s/ at (\(eval \d+\)|\S+) line \d+(, <\w+> line \d+)?\.\n\z// foreach $err, @warnings;
    # (when Perl gives the second one depends on its optimizer)
    @warnings = grep !/is experimental|^Quantifier unexpected on zero-length/, @warnings;
    my $result = 'ok';
    if (not defined $re) {
        $result = 'error ' . encode($err);
    } elsif ("$re" ne "(?^$flags:$src)") {
        $result .= ' ' . encode("$re");
    }
    print join("\t", 're', $flags, encode($src), $result), "\n";
    print "w\t", join(',', map { encode($_) } @warnings), "\n" if @warnings and defined $re;
    return $re;
}

# the result of one kind of test, undef if there is none
sub try {
    my ($re, $s, $kind, $arg) = @_;
    no warnings;
    my $r = 'no';
    my $ok = eval {
        if ($kind eq 'm') {
            $r = result() if $s =~ $re;
        } elsif ($kind eq 'p') {
            return 0 if $arg > length $s;
            pos($s) = $arg;
            $r = result() if $s =~ /$re/g;
        } elsif ($kind eq 'g') {
            my @all;
            while ($s =~ /$re/g) {
                push @all, "$-[0]-$+[0]";
                last if @all >= 50;
            }
            $r = "@all";
        } elsif ($kind eq 'r') {
            $r = encode($s) if $s =~ s/$re/<$&>/g;
        } elsif ($kind eq 's') {
            $r = join ',', map { encode($_) } split($re, $s, $arg);
        }
        1;
    };
    return $r if $ok;
    return $@ =~ /^Infinite recursion/ ? 'endless' : undef;
}

# print the results of a pattern for a text. The kinds are the letters above
sub text {
    my ($re, $text, @kinds) = @_;
    foreach (@kinds) {
        my ($kind, $arg) = /^(\w)(.*)/;
        my $r = try($re, $text, $kind, $arg);
        next unless defined $r;
        # (see random_cases)
        next if $same_re and $r ne (try($same_re, $text, $kind, $arg) // '');
        print join("\t", $kind, encode($text), length $arg ? $arg : '-', $r), "\n";
    }
}

#------------------------------------------------------------------------------
# random patterns

my @chars = ('a', 'a', 'b', 'b', 'c', 'A', 'B', '1', ' ', "\n", '_', '-', "\0", "\xe9", "\xe9", "\xc9", "\xdf", 's', 'S', 's',
    'k', 'K', 'f', 'i', 'l', 't', ',', '.', '3', "'", "\x{100}", "\x{101}", "\x{17f}", "\x{212a}", "\x{1e9e}", "\x{fb01}", "\x{fb05}", "\x{2019}",
    "\x{2028}", "\x85", "\xa0", "\xb5", "\x{3bc}", "\x{300}", "\x{300}", "\x{3a3}", "\x{3c3}", "\x{3c2}", "\x{1f600}", "\x{390}",
    "\x{3b9}", "\x{308}", "\x{301}", "\x{661}", "\x{4e2d}", "\x{1c5}", "\x{1c4}", "\r");
my @char_atoms = ('\x{100}', '[\x{100}-\x{1ff}]', '[^\x{e9}]', '\p{L}', '\p{Lu}', '\PL', '\p{IsUpper}', '\X', '\R', '\h', '\v', '\w', '\W',
    '\s', '\S', '\d', '\D', '[\w\x{300}]', '\p{Script=Greek}', '[[:alpha:]]', '[[:^upper:]]', '[[:lower:]]', '\x{e9}', '[^\w]', '[\W_]',
    '\N{U+17f}', '[\x{df}]', '[^\x{df}]', '[s-t]', '[\x{3c2}a]', '\x{1e9e}', '\x{fb01}', '\p{Han}', '\P{Latin}', '[^\n]', '[^a]', '\b', '\B',
    'ss', 'fi', 'st', '[\x{fb00}-\x{fb06}]', '\x{390}', '[[:punct:]]', '\p{Mn}', '\x{17f}', '\x{4e2d}', '[k]', '[\h\v]', '.', '.', '\b{wb}', '\b{sb}', '\b{gcb}', '\b{lb}', '\B{wb}', '\B{lb}');
my @alphabet = ('a', 'a', 'a', 'b', 'b', 'b', 'c', 'A', 'B', '1', ' ', "\n", '_', '-', "\0", "\xe9");
my ($groups, $in_look, $kind);

sub pick { return $_[rand @_] }

sub random_atom {
    my $depth = shift;
    my $r = rand;
    if ($kind eq 'chars' and ($r < 0.6 or $depth <= 0)) {
        return pick(@char_atoms) if $r < 0.35;
        my $c = pick(@chars);
        return $c =~ /[\0\n]/ ? 'a' : $c;
    }
    return pick('a', 'b', 'c') if $r < 0.45 or $depth <= 0;
    return pick('.', '[ab]', '[^a]', '\w', '\W', '\d', '\s', '\S', '[a-c]', '[^\n]', '\N', '[\w-]') if $r < 0.6;
    if ($r < 0.65) {
        return pick('^', '$', '\b', '\B', '\A', '\z', '\Z', '^', '$', '\b') if $kind ne 'simple';
        return pick('^', '$', '\b', '\B');
    }
    return pick('\n', '\R', '\h', '\v', '\x{e9}', '\xe9', '[\xe9\0]', '\0', 'A', '_', ' ') if $r < 0.68;
    if ($r < 0.82) {
        ++$groups;
        return '(' . random_alternatives($depth - 1) . ')';
    }
    return '(?:' . random_alternatives($depth - 1) . ')' if $r < 0.9 or $kind eq 'simple';
    if ($r < 0.93) {
        my $n = pick(1 .. ($groups || 1), 1 .. $groups + 1);
        return $n <= $groups ? pick("\\$n", "\\g{$n}", "\\g{-" . ($groups + 1 - $n) . '}') : pick('a', 'b');
    }
    if ($r < 0.96) {
        ++$in_look;
        my $s = pick('(?=', '(?!') . random_alternatives($depth - 1) . ')';
        --$in_look;
        return $s;
    }
    return pick('(?<=', '(?<!') . pick('a', 'b', '\w', '.', 'ab', '[^a]', '^', '\b', 'a.', '(?:ab|ba)') . ')' if $r < 0.97;
    return '(?>' . random_alternatives($depth - 1) . ')' if $r < 0.98;
    if ($r < 0.99) {
        my $n = pick(1 .. $groups || 1);
        return $n <= $groups ? "(?($n)" . random_sequence($depth - 1) . (rand() < 0.7 ? '|' . random_sequence($depth - 1) : '') . ')' : 'b';
    }
    return '(?i:' . random_alternatives($depth - 1) . ')' if $r < 0.995;
    return $in_look ? 'a' : '\K';
}

sub random_quantifier {
    my $q = pick('*', '+', '?', '*', '+', '?', '{2}', '{1,2}', '{0,2}', '{2,}', '{1,}', '{0,1}', '{3}', '{1}');
    $q .= pick('', '', '', '?', '?', $kind eq 'simple' ? '' : '+');
    return $q;
}

sub random_sequence {
    my $depth = shift;
    my $s = '';
    foreach (1 .. pick(1, 1, 2, 2, 3, 4)) {
        my $atom = random_atom($depth);
        # (`\b{` starts something else)
        $atom .= random_quantifier() if rand() < 0.4 and $atom ne '\K' and ($kind ne 'chars' or $atom !~ /^\\[bB]/);
        $s .= $atom;
    }
    return $s;
}

sub random_alternatives {
    my $depth = shift;
    my $r = rand;
    return random_sequence($depth) if $r < 0.65;
    return join '|', map { rand() < 0.05 ? '' : random_sequence($depth) } 1 .. ($r < 0.9 ? 2 : 3);
}

sub random_text {
    my $n = pick(0 .. 12);
    return join '', map { pick(@chars) } 1 .. $n if $kind eq 'chars';
    my $few = rand() < 0.6 ? 6 : @alphabet;
    return join '', map { $alphabet[rand $few] } 1 .. $n;
}

# a string without wide characters can have the flag or not
sub random_flag {
    rand() < 0.5 ? utf8::upgrade($_[0]) : utf8::downgrade($_[0], 1);
}

sub random_cases {
    my ($seed, $count, $which) = @_;
    srand $seed;
    my @all;
    for my $i (1 .. $count) {
        $kind = $which || pick('simple', 'full', 'full');
        ($groups, $in_look) = (0, 0);
        my $src = random_alternatives(3);
        # (elsewhere it depends on the optimizer where Perl starts, and whether //g ends)
        $src = pick('', '', 'a', '.', 'ab') . '\G' . $src if $kind ne 'simple' and rand() < 0.03 and $src !~ /\|/;
        my $flags = join '', grep { rand() < ($kind eq 'chars' && $_ eq 'i' ? 0.4 : 0.08) } 'm', 's', 'i';
        if ($kind eq 'chars') {
            $flags .= pick('', '', '', '', '', 'u', 'a', 'aa');
            random_flag($src);
        }
        # (Perl 5.34 ignores the limit of a loop over \R)
        next if $src =~ /\\R\)*(?:[?{]|[*+]\?)/;
        my @tests;
        foreach (1 .. 6) {
            my $text = random_text();
            random_flag($text) if $kind eq 'chars';
            push @tests, [$text, 'm', pick('g', 'r', 's0', 's-1', 's3', 'p' . int(rand(length($text) + 1)))];
        }
        push @all, [$src, $flags, @tests];
    }
    while (my @some = splice @all, 0, 200) {
        next if in_time(20, sub { random_tests($_) foreach @some });
        # leave out the patterns that take too long
        foreach my $case (@some) {
            in_time(2, sub { random_tests($case) });
        }
    }
}

sub random_tests {
    my ($src, $flags, @tests) = @{$_[0]};
    my $re = pattern($src, $flags) or return;
    # The optimizer of Perl 5.34 has errors: "aab" =~ /^{2,}+b/ matches, and "bac" =~ /(?=b*)\w(?<=a)/
    # doesn't. It can't do much with an additional alternative, so leave out the texts for
    # which this makes a difference.
    $same_re = eval { no warnings; eval "qr/(?:\$src|(?s:.)(*FAIL))/$flags" };
    text($re, @$_) foreach @tests;
}

# print what a function prints, unless it takes more than some seconds
sub in_time {
    my ($seconds, $code) = @_;
    my $pid = open(my $in, '-|') // die "Can't fork: $!\n";
    if (not $pid) {
        # (this ends the process, also in the middle of a match)
        alarm $seconds;
        $code->();
        exit 0;
    }
    binmode $in;
    my $out = do { local $/; <$in> };
    close $in or return 0;
    print $out if defined $out;
    return 1;
}

#------------------------------------------------------------------------------
# patterns from elsewhere: texts that match them are made from the pattern

my $samples_re;

# make a text that (probably) matches a pattern. This knows the usual syntax only
sub sample {
    my ($src) = @_;
    my @tokens = $src =~ /\G(
        \\x\{[0-9a-fA-F]+\} | \\x[0-9a-fA-F]{1,2} | \\[0-3][0-7]{0,2} | \\c. | \\[pP](?:\{[^}]*\}|.) | \\[gk]\{[^}]*\} | \\.
        | \[\^?\]?(?:\[:\^?\w+:\]|\\.|[^\]\\])*\] | \(\?\#[^)]*\) | \(\?<?[=!] | \(\?(?:<\w+>|[\w^-]*:|>|\|) | \(\?[\w^-]*\)
        | [*+?][?+]? | \{\d*,?\d*\}[?+]? | . )/gxs;
    my $pos = 0;
    my @groups;
    my $alternatives;
    my $sequence = sub {
        my $s = '';
        while ($pos < @tokens and $tokens[$pos] ne '|' and $tokens[$pos] ne ')') {
            my $t = $tokens[$pos++];
            my $start = $pos;
            my $atom = '';
            my $again;      # makes the atom again for a loop
            if ($t =~ /^\((.*)/s) {
                my $kind = $1;
                next if $kind =~ /^\?(#|[\w^-]*\))/;
                my $n = ($kind eq '' or $kind =~ /^\?<\w/) ? push(@groups, '') : 0;
                my $from = $pos;
                $atom = $alternatives->();
                ++$pos;     # )
                my $end = $pos;
                $groups[$n - 1] = $atom if $n;
                $again = sub { my $p = $pos; $pos = $from; my $r = $alternatives->(); $pos = $p; $r };
                # what a look-around wants is usually repeated by what comes next
                ($atom, $again) = ('', sub { '' }) if $kind =~ /^\?<?[=!]/;
            } else {
                $again = sub { sample_char($t, \@groups) };
                $atom = $again->();
            }
            if ($pos < @tokens and $tokens[$pos] =~ /^([*+?]|\{(\d*)(,?)(\d*)\})/ and $tokens[$pos] ne '{') {
                my ($min, $max) = $1 eq '*' ? (0, 3) : $1 eq '+' ? (1, 4) : $1 eq '?' ? (0, 1) : ($2 || 0, $3 ? (length $4 ? $4 : $2 + 3) : $2);
                ++$pos;
                $max = $min + 5 if $max > $min + 5;
                my $n = $min + int rand($max - $min + 1);
                $atom = $n ? join('', $atom, map { $again->() } 2 .. $n) : '';
            }
            $s .= $atom;
        }
        return $s;
    };
    $alternatives = sub {
        my @all = ($sequence->());
        while ($pos < @tokens and $tokens[$pos] eq '|') {
            ++$pos;
            push @all, $sequence->();
        }
        return $all[rand @all];
    };
    my $s = $alternatives->();
    return $s;
}

# a character that matches a single token
sub sample_char {
    my ($t, $groups) = @_;
    return '' if $t =~ /^(\^|\$|\\[AZzbBGKEQ])$/;
    return $t if length $t == 1 and $t ne '.';
    return $$groups[$1 - 1] // '' if $t =~ /^\\([1-9])$/;
    my $re = eval { qr/\A$t\z/s } or return '';
    # prefer readable characters
    foreach (1 .. 12) {
        my $c = pick(map { chr } 0x20 .. 0x7e);
        return $c if $c =~ $re;
    }
    my @all = grep { $_ =~ $re } map { chr } 0 .. 255;
    return @all ? pick(@all) : '';
}

# change a text a little
sub mutate {
    my $s = shift;
    my $i = int rand(length($s) + 1);
    my $r = rand;
    return substr($s, 0, $i) if $r < 0.15;
    return substr($s, $i) if $r < 0.3;
    if ($r < 0.5 and $i < length $s) { substr($s, $i, 1) = ''; return $s }
    if ($r < 0.7 and $i < length $s) { substr($s, $i, 1) = chr(ord(substr $s, $i, 1) ^ 0x20); return $s }
    substr($s, $i, 0) = pick(' ', "\n", '0', 'a', ',', "\0", $s);
    return $s;
}

# cases for a list of patterns (lines with flags, tab, encoded pattern)
sub pattern_cases {
    my ($seed, $texts, $short) = @_;
    srand $seed;
    while (<STDIN>) {
        chomp;
        my ($flags, $src) = split /\t/;
        $src =~ s/%([0-9a-f]{2})/chr hex $1/ge;
        my $re;
        if ($short) {
            # without the lines of patterns nothing matches
            $re = eval { no warnings; eval "qr/\$src/$flags" } or next;
        } else {
            $re = pattern($src, $flags) or next;
        }
        my (@good, @other, %seen);
        foreach (1 .. 4 * $texts) {
            my $s = sample($src);
            next if length $s > 300;
            $s = pick(' ', 'x', "\0", 'a1', "\n") . $s if rand() < 0.15 and not $short;
            $s = $s . pick(' ', 'x', "\0", 'a1', "\n") if rand() < 0.15 and not $short;
            push @good, $s if $s =~ $re and not $seen{$s}++;
            my $m = mutate($s);
            push @other, $m if not $seen{$m}++;
        }
        splice(@good, $texts) if @good > $texts;
        splice(@other, $texts) if @other > $texts;
        if ($short) {
            next unless @good;
            pattern($src, $flags);
            text($re, $_, 'm') foreach @good;
        } else {
            text($re, $_, 'm', pick('g', 'r', 's0', 's-1')) foreach @good, @other;
        }
    }
}

#------------------------------------------------------------------------------
# cases written by hand

sub fixed_cases {
    # the messages of these
    pattern($_, '') foreach split /\n/, <<'END';
(
a(b
)
a)b
*a
+
?
a**
a*+
a+*
a{2}{3}
a*?+
a??+
[a
[
[]
[]a]
[^]a]
[z-a]
[a-\d]
[\d-z]
[[:foo:]]
[[:alpha:]]
[:alpha:]
[[.a.]]
[[=a=]]
[[:^alpha:]]
[[:alpha]
(?
(?a
(?z)
(?z:a)
(?i
(?i-
(?i-z)
(?<
(?<a
(?<a>
(?<1>a)
(?<n>a)\k<n>
\k<x>
\k
\k<
\k<n
\k{n
\k'n
(?P<n>a)(?P=n)
(?P=n)
(?P>n)
(?P
(?Px
(?&n)
(?&
(?1)
(?2)a
(?+1)
(?-1)
\1
(a)\2
\g1
(a)\g1
(a)\g{1}
(a)\g{-1}
(a)\g{-2}
\g{
\g
\g{1
\g{abc}
\g0
\g{0}
(a)\10
(a)\11
\8
\88
(a)\8
\x{
\x{41
\x{41}
\x{ 41 }
\o
\o{
\o{101}
\o{}
\N
\N{
\N{U+41}
\N{3}
\cA
\c
\c{
a{
a{,}
a{2
a{2,
a{70000}
a{65534}
a{65535}
a{1,65535}
{
{2}
x{2}{
\b{gcb}
\b{foo}
\b{
a{0}
\p{L}
\pL
\p
\p{
\C
\X
^*
^+a
$*
\b+
(?=a)*
(?:)*
(?<=a*)b
(?<=a{1,300})b
(?<=a{1,255})b
(?<!a+)b
(?#
(?#abc
(?#abc)d
(?(
(?(1
(?(1)
(?(1)a
(?(1)a|b|c)
(a)?(?(1)a|b)
(?(<n>)a)
(?(?=a)a|b)
(?(DEFINE)a)
(?(DEFINE)a|b)
(?(foo)a)
(?(R)a)
(?(?{1})a|b)
(?{1})
(??{1})
(?|(a)|(b))
(?|
(?>a
(?>a)
(?!
(?=
(?<=
(?<!
(?:
(?^i:a)
(?^
(?^-i:a)
(?^i
(*F)
(*FOO)
(*
(*ACCEPT)
(*PRUNE:a)
(*MARK)
(*:a)
(*pla:a)
(*positive_lookahead:a)
(*nlb:a)
(*atomic:a)
a|*b
(|a)*
a\
\
[\
[a\
(?i)(?-i)a
(?imsxn-imsxn:a)
(?a)a
(?aa)a
(?aaa)a
(?u)a
(?l)a
(?d)a
(?au)a
(?-a)a
(?p)a
(?xx)a b
(?x)a b # c
(?x)a b # c)
(?x)(?:a b # c)
\i
\y
\_
\-
\<
\K
\K+
\K{1,}+
(?:\K)+
(?=a\K)
(?<=\K)
a\Gb
[\N]
[\b]
[\R]
[\h]
[\1]
[\12]
[\x{41}]
[\x{100}]
[\N{U+41}]
[\cA]
[a-]
[-a]
[a-z-9]
[+--]
[a\-z]
[\w-a]
[a-[:digit:]]
[^\S\s]
[a-\x{41}]
(?<n>a)(?<n>b)\k<n>
(?'n'a)
(?P<a
(?P=
(?P>
(?<n>a)(?&n)
(?0)a
(?<=a|bc)d
(?<!a|bc)d
\w{x}
(a){
a|{b
^{
a*{b
^{2}
(?:\b)+x
^+
[=a=]
[^:alpha:]
a[:foo:]b
(?ua)
(?ll)
END
    pattern('(' x 1001 . ')' x 1001, '');

    # text, pattern, flags
    my @cases = (
        ['ab', '^(?:(a)|b)*$'], ['aba', '^(?:(a)|(b))*$'], ['xaxb', '^(?:x(a)*b?)*'], ['xax', '^(?:x(a)*)*$'],
        ['xax', '^(?:x(a)?)*$'], ['xax', '^(?:x(a|b)*)*$'], ['xabx', '^(?:x(ab)*)*$'], ['xabx', '^(?:x(ab|c)*)*$'],
        ['xabx', '^(?:x(ab|cd)*)*$'], ['ac', '(?!(a)b)a'], ['ac', '^(?!(a)b)a(c)'], ['ab', '^(?=(a))(?!(a)c)ab'],
        ['abab', '^(?:(?:(a)x|ab)|(b))*'], ['aab', '^(?:(a)(b)?)*'], ['abac', '^(?:(a)(?:b(x)?|c))*'],
        ['abaab', '^(?:(?:(a)b)|(a)a|(?:(a)c|ab))*$'], ['abab', '^(?:(a)(b)|(?:(a)x|a)b)*$'], ['foobar', '(?<=fo?o)bar'],
        ['foobar', '(?<=(o{1,3}))bar'], ['foobar', '(?<=(foo|bar))bar'],
        ['aaaaaaaaaa', '^(a|aa)+?$'], ['aaaaaa', '(a{0,2}?)*$'], ['aab', '(a*)*b'], ['aab', '(a*)+b'], ['b', '(a*)+b'],
        ['b', '(a*)*b'], ['ab', '(?:(a)|)*b'], ['abc', '(?:a|(b)|)*c'], ["foo\n", 'o$'], ["foo\n", 'o\Z'], ["foo\n", 'o\z'],
        ["foo\n\n", 'o$'], ["foo\nbar", 'o$', 'm'], ["a\n", '^$', 'm'], ['abac', '^(?:(a)(b)|ac)*$'], ['aXbX', '^(?:(?:(a)|(b))X)*?$'],
        ['abcabd', '^(?>(a)b(c)|(a)bd)*$'], ['abcab', '^(?:(a)b(c)|(?=(a)bc)abc|ab)*$'], ['aad', '^(?:(a)*b|(a)*c|aa(d))'],
        ["\r\n\n", '\R*\n'], ["\r\n", '\R+\n'], ["\r\n", '\R\n'], ["\r\n\r\n", '(\R)*\n'], ["a\x85b", 'a\Rb'], ["\r\nab", '\X*b'],
        ['ab', '(a){0}b'], ['ab', '(?<x>a){0}(?&x)b'], ['xaxa', '^(?:x(a)*)*\1$'], ['xax', '^(?:x(a)?)*\1$'], ['aA', '(a)\1', 'i'],
        ['aaa', '(?:\1a|(a))*$'], ['ababa', '(?:(\2a)|(b)|a)*$'], ['abcabc', '(?<x>abc)\k<x>'], ['bb', '(?:(?<x>a)|(?<x>b))\k<x>'],
        ['xyz', '(?|(x)|(y)(z))+(a)?'], ['ab', '(a)?(?(1)b|c)'], ['c', '(a)?(?(1)b|c)'], ['cb', '(?(?!a)c|ab)'], ['ab', '(?(?=(a))\1b|c)'],
        ['((a)(b))', '\((?:[^()]|(?R))*\)'], ['((a)(b))', '^(\((?:[^()]|(?1))*\))$'], ['abccba', '^((.)(?1)\2|.?)$'],
        ['aabb', '^(?<x>a(?&x)?b)$'], ['abab', '^(?:(a|b)(?1))+$'], ['aaab', '(?(DEFINE)(?<x>a+))(?&x)ab'], ['ab', '(?<n>(?(R)a|b))'],
        ['xx', '(?+1)(x)'], ['aa', 'a(?R)?'], ['abc', 'a(?:b(*ACCEPT)x|y)z'], ['abc', '(a(b(*ACCEPT)x|y)z)'], ['aaab', '(*COMMIT)b'],
        ['aaab', 'a+(*PRUNE)b'], ['aaabaaab', 'a+b?(*COMMIT)c'], ['abd', 'a(*F)|b'],
        ["\xe9", '\w'], ["\xe9", '(?u)\w'], ["\xe9", '[[:alpha:]]'], ["\xe9", '\p{L}'], ["\xe9\xe8", '\p{L}\w'], ["\xe9", '\w|\x{100}'],
        ["\xe9", '(?i)\xc9'], ["\xe9", '(?iu)\xc9'], ["\xa0", '\s'], ["\xa0", '\h'], ["\x85", '\v'], ["\x0b", '\s'], ['K', '(?i)\x{212a}'],
        ['a', '[[:upper:]]', 'i'], ["\xff", '\w'], ["\xff\n", '.', 's'], ['a b', 'a b', 'x'], ['a b', 'a[ ]b', 'x'], ['a b', 'a[ ]b', 'xx'],
        ['a#b', 'a\#b', 'x'], ['aaa', 'a {2}', 'x'], ['aaa', 'a + ?', 'x'], ['aaa', "a # comment\n+", 'x'], ['aaa', 'a(?#comment)(?#b)+'],
        ['ab', '(?<x>a)(b)', 'n'], ['ab', '(?-n:(a))(b)', 'n'], [']', '[]]'], ['-', '[a-]'], ['\\', '[\\\\]'], ["\x08", '[\b]'], ["\n", '[\12]'],
        ['-', '[a-[:digit:]]'], ['E', '[a-e]', 'i'], ['k', '[\x{100}-\x{2130}]', 'i'], ["\x7f", '[[:cntrl:]]'], 
        ['A+1', 'a\+1', 'i'], ['foo.bar', '\.(?!.*\.)'], ['aaa', 'a{ 2 }'], ['a{,2}', 'a{,2}'], ['aaaa', '(?>a+)a|a{3}'], ['aaaa', 'a{2}+a'],
        ['aaaa', 'a{1,2}+a{2}'], ['aAbB', '(?i:a)+b'], ['aB', '((?i)a)b|aB'], ["x\ty", '\ct|\t'], ["\x1b[0m", '\e\[\d*m'], ["\0\0\1", '\0+\x01'],
    );
    foreach (@cases) {
        my ($text, $src, $flags) = @$_;
        my $re = pattern($src, $flags || '') or next;
        text($re, $text, 'm');
    }

    # all matches and replacements
    @cases = (
        ['x*', 'abc', 'axxb', ''], ['a??', 'aab'], ['a*?', 'aab'], ['\b', 'aab', 'ab cd'], ['(?=(a))', 'aab'], ['$', 'aab', "aab\n"],
        ['|a', 'aab'], ['a|', 'aab'], ['(?=b)|bb|a', 'aabb'], ['^', 'abc'], ['(?<=b)', 'abc'], ['\K', 'foo.bar'], ['o\K', 'foobar'],
        ['(?=o)\K|o', 'foobar'], ['a\K|a', 'aaa'], ['\Ga', 'aabaa'], ['\G\d', '12a3'], ['.', "a\nb"], ['a\Gb', 'abab'], ['.*?\Ga', 'aab'],
    );
    foreach (@cases) {
        my ($src, @texts) = @$_;
        my $re = pattern($src, '') or next;
        text($re, $_, 'g', 'r') foreach @texts;
    }

    # pattern, text, limits
    @cases = (
        ['', 'abc', 0, 2, -1], [',', 'a,b,,c,,', 0, -1, 2, 1, 5], ['(,)', 'a,b,c', 0, 2], ['(,)|(x)', 'a,b,c', 0], [',', ',a,b', 0],
        [',', '', 0, -1], [',', ',', 0, -1], ['(,)', ',,', 0], ['b*', 'abc', 0], ['b*', 'abbbc', 0], ['b*', 'bbabc', 0], ['(b*)', 'abc', 0],
        ['\s', ' a b  c ', 0], ['\s+', ' a b  c ', 0], [' ', ' a b c ', 0], ['^', "a\nb\n\nc\n", 0, 2], ['\A', "a\nb\n", 0], ['^b', "a\nb\nbc", 0],
        ['(?=b)', "a\nb\nc", 0], ['$', "a\nb", 0], ['(?i)x', 'aXbxc', 0], ['\b', 'hi there', 0], ['(?<=b)', 'abc', 0], ['(b)?', 'abc', 0],
        ['(z)?', 'abc', 0, -1], ['(\d)', 'a1b2c3', 0, 2], [':', 'a:b:c:', 3, 4], ['(?:(-)|(,))', '-1,2', 0], ['\0', "a\0b\0\0", 0, -1],
    );
    foreach (@cases) {
        my ($src, $text, @limits) = @$_;
        my $re = pattern($src, '') or next;
        text($re, $text, map { "s$_" } @limits);
    }
}

if ($mode eq 'random') {
    random_cases(@args);
} elsif ($mode eq 'fixed') {
    fixed_cases();
} elsif ($mode eq 'patterns') {
    pattern_cases(@args);
} else {
    die "Usage: $0 fixed\n       $0 random SEED COUNT [KIND]\n       $0 patterns SEED COUNT [1] < PATTERNS\n";
}
