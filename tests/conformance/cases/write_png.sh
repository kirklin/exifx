# Chunks of PNG, MNG and JNG images. Most of these files are made by blocks.pl.

### new-text
perl $TOOLS/blocks.pl a.png 'png()'
exiftool -v2 -o b.png -PNG:Title=title -PNG:Author=author -PNG:Comment=comment -PNG:Software=s a.png
exiftool -v2 -o c.png -PNG:Title-fr=titre -PNG:Title=title -PNG:Title-x-default=other a.png; echo $?
exiftool -v2 -o d.png -PNG:Title='Größe' -PNG:Author='日本' a.png
exiftool -v2 -charset latin -o e.png -PNG:Title='Größe' a.png
long='a text that is long enough to be worth compressing, a text that is long enough to be worth compressing'
exiftool -v2 -z -o f.png -PNG:Title=short -PNG:Comment="$long" -PNG:Comment-de="$long" a.png; echo $?
exiftool -v2 -o g.png -Title=x -Copyright=y -Artist=z -Make=m a.png
exiftool -v2 -o h.png -PNG:Title= a.png; echo $?
exiftool -v2 -o i.png -PNG:Label=1 -PNG:Warning=2 -PNG:Disclaimer=3 -PNG:Source=4 -PNG:Description=5 -PNG:Parameters=6 b.png
exiftool -a -G1 -s -PNG:all c.png d.png f.png i.png

### change-text
perl $TOOLS/blocks.pl a.png '$long = "a long text, " x 20; png(text("Title", "old"), ztext("Author", $long), itext("Comment", "", "plain"),
  itext("Comment", "de", "deutsch"), itext("Copyright", "fr", $long, 1), text("title", "lower case"), text("Unknown Key", "x"),
  text("Title", "again"))'
exiftool -v2 -o b.png -PNG:Title=new -PNG:Author=new -PNG:Comment=new -PNG:Comment-de=neu -PNG:Copyright-fr=nouveau a.png
exiftool -v2 -o c.png -PNG:Title= -PNG:Author= -PNG:Comment= -PNG:Copyright-fr= a.png
exiftool -v2 -o d.png -PNG:Comment-de= -PNG:Copyright= a.png
exiftool -v2 -o e.png -PNG:Title-=again -PNG:Title=x -PNG:Author-=other a.png
exiftool -v2 -o f.png -PNG:all= a.png
exiftool -v2 -o g.png -all= a.png
exiftool -v2 -o h.png -all= -PNG:Title=only a.png
exiftool -v2 -o i.png -PNG:all= --PNG:Title -PNG:Author=x a.png
exiftool -v2 -z -o j.png -PNG:Title="a text, a text, a text, a text, a text, a text, a text" -PNG:Comment=x a.png
exiftool -v2 -o k.png '-PNG:Title+=more' -PNG:Comment-de-=deutsch -wm w a.png
exiftool -v2 -o l.png '-PNG:Title<$PNG:Author and $PNG:Comment' '-PNG:Label<PNG:Comment-de' a.png

### unusual-text
perl $TOOLS/blocks.pl a.png 'png(chunk("zTXt", "Title\0\0garbage"), chunk("zTXt", "Author\0\x01x"), chunk("zTXt", "Comment"), chunk("zTXt", "Label\0"),
  chunk("iTXt", "Copyright\0\x01\x02\0\0x"), chunk("iTXt", "Source\0\x01\0\0\0garbage"), chunk("iTXt", "Label\0\0"), chunk("iTXt", "x"),
  chunk("tEXt", "Software"), chunk("tEXt", "\0empty"), chunk("tEXt"), text("Title-x", "y"), text("A" x 90, "long keyword"),
  itext("Description", "Fr_Ca", "language"), text("two\0words", "z"))'
