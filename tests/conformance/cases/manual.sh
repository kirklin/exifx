# The statements and examples of the manual (docs/exifx.pod), one command per line. See $TOOLS/manual.sh for the files.

### tags-1
. $TOOLS/manual.sh <<'END'
exiftool -CreateDate a.jpg b.jpg
exiftool -EXIF:CreateDate -XMP:Creator -1IPTC:City -all a.jpg | head -30
exiftool -a -Doc1:all -ee b.jpg
exiftool -G5 -api savepath -exififd:all a.jpg | head; exiftool -G5:6 -ISO -api saveformat a.jpg; exiftool -exif-exififd:all -api savepath a.jpg; exiftool -7ID-36867:all a.jpg
exiftool -listg; exiftool -listg3; exiftool -listg8 ; exiftool -listg9
exiftool -EXIF:All a.jpg; exiftool -a -all:make a.jpg; exiftool '-*:make' -G1 a.jpg; exiftool '-?ake' '-*tion*' a.jpg
exiftool -Orientation# -Orientation -S a.jpg; exiftool -Orientation -S -n a.jpg
exiftool -All a.jpg | head -5
END

### tags-2
. $TOOLS/manual.sh <<'END'
exiftool a.jpg --make -make; exiftool a.jpg --exif:all --*e* | head; exiftool -x make -exif:all a.jpg | head; exiftool --make -if '$make' a.jpg
exiftool -all= --exif:all dst.jpg; exiftool -a -G1 dst.jpg | tail -40
exiftool -all= -tagsfromfile @ -artist -software dst.jpg; exiftool -a -G1 dst.jpg | tail -40
exiftool --xmp-crs:all image1.jpg | tail; exiftool --xmp-dc:all -xmp:all image1.jpg; exiftool --xmp-dc:creator -xmp:all image1.jpg; exiftool --xmp-all:creator -xmp:all image1.jpg
exiftool -comment=wow a.jpg; exiftool -comment a.jpg; exiftool -comment= a.jpg; exiftool -comment a.jpg; exiftool -comment^= a.jpg; exiftool -comment -s a.jpg; exiftool -comment^=x a.jpg; exiftool -comment -s a.jpg
exiftool -keywords+=one -keywords+=two -keywords-=one -overwrite_original src.jpg; exiftool -keywords src.jpg
exiftool -createdate+=1 -modifydate-=1:0:0\ 0 a.jpg; exiftool -createdate -modifydate a.jpg; exiftool -iso+=5 -fnumber-=8 -fnumber+=-1 a.jpg; exiftool -iso -fnumber a.jpg
exiftool -comment-=old -comment=new dst.jpg; exiftool -comment dst.jpg
END

### tags-3
. $TOOLS/manual.sh <<'END'
exiftool -title=x -city=y dst.jpg; exiftool -G1 -a -title -city dst.jpg
exiftool '-*date=2020:01:01 00:00:00' a.jpg; exiftool -a -G1 '-*date' a.jpg | grep -v File
exiftool -all= -o x.jpg a.jpg -v2; exiftool -XMP-dc:All= image1.jpg; exiftool -xmp:all image1.jpg
exiftool -all= image.jpg; exiftool -adobe:all -G1 image.jpg; exiftool -all= -tagsfromfile @ -colorspacetags b.jpg; exiftool -G1 -a b.jpg | tail -20
exiftool -listd
for g in EXIF IFD0 ExifIFD Photoshop; do cp a.jpg t.jpg; exiftool -$g:all= t.jpg -v2 -o $g.jpg; exiftool -G1 -a -s -$g:all -iptc:all $g.jpg; done
exiftool -exif:all= dst.tiff -o x.tif; exiftool -a -G1 -s x.tif | tail -20
exiftool -canonmodelid=5 -ownername=x -canon:all= a.jpg; exiftool -ownername a.jpg
END

### tags-4
. $TOOLS/manual.sh <<'END'
cp $IMAGES/PDF.pdf .; exiftool -title=x PDF.pdf; exiftool -title PDF.pdf; exiftool -PDF-update:all= PDF.pdf; exiftool -title PDF.pdf; cmp PDF.pdf $IMAGES/PDF.pdf && echo same
exiftool -time:all= --exif:time:all a.jpg -v2; exiftool -time:all -G1 a.jpg | grep -v System; exiftool -2all:all= b.jpg -v2 | tail -20; exiftool -all:all= c.jpg -v2 | tail -5
exiftool -APP14:All= image.jpg; exiftool -Adobe:All= image.jpg; exiftool -all= --app0:all --app1:all image.jpg; exiftool -G1 -a -s image.jpg | tail -8
exiftool -createdate='2001:01:01 01:01:01' -createdate+=1 a.jpg; exiftool -createdate a.jpg
exiftool -xmp-dc:date+=1 -xmp-dc:date='2001:01:01' image1.jpg; exiftool -xmp-dc:date image1.jpg; exiftool -globaltimeshift 1 -tagsfromfile @ -xmp-dc:date image1.jpg; exiftool -xmp-dc:date image1.jpg
exiftool -iso=0x64 -exposuretime=1/3 -fnumber=28/10 a.jpg; exiftool -iso -exposuretime -fnumber a.jpg -n
echo text > c.txt; echo hello > a.txt; exiftool '-comment<=c.txt' a.jpg; exiftool -comment -b a.jpg; exiftool '-comment<=%d%f.txt' a.jpg; exiftool -comment -b a.jpg; exiftool '-comment<=' a.jpg; exiftool -comment a.jpg; exiftool '-keywords+<=c.txt' a.jpg; exiftool '-keywords-<=c.txt' '-keywords+<=a.txt' a.jpg; exiftool -keywords a.jpg
END

### options-a-to-e-1
. $TOOLS/manual.sh <<'END'
exiftool -tagsfromfile src.jpg dst.jpg; exiftool -a -G1 -s dst.jpg --system:all; exiftool -tagsfromfile src.cr2 '-all:all' dst.jpg -v2 | tail -40; exiftool -tagsfromfile src.cr2 -0all:all c.jpg; exiftool -a -G1 -s c.jpg --system:all | head -80
exiftool -tagsfromfile @ -iptc:all -xmp:all src.jpg; exiftool -tagsfromfile %d%f.%e '-title<filename' '-dir/sub>artist' a.jpg; exiftool -title -artist a.jpg; exiftool -addtagsfromfile @ '-subject<make' '-subject<model' a.jpg; exiftool -subject a.jpg; exiftool -tagsfromfile @ '-subject<make' '-+subject<model' b.jpg; exiftool -subject b.jpg
exiftool '-title < make' '-artist   >    description' '-xmp:all<exif:all' '-xmp:title#<orientation#' a.jpg; exiftool -xmp:all -G1 a.jpg; exiftool '-*:usercomment<comment' '-all:title<model' '-0all:rights<make' a.jpg; exiftool -a -G1 -usercomment -title -rights a.jpg
exiftool '-comment<=x' a.jpg; exiftool '-comment< =x$make  y' a.jpg; exiftool -comment -b a.jpg; exiftool '-comment<  two $make' a.jpg; exiftool -comment -b a.jpg; exiftool '-keywords+<make' '-keywords-<model' src.jpg; exiftool -keywords src.jpg
exiftool -title=1 -tagsfromfile image1.jpg -title -artist=4 -creator d.jpg; exiftool -title -artist -creator d.jpg; exiftool -One=1 -tagsFromFile a.jpg -Two -Four=4 -Three d.jpg
END

### options-a-to-e-2
. $TOOLS/manual.sh <<'END'
exiftool -tagsfromfile @ '-subject<$make' '-xmp-dc:subject<keywords' '-description<$keywords' '-xmp-dc:creator<$nosuch' '-xmp-dc:creator<nosuch' src.jpg; exiftool -xmp:all src.jpg; exiftool '-time:all<$createdate' -wm w a.jpg; exiftool -a -G1 -time:all --system:all a.jpg; exiftool '-title<$gps:all x' '-comment<$*date' a.jpg
exiftool -args -G1 --filename --directory src.jpg > out.args; cat out.args; exiftool -@ out.args -sep ', ' dst.jpg; exiftool -a -G1 -s --system:all dst.jpg; exiftool -args -struct image1.jpg; exiftool -args -G0:1 -n a.jpg | head -40
exiftool -b -make -model a.jpg; exiftool -b -keywords src.jpg; exiftool -b -keywords -make src.jpg -sep '; ' ; exiftool -b -keywords -city src.jpg -sep '; ' -sep '|\n'; exiftool -b -j -thumbnailimage a.jpg | head -c 200; exiftool -b -X -thumbnailimage -preview:all a.jpg | head -c 600; exiftool -b -php a.jpg | head -c 3000; exiftool --b a.jpg | tail -20; exiftool --b -j a.jpg | tail
cp $IMAGES/GPS.jpg g.jpg; for f in "%d deg %d' %.2f\"" '%d %d %.8f' '%d deg %.4f min' '%.6f degrees' '%+.6f' '%-.6f' '%.3f %' '%d' 'abc' '%+d %d %.1f' '%s'; do printf '== %s\n' "$f"; exiftool -c "$f" -gpslatitude -gpslongitude -gpsposition -exif:gpslatitude g.jpg; done; exiftool -c %.3f -n -gpslatitude g.jpg
exiftool -charset; for c in UTF8 cp65001 UTF-8 Latin cp1252 Latin1 Latin2 cp1250 Cyrillic cp1251 Russian Greek cp1253 Turkish cp1254 Hebrew cp1255 Arabic cp1256 Baltic cp1257 Vietnam cp1258 Thai cp874 DOSLatinUS cp437 DOSLatin1 cp850 DOSCyrillic cp866 MacRoman cp10000 Roman MacLatin2 cp10029 MacCyrillic cp10007 MacGreek cp10006 MacTurkish cp10081 MacRomanian cp10010 MacIceland cp10079 MacCroatian cp10082 cp1 x ''; do exiftool -charset "$c" -xmp:title='äöü ß Ж α é €' -o - src.jpg | exiftool -charset "$c" -xmp:title -; done
END

