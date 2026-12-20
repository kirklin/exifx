#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write all tag tables of ExifTool as text, one attribute per line, to compare them with
# those of exifx. "cargo xtask definitions" runs this and compares the results.
#
# Usage: definitions.pl EXIFTOOL_DIR
#
# The lines have these fields, separated by tabs:
#
#   table NAME                      the tables, in the order in which they are loaded
#   NAME ATTRIBUTE VALUE            attribute of a table
#   NAME ID N ATTRIBUTE VALUE       attribute of definition N for a tag ID

use strict;
use warnings;
no warnings qw(once redefine recursion);
use B ();
use Scalar::Util qw(refaddr reftype);

# (the order in which LoadAllTables finds the tables depends on the hash seed)
unless (defined $ENV{PERL_HASH_SEED}) {
    $ENV{PERL_HASH_SEED} = $ENV{PERL_PERTURB_KEYS} = 0;
    exec $^X, $0, @ARGV or die "Can't restart: $!";
}
my $src = shift or die "Usage: dump_tables.pl EXIFTOOL_DIR\n";
unshift @INC, "$src/lib";
$Image::ExifTool::configFile = '';              # no configuration file
$Image::ExifTool::Geolocation::geoDir = '';     # don't load the database
require Image::ExifTool;
require 'Image/ExifTool/Writer.pl';
Image::ExifTool::LoadAllTables();
my @tables = @Image::ExifTool::tableOrder;

my %special = %Image::ExifTool::specialTags;

sub quote {
    my $s = shift;
    utf8::encode($s) if utf8::is_utf8($s) and $s =~ /[^\0-\xff]/;
    $s =~ s/([\x00-\x1f\x7f-\xff"\\])/sprintf('\\x%.2x', ord $1)/eg;
    return "\"$s\"";
}

my %busy;   # containers being written

sub text {
    my ($v, $isConv) = @_;
    return 'undef' unless defined $v;
    return quote($v) unless ref $v;
    my $t = reftype $v;
    if ($t eq 'CODE') {
        my $gv = B::svref_2object($v)->GV;
        my $name = $gv->STASH->NAME . '::' . $gv->NAME;
        return $name =~ /__ANON__$/ ? 'sub{...}' : "\\&$name";
    }
    return '\\' . text($$v) if $t eq 'SCALAR' or $t eq 'REF';
    return $t if $t ne 'HASH' and $t ne 'ARRAY';
    return '^' if $busy{refaddr $v};
    local $busy{refaddr $v} = 1;
    return '[' . join(',', map text($_), @$v) . ']' if $t eq 'ARRAY';
    # (documentation isn't included, but there may be a value of this name in a conversion)
    my @keys = grep { $isConv or ref $$v{$_} or not /^notes$/i } sort keys %$v;
    return '{' . join(',', map { quote($_) . '=>' . attribute($_, $$v{$_}) } @keys) . '}';
}

# value of an attribute: it makes no difference if a subroutine is given by name
sub attribute {
    my ($name, $v) = @_;
    return "\\&$v" if defined $v and not ref $v and $name =~ /^(PROCESS_PROC|WRITE_PROC|ProcessProc|WriteProc)$/;
    return text($v, $name =~ /Conv$/);
}

my %first;      # address of a tag definition => where it was found first

print "table\t$_\n" foreach @tables;
foreach my $name (@tables) {
    no strict 'refs';
    my $table = \%$name;
    foreach my $key (sort keys %$table) {
        my $val = $$table{$key};
        if ($special{$key}) {
            print "$name\t$key\t", attribute($key, $val), "\n" unless $key eq 'NOTES';
            next;
        }
        my @defs = ref $val eq 'ARRAY' ? @$val : $val;
        foreach my $i (0..$#defs) {
            my $def = $defs[$i];
            my $where = "$name\t" . quote($key) . "\t$i";
            unless (ref $def eq 'HASH') {
                print "$where\t-\t", text($def), "\n";
                next;
            }
            if ($first{refaddr $def}) {
                print "$where\t=\t$first{refaddr $def}\n";
            } else {
                ($first{refaddr $def} = $where) =~ tr/\t/ /;
            }
            foreach my $attr (sort keys %$def) {
                my $v = $$def{$attr};
                next if $attr eq 'Notes' and not ref $v;
                if ($attr eq 'Table') {
                    print "$where\t$attr\t", ($v ? $$v{TABLE_NAME} : 'undef'), "\n";
                } else {
                    print "$where\t$attr\t", attribute($attr, $v), "\n";
                }
            }
        }
    }
}
