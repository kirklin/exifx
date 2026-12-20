# Which files are processed: directories, extensions, order, and other sources.

### directory
mkdir d; cp $IMAGES/Canon.jpg d/a.jpg; exiftool -s -make -filename d; echo $?

### directory-types
mkdir d; cp $IMAGES/Canon.jpg d/a.jpg; echo hi > d/b.xyz; echo hi > d/c.txt; exiftool -s -make -filename -fileorder filename d; echo $?

### directory-empty
mkdir d; exiftool d; echo $?
exiftool -q d; echo $?

### directory-recursive
mkdir -p d/e/f d/.g; for i in d/a d/e/b d/e/f/c d/.g/h; do cp $IMAGES/Canon.jpg $i.jpg; done
exiftool -s -fileorder filename -filename -make -r d; echo $?
exiftool -s -fileorder filename -filename -r. d; echo $?
exiftool -s -fileorder filename -filename d; echo $?

### ignore-directories
mkdir -p d/e/f d/x; for i in d/a d/e/b d/e/f/c d/x/h; do cp $IMAGES/Canon.jpg $i.jpg; done
exiftool -s -fileorder filename -filename -r -i e d; echo $?
exiftool -s -fileorder filename -filename -r -i f -ignore x d; echo $?
exiftool -s -fileorder filename -filename -r -i d/x d; echo $?

### ignore-hidden
mkdir -p d/.h; for i in d/a d/.b d/.h/c; do cp $IMAGES/Canon.jpg $i.jpg; done
exiftool -s -fileorder filename -filename -r. -i HIDDEN d; echo $?
exiftool -s -fileorder filename -filename -r. d; echo $?

### ignore-symlinks
mkdir -p d/e o; cp $IMAGES/Canon.jpg d/a.jpg; cp $IMAGES/Canon.jpg o/b.jpg; ln -s ../o d/link
exiftool -s -fileorder filename -filename -r d; echo $?
exiftool -s -fileorder filename -filename -r -i SYMLINKS d; echo $?

### extensions
mkdir d; for e in jpg jpeg JPG tif txt xyz; do cp $IMAGES/Writer.jpg d/$e.$e; done; cp $IMAGES/Writer.jpg d/noext
for o in '-ext jpg' '-ext JPG' '-ext .jpg' '-ext tif -ext jpeg' '--ext jpg' '-ext + -ext xyz' '-ext+ xyz' '-ext *' '--ext tif -ext *' '-extension xyz' '-ext txt --ext tif' '-ext ""'; do
  echo "[$o]"; eval "exiftool -s3 -fileorder filename -filename $(echo "$o" | sed 's/\*/"*"/g') d"; echo $?
done

### extension-of-file
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/Writer.jpg a.tif
exiftool -ext jpg -s -filename a.jpg a.tif; echo $?
exiftool -ext jpg -s -filename a.tif; echo $?
exiftool -ext jpg -v0 -s -filename a.jpg a.tif; echo $?
exiftool -ext jpg -s -filename nosuch.tif; echo $?

### list-directories
mkdir -p d/e; cp $IMAGES/Canon.jpg d/a.jpg
exiftool -list_dir -s -filename -filetype -directory d d/e; echo $?

### file-order
mkdir d; cp $IMAGES/Canon.jpg d/c.jpg; cp $IMAGES/Nikon.jpg d/a.jpg; cp $IMAGES/Sony.jpg d/b.jpg
for o in '-fileorder make' '-fileorder -make' '-fileorder datetimeoriginal#' '-fileorder iso# -fileorder make' '-fileorder2 filetype -fileorder -filename' '-fileorder nosuch -fileorder filename'; do
  echo "[$o]"; exiftool $o -T -filename -make d
done

### file-order-numbers
for i in 1 2 10 20 3; do cp $IMAGES/Writer.jpg $i.jpg; exiftool -q -overwrite_original -rating=$i $i.jpg; done
exiftool -fileorder rating -T -filename -rating .
exiftool -fileorder -rating -T -filename -rating .

