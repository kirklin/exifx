# Writing recipe data of Canon DPP: VRD and DR4 files, and VRD trailers.

### vrd-edit
cp $IMAGES/CanonVRD.vrd a.vrd
exiftool -v3 -CanonVRD:Rotation=90 -CanonVRD:RawBrightnessAdj=0.5 -CanonVRD:PictureStyle=Portrait '-CanonVRD:WBAdjRGGBLevels=1 2 3 4' -CanonVRD:CropActive=No -CanonVRD:CustomSharpness=3 a.vrd; echo $?
exiftool -a -G1 -s -CanonVRD:all a.vrd

### vrd-tone-curves
cp $IMAGES/CanonVRD.vrd a.vrd
exiftool -v2 '-CanonVRD:RedCurvePoints=(0,0) (100,120) (255,255)' '-CanonVRD:LuminanceCurveLimits=250 1 254 2' a.vrd; echo $?
exiftool -s '-CanonVRD:*Curve*' a.vrd; exiftool -n -s '-CanonVRD:*Curve*' a.vrd

### vrd-delete
cp $IMAGES/CanonVRD.vrd a.vrd; cp a.vrd b.vrd
exiftool -v2 -CanonVRD:Rotation= -CanonVRD:PictureStyle= a.vrd; echo $?
exiftool -v2 -CanonVRD:all= a.vrd; echo $?
exiftool -v2 -all= b.vrd; echo $?
exiftool -s -G1 a.vrd | grep -v 'System\|ExifTool'

### vrd-xmp
cp $IMAGES/CanonVRD.vrd a.vrd
exiftool -v2 '-XMP:Title=in VRD' a.vrd; echo $?
exiftool -s -G1 -XMP:all -CanonVRD:Rotation a.vrd
exiftool -v2 -XMP:Title=again -CanonVRD:Rotation=180 a.vrd; echo $?
exiftool -s -G1 -XMP:all -CanonVRD:Rotation a.vrd
exiftool -v2 -XMP:all= a.vrd; echo $?
exiftool -s -G1 -XMP:all -CanonVRD:Rotation a.vrd

### vrd-create
exiftool -v2 -o a.vrd '-XMP:Title=in VRD'; echo $?
exiftool -s -G1 a.vrd | grep -v 'System\|ExifTool'
exiftool -v2 -o b.vrd -CanonVRD:Rotation=90; echo $?
exiftool -v2 -o c.vrd -tagsfromfile $IMAGES/ExifTool.jpg -CanonVRD; echo $?
exiftool -s -G1 -VRDVersion -Rotation c.vrd

### vrd-block
exiftool -b -CanonVRD $IMAGES/ExifTool.jpg > t.vrd
for i in Writer.jpg ExifTool.jpg CanonRaw.cr2 CanonRaw.crw CanonVRD.vrd ExifTool.tif PNG.png; do cp $IMAGES/$i .; exiftool -v2 '-CanonVRD<=t.vrd' $i; echo $?; exiftool -s -G1 -a -VRDVersion -VRDOffset -Warning $i; done

### vrd-block-from-file
for i in Writer.jpg ExifTool.jpg CanonRaw.cr2 CanonRaw.crw; do cp $IMAGES/$i .; exiftool -v2 -tagsfromfile $IMAGES/CanonVRD.vrd -CanonVRD $i; echo $?; exiftool -s -G1 -a -VRDVersion -VRDOffset -Warning $i; done

### vrd-block-invalid
cp $IMAGES/Writer.jpg a.jpg; echo hello > t
exiftool '-CanonVRD<=t' a.jpg; echo $?
exiftool '-CanonDR4<=t' a.jpg; echo $?
exiftool -CanonVRD= a.jpg; echo $?

### vrd-trailer-edit
cp $IMAGES/ExifTool.jpg a.jpg
exiftool -v2 -CanonVRD:Rotation=180 -CanonVRD:CheckMark=2 a.jpg; echo $?
exiftool -s -G1 -CanonVRD:all a.jpg
exiftool -v2 -XMP:Title=both a.jpg; echo $?
exiftool -s -G1 -a -XMP:Title -CanonVRD:Rotation a.jpg

### vrd-trailer-delete
cp $IMAGES/ExifTool.jpg a.jpg; cp a.jpg b.jpg; cp a.jpg c.jpg; cp a.jpg d.jpg
exiftool -v2 -CanonVRD:all= a.jpg; echo $?
exiftool -v2 -CanonVRD= b.jpg; echo $?
exiftool -v2 -trailer:all= c.jpg; echo $?
exiftool -v2 -all= --CanonVRD:all d.jpg; echo $?
for i in a b c d; do exiftool -s -G1 -a -CanonVRD:VRDVersion -trailer:all $i.jpg; done

