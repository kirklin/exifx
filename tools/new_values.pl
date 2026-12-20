#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Run the commands in a transcript of new values with ExifTool, and update their output.
#
# Usage: new_values.pl crates/exifx/tests/data/new_values.txt
#        new_values.pl crates/exifx/tests/data/copied_values.txt
#
# The original ExifTool must be in the directory EXIFTOOL_DIR. The file has commands in lines that
# start with "> ", each followed by its output. To add a test, write the commands and run this
# program. "cargo test --test new_values" runs the same commands with exifx.
#
# Every part that starts with a line "## title" uses a new object with the Verbose option set to 3.
# The words of a command are separated by spaces. Words in double quotes may contain spaces and
# the escapes \n, \\, \" and \xNN. The commands are:
#
#   set [-OPTION[=N]]... TAG [VALUE]...     SetNewValue: more than one value is a list
#   option NAME [VALUE]                     Options
#   groups [NAME]...                        SetNewGroups
#   clear, save, restore, count             SetNewValue(), SaveNewValues... CountNewValues
#   get TAG                                 GetNewValue
#   file NAME FILE [TAG]...                 SetNewValuesFromFile
#   dirs TYPE [PREFERRED [ALTERNATE]]       InitWriteDirs
#   compare TAG VALUE [GROUP]               IsOverwriting for an existing value
#   members                                 names of the groups to delete and other members
#
# All new values are listed at the end of each part, and by the command "list". Long values are replaced
# by their checksum.

use strict;
use warnings;
use lib "$ENV{EXIFTOOL_DIR}/lib";
use Digest::MD5 'md5_hex';
use Image::ExifTool;

$^W = 1;    # (as in the exiftool application)
$ENV{TZ} = 'EST5EDT';

my $file = shift or die "Usage: new_values.pl FILE\n";
open my $in, '<', $file or die "$file: $!\n";
my @lines = <$in>;
close $in;

my ($et, $text, $fh, @out);
# (the warnings of Perl about the code of ExifTool don't matter)
$SIG{__WARN__} = sub { push @out, "warning: " . quote($_[0]) . "\n" unless $_[0] =~ /ExifTool\S* line \d+\.$/ };

foreach (@lines) {
    if (/^## /) {
        finish();
        push @out, $_;
        $et = Image::ExifTool->new;
        $text = '';
        open $fh, '>', \$text or die;
        $et->Options(TextOut => $fh, Verbose => 3);
    } elsif (/^> (.*)/) {
        push @out, $_;
        run(words($1));
    } elsif (/^(#.*)?$/) {
        finish();
        push @out, $_;
    }
}
finish();
open my $new, '>', $file or die "$file: $!\n";
print $new @out;
close $new;

#------------------------------------------------------------------------------
# reading and writing values

sub words {
    my @words;
    foreach (shift =~ /"(?:[^"\\]|\\.)*"|\S+/g) {
        if (s/^"(.*)"$/$1/s) {
            s/\\(x([\da-f]{2})|.)/defined $2 ? chr(hex $2) : $1 eq 'n' ? "\n" : $1/ge;
        }
        push @words, $_;
    }
    return @words;
}

