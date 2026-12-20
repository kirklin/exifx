# Functions of Writer.pl: dates in other formats, functions for expressions, renaming and linking files,
# and directories that can't be deleted or don't fit.

### dates-in-other-formats
try() { echo "== $*"; exiftool "$@" -o new.jpg $IMAGES/Writer.jpg; exiftool -s -time:all -x System:all new.jpg; rm -f new.jpg; }
for v in '24.12.2023' '24.12.2023 10:11:12' '2023-12-24 10:11:12.5' '2023-12-24 10:11:12.5+0200' '2023-12-24 10:11:12+02:00' 'Dec 24 2023' '1703412672' '1703412672.25' '-5' 'x' '' '24.12' '12'; do
  for f in '%d.%m.%Y' '%d.%m.%Y %H:%M:%S' '%Y-%m-%d %H:%M:%S%f' '%Y-%m-%d %H:%M:%S%f%z' '%Y-%m-%d %H:%M:%S%:z' '%b %d %Y' '%s' '%s%f' '%Y' '%d.%m' '%H' '%%'; do try -d "$f" -exif:createdate="$v" -xmp:modifydate="$v" -xmp:datetimeoriginal="$v"; done
done
for v in 24.12.2023 '2023 12' x 12; do for f in %d.%m.%Y '%Y %m' %d %Y; do try -api StrictDate -d "$f" -exif:createdate="$v" -iptc:datecreated="$v" -xmp:date="$v"; done; done

### dates-in-expressions
cp $IMAGES/Canon.jpg a.jpg
for s in '' '1' '-0:1:0 0' 'CreateDate+1' 'ModifyDate-0:0:1 0'; do
  exiftool -globaltimeshift "$s" -p '${createdate;DateFmt("%Y/%m/%d %H:%M")} ${modifydate;DateFmt("%s")} $createdate ${make;DateFmt("%Y")} ${iso;DateFmt("%j")}' a.jpg
  exiftool -globaltimeshift "$s" -d %d.%m.%y -p '${createdate#;DateFmt("%Y/%m/%d %H:%M")} ${createdate;DateFmt("%Y")} ${modifydate#;DateFmt("%H%f")}' a.jpg $IMAGES/XMP.jpg
  exiftool -globaltimeshift "$s" '-xmp:title<${createdate;DateFmt("%Y")} ${modifydate;$_ = $self->ConvertDateTime($_)}' -o b.jpg a.jpg; exiftool -s -title b.jpg; rm -f b.jpg
done

### functions-for-expressions
exiftool -b -p '${ThumbnailImage;SetTags("make","exif:model","xmp:title<iso")}' $IMAGES/Canon.jpg > a.jpg; exiftool -a -G1 -s -exif:all -xmp:all a.jpg; exiftool -p '${make;SetTags("model")}' $IMAGES/Canon.jpg
exiftool -p '${ThumbnailImage;SetTags("nosuchtag")}' $IMAGES/Canon.jpg | cksum; exiftool -p '${ThumbnailImage;$_ = SetTags("all:all")}' $IMAGES/Canon.jpg
exiftool -api listsep=, -p '${subject;NoDups} ${subject;NoDups(1)} ${keywords;NoDups}' $IMAGES/XMP.jpg $IMAGES/ExifTool.jpg; exiftool -p '${make;$_ = "a, b, a";NoDups} ${make;$_ = "a, b";NoDups(1)} ${make;$_="a";NoDups(1);$_ //= "undef"}' $IMAGES/Canon.jpg
exiftool -p '${make;$_ = join " ", map { my $w = Image::ExifTool::IsWritable($_); defined $w ? $w : "undef" } qw(Make make FileType nosuchtag XMP:Title Aperture ProfileCopyright Subject WhiteBalance ImageSize PNG:Title Now FileName Geotag Track1)}' $IMAGES/Canon.jpg

