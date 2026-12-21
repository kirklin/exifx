# Writing from the command line: messages, output files, backups, copying and importing.

### write-one
cp $IMAGES/Writer.jpg a.jpg; exiftool -artist=me a.jpg; echo $?
exiftool -s -artist a.jpg; ls

### write-overwrite
cp $IMAGES/Writer.jpg a.jpg; exiftool -overwrite_original -artist=me a.jpg; echo $?
ls; exiftool -s -artist a.jpg

### write-in-place
cp $IMAGES/Writer.jpg a.jpg; ln a.jpg b.jpg; exiftool -overwrite_original_in_place -artist=me a.jpg; echo $?
ls; exiftool -T -filename -artist a.jpg b.jpg

### write-twice
cp $IMAGES/Writer.jpg a.jpg; exiftool -artist=1 a.jpg; exiftool -artist=2 a.jpg; echo $?
exiftool -T -filename -artist a.jpg a.jpg_original

### write-several-files
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/PNG.png b.png; echo x > c.txt
exiftool -artist=me a.jpg b.png c.txt nosuch.jpg; echo $?
exiftool -q -artist=me2 a.jpg b.png c.txt; echo $?
exiftool -q -q -artist=me3 a.jpg c.txt; echo $?

### write-directory
mkdir d; cp $IMAGES/Writer.jpg d/a.jpg; echo x > d/c.txt; echo x > d/b.xyz
exiftool -artist=me d; echo $?
exiftool -ext xyz -artist=me d; echo $?
exiftool -r -overwrite_original -artist=me2 .; echo $?

### write-nothing-to-do
cp $IMAGES/Writer.jpg a.jpg; exiftool -artist= a.jpg; echo $?
exiftool -nosuchtag=1 a.jpg; echo $?
exiftool -filetype=1 a.jpg; echo $?
exiftool -make a.jpg -nosuchtag=1 -artist=x; echo $?

### write-bad-values
cp $IMAGES/Writer.jpg a.jpg; exiftool -orientation=foo a.jpg; echo $?
exiftool -orientation=foo -artist=x a.jpg; echo $?
exiftool -orientation#=99999999 a.jpg; echo $?
exiftool -createdate=now1 a.jpg; echo $?

### write-print-conversion
cp $IMAGES/Writer.jpg a.jpg; exiftool -q -orientation='rotate 180' -resolutionunit#=3 -n -flash=1 a.jpg; echo $?
exiftool -s -orientation -resolutionunit -flash a.jpg

### write-lists
cp $IMAGES/Writer.jpg a.jpg; exiftool -q -overwrite_original -keywords=a -keywords=b -subject=x -subject=y a.jpg
exiftool -s -keywords -subject a.jpg
exiftool -q -overwrite_original -keywords+=c -keywords-=a -subject-=x a.jpg; exiftool -s -keywords -subject a.jpg
exiftool -q -overwrite_original -sep ', ' -keywords='p, q, r' a.jpg; exiftool -s -keywords a.jpg
exiftool -q -overwrite_original -keywords= a.jpg; exiftool -s -keywords -subject a.jpg

### write-from-file
cp $IMAGES/Writer.jpg a.jpg; printf 'text in a file\n' > a.txt
exiftool '-comment<=a.txt' a.jpg; echo $?
exiftool -s -comment a.jpg
exiftool '-comment<=nosuch.txt' a.jpg; echo $?
exiftool '-comment<=%f.txt' -artist=x a.jpg; echo $?
exiftool -overwrite_original '-thumbnailimage<=nosuch%f.txt' -artist=x a.jpg; echo $?

### write-binary-from-file
cp $IMAGES/Writer.jpg a.jpg; exiftool -b -thumbnailimage $IMAGES/Canon.jpg > t.jpg
exiftool '-thumbnailimage<=t.jpg' a.jpg; echo $?
exiftool -b -thumbnailimage a.jpg | cmp - t.jpg; echo $?

