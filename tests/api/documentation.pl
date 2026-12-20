# The examples in the documentation of the library (lib/Image/ExifTool.pod)
use strict; use warnings;
use FindBin; use lib $FindBin::Bin;
use Show;
use File::Copy;
use Image::ExifTool qw(:Public);
my $dir = $ENV{IMAGES};
my ($file, $srcfile) = ("$dir/IPTC.jpg", "$dir/Writer.jpg");
sub without { my $info = shift; delete $$info{$_} foreach grep /^File(Access|Inode|Modify|Perm)/, keys %$info; return $info }

# ImageInfo
{
    my $info = ImageInfo($file); show('ImageInfo', without($info));
    my $exifTool = Image::ExifTool->new;
    my %options = (PrintConv => 0);
    my @tagList = ('filename', 'imagesize', 'xmp:creator', 'exif:*', '-ifd1:*');
    $info = $exifTool->ImageInfo($file, 'CreateDate'); show('CreateDate', $info);
    $info = $exifTool->ImageInfo($file, \@tagList, \%options); show('list', $info, \@tagList);
    foreach (sort keys %$info) { show($_, ref $$info{$_} eq 'SCALAR' ? 'binary' : $$info{$_}) }
    $exifTool->Options(Unknown => 1); $info = $exifTool->ImageInfo("$dir/Canon.jpg");
    my $group = '';
    foreach my $tag ($exifTool->GetFoundTags('Group0')) {
        if ($group ne $exifTool->GetGroup($tag)) { $group = $exifTool->GetGroup($tag); show("---- $group ----") }
        my $val = $info->{$tag};
        if (ref $val eq 'SCALAR') { $val = $$val =~ /^Binary data/ ? "($$val)" : '(Binary data ' . length($$val) . ' bytes)' }
        show($exifTool->GetDescription($tag), $val) unless $tag =~ /^File.*(Date|Perm)/;
    }
}
# Options
{
    my $exifTool = Image::ExifTool->new;
    my $n = sub { return scalar keys %{$exifTool->ImageInfo("$dir/Canon.jpg")} };
    $exifTool->Options(Exclude => 'OwnerName'); show('Exclude', $n->()); $exifTool->Options(Group0 => [ 'EXIF', 'MakerNotes' ]); show('Group0', $n->());
    $exifTool->Options(Group1 => '-IFD1'); show('Group1', $n->()); $exifTool->Options(Sort => 'Group2', Unknown => 1); show('Sort', $n->(), $exifTool->GetFoundTags());
    $exifTool->Options(DateFormat => undef); my $oldSetting = $exifTool->Options(Duplicates => 0); show('Duplicates', $oldSetting, $n->()); my $isVerbose = $exifTool->Options('Verbose'); show('Verbose', $isVerbose);
    $exifTool->Options(UserParam => 'MyParam=some value'); show('UserParam', $exifTool->Options('UserParam'), $exifTool->ImageInfo("$dir/Canon.jpg", 'MyParam'), $exifTool->GetValue('MyParam'));
    $exifTool->ClearOptions(); show('ClearOptions', $n->(), $exifTool->Options('Unknown'));
}
# ExtractInfo, GetInfo, lists of tags, values and groups
{
    my $exifTool = Image::ExifTool->new;
    my $success = $exifTool->ExtractInfo("$dir/Canon.jpg", { Unknown => 1 }); show('success', $success);
    my $info = $exifTool->GetInfo('ImageWidth', 'ImageHeight'); show('size', $info);
    $info = $exifTool->GetInfo({ Group2 => [ 'Author', 'Location' ] }); show('author', $info);
    $info = $exifTool->GetInfo('Group0:all'); show('none', $info); $info = without($exifTool->GetInfo());
    my @tags = $exifTool->GetTagList($info, 'Group0'); show('tags', @tags); @tags = $exifTool->GetFoundTags('File'); show('found', @tags); @tags = $exifTool->GetRequestedTags(); show('requested', @tags);
    foreach my $type (qw(PrintConv ValueConv Both Raw Rational Bin)) { my @v = $exifTool->GetValue('ExposureTime', $type); show($type, @v) }
    my $binary = $exifTool->GetValue('ThumbnailImage'); show('binary', ref $binary);
    $exifTool->Options(SaveBin => 1, SaveFormat => 1); $exifTool->ExtractInfo("$dir/Canon.jpg");
    foreach my $t (qw(ExposureTime Make FNumber LensType ISO SelfTimer Aperture)) { show("saved $t", $exifTool->GetValue($t, 'Bin'), $exifTool->GetValue($t, 'Rational'), $exifTool->GetValue($t, 'Raw'), $exifTool->GetGroup($t, 6), $exifTool->GetGroup($t)) }
    foreach my $t ('Make', 'ISO (1)', 'Orientation', 'ImageSize') { show("groups $t", [ $exifTool->GetGroup($t) ], scalar $exifTool->GetGroup($t), $exifTool->GetGroup($t, 1), $exifTool->GetGroup($t, ':3:1'), $exifTool->GetGroup($t, '3:1'), $exifTool->GetTagID($t), $exifTool->GetDescription($t)) }
    show('groups', $exifTool->GetGroups($info, 2)); show('groups', $exifTool->GetGroups('3:1')); show('groups', $exifTool->GetGroups());
    $exifTool->ExtractInfo($file); my @keywords = $exifTool->GetValue('Keywords', 'ValueConv'); show('keywords', @keywords); my $keywords = $exifTool->GetValue('Keywords', 'ValueConv'); show('keywords', $keywords); show('print', scalar $exifTool->GetValue('Keywords'), [ $exifTool->GetValue('Keywords') ]);
    $exifTool->Options(ListJoin => undef); show('no join', scalar $exifTool->GetValue('Keywords')); $exifTool->Options(ListJoin => ' / '); show('join', scalar $exifTool->GetValue('Keywords')); $exifTool->Options(ListItem => 1); show('item', scalar $exifTool->GetValue('Keywords'), scalar $exifTool->GetValue('Keywords', 'ValueConv')); $exifTool->Options(ListItem => -1); show('item', scalar $exifTool->GetValue('Keywords')); $exifTool->Options(ListItem => 9); show('item', scalar $exifTool->GetValue('Keywords'));
}
# SetNewValue and the functions for writing
sub result {
    my ($name, $code) = @_;
    my $exifTool = Image::ExifTool->new;
    my @r = $code->($exifTool);
    unlink 'out.jpg'; my $n = $exifTool->WriteInfo($srcfile, 'out.jpg');
    my $info = without(Image::ExifTool->new->ImageInfo('out.jpg')); delete $$info{Directory};
    show($name, \@r, $n, map($exifTool->GetValue($_), qw(Error Warning)), $info);
}
result('delete a tag', sub { $_[0]->SetNewValue('Artist') }); result('reset', sub { $_[0]->SetNewValue('Artist'); $_[0]->SetNewValue() });
result('delete from a list', sub { $_[0]->SetNewValue('Keywords', 'x', DelValue => 1) }); result('list', sub { $_[0]->SetNewValue(Keywords => 'word1'), $_[0]->SetNewValue(Keywords => 'word2') }); result('list 2', sub { $_[0]->SetNewValue(Keywords => [ 'word1', 'word2' ]) }); result('add', sub { $_[0]->SetNewValue(Keywords => 'word', AddValue => 1) });
result('conditional', sub { $_[0]->SetNewValue(Description => '', DelValue => 1), $_[0]->SetNewValue(Description => 'old value', DelValue => 1), $_[0]->SetNewValue(Description => 'new value') });
result('group', sub { $_[0]->SetNewValue(Headline => 'h', Group => 'XMP') }); result('group 2', sub { $_[0]->SetNewValue('XMP:Headline' => 'h') }); result('shift', sub { $_[0]->SetNewValue(DateTimeOriginal => '2:30', Shift => -1) }); result('type', sub { $_[0]->SetNewValue(Orientation => 6, Type => 'ValueConv') }); result('type 2', sub { $_[0]->SetNewValue('Orientation#' => 6) });
result('delete all', sub { $_[0]->SetNewValue('*') }); result('all but EXIF', sub { $_[0]->SetNewValue('*'), $_[0]->SetNewValue('EXIF:*', undef, Replace => 2) });
result('structure', sub { $_[0]->SetNewValue('XMP:Flash' => { mode => 'on', fired => 'true', return => 'not' }) }); result('structure 2', sub { $_[0]->SetNewValue('XMP:Flash' => '{mode=on,fired=true,return=not}') });
result('values', sub { my $e = shift; $e->SetNewValue(Keywords => 'a'); $e->SetNewValue(Keywords => 'b'); my $rawVal = $e->GetNewValue('Keywords'); my @rawVals = $e->GetNewValue('Keywords'); ($rawVal, \@rawVals, $e->CountNewValues()) });
foreach my $a ([ ], [ '*:*' ], [ 'ISO', 'Make' ], [ 'XMP-dc:Subject<IPTC:Keywords' ], [ 'XMP-dc:Subject+<IPTC:Keywords' ], [ 'Comment<ISO=$ISO Aperture=$aperture Exposure=$shutterSpeed' ], [ { Replace => 0 }, 'keywords<xmp:subject', 'keywords<filename' ], [ '*:*<EXIF:*' ], [ 'gps*' ], [ 'title<${model; tr(/\\\\?*:|"><)(_) }.jpg' ]) {
    foreach my $from ("$dir/Canon.jpg", $file) { result(join(' ', 'copy', map Show::text($_), @$a), sub { without($_[0]->SetNewValuesFromFile($from, @$a)) }) }
}
{
    my $exifTool = Image::ExifTool->new;
    $exifTool->SetNewValue(Artist => 'me'); $exifTool->SaveNewValues(); $exifTool->SetNewValue(ISO => 100); show('write', $exifTool->WriteInfo($srcfile, 'dst1.jpg')); $exifTool->RestoreNewValues(); show('write', $exifTool->WriteInfo($srcfile, 'dst2.jpg'));
    show('dst', map(ImageInfo($_, 'ISO', 'Artist'), 'dst1.jpg', 'dst2.jpg'));
    $exifTool->SetAlternateFile(File1 => $file); show('alternate', $exifTool->ImageInfo("$dir/Canon.jpg", 'File1:Keywords', 'Make'));
    $exifTool->SetNewValue(FileModifyDate => '2000:01:02 03:04:05-05:00', Protected => 1); show('date', $exifTool->SetFileModifyDate('dst1.jpg'), (stat 'dst1.jpg')[9]);
    show('name', $exifTool->SetFileName('dst1.jpg', 'dst3.jpg'), -e 'dst3.jpg'); $exifTool->SetNewGroups('XMP', 'EXIF', 'IPTC'); show('groups', $exifTool->GetNewGroups()); $exifTool->SetNewGroups(); show('groups', $exifTool->GetNewGroups());
}
# functions
show('options', map $$_[0], grep { $$_[0] !~ /^(List|ListSep|XMPShorthand|IPTCCharset|EncodeHangs)$/ } @{Image::ExifTool::AvailableOptions()});
show('types', Image::ExifTool::GetFileType($file), Image::ExifTool::GetFileType($file, 1), Image::ExifTool::CanWrite($file), Image::ExifTool::CanCreate($file));
my %tags = (TestID1 => { Name => 'TestName1' }, TestID2 => { Name => 'TestName2' });
show('AddUserDefinedTags', Image::ExifTool::AddUserDefinedTags('Image::ExifTool::PDF::Info', %tags));
show('writable', grep /^TestName/, Image::ExifTool::GetWritableTags('PDF'));
{
    my $exifTool = Image::ExifTool->new; copy("$dir/PDF.pdf", 'a.pdf'); show('set', $exifTool->SetNewValue(TestName1 => 'x')); show('write', $exifTool->WriteInfo('a.pdf')); show('read', $exifTool->ImageInfo('a.pdf', 'TestName1'));
    $exifTool->Options(Struct => 1); my $info = $exifTool->ImageInfo("$dir/XMP5.xmp"); foreach my $t (sort keys %$info) { show("keys $t", Image::ExifTool::OrderedKeys($$info{$t})) if ref $$info{$t} eq 'HASH' }
}