### options-a-to-e-3
. $TOOLS/manual.sh <<'END'
for t in exiftool EXIF ID3 IPTC Photoshop QuickTime RIFF filename nosuch; do for c in Latin UTF8 0 '' x; do exiftool -charset $t=$c -iptc:city -s3 src.jpg; done; done; exiftool -charset exif=latin -artist=äö a.jpg; exiftool -charset exif=utf8 -artist a.jpg; exiftool -charset exif=latin -artist a.jpg; exiftool -charset iptc=latin2 -iptc:city=ł src.jpg; exiftool -iptc:city src.jpg -charset iptc=latin2
exiftool -common -csv dir; exiftool -common -csv dir > a.csv; exiftool -csv=a.csv dir; exiftool -common -csv dir | cmp - a.csv
printf 'SourceFile,Artist,Keywords,FileName,Directory,XMP-dc:Subject\n*,all,"a, b",x.jpg,y,s\n./a.jpg,one,,,,\nb.jpg,-,"k",,,"t, u"\n' > i.csv; exiftool -csv=i.csv -f a.jpg b.jpg c.jpg; exiftool -artist -keywords -subject a.jpg b.jpg c.jpg; exiftool -csv=i.csv -artist -xmp-dc:all -sep ', ' a.jpg b.jpg; exiftool -csv=i.csv --artist -xmp:subject '-title<artist' '-description<$artist x' b.jpg c.jpg; exiftool -xmp:all b.jpg c.jpg; exiftool -csv+=i.csv -sep ', ' b.jpg c.jpg; exiftool -keywords -subject b.jpg c.jpg
exiftool -csv -g1 -make -xmp:all dir; exiftool -csv -G1 -a -*date dir; exiftool -csv -G4 -a -*date a.jpg; exiftool -csv -b -make -usercomment -thumbnailimage a.jpg | head -c 500; exiftool -csv -model -make -iso a.jpg; exiftool -csv '-*make' -model a.jpg; exiftool -csv -charset latin -title src.jpg; exiftool -csv -w x.csv dir; ls *.csv; exiftool -csv -w %f.csv a.jpg; ls; exiftool -csv -W x a.jpg; exiftool -csv -w+ y.csv a.jpg
for d in ';' '\t' '\n' '\r' '\\' '"' '' 'ab' '\x' ' '; do printf '== %s\n' "$d"; exiftool -csv -csvdelim "$d" -make -keywords -model src.jpg a.jpg; done; exiftool -csv -csvdelim ';' -make -artist dir > a.csv; exiftool -csv=a.csv -csvdelim ';' -v dir
END

### options-a-to-e-4
. $TOOLS/manual.sh <<'END'
for f in '%z' '%:z' '%f' '%3f' '%-3f' '%-f' '%0f' '%s' '%Y:%m:%d' '%%f %f %' '%A %B %e %I %p %j %U %w %Z %c %x %X' 'x' '' '%5f' '%12f' '%-12f' '%z%:z%z' '%E' '%Q'; do printf '== %s\n' "$f"; exiftool -d "$f" -createdate -subsecdatetimeoriginal -xmp:createdate a.jpg c.jpg image1.jpg; done; exiftool -d %Y -createdate=2003 -v a.jpg; exiftool -d '%d.%m.%Y %H:%M' '-createdate=5.6.2007 12:13' a.jpg; exiftool -createdate a.jpg
exiftool -D a.jpg | head -30; exiftool -H a.jpg | head -30; exiftool -D -H -exififd:all a.jpg; exiftool -D -s -G image1.jpg | head -40; exiftool -D -T -make -model a.jpg; exiftool -H -t -make a.jpg
exiftool "-title=<a&b>\"'é\\x	" -comment='a\b' a.jpg; for o in -E -ex -ec -escapeHTML -escapeXML -escapeC '-E -ec' '-ec -ex'; do printf '== %s\n' "$o"; exiftool $o -title -comment a.jpg; exiftool -csv $o -title a.jpg; done; exiftool -E "-title=k&uuml;hl &lt;&#x263a;&#8364;&amp;" a.jpg; exiftool -title a.jpg; exiftool -ex "-title=k&uuml;hl &lt;" a.jpg; exiftool -title a.jpg; exiftool -ec '-title=a\nb\x41\\' a.jpg; exiftool -title -b a.jpg
exiftool -f -nosuch -make -title a.jpg; exiftool -f -p '$make $title' a.jpg; exiftool -f -if '$title eq "-"' -make a.jpg; exiftool -f -api missingtagvalue=NONE -title -p '$title' a.jpg; exiftool -f -api missingtagvalue= -title a.jpg; exiftool -f -api missingtagvalue^= -title a.jpg; exiftool -f -tagsfromfile @ '-title<$nosuch' '-artist<nosuch' a.jpg; exiftool -title -artist a.jpg; exiftool -f -file1 b.jpg -p '$file1:title $file1:make' a.jpg
END

### options-f-to-s-1
. $TOOLS/manual.sh <<'END'
for g in 0 1 2 3 4 5 6 7 8 9 0:1 1:0 :3:1 3:1 :0:1:2:3:4:7 0:1:2:3 7:4 00 5:6 '' ; do printf '== %s\n' "$g"; exiftool -g$g a.jpg image1.jpg --system:all | head -60; exiftool -G$g -s a.jpg --system:all | head -40; done
exiftool -h a.jpg --system:all | head -40; for o in -D -H -g -G -l -s '-l -g1' '-D -G1 -l' '-H -s -g' '-s2 -G' '-s3'; do printf '== %s\n' "$o"; exiftool -h $o a.jpg --system:all | head -30; done
exiftool -htmldump a.jpg | head -c 20000; exiftool -v -h a.jpg | cksum; exiftool -v3 -h a.jpg | cksum; exiftool -v5 -h a.jpg | cksum; for o in 0 12 -5 0x10 x; do exiftool -htmldump$o a.jpg | cksum; done; exiftool -htmldump -u $IMAGES/PNG.png | cksum; exiftool -htmldump $IMAGES/PNG.png; exiftool -htmldump dst.tiff | cksum; exiftool -htmldump dir | cksum
exiftool -j a.jpg image1.jpg --system:all; exiftool -j -g a.jpg --system:all; exiftool -j -G1 -struct image1.jpg --system:all; exiftool -j -keywords src.jpg image1.jpg; exiftool -j -xmp:all -struct image1.jpg; exiftool -j -xmp:all -sep '|' image1.jpg; exiftool -j -G4 -a a.jpg --system:all | head -60
END

### options-f-to-s-2
. $TOOLS/manual.sh <<'END'
exiftool -j -D a.jpg --system:all | head -50; exiftool -j -H -l a.jpg --system:all | head -50; exiftool -j -l a.jpg --system:all | head -80; exiftool -j -l -api saveformat -api savebin a.jpg --system:all | head -150; exiftool -j -l -api saveformat -api savebin -api limitlongvalues=20 a.jpg --system:all | head -150; exiftool -j -l -api savebin -api saveformat=1 -G5 -t a.jpg --system:all | head -150
exiftool -j -t a.jpg --system:all | head -60; exiftool -j -L image1.jpg -xmp:all; exiftool -j -charset utf8 image1.jpg -xmp:all; exiftool -j -api structformat=jsonq -sep ', ' a.jpg image1.jpg --system:all; exiftool -j -struct -api structformat=jsonq image1.jpg --system:all; exiftool -json -b -thumbnailimage -G1 a.jpg | head -c 300
exiftool -j a.jpg b.jpg > o.json; exiftool -j=o.json c.jpg a.jpg; exiftool -json=o.json -make -xmp:all a.jpg; printf '[{"SourceFile":"./a.jpg","Artist":"me","Keywords":["a","b"],"Orientation#":6},{"Title":"all","Subject":["x","y"]},{"SourceFile":"*","Description":""}]' > i.json; exiftool -j=i.json a.jpg b.jpg; exiftool -artist -keywords -orientation -title -subject -description a.jpg b.jpg; exiftool -j+=i.json a.jpg; exiftool -keywords -subject a.jpg; exiftool -j=i.json '-xmp-dc:creator<artist' --keywords a.jpg; exiftool -creator a.jpg; printf '[{"SourceFile":"b.jpg","Artist":"-","Title":"-"}]' > d.json; exiftool -f -json=d.json b.jpg; exiftool -title b.jpg
exiftool -l a.jpg --system:all | head -60; exiftool -l -X a.jpg --system:all | head -60; exiftool -l -php a.jpg --system:all | head -60; exiftool -l -listf | head -20; exiftool -l -listr | head -20; exiftool -l -listwf | head -20; exiftool -v -listwf | head
END

### options-f-to-s-3
. $TOOLS/manual.sh <<'END'
exiftool -L -title=$(printf '\344\366') a.jpg; exiftool -title a.jpg; exiftool -L -title a.jpg; exiftool -charset latin -title a.jpg; exiftool -latin -X -title a.jpg
exiftool -lang; for l in cs de en en_ca en_gb es fi fr it ja ko nl pl ru sk sv tr zh_cn zh_tw DE zh-tw xx ''; do printf '== %s\n' "$l"; exiftool -lang "$l" a.jpg --system:all | head -70; done; exiftool -lang de -listx -exif:orientation; exiftool -lang fr -G2 -l a.jpg --system:all | head -50
for i in 0 1 2 -1 -2 99 -99 x '' 1.5; do printf '== %s\n' "$i"; exiftool -listitem "$i" -keywords -make src.jpg; exiftool -listitem "$i" -p '$keywords $make' -if '$keywords' src.jpg; done; exiftool -listitem 1 -tagsfromfile src.jpg -keywords '-comment<$keywords' a.jpg; exiftool -keywords -comment a.jpg
exiftool -Orientation='Rotate 90 CW' a.jpg; exiftool -Orientation# a.jpg; exiftool -Orientation=6 -n a.jpg; exiftool -Orientation#=8 b.jpg; exiftool -orientation a.jpg b.jpg; exiftool --printconv -orientation a.jpg; exiftool -Orientation=6 a.jpg
END

