use strict; use warnings;
use FindBin; use lib $FindBin::Bin;
use Show;
use Image::ExifTool qw(:Public);
my $dir = $ENV{IMAGES};
my $file = "$dir/Canon.jpg";
my @volatile = map "-$_", qw(FileAccessDate FileInodeChangeDate FileModifyDate FilePermissions Directory);

# ---- ImageInfo, all kinds of arguments
run('ImageInfo file', sub { ImageInfo($file, @volatile) });
run('ImageInfo tags', sub { ImageInfo($file, 'model', 'imagesize', 'exif:*date*', '-ifd1:*', 'nosuchtag') });
run('ImageInfo hash', sub { ImageInfo($file, 'ISO', 'Orientation#', 'Orientation', { PrintConv => 0 }) });
{
    my @list = ('filename', 'imagesize', 'exif:*', '-ifd1:*', 'missing', 'Orientation#');
    my $info = ImageInfo($file, \@list);
    show('list after', @list); show('info', $info);
    @list = qw(filename imagesize missing ISO);
    $info = ImageInfo($file, \@list, { Duplicates => 0, Sort => 'Input' });
    show('list after', @list); show('info', $info);
    @list = qw(ISO exif:all);
    $info = ImageInfo($file, \@list, { Sort => 'Group1', Sort2 => 'Tag' });
    show('list after', @list);
    $info = ImageInfo($file, \@list, { Sort => 'Descr' });
    show('list after', @list);
    $info = ImageInfo($file, [ 'ISO' ], [ 'Make', '-Make' ], 'Model');
    show('two lists', $info);
}
open my $fh, '<', $file or die; binmode $fh;
run('ImageInfo handle', sub { seek $fh, 0, 0; ImageInfo($fh, @volatile) });
run('ImageInfo handle ref', sub { seek $fh, 0, 0; ImageInfo(\*$fh, 'Make', 'FileName', 'FileSize', 'Directory') });
seek $fh, 0, 0;
my $data = do { local $/; <$fh> };
run('ImageInfo memory', sub { ImageInfo(\$data, 'Make', 'FileName', 'FileSize', 'FileType', 'MIMEType') });
run('ImageInfo tag first', sub { ImageInfo('Make', \$data) });
run('ImageInfo handle at position', sub { seek $fh, 20, 0; ImageInfo($fh, 'FileType', 'Error', 'Warning') });
run('ImageInfo thumbnail', sub { my $i = ImageInfo($file, 'thumbnailimage'); my $t = $$i{ThumbnailImage}; (ref $t, ImageInfo($t, 'ImageSize', 'FileType')) });
run('ImageInfo no file', sub { ImageInfo('nosuchfile.jpg') });
run('ImageInfo empty', sub { ImageInfo('') });
run('ImageInfo undef', sub { ImageInfo(undef) });
run('ImageInfo empty data', sub { my $d = ''; ImageInfo(\$d) });
run('ImageInfo short data', sub { my $d = 'abc'; ImageInfo(\$d) });

