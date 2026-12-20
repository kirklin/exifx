# Copying tags from other files (-tagsFromFile, -addTagsFromFile, -srcfile, -file1...).

### copy-several-sources
# Each file has its own tags, and the later ones win
cp $IMAGES/Writer.jpg a.jpg
exiftool -o b.jpg -tagsFromFile $IMAGES/Canon.jpg -Make -Model -tagsFromFile $IMAGES/Nikon.jpg -Model -ISO a.jpg
exiftool -o c.jpg -tagsFromFile $IMAGES/Canon.jpg -EXIF:all -addTagsFromFile $IMAGES/Nikon.jpg -Make a.jpg
exiftool -o d.jpg -tagsFromFile $IMAGES/Canon.jpg -XMP:Subject'<'Make -addTagsFromFile $IMAGES/Nikon.jpg '-XMP:Subject<Make' a.jpg
exiftool -o e.jpg -tagsFromFile $IMAGES/Canon.jpg '-XMP:Subject<Make' -tagsFromFile $IMAGES/Nikon.jpg '-XMP:Subject<Make' a.jpg
exiftool -o f.jpg -Artist=x -tagsFromFile $IMAGES/ExifTool.jpg -Artist -Copyright -Copyright=y a.jpg
exiftool -o g.jpg -tagsFromFile $IMAGES/ExifTool.jpg -Artist= -EXIF:all --Make -Comment=z a.jpg
exiftool -a -G1 -s -IFD0:all -XMP:all -ISO -Comment b.jpg c.jpg d.jpg e.jpg f.jpg g.jpg

### copy-from-itself
cp $IMAGES/ExifTool.jpg a.jpg
exiftool -o b.jpg '-XMP:all<EXIF:all' a.jpg
exiftool -o c.jpg -all= -tagsFromFile @ -all:all -unsafe a.jpg
exiftool -o d.jpg -EXIF:all= -tagsFromFile @ -EXIF:all --IFD1:all a.jpg
exiftool -o e.jpg -all= '-Comment<$Make $Model $FileName' a.jpg
exiftool -o f.jpg -tagsFromFile @ '-Artist<${Make;s/a/b/g}' '-Copyright<FileName' a.jpg
exiftool -a -G1 -s b.jpg --System:all
exiftool -a -G1 -s c.jpg --System:all
exiftool -a -G1 -s d.jpg --System:all
exiftool -a -G1 -s e.jpg f.jpg -Comment -Artist -Copyright

### copy-name-formats
# The name of the source is made from the name of the file
mkdir src out
cp $IMAGES/Canon.jpg src/a.jpg; cp $IMAGES/Nikon.jpg src/b.jpg
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/Writer.jpg b.jpg; cp $IMAGES/Writer.jpg c.jpg
exiftool -tagsFromFile src/%f.%e -Make -o out/%f.%e a.jpg b.jpg c.jpg
exiftool -tagsFromFile %d/src/%f.%e -Model -overwrite_original . -ext jpg
exiftool -tagsFromFile src/%f.%ue -Artist -Make -o out/%f_2.%e a.jpg
exiftool -a -G1 -s -Make -Model out a.jpg b.jpg c.jpg

### copy-source-files
# With -srcfile, the tags are read from another file than the one that is written
mkdir out
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/ExifTool.jpg b.jpg
exiftool -srcfile b.jpg -o out/a.jpg '-Artist<Make' a.jpg
exiftool -srcfile %f.xmp -srcfile @ -o out/b.jpg '-Artist<Model' b.jpg
exiftool -srcfile %f.xmp -Title=x a.jpg
exiftool -tagsFromFile b.jpg -srcfile %f.xmp -XMP:all a.jpg
exiftool -a -G1 -s -Artist -Title out a.jpg

### copy-alternate-files
cp $IMAGES/Writer.jpg a.jpg
exiftool -o b.jpg -file1 $IMAGES/Canon.jpg -file2 $IMAGES/Nikon.jpg '-Make<File1:Make' '-Model<File2:Model' a.jpg
exiftool -o c.jpg -file1 $IMAGES/Canon.jpg '-Comment<$File1:Make and $FileType' '-XMP:Title<${File1:Model}' a.jpg
exiftool -o d.jpg -file1 $IMAGES/Canon.jpg -tagsFromFile $IMAGES/Nikon.jpg -Make -File1:Model '-File1:EXIF:all' a.jpg
exiftool -o e.jpg -file1 none.jpg '-Make<File1:Make' -Artist=x a.jpg
exiftool -o f.jpg -file1 $IMAGES/Canon.jpg '-File1:all' a.jpg
exiftool -o g.jpg -file1 $IMAGES/%f.jpg '-XMP:Subject<File1:File*' '-XMP:Subject+<8File1:Mime*' a.jpg
exiftool -a -G1 -s --System:all b.jpg c.jpg d.jpg e.jpg f.jpg g.jpg

