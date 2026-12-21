#!/usr/bin/perl
# encodings.pl: write the tables of character encodings for crates/exifx/src/perl/encode
#
#   encodings.pl FILE
#
# They are made from the module Encode of the Perl that runs this script: all encodings that it has in the form of
# tables (the class Encode::XS), except those that need none. The file consists of numbers (7 bits in a byte, the
# lowest first, all but the last with the highest bit set) and strings (length and bytes):
#
#   number of encodings, and for each of them:
#       name, the module that has it, what stands for characters that it doesn't have, length of its data
#       number of tables that it is based on, and for each of them: length of the sequences of bytes, number of
#       the other table (in this file), and the way to its sequences (see `other_seq`)
#   the data of all encodings, compressed by zlib. Sequences of bytes are numbers: a single byte is itself, two
#   bytes start at 0x100, and three bytes at 0x10100.
#       number of ranges of sequences, and for each: distance from the last one, length, and the characters: the
#           difference from that of the other table, or else from the one that follows the last character. The
#           lowest bit is set for negative numbers. Those from 0x110000 on are several characters.
#       number of sequences that stand for several characters, which aren't encoded, and for each: number of
#           characters, characters
#       number of ranges of other sequences that aren't used to encode a character: distance, length
#       number of characters that are only encoded: difference from the last one, sequence
use strict;
use warnings;
no warnings 'utf8';
use Compress::Zlib;
use Encode qw(find_encoding FB_CROAK);

my $file = shift or die "Syntax: encodings.pl FILE\n";

my @special = qw(null ascii ascii-ctrl iso-8859-1);   # these don't need tables

# load the modules, and see which encodings they have
my %module = map { $_ => 'Encode' } keys %Encode::Encoding;
foreach my $module (qw(Byte CN EBCDIC JP KR Symbol TW)) {
    my %old = %Encode::Encoding;
    require "Encode/$module.pm";
    $module{$_} = "Encode::$module" foreach grep { !$old{$_} } keys %Encode::Encoding;
}

# encodings that have much in common with others, which must come first
my @based = (
    'jis0208-raw' => [], 'jis0212-raw' => [], 'ksc5601-raw' => [], 'gb2312-raw' => [], 'big5-eten' => [],
    'shiftjis' => [2, 'jis0208-raw', 'sjis'],
    'cp932' => [2, 'shiftjis', 'same'],
    'MacJapanese' => [2, 'shiftjis', 'same'],
    'euc-jp' => [2, 'jis0208-raw', 'high', 3, 'jis0212-raw', 'high'],
    'euc-kr' => [2, 'ksc5601-raw', 'high'],
    'cp949' => [2, 'euc-kr', 'same'],
    'MacKorean' => [2, 'euc-kr', 'same'],
    'euc-cn' => [2, 'gb2312-raw', 'high'],
    'cp936' => [2, 'euc-cn', 'same'],
    'MacChineseSimp' => [2, 'euc-cn', 'same'],
    'gb12345-raw' => [2, 'gb2312-raw', 'same'],
    'iso-ir-165' => [2, 'gb2312-raw', 'same'],
    'big5-hkscs' => [2, 'big5-eten', 'same'],
    'cp950' => [2, 'big5-eten', 'same'],
    'MacChineseTrad' => [2, 'big5-eten', 'same'],
);
my @ways = qw(same high sjis);

