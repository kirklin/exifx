# SPDX-License-Identifier: GPL-3.0-or-later
#
# Tests for every kind of change in every type of file that ExifTool can write.

package Types;

use strict;
use warnings;
use Gen;

# Files that get all changes. The first ones of a type have little metadata, so that everything
# must be created, and the others have as much as possible.
my @main = (
    # JPEG
    qw(
        images/Writer.jpg src/exif.jpg src/rich.jpg src/trailers.jpg images/ExifTool.jpg images/Canon.jpg
        images/Nikon.jpg images/Casio.jpg images/Pentax.jpg images/Olympus.jpg images/Sony.jpg src/two.mpo),
    # TIFF and raw images
    qw(
        src/min.tif src/exif-mm.tif src/rich.tif src/pages.tif src/subifd.tif src/sony.tif images/ExifTool.tif
        images/GeoTiff.tif images/DNG.dng images/CanonRaw.cr2 images/Nikon.nef images/Panasonic.rw2
        images/PhaseOne.iiq src/min.hdp src/raw.orf images/CanonRaw.crw images/FujiFilm.raf images/Minolta.mrw
        images/Sigma.x3f images/SigmaDP2.x3f images/KyoceraRaw.raw),
    # other images
    qw(
        src/min.png src/text.png src/rich.png images/PNG.png src/rich.mng src/rich.jng src/min.gif src/87a.gif
        src/rich.gif images/GIF.gif src/lossy.webp src/lossless.webp src/rich.webp images/RIFF.webp
        images/Jpeg2000.jp2 src/rich.jp2 images/JXL.jxl src/min.jxl src/rich.jxl images/FLIF.flif src/rich.flif
        images/PPM.ppm src/min.pgm src/min.pbm src/rich.ppm src/min.psd src/rich.psd src/min.psb
        images/Photoshop.psd),
    # videos and related
    qw(
        src/min.mov src/min.mp4 src/free.mp4 src/min.m4a src/rich.mov src/rich.mp4 src/rich.m4a images/QuickTime.mov
        images/QuickTime.m4a images/QuickTime.heic src/rich.heic images/QuickTime.avif images/Mini.avif),
    # documents
    qw(
        src/min.pdf src/rich.pdf images/PDF.pdf images/PDF2.pdf src/min.ps src/rich.ps src/min.eps src/rich.eps
        images/PostScript.eps src/ps.ai src/pdf.ai images/InDesign.indd),
    # metadata
    qw(
        src/min.xmp src/rich.xmp images/XMP.xmp images/XMP2.xmp images/XMP3.xmp images/XMP5.xmp images/PLUS.xmp
        images/ICC_Profile.icc images/CanonVRD.vrd images/CanonVRD.dr4 src/rich.vrd src/min.mie src/rich.mie
        images/MIE.mie src/exif.exif src/rich.exv),
);

my $xmp_struct = '-XMP-iptcExt:LocationShown={City=Kingston,CountryCode=CA},{City=Toronto}';

