# Writing with new names and dates of files in all combinations, and new values that were saved or copied
use strict; use warnings;
use FindBin; use lib $FindBin::Bin;
use Show;
use File::Copy;
use Image::ExifTool qw(:Public);
my $dir = $ENV{IMAGES};
sub contents { my $f = shift; open my $fh, '<', $f or return "no file $f"; binmode $fh; local $/; my $d = <$fh>; require Digest::MD5; return length($d) . ' ' . Digest::MD5::md5_hex($d) }
sub messages { my $et = shift; return map $et->GetValue($_), qw(Error Warning) }
sub files { return join ' ', map { "$_:" . (-l $_ ? 'link' : contents($_)) . ':' . int(((stat $_)[9] // 0) / 1e8) } sort(glob('*.jpg'), glob('sub/*'), glob('new/*')) }
sub fresh { unlink glob('*.jpg'), glob('sub/*'), glob('new/*'); rmdir 'new'; mkdir 'sub'; copy("$dir/Writer.jpg", 't.jpg') or die; utime 1e9, 1e9, 't.jpg'; chmod 0644, 't.jpg' }

# ---- names and dates, alone and together with other tags, for all kinds of files
my @names = ([ ], [ FileName => 'n.jpg' ], [ FileName => 'sub/n.jpg' ], [ FileName => 'sub/' ], [ FileName => '' ], [ Directory => 'sub' ], [ Directory => 'new/' ], [ Directory => '' ], [ FileName => 'n.jpg', Directory => 'sub' ],
    [ HardLink => 'h.jpg' ], [ SymLink => 's.jpg' ], [ TestName => 'x.jpg' ], [ HardLink => '', SymLink => '', TestName => '' ], [ FileModifyDate => '2010:01:02 03:04:05' ], [ FileModifyDate => '1000:0:0 0' ],
    [ FileName => 't.jpg' ], [ FilePermissions => 'rw-------' ], [ FileName => 'n.jpg', FileModifyDate => '2010:01:02 03:04:05', HardLink => 'h.jpg' ]);
foreach my $names (@names) {
    foreach my $other ([ ], [ Artist => 'me' ], [ 'Comment' ]) {
        my $et = Image::ExifTool->new;
        my @names = @$names;
        while (@names) {
            my ($tag, $value) = splice @names, 0, 2;
            $et->SetNewValue($tag => $value, Protected => 1, $value =~ /^1000:/ ? (Shift => 1) : ());
        }
        $et->SetNewValue(@$other) if @$other;
        my $n = join ' ', map "'$_'", @$names, @$other;
        fresh(); show("$n name", $et->WriteInfo('t.jpg'), messages($et), files());
        fresh(); show("$n output", $et->WriteInfo('t.jpg', 'o.jpg'), messages($et), files());
        next if "@$names" =~ /TestName x/; # (prints the address of the data)
        fresh();
        my $data = do { open my $fh, '<', 't.jpg' or die; binmode $fh; local $/; <$fh> };
        show("$n memory", $et->WriteInfo(\$data), messages($et), length $data, files());
        fresh(); open my $fh, '+<', 't.jpg' or die; binmode $fh; show("$n handle", $et->WriteInfo($fh), messages($et)); close $fh; show("$n closed", files());
        fresh(); open $fh, '<', 't.jpg' or die; binmode $fh; my $out = ''; show("$n handle to memory", $et->WriteInfo($fh, \$out), messages($et), length $out, files()); close $fh;
    }
}

# ---- saved values of several groups
{
    my $et = Image::ExifTool->new;
    my $new = sub { map { my $t = $_; map "$t=" . Show::text($_), $et->GetNewValue($t) } qw(EXIF:Artist IFD1:Artist XMP:Title XMP:Title-de EXIF:XResolution IFD1:XResolution Subject FileName Geotag) };
    $et->SetNewValue('IFD0:XResolution', 1); $et->SetNewValue('IFD1:XResolution', 2); $et->SetNewValue('Artist', 'a'); $et->SetNewValue('Subject', 'a');
    show('save', $et->SaveNewValues()); show('new', $new->());
    $et->SetNewValue('InteropIFD:XResolution', 3); $et->SetNewValue('IFD1:XResolution', 4); $et->SetNewValue('IFD1:Artist', 'b'); $et->SetNewValue('Subject', 'b'); $et->SetNewValue('Title', 't');
    show('changed', $new->()); $et->RestoreNewValues(); show('restored', $new->()); $et->RestoreNewValues(); show('restored again', $new->());
    $et->SetNewValue('IFD0:XResolution', 5, ProtectSaved => 1); $et->SetNewValue('IFD0:XResolution', 6, ProtectSaved => 2); show('protected', $new->()); show('save', $et->SaveNewValues());
    $et->SetNewValue('XResolution', undef, Replace => 2); show('removed', $new->()); $et->RestoreNewValues(); show('restored', $new->());
    $et->SetNewValue('EXIF:all'); show('deleted', $new->()); show('save', $et->SaveNewValues()); $et->SetNewValue('XMP:all'); $et->RestoreNewValues(); show('restored', $new->(), $et->CountNewValues());
    my $out = ''; show('write', $et->WriteInfo("$dir/Writer.jpg", \$out), messages($et), length $out);
}

# ---- copying: types of values, IDs, options of the source
foreach my $args ([ ], [ 'all:all' ], [ 'Make', { Type => 'ValueConv' } ], [ 'ID-271:all' ], [ '7ID-271:Make' ], [ 'ID-271:Make', '-ISO' ], [ 'XMP-dc:Title<ID-272:Model' ],
    [ 'XMP:*<ID-829a:*' ], [ '*:*', '-MakerNotes' ], [ { Replace => 0 }, 'Make', 'Model' ], [ 'all:all>all:all' ], [ 'Copy1:Make' ], [ 'Main:Make' ], [ 'EXIF:XMP:Make' ], [ 'exif:*<makernotes:*' ], [ { EditOnly => 1 }, '*:*' ]) {
    foreach my $geolocation (undef, '51,0') {
        my $et = Image::ExifTool->new;
        $et->Options(Geolocation => $geolocation) if defined $geolocation;
        show('copy ' . Show::text($args) . (defined $geolocation ? ' with geolocation' : ''), $et->SetNewValuesFromFile("$dir/Canon.jpg", @$args));
        my $out = ''; show('  written', $et->WriteInfo("$dir/Writer.jpg", \$out), messages($et), length $out);
        my $r = Image::ExifTool->new; my $i = $r->ImageInfo(\$out, 'exif:*', 'xmp:*', { Duplicates => 1 }); show("  $_", $$i{$_}) foreach sort keys %$i;
    }
}

# ---- other files
{
    my $et = Image::ExifTool->new;
    run('SetAlternateFile', sub { $et->SetAlternateFile(File1 => "$dir/Nikon.jpg") }); run('again', sub { $et->SetAlternateFile(file1 => "$dir/Nikon.jpg") }); run('other', sub { $et->SetAlternateFile(FILE12 => "$dir/Canon.jpg") });
    run('with a tag', sub { $et->SetAlternateFile(File2 => '$directory/XMP.jpg') }); run('wrong name', sub { $et->SetAlternateFile(File => 'x') }); run('wrong name 2', sub { $et->SetAlternateFile('1' => 'x') });
    run('missing file', sub { $et->SetAlternateFile(File3 => 'nosuchfile.jpg') });
    show('info', $et->ImageInfo("$dir/Writer.jpg", 'File1:Make', 'File12:Make', 'File2:Subject', 'File3:Make', 'File1:all:ISO', 'Error', 'Warning'));
    show('copied', $et->SetNewValuesFromFile("$dir/Writer.jpg", 'Artist<File1:Make', 'Copyright<$file12:make $file2:subject')); show('new', map $et->GetNewValue($_), qw(Artist Copyright));
    run('removed', sub { $et->SetAlternateFile('File1') }); show('info', $et->ImageInfo("$dir/Writer.jpg", 'File1:Make', 'File12:Make'));
}
{
    my $et = Image::ExifTool->new; fresh();
    show('GetTagID without tag', $et->GetTagID('Make')); $et->SetNewValue(Artist => 'x');
    show('IsWritable', map Image::ExifTool::IsWritable($_), qw(Artist XMP:Title FileType Nope Aperture));
}
