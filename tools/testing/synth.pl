#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Make files with all tags that ExifTool knows, for all kinds of maker notes and for other
# metadata. There are no real sample files for most camera models.
#
# usage: synth.pl EXIFTOOL_DIR OUTPUT_DIR PROCESSES [--coverage] [PART...]
#
# The files are in one directory for each part. With --coverage, the tag definitions are
# listed that ExifTool doesn't find in any of the files.

use strict;
use warnings;
use File::Basename qw(dirname);
use File::Find ();
use File::Path ();
BEGIN {
    # the order of hashes must be the same each time
    unless (defined $ENV{PERL_HASH_SEED} and $ENV{PERL_HASH_SEED} eq '0') {
        @ENV{qw(PERL_HASH_SEED PERL_PERTURB_KEYS)} = (0, 0);
        exec $^X, $0, @ARGV;
    }
}
use lib dirname(__FILE__);
use Gen;
use Build;
use Media;
use Formats;
use Raw;
use Trailer;
use Transport;

$| = 1;
my $coverage = grep { $_ eq '--coverage' } @ARGV;
my ($dir, $out, $jobs, @only) = grep { $_ ne '--coverage' } @ARGV;
defined $jobs or die "usage: synth.pl EXIFTOOL_DIR OUTPUT_DIR PROCESSES [--coverage] [PART...]\n";

my %used;       # number of times each definition has been found
my $check;      # ExifTool object to read the files again
my $part;       # name of the current part
my %name;       # names of files in this part

#------------------------------------------------------------------------------
# output

# Write a file, and find out which tags it contains
# Inputs: 0) name without extension, 1) extension, 2) content
# Returns: false if ExifTool can't read the file
sub save {
    my ($name, $ext, $data) = @_;
    return unless defined $data;
    $name =~ s/[^\w.+-]+/_/g;
    $name =~ s/^_+|_+$//g;
    my $base = $name;
    my $n = $name{$name}++;
    $name .= "_$n" if $n;
    my $path = "$out/$part/$name.$ext";
    open my $fh, '>', $path or die "Can't write $path: $!\n";
    binmode $fh;
    print $fh $data;
    close $fh or die "Can't write $path: $!\n";
    # (a definition that has been found is less important for the next files)
    $check ||= Image::ExifTool->new;
    $check->Options(Unknown => 1, Duplicates => 1, ExtractEmbedded => 3);
    local $SIG{__WARN__} = sub { warn "$part/$name.$ext: $_[0]" };
    # (again each second, since the first one may only end a string that is evaluated)
    local $SIG{ALRM} = sub { alarm 1; die "takes too long\n" };
    # directories aren't in the list of tags, nor are tags that only change the state
    my $get = \&Image::ExifTool::GetTagInfo;
    no warnings 'redefine';
    local *Image::ExifTool::GetTagInfo = sub {
        my $info = &$get(@_);
        ++$used{$info} if ref $info and $$info{SubDirectory} || $$info{RawConv};
        return $info;
    };
    my $ok = eval { alarm 10; $check->ExtractInfo($path); alarm 0; 1 };
    my $err = $@;
    alarm 0;
    unless ($ok) {
        # (ExifTool itself has no result for this file)
        warn "died: $err";
        unlink $path;
        --$name{$base};
        undef $check;
        return 0;
    }
    ++$used{$_} foreach values %{$$check{TAG_INFO}};
    return 1;
}

#------------------------------------------------------------------------------
# EXIF

my %basic = map { $_ => 1 } (   # tags that are in every file with maker notes
    0x10e, 0x112, 0x11a, 0x11b, 0x128, 0x131, 0x132, 0x829a, 0x829d, 0x8827, 0x9000, 0x9003, 0x9004,
    0x9201, 0x9202, 0x920a, 0xa002, 0xa003, 0xa20e, 0xa405, 0xa434,
);

sub string { my $s = shift; return [ 'string', length($s) + 1, "$s\0" ] }

# Group that a tag belongs in
sub write_group {
    my ($table, $id) = @_;
    my ($info) = Build::defs($table, $id);
    my $g = $info && $$info{WriteGroup};
    return !$g || $g eq 'All' ? 'IFD0' : $g;
}