# New tags. (Some of them are only useful for the types in parentheses.)
my @set = (
    [ 'Artist', '-Artist=Someone new' ],
    [ 'several tags', '-Artist=Someone new', '-Title=A new title', '-Keywords=new', '-Description=A new description',
        '-Copyright=(c) 2024', '-DateTimeOriginal=2024:02:29 12:34:56', '-City=Paris', '-Orientation#=8', '-Rating=5',
        '-Comment=A new comment' ],
    [ 'EXIF', '-EXIF:Artist=Someone new', '-EXIF:ISO=400', '-EXIF:UserComment=A new comment',
        '-EXIF:LensModel=New lens' ],
    [ 'IFD0', '-IFD0:Software=New software 2.0', '-IFD0:Orientation#=3', '-IFD0:XResolution=300' ],
    [ 'ExifIFD', '-ExifIFD:DateTimeOriginal=2024:02:29 12:34:56', '-ExifIFD:FNumber=8', '-ExifIFD:SubSecTime=34' ],
    [ 'IFD1', '-IFD1:XResolution=100', '-IFD1:Orientation#=1' ],
    [ 'GPS', '-GPS:GPSLatitude=12.345', '-GPS:GPSLatitudeRef=S', '-GPS:GPSLongitude=67.89', '-GPS:GPSLongitudeRef=E' ],
    [ 'InteropIFD', '-InteropIFD:InteropIndex=R03' ],
    [ 'SubIFD', '-SubIFD:ImageDescription=abc', '-SubIFD:PreviewDateTime=2024:02:29 12:34:56' ],
    [ 'EXIF in all directories', '-IFD0:Artist=a', '-IFD1:Artist=bcdef', '-ExifIFD:Artist=ghijkl',
        '-GPS:GPSMapDatum=WGS-84', '-InteropIFD:InteropIndex=R98' ],
    [ 'XMP', '-XMP:Title=A new title', '-XMP:Subject=new 1', '-XMP:Subject=new 2', '-XMP:Rating=5' ],
    [ 'XMP language', '-XMP:Title-fr=Un titre', '-XMP:Title-de=Titel', '-XMP:Description=abc' ],
    [ 'XMP structure', $xmp_struct ],
    [ 'XMP description', '-XMP:Title=x', '-XMP-rdf:About=abc', '-XMP-x:XMPToolkit=A toolkit' ],
    [ 'XMP in new namespaces', '-XMP-lr:HierarchicalSubject=a|b', '-XMP-crs:Saturation=5',
        '-XMP-plus:LicensorName=abc', '-XMP-mwg-rs:RegionName=x' ],
    [ 'IPTC', '-IPTC:Keywords=new 1', '-IPTC:Keywords=new 2', '-IPTC:City=Paris', '-IPTC:DateCreated=2024:02:29' ],
    [ 'IPTC with UTF-8', '-IPTC:CodedCharacterSet=UTF8', "-IPTC:By-line=Zo\xc3\xab \xe6\x97\xa5" ],
    [ 'IPTC envelope', '-IPTC:Destination=abc', '-IPTC:UniqueObjectName=xyz', '-IPTC:EnvelopePriority=5' ],
    [ 'Photoshop', '-Photoshop:XResolution=150', '-Photoshop:URL=http://a.b/', '-Photoshop:GlobalAngle=30',
        '-Photoshop:CopyrightFlag=True' ],
    [ 'ICC_Profile', '-ICC_Profile<=images/ICC_Profile.icc' ],
    [ 'invalid ICC_Profile', '-ICC_Profile<=src/abc.txt' ],
    [ 'ICC_Profile with name (png, mng, jng)', '-ICC_Profile<=images/ICC_Profile.icc', '-PNG:ProfileName=A name' ],
    [ 'color specification (jp2)', '-Jpeg2000:ColorSpace=sRGB', '-Jpeg2000:ColorSpecApproximation=Accurate',
        '-Jpeg2000:ColorSpecPrecedence=1' ],
    [ 'ICC color specification (jp2)', '-ICC_Profile<=images/ICC_Profile.icc', '-Jpeg2000:ColorSpecMethod=Any ICC' ],
    [ 'vendor color specification (jp2)', '-Jpeg2000:ColorSpecData=abcd', '-Jpeg2000:ColorSpecPrecedence=3' ],
    [ 'XML (jp2)', '-Jpeg2000:XML<=src/min.xmp' ],
    [ 'EXIF block', '-EXIF<=src/exif.exif' ],
    [ 'XMP block', '-XMP<=src/rich.xmp' ],
    [ 'IPTC block', '-IPTC<=src/iptc.dat' ],
    [ 'CanonVRD block', '-CanonVRD<=images/CanonVRD.vrd' ],
    [ 'CanonDR4 block', '-CanonDR4<=images/CanonVRD.dr4' ],
    [ 'Comment', '-Comment=A new comment' ],
    [ 'File:Comment', "-File:Comment=Zo\xc3\xab" ],
    [ 'JFIF', '-JFIF:XResolution=96', '-JFIF:YResolution=96', '-JFIF:ResolutionUnit=cm' ],
    [ 'Ducky', '-Ducky:Quality=50', '-Ducky:Copyright=(c) 2024' ],
    [ 'Resolution', '-XResolution=240', '-YResolution=240', '-ResolutionUnit=cm' ],
    [ 'PNG', '-PNG:Author=Someone new', '-PNG:Title=abc', '-PNG:PixelsPerUnitX=3000',
        '-PNG:CreationTime=2024:02:29 12:34:56' ],
    [ 'PNG with UTF-8', "-PNG:Description=Zo\xc3\xab", '-PNG:Title-de=Titel' ],
    [ 'PDF', '-PDF:Author=Someone new', '-PDF:Title=abc', '-PDF:Keywords=a', '-PDF:Keywords=b',
        '-PDF:ModifyDate=2024:02:29 12:34:56+01:00' ],
    [ 'PDF with UTF-8', "-PDF:Subject=Zo\xc3\xab \xe6\x97\xa5" ],
    [ 'PostScript', '-PostScript:Title=New title', '-PostScript:Creator=xyz',
        '-PostScript:CreateDate=2024:02:29 12:34:56' ],
    [ 'QuickTime', '-QuickTime:CreateDate=2024:02:29 12:34:56', '-QuickTime:ModifyDate=2024:02:29 12:34:57',
        '-QuickTime:TrackCreateDate=2024:02:29 12:34:58' ],
    [ 'Track1', '-Track1:TrackModifyDate=2024:02:29 12:34:56', '-Track1:MediaCreateDate=2024:02:29 12:34:57' ],
    [ 'Track2', '-Track2:TrackModifyDate=2024:02:29 12:34:56' ],
    [ 'ItemList', '-ItemList:Title=New title', '-ItemList:Artist=x', '-ItemList:TrackNumber=3 of 5',
        '-ItemList:CoverArt<=src/thumb.jpg' ],
    [ 'UserData', '-UserData:Title=New title', '-UserData:Copyright=(c) 2024', '-UserData:Title-fra-CA=Titre' ],
    [ 'Keys', '-Keys:Title=New title', '-Keys:Description=x', '-Keys:CreationDate=2024:02:29 12:34:56+01:00' ],
    [ 'AudioKeys and VideoKeys', '-AudioKeys:Title=x', '-VideoKeys:Title=y', '-VideoKeys:Make=Canon' ],
    [ 'Microsoft', '-Microsoft:Category=x', '-Microsoft:SharedUserRating=80' ],
    [ 'all QuickTime directories', '-ItemList:Title=a', '-UserData:Title=b', '-Keys:Title=c', '-XMP:Title=d',
        '-QuickTime:CreateDate=2024:02:29 12:34:56' ],
    [ 'MIE', '-MIE:Author=Someone new', '-MIE-Doc:Title=x', '-MIE-Camera:Model=y', '-MIE1-Main:Copyright=z' ],
    [ 'CanonVRD', '-CanonVRD:ContrastAdj=2', '-CanonVRD:SharpnessAdj=3', '-CanonVRD:RawSaturationAdj=1' ],
    [ 'MakerNotes', '-Canon:OwnerName=Someone', '-Nikon:Quality=FINE', '-MakerNotes:SerialNumber=123',
        '-MakerNotes:ISO=200' ],
    [ 'trailers', '-PhotoMechanic:Rotation=90', '-FotoStation:Orientation=1', '-PhotoMechanic:Tagged=Yes' ],
    [ 'ThumbnailImage', '-ThumbnailImage<=src/thumb.jpg' ],
    [ 'PreviewImage', '-PreviewImage<=src/preview.jpg' ],
    [ 'JpgFromRaw', '-JpgFromRaw<=src/preview.jpg', '-OtherImage<=src/thumb.jpg' ],
    [ 'long text', '-XMP:Description<=src/long.txt' ],
    [ 'long comment', '-Comment<=src/long.txt' ],
    [ 'long EXIF', '-EXIF:UserComment<=src/long.txt' ],
    [ 'long IPTC', '-m', '-IPTC:Caption-Abstract<=src/long.txt' ],
    [ 'long ICC_Profile', '-ICC_Profile<=src/big.icc' ],
    [ 'dates', '-AllDates=2024:02:29 12:34:56' ],
    [ 'wildcards', '-*Date=2024:02:29 12:34:56', '-EXIF:?SO=100' ],
    [ 'existing tags', '-wm', 'w', '-Artist=x', '-Title=y', '-Make=z', '-Orientation#=1' ],
    [ 'ExifByteOrder', '-ExifByteOrder=MM', '-EXIF:Artist=x' ],
    [ 'ExifByteOrder II', '-ExifByteOrder=II', '-EXIF:Artist=x' ],
    [ 'nothing', '-Artist-=does not exist' ],
    [ 'empty value', '-Artist^=', '-Title^=', '-UserComment^=' ],
    [ 'invalid values', '-ISO=abc', '-DateTimeOriginal=x', '-Orientation=y', '-NoSuchTag=z', '-NoSuchGroup:Artist=x' ],
);

my @groups = qw(
    Adobe AFCP APP0 APP1 APP2 APP3 APP4 APP5 APP6 APP7 APP8 APP9 APP10 APP11 APP12 APP13 APP14 APP15 AROT AudioKeys
    CanonVRD CIFF Ducky EXIF ExifIFD File FlashPix FotoStation GlobParamIFD GPS ICC_Profile IFD0 IFD1 Insta360
    InteropIFD IPTC ItemList iTunes JFIF Jpeg2000 JUMBF Keys MakerNotes Meta MetaIFD Microsoft MIE MPF Nextbase
    NikonApp NikonCapture PDF PDF-update PhotoMechanic Photoshop PNG PNG-pHYs PrintIM QuickTime RMETA RSRC SEAL
    SubIFD Trailer UserData VideoKeys Vivo XML XMP XMP-dc XMP-xmpMM XMP-iptcCore XMP-tiff MIE-Doc MIE1 Audio Author
    Camera Document ExifTool Image Location Other Preview Printing Time Video IFD2 Canon NoSuchGroup);

