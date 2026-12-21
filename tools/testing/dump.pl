#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# List all tags that ExifTool finds in files, with values and groups. exifx writes the same
# list (crates/exifx/examples/testtools/dump.rs).
#
# usage: dump.pl EXIFTOOL_DIR ROOT LIST OUTPUT SET...
#
# LIST is a file with the names of the files to read, relative to ROOT. A SET is a name for
# some options and their values, such as "unknown:Unknown=1,ExtractEmbedded=3". If the name starts
# with "write", the rest are new values for tags: "write:EXIF:Artist=me,XMP:all=".
#
# Output, with tabs between the fields:
#
#   F NAME                          the following is about this file
#   S SET                           the following is the result with these options
#   T KEY TABLE ID VALUE PRINT GROUPS
#                                   a tag: values before and after print conversion ("=" if it
#                                   is the same), and groups of all families
#   P MESSAGE [FILE:LINE]...        warnings of Perl about the code of ExifTool, and where they come from
#   V N HASH...                     verbose output: number of lines, and a checksum for each 50
#   W N SIZE HASH MESSAGE...        file that was written: returned value, size and checksum, and all
#                                   warnings and errors
#   X MESSAGE                       ExifTool died

use strict;
use warnings;
use File::Basename qw(dirname);
BEGIN {
    # the order of hashes must be the same each time
    unless (defined $ENV{PERL_HASH_SEED}) {
        @ENV{qw(PERL_HASH_SEED PERL_PERTURB_KEYS)} = (0, 0);
        exec $^X, $0, @ARGV;
    }
}
use lib dirname(__FILE__);
use Gen;
use POSIX ();

# show the warnings of the modules too, as the exiftool application does
$^W = 1;

my ($dir, $root, $list, $out, @sets) = @ARGV;
@sets or die "usage: dump.pl EXIFTOOL_DIR ROOT LIST OUTPUT SET...\n";
unshift @INC, "$dir/lib";
ExifxTagOrder::install() if defined &ExifxTagOrder::install;
{
    no warnings 'once';
    $Image::ExifTool::configFile = '';      # no configuration file
}
# (no other modules: some tags have different values if one is loaded that ExifTool doesn't load)
require Image::ExifTool;

my @files = do { open my $fh, '<', $list or die "$list: $!\n"; map { chomp; $_ } <$fh> };
open STDOUT, '>', $out or die "$out: $!\n";
$| = 1;
chdir $root or die "$root: $!\n";
# (ExifTool catches those of conversions. The others let the conditions for -if fail.)
my @warnings;
local $SIG{__WARN__} = sub { push @warnings, $_[0] };

foreach my $file (@files) {
    # tables are changed while a file is read, so each one gets its own process
    my $pid = fork;
    die "Can't fork: $!\n" unless defined $pid;
    unless ($pid) {
        my $text = "F\t$file\n" . join '', map read_file($file, $_), @sets;
        syswrite STDOUT, $text;
        POSIX::_exit(0);
    }
    waitpid $pid, 0;
    print "F\t$file\nX\texit status $?\n" if $?;
}