# EXIF data with maker notes
# Inputs: 0) builder, 1) Make, 2) Model, 3) function that makes the entry for the maker notes
sub exif_with_maker_notes {
    my ($b, $make, $model, $notes) = @_;
    my $exif = Image::ExifTool::GetTagTable('Image::ExifTool::Exif::Main');
    return $b->tiff(sub { $b->ifd($exif, $_[0], name => 'IFD0',
        want => sub { $basic{$_[0]} and write_group($exif, $_[0]) eq 'IFD0' },
        fixed => {
            0x10f => string($make),
            0x110 => string($model),
            0x8769 => sub {
                my $at = shift;
                my $data = $b->ifd($exif, $at, name => 'ExifIFD', fixed => { 0x927c => $notes },
                    want => sub { $basic{$_[0]} and write_group($exif, $_[0]) eq 'ExifIFD' });
                return [ 'int32u', 1, Image::ExifTool::Set32u($at), $data ];
            },
        });
    });
}

# Files with all EXIF tags
sub exif {
    my $exif = Image::ExifTool::GetTagTable('Image::ExifTool::Exif::Main');
    my $gps = Image::ExifTool::GetTagTable('Image::ExifTool::GPS::Main');
    my $b = Build->new(used => \%used, max => 2000);
    my @types = ([ 'jpg', 'JPEG', 'APP1' ], [ 'tif', 'TIFF', 'TIFF' ], [ 'dng', 'TIFF', 'DNG' ], [ 'tif', 'TIFF', 'TIFF' ], [ 'nef', 'TIFF', 'NEF' ],
                 [ 'arw', 'TIFF', 'ARW' ], [ 'dcr', 'TIFF', 'DCR' ], [ 'iiq', 'TIFF', 'IIQ' ], [ 'srw', 'TIFF', 'SRW' ], [ 'pef', 'TIFF', 'PEF' ],
                 [ 'erf', 'TIFF', 'ERF' ], [ '3fr', 'TIFF', '3FR' ], [ 'k25', 'TIFF', 'K25' ], [ 'kdc', 'TIFF', 'KDC' ], [ 'mef', 'TIFF', 'MEF' ], [ 'sr2', 'TIFF', 'SR2' ]);
    foreach my $n (0..47) {
        my ($ext, $file, $type) = @{$types[$n % @types]};
        Gen::seed("exif $n");
        $b->start($n % 3 ? 'II' : 'MM', FILE_TYPE => $file, TIFF_TYPE => $type, FileType => $type eq 'APP1' ? 'JPEG' : $type);
        # (more tags than fit in one directory: use some of them)
        my $some = $n < 6 ? 100 : 40;
        my $want = sub { my $group = shift; return sub {
            my $id = shift;
            return 0 if $id =~ /^(330|34665|34853|40965|37500|400)$/;
            # (ExifTool can't read a ProfileIFD in a JPEG file)
            return 0 if $id == 0xc6f5 and $file eq 'JPEG';
            my $g = write_group($exif, $id);
            return ($g eq $group or $group eq 'SubIFD' && $g eq 'SubIFD1' or !Gen::rnd(40)) && Gen::rnd(100) < $some;
        } };
        my $pointer = sub { my ($table, $name, $fixed) = @_; return sub {
            my $at = shift;
            my $data = $b->ifd($table, $at, name => $name, fixed => $fixed || { }, want => $table == $exif ? &$want($name) : undef);
            return [ Gen::rnd(3) ? 'int32u' : 'ifd', 1, Image::ExifTool::Set32u($at), $data ];
        } };
        my %exif = (0xa005 => &$pointer($exif, 'InteropIFD'));
        my %ifd0 = (0x8769 => &$pointer($exif, 'ExifIFD', \%exif), 0x8825 => &$pointer($gps, 'GPS'), 0x10f => string(Gen::pick('Test', 'NIKON', 'Canon ', 'Sony')));
        # several SubIFDs
        $ifd0{0x14a} = sub {
            my $at = shift;
            my $k = 1 + Gen::rnd(3);
            my ($ptr, $data) = ('', '');
            my $start = $at + ($k > 1 ? 4 * $k : 0);
            foreach my $i (0..$k-1) {
                $ptr .= Image::ExifTool::Set32u($start + length $data);
                $data .= $b->ifd($exif, $start + length $data, name => 'SubIFD' . ($i || ''), want => &$want('SubIFD'));
                $data .= "\0" if length($data) & 1;
            }
            return [ 'int32u', $k, $ptr, $data ];
        } if $file eq 'TIFF';
        my $next = sub { $b->ifd($exif, $_[0], name => 'IFD1', want => sub { $_[0] =~ /^(256|257|259|262|273|277|278|279|282|283|296|513|514)$/ }) };
        my $data = $b->tiff(sub { $b->ifd($exif, $_[0], name => 'IFD0', want => &$want('IFD0'), fixed => \%ifd0, next => Gen::rnd(3) ? $next : undef) });
        if ($file eq 'JPEG') {
            next if length $data > 65000;
            $data = Build::jpeg([ 0xe1, "Exif\0\0$data" ]);
        }
        save("exif-$n", $ext, $data);
    }
}