my @delete = (
    (map [ $_, "-$_:all=" ], @groups),
    [ 'everything', '-all=' ],
    [ 'everything, other form', '-*:*=' ],
    [ 'everything and add', '-all=', '-Artist=x', '-XMP:Title=y', '-Comment=z' ],
    [ 'add and everything', '-Artist=x', '-XMP:Title=y', '-all=' ],
    (map { my $g = $_; [ "everything except $g", '-all=', "--$g:all" ] } qw(EXIF IFD0 ExifIFD GPS IFD1 MakerNotes XMP
        XMP-dc IPTC Photoshop ICC_Profile JFIF
        Adobe Trailer CanonVRD MIE PNG PDF QuickTime ItemList UserData Keys Comment PostScript Time Image APP1)),
    [ 'everything except EXIF, XMP and ICC_Profile', '-all=', '--EXIF:all', '--XMP:all', '--ICC_Profile:all' ],
    [ 'everything including Adobe', '-all=', '-Adobe:all=' ],
    [ 'everything except color', '-all=', '-tagsFromFile', '@', '-ColorSpaceTags' ],
    [ 'everything and restore', '-all=', '-tagsFromFile', '@', '-all:all', '-unsafe' ],
    [ 'EXIF and rebuild', '-EXIF:all=', '-tagsFromFile', '@', '-EXIF:all', '-unsafe', '-ThumbnailImage', '-F' ],
    [ 'EXIF and rebuild in other byte order', '-EXIF:all=', '-tagsFromFile', '@', '-EXIF:all', '-unsafe',
        '-ExifByteOrder=MM' ],
    [ 'EXIF and add', '-EXIF:all=', '-EXIF:Artist=x', '-GPS:GPSLatitude=1' ],
    [ 'XMP and add', '-XMP:all=', '-XMP:Title=x' ],
    [ 'IPTC and add', '-IPTC:all=', '-IPTC:Keywords=x' ],
    [ 'several groups', '-EXIF:all=', '-XMP:all=', '-IPTC:all=', '-Photoshop:all=' ],
    [ 'IFD0 except Make', '-IFD0:all=', '--IFD0:Make' ],
    [ 'tags', '-Artist=', '-Title=', '-Keywords=', '-Comment=', '-Copyright=', '-Orientation=', '-DateTimeOriginal=' ],
    [ 'tags with groups', '-EXIF:Make=', '-XMP:Subject=', '-IPTC:Keywords=', '-GPS:GPSLatitude=', '-XMP-dc:Title-de=' ],
    [ 'mandatory tags', '-IFD0:XResolution=', '-IFD0:YCbCrPositioning=', '-ExifIFD:ExifVersion=',
        '-ExifIFD:ColorSpace=' ],
    [ 'wildcards', '-*Date*=', '-XMP:*o*=' ],
    [ 'items', '-Keywords-=one', '-Subject-=two', '-Creator-=Someone' ],
    [ 'other items', '-Keywords-=one', '-Keywords+=four', '-Subject-=nothing', '-Subject+=four' ],
    [ 'blocks', '-EXIF=', '-XMP=', '-IPTC=', '-ICC_Profile=' ],
    [ 'structures', '-XMP-xmpMM:History=', '-XMP-mwg-rs:RegionInfo=' ],
    [ 'thumbnail and preview', '-ThumbnailImage=', '-PreviewImage=', '-CoverArt=' ],
);

