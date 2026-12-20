#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Make random input files for build_geolocation, in the format of the files from geonames.org.
#
# Usage: geonames.pl DIRECTORY SEED [CITIES]
#
# The files have all kinds of unusual lines: names with commas, quotes and brackets, places without
# a country, several cities with the same coordinates, codes that aren't known, and missing columns.
# There are more time zones or feature codes than usual for some seeds.

use strict;
use warnings;

my ($dir, $seed, $count) = @ARGV;
die "Usage: geonames.pl DIRECTORY SEED [CITIES]\n" unless defined $seed;
$count ||= 300;
mkdir $dir;
my $state = $seed * 7919 + 1;

# (the random numbers of Perl aren't the same everywhere)
sub random { my $max = shift; $state = ($state * 1103515245 + 12345) & 0x7fffffff; return int($state / 0x80000000 * $max) }
sub one { return $_[random(scalar @_)] }
sub from { my $list = shift; return $$list[random(scalar @$list)] }
sub chance { return random(100) < shift }

my @syllables = qw(ka to ville berg san Aix nord ost sur mer den nieuw stad pur grad ovo Å é ñ ü ß ż ш щи ко 北 京 市 東 ア);
my @unusual = ("'", ',', ' (', ')', '-', '. ', ' ', ', ', "'s ", '%d', '%', '"', '/');

sub name {
    my $name = join '', map { chance(12) ? one(@unusual) : one(@syllables) } 0 .. random(4);
    return chance(70) ? ucfirst $name : $name;
}

# Write a file. Some have no line feed at the end.
sub save {
    my ($name, @lines) = @_;
    open my $fh, '>', "$dir/$name" or die "$dir/$name: $!\n";
    binmode $fh;
    my $text = join '', map { (ref $_ ? join("\t", @$_) : $_) . "\n" } @lines;
    chomp $text if chance(20);
    print $fh $text;
    close $fh;
}

my @countries = map { chr(65 + random(26)) . chr(65 + random(26)) } 1 .. 12;
push @countries, qw(CA GB CN TW US);
my @regions = map { chance(70) ? sprintf('%.2d', $_) : name() } 1 .. 8;
s/[.\t]//g foreach @regions;
my @known = qw(PPL PPL PPL PPLA PPLA2 PPLA3 PPLA4 PPLA5 PPLC PPLCH PPLF PPLG PPLH PPLL PPLQ PPLR PPLS PPLW PPLX STLMT);
my @codes = (@known, 'ADM1', 'LK', 'Other', $seed % 3 == 1 ? map("X$_", 1 .. 80) : ());
my $zones = $seed % 5 == 1 ? 480 : $seed % 5 == 2 ? 900 : 9;
my $id = 1000;
my (@places, @cities, @subregions);
my %languages = map { $_ => 1 } qw(cs de en en-CA en-GB es fi fr it ja ko nl pl ru sk sv tr zh zh-CN zh-TW);
my @languages = (sort(keys %languages), '', '', 'link', 'post', 'xx', '0', 'EN', 'De');

my @region_lines = map { my $c = $_; map { [ "$c.$_", name(), name(), ++$id ] } grep { chance(80) } @regions } @countries;
push @places, map $$_[3], @region_lines;
splice @region_lines, random(scalar @region_lines), 0, '', [ 'XX' ], [ 'CA.99', 'Only a name' ];
foreach my $country (@countries) {
    foreach my $region (@regions) {
        next unless chance(50);
        push @subregions, [ "$country.$region.$_", name(), name(), ++$id ] foreach map { chance(80) ? $_ : "A.$_" } 1 .. random(4);
    }
}
push @places, map $$_[3], @subregions;
my @country_lines = map { [ $_, '', '', '', name(), ('') x 11, ++$id, '', '' ] } grep { chance(90) } @countries;
push @places, map $$_[16], @country_lines;

my @spots = map { [ sprintf('%.5f', random(18000000) / 100000 - 90), sprintf('%.5f', random(36000000) / 100000 - 180) ] } 1 .. $count * 0.8;
push @spots, [ 90, 180 ], [ -90, -180 ], [ 0, 0 ], [ '', '' ], [ 91, 200.5 ], [ -95, -500 ];
foreach (1 .. $count) {
    my $population = one(0, '', random(100), random(3000), random(100000), random(100) * 100 + 50, random(1000) * 10, random(1e8), -5, '12.5', 100, 110);
    my $place = chance(3) ? '' : ++$id;
    my $country = chance(95) ? one(@countries) : one('', 'xx', 'USA', 'C1');
    my @city = ($place, name(), '', '', @{from(\@spots)}, 'P', one(@codes), $country, '', one(@regions, '', '77'),
        one(1 .. 4, '', 'A.1'), '', '', $population, '', '', 'Zone/' . random($zones), '2024-01-01');
    splice @city, one(3, 14, 17, 18, 19) if chance(4);
    push @cities, \@city;
    push @places, $place;
}

my $names = 0;
sub flag { return chance($_[0]) ? one('1', '1', '0') : '' }
my @names = map {
    my $place = from(\@places);
    # (few different names, so that some are more frequent than others)
    my $name = chance(60) ? name() : one('Port', 'port', 'Port (new)', "L'Port", 'Neu, Port', '');
    [ ++$names, $place, one(@languages), $name, flag(30), flag(20), flag(8), flag(8), '', '' ];
} 1 .. $count * 6;
splice @$_, one(3, 4, 5, 8) foreach grep { chance(2) } @names;

save('allCountries.txt', @cities);
save('countryInfo.txt', '#ISO', @country_lines, '');
save('admin1CodesASCII.txt', @region_lines);
save('admin2Codes.txt', @subregions);
save('alternateNamesV2.txt', @names) unless $seed % 7 == 3;
my @kinds = ('populated place', 'seat of a first-order administrative division', 'capital of a political entity', 'section of populated place',
    "farm's village", 'the place by the sea', 'élan vital ßa', '', '0', 'on and off');
my $features = sub { return map { chance(80) ? [ "P.$_", one(@kinds), chance(50) ? ('text') : () ] : () } @codes };
save('featureCodes_en.txt', $features->(), [ 'null', 'not available' ]) unless $seed % 7 == 5;
save("featureCodes_$_.txt", $features->()) foreach grep { chance(50) } qw(de ru zh-cn en-ca xx);