exiftool -v3 -o b.png -PNG:Title=new -PNG:Author=new -PNG:Comment=new -PNG:Copyright=new -PNG:Source=new -PNG:Label=new a.png; echo $?
exiftool -v3 -o c.png -PNG:all= a.png; echo $?
exiftool -v3 -o d.png -PNG:Software=x -PNG:Description-fr-CA=y a.png; echo $?
exiftool -a -u -G1 -s a.png b.png --System:all

### raw-profiles
base='$exif = exif("MM", 0x10f => "Canon"); $xmp = xmp("<dc:format>x</dc:format>"); $iptc = photoshop(0x404 => iptc(25, "key")); '
perl $TOOLS/blocks.pl exif.png "$base"'png(ztext("Raw profile type exif", raw("exif", EXIF . $exif)))'
perl $TOOLS/blocks.pl exif2.png "$base"'png(text("Raw profile type exif", raw("exif", $exif)))'
perl $TOOLS/blocks.pl app1.png "$base"'png(ztext("Raw profile type APP1", raw("generic", EXIF . $exif)))'
perl $TOOLS/blocks.pl app1x.png "$base"'png(ztext("Raw profile type APP1", raw("generic", XMP . $xmp)))'
perl $TOOLS/blocks.pl app1u.png "$base"'png(text("Raw profile type APP1", raw("generic", "something else")))'
perl $TOOLS/blocks.pl xmp.png "$base"'png(ztext("Raw profile type xmp", raw("xmp", $xmp)))'
perl $TOOLS/blocks.pl iptc.png "$base"'png(ztext("Raw profile type iptc", raw("iptc", $iptc)))'
perl $TOOLS/blocks.pl iptc2.png "$base"'png(ztext("Raw profile type iptc", raw("iptc", iptc(25, "key"))))'
perl $TOOLS/blocks.pl ps.png "$base"'png(text("Raw profile type 8bim", raw("8bim", $iptc)))'
perl $TOOLS/blocks.pl icc.png "$base"'png(ztext("Raw profile type icc", raw("icc", icc(200))))'
perl $TOOLS/blocks.pl icm.png "$base"'png(text("Raw profile type icm", raw("icm", icc(200))))'
perl $TOOLS/blocks.pl other.png "$base"'png(text("Raw profile type other", raw("other", "data")))'
perl $TOOLS/blocks.pl size.png "$base"'png(text("Raw profile type exif", raw("exif", $exif) . "00"), text("Raw profile type xmp", "\nxmp\n10\n"),
  text("Raw profile type iptc", "garbage"))'
perl $TOOLS/blocks.pl new.icc 'icc(300)'
for f in exif exif2 app1 app1x app1u xmp iptc iptc2 ps icc icm other size; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.png -Artist=x -XMP:Title=y -IPTC:Keywords=z '-ICC_Profile<=new.icc' $f.png; echo $?
  exiftool -v2 -o ${f}_e.png -EXIF:all= -IPTC:all= $f.png; echo $?
  exiftool -v2 -o ${f}_x.png -XMP:all= -ICC_Profile:all= -Photoshop:all= $f.png; echo $?
  exiftool -o ${f}_t.png -PNG:Title=x $f.png; exiftool -o ${f}_d.png -all= $f.png
done
exiftool -a -G1 -s *_a.png --System:all