### all-tags-in-expressions
# (addresses of objects are random)
expr() { exiftool "$@" | sed 's/(0x[0-9a-f]*)/(0x)/g'; }
for e in '$all:all' '$*:make' '$all:make' '${all:*date*}' '$exif:all' '$all' '${all}' '$nosuch:all' '$exif:all:make' '${all:exif:make}' '${exif:all:*resolution}' '$exif:*' '${exif:*:make#}' '${*:iso;s/1/one/g}' '${@all:iso}' '${all:iso@;$_ .= "x"}' '${xmp:all:subject}' '$ifd1:xresolution $exif:xresolution' '$self' \
  '$self{Make}' '$file1:make' '$file1:self{Make}' '$file1:all:make' '${file1:all}' '$file2:make' '$myparam' '$MYPARAM' '$exif:myparam' '${make:ID-271}' '$ID-271:make' '$7ID-271:make' '$0exif:1ifd0:make' '${XResolution (1)}'; do
  echo "== $e"; expr -m -file1 $IMAGES/Nikon.jpg -userparam myparam=x -p "$e" $IMAGES/Canon.jpg $IMAGES/XMP.jpg; expr -file1 $IMAGES/Nikon.jpg -a -u -p "$e" $IMAGES/Canon.jpg; exiftool -m -if "defined($e)" -p '$filename' $IMAGES/Canon.jpg
done
for e in '$make $doc1:make' '$gpslatitude' '$doc2:sampletime $main:make' '${doc1:all}' '$sampletime $all:sampletime' '${doc1-1:all:sampletime}' '$samplETIME'; do
  echo "== $e"; expr -ee -m -p "$e" $IMAGES/QuickTime.mov $IMAGES/M2TS.mts $IMAGES/GoPro.jpg $IMAGES/ExifTool.jpg; expr -ee3 -a -m -p "$e" $IMAGES/QuickTime.mov $IMAGES/Garmin.fit
done

