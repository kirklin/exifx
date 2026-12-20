# Arguments: options in all spellings, wrong usage, and tag names.

### version
exiftool -ver
exiftool -VER; echo $?

### no-file
exiftool -Make > /dev/null; echo $?

### missing-file
exiftool nosuch.jpg; echo $?

### missing-file-quiet
exiftool -q nosuch.jpg; echo $?
exiftool -q -q nosuch.jpg; echo $?

### missing-of-two
exiftool -s -Make nosuch.jpg $IMAGES/Canon.jpg; echo $?

### empty-name
exiftool -s -Make ""; echo $?

### bad-option-value
exiftool -api; echo $?

### option-without-argument
for o in -c -d -fileorder -i -if -lang -charset -o -p -password -sep -w -W -x -api -userParam -tagsfromfile -srcfile -use -ext -efile -echo -csvdelim -diff -wm -globaltimeshift -geotag -execute -@ -stay_open -config -listitem -wext -plot -file1 -progress -common_args; do
  echo "[$o]"; exiftool $o 2>&1 > /dev/null; echo $?
done

### unknown-option-is-tag
exiftool -s -nosuchtag $IMAGES/Canon.jpg; echo $?
exiftool -s -f -nosuchtag $IMAGES/Canon.jpg; echo $?

### tag-names
exiftool -s -make -MODEL -exif:iso -1IFD0:Make -0EXIF:FNumber -EXIF:1IFD0:Model $IMAGES/Canon.jpg

### tag-order
exiftool -s -model -make -iso -make $IMAGES/Canon.jpg

### tag-numeric
exiftool -s -orientation# -orientation -fnumber# -n -flash $IMAGES/Canon.jpg

### tag-wildcards
exiftool -s '-*width' '-exif:*date*' '-file:????type' $IMAGES/Canon.jpg

### tag-wildcard-numeric
exiftool -s '-exif:*tion#' -orientation $IMAGES/Canon.jpg

### tag-all
exiftool -s -exif:all $IMAGES/Canon.jpg | head -5
exiftool -s -EXIF:ALL --make $IMAGES/Canon.jpg | head -3

### exclude
exiftool -s -exif:all --model -x make -exclude iso --exif:fnumber $IMAGES/Canon.jpg | head -8

### exclude-group
exiftool -a -G -s --file:all --makernotes:all --composite:all --exiftool:all $IMAGES/Canon.jpg | head -12

### exclude-group-wildcard
exiftool -a -G1 -s -all --canon*:all --file:all $IMAGES/Canon.jpg | head -12

### several-groups
exiftool -a -G0:1:2 -s -exif:ifd0:time:all -time:exififd:all $IMAGES/Canon.jpg

### short-levels
for o in -s -S -s1 -s2 -s3 '-s -s' '-s -s -s' '-S -S' -s0 -veryshort -short '-short -short'; do
  echo "[$o]"; exiftool $o -make -iso $IMAGES/Canon.jpg
done

### long-names
exiftool -duplicates -groupnames1 -short -decimal -make -orientation $IMAGES/Canon.jpg
exiftool -hex -tab -iso $IMAGES/Canon.jpg
exiftool -long -make $IMAGES/Canon.jpg
exiftool -table -make -model -nosuch $IMAGES/Canon.jpg
exiftool -forceprint -table -make -model -nosuch $IMAGES/Canon.jpg

### case-of-names
exiftool -SHORT -Make $IMAGES/Canon.jpg
exiftool -GroupHeadings -exif:MAKE -ISO $IMAGES/Canon.jpg

### options-after-file
exiftool $IMAGES/Canon.jpg -s -make -G

### end-of-options
cp $IMAGES/Canon.jpg ./-make.jpg
exiftool -s -make -- -make.jpg; echo $?

### unicode-dash
exiftool −s −make $IMAGES/Canon.jpg; echo $?

### inverse-options
exiftool -s --printconv -orientation $IMAGES/Canon.jpg
exiftool -s -n --n -orientation $IMAGES/Canon.jpg
exiftool -s -a --a -G1 -xresolution $IMAGES/Canon.jpg
exiftool -s --composite -imagesize -make $IMAGES/Canon.jpg

### group-options
for o in -G -G0 -G1 -G2 -G0:1 -G1:0:2 -G:1 -g -g1 -g0:1 '-g1 -s' '-g2 -S' -G3 -G4 -G5; do
  echo "[$o]"; exiftool $o -make -xresolution -imagewidth $IMAGES/Canon.jpg
done

### two-group-options
exiftool -g1 -G0 -make -xresolution $IMAGES/Canon.jpg; echo $?
exiftool -G0 -g1 -make -xresolution $IMAGES/Canon.jpg; echo $?

### bad-group
exiftool -G9 -make $IMAGES/Canon.jpg; echo $?
exiftool -g99 -make $IMAGES/Canon.jpg; echo $?

### list-item
exiftool -s -listitem 0 -keywords -make $IMAGES/IPTC.jpg
exiftool -s -listitem -1 -keywords $IMAGES/IPTC.jpg
exiftool -s -listitem x -keywords $IMAGES/IPTC.jpg; echo $?
exiftool -s -listitem 99 -keywords $IMAGES/IPTC.jpg; echo $?

### separator
exiftool -s -sep ' / ' -keywords $IMAGES/IPTC.jpg
exiftool -s -separator '\n' -keywords $IMAGES/IPTC.jpg
exiftool -s -b -sep '|' -keywords $IMAGES/IPTC.jpg
exiftool -s -b -sep '|' -sep '#' -keywords -city $IMAGES/IPTC.jpg

### date-format
exiftool -s -d '%Y/%m' -datetimeoriginal $IMAGES/Canon.jpg
exiftool -s -dateformat '%% %A %j' -datetimeoriginal $IMAGES/Canon.jpg

