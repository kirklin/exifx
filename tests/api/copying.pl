use strict; use warnings;
use FindBin; use lib $FindBin::Bin;
use Show;
use Image::ExifTool qw(:Public);
my $dir = $ENV{IMAGES};
my ($src, $nef) = ("$dir/Canon.jpg", "$dir/Nikon.nef");
sub tags { my ($et, @t) = @_; map { my $t = $_; my @v = $et->GetNewValue($t); @v ? "$t=" . Show::text(@v > 1 ? \@v : $v[0]) : () } @t }
my @check = qw(Make Model Artist ISO Orientation XMP:Orientation XMP:Creator XMP-dc:Title DateTimeOriginal FileName FileModifyDate Comment IPTC:Keywords XMP:Subject ThumbnailImage PreviewImage EXIF:UserComment XMP:Description GPSLatitude Directory XMP-exif:ISO Title Caption-Abstract JFIF:XResolution Software);
sub copy {
    my ($options, @args) = @_;
    my $et = Image::ExifTool->new;
    $et->Options(@$options) if @$options;
    my $n = join ' ', map Show::text($_), @$options, @args;
    foreach my $list (1, 0) {
        my $info = $list ? $et->SetNewValuesFromFile(@args) : scalar $et->SetNewValuesFromFile(@args);
        delete $$info{$_} foreach grep /^File(Access|Inode|Modify|Perm)/, keys %$info;
        show("SetNewValuesFromFile $n", $info);
        show('  new', $et->CountNewValues(), tags($et, @check));
        last;
    }
    return $et;
}
copy([ ], $src); copy([ ], $src, 'Make'); copy([ ], $src, 'make', 'MODEL'); copy([ ], $src, 'all'); copy([ ], $src, '*:*'); copy([ ], $src, 'all:all', '-Make'); copy([ ], $src, 'exif:all'); copy([ ], $src, 'nothing'); copy([ ], $src, 'exif:foo', 'Make');
copy([ ], $src, 'Artist<Model'); copy([ ], $src, 'Artist>Model'); copy([ ], $src, 'Model>Artist'); copy([ ], $src, 'Artist<$Make and $model'); copy([ ], $src, 'Artist<$nosuch x'); copy([ ], $src, 'Artist<$nosuch;', 'Comment<a b'); copy([ ], $src, 'XMP:all<EXIF:all'); copy([ ], $src, 'XMP:all'); copy([ ], $src, 'EXIF:all>XMP:all');
copy([ ], $src, 'Orientation#'); copy([ ], $src, 'XMP:Orientation#<Orientation'); copy([ ], $src, 'XMP:Orientation<Orientation#'); copy([ PrintConv => 0 ], $src, 'Orientation'); copy([ ], $src, 'ISO<FNumber'); copy([ ], $src, 'ISO<Make');
copy([ ], $src, 'Keywords<Make', 'Keywords<Model'); copy([ ], $src, 'Keywords+<Make', 'Keywords+<Model'); copy([ ], $src, 'Keywords-<Make'); copy([ ], $src, '+Keywords<Make', '+Keywords<Model'); copy([ ], $src, 'Subject<Make', { AddValue => 1 }, 'Subject<Model');
copy([ ], $src, { Group => 'XMP' }, 'Make', 'Orientation'); copy([ ], $src, { Replace => 0 }, 'Subject<Make', 'Subject<Model'); copy([ ], $src, { Replace => 1 }, 'Subject<Make', 'Subject<Model'); copy([ ], $src, { Type => 'ValueConv' }, 'Orientation'); copy([ ], $src, { Type => 'Raw' }, 'Orientation'); copy([ ], $src, { SrcType => 'ValueConv', Type => 'PrintConv' }, 'Orientation') if 0;
copy([ ], $src, [ 'Make', 'Model' ]); copy([ ], $src, 'FileName'); copy([ ], $src, 'FileName<Model'); copy([ ], $src, { Protected => 1 }, 'FileName<Model'); copy([ ], $src, 'FileModifyDate<DateTimeOriginal'); copy([ ], $src, 'Directory<Model'); copy([ ], $src, 'AllDates<DateTimeOriginal'); copy([ ], $src, 'AllDates'); copy([ ], $src, 'Common');
copy([ ], $src, 'ThumbnailImage'); copy([ ], $src, 'PreviewImage<ThumbnailImage'); copy([ ], $src, 'Comment<ThumbnailImage'); copy([ ], $src, 'MakerNotes'); copy([ ], $src, 'MakerNotes:all'); copy([ ], $src, 'unsafe'); copy([ ], $src, 'EXIF'); copy([ ], $src, 'ICC_Profile');
copy([ ], $src, 'IFD0:*', '-IFD0:Make'); copy([ ], $src, 'M*'); copy([ ], $src, 'XMP:M*'); copy([ ], $src, 'XMP:M*<M*'); copy([ ], $src, '?odel'); copy([ ], $src, 'EXIF:Make<Canon:all'); copy([ ], $src, 'ifd1:all<ifd0:all'); copy([ ], $src, '1IFD0:all'); copy([ ], $src, 'Copy1:all'); copy([ ], $src, 'Doc1:all');
copy([ ], $nef, 'all'); copy([ ], $nef, 'PreviewImage'); copy([ ], $nef, 'JpgFromRaw'); copy([ Duplicates => 1 ], $nef, 'ImageWidth'); copy([ ], "$dir/XMP.xmp", 'all'); copy([ ], "$dir/XMP.xmp", 'XMP:all'); copy([ Struct => 1 ], "$dir/XMP5.xmp", 'XMP:all'); copy([ Struct => 0 ], "$dir/XMP5.xmp", 'XMP:all'); copy([ ], "$dir/IPTC.jpg", 'IPTC:all'); copy([ ], "$dir/IPTC.jpg", 'XMP:Subject<IPTC:Keywords'); copy([ ], "$dir/IPTC.jpg", 'XMP:Description<$IPTC:Keywords'); copy([ ListJoin => '|' ], "$dir/IPTC.jpg", 'XMP:Description<$IPTC:Keywords'); copy([ ListSplit => '\w' ], "$dir/IPTC.jpg", 'XMP:Subject<IPTC:Keywords');
copy([ ], 'none.jpg', 'all'); copy([ ], $dir, 'all'); copy([ ], undef, 'all') if 0; { open my $fh, '<', $src or die; copy([ ], $fh, 'Make', 'FileName'); seek $fh, 0, 0; local $/; my $d = <$fh>; copy([ ], \$d, 'Make', 'FileName', 'FileSize'); }
{   # from another object, and from the object itself
    my $from = Image::ExifTool->new; $from->Options(PrintConv => 0); $from->ExtractInfo($src);
    copy([ ], $from, 'all'); copy([ ], $from, 'Orientation', 'Make'); copy([ ], $from, 'XMP:Orientation<Orientation', 'Artist<$orientation');
    my $et = copy([ ], $src, 'Make'); show('again', $et->SetNewValuesFromFile($src, 'Model')); show('  new', $et->CountNewValues(), tags($et, @check)); show('error', $et->GetValue('Error'), $et->GetValue('Warning'));
    $et->SetNewValue(Artist => 'x'); $et->SaveNewValues(); $et->SetNewValuesFromFile($src, 'Artist<Model'); show('  new', $et->CountNewValues(), tags($et, @check)); $et->RestoreNewValues(); show('  new', $et->CountNewValues(), tags($et, @check));
}
{   # alternate files
    my $et = Image::ExifTool->new;
    run('SetAlternateFile', sub { $et->SetAlternateFile('File1', $nef) }); run('bad', sub { $et->SetAlternateFile('Foo', $nef) }); run('bad', sub { $et->SetAlternateFile('File', $nef) }); run('case', sub { $et->SetAlternateFile('FILE2', "$dir/IPTC.jpg") });
    my $info = $et->ImageInfo($src, 'File1:Make', 'Make', 'File2:Keywords', 'File1:XMP:all', 'File3:Make'); show('info', $info); show('groups', map { $_, $et->GetGroup($_, 8), $et->GetGroup($_, 1) } sort keys %$info);
    show('copy', $et->SetNewValuesFromFile($src, 'File1:Make', 'Artist<File2:By-line', 'Comment<$File1:Model $Make')); show('  new', $et->CountNewValues(), tags($et, @check));
    run('remove', sub { $et->SetAlternateFile('File1', undef) }); show('info', $et->ImageInfo($src, 'File1:Make', 'Make', 'File2:Keywords')); $et->SetAlternateFile('File1', '$filename'); show('info', $et->ImageInfo($src, 'File1:Make', 'Warning'));
}
