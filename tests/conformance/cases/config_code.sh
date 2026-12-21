# Configuration files as people write them: all kinds of user-defined tags, and changes of
# built-in tables and functions.

### composite
cat > c.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Composite' => {
        # the size in megapixels, in another form
        BaseName => {
            Require => { 0 => 'FileName' },
            ValueConv => 'my $name=$val[0]; $name=~s/\..*?$//; $name',
        },
        BigImage => {
            Require => { 0 => 'ImageWidth', 1 => 'ImageHeight' },
            ValueConv => '$val[0] > 1000 && $val[1] > 1000 ? 1 : 0',
            PrintConv => { 0 => 'No', 1 => 'Yes' },
        },
        Orient => {
            Require => 'Orientation',
            Desire => { 1 => 'IFD1:Orientation', 2 => 'MakerNotes:Rotation' },
            ValueConv => q{
                return undef unless $val[0];
                my @l = map { defined $_ ? $_ : 'none' } @val;
                return \@l;
            },
            PrintConv => [ '"first $val"', { none => 'no thumbnail' }, undef ],
        },
        FileTypeDescription => {
            Require => 'FileType',
            ValueConv => 'GetFileType($$self{FILENAME}, 1) . " / " . Image::ExifTool::GetFileType($val, 1)',
        },
        Caption => {
            Groups => { 0 => 'Mine', 1 => 'Mine1', 2 => 'Other' },
            Description => 'My Caption',
            Desire => { 0 => 'IPTC:Caption-Abstract', 1 => 'XMP:Description', 2 => 'EXIF:ImageDescription' },
            ValueConv => '$val[0] || $val[1] || $val[2]',
            RawConv => 'length($val[2] || "") ? $val : undef',
        },
        CodeTag => {
            Require => { 0 => 'Make', 1 => 'Model' },
            ValueConv => sub {
                my ($val, $self) = @_;
                return join '|', ref $val, $$val[0], $$val[1], ref $self, $self->Options('Charset');
            },
            PrintConv => sub { my ($val, $self, $tag) = @_; return "[$val] $tag" },
        },
        NotFound => {
            Require => { 0 => 'Make', 1 => 'NoSuchTag' },
            ValueConv => '"never"',
        },
        Prints => {
            Require => { 0 => 'ExposureTime', 1 => 'FNumber' },
            ValueConv => '"$prt[0] at f/$prt[1] ($val[0] $val[1]) ($raw[0] $raw[1])"',
        },
        Dependent => {
            Require => { 0 => 'BaseName', 1 => 'Prints' },
            ValueConv => '"$val[0]: $val[1]"',
        },
    },
);
1;
END
exiftool -config c.config -a -G0:1:2 -Composite:all -Mine:all $IMAGES/Canon.jpg $IMAGES/ExifTool.jpg $IMAGES/Writer.jpg
exiftool -config c.config -s -n -BaseName -BigImage -Orient -CodeTag -Dependent -Caption $IMAGES/Canon.jpg $IMAGES/ExifTool.jpg
exiftool -config c.config -j -struct -Orient -CodeTag -Caption $IMAGES/ExifTool.jpg
exiftool -config c.config -v2 $IMAGES/Writer.jpg | grep -A20 Composite
exiftool -config c.config -listx -Composite:all | grep -A3 "id='\(Caption\|Orient\|BigImage\)'"
exiftool -config c.config -if '$BigImage# == 0 and $basename =~ /^C/i' -p '$BaseName $Prints' $IMAGES/*.jpg

### composite-write
cat > c.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Composite' => {
        MyDate => {
            Require => 'XMP:DateTimeOriginal',
            Writable => 1,
            WriteAlso => {
                'XMP:DateTimeOriginal' => '$val',
                'EXIF:DateTimeOriginal' => '$val',
                'IPTC:DateCreated' => '$val',
                'IPTC:TimeCreated' => '$val',
            },
            ValueConv => '$val[0]',
            PrintConv => '$self->ConvertDateTime($val)',
            PrintConvInv => '$self->InverseDateTime($val)',
        },
        AllRatings => {
            Require => 'XMP:Rating',
            Writable => 1,
            WriteCheck => '$val =~ /^[0-5]$/ ? undef : "rating must be from 0 to 5"',
            WriteAlso => { 'XMP:Rating' => '$val', 'EXIF:Rating' => '$val', 'EXIF:RatingPercent' => '$val * 20' },
            ValueConv => '$val[0]',
            ValueConvInv => '$val =~ /^\*+$/ ? length $val : $val',
        },
        Swap => {
            Require => { 0 => 'EXIF:Artist', 1 => 'EXIF:Copyright' },
            Writable => 1,
            DelCheck => '"can not be deleted"',
            WriteAlso => { Artist => '$val =~ /(.*)\/(.*)/ ? $2 : undef', Copyright => '$val =~ /(.*)\/(.*)/ ? $1 : undef' },
            ValueConv => '"$val[1]/$val[0]"',
        },
    },
);
1;
END
cp $IMAGES/Writer.jpg a.jpg
exiftool -config c.config -MyDate='2020:02:03 04:05:06+01:00' -AllRatings='***' -Swap='me/you' a.jpg; echo $?
exiftool -config c.config -a -G1 -s -MyDate -AllRatings -Swap -Rating -RatingPercent -DateTimeOriginal -DateCreated -TimeCreated -Artist -Copyright a.jpg
exiftool -config c.config -AllRatings=7 a.jpg; echo $?
exiftool -config c.config -Swap= a.jpg; echo $?
exiftool -config c.config -AllRatings= -MyDate= a.jpg; echo $?
exiftool -config c.config -v3 '-Swap<${Copyright;$_=uc}/${Artist}' a.jpg; echo $?
exiftool -a -G1 -s -xmp:all -exif:all -iptc:all a.jpg

### exif-iptc-png
cat > c.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Exif::Main' => {
        0xd001 => { Name => 'NewEXIFTag', Writable => 'int16u', WriteGroup => 'IFD0' },
        0xd002 => { Name => 'NewRational', Writable => 'rational64s', WriteGroup => 'ExifIFD', Count => 3 },
        0xd003 => { Name => 'NewBits', Writable => 'int8u', WriteGroup => 'IFD0', PrintConv => { BITMASK => { 0 => 'zero', 3 => 'three' } } },
        0xd004 => { Name => 'NewHash', Writable => 'int32u', WriteGroup => 'IFD0', PrintHex => 1,
            PrintConv => { 1 => 'one', 0x10 => 'sixteen', OTHER => sub { my ($val, $inv) = @_; $inv ? ($val =~ /(\d+) things/ ? $1 : undef) : "$val things" } } },
        0xd005 => 'NewName',
        0xd006 => { Name => 'NewUndef', Writable => 'undef', Format => 'undef', WriteGroup => 'IFD0',
            RawConv => '$self->Decode($val, "UTF8")', RawConvInv => '$self->Encode($val, "UTF8")' },
        0x010e => { Name => 'ImageDescription', Writable => 'string', WriteGroup => 'IFD0', ValueConv => 'uc $val', ValueConvInv => 'lc $val' },
    },
    'Image::ExifTool::GPS::Main' => { 0x40 => { Name => 'GPSMine', Writable => 'int32s' } },
    'Image::ExifTool::IPTC::ApplicationRecord' => {
        160 => { Name => 'NewIPTCTag', Format => 'string[0,16]' },
        161 => { Name => 'NewIPTCList', Format => 'digits[3]', Flags => 'List' },
    },
    'Image::ExifTool::PNG::TextualData' => { NewPngTag1 => { }, NewPngTag2 => { Name => 'PngTwo', iTXt => 1 } },
    'Image::ExifTool::PDF::Info' => { NewPDFTag => { Writable => 'string' } },
    'Image::ExifTool::MIE::Meta' => { NewMieTag1 => { Writable => 'rational64u', Units => [ 'cm', 'in' ] } },
    'Image::ExifTool::QuickTime::ItemList' => { NewILTag => { Name => 'NewItem' }, "\xa9new" => 'CopyrightNew' },
    'Image::ExifTool::QuickTime::Keys' => { 'com.example.mine' => { Name => 'KeyMine' } },
);
1;
END
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/PNG.png a.png; cp $IMAGES/PDF.pdf a.pdf; cp $IMAGES/MIE.mie a.mie; cp $IMAGES/QuickTime.mov a.mov
exiftool -config c.config -NewEXIFTag=5 -NewRational='1/3 2.5 -7' -NewBits='three, zero' -NewHash='7 things' -NewName=x -NewUndef='abc' \
  -ImageDescription='Some Text' -GPSMine=-5 -NewIPTCTag='more than sixteen characters' -NewIPTCList=12 -NewIPTCList=123 a.jpg; echo $?
exiftool -config c.config -NewIPTCTag='sixteen' -NewIPTCList=123 -NewIPTCList=456 -NewHash=sixteen a.jpg; echo $?
exiftool -config c.config -a -G1 -H -NewEXIFTag -NewRational -NewBits -NewHash -NewUndef -ImageDescription -GPSMine -NewIPTCTag -NewIPTCList a.jpg
exiftool -config c.config -n -s -NewBits -NewHash -NewUndef -ImageDescription a.jpg
exiftool -u -a -G1 -H -exif:all -gps:all -iptc:all a.jpg
exiftool -config c.config -NewPngTag1=one -PngTwo='zwei ü' -NewPDFTag=x a.png a.pdf; echo $?
exiftool -config c.config -a -G1 -s -PNG:all -PDF:all a.png a.pdf
exiftool -config c.config -NewMieTag1='5(in)' a.mie; echo $?; exiftool -config c.config -NewMieTag1 a.mie; exiftool -config c.config -v3 -NewMieTag1 a.mie | grep -i -A3 newmie
exiftool -config c.config -NewItem=5 -CopyrightNew=x -KeyMine=y a.mov; echo $?; exiftool -config c.config -a -G1 -s -NewItem -CopyrightNew -KeyMine a.mov

### xmp-namespaces
cat > c.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::XMP::Main' => {
        xxx => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::xxx' } },
        yyy => { Name => 'yyy', SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::yyy' } },
    },
    'Image::ExifTool::XMP::xmp' => { NewXMPxmpTag => { Groups => { 2 => 'Author' } } },
);
my %sPoint = ( STRUCT_NAME => 'MyPoint', NAMESPACE => { 'pt' => 'http://ns.example.com/pt/' }, X => { Writable => 'real' }, Y => { Writable => 'real' }, Name => { Writable => 'lang-alt' } );
%Image::ExifTool::UserDefined::xxx = (
    GROUPS => { 0 => 'XMP', 1 => 'XMP-xxx', 2 => 'Image' },
    NAMESPACE => { 'xxx' => 'http://ns.myname.com/xxx/1.0/' },
    WRITABLE => 'string',
    NewXMPxxxTag1 => { Writable => 'lang-alt' },
    NewXMPxxxTag2 => { Groups => { 2 => 'Author' } },
    NewXMPxxxTag3 => { List => 'Bag' },
    NewXMPxxxTag4 => { List => 'Seq', Writable => 'integer' },
    NewXMPxxxTag5 => { List => 'Alt', PrintConv => { a => 'Ape', b => 'Bear' } },
    Flag => { Writable => 'boolean', Name => 'MyFlag' },
    When => { Writable => 'date', Groups => { 2 => 'Time' }, PrintConv => '$self->ConvertDateTime($val)', PrintConvInv => '$self->InverseDateTime($val,undef,1)' },
    NewXMPxxxStruct => {
        FlatName => 'Str',
        Struct => {
            STRUCT_NAME => 'MyStruct',
            NAMESPACE => { 'myStruct' => 'http://ns.myname.com/myStruct/' },
            ItemOne => { Writable => 'string' },
            ItemTwo => { FlatName => 'Two', Writable => 'rational', List => 'Seq' },
            Points => { Struct => \%sPoint, List => 'Bag' },
        },
        List => 'Seq',
    },
);
%Image::ExifTool::UserDefined::yyy = (
    GROUPS => { 0 => 'XMP', 1 => 'XMP-yyy', 2 => 'Location' },
    NAMESPACE => 'yyy',
    'other' => { },
);
1;
END
cp $IMAGES/Writer.jpg a.jpg
exiftool -config c.config -NewXMPxxxTag1=Hello -NewXMPxxxTag1-de=Hallo -NewXMPxxxTag2=two -NewXMPxxxTag3=a -NewXMPxxxTag3=b -NewXMPxxxTag4=1 -NewXMPxxxTag4=x \
  -NewXMPxxxTag5=Bear -MyFlag=yes -When='2020:01:02 03:04' -NewXMPxmpTag=n -other=o a.jpg; echo $?
exiftool -config c.config -NewXMPxxxStruct='[{ItemOne=1,ItemTwo=[1/3,0.5],Points=[{X=1.5,Y=2,Name-fr=Un},{X=3}]},{ItemOne=2,Nope=3}]' a.jpg; echo $?
exiftool -config c.config -a -G1 -s -xmp:all a.jpg
exiftool -config c.config -a -G1 -s -struct -xmp:all a.jpg
exiftool -config c.config -j -struct -G2 -xmp:all a.jpg
exiftool -a -G1 -s -xmp:all a.jpg
exiftool -config c.config -StrItemOne=9 -StrTwo+=7 -StrPointsX=8 a.jpg; echo $?
exiftool -config c.config -X -xmp-xxx:all a.jpg
exiftool -config c.config -o b.xmp -tagsfromfile a.jpg -xmp-xxx:all; exiftool -config c.config -s -xmp-xxx:all b.xmp
exiftool -config c.config -listw -xmp-xxx:all; exiftool -config c.config -listx -xmp-yyy:all

### shortcuts-options-lenses
cat > c.config <<'END'
%Image::ExifTool::UserDefined::Shortcuts = (
    MyShortcut => ['exif:createdate','exposuretime','aperture'],
    MyAlias => 'FocalLengthIn35mmFormat',
    Common => ['Model', '-FNumber', 'MyShortcut'],
);
%Image::ExifTool::UserDefined::Options = (
    CoordFormat => '%.6f', Duplicates => 1, GeoMaxHDOP => 4, RequestAll => 3, DateFormat => '%d.%m.%Y %H:%M', Exclude => ['-ISO', 'FileSize'],
    MissingTagValue => 'n/a', ListSep => ' + ',
);
@Image::ExifTool::UserDefined::Arguments = ( '-api', 'largefilesupport=1', '-G1' );
@Image::ExifTool::UserDefined::Lenses = ( 'Sigma 50mm f/1.4 Art', 'Canon EF 35-80mm f/4-5.6', );
%Image::ExifTool::UserDefined::Lenses = ( '4.1' => 'Sigma something', );
1;
END
exiftool -config c.config -MyShortcut -MyAlias $IMAGES/Canon.jpg $IMAGES/Nikon.jpg
exiftool -config c.config -Common -lensid -lens -isO -filesize $IMAGES/Canon.jpg
exiftool -config c.config -gps:all -composite:gpsposition -keywords $IMAGES/GPS.jpg $IMAGES/ExifTool.jpg
exiftool -config c.config -p '$gpslatitude $nope $keywords $createdate' $IMAGES/GPS.jpg $IMAGES/ExifTool.jpg
exiftool -config c.config -d %Y -createdate $IMAGES/Canon.jpg; exiftool -config c.config -list | tail -3; exiftool -config c.config -s3 -lensid -v0 $IMAGES/*.jpg

### file-types
cat > c.config <<'END'
%Image::ExifTool::UserDefined::FileTypes = (
    XXX => { BaseType => 'TIFF', MIMEType => 'image/x-xxx', Description => 'My XXX file type' },
    YYY => { Magic => '....YYYY', MIMEType => 'application/yyy', Description => 'Y files' },
    ZZZ => { BaseType => 'JPEG', Writable => 0 },
    JPG => 'PNG',
    QQQ => 'YYY',
);
1;
END
cp $IMAGES/ExifTool.tif a.xxx; cp $IMAGES/Writer.jpg a.zzz; printf '1234YYYY and more' > a.yyy; printf '1234YYYY' > a.dat; cp a.yyy a.qqq; printf 'x' > b.yyy
exiftool -config c.config -FileType -FileTypeExtension -MIMEType -Error -Warning -ImageWidth a.xxx a.zzz a.yyy a.dat a.qqq b.yyy
exiftool -config c.config -Artist=me a.xxx a.zzz a.yyy; echo $?
exiftool -config c.config -ext yyy -FileType -r .; exiftool -config c.config -listf; exiftool -config c.config -listwf; exiftool -config c.config -listr
exiftool -config c.config -FileType a.xxx -v1 | grep -v Date

### change-tables
cat > c.config <<'END'
use strict;
use Image::ExifTool qw(:DataAccess :Utils);
require Image::ExifTool::Exif;
require Image::ExifTool::Canon;
my $main = \%Image::ExifTool::Exif::Main;
$Image::ExifTool::Exif::Main{0x829a}{PrintConv} = '"$val seconds"';
$$main{0x829d}{Name} = 'FStop';
$$main{0x010f} = { Name => 'Make', Description => 'Maker', ValueConv => 'lc $val' };
delete $$main{0x0110};
$Image::ExifTool::Canon::canonLensTypes{26} = 'My favourite lens';
$Image::ExifTool::Canon::Main{0x7}{Notes} = 'x';
$Image::ExifTool::Composite{'Exif-Aperture'}{PrintConv} = '"f$val"' if $Image::ExifTool::Composite{'Exif-Aperture'};
my $old = \&Image::ExifTool::Exif::PrintExposureTime;
{ no warnings 'redefine'; *Image::ExifTool::Exif::PrintFNumber = sub { "F$_[0]" }; }
$Image::ExifTool::fileTypeLookup{FOO} = ['JPEG', 'Foo picture'];
$Image::ExifTool::mimeType{FOO} = 'image/foo';
1;
END
exiftool -config c.config -a -G1 -exif:all $IMAGES/Canon.jpg
exiftool -config c.config -s -Make -Model -FNumber -FStop -LensType -Aperture -ExposureTime -ShutterSpeed $IMAGES/Canon.jpg
cp $IMAGES/Writer.jpg a.foo; exiftool -config c.config -FileType -MIMEType a.foo; exiftool -config c.config -listx -Canon:all | grep -A2 "'26'"
cp $IMAGES/Writer.jpg a.jpg; exiftool -config c.config -FStop=4 -Make=ABC -ExposureTime=5 a.jpg; echo $?; exiftool -s -exif:all a.jpg

### change-file-types
cat > a.config <<'END'
$Image::ExifTool::fileTypeLookup{FOO} = 'JPG';
$Image::ExifTool::mimeType{JPEG} = 'image/pjpeg';
push @{$Image::ExifTool::noWriteFile{JPEG}}, 'FOO';
%Image::ExifTool::UserDefined::FileTypes = (ABC => { BaseType => 'FOO' });
1;
END
cat > b.config <<'END'
$Image::ExifTool::magicNumber{JPEG} = 'GIF';
$Image::ExifTool::fileTypeLookup{FOO} = ['JPEG', 'Foo picture'];
1;
END
cp $IMAGES/Writer.jpg a.foo; cp a.foo a.jpg; cp a.foo a.abc; cp a.foo a
for c in a b; do
  exiftool -config $c.config -FileType -MIMEType -FileTypeExtension -Make a.foo a.jpg a.abc a
  exiftool -config $c.config -Make=ABC a.foo a.jpg a.abc a; echo $?; exiftool -Make a.foo a.jpg a.abc a
  exiftool -config $c.config -listf | grep -o 'FO[^ ]*'; exiftool -config $c.config -listwf | grep -o 'FO[^ ]*'
done

### functions
cat > c.config <<'END'
use strict;
use warnings;
use Time::Local;
use POSIX qw(floor strftime);
use List::Util qw(max min sum first reduce);
use Image::ExifTool;
sub Weekday($) {
    my $val = shift;
    return undef unless $val =~ /^(\d{4}):(\d\d):(\d\d)/;
    my @days = qw(Sun Mon Tue Wed Thu Fri Sat);
    my $t = eval { timegm(0, 0, 12, $3, $2 - 1, $1) } or return "bad date: $@";
    return $days[(gmtime $t)[6]];
}
sub Image::ExifTool::UserDefined::Ratio { my ($w, $h) = @_; my ($x, $y) = ($w, $h); ($x, $y) = ($y, $x % $y) while $y; return sprintf '%d:%d', $w / $x, $h / $x }
{
    package My::Counter;
    my $n = 0;
    sub new { my ($class, %args) = @_; return bless { start => 10, %args }, $class }
    sub next { my $self = shift; return $$self{start} + $n++ }
    sub DESTROY { }
}
my $counter = My::Counter->new(start => 100);
my %cache;
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Composite' => {
        Weekday => { Require => 'DateTimeOriginal', ValueConv => 'Weekday($val)' },
        Weekday2 => { Require => 'DateTimeOriginal', ValueConv => \&Weekday },
        AspectRatio => { Require => 'ImageSize', ValueConv => 'my @a = split /[ x]/, $val; Image::ExifTool::UserDefined::Ratio(@a)' },
        Number => { Require => 'FileName', ValueConv => sub { $counter->next } },
        Cached => { Require => 'FileType', ValueConv => sub { my $v = shift; my $t = ref $v ? $$v[0] : $v; return ++$cache{$t} . " $t" } },
        Stats => { Require => 'Megapixels', Desire => { 1 => 'ISO', 2 => 'FocalLength' },
            ValueConv => sub { my @v = grep { defined and /^[\d.]+/ } map { s/ .*//r } grep defined, @{$_[0]}; return join ',', max(@v), min(@v), sum(@v), scalar(@v), first { $_ > 5 } @v } },
        Formatted => { Require => 'DateTimeOriginal', ValueConv => q{
            my @t = $val =~ /\d+/g or return undef;
            $t[1] -= 1; $t[0] -= 1900;
            return POSIX::strftime('%A, %d %B %Y (%j)', @t[5,4,3,2,1,0]);
        } },
    },
);
sub Image::ExifTool::MyMethod { my ($self, $x) = @_; return $$self{FILENAME} ? "method $x" : '' }
1;
END
exiftool -config c.config -s -G1 -Weekday -Weekday2 -AspectRatio -Number -Cached -Stats -Formatted $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/ExifTool.jpg $IMAGES/PNG.png
exiftool -config c.config -p '${filename;$_ = Weekday("2020:02:29")} ${filename;$_ = $self->MyMethod($_)}' $IMAGES/Canon.jpg
exiftool -config c.config -if 'Weekday($datetimeoriginal) eq "Mon"' -filename $IMAGES/*.jpg
exiftool -config c.config '-comment<${datetimeoriginal;$_ = Weekday($_)} $number' -o a.jpg $IMAGES/Canon.jpg; exiftool -comment a.jpg

### end-blocks
cat > a.config <<'END'
END { print "1: $?\n"; $? = 5 }
END { print "2: $?\n" }
print "loading\n";
sub END { print "3\n" }
%Image::ExifTool::UserDefined = ('Image::ExifTool::Composite' => { Number => { Require => 'Make', ValueConv => '++$main::count' } });
END { print "count=$main::count\n" }
1;
END
cat > die.config <<'END'
END { print "end\n" }
die "not good\n";
END
cat > exit.config <<'END'
END { print "end $?\n" }
exit 3;
END
cat > end-die.config <<'END'
END { print "last\n" }
END { print "die now\n"; die "in end\n" }
END { print "first\n" }
1;
END
cat > end-exit.config <<'END'
END { print "last $?\n" }
END { print "first\n"; exit 7 }
1;
END
I=$IMAGES/Canon.jpg
exiftool -config a.config -number -make $I $I $IMAGES/Nikon.jpg; echo $?
exiftool -config a.config -ver; echo $?
exiftool -config a.config -nosuch $I; echo $?
exiftool -config a.config -if 0 $I; echo $?
exiftool -config a.config nofile.jpg; echo $?
exiftool -config a.config -s3 -make -execute -number $I; echo $?
exiftool -config a.config -p '${make;exit 4}' $I; echo $?
exiftool -config die.config -ver; echo $?
exiftool -config exit.config -ver; echo $?
exiftool -config end-die.config -ver
exiftool -config end-exit.config -ver; echo $?

### loaded-files
cat > c.config <<'END'
END { print join(' ', sort map { s{^Image/ExifTool/}{}; $_ } grep m{^Image/ExifTool/}, keys %INC), "\n" }
1;
END
t() { echo "== $*"; exiftool -config c.config "$@"; }
t -ver
t -s -make $IMAGES/Canon.jpg
t -s -make $IMAGES/PDF.pdf
t -s -make $IMAGES/PNG.png
t -s -comment $IMAGES/GIF.gif
t -s -title $IMAGES/DjVu.djvu
t -s -lang de -make $IMAGES/Nikon.jpg
t -s -common $IMAGES/XMP.jpg
t -s -charset latin -artist $IMAGES/ExifTool.jpg
t -s -ee -make $IMAGES/QuickTime.mov
t -listd
t -listf
t -comment=x -o a.gif $IMAGES/GIF.gif
t -exif:make=x -o a.png $IMAGES/PNG.png
t -title=x -o a.pdf $IMAGES/PDF.pdf
t -iptc:city=x -o a.jpg $IMAGES/Canon.jpg
t -canon:ownername=x -o b.jpg $IMAGES/Canon.jpg
t -xmp:title=x -o c.jpg $IMAGES/Canon.jpg
t -all= -o d.jpg $IMAGES/Canon.jpg
t -tagsfromfile $IMAGES/Nikon.jpg -make -o e.jpg $IMAGES/Canon.jpg

### config-ends-of-lines
# (layers for the ends of lines, and the names of file handles in messages)
cat > c.config <<'END'
use strict; use warnings; no warnings 'once';
use Symbol; use IO::File; use IO::Handle;
my $f = "lines.txt";
open my $o, '>:crlf', $f or die; print $o "one\ntwo\r\n"; binmode $o; print $o "three\n"; binmode $o, ':crlf'; print $o "four\n\n"; close $o;
sub show { my $s = shift; $s =~ s/([\r\n])/$1 eq "\r" ? '\r' : '\n'/ge; print "$s\n" }
open my $i, '<', $f or die; { local $/; show(scalar <$i>) } close $i;
open $i, '<:crlf', $f or die; while (<$i>) { show("$.: $_") } close $i;
open $i, '<', $f or die; binmode($i, ':crlf'); my $n = read($i, my $b, 100); show("$n $b"); close $i;
open $i, '<:raw:crlf', $f or die; my @l = <$i>; show(join '|', @l); close $i;
print defined(binmode NEVER) ? "yes\n" : "no\n";
print defined(binmode $i) ? "yes\n" : "no\n";
print "result: ", binmode(STDOUT), "\n"; binmode STDOUT, ':crlf'; print "dos\n"; binmode STDOUT; print "unix\n";
our $global; my (@a, %h); our (@b, %g); my $s = {};
open $global, '<', $f; open $a[0], '<', $f; open $h{x}, '<', $f; open $b[1], '<', $f; open $g{y}, '<', $f; open $$s{z}, '<', $f; open F, '<', $f;
my ($p, $q) = (gensym, gensym); my $r = IO::File->new($f, 'r'); open $q, '<', $f;
for ($global, $a[0], $h{x}, $b[1], $g{y}, $$s{z}, \*F, $p, $q, $r) { close $_; my $l = <$_>; print $_ "x"; binmode $_; print *$_, "\n" }
STDOUT->binmode(':crlf'); print "a\n"; STDOUT->binmode; print "b\n";
closedir NEVER; opendir my $d, 'nosuch'; closedir $d;
1;
END
exiftool -config c.config -ver
printf 'use warnings;\r\nmy $s = "one\r\ntwo";\r\nprint length($s), "\\n";\r\nprint <<A;\r\nx\r\nA\r\n1;\r\n' > dos.config
exiftool -config dos.config -ver | od -c

### config-other-programs
# (Perl starts them without a shell if there are no special characters)
cp $IMAGES/Canon.jpg a.jpg
cat > c.config <<'END'
use warnings; no warnings 'once';
my $r = system("nosuch x"); print "$r $?\n";
my $o = `nosuch y`; print defined $o ? "def" : "undef", " $? $!\n";
my @l = `nosuch y`; print scalar(@l), "\n";
open(F, "nosuch z|") or print "failed $!\n";
open(F, "|nosuch z") or print "failed $!\n";
open(F, "-|", "nosuch", "z") or print "failed $!\n";
{ no warnings; system("nosuch q"); }
{ local $SIG{__WARN__} = sub { print "handler @_" }; system("nosuch w"); { exec("nosuch v") } }
$o = `nosuch 2>&1`; print defined $o ? "def" : "undef", " $?\n";
{ exec "nosuch u" }
print "end\n"; 1;
END
exiftool -config c.config -ver
for x in 'system("exit 3")' 'system("nosuch","x")." $? $!"' '`nosuch x`;$_ .= " $? $!"' 'system("sh -c \"exit 3\"")' 'system("nosuch x; true")' \
  'open(F,"nosuch x;|") ? "ok" : "failed"; close F; $_ .= " $?"' 'system("A=5 sh -c \"exit 4\"")' 'system(". ./x")' 'system("exec sh -c true")' \
  'system("echo a b  c 2>&1")' 'system("  echo   x	y  ")' 'system("")." $?"' 'join "|", `printf "a\nb"`' 'system("echo a >&2")' \
  'open(F,"|cat") ? do { print F "hi\n"; close F; "ok $?" } : "failed"' 'open(F,"-|","echo","a","b") ? <F> : "failed $!"' 'exec("nosuch"); $_ = "after $!"'
do
  echo "$x"; exiftool -p "\${make;\$_ = $x}" a.jpg 2>&1
done
exiftool -if 'system("nosuch x") or 1' -s -Make a.jpg

### config-from-a-pipe
# (ExifTool evaluates it as a string, where its "use strict" applies)
c() { echo "== $1"; printf "$1" | exiftool -config - -s -Make -MyMake -CreateDate $IMAGES/Canon.jpg; echo $?; }
c '$x = 1; print "pipe\\n";\n'
c 'my $x = 1; print "pipe $x\\n";\n'
c '%%Image::ExifTool::UserDefined::Options = (DateFormat => "%%%%Y"); 0;\n'
c '%%Image::ExifTool::UserDefined = ("Image::ExifTool::Composite" => { MyMake => { Require => "Make", ValueConv => q{"my $val"} } });'
c 'sub foo { 5 } print __PACKAGE__, " ", foo(), " ", __FILE__, "\\n"; warn "x"; die "y"'
c 'nosuch;'
c '1 +'
c '1 +\r\n'
c '1; $y;\n'
c 'my $r = "main::x"; print $$r;'
c ''
printf '%%Image::ExifTool::UserDefined::Shortcuts = (Two => ["Make", "Model"]);' > a.config
printf '%%Image::ExifTool::UserDefined::Shortcuts = (%%Image::ExifTool::UserDefined::Shortcuts, One => ["ISO"]);' | exiftool -config a.config -config - -s -one -two $IMAGES/Canon.jpg

### references-to-references
# (only references to simple values are binary data. Addresses in memory are different every time.)
cat > a.config <<'EOF'
%Image::ExifTool::UserDefined = ( 'Image::ExifTool::Composite' => {
  RefA => { Require => 'FileName', RawConv => 'my $x = "abc"; my $copy = \$x; \$copy' },
  RefB => { Require => 'FileName', ValueConv => 'my $x = "abc"; my $copy = \$x; \$copy', PrintConv => 'ref $val' },
  RefC => { Require => 'FileName', RawConv => '$$self{QQ} = "abc"; my $c = \$$self{QQ}; \$c', PrintConv => 'ref $val' },
  RefD => { Require => 'FileName', ValueConv => '\[1]' },
  RefE => { Require => 'FileName', ValueConv => '\{a=>1}' },
  RefF => { Require => 'FileName', ValueConv => '\"abc"' },
  RefG => { Require => 'FileName', ValueConv => 'my $c = \"abc"; [\$c, "x", \"abc"]' },
} );
1;
EOF
r() { exiftool -config a.config "$@" $IMAGES/XMP.xmp | sed 's/0x[0-9a-f]*/0x/g'; }
for o in "" -j -X -php -b "-j -b" "-n -T" "-X -l" -csv "-sep x" "-l -j" "-D -t -s" -ec "-api Filter=s/a/b/" \
  -struct "-struct -j" "-struct -X" -v2; do echo "[$o]"; r $o -Ref\*; done
