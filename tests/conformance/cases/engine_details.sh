# Parts of the engine that normal images don't use: the names of cities for all kinds of tags with positions, filters
# and escaped characters in structures, shortcuts with groups, previews after the image and trailers in unusual places.

### geolocation-of-other-tags
exiftool -o a.mov -Keys:GPSCoordinates='45.4 -75.7 100' -ItemList:GPSCoordinates='48.85 2.35' $IMAGES/QuickTime.mov; exiftool -o b.jpg -xmp:LocationShownGPSLatitude=35.7 -xmp:LocationShownGPSLongitude=139.7 -xmp:LocationShownCity=Paris -iptc:city=Rome $IMAGES/Writer.jpg
exiftool -o c.jpg -gpslatitude=33.9 -gpslatituderef=S -gpslongitude=151.2 -gpslongituderef=E -xmp:gpslatitude=10 -xmp:gpslongitude=20 -xmp:city=Berlin -xmp:country=Germany $IMAGES/Writer.jpg; exiftool -o d.xmp -xmp:city=Springfield -xmp:state=Illinois -xmp:countrycode=US; exiftool -o e.xmp -xmp:LocationCreated='{City=Zurich,CountryCode=CH}' -xmp:city=nosuchcity
for o in 1 both '$GPSCoordinates' '$ItemList:GPSCoordinates' '$Keys:GPSCoordinates,both' '$XMP:GPSLatitude,$XMP:GPSLongitude' '$LocationShownGPSLatitude,$LocationShownGPSLongitude' '$City' '$XMP:City,$XMP:State,$XMP:CountryCode' '$LocationCreatedCity,$LocationCreatedCountryCode' '10,20' '10,20,both,$City' '$NoSuchTag' '$GPSLatitude' 'Rome' 'Paris,Texas' '$GPSPosition' '$GPSLatitude#,$GPSLongitude#' ' $City , $Country ' '$iptc:city,both,Oslo'; do echo "== $o"; exiftool -api geolocation="$o" -G1 -s '-geolocation*' -warning -a a.mov b.jpg c.jpg d.xmp e.xmp; done
exiftool -v2 -api geolocation='$GPSCoordinates,both' a.mov | tail -15 | grep -v '^Loaded '; exiftool -api geolocation -api geolang=de -api geominpop=100000 -api geomaxdist=5 -geolocation:all c.jpg a.mov; exiftool -api geolocation=1 -if '$GeolocationCity' -p '$GeolocationCity $GeolocationDistance' .

### filters-and-escapes-in-structures
exiftool -o a.xmp -xmp:contactinfo='{CiAdrCity=<b>&"q",CiEmailWork=a@b}' -xmp:regionlist='[{Name=A & B,Type=Face},{Name=é<c>}]' -xmp:subject='x<y' -xmp:subject="it's" -xmp:title-de='ä>b' -xmp:Marked=true
for o in '-E' '-ex' '-ec' '-E -b' '-X' '-X -E' '-j -E' '-php -ec' '-h' '-csv -ex' '-p $CreatorContactInfo -E' '-p $RegionList -ex' '-T -E'; do echo "== $o"; exiftool $o -struct -xmp:all a.xmp; exiftool $o -xmp:all a.xmp; done
for f in 'tr/a-z/A-Z/' 's/&/and/g' '$_ = reverse' 's/a/x/; s/$/!/' 'undef $_' '$_ .= $tag' 'die "x"' 's/(/' '1'; do echo "== $f"; exiftool -api filter="$f" -struct -s -xmp:all a.xmp; exiftool -api filter="$f" -s -xmp:all a.xmp; exiftool -api filter="$f" -j -struct -xmp:all a.xmp; done
exiftool -api filter='s/JFIF/x/; tr/\xd8//d' -b -thumbnailimage $IMAGES/Canon.jpg | cksum; exiftool -api filter='$_ = length' -thumbnailimage -b $IMAGES/Canon.jpg; exiftool -api filter='tr/a-z/A-Z/' '-xmp:title<xmp:regionname' -o b.xmp a.xmp; exiftool -xmp:title b.xmp; exiftool -api filter='s/x/y/' -xmp:title=xx -o c.xmp; exiftool -title c.xmp

