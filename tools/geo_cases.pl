#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write the results of ExifTool into a file with test cases for track logs, the geolocation
# database and plots.
#
# Usage: EXIFTOOL_DIR=... geo_cases.pl FILE
#        geo_cases.pl --random COUNT [SEED] < FILE > OTHER
#
# The file has a command on each line. The lines below it that start with two spaces are the
# results: this program replaces them by those of ExifTool, and "cargo test --test geo" compares
# them with those of exifx. In the arguments, "\n", "\r", "\t" and "\xNN" are escapes.
#
# With --random, this prints parts of the file with random changes (see docs/TESTING.md).
#
# The commands are:
#
#   new                      start again with a new ExifTool object and a new plot
#   opt NAME [VALUE]         set an option
#   track TEXT               load a track log
#   sync VALUE               convert a value of the Geosync tag
#   geotag TEXT              write the Geotag tag
#   set NAME VALUE           write another tag, and show the new values of the GPS tags
#   geo ARG                  search the database: numbers of the entries, distances and bearings
#   entry N [LANG [SORTED]]  get an entry
#   sort FIELD               sort the database
#   add FIELD|FIELD...       add an entry
#   plot SETTINGS            change the settings of the plot
#   points TAG=VAL<TAB>...   add the values of a file (a list starts with "[" and is separated by "|")
#   draw                     draw the plot: number of bytes and MD5 of the SVG text

use strict;
use warnings;
use Digest::MD5 qw(md5_hex);

BEGIN {
    $ENV{EXIFTOOL_DIR} or die "Set EXIFTOOL_DIR to the directory of ExifTool\n";
    unshift @INC, "$ENV{EXIFTOOL_DIR}/lib";
    no warnings 'once';
    $Image::ExifTool::configFile = '';
}
use Image::ExifTool;
use Image::ExifTool::Geolocation;
use Image::ExifTool::Geotag;
use Image::ExifTool::Plot;

my @GPS = qw(GPSLatitude GPSLatitudeRef GPSLongitude GPSLongitudeRef GPSAltitude GPSAltitudeRef GPSTrack
    GPSTrackRef GPSSpeed GPSSpeedRef GPSImgDirection GPSImgDirectionRef CameraElevationAngle
    AmbientTemperature GPSHPositioningError GPSMeasureMode GPSDOP GPSDateStamp GPSTimeStamp GPSCoordinates);

$ENV{TZ} = 'America/Toronto';
$^W = 1;     # (like the exiftool script)
my $file = shift or die "Usage: geo_cases.pl FILE\n";
if ($file eq '--random') {
    random_cases(@ARGV);
    exit;
}
open my $in, '<', $file or die "$file: $!\n";
my @commands = grep !/^  /, <$in>;
close $in;