### exif-chunks
perl $TOOLS/blocks.pl exif.png 'png(chunk("eXIf", exif("II", 0x10f => "Canon", 0x112 => "#6")))'
perl $TOOLS/blocks.pl header.png 'png(chunk("eXIf", EXIF, exif("II", 0x10f => "Canon")))'
perl $TOOLS/blocks.pl case.png 'png(chunk("exIf", exif("MM", 0x10f => "Canon")))'
perl $TOOLS/blocks.pl zip.png '$exif = exif("II", 0x10f => "Canon"); png(chunk("zxIf", "\0", be32(length $exif), zip($exif)))'
perl $TOOLS/blocks.pl zipcase.png '$exif = exif("II", 0x10f => "Canon"); png(chunk("zXIf", "\0", be32(length $exif), zip($exif)))'
perl $TOOLS/blocks.pl nozip.png 'png(chunk("zxIf", exif("MM", 0x10f => "Canon")))'
perl $TOOLS/blocks.pl bad.png 'png(chunk("eXIf", "garbage"), chunk("eXIf"))'
perl $TOOLS/blocks.pl two.png 'png(chunk("eXIf", exif("II", 0x10f => "Canon")), chunk("eXIf", exif("MM", 0x10f => "Nikon")))'
for f in exif header case zip zipcase nozip bad two; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.png -Artist=x -Orientation#=1 $f.png; echo $?
  exiftool -v2 -o ${f}_d.png -EXIF:all= $f.png; echo $?
  exiftool -v2 -o ${f}_n.png -EXIF:all= -Artist=x $f.png; echo $?
  exiftool -v2 -o ${f}_x.png -XMP:Title=x $f.png; echo $?
  exiftool -o ${f}_m.png -IFD0:Make= $f.png; echo $?
done
exiftool -v2 -z -o new.png -Artist=x -GPSLatitude=5 -GPSLatitudeRef=N -ExifByteOrder=II bad.png
perl $TOOLS/blocks.pl none.png 'png()'
exiftool -v2 -z -o new2.png -Artist=x -ExifIFD:ISO=100 -ExifByteOrder=II none.png
exiftool -v2 -o new3.png '-EXIF<EXIF' -tagsfromfile exif.png '-EXIF' none.png; echo $?

### icc-profiles
perl $TOOLS/blocks.pl new.icc 'icc(300)'
perl $TOOLS/blocks.pl a.png 'png(chunk("iCCP", "the name\0\0", zip(icc(200))), chunk("PLTE", "\0" x 3))'
perl $TOOLS/blocks.pl none.png 'png(chunk("PLTE", "\0" x 3))'
perl $TOOLS/blocks.pl srgb.png 'png(chunk("gAMA", be32(45455)), chunk("sRGB", "\x01"))'
perl $TOOLS/blocks.pl bad.png 'png(chunk("iCCP", "bad\0\0garbage"))'
perl $TOOLS/blocks.pl method.png 'png(chunk("iCCP", "bad\0\x01garbage"), chunk("iCCP", "noname"), chunk("iCCP", "end\0"))'
for f in a none srgb bad method; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.png '-ICC_Profile<=new.icc' $f.png; echo $?
  exiftool -v2 -o ${f}_b.png '-ICC_Profile<=new.icc' -PNG:ProfileName='my profile' $f.png; echo $?
  exiftool -v2 -o ${f}_c.png -PNG:ProfileName=only $f.png; echo $?
  exiftool -v2 -o ${f}_d.png -ICC_Profile:all= $f.png; echo $?
  exiftool -v2 -o ${f}_e.png -PNG:SRGBRendering=Perceptual -PNG:Gamma=2.2 $f.png; echo $?
  exiftool -v2 -o ${f}_f.png -PNG:SRGBRendering= -PNG:Gamma= '-ICC_Profile<=new.icc' $f.png; echo $?
  exiftool -o ${f}_g.png -all= $f.png; echo $?
  exiftool -o ${f}_h.png -PNG:all= $f.png; echo $?
done
exiftool -a -G1 -s -ProfileName -ICC_Profile:ProfileCopyright -Gamma -SRGBRendering *.png