### options-f-to-s-4
. $TOOLS/manual.sh <<'END'
printf '# this is a comment line\n#[HEAD]-- Generated by ExifTool $exifToolVersion --\nFile: $FileName - $DateTimeOriginal\n(f/$Aperture, ${ShutterSpeed}s, ISO $EXIF:ISO)\n#[TAIL]-- end --\n' > test.fmt; exiftool -p test.fmt a.jpg b.jpg; exiftool -p test.fmt -m a.jpg image1.jpg; exiftool -p test.fmt -q -q image1.jpg; exiftool -p test.fmt -f image1.jpg; exiftool -p test.fmt -api ignoretags=all a.jpg b.jpg
printf '#[HEAD]head $directory\n#[SECT]sect $directory\n#[IF]$make\n#[BODY]#body $filename\nplain $make $/x$$y\n#[ENDS]ends $directory\n#[TAIL]tail\n#other\n' > s.fmt; exiftool -p s.fmt -r dir a.jpg DIR; exiftool -p s.fmt a.jpg image1.jpg -m; exiftool -p- '$make' a.jpg b.jpg; exiftool -p '$make' -b a.jpg b.jpg; exiftool -p '$make' -p '$model$/$iso#' -p- '|' a.jpg; exiftool -p '${make}_$make-$MAKE:x ${exif:make}s' a.jpg
exiftool -p '$keywords $common $all:all' src.jpg; exiftool -p '$exif:all $iptc:all $xmp:all $nosuch:all $all' src.jpg; exiftool -p '$all:make $all:all' -sep '|' a.jpg | cut -c1-500; exiftool -ee -p '$filetype $doc1:filetype $main:filetype' $IMAGES/PDF.pdf; exiftool -p '$nosuch' a.jpg; exiftool -p '$nosuch' -f a.jpg; exiftool -p '$nosuch x' -m a.jpg; exiftool -p '$nosuch' -q -q a.jpg; exiftool -p '$title x' -api missingtagvalue=y -f a.jpg
for o in -g -G '-G1 -D' -H -l '-sep |' -struct -b -t '-l -G -t' '-a -G4'; do printf '== %s\n' "$o"; exiftool -php -q $o image1.jpg a.jpg --system:all | head -80; done
END

### options-f-to-s-5
. $TOOLS/manual.sh <<'END'
exiftool -plot -iso -aperture -focallength dir -w x.svg; cat x.svg; exiftool -plot -api plot=scatter -iso -n -aperture dir; exiftool -plot -api plot=hist -iso dir; exiftool -plot -make a.jpg; exiftool -plot -api plot=split -tonecurve -iso -n a.jpg dir; exiftool -plot -w %d%f.svg -iso a.jpg; exiftool -plot -w+ x.svg -iso a.jpg
for o in -s -s1 '-s -s' -s2 '-s -s -s' -s3 '-s4' -S '-S -S' '-s -S' '-s2 -s' -s0; do printf '== %s\n' "$o"; exiftool $o -make -model -xmp:all a.jpg image1.jpg | head -30; done; exiftool -s -t -make a.jpg; exiftool -s -h -make a.jpg; exiftool -s -X -make a.jpg; exiftool -s -listx -exif:make; exiftool -S -t -make -model a.jpg; exiftool -T -make -model a.jpg; exiftool -t -make a.jpg; exiftool -T -nosuch -make dir
END

### options-w-to-z-1
. $TOOLS/manual.sh <<'END'
exiftool -w %f.txt -make a.jpg; exiftool -w %d%f_%c.txt -make a.jpg; exiftool -w %d%f_%c.txt -make a.jpg; exiftool -w '%0f_%-t%s_%o.%e' a.jpg -make; for f in %7f %-.4f.txt %-3.1f.txt %2:dx %-:1d/x %.3f%e %+f %1.f.txt %3.5f %-0.3f %:2d %.:2d; do printf '== %s\n' "$f"; exiftool -w "$f" -make pics/2012/02/p.jpg Picture-123.jpg; done
for f in 'A%-cZ.txt' 'B%-c.txt' 'C%-C.txt' 'D%.3c.txt' 'E%5c.txt' 'F%+c.txt' 'G%-+3c.txt' 'H%c%c.txt' 'I%.3uc.txt' 'J%lc.txt' 'K%-.2nc.txt' 'L%5.3c' 'M%C' 'N%2.3C' 'O%-5.2C.txt'; do for i in 1 2 3; do exiftool -w "$f" -make a.jpg; done; done; ls
exiftool -w! x.txt -make a.jpg b.jpg; cat x.txt; exiftool -w+! x.txt -model a.jpg; cat x.txt; exiftool -w+ x.txt -model a.jpg b.jpg; cat *.txt; exiftool -w0 z.txt -nosuch a.jpg; ls; exiftool -w0! z.txt -nosuch a.jpg; exiftool -w!0 q.txt -nosuch -make a.jpg; exiftool -W0 '%f_%t.txt' -nosuch a.jpg; ls
exiftool -a -b -W '%d%f_%t%-c.%s' '-*image' a.jpg b.jpg c.jpg; exiftool -W '%f_%t.txt' -make -model a.jpg; exiftool -W+ 'all_%t.txt' -make dir; exiftool -W '%f_%g_%G_%t_%s_%o.txt' -make a.jpg; exiftool -W! '%t.%s' -b -all a.jpg
END

### options-w-to-z-2
. $TOOLS/manual.sh <<'END'
exiftool -Wext jpg -b -a -W '%f_%t%-c.%s' -all b.jpg; exiftool -Wext '-jpg' -Wext tif -Wext '*' -b -W '%f_%t.%s' c.jpg -preview:all; exiftool --Wext jpg -W '%f_%t.%s' -b -thumbnailimage -make a.jpg; exiftool -tagoutext txt -tagout '%t.%s' -make a.jpg; ls
exiftool -X a.jpg --system:all | head -40; exiftool -X -s a.jpg --system:all | head -30; exiftool -X -L -a image1.jpg --system:all | head -40; exiftool -X -sep ', ' src.jpg --system:all | head -40; exiftool -X -struct image1.jpg --system:all; exiftool -X -D -l a.jpg --system:all | head -40; exiftool -X -t -H a.jpg --system:all | head; exiftool -X -h a.jpg --system:all | head; exiftool -X -G5 -E a.jpg --system:all | head; exiftool -X -w x.xml -n a.jpg b.jpg; cat a.xml | grep -v 'System\|xap:'
exiftool -ext jpg dir; exiftool -ext JPG -ext png -r -filename dir; exiftool --ext jpg -r -filename dir; exiftool -ext '*' -r -filename dir; exiftool -ext+ txt -r -filename dir; exiftool -ext '' -filename dir; cp a.jpg dir/noext; exiftool -ext '' -filename dir; exiftool -ext '*' --ext jpg -filename dir; exiftool -ext .jpg -filename dir; exiftool --ext jpg -filename a.jpg; exiftool -ext png a.jpg -filename; exiftool -ext '*' --ext '' -filename dir; exiftool -extension jpg -filename dir; exiftool --ext jpg --ext '*' -filename dir; exiftool -ext+ '*' -filename dir
for o in '' -fast -fast1 -fast2 -fast3 -fast4 -fast5 '-fast -fast2' '-fast3 -fast'; do for f in $IMAGES/PNG.png a.jpg $IMAGES/QuickTime.mov b.jpg $IMAGES/PDF.pdf; do printf '== %s\n' "$o $f"; exiftool $o $f --system:all | cksum; done; done
END

### options-w-to-z-3
. $TOOLS/manual.sh <<'END'
exiftool -fileorder filename -filename dir; exiftool -fileorder -filename -filename dir; exiftool -fileorder datetimeoriginal -filename -datetimeoriginal dir; exiftool -fileorder4 filename -filename dir; exiftool -fileorder -filetype -fileorder filesize# -filename dir DIR; exiftool -fileorder nosuch -filename dir; exiftool -fileorder iso -filename -iso dir -progress
exiftool -r -filename .; exiftool -r. -filename .; exiftool -r -i HIDDEN -filename .; exiftool -r. -i HIDDEN -filename .; exiftool -r -i sub -filename dir; exiftool -r -i ./dir/sub -filename .; exiftool -r -i SYMLINKS -filename dir; ln -s dir link; ln -s a.jpg l.jpg; exiftool -r -filename link .; exiftool -r -i symlinks -filename . ; exiftool -i a.jpg -filename a.jpg b.jpg; exiftool -recurse. -ignore dir -filename .; exiftool dir -r --i sub -filename
exiftool -if '$make eq "Canon"' -filename dir; exiftool -if0 '$filename =~ /^C/' -filename dir; exiftool -if1 '$make' -filename dir; exiftool -if2 '$make' dir -filename; exiftool -if5 1 -filename dir; exiftool -if4 1 -filename dir; exiftool -if '$make' -if '$iso > 100' -filename dir; exiftool -if '$iso >' dir; exiftool -if 'not $nosuch' -filename a.jpg; exiftool -if '$make =~ /canon/i' -filename dir -v; exiftool -if 'EndDir()' -filename dir; exiftool -if 'End()' -filename a.jpg b.jpg; exiftool -if '$filename =~ /C/ and EndDir' -filename dir DIR; exiftool -if '$make' a.jpg -if '0' b.jpg; echo $?
exiftool -if '$OK' -filename dir; exiftool -if '$self->GetValue("Make")' -filename dir; exiftool -p '$filename' -if '$keywords =~ /ExifTool/' src.jpg; exiftool -if '$imagewidth > 8' -T -filename -imagesize dir; exiftool -if '$image:all' dir; exiftool -if '$gps:all' -filename dir; exiftool -if '$createdate lt "2004"' -filename dir; exiftool -if '($a=$make) and $a=~/N/' dir -filename; exiftool -n -if '$orientation==1' -filename -orientation dir; exiftool -if '$orientation eq "Horizontal (normal)" and $orientation# == 1' -filename dir; exiftool -if '$files' a.jpg
END

