# Tags of the file system: names, directories, links, permissions, owners and dates.

### system-names
cp $IMAGES/Writer.jpg a.jpg; cp a.jpg b.jpg; cp a.jpg c.jpg; mkdir new
exiftool -FileName=x.jpg a.jpg; echo $?
exiftool -FileName=x.jpg b.jpg; echo $?
exiftool -FileName=b.jpg b.jpg; echo $?
exiftool -FileName=new/y.jpg b.jpg; echo $?
exiftool -Directory=new c.jpg; echo $?
exiftool -Directory=new c.jpg; echo $?
exiftool -Directory=new/ new/c.jpg; echo $?
exiftool -Directory=other/deep/dir -FileName=z.jpg x.jpg; echo $?
exiftool -FileName=.. -Directory=new new/y.jpg; echo $?
exiftool -Directory= -FileName= new/y.jpg; echo $?
find . | sort

### system-names-from-tags
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg; cp $IMAGES/Writer.jpg c.jpg
exiftool '-FileName<${Model}.%e' -d %Y . -ext jpg; echo $?
exiftool '-Directory<Make' '-FileName<ISO' .; echo $?
exiftool '-FileName<$FileName%-c.%e' . -r
exiftool '-FileName<DateTimeOriginal' '-FileName<CreateDate' '-Directory<${Make}/${Model}' -d %Y/%m/%d_%H%%-.3nc.%%le . -r; echo $?
exiftool -r '-FileName<%f_$ImageSize.%ue' '-Directory<%d/$Orientation' .; echo $?
find . | sort

### system-names-with-changes
# The file is written and gets a new name
cp $IMAGES/Writer.jpg a.jpg; cp a.jpg b.jpg; cp a.jpg c.jpg; cp a.jpg d.jpg
exiftool -Artist=x -FileName=a2.jpg a.jpg; echo $?
exiftool -Artist=x -FileName=b2.jpg -overwrite_original b.jpg; echo $?
exiftool -Artist=x -FileName=c2.jpg -o out/c3.jpg c.jpg; echo $?
exiftool -Artist=x -Directory=sub -o %f_4.%e c.jpg; echo $?
exiftool -FileName=c5.jpg -o out/c5.jpg c.jpg; echo $?
exiftool -Artist=x -FileName=a2.jpg d.jpg; echo $?
exiftool -Artist=x -FileName=a2.jpg -overwrite_original d.jpg; echo $?
exiftool -Artist=x -FileName=d9.jpg -overwrite_original_in_place d.jpg; echo $?
exiftool -s -s -s -r -p '$Directory/$FileName $Artist' . 2>&1 | sort
find . | sort

### system-test-names
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg b.jpg; mkdir new; cp a.jpg new
exiftool -TestName=new/a.jpg a.jpg; echo $?
exiftool -TestName=x%-c.%e a.jpg b.jpg new/a.jpg; echo $?
exiftool '-TestName<${Make}_$ISO.%e' -v a.jpg b.jpg; echo $?
exiftool '-TestName<$Model/%f_$NoSuchTag' a.jpg b.jpg; echo $?
exiftool -TestName=$(printf 'x\377\344.jpg') a.jpg; echo $?
exiftool -TestName=y.jpg -FileName=z.jpg -Artist=x a.jpg; echo $?
exiftool -TestName=new/ a.jpg b.jpg; echo $?
find . | sort

### system-links
cp $IMAGES/Writer.jpg a.jpg; mkdir new
exiftool -HardLink=b.jpg a.jpg; echo $?
exiftool -HardLink=b.jpg a.jpg; echo $?
exiftool -SymLink=c.jpg a.jpg; echo $?
exiftool -SymLink=c.jpg a.jpg; echo $?
exiftool -SymLink=new/d.jpg -HardLink=new/e.jpg -v2 a.jpg; echo $?
exiftool -HardLink=f.jpg -FileName=g.jpg -Artist=x a.jpg; echo $?
exiftool -SymLink=dir/deep/h.jpg g.jpg; echo $?
exiftool -SymLink=%d/i.jpg $PWD/g.jpg | sed "s|$PWD|DIR|g"
exiftool -FileName=j.jpg c.jpg; echo $?
exiftool -s -s -s -r -p '$Directory/$FileName $Artist $HardLinkCount $SymLink' -m . 2>&1 | sort
ls -F . new dir/deep