### coord-format
exiftool -s -c '%.3f' -gpslatitude -gpslongitude $IMAGES/GPS.jpg
exiftool -s -coordformat '%d %.2f' -gpsposition $IMAGES/GPS.jpg
exiftool -s -c '%+.5f' -gpsposition $IMAGES/GPS.jpg

### lang
exiftool -lang
exiftool -lang fr -make -orientation $IMAGES/Canon.jpg
exiftool -lang fr -s -make -orientation $IMAGES/Canon.jpg
exiftool -lang xx -make $IMAGES/Canon.jpg; echo $?
exiftool -lang en_ca -colorspace $IMAGES/Canon.jpg; echo $?
exiftool -lang DE -flash $IMAGES/Canon.jpg

### charset
exiftool -charset
exiftool -charset nosuch -make $IMAGES/Canon.jpg; echo $?
exiftool -charset nosuch=utf8 -make $IMAGES/Canon.jpg; echo $?
exiftool -charset exif=nosuch -make $IMAGES/Canon.jpg; echo $?
exiftool -charset latin -s -caption-abstract $IMAGES/IPTC.jpg

### api
exiftool -api nosuch=1 -s -make $IMAGES/Canon.jpg; echo $?
exiftool -api printconv=0 -s -orientation $IMAGES/Canon.jpg
exiftool -api 'PrintConv=' -s -orientation $IMAGES/Canon.jpg
exiftool -api 'dateformat=%Y' -s -createdate $IMAGES/Canon.jpg
exiftool -api 'filter=tr/a-z/A-Z/' -s -model $IMAGES/Canon.jpg

### api-list
exiftool -api

### user-param
exiftool -userparam a=5 -s -a $IMAGES/Canon.jpg | grep -i userparam
exiftool -userparam a=5 -p '$a $make' $IMAGES/Canon.jpg
exiftool -userparam 'a^=' -p '[$a] $make' $IMAGES/Canon.jpg
exiftool -userparam 'myparam=xyz' -if '$myparam eq "xyz"' -s -make -userparam:all $IMAGES/Canon.jpg

### echo
exiftool -echo hello -echo2 world -echo3 'status ${status}' -echo4 'done ${STATUS}' -s -make $IMAGES/Canon.jpg nosuch.jpg

### echo-only
exiftool -echo hello; echo $?
exiftool -echo 'a\nb' -echo2 '$x' ; echo $?

### progress
exiftool -progress -s -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg
exiftool -progress -q -s -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg

### progress-title
exiftool -progress:'%f %p%% %r %5b' -s -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg | cat -v
exiftool -progress2 -s -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Sony.jpg

### quiet
exiftool -q -s -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg

### two-files
exiftool -s -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg

### use-module
exiftool -use MWG -s -a -G1 -mwg:all $IMAGES/XMP.jpg; echo $?
exiftool -use NoSuch -s -make $IMAGES/XMP.jpg 2>&1 | head -1; echo $?
exiftool -use bad-name -s -make $IMAGES/XMP.jpg; echo $?

### fast-levels
for o in -fast -fast2 -fast3 -fast4 -fast5; do echo "[$o]"; exiftool $o -s -make -filetype -imagewidth $IMAGES/Canon.jpg; done

### trailing-spaces
exiftool -s "-make " $IMAGES/Canon.jpg; echo $?

### tag-with-newline
exiftool -s "-make
" $IMAGES/Canon.jpg; echo $?

### invalid-tag-name
exiftool -s '-ma$ke' $IMAGES/Canon.jpg; echo $?
exiftool -s '-ma ke' $IMAGES/Canon.jpg; echo $?
exiftool -s '-exif::make' $IMAGES/Canon.jpg; echo $?

### conflicting-formats
exiftool -j -X -make $IMAGES/Canon.jpg; echo $?
exiftool -X -j -make $IMAGES/Canon.jpg; echo $?
exiftool -csv -j -make $IMAGES/Canon.jpg; echo $?
exiftool -h -j -make $IMAGES/Canon.jpg; echo $?
exiftool -csv -X -make $IMAGES/Canon.jpg; echo $?

### warnings
exiftool -s -warning -a $IMAGES/ExifTool.jpg
exiftool -m -s -warning -a $IMAGES/ExifTool.jpg
exiftool -api 'nowarning=IPTC' -s -warning -a $IMAGES/ExifTool.jpg

### error-file
printf 'x' > bad.jpg; exiftool bad.jpg --system:all -s; echo $?
printf '' > empty.jpg; exiftool empty.jpg --system:all -s; echo $?
exiftool -make bad.jpg empty.jpg; echo $?
exiftool -j bad.jpg empty.jpg --system:all; echo $?

### stdin-file
exiftool -s -make -directory -filename -filesize - < $IMAGES/Canon.jpg; echo $?
cat $IMAGES/Canon.jpg | exiftool -s -make -filename -; echo $?
exiftool -s -fast -make - - < $IMAGES/Canon.jpg; echo $?

### null-tag-values
exiftool -s -usercomment -make $IMAGES/Canon.jpg | od -c | head

### option-without-argument-in-command
cp $IMAGES/Canon.jpg a.jpg
for o in -p -geotag -if -w -o; do
  exiftool -s3 -make a.jpg $o -execute -s3 -model a.jpg; echo "$o $?"; ls
  exiftool -make a.jpg $o -execute -model a.jpg -common_args -s3; echo "$o $?"; ls
done

### charset-errors
for c in FOO FOO=x FOO=Latin2 exif= exif=foo ExifTool=Latin2 EXIF=Latin2 =; do
  exiftool -s3 -charset $c -make $IMAGES/Canon.jpg; echo "$c $?"
done
