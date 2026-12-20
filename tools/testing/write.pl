#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Make the tests for "cargo xtask write": commands that write files, or that read files with
# many combinations of options.
#
# Usage: write.pl EXIFTOOL_DIR CORPUS OUT_DIR JOBS
#
# This makes files that are used by the tests in OUT_DIR/src, and tests in OUT_DIR/parts,
# with the kind of the tests at the start of the file name. Each line has fields separated by
# tabs:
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

my ($up, $corpus, $out, $jobs) = @ARGV;
defined $jobs or die "Usage: write.pl EXIFTOOL_DIR CORPUS OUT_DIR JOBS\n";

Gen::load($up);
mkdir $out;
mkdir "$out/parts";
# (the tests use relative names)
chdir $corpus or die "$corpus: $!\n";
Tags::find_tags();
Sources::make_all("$out/src", $up);

# work in the output directory, with a link to the test images
my @links = grep { -d "$corpus/$_" } qw(images extra arg_files fmt_files config_files);
symlink "$corpus/$_", "$out/$_" foreach @links;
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
unlink @links;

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
    $s =~ s/([\\\t\n]|[^\x20-\x7e])/$1 eq '\\' ? '\\\\' : $1 eq "\t" ? '\t' : $1 eq "\n" ? '\n' : sprintf '\x%.2x', ord $1/eg;
    return $s;
}
