# Configuration files with tables of their own: every kind of entry that ProcessBinaryData, GetTagTable,
# AddCompositeTags and BuildCompositeTags know.

### binary-data-formats
cat > c.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Exif::Main' => {
        0xd000 => { Name => 'VarData', Writable => 'undef', SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::Var' } },
        0xd001 => { Name => 'FixData', Writable => 'undef', SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::Fix' } },
        0xd002 => { Name => 'BadFormat', SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::BadFormat' } },
        0xd003 => { Name => 'SubData', SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::Sub' } },
    },
);
%Image::ExifTool::UserDefined::Var = (
    PROCESS_PROC => \&Image::ExifTool::ProcessBinaryData,
    GROUPS => { 0 => 'Mine', 1 => 'Var', 2 => 'Image' },
    0 => { Name => 'First', Format => 'int8u' },
    1 => { Name => 'VarString', Format => 'var_string' },
    2 => { Name => 'VarPString', Format => 'var_pstring' },
    3 => { Name => 'VarArray', Format => 'var_int16u[$val{0}]' },
    4 => { Name => 'VarUString', Format => 'var_ustring' },
    5 => { Name => 'VarPStr32', Format => 'var_pstr32' },
    6 => { Name => 'VarUStr32', Format => 'var_ustr32' },
    7 => { Name => 'VarInt16u', Format => 'var_int16u', Binary => 1 },
    8 => { Name => 'VarUe7', Format => 'var_ue7' },
    9 => { Name => 'Last', Format => 'int8u' },
    10 => { Name => 'Missing', Format => 'var_string' },
);
%Image::ExifTool::UserDefined::Fix = (
    PROCESS_PROC => \&Image::ExifTool::ProcessBinaryData,
    WRITE_PROC => \&Image::ExifTool::WriteBinaryData,
    CHECK_PROC => \&Image::ExifTool::CheckBinaryData,
    WRITABLE => 1,
    FORMAT => 'int16u',
    FIRST_ENTRY => 0,
    0 => 'One',
    1 => { Name => 'Two', Format => 'int8u[2]' },
    '1.1' => { Name => 'HighBits', Format => 'int8u', Mask => 0xf0, PrintConv => { 3 => 'Three', 4 => 'Four' } },
    '1.2' => { Name => 'LowBits', Format => 'int8u', Mask => 0x0f },
    2 => { Name => 'Hooked', Hook => '$varSize += 2' },
    3 => { Name => 'AfterHook', Format => 'int32u' },
    5 => { Name => 'WrongCount', Format => 'int8u[$val{99} . "x" x 0]' },
    6 => { Name => 'Fails', Format => 'int8u[die "no count\n"]' },
    7 => { Name => 'Negative', Format => 'int8u[-1]' },
    8 => { Name => 'Condition', Condition => '$$valPt =~ /^A/', Format => 'string[4]' },
    10 => { Name => 'PStr', Format => 'pstring' },
    -2 => { Name => 'FromEnd', Format => 'int16u' },
    -100 => { Name => 'BeforeStart' },
);
%Image::ExifTool::UserDefined::BadFormat = (
    PROCESS_PROC => \&Image::ExifTool::ProcessBinaryData,
    FORMAT => 'int99u',
    0 => 'Zero',
    1 => { Name => 'Bad', Format => 'int77u' },
    2 => 'Rest',
);
%Image::ExifTool::UserDefined::Sub = (
    PROCESS_PROC => \&Image::ExifTool::ProcessBinaryData,
    0 => { Name => 'Offset', Format => 'int8u' },
    1 => { Name => 'AtOffset', Format => 'int8u', SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::Fix', Start => '$dirStart + $val' } },
    2 => { Name => 'Zero', Format => 'int8u', SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::Fix', Start => '$dirStart + $val' } },
    3 => { Name => 'Inside', SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::Fix', Start => 1 } },
);
1;
END
perl $TOOLS/blocks.pl a.tif 'exif("II", 0x10f => "Make",
  0xd000 => \("\x02hello\0\x03abc" . pack("v2", 258, 772) . "h\0i\0\0\0" . "\x02\0\0\0xy" . "\x01\0\0\0z\0" . "\x03\0ABC" . "\x81\x05" . "\x63"),
  0xd001 => \(pack("vC2vvVv", 7, 0x34, 9, 55, 99, 123456, 1) . "abcdefgABCD\x03xyzrest-of-it" . pack("v", 4321)),
  0xd002 => \("abcdef"),
  0xd003 => \("\x04\x00\x05" . "\x08\x01" x 20))'
for o in '' -u -U -n '-v2' '-v3' -b -H '-b -j' -htmlDump '-api SaveBin -b' '-x LowBits' '-fix:all' '-Hooked' '-validate -warning -a'; do
  echo "== $o"; exiftool -config c.config -a -G1 -s -x System:all $o a.tif | grep -v 'Date = '
done
perl $TOOLS/blocks.pl b.tif 'exif("MM", 0xd000 => \("\x02hello"), 0xd001 => \("\0"), 0xd002 => \(""), 0xd003 => \("\x80\x90"))'
perl $TOOLS/blocks.pl c.tif 'exif("MM", 0xd000 => \("\x40no end"), 0xd001 => \("\0\1\2\3"), 0xd003 => \("\x01"))'
exiftool -config c.config -a -G1 -s -x System:all -U b.tif c.tif; exiftool -config c.config -v3 b.tif | grep -v 'Date = '
for t in -One=5 '-Two=1 2' -Two=1 -HighBits=Four -HighBits=9 -HighBits=5 -LowBits=17 -LowBits=3 -Hooked=1 -AfterHook=77 -Condition=Axyz -Condition=toolong -PStr=ab -One= -Fix:all= '-One+=1' '-One-=7' -One=x -One=70000 -WrongCount=5 -Fails=5; do
  echo "== $t"; exiftool -config c.config -o new.tif "$t" a.tif; exiftool -config c.config -a -s -fix:all new.tif; rm -f new.tif
done

### binary-data-with-members
cat > c.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Exif::Main' => {
        0xd000 => { Name => 'VarData', Writable => 'undef', SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::Var' } },
        0xd001 => { Name => 'Based', Writable => 'undef', SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::Outer' } },
    },
);
my %rw = ( PROCESS_PROC => \&Image::ExifTool::ProcessBinaryData, WRITE_PROC => \&Image::ExifTool::WriteBinaryData, CHECK_PROC => \&Image::ExifTool::CheckBinaryData, WRITABLE => 1 );
%Image::ExifTool::UserDefined::Var = ( %rw,
    DATAMEMBER => [ 0, 1, 2, 3, 4, 5, 6 ],
    0 => { Name => 'First', DataMember => 'FirstOne', RawConv => '$$self{FirstOne} = $val' },
    1 => { Name => 'VarString', Format => 'var_string' },
    2 => { Name => 'VarArray', Format => 'var_int16u[2]' },
    3 => { Name => 'VarLarge', Format => 'var_undef[3]', LargeTag => 1, Binary => 1 },
    4 => { Name => 'VarPString', Format => 'var_pstring' },
    5 => { Name => 'Hooked', Hook => '$varSize += 1; $format = "int16u"' },
    6 => { Name => 'VarInt16u', Format => 'var_int16u' },
    7 => { Name => 'After', Format => 'int16u' },
    9 => { Name => 'AfterThat', Format => 'string[4]', Condition => '$$self{FirstOne} > 2' },
    -3 => { Name => 'NearEnd', Condition => '$$valPt =~ /^y/', Writable => 0 },
    -300 => { Name => 'TooFar', Condition => '1', Writable => 0 },
    13 => [ { Name => 'IfA', Condition => '$$self{FirstOne} == 1' }, { Name => 'IfB', Condition => '$$self{FirstOne} == 3' } ],
);
%Image::ExifTool::UserDefined::Outer = ( %rw,
    0 => { Name => 'Inner', Format => 'undef[6]', SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::Inner', Base => '$start + 2' } },
    6 => { Name => 'Fixed', Format => 'fixed16u' },
    8 => { Name => 'FixedSigned', Format => 'fixed16s' },
    10 => { Name => 'Fixed32', Format => 'fixed32u' },
    14 => { Name => 'Fixed32s', Format => 'fixed32s' },
    18 => { Name => 'Extended', Format => 'extended' },
);
%Image::ExifTool::UserDefined::Inner = ( %rw, 0 => { Name => 'PreviewStart', Format => 'int32u', IsOffset => 1 }, 4 => { Name => 'Ratio', Format => 'rational32u', SetBase => 1 }, 5 => 'Outside' );
1;
END
perl $TOOLS/blocks.pl a.tif 'exif("II", 0x10f => "Make", 0xd000 => \("\x03text\0" . pack("v2", 5, 6) . "ABC" . "\x02pq" . "\x07\x08\x09" . "\x02\0ZZ" . pack("v", 99) . "last" . "more" . "xyz"),
  0xd001 => \(pack("V", 100) . "\1\2" . pack("v", 640) . pack("v", 65000) . pack("VV", 98304, 4294868992) . "\x40\x02\xc8\0\0\0\0\0\0\0"))'
perl $TOOLS/blocks.pl b.tif 'exif("MM", 0x10f => "Make", 0xd000 => \("\x01no end of this"), 0xd001 => \(pack("N", 100) . "\1\2\3\4\5"))'
for f in a.tif b.tif; do
  for o in '' -U -v3 '-x VarLarge' '-n -G0:1:4' -htmlDump; do echo "== $f $o"; exiftool -config c.config -a -G1 -s -x System:all $o $f | grep -v 'Date = '; done
  for t in -First=9 -VarString=longer -VarString=ab '-VarArray=1 2' -VarLarge=xyz -VarPString=x -Hooked=2 -Hooked=300 -VarInt16u=q -After=1 -AfterThat=abc -AfterThat=abcd -IfA=1 -IfB=2 -Fixed=1.5 -FixedSigned=-2.25 -Fixed32=3.125 -Fixed32s=-1.5 -Extended=4 \
    -PreviewStart=5 -Ratio=1/3 '-First=1 -IfA=5 -After=3 -Fixed=300 -AfterThat=zzz'; do
    echo "== $f $t"; exiftool -config c.config -v2 -o new.tif $t $f; exiftool -config c.config -a -s -var:all -outer:all -inner:all new.tif; rm -f new.tif
  done
done

### tables-without-entries
cat > c.config <<'END'
package My::Module;
%My::Module::Main = ( 0x1 => 'FirstTag', 0x2 => { }, 0x3 => { Name => 'x' }, 0x4 => { Name => '9lives' }, 0x5 => { Name => 'With space!' }, 0x6 => { Name => 'sub' } );
%My::Module::Other = ( PROCESS_PROC => \&Image::ExifTool::ProcessBinaryData, INIT_TABLE => sub { my $t = shift; $$t{1} = 'FromInit' }, AVOID => 1, 0 => 'Zero', 2 => { Name => 'Two', Flags => { Unknown => 1 } }, 3 => { Name => 'Three', Flags => ['Unknown', 'Binary'] }, 4 => { Name => 'Four', Flags => 'Unknown' } );
%My::Module::Prefix = ( PROCESS_PROC => \&Image::ExifTool::ProcessBinaryData, TAG_PREFIX => 'Pre', FIRST_ENTRY => 0, 0 => 'Zero' );
package main;
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Exif::Main' => {
        0xd000 => { Name => 'MyDir', SubDirectory => { TagTable => 'My::Module::Main', ProcessProc => \&Image::ExifTool::Exif::ProcessExif } },
        0xd001 => { Name => 'MyOther', SubDirectory => { TagTable => 'My::Module::Other' } },
        0xd002 => { Name => 'MyPrefix', SubDirectory => { TagTable => 'My::Module::Prefix' } },
        0xd003 => { Name => 'NoTable', SubDirectory => { TagTable => 'My::Module::Missing' } },
        0xd004 => { Name => 'Flagged', Writable => 'int16u', Flags => { List => 1, Unknown => 0, Count => -1 } },
        0xd005 => { Writable => 'string' },
        0xd006 => 'JustName',
        0x10f => { Name => 'OtherMake', Writable => 'string', Groups => { 2 => 'Camera' } },
    },
    'My::Module::Main' => { 0x7 => { Name => 'Seventh', PrintConv => '"<$val>"' }, 0x1 => { Name => 'Replaced', Groups => { 1 => 'G1' } } },
);
1;
END
# (the directories of @INC are different)
et() { exiftool -config c.config "$@" 2> err; sed 's/ (@INC contains.*//' err >&2; rm -f err; }
perl $TOOLS/blocks.pl a.tif 'exif("II", 0x10f => "Make", 0xd000 => \(ifd("II", 0, map { $_ => "v$_" } 1 .. 8)), 0xd001 => \("\1\2\3\4\5"), 0xd002 => \("\1\2\3"), 0xd003 => \("\1\2\3"), 0xd004 => "#5", 0xd005 => "text", 0xd006 => "name")'
for o in '' -u -U '-v3' -D '-U -H -G4:0:1:2:7' '-t' '-lang de' '-j -G -l'; do echo "== $o"; et -a -G0:1:2 -s -x System:all $o a.tif | grep -v 'Date = '; done
et -listx -my:all | head -60; et -listw -exif:all | tr ' ' '\n' | grep -i 'flagged\|tag\|just\|othermake'
for t in -Flagged=3 -Flagged+=4 -OtherMake=x -Make=y -JustName=z -Seventh=x '-Exif_0xd005=w' '-Tag53253=w' '-0xd005=w'; do echo "== $t"; et -o new.tif "$t" a.tif; et -a -s -ifd0:all new.tif; rm -f new.tif; done

### composite-tags
cat > c.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Composite' => {
        GROUPS => { 1 => 'MyGroup' },
        # tags with the names of others: the default is to replace them, or keep both
        Aperture => { Require => 'FNumber', ValueConv => '"mine $val[0]"' },
        ShutterSpeed => { Override => 0, Require => 'ExposureTime', ValueConv => '"both $val[0]"' },
        ImageSize => { Override => -1, Require => 'ImageWidth', ValueConv => '"never"' },
        Megapixels => { Override => 2, Require => 'ImageSize', ValueConv => '"my $val[0]"' },
        # these need each other
        CircleA => { Require => 'CircleB', ValueConv => '$val[0]' },
        CircleB => { Desire => 'CircleC', ValueConv => '1' },
        CircleC => { Desire => 'Composite:CircleA', ValueConv => '1' },
        # values that prevent a tag
        NotWithFlash => { Require => 'Make', Inhibit => 'Flash', ValueConv => '"no flash: $val[0]"' },
        NotWithOther => { Require => { 0 => 'Make' }, Desire => { 1 => 'ISO' }, Inhibit => { 2 => 'Composite:Later' }, ValueConv => 'defined $val[1] ? "$val[0] $val[1]" : $val[0]' },
        Later => { Require => 'Composite:NotWithFlash', ValueConv => '1' },
        # scalars and hashes
        Mixed => { Require => 'Make', Desire => { 0 => 'Model', 2 => 'ISO' }, Inhibit => 'NoSuchTag', ValueConv => 'join "|", map { defined $_ ? $_ : "undef" } @val' },
        Scalars => { Require => 'Make', Desire => 'Model', ValueConv => '"@val"' },
        # tags of other files
        FromOther => { Require => { 0 => 'File1:Make', 1 => 'Make' }, ValueConv => '"$val[0] and $val[1]"' },
        FromBoth => { Desire => { 0 => 'File1:Model', 1 => 'File2:Model', 2 => 'EXIF:File1:FNumber' }, ValueConv => 'join "|", map { defined $_ ? $_ : "undef" } @val' },
        WithDocs => { SubDoc => 1, Require => 'Make', Desire => { 1 => 'Main:Model', 2 => 'Doc1:Model' }, ValueConv => 'join "|", map { defined $_ ? $_ : "undef" } @val' },
        DocsOfDesired => { SubDoc => [1], Desire => { 0 => 'Make', 1 => 'XMP:Title' }, ValueConv => 'join "|", map { defined $_ ? $_ : "undef" } @val' },
        InGroup => { Groups => { 0 => 'GroupZero', 2 => 'Audio' }, Require => 'EXIF:IFD0:Make', ValueConv => '$val[0]' },
        Empty => { ValueConv => 'ref $val' },
        UndefinedValue => { Require => 'Make', ValueConv => 'undef' },
        Raw => { Require => 'Make', RawConv => '"raw " . ref $val', ValueConv => '"$val: $val[0]"' },
        'With-Dash' => { Require => 'Make', ValueConv => '$val' },
        lowercase => { Require => 'Make', ValueConv => '$val' },
        NoList => { Require => 'Subject', ValueConv => 'ref $val[0] ? scalar(@{$val[0]}) : $val[0]' },
        Binary => { Require => 'ThumbnailImage', ValueConv => '$val[0]', RawConv => 'ref $val[0] ? length ${$val[0]} : $val' },
    },
);
1;
END
for f in Canon.jpg Nikon.jpg ExifTool.jpg Writer.jpg XMP.jpg; do
  echo "== $f"; exiftool -config c.config -a -G0:1:2 -s -composite:all -gps:all $IMAGES/$f; exiftool -config c.config -G1 -s -n -composite:all -GroupZero:all $IMAGES/$f
  exiftool -config c.config -file1 $IMAGES/Nikon.jpg -G0:1:8 -s -fromother -fromboth -file1:make $IMAGES/$f
  exiftool -config c.config -file1 $IMAGES/Nikon.jpg -file2 $IMAGES/Canon.jpg -G0:1:8 -a -s -composite:all $IMAGES/$f
