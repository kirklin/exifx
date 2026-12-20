# SPDX-License-Identifier: GPL-3.0-or-later
#
# Functions for the files of all kinds that archives.pl writes.

package Common;

use strict;
use warnings;
use Encode ();
use Exporter qw(import);

our @EXPORT = qw(put image latin utf8 utf16 utf16be guid random pad dos_date changed);

my ($images, $out, @only);

# Set the directory with the test images of ExifTool, the directory for the new files, and
# parts of the names of the files that are wanted (all if there are none).
sub setup {
    ($images, $out, @only) = @_;
    -d $out or mkdir $out or die "Can't create $out: $!\n";
}

# Write a file. The name starts with the name of a directory.
sub put {
    my ($name, $data) = @_;
    return if @only and not grep { index($name, $_) >= 0 } @only;
    (my $dir = "$out/$name") =~ s{/[^/]*$}{};
    -d $dir or mkdir $dir or die "Can't create $dir: $!\n";
    open my $fh, '>:raw', "$out/$name" or die "Can't write $out/$name: $!\n";
    print $fh $data or die "Can't write $out/$name: $!\n";
    close $fh or die "Can't write $out/$name: $!\n";
}

# Contents of a test image of ExifTool
sub image {
    my $name = shift;
    open my $fh, '<:raw', "$images/$name" or die "Can't read $name: $!\n";
    local $/;
    return scalar <$fh>;
}

# Text in several encodings
sub latin { return Encode::encode('iso-8859-1', $_[0]) }
sub utf8 { return Encode::encode('UTF-8', $_[0]) }
sub utf16 { return Encode::encode('UTF-16LE', $_[0]) }
sub utf16be { return Encode::encode('UTF-16BE', $_[0]) }

# A GUID as Windows stores it
sub guid {
    my @part = map { pack 'H*', $_ } split /-/, shift;
    return join('', map { scalar reverse } @part[0 .. 2]) . $part[3] . $part[4];
}

# Bytes that look random but are always the same for a seed
sub random {
    my ($seed, $count) = @_;
    my $next = sub { $seed = $seed * 1103515245 + 12345 & 0x7fffffff; return $seed >> 16 & 0xff };
    return pack 'C*', map { &$next } 1 .. $count;
}

# Data with zeros at the end, so that the length is a multiple of a number
sub pad {
    my ($data, $n) = @_;
    return $data . "\0" x (-length($data) % $n);
}

# Date and time of MS-DOS: the time is in the low word
sub dos_date {
    my ($year, $month, $day, $hour, $min, $sec) = @_;
    return ($year - 1980 << 9 | $month << 5 | $day) << 16 | $hour << 11 | $min << 5 | $sec >> 1;
}

# Data with other bytes at some positions
# Inputs: 0) data, 1-N) pairs of position and bytes
sub changed {
    my ($data, @changes) = @_;
    while (@changes) {
        my ($pos, $bytes) = splice @changes, 0, 2;
        substr($data, $pos, length $bytes) = $bytes;
    }
    return $data;
}

1;