#------------------------------------------------------------------------------
# maker notes

# (Make if the condition doesn't say)
my %maker = (
    Apple => 'Apple', Nikon => 'NIKON CORPORATION', Casio => 'CASIO COMPUTER CO.,LTD.', DJI => 'DJI', FujiFilm => 'FUJIFILM', GE => 'General Imaging Co.',
    Google => 'Google', HP => 'Hewlett-Packard', JVC => 'JVC', Kodak => 'EASTMAN KODAK COMPANY', Kyocera => 'KYOCERA', Minolta => 'Minolta Co., Ltd.',
    Motorola => 'Motorola', Olympus => 'OLYMPUS CORPORATION', Leica => 'LEICA CAMERA AG', Panasonic => 'Panasonic', Pentax => 'PENTAX Corporation',
    PhaseOne => 'Phase One A/S', Reconyx => 'RECONYX', Ricoh => 'RICOH', Samsung => 'SAMSUNG', Sanyo => 'SANYO Electric Co.,Ltd.', Sigma => 'SIGMA',
    Sony => 'SONY', Canon => 'Canon', Nintendo => 'Nintendo', Hasselblad => 'Hasselblad', FLIR => 'FLIR Systems AB', ISL => 'SAMSUNG',
);

# file types of raw images by maker
my %raw = (Nikon => 'nef', Sony => 'arw', Pentax => 'pef', Samsung => 'srw', Kodak => 'dcr', Hasselblad => '3fr', PhaseOne => 'iiq', Leica => 'dng', Epson => 'erf');

my ($types, $all_facts, %table_done);

