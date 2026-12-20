# Writing raw images of Canon cameras: CRW and CR2.

### crw-edit
cp $IMAGES/CanonRaw.crw a.crw
exiftool -v3 '-OwnerName=Phil Harvey the second' -SerialNumber=1234 -ROMOperationMode=CDN -BaseISO=200 -CanonRaw:DateTimeOriginal='2004:05:06 07:08:09' -TimeZoneCode=-5 -CanonRaw:Rotation=90 a.crw; echo $?
exiftool -a -G1 -s -Canon:all -CanonRaw:all a.crw

### crw-edit-maker-notes
cp $IMAGES/CanonRaw.crw a.crw
exiftool -v2 -Canon:MacroMode=Macro -Canon:WhiteBalance=Cloudy -FocalPlaneXSize='35 mm' -FocalPlaneYSize='24 mm' -Canon:FlashBits=Manual -CanonCustom:all= a.crw; echo $?
exiftool -a -G1 -s -Canon:all -CanonCustom:all a.crw

### crw-custom-functions
cp $IMAGES/CanonRaw.crw a.crw
exiftool -v2 '-CanonCustom:SetFunctionWhenShooting=Change parameters' '-CanonCustom:LongExposureNoiseReduction=On' '-CanonCustom:SelfTimer/AFAssistFire=x' a.crw; echo $?
exiftool -a -G1 -s -CanonCustom:all a.crw

### crw-long-and-short-values
cp $IMAGES/CanonRaw.crw a.crw
exiftool -v3 '-UserComment=A longer comment than before' -OwnerName= -OriginalFileName=x '-CanonFirmwareVersion=Firmware Version 1.1.1 with a very long description' a.crw; echo $?
exiftool -a -G1 -s -CanonRaw:all a.crw
exiftool -v2 '-Canon:OwnerName=1234567890123456789012345678901234567890' a.crw; echo $?
exiftool -G1 -s -OwnerName a.crw

### crw-images
cp $IMAGES/CanonRaw.crw a.crw; printf 'not a real image' > t
exiftool -v3 '-JpgFromRaw<=t' a.crw; echo $?
exiftool -m -v3 '-JpgFromRaw<=t' '-ThumbnailImage<=t' a.crw; echo $?
exiftool -a -G1 -s -b -JpgFromRaw a.crw; exiftool -a -G1 -s -ThumbnailImage -JpgFromRaw a.crw
exiftool -v2 -JpgFromRaw= -ThumbnailImage= a.crw; echo $?
exiftool -a -G1 -s -ThumbnailImage -JpgFromRaw a.crw

### crw-delete
for t in all CanonRaw:all MakerNotes:all Canon:all XMP:all; do cp $IMAGES/CanonRaw.crw a.crw; exiftool -v2 -$t= a.crw; echo $?; done
exiftool -v2 -SerialNumber= -FileNumber= -CanonRaw:Make= a.crw; echo $?
exiftool -a -G1 -s -CanonRaw:all a.crw

### crw-xmp
cp $IMAGES/CanonRaw.crw a.crw
exiftool -v2 -XMP:Title=x -IPTC:Keywords=y -EXIF:Artist=z a.crw; echo $?
exiftool -v2 -Keywords=y -Artist=z -Title=t a.crw; echo $?
exiftool -a -G1 -s -XMP:all a.crw

### crw-copy-from-jpg
cp $IMAGES/CanonRaw.crw a.crw
exiftool -m -v2 -tagsfromfile $IMAGES/Canon.jpg -SerialNumber=1234 -OwnerName='Phil Harvey' a.crw; echo $?
exiftool -a -G1 -s a.crw | grep -v 'System\|ExifTool'

### crw-copy-to-jpg
cp $IMAGES/Writer.jpg a.jpg
exiftool -m -v2 -tagsfromfile $IMAGES/CanonRaw.crw a.jpg; echo $?
exiftool -a -u -G1 -s a.jpg | grep -v 'System\|ExifTool'
cp $IMAGES/Canon.jpg b.jpg
exiftool -m -v2 -tagsfromfile $IMAGES/CanonRaw.crw -makernotes:all b.jpg; echo $?
exiftool -a -u -G1 -s b.jpg | grep -v 'System\|ExifTool'
exiftool -v2 -o c.exif -tagsfromfile $IMAGES/CanonRaw.crw -makernotes -exif:all; echo $?
exiftool -a -u -G1 -s c.exif | grep -v 'System\|ExifTool'

### crw-values
cp $IMAGES/CanonRaw.crw a.crw
exiftool -v2 -FileNumber=123-4567 -SelfTimerTime=5 '-TargetImageType=Written Document' -ExposureCompensation=-1/3 -ShutterSpeedValue=1/60 -ApertureValue=5.6 -MeasuredEV=3.5 -FlashGuideNumber=12 -FlashThreshold=1 -CanonRaw:ColorTemperature=5000 -CanonRaw:ColorSpace='Adobe RGB' -RawJpgQuality=Superfine '-TargetDistanceSetting=2.5 mm' -CanonModelID='EOS 10D' a.crw; echo $?
exiftool -a -G1 -s -CanonRaw:all a.crw; exiftool -n -a -G1 -s -CanonRaw:all a.crw