### options-w-to-z-4
. $TOOLS/manual.sh <<'END'
exiftool -o out/ -make=x dir; ls -R out; exiftool -o %d%f_new.%e -title=1 a.jpg; exiftool -o - -title=2 a.jpg | exiftool -title -; exiftool -o -.XMP -title=2 a.jpg | exiftool -title -; exiftool -o- -title=2 a.jpg | exiftool -title -; exiftool -o out/%e/%f%-c.%e -tagsfromfile @ dir; find out; exiftool -o x.xmp a.jpg; exiftool -o %f.mie b.jpg; exiftool -o x.exif a.jpg; exiftool -o x.exv a.jpg; exiftool -o x.icc $IMAGES/ICC_Profile.icc; exiftool x.xmp b.mie x.exif x.exv --system:all; exiftool -o a.jpg b.jpg; exiftool -o . -title=1 a.jpg; exiftool -o new -title=x a.jpg b.jpg; ls
exiftool -overwrite_original -title=1 a.jpg; ls; exiftool -overwrite_original_in_place -title=2 a.jpg; ls; exiftool -title=3 a.jpg; exiftool -title=4 a.jpg; exiftool -title a.jpg a.jpg_original; exiftool -restore_original a.jpg b.jpg; exiftool -title a.jpg; exiftool -title=5 a.jpg; exiftool -delete_original a.jpg < /dev/null; exiftool -delete_original! .; ls; exiftool -delete_original! -r dir; exiftool -P -title=6 a.jpg; exiftool -filemodifydate a.jpg; exiftool -preserve -title=7 dir; exiftool -filemodifydate dir
for q in '' -q '-q -q' -m '-m -q' '-m -q -q'; do printf '== %s\n' "$q"; exiftool $q -title=x a.jpg nosuch.jpg text.txt; exiftool $q -make a.jpg nosuch.jpg; exiftool $q -p '$title $nosuch' a.jpg; exiftool $q -foo=1 a.jpg; done; exiftool -progress -title=y dir; exiftool -progress10 -title=y -r .; exiftool -progress: -title=z a.jpg b.jpg; exiftool '-progress:%f %p%% %b/%e' -title=z a.jpg b.jpg; exiftool -progress3:%d -make -r dir
for m in w c g wc wg cg wcg '' x W; do printf '== %s\n' "$m"; cp $IMAGES/Canon.jpg t.jpg; exiftool -wm "$m" -make=a -title=b -xmp:creator=d -iptc:city=c t.jpg; exiftool -G1 -make -title -creator -city t.jpg; exiftool -writemode "$m" -tagsfromfile src.jpg -iptc:all -xmp:all -subject t.jpg; exiftool -a -G1 -s t.jpg -iptc:all -xmp:all; done
END

### options-w-to-z-5
. $TOOLS/manual.sh <<'END'
exiftool -z -title=x image1.jpg; ls -l image1.jpg | awk '{print $5}'; exiftool -z -zip -o x.png -title=y $IMAGES/PNG.png; exiftool -v3 x.png | tail -20; exiftool -z -xmp:title=1 -o x.xmp; cat x.xmp; gzip -k a.jpg; bzip2 -k b.jpg; exiftool -z -make a.jpg.gz b.jpg.bz2; exiftool -zip a.jpg.gz -filename -make; exiftool a.jpg.gz -make; exiftool -z -title=2 a.jpg.gz; exiftool -z -ext jpg -make .
END

### other-options-1
. $TOOLS/manual.sh <<'END'
exiftool -ver; for c in '-list' '-listw' '-listf' '-listr' '-listwf' '-listg1' '-listd' '-list -xmp-dc:all' '-listx -s -xmp-dc:all' '-list -exif:all' '-listw -iptc:all -exififd:all' '-listf -s' '-list -makernotes:all' '-listw -all' '-list -exif' '-list -tagname' '-listg2' '-listg4' '-list_dir a.jpg' '-listr -v' '-listwf -l' '-list -l -exif:make' '-listx -exif:make -f' '-listx -exif:make -api verbose=1' '-listx -nosuch:all' '-list -nosuch:all' '-listx -2time:gps*' '-list --exif:all' '-listw --xmp:all -xmp-dc:all' '-listx -u -canon:all -lang de'; do printf '== %s\n' "$c"; exiftool $c | head -c 3000000; done
exiftool -diff a.jpg b.jpg; exiftool a.jpg -diff b.jpg -G1; exiftool -diff %d%f.%e a.jpg -make; exiftool -diff DIR/%f.jpg dir -make -model; exiftool -diff b.jpg -exif:all a.jpg -g; exiftool -diff b.jpg a.jpg -v; exiftool -diff b.jpg a.jpg --system:all -s; exiftool -diff a.jpg a.jpg; exiftool -diff nosuch.jpg a.jpg; exiftool -diff b.jpg -common a.jpg c.jpg -G4 -a; exiftool -diff b.jpg a.jpg -w x.txt; exiftool -diff b.jpg a.jpg -G0:1 -a -u --system:all | head -100; exiftool -diff b.jpg a.jpg -make#; exiftool -diff b.jpg a.jpg -struct -xmp:all; exiftool -diff b.jpg -X a.jpg --system:all | head -20
cp $IMAGES/Writer.jpg g.jpg; exiftool -geotag track.gpx '-geotime<2002:04:22 13:00:00-04:00' g.jpg; exiftool -gps:all g.jpg; exiftool -geotag track.log g.jpg -createdate='2003:01:01'; exiftool -geotag=track.log -geosync=+1:0:0 '-xmp:geotime<createdate' g.jpg; exiftool -geotag= g.jpg; exiftool -a -G1 -gps:all g.jpg; exiftool -geotag 'track.*' g.jpg; exiftool -geotag track.gpx -geotag track.log -geosync 1 -geotime='2003:05:24 17:09:31Z' -v2 g.jpg; exiftool -geotag 'nosuch*' g.jpg; exiftool -xmp:geotag= g.jpg; exiftool -geotag
END

### other-options-2
. $TOOLS/manual.sh <<'END'
exiftool -globaltimeshift 1:0:0\ 0:0:0 -createdate a.jpg; exiftool -globaltimeshift -0:0:0\ 3:0 -time:all a.jpg --system:all; exiftool -globaltimeshift 5 -p '$createdate $createdate#' a.jpg; exiftool -globaltimeshift '1:0:0' '-xmp:createdate<createdate' a.jpg; exiftool -xmp:createdate a.jpg; exiftool -globaltimeshift x -createdate a.jpg; exiftool '-alldates+=0:1:0 0:0:0' -globaltimeshift 1 a.jpg; exiftool -alldates a.jpg; exiftool -globaltimeshift 1:2:3 -d %Y -createdate a.jpg; exiftool -use mwg -createdate a.jpg
exiftool -use MWG -all a.jpg src.jpg image1.jpg --system:all | grep -i 'keywords\|date\|creator\|artist\|copyright'; exiftool -use mwg -creator=me -keywords=a -rating=3 -description=d -city=x src.jpg; exiftool -G1 -a -s src.jpg --system:all | tail -30; exiftool -mwg:all src.jpg -use mwg; exiftool -use nosuch a.jpg; exiftool -use mwg -list -mwg:all; exiftool -use mwg -tagsfromfile src.jpg -mwg:all a.jpg; exiftool -G1 -s -xmp:all -iptc:all a.jpg
exiftool -api compact a.jpg -xmp:title=x; exiftool -api compact=2 -xmp:title=y image1.jpg; exiftool -api 'compact=shorthand,newline' -xmp:title=y -o x.xmp image1.jpg; cat x.xmp | head -30; for o in NoPadding NoIndent NoNewline Shorthand OneDesc AllSpace AllNewline All 0 1 2 3 4 5 x 'nopadding,noindent'; do exiftool -api compact=$o -xmp:title=y -o - image1.jpg | cksum; done; exiftool -api; exiftool -api nosuch=1 a.jpg -make; exiftool -api '' a.jpg -make; exiftool -api =1 a.jpg -make; exiftool -api blocksize=1 a.jpg -make
END

### other-options-3
. $TOOLS/manual.sh <<'END'
for o in ByteUnit=Binary ByteUnit=SI ByteOrder=II CoordFormat=%.3f 'DateFormat=%Y' Duplicates=1 ExtendedXMP=2 FastScan=2 'Filter=tr/a-z/A-Z/' 'Filter=s/a/b/g' GlobalTimeShift=1 HexTagIDs=1 IgnoreMinorErrors=2 IgnoreTags=make,model IgnoreGroups=exif Lang=de LimitLongValues=20 ListItem=0 'ListJoin=;' NoMandatory=1 NoMultiExif=1 NoPDFList=1 'PrintConv=0' RequestAll=3 RequestTags=thumbnailimage Sort=Tag Sort=Descr Sort=Group1 Sort2=Tag StrictDate=1 Struct=1 'StructFormat=json' SystemTags=1 TimeZone=UTC Unknown=1 Verbose=1 Validate=1 XAttrTags=1 'Composite=0' 'Escape=HTML' KeepUTCTime=1 QuickTimeUTC=1 'ScanForXMP=1' SaveBin=1 HtmlDump=1 MakerNotes=1 'MDItemTags=1' 'Charset=Latin' 'Binary=1' 'Exclude=make' 'Password=x' ZeroSep NoHTML 'Trailer=1' WriteMode=c; do printf '== %s\n' "$o"; exiftool -api "$o" a.jpg image1.jpg --system:all | head -c 100000 | grep -v 'GUID\|UUID'; done
exiftool -file1 b.jpg -p '$make $file1:make $file1:all' a.jpg; exiftool -file2 dst.jpg -file1 b.jpg '-title<$file1:make $file2:make' a.jpg; exiftool -title a.jpg; exiftool -file1 DIR/%f.jpg -if '$file1:make' -filename -file1:make dir; exiftool -file1 @ -p '$file1:filename' a.jpg; exiftool -file1 nosuch.jpg -make a.jpg; exiftool -file12 b.jpg '-comment<file12:make' a.jpg; exiftool -comment a.jpg; exiftool -file b.jpg a.jpg; exiftool -file1 b.jpg -g8 -make a.jpg; exiftool -file1 '$make.jpg' -make a.jpg; exiftool -file1 b.jpg -G8:1 -j -make -file1:make a.jpg
exiftool -list_dir dir | head -5; for i in 1 2; do exiftool -title=x$i -efile err.txt a.jpg nosuch.jpg text.txt; done; cat err.txt; for n in '' 1 2 3 4 5 6 7 8 16 31 '!' '2!' 0; do printf '== %s\n' "$n"; exiftool -efile$n e.txt -title=x a.jpg nosuch.jpg text.txt b.jpg -if '$make eq "Canon"'; cat e.txt; done; exiftool -efile8 f.txt -title=x3 a.jpg; cat f.txt; exiftool -efile2 f.txt -make -if 0 dir; cat f.txt; exiftool -efile g.txt -srcfile %d%f.xmp -srcfile @ -title=1 a.jpg; cat g.txt
END