### system-permissions
cp $IMAGES/Writer.jpg a.jpg; cp a.jpg b.jpg; cp a.jpg c.jpg
exiftool -FilePermissions=600 a.jpg; echo $?
exiftool -FilePermissions=rwxr-x--x b.jpg; echo $?
exiftool -FilePermissions=0444 -Artist=x c.jpg; echo $?
exiftool -s -FilePermissions a.jpg b.jpg c.jpg c.jpg_original
exiftool -FilePermissions#=0644 -v2 a.jpg
exiftool -FilePermissions=-rw-rw-rw- b.jpg
exiftool -FilePermissions=xyz a.jpg; echo $?
exiftool -FilePermissions=999 a.jpg; echo $?
exiftool -FilePermissions= a.jpg; echo $?
exiftool '-FilePermissions<b.jpg' a.jpg; echo $?
exiftool -tagsFromFile b.jpg -FilePermissions -FileModifyDate a.jpg; echo $?
exiftool -Artist=y -FilePermissions=rwx------ -overwrite_original a.jpg b.jpg
exiftool -Artist=z a.jpg; exiftool -Artist=z -overwrite_original_in_place b.jpg; exiftool -Artist=z -o d.jpg b.jpg
exiftool -s -FilePermissions a.jpg a.jpg_original b.jpg c.jpg d.jpg
chmod 000 a.jpg; exiftool -s -FilePermissions a.jpg; exiftool -FilePermissions=644 a.jpg; exiftool -s -FilePermissions a.jpg

### system-owner
cp $IMAGES/Writer.jpg a.jpg
exiftool -FileUserID=$(id -u) -FileGroupID=$(id -g) a.jpg; echo $?
exiftool -FileUserID=$(id -un) -FileGroupID=$(id -gn) -v2 a.jpg | sed "s/$(id -un)/USER/; s/$(id -gn)/GROUP/; s/$(id -u)/UID/; s/$(id -g)/GID/"
exiftool -FileUserID=no_such_user a.jpg; echo $?
exiftool -FileGroupID=no_such_group a.jpg; echo $?
exiftool -FileUserID= -FileGroupID= a.jpg; echo $?
exiftool -FileUserID=0 a.jpg; echo $?
exiftool -FileUserID=-1 a.jpg; echo $?

