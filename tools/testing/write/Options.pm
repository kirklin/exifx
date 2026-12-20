# SPDX-License-Identifier: GPL-3.0-or-later
#
# Combinations of options for reading. With all pairs of options, all combinations would be
# far too many. So this selects commands in such a way that each pair of options is used
# together at least once.

package Options;

use strict;
use warnings;
use Gen;

# Options that exclude each other are in the same line. All of them can be missing.
my @factors = (
    # format of the output
    [ '-s', '-s -s', '-s3', '-S', '-l', '-t', '-T', '-j', '-X', '-csv', '-php', '-h', '-args', '-b',
        '-p images/none.fmt', '-j -l', '-X -l', '-t -s', '-p $FileName:$Artist,$ISO', '-L', '-csvDelim ; -csv' ],
    # groups and order
    [ '-g', '-g1', '-g2', '-g0:1', '-g3', '-G', '-G1', '-G2', '-G0:1:2', '-G3:1', '-G4', '-G5', '-G6', '-G7', '-g4',
        '-g:1' ],
    [ '-sort', '-api Sort=Tag', '-api Sort=Descr', '-api Sort=Group1', '-api Sort2=Tag', '-fileOrder FileName',
        '-fileOrder -ISO' ],
    # which tags
    [ '-EXIF:all', '-XMP:all', '-all:all', '-*date*', '-Artist -ISO -Keywords -NoSuchTag', '--EXIF:all', '-x XMP:all',
        '-Time:all', '-IFD0:all -XMP-dc:all', '-Composite:all', '-Orientation# -all', '-File:all -ImageSize',
        '-common', '-exif:all --exif:make', '-gps:all -gpsposition', '-all#', '-*:*title*', '-ThumbnailImage', '-xmp',
        '-1IFD0:all', '-Main:all' ],
    [ '-a', '--a' ],
    [ '-u', '-U', '--u' ],
    [ '-n', '--n' ],
    [ '-e', '--composite' ],
    [ '-ee', '-ee2', '-ee3' ],
    [ '-fast', '-fast2', '-fast3', '-fast4', '-fast5' ],
    [ '-struct', '--struct' ],
    [ '-sep |', '-sep \n', '-api ListItem=0', '-api ListItem=-1', '-api ListJoin=+' ],
    [ '-lang de', '-lang ja', '-lang fr', '-lang xx' ],
    [ '-charset Latin', '-charset UTF8', '-charset Latin2', '-charset exif=Latin -charset iptc=UTF8',
        '-charset photoshop=UTF8 -charset quicktime=UTF8', '-charset cp1251', '-charset xx' ],
    # (files that were just made have the current date)
    [ map "$_ -x FileInodeChangeDate", '-d %Y/%m/%d', '-d %A,%e.%b.%y_%I:%M:%S_%p', '-d %s',
        '-dateFormat %H%M%S.%f%z', '-d %Y%m%d%%-c', '-api StrictDate -d %y' ],
    [ '-c %.6f', '-c %+.4f', '-c %d_%d_%.2f', '-coordFormat %.3f' ],
    [ '-D', '-H' ],
    [ '-f', '-api MissingTagValue=none', '-f -api MissingTagValue=0' ],
    [ '-m', '-api NoWarning=.', '-q', '-q -q', '-api IgnoreMinorErrors' ],
    [ '-E', '-ex', '-ec', '-escapeHTML' ],
    [ '-if $ISO', '-if $Artist=~/Some/', '-if $FileType!~/JPEG/', '-if0 $FileType', '-if $NoSuchTag',
        '-if not$Artist' ],
    # (tags that are different each time are left out)
    [ '-api RequestAll=1', '-api RequestAll=2', '-api RequestAll=3 -x NewGUID -x NewUUID -x ProcessingTime -x Now',
        '-api SystemTags', '-api RequestTags=FilePath,BaseName' ],
    [ '-api LimitLongValues=20', '-api LimitLongValues=0', '-api ByteUnit=Binary', '-api HexTagIDs',
        '-api SaveFormat', '-api SavePath' ],
    [ '-api Filter=tr/a-z/A-Z/', '-api Filter=s/e/E/g', '-api Filter=$_=length' ],
    [ '-api IgnoreTags=Make', '-api IgnoreTags=XMP:all', '-api IgnoreGroups=EXIF', '-api ExcludeXX=1',
        '-api IgnoreGroups=1XMP-dc' ],
    [ '-api StructFormat=JSON', '-api StructFormat=JSONQ', '-api XMPAutoConv=0', '-api ExtendedXMP=0',
        '-api ExtendedXMP=2', '-api Compact' ],
    [ '-api TimeZone=+09:00', '-globalTimeShift -1:30', '-api GlobalTimeShift=+0:0:1', '-api QuickTimeUTC',
        '-api KeepUTCTime' ],
    [ '-validate', '-scanForXMP', '-api MakerNotes=2', '-api Unknown=1', '-api Duplicates=0', '-api PrintConv=0',
        '-api Composite=0' ],
    [ '-use MWG' ],
);

