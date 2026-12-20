# User-defined XMP tags and structures in configuration files.

### related-tags-after-loading-a-module
# (the module that is loaded by the file adds the composite tags before the file ends)
cat > my.config <<'EOF'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::XMP::Main' => { my => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::my' } } },
    'Image::ExifTool::Composite' => {
        Words => {
            Desire => { 0 => 'XMP-my:Text', 1 => 'XMP-dc:Subject' },
            ValueConv => 'join "|", map { ref $_ ? @$_ : $_ } grep defined, @val',
            Writable => 1,
            WriteAlso => { 'XMP-dc:Subject' => '[split /\|/, $val]', 'XMP-my:Text' => '$val', 'XMP-xmp:Label' => '$val =~ s/a/x/; $val' },
        },
    },
);
%Image::ExifTool::UserDefined::my = (
    GROUPS => { 0 => 'XMP', 1 => 'XMP-my', 2 => 'Image' }, NAMESPACE => { my => 'http://ns.example.com/my/1.0/' }, WRITABLE => 'string',
    Text => { },
);
require Image::ExifTool::XMP;
Image::ExifTool::XMP::RegisterNamespace(\%Image::ExifTool::UserDefined::my);
1;
EOF
exiftool -config my.config -v2 '-Words=a|b' a.xmp; echo $?
exiftool -config my.config -a -G1 -s -XMP:all -Words a.xmp
(sed '/^require/d' my.config | sed '1s/^/require Image::ExifTool::XMP;/') > first.config
exiftool -config first.config '-Words=c' a.xmp; echo $?

### structure-that-contains-itself
cat > my.config <<'EOF'
%sNode = (STRUCT_NAME => 'Node', NAMESPACE => { nd => 'http://ns.example.com/node/1.0/' }, Word => { }, Value => { Writable => 'integer' });
$sNode{Children} = { Struct => \%sNode, NoSubStruct => 1, List => 'Bag' };
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::XMP::xmp' => { Tree => { Struct => \%sNode }, Trees => { Struct => \%sNode, List => 'Seq' } },
);
1;
EOF
exiftool -config my.config '-Tree={Word=a,Children=[{Word=b,Children=[{Word=c,Value=x},{Word=d}]}]}' -TreesWord=q -TreeChildrenWord=r a.xmp
echo $?; cat a.xmp
exiftool -config my.config -struct -s -XMP:all a.xmp; exiftool -config my.config -s -XMP:all a.xmp; exiftool -s -XMP:all a.xmp
exiftool -config my.config -listw -XMP-xmp:all | grep Tree

### structure-used-by-two-tags
# (the path of a field is remembered for the structure, and used for flattened tags that are created later)
cat > my.config <<'EOF'
%sPart = (STRUCT_NAME => 'Part', NAMESPACE => { pt => 'http://ns.example.com/part/1.0/' }, Name => { });
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::XMP::xmp' => { First => { Struct => \%sPart }, Second => { Struct => \%sPart } },
);
1;
EOF
exiftool -config my.config '-First={Name=a}' a.xmp -execute -SecondName=b b.xmp -execute -s -XMP:all a.xmp b.xmp; cat b.xmp

### deeply-nested-structures
# (Perl warns about the 100th nested call of a subroutine)
cat > my.config <<'EOF'
%sNode = (STRUCT_NAME => 'Node', NAMESPACE => { nd => 'http://ns.example.com/node/1.0/' }, Word => { });
$sNode{Next} = { Struct => \%sNode, NoSubStruct => 1 };
%Image::ExifTool::UserDefined = ('Image::ExifTool::XMP::xmp' => { Chain => { Struct => \%sNode } });
1;
EOF
for n in 97 98 99 100 110; do
  deep=$(perl -e 'print "{Next=" x $ARGV[0], "{Word=x}", "}" x $ARGV[0]' $n)
  exiftool -config my.config "-Chain=$deep" $n.xmp; echo $?
  exiftool -config my.config -struct -s -Chain $n.xmp
  exiftool -config my.config -struct -args -Chain $n.xmp
  exiftool -config my.config "-Chain-=$deep" $n.xmp; echo $?
done