### other-chunks
perl $TOOLS/blocks.pl a.png 'png(chunk("tIME", be16(2020), "\x01\x02\x03\x04\x05"), chunk("pHYs", be32(100, 200), "\0"))'
perl $TOOLS/blocks.pl none.png 'png()'
exiftool -v2 -o b.png -PNG:ModifyDate='2021:02:03 04:05:06' -PNG:PixelsPerUnitX=300 a.png
exiftool -v2 -o c.png -PNG:ModifyDate='2021:02:03 04:05:06' -PNG:PixelsPerUnitX=300 none.png
exiftool -v2 -o d.png -PNG:ModifyDate= -PNG-pHYs:all= a.png
exiftool -v2 -o e.png -PNG:ModifyDate+='1:0:0 1:0:0' -PNG:PixelUnits=meters a.png
exiftool -v2 -o f.png -PNG:PixelsPerUnitX= a.png; echo $?
exiftool -v2 -o g.png -PNG-pHYs:all= -PNG:PixelUnits=Unknown a.png; echo $?
exiftool -v2 -o h.png -PNG:ModifyDate=garbage a.png; echo $?
exiftool -v2 -o i.png -PNG:ModifyDate='2021:02:03' a.png; echo $?
exiftool -v2 -o j.png -XResolution=300 -YResolution=300 -PNG:all= a.png; echo $?

### dates-in-text
perl $TOOLS/blocks.pl a.png 'png(text("Creation Time", "Tue, 5 Mar 2019 10:20:30 +0100"), text("create-date", "2020-01-02T03:04:05+00:00"),
  text("modify-date", "2020-01-02T03:04:05-05:00"), text("TimeStamp", "2020-01-02T03:04:05Z"))'
exiftool -v2 -o b.png -PNG:CreationTime='2021:02:03 04:05:06' -PNG:CreateDate='2021:02:03 04:05:06' a.png
exiftool -v2 -o c.png -PNG:CreationTime='2021:02:03 04:05:06-05:00' -PNG:ModDate='2021:02:03 04:05:06.5+01:00' a.png
exiftool -v2 -o d.png -PNG:CreationTime+='0:0:1 0' -PNG:CreateDate-='1:0' a.png
exiftool -v2 -o e.png -PNG:CreationTime='some text' -PNG:CreateDate='2 March' -PNG:TimeStamp=x a.png; echo $?
exiftool -v2 -api StrictDate -o f.png -PNG:CreationTime='some text' a.png; echo $?
exiftool -v2 -o g.png '-AllDates=2021:02:03 04:05:06' -time:all+=1 a.png; echo $?
exiftool -v2 -o h.png -time:all= a.png; echo $?
exiftool -v2 -o i.png '-PNG:CreationTime<PNG:TimeStamp' '-CreateDate<PNG:CreationTime' '-XMP:CreateDate<PNG:CreateDate' a.png; echo $?
exiftool -a -G1 -s -Time:all --System:all a.png b.png c.png d.png g.png i.png

### xmp-chunks
perl $TOOLS/blocks.pl a.png 'png(itext("XML:com.adobe.xmp", "", xmp("<dc:format>x</dc:format>")))'
perl $TOOLS/blocks.pl zip.png 'png(itext("XML:com.adobe.xmp", "", xmp("<dc:format>x</dc:format>"), 1))'
perl $TOOLS/blocks.pl text.png 'png(text("XML:com.adobe.xmp", xmp("<dc:format>x</dc:format>")))'
perl $TOOLS/blocks.pl old.png 'png(chunk("tXMP", xmp("<dc:format>x</dc:format>")))'
perl $TOOLS/blocks.pl two.png 'png(itext("XML:com.adobe.xmp", "", xmp("<dc:format>x</dc:format>")), itext("XML:com.adobe.xmp", "", xmp("<dc:format>y</dc:format>")))'
perl $TOOLS/blocks.pl none.png 'png()'
for f in a zip text old two none; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.png -XMP:Title=x $f.png; echo $?
  exiftool -v2 -o ${f}_b.png -XMP-dc:Format= $f.png; echo $?
  exiftool -v2 -o ${f}_c.png -XMP:all= $f.png; echo $?
  exiftool -v2 -o ${f}_d.png -XMP:all= -XMP:Title=y $f.png; echo $?
  exiftool -v2 -z -o ${f}_e.png -XMP:Title=y $f.png; echo $?
  exiftool -v2 -o ${f}_f.png -PNG:all= $f.png; echo $?
  exiftool -v2 -o ${f}_g.png -tagsfromfile a.png -XMP $f.png; echo $?