done
exiftool -config c.config -v3 $IMAGES/Writer.jpg | grep -A30 'Composite'; exiftool -config c.config -listx -composite:all | grep -B1 -A3 'MyGroup\|GroupZero'
exiftool -config c.config -p '$fromother $file1:make $mixed' -file1 $IMAGES/Nikon.jpg $IMAGES/Canon.jpg; exiftool -config c.config -if '$notWithFlash' -p '$fileName $later' $IMAGES/*.jpg
exiftool -config c.config -o a.jpg '-artist<mixed' '-copyright<fromother' -tagsfromfile $IMAGES/Canon.jpg $IMAGES/Writer.jpg; exiftool -s -artist -copyright a.jpg
exiftool -config c.config -list -composite:all | tr ' ' '\n' | grep -i 'circle\|scalar\|dash\|lower'; exiftool -config c.config -ee -a -G3:1 -s -composite:all $IMAGES/QuickTime.mov $IMAGES/M2TS.mts $IMAGES/ExifTool.jpg

### composite-tags-that-are-circular
cat > c.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Composite' => {
        CircleA => { Require => 'CircleB', ValueConv => '$val[0]' },
        CircleB => { Require => 'CircleA', ValueConv => '$val[0]' },
        Self => { Require => 'Self', ValueConv => '1' },
        Other => { Require => { 0 => 'Make', 1 => 'Composite:Self' }, ValueConv => '1' },
        Fine => { Require => { 0 => 'Make' }, Inhibit => { 1 => 'Composite:CircleA' }, ValueConv => '$val' },
    },
);
1;
END
exiftool -config c.config -a -G1 -s -composite:all $IMAGES/Canon.jpg $IMAGES/Writer.jpg; exiftool -config c.config -s -circleA -fine $IMAGES/Canon.jpg

### composite-tags-of-plug-ins
cat > c.config <<'END'
package Image::ExifTool::MyPlugIn;
%Image::ExifTool::MyPlugIn::Composite = (
    GROUPS => { 0 => 'Plug', 2 => 'Camera' },
    PlugIn => { Require => 'Make', ValueConv => 'lc $val' },
    PlugIn2 => { Require => 'Composite:PlugIn', ValueConv => 'uc $val', Writable => 1, WriteAlso => { 'Artist' => '$val' } },
);
%Image::ExifTool::MyPlugIn::More = ( PlugIn => { Require => 'Model', ValueConv => '"more $val"' }, Aperture => { Require => 'Model', ValueConv => '"more $val"' } );
Image::ExifTool::AddCompositeTags('Image::ExifTool::MyPlugIn');
Image::ExifTool::AddCompositeTags(\%Image::ExifTool::MyPlugIn::More);
Image::ExifTool::AddCompositeTags({ PlugIn => { Require => 'ISO', ValueConv => '"third $val"' } }, 1);
Image::ExifTool::AddCompositeTags({ PlugIn => { Require => 'ISO', ValueConv => '"fourth $val"', Override => 1 } }, 1);
$Image::ExifTool::UserDefined{'Image::ExifTool::Composite'} = { PlugIn2 => { Require => 'Make', ValueConv => '"user $val"', Override => 0 } };
1;
END
exiftool -config c.config -a -G0:1:2 -s -composite:all -plug:all $IMAGES/Canon.jpg; exiftool -config c.config -s -plugIn -plugIn2 $IMAGES/Writer.jpg
exiftool -config c.config -plugIn2=someone -o a.jpg $IMAGES/Writer.jpg; exiftool -s -artist a.jpg; exiftool -config c.config -listw -composite:all | tr ' ' '\n' | grep -i plug