my @copy = (
    # from files with metadata in many formats
    (map { my $f = $_; (my $n = $f) =~ s/.*\///; [ "all of $n", '-tagsFromFile', $f ],
        [ "all:all of $n", '-tagsFromFile', $f, '-all:all' ] }
        qw(images/ExifTool.jpg src/rich.jpg src/rich.xmp src/rich.mie images/Canon.jpg src/rich.png src/full.mov
            src/rich.pdf images/CanonRaw.crw)),
    (map [ "all of $_", '-tagsFromFile', "images/$_", '-all:all', '-unsafe', '-ICC_Profile' ],
        qw(ExifTool.tif Photoshop.psd DNG.dng Nikon.jpg FujiFilm.jpg GPS.jpg Sony.jpg)),
    (map [ "$_", '-tagsFromFile', 'src/rich.jpg', "-$_:all" ],
        qw(EXIF IFD0 IFD1 GPS XMP XMP-dc IPTC Photoshop ICC_Profile JFIF Time Location Author Camera)),
    [ 'MakerNotes', '-tagsFromFile', 'images/Canon.jpg', '-MakerNotes' ],
    [ 'EXIF with MakerNotes', '-tagsFromFile', 'images/Nikon.jpg', '-EXIF:all', '-MakerNotes' ],
    [ 'ICC_Profile', '-tagsFromFile', 'src/rich.jpg', '-ICC_Profile' ],
    [ 'blocks', '-tagsFromFile', 'src/rich.jpg', '-EXIF', '-XMP', '-IPTC' ],
    [ 'images', '-tagsFromFile', 'src/exif.jpg', '-ThumbnailImage' ],
    [ 'preview', '-tagsFromFile', 'images/DNG.dng', '-PreviewImage', '-ThumbnailImage' ],
    [ 'tags', '-tagsFromFile', 'src/rich.jpg', '-Artist', '-Title', '-Keywords', '-Orientation', '-DateTimeOriginal',
        '-NoSuchTag' ],
    [ 'wildcards', '-tagsFromFile', 'src/rich.jpg', '-*Date*', '-XMP-dc:*' ],
    [ 'with exclusions', '-tagsFromFile', 'src/rich.jpg', '-all:all', '--XMP:all', '--Artist', '-x', 'IPTC:Keywords' ],
    [ 'EXIF to XMP', '-tagsFromFile', 'src/exif.jpg', '-XMP:all<EXIF:all' ],
    [ 'XMP to EXIF and IPTC', '-tagsFromFile', 'src/rich.xmp', '-EXIF:all<XMP:all', '-IPTC:all<XMP:all' ],
    [ 'IFD0 to IFD1', '-tagsFromFile', 'src/exif.jpg', '-IFD1:all<IFD0:all' ],
    [ 'other direction', '-tagsFromFile', 'src/rich.jpg', '-XMP:all>XMP:all', '-Artist>XMP:Creator', '-Make>Comment' ],
    [ 'raw values', '-tagsFromFile', 'src/rich.jpg', '-n', '-EXIF:all' ],
    [ 'raw values with #', '-tagsFromFile', 'src/rich.jpg', '-EXIF:all#', '-XMP-tiff:Orientation#<Orientation#' ],
    [ 'text', '-tagsFromFile', 'src/rich.jpg', '-XMP:Title<$Make $Model', '-Comment<ISO $ISO at $FocalLength',
        '-IPTC:Keywords<${Artist} x' ],
    [ 'text with expressions', '-tagsFromFile', 'src/rich.jpg',
        '-XMP:Title<${Make;tr/a-z/A-Z/} ${CreateDate;s/:.*//}', '-Comment<${Model;s/ /_/g}' ],
    [ 'text with missing tags', '-tagsFromFile', 'src/rich.jpg', '-XMP:Title<$NoSuchTag x', '-Comment<x $Make' ],
    [ 'text with missing tags, ignored', '-m', '-tagsFromFile', 'src/rich.jpg', '-XMP:Title<$NoSuchTag x',
        '-Comment<x $Make' ],
    [ 'lists', '-tagsFromFile', 'src/rich.jpg', '-IPTC:Keywords<XMP:Subject', '-XMP:Creator<Keywords',
        '-XMP:Title<Keywords' ],
    [ 'added items', '-tagsFromFile', 'src/rich.jpg', '-XMP:Subject+<Keywords', '-XMP:Subject+<$City',
        '-IPTC:Keywords-<XMP:Subject' ],
    [ 'dates', '-tagsFromFile', 'src/rich.jpg', '-AllDates<DateTimeOriginal', '-FileModifyDate<DateTimeOriginal' ],
    [ 'dates with format', '-tagsFromFile', 'src/rich.jpg', '-d', '%Y-%m-%d', '-XMP:Title<CreateDate',
        '-Comment<taken $DateTimeOriginal' ],
    [ 'GPS position', '-tagsFromFile', 'src/exif.jpg', '-XMP:GPSLatitude<GPSLatitude',
        '-XMP:GPSLongitude<Composite:GPSLongitude', '-GPSPosition' ],
    [ 'own tags', '-tagsFromFile', '@', '-XMP:Creator<Artist', '-Comment<$FileName', '-Copyright<(c) $CreateDate' ],
    [ 'own tags, implied', '-XMP:Title<$FileName', '-Description<Comment', '-ModifyDate<CreateDate' ],
    [ 'several files', '-tagsFromFile', 'src/exif.jpg', '-EXIF:all', '-tagsFromFile', 'src/rich.xmp', '-XMP:all',
        '-tagsFromFile', '@', '-Comment<$Make' ],
    [ 'added files', '-tagsFromFile', 'src/exif.jpg', '-Artist', '-addTagsFromFile', 'src/rich.xmp',
        '-Keywords<Subject', '-Artist<Creator' ],
    [ 'missing file', '-tagsFromFile', 'src/none.jpg', '-Artist' ],
    [ 'structures', '-tagsFromFile', 'src/rich.xmp', '-XMP:History', '-XMP:RegionInfo' ],
    [ 'flattened structures', '-tagsFromFile', 'src/rich.xmp', '--struct', '-XMP:History*', '-XMP-mwg-rs:all' ],
    [ 'groups from others', '-tagsFromFile', 'src/rich.jpg', '-XMP-dc:all<all', '-IFD0:all<XMP-dc:all' ],
    [ 'MWG', '-use', 'MWG', '-tagsFromFile', 'src/rich.jpg', '-Creator', '-MWG:Description<MWG:Description' ],
    [ 'with shift', '-tagsFromFile', 'src/rich.jpg', '-globalTimeShift', '-1:30', '-AllDates' ],
);

my @shift = (
    [ 'AllDates', '-AllDates+=1:2:3 4:5:6' ],
    [ 'AllDates back', '-AllDates-=0:0:1 0:0:0' ],
    [ 'AllDates by hours', '-AllDates+=1.5' ],
    [ 'Time:all', '-Time:all+=1:0' ],
    [ 'DateTimeOriginal', '-DateTimeOriginal+=1:0:0 0', '-CreateDate-=30' ],
    [ 'in groups', '-EXIF:ModifyDate+=5', '-XMP:CreateDate-=5', '-IPTC:DateCreated+=0:0:1 0',
        '-IPTC:TimeCreated+=1:30' ],
    [ 'QuickTime dates', '-QuickTime:CreateDate+=1', '-TrackCreateDate-=1', '-MediaModifyDate+=0:0:1 0',
        '-Keys:CreationDate+=2' ],
    [ 'shift value', '-CreateDate+<$ISO', '-ModifyDate-<0:0:$Rating 0' ],
    [ 'invalid shift', '-AllDates+=x', '-CreateDate-=1:2:3:4:5:6:7' ],
    [ 'numbers', '-Rating+=1', '-ISO-=10', '-XResolution+=0.5', '-Orientation#+=1', '-FNumber-=1.1' ],
    [ 'FileModifyDate', '-FileModifyDate+=1' ],
);

# Options that change how files are written. The same tags are set each time.
my @some = ('-Artist=Someone new', '-XMP:Title=A new title', "-XMP:Creator=Zo\xc3\xab", '-Keywords=new',
    '-CreateDate=2024:02:29 12:34:56+01:00', '-Comment=x');
my @options = (
    (map { my @o = split ' ', $_; [ $_, @o, @some ] } '-z', '-m', '-F', '-F100', '-F-8', '-q', '-q -q', '-v', '-v2',
        '-v3', '-v5', '-n', '-E', '-L', '-ex', '-progress',
        '-wm w', '-wm c', '-wm g', '-wm cg', '-wm wc', '-wm wg', '-wm x', '-scanForXMP', '-struct', '-a -u', '-fast',
            '-fast2', '-ee', '-charset Latin', '-charset exif=UTF8',
        '-charset iptc=UTF8', '-charset exif=Latin -charset iptc=Latin2 -charset photoshop=UTF8',
            '-charset quicktime=UTF8', '-config images/none.config'),
    (map [ "-api $_", '-api', $_, @some ], 'Compact', 'Compact=NoPadding', 'Compact=Shorthand', 'Compact=NoIndent',
        'Compact=NoNewline', 'Compact=OneDesc',
        'Compact=NoPadding,Shorthand,OneDesc', 'Compact=AllSpace', 'Compact=AllNewline', 'Compact=x', 'Compress',
            'Compress=0', 'QuickTimeUTC', 'QuickTimeHandler=0',
        'QuickTimePad', 'QuickTimeUndLang', 'NoPDFList', 'StrictDate', 'NoMandatory', 'NoMultiExif', 'ByteOrder=MM',
            'ByteOrder=II', 'StrictXMP=0', 'FilterW=tr/a-z/A-Z/',
        'Filter=tr/a-z/A-Z/', 'LargeFileSupport=0', 'LargeFileSupport=2', 'IgnoreTags=EXIF:all', 'IgnoreTags=Title',
            'IgnoreGroups=XMP', 'WriteMode=cg', 'NoWarning=.*',
        'FixBase=0', 'KeepUTCTime', 'TimeZone=+09:00', 'NoSuchOption=1', 'IgnoreMinorErrors',
            'Validate', 'MakerNotes=0', 'Unknown=2'),
    [ '-sep', '-sep', ', ', '-Keywords=a, b, c', '-XMP:Subject+=d, e', '-Creator=x' ],
    [ '-if true', '-if', '1', @some ],
    [ '-if false', '-if', '$NoSuchTag', @some ],
    [ '-if tag', '-if', '$Artist eq "Someone"', @some ],
    [ '-password', '-password', 'abc', @some ],
    [ '-api GlobalTimeShift', '-api', 'GlobalTimeShift=1', '-CreateDate<CreateDate', '-Artist=x' ],
);