# Files for one type of maker notes
# Inputs: 0) definition, 1) its index in the list, 2) true if there are others with the same table
sub maker_notes {
    my ($info, $index, $other) = @_;
    my $exif = Image::ExifTool::GetTagTable('Image::ExifTool::Exif::Main');
    my $b = Build->new(used => \%used);
    my $sub = $$info{SubDirectory};
    my $table = $sub ? Image::ExifTool::GetTagTable($$sub{TagTable}) : undef;
    (my $maker = $$info{Name}) =~ s/^MakerNote([A-Z][A-Z]+(?![a-z])|[A-Z][a-z]+(?:[A-Z][a-z]+)?).*/$1/;
    my $module = $table ? Build::module($table) : $maker;
    my $facts = Build::condition_facts($info, $exif);
    # (the conditions of the other types also matter)
    $all_facts ||= Gen::facts({ }, 'MakerNotes', 60, map $$_{Condition}, @$types);
    my $make = $maker{$maker} || $maker{$module} || 'Test';
    # find values of Make and Model for which this type is used
    my (@model, %seen);
    my $tree = $table ? Build::table_facts($table) : { };
    my @more = grep { defined and length and not $seen{$_}++ } @{$$facts{Model} || []}, @{$$tree{Model} || []};
    my @other = grep { not $seen{$_}++ } @{$$all_facts{Model}};
    my @makes = ($make, (grep { defined and length } @{$$facts{Make} || []}), 'Sony Ericsson', 'JK Imaging, Ltd.');
    my @samples = ("\0\x10\0\1\0\3\0\0\0\1\0\1\0\0" . "\0" x 40, "\x10\0\1\0\3\0\1\0\0\0\1\0\0\0" . "\0" x 40,
                   (map { ("$_" . "\0" x 40, "$_" . "\1\2\x80" x 9) } @{$$facts{'$val'} || []}));
    my @all_samples = map { ("$_" . "\0" x 40, "$_" . "\1\2\x80" x 9) } @{$$all_facts{'$val'}};
    foreach my $try (0, 1) {
        foreach my $model ('Test', @more, $try ? @other : ()) {
            foreach my $m (@makes) {
                $b->start('MM', Make => $m, Model => $model, FILE_TYPE => 'JPEG', TIFF_TYPE => 'APP1');
                my $ok = 0;
                foreach my $v ($try ? @all_samples : @samples) {
                    $ok = 1, last if $b->used_for($exif, 0x927c, $info, \$v, 'undef', 1000);
                }
                next unless $ok;
                push @model, [ $m, $model ];
                last;
            }
            last if $try and @model;
        }
        last if @model;
    }
    warn("$$info{Name}: the condition can't be true\n"), return unless @model;
    # a few files at least, and not too many
    my $want = @model < 8 ? 8 : @model > 90 ? 90 : @model;
    my %more = (Nikon => 4, Canon => 2, Sony => 2);
    $want *= $more{$maker} || 1;
    $want = 6 if $other;
    foreach my $n (0..$want-1) {
        my ($m, $model) = @{$model[$n % @model]};
        Gen::seed("$$info{Name} $n");
        my $order = $n % 3 == 1 ? 'MM' : 'II';
        my $jpeg = $n % 2 == 0;
        my $ext = $jpeg ? 'jpg' : $n % 4 == 1 && $raw{$maker} || 'tif';
        my $type = $jpeg ? 'APP1' : $ext eq 'tif' ? 'TIFF' : uc $ext;
        my $data;
        for (;;) {
            $b->start($order, Make => $m, Model => $model, FILE_TYPE => $jpeg ? 'JPEG' : 'TIFF', TIFF_TYPE => $type, FileType => $jpeg ? 'JPEG' : $type);
            $data = exif_with_maker_notes($b, $m, $model, sub {
                my $at = shift;
                return $b->entry_for($exif, 0x927c, $info, $at) || [ 'undef', 4, "\0\0\0\0" ];
            });
            last if length $data < 65000 or not $jpeg;
            # (too long for a JPEG segment)
            ($jpeg, $ext, $type) = (0, 'tif', 'TIFF');
        }
        $data = Build::jpeg([ 0xe1, "Exif\0\0$data" ]) if $jpeg;
        save($model eq 'Test' ? "$n" : "$n-$model", $ext, $data);
    }
    # copies of maker notes in the private data of DNG files
    foreach my $n (0..($other ? 0 : 2)) {
        my ($m, $model) = @{$model[$n % @model]};
        Gen::seed("$$info{Name} DNG $n");
        $b->start($n % 2 ? 'MM' : 'II', Make => $m, Model => $model, FILE_TYPE => 'TIFF', TIFF_TYPE => 'DNG', FileType => 'DNG');
        save("dng-$n", 'dng', $b->dng($m, $model, sub { my $r = $b->adobe_maker_notes($index); return defined $r ? "Adobe\0$r" : undef }));
    }
}

#------------------------------------------------------------------------------
# other formats

# Make files of one kind
# Inputs: 0) name, 1) file name extension, 2) number of files, 3) function that makes one,
#         given the builder and the number of the file, 4-N) members of the ExifTool object
sub files {
    my ($name, $ext, $count, $make, %member) = @_;
    my $b = Build->new(used => \%used, max => 4000);
    foreach my $n (0..$count-1) {
        # (ExifTool dies for some, so try again with other data)
        foreach my $try ('', ' again', ' and again') {
            Gen::seed("$name $n$try");
            $b->start($n & 1 ? 'II' : 'MM', Make => 'Test', Model => 'Test', FILE_TYPE => 'TEST', TIFF_TYPE => '', FileType => 'TEST', %member);
            my $data = &$make($b, $n);
            last if not defined $data or save($count > 1 ? "$name-$n" : $name, $ext, $data);
        }
    }
}

