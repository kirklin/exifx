#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# List the prototypes of the functions of ExifTool, and of those in Perl's modules that are written in C: in exifx
# they are written in Rust. Code that calls these functions is compiled in a different way because of them.
#
# Usage: prototypes.pl EXIFTOOL_DIR > crates/exifx/src/perl/prototypes.txt
#
# The output has a line with the name of each package, followed by one for each prototype: a tab,
# the prototype, and the names of all functions that have it, separated by blanks. This includes
# functions in files which are loaded when one of them is called for the first time. Perl doesn't
# know the prototypes of some of them before (see AUTOLOADED in engine/registry.rs).
use strict;
use warnings;
use B;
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
    Text::ParseWords Sub::Util MIME::QuotedPrint Hash::Util Hash::Util::FieldHash Time::Piece IO::Handle IO::File
    IO::Poll IO::Socket File::Glob Fcntl I18N::Langinfo Socket re mro attributes PerlIO
);
eval "require $_" foreach @modules;

my %found;      # package => prototype => list of names

# is this a function of Perl's modules that is written in C? (The others are compiled from their source.)
sub is_native {
    my $function = B::svref_2object(\&{$_[0]});
    return ($function->XSUB and not $function->CvFLAGS & B::CVf_CONST);
}

sub search {
    my ($package, $inner) = @_;
    foreach my $name (sort keys %{"${package}::"}) {
        if ($name =~ /^(\w+)::$/) {
            search("${package}::$1", $inner) if $inner;
        } elsif ($name =~ /^\w+$/ and exists &{"${package}::$name"}) {
            my $proto = prototype "${package}::$name";
            next unless defined $proto and ($package =~ /^Image::/ or is_native("${package}::$name"));
            push @{$found{$package}{$proto}}, $name;
        }
    }
}

search('Image::ExifTool', 1);
search($_) foreach @modules, qw(Internals utf8 version UNIVERSAL);
foreach my $package (sort keys %found) {
    print "$package\n";
    print "\t$_\t@{[sort @{$found{$package}{$_}}]}\n" foreach sort keys %{$found{$package}};
}
