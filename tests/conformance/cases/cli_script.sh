# SPDX-License-Identifier: GPL-3.0-or-later
# Parts of the script that the other cases don't reach: unusual combinations of options, and errors.

### exclude-copied-tags
# (-x belongs to the last -tagsFromFile, -csv or -json)
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/ExifTool.jpg b.jpg
printf 'SourceFile,Artist,Make\na.jpg,me,you\n' > x.csv
printf 'SourceFile,Artist,XMP:Make,Make\n*,me,z,you\n' > y.csv
exiftool -csv=x.csv -x make a.jpg; exiftool -G1 -a -s -artist -make a.jpg
exiftool -csv=y.csv -x xmp:all -x EXIF:Artist a.jpg; exiftool -G1 -a -s -artist -make a.jpg
exiftool -tagsfromfile b.jpg -x make -exif:all a.jpg; exiftool -G1 -a -s -exif:all a.jpg
exiftool -tagsfromfile b.jpg -all:all -x exif:make -x ifd1:all -x '*:model' a.jpg; exiftool -G1 -a -s -all:all -x file:all a.jpg

### several-source-files
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/ExifTool.jpg b.jpg
exiftool -tagsfromfile b.jpg '-make>mwg:creator' '-model>filename' a.jpg; ls; exiftool -G1 -s -a -creator -artist -by-line *
cp $IMAGES/Canon.jpg a.jpg
exiftool -tagsfromfile b.jpg '-datetimeoriginal>geotime' -geotag=x a.jpg; echo $?
exiftool -tagsfromfile none.jpg -make a.jpg; echo $?
exiftool -tagsfromfile b.jpg -make -tagsfromfile none.jpg -model a.jpg -execute -make a.jpg; echo $?
exiftool -tagsfromfile b.jpg -make -tagsfromfile b.jpg -model a.jpg; exiftool -G1 -make -model a.jpg

### verbose-output-to-files
cp $IMAGES/Canon.jpg a.jpg; mkdir dir; cp $IMAGES/Writer.jpg dir/w.jpg; cp $IMAGES/XMP.xmp d.xmp; echo garbage > bad.jpg; : > empty.jpg
exiftool -v3 -artist=x -w txt a.jpg dir; echo $?
exiftool -v -artist=x -w+ txt a.jpg a.jpg none.jpg; echo $?
exiftool -v -exifversion=x -w _out.txt a.jpg d.xmp; echo $?
exiftool -v -artist=x -w txt2 bad.jpg a.jpg; echo $?
exiftool -v -w txt3 none.jpg; echo $?
exiftool -v -w %f.txt4 empty.jpg -execute -v -w! txt4 empty.jpg -execute -v -w+ txt4 empty.jpg; echo $?; ls

### access-denied
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/ExifTool.jpg b.jpg; mkdir ro; chmod 000 b.jpg; [ -r b.jpg ] && exit # (root may read everything)
exiftool -v0 -make -w txt b.jpg a.jpg -efile e.txt; echo $?
exiftool -artist=x b.jpg a.jpg -efile2 e2.txt -execute -testname=z b.jpg; echo $?
chmod 644 b.jpg; cp a.jpg ro; chmod 555 ro
exiftool -w ro/%f.txt a.jpg b.jpg -make; exiftool -w+ ro/%f.txt -make a.jpg; exiftool -W ro/%t.txt -make a.jpg
exiftool -o ro/ b.jpg; exiftool -o ro/x.jpg -artist=x a.jpg; exiftool -textout ro -make a.jpg; exiftool -make -w ro%0f a.jpg
exiftool -artist=x ro/a.jpg; exiftool -overwrite_original -artist=x ro/a.jpg; exiftool -overwrite_original_in_place -artist=x ro/a.jpg
exiftool -filename=q.jpg ro/a.jpg; exiftool '-filename<ro%f.%e' ro/a.jpg; exiftool -restore_original ro; exiftool -delete_original! ro
chmod 755 ro; ls . ro
exiftool -artist=y b.jpg; chmod 555 .; exiftool -restore_original b.jpg; exiftool -delete_original! b.jpg
exiftool -artist=z -overwrite_original_in_place b.jpg; chmod 755 .; ls