# Files that another script writes
# Inputs: 0) name of the script, 1-N) its arguments before the output directory
sub from_script {
    my ($script, @args) = @_;
    my $tmp = "$out/$part/.tmp";
    mkdir $tmp or die "Can't create $tmp: $!\n";
    system($^X, dirname(__FILE__) . "/$script", @args, $tmp) == 0 or die "$script: failed\n";
    my @names;
    File::Find::find({ no_chdir => 1, wanted => sub { push @names, substr $_, 1 + length $tmp if -f } }, $tmp);
    foreach my $file (sort @names) {
        my ($name, $ext) = $file =~ /^(.*)\.(\w+)$/ ? ($1, $2) : ($file, 'dat');
        save($name, $ext, read_file("$tmp/$file"));
    }
    File::Path::rmtree($tmp);
}

sub read_file {
    my $path = shift;
    open my $fh, '<', $path or die "Can't read $path: $!\n";
    binmode $fh;
    local $/;
    my $data = <$fh>;
    return $data;
}

# Extension for a kind of QuickTime file
my %brand = (mov => 'qt  ', mp4 => 'mp42', heic => 'heic', cr3 => 'crx ', avif => 'avif', '3gp' => '3gp4', m4a => 'M4A ', insv => 'avc1', jp2 => 'jp2 ');

