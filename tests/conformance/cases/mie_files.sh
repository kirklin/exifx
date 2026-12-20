# MIE files and trailers with unusual elements: text in UTF-16 and UTF-32, compressed values and groups,
# lengths of several sizes, and damaged parts. The files are made by blocks.pl.

### elements-of-mie-files
mie() { f=$1; shift; perl $TOOLS/blocks.pl $f 'sub meta { return group("Meta", @_) } sub doc { return meta(group("Document", @_)) } ()' "$@"; }
mkdir d
mie d/a.mie 'mie(doc(el("Author", 0x29, "\0A\x20\xac"), el("Copyright", 0x2a, "\0\0\0C\0\x01\xf6\0"), el("Description", 0x28, "x\0y"), el("Keywords", 0x38, "a\0b\0\xc3\xa9"), el("ModifyDate", 0x20, "2024:01:02"), el("Title", 0x39, "\0a\0\0\0b")))'
mie d/b.mie 'mie2(el("Meta", 0x18, ""), el("Document", 0x18, ""), el("Author", 0x29, "A\0\xac\x20"), el("Keywords", 0x3a, "a\0\0\0\0\0\0\0b\0\0\0"), el("URL", 0x2a, "\0\xf6\x01\0"), el("abc", 0x29, "x"), el("abd", 0x2a, "xyz"), el("abe", 0x29, ""), "~\0\0\0" x 2)'
mie d/c.mie 'mie(el("0Type", 0x20, "JPEG"), el("2MIME", 0x20, "image/x-test"), el("Unknown", 0x41, "\1\2\3\4"), el("Unknown2", 0x52, be32(1, 2, 3, 0)), el("Unknown3(m)", 0x31, "\1\2"), el("Unknown4", 0x7f, "abc"), el("Unknown5", 0x80, "free"), el("Unknown6", 0x43, "\0" x 7 . "\5"), el("Unknown7", 0x72, "\0" x 8), el("Unknown8", 0x00, "x" x 300))'
mie d/d.mie 'mie(meta(group("1Test", el("Aperture", 0x20, "1")), group("Camera", el("Brand", 0x20, "x"), group("Lens", el("FocalLength(mm)", 0x52, be32(50, 1)), el("Make", 0x20, "L"), el("Model", 0x41, "\0\5"))), group("Geo", el("City", 0x20, "a")), group("Image", el("ColorSpace", 0x20, "sRGB"), el("ImageSize", 0x41, be16(3, 2)), el("Resolution(/cm)", 0x41, be16(3, 2))), group("Other", el("a b", 0x20, "x"), el("a-de_DE", 0x20, "y"), el("a-xx", 0x20, "z"))))'
mie d/e.mie 'mie(meta(elz("Camera", el("Brand", 0x20, "zipped"), group("Lens", el("Make", 0x20, "Z"))), group("Document", el("Author", 0x24, zip("compressed")), el("Copyright", 0x24, "bad"), el("Keywords", 0x3c, zip("a\0b")), el("Title-fr", 0x20, "t3"), el("Title-fr-CA", 0x20, "t2"), el("Title-fr_CA", 0x20, "titre")), el("Geo", 0x14, zip("~")), el("Image", 0x14, "bad")))'
mie d/f.mie 'mie(doc(el("Title", 0x20, "b"), el("Author", 0x20, "a"), el("Copyright", 0x20, "x" x 252), el("Description", 0x20, "y" x 253), el("URL", 0x20, "z" x 65536), el("Zz", 0x20, "x", 254, be32(1)), el("Zzz", 0x20, "x", 253, be32(0, 1))))'
exiftool -a -G1 -s -u -x System:all d; exiftool -a -G1:6 -n -x System:all -api savebin -api saveformat -charset latin d; exiftool -v3 d | grep -av 'File[A-Za-z]*Date ='
exiftool -b -title -keywords -author d; for i in a b c d e f; do exiftool -htmldump d/$i.mie | grep -v 'File[A-Za-z]*Date' | cksum; done
exiftool -a -s -mie:all -api listsplit=b -sep '|' d; exiftool -json -g1 -x System:all d