# Changes of the file itself: commands for the copy out/x.EXT ("FILE")
my @in_place = (
    [ 'default', [ '-Artist=x', 'FILE' ] ],
    [ '-overwrite_original', [ '-overwrite_original', '-Artist=x', '-XMP:Title=y', 'FILE' ] ],
    [ '-overwrite_original_in_place', [ '-overwrite_original_in_place', '-Artist=x', '-XMP:Title=y', 'FILE' ] ],
    [ '-P', [ '-P', '-Artist=x', '-XMP:Title=y', 'FILE' ] ],
    [ '-P -overwrite_original', [ '-P', '-overwrite_original', '-XMP:Title=y', 'FILE' ] ],
    [ '-P -overwrite_original_in_place', [ '-P', '-overwrite_original_in_place', '-all=', 'FILE' ] ],
    [ 'unchanged', [ '-Artist-=nobody', 'FILE' ] ],
    [ 'twice',
        [ '-Artist=x', '-XMP:Title=y', 'FILE' ],
        [ '-Artist=Someone new', '-XMP:Title=A longer title', 'FILE' ] ],
    [ 'restore', [ '-all=', 'FILE' ], [ '-restore_original', 'FILE' ] ],
    [ 'delete original', [ '-Artist=x', 'FILE' ], [ '-delete_original', 'FILE' ], [ '-delete_original!', 'FILE' ] ],
    [ 'delete and copy back',
        [ '-all=', 'FILE' ],
        [ '-tagsFromFile', 'FILE_original', '-all:all', '-overwrite_original', 'FILE' ] ],
    [ 'several changes',
        [ '-EXIF:Artist=x', '-overwrite_original', 'FILE' ],
        [ '-XMP:Subject=a', '-XMP:Subject=b', '-overwrite_original', 'FILE' ],
        [ '-IPTC:Keywords=c', '-Comment=d', '-overwrite_original', 'FILE' ],
        [ '-EXIF:all=', '-overwrite_original', 'FILE' ],
        [ '-tagsFromFile', 'src/exif.jpg', '-EXIF:all', '-overwrite_original', 'FILE' ],
        [ '-XMP:Subject-=a', '-XMP:all+=x', '-overwrite_original', 'FILE' ] ],
    [ 'growing and shrinking',
        [ '-XMP:Title<=src/lines.txt', '-Comment=' . 'x' x 100, '-overwrite_original', 'FILE' ],
        [ '-XMP:Title=y', '-Comment=x', '-overwrite_original', 'FILE' ],
        [ '-XMP:all=', '-Comment=', '-overwrite_original', 'FILE' ] ],
    [ 'PDF update',
        [ '-PDF:Title=a', '-overwrite_original', 'FILE' ],
        [ '-PDF:Title=b', '-XMP:Title=b', '-overwrite_original', 'FILE' ],
        [ '-PDF-update:all=', '-overwrite_original', 'FILE' ] ],
);