### file-names-for-writing
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/ExifTool.jpg b.jpg; mkdir dir; cp $IMAGES/Writer.jpg dir/w.jpg
exiftool -filename= a.jpg; exiftool '-filename<none' -artist=x a.jpg; exiftool '-filename<artist' a.jpg; ls
exiftool -testname=x -filename=y b.jpg; exiftool -testname=x -o y b.jpg; exiftool -testname=x -directory=z b.jpg; ls
exiftool -o out/ -filename=n%f.%e a.jpg b.jpg; exiftool -o out2/%f_x.%e -directory=d2 -filename=q%f.%e b.jpg
exiftool -o out3/ '-filename<%f_$model.%e' b.jpg; find . -type f | sort
exiftool -artist=x dir2; exiftool -v -artist=x -filemodifydate='2020:01:01 00:00:00' dir; exiftool -d %Y -filemodifydate dir
exiftool -filemodifydate= -o new.xmp; exiftool -filename=x -o new.xmp; exiftool -filename=x new.xmp; exiftool -testname=x new.xmp
exiftool -P new.xmp -filemodifydate=2020:01:01; exiftool -artist=x -r -if 0 -v0 .; ls

### rename-many
# (the numbers of names that are in use are skipped)
mkdir d; for i in 0 1 2 3 4 5 6 7 8 9; do cp $IMAGES/Canon.jpg d/$i.jpg; done; ln -s 3.jpg d/link.jpg; ln d/4.jpg d/hard.jpg
exiftool '-filename<${model;tr/ /_/}%-c.%e' d; ls d
exiftool '-filename<${model;tr/ /_/}%-c.%e' d; ls d
exiftool '-filename<%-.2nc_$iso.%e' d; ls d
exiftool '-testname<x%-c.%e' d; exiftool '-filename<%f%-c.%e' d; ls d

### keep-times
cp $IMAGES/Canon.jpg a.jpg; touch -t 201901020304.05 a.jpg
exiftool -P -artist=x -filemodifydate='2020:01:01 00:00:00' a.jpg; exiftool -filemodifydate a.jpg
exiftool -P -overwrite_original_in_place -artist=y a.jpg; exiftool -filemodifydate a.jpg
exiftool -P -overwrite_original -artist=z a.jpg; exiftool -filemodifydate a.jpg

### binary-values-in-json-and-xml
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg n.jpg; cp $IMAGES/XMP.xmp d.xmp
exiftool -j -b -thumbnailimage -exif:all a.jpg n.jpg; exiftool -j -b -canon:all -requestall=3 a.jpg; exiftool -X -b -exif:all a.jpg
printf 'a\001\377b' > c.txt; exiftool '-comment<=c.txt' a.jpg
for o in -csv '-csv -L' '-csv -b' -X '-X -b' '-X -L' -php '-php -b' -j '-j -b' '-j -L -b' -ec -E -T '-csv -charset utf8' '-csv -charset latin2' \
    '-csv -charset exiftool=latin'; do echo "== $o"; exiftool $o -comment a.jpg; done
exiftool -H -id -j d.xmp -xmp:all; exiftool -H -j -struct -xmp:all d.xmp; exiftool -php -H -struct -xmp:all d.xmp

### list-items-and-groups-in-tables
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/ExifTool.jpg b.jpg; cp $IMAGES/XMP.jpg c.jpg; cp $IMAGES/XMP.xmp d.xmp
for i in 0 1 -1 9; do for o in -b -j -X -T; do exiftool -listitem $i $o -subject -keywords c.jpg b.jpg d.xmp; done; done
exiftool -j -G4 -a -f -nosuch -make a.jpg; exiftool -j -g4 -f -nosuch -make a.jpg; exiftool -X -G4 -f -nosuch -make a.jpg
exiftool -csv -G4 -f -nosuch -make a.jpg; exiftool -j -G1:4 -a -f -nosuch -exif:all a.jpg
exiftool -csv -G -f -nosuch -artist -subject a.jpg c.jpg b.jpg; exiftool -csv -G1 -f -artist a.jpg none.jpg c.jpg b.jpg
exiftool -csv -G -artist c.jpg d.xmp b.jpg -f; exiftool -csv -f -G5 -title -creator a.jpg c.jpg