### copy-blocks
cp $IMAGES/Writer.jpg a.jpg
exiftool -o b.jpg -tagsFromFile $IMAGES/ExifTool.jpg -EXIF -XMP -IPTC -ICC_Profile a.jpg
exiftool -o c.jpg -tagsFromFile $IMAGES/ExifTool.jpg -all -EXIF -Artist=x a.jpg
exiftool -o d.jpg -tagsFromFile $IMAGES/XMP.jpg -XMP -Photoshop a.jpg
exiftool -o e.jpg -tagsFromFile $IMAGES/Canon.jpg -MakerNotes a.jpg
exiftool -o f.jpg -tagsFromFile $IMAGES/Canon.jpg -MakerNotes -Make -Model a.jpg
exiftool -o g.xmp -tagsFromFile $IMAGES/ExtendedXMP.jpg -XMP
exiftool -o h.exif -tagsFromFile $IMAGES/Nikon.jpg -EXIF
exiftool -o i.icc -tagsFromFile $IMAGES/ExifTool.jpg -ICC_Profile
exiftool -o j.vrd -tagsFromFile $IMAGES/CanonVRD.vrd -CanonVRD
exiftool -o k.jpg '-Comment<$ThumbnailImage' -tagsFromFile $IMAGES/Canon.jpg -ThumbnailImage a.jpg
exiftool -a -G1 -s --System:all b.jpg c.jpg d.jpg e.jpg f.jpg g.xmp h.exif i.icc j.vrd k.jpg

### copy-blocks-with-conditions
cp $IMAGES/ExifTool.jpg a.jpg; cp $IMAGES/Writer.jpg b.jpg
exiftool -b -XMP a.jpg > a.xmp; exiftool -b -ICC_Profile a.jpg > a.icc
exiftool -b -EXIF a.jpg > a.exif; exiftool -b -IPTC a.jpg > a.iptc; exiftool -o b.xmp -Title=new
exiftool '-XMP-<=a.xmp' -o c1.jpg a.jpg; exiftool '-XMP-<=a.icc' -o c2.jpg a.jpg
exiftool '-ICC_Profile-<=a.icc' -o c3.jpg a.jpg; exiftool '-EXIF-<=a.exif' -o c4.jpg a.jpg
exiftool '-IPTC-<=a.iptc' -o c5.jpg a.jpg; exiftool '-XMP-<=a.xmp' '-XMP<=b.xmp' -o c6.jpg a.jpg
exiftool '-XMP-<=b.xmp' '-XMP<=b.xmp' -o c7.jpg a.jpg; exiftool '-EXIF-=' '-EXIF<=a.exif' -o c8.jpg b.jpg
exiftool '-XMP-=' '-XMP<=b.xmp' -o c9.jpg b.jpg
for i in 1 2 3 4 5 6 7 8 9; do exiftool -G1 -a -s -XMP -ICC_Profile -EXIF -IPTC c$i.jpg; done

### copy-dates-and-names
cp $IMAGES/ExifTool.jpg a.jpg; cp $IMAGES/Canon.jpg b.jpg
exiftool '-FileModifyDate<DateTimeOriginal' a.jpg
exiftool '-FileModifyDate<${CreateDate}+01:00' b.jpg
exiftool -FileModifyDate a.jpg b.jpg
exiftool '-FileName<${Make}_$FileName' a.jpg b.jpg
exiftool '-Directory<$Model' FUJIFILM_a.jpg Canon_b.jpg
exiftool '-FileName<CreateDate' -d %Y%m%d_%H%M%S%%-c.%%e -r . -ext jpg
exiftool '-FileName<DateTimeOriginal' -d %%f_%Y.%%e -r . -ext jpg
find . -type f | sort

### copy-options
# Options change the values that are copied
cp $IMAGES/Writer.jpg a.jpg
exiftool -o b.jpg -d %Y -tagsFromFile $IMAGES/ExifTool.jpg '-Comment<CreateDate' '-XMP:Title<$DateTimeOriginal' a.jpg
exiftool -o c.jpg -n -tagsFromFile $IMAGES/ExifTool.jpg '-Comment<Orientation' '-XMP:Title<Flash' a.jpg
exiftool -o d.jpg -c '%.2f' -tagsFromFile $IMAGES/GPS.jpg '-Comment<GPSPosition' -GPS:all a.jpg
exiftool -o e.jpg -sep ' / ' -tagsFromFile $IMAGES/XMP.jpg '-Comment<XMP:Subject' '-Keywords<$Subject' a.jpg
exiftool -o f.jpg -struct -tagsFromFile $IMAGES/XMP5.xmp -XMP:all a.jpg
exiftool -o g.jpg -api struct=0 -tagsFromFile $IMAGES/XMP5.xmp -XMP:all a.jpg
exiftool -o h.jpg -wm c -tagsFromFile $IMAGES/ExifTool.jpg -all:all a.jpg
exiftool -o i.jpg -wm w -tagsFromFile $IMAGES/ExifTool.jpg -all:all a.jpg
exiftool -o j.jpg -m -tagsFromFile $IMAGES/ExifTool.jpg '-Comment<$NoSuchTag, $Make' a.jpg
exiftool -o k.jpg -f -tagsFromFile $IMAGES/ExifTool.jpg '-Comment<$NoSuchTag, $Make' a.jpg
exiftool -o l.jpg -x Make -tagsFromFile $IMAGES/ExifTool.jpg -EXIF:all '-Comment<$Make $Model' a.jpg
exiftool -o m.jpg -lang de -tagsFromFile $IMAGES/ExifTool.jpg -Orientation '-Comment<Orientation' a.jpg
exiftool -a -G1 -s -XMP:all -GPS:all -IFD0:all -Comment -Keywords b.jpg c.jpg d.jpg e.jpg f.jpg g.jpg h.jpg i.jpg j.jpg k.jpg l.jpg m.jpg