# Read a file with some options
sub read_file {
    my ($file, $set) = @_;
    my ($name, $options) = split /:/, $set, 2;
    my $et = Image::ExifTool->new;
    return "S\t$name\n" . write_file($et, $file, split /,/, $options) if $name =~ /^write/;
    foreach (split /,/, $options || '') {
        my ($key, $val) = split /=/;
        $et->Options($key => $val);
    }
    @warnings = ();
    my $verbose = '';
    if ($et->Options('Verbose') or $et->Options('HtmlDump')) {
        open my $fh, '>', \$verbose or die;
        $et->Options(TextOut => $fh);
    }
    my $text = "S\t$name\n";
    unless (eval { local $SIG{ALRM} = sub { die "timeout\n" }; alarm 20; $et->ExtractInfo($file); alarm 0; 1 }) {
        alarm 0;
        return $text . "X\t" . Gen::esc($@) . "\n";
    }
    if (length $verbose) {
        # (without those that depend on the file system or the version)
        my @lines = grep !/^  (ExifToolVersion|FileName|Directory|File(Modify|Access|Create|InodeChange)Date|FilePermissions) /,
            split /\n/, $verbose, -1;
        my $n = @lines;
        my @sums;
        push @sums, Gen::checksum(join "\n", splice @lines, 0, 50) while @lines;
        return $text . join("\t", 'V', $n, @sums) . "\n";
    }
    my $order = $$et{FILE_ORDER};
    my %done;
    # (conversions may add warnings, which come after all other tags)
    foreach (1, 2) {
        foreach my $key (sort { $$order{$a} <=> $$order{$b} } grep { not $done{$_} } keys %{$$et{VALUE}}) {
            $done{$key} = 1;
            $text .= describe($et, $key);
        }
    }
    return $text . perl_warnings();
}

# The different warnings of Perl, with the place where each was given first
sub perl_warnings {
    my (@list, %seen);
    foreach (@warnings) {
        my $place = s/ at (\S+|\(eval \d+\)) line (\d+)(?:, <\S+> (?:line|chunk) \d+)?\.?\n?\z// ? "$1:$2" : 'warn';
        s/\n\z//;
        $place =~ s/.*\/|\(eval \d+\)/$& =~ m{^\(} ? 'eval' : ''/e;
        push @list, Gen::esc($_) . " [$place]" unless $seen{$_}++;
    }
    return @list ? join("\t", 'P', @list) . "\n" : '';
}

# Change some tags of a file (a name that starts with "-" is the one of an option)
sub write_file {
    my ($et, $file, @tags) = @_;
    foreach (@tags) {
        my ($tag, $val) = split /=/, $_, 2;
        if ($tag =~ s/^-//) {
            $et->Options($tag => $val);
        } else {
            $et->SetNewValue($tag => length $val ? $val : undef);
        }
    }
    @warnings = ();
    my ($out, $result) = ('');
    unless (eval { local $SIG{ALRM} = sub { die "timeout\n" }; alarm 20; $result = $et->WriteInfo($file, \$out); alarm 0; 1 }) {
        alarm 0;
        return "X\t" . Gen::esc($@) . "\n";
    }
    my $order = $$et{FILE_ORDER};
    my @messages = sort { $$order{$a} <=> $$order{$b} } grep /^(Warning|Error)\b/, keys %{$$et{VALUE}};
    @messages = map { /^(\w+)/; "$1: " . Gen::esc($$et{VALUE}{$_}) } @messages;
    return join("\t", 'W', $result, length $out, Gen::checksum($out), @messages) . "\n" . perl_warnings();
}

# Get everything about a tag, or nothing for those that depend on the file system or the version
sub describe {
    my ($et, $key) = @_;
    my @groups = $et->GetGroup($key);
    return '' if $groups[1] and $groups[1] eq 'System' or $key eq 'ExifToolVersion';
    my ($val, $prt) = $et->GetValue($key, 'Both');
    $_ = defined $_ ? Gen::out($_) : '-' foreach $val, $prt;
    my $id = $et->GetTagID($key);
    (my $table = $et->GetTableName($key) || '') =~ s/^Image::ExifTool:://;
    # (the number of the copy only shows how many messages came before)
    $groups[4] = '' if $table eq 'Extra' and $key =~ /^(Warning|Error)\b/;
    my $groups = join ':', map { defined $_ ? Gen::esc($_) : '' } @groups;
    # (binary data as the key of a CBOR map gives a tag with an address in its name)
    s/SCALAR(\(|28)?0x[0-9a-f]+\)?/SCALAR/ foreach $key, $id, $groups;
    return join("\t", 'T', Gen::esc($key), $table, Gen::esc($id), $val, $prt eq $val ? '=' : $prt, $groups) . "\n";
}