### renaming-and-linking
cp $IMAGES/Writer.jpg a.jpg; cp a.jpg b.jpg; mkdir dir
exiftool -filename=A.JPG a.jpg; ls; exiftool -filename=a.jpg A.JPG; ls; exiftool -artist=me -filename=a.JPG a.jpg; ls; exiftool -filename=b.jpg a.jpg; exiftool -filename=B.JPG a.jpg; ls
exiftool -filename=b.jpg/c.jpg a.jpg; exiftool -directory=b.jpg a.jpg; exiftool -filename=new/dir/%f.%e a.jpg; ls -R; exiftool -filename=/nosuchdir/x.jpg new; exiftool -filename= a.jpg; exiftool -filename=dir b.jpg; exiftool -filename=dir/ b.jpg; ls -R
exiftool -testname=c.jpg b.jpg; exiftool -testname=dir/%f_%c.%e dir/* b.jpg; exiftool -hardlink=l.jpg b.jpg dir/*; exiftool -hardlink=l.jpg dir/*; exiftool -hardlink=links/l%-c.jpg . -r; ls -R; exiftool -s -filehardlinks l.jpg links
exiftool -symlink=s.jpg l.jpg; exiftool -symlink=s.jpg l.jpg; exiftool -symlink=links/s.jpg l.jpg; exiftool -symlink=b.jpg/s.jpg l.jpg; exiftool -hardlink=b.jpg/s.jpg l.jpg; for i in s.jpg links/*; do test -L $i && echo "$i is a link"; test -e $i && echo "$i exists"; done
exiftool -artist=x -hardlink=h.jpg -symlink=t.jpg -testname=u.jpg l.jpg; exiftool -s -artist h.jpg l.jpg; exiftool -o v.jpg -hardlink=w.jpg l.jpg; ls; exiftool -hardlink= -symlink= l.jpg; exiftool -filename=v.jpg -overwrite_original l.jpg; exiftool -o x.jpg -filename=y.jpg l.jpg; ls
mkdir ro; cp l.jpg ro; chmod 555 ro; exiftool -filename=ro/z.jpg l.jpg; exiftool -hardlink=ro/z.jpg l.jpg; exiftool -symlink=ro/z.jpg l.jpg; exiftool -artist=y ro/l.jpg; exiftool -filename=q.jpg ro/l.jpg; ls ro; ls; chmod 755 ro

### directories-of-raw-files-1
for f in Nikon.nef CanonRaw.cr2 CanonRaw.crw; do
  test -e $IMAGES/$f || continue; echo "== $f"
  for t in -makernotes:all= -makernotes= -exif:all= -exififd:all= -ifd0:all= -all= -ifd1:all= -makernotes=x '-tagsfromfile $IMAGES/Canon.jpg -makernotes' -xmp:all= -gps:all= -preview:all= -previewimage= -thumbnailimage= -jpgfromraw= -jpgfromraw=x; do
    echo "-- $t"; eval exiftool -v2 $t -o new.${f##*.} $IMAGES/$f | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)' | tail -30; exiftool -a -G1 -s -x System:all new.${f##*.} | cksum; rm -f new.${f##*.}
  done
done

### directories-of-raw-files-2
for f in CanonRaw.cr3 Sony.arw DNG.dng; do
  test -e $IMAGES/$f || continue; echo "== $f"
  for t in -makernotes:all= -makernotes= -exif:all= -exififd:all= -ifd0:all= -all= -ifd1:all= -makernotes=x '-tagsfromfile $IMAGES/Canon.jpg -makernotes' -xmp:all= -gps:all= -preview:all= -previewimage= -thumbnailimage= -jpgfromraw= -jpgfromraw=x; do
    echo "-- $t"; eval exiftool -v2 $t -o new.${f##*.} $IMAGES/$f | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)' | tail -30; exiftool -a -G1 -s -x System:all new.${f##*.} | cksum; rm -f new.${f##*.}
  done
done

### directories-of-raw-files-3
for f in Panasonic.rw2 PhaseOne.iiq Pentax.pef; do
  test -e $IMAGES/$f || continue; echo "== $f"
  for t in -makernotes:all= -makernotes= -exif:all= -exififd:all= -ifd0:all= -all= -ifd1:all= -makernotes=x '-tagsfromfile $IMAGES/Canon.jpg -makernotes' -xmp:all= -gps:all= -preview:all= -previewimage= -thumbnailimage= -jpgfromraw= -jpgfromraw=x; do
    echo "-- $t"; eval exiftool -v2 $t -o new.${f##*.} $IMAGES/$f | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)' | tail -30; exiftool -a -G1 -s -x System:all new.${f##*.} | cksum; rm -f new.${f##*.}
  done
done

### directories-of-raw-files-4
for f in Olympus.orf FujiFilm.raf Minolta.mrw; do
  test -e $IMAGES/$f || continue; echo "== $f"
  for t in -makernotes:all= -makernotes= -exif:all= -exififd:all= -ifd0:all= -all= -ifd1:all= -makernotes=x '-tagsfromfile $IMAGES/Canon.jpg -makernotes' -xmp:all= -gps:all= -preview:all= -previewimage= -thumbnailimage= -jpgfromraw= -jpgfromraw=x; do
    echo "-- $t"; eval exiftool -v2 $t -o new.${f##*.} $IMAGES/$f | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)' | tail -30; exiftool -a -G1 -s -x System:all new.${f##*.} | cksum; rm -f new.${f##*.}
  done
done

### directories-of-raw-files-5
for f in Sigma.x3f; do
  test -e $IMAGES/$f || continue; echo "== $f"
  for t in -makernotes:all= -makernotes= -exif:all= -exififd:all= -ifd0:all= -all= -ifd1:all= -makernotes=x '-tagsfromfile $IMAGES/Canon.jpg -makernotes' -xmp:all= -gps:all= -preview:all= -previewimage= -thumbnailimage= -jpgfromraw= -jpgfromraw=x; do
    echo "-- $t"; eval exiftool -v2 $t -o new.${f##*.} $IMAGES/$f | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)' | tail -30; exiftool -a -G1 -s -x System:all new.${f##*.} | cksum; rm -f new.${f##*.}
  done
done
