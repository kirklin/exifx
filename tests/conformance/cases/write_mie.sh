# Writing MIE files.

### mie-edit
cp $IMAGES/MIE.mie a.mie
exiftool -v3 -MIE:Title=new -MIE:FNumber=11 -MIE:FocalLength=5.8 -MIE:PhoneNumber=123 -MIE:GPSLongitude=-1.5 a.mie; echo $?
exiftool -a -G1 -s -MIE:all -Warning -Error a.mie

### mie-delete-tags
cp $IMAGES/MIE.mie a.mie
exiftool -v3 -MIE:Title= -MIE:Keywords= -MIE:FlashExposureComp= -MIE:FlashGuideNumber= -MIE:Rotation= a.mie; echo $?
exiftool -a -G1 -s -MIE:all a.mie

### mie-languages
cp $IMAGES/MIE.mie a.mie
exiftool -v2 -MIE:Comment-de_DE= -MIE:Comment-fr_FR=oui -MIE:Comment-nl_NL=nee -MIE:Title-fr_CA=titre a.mie; echo $?
exiftool -a -G1 -s -MIE-Doc:all a.mie
exiftool -v2 -MIE:Comment=default -MIE:Copyright-en_GB=c a.mie; echo $?
exiftool -a -G1 -s -MIE-Doc:all a.mie

### mie-delete-default-language
cp $IMAGES/MIE.mie a.mie
exiftool -v2 -MIE:Comment= a.mie; echo $?
exiftool -a -G1 -s -MIE-Doc:all a.mie

### mie-delete-group
cp $IMAGES/MIE.mie a.mie
exiftool -v2 -MIE-Geo:all= -MIE-Camera:all= a.mie; echo $?
exiftool -a -G1 -s -MIE:all a.mie

### mie-delete-group-and-add
cp $IMAGES/MIE.mie a.mie
exiftool -v2 -MIE-Doc:all= -MIE-Doc:Title=only -MIE-Lens:all= -MIE-Lens:FocalLength=50 a.mie; echo $?
exiftool -a -G1 -s -MIE:all a.mie

### mie-delete-all
cp $IMAGES/MIE.mie a.mie; cp a.mie b.mie
exiftool -v2 -MIE:all= a.mie; echo $?
exiftool -v2 -all= b.mie; echo $?
exiftool -a -G1 -s a.mie | grep MIE

### mie-lists
cp $IMAGES/MIE.mie a.mie
exiftool -v2 -MIE:Keywords+=added -MIE:Keywords-=Test a.mie; echo $?
exiftool -G1 -s -MIE:Keywords a.mie
exiftool -v2 -MIE:Keywords=one -MIE:Keywords=two -MIE:Contributors=me -MIE:Contributors=you a.mie; echo $?
exiftool -G1 -s -MIE:Keywords -MIE:Contributors a.mie
exiftool -v2 -MIE:Keywords-=one -MIE:Keywords-=two a.mie; echo $?
exiftool -G1 -s -MIE:Keywords a.mie

### mie-conditional
cp $IMAGES/MIE.mie a.mie
exiftool -v2 -MIE:Title-=no -MIE:Title=yes a.mie; echo $?
exiftool -v2 '-MIE:Title-=Test IPTC picture' -MIE:Title=yes a.mie; echo $?
exiftool -v2 -MIE:Make-=x -MIE:FNumber-=3.5 a.mie; echo $?
exiftool -v2 -MIE:City-= -MIE:City=Nowhere -MIE:Address-= -MIE:Address=Somewhere a.mie; echo $?
exiftool -G1 -s -MIE:Title -MIE:Make -MIE:FNumber -MIE:City -MIE:Address a.mie

### mie-create-only
cp $IMAGES/MIE.mie a.mie
exiftool -wm c -MIE:Title=no -MIE:Address=yes -MIE:Keywords=no a.mie; echo $?
exiftool -wm w -MIE:Title=yes -MIE:PostalCode=no a.mie; echo $?
exiftool -wm cg -MIE-GPS:GPSSpeed=10 -MIE:Author=no a.mie; echo $?
exiftool -a -G1 -s -MIE:all a.mie

### mie-shift
cp $IMAGES/MIE.mie a.mie
exiftool -v2 '-MIE:CreateDate+=1:2:3 4:5:6' '-MIE:ModifyDate-=1' -MIE:FNumber+=1 a.mie; echo $?
exiftool -G1 -s -MIE:CreateDate -MIE:ModifyDate -MIE:FNumber a.mie

