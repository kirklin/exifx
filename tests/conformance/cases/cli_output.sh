# Output files (-w, -W), and formats with several files.

### w-extension
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg
exiftool -w txt -s -make a.jpg b.jpg; echo $?
exiftool -w txt -s -make a.jpg; echo $?

### w-overwrite
cp $IMAGES/Canon.jpg a.jpg
exiftool -w txt -s -make a.jpg; exiftool -w! txt -s -model a.jpg; echo $?
exiftool -w+ txt -s -iso a.jpg; echo $?
exiftool -w+! txt -s -iso a.jpg; echo $?

### w-append-all
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg
exiftool -w+ out.txt -s -make a.jpg b.jpg; echo $?
exiftool -w+! all%0f.txt -s -make a.jpg b.jpg; echo $?

### w-format
mkdir d; cp $IMAGES/Canon.jpg d/a.jpg
exiftool -w '%d%f_%e.txt' -s -make d/a.jpg; echo $?
exiftool -w 'out/%d/x%f%c.txt' -s -make d/a.jpg d/a.jpg; echo $?
exiftool -w 'n%-.3nc_%C.txt' -s -make d/a.jpg; echo $?
exiftool -w '%le%:1d%2f.txt' -s -make d/a.jpg; echo $?

### w-no-output
cp $IMAGES/Writer.jpg a.jpg; exiftool -w txt -s -make a.jpg; echo $?
exiftool -w0 txt -s -make a.jpg; echo $?

### w-error
echo x > a.jpg; exiftool -w txt -s -make a.jpg nosuch.jpg; echo $?

### w-directory
mkdir d; cp $IMAGES/Canon.jpg d/a.jpg; cp $IMAGES/Nikon.jpg d/b.jpg
exiftool -w txt -s -make -r d; echo $?

### w-json
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg
exiftool -w json -j -make a.jpg b.jpg; echo $?
exiftool -w+ 'all%0f.json' -j -make a.jpg b.jpg; echo $?
exiftool -w+ 'all%0f.xml' -X -make a.jpg b.jpg; echo $?
exiftool -w+ 'all%0f.html' -h -make a.jpg b.jpg; echo $?
exiftool -w+ 'all%0f.php' -php -make a.jpg b.jpg; echo $?

### w-csv
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg
exiftool -w csv -csv -make a.jpg b.jpg; echo $?

### w-verbose
cp $IMAGES/Canon.jpg a.jpg; exiftool -w txt -v a.jpg; echo $?; grep -v 'File.*Date' a.txt; rm a.txt
exiftool -w htm -htmldump a.jpg; echo $?; grep -v 'File.*Date' a.htm | cksum; rm a.htm

### w-binary
cp $IMAGES/Canon.jpg a.jpg; exiftool -b -thumbnailimage -w jpg a.jpg; echo $?
exiftool -b -thumbnailimage -w _thumb.jpg a.jpg; echo $?
exiftool -b -previewimage -w _preview.jpg a.jpg; echo $?

### w-text-out-quiet
cp $IMAGES/Canon.jpg a.jpg; exiftool -q -w txt -s -make a.jpg; echo $?
exiftool -v0 -w! txt -s -make a.jpg; echo $?

### W-tags
cp $IMAGES/Canon.jpg a.jpg
exiftool -W '%f_%t.%s' -make -model -iso a.jpg; echo $?
exiftool -W '%f_%g_%t.%s' -b -thumbnailimage a.jpg; echo $?
exiftool -W 'g/%g1/%t.txt' -exif:make -exif:all a.jpg; echo $?

### W-append
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg
exiftool -W+ '%t.txt' -s -make -model a.jpg b.jpg; echo $?
exiftool -W+ 'g_%g.txt' -a -G -s -make -iso -file:all --system:all a.jpg; echo $?

### W-overwrite
cp $IMAGES/Canon.jpg a.jpg
exiftool -W '%t.txt' -make a.jpg; echo $?
exiftool -W '%t.txt' -make a.jpg; echo $?
exiftool -W! '%t.txt' -make a.jpg; echo $?