### write-conditional
cp $IMAGES/Writer.jpg a.jpg; exiftool -q -overwrite_original -artist=one a.jpg
exiftool -artist-=two -artist=three a.jpg; echo $?
exiftool -artist-=one -artist=three a.jpg; echo $?
exiftool -s -artist a.jpg
exiftool '-artist^=' -copyright='' a.jpg; echo $?
exiftool -s -artist -copyright a.jpg

### write-shift
cp $IMAGES/Canon.jpg a.jpg; exiftool -q -overwrite_original -exif:alldates+='1:2:3 4:5:6' a.jpg; echo $?
exiftool -s -exif:alldates a.jpg
exiftool -q -overwrite_original '-createdate-=0:0:1 0' '-iso+=5' a.jpg; echo $?
exiftool -s -exif:createdate -exif:iso a.jpg

### write-verbose
cp $IMAGES/Writer.jpg a.jpg; exiftool -v0 -artist=me a.jpg; echo $?
exiftool -v -artist=me2 a.jpg; echo $?
exiftool -v2 -overwrite_original -artist=me3 a.jpg; echo $?

### write-progress
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/Writer.jpg b.jpg; exiftool -progress -artist=me a.jpg b.jpg; echo $?

### write-output-file
cp $IMAGES/Writer.jpg a.jpg; exiftool -artist=me -o b.jpg a.jpg; echo $?
exiftool -artist=me -o b.jpg a.jpg; echo $?
exiftool -T -filename -artist a.jpg b.jpg

### write-output-directory
cp $IMAGES/Writer.jpg a.jpg; mkdir d; exiftool -artist=me -o d a.jpg; echo $?
exiftool -artist=me -o e/ a.jpg; echo $?
exiftool -artist=me -o 'f/%f_2.%e' a.jpg; echo $?
exiftool -T -filename -directory -artist d e f

### write-output-stdout
cp $IMAGES/Writer.jpg a.jpg; exiftool -artist=me -o - a.jpg > b.jpg; echo $?
exiftool -artist=me - < a.jpg > c.jpg; echo $?
cat a.jpg | exiftool -artist=me2 -o d.jpg -; echo $?
exiftool -T -filename -artist b.jpg c.jpg d.jpg

### write-output-copy
cp $IMAGES/Canon.jpg a.jpg; exiftool -o b.jpg a.jpg; echo $?
cmp a.jpg b.jpg; echo $?

### write-output-type
cp $IMAGES/Canon.jpg a.jpg; exiftool -o %f.xmp a.jpg; echo $?
exiftool -s -G1 -make -exif:make -xmp:make a.xmp
exiftool -o a.exv a.jpg -exif:all; echo $?
exiftool -o a.nosuch a.jpg; echo $?

### write-create
exiftool -artist=me -title=x new.xmp; echo $?
exiftool -s -a -G1 --file:all --exiftool:all new.xmp
exiftool -artist=me new.jpg; echo $?
exiftool -artist=me new.mie; echo $?

### write-mode
cp $IMAGES/Canon.jpg a.jpg; exiftool -q -overwrite_original -wm w -artist=x -make=y a.jpg; echo $?
exiftool -s -artist -make a.jpg
exiftool -q -overwrite_original -wm cg -xmp:make=y -make=z a.jpg; echo $?
exiftool -a -G1 -s -make a.jpg
exiftool -wm xyz -make=z a.jpg; echo $?

### delete-all
cp $IMAGES/Canon.jpg a.jpg; exiftool -all= a.jpg; echo $?
exiftool -a -G1 -s --file:all --exiftool:all a.jpg

### delete-group
cp $IMAGES/ExifTool.jpg a.jpg; exiftool -xmp:all= -iptc:all= -photoshop:all= a.jpg; echo $?
exiftool -a -G1 -s -xmp:all -iptc:all -photoshop:all a.jpg
exiftool -nosuch:all= a.jpg; echo $?