### mie-units
exiftool -o a.mie '-MIE:GPSAltitude=12.5 ft' '-MIE:GPSDestBearing=10 deg{mag}' '-MIE:GPSSpeed=9 kn' '-MIE:Resolution=300x300(/cm)' '-MIE:Azimuth=5' '-MIE:FocusDistance=2.5(ft)' '-MIE:GPSDestDistance=7(nmi)' '-MIE:GPSTrack=1(deg)'; echo $?
exiftool -a -G1 -s -MIE:all a.mie; exiftool -n -a -G1 -s -MIE:all a.mie
exiftool -v2 '-MIE:GPSAltitude=5 yards' '-MIE:GPSSpeed=5(m/s)' '-MIE:Resolution=72 0' a.mie; echo $?
exiftool -a -G1 -s -MIE:all a.mie

### mie-numbers
exiftool -o a.mie -MIE:ISO=100000 -MIE:Contrast=-3 -MIE:SampleRate=44100 -MIE:ExposureTime=1/60 -MIE:ExposureCompensation=-1/3 -MIE:UTMZone=-5 -MIE:ImageNumber=4294967295 -MIE:ColorTemperature=0x10 '-MIE:ColorBalance=1 2 3' '-MIE:ImageSize=1x2x3' '-MIE:SensorSize=36 24' -MIE:Duration=61.5; echo $?
exiftool -a -G1 -s -MIE:all a.mie; exiftool -v3 a.mie | sed -n '/MIMEType/,$p'

### mie-bad-values
exiftool -o a.mie -MIE:ISO=x -MIE:UTMZone=200 -MIE:GPSMeasureMode=4 -MIE:ShootingMode=y -MIE:ExposureTime=q -MIE:Title=ok; echo $?
exiftool -a -G1 -s -MIE:all a.mie

### mie-text-encodings
exiftool -o a.mie -MIE:Title=ascii -MIE:Author=$'\xc3\xa9' -MIE:Software=$'\xe6\x88\x91' -MIE:Keywords=a -MIE:Keywords=$'\xc3\xbc' -MIE:URL= ; echo $?
exiftool -v3 a.mie | sed -n '/MIMEType/,$p'
exiftool -charset latin -o b.mie -MIE:Title=$'\xe9' -MIE:Keywords=$'\xfc' -MIE:Keywords=b; echo $?
exiftool -v3 b.mie | sed -n '/MIMEType/,$p'; exiftool -charset latin -s -title -keywords b.mie

### mie-value-lengths
for n in 252 253 255 256 65534 65535 65536; do printf "%${n}s" x > t; exiftool -q -o $n.mie "-MIE:Comment<=t" -MIE:Title=after; exiftool -s -G1 -MIE:Title -b -MIE:Comment $n.mie | wc -c; exiftool -v2 $n.mie | sed -n '/MIMEType/,$p' | cut -c1-100; done

### mie-create-from-file
exiftool -v2 -o a.mie -tagsfromfile $IMAGES/Nikon.jpg '-*:*'; echo $?
exiftool -a -G1 -s a.mie | grep -v System
exiftool -v2 -o b.mie -tagsfromfile $IMAGES/MIE.mie; echo $?
exiftool -a -G1 -s b.mie | grep -v System

### mie-copy-into
cp $IMAGES/MIE.mie a.mie
exiftool -m -v2 -tagsfromfile $IMAGES/Nikon.jpg '-*:*' -EXIF:XResolution=200 -XMP:Creator=phil -IPTC:Keywords=cool a.mie; echo $?
exiftool -a -G1 -s a.mie | grep -v System
exiftool -v2 -EXIF:XResolution=300 -XMP:Creator= -IPTC:Keywords-=cool a.mie; echo $?
exiftool -a -G1 -s -EXIF:XResolution -XMP:all -IPTC:all a.mie
exiftool -v2 -EXIF:all= -XMP:all= a.mie; echo $?
exiftool -a -G1 -s a.mie | grep -v System

### mie-compress
printf '%5000s' x > t
exiftool -v3 -z -o a.mie '-MIE:Comment<=t' '-MIE:PreviewImage<=t' -m -XMP:Title=in -MIE:Title=short; echo $?
exiftool -v3 a.mie | sed -n '/MIMEType/,$p' | cut -c1-120 | head -80
exiftool -v2 -MIE:Title=changed a.mie; echo $?
exiftool -v2 -z -MIE:Title=again a.mie; echo $?
exiftool -a -G1 -s a.mie | grep -v System
exiftool -v2 -MIE:Comment= -MIE:PreviewImage= a.mie; echo $?
exiftool -a -G1 -s a.mie | grep -v System