done

### new-iptc
perl $TOOLS/blocks.pl a.png 'png()'
exiftool -v2 -o b.png -IPTC:Keywords=x a.png; exiftool -v2 -m -o c.png -Keywords=x -City=y a.png
exiftool -v2 -o d.png -Photoshop:XResolution=5 a.png; echo $?
exiftool -v2 -o e.png -IPTC:Keywords= b.png; exiftool -v2 -o f.png -Photoshop:all= b.png

### chunks-after-the-image
perl $TOOLS/blocks.pl a.png 'signature(), ihdr(), text("Author", "before"), idat(), text("Title", "after"), chunk("tIME", be16(2020), "\x01\x02\x03\x04\x05"),
  ztext("Comment", "compressed"), chunk("eXIf", exif("II", 0x10f => "Canon")), itext("XML:com.adobe.xmp", "", xmp("<dc:format>x</dc:format>")), iend()'
perl $TOOLS/blocks.pl b.png 'signature(), ihdr(), idat(), idat(), text("Title", "after"), chunk("SEEK"), text("Comment", "last"), iend()'
perl $TOOLS/blocks.pl c.png 'signature(), ihdr(), idat(), text("Title", "after"), idat(), text("Comment", "last"), chunk("abCd", "x"), iend()'
for f in a b c; do
  echo "-- $f"; exiftool -v3 -o ${f}_a.png -PNG:Label=new $f.png; echo $?
  exiftool -v2 -o ${f}_b.png -PNG:Title=new -PNG:Comment=new -Artist=x $f.png; echo $?
  exiftool -v2 -o ${f}_c.png -PNG:Title= -PNG:Comment= -EXIF:all= $f.png; echo $?
  exiftool -v2 -o ${f}_d.png -all= $f.png; echo $?
  exiftool -v2 -fast -o ${f}_e.png -XMP:Title=x $f.png; echo $?
  exiftool -v2 -api ForceWrite=PNG -o ${f}_f.png -PNG:Title-=x $f.png; echo $?
  exiftool -o ${f}_g.png -PNG:Software-=x $f.png; echo $?
done
exiftool -validate -warning -a ?.png ?_?.png; exiftool -a -G1 -s -PNG:all -EXIF:all -XMP:all ?_a.png

### trailers
perl $TOOLS/blocks.pl a.png 'png(text("Title", "x")), "some more data"'
perl $TOOLS/blocks.pl b.png 'png(text("Title", "x")), text("Comment", "in the trailer"), "abc"'
perl $TOOLS/blocks.pl new.dat '"trailer"'
for f in a b; do
  exiftool -v2 -o ${f}_a.png -PNG:Title=new $f.png; exiftool -v2 -o ${f}_b.png -trailer:all= $f.png
  exiftool -v2 -o ${f}_c.png -all= $f.png; exiftool -v2 -o ${f}_d.png -Trailer= $f.png; echo $?
  exiftool -v2 -o ${f}_e.png '-Trailer<=new.dat' $f.png; echo $?
done
perl $TOOLS/blocks.pl c.png 'png()'; exiftool -v2 -o c_b.png -trailer:all= c.png; echo $?