my @files = qw(
    src/rich.jpg images/ExifTool.jpg images/Canon.jpg images/Nikon.jpg src/rich.mov images/XMP.xmp src/rich.pdf
    images/IPTC.jpg images/MWG.jpg images/ExifTool.tif src/rich.png images/PLUS.xmp images/QuickTime.m4a
    images/DNG.dng images/Photoshop.psd src/rich.mie images/Apple.jpg images/GPS.jpg images/CanonRaw.crw
    images/ICC_Profile.icc images/Vorbis.ogg images/MXF.mxf images/OOXML.docx images/JSON.json images/ZIP.zip
    images/M2TS.mts);

# Select combinations: lists with the number of an option for each factor (0 for none), so that
# all pairs are used
sub pairs {
    my @sizes = @_;
    my (%left, @rows);
    foreach my $a (0..$#sizes) {
        foreach my $b ($a+1..$#sizes) {
            foreach my $i (1..$sizes[$a]) { $left{"$a.$i"}{"$b.$_"} = $left{"$b.$_"}{"$a.$i"} = 1
                foreach 1..$sizes[$b] }
        }
    }
    while (1) {
        # start with the option that has the most pairs left
        my ($best) = sort { keys %{$left{$b}} <=> keys %{$left{$a}} || $a cmp $b } keys %left;
        last unless defined $best and %{$left{$best}};
        my ($first, $n) = split /\./, $best;
        my @row = (0) x @sizes;
        $row[$first] = $n;
        my @chosen = $best;
        # (not too many at once, since some of them hide the effects of others)
        while (@chosen < 9) {
            my ($max, $pick) = 0;
            my @try = map { my $f = $_; $row[$f] ? () : map "$f.$_", 1..$sizes[$f] } 0..$#sizes;
            my $start = Gen::rnd(scalar @try);
            foreach (0..$#try) {
                my $o = $try[($_ + $start) % @try];
                my $count = grep { $left{$_}{$o} } @chosen;
                ($max, $pick) = ($count, $o) if $count > $max;
            }
            last unless $pick;
            push @chosen, $pick;
            $row[$1] = $2 if $pick =~ /(.*)\.(.*)/;
        }
        foreach my $a (@chosen) { delete $left{$a}{$_} foreach @chosen }
        push @rows, \@row;
    }
    return @rows;
}

