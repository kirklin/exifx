#!/usr/bin/perl
# Write the tables of crates/exifx/src/cli/output/width.rs, with the Unicode data of Perl:
#   perl tools/width.pl > crates/exifx/src/cli/output/width_tables.rs
use strict;
use warnings;

# ranges of characters that match, where unassigned characters may be part of a range
sub ranges
{
    my $re = shift;
    my (@list, $open);
    foreach my $c (0 .. 0xd7ff, 0xe000 .. 0x3ffff) {
        my $char = chr $c;
        if ($char =~ $re) {
            $open ? ($list[-1][1] = $c) : push(@list, [$c, $c]);
            $open = 1;
        } elsif ($char !~ /\p{Cn}/) {
            $open = 0;
        }
    }
    return @list;
}

sub table
{
    my ($doc, $name, @list) = @_;
    my $text = '';
    my $line = '   ';
    foreach (@list) {
        my $item = sprintf(' (0x%x, 0x%x),', @$_);
        length($line . $item) > 108 and $text .= "$line\n", $line = '   ';
        $line .= $item;
    }
    printf "\n/// %s\npub const %s: [(u32, u32); %d] = [\n%s%s\n];\n", $doc, $name, scalar(@list), $text, $line;
}

print "// SPDX-License-Identifier: GPL-3.0-or-later\n";
print "//! Ranges of characters by their width. (Made by tools/width.pl.)\n";
table('Characters that take two columns', 'WIDE', ranges(qr/[\p{EA=W}\p{EA=F}]/));
table('Characters that take no space: combining marks, vowels and final consonants of Korean',
    'COMBINING', ranges(qr/[\p{Mn}\p{Me}\p{Cf}\x{1160}-\x{11ff}\x{d7b0}-\x{d7ff}]/));