### damaged
perl $TOOLS/blocks.pl crc.png '$t = text("Title", "old"); substr($t, -1) = "x"; $u = chunk("abCd", "x"); substr($u, -1) = "y"; png($t, $u)'
perl $TOOLS/blocks.pl short.png 'part(png(text("Title", "old")), 0, 60)'
perl $TOOLS/blocks.pl noend.png 'part(png(text("Title", "old")), 0, -12)'
perl $TOOLS/blocks.pl endcrc.png 'part(png(text("Title", "old")), 0, -2)'
perl $TOOLS/blocks.pl size.png 'png(be32(0x80000000), "tEXt", "abc")'
perl $TOOLS/blocks.pl long.png 'png(be32(5000), "tEXt", "abc")'
perl $TOOLS/blocks.pl nohdr.png 'signature(), text("Title", "old"), idat(), iend()'
perl $TOOLS/blocks.pl apple.png 'signature(), chunk("CgBI", "\x50\0\x20\x02"), ihdr(), idat(), iend()'
perl $TOOLS/blocks.pl only.png 'signature()'
perl $TOOLS/blocks.pl nodata.png 'signature(), ihdr(), iend()'
perl $TOOLS/blocks.pl other.png '"\x89PNG\r\n\x1a\r", ihdr(), idat(), iend()'
for f in crc short noend endcrc size long nohdr apple only nodata other; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.png -PNG:Title=new -PNG:Comment=new $f.png; echo $?
  exiftool -m -o ${f}_b.png -PNG:Title=new $f.png; echo $?; exiftool -m -o ${f}_c.png -all= $f.png; echo $?
  exiftool -fast -o ${f}_d.png -PNG:Title=new $f.png; echo $?
done

### mng-and-jng
perl $TOOLS/blocks.pl a.mng '"\x8aMNG\r\n\x1a\n", chunk("MHDR", be32(2, 1, 1000, 1, 1, 1, 1)), text("Title", "old"), chunk("TERM", "\x03\0", be32(1, 2)),
  chunk("SAVE"), ihdr(), idat(), iend(), text("Comment", "after"), chunk("SEEK"), text("Author", "later"), chunk("MEND")'
perl $TOOLS/blocks.pl a.jng '"\x8bJNG\r\n\x1a\n", chunk("JHDR", be32(2, 1), "\x0a\x08\x08\0\0\0\0\0"), chunk("JDAT", jpeg()), text("Title", "after"),
  chunk("JDAA", jpeg()), chunk("JSEP"), iend()'
