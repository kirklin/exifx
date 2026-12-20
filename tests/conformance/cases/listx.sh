# The list of all tags in XML format.

### all
exiftool -listx | cksum
exiftool -listx | head -40

### flags
exiftool -f -listx | cksum
exiftool -s -listx | cksum
exiftool -f -s -listx | cksum

### languages
for i in de ja zh_cn; do exiftool -lang $i -listx | cksum; done
exiftool -lang de -f -listx -exif:all | cksum
exiftool -lang xx -listx -gps:all | head -20

### groups
for i in exif xmp makernotes quicktime:author; do exiftool -listx "-$i:all" | cksum; done
exiftool -listx -gps:time:all

### group-patterns
for i in time:all 'xmp-.*' 'e.if' nosuch ::gps; do exiftool -listx "-$i:all" | cksum; done

### options
exiftool -listx -gps -iptc:all
exiftool -listx -xmp:title
exiftool -s -listx -xmp-dc:all

### user-defined
cat > a.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Exif::Main' => {
        0xd000 => { Name => 'NewTag', Writable => 'int16u', Count => 2, PrintConv => { 1 => 'One', 10 => 'Ten', 2 => 'T & <o>', -1 => 'None' } },
        0xd001 => { Name => 'HiddenTag', Hidden => 1, Writable => 'string' },
        0xd002 => { Name => 'HiddenValues', Hidden => '', Writable => 'string', PrintConv => { 1 => 'One' } },
        0xd003 => { Name => 'WithDescription', Description => 'A "new" tag', Format => 'undef[4]', PrintConv => [ { 0 => 'a' }, { b => 'B', a => 'A' } ] },
        0xd004 => 'OnlyName',
        0xd005 => { Name => 'NoGroup2', Groups => { 0 => 'X', 1 => 'Y', 2 => 'Z' }, List => 'Bag', Avoid => 1, Unknown => 1, Binary => 1, Permanent => 1, Mandatory => 1, Protected => 1 },
    },
    'Image::ExifTool::Composite' => {
        NewComposite => { Require => 'ISO', ValueConv => '$val[0]', PrintConv => { 1 => 'One' } },
    },
);
%Image::ExifTool::UserDefined::xyz = (
    GROUPS => { 0 => 'XMP', 1 => 'XMP-xyz', 2 => 'Other' }, NAMESPACE => { 'xyz' => 'http://ns.example.com/xyz/' }, WRITABLE => 'string',
    Person => { Struct => { NAMESPACE => { 'xyz' => 'http://ns.example.com/xyz/' }, Name => {}, Age => { Writable => 'integer', PrintConv => { 1 => 'baby' } } }, List => 'Seq' },
);
%Image::ExifTool::UserDefined = (%Image::ExifTool::UserDefined, 'Image::ExifTool::XMP::Main' => { xyz => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::xyz' } } });
1;
END
exiftool -config a.config -f -listx -exif:all | grep -A12 "id='5324[89]'\|id='5325[0-9]'"
exiftool -config a.config -f -listx -composite:all | grep -A8 NewComposite
exiftool -config a.config -f -listx -xmp-xyz:all
exiftool -config a.config -listx | cksum