### shortcuts-of-the-user
cat > my.config <<'END'
%Image::ExifTool::UserDefined::Shortcuts = (
    MyTags => [ 'Make', 'EXIF:Model', '-ISO', 'Canon:LensType', 'XMP:Title#' ], Nested => [ 'MyTags', 'Orientation' ], One => 'Artist', Common => [ 'FileName', 'ImageSize' ], Empty => [ ],
    Assign => [ 'Artist', 'XMP:Creator' ], WithValue => [ 'Artist=x' ], 'Bad Name' => [ 'Make' ],
);
1;
END
exiftool -o a.jpg -artist=me -xmp:title=t -xmp:creator=you -xmp:make=M $IMAGES/Canon.jpg; e="exiftool -config my.config"
for a in -MyTags '--MyTags -ifd0:all' '-IFD0:MyTags' '--IFD0:MyTags -ifd0:all -exififd:iso' '--XMP:MyTags -xmp:all' '-MyTags#' '-Nested' '-one' '-common' '-Canon -a' '-canon:all -s3 -fast' '-Empty' '-Assign' '-exif:assign' '-XMP:Assign#' '-mytags:all' '-all:mytags -a -G1' '-MyTags*' '-p $MyTags' '-WithValue' '-Shortcuts'; do echo "== $a"; $e -G1 $a a.jpg | grep -av 'File [A-Za-z ]*Date/Time' | sed -n 1,40p; done
for a in -Assign=z -Assign= '-Assign<Make' '-xmp:Assign<Model' -one=1 '-Assign+=b' '-tagsfromfile a.jpg -MyTags' '-tagsfromfile a.jpg --MyTags -exif:all' '-tagsfromfile a.jpg -XMP:MyTags' '-all= -tagsfromfile @ -Nested' '-Assign#=5' '-Empty=x' '-Common=x' '-tagsfromfile a.jpg -Artist<Assign'; do echo "== $a"; $e $a -o new.jpg a.jpg; exiftool -a -G1 -s -ifd0:all -xmp:all new.jpg; $e $a -o new.xmp; exiftool -a -G1 -s -xmp:all new.xmp; rm -f new.*; done
exiftool -config my.config -listx -xmp:none | head -5; $e -list MyTags; $e -T -MyTags -Nested a.jpg; $e -csv -Nested a.jpg; $e -j -Assign a.jpg