### mie-compress-existing
cp $IMAGES/MIE.mie a.mie
exiftool -v2 -z -MIE:Title=again a.mie; echo $?
exiftool -a -G1 -s -MIE:all a.mie
exiftool -v2 -MIE-Doc:all= a.mie; echo $?
exiftool -a -G1 -s -MIE:all a.mie

### mie-binary
printf 'some data' > t
cp $IMAGES/MIE.mie a.mie
exiftool -v3 '-MIE:ThumbnailImage<=t' '-MIE:FullSizeImage<=t' '-MIE:SubfileData<=t' '-MIE:MD5Digest<=t' a.mie; echo $?
exiftool -m -v3 '-MIE:ThumbnailImage<=t' '-MIE:FullSizeImage<=t' -MIE:FullSizeImageType=JPEG '-MIE:RelatedAudioFile<=t' -MIE:RelatedAudioFileName=x a.mie; echo $?
exiftool -a -G1 -s -MIE:all a.mie; exiftool -b -MIE:FullSizeImage a.mie
exiftool -v2 -MIE:ThumbnailImage= -MIE:FullSizeImage= -MIE:SubfileData= a.mie; echo $?
exiftool -a -G1 -s -MIE:all a.mie

### mie-in-order
exiftool -o a.mie -MIE:Title=t -MIE:Make=m -MIE:FNumber=2 -MIE:City=c -MIE:FlashFired=1 -MIE:GPSLatitude=3 -MIE:UTMZone=4 -MIE:BitDepth=8 -MIE:ExtenderMake=e -MIE:Declination=6 -MIE:Channels=2 -MIE:Codec=x; echo $?
exiftool -v3 a.mie | sed -n '/MIMEType/,$p'

### mie-trailer
cp $IMAGES/ExifTool.jpg a.jpg
exiftool -s -G1 -a -MIE:all -Vivo:all a.jpg
exiftool -o b.mie -MIE:Title=trailer; cat $IMAGES/Writer.jpg b.mie > c.jpg
exiftool -v3 -MIE:Title=changed -MIE:Author=me c.jpg; echo $?
exiftool -a -G1 -s -MIE:all c.jpg
exiftool -v2 -IPTC:Keywords=k c.jpg; echo $?
exiftool -v2 -MIE:all= c.jpg; echo $?
exiftool -a -G1 -s -MIE:all c.jpg

### mie-trailer-add
cp $IMAGES/Writer.jpg a.jpg
exiftool -v2 -MIE:Title=x a.jpg; echo $?
exiftool -a -G1 -s -MIE:all a.jpg

### mie-little-endian
exiftool -o a.mie -MIE:Title=x -EXIF:Artist=y -MIE:ISO=5 -api ByteOrder=II; echo $?
exiftool -v3 a.mie | sed -n '/MIMEType/,$p'
exiftool -o b.mie -MIE:ISO=5 -MIE:FNumber=3 -byteorder=II -EXIF:Artist=y; echo $?
exiftool -v3 b.mie | sed -n '/MIMEType/,$p'; exiftool -v2 -MIE:ISO=6 b.mie; echo $?

### mie-force
cp $IMAGES/MIE.mie a.mie
exiftool -v2 -ForceWrite=MIE a.mie; echo $?
exiftool -v2 -ForceWrite=ALL a.mie; echo $?

### mie-damaged
head -c 1000 $IMAGES/MIE.mie > a.mie; exiftool -MIE:Title=x a.mie; echo $?
exiftool -m -MIE:Title=x a.mie; echo $?
(head -c 600 $IMAGES/MIE.mie; printf xxxx; tail -c 1500 $IMAGES/MIE.mie) > b.mie; exiftool -MIE:Title=x b.mie; echo $?
exiftool -a -G1 -s b.mie | grep -v System
printf '~\x10\x04\xfe0MIE\0\0\0\0' > c.mie; exiftool -MIE:Title=x c.mie; echo $?
exiftool -v3 c.mie | sed -n '/MIMEType/,$p'
printf '~\x10\x04\x000MIE~\0\0\0' > d.mie; exiftool -v3 d.mie | sed -n '/MIMEType/,$p'; exiftool -v2 -MIE:Title=x d.mie; echo $?; exiftool -v3 d.mie | sed -n '/MIMEType/,$p'