for f in a.mng a.jng; do
  echo "-- $f"; exiftool -v3 -o b.${f#a.} -PNG:Title=new -PNG:Label=x -Artist=y -XMP:Title=z $f; echo $?
  exiftool -v2 -o c.${f#a.} -all= $f; echo $?
  exiftool -v2 -o d.${f#a.} -PNG:Comment= -PNG:Author= $f; echo $?
done
exiftool -a -G1 -s -PNG:all -EXIF:all -XMP:all -Warning ?.mng ?.jng

### jumbf-and-seal
perl $TOOLS/blocks.pl a.png 'png(chunk("caBX", be32(16), "jumb", be32(8), "free"), chunk("seAl", "<seal seal=\x271\x27 kv=\x272\x27/>"))'
exiftool -v2 -o b.png -JUMBF:all= a.png; exiftool -v2 -o c.png -SEAL:all= a.png; exiftool -v2 -o d.png -PNG:Title=x a.png
exiftool -v2 -o e.png -all= a.png; exiftool -v2 -o f.png '-all:all=' --JUMBF:all a.png

### user-defined-text
cat > config <<'X'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::PNG::TextualData' => {
        MyText => { },
        'my international' => { Name => 'MyInternational', iTXt => 1 },
        MyList => { Name => 'MyList', List => 1, Writable => 'lang-alt' },
        NonStandard => { Name => 'MyOther', NonStandard => 1, ValueConv => 'lc $val', ValueConvInv => 'uc $val' },
    },
);
1;
X
perl $TOOLS/blocks.pl a.png 'png(text("MyText", "old"), text("my international", "old"), text("NonStandard", "OLD"))'
perl $TOOLS/blocks.pl none.png 'png()'
exiftool -config config -v2 -o b.png -MyText=new -MyInternational=new -MyOther=new a.png; echo $?
exiftool -config config -v2 -o c.png -MyText=new -MyInternational=new -MyOther=new -MyInternational-de=neu none.png; echo $?
exiftool -config config -v2 -o d.png -MyText= -PNG:MyInternational= -MyOther= c.png; echo $?
exiftool -config config -a -G1 -s -PNG:all a.png b.png c.png d.png

### samples
exiftool -v2 -o a.png -PNG:Title=x -Artist=y -XMP:Creator=z -ICC_Profile:all= $IMAGES/PNG.png
exiftool -v3 -o b.png -all= $IMAGES/PNG.png
exiftool -o c.png -tagsfromfile $IMAGES/Writer.jpg -all:all -unsafe $IMAGES/PNG.png
exiftool -o d.png -tagsfromfile $IMAGES/XMP.jpg -all:all $IMAGES/PNG.png
exiftool -o e.png -tagsfromfile $IMAGES/ICC_Profile.icc -icc_profile $IMAGES/PNG.png

### dates
# Dates are only checked and converted with the StrictDate option.
cp $IMAGES/PNG.png a.png
for v in '2020:01:02 03:04:05' '2020:01:02 03:04' '2020:13:02 03:04:05' '2020:01:02 03:04:05.123' \
    '2020:01:02 03:04:05-05:00' '2020:01:02 03:04:05Z' '2020:01:02 03:04:05 +0100' '2020:01:02 03:04:05 Zebra' \
    '2020:01:02 03:04-01:00' '2020:01:02' '' 'abc' '2020:01:02 03:04:05.5+01:00 more' ' 2020:01:02 03:04:05'; do
  for o in 1 0; do
    echo "== $v, $o"
    exiftool -api StrictDate=$o -PNG:CreationTime="$v" -o b.png a.png
    exiftool -s -PNG:CreationTime -validate -warning -a b.png
    exiftool -v3 b.png | grep -A3 -i creation
    rm -f b.png
  done
done
for v in 'Mon, 1 Jan 2018 12:10:22 EST' '1 jan 18 1:10' '1 JAN 71 1:10:22 Z' '1 Jan 70 1:10:22 z' '1 Jan 99 1:10:22 +0100' \
    '1 Jan 100 1:10:22 -01:00x' '1 Jan 5 1:10:22 +1:00' '1 Jan 2020 1:10:22 Q' '1 Jan 2020 1:10:22 foo' '1 Jan 2020 1:10 PST more' \
    '1Jan2020 1:10:22 A' '32 Dec 2020 25:61:62 UT' '12345678901234567890 Dec 99999999999999999999 1:10' '1 Jan 2018 1:102:33' \
    '1 Jan 2018 1:10:2' '1 Jan 2018 1:10 +0530' '1 Jan 2018 1:10 +053'; do
  echo "== $v"
  exiftool "-PNG:CreationTime=$v" -o b.png a.png
  exiftool -s -PNG:CreationTime b.png
  exiftool -s -PNG:CreationTime -warning -api StrictDate b.png
  exiftool -s -PNG:CreationTime -warning -validate -a b.png
  exiftool -tagsfromfile b.png '-exif:DateTimeOriginal<PNG:CreationTime' -api StrictDate -o c.png a.png
  exiftool -s -DateTimeOriginal -a c.png
  rm -f b.png c.png
done

### large-image-data
# Chunks with more than 10000000 bytes are copied without reading them completely.
perl -e '
    use Compress::Zlib;
    sub chunk { my ($t, $d) = @_; return pack("N", length $d) . $t . $d . pack("N", crc32($t . $d)) }
    my $start = "\x89PNG\r\n\x1a\n" . chunk("IHDR", pack("N2C5", 1, 1, 8, 0, 0, 0, 0));
    sub file { my $name = shift; open my $fh, ">:raw", $name or die; print $fh $start, @_ }
    my $large = chunk("IDAT", compress("\0\0") . "x" x 9999991);
    file("large.png", $large, chunk("IEND", ""));
    file("cut.png", substr $large, 0, -5);
    file("cutcrc.png", substr $large, 0, -2);
    file("cutsize$_.png", pack("N", $_), "IDAT", "x" x 100) foreach 0x7fffffff, 0x80000000, 0xffffffff;
'
for f in *.png; do
  echo "== $f"
  exiftool -a -G1 -s -validate -warning -error -ImageDataHash $f
  exiftool -v3 $f | grep -v Date
  exiftool -PNG:Comment=x -XMP:Title=t -o out.dat $f; echo $?
  if [ -e out.dat ]; then cksum < out.dat; rm out.dat; fi
  cat $f | exiftool -a -G1 -s -fast - | grep -v System
done

### chunks-for-profiles
# Profiles as text, compressed EXIF, and trailers of Samsung phones
perl -e '
    use Compress::Zlib;
    sub chunk { my ($t, $d) = @_; return pack("N", length $d) . $t . $d . pack("N", crc32($t . $d)) }
    my $start = "\x89PNG\r\n\x1a\n" . chunk("IHDR", pack("N2C5", 1, 1, 8, 0, 0, 0, 0));
    my $data = chunk("IDAT", compress("\0\0"));
    my $end = chunk("IEND", "");
    sub file { my $name = shift; open my $fh, ">:raw", "$name.png" or die; print $fh $start, @_ }
    my $exif = "Exif\0\0MM\0\x2a\0\0\0\x08\0\1\1\x0f\0\2\0\0\0\2A\0\0\0\0\0\0\0";
    my $tiff = substr $exif, 6;
    my $raw = sub {
        my $hex = join "\n", unpack("H*", $exif) =~ /.{1,72}/g;
        return chunk("tEXt", "Raw profile type $_[0]\0\n$_[0]\n" . sprintf("%8d", length $exif) . "\n$hex\n");
    };
    file("raw_$_", $raw->($_), $data, $end) foreach qw(APP1 exif xmp iptc icc icm 8bim jpeg);
    file("zxif$_", chunk("zxIf", chr($_) . pack("N", length $tiff) . compress($tiff)), $data, $end) foreach 0, 1;
    file("zxif_empty", chunk("zxIf", ""), $data, $end);
    file("exif_empty", chunk("eXIf", ""), $data, $end);
    file("exif_header", chunk("eXIf", $exif), $data, $end);
    file("exif_bad", chunk("eXIf", "xx$tiff"), $data, $end);
    file("late", $data, chunk("eXIf", $tiff), chunk("tEXt", "Comment\0c"), chunk("iTXt", "XML:com.adobe.xmp\0\0\0\0\0<x/>"), $end);
    my $block = pack("v2V", 0, 0x0a01, 14) . "Image_UTC_Data1600000000000";
    my $dir = "SEFH" . pack("V2v2V2", 101, 1, 0, 0x0a01, length $block, length $block);
    my $trailer = $block . $dir . pack("V", length $dir) . "SEFT";
    file("trailer", $data, $end, $trailer);
    file("trailer_junk", $data, $end, "junk", $trailer);
    file("trailer_cut", $data, $end, substr $trailer, 5);
    file("trailer_other", $data, $end, "x" x 100, "\0\0QDIOBS");
    file("trailer_none", $data, $trailer);
'
for f in *.png; do
  echo "== $f"
  exiftool -a -G1 -s --system:all $f
  exiftool -a -G1 -s -validate -warning -error $f
  exiftool -v3 $f | grep -v Date
  exiftool -PNG:Comment=x -XMP:Title=t -EXIF:Artist=a -o out.dat $f; echo $?
  if [ -e out.dat ]; then exiftool -a -G1 -s --system:all out.dat; cksum < out.dat; rm out.dat; fi
  exiftool -v2 -ICC_Profile:all= -EXIF:all= -trailer:all= -o out.dat $f | grep -v Date
  if [ -e out.dat ]; then cksum < out.dat; rm out.dat; fi
done