### crw-damaged
for n in 26 1000 6000 6800; do head -c $n $IMAGES/CanonRaw.crw > a.crw; exiftool -OwnerName=x a.crw; echo $?; exiftool -m -OwnerName=x a.crw; echo $?; done
exiftool -a -G1 -s a.crw | grep -v 'System\|ExifTool'
(cat $IMAGES/CanonRaw.crw; printf 'some trailing data') > b.crw; exiftool -v2 -OwnerName=x b.crw; echo $?
exiftool -a -G1 -s -OwnerName -Warning -Error b.crw

### cr2-edit
cp $IMAGES/CanonRaw.cr2 a.cr2
exiftool -v3 -Artist=me -OwnerName='Phil Harvey' -FocalPlaneXSize=35mm -ISO=200 a.cr2; echo $?
exiftool -a -G1 -s a.cr2 | grep -v 'System\|ExifTool'

### cr2-add
cp $IMAGES/CanonRaw.cr2 a.cr2
exiftool -v2 -Keywords='CR2 test' -XMP:Title=t -GPSLatitude=5 -GPSLatitudeRef=S a.cr2; echo $?
exiftool -a -G1 -s -IPTC:all -XMP:all -GPS:all a.cr2
# (the tags that are removed from the list of new values come in a random order)
exiftool -v2 -Keywords= -XMP:all= -GPS:all= a.cr2 >b.txt; echo $?; sort b.txt; rm b.txt
exiftool -a -G1 -s -IPTC:all -XMP:all -GPS:all -Warning a.cr2

### cr2-delete
for t in all EXIF:all MakerNotes:all IFD0:all IFD1:all ExifIFD:all ThumbnailImage PreviewImage; do cp $IMAGES/CanonRaw.cr2 a.cr2; exiftool -v2 -$t= a.cr2; echo $?; exiftool -a -G1 -s a.cr2 | grep -v 'System\|ExifTool' | cut -c1-16 | sort | uniq -c; done

### cr2-images
cp $IMAGES/CanonRaw.cr2 a.cr2; printf 'not a real image' > t
exiftool -v2 '-PreviewImage<=t' a.cr2; echo $?
exiftool -m -v2 '-PreviewImage<=t' '-ThumbnailImage<=t' a.cr2; echo $?
exiftool -b -PreviewImage a.cr2; exiftool -b -ThumbnailImage a.cr2; exiftool -s -G1 -a '-*Image*' a.cr2

### cr2-copy
cp $IMAGES/Writer.jpg a.jpg
exiftool -v2 -tagsfromfile $IMAGES/CanonRaw.cr2 a.jpg; echo $?
exiftool -a -u -G1 -s a.jpg | grep -v 'System\|ExifTool'
cp $IMAGES/CanonRaw.cr2 b.cr2
exiftool -v2 -tagsfromfile $IMAGES/Canon.jpg -makernotes -exif:all b.cr2; echo $?
exiftool -a -u -G1 -s b.cr2 | grep -v 'System\|ExifTool'

### cr2-damaged
for n in 10 16 500 8000; do head -c $n $IMAGES/CanonRaw.cr2 > a.cr2; exiftool -Artist=x a.cr2; echo $?; done

### crw-value-sizes
perl $TOOLS/raw.pl $IMAGES . crw_size_
for n in 0_II 1_MM 2_II 3_MM 5_II 8_MM 9_II 13_II 32_II; do f=crw_size_$n.crw; echo "== $n"
exiftool -v2 -m -o a_$n.crw -OwnerName=me -CanonRaw:SerialNumber=5 -ROMOperationMode=CDN -BaseISO=200 -CanonRaw:TimeStamp=1 -CanonRaw:Rotation=90 '-TargetImageType=Written Document' -CanonFileDescription=x '-UserComment=a longer comment' '-CanonFlashInfo=1 2 3 4' -TargetDistanceSetting=5 -MeasuredEV=3 -FileNumber=123-4567 '-CanonModelID=EOS 10D' '-OriginalFileName=a long file name' "-JpgFromRaw<=$IMAGES/Writer.jpg" $f; echo $?
exiftool -v2 -m -o b_$n.crw -Canon:MacroMode=Macro -Canon:AutoISO=100 '-CanonCustom:ExposureLevelIncrements=1/2 Stop' -CanonCustom:FlashSyncSpeedAv=Auto -CanonRaw:ColorTemperature=5000 '-CanonRaw:ColorSpace=Adobe RGB' -RawJpgQuality=Superfine $f; echo $?
exiftool -a -G1 -s -CanonRaw:all -Canon:all -CanonCustom:all a_$n.crw; exiftool -a -G1 -s -CanonRaw:all -Canon:all -CanonCustom:all b_$n.crw
exiftool -m -tagsfromfile $f -makernotes -o c_$n.exif; exiftool -v3 c_$n.exif; done

### cr2-signature
(head -c 8 $IMAGES/CanonRaw.cr2; printf '\272\260\254\273'; tail -c +13 $IMAGES/CanonRaw.cr2) > a.cr2
exiftool -s -G1 -FileType -Model a.cr2; exiftool -v2 -Artist=x a.cr2; echo $?; exiftool -m -Artist=x a.cr2; echo $?
(head -c 8 $IMAGES/CanonRaw.cr2; printf 'CR\003\000'; tail -c +13 $IMAGES/CanonRaw.cr2) > b.cr2
exiftool -s -G1 -FileType -Model b.cr2; exiftool -v2 -Artist=x b.cr2; echo $?