### copy-verbose
cp $IMAGES/Writer.jpg a.jpg
exiftool -v2 -o b.jpg -tagsFromFile $IMAGES/ExifTool.jpg -EXIF:Make '-XMP:Title<$Model' a.jpg
exiftool -v3 -o c.jpg -tagsFromFile $IMAGES/ExifTool.jpg -XMP:all a.jpg
exiftool -v2 -o d.jpg -tagsFromFile $IMAGES/none.jpg -Make -Artist=x a.jpg
exiftool -v0 -o e.jpg -tagsFromFile $IMAGES/ExifTool.jpg -NoSuchTag '-NoSuchTag<Make' '-Make<NoSuchTag' a.jpg

### copy-errors
cp $IMAGES/Writer.jpg a.jpg
exiftool -o b.jpg -tagsFromFile none.jpg a.jpg
exiftool -o c.jpg -tagsFromFile none.jpg -Artist=x a.jpg
exiftool -o d.jpg -tagsFromFile $IMAGES/ExifTool.jpg '-Artist<Someone Else' a.jpg
exiftool -o e.jpg -tagsFromFile $IMAGES/ExifTool.jpg '-Artist<-Make' a.jpg
exiftool -o f.jpg -tagsFromFile $IMAGES/ExifTool.jpg '-FileSize<Make' '-ImageWidth<Make' a.jpg
exiftool -o g.jpg -tagsFromFile $IMAGES/ExifTool.jpg '-ISO<Make' '-DateTimeOriginal<Model' -Artist a.jpg
exiftool -tagsFromFile
exiftool -tagsFromFile $IMAGES/ExifTool.jpg
exiftool -tagsFromFile $IMAGES/ExifTool.jpg none.jpg
exiftool -o h.jpg -tagsFromFile . -all:all a.jpg
exiftool -a -G1 -s -Artist -Make c.jpg d.jpg e.jpg f.jpg g.jpg

### copy-related-tags-not-numeric
# The value is the same variable for all related tags, so only the first one fails
cp $IMAGES/Writer.jpg a.jpg
printf 'a\001b\377' > v.bin
exiftool -v3 -o b.jpg -Flash#=abc a.jpg | grep Flash
exiftool -o c.jpg '-Flash#<=v.bin' a.jpg
exiftool -o d.jpg -all-= -Flash#-=abc $IMAGES/XMP.jpg
exiftool -o e.jpg '-Flash<=v.bin' a.jpg
exiftool -a -G1 -s -struct -Flash -XMP:all b.jpg c.jpg d.jpg e.jpg

### copy-values-with-units
# The units are a regular expression. Perl warns about the brace whenever it compiles another one.
exiftool '-MIE:GPSTrack=10(deg{mag})' '-MIE:GPSDestBearing=11(deg{mag})' '-MIE:GPSSpeed=12(km/h)' -o a.mie
exiftool -tagsFromFile a.mie -o b.mie
exiftool '-MIE:GPSTrack=10(DEG{MAG})' '-MIE:GPSDestBearing=11(deg)' '-MIE:GPSTrack=12(deg{mag})' -o c.mie
exiftool '-MIE:GPSTrack=10(d.g)' '-MIE:GPSDestBearing=11(mm)' -o d.mie
exiftool -a -G1 -s -MIE:all b.mie c.mie d.mie

### copy-signed-integers-read-first
# Signed integers are only swapped after the byte order was set for the first time. Loading the
# code for writing does this, so tags that are copied have other values than those that are shown.
printf 'ID3\4\0\0\0\0\0\21RVA2\0\0\0\7\0\0ab\0\1\2\0\0' > a.mp3
exiftool -RelativeVolumeAdjustment a.mp3
exiftool -tagsFromFile a.mp3 '-XMP:Title<$RelativeVolumeAdjustment' -o b.xmp
exiftool -XMP:Title b.xmp
exiftool -file1 b.xmp -RelativeVolumeAdjustment a.mp3
exiftool -NewUUID -api Filter='s/^\w{8}-.*/an ID/' -RelativeVolumeAdjustment a.mp3
exiftool -api RequestAll=1 -RelativeVolumeAdjustment a.mp3
