use strict; use warnings;
use FindBin; use lib $FindBin::Bin;
use Show;
use File::Copy;
use Image::ExifTool qw(:Public);
my $dir = $ENV{IMAGES};
sub contents { my $f = shift; open my $fh, '<', $f or return "no file $f"; binmode $fh; local $/; my $d = <$fh>; require Digest::MD5; return length($d) . ' ' . Digest::MD5::md5_hex($d) }
sub messages { my $et = shift; return map $et->GetValue($_), qw(Error Warning) }

# ---- SetNewValue: all options, and what it returns
sub set {
    my @args = @_;
    my $n = join ' ', map Show::text($_), @args;
    my $et = Image::ExifTool->new;
    run("SetNewValue $n", sub { $et->SetNewValue(@args) });
    show('  new', map { my $t = $_; map "$t=" . Show::text($_), $et->GetNewValue($t) } qw(Artist Keywords Subject ISO Orientation DateTimeOriginal Comment));
    show('  count', $et->CountNewValues());
}
set('Artist', 'me'); set('Artist'); set('Artist', undef); set('Artist', ''); set('nothing', 1); set('Artist', \ 'ref'); set('Keywords', [ 'a', 'b' ]);
set('Keywords', [ 'a', 'b' ], AddValue => 1); set('Keywords', 'a', DelValue => 1); set('Keywords', 'a', AddValue => 2); set('Keywords', 'a', Replace => 1);
set('Keywords', [ ]); set('Keywords', undef, Replace => 2);
set('ISO', 'abc'); set('ISO', 100, Type => 'ValueConv'); set('Orientation', 'Rotate 180'); set('Orientation', 3); set('Orientation', 3, Type => 'ValueConv'); set('Orientation#', 3);
set('Orientation', 'x'); set('Orientation', "\0\3", Type => 'Raw'); set('EXIF:Orientation', 'Rotate 90 CW', Group => 'XMP'); set('Artist', 'a', Group => 'IFD0'); set('Artist', 'a', Group => 'foo');
set('XMP-dc:all'); set('XMP-dc:*'); set('all'); set('*'); set('EXIF:all', 1); set('IFD1:all'); set('foo:all'); set('Canon:all'); set('IPTC:all', undef, EditGroup => 1);
set('FileName', 'x'); set('FileName', 'x', Protected => 1); set('FileModifyDate', '2020:01:01 00:00:00'); set('FileModifyDate', '2020:01:01 00:00:00', Protected => 1); set('PreviewImage', 'x', Protected => 2);
set('JpgFromRaw', 'x'); set('Directory', 'y', Protected => 1);
set('DateTimeOriginal', '1:0', Shift => 1); set('DateTimeOriginal', '1:0', Shift => -1); set('DateTimeOriginal', '1:0', Shift => 0); set('DateTimeOriginal', '1:0', Shift => undef); set('ISO', 2, Shift => 1); set('Artist', '1', Shift => 1); set('DateTimeOriginal', 'x', Shift => 1);
set('DateTimeOriginal', '1:0', AddValue => 1); set('DateTimeOriginal', '1:0', DelValue => 1); set('DateTimeOriginal', '1:0', Shift => 0, AddValue => 1);
set('Subject', 'x', EditOnly => 1); set('Artist', 'x', NoShortcut => 1); set('Common', 'x'); set('Common', 'x', NoShortcut => 1); set('AllDates', '2020:01:01 00:00:00'); set('AllDates', '2020:01:01 00:00:00', NoShortcut => 1);
set('RegionInfo', '{RegionList=[{Name=x}]}'); set('RegionInfo', { RegionList => [ { Name => 'x' } ] }); set('RegionName', 'x'); set('RegionName', 'x', NoFlat => 1); set('RegionInfo', '{Foo=1}'); set('RegionInfo', 'x');
set('Artist', 'x', ProtectSaved => 1); set('IFD0:Artist', 'x'); set('EXIF:IFD0:Artist', 'x'); set('1IFD0:Artist', 'x'); set('ID-315:Artist', 'x'); set('Copy1:Artist', 'x'); set('Doc1:Artist', 'x'); set('Main:Artist', 'x');
set('File1:Artist', 'x'); set('IFD9:Artist', 'x'); set('GPS:Artist', 'x'); set('Artist-de', 'x'); set('Title-de', 'x'); set('XMP:Title-x-default', 'x'); set('Title-', 'x'); set('Comment', "\xff"); set('XMP:Title', "\xff\xfe");
set('Creator', 'a, b'); set('Lens*', 'x'); set('?rtist', 'x'); set('Comp*:Artist', 'x'); set('GPSPosition', '1 2'); set('GPSLatitude', '1 2 3 N'); set('GPSLatitude', 91); set('ImageSize', '1x1'); set('ThumbnailImage', 'x'); set('MakerNotes', 'x');
set('Artist', 'x', Foo => 1) if 0;
{
    my $et = Image::ExifTool->new;
    my ($n, $e) = $et->SetNewValue('Artist', 'x'); show('list', $n, $e);
    $n = $et->SetNewValue('Artist', 'x'); show('scalar', $n);
    $et->SetNewValue('IPTC:Keywords', 'a'); $et->SetNewValue('Keywords', 'b'); $et->SetNewValue('Keywords', 'c', Replace => 1);
    show('Keywords', $et->GetNewValue('Keywords')); show('scalar', scalar $et->GetNewValue('Keywords'));
    $et->SetNewValue('ISO', 5, EditGroup => 1);
    run('CountNewValues', sub { $et->CountNewValues() });
    run('SaveNewValues', sub { $et->SaveNewValues() });
    $et->SetNewValue('Artist', 'y'); $et->SetNewValue('Model', 'z'); $et->SetNewValue('IPTC:all');
    show('new', $et->GetNewValue('Artist'), $et->GetNewValue('Model'), $et->GetNewValue('Keywords')); run('CountNewValues', sub { $et->CountNewValues() });
    run('RestoreNewValues', sub { $et->RestoreNewValues(); 1 });
    show('new', $et->GetNewValue('Artist'), $et->GetNewValue('Model'), $et->GetNewValue('Keywords')); run('CountNewValues', sub { $et->CountNewValues() });
    $et->SetNewValue('Artist', 'z', ProtectSaved => 1); $et->SetNewValue('Artist', 'z', ProtectSaved => 2); show('new', $et->GetNewValue('Artist'));
    $et->SetNewValue('Artist', undef, Replace => 2); show('new', $et->GetNewValue('Artist')); $et->RestoreNewValues(); show('new', $et->GetNewValue('Artist'));
    run('SetNewValue', sub { $et->SetNewValue() }); run('CountNewValues', sub { $et->CountNewValues() });
    $et->SetNewValue('FileName', 'x', Protected => 1); run('CountNewValues', sub { $et->CountNewValues() });
    $et->SetNewValue('Artist', 'x', Protected => 1); $et->SetNewValue('Geotag', 'x'); run('CountNewValues', sub { $et->CountNewValues() });
}
foreach my $groups ([ ], [ 'XMP' ], [ 'IPTC', 'exif', 'Foo' ], [ 'IFD1' ], [ 'XMP-photoshop' ], [ 'GPS', 'XMP' ]) {
    my $et = Image::ExifTool->new;
    run('SetNewGroups', sub { $et->SetNewGroups(@$groups); $et->GetNewGroups() });
    foreach my $tag (qw(City Artist Keywords Orientation DateTimeOriginal Description XMP:City)) {
        show($tag, $et->SetNewValue($tag, '1'), $et->GetNewValue($tag));
    }
    copy("$dir/Writer.jpg", 'groups.jpg'); show('write', $et->WriteInfo('groups.jpg'), messages($et), contents('groups.jpg'));
}

