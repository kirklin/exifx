# Print formats (-p) and conditions (-if).

### p-string
exiftool -p '$filename has date $dateTimeOriginal' $IMAGES/Canon.jpg $IMAGES/Nikon.jpg; echo $?

### p-minus
exiftool -p- '$make,' -q $IMAGES/Canon.jpg $IMAGES/Nikon.jpg; echo $?

### p-file
printf '#[HEAD]head $filename\n#[BODY]body $make $model\n#[TAIL]tail\n# comment\nline $iso\n' > a.fmt
exiftool -p a.fmt $IMAGES/Canon.jpg $IMAGES/Nikon.jpg; echo $?

### p-missing-file
exiftool -p nosuch.fmt $IMAGES/Canon.jpg; echo $?

### p-missing-tag
exiftool -p '$nosuch | $make' $IMAGES/Canon.jpg; echo $?
exiftool -f -p '$nosuch | $make' $IMAGES/Canon.jpg; echo $?
exiftool -m -p '$nosuch | $make' $IMAGES/Canon.jpg; echo $?
exiftool -q -p '$nosuch | $make' $IMAGES/Canon.jpg; echo $?
exiftool -q -q -p '$nosuch | $make' $IMAGES/Canon.jpg; echo $?

### p-if-section
printf '#[HEAD]h\n#[IF]$model$iso\n#[BODY]$filename $model\n#[TAIL]t\n' > a.fmt
exiftool -p a.fmt $IMAGES/Canon.jpg $IMAGES/Writer.jpg $IMAGES/Nikon.jpg; echo $?

### p-sections
printf '#[HEAD]h\n#[SECT]== $make ==\n#[ENDS]-- $make --\n#[BODY]$filename\n#[TAIL]t\n' > a.fmt
exiftool -p a.fmt $IMAGES/Canon.jpg $IMAGES/CanonRaw.cr2 $IMAGES/Nikon.jpg; echo $?

### p-expressions
exiftool -p '${make;tr/a-z/A-Z/} ${model;s/ .*//} ${iso;$_ *= 2} ${datetimeoriginal;DateFmt("%Y")}' $IMAGES/Canon.jpg; echo $?
exiftool -p '${make;$_=undef} x' $IMAGES/Canon.jpg; echo $?
exiftool -p '${make;die "oops\n"} x' $IMAGES/Canon.jpg; echo $?
exiftool -p '${make;foo(} x' $IMAGES/Canon.jpg; echo $?

### p-lists
exiftool -p '$keywords' $IMAGES/IPTC.jpg
exiftool -p '${keywords@}' $IMAGES/IPTC.jpg
exiftool -p '${keywords@;$_ = uc}' $IMAGES/IPTC.jpg
exiftool -sep ' + ' -p '$keywords' $IMAGES/IPTC.jpg
exiftool -p '${keywords;NoDups}' $IMAGES/IPTC.jpg

### p-specials
exiftool -p '$$make $/x ${filename}y $filename: $exif:make $ifd0:model $orientation# $orientation' $IMAGES/Canon.jpg

### p-groups
exiftool -p '$exif:all' $IMAGES/Canon.jpg
exiftool -p '${exif:*date*}' $IMAGES/Canon.jpg
exiftool -s -p '$all' $IMAGES/Writer.jpg | head -c 200

### p-with-w
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg; printf '#[HEAD]h\n$make\n#[TAIL]t\n' > a.fmt
exiftool -p a.fmt -w txt a.jpg b.jpg; echo $?
exiftool -p a.fmt -w+ all%0f.txt a.jpg b.jpg; echo $?

### p-several
printf 'one $make\n' > a.fmt; printf 'two $model\n' > b.fmt
exiftool -p a.fmt -p b.fmt -p 'three $iso' $IMAGES/Canon.jpg

### p-no-newline
printf '$make' > a.fmt; exiftool -p a.fmt $IMAGES/Canon.jpg $IMAGES/Nikon.jpg | od -c

### p-crlf
printf '$make\r\n#[TAIL]t\r\n' > a.fmt; exiftool -p a.fmt $IMAGES/Canon.jpg | od -c

### p-documents
exiftool -ee -p '$filename $docnum $createdate' $IMAGES/QuickTime.mov; echo $?

### p-fmt-gpx
exiftool -p $CORPUS/fmt_files/gpx.fmt $IMAGES/GPS.jpg $IMAGES/Canon.jpg; echo $?

### p-fmt-kml
exiftool -p $CORPUS/fmt_files/kml.fmt $IMAGES/GPS.jpg; echo $?

### p-fmt-gpx-wpt
exiftool -p $CORPUS/fmt_files/gpx_wpt.fmt $IMAGES/GPS.jpg; echo $?

### p-date
exiftool -d '%d.%m.%Y' -p '$createdate ${createdate#} ${createdate;ShiftTime("1:0:0 0")}' $IMAGES/Canon.jpg

### p-stdin
printf 'x $make\n' | exiftool -p - $IMAGES/Canon.jpg; echo $?

### if-simple
exiftool -if '$make eq "Canon"' -s -model $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Writer.jpg; echo $?
exiftool -if '$iso > 100' -s -iso $IMAGES/Canon.jpg $IMAGES/Nikon.jpg; echo $?
exiftool -if '0' -s -iso $IMAGES/Canon.jpg; echo $?

### if-several
exiftool -if '$make' -if '$iso' -s -iso -make $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Writer.jpg; echo $?