### other-options-4
. $TOOLS/manual.sh <<'END'
exiftool -srcfile %d%f.xmp a.jpg -make; exiftool -srcfile %d%f.xmp -srcfile @ a.jpg -make; exiftool -srcfile %d%f.xmp -title=1 a.jpg; exiftool -tagsfromfile @ -srcfile %d%f.xmp a.jpg; ls; exiftool -o %d%f.xmp a.jpg; exiftool -srcfile %d%f.xmp -srcfile @ -make -title a.jpg b.jpg; exiftool -srcfile %d%f.xmp -title=2 a.jpg b.jpg; exiftool -srcfile DIR/%f.%e -srcfile nosuch -filename dir; exiftool -srcfile '%f_x.%e' -if '$make' -r dir -v; exiftool -srcfile
exiftool -userparam x=1 -p '$x $make' a.jpg; exiftool -userparam test=abc '-title<$test ${test;tr/a/b/}' a.jpg; exiftool -title a.jpg; exiftool -userparam 'date^=' -p '[$date]' a.jpg; exiftool -userparam a= -p '[$a]' a.jpg; exiftool -userparam a -p '[$a]' a.jpg; exiftool -userparam test=1 -test a.jpg; exiftool -userparam 'A B=1' -p '$A' a.jpg; exiftool -userparam x=1 -if '$x' -x a.jpg; exiftool -userparam f=%f -p '$f' a.jpg; exiftool -userparam; exiftool -userparam test=5 '-iso<$test' '-exif:artist<test' a.jpg; exiftool -iso -artist a.jpg; exiftool -userparam ext=jpg -w '%f.$ext' a.jpg -make; ls
printf -- '-make\n# comment\n\n  -model\na.jpg\n#[CSTR]-p\n#[CSTR]a\\tb$make\\n\\x41\\\\\\"\n -artist\n' > args; exiftool -@ args; printf -- '-make\r\na.jpg\r\n' > args2; exiftool -@ args2; exiftool -@ - < args; printf '\xef\xbb\xbf-make\na.jpg' > args3; exiftool -@ args3; exiftool -@ nosuch; mkdir d2; printf -- '-model' > d2/n.args; exiftool -config d2/x -@ d2/n.args a.jpg; exiftool -@ n.args a.jpg; printf 'a.jpg\n-title= x \n-comment=a # b\n' > args4; exiftool -@ args4; exiftool -b -title -comment a.jpg
END

### other-options-5
. $TOOLS/manual.sh <<'END'
printf -- '-make\na.jpg\n-execute\n-model\nb.jpg\n-execute12\n-ver\n-execute\n-echo\nhi\n-echo4\nx{ready}\n-q\n-execute\n-q\n-make\na.jpg\n-execute5\n-title=x\na.jpg\n-execute\n-stay_open\nFalse\n-execute\n' > so; exiftool -stay_open True -@ - < so; exiftool -stay_open 1 -@ so -common_args -G1; exiftool -make a.jpg -execute -model b.jpg -common_args -G -s; exiftool -execute -execute; exiftool -echo a -echo2 b -echo3 c -echo4 d a.jpg -make; exiftool -echo3 '$make ${status}' -echo4 '${status}' a.jpg nosuch -make; exiftool -echo
exiftool -common_args -make a.jpg; exiftool -make a.jpg -common_args; exiftool -config; exiftool -config nosuch a.jpg; exiftool -config '' a.jpg -make; exiftool -config "$CORPUS/config_files/example.config" -bigimage -megapixels -newxmpxxx:all a.jpg; exiftool -config "$CORPUS/config_files/example.config" -xmp-xxx:newxmpxxxtag1=5 -exif:newexiftag=x -iptc:newiptctag=3 a.jpg; exiftool -config "$CORPUS/config_files/example.config" -a -G1 -newx* -newe* -newi* a.jpg; exiftool -make a.jpg -config x
exiftool -p '${createdate;DateFmt("%Y-%m")} ${createdate;ShiftTime("1:0:0")} ${createdate;ShiftTime("-1");DateFmt("%d")}' a.jpg; exiftool -p '${keywords;NoDups} ${keywords;NoDups(1)} ${keywords;s/T/x/} ${keywords@;s/T/x/} ${keywords@;$_=undef if /e/}' src.jpg; exiftool -p '${make;SetTags("ShutterSpeed")} ${make;$_=uc} ${make;tr/a-z//cd} ${make;}' a.jpg; exiftool -p '${all;SetTags("make","Model")}|${filename;s/(.*)\.(.*)/$2 $1/}|${model;s/ /_/g;$_=lc}' a.jpg; exiftool '-title<${make@;$_.="x"}' '-comment<${filename;m/(\d+)/;$_=$1}' Picture-123.jpg; exiftool -title -comment Picture-123.jpg; exiftool -p '${model;$_ = $advFmtSelf->GetValue("Make")} ${now;DateFmt("%Y")} ${iso#;$_*=2}' a.jpg
END

### script-1
. $TOOLS/manual.sh <<'END'
printf -- '-make\na.jpg\n-execute1\n-stay_open\n1\n-@\nso2\n-execute2\n' > so1; printf -- '-model\na.jpg\n-execute3\n-stay_open\n0\n-ver\n-execute4\n' > so2; exiftool -stay_open 1 -@ so1 -iso b.jpg
printf -- '-make\na.jpg\n-stay_open\n1\n-@\nso1\n-execute1\n-stay_open\n0\n-execute2\n' > so1; exiftool -stay_open 1 -@ so1 -model b.jpg; exiftool -stay_open 1 -stay_open 1 -ver; exiftool -stay_open 0 -ver; exiftool -stay_open false -make a.jpg; exiftool -stay_open x -ver; exiftool -stay_open TRUE -@ nosuch -ver; exiftool -stay_open
printf -- '-stay_open\n1\n-@\nnosuch\n-make\na.jpg\n-execute\n-stay_open\n0\n' > so1; exiftool -stay_open 1 -@ so1 -ver; printf -- '-stay_open\n1\n-stay_open\n1\n-stay_open\n0\n-make\na.jpg\n' > so1; exiftool -stay_open 1 -@ so1 b.jpg -s; printf -- '-stay_open\n0\n-stay_open\n0\n-make\na.jpg\n' > so1; exiftool -stay_open 1 -@ so1 b.jpg -s; printf -- '-@\na.args\n-execute\n-stay_open\n0\n' > so1; printf -- '-make\na.jpg\n-execute7\n' > a.args; exiftool -stay_open 1 -@ so1
END

### script-2
. $TOOLS/manual.sh <<'END'
exiftool -p '$mwg:artist' a.jpg; exiftool -p '$mwg:copyright $1mwg:all' src.jpg; printf '$MWG:Description\n' > m.fmt; exiftool -p m.fmt src.jpg; exiftool -if '$mwg:keywords' src.jpg -filename; exiftool -tagsfromfile src.jpg -mwg:all a.jpg; exiftool -G1 -a -s a.jpg -xmp:all -iptc:all; exiftool -tagsfromfile src.jpg '-title<mwg:description' '-mwg:creator<make' '-comment<$mwg:copyright x' '-MWG:City<${mwg:keywords}' '-mwg:country>xmp:label' b.jpg; exiftool -G1 -a -s b.jpg -xmp:all -iptc:all -comment -exif:artist
exiftool -tagsfromfile b.jpg '-filename<${make}x.jpg' a.jpg; exiftool -tagsfromfile a.arw '-directory<make' b.jpg; exiftool -tagsfromfile c.jpg '-testname<$model.jpg' c.jpg; exiftool -tagsfromfile c.jpg '-model>filename' c.jpg; exiftool -tagsfromfile d.jpg '-make>testname' d.jpg; exiftool -tagsfromfile d.jpg '-model>directory' d.jpg; ls -R .; exiftool -geotag track.log -tagsfromfile a.jpg '-geotime<createdate' 1.jpg -v2; exiftool -geotag track.log -tagsfromfile a.jpg '-createdate>geotime' 2.jpg -v2; exiftool -geotag track.log -tagsfromfile a.jpg '-xmp:geotime<${createdate}Z' 2.jpg
exiftool -require 13.69 -make a.jpg; exiftool -require 13.69 -make a.jpg; exiftool -require 13.70 -make a.jpg; exiftool -require 99 a.jpg; exiftool -require x a.jpg; exiftool -require; exiftool -require 1e1 -make a.jpg; exiftool -REQUIRE 5 -make a.jpg; exiftool -require 99 -execute -make a.jpg; exiftool -require '' a.jpg; exiftool -require 13.7 -ver
END

### script-3
. $TOOLS/manual.sh <<'END'
exiftool -o x.jpg; exiftool -o x.jpg -make; exiftool -o x.xmp -title=1; exiftool -delete_original -make a.jpg; exiftool -restore_original -make a.jpg; exiftool -delete_original -title=1 a.jpg; exiftool -restore_original -title=1 a.jpg; exiftool -overwrite_original_in_place -o x.jpg -title=1 a.jpg; exiftool -delete_original! --make a.jpg; exiftool -delete_original -restore_original -v a.jpg; exiftool -restore_original -v a.jpg; exiftool -title=1 a.jpg; exiftool -restore_original -v a.jpg; exiftool -title=1 a.jpg; exiftool -delete_original! -v a.jpg; exiftool -title=1 a.jpg; echo n | exiftool -delete_original -v a.jpg; echo y | exiftool -delete_original -v a.jpg; exiftool -if '$make' -restore_original -r . -v
exiftool -csv -w+ x.csv dir; exiftool -csv -w q/x/y.csv -make dir; find q; exiftool -csv -w q/x/y.csv -make dir; exiftool -csv -w! q/x/y.csv -model dir; cat q/x/y.csv; exiftool -csv -w '' -make a.jpg; mkdir ro; chmod 555 ro; exiftool -csv -w ro/x.csv -make a.jpg; exiftool -plot -w ro/x.svg -iso a.jpg; exiftool -csv -w ro/a/x.csv -make a.jpg; exiftool -csv -w x%f.csv a.jpg -make; exiftool -csv -w+! x.csv -make a.jpg; exiftool -csv -W x.csv -make a.jpg; exiftool -csv -W+ x.csv a.jpg; exiftool -csv -w x.csv nosuch.jpg; ls
for c in UTF8 Latin1 Latin2 Cyrillic Greek Turkish Hebrew Arabic Baltic Vietnam Thai DOSLatinUS DOSLatin1 DOSCyrillic MacRoman MacLatin2 MacCyrillic MacGreek MacTurkish MacRomanian MacIceland MacCroatian; do exiftool -X -charset $c -title -make -xmp:rights image1.jpg | head -8; done
END