### delete-except
cp $IMAGES/ExifTool.jpg a.jpg; exiftool -all= --exif:all a.jpg; echo $?
exiftool -a -G1 -s --file:all --exiftool:all --composite:all a.jpg | head -20
exiftool -all= -tagsfromfile @ -make -model a.jpg; echo $?
exiftool -a -G1 -s --file:all --exiftool:all a.jpg | head -20

### copy-all
cp $IMAGES/Writer.jpg a.jpg; exiftool -tagsfromfile $IMAGES/Canon.jpg a.jpg; echo $?
exiftool -a -G1 -s -exif:all --thumbnailimage a.jpg

### copy-tags
cp $IMAGES/Writer.jpg a.jpg; exiftool -tagsfromfile $IMAGES/Canon.jpg -make -model '-xmp:title<filename' '-xmp:creator<$make and $model' a.jpg; echo $?
exiftool -a -G1 -s -make -model -xmp:all a.jpg

### copy-redirect
cp $IMAGES/Canon.jpg a.jpg; exiftool '-artist<make' '-xmp:all<exif:all' a.jpg; echo $?
exiftool -a -G1 -s -artist -xmp:all a.jpg
exiftool '-comment<$nosuch' a.jpg; echo $?
exiftool '-comment<nosuch' a.jpg; echo $?
exiftool '-artist+<model' '-xmp:subject+<make' a.jpg; echo $?

### copy-same-file
cp $IMAGES/Canon.jpg a.jpg; exiftool -tagsfromfile @ -iptc:all '-iptc:keywords<make' a.jpg; echo $?
exiftool -a -G1 -s -iptc:all a.jpg

### copy-name-format
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/Canon.jpg a.JPEG; exiftool -tagsfromfile %f.JPEG -make a.jpg; echo $?
exiftool -s -make a.jpg
exiftool -tagsfromfile %f.nosuch -make a.jpg; echo $?

### copy-missing
cp $IMAGES/Writer.jpg a.jpg; exiftool -tagsfromfile nosuch.jpg a.jpg; echo $?
exiftool -tagsfromfile nosuch.jpg -artist=x a.jpg; echo $?
exiftool -tagsfromfile $IMAGES/Writer.jpg -make a.jpg; echo $?

### copy-order
cp $IMAGES/Writer.jpg a.jpg; exiftool -q -overwrite_original -artist=first -tagsfromfile $IMAGES/Canon.jpg '-artist<make' a.jpg; exiftool -s -artist a.jpg
exiftool -q -overwrite_original -tagsfromfile $IMAGES/Canon.jpg '-artist<make' -artist=last a.jpg; exiftool -s -artist a.jpg

### rename-file
cp $IMAGES/Canon.jpg a.jpg; exiftool -filename=b.jpg a.jpg; echo $?
exiftool '-filename<$make%-c.%e' b.jpg; echo $?
ls; cp $IMAGES/Canon.jpg c.jpg; exiftool '-filename<${make}%-c.%e' c.jpg; echo $?; ls

### rename-directory
cp $IMAGES/Canon.jpg a.jpg; exiftool -directory=x/y a.jpg; echo $?
exiftool -d '%Y/%m/%f.%%e' '-filename<datetimeoriginal' x/y; echo $?; find . -type f

### rename-exists
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg; exiftool -filename=b.jpg a.jpg; echo $?
exiftool -filename=b.jpg -artist=x a.jpg; echo $?; ls

### rename-test
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Canon.jpg b.jpg; exiftool '-testname<$make%-c.%e' a.jpg b.jpg; echo $?; ls

### rename-links
cp $IMAGES/Canon.jpg a.jpg; exiftool -hardlink=b.jpg -symlink=c.jpg a.jpg; echo $?; ls -F

### rename-and-write
cp $IMAGES/Canon.jpg a.jpg; exiftool -artist=me -filename=b.jpg a.jpg; echo $?; ls
exiftool -s -artist b.jpg

