#!/usr/bin/perl
# unicode.pl: write the tables of Unicode for crates/exifx/src/perl/unicode
#
#   unicode.pl DIR
#
# They are made from the data of the Perl that runs this script, so that characters have the same
# properties as in Perl. These files are written to DIR:
#
#   properties.txt      A line for each set of characters: the names of the properties that it stands for, a
#                       tab, and the lengths of the ranges that belong to it and don't, in turns, starting with
#                       those that don't. A name with "!" stands for all other characters, and one with "&i" is
#                       for patterns that ignore the case of letters. Numbers are in base 16. Lines with "@" at
#                       the start have the other names for the properties that take a value.
#   cases.txt           Letters that change in upper case, lower case, at the start of words, and when the case is
#                       ignored: "first count step new", or "char new..." if it becomes more than one character
#   decompositions.txt  Canonical decompositions, compatible ones (with "<"), the class of characters that
#                       combine, and those that aren't composed
#   names.z             Names of characters, compressed by zlib
use strict;
use warnings;
use Compress::Zlib;
use Unicode::UCD;

my $dir = shift or die "Syntax: unicode.pl DIR\n";
my ($lib) = grep { -e "$_/unicore/UCD.pl" } @INC;
do "$lib/unicore/UCD.pl" or die;

sub save($$)
{
    my ($name, $data) = @_;
    open my $fh, '>', "$dir/$name" or die "$dir/$name: $!\n";
    binmode $fh;
    print $fh $data;
    close $fh or die;
    print "$name: ", length $data, " bytes\n";
}

# ---- properties ------------------------------------------------------------------------------------------------

{
    no warnings 'once';
    # names of all sets, and the files with their characters
    my %files = (%Unicode::UCD::loose_to_file_of, %Unicode::UCD::stricter_to_file_of);
    $files{"$_&i"} = $Unicode::UCD::caseless_equivalent{$_} foreach keys %Unicode::UCD::caseless_equivalent;
    my %names;
    foreach my $name (sort keys %files) {
        my $file = $files{$name};
        my $not = $file =~ s/!// ? '!' : '';
        my $def;
        if ($file =~ m{^#/(\d+)$}) {
            $def = $Unicode::UCD::inline_definitions[$1];
        } else {
            $def = do "$lib/unicore/lib/$file.pl" or die "$file\n";
        }
        my ($count, @list) = split ' ', $def;
        $count eq 'V' . @list or die "$file: $count\n";
        my $last = 0;
        push @{$names{join ' ', map { my $n = $_ - $last; $last = $_; sprintf '%x', $n } @list}}, "$not$name";
    }
    my %aliases;
    my $props = \%Unicode::UCD::loose_property_name_of;
    push @{$aliases{$$props{$_}}}, $_ foreach sort keys %$props;
    my @aliases = map { "\@$_\t@{$aliases{$_}}" } sort keys %aliases;
    save('properties.txt', join '', map { "$_\n" } sort(map { "@{$names{$_}}\t$_" } keys %names), @aliases);
}

# ---- upper and lower case --------------------------------------------------------------------------------------

{
    my $out = '';
    no warnings;
    foreach (
        [upper => sub { uc $_[0] }],
        [lower => sub { lc $_[0] }],
        [title => sub { ucfirst $_[0] }],
        [fold => sub { CORE::fc $_[0] }],
    ) {
        my ($name, $change) = @$_;
        $out .= "$name\n";
        my (@run, @more);
        my $end = sub {
            $out .= sprintf "%x %x %x %x\n", @run if @run;
            @run = ();
        };
        foreach my $c (0 .. 0x1ffff) {
            my $s = chr $c;
            utf8::upgrade($s);
            my $new = $change->($s);
            next if $new eq $s;
            if (length $new > 1) {
                push @more, join ' ', map { sprintf '%x', ord } $s, split //, $new;
                next;
            }
            my $to = ord $new;
            if (@run and $to - $c == $run[3] - $run[0]) {
                # (the letters of a pair follow each other in many scripts)
                my $step = $c - $run[0] - ($run[1] - 1) * $run[2];
                if ($run[1] == 1 and $step <= 2) {
                    @run[1, 2] = (2, $step);
                    next;
                } elsif ($run[1] > 1 and $step == $run[2]) {
                    ++$run[1];
                    next;
                }
            }
            $end->();
            @run = ($c, 1, 1, $to);
        }
        $end->();
        $out .= "$_\n" foreach @more;
    }
    save('cases.txt', $out);
}

# ---- normalization --------------------------------------------------------------------------------------------

{
    my $out = '';
    my $rows = sub {
        my ($name, $file, $row) = @_;
        my $table = do "$lib/unicore/$file" or die "$file\n";
        $out .= "$name\n";
        foreach (split /\n/, $table) {
            my ($first, $last, $val) = split /\t/;
            $out .= $row->(hex $first, hex($last || $first), $val);
        }
    };
    $rows->('decompositions', 'Decomposition.pl', sub {
        my ($first, $last, $val) = @_;
        return '' if $first >= 0xac00 and $first <= 0xd7a3; # (Hangul has rules for this)
        my $kind = $val =~ s/^<\S*>\s*// ? '<' : '';
        my @chars = map { sprintf '%x', hex } split ' ', $val;
        return join '', map { sprintf("%x %s\n", $_, "$kind@chars") } $first .. $last;
    });
    $rows->('classes', 'CombiningClass.pl', sub { $_[2] ? sprintf("%x %x %d\n", @_) : '' });
    my $table = do "$lib/unicore/lib/CompEx/Y.pl" or die;
    my (undef, @list) = split ' ', $table;
    $out .= "excluded\n";
    while (my ($first, $end) = splice @list, 0, 2) {
        $out .= sprintf "%x %x\n", $first, $end - 1;
    }
    save('decompositions.txt', $out);
}

# ---- names ---------------------------------------------------------------------------------------------------

{
    my $names = do "$lib/unicore/Name.pl" or die;
    my ($out, $last) = ('', 0);
    foreach (split /\n\n/, $names) {
        my ($chars, $name) = split /\n/;
        my ($first, @more) = map hex, split ' ', $chars;
        # (the distance from the last one makes this shorter)
        $out .= join(' ', map { sprintf '%x', $_ } $first - $last, @more) . "\t$name\n" if $first >= $last;
        $out .= join(' ', map { sprintf '%x', $_ } $first, @more) . "=\t$name\n" if $first < $last;
        $last = $first;
    }
    save('names.z', compress($out, 9));
    print "  ", length $out, " bytes of text\n";
}