### convert-with-excluded-tags
cp $IMAGES/XMP.jpg c.jpg; cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/CanonVRD.vrd v.vrd
exiftool -o %f.xmp -x xmp-dc:all c.jpg; exiftool -o %f_2.xmp -x title -x creator -tagsfromfile @ -exif:all c.jpg
exiftool -o x.exif a.jpg -x make; exiftool -o y.icc c.jpg; exiftool -o z.vrd v.vrd; exiftool -o q.mie -x model a.jpg; ls
for f in c.xmp c_2.xmp x.exif q.mie; do [ -f $f ] && exiftool -G1 -s $f -x file:all; done

### names-in-other-case
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/ExifTool.jpg b.jpg
printf 'SourceFile,Artist\nA.JPG,me\nb.jpg,you\n' > x.csv; exiftool -csv=x.csv a.jpg b.jpg; exiftool -artist -T a.jpg b.jpg
printf '[{"SourceFile":"A.jpg","Artist":"me"},{"SourceFile":"*","Artist":"all"}]' > x.json
exiftool -j=x.json a.jpg b.jpg; exiftool -artist -T a.jpg b.jpg

### names-that-are-examples
mkdir dir; cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/ExifTool.jpg dir
exiftool -make DIR FILE; exiftool -make FILE; exiftool -artist=x DIR; exiftool -make DIR.jpg
exiftool 'none*.jpg'; exiftool -artist=x 'none*.jpg'; exiftool '*.jpg' -T -filename; exiftool 'a?*' -T -filename
exiftool ./ -T -filename; exiftool dir/ -T -filename -directory; exiftool -charset filename=utf8 -make $(printf 'a\351b.jpg')
exiftool -make $(printf 'a\351b.jpg'); exiftool -make $(printf 'a\303\251b.jpg'); exiftool -charset filename= $(printf 'a\351b.jpg')

### common-arguments-and-order
mkdir dir; cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/ExifTool.jpg dir/b.jpg; cp $IMAGES/Nikon.jpg dir/n.jpg
exiftool -common_args -j -execute -make a.jpg -common_args -make -common_args -model
exiftool -make a.jpg -execute -model a.jpg -common_args -execute -s
exiftool -sort -r . -T -filename -fileorder -filename -fileorder iso -fileorder filesize#; exiftool -fileorder nosuch -T -filename . -r
exiftool -fileorder -exposuretime -T -filename -exposuretime . -r
exiftool -progress: -T -filename .; exiftool -progress2:%f -T -filename . -r; exiftool -progress -if 0 .; exiftool -progress -artist=x . -r

### originals
mkdir dir; cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/ExifTool.jpg b.jpg; cp $IMAGES/Writer.jpg dir
exiftool -delete_original a.jpg; echo y | exiftool -delete_original a.jpg; exiftool -artist=x a.jpg b.jpg
echo y | exiftool -delete_original a.jpg b.jpg; echo n | exiftool -delete_original .; exiftool -delete_original! -r .; ls
exiftool -artist=x a.jpg; exiftool -restore_original a.jpg b.jpg; exiftool -restore_original .; exiftool -r -restore_original . -v
exiftool -overwrite_original -artist=x -r dir; exiftool -restore_original dir; ls

