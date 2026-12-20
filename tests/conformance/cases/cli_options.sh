# SPDX-License-Identifier: GPL-3.0-or-later
# Many combinations of options. Values that depend on the time or the machine are left out.

### options-groups-1
e() { exiftool --system:all "$@"; }
e -s1 $IMAGES/Canon.jpg
e -S -G0:1:2:3:4 $IMAGES/Canon.jpg $IMAGES/Writer.jpg
e -G5 -a $IMAGES/Canon.jpg
e -G6 -a -s $IMAGES/Canon.jpg
e -G7 -a -s $IMAGES/Canon.jpg
e -G8 -a -s $IMAGES/Canon.jpg

### options-groups-2
e() { exiftool --system:all "$@"; }
e -G9 -a -s $IMAGES/Canon.jpg
e -g0:1:2 -a -s $IMAGES/Canon.jpg
e -g5 -a $IMAGES/Canon.jpg
e -g6 $IMAGES/Canon.jpg
e -g7 $IMAGES/Canon.jpg
e -g1:5:6 -j $IMAGES/Canon.jpg

### options-long
e() { exiftool --system:all "$@"; }
e -l $IMAGES/Canon.jpg
e -l -s $IMAGES/Canon.jpg
e -l -G $IMAGES/Canon.jpg
e -l -g2 $IMAGES/Canon.jpg
e -l -D $IMAGES/Canon.jpg
e -l -H -G1 $IMAGES/Canon.jpg
e -l -t $IMAGES/Canon.jpg
e -l -T $IMAGES/Canon.jpg

### options-ids
e() { exiftool --system:all "$@"; }
e -D -a $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
e -H -a $IMAGES/Canon.jpg
e -H -t -G $IMAGES/Canon.jpg
e -D -s -s -G2 $IMAGES/Canon.jpg
e -D -S $IMAGES/Canon.jpg

### options-tables
e() { exiftool --system:all "$@"; }
e -t -s $IMAGES/Canon.jpg
e -t -S $IMAGES/Canon.jpg
e -t -s3 $IMAGES/Canon.jpg
e -t -g1 $IMAGES/Canon.jpg
e -T -exif:all $IMAGES/Canon.jpg $IMAGES/Writer.jpg
e -T -g1 -exif:all $IMAGES/Canon.jpg $IMAGES/Writer.jpg
e -T -D -make -model -iso $IMAGES/Canon.jpg $IMAGES/Writer.jpg
e -T -H -G1 -make -foo -iso $IMAGES/Canon.jpg $IMAGES/Writer.jpg

### options-html
e() { exiftool --system:all "$@"; }
e -h $IMAGES/Canon.jpg
e -h -g $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
e -h -G1 -D $IMAGES/Canon.jpg
e -h -l $IMAGES/Canon.jpg
e -h -l -H -g1 $IMAGES/Canon.jpg
e -h -s -t $IMAGES/Canon.jpg
e -h -S -a $IMAGES/IPTC.jpg

### options-json-1
e() { exiftool --system:all "$@"; }
e -j $IMAGES/Canon.jpg
e -j -g $IMAGES/Canon.jpg $IMAGES/IPTC.jpg $IMAGES/XMP.jpg
e -j -G -a $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
e -j -G4 -a $IMAGES/Canon.jpg
e -j -l $IMAGES/Canon.jpg
e -j -l -D -G $IMAGES/Canon.jpg
e -j -H $IMAGES/Canon.jpg

### options-json-2
e() { exiftool --system:all "$@"; }
e -j -t $IMAGES/Canon.jpg
e -j -n -struct $IMAGES/XMP.jpg
e -j -struct -g1 $IMAGES/XMP.jpg
e -j -b -g $IMAGES/Writer.jpg
e -j -s -s -s $IMAGES/Canon.jpg
e -j -sep '; ' $IMAGES/IPTC.jpg
e -j -api StructFormat=JSONQ $IMAGES/XMP.jpg

### options-php
e() { exiftool --system:all "$@"; }
e -php $IMAGES/Canon.jpg
e -php -g $IMAGES/Canon.jpg $IMAGES/IPTC.jpg $IMAGES/XMP.jpg
e -php -struct -l $IMAGES/XMP.jpg
e -php -b $IMAGES/Writer.jpg

### options-xml-1
e() { exiftool --system:all "$@"; }
e -X $IMAGES/Canon.jpg
e -X -a $IMAGES/IPTC.jpg $IMAGES/XMP.jpg
e -X -l $IMAGES/Canon.jpg
e -X -l -D $IMAGES/Canon.jpg
e -X -H $IMAGES/Canon.jpg
e -X -t $IMAGES/Canon.jpg

### options-xml-2
e() { exiftool --system:all "$@"; }
e -X -s $IMAGES/IPTC.jpg
e -X -struct $IMAGES/XMP.jpg
e -X -b $IMAGES/Writer.jpg
e -X -g0:1:2 $IMAGES/Canon.jpg
e -X -E $IMAGES/XMP.jpg
e -X -charset latin $IMAGES/XMP.jpg