### script-4
. $TOOLS/manual.sh <<'END'
exiftool -w txt; exiftool -w txt -title=1; exiftool -title=1; exiftool -artist=x -artist; exiftool -r; exiftool -j; exiftool -json=nosuch.json; exiftool -csv=nosuch.csv a.jpg; exiftool -csv=a.csv; exiftool -tagsfromfile b.jpg; exiftool -tagsfromfile nosuch.jpg a.jpg; exiftool -tagsfromfile nosuch.jpg -make a.jpg b.jpg; exiftool -tagsfromfile FMT%f.jpg -make a.jpg; exiftool -tagsfromfile text.txt a.jpg; exiftool -tagsfromfile dir a.jpg; exiftool -make -execute -title=1 -execute a.jpg -make
exiftool -tagsfromfile b.jpg -make -tagsfromfile c.jpg -model -tagsfromfile b.jpg -artist a.jpg; exiftool -make -model -artist a.jpg; exiftool -tagsfromfile %d%f.jpg -make -tagsfromfile b.jpg -model -tagsfromfile %d%f.jpg '-title<filename' -tagsfromfile %d%f.jpg '-xmp:source<model' a.jpg c.jpg; exiftool -make -model -title -xmp:source a.jpg c.jpg; exiftool -addtagsfromfile b.jpg '-subject<make' -addtagsfromfile b.jpg '-subject<model' a.jpg; exiftool -subject a.jpg; exiftool -tagsfromfile %d%f.jpg '-title<make' -tagsfromfile @ '-artist<title' -tagsfromfile %d%f.jpg '-rights<model' a.jpg; exiftool -title -artist -rights a.jpg
echo hi > a.txt; exiftool '-nosuch<=a.txt' a.jpg; exiftool '-nosuch<=%d%f.txt' a.jpg; exiftool '-megapixels<=%d%f.txt' a.jpg; exiftool '-megapixels<=a.txt' a.jpg; exiftool '-filesize<=%d%f.txt' a.jpg; exiftool '-comment<=%d%f.txt' '-foo<=%f' a.jpg b.jpg; exiftool -comment a.jpg b.jpg; exiftool '-comment<=nosuch' a.jpg; exiftool '-comment+<=a.txt' a.jpg; exiftool '-comment-<=a.txt' a.jpg; exiftool -comment a.jpg; exiftool '-thumbnailimage<=thumb.jpg' a.jpg; exiftool '-preview:all<=thumb.jpg' b.jpg; exiftool '-thumbnailimage<=a.txt' a.jpg; exiftool '-comment<=dir' a.jpg; exiftool '-comment<=%d' a.jpg
END

### script-5
. $TOOLS/manual.sh <<'END'
exiftool -diff b.jpg -title=1 a.jpg; exiftool -plot -title=1 a.jpg; exiftool -diff b.jpg -tagsfromfile c.jpg a.jpg; exiftool -title=1 -make a.jpg; exiftool -title=1 -make -model a.jpg; exiftool -title=1 -make -csv a.jpg; exiftool -title=1 -make -o x.jpg a.jpg; exiftool -title=1 --make a.jpg; exiftool -tagsfromfile b.jpg -make -model= -iso a.jpg; exiftool -q -title=2 -make a.jpg; exiftool -execute -title=3 -make a.jpg
exiftool -j -w ro.json dir -make; exiftool -csv -r dir -w r/s.csv; mkdir ro; exiftool -j -w! ro/all%0f.json -make dir; chmod 000 ro/all.json; exiftool -j -w+ ro/all%0f.json -make dir; exiftool -j -w! ro/all%0f.json -make dir; chmod 644 ro/all.json; ls -l ro | awk '{print $1,$5,$9}'; exiftool -p test.fmt -w+! out.txt dir; exiftool -p '#[TAIL]x' a.jpg; printf '#[HEAD]h\n#[TAIL]t\n' > ht.fmt; exiftool -p ht.fmt a.jpg b.jpg; exiftool -p ht.fmt -w+! h%0f.txt a.jpg b.jpg; cat h.txt; exiftool -p ht.fmt -if 0 a.jpg; printf '#[SECT]s\n#[ENDS]e\n' > se.fmt; exiftool -p se.fmt a.jpg dir; exiftool -plot -make a.jpg -w x.svg; ls; exiftool -plot -iso nosuch.jpg; exiftool -plot -iso a.jpg image1.jpg; exiftool -plot -make -model a.jpg
gzip -c a.jpg > 'a b.jpg.gz'; bzip2 -c b.jpg > b.jpg.bz2; bzip2 -c b.jpg > 'b$.jpg.bz2'; echo x > bad.gz; exiftool -z -make -filename 'a b.jpg.gz' b.jpg.bz2 'b$.jpg.bz2' bad.gz ./b.jpg.bz2; exiftool -z -r -ext gz -ext bz2 -make .; exiftool -make b.jpg.bz2; exiftool -z -b -make b.jpg.bz2; exiftool -z -title=1 b.jpg.bz2; exiftool -z -tagsfromfile b.jpg.bz2 -make a.jpg; exiftool -make a.jpg; exiftool -z nosuch.gz; exiftool -z -diff b.jpg.bz2 a.jpg -make; exiftool -z -file1 b.jpg.bz2 '-file1:make' a.jpg; exiftool -zip -make b.jpg.bz2
END

### script-6
. $TOOLS/manual.sh <<'END'
exiftool -htmldump a.jpg nosuch.jpg text.txt; exiftool -htmldump -w h.html a.jpg nosuch.jpg text.txt; exiftool -htmldump -w h.html a.jpg; exiftool -htmldump -w! h.html a.jpg; exiftool -htmldump -w+ all%0f.html a.jpg b.jpg; ls; exiftool -htmldump0 -w x.htm d.jpg; exiftool -htmldump -make a.jpg | cksum; exiftool -htmldump -if '$make' a.jpg | cksum; exiftool -htmldump -u -a -fast a.jpg | cksum; exiftool -htmldump -r dir -w %d%f.html; find dir; printf '\xff\xd8\xff\xe1' > t.jpg; exiftool -htmldump t.jpg; head -c 500 a.jpg > t2.jpg; exiftool -htmldump t2.jpg; head -c 1500 dst.tiff > t3.tif; exiftool -htmldump -v3 t3.tif | cksum; exiftool -htmldump -w z.html t.jpg t2.jpg; ls
exiftool -p '${make;SetTags("title=$_")} $filename' -w x.jpg a.jpg; exiftool -p '${thumbnailimage;SetTags("title=x")}' -b a.jpg > t1.jpg; exiftool -G1 -a t1.jpg --system:all; exiftool -p '${thumbnailimage;SetTags("title<make","gps:all","makernotes:all")}' -b a.jpg > t2.jpg; exiftool -G1 -a -s t2.jpg --system:all; exiftool -p '${thumbnailimage;SetTags("gps*")}' -b $IMAGES/Nikon.jpg | exiftool -G1 -a -s - ; exiftool -p '${thumbnailimage;SetTags}' -c %d -b a.jpg | cksum
exiftool -diff b.jpg a.jpg -a -G1 -s; exiftool -diff DIR/%f.jpg -a -G4 -r dir; exiftool -diff $IMAGES/Nikon.jpg $IMAGES/NikonD2Hs.jpg -a -G0:1 | head -150; exiftool -diff $IMAGES/XMP.jpg $IMAGES/XMP2.xmp -a; exiftool -diff $IMAGES/XMP.xmp $IMAGES/XMP5.xmp -a -struct; exiftool -diff $IMAGES/XMP.xmp $IMAGES/XMP5.xmp -a -sep ', '; exiftool -diff $IMAGES/IPTC.jpg $IMAGES/Writer.jpg -a -g1; exiftool -diff $IMAGES/IPTC.jpg -keywords $IMAGES/XMP.jpg; exiftool -diff $IMAGES/PNG.png $IMAGES/IPTC.jpg -s -s; exiftool -diff $IMAGES/QuickTime.mov $IMAGES/QuickTime.m4a -a -ee | head -200; exiftool -diff t.txt a.jpg -w t.txt; exiftool -diff b.jpg -w+ d.txt a.jpg c.jpg; cat d.txt | cksum; exiftool -diff nosuch%f.jpg -w e.txt a.jpg; ls
END

### script-7
. $TOOLS/manual.sh <<'END'
exiftool -listitem 1 -struct -xmp:all $IMAGES/XMP5.xmp; exiftool -listitem 0 -b -W '%t_%f%-c.%s' -xmp:all $IMAGES/XMP5.xmp; ls; exiftool -b -W '%t_%f%-c.txt' -keywords -subject $IMAGES/IPTC.jpg $IMAGES/XMP.jpg; cat Key*; exiftool -v2 -b --Wext txt -W 'w_%t%-c.%s' -all $IMAGES/IPTC.jpg; ls; exiftool -v -b -W+ 'all.%s' -make -model a.jpg; exiftool -v -W 'x_%t.txt' -make a.jpg; exiftool -v -W 'x_%t.txt' -make a.jpg; exiftool -W ro/x/%t.txt -make a.jpg; exiftool -W 'nodir/%t' -make a.jpg; exiftool -W '%t' -f -nosuch a.jpg; exiftool -W '%t.txt' -p '$make' a.jpg; exiftool -W '%t.txt' -csv a.jpg
exiftool -X -l -struct $IMAGES/XMP.xmp | head -80; exiftool -X -l -charset latin $IMAGES/XMP.xmp | head -60; exiftool -X -l -E a.jpg | head -60; exiftool -X -struct -E $IMAGES/XMP5.xmp | grep -v Date; exiftool -X -D -t -l -b a.jpg -thumbnailimage -make; exiftool -X -struct -api structformat=json $IMAGES/XMP5.xmp | grep -v Date | head -60; exiftool -X -H -t -struct $IMAGES/XMP5.xmp | grep -v Date | head; exiftool -X -G1 $IMAGES/XMP5.xmp | grep -v Date | head -50; exiftool -X -G $IMAGES/XMP5.xmp $IMAGES/ID3.mp3 2>&1 | grep -v Date | head -50
printf 'SourceFile,Artist\nA.JPG,upper\n./b.jpg,dot\n' > c.csv; printf "%s,abs\n" $PWD/c.jpg >> c.csv; printf "%s,ABS\n" $PWD/D.JPG >> c.csv; exiftool -csv=c.csv a.jpg b.jpg c.jpg d.jpg; exiftool -artist a.jpg b.jpg c.jpg d.jpg; exiftool -csv=c.csv . ; printf 'SourceFile,XMP-dc:Title,EXIF:Artist,IFD0:Make,Keywords,IPTC:City,Title#,XMP:XMP-dc:Rights\n1.jpg,t,a,m,k,c,x,r\n' > e.csv; for o in --title --xmp:title --XMP-dc:title --xmp:xmp-dc:title --exif:all --all:artist --artist '--if.*:make' --iptc:city --nosuch --xmp:title\# --title\# '--XMP:XMP-dc:rights' '--rights' '--*title' '-title' '-xmp:all' '-exif:artist' '-all' '-xmp-dc:title#' '-title#' '-all:all' '-*:all' '-keywords -iptc:all'; do printf '== %s\n' "$o"; cp a.jpg_original 1.jpg; exiftool -csv=e.csv $o 1.jpg; exiftool -G1 -a -s -title -artist -make -keywords -city -rights 1.jpg; done
END

