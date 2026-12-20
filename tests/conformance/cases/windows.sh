# The version for Windows. It runs on this system, but believes that this is Windows, and the modules
# for functions of Windows are replaced (see tools/testing/windows). So this compares everything that
# doesn't depend on the system itself: options in the name of the program, wildcards, backslashes in
# paths, line ends, names that aren't allowed, and messages.

### name
cp $IMAGES/Canon.jpg $IMAGES/Nikon.jpg .
w() { echo "== $*"; windows_exiftool "$@"; echo $?; }
w exiftool.exe -ver
w 'exiftool(-ver).exe'
w 'exiftool(-a -s -Make).exe' Canon.jpg
w 'exiftool(-a -s -Make).EXE' Canon.jpg
w 'exiftool(-s3 -make).pl' Canon.jpg
w 'exiftool(-s3 -make)' Canon.jpg
w 'exiftool (-s3 -make).exe' Canon.jpg
w 'exiftool(-s3 -make).exe.bat' -model Canon.jpg
w "exiftool(-p 'a  b \$Make' -q).exe" Canon.jpg
w "exiftool(-p 'a  b'c'\$Make' -q).exe" Canon.jpg
w "exiftool(-p 'a \"b' '-if' \$make).exe" Canon.jpg Nikon.jpg
w "exiftool(-s3 -make 'open).exe" Canon.jpg
w "exiftool(-s3)(-make).exe" -model Canon.jpg
w 'exiftool(-s3 -make) (2).exe' -model Canon.jpg
w 'exiftool().exe' -s3 -make Canon.jpg
w 'exiftool(  -s3   -make  ).exe' Canon.jpg
w 'exiftool(-make -execute -model -common_args -s3).exe' Canon.jpg
w 'exiftool(-comment=x -overwrite_original).exe' Canon.jpg; exiftool -comment Canon.jpg
w 'exiftool(-k -s3 -make).exe' Canon.jpg
w 'exiftool(-k).exe' -ver
echo | w 'exiftool(-k).exe' -ver
w 'exiftool(-@ args).exe'
w exiftool.exe -o x
w exiftool.exe -q -o x
w 'exiftool(-o x).exe' -execute -ver

### line-ends
cp $IMAGES/Canon.jpg $IMAGES/PNG.png $IMAGES/XMP.jpg .; mkdir a; cp Canon.jpg a/x.jpg
w() { echo "== $*"; windows_exiftool exiftool "$@"; echo $?; }
w -make -model Canon.jpg PNG.png
w -list -EXIF:All
w -listg1
w -X -make -artist Canon.jpg XMP.jpg
w -j -make -artist Canon.jpg XMP.jpg
w -php -make Canon.jpg
w -csv -make -model Canon.jpg XMP.jpg
w -args -make Canon.jpg
w -T -make -model Canon.jpg PNG.png
w -h -make Canon.jpg
w -L -make Canon.jpg
w -D -make Canon.jpg
w -v2 -System:all Canon.jpg | grep -v 'Date = ' | head -50
w -b -make Canon.jpg
w -b -make Canon.jpg -execute -s3 -make Canon.jpg -execute -b -make Canon.jpg
w -b -make -echo a -echo2 b -echo3 c -echo4 'd ${status}' Canon.jpg -execute -echo a -echo3 b -ver
w -s3 -make -echo a -echo2 b -echo3 c -echo4 'd ${status}' Canon.jpg nofile.jpg
w -p '$make
$model' Canon.jpg XMP.jpg
printf '#[HEAD]head\r\n#[BODY]$make\r\n$model\n#[TAIL]tail\n' > my.fmt
w -p my.fmt Canon.jpg XMP.jpg
w -o - -comment=y Canon.jpg | exiftool -s3 -comment -filetype -
printf 'one\r\ntwo\nthree\r\r\nfour\r' > text
w -overwrite_original '-comment<=text' Canon.jpg
w -comment Canon.jpg; w -b -comment Canon.jpg; w -X -comment Canon.jpg; w -X -l -comment Canon.jpg
w -X -s -comment Canon.jpg; w -j -comment Canon.jpg; w -csv -comment Canon.jpg; w -E -X -s -comment Canon.jpg
w -w txt -make Canon.jpg PNG.png
w -w %f_b.txt -b -make Canon.jpg
w -w %f_j.txt -j -b -make Canon.jpg
w -w+ txt -model Canon.jpg
w -W '%f_%t.%s' -make -model Canon.jpg
w -W '%f_%t_b.%s' -b -make -model Canon.jpg
w -htmldump -w html Canon.jpg
w -geotag nofile -comment=x Canon.jpg
printf -- '-s3\r\n-make\n-model\r\nCanon.jpg\n' > args; w -@ args
printf -- '-s3\n-make\nCanon.jpg\n-execute1\n-b\n-make\nCanon.jpg\n-execute\n-s3\n-model\nCanon.jpg\n-execute2\n-stay_open\n0\n' > args2; w -stay_open 1 -@ args2

