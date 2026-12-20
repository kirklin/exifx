use strict; use warnings;
use FindBin; use lib $FindBin::Bin;
use Show;
use Image::ExifTool qw(:Public);
use Digest::MD5 qw(md5_hex);
sub list { my ($name, @l) = @_; @l = sort { lc $a cmp lc $b or $a cmp $b } @l; show($name, scalar(@l), md5_hex(join ',', @l), @l > 60 ? (@l[0..19], @l[-20..-1]) : @l) }
show('GetTagName', map Image::ExifTool::GetTagName($_), 'Make', 'Make (1)', 'Make #', 'a b c', '0');
list('GetShortcuts', Image::ExifTool::GetShortcuts());
foreach my $g (undef, '', 'EXIF', 'exif', 'XMP-dc', 'xmp', 'IPTC', 'Canon', 'Author', 'EXIF:Time', 'foo', 'XMP:Image', 'Composite', 'All', '*', 'IFD0', 'GPS', 'QuickTime', 'Track#', 'Unknown', '1IFD0', 'Main', 'MIE-Camera', '0') {
    my $n = defined $g ? $g : 'undef';
    list("GetAllTags $n", Image::ExifTool::GetAllTags($g)); list("GetWritableTags $n", Image::ExifTool::GetWritableTags($g));
}
list('GetAllTags', Image::ExifTool::GetAllTags()); list('GetWritableTags', Image::ExifTool::GetWritableTags());
my $et = Image::ExifTool->new;
foreach my $f (undef, '', 0 .. 9, -1, 'x', '1:2') {
    my $n = defined $f ? $f : 'undef';
    no warnings;
    list("GetAllGroups $n", Image::ExifTool::GetAllGroups($f)); list("method GetAllGroups $n", $et->GetAllGroups($f));
}
$et->Options(HexTagIDs => 1); list('GetAllGroups hex', $et->GetAllGroups(7)); list('GetAllGroups hex', $et->GetAllGroups(1)); list('GetAllGroups hex', $et->GetAllGroups());
list('GetDeleteGroups', Image::ExifTool::GetDeleteGroups());
list('GetFileType', Image::ExifTool::GetFileType()); list('GetFileType 0', Image::ExifTool::GetFileType(undef, 0)); list('GetFileType 1', Image::ExifTool::GetFileType(undef, 1));
foreach my $f (Image::ExifTool::GetFileType(undef, 0), 'a.jpg', 'JPEG', 'jpeg', 'x/y.Tif', 'DOCX', 'a.docx', '.jpg', 'noext', 'a.b.c', 'PNG (foo)', 'a.png (foo)', 'a.nosuch', '', '0', 'a.', 'JPG_original', 'a.jpg_original', 'TIFF', 'a.3fr', 'image.arw', 'HTML', 'a.htm', 'Win32 EXE', 'a.exe', 'a.dll', 'M2TS', 'a.gz', 'a.tar.gz', 'a.psb', 'x.svg', 'x.txt', 'x.ai', 'a.JP2', 'a b.jpg', "a\nb.jpg", 'DR4', 'EXIF', 'XMP', 'ICC', 'MIE', 'a.exv', 'ICM', 'VRD') {
    show("type $f", scalar(Image::ExifTool::GetFileType($f)), [ Image::ExifTool::GetFileType($f) ], [ Image::ExifTool::GetFileType($f, 0) ], Image::ExifTool::GetFileType($f, 1), [ Image::ExifTool::CanWrite($f) ], [ Image::ExifTool::CanCreate($f) ]);
}
show('undef', Image::ExifTool::CanWrite(undef), Image::ExifTool::CanCreate(undef));
show('OrderedKeys', Image::ExifTool::OrderedKeys({ b => 1, a => 2 }), Image::ExifTool::OrderedKeys({ b => 1, a => 2, _ordered_keys_ => [ 'b', 'a' ] }), Image::ExifTool::OrderedKeys({ }));
# tags that are added at run time
my $file = "$ENV{IMAGES}/Writer.jpg";
show('AddUserDefinedTags', Image::ExifTool::AddUserDefinedTags('Image::ExifTool::Exif::Main', 0xd000 => { Name => 'MyTag', Writable => 'string', WriteGroup => 'IFD0' }, 0x13b => 'ByMe'));
show('AddUserDefinedTags', Image::ExifTool::AddUserDefinedTags('Image::ExifTool::Composite', MyComp => { Name => 'MyComp', Require => { 0 => 'MyTag', 1 => 'ByMe' }, ValueConv => '"$val[0] by $val[1]"', PrintConv => '"<$val>"' }));
show('AddUserDefinedTags', Image::ExifTool::AddUserDefinedTags('Image::ExifTool::None', 1 => 'x'));
show('AddUserDefinedTags', Image::ExifTool::AddUserDefinedTags('Image::ExifTool::XMP::dc', mine => { Name => 'Mine', List => 'Bag' }, GROUPS => { 0 => 'x' }));
show('set', $et->SetNewValue('MyTag', 'abc')); show('set', $et->SetNewValue('ByMe', 'def')); show('set', $et->SetNewValue('Artist', 'ghi')); show('set', $et->SetNewValue('Mine', [ 1, 2 ]));
my $out; show('write', $et->WriteInfo($file, \$out)); show('read', $et->ImageInfo(\$out, 'MyTag', 'ByMe', 'Artist', 'MyComp', 'MyComp#', 'Mine', { Duplicates => 1 }));
list('GetWritableTags', Image::ExifTool::GetWritableTags('XMP-dc'));