### wildcards
for i in a1 a2 b1; do cp $IMAGES/Writer.jpg $i.jpg; done
exiftool -s -filename 'a*.jpg'; echo $?

### source-file
mkdir s; cp $IMAGES/Canon.jpg s/a.jpg; cp $IMAGES/Nikon.jpg a.jpg; cp $IMAGES/Sony.jpg b.jpg
exiftool -srcfile 's/%f.jpg' -T -make -filename -directory a.jpg b.jpg; echo $?
exiftool -srcfile 's/%f.jpg' -srcfile @ -T -make -filename a.jpg b.jpg; echo $?
exiftool -srcfile 's/%f.%e' -p '$filename $originalfilename $originaldirectory' a.jpg

### alternate-files
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg
exiftool -file1 b.jpg -p '$make | $file1:make | $file1:model' a.jpg; echo $?
exiftool -file1 b.jpg -s -G8 -make -file1:make a.jpg; echo $?
exiftool -file2 '%f.xmp' -s -G8 -make a.jpg; echo $?

### alternate-file-name-from-tags
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg Canon.jpg
exiftool -file1 '$make.jpg' -p '$make | $file1:make' a.jpg; echo $?

### efile
cp $IMAGES/Canon.jpg a.jpg; echo x > b.jpg
exiftool -q -efile err.txt -if '$make' -s -make a.jpg b.jpg nosuch.jpg; echo $?
exiftool -q -efile2 fail.txt -if '$make' -s -make a.jpg b.jpg; echo $?

### efile-levels
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Writer.jpg b.jpg
exiftool -q -efile3 all.txt -efile4 same.txt -efile8 ok.txt -if '$make' -artist=x a.jpg b.jpg nosuch.jpg; echo $?
exiftool -q -efile! all.txt -s -make nosuch2.jpg; echo $?

### gzip
cp $IMAGES/Canon.jpg a.jpg; gzip -n a.jpg; exiftool -z -s -make -filename a.jpg.gz; echo $?
exiftool -s -filetype a.jpg.gz

### current-directory
cp $IMAGES/Canon.jpg a.jpg; exiftool -s -make -filename -directory .
exiftool -s -filename -directory ./a.jpg

### sequence-numbers
mkdir d e; for i in d/a d/b e/c; do cp $IMAGES/Writer.jpg $i.jpg; done
exiftool -fileorder filename -fileorder directory -p '$filename ${filesequence}' d e

### many-files
mkdir d; for i in 1 2 3; do cp $IMAGES/Canon.jpg d/$i.jpg; done
exiftool -s -make -fileorder filename d d/1.jpg
exiftool -q -s -make -fileorder filename d