my @formats = (
    [ 'XMP', sub {
        my $n = 0;
        foreach my $table (Build::xmp_tables()) {
            (my $name = Build::table_name($table)) =~ s/^XMP::|::XMP$//g;
            $name =~ s/::/-/g;
            files($name, 'xmp', 3, sub { $_[0]->xmp($_[1], 1000, $table) });
        }
        files('long', 'jpg', 3, sub { $_[0]->xmp_jpeg() });
    } ],
    [ 'IPTC', sub { files('iptc', 'jpg', 6, sub { $_[0]->iptc_jpeg() }) } ],
    [ 'Photoshop', sub { files('photoshop', 'psd', 8, sub { $_[0]->psd() }) } ],
    [ 'ICC_Profile', sub {
        files('profile', 'icc', 8, sub { &{$Build::builder{'ICC_Profile::ProcessICC_Profile'}}($_[0], Build::table('ICC_Profile::Main'), 0, { }) });
        files('segments', 'jpg', 2, sub { $_[0]->icc_jpeg() });
    } ],
    [ 'GeoTiff', sub { files('geotiff', 'tif', 8, sub { $_[0]->geotiff_file() }) } ],
    [ 'JPEG', sub {
        # all segments in one file, and each kind on its own
        files('segments', 'jpg', 3, sub { Build::jpeg($_[0]->segments()) });
        my $table = Build::table('JPEG::Main');
        my %names = map { $$_{Name} => 1 } map { Build::defs($table, $_) } Build::ids($table, qr/^(APP\d+|COM)$/);
        foreach my $name (sort keys %names) {
            files($name, 'jpg', 2, sub { my @s = $_[0]->segments(qr/^\Q$name\E$/); return @s ? Build::jpeg(@s) : undef });
        }
    } ],
    [ 'Qualcomm', sub {
        my $t = Build::table('Qualcomm::Main');
        files('qualcomm', 'jpg', 24, sub { Build::jpeg([ 0xe7, "\x1aQualcomm Camera Attributes" . &{$Build::builder{'Qualcomm::ProcessQualcomm'}}($_[0], $t, 0, { }) ]) });
    } ],
    [ 'RIFF', sub {
        files('riff', 'avi', 6, sub { $_[0]->riff('AVI ') });
        files('riff', 'wav', 4, sub { $_[0]->riff('WAVE') });
        files('riff', 'webp', 4, sub { $_[0]->riff('WEBP') });
    } ],
    [ 'QuickTime', sub {
        my @kinds = ([ 'user', 'mov', 8 ], [ 'list', 'm4a', 4 ], [ 'keys', 'mov', 6 ], [ 'keys', 'mp4', 2 ], [ 'item', 'heic', 6 ], [ 'item', 'avif', 2 ],
                     [ 'movie', 'mov', 3 ], [ 'movie', 'cr3', 2 ], [ 'other', 'mov', 6 ], [ 'other', 'mp4', 2 ], [ 'user', 'insv', 1 ], [ 'user', '3gp', 2 ]);
        push @kinds, map [ $_, 'mov', 4 ], qw(vide soun meta hint text tmcd sbtl subp priv camm);
        foreach (@kinds) {
            my ($kind, $ext, $n) = @$_;
            files($kind, $ext, $n, sub { local $_[0]{number} = $_[1]; return $_[0]->mov($kind, $brand{$ext}) });
        }
        my %proto = Build::protocols(Build::table('DJI::Protobuf'));
        files('dji', 'mp4', scalar(keys %proto), sub { local $_[0]{number} = $_[1]; return $_[0]->timed('djmd', 'mp42') });
        foreach my $format (Build::timed_formats()) {
            files("timed-$format", 'mp4', $format =~ /^(text|tx3g)$/ ? 6 : 2, sub { $_[0]->timed($format, 'mp42') });
        }
        files('image', 'qtif', 2, sub { $_[0]->qtif() });
    } ],
    [ 'ID3', sub {
        foreach my $v (2..4) { files("v2_$v", 'mp3', 5, sub { $_[0]->mp3($v) }) }
        files('flac', 'flac', 3, sub { $_[0]->flac() });
        files('ape', 'ape', 3, sub { $_[0]->ape() });
    } ],
    [ 'GoPro', sub { files('gopro', 'jpg', 10, sub {
        my $data = "GoPro\0" . &{$Build::builder{'GoPro::ProcessGoPro'}}($_[0], Build::table('GoPro::GPMF'), 0, { });
        # (in several segments, each with a header)
        return Build::jpeg(map [ 0xe6, $_ ], length $data > 60000 ? substr($data, 0, 60000) : $data);
    }) } ],
    [ 'FLIR_file', sub {
        files('flir', 'fff', 4, sub { &{$Build::builder{'FLIR::ProcessFLIR'}}($_[0], Build::table('FLIR::FFF'), 0, { }) });
        files('flir', 'seq', 2, sub { &{$Build::builder{'FLIR::ProcessFLIR'}}($_[0], Build::table('FLIR::AFF'), 0, { }) });
    } ],
    [ 'CanonRaw', sub { files('raw', 'crw', 10, sub { $_[0]->crw($_[1]) }) } ],
    [ 'CanonVRD', sub {
        files('recipe', 'vrd', 6, sub { $_[0]->vrd() });
        files('recipe', 'dr4', 4, sub { &{$Build::builder{'CanonVRD::ProcessDR4'}}($_[0], Build::table('CanonVRD::DR4'), 0, { }) });
        files('trailer', 'jpg', 2, sub { Build::jpeg([ 0xe1, "Exif\0\0" . $_[0]->small_exif(10) ]) . $_[0]->vrd() });
    } ],
    [ 'DNG', sub { files('private', 'dng', 12, sub {
        my $b = shift;
        return $b->dng('Test', 'Test', sub { &{$Build::builder{'DNG::ProcessAdobeData'}}($b, Build::table('DNG::AdobeData'), 0, { }) });
    }, FILE_TYPE => 'TIFF', TIFF_TYPE => 'DNG', FileType => 'DNG') } ],
    [ 'SR2', sub {
        files('private', 'sr2', 4, sub { $_[0]->arw('DSC-R1') }, FILE_TYPE => 'TIFF', TIFF_TYPE => 'SR2', FileType => 'SR2');
        my @models = qw(DSLR-A100 DSLR-A200 DSLR-A700 DSLR-A900 ILCE-7M3);
        files('private', 'arw', 10, sub { $_[0]->arw($models[$_[1] % @models]) }, FILE_TYPE => 'TIFF', TIFF_TYPE => 'ARW', FileType => 'ARW');
    } ],
    [ 'MRW', sub { files('raw', 'mrw', 8, sub {
        my ($b, $n) = @_;
        @{$$b{et}}{qw(Make Model)} = ('KONICA MINOLTA', ('DiMAGE A200', 'MAXXUM 7D', 'DiMAGE 7', 'DYNAX 5D')[$n % 4]);
        return $b->mrw();
    }, FILE_TYPE => 'MRW', TIFF_TYPE => 'MRW', FileType => 'MRW') } ],
    [ 'RAF', sub { files('raw', 'raf', 8, sub {
        my ($b, $n) = @_;
        my $model = ('FinePix S3Pro', 'FinePixS2Pro', 'X-T3', 'GFX 100')[$n % 4];
        $$b{et}{Model} = $model;
        return $b->raf($model, $n % 4 == 3 ? 3 : 0);
    }, FILE_TYPE => 'RAF', TIFF_TYPE => 'RAF', FileType => 'RAF') } ],
    [ 'Trailer', sub {
        foreach my $name (qw(samsung afcp fotostation photo_mechanic nikon_app mie vivo oneplus google insta360)) {
            files($name, 'jpg', $name eq 'samsung' ? 8 : 4, sub { $_[0]->trailer_jpeg($name) });
        }
        # several of them
        files('many', 'jpg', 4, sub {
            my $file = $_[0]->trailer_jpeg('photo_mechanic');
            foreach my $name (qw(samsung mie afcp fotostation)) { my $make = "${name}_trailer"; $file .= $_[0]->$make(length $file) }
            return $file;
        });
        files('insta360', 'insv', 2, sub { $_[0]->mov('user', 'avc1') . $_[0]->insta360_trailer() });
    } ],
    [ 'M2TS', sub {
        files('video', 'mts', 6, sub { $_[0]->m2ts($_[1], 1) });
        files('video', 'ts', 6, sub { $_[0]->m2ts($_[1], 0) });
    } ],
    [ 'Kandao', sub { files('data', 'kvar', 4, sub { &{$Build::builder{'Kandao::ProcessKandao'}}($_[0], Build::table('Kandao::Main'), 0, { }) }) } ],
    [ 'InfiRay', sub { files('segments', 'jpg', 4, sub { Build::jpeg($_[0]->infiray_segments()) }) } ],
    [ 'JSON', sub {
        # (all tables for data in this format)
        my @tables = grep { Build::proc_name($_, undef, '') eq 'JSON::ProcessJSON' } map Image::ExifTool::GetTagTable($_), sort keys %Image::ExifTool::allTables;
        files('json', 'json', scalar @tables, sub { &{$Build::builder{'JSON::ProcessJSON'}}($_[0], $tables[$_[1]], 0, { }) });
    } ],
    [ 'PanasonicRaw', sub { files('raw', 'rw2', 4, sub { $_[0]->rw2() }) } ],
    [ 'Jpeg2000', sub {
        files('image', 'jp2', 6, sub { $_[0]->jp2('jp2 ') });
        files('image', 'jpx', 2, sub { $_[0]->jp2('jpx ') });
        files('image', 'jxl', 2, sub { $_[0]->jp2('jxl ') });
    } ],
    [ 'ASF', sub { files('video', 'wmv', 6, sub { $_[0]->asf() }) } ],
    [ 'MIE', sub { files('mie', 'mie', 4, sub { $_[0]->mie() }) } ],
    [ 'Garmin', sub { files('activity', 'fit', 4, sub { $_[0]->fit() }) } ],
    [ 'MXF', sub { files('video', 'mxf', 4, sub { $_[0]->mxf() }) } ],
    [ 'Matroska', sub { files('matroska', 'mkv', 6, sub { $_[0]->mkv() }) } ],
    [ 'PNG', sub { files('png', 'png', 6, sub { $_[0]->png() }) } ],
    [ 'DICOM', sub {
        files('explicit', 'dcm', 12, sub { $_[0]->dicom('1.2.840.10008.1.2.1', $_[1], 12) });
        files('implicit', 'dcm', 2, sub { $_[0]->dicom('1.2.840.10008.1.2', $_[1], 20) });
        files('big-endian', 'dcm', 2, sub { $_[0]->dicom('1.2.840.10008.1.2.2', $_[1] + 5, 20) });
    } ],
    # the files that were written for certain parts of the code
    [ 'more-formats', sub { from_script('formats.pl', $dir) } ],
    [ 'more-documents', sub { from_script('documents.pl', $dir) } ],
    [ 'more-archives', sub { from_script('archives.pl', $dir) } ],
    [ 'more-canon-nikon', sub { from_script('canon_nikon.pl', $dir) } ],
    [ 'more-cameras', sub { from_script('cameras.pl', $dir) } ],
    [ 'more-raw', sub { from_script('raw.pl', "$dir/t/images") } ],
    [ 'more-ifd', sub { from_script('damaged.pl') } ],
);

