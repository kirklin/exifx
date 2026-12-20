# Blocks of GIF images and comments of PPM images. Most of these files are made by blocks.pl.

### comments
perl $TOOLS/blocks.pl none.gif 'gif()'
perl $TOOLS/blocks.pl one.gif 'gif(ext(0xfe, "old"))'
perl $TOOLS/blocks.pl three.gif 'gif(ext(0xfe, "one"), ext(0xf9, "\0\5\0\0"), ext(0xfe, "two", " parts"), ext(0xfe, "three"))'
perl $TOOLS/blocks.pl empty.gif 'gif(ext(0xfe))'
perl $TOOLS/blocks.pl old.gif 'gif_header("87a"), frame(), ";"'
perl $TOOLS/blocks.pl after.gif 'gif_header(), frame(), ext(0xfe, "after the image"), ";"'
perl -e 'print "comment " x 100' > long.txt
for f in none one three empty old after; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.gif -Comment=new $f.gif; echo $?
  exiftool -v2 -o ${f}_b.gif -Comment= $f.gif; echo $?
  exiftool -v2 -o ${f}_c.gif '-Comment<=long.txt' $f.gif; echo $?
  exiftool -v2 -o ${f}_d.gif -Comment-=one -Comment=x $f.gif; echo $?
  exiftool -v2 -o ${f}_e.gif -all= $f.gif; echo $?
  exiftool -v2 -o ${f}_f.gif -File:all= -Comment=only $f.gif; echo $?
  exiftool -v2 -o ${f}_g.gif -XMP:Title=x $f.gif; echo $?
  exiftool -v2 -o ${f}_h.gif -Comment-=three -Comment= $f.gif; echo $?
  exiftool -v2 -o ${f}_i.gif -Comment^= $f.gif; echo $?
done
exiftool -a -Comment -GIFVersion -Duration *.gif

### application-extensions
perl $TOOLS/blocks.pl new.icc 'icc(600)'
perl $TOOLS/blocks.pl none.gif 'gif()'
perl $TOOLS/blocks.pl xmp.gif 'gif("!\xff\x0bXMP DataXMP", xmp("<dc:format>x</dc:format>"), "\x01", join("", map chr, reverse 0 .. 255), "\0")'
perl $TOOLS/blocks.pl icc.gif 'gif(ext(0xff, "ICCRGBG1012", icc(600)))'
perl $TOOLS/blocks.pl others.gif 'gif(ext(0xff, "NETSCAPE2.0", "\1\5\0"), ext(0xff, "ANIMEXTS1.0", "\1\5\0"), ext(0xff, "fractintAB", "x"), ext(0xff, "MIDICTRLJon", "midi"),
  ext(0xff, "MIDISONGDm7", "MThd"), ext(0xff, "C2PA_GIF\1\0\0", be32(16), "jumb", be32(8), "free"), ext(0xff, "SEAL____1.0", "x"))'
perl $TOOLS/blocks.pl two.gif 'gif("!\xff\x0bXMP DataXMP", xmp("<dc:format>x</dc:format>"), "\0", ext(0xff, "ICCRGBG1012", icc(200)), ext(0xff, "ICCRGBG1012", icc(300)))'
for f in none xmp icc others two; do
  echo "-- $f"; exiftool -v2 -o ${f}_a.gif -XMP:Title=x -Comment=c $f.gif; echo $?
  exiftool -v2 -o ${f}_b.gif '-ICC_Profile<=new.icc' $f.gif; echo $?
  exiftool -v2 -o ${f}_c.gif -XMP:all= $f.gif; echo $?
  exiftool -v2 -o ${f}_d.gif -ICC_Profile:all= $f.gif; echo $?
  exiftool -v2 -o ${f}_e.gif -all= $f.gif; echo $?
  exiftool -v2 -o ${f}_f.gif -XMP:all= -XMP:Title=y $f.gif; echo $?
  exiftool -v2 -o ${f}_g.gif -JUMBF:all= $f.gif; echo $?
  exiftool -v2 -o ${f}_h.gif -SEAL:all= $f.gif; echo $?
  exiftool -v2 -o ${f}_i.gif -GIF:AnimationIterations=3 $f.gif; echo $?
  exiftool -v2 -o ${f}_j.gif -tagsfromfile xmp.gif -XMP -tagsfromfile icc.gif -ICC_Profile $f.gif; echo $?