### file-date
cp $IMAGES/Writer.jpg a.jpg; exiftool -filemodifydate='2001:02:03 04:05:06' a.jpg; echo $?
exiftool -s -filemodifydate a.jpg
exiftool -P -artist=x a.jpg; echo $?; exiftool -s -filemodifydate -artist a.jpg
exiftool '-filemodifydate<nosuch' a.jpg; echo $?
exiftool -filemodifydate+=1 -artist=y a.jpg; exiftool -s -filemodifydate a.jpg

### restore-original
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/Writer.jpg b.jpg; exiftool -q -artist=x a.jpg
exiftool -restore_original a.jpg b.jpg; echo $?; ls
exiftool -s -artist a.jpg

### delete-original
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/Writer.jpg b.jpg; exiftool -q -artist=x a.jpg b.jpg
exiftool -delete_original! a.jpg; echo $?; ls
exiftool -delete_original . ; echo $?; ls
exiftool -delete_original! -v .; echo $?; ls

### delete-original-with-others
cp $IMAGES/Writer.jpg a.jpg; exiftool -delete_original -artist=x a.jpg; echo $?
exiftool -delete_original -restore_original a.jpg; echo $?

### csv-import
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/Writer.jpg b.jpg; printf 'SourceFile,Artist,XMP:Title,Keywords\na.jpg,me,"x, y",k1\n./b.jpg,you,,k2\n' > a.csv
exiftool -csv=a.csv a.jpg b.jpg; echo $?
exiftool -T -filename -artist -title -keywords a.jpg b.jpg

### csv-import-options
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/Writer.jpg b.jpg; printf 'SourceFile;Artist;XMP:Title;Keywords\na.jpg;me;-;k1\n*;all;t;k2\n' > a.csv
exiftool -csvdelim ';' -f -csv=a.csv -artist a.jpg b.jpg; echo $?
exiftool -T -filename -artist -title -keywords a.jpg b.jpg
exiftool -csvdelim ';' -csv+=a.csv --artist -v0 a.jpg; echo $?
exiftool -T -filename -artist -title -keywords a.jpg

### csv-import-errors
cp $IMAGES/Writer.jpg a.jpg; printf 'File,Artist\na.jpg,me\n' > a.csv; exiftool -csv=a.csv a.jpg; echo $?
exiftool -csv=nosuch.csv a.jpg; echo $?
printf 'SourceFile,Artist\nb.jpg,me\n' > a.csv; exiftool -csv=a.csv a.jpg; echo $?
printf 'SourceFile,Nosuch\na.jpg,me\n' > a.csv; exiftool -v0 -csv=a.csv a.jpg; echo $?

### json-import
cp $IMAGES/Writer.jpg a.jpg; printf '[{"SourceFile":"a.jpg","Artist":"me","XMP:Subject":["a","b"],"Orientation#":3}]' > a.json
exiftool -j=a.json a.jpg; echo $?
exiftool -s -artist -subject -orientation a.jpg
exiftool -json+=a.json -sep , -xmp:subject a.jpg; echo $?
exiftool -s -artist -subject -orientation a.jpg

### json-round-trip
cp $IMAGES/Writer.jpg a.jpg; exiftool -j -G1 -exif:all -xmp:all --thumbnailimage $IMAGES/XMP.jpg | sed "s|\"SourceFile\": .*|\"SourceFile\": \"*\",|" > a.json
exiftool -j=a.json a.jpg; echo $?
exiftool -a -G1 -s -exif:all -xmp:all a.jpg | head -60

### geotag
cp $IMAGES/Writer.jpg a.jpg; printf '<?xml version="1.0"?>\n<gpx version="1.0"><trk><trkseg>\n<trkpt lat="45.0" lon="-75.0"><ele>100</ele><time>2020-01-01T12:00:00Z</time></trkpt>\n<trkpt lat="45.2" lon="-75.4"><ele>120</ele><time>2020-01-01T12:10:00Z</time></trkpt>\n</trkseg></trk></gpx>\n' > a.gpx
exiftool -geotag a.gpx -geotime='2020:01:01 12:05:00+00:00' a.jpg; echo $?
exiftool -a -G1 -s -gps:all a.jpg
exiftool -geotag nosuch.gpx -geotime='2020:01:01 12:05:00+00:00' a.jpg; echo $?
exiftool -geotag a.gpx -geotime='2021:01:01 12:05:00+00:00' a.jpg; echo $?
exiftool -geotag= a.jpg; echo $?; exiftool -s -gps:all a.jpg