### damaged-mie-files
mie() { f=$1; shift; perl $TOOLS/blocks.pl $f 'sub meta { return group("Meta", @_) } sub doc { return meta(group("Document", @_)) } ()' "$@"; }
mkdir d
mie d/a.mie 'mie(doc(el("Author", 0x20, "a"), "x\0\0\0"))'; mie d/b.mie 'mie(doc(el("Author", 0x20, "a", 200)))'; mie d/c.mie 'group("0MIE", doc(el("Author", 0x20, "a")))' ; mie d/c2.mie '"~\x10\x04\xfe0MIE\0\0\0\0", doc(el("Author", 0x20, "a"))'
mie d/d.mie 'mie(doc(el("Author", 0x20, "a"))), mie(doc(el("Author", 0x20, "b"), el("Title", 0x20, "c"))), mie2(doc(el("Author", 0x20, "d")))'; mie d/e.mie 'mie(doc(el("Author", 0x20, "a"))), el("Author", 0x20, "b")'; mie d/f.mie 'mie(doc(el("Author", 0x20, "a"))), "junk and more"'; mie d/g.mie 'mie(doc(el("Author", 0x20, "a"))), "~\x10"'
mie d/h.mie 'mie(doc(el("Author", 0x20, "a", 253, be32(1, 0))))'; mie d/i.mie 'mie(doc(el("Zz", 0x20, "a", 253, be32(1, 0))))'; mie d/j.mie 'mie(doc(el("Author", 0x20, "a", 254, be32(0x7ffffffe))))'; mie d/k.mie 'mie(doc(el("Author", 0x20, "a", 255, "\0")))'; mie d/l.mie '"~\x10\x04\xfd0MIE\0\0\0\0\0\0\0\0", doc(el("Author", 0x20, "a")), "~\0\0\0"'; mie d/m.mie '"~\x10\x04\xff0MIE\0"'
mie d/n.mie 'mie(doc(el("Title", 0x80, "free", 254, be32(0x7ffffffe))))'; mie d/o.mie 'mie(doc(el("Author", 0x20, "a"), "~\0\0\x05abc"))'; mie d/p.mie 'mie("~\x20\x10\0short")'; mie d/q.mie 'mie(meta(group("Camera", el("Brand", 0x20, "a"), "x\0\0\0"), group("Document", el("Title", 0x20, "x"))))'; mie d/r.mie 'mie(meta(el("Camera", 0x14, "bad"), group("Document", el("Author", 0x24, "bad")), el("EXIF", 0x04, "bad"), el("IPTC", 0x04, zip("bad")), el("XMP", 0x00, "bad")))'
mie d/s.mie 'mie(meta(group("Document", el("Author", 0x20, "a")), group("EXIF", el("a", 0x20, "x"))))'
mie s2.mie 'mie(meta(el("Camera", 0x20, "text"), group("Document", el("Author", 0x20, "a"))))' # (ExifTool can't read this)
exiftool -a -G1 -s -u -x System:all d; exiftool -v3 d | grep -av 'File[A-Za-z]*Date ='; exiftool -validate -warning -a d
for a in -mie:author=new -mie:make=new -mie:model= -mie:all= -all= -exif:artist=x -xmp:title=y '-iptc:city=z -api compress' -mie:keywords+=k -mie:title-=x -mie:country=x; do
  echo "== $a"; mkdir new; exiftool -v2 $a -o new/ d/*.mie | grep -av 'File[A-Za-z]*Date ='; exiftool -a -G1 -s -u -mie:all -warning -error new; rm -rf new
done
for a in -mie:author=new -mie:make=new; do exiftool -v2 $a -o new.mie s2.mie; cksum < new.mie; rm -f new.mie; done

### mie-trailers
mie() { f=$1; shift; perl $TOOLS/blocks.pl $f 'sub meta { return group("Meta", @_) } sub doc { return meta(group("Document", @_)) } sub long { my $d = mie(@_); $d = substr($d, 0, -10); return $d . "~\0\0\x0a" . be32(0, length($d) + 14) . "\x10\x08" } ()' "$@"; }
mie a.jpg 'jpeg(), mie(doc(el("Author", 0x20, "a")))'; mie b.jpg 'jpeg(), mie(doc(el("Author", 0x20, "a"))), mie2(doc(el("Author", 0x20, "b")))'; mie c.jpg 'jpeg(), long(doc(el("Author", 0x20, "c")))'; mie d.jpg 'jpeg(), long(doc(el("Author", 0x20, "c"))), mie(doc(el("Title", 0x20, "d")))'
mie e.jpg 'jpeg(), mie(doc(el("Author", 0x20, "a"))), "junk"'; mie f.jpg 'jpeg(), "~\0\0\x0a", be32(0, 14), "\x10\x08"'; mie g.jpg 'jpeg(), "xxxx", be32(0, 14), "\x10\x08"'; mie h.jpg 'jpeg(), "~\0\0\x06", be32(100000), "\x10\x04"'; mie i.jpg 'jpeg(), "~\0\0\x06", be32(11), "\x10\x04"'; mie j.jpg 'jpeg(), be32(0, 13), "\x18\x08"'
mie k.jpg 'jpeg(), mie(doc(el("Author", 0x20, "a"), "x\0\0\0"))'; mie l.jpg 'jpeg(), "abc", mie(meta(group("Camera", el("Brand", 0x20, "b")))), "~\0\0\x06", be32(12), "\x10\x04"'; mie m.jpg 'jpeg(), substr(mie(doc(el("Author", 0x20, "a"))), 0, -10), "~\0\0\x06", be32(20), "\x10\x04"'; mie n.jpg 'jpeg(), mie(doc(el("Author", 0x24, "bad")))'
exiftool -a -G1 -s -x System:all *.jpg; exiftool -v3 *.jpg | grep -av 'File[A-Za-z]*Date ='; for i in *.jpg; do exiftool -htmldump $i | grep -v 'File[A-Za-z]*Date' | cksum; done; exiftool -b -trailer d.jpg | cksum
for a in -mie:title=t -mie:all= -trailer:all= -all= -comment=c -mie:author= '-mie:make=x -api compress' '-mie:author-=a -mie:author=n'; do
  echo "== $a"; mkdir new; exiftool -v3 $a -o new/ *.jpg | grep -av 'File[A-Za-z]*Date ='; exiftool -a -G1 -s -u -x System:all new; rm -rf new
done

### writing-mie-files-1
mie() { f=$1; shift; perl $TOOLS/blocks.pl $f 'sub meta { return group("Meta", @_) } sub doc { return meta(group("Document", @_)) } ()' "$@"; }
mie a.mie 'mie(meta(elz("Camera", el("Brand", 0x20, "zipped"), group("Lens", el("FocalLength(mm)", 0x52, be32(50, 1)), el("Make", 0x20, "Z"))), group("Document", el("Author", 0x24, zip("compressed")), el("Keywords", 0x3c, zip("a\0b")), el("Title", 0x20, "t")), el("EXIF", 0x04, zip(exif("MM", 0x10f => "Canon"))), group("Image", el("ImageSize", 0x41, be16(3, 2))), group("XMP", el("a", 0x20, "x"))))'
mie b.mie 'mie2(meta(group("Document", el("Author", 0x20, "a"), el("Copyright", 0x80, "free space"), el("Keywords", 0x28, "k"), el("Unknown", 0x41, "\1\2")), el("EXIF", 0x00, exif("II", 0x10f => "Nikon")), group("Video", el("Codec", 0x20, "c"))), el("Zzz", 0x54, "x"))'
long=$(perl -e 'print "0123456789" x 30'); perl -e 'print "abcdefghij" x 7000' > long.txt; printf 'caf\303\251 \342\202\254' > utf8.txt; printf '\360\237\230\200\360\237\230\200' > utf32.txt
while read -r a; do
  echo "== $a"; for f in a b; do rm -f new.mie; eval exiftool -v2 $a -o new.mie $f.mie | grep -av 'File[A-Za-z]*Date =' | cut -c1-300; exiftool -a -G1 -s -u -x System:all new.mie | cut -c1-300; exiftool -v3 new.mie | grep -av 'File[A-Za-z]*Date =' | head -c 8000; cksum < new.mie; done
done <<'END'
-mie:author=new -mie:title= -mie:keywords+=c -mie:keywords-=a
-mie:author=new -mie:make=b -mie:focallength=35 -api compress
-mie:make= -mie:lensmake= -mie:focallength= -mie:imagesize=
-z -mie:author=$long -mie:copyright=$long -mie:make=$long
-mie:copyright=$long '-mie:title<=long.txt' '-mie:url<=utf32.txt' '-mie:keywords<=utf8.txt' '-mie:keywords<=utf32.txt' '-mie:comment<=utf8.txt'
-charset latin -mie:title=x '-mie:copyright<=utf8.txt'
'-mie:focallength=50(mm)' '-mie:resolution=300 300(/cm)' '-mie:author=x(m)' '-mie:exposuretime=1/3(s)' '-mie:imagesize=1x2(m)'
'-mie:focallength=50(km)' '-mie:resolution=300 300(/m)' '-mie:iso=100(x)' '-mie:gpsspeed=5(mi/h)' '-mie:gpsaltitude=5(ft)' '-mie:gpsspeed=5()'
END

### writing-mie-files-2
mie() { f=$1; shift; perl $TOOLS/blocks.pl $f 'sub meta { return group("Meta", @_) } sub doc { return meta(group("Document", @_)) } ()' "$@"; }
mie a.mie 'mie(meta(elz("Camera", el("Brand", 0x20, "zipped"), group("Lens", el("FocalLength(mm)", 0x52, be32(50, 1)), el("Make", 0x20, "Z"))), group("Document", el("Author", 0x24, zip("compressed")), el("Keywords", 0x3c, zip("a\0b")), el("Title", 0x20, "t")), el("EXIF", 0x04, zip(exif("MM", 0x10f => "Canon"))), group("Image", el("ImageSize", 0x41, be16(3, 2))), group("XMP", el("a", 0x20, "x"))))'
mie b.mie 'mie2(meta(group("Document", el("Author", 0x20, "a"), el("Copyright", 0x80, "free space"), el("Keywords", 0x28, "k"), el("Unknown", 0x41, "\1\2")), el("EXIF", 0x00, exif("II", 0x10f => "Nikon")), group("Video", el("Codec", 0x20, "c"))), el("Zzz", 0x54, "x"))'
perl -e 'print "abcdefghij" x 7000' > long.txt
while read -r a; do
  echo "== $a"; for f in a b; do rm -f new.mie; eval exiftool -v2 $a -o new.mie $f.mie | grep -av 'File[A-Za-z]*Date =' | cut -c1-300; exiftool -a -G1 -s -u -x System:all new.mie | cut -c1-300; exiftool -v3 new.mie | grep -av 'File[A-Za-z]*Date =' | head -c 8000; cksum < new.mie; done
done <<'END'
-mie:title-fr_CA=t -mie:title-fr-FR=u -mie:title-de=v -mie:author-de_DE=w -mie:imagesize-de_DE=1x1
-exif:make=x -xmp:title=y -iptc:city=c -z
-exif:all= -mie:make= -mie:lensmake= -mie:focallength= -z
-all= -mie:author=only
-mie:thumbnailimage= '-mie:previewimage<=long.txt' '-mie:trailersignature<=long.txt'
-mie:author=1 -wm w
-mie:make=1 -mie:copyright=2 -wm cg
-mie1:author=1 -mie2:author=2 -mie-doc:author=3 -mie1-doc:title=4
'-mie:subfiledata<=long.txt' '-mie:subfileresource=x' -mie:subfiletype=JPEG -mie:md5digest=x
END

### mie-tables-of-the-user
cat > c.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::MIE::Main' => {
        Mine => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::mine', DirName => 'MIE-Mine' } },
        Missing => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::missing', DirName => 'MIE-Missing' } },
        Camera2 => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::same', DirName => 'MIE-Camera2' } },
        NoGroup => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::nogroup', DirName => 'MIE-NoGroup' } },
        Bad => { Writable => 'int24u' },
        Fix => { Writable => 'fixed32s', Units => [ 'm', 'km' ] },
    },
);
my %proc = (PROCESS_PROC => \&Image::ExifTool::MIE::ProcessMIE, WRITE_PROC => \&Image::ExifTool::MIE::ProcessMIE, CHECK_PROC => \&Image::ExifTool::MIE::CheckMIE, LANG_INFO => \&Image::ExifTool::MIE::GetLangInfo);
%Image::ExifTool::UserDefined::mine = (%proc, GROUPS => { 1 => 'MIE-Mine', 2 => 'Other' }, WRITABLE => 'string', WRITE_GROUP => 'MIE-Mine', PREFERRED => 1,
    Text => { }, Number => { Writable => 'int16u', Units => [ 'a', 'b' ] }, List => { List => 1 }, Number32 => { Writable => 'int32s', Count => 2 });
%Image::ExifTool::UserDefined::same = (%proc, GROUPS => { 1 => 'MIE-Camera2', 2 => 'Other' }, WRITABLE => 'string', WRITE_GROUP => 'MIE-Lens', Text2 => { });
%Image::ExifTool::UserDefined::nogroup = (%proc, GROUPS => { 1 => 'MIE-NoGroup', 2 => 'Other' }, WRITABLE => 'string', Text3 => { });
END
while read -r a; do
  echo "== $a"; test -e last.mie || cp $IMAGES/MIE.mie last.mie; rm -f new.mie; eval exiftool -config c.config -v2 $a -o new.mie last.mie; exiftool -config c.config -a -G1 -s -mie-mine:all -mie-camera2:all -mie-nogroup:all -mie:bad -mie:fix -warning -error new.mie; exiftool -a -G1 -s -mie-mine:all -mie-unknown:all new.mie; test -e new.mie && mv new.mie last.mie
done <<'END'
-mie-mine:text=x
-mie-mine:number=5 -mie-mine:number32="1 -2" -mie-mine:list=a -mie-mine:list=b
'-mie-mine:number=5(b)'
'-mie-mine:number=5(c)'
-mie-mine:number=x -mie-mine:number32=5
-mie-main:bad=1
'-mie-main:fix=1.5'
'-mie-main:fix=2.5(km)'
-mie-camera2:text2=y
-mie-nogroup:text3=z -text2=a -text3=b
'-mie-mine:list-=a' -mie-mine:number=
-exif:artist=x
END
