use strict; use warnings;
use FindBin; use lib $FindBin::Bin;
use Show;
use Image::ExifTool qw(:Public);
my $dir = $ENV{IMAGES};
my ($a, $b) = ("$dir/Canon.jpg", "$dir/Nikon.nef");
sub names { my $et = shift; my @t = grep !/^(File|Directory)/, $et->GetFoundTags('File'); return scalar(@t), grep /^(Now|NewGUID|ImageDataHash|FilePath|ProcessingTime|Validate|BaseName|ID3Size|FileDevice|FileInode|FileHardLinks|EXIF|IPTC|XMP|ICC|Trailer|PreviewImage|Warning|Error)/, @t }
# tags that are only generated on request, with ExtractInfo and ImageInfo
foreach my $tag (qw(Now NewGUID ImageDataHash FilePath ProcessingTime Validate BaseName FileInode FileDevice SystemTags XMP EXIF Trailer All File:all System:* -Now)) {
    my $et = Image::ExifTool->new;
    $et->ExtractInfo($a, $tag); show("ExtractInfo $tag", names($et));
    $et->GetInfo($tag); show("GetInfo $tag", map { /^(Now|NewGUID|FilePath|FileInode|ProcessingTime|FileAccessDate|FileDevice)/ ? $_ : "$_=" . Show::text($et->GetValue($_)) } $et->GetFoundTags('File')) unless $tag =~ /^(All|File:all|System)/;
    $et->ExtractInfo($a, $tag); show("ExtractInfo again $tag", names($et));
    $et->ExtractInfo($a); show("ExtractInfo without $tag", names($et));
    $et->ExtractInfo($a); show("ExtractInfo without again $tag", names($et));
    $et->ImageInfo($a, $tag); show("ImageInfo $tag", names($et));
    $et->ExtractInfo($a); show("ExtractInfo after ImageInfo $tag", names($et));
    $et->ImageInfo($a); show("ImageInfo without $tag", names($et));
}
foreach my $o ([ RequestAll => 1 ], [ RequestAll => 2 ], [ RequestAll => 3 ], [ RequestTags => 'Now,FilePath' ], [ RequestTags => 'ImageDataHash' ], [ FastScan => 1 ], [ FastScan => 2 ], [ FastScan => 3 ], [ FastScan => 4 ], [ FastScan => 5 ], [ Validate => 1 ], [ RequestTags => 'Validate' ], [ HtmlDump => 0 ], [ Duplicates => 0 ],
    [ Composite => 0 ], [ Unknown => 1 ], [ Unknown => 2 ], [ Binary => 1 ], [ ExtractEmbedded => 1 ], [ IgnoreTags => 'Make,Model' ], [ IgnoreGroups => 'EXIF' ], [ MakerNotes => 1 ], [ MakerNotes => 2 ], [ Exclude => 'EXIF:all' ], [ PrintConv => 0 ], [ Verbose => 0 ], [ SystemTags => 1 ], [ Struct => 1 ], [ ScanForXMP => 1 ], [ XAttrTags => 1 ], [ ExtractXMP => 1 ]) {
    my $et = Image::ExifTool->new;
    my $n = join '=', @$o;
    unless ($$o[0] eq 'RequestAll') {   # (options are always set before the call in exifx)
        $et->ExtractInfo($a, { @$o }); show("ExtractInfo $n", names($et)); show("option after $n", $et->Options($$o[0]));
        $et->ExtractInfo($b, { @$o }); show("ExtractInfo again $n", names($et));
    }
    $et->ExtractInfo($b); show("ExtractInfo without $n", names($et));
    $et->ImageInfo($b, { @$o }); show("ImageInfo $n", names($et));
    $et->ImageInfo($b); show("ImageInfo without $n", names($et));
    $et->Options(@$o); $et->ExtractInfo($a); show("Options $n", names($et)); $et->ExtractInfo($a); show("Options $n again", names($et)); $et->ImageInfo($a); show("Options ImageInfo $n", names($et));
}
# calls in unusual order
{
    my $et = Image::ExifTool->new;
    run('GetInfo first', sub { $et->GetInfo() }); show('GetFoundTags first', $et->GetFoundTags()); run('GetValue first', sub { $et->GetValue('Make') }); show('GetTagList first', $et->GetTagList());
    run('ExtractInfo without file', sub { $et->ExtractInfo() }); show('error', $et->GetValue('Error'));
    run('ExtractInfo', sub { $et->ExtractInfo($a) });  show('make', $et->GetValue('Make'), $et->GetValue('FileName'));
    
    $et->ExtractInfo($a, 'Make', '-ISO'); show('GetInfo undef', $et->GetInfo(undef)); my @t = $et->GetFoundTags(); show('found', @t); show('GetInfo', scalar keys %{$et->GetInfo()});
    show('GetInfo undef', scalar keys %{$et->GetInfo(undef)});
    $et->GetInfo('ISO', 'Make', { PrintConv => 0, Group0 => 'EXIF' }); show('found', $et->GetFoundTags()); show('requested', $et->GetRequestedTags()); show('options', $et->Options('PrintConv'), $et->Options('Group0'));
    $et->Options(Group0 => 'File'); show('group', scalar keys %{$et->GetInfo()}); show('group', $et->GetInfo({ Group1 => 'IFD1' })); show('group', scalar keys %{$et->GetInfo()});
}