### unwritable
cp $IMAGES/Canon.jpg a.jpg; chmod 444 a.jpg; exiftool -overwrite_original_in_place -artist=x a.jpg; echo $?
mkdir d; cp $IMAGES/Canon.jpg d/a.jpg; chmod 555 d; exiftool -artist=x d/a.jpg; echo $?; chmod 755 d

### temporary-file-exists
cp $IMAGES/Writer.jpg a.jpg; echo x > a.jpg_exiftool_tmp; exiftool -artist=x a.jpg; echo $?; ls

### write-minor-errors
cp $IMAGES/Writer.jpg a.jpg; exiftool -xmp:nosuch=1 -m a.jpg; echo $?
exiftool -exif:usercomment='a long comment' -m a.jpg; echo $?

### write-args-order
cp $IMAGES/Writer.jpg a.jpg; exiftool a.jpg -artist=x -q; echo $?; exiftool -s -artist a.jpg

### write-tag-forms
cp $IMAGES/Writer.jpg a.jpg
exiftool -q -overwrite_original '-EXIF:IFD0:Artist=a' '-1XMP-dc:Title=b' '-xmp-dc:description-fr=c' '-xmp:Creator[1]=x' a.jpg; echo $?
exiftool -a -G1 -s -exif:all -xmp:all a.jpg
exiftool -q -overwrite_original '-xmp:*=' a.jpg; echo $?
exiftool '-*title*=x' a.jpg; echo $?; exiftool -a -G1 -s '-*title*' a.jpg

### write-structures
cp $IMAGES/Writer.jpg a.jpg
exiftool -q -overwrite_original '-xmp:hierarchicalkeywords={keyword=a,children=[{keyword=b}]}' a.jpg; echo $?
exiftool -struct -s -xmp-mwg-kw:all a.jpg; exiftool -s -xmp-mwg-kw:all a.jpg

### write-user-param
cp $IMAGES/Writer.jpg a.jpg; exiftool -userparam who=me '-artist<$who' a.jpg; echo $?; exiftool -s -artist a.jpg

### ignored-options
cp $IMAGES/Writer.jpg a.jpg; exiftool -j -artist=x a.jpg; echo $?
exiftool -csv -artist=x a.jpg; echo $?

### execute-write-read
cp $IMAGES/Writer.jpg a.jpg; exiftool -artist=x a.jpg -execute -s -artist a.jpg -execute -artist= a.jpg -execute -f -s -artist a.jpg; echo $?

### out-types
for o in x.insv x.mp4 x.arq x.avi x.wav x.zip x.exe x.3fr x.pdf x.nosuch x.xmp; do
  exiftool -o $o -make=x $IMAGES/Canon.jpg; echo "$o $?"; done; ls

### write-output-empty
cp $IMAGES/Canon.jpg a.jpg
for o in '' 0; do
  exiftool -o "$o" a.jpg | head -3; exiftool -o "$o" -artist=x a.jpg; echo $?
  exiftool -o "$o" -artist=y -overwrite_original_in_place a.jpg; echo $?; ls; exiftool -s -artist a.jpg
done

### write-output-of-all-types
# (all files are read if the type of the output can be created)
mkdir d; for i in Canon.jpg AAC.aac PDF.pdf HTML.html PNG.png; do cp $IMAGES/$i d; done
for o in 'x/%f.xmp' 'm/%f.mie' 'e/%f.%e -artist=x' 'p/%f.png -artist=x'; do exiftool -o $o d; echo $?; done
exiftool -r -fileorder directory -fileorder filename -G1 -s -filename -artist -make -title x m e p