### W-names
cp $IMAGES/Canon.jpg a.jpg
exiftool -a -W '%o_%s_%lt_%ug.dat' -make -thumbnailimage a.jpg; echo $?
exiftool -a -W '%f_%.2t_%-3t%c.%s' -make -model -modifydate a.jpg; echo $?

### W-extension
cp $IMAGES/Canon.jpg a.jpg
exiftool -a -b -W '%f_%t%-c.%s' -Wext jpg -all a.jpg; echo $?
exiftool -a -b -W '%f_%t%-c.%s' --Wext txt -make -thumbnailimage a.jpg; echo $?
exiftool -a -b -W '%f_%t%-c.%s' -Wext '*' -make a.jpg; echo $?

### W-list-values
cp $IMAGES/IPTC.jpg a.jpg
exiftool -W '%f_%t%c.txt' -b -keywords a.jpg; echo $?
exiftool -W '%f_%t.txt' -sep ' + ' -keywords a.jpg; echo $?

### csv-files
exiftool -csv -make -model -keywords -nosuch $IMAGES/Canon.jpg $IMAGES/IPTC.jpg; echo $?
exiftool -csv -f -make -model -keywords -nosuch $IMAGES/Canon.jpg $IMAGES/IPTC.jpg; echo $?

### csv-options
exiftool -csv -G1 -a -make -xresolution $IMAGES/Canon.jpg $IMAGES/Nikon.jpg
exiftool -csv -csvdelim ';' -make -model -keywords $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
exiftool -csv -csvdelim '\t' -make -model $IMAGES/Canon.jpg
exiftool -csv -sep ' ; ' -keywords $IMAGES/IPTC.jpg
exiftool -csv -csvdelim '"' -make $IMAGES/Canon.jpg; echo $?
exiftool -csv -D -make $IMAGES/Canon.jpg; echo $?
exiftool -csv -charset utf8 -b -make -thumbnailimage $IMAGES/Canon.jpg

### csv-groups
exiftool -csv -G -exif:all $IMAGES/Canon.jpg
exiftool -csv -G1 -exif:all -s $IMAGES/Canon.jpg
exiftool -csv -G0:1 -make $IMAGES/Canon.jpg

### csv-errors
echo x > a.jpg; exiftool -csv a.jpg nosuch.jpg $IMAGES/Canon.jpg -make -error; echo $?

### json-files
exiftool -j -make -keywords -nosuch $IMAGES/Canon.jpg $IMAGES/IPTC.jpg; echo $?
exiftool -j -f -make -keywords -nosuch $IMAGES/Canon.jpg $IMAGES/IPTC.jpg; echo $?

### json-options
exiftool -j -g -make -iso -keywords $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
exiftool -j -g1 -a -xresolution -make $IMAGES/Canon.jpg
exiftool -j -G4 -a -xresolution $IMAGES/Canon.jpg
exiftool -j -l -make -orientation $IMAGES/Canon.jpg
exiftool -j -t -make -orientation $IMAGES/Canon.jpg
exiftool -j -D -make $IMAGES/Canon.jpg
exiftool -j -H -make $IMAGES/Canon.jpg
exiftool -j -sep ', ' -keywords $IMAGES/IPTC.jpg
exiftool -j -n -orientation -exposuretime $IMAGES/Canon.jpg
exiftool -j -api structformat=json -struct -xmp:all $IMAGES/XMP.jpg

### json-escape
cp $IMAGES/Writer.jpg a.jpg
exiftool -q -overwrite_original -ec -xmp:title='a"b\\c\nd\te$f' a.jpg
exiftool -j -title a.jpg; exiftool -php -title a.jpg; exiftool -csv -title a.jpg; exiftool -title a.jpg; exiftool -ec -title a.jpg
exiftool -b -title a.jpg; exiftool -X -title a.jpg; exiftool -h -title a.jpg; exiftool -T -title a.jpg