# ---- the object
my $et = Image::ExifTool->new;
show('new', ref $et);
run('ExtractInfo', sub { $et->ExtractInfo($file) });
run('GetInfo', sub { $et->GetInfo(@volatile) });
run('GetInfo tags', sub { $et->GetInfo('ImageWidth', 'ImageHeight') });
run('GetInfo group', sub { $et->GetInfo({ Group2 => [ 'Author', 'Location' ] }) });
run('GetInfo group 2', sub { $et->GetInfo({ Group0 => '-MakerNotes', Group1 => [ 'IFD0', 'ExifIFD', '-ExifIFD' ] }) });
{
    my @list = ('ISO', 'x', 'exif:all');
    my $info = $et->GetInfo(\@list);
    show('GetInfo list', $info, \@list);
    foreach my $sort (undef, 'Input', 'File', 'Tag', 'Descr', 'Group', 'Group0', 'Group1', 'Group2', 'Group0:1', 'Group1:0:2', 'group1', 'other', '') {
        foreach my $sort2 (undef, 'File', 'Tag', 'Descr', 'x') {
            my $n = (defined $sort ? $sort : 'undef') . ' ' . (defined $sort2 ? $sort2 : 'undef');
            show("GetFoundTags $n", $et->GetFoundTags($sort, $sort2));
            my @tags = $et->GetTagList($info, $sort, $sort2);
            @tags = sort @tags if not $sort or $sort eq 'Input';   # (the order of a hash)
            show("GetTagList $n", @tags);
            show("GetTagList list $n", $et->GetTagList([ 'Orientation', 'ISO', 'Make', 'Model', 'none' ], $sort, $sort2));
        }
    }
    show('GetTagList', $et->GetTagList());
    show('GetTagList 1', sort $et->GetTagList($info));
    show('GetTagList 2', $et->GetTagList([ ]));
    show('GetTagList 3', $et->GetTagList({ }));
}
show('GetRequestedTags', $et->GetRequestedTags());
$et->GetInfo('GPS', 'Common', 'ISO');
show('GetRequestedTags', $et->GetRequestedTags());
$et->GetInfo();
show('GetRequestedTags', $et->GetRequestedTags());
foreach my $tag ('Make', 'make', 'EXIF:Make', 'exif:make', 'Orientation', 'Orientation (1)', 'ThumbnailImage', 'IFD1:XResolution', 'IFD0:XResolution',
    'Canon:LensType', 'CanonFlashMode', 'ExposureTime', 'FNumber', 'none', '', '0', 'Composite:ImageSize', 'all', '*', 'ColorBalance', 'WB_RGGBLevelsAuto', 'x:Make',
    '2Camera:Make', 'ID-271:Make', '7ID-271:make', 'EXIF:IFD0:Make', 'Copy1:Orientation', 'Main:Make', 'Doc1:Make', 'JFIF:XResolution') {
    foreach my $type (undef, 'PrintConv', 'ValueConv', 'Both', 'Raw', 'Bin', 'Rational') {
        run("GetValue $tag " . (defined $type ? $type : 'undef'), sub { $et->GetValue($tag, $type) });
    }
}
foreach my $tag ('Make', 'Orientation (1)', 'LensID', 'LensType', 'ImageSize', 'none', '', 'FileName', 'ExifToolVersion', 'ISO', 'Make (1)') {
    run("GetTagID $tag", sub { $et->GetTagID($tag) });
    run("GetDescription $tag", sub { $et->GetDescription($tag) }) if length $tag;
    run("GetTableName $tag", sub { $et->GetTableName($tag) });
    run("GetTagIndex $tag", sub { $et->GetTagIndex($tag) });
    foreach my $family (undef, -1, 0 .. 9, '0:1', ':3:1:2', '3:1:2', '1:3', '3', '0:1:2:3:4:5:6:7:8', '4:1', '1:4', ':', '', 'abc', '1:', ':1', '7', '1:7', '5:6') {
        run("GetGroup $tag " . (defined $family ? $family : 'undef'), sub { $et->GetGroup($tag, $family) });
    }
}
my $info = $et->GetInfo('ISO', 'Make', 'ImageSize', 'FileName', 'MakerNotes:all');
foreach my $family (undef, 0 .. 8, '3:1', ':3:1', '0:1:2') {
    my $n = defined $family ? $family : 'undef';
    show("GetGroups info $n", $et->GetGroups($info, $family));
    show("GetGroups $n", $et->GetGroups($family));
}
show('GetGroups none', $et->GetGroups());
run('CombineInfo', sub { $et->CombineInfo({ A => 1, 'A (1)' => 2, B => 3 }, { A => 4, 'B (2)' => 5, C => 6 }) });
$et->Options(Duplicates => 0);
run('CombineInfo no duplicates', sub { $et->CombineInfo({ A => 1, B => 3 }, { A => 4, 'B (2)' => 5, C => 6 }) });
$et->Options(Duplicates => 1, Composite => 0);
$et->ExtractInfo($file);
show('without composite', scalar grep /ImageSize/, $et->GetFoundTags());
$et->BuildCompositeTags();
show('composite', $et->GetValue('ImageSize'), $et->GetGroup('ImageSize'));
