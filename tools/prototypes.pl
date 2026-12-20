#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# List the prototypes of the functions of ExifTool, and of the Perl modules that are built into
# exifx. Code that calls these functions is compiled in a different way because of them.
#
# Usage: prototypes.pl EXIFTOOL_DIR > crates/exifx/src/perl/prototypes.txt
#
# The output has a line with the name of each package, followed by one for each prototype: a tab,
# the prototype, and the names of all functions that have it, separated by blanks. This includes
# functions in files which are loaded when one of them is called for the first time. Perl doesn't
# know the prototypes of some of them before (see AUTOLOADED in engine/registry.rs).
use strict;
use warnings;
no strict 'refs';
no warnings 'once';

my $dir = shift;
defined $dir and -d "$dir/lib/Image" or die "Usage: prototypes.pl EXIFTOOL_DIR\n";
unshift @INC, "$dir/lib";
$Image::ExifTool::configFile = '';
require Image::ExifTool;
foreach (sort glob("$dir/lib/Image/ExifTool/*.pm"), sort glob "$dir/lib/Image/ExifTool/*.pl") {
    m{([^/]+)$} and eval { require "Image/ExifTool/$1" };
}
my @modules = qw(
    POSIX List::Util Scalar::Util Time::Local Time::HiRes File::Basename Cwd Encode MIME::Base64
    Digest::MD5 Digest::SHA Data::Dumper Carp Storable Sys::Hostname Math::Trig Symbol
    Text::ParseWords
);
eval "require $_" foreach @modules;

my %found;      # package => prototype => list of names

sub search {
    my ($package, $inner) = @_;
    foreach my $name (sort keys %{"${package}::"}) {
        if ($name =~ /^(\w+)::$/) {
            search("${package}::$1", $inner) if $inner;
        } elsif ($name =~ /^\w+$/ and exists &{"${package}::$name"}) {
            my $proto = prototype "${package}::$name";
            push @{$found{$package}{$proto}}, $name if defined $proto;
        }
    }
}

search('Image::ExifTool', 1);
search($_) foreach @modules;
foreach my $package (sort keys %found) {
    print "$package\n";
    print "\t$_\t@{[sort @{$found{$package}{$_}}]}\n" foreach sort keys %{$found{$package}};
}