# ---- WriteInfo: all kinds of sources and destinations
my $et = Image::ExifTool->new;
$et->Options(FixBase => 0);
$et->SetNewValue(Artist => 'me'); $et->SetNewValue('XMP:Title' => 'title');
copy("$dir/Writer.jpg", 'a.jpg');
unlink 'b.jpg', 'c.jpg';
show('file', $et->WriteInfo('a.jpg', 'b.jpg'), messages($et), contents('b.jpg'));
show('exists', $et->WriteInfo('a.jpg', 'b.jpg'), messages($et));
show('in place', $et->WriteInfo('a.jpg'), messages($et), contents('a.jpg'));
show('again', $et->WriteInfo('a.jpg'), messages($et), contents('a.jpg'));
{
    open my $in, '<', "$dir/Writer.jpg" or die; binmode $in; my $data = do { local $/; <$in> }; seek $in, 0, 0;
    my $out;
    show('memory', $et->WriteInfo(\$data, \$out), messages($et), length $out, length $data);
    show('memory in place', $et->WriteInfo(\$data), messages($et), length $data);
    show('memory again', $et->WriteInfo(\$data), messages($et), length $data);
    show('handle to memory', $et->WriteInfo($in, \$out), messages($et), length $out);
    seek $in, 0, 0; show('handle to file', $et->WriteInfo($in, 'c.jpg'), messages($et), contents('c.jpg'));
    seek $in, 0, 0; open my $fh, '>', 'd.jpg' or die; binmode $fh; print $fh ''; show('handle to handle', $et->WriteInfo($in, $fh), messages($et)); close $fh; show('d', contents('d.jpg'));
    open $fh, '+<', 'a.jpg' or die; binmode $fh; $et->SetNewValue(Artist => 'someone else'); show('handle in place', $et->WriteInfo($fh), messages($et)); close $fh; show('a', contents('a.jpg'));
    $data = 'abc'; show('bad data', $et->WriteInfo(\$data, \$out), messages($et), $out);
    show('no file', $et->WriteInfo('none.jpg', 'e.jpg'), messages($et), contents('e.jpg'));
    show('no file 2', $et->WriteInfo('none.jpg'), messages($et));
    show('new xmp', $et->WriteInfo(undef, 'new.xmp'), messages($et), contents('new.xmp'));
    show('new xmp again', $et->WriteInfo(undef, 'new.xmp'), messages($et));
    show('new mie', $et->WriteInfo('', 'new.mie'), messages($et), contents('new.mie'));
    show('new jpg', $et->WriteInfo(undef, 'new.jpg'), messages($et), contents('new.jpg'));
    show('new exif', $et->WriteInfo(undef, \$out, 'EXIF'), messages($et), length $out);
    show('new xmp memory', $et->WriteInfo(undef, \$out, 'XMP'), messages($et), length $out);
    show('new without type', $et->WriteInfo(undef, \$out), messages($et), $out);
    show('new unknown', $et->WriteInfo(undef, \$out, 'FOO'), messages($et), $out);
    show('new nothing', $et->WriteInfo(undef, undef, 'XMP'), messages($et));
    show('other type', $et->WriteInfo("$dir/Writer.jpg", 'x.png', 'PNG'), messages($et), contents('x.png'));
    show('exv', $et->WriteInfo("$dir/Writer.jpg", 'x.exv'), messages($et), contents('x.exv'));
    show('exv type', $et->WriteInfo("$dir/Writer.jpg", \$out, 'EXV'), messages($et), length $out);
    show('to xmp', $et->WriteInfo("$dir/Writer.jpg", 'x.xmp'), messages($et), contents('x.xmp'));
    show('to xmp memory', $et->WriteInfo("$dir/Writer.jpg", \$out, 'XMP'), messages($et), length $out);
    show('to icc', $et->WriteInfo("$dir/Writer.jpg", 'x.icc'), messages($et), contents('x.icc'));
    show('directory', $et->WriteInfo('.'), messages($et));
    show('to directory', $et->WriteInfo("$dir/Writer.jpg", '.'), messages($et));
    show('unsupported', $et->WriteInfo("$dir/Real.rm", \$out), messages($et), $out);
    show('unsupported 2', $et->WriteInfo("$dir/ZIP.zip", 'x.zip'), messages($et));
}
# ---- FileModifyDate, FileName and similar
sub fresh { copy("$dir/Writer.jpg", $_[0]) or die; utime 1e9, 1e9, $_[0]; chmod 0644, $_[0] }
fresh('t.jpg'); mkdir 'sub'; unlink 'n.jpg', 'sub/n.jpg', 'h.jpg', 's.jpg', glob('sub/*'), 'other/deep/t.jpg';
$et->SetNewValue(); $et->SetNewValue('FileModifyDate', '2010:01:02 03:04:05', Protected => 1);
show('SetFileModifyDate', $et->SetFileModifyDate('t.jpg'), (stat 't.jpg')[9]); show('none', $et->SetFileModifyDate('none.jpg'), messages($et));
$et->SetNewValue('FileModifyDate', '1:0:0', Shift => 1, Protected => 1); show('shift', $et->GetNewValue('FileModifyDate'));
$et->SetNewValue(); $et->SetNewValue('FileModifyDate', '1:0:0', Shift => 1, Protected => 1);
show('shift', $et->SetFileModifyDate('t.jpg'), (stat 't.jpg')[9]); show('shift unix', $et->SetFileModifyDate('t.jpg', 1.2e9, undef, 1), (stat 't.jpg')[9]); show('create', $et->SetFileModifyDate('t.jpg', undef, 'FileCreateDate'));
my $days = (time() - 1.1e9) / 86400; show('shift days', $et->SetFileModifyDate('t.jpg', $days), abs((stat 't.jpg')[9] - 1.1e9 - 3600) < 5);
$et->SetNewValue(); show('nothing', $et->SetFileModifyDate('t.jpg'), $et->SetFileName('t.jpg'), $et->SetSystemTags('t.jpg'));
foreach my $a ([ 't.jpg', 'n.jpg' ], [ 'n.jpg', 'sub/' ], [ 'n.jpg', 'n.jpg' ], [ 'n.jpg', 'sub/n.jpg', 'HardLink' ], [ 'n.jpg', 'sub/n.jpg', 'HardLink' ], [ 'n.jpg', 's.jpg', 'SymLink' ], [ 'n.jpg', 'sub/s.jpg', 'SymLink' ],
    [ 'n.jpg', 'x.jpg', 'Test' ], [ 'n.jpg', 'sub/n.jpg', 'Test' ], [ 'n.jpg', 'sub/n.jpg', 'Test', 0 ], [ 'n.jpg', 'sub/n.jpg', 'Test', 1 ], [ 'n.jpg', '' ], [ 'n.jpg', 'other/deep/t.jpg' ], [ 'none.jpg', 'y.jpg' ], [ 'n.jpg', 'a.jpg' ], [ 'none.jpg', 'l.jpg', 'Link' ], [ 'none.jpg', 'l.jpg', 'Foo' ],
    [ 'other/deep/t.jpg', "nu\0ll.jpg" ]) {
    my $e = Image::ExifTool->new;
    my $out = '';
    my $n = join ' ', map Show::text($_), @$a;
    show("SetFileName $n", $e->SetFileName(@$a), messages($e), -e $$a[1] || $$a[1] =~ /\0/ ? 1 : 0);
}
foreach my $a ([ FileName => 'm.jpg' ], [ FileName => 'sub/m.jpg' ], [ Directory => 'sub' ], [ HardLink => 'hl.jpg' ], [ SymLink => 'sl.jpg' ], [ TestName => 'tn.jpg' ], [ FilePermissions => 'rwx------' ], [ FilePermissions => '755' ], [ FileUserID => 'nobody' ], [ FileGroupID => 'x' ]) {
    unlink 'm.jpg', 'sub/m.jpg', 'sub/f.jpg', 'hl.jpg', 'sl.jpg'; fresh('f.jpg');
    my $e = Image::ExifTool->new;
    show("set @$a", $e->SetNewValue(@$a, Protected => 1));
    show('  name', $e->SetFileName('f.jpg'), messages($e)); fresh('f.jpg');
    show('  hard', $e->SetFileName('f.jpg', undef, 'HardLink'), messages($e)); show('  sym', $e->SetFileName('f.jpg', undef, 'SymLink'), messages($e)); show('  test', $e->SetFileName('f.jpg', undef, 'Test'), messages($e));
    show('  system', $e->SetSystemTags('f.jpg'), messages($e), sprintf('%o', (stat 'f.jpg')[2]));
    unlink 'm.jpg', 'sub/m.jpg', 'sub/f.jpg', 'hl.jpg', 'sl.jpg'; fresh('f.jpg');
    show('  WriteInfo', $e->WriteInfo('f.jpg'), messages($e), join ' ', sort(glob('*.jpg'), glob('sub/*')));
}