#------------------------------------------------------------------------------

Gen::load($dir);
my @parts = ([ 'Exif', \&exif ], @formats);
$types = do { no warnings 'once'; \@Image::ExifTool::MakerNotes::Main };
foreach my $index (0..$#$types) {
    my $info = $$types[$index];
    (my $name = $$info{Name}) =~ s/^MakerNote//;
    # (only the first type with this table needs all models)
    my $other = $$info{SubDirectory} ? $table_done{$$info{SubDirectory}{TagTable}}++ : 1;
    push @parts, [ $name, sub { maker_notes($info, $index, $other) } ];
}
# (each part has a directory of its own)
my %seen;
$seen{$$_[0]}++ and die "Two parts with the name $$_[0]\n" foreach @parts;
# (those with the most files first)
my %slow = map { $_ => 1 } qw(Exif Canon Sony Nikon Panasonic Pentax QuickTime XMP DICOM);
@parts = sort { ($slow{$$b[0]} || 0) <=> ($slow{$$a[0]} || 0) } @parts;
if (@only) {
    my %only = map { $_ => 1 } @only;
    @parts = grep { $only{$$_[0]} } @parts;
}
my (@pids, $failed, %found);
my @queue = @parts;
my $running = 0;
while (@queue or $running) {
    if (@queue and $running < $jobs) {
        my $p = shift @queue;
        my $pid = fork;
        die "Can't fork: $!\n" unless defined $pid;
        unless ($pid) {
            $part = $$p[0];
            mkdir "$out/$part";
            &{$$p[1]}();
            write_found() if $coverage;
            exit 0;
        }
        ++$running;
        next;
    }
    wait;
    $failed = 1 if $?;
    --$running;
}
list_missing() if $coverage;
exit($failed ? 1 : 0);