### script-8
. $TOOLS/manual.sh <<'END'
exiftool '-filename<nosuch' a.jpg; exiftool -filename= a.jpg; exiftool -directory= a.jpg; exiftool '-filename=' -title=1 a.jpg; exiftool -filename=b.jpg a.jpg; exiftool -filename=A.JPG a.jpg; ls; exiftool -filename=./A.JPG A.JPG; exiftool -filename=dir A.JPG; exiftool -filename=new/ b.jpg; exiftool -filename=new2/x.jpg b.jpg; exiftool -directory=new3 c.jpg; exiftool -testname=x.jpg d.jpg; exiftool -testname=x.jpg d.jpg 1.jpg; exiftool -filename=x.jpg -testname=y.jpg d.jpg; exiftool -directory=. x.jpg; exiftool -hardlink=h.jpg 1.jpg; exiftool -hardlink=h.jpg 1.jpg; exiftool -symlink=s/l.jpg 1.jpg; exiftool -symlink=s/l.jpg 2.jpg; ls -R; exiftool -title=1 -hardlink=h2.jpg 1.jpg; exiftool -title h2.jpg h.jpg 1.jpg
exiftool -title=1 dir -v; exiftool -title=1 dir/sub/.; mkdir e; exiftool -title=1 -o e2 e; exiftool -filemodifydate='2020:01:01 01:01:01' dir -v; exiftool -filename=dir5 dir; exiftool -testname=dir6 e; exiftool -directory=e6 e; ls; exiftool -title=1 -filename=e7 e -v; exiftool -title=1 -filemodifydate='2021:01:01 00:00:00' e -v; exiftool -P -filename=q.jpg -title=1 a.jpg; exiftool -filemodifydate -filename q.jpg; exiftool -P -filemodifydate='2020:01:01 00:00:00' -title=5 b.jpg; exiftool -filemodifydate b.jpg; exiftool -P -filemodifydate= b.jpg; exiftool -filepermissions=600 c.jpg; exiftool -filepermissions c.jpg; exiftool -filepermissions=rw-r--r-- -title=1 c.jpg; exiftool -filepermissions c.jpg
exiftool -overwrite_original_in_place -title=1 a.jpg b.jpg -v; exiftool -overwrite_original_in_place -all= c.jpg; ls -l c.jpg | awk '{print $5}'; ln a.jpg hard.jpg; exiftool -overwrite_original_in_place -title=2 hard.jpg; exiftool -title a.jpg; chmod 444 a.jpg; exiftool -overwrite_original_in_place -title=3 a.jpg; exiftool -overwrite_original -title=3 a.jpg; exiftool -title=4 a.jpg; chmod 555 dir; exiftool -title=1 dir/Canon.jpg; exiftool -overwrite_original -title=1 dir/Canon.jpg; exiftool -overwrite_original_in_place -title=1 dir/Canon.jpg; exiftool -o dir/x.jpg -title=1 b.jpg; exiftool -filename=x.jpg dir/Canon.jpg; exiftool -directory=dir b.jpg; chmod 755 dir; ls dir
END

### script-9
. $TOOLS/manual.sh <<'END'
exiftool -o x.jpg -make= -nosuch a.jpg; exiftool -o x.jpg a.jpg; exiftool -o out2/%f.jpg -artist-=nobody a.jpg; ls out2; exiftool -artist-=nobody a.jpg; exiftool -o %f.xmp -artist-=nobody a.jpg; exiftool -o x.xmp -all= a.jpg; exiftool -if 0 -o y.jpg -title=1 a.jpg; exiftool -o . -title=1 dir/Canon.jpg; exiftool -o . a.jpg; exiftool -o . -overwrite_original dir/Nikon.jpg -title=1; ls; exiftool -o new.jpg -title=1 a.jpg b.jpg; exiftool -o new4/ -title=1 a.jpg b.jpg; exiftool -o - a.jpg b.jpg -title=1 | cksum; exiftool -o dir -title=1 image.jpg; ls dir
for t in jpg jp2 png gif xmp xml wav tiff 3gp mp4 f4v 'qt  ' html rtf txt bmp vrd dr4 pict jxl c2pa jumbf dat; do case $t in jpg) printf '\xff\xd8\xffx';; jp2) printf '\0\0\0\x0cjP  \x0d\x0a\x87\x0a';; png) printf '\x89PNG\r\n\x1a\n';; gif) printf 'GIF89a';; xmp) printf '<?xpacket x';; xml) printf '<?xml x';; wav) printf 'RIFF1234WAVE';; tiff) printf 'II*\0';; 3gp|mp4|f4v|'qt  ') printf "\0\0\0\x10ftyp$t";; html) printf '<!DOCTYPE HTML';; rtf) printf '\n{\\rtf1';; txt) printf 'text';; bmp) printf 'BM123456789012345\0';; vrd) printf 'CANON OPTIONAL DATA\0';; dr4) printf 'IIII\x04\0\x04\0';; pict) printf '1234567890\x11\x01\0';; jxl) printf '\xff\x0a\0';; c2pa) printf '\0\0\0\x10jumb\0\0\0\x08jumdc2pa';; jumbf) printf '\0\0\0\x10jumb\0\0\0\x08jumdxxxx';; *) printf '\0\0\x01';; esac > v.bin; exiftool '-usercomment<=v.bin' '-comment<=v.bin' -overwrite_original -q a.jpg; exiftool -b -W '%t_%f%-c.%s' -comment -usercomment a.jpg; done; ls
i=0; while [ $i -lt 30 ]; do cp a.jpg in$i.jpg; i=$((i+1)); done; exiftool -ext jpg '-filename<%-alc.jpg' in?.jpg in??.jpg -api filename= > /dev/null 2>&1; exiftool '-filename=z%-.2lc.%e' in?.jpg in??.jpg; ls z*; exiftool '-filename=y%5uC.%e' z*.jpg; ls y*; exiftool '-filename=x%2.3nC.%e' y*.jpg; ls x*; exiftool '-filename=w%+.3c%C%-2C.%e' x*.jpg; ls w*; exiftool '-filename=v%c%-c%+c%lc%uc.%e' w*.jpg; ls v*; exiftool '-directory=%2f/%-1f' '-filename=%.1f%-.2f%-1.1f_%e%E.%le%ue' v*.jpg; find . -name '*JPG*' | sort | head -40; exiftool -o '%2d/%-:1d/%1.2f%:2d.%e' -title=1 pics/2012/02/p.jpg dir/sub/Sony.jpg
END

### script-10
. $TOOLS/manual.sh <<'END'
exiftool '-comment<=ro' a.jpg; printf 'x' > nr.txt; chmod 000 nr.txt; exiftool '-comment<=nr.txt' a.jpg; exiftool -csv=nr.txt a.jpg; exiftool -j=nr.txt a.jpg; exiftool -@ nr.txt a.jpg; exiftool -p nr.txt a.jpg; exiftool -config nr.txt a.jpg -make; exiftool -geotag nr.txt a.jpg; chmod 000 b.jpg; exiftool -make b.jpg; exiftool -title=1 b.jpg; exiftool -tagsfromfile b.jpg a.jpg; exiftool -o x.jpg -title=1 b.jpg; exiftool -diff b.jpg a.jpg; exiftool -efile ro2/a/b.txt -make nosuch.jpg; cat ro2/a/b.txt; exiftool -efile nr.txt nosuch.jpg nosuch2.jpg; exiftool -efile dir nosuch.jpg nosuch2.jpg; exiftool -v -filename=x.jpg b.jpg; exiftool -directory=ro3 -v x.jpg; chmod 644 nr.txt ro3/x.jpg
exiftool -G1 -s -struct $IMAGES/XMP5.xmp; exiftool -ec -G1 -s -struct $IMAGES/XMP5.xmp; exiftool -ec -b -title $IMAGES/XMP.xmp; exiftool -T -struct $IMAGES/XMP5.xmp -xmp:all; exiftool -p '$xmp:all' -struct $IMAGES/XMP5.xmp; exiftool -csv -struct -xmp:all $IMAGES/XMP5.xmp; exiftool -php -struct -xmp:all $IMAGES/XMP5.xmp; exiftool -h -struct -xmp:all $IMAGES/XMP5.xmp; exiftool -t -struct -xmp:all $IMAGES/XMP5.xmp -l; exiftool -L -struct -xmp:all $IMAGES/XMP5.xmp; exiftool -f -T -struct -nosuch $IMAGES/XMP5.xmp
exiftool -lang zh_cn -charset utf8 a.jpg --system:all; exiftool -lang ja -charset utf8 a.jpg --system:all; exiftool -lang ko -api charset=utf8 a.jpg --system:all -G; exiftool -lang ru a.jpg --system:all; exiftool -lang zh_tw -charset latin a.jpg --system:all; exiftool -lang cs -L a.jpg --system:all; exiftool -lang de -E a.jpg --system:all; exiftool -lang de -ec a.jpg --system:all; exiftool -lang ja -X -l a.jpg --system:all | head -60; exiftool -lang fr -csv -make a.jpg; exiftool -lang fr -l -j a.jpg --system:all | head -60; exiftool -lang es -h a.jpg --system:all | head -30; exiftool -lang fi -t a.jpg --system:all; exiftool -lang tr -g1 -charset turkish a.jpg --system:all; exiftool -lang pl -charset latin2 a.jpg --system:all
END