my @names = @based[grep { !($_ & 1) } 0..$#based];
my %based = @based;
{
    my %done = map { $_ => 1 } @names, @special;
    push @names, grep { !$done{$_} && ref find_encoding($_) eq 'Encode::XS' } sort Encode->encodings();
}

sub number { my ($n) = @_; my $s = ''; while ($n > 127) { $s .= chr($n & 127 | 128); $n >>= 7 } return $s . chr $n }
sub signed { my ($n) = @_; return number($n < 0 ? -$n * 2 - 1 : $n * 2) }
sub string { my ($s) = @_; return number(length $s) . $s }

# the number of a sequence of bytes, and the other way round
my @start = (0, 0, 0x100, 0x10100);
sub seq { my ($s) = @_; return $start[length $s] + unpack 'N', substr "\0\0\0$s", -4 }

# sequence of another table with probably the same character
sub other_seq
{
    my ($seq, $way) = @_;
    return $seq if $way eq 'same';
    my ($a, $b) = ($seq - ($seq >= 0x10100 ? 0x10100 : 0x100)) >> 8;
    ($a, $b) = ($a & 0xff, $seq & 0xff);
    return $a >= 0xa1 && $b >= 0xa1 ? 0x100 + ($a - 0x80 << 8) + $b - 0x80 : -1 if $way eq 'high';
    # Shift-JIS has two rows for each first byte
    return -1 if $b == 0x7f or $a >= 0xf0;
    my $row = ($a - ($a >= 0xe0 ? 0xc1 : 0x81)) * 2 + ($b >= 0x9f ? 1 : 0);
    my $col = $b >= 0x9f ? $b - 0x9f : $b - ($b > 0x7f ? 0x41 : 0x40);
    return 0x100 + ($row + 0x21 << 8) + $col + 0x21;
}

my (%chars, @header, @data);
foreach my $name (@names) {
    my $enc = find_encoding($name);
    # find all sequences
    my (%dec, $walk);
    $walk = sub {
        my ($prefix) = @_;
        foreach my $s (map { $prefix . chr } 0..255) {
            my $r = $enc->decode($s, 0);
            if ($r eq '') {
                $walk->($s);    # (this isn't complete)
            } else {
                my $exact = eval { my $copy = $s; $enc->decode($copy, FB_CROAK | Encode::LEAVE_SRC) };
                $dec{seq($s)} = $r if defined $exact;
                die "$name: $s isn't exact\n" if !defined $exact && $r !~ /\x{fffd}/;
            }
        }
    };
    $walk->('');
    # find all characters
    my %enc;
    my $rep = $enc->encode("\x{10fffd}", 0);
    foreach my $first (map { $_ << 10 } 0 .. 0x10ffff >> 10) {
        next if $first >= 0xd800 && $first < 0xe000;
        my @c = map { chr } $first .. $first + 0x3ff;
        next if $enc->encode(join('', @c), sub { '' }) eq '';
        foreach my $c (@c) {
            my $s = $enc->encode($c, sub { '' });
            $enc{$c} = seq($s) if $s ne '';
        }
    }
    # the characters of all sequences
    my @seqs = sort { $a <=> $b } keys %dec;
    my (@runs, @multi, $last, %codes);
    my @bases = @{$based{$name} || []};
    my %bases;
    while (my ($len, $base, $way) = splice @bases, 0, 3) { $bases{$len} = [$base, $way] }
    my $prev = -1;
    foreach my $seq (@seqs) {
        my $c = $dec{$seq};
        my $code = length $c == 1 ? ord $c : 0x110000 + @multi;
        push @multi, $c if length $c > 1;
        $codes{$seq} = $code;
        my $base = $bases{$seq < 0x100 ? 1 : $seq < 0x10100 ? 2 : 3};
        my $other = $base ? $chars{$$base[0]}{other_seq($seq, $$base[1])} : undef;
        my $diff = signed($code - (defined $other ? $other : $prev + 1));
        $prev = $code;
        if (@runs && $seq == $last + 1) {
            $runs[-1][1]++;
            $runs[-1][2] .= $diff;
        } else {
            push @runs, [$seq - (defined $last ? $last + 1 : 0), 1, $diff];
        }
        $last = $seq;
    }
    $chars{$name} = \%codes;
    my $data = number(scalar @runs) . join '', map { number($$_[0]) . number($$_[1]) . $$_[2] } @runs;
    $data .= number(scalar @multi) . join '', map { number(length) . join '', map { number(ord) } split // } @multi;
    # sequences that aren't used to encode, and characters that have none
    my @unused;
    my $next = 0;
    foreach my $seq (@seqs) {
        my $c = $dec{$seq};
        if (exists $enc{$c} && $enc{$c} == $seq) {
            delete $enc{$c};
        } elsif (length $c == 1) {
            if (@unused && $seq == $next) { $unused[-1][1]++ } else { push @unused, [$seq - $next, 1] }
            $next = $seq + 1;
        } else {
            my $s = eval { my $copy = $c; $enc->encode($copy, FB_CROAK | Encode::LEAVE_SRC) };
            die sprintf "%s: %x is encoded\n", $name, $seq if defined $s;
        }
    }
    $data .= number(scalar @unused) . join '', map { number($$_[0]) . number($$_[1]) } @unused;
    $prev = 0;
    my @more = sort { $a cmp $b } keys %enc;
    $data .= number(scalar @more) . join '', map { my $n = ord() - $prev; $prev = ord; number($n) . number($enc{$_}) } @more;
    my $packed = compress($data, 9);
    my %index = map { $names[$_] => $_ } 0..$#names;
    my %way = map { $ways[$_] => $_ } 0..$#ways;
    push @header, string($name) . string($module{$name}) . string($rep) . number(length $packed) . number(scalar keys %bases)
        . join '', map { number($_) . number($index{$bases{$_}[0]}) . number($way{$bases{$_}[1]}) } sort keys %bases;
    push @data, $packed;
    printf "%-22s %5d sequences, %3d of several characters, %4d not used, %4d only encoded: %d -> %d bytes\n",
        $name, scalar @seqs, scalar @multi, scalar @unused, scalar @more, length $data, length $packed;
}
open my $fh, '>', $file or die "$file: $!\n";
binmode $fh;
print $fh number(scalar @names), @header, @data;
close $fh or die;
print -s $file, " bytes\n";