#------------------------------------------------------------------------------
# coverage

# All definitions in a fixed order
sub all_definitions {
    my @out;
    foreach my $name (sort keys %Image::ExifTool::allTables) {
        my $t = Image::ExifTool::GetTagTable($name);
        (my $s = $name) =~ s/^Image::ExifTool:://;
        push @out, map [ $s, @$_ ], Gen::tags($t);
    }
    return @out;
}

# Name of a definition. (ExifTool adds unknown tags to its tables, so a number wouldn't do.)
sub definition_key { my ($table, $id, $index) = @_; return "$table " . Gen::esc($id) . " $index" }

sub write_found {
    open my $fh, '>', "$out/$part/.found" or die;
    foreach (all_definitions()) { print $fh definition_key(@$_), "\n" if $used{$$_[3]} }
    close $fh;
}

sub list_missing {
    my %found;
    foreach my $p (@parts) {
        open my $fh, '<', "$out/$$p[0]/.found" or next;
        while (<$fh>) { chomp; $found{$_} = 1 }
        close $fh;
        unlink "$out/$$p[0]/.found";
    }
    my (%total, %have, %missing);
    foreach (all_definitions()) {
        my ($table, $id, $index, $info) = @$_;
        ++$total{$table};
        if ($found{definition_key(@$_)}) { ++$have{$table} }
        else {
            my $name = ref $info eq 'HASH' ? $$info{Name} : $info;
            push @{$missing{$table}}, ($id =~ /^\d+$/ ? sprintf('0x%x', $id) : Gen::esc($id)) . ($index ? "[$index]" : '') . " $name";
        }
    }
    foreach my $t (sort keys %total) {
        my $n = $have{$t} || 0;
        printf "%5d / %5d  %s%s\n", $n, $total{$t}, $t, $n && $missing{$t} ? ': ' . join(', ', @{$missing{$t}}) : '';
    }
}