### php-options
exiftool -php -g -make -iso -keywords $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
exiftool -php -l -orientation $IMAGES/Canon.jpg
exiftool -php -b -thumbnailimage $IMAGES/Canon.jpg | head -c 300

### xml-files
exiftool -X -make -keywords $IMAGES/Canon.jpg $IMAGES/IPTC.jpg; echo $?
exiftool -X -l -make -orientation $IMAGES/Canon.jpg
exiftool -X -D -t -s -make -orientation $IMAGES/Canon.jpg
exiftool -X -E -make $IMAGES/Canon.jpg; echo $?
exiftool -X -charset latin -make $IMAGES/Canon.jpg

### xml-errors
echo x > a.jpg; exiftool -X a.jpg nosuch.jpg -all --system:all; echo $?

### html-files
exiftool -h -make -model $IMAGES/Canon.jpg $IMAGES/Nikon.jpg; echo $?
exiftool -h -g1 -D -make -xresolution $IMAGES/Canon.jpg
exiftool -h -s -G -make $IMAGES/Canon.jpg
exiftool -h -T -make -model $IMAGES/Canon.jpg $IMAGES/Nikon.jpg
exiftool -h -l -make $IMAGES/Canon.jpg

### args-files
exiftool -args -make -model -keywords $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
exiftool -args -G -make $IMAGES/Canon.jpg
exiftool -args -n -orientation $IMAGES/Canon.jpg
exiftool -argformat -filename -directory $IMAGES/Canon.jpg

### args-round-trip
cp $IMAGES/Writer.jpg a.jpg; exiftool -args -G1 -exif:all --thumbnailimage $IMAGES/Canon.jpg > a.args
exiftool -@ a.args a.jpg; echo $?
exiftool -a -G1 -s -exif:all a.jpg

### table-files
exiftool -T -make -model -keywords -iso $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
exiftool -T -G -make -model $IMAGES/Canon.jpg
exiftool -T -g -make -model $IMAGES/Canon.jpg

### tab-files
exiftool -t -make -model $IMAGES/Canon.jpg $IMAGES/Nikon.jpg
exiftool -t -s -G1 -H -make $IMAGES/Canon.jpg
exiftool -t -S -make $IMAGES/Canon.jpg

### id-columns
for o in -D -H '-D -G' '-H -G1 -s' '-D -t' '-H -l' '-D -h' '-H -S' '-D -s3'; do
  echo "[$o]"; exiftool $o -make -iso -imagesize -filetype $IMAGES/Canon.jpg
done

### long-names-of-tags
exiftool -a -G1 -s -canon:all $IMAGES/Canon.jpg | awk 'length($0) > 60' | head
exiftool -G -H -a -s -canon:all $IMAGES/Canon.jpg | head -20

### binary
exiftool -b -make -model $IMAGES/Canon.jpg | od -c | head
exiftool -b -keywords $IMAGES/IPTC.jpg | od -c | head
exiftool -b -thumbnailimage $IMAGES/Canon.jpg | cksum
exiftool -b -nosuch $IMAGES/Canon.jpg; echo $?

### binary-hint
exiftool -s -thumbnailimage $IMAGES/Canon.jpg
exiftool -s -thumbnailimage -j $IMAGES/Canon.jpg
exiftool --b -j -thumbnailimage -make $IMAGES/Canon.jpg

### binary-warning
echo x > a.jpg; exiftool -b -make a.jpg; echo $?
exiftool -b -all $IMAGES/ExifTool.jpg > /dev/null; echo $?

### sort
exiftool -sort -s -make -model -iso -aperture $IMAGES/Canon.jpg
exiftool -sort -s -exif:all --thumbnailimage $IMAGES/Canon.jpg | head
exiftool -sort -g1 -s -make -iso -fnumber $IMAGES/Canon.jpg
exiftool --sort -s -model -make $IMAGES/Canon.jpg

