#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write random files with a valid structure, which have all kinds of parts and values and now and
# then an error. The files are the same each time for the same number of the first file.
#
# Usage: random.pl DIRECTORY FORMAT COUNT [FIRST]
#        random.pl --formats

use strict;
use warnings;
use File::Basename qw(dirname);
use lib dirname(__FILE__) . '/random';
use Random;
use Random::Audio;
use Random::Boxes;
use Random::Dashcam;
use Random::GoPro;
use Random::Streams;
use Random::Video;
use Random::Writing;

my %formats = (%Random::Audio::formats, %Random::Boxes::formats, %Random::Dashcam::formats, %Random::GoPro::formats,
    %Random::Streams::formats, %Random::Video::formats, %Random::Writing::formats);
if (@ARGV == 1 and $ARGV[0] eq '--formats') {
    print "$_\n" foreach sort keys %formats;
    exit;
}
my ($dir, $format, $count, $first) = @ARGV;
@ARGV >= 3 and $formats{$format} or die "Usage: random.pl DIRECTORY FORMAT COUNT [FIRST]\nFormats: "
    . join(' ', sort keys %formats) . "\n";
-d $dir or mkdir $dir or die "Can't create $dir: $!\n";
foreach my $n (map { ($first || 1) + $_ } 0 .. $count - 1) {
    # (each file has its own sequence of numbers, so that one can be made again without the others)
    Random::seed($n);
    my ($data, $ext) = $formats{$format}->();
    # files that end too early
    $data = substr $data, 0, rnd(length($data) + 1) if chance(4);
    my $file = sprintf '%s/%05d.%s', $dir, $n, $ext;
    open my $fh, '>:raw', $file or die "Can't write $file: $!\n";
    print $fh $data or die;
    close $fh or die;
}