### preview-after-the-image
p() { f=$1; shift; perl $TOOLS/blocks.pl $f '$small = jpeg(com("preview")); sub main { my ($make, $start, @trailer) = @_; return (jpeg(app(1, EXIF, exif("MM", 0x10f => $make, 0x201 => "#$start", 0x202 => "#" . length $small))), @trailer) } $n = length join "", main("SONY", 0); ()' "$@"; }
p a.jpg 'main("SONY", $n - 12, $small)'; p b.jpg 'main("SONY", $n + 988, bytes(1000), $small)'; p c.jpg 'main("SONY", 5000, $small)'; p d.jpg 'main("Canon", 5000, bytes(300), $small)'; p e.jpg 'main("OLYMPUS", 100000, bytes(3000), $small)'; p f.jpg 'main("Minolta", $n, "x" . substr($small, 1))'; p g.jpg 'main("SONY", $n, box("ftyp", "mp42"), bytes(100))'; p h.jpg 'main("SONY", $n, $small, $small)'
for o in '-a -G1 -s -x System:all' '-b -previewimage' '-v2 -previewimage' '-v3' '-ee -a -s -x System:all' '-ee -b -embeddedvideo' '-ee -v2 -b' '-validate -warning -a' '-htmldump'; do echo "== $o"; for f in ?.jpg; do exiftool $o $f | grep -av 'File[A-Za-z]*Date' | cksum; done; done
exiftool -v2 -previewimage ?.jpg | grep -a Preview; for a in -artist=x -previewimage= '-previewimage<=a.jpg' -trailer:all= -all=; do echo "== $a"; mkdir new; exiftool -v2 $a -o new/ ?.jpg | grep -av 'File[A-Za-z]*Date'; exiftool -a -G1 -s -x System:all new; cat new/* | cksum; rm -rf new; done
perl $TOOLS/blocks.pl s.jpg '$small = jpeg(com("preview")); ()' 'file($ENV{IMAGES} . "/Sony.jpg")' 'bytes(700)' '$small'; for f in Sony Minolta Olympus Olympus2 Casio2 Pentax Nikon; do cp $IMAGES/$f.jpg x.jpg; perl $TOOLS/blocks.pl y.jpg 'file("x.jpg")' 'bytes(200), jpeg(com("preview"))'; exiftool -v2 -previewimage y.jpg | grep -a "Preview\|Trailer\|preview"; exiftool -b -previewimage y.jpg | cksum; exiftool -artist=x -o z.jpg y.jpg; cksum < z.jpg; rm -f z.jpg; done

### google-trailers
for f in Google.jpg; do cp $IMAGES/$f a.jpg; done; exiftool -o b.jpg -mie:title=x a.jpg; perl $TOOLS/blocks.pl c.jpg 'file("a.jpg"), "some data"'
exiftool -o d.jpg -tagsfromfile $IMAGES/AFCP.jpg -afcp:all a.jpg; perl $TOOLS/blocks.pl m.mp4 'box("ftyp", "mp42", "\0\0\0\0", "mp42"), box("free", bytes(20)), box("mdat", bytes(40))'
x() { exiftool -o $1 "-xmp:MicroVideo=1" "-xmp:MicroVideoOffset=$2" -xmp:MotionPhoto=1 "-xmp:ContainerDirectory=$3" $IMAGES/Writer.jpg; }
x e0.jpg 92 '[{Item={Mime=image/jpeg,Semantic=Primary}},{Item={Mime=video/mp4,Semantic=MotionPhoto,Length=92}}]'; perl $TOOLS/blocks.pl e.jpg 'file("e0.jpg"), file("m.mp4")'; exiftool -o f.jpg -mie:title=y e.jpg; exiftool -mie:title=y -o e1.jpg e0.jpg; perl $TOOLS/blocks.pl g.jpg 'file("e1.jpg"), file("m.mp4")'
x h0.jpg 5000 '[{Item={Mime=image/jpeg,Semantic=Primary,Padding=10}},{Item={Mime=image/jpeg,Semantic=GainMap,Length=100}},{Item={Mime=video/mp4,Semantic=MotionPhoto,Length=5000}}]'; perl $TOOLS/blocks.pl h.jpg 'file("h0.jpg"), bytes(110), file("m.mp4")'; exiftool -o i.jpg -mie:title=y h.jpg
exiftool -a -G1 -s -ee -x System:all ?.jpg; exiftool -v3 ?.jpg | grep -av 'File[A-Za-z]*Date'; exiftool -validate -warning -a ?.jpg; for t in motionphotovideo gainmapimage embeddedvideo; do for f in ?.jpg; do exiftool -b -$t $f | cksum; done; done
for a in -artist=x -trailer:all= -google:all= '-all= -trailer:all=' -xmp:all= -mie:all= '-all= --trailer:all'; do echo "== $a"; mkdir new; exiftool -v2 $a -o new/ ?.jpg | grep -av 'File[A-Za-z]*Date'; exiftool -a -G1 -s -x System:all new; cat new/* | cksum; rm -rf new; done

### raw-files-with-other-types
# (the raw data of the Sony A100 follow the last directory, and a file of a Nikon with another extension)
perl $TOOLS/tiff.pl a.arw 'II
ifd IFD0
0xfe int32u 1
0x103 int16u 6
0x10f string "SONY "
0x110 string DSLR-A100
0x14a int32u @RawData
0xc634 !int8u[4] @MRW
hex MRW 004d524938000000 0050524418000000 3231383630303032 0004000600040006 0c0c590010000000 0057424710000000 02020202000100010001000100000000
data padding 1234
data RawData "raw image data"'
exiftool -q -o t.mie -mie:title=t; cat a.arw t.mie > b.arw; for f in a.arw b.arw; do exiftool -htmldump $f | grep -v 'File.*Date'; exiftool -validate -warning -a -G1 $f; exiftool -mie:all -trailer:all -v2 $f | grep -v 'File.*Date'; done
for f in Nikon.nef NikonD70.jpg CanonRaw.cr2 CanonRaw.cr3 PhaseOne.iiq Panasonic.rw2 DNG.dng ExifTool.tif FujiFilm.raf Minolta.mrw; do for e in nrw nef arw dng tif cr2 iiq jpg jxr btf raw; do cp $IMAGES/$f x.$e; exiftool -s3 -filetype -filetypeextension -mimetype -warning -error x.$e; exiftool -artist=x -v0 -o y.$e x.$e; cksum < y.$e; rm -f x.$e y.$e; done; done 2>&1 | grep -v 'y\..*No such file'

### maker-notes-of-cr3
cp $IMAGES/CanonRaw.cr3 a.cr3; i=0
for t in -canon:ownername=me -canon:all= -makernotes:all= '-canon:ownername=me -exififd:iso=5 -gps:gpslatitude=5 -artist=x' '-ifd0:all=' '-exif:all=' '-gps:all=' '-exififd:all=' '-all=' '-tagsfromfile a.jpg -canon:all' '-tagsfromfile a.jpg -all:all' '-canon:serialnumber=5 -canon:firmwareversion=x' '-exifbyteorder=MM' '-exifbyteorder=MM -ifd0:all= -artist=y' '-canon:easymode=Night'; do
  echo "== $t"; cp $IMAGES/Canon.jpg a.jpg; exiftool -v3 $t -o new.cr3 a.cr3 | grep -av 'File[A-Za-z]*Date'; exiftool -a -G1 -s -x System:all new.cr3; exiftool -validate -warning -a new.cr3; cksum < new.cr3; rm -f new.cr3
done; exiftool -htmldump a.cr3 | cksum; exiftool -v4 a.cr3 | grep -av 'File[A-Za-z]*Date'

### trailers-of-tiff-files
tr() { f=$1; shift; perl $TOOLS/blocks.pl $f 'sub afcp { my ($pos, $fix, $bad) = @_; my $dir = "IPTC" . be32(length iptc(5 => "t"), $pos + 24 + $fix); return "AXS!\1\0" . be16($bad || 1) . be32(0) . $dir . iptc(5 => "t") . "AXS!" . be32($pos + $fix, 0) } $t = exif("II", 0x10f => "Make", 0x100 => "#5"); $n = length $t; ()' "$@"; }
tr a.tif '$t, afcp($n, 0)'; tr b.tif '$t, afcp($n, 30)'; tr c.tif '$t, afcp($n, 0, 99)'; tr d.tif '$t, bytes(300), afcp($n + 300, 0)'; tr e.tif '$t, bytes(300), afcp($n + 300, 9), mie(el("0Type", 0x20, "x"))'; tr f.tif '$t, "\0" x 40, mie(el("0Type", 0x20, "x"))'; tr g.tif '$t, mie(el("0Type", 0x20, "x"), group("Meta", el("abc", 0x20, "x"))), afcp($n, 5000)'
tr h.tif '$t, "~\x10\4\xfe0MIE~\0\0\6\0\0\xff\xff\2\4"'; tr i.tif '$t, bytes(100), "cbipcbbl"'; tr j.tif '$t, bytes(200), "0123456789abcdef", be32(5), "QDIOBS"'; tr k.tif '$t, bytes(100), "SEFT"'; tr l.tif '$t, bytes(5000)'; tr m.tif '$t, bytes(11)'
exiftool -a -G1 -s -x System:all ?.tif; exiftool -v3 ?.tif | grep -av 'File[A-Za-z]*Date'; exiftool -validate -warning -a ?.tif
for t in -artist=x -trailer:all= -all= '-m -artist=x' '-mie:title=t' '-afcp:all=' '-m -all= -trailer:all=' '-iptc:city=x'; do echo "== $t"; mkdir new; exiftool -v2 $t -o new/ ?.tif | grep -av 'File[A-Za-z]*Date'; exiftool -a -G1 -s -x System:all new; cat new/* | cksum; rm -rf new; done

### composite-tags-that-are-added-again
cat > c.config <<'END'
use Image::ExifTool;
sub list { my $t = \%Image::ExifTool::Composite; print "$_[0]: ", join(', ', map { my $i = $$t{$_}; "$_=" . (ref $i eq 'HASH' ? "$$i{Name}/" . ($$i{Module} || '') . '/' . ($$i{ValueConv} || '') . '/' . join('+', map { "$$i{Require}{$_}" } sort keys %{$$i{Require}}) : $i) } grep /Mine|Again|Third/, sort keys %$t), "\n" }
%Image::ExifTool::My::Composite = ( Mine => { Require => 'Make', ValueConv => '"1$val"' }, Again => { Require => { 0 => 'My:Mine', 1 => 'Model' }, ValueConv => '"2$val[0]$val[1]"' }, Third => { ValueConv => 5 } );
%Image::ExifTool::Other::Composite = ( GROUPS => { 0 => 'Other', 2 => 'Camera' }, Mine => { Require => 'Mine', ValueConv => '"3$val"' }, Third => { Desire => 'Third', Priority => 0, ValueConv => '"4$val"', Groups => { 1 => 'X' } } );
Image::ExifTool::AddCompositeTags('Image::ExifTool::My'); list('My');
Image::ExifTool::AddCompositeTags('Image::ExifTool::Other'); list('Other');
%Image::ExifTool::My::Composite = ( Mine => { Require => 'Model', ValueConv => '"5$val"' } );
Image::ExifTool::AddCompositeTags('Image::ExifTool::My'); list('My again'); Image::ExifTool::AddCompositeTags('Image::ExifTool::My', 1); list('My over');
Image::ExifTool::AddCompositeTags({ Mine => { Require => 'ISO', ValueConv => '"6$val"' }, Third => { Require => 'ISO', Override => 1, ValueConv => '"7$val"' } }); list('hash'); Image::ExifTool::AddCompositeTags({ Mine => { Require => 'ISO', ValueConv => '"8$val"' } }, 1); list('hash over'); Image::ExifTool::AddCompositeTags('Image::ExifTool::NoSuch');
%Image::ExifTool::UserDefined = ( 'Image::ExifTool::Composite' => { Mine => { Require => 'FNumber', ValueConv => '"9$val"' }, Aperture => { Require => 'FNumber', ValueConv => '"10$val"' }, Fourth => { Require => { 0 => 'Mine', 1 => 'Composite:Mine', 2 => 'UserDefined:Mine' }, ValueConv => 'join "|", @val' } } );
1;
END
exiftool -config c.config -a -G0:1:2 -composite:mine -again -third -fourth -aperture $IMAGES/Canon.jpg; exiftool -config c.config -v0 -other:all -my:all -a -G1 $IMAGES/Canon.jpg; exiftool -config c.config -listg1 $IMAGES/Canon.jpg; exiftool -config c.config -b -mine $IMAGES/Canon.jpg; exiftool -config c.config -o x.jpg '-mine=5' '-comment<mine' $IMAGES/Canon.jpg; exiftool -comment x.jpg; exiftool -config c.config -u -a -s -G1 -Composite:all $IMAGES/Nikon.jpg $IMAGES/Writer.jpg

### names-of-bits-in-other-languages
# (names that were translated for writing stay in the table of the tag for the next commands)
cp $IMAGES/Canon.jpg a.jpg
read() { printf '%s\n' -s -a -G1 -Canon:FlashBits -Canon:Categories -SubfileType -Canon:EasyMode "$@" -execute; }
write() { out=$1; shift; printf '%s\n' "$@" -o $out a.jpg -execute; }
for lang in de fr it es ja; do echo "== $lang"
  { read a.jpg; write 1.jpg -lang $lang -Canon:FlashBits=1 '-Canon:Categories#=5' -SubfileType='Transparency mask' '-Canon:EasyMode=Manual'
    read 1.jpg; read -lang $lang 1.jpg; read -lang nl 1.jpg; write 2.jpg -Canon:FlashBits=Manual -Canon:Categories=People,Scenery -SubfileType='TIFF/IT final page'
    write 3.jpg -lang $lang -Canon:FlashBits='Manual, Built-in' -Canon:Categories=Events; read 2.jpg 3.jpg; write 4.jpg -lang $lang -Canon:FlashBits=Manuell -Canon:FlashBits=manuel -Canon:Categories=Menschen -Canon:Categories=Personnes; read 4.jpg
    read -json 1.jpg; } > args; exiftool -@ args; rm -f ?.jpg; cp $IMAGES/Canon.jpg a.jpg
done