### escape
cp $IMAGES/Writer.jpg a.jpg; exiftool -q -overwrite_original -charset utf8 -xmp:title='<é & "x">' a.jpg
exiftool -s -E -title a.jpg; exiftool -s -ex -title a.jpg; exiftool -s -L -title a.jpg | od -c; exiftool -s -escapehtml -title a.jpg

### embedded
exiftool -ee -s -a -G3 -make -createdate -filetype $IMAGES/QuickTime.mov
exiftool -ee3 -p '$filename $createdate' $IMAGES/QuickTime.mov
exiftool -j -ee -G3 -make -createdate $IMAGES/QuickTime.mov

### struct
exiftool -struct -s -xmp:all $IMAGES/XMP.jpg | head -40
exiftool --struct -s -xmp:all $IMAGES/XMP.jpg | head -40
exiftool -struct -j -xmp:all $IMAGES/XMP.jpg | head -60

### force-print
exiftool -f -s -make -nosuch -xmp:title $IMAGES/Canon.jpg
exiftool -f -T -make -nosuch $IMAGES/Canon.jpg
exiftool -f -j -make -nosuch $IMAGES/Canon.jpg
exiftool -api missingtagvalue=none -s -make -nosuch $IMAGES/Canon.jpg
exiftool -f -api missingtagvalue=none -s -make -nosuch $IMAGES/Canon.jpg
exiftool -f -X -make -nosuch $IMAGES/Canon.jpg
exiftool -f -csv -make -nosuch $IMAGES/Canon.jpg

### verbose-tags
exiftool -v0 -make $IMAGES/Canon.jpg; echo $?
exiftool -v -v -make $IMAGES/Canon.jpg | head -30

### plot
exiftool -plot -iso $IMAGES/Canon.jpg $IMAGES/Nikon.jpg; echo $?
exiftool -plot -api plot='type=scatter' -iso -fnumber $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Sony.jpg; echo $?

### diff
exiftool -diff $IMAGES/Nikon.jpg $IMAGES/Canon.jpg --file:all; echo $?
exiftool -diff $IMAGES/Nikon.jpg $IMAGES/Canon.jpg -exif:all -s; echo $?

### diff-options
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Canon.jpg b.jpg; exiftool -q -overwrite_original -make=x -artist=y b.jpg
exiftool -diff b.jpg a.jpg --system:all; echo $?
exiftool -diff b.jpg a.jpg -G1 -s --system:all; echo $?
exiftool -diff b.jpg a.jpg -G1 -s -v --system:all; echo $?
exiftool -diff b.jpg a.jpg -g -w txt --system:all; echo $?

### diff-errors
cp $IMAGES/Canon.jpg a.jpg
exiftool -diff nosuch.jpg a.jpg; echo $?
exiftool -diff a.jpg a.jpg; echo $?
exiftool -diff a.jpg nosuch.jpg; echo $?
exiftool -diff %d%f.jpg_original a.jpg; echo $?

### output-json-line-break
# (true and false are boolean values, even if there is a line break after them)
for i in true FALSE 'true ' 'true&#xa;' 'False&#xa;' '&#xa;true' 'true&#xa;&#xa;' '12&#xa;'; do
  exiftool -q -E "-Comment=$i" -o "$i.jpg" $IMAGES/Writer.jpg
  exiftool -j -Comment "$i.jpg"
  exiftool -php -Comment "$i.jpg"
done

### output-json-in-html
# (the script doesn't set the separators if there is an option for HTML, too)
e() { exiftool -make -orientation -exposuretime "$@" $IMAGES/Canon.jpg; }
e -h -j
e -h -php -G
e -h -j -g
e -h -j -l -D
e -h -j -api structformat=jsonq
e -h -X
exiftool -h -j -struct -subject -regioninfo $IMAGES/XMP5.xmp $IMAGES/XMP.xmp
e -htmldump -j | tail -4