### csv-import-other-name
# (because of a mistake in the script, a file with this name gets the tags of another one)
cp $IMAGES/Writer.jpg lc; cp $IMAGES/Writer.jpg LC2; printf 'SourceFile,Artist\nb.jpg,me\n' > x.csv
exiftool -csv=x.csv -overwrite_original lc LC2; echo $?; exiftool -s -artist lc LC2

### wildcards-and-groups
# (some conversions use a group of the last match if the value doesn't fit)
exiftool -v3 -o a.jpg '-*rReduction=' $IMAGES/Writer.jpg
exiftool -v3 -o b.jpg '-Flicker?eduction^=' $IMAGES/Writer.jpg
exiftool -v3 -o c.jpg -FlickerReduction= '-FujiFilm:*rReduction=' $IMAGES/Writer.jpg

### csv-import-exclude-wildcards
# (wildcards in a name without a group also match the groups of the column)
printf 'SourceFile,EXIF:Artist,XMP:Title,XMP-dc:Creator,Comment\na.jpg,artist,title,creator,comment\n' >x.csv
for i in '--e*' '--xmp?title' '--*:*' '--x*r' '--*m*' '--XMP:t*' '--all:c*' '--exif:all' '--all'; do
  exiftool -q -csv=x.csv "$i" -o out.jpg -srcfile $IMAGES/Writer.jpg a.jpg
  echo "$i $?"
  [ -f out.jpg ] && exiftool -G1 -s -artist -title -creator -comment out.jpg && mv out.jpg "x$i.jpg"
done

### write-without-duplicates
cp $IMAGES/XMP.jpg a.jpg
exiftool -api nodups -xmp:subject=a -xmp:subject=b -xmp:subject=a -iptc:keywords=x -iptc:keywords=x -v2 a.jpg
exiftool -a -G1 -subject -keywords a.jpg
exiftool -api NODUPS=1 -tagsfromfile @ -all:all $IMAGES/IPTC.jpg -o b.jpg
exiftool -a -G1 -s --system:all b.jpg

### write-related-tags-messages
e() { exiftool -v2 "$@" -o out.xmp | grep 'Writing Composite'; rm -f out.xmp; }
e $IMAGES/GPS.jpg
e -tagsfromfile $IMAGES/Canon.jpg -all
e '-SubSecDateTimeOriginal=2020:01:02 03:04:05.6-07:00' '-GPSPosition=1 2' -Composite:GPSLatitude=1
e -use MWG -MWG:Creator=c -MWG:Keywords=k '-MWG:CreateDate=2020:01:02 03:04:05' -MWG:Location=l

### write-name-of-missing-directory
# (the directory is created for the new name, and is then moved into itself)
e() { exiftool "$@"; echo $?; ls -R; }
e -filename=new.jpg nodir/
e -v2 '-filename=%f%-c_n.%e' nodir2/
e -directory=other nodir3/

### write-other-type-messages
e() { exiftool "$@"; echo $?; ls; }
e -o new.jpg $IMAGES/MIE.mie $IMAGES/PDF.pdf $IMAGES/PNG.png
e -o new.png -q -q $IMAGES/MIE.mie $IMAGES/PDF.pdf
e -o new.jpg -title=x

### write-make-not-changed
# (the maker notes can be rewritten only if the make is known, also if a new value isn't used)
for i in Canon.jpg Nikon.jpg Olympus.jpg Pentax.jpg Sony.jpg Panasonic.jpg Casio2.jpg FujiFilm.jpg Minolta.jpg Ricoh.jpg CanonRaw.cr2 Nikon.nef; do
  exiftool -q -make-=Foo -model-=Foo -artist=me -v3 -o "x$i" $IMAGES/$i | grep -v '^ *|'
  exiftool -q -wm c -make=Foo -model=Foo -artist=me -o "y$i" $IMAGES/$i
  exiftool -a -u -G1 -s --system:all "x$i" "y$i"
done