for o in -b -s -struct; do r $o -p '$RefA/$RefD/$RefF/$RefG'; done
r -if '$RefA =~ /^REF/' -RefB

### function-for-warnings
# (it gets the warnings that ExifTool doesn't catch. The position in the code isn't part of the messages here.)
cat > a.config <<'EOF'
$SIG{__WARN__} = sub { my $w = shift; $w =~ s{( at \S.* line \d+.*)?\n?$}{}s; print "W: $w\n"; };
%Image::ExifTool::UserDefined = ( 'Image::ExifTool::Composite' => {
  WarnA => { Require => 'FileName', ValueConv => 'my $x; $x + 1' },
  WarnB => { Require => 'FileName', RawConv => '"a" * 2', PrintConv => '$val . undef' },
  WarnC => { Require => 'FileName', ValueConv => sub { my $v; return "c$v" } },
  WarnD => { Require => 'FileName', Condition => 'my $x; $x == 0', ValueConv => '1' },
  WarnE => { Require => 'FileName',
    ValueConv => 'warn "own\n"; local $SIG{__WARN__} = sub { print "L: ", $_[0] =~ /^(.*) at / }; my $x; $x . "e"' },
} );
1;
EOF
r() { exiftool -config a.config "$@"; }
r -Warn\* $IMAGES/XMP.xmp
r -j -Warn\* $IMAGES/XMP.xmp
r -if '$WarnA' -Warn\* $IMAGES/XMP.xmp
r -if '$WarnD + undef' -FileName $IMAGES/XMP.xmp
r -p '$WarnA;$WarnB' $IMAGES/XMP.xmp
r -api 'Filter=$_ .= undef' -Warn\* $IMAGES/XMP.xmp
r -validate -Warning $IMAGES/XMP.xmp

