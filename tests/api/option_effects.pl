# What every option does to the information of real files, and all ways to ask for a value
use strict; use warnings;
use FindBin; use lib $FindBin::Bin;
use Show;
use Image::ExifTool qw(:Public);
my $dir = $ENV{IMAGES};
my @tags = qw(FileSize FileType Make ISO ExposureTime ShutterSpeed Orientation DateTimeOriginal CreateDate Subject Keywords Title Description GPSLatitude GPSPosition
    LensID WhiteBalance ThumbnailImage XMP CurrentIPTCDigest UserComment LocationShown Rating Flash FNumber PreviewImage ImageDescription);
sub values_of {
    my ($name, $et, $file, @args) = @_;
    my $info = $et->ImageInfo("$dir/$file", @args);
    delete @$info{grep /^(File(Access|InodeChange|Modify|Create)Date|FilePermissions|Directory|ProcessingTime|Now|NewGUID|NewUUID|FileUserID|FileGroupID|FileDeviceID|FileDeviceNumber|FileInodeNumber|FileHardLinks|FileBlocks?|FileBlockSize|FileBlockCount|MDItem.*|FileAttributes|XAttr.*|BaseName|FilePath|FileSequence)\b/, keys %$info};
    show("$name $file $_", $$info{$_}) foreach sort keys %$info;
}
my %options = (
    Binary => [ 1 ], ByteOrder => [ 'MM' ], ByteUnit => [ 'Binary' ], Charset => [ 'Latin', 'UTF8', 'Cyrillic' ], CharsetEXIF => [ 'Latin', 'UTF8' ], CharsetID3 => [ 'Cyrillic' ],
    CharsetIPTC => [ 'UTF8', 'Latin2' ], CharsetPhotoshop => [ 'Mac' ], CharsetQuickTime => [ 'Latin' ], CharsetRIFF => [ 'Latin' ], Composite => [ 0 ], Compress => [ 1 ], CoordFormat => [ '%.5f', '%d %.2f%s', '%+.3f' ],
    DateFormat => [ '%Y-%m-%d %H.%M', '%s', '%j %f' ], Duplicates => [ 0, 1 ], Escape => [ 'HTML', 'XML' ], Exclude => [ 'Make', [ 'EXIF:all', 'Subject' ], '*:ISO' ], ExtendedXMP => [ 0, 2 ], ExtractEmbedded => [ 1, 2, 3 ], FastScan => [ 1, 2, 3, 4, 5 ],
    Filter => [ 's/a/A/g', '$_ = undef if /^[0-9]/' ], FixBase => [ '', 10 ], GeoMaxIntSecs => [ 5 ], GlobalTimeShift => [ '1:0', '-0:0:1 0' ], Group0 => [ 'EXIF', '-EXIF' ], Group1 => [ [ 'IFD0', 'ExifIFD' ] ], Group2 => [ 'Time', '-Image' ],
    HexTagIDs => [ 1 ], HtmlDumpBase => [ 5 ], IgnoreMinorErrors => [ 1 ], IgnoreGroups => [ 'xmp', 'EXIF,Composite', 'All', 'MakerNotes' ], IgnoreTags => [ 'Make,ISO', 'All' ], ImageHashType => [ 'SHA256' ], KeepUTCTime => [ 1 ], Lang => [ 'de', 'zh_cn' ],
    LargeFileSupport => [ 0 ], LimitLongValues => [ 20, 0 ], ListItem => [ 0, -1, 5 ], ListJoin => [ ' + ', undef, '' ], ListSplit => [ ',' ], MakerNotes => [ 0, 1, 2 ], MDItemTags => [ 0 ], MissingTagValue => [ '-' ], NoMultiExif => [ 1 ], NoPDFList => [ 1 ],
    NoWarning => [ '.' ], Password => [ 'x' ], PrintConv => [ 0 ], QuickTimeHandler => [ 0 ], QuickTimePad => [ 1 ], QuickTimeUTC => [ 0, 1 ], RequestAll => [ 0, 1, 2, 3 ], RequestTags => [ [ 'imagedatahash' ] ], SaveBin => [ 1 ], SaveFormat => [ 1 ], SavePath => [ 1 ],
    ScanForXMP => [ 1 ], Sort => [ 'Tag' ], Sort2 => [ 'Tag' ], StrictDate => [ 1 ], Struct => [ 0, 1, 2 ], StructFormat => [ 'JSON', 'JSONQ' ], SystemTags => [ 0 ], SystemTimeRes => [ 1 ], TimeZone => [ 'UTC', 'EST5EDT' ], Unknown => [ 1, 2 ], UserParam => [ { MyParam => 'x' } ],
    Validate => [ 1 ], WindowsLongPath => [ 1 ], WindowsWideFile => [ 1 ], WriteMode => [ 'w' ], XAttrTags => [ 0 ], XMPAutoConv => [ 0 ], BlockExtract => [ 1, 2 ], NoDups => [ 1 ], Geolocation => [ '51.5,-0.1', '$GPSLatitude,$GPSLongitude' ], GeolocMinPop => [ 100000 ], GeolocFeature => [ 'PPLA' ],
    GeolocMaxDist => [ 1 ], GeolocAltNames => [ 0 ], Compact => [ 'Shorthand' ], TextOut => [ ],
);
my @files = qw(Canon.jpg GPS.jpg XMP.jpg ExifTool.jpg Unknown.jpg QuickTime.mov MP3.mp3 PDF.pdf);
values_of('none', Image::ExifTool->new, $_, @tags) foreach @files;
values_of('none, all tags', Image::ExifTool->new, $_) foreach qw(Canon.jpg PDF.pdf);
foreach my $option (sort keys %options) {
    foreach my $value (@{$options{$option}}) {
        my $et = Image::ExifTool->new;
        $et->Options($option => $value);
        values_of("$option " . Show::text($value), $et, $_, @tags) foreach @files;
        values_of("$option " . Show::text($value) . ' all tags', $et, $_) foreach qw(Canon.jpg PDF.pdf);
    }
}
# ---- GetValue
foreach my $escape (undef, 'HTML', 'XML') {
    my $et = Image::ExifTool->new;
    $et->Options(Escape => $escape, Unknown => 1) if defined $escape;
    foreach my $file (qw(Canon.jpg XMP.jpg GPS.jpg)) {
        $et->ExtractInfo("$dir/$file", { Duplicates => 1, Filter => 's/Canon/<Canon>&/', Struct => 2 });
        foreach my $tag (qw(Make make MAKE IFD0:Make EXIF:Make XMP:Make EXIF:make IFD1:XResolution EXIF:XResolution IFD0:XResolution EXIF:IFD1:XResolution 1IFD1:XResolution ISO MakerNotes:ISO NoSuch NoSuch:Make EXIF:NoSuch),
            'Make (1)', 'XResolution (1)', 'EXIF:XResolution (1)', 'XResolution#', '', 'Subject', 'Flash', 'LocationShown', 'FNumber', 'Aperture', 'ShutterSpeed', 'ThumbnailImage', 'GPSLatitude', 'Lens', 'LensID') {
            foreach my $type (undef, 'Raw', 'ValueConv', 'PrintConv', 'Both', 'Rational', 'Bin') {
                my $n = "GetValue $tag " . (defined $type ? $type : 'default');
                run("$file $n", sub { $et->GetValue($tag, defined $type ? $type : ()) });
            }
        }
    }
}
# ---- an object without a file
{
    run('GetInfo without a file', sub { Image::ExifTool->new->GetInfo('Make') });
    run('GetValue without a file', sub { Image::ExifTool->new->GetValue('Make') });
    run('GetTagList without a file', sub { Image::ExifTool->new->GetTagList() });
    show('GetFoundTags without a file', Image::ExifTool->new->GetFoundTags('Tag'));
}
