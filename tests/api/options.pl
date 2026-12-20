use strict; use warnings;
use FindBin; use lib $FindBin::Bin;
use Show;
use Image::ExifTool qw(:Public);
my $dir = $ENV{IMAGES};
my $file = "$dir/Canon.jpg";
my %deprecated = map { $_ => 1 } qw(List ListSep XMPShorthand IPTCCharset EncodeHangs), 'Group#';
my @names = map $$_[0], grep { not $deprecated{$$_[0]} } @{Image::ExifTool::AvailableOptions()};
# (exifx has no name for the default output)
show('AvailableOptions', map { $$_[0] eq 'TextOut' ? $$_[2] : $_ } grep { not $deprecated{$$_[0]} } @{Image::ExifTool::AvailableOptions()});
{
    my $et = Image::ExifTool->new;
    show("default $_", ref $et->Options($_) eq 'GLOB' ? 'GLOB' : $et->Options($_)) foreach grep { $_ ne 'TextOut' } @names;
}
# every option with all kinds of values, one after the other
my @values = (undef, '', 0, 1, 2, -1, 'x', 'HTML', 'XML', 'html', 'SI', 'Binary', 'binary', 'none', 'All', 'Latin', 'UTF8', 'utf-8', 'cp1252', 'de', 'en',
    'zh_cn', 'xx', 'Shorthand', 'NoPadding,NoIndent', 'Shorthand,NoDesc,OneDesc,Shorthandz', 'ISO,Make', [ 'ISO', 'Make' ], { a => 1, B => 2 }, '3:1', "\n", '%Y-%m', '-1.5', '1e3', 'EXIF:ISO', '-x', '+x',
    '2.5', '0x10', '1 2', 'File1', 'exiftool', [ ], { }, 'EUC-JP', 'ShiftJIS,EUC', 'ImageDescription', 'exif', '%s;', '1,2,3');
foreach my $name (@names, 'Group0', 'Group1', 'Group', 'Group3:1', 'BlockExtract', 'NoDups', 'Unheardof', 'duplicates', 'exclude', 'CHARSET', '', 'charsetexif', 'CharsetFoo', 'group1', 'Group9') {
    next if $name eq 'TextOut';
    foreach my $original (@values) {
        # (a list or hash would be shared by all calls)
        my $value = ref $original eq 'HASH' ? { %$original } : ref $original eq 'ARRAY' ? [ @$original ] : $original;
        next if ref $value and $name eq 'ByteUnit' or ref $value eq 'HASH' and lc $name eq 'exclude';
        my $et = Image::ExifTool->new;
        my $n = Show::text($value);
        run("Options $name $n", sub { $et->Options($name => $value) });
        run("Options $name now", sub { $et->Options($name) });
        $et->Options($name => 1);
        $value = { %$original } if ref $original eq 'HASH';
        run("Options $name again $n", sub { $et->Options($name => $value) });
        run("Options $name now", sub { $et->Options($name) });
    }
}
{
    my $et = Image::ExifTool->new;
    run('several', sub { $et->Options(Duplicates => 0, Binary => 1, Sort => 'Tag') });
    run('several', sub { $et->Options(Duplicates => 5, 'Binary') });
    run('several', sub { map $et->Options($_), qw(Duplicates Binary Sort) });
    run('several 2', sub { $et->Options('Exclude' => 'ISO', 'Exclude' => [ 'Make', 'Model' ], 'Exclude') });
    run('ClearOptions', sub { $et->ClearOptions(); map $et->Options($_), qw(Duplicates Binary Sort Exclude) });
}