### directory-with-line-break
# (the script can't separate the name of a file from this directory)
d='d
e'; mkdir "$d"; cp $IMAGES/Canon.jpg "$d/a.jpg"
exiftool -w .txt -make "$d/a.jpg"; echo $?
exiftool -make -s3 -srcfile %d%f.mie "$d/a.jpg"; echo $?
exiftool -make -file1 %d%f.mie "$d/a.jpg"; echo $?
exiftool -make -diff %d%f.mie "$d/a.jpg"; echo $?
exiftool -tagsfromfile %d%f.mie -artist "$d/a.jpg"; echo $?
exiftool '-comment<=%d%f.txt' "$d/a.jpg"; echo $?
exiftool -artist=x -o %d%f_x.jpg "$d/a.jpg"; echo $?
exiftool '-testname=%f_x.jpg' "$d/a.jpg"; echo $?
exiftool -filename=b.jpg "$d/a.jpg"; echo $?
exiftool -directory=f "$d"/*; echo $?; ls . "$d" f

### names-with-line-breaks
n='abc
'; cp $IMAGES/Canon.jpg "$n"; exiftool -w %f_x.txt -make "$n"; echo $?
m='a
b.jpg'; cp $IMAGES/Canon.jpg "$m"; exiftool -w .txt -make "$m"; echo $?
exiftool -directory=x "$m"; echo $?; exiftool -filename=c.jpg "x/$m"; echo $?; ls . x

### json-argument-with-line-break
# (only the first line is read as JSON, the others are part of the file name)
e() { exiftool "$@"; echo $?; }
e '@JSON:{"a":1,
"b":2}'
e -j '@JSON:{"a":1}
{"b":2}'
e -csv '@JSON:{"a":1}
x' '@JSON:{"b":1}'
e -s -G1 '@JSON:{"XMP:Title":"t","List":[1,2],"Struct":{"a":1}}' -struct
e '@JSON:'
e '@JSON:[1]'

### standard-input-again
# (a file is read from the position of the last command, but from its start when it is needed again)
{ cat $IMAGES/Canon.jpg; head -c 100000 /dev/zero; cat $IMAGES/Nikon.jpg; } >x
e() { exiftool "$@" <x; echo $?; }
e -make -filetype - -
e -make -filetype - -execute -make -filetype -
e -make -if '$make' - -
e -s -make - -execute '-Title<Make' - >out
exiftool -title -make out
wc -c <out
{ cat x; } | exiftool -s -make - -execute '-Title<Make' - >out2
wc -c <out2
e '-Title<Make' - >out3
exiftool -title -make out3

### absolute-paths
mkdir -p d/sub; cp $IMAGES/Writer.jpg d/a.jpg; ln -s d e; ln -s ../nofile d/l; ln -s d/a.jpg f.jpg; ln -s loop loop
ln -s "$PWD/d/sub/../a.jpg" g.jpg
p='${filepath;s(.*/(work|perl|exifx|[^/]*)(?=/(d|e|f|g|l|nofile)))()}'
exiftool -p "$p" d/a.jpg e/a.jpg e/../d/./a.jpg f.jpg g.jpg d//a.jpg d/sub/..//a.jpg
printf 'SourceFile,Title\ne/a.jpg,x\nd/l,y\nnofile,z\nnodir/a,z\nnodir/,z\nloop,z\n' >x.csv
exiftool -v2 -csv=x.csv g.jpg | sed "s|full path: '.*/\(d/\)*|full path: '\1|" | sort
exiftool -title -s3 d/a.jpg
exiftool -v3 -o new.mie nodir/ | grep Path

### standard-input-csv-without-line-break
cp $IMAGES/Canon.jpg a.jpg
for t in 'SourceFile,Artist' 'a b,Artist' 'SourceFile,a b' '\0\0,Artist' '' ',' ; do
    printf "$t" > x.csv
    echo "--- $t"; exiftool -csv=x.csv a.jpg; exiftool -csv=- a.jpg < x.csv; cat x.csv | exiftool -csv=- a.jpg
done
exiftool -csv=- a.jpg < $IMAGES/Writer.jpg

### files-names-of-the-standard-streams
# (Perl uses the standard input or output for a name that starts with a minus and a space or colon)
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg; cp b.jpg '- x.jpg'
exiftool -o '- y.jpg' -title=1 a.jpg | exiftool -title -
exiftool -o '-:y.jpg' -title=2 a.jpg | exiftool -title -
exiftool -srcfile '- x.jpg' -make a.jpg < a.jpg
exiftool -diff '- x.jpg' -make b.jpg < a.jpg
exiftool -w '- %f.txt' -make a.jpg
exiftool -W '- %f.txt' -make a.jpg
echo -make | exiftool -@ '- x' a.jpg
echo -make | exiftool -@ '-:x' a.jpg
echo '[$make]' | exiftool -p '- x' a.jpg
echo hi | exiftool '-comment<=- x' -o - a.jpg | exiftool -comment -
printf 'SourceFile,Comment\na.jpg,x\n' | exiftool -csv='- x' a.jpg; exiftool -comment a.jpg
exiftool -efile '- x' missing.jpg
exiftool -list -w '- x' | head -n 1
ls