### if-defined
exiftool -if 'not $make' -s -filename $IMAGES/Canon.jpg $IMAGES/Writer.jpg; echo $?
exiftool -if 'defined $make' -s -filename $IMAGES/Canon.jpg $IMAGES/Writer.jpg; echo $?
exiftool -m -if 'not defined $make' -s -filename $IMAGES/Canon.jpg $IMAGES/Writer.jpg; echo $?

### if-error
exiftool -if '$make eq' -s -filename $IMAGES/Canon.jpg; echo $?
exiftool -v0 -if '$make eq' -s -filename $IMAGES/Canon.jpg; echo $?
exiftool -v -if '$make == 1' -s -filename $IMAGES/Canon.jpg 2>&1 | head -3; echo $?

### if-verbose
exiftool -v0 -if '$make eq "Nikon"' -s -filename $IMAGES/Canon.jpg; echo $?

### if-fast
exiftool -if2 '$filetype eq "JPEG"' -s -filetype -make $IMAGES/Canon.jpg; echo $?
exiftool -if5 '$filename =~ /^C/' -s -filename $IMAGES/Canon.jpg $IMAGES/Nikon.jpg; echo $?

### if-regex
exiftool -if '$model =~ /REBEL/ and $exif:iso' -s -model $IMAGES/Canon.jpg $IMAGES/Nikon.jpg; echo $?
exiftool -if '$make =~ /^(canon|nikon)/i' -p '$make' $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Sony.jpg; echo $?

### if-end
exiftool -if '$filename ne "Nikon.jpg" or End' -s -filename $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Sony.jpg; echo $?

### if-ok
exiftool -if '0' -s -make $IMAGES/Canon.jpg -execute -if '$ok' -s -model $IMAGES/Canon.jpg; echo $?
exiftool -s -make $IMAGES/Canon.jpg -execute -if '$ok' -s -model $IMAGES/Canon.jpg; echo $?

### if-numeric
exiftool -if '$orientation# == 1' -s -orientation $IMAGES/Canon.jpg; echo $?
exiftool -n -if '$orientation == 1' -s -orientation $IMAGES/Canon.jpg; echo $?

### if-with-writing
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg
exiftool -if '$make eq "Canon"' -artist=x a.jpg b.jpg; echo $?
exiftool -T -filename -artist a.jpg b.jpg

### print-in-expressions
# (the output of an expression, of another program and of exiftool must be in the right order)
cp $IMAGES/Nikon.jpg a.jpg; cp $IMAGES/Canon.jpg b.jpg; cp $IMAGES/Sony.jpg c.jpg
exiftool -if 'print "p\n"' -make a.jpg b.jpg
exiftool -p '${model;print "x\n"; system "echo other"; $_ = qx(echo result)}' a.jpg b.jpg
exiftool -p '${make;$_ = $advFmtSelf->GetValue("Model")}' a.jpg b.jpg

### exit-in-expressions
cp $IMAGES/Nikon.jpg a.jpg; cp $IMAGES/Canon.jpg b.jpg; cp $IMAGES/Sony.jpg c.jpg
exiftool -p '${model;exit if /DIG/}' a.jpg b.jpg c.jpg; echo "status $?"
exiftool -p '${model;print "x\n"; exit 5 if /DIG/}' -w txt a.jpg b.jpg c.jpg; echo "status $?"; ls
exiftool -make a.jpg -execute -if 'exit 3' b.jpg -execute -model b.jpg; echo "status $?"

### print-format-references-like-sed
# (Perl knows \1 in replacements, but warns about it)
for e in 's/(\w+) (\w+)/\2 \1/' 's/(\w+) (\w+)/\U\2\E \1 \3/' 's/(a)/\10/' 's/(a)/\18/' 's/(a)/\9x/' 's/(a)/\\1/' "s'(a)'\\1'" 's/(a)/\1[0]/' 's/(a)/\1_x/' \
         's/(a)/length "\1"/e' 's/(a)/ref \1/e' 's,a,b,' 's,(a),\1\1,g;s;b;c;' 'tr,a,b,' 'y;a;b;' '$_=q,a,' '$_=join "|",qw;a b;' 'my %h=(s=>5,y=>6);$_=$h{s}.$h{y}'; do
    exiftool -p "\${model;$e}" $IMAGES/Canon.jpg
done

### print-format-escapes
for e in 's/a/\d/' '$_="\y\_\-"' '$_=length "\xg\x1 \x"' '$_="\x{4g}1"' '$_="a\Eb"' '$_="\Ua\E\E"' 'tr/\d\s//d' 'tr/a\-n/b_x/' '$_.="\8\9"' 's/\Ea/x/'; do
    exiftool -p "\${model;$e}" -if "\$_ = '$e'; 1" $IMAGES/Canon.jpg
done
exiftool -v0 -if '$make eq "\Canon"' -make $IMAGES/Canon.jpg; exiftool -v0 -if '$make eq "Ca\non"' -make $IMAGES/Canon.jpg; exiftool -v0 -if '"$make\d"' -make $IMAGES/Canon.jpg

### print-format-date-without-argument
for e in DateFmt 'DateFmt()' '$_=5;DateFmt()' 'DateFmt("%Y",5)' 'DateFmt "%Y"' 'DateFmt "%Y"."-%m"' 'DateFmt("")' 'DateFmt undef' 'DateFmt "%Y";s/^/in /'; do
    exiftool -p "\${createdate;$e}" $IMAGES/Canon.jpg
done