### system-dates
cp $IMAGES/Canon.jpg a.jpg; cp a.jpg b.jpg; cp a.jpg c.jpg; cp a.jpg d.jpg
exiftool '-FileModifyDate=2020:02:29 12:34:56' a.jpg; echo $?
exiftool '-FileModifyDate=2020:02:29 12:34:56+05:30' b.jpg; echo $?
exiftool '-FileModifyDate<DateTimeOriginal' c.jpg; echo $?
exiftool '-FileModifyDate=2020:02:29 12:34:56Z' -Artist=x d.jpg; echo $?
exiftool -s -FileModifyDate . -ext jpg
exiftool -FileModifyDate+=1:30 a.jpg; exiftool -FileModifyDate-=1:0:0 0 b.jpg; exiftool '-FileModifyDate+=0:1:0 0:0:0' c.jpg
exiftool -FileModifyDate+=1 -v2 d.jpg; exiftool -s -FileModifyDate . -ext jpg
exiftool -FileModifyDate-=1 -Artist=y -overwrite_original d.jpg; exiftool -s -FileModifyDate d.jpg
exiftool -Artist=z -P d.jpg; exiftool -Artist=w -P -overwrite_original_in_place c.jpg; exiftool -s -FileModifyDate c.jpg d.jpg
exiftool -P -FileModifyDate=2001 d.jpg; echo $?; exiftool -s -FileModifyDate d.jpg
exiftool -FileModifyDate=x d.jpg; echo $?; exiftool '-FileModifyDate=2020:13:41 12:00:00' d.jpg; echo $?
exiftool -FileModifyDate= d.jpg; echo $?; exiftool '-FileModifyDate=2020:02:29' d.jpg; echo $?
exiftool -FileModifyDate='1960:01:02 03:04:05' d.jpg; echo $?; exiftool -s -FileModifyDate d.jpg
exiftool '-FileModifyDate<FileName' d.jpg; echo $?
exiftool '-FileAccessDate=2020:02:29 12:34:56' '-FileInodeChangeDate=2020:02:29 12:34:56' d.jpg; echo $?
exiftool '-FileCreateDate=2020:02:29 12:34:56' d.jpg > /dev/null; echo $?
exiftool -FileModifyDate='2020:01:02 03:04:05' -globalTimeShift 1 d.jpg; exiftool -s -FileModifyDate -globalTimeShift 1 d.jpg

### system-other-files
# System tags of files with types that can't be written, and of files that don't exist
printf text > a.txt; printf x > b.xyz; cp $IMAGES/Writer.jpg c.jpg
exiftool -FileModifyDate='2020:01:02 03:04:05' a.txt b.xyz; echo $?
exiftool -FileName=%f_1.%e a.txt b.xyz; echo $?
exiftool -FileModifyDate='2020:01:02 03:04:05' -Artist=x a_1.txt b_1.xyz c.jpg; echo $?
exiftool -FilePermissions=600 -FileName=no.txt no.jpg a_1.txt; echo $?
exiftool -s -FileModifyDate -FilePermissions .
exiftool -FileName=q.txt -o r.txt no.txt; echo $?
exiftool -all= -FileName=s.txt no.txt; echo $?
exiftool -System:all= c.jpg; echo $?
exiftool -tagsFromFile c.jpg -System:all d.jpg; echo $?
find . | sort

### messages-that-are-not-text
printf "<x:xmpmeta xmlns:x='adobe:ns:meta/' x:\377\376tk='x'>\n<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\n<rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/'><dc:source>a</dc:source></rdf:Description></rdf:RDF></x:xmpmeta>" > a.xmp
exiftool -Title=x a.xmp; echo $?
exiftool -Title=x -m a.xmp; echo $?
printf '~\20\4\0000MIE~\40\2\1\377\377a~\40\2\1\377\344b~\42\3\2\377\345cxy~\0\0\0' > a.mie
exiftool -a -v2 a.mie | grep -v '^  File'; exiftool -a -u -s -G1 --System:all a.mie
exiftool -Artist=x -v2 a.mie; echo $?; exiftool -a -u -s -G1 --System:all a.mie
exiftool -charset $(printf 'x\377') -ver a.mie 2>&1 | head -2; exiftool -api NoWarning=$(printf '(\377') -ver a.mie 2>&1 | head -2

### system-names-with-nul
# A NUL character ends the name for the system
for n in 1 2 3 4 5; do cp $IMAGES/Writer.jpg a$n.jpg; done
printf 'x\0y.jpg' > name.bin
printf 'd\0y/' > dir.bin
printf 'a5.jpg\0' > end.bin
printf '\0' > nul.bin
exiftool '-FileName<=name.bin' a1.jpg
exiftool '-Directory<=dir.bin' a2.jpg
exiftool '-Comment<=name.bin' a3.jpg
exiftool '-FileName<Comment' a3.jpg
exiftool '-FileName<=nul.bin' a4.jpg
exiftool '-Geosync<=name.bin' a5.jpg
exiftool '-Geosync<=end.bin' a5.jpg
find . -type f | sort