### examples-1
. $TOOLS/manual.sh <<'END'
exiftool -One=1 -tagsFromFile s.jpg -Two -Four=4 -Three d.jpg
exiftool -args -G1 --filename --directory src.jpg > out.args
exiftool -j -api structformat=jsonq -sep ", " a.jpg
exiftool -w+! %0fout.txt FILE1 FILE2 a.jpg
exiftool test.jpg >> out.txt
exiftool -ext+ txt DIR
exiftool -F -exif:resolutionunit=inches image.jpg
exiftool '-exif:iso<iso' -if 'not $exif:iso' dir
exiftool -geotag trk.log "-Geotime<SubSecDateTimeOriginal#" image.jpg
exiftool "-filename<createdate" -globaltimeshift "-0:0:1 0:0:0"  a.jpg
exiftool -list_dir -T -ls-l -api systemtags -fast5 .* *
exiftool -p '${make;tr/ /_/;s/__+/_/g}' image.jpg
exiftool -sep '##' '-keywords<${keywords;NoDups}' a.jpg
exiftool -p '${previewimage;SetTags("comment=test","title<filename")}' a.jpg
exiftool -T -createdate -aperture -shutterspeed -iso dir > out.txt
exiftool -b -ThumbnailImage image.jpg > thumbnail.jpg
exiftool -IFD1:XResolution -IFD1:YResolution image.jpg
exiftool -p '$filename has date $dateTimeOriginal' -q -f dir
exiftool -a -b -ee -embeddedimage -W Image_%.3g3.%s file.pdf
exiftool -Keywords+=word -o newfile.jpg src.jpg
exiftool -all= dst.jpg
exiftool -r -XMP-crss:all= DIR
exiftool -createdate+=3 -modifydate+=3 a.jpg b.jpg
END

### examples-2
. $TOOLS/manual.sh <<'END'
exiftool -whitebalance-=auto -WhiteBalance=tung dst.jpg
exiftool '-ICC_Profile<=%d%f.icc' image.jpg
exiftool -TagsFromFile src.jpg -all:all dst.jpg
exiftool -tagsFromFile a.jpg -XMP:All= -ThumbnailImage= -m b.jpg
exiftool '-Description<${FileName;s/\.[^.]*$//}' dir
exiftool '-comment<ISO=$exif:iso Exposure=${shutterspeed}' dir
exiftool -filename=new.jpg dir/old.jpg
exiftool '-filename<%f_${model;}.%e' dir
exiftool -geotag track.log a.jpg
exiftool -geotag a.log -geosync=-20 dir
exiftool -xmp:geotag= a.jpg
exiftool -p $CORPUS/fmt_files/gpx.fmt dir > out.gpx
exiftool -tagsfromfile @ '-subject<make' '-+subject<model' a.jpg
exiftool -@ out.args -sep ', ' dst.jpg
exiftool -p test.fmt a.jpg b.jpg
exiftool -W+! out.txt FILE1 FILE2 a.jpg
exiftool test.jpg -W+ out.txt
exiftool -ext "*" DIR
exiftool -fileOrder DateTimeOriginal DIR
exiftool -if '$keywords =~ /harvey/i' -filename dir
exiftool -geosync=+1:20 -geotag a.log DIR
exiftool -restore_original -ext jpg DIR
exiftool -ext nef -tagsfromfile @ -srcfile %d%f.jpg dir
END

### examples-3
. $TOOLS/manual.sh <<'END'
exiftool -p '${subject@;$_=undef if /xxx/}' image.jpg
exiftool -sep '##' '-keywords<${keywords;NoDups(1)}' a.jpg
exiftool -if "$fileattributes !~ /Hidden/" a.jpg
exiftool -s -ImageSize -ExposureTime b.jpg
exiftool -b -JpgFromRaw -w _JFR.JPG -ext NEF -r .
exiftool '-*resolution*' image.jpg
exiftool -ee3 -p '$gpslatitude, $gpslongitude, $gpstimestamp' a.m2ts
exiftool -tagsfromfile src.jpg -exif:all --subifd:all dst.jpg
exiftool -exposurecompensation+=-0.5 a.jpg
exiftool -all= -comment='lonely' dst.jpg
exiftool '-ThumbnailImage<=thumb.jpg' dst.jpg
exiftool -AllDates+=1:30 -if '$make eq "Canon"' dir
exiftool -comment-= -comment='new comment' a.jpg
exiftool -hierarchicalkeywords='{keyword=one,children={keyword=B}}' a.jpg
exiftool -all= -tagsfromfile src.jpg -exif:all dst.jpg
exiftool -TagsFromFile src.jpg -title -author=Phil dst.jpg
exiftool -@ $TOOLS/../../arg_files/iptc2xmp.args -iptc:all= a.jpg
exiftool -TagsFromFile src.jpg -icc_profile dst.jpg
exiftool -directory=%e dir
exiftool '-FileName<CreateDate' -d %Y%m%d_%H%M%S%%-c.%%e dir
exiftool -geotag track.log -geolocate=geotag a.jpg
exiftool -geotag a.log -geosync=1.jpg -geosync=2.jpg dir
exiftool -xmp:geotag=track.log a.jpg
END

### examples-4
. $TOOLS/manual.sh <<'END'
exiftool image.jpg -thumbnailimage -b | exiftool -
exiftool -addtagsfromfile @ '-subject<make' '-subject<model' a.jpg
exiftool -common -csv dir > out.csv
exiftool -filename -createdate -T -w+! %d/out.txt -r DIR
exiftool test.jpg > out.txt
exiftool -ext JPG DIR
exiftool -ext "*" --ext xml DIR
exiftool -shutterspeed -if '$make eq "Canon"' dir
exiftool DIR1 -diff DIR2/%f.%e --system:all
exiftool -geotag "TRACKDIR/*.log" IMAGEDIR
exiftool -artist=x a.jpg; exiftool -delete_original a.jpg
exiftool -p '$test from $filename' -userparam test=Hello FILE
exiftool -p '${createdate#;DateFmt("%Y-%m-%d_%H%M%S")}' a.jpg
exiftool -tagsfromfile @ -keywords -api nodups a.jpg
exiftool -a -u -g1 a.jpg
exiftool -l -canon c.jpg d.jpg
exiftool -a -b -W %d%f_%t%-c.%s -preview:all dir
exiftool -xmp:author:all -a image.jpg
exiftool -icc_profile -b -w icc image.jpg
exiftool -comment= -o newdir -ext jpg .
exiftool -credit-=xxx dir
exiftool -all= --jfif:all dst.jpg
exiftool '-JpgFromRaw<=%d%f_JFR.JPG' -ext NEF -r .
END

### examples-5
. $TOOLS/manual.sh <<'END'
exiftool -xmp:city=Kingston image1.jpg image2.nef
exiftool -o %d%f.xmp dir
exiftool -trailer:all= image.jpg
exiftool -exif:all= -tagsfromfile @ -all:all -unsafe bad.jpg
exiftool '-FileModifyDate<DateTimeOriginal' dir
exiftool -tagsfromfile %d%f.CR2 -r -ext JPG dir
exiftool -TagsFromFile src.jpg -all:all dst.mie
exiftool '-Directory<DateTimeOriginal' -d %Y/%m/%d dir
exiftool -r '-FileName<CreateDate' -d %Y-%m-%d/%H%M_%%f.%%e dir
exiftool -geotag t.log -geotime='2009:04:02 13:41:12-05:00' a.jpg
exiftool -geotag a.log '-geotime<${createdate}+01:00' dir
exiftool -geotag a.log -geotag b.log -r dir
exiftool '-time:all<$createdate' -wm w FILE
exiftool -csv=a.csv dir
exiftool FILE1 FILE2 a.jpg > out.txt
exiftool test.jpg -W+! out.txt
exiftool --ext cr2 --ext dng DIR
exiftool -ext "*" --ext . DIR
exiftool -alldates+=1 -if '$CreateDate ge "2006:04:02"' dir
exiftool -geotag trk.log image.jpg
exiftool -globalTimeShift -1 -time:all a.jpg
exiftool -file1 '$originalfilename' '-rights<file1:rights' edited.jpg
exiftool "-description<mytag" -userparam mytag#="test" FILE
END

### examples-6
. $TOOLS/manual.sh <<'END'
exiftool -p '${createdate;ShiftTime("-1:0:0 0")}' a.jpg
exiftool -p '${previewimage;SetTags}' -b a.arw > preview.jpg
exiftool -common dir
exiftool -r -w .txt -common pictures
exiftool -d '%r %a, %B %e, %Y' -DateTimeOriginal -S -s -ext jpg .
exiftool -xmp -b a.jpg > out.xmp
exiftool -htmldump -w tmp/%f_%e.html t/images
exiftool -keywords=EXIF -keywords=editor dst.jpg
exiftool -xmp:description-de='k&uuml;hl' -E dst.jpg
exiftool -Photoshop:All= dst.jpg
exiftool -DateTimeOriginal-='0:0:0 1:30:0' dir
exiftool -LightSource-='Unknown (0)' dst.tiff
exiftool -o test.xmp -owner=Phil -title='XMP File'
exiftool -tagsFromFile src.cr2 dst.jpg
exiftool -Tagsfromfile a.jpg out.xmp
exiftool -TagsFromFile src.jpg '-xmp:all<all' dst.jpg
exiftool '-keywords+<make' image.jpg
exiftool -o dst.mie -all:all src.jpg
exiftool -o . '-Directory<DateTimeOriginal' -d %Y/%m/%d dir
exiftool '-FileName<${CreateDate}_$filenumber.jpg' -d %Y%m%d -ext jpg .
exiftool -geotag log.gpx '-xmp:geotime<createdate' dir
exiftool -geotag= a.jpg
exiftool -geotag 'tracks/*.log' -r dir
END
