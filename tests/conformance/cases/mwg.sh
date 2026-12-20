# The tags of the Metadata Working Group.

### write-modes
# EXIF:Artist is a list if the MWG module is used.
cp $IMAGES/Writer.jpg a.jpg
show() { exiftool -use MWG -a -G1 -s -Creator -Artist -By-line a.jpg; }
for m in wcg w c g wg cg W ''; do
  echo "== $m"
  exiftool -q -overwrite_original -Artist= -XMP:Creator= -IPTC:By-line= a.jpg
  exiftool -use MWG -wm "$m" -overwrite_original -EXIF:Artist=One a.jpg; show
  exiftool -q -overwrite_original '-Artist=One; Two; "Th""ree; 3"' a.jpg; show
  exiftool -use MWG -wm "$m" -overwrite_original -EXIF:Artist=Four a.jpg; show
  exiftool -use MWG -wm "$m" -overwrite_original -EXIF:Artist+=Five -EXIF:Artist+='Six; 6' a.jpg; show
  exiftool -use MWG -wm "$m" -overwrite_original -EXIF:Artist-=Two -EXIF:Artist+=2 a.jpg; show
  exiftool -use MWG -wm "$m" -overwrite_original -EXIF:Artist-=One -EXIF:Artist-=Five a.jpg; show
  exiftool -use MWG -wm "$m" -overwrite_original -EXIF:Artist= a.jpg; show
done
exiftool -q -overwrite_original '-Artist=One; Two; Three' a.jpg
exiftool -use MWG -overwrite_original -EXIF:Artist-=One -EXIF:Artist-=Two -EXIF:Artist-=Three a.jpg; show
exiftool -use MWG -v2 -overwrite_original -EXIF:Artist-=x a.jpg; show
exiftool -q -overwrite_original '-Artist=' a.jpg; exiftool -q -overwrite_original '-Artist^=' a.jpg; show
exiftool -use MWG -v2 -overwrite_original -EXIF:Artist+=x a.jpg; show
exiftool -q -overwrite_original '-Artist="unbalanced; quote' a.jpg; show
exiftool -use MWG -v2 -overwrite_original -EXIF:Artist+=x a.jpg; show
exiftool -use MWG -overwrite_original '-EXIF:Artist-<EXIF:Artist' a.jpg; show
exiftool -use MWG -overwrite_original '-EXIF:Artist<$filename; $filetype' '-EXIF:Artist+<filesize' a.jpg; show
exiftool -use MWG -overwrite_original -EXIF:Artist-= a.jpg; show
exiftool -use MWG -overwrite_original -EXIF:Artist='"' -EXIF:Artist='a;b' -EXIF:Artist='; ' -EXIF:Artist='' a.jpg; show

### truncated-iptc
# IPTC values have a maximal length. The XMP value is used if it starts with the IPTC value.
a=$(printf 'abcdefgh%.0s' 1 2 3 4 5 6 7 8 9 0)
b=$(printf 'x%.0s' $(seq 2010))
cat > new.args <<END
-IPTC:Keywords=$a
-IPTC:Keywords=short
-IPTC:Keywords=$a other
-XMP:Subject=$a
-XMP:Subject=$a
-XMP:Subject=other
-IPTC:By-line=$a
-IPTC:By-line=Second
-XMP:Creator=$a
-XMP:Creator=Second creator
-IPTC:Copyrightnotice=$a$a
-XMP:Rights=$a$a
-IPTC:City=$a
-XMP-photoshop:City=$a
-IPTC:Province-State=$a
-XMP-photoshop:State=different
-IPTC:Sub-location=$a
-XMP-iptcExt:LocationShownSublocation=$a shown
-XMP-iptcExt:LocationShownSublocation=$a second
-IPTC:Country-PrimaryLocationName=$a
-XMP-iptcExt:LocationShownCountryName=$a shown
-IPTC:Caption-Abstract=$b
-XMP:Description=$b
END
exiftool -@ new.args -o a.jpg $IMAGES/Writer.jpg
exiftool -use MWG -a -G1 -s -Composite:all a.jpg
exiftool -use MWG -a -G1 -s -b -Composite:all a.jpg | cksum
exiftool -use MWG -struct -j -G1 -Composite:all a.jpg
exiftool -overwrite_original -IPTCDigest=new a.jpg
exiftool -use MWG -a -G1 -s -Composite:all a.jpg
exiftool -overwrite_original -IPTCDigest=00000000000000000000000000000000 a.jpg
exiftool -use MWG -a -G1 -s -Composite:all a.jpg
exiftool -overwrite_original -XMP:Creator= -XMP:Subject= -XMP:City= a.jpg
exiftool -use MWG -a -G1 -s -Composite:all a.jpg
exiftool -use MWG -v3 -MWG:City="$a" -MWG:Keywords+=new -MWG:Creator="$a" -o b.jpg a.jpg
exiftool -a -G1 -s -IPTC:all -XMP:all -Photoshop:all b.jpg