# Changes of documents and images with an unusual structure (see documents.pl and formats.pl): new
# files, each with the number of the file that is changed (0 = original) and the new values
my @pdf_changes = (
    [ 0, '-PDF:Title=New title', '-PDF:Author=Me' ],
    [ 1, '-XMP:Title=x', '-PDF:Title=again', '-PDF:Trapped=True', '-PDF:CreateDate=2001:02:03 04:05:06+01:00' ],
    [ 2, '-PDF:all=', '-XMP:Title=longer than before' ],
    [ 3, '-PDF-update:all=' ],
    [ 0, '-all=' ],
    [ 5, "-PDF:Subject=(a) \\ Zo\xc3\xab \xe6\x97\xa5", '-PDF:Keywords=a', '-PDF:Keywords=b' ],
    [ 0, '-XMP:all=', '-PDF:Author=' ],
    [ 0, '-PDF-update:all=' ],
);
my @ps_changes = (
    [ 0, '-XMP:Title=x' ],
    [ 0, '-PostScript:Title=new (title)', '-PostScript:For=me', '-EXIF:Artist=me', '-IPTC:Keywords=k' ],
    [ 2, '-XMP:Title=y', '-PostScript:Title=', '-EXIF:Artist=other', '-ICC_Profile<=images/ICC_Profile.icc' ],
    [ 3, '-all=' ],
    [ 0, '-all=' ],
    [ 0, '-XMP:all=', '-PostScript:all=' ],
);
my @other_changes = (
    [ 0, '-XMP:Title=x', '-EXIF:Artist=me', '-IPTC:Keywords=k', '-Comment=c' ],
    [ 1, '-XMP:Title=longer than before', '-EXIF:Artist=', '-Comment=', '-ICC_Profile<=images/ICC_Profile.icc' ],
    [ 2, '-all=' ],
    [ 0, '-all=' ],
    [ 0, '-XMP:all=', '-EXIF:all=', '-XMP:Title=y' ],
);
my %changes = (pdf => \@pdf_changes, ai => [ @pdf_changes, map [ $$_[0] ? $$_[0] + @pdf_changes : 0,
    @$_[1..$#$_] ], @ps_changes ], map { $_ => \@ps_changes } qw(eps epsf ps));

# New files of another type
my @create = (
    (map { my $e = $_; [ "to $e", '-o', "out/x.$e", 'SOURCE' ] } qw(xmp mie exif exv icc vrd dr4 jpg tif png)),
    [ 'EXIF only', '-tagsFromFile', 'SOURCE', '-EXIF:all', 'out/x.exif' ],
    [ 'xmp from file', '-tagsFromFile', 'SOURCE', 'out/x.xmp' ],
    [ 'xmp from EXIF', '-tagsFromFile', 'SOURCE', '-XMP:all<EXIF:all', '-all', 'out/x.xmp' ],
    [ 'xmp with groups', '-tagsFromFile', 'SOURCE', '-all:all', 'out/x.xmp' ],
    [ 'mie from file', '-tagsFromFile', 'SOURCE', '-all:all', 'out/x.mie' ],
    [ 'exv from file', '-tagsFromFile', 'SOURCE', '-all:all', '-unsafe', 'out/x.exv' ],
    [ 'icc from file', '-tagsFromFile', 'SOURCE', '-ICC_Profile', 'out/x.icc' ],
    [ 'extracted XMP', '-xmp', '-b', '-w', 'out/%f.xmp', 'SOURCE' ],
    [ 'extracted ICC_Profile', '-icc_profile', '-b', '-w', 'out/%f.icc', 'SOURCE' ],
    [ 'extracted EXIF', '-exif', '-b', '-w', 'out/%f.exif', 'SOURCE' ],
    [ 'extracted preview', '-PreviewImage', '-ThumbnailImage', '-b', '-W', 'out/%t%-c.%s', 'SOURCE' ],
);

# Tags of the file, and those that only exist when writing. "FILE" is a copy of src/exif.jpg.
my @system = (
    [ 'FileName', '-FileName=y.jpg', 'FILE' ],
    [ 'FileName with directory', '-FileName=out/sub/y.jpg', 'FILE' ],
    [ 'Directory', '-Directory=out/a/b', 'FILE' ],
    [ 'FileName from date', '-FileName<CreateDate', '-d', '%Y%m%d_%H%M%S%%-c.%%e', 'FILE' ],
    [ 'Directory from date', '-Directory<CreateDate', '-d', 'out/%Y/%m', 'FILE' ],
    [ 'FileName from text', '-FileName<${Make}_%f%-c.%e', 'FILE' ],
    [ 'FileName from missing tag', '-FileName<$NoSuchTag.jpg', 'FILE' ],
    [ 'FileName that exists', '-FileName=out/z.jpg', 'FILE' ],
    [ 'FileName from extension', '-FileName<%f_1.%le', 'FILE' ],
    [ 'FileName with case', '-FileName<%uf.%ue', 'FILE' ],
    [ 'FileName and tags', '-FileName=out/y.jpg', '-Artist=x', 'FILE' ],
    [ 'copy with FileName', '-o', 'out/copy/', '-FileName=y.jpg', 'FILE' ],
    [ 'copy to directory', '-o', 'out/copy/', '-Artist=x', 'FILE' ],
    [ 'copy with name', '-o', 'out/%f_new.%e', '-Artist=x', 'FILE' ],
    [ 'copy with counter', '-o', 'out/%f%-c.%e', '-Artist=x', 'FILE' ],
    [ 'copy without changes', '-o', 'out/y.jpg', 'FILE' ],
    [ 'copy to existing file', '-o', 'out/z.jpg', '-Artist=x', 'FILE' ],
    [ 'TestName', '-TestName=y.jpg', 'FILE' ],
    [ 'TestName from date', '-TestName<CreateDate', '-d', '%Y/%m/%%f.%%e', 'FILE' ],
    [ 'FileModifyDate', '-FileModifyDate=2024:02:29 12:34:56', 'FILE' ],
    [ 'FileModifyDate with zone', '-FileModifyDate=2024:02:29 12:34:56+05:00', 'FILE' ],
    [ 'FileModifyDate from tag', '-FileModifyDate<DateTimeOriginal', 'FILE' ],
    [ 'FileModifyDate and tags', '-FileModifyDate<CreateDate', '-Artist=x', '-overwrite_original', 'FILE' ],
    [ 'invalid FileModifyDate', '-FileModifyDate=x', 'FILE' ],
    [ 'deleted FileModifyDate', '-FileModifyDate=', 'FILE' ],
    [ 'shifted FileModifyDate', '-FileModifyDate-=1:0:0 0', 'FILE' ],
    [ 'FilePermissions', '-FilePermissions=rw-r-----', 'FILE' ],
    [ 'FilePermissions as number', '-FilePermissions#=600', 'FILE' ],
    [ 'invalid FilePermissions', '-FilePermissions=abc', 'FILE' ],
    [ 'HardLink', '-HardLink=out/link.jpg', 'FILE' ],
    [ 'SymLink', '-SymLink=out/links/a.jpg', 'FILE' ],
    [ 'SymLink with percent codes', '-SymLink=./out/%f-%le.%ue', 'FILE' ],
    [ 'SymLink and tags', '-SymLink=out/link.jpg', '-Artist=x', '-overwrite_original', 'FILE' ],
    [ 'SymLink and FileName', '-SymLink=out/link.jpg', '-FileName=new.jpg', 'FILE' ],
    [ 'both links', '-SymLink=out/link.jpg', '-HardLink=out/same.jpg', 'FILE' ],
    [ 'HardLink and tags', '-HardLink=out/link.jpg', '-Artist=x', '-overwrite_original', 'FILE' ],
    [ 'FileUserID', '-FileUserID=nobody at all', 'FILE' ],
    [ 'FileGroupID', '-FileGroupID=nobody at all', 'FILE' ],
    [ 'FileSize', '-FileSize=1', 'FILE' ],
    [ 'XAttrQuarantine', '-XAttrQuarantine=x', 'FILE' ],
    [ 'MDItemUserTags', '-MDItemUserTags=x', 'FILE' ],
    [ 'FileCreateDate', '-FileCreateDate=2024:02:29 12:34:56', 'FILE' ],
    [ 'ExifByteOrder', '-ExifByteOrder=MM', 'FILE' ],
    [ 'ExifUnicodeByteOrder', '-ExifUnicodeByteOrder=MM', "-UserComment=Zo\xc3\xab", 'FILE' ],
    [ 'Now', '-Artist<$ExifToolVersion', '-Copyright<$FileType $MIMEType', 'FILE' ],
    [ 'missing file', '-Artist=x', 'out/none.jpg' ],
    [ 'missing directory', '-Artist=x', '-ext', 'tif', 'out' ],
    [ 'whole directory', '-Artist=x', 'out' ],
    [ 'no file', '-Artist=x' ],
    [ 'several files', '-Artist=x', 'FILE', 'out/z.jpg', 'out/none.jpg' ],
    [ 'type that can not be written', '-Artist=x', '-o', 'out/y.txt', 'src/abc.txt' ],
    [ 'several files, one fails', '-XMP:Title=x', '-overwrite_original', 'FILE', 'src/abc.txt', 'out/z.jpg' ],
    [ 'progress', '-progress', '-Artist=x', 'FILE', 'out/z.jpg' ],
    [ 'recursive', '-r', '-Artist=x', '-overwrite_original', '-ext', 'jpg', 'out' ],
    [ 'not recursive', '-i', 'out', '-Artist=x', 'out' ],
    [ 'srcfile', '-srcfile', 'src/%f.jpg', '-Artist', 'FILE' ],
    [ 'tags of other file', '-tagsFromFile', 'src/%f.xmp', '-XMP:all', '-srcfile', '@', 'FILE' ],
    [ 'delete originals of a directory', '-delete_original!', 'out' ],
    [ 'restore originals of a directory', '-restore_original', 'out' ],
);

# Composite tags that can be written
my @composite = (
    [ 'GPSPosition', '-GPSPosition=43.5, -118.25' ],
    [ 'GPSPosition with text', '-GPSPosition=43 deg 30\' 12" N, 118 deg 15\' W' ],
    [ 'GPSPosition in XMP', '-XMP:GPSPosition=43.5 -118.25' ],
    [ 'Composite:GPSPosition', '-Composite:GPSPosition=12.5 -7.25' ],
    [ 'deleted GPSPosition', '-GPSPosition=' ],
    [ 'invalid GPSPosition', '-GPSPosition=x' ],
    [ 'GPSLatitude', '-GPSLatitude=43.5', '-GPSLatitudeRef=S' ],
    [ 'signed GPSLatitude', '-GPSLatitude*=-43.5', '-GPSLongitude*=-118.25', '-GPSAltitude*=-10' ],
    [ 'GPSAltitude', '-GPSAltitude=120', '-GPSAltitudeRef=-5' ],
    [ 'GPSDateTime', '-GPSDateTime=2024:02:29 12:34:56Z' ],
    [ 'SubSecDateTimeOriginal', '-SubSecDateTimeOriginal=2024:02:29 12:34:56.78-05:00' ],
    [ 'SubSecCreateDate', '-SubSecCreateDate=2024:02:29 12:34:56' ],
    [ 'SubSecModifyDate', '-SubSecModifyDate=2024:02:29 12:34:56.123' ],
    [ 'deleted SubSecDateTimeOriginal', '-SubSecDateTimeOriginal=' ],
    [ 'invalid SubSecCreateDate', '-SubSecCreateDate=x' ],
    [ 'shifted SubSecDateTimeOriginal', '-SubSecDateTimeOriginal+=1' ],
    [ 'Composite SubSecModifyDate', '-Composite:SubSecModifyDate=2024:02:29 12:34:56.5+01:00' ],
    [ 'Flash', '-Flash=Fired, Return detected', '-XMP:Flash={Fired=true,Mode=1}' ],
    [ 'FlashFired', '-FlashFired=true', '-FlashMode=1' ],
    [ 'DateTimeCreated', '-DateTimeCreated=2024:02:29 12:34:56+01:00' ],
    [ 'DigitalCreationDateTime', '-DigitalCreationDateTime=2024:02:29 12:34:56+01:00' ],
    [ 'PreviewImage', '-PreviewImage<=src/preview.jpg' ],
    [ 'JpgFromRaw', '-JpgFromRaw<=src/preview.jpg' ],
    [ 'OtherImage', '-OtherImage<=src/preview.jpg' ],
    [ 'ThumbnailImage', '-ThumbnailImage<=src/thumb.jpg' ],
    [ 'ThumbnailTIFF', '-ThumbnailTIFF<=src/min.tif' ],
    [ 'OriginalDecisionData', '-OriginalDecisionData=x' ],
    [ 'Geolocate', '-Geolocate=Kingston, Ontario' ],
    [ 'Geolocate in XMP', '-XMP:Geolocate=44.23,-76.48' ],
    [ 'Geotime', '-Geotag=images/Geotag.gpx', '-Geotime=2010:04:24 09:30:00Z' ],
    [ 'Geosync', '-Geotag', 'images/Geotag.gpx', '-Geosync=+1:00', '-Geotime<${DateTimeOriginal}Z' ],
    (map { my ($n, @a) = @$_; [ "MWG $n", '-use', 'MWG', @a ] }
        [ 'Creator', '-MWG:Creator=x', '-MWG:Creator=y' ],
        [ 'Keywords', '-MWG:Keywords=x' ],
        [ 'Description', '-MWG:Description=x' ],
        [ 'DateTimeOriginal', '-MWG:DateTimeOriginal=2024:02:29 12:34:56.78+01:00' ],
        [ 'CreateDate', '-MWG:CreateDate=2024:02:29 12:34:56' ],
        [ 'ModifyDate', '-MWG:ModifyDate=2024:02:29 12:34:56' ],
        [ 'Copyright', '-MWG:Copyright=(c) x' ],
        [ 'Rating', '-MWG:Rating=4' ],
        [ 'City', '-MWG:City=x', '-MWG:State=y', '-MWG:Country=z', '-MWG:Location=a' ],
        [ 'Orientation', '-MWG:Orientation#=6' ],
        [ 'deleted', '-MWG:Description=', '-MWG:Keywords=' ],
        [ 'all', '-MWG:all=' ]),
);

# Does the content of a file match a regular expression?
sub contains {
    my ($file, $regex) = @_;
    open my $fh, '<:raw', $file or return 0;
    local $/;
    return <$fh> =~ $regex;
}

sub ext { my $file = shift; return $file =~ /\.(\w+)$/ ? lc $1 : '' }

# Make all tests (see Tags::make_all for the argument)
sub make_all {
    my ($add, @files) = @_;
    my %main = map { $_ => 1 } @main;
    -e or warn "$_ is missing\n" foreach @main;
    my @others = grep { not $main{$_} and Image::ExifTool::CanWrite($_) and not /\/(xmp-|Geotag|exif-|with-)/ } @files;
    # one of each type is enough for each kind of maker notes
    my %seen;
    @others = grep { not m{^(extra/.*)/.*(\.\w+)$} or not $seen{$1,$2}++ } @others;
    foreach my $file (@main, @others) {
        next unless -e $file and Image::ExifTool::CanWrite($file);
        Gen::seed('types', $file);
        # the other files get only some of the tests
        my $rest = $main{$file} ? 1 : 4;
        my $n = Gen::rnd(4);
        my $ext = ext($file);
        my $type = uc $ext;
        my $new = sub {
            my ($kind, $name, @args) = @_;
            return if ++$n % $rest or $name =~ s/ \((.*)\)$// && $1 !~ /\b$ext\b/;
            my $setup = Tags::keeps_state(@args) ? 'alone' : '-';
            &$add($kind, $type, "$kind $name", $rest, $setup, '-o', "out/x.$ext", @args, $file);
        };
        &$new('set', @$_) foreach @set;
        &$new('delete', @$_) foreach @delete;
        &$new('copy', @$_) foreach @copy;
        &$new('shift', @$_) foreach @shift;
        &$new('option', @$_) foreach @options;
        foreach (@in_place) {
            my ($name, @commands) = @$_;
            next if ++$n % $rest or $name =~ /^PDF/ and $ext !~ /^(pdf|ai)$/;
            my @args;
            foreach my $c (@commands) {
                push @args, '-execute' if @args;
                push @args, map { my $a = $_; $a =~ s/^FILE/out\/x.$ext/; $a } @$c;
            }
            my $setup = "out/x.$ext=$file";
            $setup .= ' stdin=src/stdin.txt' if grep { $_ eq '-delete_original' } @args; # (it asks for confirmation)
            &$add('in place', $type, "in place $name", $rest, $setup, @args);
        }
        foreach (@create) {
            my ($name, @args) = @$_;
            next if ++$n % $rest;
            &$add('create', $type, "create $name", $rest, '-', map { $_ eq 'SOURCE' ? $file : $_ } @args);
        }
        damaged($add, $file, $type, $ext) if $main{$file};
    }
    # Everything that maker notes point to must be moved with them
    foreach my $kind (sort keys %Tags::notes) {
        foreach my $file (@{$Tags::notes{$kind}}) {
            my $ext = ext($file);
            my $test = sub { my ($name, $level, @args) = @_; &$add('maker notes', uc $ext, "$kind maker notes, $name",
                $level, '-', '-o', @args) };
            &$test('moved', 1, "out/x.$ext", '-Artist=A name that is longer than before', '-XPTitle=x', $file);
            &$test('copied', 1, 'out/x.jpg', '-tagsFromFile', $file, '-MakerNotes', '-Make', '-Model',
                'images/Writer.jpg');
            &$test('moved without fixes', 2, "out/x.$ext", '-F0', '-Artist=A name that is longer than before', $file);
            &$test('moved with fixes', 2, "out/x.$ext", '-F', '-m', '-Artist=A name that is longer than before', $file);
            &$test('copied with everything', 2, 'out/x.tif', '-tagsFromFile', $file, '-all:all', '-unsafe',
                'src/min-mm.tif');
            &$test('deleted', 2, "out/x.$ext", '-MakerNotes:all=', $file);
            &$test('rebuilt', 2, "out/x.$ext", '-EXIF:all=', '-tagsFromFile', '@', '-all:all', '-unsafe', $file);
        }
    }
    foreach my $file (grep m{^extra/(more-documents|more-formats|PNG|Photoshop)/}, @files) {
        next unless Image::ExifTool::CanWrite($file);
        my $ext = ext($file);
        my @args;
        if ($ext eq 'pdf' and contains($file, qr{/CFM */AESV})) {
            # (the bytes are different each time because the encryption uses random numbers, so read the
            # new values, and revert the changes)
            my @new = ([ '-PDF:Title=New title', '-PDF:Author=Me', '-XMP:Title=x' ],
                [ '-PDF:Title=', '-PDF:Subject=y' ], [ '-all=' ]);
            # (ExifTool needs several seconds for each command with these)
            @new = $new[0] if $file =~ /R6|_large/;
            foreach (@new) {
                push @args, '-execute' if @args;
                push @args, '-password', 'test', '-overwrite_original', @$_, "out/x.$ext", '-execute',
                    '-password', 'test', '-a', '-G1', '-s', '-XMP:all', "out/x.$ext";
                # (strings are encrypted even if the file says that they aren't)
                push @args, '-PDF:all' unless $file =~ /plain_strings/;
            }
            push @args, '-execute', '-overwrite_original', '-PDF-update:all=', "out/x.$ext";
            &$add('structure', uc $ext, 'structure, encrypted with AES', 1, "out/x.$ext=$file", @args);
            next;
        }
        my $n = 0;
        foreach (@{$changes{$ext} || \@other_changes}) {
            my ($source, @new) = @$_;
            push @args, '-execute' if @args;
            push @args, '-password', 'test' if $file =~ /user_test|_V2\.pdf$/;
            push @args, '-o', 'out/' . ++$n . ".$ext", @new, $source ? "out/$source.$ext" : $file;
        }
        &$add('structure', uc $ext, 'structure', 1, '-', @args);
    }
    foreach my $file ('src/exif.jpg', 'src/rich.jpg', 'src/rich.xmp', 'src/exif.tif', 'images/CanonRaw.cr2',
        'src/rich.mov') {
        my $ext = ext($file);
        foreach (@composite) {
            my ($name, @args) = @$_;
            &$add('composite', uc $ext, "composite $name", 1, Tags::keeps_state(@args) ? 'alone' : '-', '-o',
                "out/x.$ext", @args, $file);
        }
    }
    foreach (@system) {
        my ($name, @args) = @$_;
        my $setup = 'out/exif.jpg=src/exif.jpg out/z.jpg=images/Writer.jpg';
        $setup .= ' alone' if Tags::keeps_state(@args);
        $setup .= ' out/exif.jpg_original=src/rich.jpg out/sub/a.jpg=src/exif.jpg' if $name =~ /director|recursive/;
        &$add('system', 'JPG', "system $name", 1, $setup, map { $_ eq 'FILE' ? 'out/exif.jpg' : $_ } @args);
    }
}

# Tests with damaged files: too short, or with other bytes
sub damaged {
    my ($add, $file, $type, $ext) = @_;
    my $size = -s $file or return;
    my @changes;
    # (most of the interesting things are at the start)
    my $position = sub { my $n = $size < 400 || Gen::rnd(3) == 0 ? $size : $size < 4000 || Gen::rnd(2) ? 400
        : 4000; return Gen::rnd($n < $size ? $n : $size) };
    push @changes, 'cut:' . &$position() foreach 1..6;
    push @changes, 'cut:' . ($size - $_) foreach grep { $_ < $size } 1, 8, 60;
    push @changes, 'set:' . &$position() . ':' . Gen::pick('ff', '00', '01', '7f', 'ffff', '0000', 'ffffffff',
        '00000000', '80000000') foreach 1..10;
    push @changes, 'del:' . &$position() . ':' . Gen::pick(1, 2, 4, 17) foreach 1..2;
    push @changes, 'ins:' . &$position() . ':' . Gen::pick('00', 'ff', '00000000', '4142434445') foreach 1..2;
    push @changes, "ins:$size:" . Gen::pick('00', '000000', '4142434445464748', '0d0a', 'ffd9');
    foreach (@changes) {
        my ($what) = /^(\w+)/;
        my $setup = "out/a.$ext=$file~$_";
        &$add('damaged', $type, "damaged ($what), set tags", 1, $setup, '-o', "out/x.$ext", '-Artist=x',
            '-XMP:Title=y', "out/a.$ext");
        &$add('damaged', $type, "damaged ($what), delete all", 1, $setup, '-o', "out/x.$ext", '-all=', "out/a.$ext");
        &$add('damaged', $type, "damaged ($what), ignore errors", 2, $setup, '-m', '-F', '-o', "out/x.$ext",
            '-IFD0:Artist=x', '-IPTC:City=z', "out/a.$ext");
    }
}

1;
