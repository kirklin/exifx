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

### older-forms-of-structures-and-namespaces
# (structures by name, a list instead of a hash for the namespace, and prefixes that ExifTool uses for other namespaces)
cat > my.config <<'EOF'
%Image::ExifTool::UserDefined::xmpStruct = (
    MyPart => { NAMESPACE => { mp => 'http://ns.example.com/mp/1.0/' }, Name => { }, Size => { Writable => 'real' }, More => { Struct => 'MyMore', List => 'Seq' } },
    MyMore => { STRUCT_NAME => 'Named', NAMESPACE => [ 'mm', 'http://ns.example.com/mm/1.0/' ], TYPE => 'mm:Type', A => { List => 'Bag' }, B => { Writable => 'lang-alt' } },
);
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::XMP::Main' => {
        my => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::my' } },
        crs => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::other' } },
    },
);
%Image::ExifTool::UserDefined::my = (
    GROUPS => { 0 => 'XMP', 1 => 'XMP-my', 2 => 'Image' }, NAMESPACE => [ 'my', 'http://ns.example.com/my/1.0/' ], WRITABLE => 'string',
    Part => { Struct => 'MyPart', SubDirectory => { } }, Parts => { Struct => 'MyPart', List => 'Bag' }, None => { Struct => 'NoSuchStruct' }, Text => { },
);
%Image::ExifTool::UserDefined::other = (
    GROUPS => { 0 => 'XMP', 1 => 'XMP-crs', 2 => 'Image' }, WRITABLE => 'string', Mine => { },
    NAMESPACE => { crs => 'http://ns.example.com/crs/1.0/', dc => 'http://purl.org/dc/elements/1.1/', aux => 'http://ns.example.com/aux/1.0/' },
);
1;
EOF
exiftool -config my.config '-Part={Name=a,Size=1.5,More=[{A=[b,c],B=d},{B-de=e}]}' -PartsName=f -PartsMoreA=g -Text=h -None=i -XMP-crs:Mine=j a.xmp; echo $?; cat a.xmp
exiftool -config my.config -struct -s -G1 -XMP:all a.xmp; exiftool -config my.config -a -s -G1 -XMP:all a.xmp; exiftool -a -s -G1 -XMP:all a.xmp
exiftool -config my.config -PartMoreB-de=x '-PartsMoreA+=y' -PartsSize=2 -XMP-crs:Contrast=5 a.xmp; echo $?; exiftool -config my.config -struct -args -G1 -XMP:all a.xmp
exiftool -config my.config -listw -XMP-my:all; exiftool -config my.config -listx -XMP-my:all | grep "id="

