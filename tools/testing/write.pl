#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Make the tests for "cargo xtask write": commands that write files, or that read files with
# many combinations of options.
#
# Usage: write.pl EXIFTOOL_DIR CORPUS EXTRA OUT_DIR
#
# CORPUS has copies of files that come with ExifTool, and EXTRA has files with the tags of all tag
# tables (see synth.pl). This makes more files in OUT_DIR/src, and tests in OUT_DIR/parts, with
# the kind of the tests at the start of the file name. Tags for which there is no file are listed
# in OUT_DIR/missing.txt. Each line of a test file has fields separated by tabs:
#
#   F FORMAT TYPE          metadata format and file type of the following tests
#   S                      start a new process
#   T NAME SETUP ARGS...   a test that is always run
#   V NAME SETUP ARGS...   a test that is only run for some seeds
#
# SETUP is "-" or a list of words: "out/a.jpg=src/b.jpg" copies a file ("~cut:100" and similar
# changes may follow, see write.rs), and "alone" starts a process just for this test. An argument
# "-execute" separates commands. In all fields, tabs, line feeds, backslashes and characters that
# aren't ASCII are escaped.

use strict;
use warnings;
use File::Basename;
use lib dirname(__FILE__), dirname(__FILE__) . '/write';
use Gen;
use Input;
use Options;
use Sources;
use Tags;
use Types;

my ($up, $corpus, $extra, $out) = @ARGV;
defined $out or die "Usage: write.pl EXIFTOOL_DIR CORPUS EXTRA OUT_DIR\n";

Gen::load($up);
mkdir $out;
mkdir "$out/parts";
# (the tests use relative names)
chdir $corpus or die "$corpus: $!\n";
Tags::find_tags();
Sources::make_all("$out/src", $up);

# work in the output directory, with links to the other files
my %links = (extra => $extra, map { $_ => "$corpus/$_" } qw(images arg_files fmt_files config_files));
symlink $links{$_}, "$out/$_" foreach sort keys %links;
chdir $out or die "$out: $!\n";
my @files = (files('images'), files('src'), files('extra'));
Tags::scan(@files);

part('tags', sub {
    my @missing = Tags::make_all(shift);
    open my $fh, '>', 'missing.txt' or die;
    print $fh map "$_\n", @missing;
});
part('types', sub { Types::make_all(shift, @files) });
part('options', \&Options::make_all);
part('input', \&Input::make_all);
unlink sort keys %links;

# All files below a directory
sub files {
    my $dir = shift;
    opendir my $dh, $dir or return ();
    return map { -d "$dir/$_" ? files("$dir/$_") : "$dir/$_" } sort grep !/^\./, readdir $dh;
}

# Write a file with tests
sub part {
    my ($name, $make) = @_;
    open my $fh, '>', "parts/$name-all.txt" or die "parts/$name-all.txt: $!\n";
    my $last = '';
    &$make(sub {
        return print $fh "S\n" unless @_;
        my ($format, $type, $test, $level, $setup, @args) = @_;
        my $head = "F\t$format\t$type\n";
        print $fh $head if $head ne $last;
        $last = $head;
        print $fh join("\t", $level > 1 ? 'V' : 'T', map escape($_), $test, $setup, @args), "\n";
    });
    close $fh;
}

sub escape {
    my $s = shift;
    my %short = ("\\" => '\\\\', "\t" => '\t', "\n" => '\n');
    $s =~ s/([\\\t\n]|[^\x20-\x7e])/$short{$1} || sprintf '\x%.2x', ord $1/eg;
    return $s;
}
