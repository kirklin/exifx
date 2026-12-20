use strict; use warnings;
use FindBin; use lib $FindBin::Bin;
use Show;
use Image::ExifTool qw(:Public);
my $et = Image::ExifTool->new;
$et->ExtractInfo("$ENV{IMAGES}/Canon.jpg");
sub n { return join ' ', sort keys %{$_[0]} }
show('IFD1', n($et->GetInfo({ Group1 => 'IFD1' })));
$et->Options(Group0 => 'File');
show('File', n($et->GetInfo())); show('IFD1', n($et->GetInfo({ Group1 => 'IFD1' }))); show('File', n($et->GetInfo()));
show('IFD1 and File', n($et->GetInfo({ Group1 => 'IFD1', Group0 => 'EXIF' })));
show('IFD1', n($et->GetInfo({ Group2 => [ 'Time', '-Camera' ] })));
$et->Options(Group1 => '-System');
show('File', n($et->GetInfo())); show('IFD1', n($et->GetInfo({ Group1 => 'IFD1' }))); show('none', n($et->GetInfo({ Group1 => undef })));
show('new', n($et->ImageInfo("$ENV{IMAGES}/Canon.jpg", { Group1 => 'IFD1' }))); show('new', n($et->ImageInfo("$ENV{IMAGES}/Canon.jpg")));
show('options', map $et->Options($_), qw(Group0 Group1 Group2 Group));
$et->Options(Group1 => undef); show('File', n($et->GetInfo())); $et->Options(Group0 => undef); show('all', n($et->GetInfo()));
