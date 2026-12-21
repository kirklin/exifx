# Changes of movies, and of images that consist of boxes or chunks like a movie. (The files that ExifTool
# writes are compared, too.)

### change-boxes
perl $TOOLS/video.pl d boxes
exiftool -v -o a/ -Artist=x -XMP:Title=title -Keys:Author=y d/* | grep -v '^Rewriting\|^  Rewriting'
exiftool -o b/ -Rotation=180 '-GPSCoordinates=1 2 3' d/*
exiftool -o c/ -Rotation=270 -UserData:all= d/*
exiftool -o e/ -all= d/*
for n in 0 2; do echo "-- $n"; exiftool -o f$n/ -api LargeFileSupport=$n -ItemList:Title=x d/size*; done

### change-chunks
perl $TOOLS/video.pl d chunks
exiftool -v -o a/ -Artist=x -XMP:Title=title d/*.webp
exiftool -o b/ -all= d/*.webp
exiftool -o c/ -XMP:all= d/*.webp
exiftool -o e/ -EXIF:all= -XMP:Title=title d/*.webp

### change-images
perl $TOOLS/video.pl d images
exiftool -v -o a/ -Artist=x -XMP:Title=title -IPTC:Keywords=y d/*
exiftool -o b/ -all= d/*
exiftool -o c/ -all= -Artist=x d/*
exiftool -v2 -o e/ -api Compress=0 -Artist=x -XMP:Title=title d/*
exiftool -v2 -o f/ -api Compress=1 -Artist=x -XMP:Title=title d/*
exiftool -v2 -o g/ -Jpeg2000:ColorSpecMethod=1 -Jpeg2000:ColorSpace=17 d/*
exiftool -v2 -o h/ -XML=text -EXIF:all= d/*
exiftool -o i/ -Jpeg2000:all= -XMP:all= d/*

### random-movies
perl $TOOLS/random.pl d movie 40
exiftool -v -o a/ -Artist=x -XMP:Title=title -Keys:Author=y d/* | grep -v '^Rewriting\|^  Rewriting'
exiftool -o b/ -all= d/*
exiftool -m -o c/ -Rotation=90 -ItemList:Comment=x -CreateDate='2020:01:02 03:04:05' d/*
exiftool -a -G1 -s --system:all a/*

### random-images
perl $TOOLS/random.pl d heif 40
exiftool -v -o a/ -Artist=x -XMP:Title=title d/*
exiftool -v -o b/ -api Compress=1 -Artist=x -XMP:Title=title d/*
exiftool -o c/ -EXIF:all= -XMP:Title=title d/*
exiftool -o e/ -all= d/*
exiftool -a -G1 -s --system:all a/*

### trailers
# Files with trailers of cameras and phones
perl $TOOLS/random.pl d camera 25; perl $TOOLS/random.pl e phone 25
exiftool -v -o a/ -Insta360:all= d/*
exiftool -v -o b/ -trailer:all= d/* e/*
exiftool -v -o c/ -Artist=x d/* e/*
exiftool -v -o f/ -Google:all= -Vivo:all= e/*

### covers
for f in PNG.png BMP.bmp GIF.gif ExifTool.jpg; do
  exiftool -v2 -o $f.mov "-ItemList:CoverArt<=$IMAGES/$f" $IMAGES/QuickTime.mov
  exiftool -a -G1 -s -ItemList:all $f.mov
done
exiftool -v2 -o text.m4a -ItemList:CoverArt=abc $IMAGES/QuickTime.m4a

### languages
# (a key isn't deleted while there is another language for it, and the order of several new
# languages is random)
cp $IMAGES/QuickTime.mov start.mov
exiftool -v2 -o start2.mov -Keys:Title=title -ItemList:Title=title -UserData:Title=title start.mov
exiftool -v2 -o a.mov -Keys:Title-fra=titre start2.mov
for t in Keys ItemList UserData; do
  exiftool -v2 -o b_$t.mov -$t:Title= -$t:Title-spa-ES=nombre a.mov
  exiftool -v2 -o c_$t.mov -$t:Title-deu=Titel a.mov
  exiftool -v2 -o i_$t.mov -$t:Title-ZZ=x c_$t.mov
  exiftool -v2 -o j_$t.mov -$t:Title-und=y a.mov
  exiftool -v2 -o d_$t.mov -$t:Title-fra= a.mov
  exiftool -v2 -o e_$t.mov -$t:Title-x-other=z a.mov
  exiftool -v2 -o k_$t.mov -$t:Title-frab=z a.mov
  exiftool -v2 -o f_$t.mov -api QuickTimeUndLang=1 -$t:Title=again -$t:Comment=new a.mov
done
for t in Make CameraID DateTimeOriginal Rating LocationName Keywords TrackNumber BeatsPerMinute; do
  exiftool -v2 -o g_$t.mov -UserData:$t-fra=5 a.mov
  exiftool -v2 -o h_$t.mov -ItemList:$t-fra-CA=5 a.mov
done
exiftool -a -G1 -s -Title:all -Title -Comment *.mov

### positions
# A movie whose media data is so far away that its positions can't grow any more. (The file has a hole of 4 GB.)
perl -e 'sub atom { my $d = join "", @_[1..$#_]; pack("N", 8 + length $d) . $_[0] . $d }
my $format = atom("stsd", pack("N2", 0, 1), atom("avc1", "\0" x 6, pack("n", 1), "\0" x 70));
my $table = atom("stbl", $format, atom("stco", pack("N3", 0, 1, 0xfffffff0)));
my $source = atom("dinf", atom("dref", pack("N2", 0, 1), atom("url ", pack("N", 1))));
my $start = atom("ftyp", "qt  \0\0\0\0qt  ") . atom("moov", atom("trak", atom("mdia",
    atom("hdlr", "\0" x 8, "vide", "\0" x 12), atom("minf", $source, $table))));
open my $fh, "+>:raw", "far.mov" or die;
print $fh $start, pack("Na4NN", 1, "mdat", 1, 0);
close $fh; truncate "far.mov", length($start) + (1 << 32)'
exiftool -o a.mov -XMP:Title=title far.mov
exiftool -a -G1 -s -ee -api LargeFileSupport=0 --system:all far.mov
exiftool -a -G1 -s -ee --system:all far.mov
rm far.mov