my ($et, $plot, $out, @warnings);
$out = '';
$SIG{__WARN__} = sub { push @warnings, message($_[0]) };
$SIG{ALRM} = sub { die "timeout\n" };
start();
foreach (@commands) {
    my $line = $_;
    chomp;
    if (/^#/ or not length) {
        $out .= $line;
        next;
    }
    my ($command, $arg) = split / /, $_, 2;
    $arg = '' unless defined $arg;
    $arg =~ s/\\(?:([nrt])|x(..))/$1 ? { n => "\n", r => "\r", t => "\t" }->{$1} : chr(hex $2)/ge;
    my @lines = eval { no strict 'refs'; alarm 5; &{"cmd_$command"}($arg) };
    my $err = $@;
    alarm 0;
    if ($err eq "timeout\n") {
        # leave out searches for thousands of places, and forget what they have found so far
        Image::ExifTool::Geolocation::Geolocate('none');
        @warnings = ();
        next;
    }
    push @lines, 'error: ' . message($err) if $err;
    # (warnings of Perl itself matter only if they make a conversion fail)
    my $ignored = $command =~ /^(?:plot|points|draw)$/ ? qr/^(?:Use of un|Argument ")/ : qr/ in pathname for /;
    $out .= join '', $line, map '  ' . show($_) . "\n", @lines, map "warning: $_", grep !/$ignored/, @warnings;
    @warnings = ();
}
open my $fh, '>', $file or die "$file: $!\n";
print $fh $out;
close $fh or die "$file: $!\n";

# remove the place in the source code from a message
sub message {
    my $msg = shift;
    $msg =~ s/\n$//;
    $msg =~ s/ at \S+ line \d+(?:, <[^>]*> (?:line|chunk) \d+)?\.?$//;
    return $msg;
}

sub show { my $val = shift; $val =~ s/([^\x20-\x7e]|\\)/sprintf '\\x%02x', ord $1/ge; $val }

sub start { $et = Image::ExifTool->new; $plot = Image::ExifTool::Plot->new; () }
sub cmd_new { start() }
sub cmd_opt { my ($name, $val) = split / /, shift, 2; $et->Options($name => $val); () }

sub fixes {
    my $track = shift;
    return $track unless ref $track;
    my @lines;
    foreach my $time (sort { $a <=> $b } keys %{$$track{Points}}) {
        my $fix = $$track{Points}{$time};
        push @lines, join ' ', $time, map { "$_=$$fix{$_}" } grep { defined $$fix{$_} } sort keys %$fix;
    }
    push @lines, join ' ', 'has', sort keys %{$$track{Has}};
    return @lines, join ' ', 'flags', grep $$track{$_}, qw(DateTimeOnly IsDate NoDate);
}

sub cmd_track { fixes(Image::ExifTool::Geotag::LoadTrackLog($et, shift)) }

sub cmd_sync {
    my $sync = Image::ExifTool::Geotag::ConvertGeosync($et, shift) or return 'undef';
    return $$sync{Offset}, map "$_ $$sync{Points}{$_}", sort keys %{$$sync{Points}};
}

sub set {
    my ($n, $err) = $et->SetNewValue(@_);
    return defined $err ? "$n $err" : $n;
}

sub cmd_geotag { set(Geotag => shift) }

sub cmd_set {
    my $n = set(split / /, shift, 2);
    my @new = grep defined $$_[1], map [ $_, scalar $et->GetNewValue($_) ], @GPS;
    return $n, map "$$_[0] $$_[1]", @new;
}

sub cmd_geo {
    my $arg = shift;
    # (exifx makes a warning of an error in a regular expression)
    my ($cities, $distances) = eval { Image::ExifTool::Geolocation::Geolocate($arg, $$et{OPTIONS}) };
    warn $@ if $@;
    return 'none' unless $cities;
    return "@$cities", $distances ? join ' ', map join('/', @$_), @$distances : ();
}

sub cmd_entry {
    my ($number, $lang, $sorted) = split / /, shift;
    my @entry = Image::ExifTool::Geolocation::GetEntry($number, $lang, $sorted);
    return @entry ? join '|', map { defined $_ ? $_ : '' } @entry : 'none';
}

sub cmd_sort { Image::ExifTool::Geolocation::SortDatabase(shift) }
sub cmd_add { Image::ExifTool::Geolocation::AddEntry(split /\|/, shift) }
sub cmd_plot { $plot->Settings(shift); () }

sub cmd_points {
    my (%info, @tags);
    foreach (split /\t/, shift) {
        my ($tag, $val) = split /=/, $_, 2;
        push @tags, $tag;
        $info{$tag} = $val =~ s/^\[// ? [ split /\|/, $val ] : $val;
    }
    $plot->AddPoints(\%info, \@tags);
    return ();
}

sub cmd_draw {
    my $svg = '';
    open my $fh, '>', \$svg or die;
    $plot->Draw($fh);
    close $fh;
    my @lines = (length($svg) . ' ' . md5_hex($svg));
    foreach (qw(Error Warn)) {
        push @lines, "$_: $$plot{$_}" if $$plot{$_};
        delete $$plot{$_};
    }
    return @lines;
}

# print COUNT parts of the standard input with random changes in the arguments of the commands
sub random_cases {
    my ($count, $seed) = @_;
    srand($seed || 1);
    my @parts = split /^(?=new$)/m, join '', grep !/^(?:  |#|$)/, <STDIN>;
    shift @parts unless $parts[0] =~ /^new/;
    for (1 .. $count) {
        my ($new, @commands) = split /^/, $parts[rand @parts];
        print $new;
        my $part = 5 / (@commands || 1);    # (only some of the commands if there are many)
        foreach (@commands) {
            next unless /^(?:track|geotag|opt|plot|points|draw)\b/ or rand() < $part;
            my ($command, $arg) = /^((?:opt|set) \S+|\w+) ?(.*)/;
            print $command, length $arg ? ' ' . changed($arg) : '', "\n";
        }
    }
}

# make up to 3 random changes in most of the arguments
sub changed {
    my @chars = $_[0] =~ /\\x..|\\.|./g;
    foreach (1 .. (0, 1, 1, 2, 3)[rand 5]) {
        my ($i, $j) = map int rand @chars, 1, 2;
        my $end = $j + int rand 12;
        $end = $#chars if $end > $#chars;
        my $kind = rand 7;
        if ($kind < 1) {
            splice @chars, $j, $end - $j + 1;                           # remove some text
        } elsif ($kind < 2) {
            splice @chars, $i, 0, @chars[$j .. $end];                   # repeat it elsewhere
        } elsif ($kind < 4) {
            my @digits = grep $chars[$_] =~ /\d/, 0 .. $#chars;
            $chars[$digits[rand @digits]] = int rand 10 if @digits;     # change a digit
        } else {
            my @other = (0 .. 9, qw(. - + / : @ = " < > A N S E W Z x), ',', ' ', '\n', '\xc3', @chars[$i, $j]);
            splice @chars, $i, $kind < 5 ? 0 : 1, $other[rand @other];  # insert or replace a character
        }
        last unless @chars;
    }
    return join '', @chars;
}