done
exiftool -a -G1 -s -XMP:all -ICC_Profile:all -Warning *.gif | cksum

### blocks-after-the-image
perl $TOOLS/blocks.pl a.gif 'gif_header(), ext(1, "\0" x 12, "some ", "text"), frame(), ext(0xff, "ICCRGBG1012", icc(200)), ext(0xfe, "comment"), frame(), ";", "trailer"'
perl $TOOLS/blocks.pl b.gif '"GIF89a", le16(2, 1), "\0\0\0", ",", le16(0, 0, 2, 1), "\x80", "\0" x 6, "\x02\x02\x44\x0a\0", ext(0x99, "unknown"), ";"'
for f in a b; do
  exiftool -v2 -o ${f}_a.gif -XMP:Title=x -Comment=new $f.gif; echo $?
  exiftool -v2 -o ${f}_b.gif -ICC_Profile:all= -Comment=new $f.gif; echo $?
  exiftool -v2 -o ${f}_c.gif -all= -Comment=new $f.gif; echo $?
  exiftool -v2 -o ${f}_d.gif -trailer:all= $f.gif; echo $?
done
exiftool -v3 a.gif b.gif | grep -v 'Date = '

### damaged
i=0
perl $TOOLS/blocks.pl all.gif 'gif(ext(0xfe, "comment"), ext(1, "\0" x 12, "text"), ext(0xff, "ICCRGBG1012", icc(140)), ext(0xf9, "\1\5\0\1"))'
for n in 5 6 12 13 18 19 20 21 25 29 31 40 46 47 50 57 60 200 215 222 225 230 235 236 240 243; do
  perl $TOOLS/blocks.pl a.gif "part(file('all.gif'), 0, $n)"
  exiftool -v2 -o $n.gif -XMP:Title=x -Comment=new a.gif; echo $?
done
perl $TOOLS/blocks.pl b.gif '"GIF88a", part(gif(), 6)'; exiftool -o c.gif -Comment=x b.gif; echo $?

### landing-zones
cat > config <<'X'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::GIF::Extensions' => {
        'MYAPPEXT/1.0' => { Name => 'MyExtension', Writable => 1 },
        'MYSUBDIR/1.0' => { Name => 'MyDir', Writable => 1, IncludeLengthBytes => 1, SubDirectory => { TagTable => 'Image::ExifTool::XMP::Main' } },
    },
);
1;
X
perl $TOOLS/blocks.pl a.gif 'gif(ext(0xff, "MYAPPEXT1.0", "old"), ext(0xff, "MYSUBDIR1.0", "x" x 20))'
perl $TOOLS/blocks.pl none.gif 'gif()'
for f in a none; do
  exiftool -config config -v2 -o ${f}_a.gif -MyExtension=new $f.gif; echo $?
  exiftool -config config -v2 -o ${f}_b.gif -MyExtension= $f.gif; echo $?
  exiftool -config config -v2 -o ${f}_c.gif -XMP:Title=x $f.gif; echo $?
done
exiftool -config config -a -G1 -s -GIF:all *.gif

### length-bytes-and-duplicates
# an extension may include the length bytes in its value (1: null padding, 2: a landing zone)
cat > config <<'X'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::GIF::Extensions' => {
        'PADDING1/1.0' => { Name => 'PaddedOne', Writable => 1, IncludeLengthBytes => 1 },
        'LANDING2/1.0' => { Name => 'LandingZone', Writable => 1, IncludeLengthBytes => 2, Terminator => 'END' },
        'ENDINGS1/1.0' => { Name => 'WithEnd', Writable => 1, IncludeLengthBytes => 1, Terminator => 'END' },
    },
);
1;
X
perl $TOOLS/blocks.pl none.gif 'gif()'
perl $TOOLS/blocks.pl old.gif 'gif(ext(0xff, "PADDING11.0", "some\0data"), ext(0xff, "LANDING21.0", "dataENDmore\0"), ext(0xff, "ENDINGS11.0", "no end\0x"))'
i=0
for text in '\004abcd' '\004abcdef' '\001a\002bc' '\377short' 'END' '\003ENDx' ''; do
  i=$((i + 1))
  printf "$text" > value
  for f in none old; do
    for tag in PaddedOne LandingZone WithEnd; do
      exiftool -config config -v2 -o $f$i$tag.gif "-$tag<=value" $f.gif; echo $?
    done
  done