### options-csv-1
e() { exiftool --system:all "$@"; }
e -csv $IMAGES/Canon.jpg
e -csv -a -G1 $IMAGES/Canon.jpg $IMAGES/IPTC.jpg $IMAGES/XMP.jpg
e -csv -g $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
e -csv -G -s $IMAGES/Canon.jpg $IMAGES/IPTC.jpg $IMAGES/Writer.jpg
e -csv -f -make -iso -keywords -foo $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
e -csv -make -iso -keywords -foo $IMAGES/Canon.jpg $IMAGES/IPTC.jpg

### options-csv-2
e() { exiftool --system:all "$@"; }
e -csv -csvdelim ';' -make -iso -keywords $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
e -csv -csvdelim '\t' -keywords $IMAGES/IPTC.jpg
e -csv -b $IMAGES/Writer.jpg
e -csv -T -make -model $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
e -csv -l -make -model $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
e -csv -D -make -model $IMAGES/Canon.jpg $IMAGES/IPTC.jpg

### options-args
e() { exiftool --system:all "$@"; }
e -args $IMAGES/Canon.jpg
e -args -G1 -a $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
e -args -g -a $IMAGES/IPTC.jpg $IMAGES/XMP.jpg
e -args -s $IMAGES/IPTC.jpg
e -args -b $IMAGES/Writer.jpg
e -args -E -xmp:all $IMAGES/XMP.jpg

### options-binary
e() { exiftool --system:all "$@"; }
e -b $IMAGES/Writer.jpg
e -b -G $IMAGES/IPTC.jpg
e -b -thumbnailimage $IMAGES/Canon.jpg $IMAGES/Writer.jpg
e -b -iptc:all $IMAGES/IPTC.jpg
e -b -sep '\n' -keywords $IMAGES/IPTC.jpg
e -b -sep '|' -sep '\n' -keywords -iptc:keywords $IMAGES/IPTC.jpg
e -b -j -thumbnailimage $IMAGES/Canon.jpg
e -b -s -g $IMAGES/Canon.jpg
e -b -v $IMAGES/Canon.jpg

### options-print-options-1
exiftool -p '$filename' $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -p '$make $model' $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -p '$make $model' -f $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -p '$make $model' -m $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -p '$make $model' -q $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -p '$make $model' -q -q $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -p- '$filename,' $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -p '$iso' -b $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -p '$iso' -j $IMAGES/Canon.jpg

### options-print-options-2
exiftool -p '$iso' -csv $IMAGES/Canon.jpg
exiftool -p '$iso' -X $IMAGES/Canon.jpg
exiftool -p '$iso' -g1 $IMAGES/Canon.jpg
exiftool -p '$iso' -s $IMAGES/Canon.jpg
exiftool -p '$iso' -v $IMAGES/Canon.jpg
exiftool -p 'a\nb\tc $iso' $IMAGES/Canon.jpg
exiftool -p '$iso' -ec $IMAGES/Canon.jpg
exiftool -p '$iso' -if '$iso' $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -p '$iso' -if '$iso > 100' $IMAGES/Canon.jpg $IMAGES/Writer.jpg

### options-print-expressions-1
exiftool -p '${make} ${model#} ${iso;$_*=2} ${foo:all} $$x $/y' $IMAGES/Canon.jpg
exiftool -p '${ifd0:make} ${exif:iso;s/1/x/g} ${exif:exposuretime#} ${makernotes:lens*}' $IMAGES/Canon.jpg
exiftool -p '${keywords;NoDups} ${keywords@;tr/a-z/A-Z/} ${keywords@;$_="<$_>"}' $IMAGES/IPTC.jpg
exiftool -p '${keywords;NoDups(1)}' $IMAGES/IPTC.jpg
exiftool -p '${filename;s/\..*//} ${directory;s(.*/)()} ${filename;$_=substr($_,0,3)}' $IMAGES/Canon.jpg
exiftool -p '${all}' $IMAGES/IPTC.jpg
exiftool -p '${all;tr/a-z/A-Z/}' $IMAGES/IPTC.jpg

### options-print-expressions-2
exiftool -p '${file:all#}' $IMAGES/IPTC.jpg
exiftool -p '${createdate;DateFmt('"'"'%H:%M'"'"')} ${createdate#;DateFmt('"'"'%s'"'"')}' $IMAGES/Canon.jpg
exiftool -p '${thumbnailimage#}' -b $IMAGES/Canon.jpg
exiftool -p '${xmp:subject}' -E $IMAGES/XMP.jpg
exiftool -p '${xmp:source} ${xmp:subject}' -ex $IMAGES/XMP.jpg
exiftool -p '${xmp:subject}' -sep + $IMAGES/XMP.jpg
exiftool -p '${iptc:keywords} ${self:all}' $IMAGES/IPTC.jpg
exiftool -p '${gpslatitude#}' -c %.6f $IMAGES/GPS.jpg

### options-print-groups
exiftool -p '$canon:all' $IMAGES/Canon.jpg
exiftool -p '$_ $self $x' $IMAGES/IPTC.jpg
exiftool -p %f $IMAGES/IPTC.jpg
exiftool -p '$file1:make $make' -file1 $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
exiftool -p '$file1:make $make' -file1 %d/Canon.%e $IMAGES/IPTC.jpg
exiftool -p '$file1:make $file2:iso' -file1 $IMAGES/Nikon.jpg -file2 $IMAGES/Canon.jpg $IMAGES/IPTC.jpg
exiftool -p '$filesequence ${filesequence;$_*=10} $filename' $IMAGES/IPTC.jpg $IMAGES/Canon.jpg $IMAGES/XMP.jpg