### warnings-about-damaged-files
# (Perl's warnings about values that are missing or aren't numbers)
cat > a.config <<'EOF'
$SIG{__WARN__} = sub { my $w = shift; $w =~ s{( at \S.* line \d+.*)?\n?$}{}s; print "W: $w\n"; };
1;
EOF
perl $TOOLS/archives.pl $CORPUS d lnk/noid lnk/item02 ole/page_text2 ole/page_none ole/deep300 7z/trunctime
# (an X3F file of version 2 without data, and a Google image whose second part has no valid length)
perl -e 'print "FOVb", pack("V", 0x20000), "\0" x 32, pack("V6", 0, 64, 48, 0, 0, 0), "\0" x 160, pack("V", 0)' > d/a.x3f
exiftool -q -XMP-GContainer:ContainerDirectory='[{Item={Mime=image/jpeg,Semantic=Primary}},{Item={Mime=image/jpeg,Semantic=GainMap,Length=999}}]' -o b.jpg $IMAGES/Writer.jpg
for n in abc 9.x 0x9; do (sed "s/>999</>$n</" b.jpg; cat $IMAGES/Writer.jpg) > d/google_$n.jpg; done
for f in $(find d -type f | sort); do echo "== $f"; exiftool -config a.config -q -FileType $f; done
rm -r d