# Make all tests (see Tags::make_all for the argument)
sub make_all {
    my $add = shift;
    Gen::seed('options');
    my $k = 0;
    my $test = sub {
        my ($name, $level, $args, @files) = @_;
        my $setup = Tags::keeps_state(@$args) ? 'alone' : '-';
        my $type = @files ? uc $files[0] : '-';
        $type =~ s/.*\.//;
        &$add($name, $type, "$name: " . join(' ', @$args), $level, $setup, @$args, @files);
    };
    # each option alone
    foreach my $f (@factors) {
        foreach my $o (@$f) {
            &$test('one option', 1, [ words($o) ], $_) foreach $files[0], $files[$k++ % @files], $files[$k++ % @files];
        }
    }
    # all pairs
    foreach my $row (pairs(map scalar(@$_), @factors)) {
        my @args = map { $$row[$_] ? words($factors[$_][$$row[$_]-1]) : () } 0..$#factors;
        &$test('pairs of options', 1, \@args, $files[0]);
        &$test('pairs of options', 1, \@args, $files[++$k % @files]) foreach 1..3;
        &$test('pairs of options', 2, \@args, $files[++$k % @files]) foreach 1..3;
        # several files
        &$test('several files', 2, \@args, map $files[++$k % @files], 1..3);
    }
    # options for output files, and those that exclude most of the others
    my @out = (
        [ '-w', 'out/%f.txt' ],
        [ '-w', 'out/%f_%e.txt', '-j' ],
        [ '-w', 'out/%d%f.txt' ],
        [ '-w+', 'out/all.txt', '-s' ],
        [ '-w!', 'out/%f.txt', '-X' ],
        [ '-W', 'out/%f_%t.txt', '-Artist', '-Make' ],
        [ '-W', 'out/%g1/%t%-c.%s', '-a', '-XMP:all' ],
        [ '-w', 'out/%f.csv', '-csv' ],
        [ '-w', 'out/%3f%-.2c.txt', '-Make' ],
        [ '-w0', 'out/%f.txt', '-NoSuchTag' ],
        [ '-w', 'out/%f.jpg', '-ThumbnailImage', '-b' ],
        [ '-o', 'out/x.txt', '-j' ],
        [ '-v' ],
        [ '-v0' ],
        [ '-v2' ],
        [ '-v3' ],
        [ '-v5' ],
        [ '-v3', '-U', '-a' ],
        [ '-v', '-ee' ],
        [ '-v3', '-w', 'out/%f.txt' ],
        [ '-htmlDump' ],
        [ '-htmlDump0' ],
        [ '-htmlDump2', '-w', 'out/%f.html' ],
        [ '-diff', 'images/Canon.jpg' ],
        [ '-diff', 'images/Canon.jpg', '-G1', '-a' ],
        [ '-diff', 'src/exif.jpg', '-s', '-v' ],
        [ '-echo', 'start', '-Make', '-echo3', 'end ${status}' ],
        [ '-progress', '-Make' ],
        [ '-progress:%f', '-Make' ],
        [ '-ext', 'jpg', '-Make' ],
        [ '--ext', 'jpg', '-Make' ],
        [ '-list_dir' ],
        [ '-Make', '-execute', '-Model', '-common_args', '-s' ],
        [ '-efile', 'out/errors.txt' ],
        [ '-efile3!', 'out/errors.txt', '-if', '$ISO' ],
        [ '-tagsFromFile', '@' ],
        [ '-p', '-' ],
        [ '-userParam', 'x=5', '-p', '$x $Make' ],
        [ '-userParam', 'x=5', '-if', '$x eq 5', '-Make' ],
        [ '-api' ],
        [ '-xmp', '-b' ],
        [ '-exif', '-b' ],
        [ '-b', '-j', '-ThumbnailImage' ],
        [ '-b', '-X', '-ThumbnailImage' ],
        [ '-plot', '-ISO', '-FNumber' ],
        [ '-geotag' ],
        [ '-stay_open', 'False' ],
    );
    foreach my $args (@out) {
        &$test('output', 1, $args, $_) foreach @files[0..5];
        &$test('output', 1, $args, @files[0, 2, 5]);
        &$test('output', 1, $args, 'images/none.jpg');
        &$test('output', 1, $args);
    }
    # information about ExifTool itself
    &$test('information', 1, $_) foreach [ '-ver' ], [ '-ver', '-v' ], [ '-list' ], [ '-list', '-EXIF:all' ],
        [ '-listw' ], [ '-listw', '-XMP-dc:all' ], [ '-listf' ], [ '-listwf' ], [ '-listr' ], [ '-listd' ],
        [ '-listg' ], (map [ "-listg$_" ], 0..7), [ '-listgeo' ],
        [ '-listx', '-EXIF:GPS*' ], [ '-listx', '-f', '-XMP-dc:all' ], [ '-listx', '-s', '-lang', 'de', '-IPTC:City' ],
        [ '-lang' ], [ '-charset' ], [ '-api' ], [ '-NoSuchOption=x' ], [ ];
}

# Split into arguments. (No option needs an argument with a space.)
sub words {
    my $s = shift;
    return map { s/\\n/\n/r } split ' ', $s;
}

1;