### options-print-dates
exiftool -p '$createdate' -d '%Y %B %A %j' $IMAGES/Canon.jpg
exiftool -p '$datetimeoriginal' -d %s $IMAGES/Canon.jpg

### options-print-gps
exiftool -p '$gpslatitude $gpslongitude' $IMAGES/GPS.jpg
exiftool -p '$gpslatitude, $gpslongitude' -c %.6f $IMAGES/GPS.jpg
exiftool -p '$gpslatitude' -c '%d %d %.2f' $IMAGES/GPS.jpg
exiftool -p '$gpslatitude' -n $IMAGES/GPS.jpg

### options-print-files
exiftool -p $CORPUS/fmt_files/gpx.fmt $IMAGES/GPS.jpg $IMAGES/Canon.jpg
exiftool -p $CORPUS/fmt_files/kml.fmt $IMAGES/GPS.jpg $IMAGES/Canon.jpg
exiftool -p $CORPUS/fmt_files/gpx_wpt.fmt $IMAGES/GPS.jpg $IMAGES/Canon.jpg
exiftool -p $CORPUS/fmt_files/picasa_faces.fmt $IMAGES/XMP.jpg
exiftool -p $CORPUS/fmt_files/gpx.fmt -ee $IMAGES/QuickTime.mov
exiftool -p no_such_file.fmt $IMAGES/GPS.jpg

### options-conditions-1
exiftool -if '$make eq '"'"'Canon'"'"'' -filename $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Writer.jpg
exiftool -if 'not $make' -filename $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Writer.jpg
exiftool -if 'defined $make' -filename $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Writer.jpg
exiftool -if '$make =~ /nikon/i' -filename $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Writer.jpg
exiftool -if '$filename =~ /^C/ and $filesize# < 3000' -filename $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Casio.jpg
exiftool -if '$make' -if '$model =~ /EOS/' -filename $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Casio.jpg
exiftool -if '$make eq' -filename $IMAGES/Canon.jpg

### options-conditions-2
exiftool -if 'die '"'"'x'"'"'' -filename $IMAGES/Canon.jpg
exiftool -if 'foo()' -filename $IMAGES/Canon.jpg
exiftool -if '$foo' -m -filename $IMAGES/Canon.jpg
exiftool -if '$foo eq '"'"'-'"'"'' -f -filename $IMAGES/Canon.jpg
exiftool -if2 '$make' -filename $IMAGES/Canon.jpg
exiftool -if3 '$make' -filename $IMAGES/Canon.jpg
exiftool -if4 '$filename' -filename $IMAGES/Canon.jpg

### options-conditions-3
exiftool -if5 '$filename' -filename $IMAGES/Canon.jpg
exiftool -if '$self->{FILE_TYPE} eq '"'"'JPEG'"'"'' -filename $IMAGES/Canon.jpg $IMAGES/PNG.png
exiftool -if '$$self{FILE_TYPE} eq '"'"'JPEG'"'"'' -filename $IMAGES/Canon.jpg $IMAGES/PNG.png
exiftool -if 'EndDir() if $filename eq '"'"'Canon.jpg'"'"'' -filename $IMAGES/Canon.jpg $IMAGES/PNG.png
exiftool -if 'End()' -filename $IMAGES/Canon.jpg $IMAGES/PNG.png
exiftool -if '$iptc:keywords =~ /ExifTool/' -keywords $IMAGES/IPTC.jpg
exiftool -if '$ok' -filename $IMAGES/IPTC.jpg

### options-conditions-4
exiftool -if 'not $ok' -filename $IMAGES/IPTC.jpg
exiftool -if '$userparam:x' -userparam x=1 -filename $IMAGES/IPTC.jpg
exiftool -if '$x' -userparam x -filename $IMAGES/IPTC.jpg
exiftool -if '$make' -v $IMAGES/Canon.jpg
exiftool -if '$foo' -v $IMAGES/Canon.jpg
exiftool -if '$foo' -v0 $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -if '$foo' -progress $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -if '${createdate;DateFmt('"'"'%Y'"'"')} == 2003' -d %m -createdate $IMAGES/Canon.jpg

### options-diff-1
exiftool -diff $IMAGES/Canon.jpg $IMAGES/Canon.jpg --system:all
exiftool -diff $IMAGES/Canon.jpg $IMAGES/Writer.jpg --system:all
exiftool -diff $IMAGES/Canon.jpg $IMAGES/Writer.jpg $IMAGES/Canon.jpg -s -G1 --system:all
exiftool -diff $IMAGES/Canon.jpg $IMAGES/Writer.jpg -S -g --system:all -make -model -iso
exiftool -diff $IMAGES/Canon.jpg $IMAGES/Writer.jpg -g1:2 -a --system:all
exiftool -diff $IMAGES/Canon.jpg $IMAGES/Writer.jpg -v --system:all