### output-csv-in-html
# (without the names of the files there are no rows, and the columns are sorted)
mkdir d; cp $IMAGES/Canon.jpg d/a.jpg; cp $IMAGES/Nikon.jpg d/b.jpg
exiftool -csv -h -exif:all d
exiftool -csv -h -G1 -make -model -foo -f d
exiftool -h -csv -make -aperture d/b.jpg

### output-csv-in-other-formats
cp $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/PNG.png .
for o in -X -j "-j -g" "-X -G" -php "-h -g" "-j -D" "-X -l"; do
  for t in "-ISO -Make -Model" "-time:all" "-Make -ISO -Artist -all:Make"; do
    echo "== $o $t"; exiftool -csv $o $t --File:all Canon.jpg Nikon.jpg PNG.png; echo $?
  done
done
exiftool -csv -X -Make -ISO -o x.csv Canon.jpg; ls

### output-verbose-exif-block
exiftool -exif -v $IMAGES/Nikon.jpg | grep 'EXIF ='
exiftool -exif -v3 $IMAGES/Canon.jpg | grep -A 3 'EXIF ='

### output-other-file-with-geolocation
# (looking for the location in the other file changes the options)
mkdir d; cp $IMAGES/Canon.jpg d/a.jpg; cp $IMAGES/Nikon.jpg d/b.jpg
exiftool -file2 $IMAGES/GPS.jpg -a -api geolocation -exif:all d
exiftool -file2 missing.jpg -a -api geolocation -exif:all -geolocationcity d

### output-order-of-messages
# (both outputs in one file: the standard output has a buffer of 8 KB, and messages are written at once)
exiftool -make $IMAGES/Canon.jpg missing.jpg $IMAGES/Nikon.jpg > a.txt 2>&1
exiftool -a $IMAGES/Canon.jpg missing1.jpg $IMAGES/Nikon.jpg missing2.jpg $IMAGES/Sony.jpg missing3.jpg $IMAGES/Casio.jpg missing4.jpg > b.txt 2>&1
exiftool -v3 $IMAGES/Canon.jpg missing1.jpg $IMAGES/Nikon.jpg missing2.jpg $IMAGES/Sony.jpg missing3.jpg > c.txt 2>&1
exiftool -v0 -make $IMAGES/Canon.jpg missing.jpg $IMAGES/Nikon.jpg missing.jpg > d.txt 2>&1
exiftool -make $IMAGES/Canon.jpg -execute missing1.jpg -execute -b -model $IMAGES/Nikon.jpg missing2.jpg -execute -make $IMAGES/Sony.jpg missing3.jpg > e.txt 2>&1
exiftool -echo one -echo2 two -echo3 three -echo4 four -make $IMAGES/Canon.jpg missing.jpg > f.txt 2>&1
printf '%s\n' -make $IMAGES/Canon.jpg missing.jpg -execute -echo2 abc -make $IMAGES/Nikon.jpg missing.jpg -execute5 -q -execute -stay_open 0 |
  exiftool -stay_open 1 -@ - > g.txt 2>&1
exiftool -make "cat $IMAGES/Canon.jpg |" missing.jpg $IMAGES/Nikon.jpg "cat $IMAGES/Nikon.jpg |" missing.jpg > h.txt 2>&1
exiftool -efile - -make $IMAGES/Canon.jpg missing.jpg $IMAGES/Nikon.jpg > i.txt 2>&1
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Canon.jpg a.jpg_original
echo n | exiftool -delete_original . > j.txt 2>&1
exiftool -comment=x a.jpg missing.jpg -execute -comment=y -o - a.jpg -execute -make a.jpg missing.jpg > k.txt 2>&1
for i in ?.txt; do echo "--- $i"; grep -a -n '^Error\|^Warning\|^Make\|^File Name\|^====\|^Originals\|^{ready\|^ \|^one\|^two\|^three\|^four' $i; done