### vrd-trailer-replace
cp $IMAGES/ExifTool.jpg a.jpg; cp a.jpg b.jpg
exiftool -v2 -CanonVRD:all= -tagsfromfile $IMAGES/CanonVRD.vrd -CanonVRD a.jpg; echo $?
exiftool -s -G1 -a -CanonVRD:VRDVersion -trailer:all a.jpg
exiftool -v2 -trailer:all= -tagsfromfile $IMAGES/CanonVRD.dr4 -CanonDR4 b.jpg; echo $?
exiftool -s -G1 -a -CanonVRD:all b.jpg

### vrd-warnings
cp $IMAGES/CanonVRD.vrd a.vrd
exiftool -CanonVRD:Rotation=45 -CanonVRD:CropLeft=70000 -CanonVRD:SharpnessAdj=x a.vrd; echo $?
exiftool -n -CanonVRD:Rotation=5 -CanonVRD:CropLeft=70 a.vrd; echo $?
exiftool -s -G1 -CanonVRD:Rotation -CanonVRD:CropLeft a.vrd

### dr4-edit
cp $IMAGES/CanonVRD.dr4 a.dr4
exiftool -v3 -CropX=123 -SharpnessAdjOn=No '-RedHSL=-4.3 1.2 3.8' -CanonVRD:GammaBlackPoint=1.234 -CanonDR4:Rotation=90 -CanonDR4:Rating=2 a.dr4; echo $?
exiftool -s -G1 -CanonVRD:all a.dr4

### dr4-more-tags
cp $IMAGES/CanonVRD.dr4 a.dr4
exiftool -v2 '-CanonDR4:RGBCurvePoints=(0,0) (128,100) (255,255)' '-CanonDR4:ToneCurveInputRange=1 254' -CanonDR4:AngleAdj=-1.5 -CanonDR4:CheckMark=3 -CanonDR4:ContrastAdj=2 '-CanonDR4:CropAspectRatioCustom=3 2' -CanonDR4:WorkColorSpace=sRGB -CanonDR4:DLOOn=Yes a.dr4; echo $?
exiftool -s -G1 -CanonVRD:all a.dr4; exiftool -n -s -G1 -CanonVRD:all a.dr4

### dr4-delete
cp $IMAGES/CanonVRD.dr4 a.dr4
exiftool -v2 -CropX= -Rotation= a.dr4; echo $?
exiftool -v2 -CanonVRD:all= a.dr4; echo $?
exiftool -v2 -all= a.dr4; echo $?
exiftool -v2 -CropActive=No -CropX-=2060 -CropX=1 a.dr4; echo $?
exiftool -s -G1 -CropActive -CropX a.dr4

### dr4-create
exiftool -v2 -o a.dr4 -CropX=5; echo $?
exiftool -v2 -o b.dr4 -tagsfromfile $IMAGES/CanonVRD.dr4 -CanonDR4; echo $?
exiftool -s -G1 -CropX b.dr4

### dr4-block
for i in Writer.jpg ExifTool.jpg CanonRaw.cr2 CanonRaw.crw CanonVRD.vrd CanonVRD.dr4; do cp $IMAGES/$i .; exiftool -v2 "-CanonDR4<=$IMAGES/CanonVRD.dr4" -m $i; echo $?; exiftool -s -G1 -a -VRDVersion -VRDOffset -CropX -Warning $i; done
exiftool -v3 -CropX=77 Writer.jpg; echo $?
exiftool -s -G1 -CropX -Rotation Writer.jpg
exiftool -b -CanonDR4 Writer.jpg > t.dr4; exiftool -b -CanonVRD Writer.jpg > t.vrd
exiftool -v2 -CanonDR4= Writer.jpg; echo $?
exiftool -s -G1 -CropX -Rotation Writer.jpg

### vrd-damaged
head -c 900 $IMAGES/CanonVRD.vrd > a.vrd; exiftool -CanonVRD:Rotation=90 a.vrd; echo $?
exiftool -s -G1 a.vrd | grep -v 'System\|ExifTool'
head -c 3000 $IMAGES/CanonVRD.dr4 > a.dr4; exiftool -CropX=3 a.dr4; echo $?
exiftool -s -G1 a.dr4 | grep -v 'System\|ExifTool'
(head -c 100 $IMAGES/CanonVRD.vrd; printf '\377\377\377\377'; tail -c 1664 $IMAGES/CanonVRD.vrd) > b.vrd; exiftool -v2 -CanonVRD:Rotation=90 b.vrd; echo $?
exiftool -s -G1 b.vrd | grep -v 'System\|ExifTool'