### structures-by-name
# (the old way to define structures, and tags that ExifTool has already)
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/XMP.jpg c.jpg
cat > x.config <<'END'
%Image::ExifTool::UserDefined::xmpStruct = (
    MyStruct => { NAMESPACE => { 'my' => 'http://ns.my/1.0/' }, TYPE => 'my:Type', one => {}, two => { List => 'Bag' }, three => { Struct => 'Other' } },
    Other => { NAMESPACE => { 'my' => 'http://ns.my/1.0/' }, x => { Writable => 'integer' }, y => {} },
);
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::XMP::Main' => {
        my => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::my' } },
    },
    'Image::ExifTool::Exif::Main' => {
        0x10f => { Name => 'Make', Writable => 'string', WriteGroup => 'IFD0' },
        0xd000 => { Name => 'MyExif', Writable => 'int16u', WriteGroup => 'IFD0' },
        0xd001 => { Name => 'Make', Writable => 'string', WriteGroup => 'IFD0' },
        0xd002 => [ { Condition => '$$self{Make} =~ /Canon/', Name => 'MyA', Writable => 'string', WriteGroup => 'ExifIFD' },
                    { Name => 'MyB', Writable => 'string', WriteGroup => 'ExifIFD' } ],
    },
    'Image::ExifTool::XMP::dc' => { title => { Name => 'Title', Writable => 'lang-alt' }, mine => { Name => 'Subject' } },
);
%Image::ExifTool::UserDefined::my = (
    GROUPS => { 0 => 'XMP', 1 => 'XMP-my', 2 => 'Image' }, NAMESPACE => { 'my' => 'http://ns.my/1.0/' }, WRITABLE => 'string',
    Thing => { Struct => 'MyStruct' },
    Things => { Struct => 'MyStruct', List => 'Seq' },
    Bad => { Struct => 'NoStruct' },
    Old => { SubDirectory => { }, Struct => 'MyStruct' },
    Plain => { },
);
1;
END
exiftool -config x.config -thing='{one=1,two=[a,b],three={x=5,y=z}}' -things='[{one=1},{two=q}]' -old='{one=o}' -bad=x -plain=y a.jpg
exiftool -config x.config -G1 -s -xmp:all a.jpg; exiftool -config x.config -struct -j -xmp:all a.jpg; exiftool -G1 -s -xmp:all a.jpg
exiftool -config x.config -thingone=1 -thingthreex=6 -thingsTwo=a -thingstwo=b -oldone=t a.jpg
exiftool -config x.config -G1 -s -xmp:all a.jpg; exiftool -config x.config -thingthreex=abc a.jpg
exiftool -config x.config -make=me -myexif=5 -mya=a -myb=b a.jpg; exiftool -config x.config -G1 -a -s -exif:all a.jpg
exiftool -a -u -G1 -H -s -exif:all a.jpg | grep 0xd00
exiftool -config x.config -subject=q -title=t -title-de=u c.jpg; exiftool -config x.config -G1 -a -s -xmp:all c.jpg
exiftool -config x.config -list -xmp-my:all; exiftool -config x.config -listx -xmp-my:all; exiftool -config x.config -listx -userdefined:all
exiftool -config x.config -listw -exif:all | grep -i my; exiftool -config x.config -listx -exif:all | grep -i 'my\|53249'

### html-dump-levels
# (the level limits the size of the blocks: 1 kB, 16 kB, 256 MB)
for f in Canon.jpg Nikon.jpg CanonRaw.cr2 DNG.dng Panasonic.rw2 MIE.mie; do
    for n in 0 1 1.5 2 3 x; do echo "== $f $n"; exiftool -api htmldump=$n -u $IMAGES/$f | grep -v 'HTML Dump\|File.*Date' | cksum; done
done
exiftool -htmldump0x1000000 $IMAGES/Canon.jpg | grep -v 'HTML Dump' | cksum; exiftool -htmldump100 $IMAGES/Canon.jpg | grep -v 'HTML Dump' | cksum
exiftool -htmldump-5 $IMAGES/Canon.jpg | head -5

### csv-with-other-formats
# (the columns are sorted if the values are written as XML or HTML, too)
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/XMP.jpg c.jpg
for o in -X '-X -G4' '-X -l' '-X -f -nosuch' '-X -b' '-X -struct' '-X -h' -h -j -php '-j -X' '-T -X' -T -args -t '-X -t' -htmldump; do
    echo "== $o"; exiftool -csv $o -make -iso -artist -title a.jpg c.jpg | grep -v '^<title>\|HTML Dump'
done
exiftool -X -csv -w txt -make -iso a.jpg c.jpg; exiftool -csv -X -execute -csv -make -iso a.jpg -execute -X -csv -iso -make a.jpg -common_args -s