sub quote {
    my $v = shift;
    return 'undef' unless defined $v;
    if (ref $v) {
        $v = $$v, return '&' . quote($v) if ref $v eq 'SCALAR';
        return '[' . join(' ', map { quote($_) } @$v) . ']' if ref $v eq 'ARRAY';
        return '{' . join(' ', map { "$_=" . quote($$v{$_}) } sort keys %$v) . '}' if ref $v eq 'HASH';
    }
    return $v if $v =~ m{^[\w.:/+*#-]+\z};
    return '<' . length($v) . ' bytes, MD5 ' . md5_hex($v) . '>' if length $v > 400;
    $v =~ s/([\\"])/\\$1/g;
    $v =~ s/\n/\\n/g;
    $v =~ s/([^\x20-\x7e])/sprintf('\\x%.2x', ord $1)/ge;
    return "\"$v\"";
}

sub result {
    push @out, join(' ', @_) . "\n";
}

# messages printed by a command
sub messages {
    close $fh;
    my @lines = split /\n/, $text;
    # new values are removed in random order
    for (my ($i, $n) = (0, 0); $i < @lines; $i += $n || 1) {
        for ($n = 0; $i + $n < @lines and $lines[$i + $n] =~ /^Removed new value/; ) { ++$n }
        @lines[$i .. $i + $n - 1] = sort @lines[$i .. $i + $n - 1] if $n;
    }
    push @out, map { "| $_\n" } @lines;
    $text = '';
    open $fh, '>', \$text or die;
    $et->Options(TextOut => $fh);
}

#------------------------------------------------------------------------------
# commands

sub run {
    my ($cmd, @args) = @_;
    if ($cmd eq 'set') {
        my %opts;
        while (@args and $args[0] =~ /^-(\w+)=(.*)/) {
            # (numbers must not be strings: this makes a difference for bit operations)
            my ($name, $val) = ($1, $2);
            $opts{$name} = $val =~ /^-?\d+$/ ? $val + 0 : $val;
            shift @args;
        }
        my $tag = shift @args;
        my ($n, $err) = $et->SetNewValue($tag, @args > 1 ? \@args : $args[0], %opts);
        result('=', $n, defined $err ? quote($err) : ());
    } elsif ($cmd eq 'option') {
        $et->Options($args[0] => $args[1]);
    } elsif ($cmd eq 'groups') {
        $et->SetNewGroups(@args);
    } elsif ($cmd eq 'clear') {
        $et->SetNewValue();
    } elsif ($cmd eq 'save') {
        result('=', $et->SaveNewValues());
    } elsif ($cmd eq 'restore') {
        $et->RestoreNewValues();
    } elsif ($cmd eq 'count') {
        result('=', $et->CountNewValues());
    } elsif ($cmd eq 'get') {
        result('=', map { quote($_) } $et->GetNewValue($args[0]));
    } elsif ($cmd eq 'file') {
        my $file = shift @args;
        my $info = $et->SetNewValuesFromFile("$ENV{EXIFTOOL_DIR}/$file", @args);
        result("$_ =", quote($$info{$_})) foreach sort keys %$info;
    } elsif ($cmd eq 'dirs') {
        $et->InitWriteDirs(@args);
        foreach my $which (qw(EDIT_DIRS ADD_DIRS)) {
            my $dirs = $$et{$which};
            result("$which:", map { my $p = $$dirs{$_}; $p = 'undef' unless defined $p; "$_=$p" } sort keys %$dirs);
        }
        result('FORCE_WRITE:', sort keys %{$$et{FORCE_WRITE}}) if %{$$et{FORCE_WRITE} || {}};
    } elsif ($cmd eq 'compare') {
        my ($tag, $val, $grp) = @args;
        my $nvHash;
        $et->GetNewValue($tag, \$nvHash);
        $nvHash = $et->GetNewValueHash($$nvHash{TagInfo}, $grp) if $grp;
        result('=', $nvHash ? $et->IsOverwriting($nvHash, $val) : 'none');
    } elsif ($cmd eq 'members') {
        my $del = $$et{DEL_GROUP};
        result('DEL_GROUP:', map { "$_=$$del{$_}" } sort keys %$del);
        foreach (qw(NV_COUNT SAVE_COUNT CHECK_WARN)) {
            result("$_:", quote($$et{$_})) if defined $$et{$_};
        }
    } elsif ($cmd eq 'list') {
        list();
        return;
    } else {
        die "Unknown command $cmd\n";
    }
    messages();
}

# print all new values in the order they were created
sub list {
    my @all = entries($$et{NEW_VALUE}, '');
    push @all, entries($$et{SAVE_NEW_VALUE}, 'saved ');
    push @out, map { $$_[1] } sort { $$a[0] <=> $$b[0] or $$a[1] cmp $$b[1] } @all;
}

sub entries {
    my ($values, $what) = @_;
    my @all;
    foreach my $first (values %{$values || {}}) {
        my $n = 0;
        for (my $nv = $first; $nv; $nv = $$nv{Next}) {
            my $tag = $$nv{TagInfo};
            my $table = $$tag{Table}{TABLE_NAME};
            $table =~ s/^Image::ExifTool:://;
            my $line = "$what$table $$tag{Name}:";
            $line .= " #$n" if $n++;
            foreach my $key (qw(WriteGroup WantGroup Value DelValue Shift ShiftOffset IsCreating EditOnly
                                CreateOnly NoReplace AddBefore Save))
            {
                next unless defined $$nv{$key};
                $line .= " $key=" . quote($$nv{$key});
            }
            $line .= ' CreateGroups=' . join(',', sort keys %{$$nv{CreateGroups}}) if $$nv{CreateGroups};
            push @all, [ $$nv{Order}, "$line\n" ];
        }
    }
    return @all;
}

sub finish {
    return unless $et;
    list();
    undef $et;
}