done
exiftool -config config -a -G1 -s -b -GIF:all none1*.gif old*.gif | od -c | head -60
# blocks that are found again after they were added in front of the first image
perl $TOOLS/blocks.pl late.gif 'gif_header(), frame(), "!\xff\x0bXMP DataXMP", xmp("<dc:format>x</dc:format>"), "\x01", join("", map chr, reverse 0 .. 255), "\0", ext(0xff, "ICCRGBG1012", icc(200)), ";"'
perl $TOOLS/blocks.pl new.icc 'icc(300)'
exiftool -v2 -o late1.gif -XMP:Title=x late.gif; echo $?
exiftool -v2 -o late2.gif '-ICC_Profile<=new.icc' late.gif; echo $?
exiftool -v2 -o late3.gif -XMP:Title=x '-ICC_Profile<=new.icc' late.gif; echo $?
exiftool -v2 -o late4.gif -XMP:all= -XMP:Title=x -ICC_Profile:all= late.gif; echo $?
exiftool -a -G1 -s -XMP:all -ICC_Profile:ProfileCMMType -Warning late*.gif

### samples
exiftool -v2 -o a.gif -XMP:Creator=z -Comment=x $IMAGES/GIF.gif
exiftool -v3 -o b.gif -all= $IMAGES/GIF.gif
exiftool -o c.gif -tagsfromfile $IMAGES/Writer.jpg -all:all -unsafe $IMAGES/GIF.gif
exiftool -o d.gif -tagsfromfile $IMAGES/XMP.jpg -XMP $IMAGES/GIF.gif
exiftool -o e.gif -tagsfromfile $IMAGES/ICC_Profile.icc -icc_profile $IMAGES/GIF.gif

### ppm-comments
printf 'P6\n# old comment\n2 1\n255\nabcdef' > a.ppm
printf 'P6 2 1 255 abcdef' > none.ppm
printf 'P5\n# one\n#two\n# three\n3 1\n# more\n255\nabc' > b.pgm
printf 'P4\n#\n8 1\n\377' > c.pbm
printf 'P3\n2 1\n#only here\n255\n1 2 3 4 5 6\n' > d.ppm
printf 'P6\r\n# old comment\r\n2 1\r\n255\nabcdef' > e.ppm
printf 'P5\n# <seal seal="1" kv="2"/>\n3 1\n255\nabc' > f.pgm
for f in a.ppm none.ppm b.pgm c.pbm d.ppm e.ppm f.pgm; do
  x=${f#*.}; n=${f%.*}
  echo "-- $f"; exiftool -v2 -o ${n}_a.$x -Comment=new $f; echo $?
  exiftool -v2 -o ${n}_b.$x "-Comment=two
lines" $f; echo $?
  exiftool -v2 -o ${n}_c.$x -Comment= $f; echo $?
  exiftool -v2 -o ${n}_d.$x -all= $f; echo $?
  exiftool -v2 -o ${n}_e.$x -SEAL:all= $f; echo $?
  exiftool -v2 -o ${n}_f.$x -Comment-='old comment' -Comment=changed $f; echo $?
  exiftool -v2 -o ${n}_g.$x -Comment-=other $f; echo $?
  exiftool -v2 -o ${n}_h.$x -Comment^= $f; echo $?
done
perl -e 'print "comment " x 500' > long.txt
exiftool -o long.ppm '-Comment<=long.txt' a.ppm; exiftool -v2 -o longer.ppm -Comment=short long.ppm; exiftool -s -PPM:all -File:all --System:all long.ppm

### ppm-damaged
printf 'P6\n# comment without end' > a.ppm
printf 'P6\n# x\n2 a\n255\nabcdef' > b.ppm
printf 'P6\n2 1\n' > c.ppm
printf 'P7\n2 1\n255\nabcdef' > d.ppm
printf 'P6' > e.ppm
perl -e 'print "P6\n# ", "x" x 3000, "\n2 1\n255\nabcdef", "y" x 3000' > f.ppm
for f in a b c d e f; do exiftool -v2 -o ${f}_a.ppm -Comment=new $f.ppm; echo $?; done