### paths
mkdir -p a/b; cp $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/XMP.jpg .; cp $IMAGES/PNG.png a; cp Canon.jpg a/b/x.jpg
w() { echo "== $*"; windows_exiftool exiftool "$@"; echo $?; }
w -s3 -filename '*.jpg'
w -s3 -filename '*.JPG' '*o*' '?ikon.jpg'
w -s3 -directory -filename 'a\*' 'a/*' 'a/b/*.jpg' './*.jpg'
w -s3 -filename 'a*/*.jpg'
w -s3 -filename 'a\b*\x.jpg' Canon.jpg
w -s3 -filename '*.nothing'
w -s3 -filename '*.nothing' Canon.jpg
w -s3 -filename '*.nothing' -o x
w -s3 -filename '[CN]*.jpg' '*.jp[g]' '{Canon,Nikon}.jpg'
w -s3 -filename '\\?\C:\*.jpg' '//?/C:/*.jpg'
w -s3 -directory -filename 'a\PNG.png' 'a\b\x.jpg' 'a\b' 'a\' 'a\b/'
w -s3 -directory -filename 'a\nofile.jpg' 'nofile\x.jpg'
w -s3 -filepath 'a\..\Canon.jpg' '.\Canon.jpg' a/./PNG.png a//PNG.png
w -s3 -filename -r . -i 'a\b'
w -s3 -filename -r . -i b
w -s3 -filename -srcfile '%d%f.png' 'a\PNG.jpg'
w -o 'q\%f.jpg' -comment=y 'Canon.jpg'
w -o %d%f_x.%e -comment=y 'a\b\x.jpg'
w -o 'r\' -comment=y 'a\b\x.jpg'
w '-filename=q\y.jpg' Nikon.jpg
w '-filename=z/y.jpg' 'a\b\x.jpg'
w '-directory=v\w' XMP.jpg
w '-directory<v\${filetype}' Canon.jpg
w -w 'out\%f.txt' -make 'z\y.jpg'
w -w 'out\sub/%f.txt' -make 'z\y.jpg'
w -tagsfromfile '%d%f.jpg' -make -o 'c.jpg' 'z\y.jpg'
w -csv -directory 'z\y.jpg' q/Canon.jpg
printf 'SourceFile,Comment\nz\\y.jpg,one\nZ/Y.JPG,two\n./q/canon.jpg,three\n' > c.csv
w -csv=c.csv 'z\y.jpg' q/Canon.jpg; w -s3 -comment z/y.jpg q/Canon.jpg
w -geotag '*.jpg' q/Canon.jpg; w -geotag 'q*/*.jpg' q/Canon.jpg; w -geotag '*.none' q/Canon.jpg
find . -type f | sort

### names
cp $IMAGES/Canon.jpg .
w() { echo "== $*"; windows_exiftool exiftool "$@" Canon.jpg; echo $?; }
for n in a:b 'C:x:y' con CON.jpg nul lpt1.x com0 'x*' 'x<' 'x"y' 'x|y' 'y?' 'x.' 'x ' '//?/a?b' "$(printf 'a\001b')" ''; do
w "-filename=$n"; w "-testname=$n"
[ -f Canon.jpg ] || { ls | head; mv "$(ls | grep -v Canon | head -1)" Canon.jpg; }
done
w "-filename=$(printf 'a%.0s' 1 2 3 4 5 6 7 8)/aux.txt"
w '-filename=x. ' -m; ls; mv x* Canon.jpg
w '-directory=con'
w '-directory=a|b'
w '-filename<a:b'
w '-filename<${make}?.jpg'
w '-filename<$make:$model.jpg' -v
w -symlink=l.jpg
w -hardlink=l.jpg
w -hardlink=a:b.jpg
w -zoneidentifier=
w -zoneidentifier=x
w -zoneidentifier
w -xattrquarantine=
w -filecreatedate=x

### times
cp $IMAGES/Canon.jpg .; cp $IMAGES/XMP.jpg .
w() { echo "== $*"; windows_exiftool exiftool "$@"; echo $?; }
w -FileModifyDate='2020:01:01 10:00:00' Canon.jpg XMP.jpg
w -s -FileModifyDate -FileCreateDate -FileInodeChangeDate -api filter='s/:\d\d-/-/' -FileModifyDate Canon.jpg | grep -v Create
w -P -comment=x Canon.jpg; w -s3 -FileModifyDate Canon.jpg
w '-FileModifyDate<ExifIFD:DateTimeOriginal' Canon.jpg; w -s3 -FileModifyDate Canon.jpg
w '-FileModifyDate+=1' Canon.jpg; w -s3 -FileModifyDate Canon.jpg
w '-FileModifyDate=2020:01:01 10:00:00.5' XMP.jpg; w -s3 -FileModifyDate XMP.jpg
w -d %s -s3 -FileModifyDate XMP.jpg
w -s3 -api timezone=GMT -FileModifyDate XMP.jpg
w -d '%s' '-datetimeoriginal=-5' XMP.jpg
w -d '%s' '-xmp:createdate=-5 x' XMP.jpg
w -overwrite_original_in_place -comment=x XMP.jpg; w -s3 -comment XMP.jpg

### file-names
cp $IMAGES/Canon.jpg 'tést.jpg'; mkdir 'é'; cp $IMAGES/XMP.jpg 'é/ü.jpg'
w() { echo "== $*"; windows_exiftool exiftool "$@"; echo $?; }
w -s3 -filename 'tést.jpg'
w -s3 -filename -charset filename=utf8 'tést.jpg' '*.jpg'
w -s3 -filename -charset filename=latin "$(printf 't\351st.jpg')"
w -s3 -filename -charset filename=latin "$(printf 't\351*.jpg')"
w -s3 -filename "$(printf 't\351st.jpg')"
w -s3 -filename "$(printf 't\351*')"
w -s3 -filename -charset filename= "$(printf 't\351*')"
w -s3 -filename -charset filename=utf8 "$(printf 't\351*')"
w -s3 -filename -r .
w -s3 -filename -r "$(printf '\351')"
w -s3 -filename -r -charset filename=latin "$(printf '\351')"
w -s3 -filename -r -charset filename=utf8 é
w -s3 -filename -r -charset filename=utf8 "$(printf '\351')"
w -r -charset filename=latin -comment=x "$(printf '\351')"
w -charset filename=latin "-filename=$(printf '\344.jpg')" "$(printf 't\351st.jpg')"; ls