### write-standard-input-preserve-time
exiftool -filename=b.jpg -P - < $IMAGES/Canon.jpg | wc -c
exiftool -make-=foo -P - < $IMAGES/Canon.jpg | wc -c
exiftool -make-=foo -P - < $IMAGES/Canon.jpg > a.jpg
exiftool -make=foo -P - < $IMAGES/Canon.jpg | wc -c

### write-to-standard-output-preserve-time
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/XMP.xmp a.xmp
for o in "-P -o -" "-P -Artist=x -o -" "-P -Artist=x -o - -v2" "-P -q -Artist=x -o -"; do
  for f in a.jpg a.xmp; do echo "== $o $f"; exiftool $o $f < a.jpg 2> err | cksum; cat err; done
done
touch -t 200102030405 a.xmp; exiftool -P -Artist=x -o - a.jpg < a.xmp > b.jpg; exiftool -s -FileModifyDate a.xmp

### write-locked-file
# (the temporary file is erased if the original can't be renamed)
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg
chflags uchg a.jpg 2>/dev/null || chattr +i a.jpg 2>/dev/null
exiftool -comment=x a.jpg; echo "status $?"; ls
exiftool -comment=x a.jpg b.jpg -execute -v0 -comment=y a.jpg a.jpg; echo "status $?"; ls
exiftool -overwrite_original -comment=x a.jpg; echo "status $?"; ls
exiftool -overwrite_original_in_place -comment=x a.jpg; echo "status $?"; ls
exiftool -filename=c.jpg a.jpg; echo "status $?"; ls
chflags nouchg a.jpg 2>/dev/null || chattr -i a.jpg 2>/dev/null

### write-to-standard-output-order
# (what was printed before is written first)
exiftool -comment=x -o - $IMAGES/Canon.jpg missing.jpg > a.txt 2>&1
exiftool -echo one -tagsFromFile %d%f.none - $IMAGES/Canon.jpg - < $IMAGES/Writer.jpg > b.txt 2>&1
for i in ?.txt; do echo "--- $i"; grep -a -b -o '^Error: File not found\|Warning: Error opening file\|one\|Canon PowerShot' $i; done
exiftool -all= -o - $IMAGES/XMP.xmp; echo "status $?"
exiftool -echo one -all= -o - $IMAGES/XMP.xmp > c.txt; echo "status $?"; cat c.txt

### write-flash-that-is-no-number
# (only the first of the related tags fails: Perl warns once about the value)
cp $IMAGES/Writer.jpg a.jpg
exiftool -n -flash=fired a.jpg; exiftool -flash -a -G1 -s a.jpg; exiftool -xmp:all -G1 -s a.jpg
exiftool -v3 -flash#=x -o b.xmp | grep -v '^Setting'; exiftool -xmp:all -G1 -s b.xmp

### write-full-disk
# (a limit for the size of files acts like a disk without space)
trap '' XFSZ
for f in Writer.jpg PDF.pdf PNG.png QuickTime.mov GIF.gif XMP.xmp DNG.dng MIE.mie CanonRaw.crw; do cp $IMAGES/$f a_$f; done
big=$(printf '%06000d' 7)
for l in 1 4 8 64; do
  for o in "-overwrite_original" "-overwrite_original_in_place" "-o new_%f_$l.%e" "-o out/"; do
    echo "== $l $o"; (ulimit -f $l; exiftool -XMP:Title=$big $o a_*.* 2>&1; echo $?) | cat; ls
  done
  (ulimit -f $l; exiftool -XMP:Title=$big -o new_$l.xmp 2>&1; exiftool -XMP:Title=$big -o new_$l.mie 2>&1; exiftool -Comment=$big -o new_$l.exv 2>&1) | cat; ls new_$l.*
  (ulimit -f $l; exiftool -a -G1 -s --System:all -w ${l}_%f.txt a_*.jpg a_*.png 2>&1; exiftool -j --System:all -w ${l}_%f.json a_*.jpg 2>&1) | cat
done