### options-diff-2
exiftool -diff $IMAGES/Canon.jpg $IMAGES/Writer.jpg -D --system:all
exiftool -diff $IMAGES/Canon.jpg $IMAGES/Writer.jpg -t -G --system:all
exiftool -diff $IMAGES/Canon.jpg $IMAGES/Writer.jpg -j --system:all
exiftool -diff $IMAGES/Canon.jpg $IMAGES/Writer.jpg -n --system:all
exiftool -diff $IMAGES/Canon.jpg nosuch.jpg
exiftool -diff nosuch.jpg $IMAGES/Canon.jpg
exiftool -diff $IMAGES/%f.%e $IMAGES/Canon.jpg --system:all

### options-plot
exiftool -plot -iso -aperture $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Casio.jpg
exiftool -plot -api plot=type=scatter,style=m -iso -aperture $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Casio.jpg
exiftool -plot -api plot=hist,nbins=5 -iso $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Casio.jpg
exiftool -plot -foo $IMAGES/Canon.jpg

### options-languages-1
e() { exiftool --system:all "$@"; }
e -lang de $IMAGES/Canon.jpg
e -lang fr -s $IMAGES/Canon.jpg
e -lang ja -g $IMAGES/Canon.jpg
e -lang zh_cn -j $IMAGES/Canon.jpg
e -lang ru -G -a $IMAGES/Canon.jpg
e -lang ko -t $IMAGES/Canon.jpg

### options-languages-2
e() { exiftool --system:all "$@"; }
e -lang en_CA -make $IMAGES/Canon.jpg
e -lang cs -h $IMAGES/Canon.jpg
e -lang de -charset latin $IMAGES/Canon.jpg
e -lang de -L -E $IMAGES/Canon.jpg
e -lang de -X -l $IMAGES/Canon.jpg
e -lang fi -orientation -flash -meteringmode $IMAGES/Canon.jpg $IMAGES/Writer.jpg

### options-charsets
e() { exiftool --system:all "$@"; }
e -charset cp1252 -xmp:all $IMAGES/XMP.jpg
e -charset exif=latin2 -charset iptc=utf8 $IMAGES/IPTC.jpg
e -charset nosuch -make $IMAGES/Canon.jpg
e -charset nosuch=utf8 -make $IMAGES/Canon.jpg
e -charset filename=latin -make $IMAGES/Canon.jpg

### options-api-1
e() { exiftool --system:all "$@"; }
e -api filter=s/a/A/g $IMAGES/Canon.jpg
e -api filter=s/Canon/X/ -j -g $IMAGES/Canon.jpg
e -api ignoretags=make,model $IMAGES/Canon.jpg
e -api ignoregroups=makernotes -g $IMAGES/Canon.jpg
e -api hextagids -G7 -a $IMAGES/Canon.jpg
e -api sort=Tag -G1 $IMAGES/Canon.jpg
e -api sort=Descr -g $IMAGES/Canon.jpg
e -api sort=File -a $IMAGES/Canon.jpg
e -api groupX=1 -G $IMAGES/Canon.jpg

### options-api-2
e() { exiftool --system:all "$@"; }
e -api missingtagvalue=NONE -f -foo -make $IMAGES/Canon.jpg
e -api coordformat=%.3f -gps:all $IMAGES/GPS.jpg
e -api dateformat=%Y -time:all $IMAGES/Canon.jpg
e -api listsplit=, -keywords $IMAGES/IPTC.jpg
e -api listjoin=/ -keywords $IMAGES/IPTC.jpg
e -api listitem=1 -keywords $IMAGES/IPTC.jpg
e -listitem -1 -keywords $IMAGES/IPTC.jpg
e -listitem 0 -keywords -j $IMAGES/IPTC.jpg
e -api printconv=0 $IMAGES/Canon.jpg

### options-api-3
e() { exiftool --system:all "$@"; }
e -api printconv= $IMAGES/Canon.jpg
e -api nosuchoption=3 $IMAGES/Canon.jpg
e -api verbose=2 $IMAGES/Canon.jpg
e -api struct=2 -j $IMAGES/XMP.jpg
e -api compact=onedesc $IMAGES/XMP.jpg
e -api timezone=UTC -filemodifydate -if 1 $IMAGES/Canon.jpg
e -api systemtags -system:all --fileaccessdate $IMAGES/Canon.jpg
e -api systemtags=1 -a -G1 -s --fileaccessdate -filename $IMAGES/Canon.jpg
e -api windowsnative $IMAGES/Canon.jpg

### options-fast
e() { exiftool --system:all "$@"; }
e -fast $IMAGES/Canon.jpg
e -fast2 $IMAGES/Canon.jpg
e -fast3 -a -G $IMAGES/Canon.jpg
e -fast4 $IMAGES/Canon.jpg
e -fast5 $IMAGES/Canon.jpg

### options-unknown
e() { exiftool --system:all "$@"; }
e -u -a -G1 $IMAGES/Canon.jpg
e -U -a -G1 $IMAGES/Canon.jpg
e -u -u -a -G1 -s $IMAGES/Canon.jpg
e -u -H $IMAGES/Canon.jpg