### output-json-original-values
exiftool -j -l -api SaveBin -make -exposuretime -usercomment -keywords -iso $IMAGES/Canon.jpg
exiftool -j -l -api SaveBin -api SaveFormat -api LimitLongValues=20 -exif:all $IMAGES/Canon.jpg
exiftool -j -l -api SaveBin -g -make -lensdata -model $IMAGES/Nikon.jpg
exiftool -php -l -api SaveBin -exififd:all $IMAGES/Sony.jpg

### output-group-families
# (the families 0 and 2 have no name if there are more digits)
for g in 00 02 000 01 04 09 1:00 :00 0:00:02 99999999999999999999 18446744073709551614 :99999999999999999999; do
  echo "== $g"
  exiftool -G$g -make -title $IMAGES/Canon.jpg $IMAGES/XMP.jpg
  exiftool -g$g -make -title $IMAGES/XMP.jpg
  exiftool -g$g -j -make -title $IMAGES/XMP.jpg
  exiftool -G$g -csv -make -title $IMAGES/XMP.jpg
  exiftool -G$g -X -make -title $IMAGES/XMP.jpg
done

### output-full-disk
# (a limit for the size of files acts like a disk without space; $1 is this limit)
cp $IMAGES/Canon.jpg a.jpg; trap '' XFSZ
f() { l=$1; shift; echo "== $l $*"; (ulimit -f $l; exiftool "$@" < a.jpg > out.txt 2> err.txt; echo $? > status); cat err.txt status; cksum < out.txt; rm out.txt; }
for l in 1 2 5 40; do
  f $l -s -Make a.jpg; f $l -s -a -G1 -n --File:all a.jpg; f $l -j --System:all a.jpg a.jpg; f $l -htmldump a.jpg; f $l -listx -IPTC:All
done
f 2 -s -Make a.jpg nosuch.jpg -execute -htmldump a.jpg -execute -ver
f 2 -if 0 -htmldump a.jpg
printf 'END { print STDERR "end block $?\\n" }\n1;' > c.config; f 2 -config c.config -htmldump a.jpg
printf 'exit 3;' > d.config; f 2 -config d.config
f 4 -v5 -artist=me -o b.jpg a.jpg; cksum < b.jpg
printf -- '-j\n--System:all\na.jpg\n-execute\n-artist=x\na.jpg\n-execute\n-ver\n-execute\n-stay_open\nFalse\n' > a.args; f 4 -stay_open True -@ a.args
exiftool -s -artist a.jpg

### dates-in-other-languages
# (what is written is always UTF-8)
cp $IMAGES/Canon.jpg a.jpg
exiftool -overwrite_original '-CreateDate=2003:03:01 11:12:13' '-DateTimeOriginal=2003:08:14 01:02:03' a.jpg
for l in de_DE.UTF-8 fr_FR.UTF-8 ru_RU.UTF-8 ja_JP.UTF-8 el_GR.UTF-8 de_DE.ISO8859-1 ja_JP.eucJP ru_RU.KOI8-R C; do
  export LC_ALL=$l; echo "== $l"
  exiftool -d '%B %%e' '-testname<CreateDate' a.jpg 2> /dev/null
  exiftool -d '%A, %d. %b' '-Comment<CreateDate' '-XMP:Title<DateTimeOriginal' '-IPTC:Headline<DateTimeOriginal' -o $l.jpg a.jpg
  exiftool -d '%B é' -s -CreateDate -DateTimeOriginal a.jpg
  exiftool -d '%Y %m' -s -CreateDate -DateTimeOriginal a.jpg
done
for l in ru_RU.UTF-8 ja_JP.UTF-8 zh_CN.UTF-8; do
  export LC_ALL=$l; echo "== $l"
  exiftool -d '%B %d' -s -CreateDate -DateTimeOriginal a.jpg 2> /dev/null
  exiftool -d '%B %d' -p '$CreateDate, $DateTimeOriginal' a.jpg 2> /dev/null
done
export LC_ALL=de_DE.UTF-8; exiftool -d '%B %d' -s -L -CreateDate a.jpg