### types-structures-and-languages-of-the-user
# (unknown types and namespaces, structures with a type, and lists of texts in several languages)
cat > f.config <<'EOF'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::XMP::xmp' => { One => { Writable => 1 }, Foo => { Writable => 'foo' } },
    'Image::ExifTool::XMP::Main' => {
        nons => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::nons' } },
        unk => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::unk' } },
        st => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::st' } },
    },
);
%Image::ExifTool::UserDefined::nons = (GROUPS => { 0 => 'XMP', 1 => 'XMP-nons', 2 => 'Image' }, WRITABLE => 'string', None => { });
%Image::ExifTool::UserDefined::unk = (GROUPS => { 0 => 'XMP', 1 => 'XMP-unk', 2 => 'Image' }, NAMESPACE => 'unk', WRITABLE => 'string', Unk => { }, UnkList => { List => 'Bag' });
%Image::ExifTool::UserDefined::st = (GROUPS => { 0 => 'XMP', 1 => 'XMP-st', 2 => 'Image' }, NAMESPACE => { st => 'http://st.org/' }, WRITABLE => 'string',
    Typed => { Struct => { TYPE => 'http://st.org/type', NAMESPACE => { st2 => 'http://st2.org/' }, A => { }, B => { Struct => { TYPE => 'http://st.org/inner', NAMESPACE => 'st2', C => { }, L => { Writable => 'lang-alt' } } } } },
    TypedList => { List => 'Seq', Struct => { TYPE => 'http://st.org/type', NAMESPACE => { st2 => 'http://st2.org/' }, A => { List => 'Bag' }, L => { Writable => 'lang-alt' }, LL => { Writable => 'lang-alt', List => 'Seq' } } },
    LangLists => { Writable => 'lang-alt', List => 'Bag' },
    Any => { List => 'Bag', Struct => { NAMESPACE => undef, STRUCT_NAME => 'any', TYPE => 'http://st.org/any' } },
);
1;
EOF
w() { exiftool -config f.config "$@"; echo $?; }
w -XMP-xmp:One=1 -XMP-xmp:Foo=2 -o a.xmp
w -XMP-nons:None=1 -XMP-dc:Format=f -o a.xmp
rm -f a.xmp
w -XMP-unk:Unk=1 -XMP-unk:UnkList=2 -XMP-dc:Format=f -o a.xmp
w -XMP-unk:UnkList+=3 -XMP-dc:Format=g a.xmp
w -v3 -XMP-st:TypedA=1 -XMP-st:TypedBC=2 -XMP-st:TypedBL=3 -XMP-st:TypedBL-de=4 -o b.xmp
w -v3 -XMP-st:TypedListA=1 -XMP-st:TypedListA=2 -XMP-st:TypedListL=3 -XMP-st:TypedListL-de=4 -XMP-st:TypedListLL=5 -o c.xmp
w -v3 -XMP-st:Any='[{XMP-st:TypedListA=x,dc:Title=t,dc:Title-de=u},{XMP-st:TypedBC=5}]' -o d.xmp
w -v2 -XMP-st:TypedList+='{A=[x,y],L=l,L-fr=m,LL=[n,o]}' -XMP-st:TypedList+='{A=z}' -XMP-st:Typed='{A=5,B={C=6,L-de=7}}' c.xmp
cp c.xmp e.xmp
w -v2 -XMP-st:TypedList-='{L-fr=m}' e.xmp
cp c.xmp e.xmp
w -v2 -XMP-st:TypedList-='{L-de=m}' -XMP-st:TypedList-='{L=l}' e.xmp
w -a -G1 -struct -XMP:all e.xmp
w -a -G1 -XMP:all c.xmp
w -q -XMP-dc:Format=f -o l0.xmp
n=0
for i in "-XMP-st:LangLists=a" "-XMP-st:LangLists=a -XMP-st:LangLists=b -XMP-st:LangLists-de=c -XMP-st:LangLists-de=d -XMP-st:LangLists-fr=e" "-XMP-st:LangLists+=x -XMP-st:LangLists-de+=y" \
    "-XMP-st:LangLists-=b -XMP-st:LangLists+=q" "-XMP-st:LangLists-de-=c -XMP-st:LangLists-de+=r" "-XMP-st:LangLists-de=" "-XMP-st:LangLists-fr=s" "-XMP-st:LangLists-x-default=t" "-XMP-st:LangLists-=zz -XMP-st:LangLists=u" \
    "-XMP-st:LangLists-it+=v" "-XMP-st:LangLists-it+=v2 -XMP-st:LangLists-it+=v3 -XMP-st:LangLists-it+=v4" "-XMP-st:LangLists-it-=v3 -XMP-st:LangLists-it=v5" "-XMP-st:LangLists-x-default-=t -XMP-st:LangLists-x-default+=new" "-XMP-st:LangLists="; do
    m=$((n + 1))
    exiftool -config f.config -q $i -o l$m.xmp l$n.xmp
    echo "$i $?"
    grep -A60 LangLists l$m.xmp
    n=$m
done

### functions-for-structures
# (ExifTool has them only after their file has been loaded)
cat > a.config <<'EOF'
sub def($$) { $Image::ExifTool::UserDefined{'Image::ExifTool::Composite'}{$_[0]} = { Require => { 0 => 'FileName' }, ValueConv => $_[1] } }
def('List', 'Image::ExifTool::XMP::SerializeStruct($self, [undef, {a=>undef,b=>1,"c d"=>[]}, "x\"y", 1.50, "1.50", "-3", "true"])');
def('Undefined', 'Image::ExifTool::XMP::SerializeStruct($self, undef)');
def('Text', 'my $s = q({"a":[1,null,"b\"c"],d=e|=f,g={h=[i,j]}}); my ($o, $w) = Image::ExifTool::XMP::InflateStruct($self, \$s); $w .= Image::ExifTool::XMP::SerializeStruct($self, $o); $w');
def('Warned', 'my $s = "{a={b=[1,2|],3]},c=d}, rest"; my $w = Image::ExifTool::XMP::InflateStruct($self, \$s); defined $w ? "warn $w" : "undef <$s>"');
def('Part', 'my $s = "a]b,c"; my ($v, $w) = Image::ExifTool::XMP::InflateStruct($self, \$s, "]"); "$v/$s"');
def('Defined', 'defined &Image::ExifTool::XMP::InflateStruct ? 1 : 0');
1;
EOF
(echo "require Image::ExifTool::XMP; require 'Image/ExifTool/XMPStruct.pl';"; cat a.config) > b.config
for c in a b; do
  for f in ICC_Profile.icc XMP.xmp; do
    for o in "" "-api StructFormat=JSON" "-api StructFormat=JSONQ" "-struct -XMP:Format"; do exiftool -config $c.config $o -a -Composite:all $IMAGES/$f; done
  done
done