### options-excluded
e() { exiftool --system:all "$@"; }
e -e $IMAGES/Canon.jpg
e --composite $IMAGES/Canon.jpg
e -x make -x exif:all $IMAGES/Canon.jpg
e --exif:all --canon:all $IMAGES/Canon.jpg
e --all $IMAGES/Canon.jpg
e -x '*' $IMAGES/Canon.jpg

### options-validate
e() { exiftool --system:all "$@"; }
e -validate $IMAGES/Canon.jpg $IMAGES/Writer.jpg
e -validate -error -warning -a $IMAGES/Canon.jpg $IMAGES/Writer.jpg $IMAGES/IPTC.jpg

### options-files-1
mkdir -p c/images c/fmt_files c/config_files/x c/.h
for f in Canon.jpg CanonRaw.cr2 Casio.jpg GPS.jpg Nikon.jpg PNG.png QuickTime.mov RIFF.avi Sony.jpg GeoTiff.tif Writer.jpg XMP.jpg XMP.xmp; do
cp $IMAGES/$f c/images; done
cp $CORPUS/fmt_files/*.fmt c/fmt_files; echo a > c/a.txt; echo b > c/config_files/b.txt
cp $IMAGES/Casio.jpg c; cp $IMAGES/Casio2.jpg c/.h; cp $IMAGES/GIF.gif c/images/.h.gif; ln -s ../images c/config_files/link
echo c > c/config_files/c.config; cp $IMAGES/PNG.png c/config_files/x
exiftool -filename c/images
exiftool -filename -q c/images
exiftool -r -filename c -ext jpg
exiftool -r. -filename c -ext jpg
exiftool -r -filename c -ext jpg -ext+ xmp
exiftool -r -filename c --ext jpg --ext tif
exiftool -r -filename c -ext '*'
exiftool -r -filename c -ext+ avi -ext mov
exiftool -ext jpg -filename c/images/Canon.jpg c/images/PNG.png

### options-files-2
mkdir -p c/images c/fmt_files c/config_files/x c/.h
for f in Canon.jpg CanonRaw.cr2 Casio.jpg GPS.jpg Nikon.jpg PNG.png QuickTime.mov RIFF.avi Sony.jpg GeoTiff.tif Writer.jpg XMP.jpg XMP.xmp; do
cp $IMAGES/$f c/images; done
cp $CORPUS/fmt_files/*.fmt c/fmt_files; echo a > c/a.txt; echo b > c/config_files/b.txt
cp $IMAGES/Casio.jpg c; cp $IMAGES/Casio2.jpg c/.h; cp $IMAGES/GIF.gif c/images/.h.gif; ln -s ../images c/config_files/link
echo c > c/config_files/c.config; cp $IMAGES/PNG.png c/config_files/x
exiftool -ext+ png -filename c/images/Canon.jpg c/images/PNG.png
exiftool -ext nosuch -filename c/images/Canon.jpg c/images/PNG.png
exiftool -ext nosuch -filename c/images
exiftool -r -i images -filename c
exiftool -r -i c/images -filename c -ext txt
exiftool -r -i SYMLINKS -i HIDDEN -filename c -ext jpg
exiftool -list_dir -filetype c/images
exiftool -list_dir -filename -directory c/images c
exiftool -list_dir -r -filename c -ext config

### options-file-order
mkdir -p c/images c/fmt_files c/config_files/x c/.h
for f in Canon.jpg CanonRaw.cr2 Casio.jpg GPS.jpg Nikon.jpg PNG.png QuickTime.mov RIFF.avi Sony.jpg GeoTiff.tif Writer.jpg XMP.jpg XMP.xmp; do
cp $IMAGES/$f c/images; done
cp $CORPUS/fmt_files/*.fmt c/fmt_files; echo a > c/a.txt; echo b > c/config_files/b.txt
cp $IMAGES/Casio.jpg c; cp $IMAGES/Casio2.jpg c/.h; cp $IMAGES/GIF.gif c/images/.h.gif; ln -s ../images c/config_files/link
echo c > c/config_files/c.config; cp $IMAGES/PNG.png c/config_files/x
exiftool -fileorder filesize -filename '-filesize#' -r c/images -ext jpg
exiftool -fileorder -filesize -filename '-filesize#' -r c/images -ext jpg
exiftool -fileorder4 filesize -fileorder -filename -filename '-filesize#' c/images -ext jpg
exiftool -fileorder iso -fileorder model -filename -iso -model c/images/Canon.jpg c/images/Nikon.jpg c/images/Casio.jpg c/images/Sony.jpg
exiftool -fileorder -createdate -filename -createdate c/images/Canon.jpg c/images/Nikon.jpg c/images/Casio.jpg c/images/Sony.jpg
exiftool -fileorder filename -progress -filename c/images/Canon.jpg c/images/Nikon.jpg c/images/Casio.jpg

### options-progress
exiftool -progress -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Casio.jpg
exiftool -progress2 -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Casio.jpg
exiftool -progress:%f_%p%%_%b_%r -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg
exiftool -progress: -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg
exiftool -progress -v0 -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg
exiftool -progress -q -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg
exiftool -progress -q -q -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg nosuch

### options-source-files
exiftool -srcfile $IMAGES/%f.png -filename $IMAGES/PNG.jpg
exiftool -srcfile $IMAGES/%f.png -srcfile @ -filename $IMAGES/PNG.jpg $IMAGES/Canon.jpg
exiftool -srcfile $IMAGES/%f.nosuch -srcfile $IMAGES/Writer.jpg -filename $IMAGES/PNG.jpg $IMAGES/Canon.jpg
exiftool -srcfile $IMAGES/%f.nosuch -filename $IMAGES/PNG.jpg $IMAGES/Canon.jpg

### options-echo
exiftool -echo hello -echo2 err -echo3 '{end}' -echo4 'end err ${status}' -make $IMAGES/Canon.jpg
exiftool -echo3 '${status} x' -make nosuch.jpg
exiftool -echo5 x -make $IMAGES/Canon.jpg

### options-execute-1
exiftool -make $IMAGES/Canon.jpg -execute -model $IMAGES/Canon.jpg
exiftool -make -execute -model -common_args $IMAGES/Canon.jpg
exiftool -make -execute1 -model -execute2 -iso -common_args $IMAGES/Canon.jpg $IMAGES/Writer.jpg
exiftool -make $IMAGES/Canon.jpg -execute2 -echo3 '[done]' -model $IMAGES/Canon.jpg -execute3
exiftool -make $IMAGES/Canon.jpg -execute nosuch -execute -iso $IMAGES/Canon.jpg

### options-execute-2
exiftool -common_args -make $IMAGES/Canon.jpg
exiftool -make -common_args $IMAGES/Canon.jpg -common_args
exiftool -make -execute -common_args $IMAGES/Canon.jpg -execute -iso
exiftool -if '$ok' -make $IMAGES/Canon.jpg -execute -if '$ok' -model $IMAGES/Canon.jpg
exiftool -make nosuch -execute -if '$ok' -model $IMAGES/Canon.jpg
exiftool -make nosuch -execute -if 'not $ok' -model $IMAGES/Canon.jpg

### options-missing
exiftool -make nosuch.jpg nosuch2.jpg $IMAGES/Canon.jpg
exiftool -make $IMAGES/NoSuchDir/ $IMAGES/Canon.jpg
exiftool -make $IMAGES/Canon.jpg.bad

### options-names-1
e() { exiftool --system:all "$@"; }
e -m $IMAGES/ExifTool.tif
e -make -a -G1 $IMAGES/ExifTool.tif
e -make '' $IMAGES/Canon.jpg
e -make -- -Canon.jpg $IMAGES/Canon.jpg
e -make -- $IMAGES/Canon.jpg -model
e $IMAGES/Canon.jpg -make --
e -ExIf:MaKe -MODEL $IMAGES/Canon.jpg
e -exif:ifd0:make -1ifd0:model -0exif:1exififd:iso -canon:2camera:all $IMAGES/Canon.jpg

### options-names-2
e() { exiftool --system:all "$@"; }
e -id-271:all -7id-272:all -a -G7 $IMAGES/Canon.jpg
e '-*date*' -s -G1 -a $IMAGES/Canon.jpg
e '-?ake' -s $IMAGES/Canon.jpg
e '-exif:*resolution*' -s -G1 -a $IMAGES/Canon.jpg
e '-exif:*resolution#' -s -G1 -a $IMAGES/Canon.jpg
e '-exif:all#' -s -G1 -a $IMAGES/Canon.jpg
e '-all#' -s $IMAGES/Canon.jpg
e -iso '-iso#' -iso -s $IMAGES/Canon.jpg
e -iso '-iso#' -iso -s -a $IMAGES/Canon.jpg

### options-names-3
e() { exiftool --system:all "$@"; }
e -ifd1:all -ifd0:all -s $IMAGES/Writer.jpg
e -copy1:all -G4 -a -s $IMAGES/ExifTool.jpg
e -main:all -doc1:all -G3 $IMAGES/Canon.jpg
e -exif:all -filename -s $IMAGES/Canon.jpg
e -jpeg:all -file:all -s $IMAGES/Canon.jpg
e -foo:make -make $IMAGES/Canon.jpg
e -make-model $IMAGES/Canon.jpg
e -make.model $IMAGES/Canon.jpg
e -make -ver

### options-text-files-1
e() { mkdir $d; cd $d; for f in $i; do cp $IMAGES/$f .; done; exiftool "$@"; echo $?; rm -f $i; cd ..; }
d=01 i='Canon.jpg Writer.jpg'; e -w %f.txt -make -model Canon.jpg Writer.jpg
d=02 i='Canon.jpg'; e -w %f_%e%c.txt -make Canon.jpg Canon.jpg
d=03 i='Canon.jpg Writer.jpg'; e -w txt/%-.2f/%f.txt -make Canon.jpg Writer.jpg
d=04 i='Canon.jpg Writer.jpg'; e '-w!' out.txt -make Canon.jpg Writer.jpg
d=05 i='Canon.jpg Writer.jpg'; e -w+ out.txt -make Canon.jpg Writer.jpg
d=06 i='Canon.jpg Writer.jpg'; e -w out.txt -make Canon.jpg Writer.jpg
d=07 i='Canon.jpg Writer.jpg'; e '-w+!' out.txt -make Canon.jpg Writer.jpg
d=08 i='Canon.jpg Writer.jpg'; e -w out%c.csv -csv -make Canon.jpg Writer.jpg
d=09 i='Canon.jpg Writer.jpg'; e -w out.json -j -make Canon.jpg Writer.jpg

### options-text-files-2
e() { mkdir $d; cd $d; for f in $i; do cp $IMAGES/$f .; done; exiftool "$@"; echo $?; rm -f $i; cd ..; }
d=10 i='Canon.jpg Writer.jpg'; e -w+ out.json -j -make Canon.jpg Writer.jpg
d=11 i='Canon.jpg Writer.jpg'; e -w+ out.xml -X -make Canon.jpg Writer.jpg
d=12 i='Canon.jpg Writer.jpg'; e -w+ out.php -php -make Canon.jpg Writer.jpg
d=13 i='Canon.jpg Writer.jpg'; e -w+ out.html -h -make Canon.jpg Writer.jpg
d=14 i='GPS.jpg'; e -w %f.gpx -p $CORPUS/fmt_files/gpx.fmt GPS.jpg
d=15 i='GPS.jpg'; e -w+ out.gpx -p $CORPUS/fmt_files/gpx.fmt GPS.jpg GPS.jpg
d=16 i=''; e -w %d%f.txt -make -q nosuch.jpg
d=17 i='Canon.jpg'; e -w txt -make -wext txt Canon.jpg
d=18 i='Canon.jpg Casio.jpg Nikon.jpg'; e -plot -iso -aperture -w out.svg Canon.jpg Nikon.jpg Casio.jpg

### options-tag-files-1
e() { mkdir $d; cd $d; for f in $i; do cp $IMAGES/$f .; done; exiftool "$@"; echo $?; rm -f $i; cd ..; }
d=01 i='Canon.jpg Writer.jpg'; e -W %f_%t.txt -exif:all Writer.jpg Canon.jpg
d=02 i='Canon.jpg'; e -W %t%-c.%s -b -thumbnailimage -previewimage -make Canon.jpg
d=03 i='Canon.jpg'; e -W %g1/%t.txt -a -G -exif:all Canon.jpg
d=04 i='Canon.jpg'; e -W+ %f.%s -thumbnailimage -b Canon.jpg
d=05 i='Canon.jpg Writer.jpg'; e -W+ out.txt -make -model Canon.jpg Writer.jpg
d=06 i='Canon.jpg Writer.jpg'; e -W+ %t.txt -make -model Canon.jpg Writer.jpg

### options-tag-files-2
e() { mkdir $d; cd $d; for f in $i; do cp $IMAGES/$f .; done; exiftool "$@"; echo $?; rm -f $i; cd ..; }
d=07 i='Canon.jpg Writer.jpg'; e '-W!' %t.txt -make -model -v0 Canon.jpg Writer.jpg
d=08 i='Writer.jpg'; e -W %f.%s -all --system:all -b Writer.jpg
d=09 i='ZIP.zip'; e -W out_%o -b -all --system:all ZIP.zip
d=10 i='Canon.jpg'; e -W %f_%t%c.%s -ee -b -thumbnailimage Canon.jpg Canon.jpg
d=11 i='Canon.jpg'; e -W %f_%t.%s -b --wext jpg -thumbnailimage -make Canon.jpg
d=12 i='Canon.jpg'; e -W %f_%t.%s -b -wext jpg -thumbnailimage -make Canon.jpg

### options-conditions-warnings
# (a condition fails if there was a warning of Perl since the last file)
e() { exiftool -s -filename "$@"; echo $?; }
e -if '$FileType' -api IgnoreTags=XMP:all -validate $IMAGES/DNG.dng
e -if '$FileType' -if '$FileType' -api IgnoreTags=XMP:all -validate $IMAGES/DNG.dng
e -if '$FileType' -api IgnoreTags=XMP:all -validate $IMAGES/DNG.dng $IMAGES/Canon.jpg
e -if 'warn "x\n"; 1' $IMAGES/Canon.jpg
e -if 'die "x\n"' $IMAGES/Canon.jpg $IMAGES/Writer.jpg
e -if '$make eq' $IMAGES/Canon.jpg $IMAGES/Writer.jpg

### options-execute-modules
# The modules that ExifTool loaded for a file change the order of the Composite tags of the next ones.
m='${filename;$_=join " ",sort map /ExifTool.(\w+)\.pm/ && $1 !~ m(^(Charset|BZZ|Protobuf|Fixup|TagLookup|Shortcuts)$) ? $1 : (),keys %INC}'
for i in Font.afm Real.ram VCard.vcf DjVu.djvu Geotag.log EXE.elf OpenDoc.ods InDesign.indd PICT.pict M2TS.mts JXL2.jxl; do
  exiftool -q -q -ee $IMAGES/$i -execute -p "\$filename $m" $IMAGES/$i -execute -G1 -a -composite:all $IMAGES/ExifTool.jpg
done

### options-conditions-with-lists
# (Perl warns if only the last item of a list is used, and then the condition isn't true)
for c in '$iso=>50' '$iso => 5000' '$make, 5' '1, 5' '(4, 5)' '$make and $iso=>50' 'not ($iso=>50)' '$make ? ($make, 5) : 6' \
         'if ($make) { $make, 5 }' 'do { $make, 5 }' '($make, 3) && 1' '1 if ($make, 3)' 'my $x = ($make, 5)' 'return ($make, 5)' \
         '$make eq "Canon", $iso' '$make; 5' '1 xor ($make, 0)' '{a=>1}, 5' '($iso, 5)[1]'; do
    echo "--- $c"; exiftool -if "$c" -make $IMAGES/Canon.jpg; exiftool -v0 -if "$c" -make $IMAGES/Canon.jpg 2>&1 | sed 's/HASH(0x[0-9a-f]*)/HASH/'
done

### options-conditions-like-options
# (words after a minus sign are strings, but for the names of file tests)
for c in -j -n -a -csv -ver -e -s -x -d -v3 -make '-make:all' '- abc eq "-abc"' '- e eq "-e"' '-e $directory' '- 5' '$x=- 5' '$x =-5' '$x=* 5'; do
    echo "--- $c"; exiftool -if "$c" -make $IMAGES/Canon.jpg; exiftool -v0 -if "$c" -make $IMAGES/Canon.jpg
done
exiftool -p '${make;$_=v65.66}' -p '${make;$_ = v65}' -p '${make;$_=-j}' -p '${make;$_={v65=>5}->{v65}}' -p '${make;$_=v65_66}' $IMAGES/Canon.jpg
exiftool -p '${make;$_=- 5}' $IMAGES/Canon.jpg

### options-conditions-default-variable
# ($_ is the last argument, but isn't defined for the files of a directory)
mkdir d; cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg; cp $IMAGES/Canon.jpg d/c.jpg; printf '%s\n' -make a.jpg -n >x.args
w='die "[" . (split /\0/)[0] . "]"'
exiftool -v0 -if "$w" a.jpg
exiftool -v0 -if "$w" -make a.jpg b.jpg
exiftool -v0 a.jpg -if "$w" -make -n
exiftool -v0 a.jpg -if "$w" -p '$make'
exiftool -v0 -if "$w" -@ x.args
exiftool -v0 -if "$w" a.jpg d b.jpg
exiftool -v0 -if "$w" a.jpg -execute -v0 -if "$w" b.jpg -common_args -make
exiftool -v0 -if 's/a/x/' -if "$w" a.jpg
exiftool -if '/jpg$/' -make a.jpg b.jpg
exiftool -if '/a/' -make b.jpg a.jpg
exiftool -if '-e' -make a.jpg
exiftool -if '-s > 2000' -make a.jpg
exiftool -if '-e' -make a.jpg missing.jpg

### options-conditions-with-chains
# (100 < $iso < 500 compares two times)
for c in '50 < $iso < 500' '100 < $iso < 500' '100 <= $iso <= 400' '500 > $iso > 50 != 0' '$iso == 100 == 1' '$iso == 100 == 100' '"a" lt $make lt "z"' \
         '"A" lt $make lt "z" lt "y"' '1 < 2 == 1 < 5' '1 < $foo < 3' '-1 < $foo < 3' '$foo < 1 < 3' '1 < (2,$make) < 3' '(1 < 2) < 3' 'not 1 < 2 < 1' \
         '1 < 2 < 1 or 1' '1 <=> 2 <=> 3' '1 == 1 <=> 3' '1 cmp 2 cmp 3' '1 < 2 < ' '1 < 2 < < 3' '"2003" le $createdate le "2004"'; do
    echo "--- $c"; exiftool -v0 -if "$c" -make $IMAGES/Canon.jpg
done
for c in '1 < 5 < 2' '1 < 2 < 3 < 4' '2 == 2 == 2' 'my $i = 0; my $r = $i++ < $i++ < $i++; "$r|$i"' 'my $i = 0; my $r = $i++ > $i++ > $i++; "$r|$i"'; do
    exiftool -p "\${make;\$_ = do { $c }}" $IMAGES/Canon.jpg
done

### options-conditions-with-bitwise-operators
# (Perl warns about comparisons next to these operators, so the conditions fail)
for c in '$iso > 50 & $iso < 200' '$iso > 50 | $iso < 200' '$iso != 5 ^ 1' '($iso > 50) & ($iso < 200)' '($iso > 50) & $iso < 200' '1 & $iso > 50' '(1 & $iso) > 50' \
         '$iso & 4 == 4' '$iso & 4 == $iso' '($iso & 4) == 4' '$make eq "Canon" | 1' 'not $iso == 5 & 1' '($iso > 50 & 1)' '$iso & (1 == $iso ? 1 : 4)' '$iso & 4'; do
    echo "--- $c"; exiftool -v0 -if "$c" -make $IMAGES/Canon.jpg
done

### options-conditions-with-unknown-characters
for c in '$make eq “Canon”' '“$make” eq "Canon"' '$make eq ‘Canon’' '$make = é' '$iso ≥ 100' '$iso > 50 – 1' '$make eq "é"' 'é' '1 é' '$é' '"é" eq é' '$iso > 50 и $iso < 200'; do
    echo "--- $c"; exiftool -v0 -if "$c" -make $IMAGES/Canon.jpg; exiftool -p "\${make;$c}" $IMAGES/Canon.jpg
done
