# Change tags in the maker notes of Canon and Nikon cameras.

### nikon values in encrypted information
exiftool -o a.jpg -LensIDNumber=2 -MinFocalLength=35.6 -MaxFocalLength=105 -MaxApertureAtMinFocal=3.5 -EffectiveMaxAperture=4 "$IMAGES/NikonD2Hs.jpg"
exiftool -a -G1:4 -s -Nikon:all a.jpg

### nikon white balance in encrypted information
exiftool -o a.jpg -Nikon:WB_RGGBLevels="500 260 261 600" -v3 "$IMAGES/NikonD2Hs.jpg"
exiftool -a -G1 -s -WB_* a.jpg

### nikon new serial number
exiftool -o a.jpg -Nikon:SerialNumber=12345678 -v2 "$IMAGES/NikonD2Hs.jpg"
exiftool -a -G1:4 -s -Nikon:all a.jpg

### nikon serial number that is not a number
exiftool -o a.jpg -Nikon:SerialNumber="NO= 30059fcc" "$IMAGES/NikonD2Hs.jpg"
exiftool -a -G1:4 -s -Nikon:all a.jpg

### nikon new shutter count
exiftool -o a.jpg -ShutterCount=98765 -LensIDNumber=7 "$IMAGES/NikonD2Hs.jpg"
exiftool -a -G1:4 -s -Nikon:all a.jpg

### nikon permanent tags
exiftool -o a.jpg -ShutterCount= -Nikon:SerialNumber= -Nikon:LensData= -Nikon:Model= "$IMAGES/NikonD2Hs.jpg"

### nikon invalid values
exiftool -o a.jpg -Nikon:WB_RGGBLevels="1 2" -LensFStops=many -LensIDNumber=300 -Nikon:Quality=RAW "$IMAGES/NikonD2Hs.jpg"

### nikon autofocus
exiftool -o a.jpg -AFAreaMode="Dynamic Area" -AFPoint=Top -AFPointsInFocus="Top,Lower-left" "$IMAGES/NikonD70.jpg"
exiftool -a -G1 -s -AF* a.jpg

### nikon settings
exiftool -o a.jpg -Nikon:Quality=RAW -Nikon:WhiteBalance=SUNNY -Nikon:FlashExposureComp=-1/3 -ImageBoundary="0 0 3000 2000" -Nikon:ISO=400 "$IMAGES/NikonD70.jpg"
exiftool -a -G1 -s -Nikon:all a.jpg

### nikon delete some tags
exiftool -o a.jpg -Nikon:Lens= -LensType= -PreviewImage= "$IMAGES/NikonD70.jpg"
exiftool -a -G1 -s -Nikon:all -PreviewIFD:all a.jpg

### nikon delete maker notes
exiftool -o a.jpg -MakerNotes:all= "$IMAGES/NikonD70.jpg"
exiftool -a -G1 -s a.jpg -x FileModifyDate -x FileAccessDate -x FileInodeChangeDate -x FilePermissions -x Directory

### nikon copy from another camera
exiftool -o a.jpg -tagsFromFile "$IMAGES/NikonD70.jpg" -Nikon:all "$IMAGES/NikonD2Hs.jpg"
exiftool -a -G1:4 -s -Nikon:all a.jpg

### nikon capture values
exiftool -m -o a.nef -Unsharp1Color=Red -Unsharp1Intensity=50 -StraightenAngle=1.5 -LCHEditor=Off -ExposureAdj=0.5 -WBAdjTemperature=6000 -CropLeft=12.5 "$IMAGES/Nikon.nef"
exiftool -a -G1 -s -NikonCapture:all a.nef

### nikon capture delete values
exiftool -m -o a.nef -LCHEditor= -NikonCapture:all= -LCHEditor=Off -v2 "$IMAGES/Nikon.nef"

### nikon capture with other changes
exiftool -m -o a.nef -IPTC:Keywords=one -IPTC:Keywords=two -ImageDescription="A somewhat longer description" "$IMAGES/Nikon.nef"
exiftool -a -G1 -s -IPTC:all -NikonCapture:all -ImageDescription a.nef

### nikon app trailer
xmp="<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description xmlns:dc='http://purl.org/dc/elements/1.1/' dc:format='image/jpeg'/></rdf:RDF></x:xmpmeta>"
size() { printf "\\0\\0\\$(printf %03o $(($1 / 256)))\\$(printf %03o $(($1 % 256)))"; }
{
  cat "$IMAGES/Writer.jpg"
  printf 'NIKON APP\0%054d' 0 | tr 0 '\0'
  printf '\0\0\0\1'; size ${#xmp}; printf %s "$xmp"
  printf '\0\0\0\0\0\0\0\0'
  size $((64 + 8 + ${#xmp} + 8 + 20)); printf '\0\0\0\0\0\0/NIKON APP'
} > a.jpg
exiftool -a -G0:1 -s -NikonApp:all -Warning a.jpg
exiftool -v3 a.jpg | tail -20
exiftool -o b.jpg -Comment=changed a.jpg
exiftool -a -G0:1 -s -Comment -NikonApp:all b.jpg
exiftool -o c.jpg -NikonApp:all= -v a.jpg
exiftool -o d.jpg -trailer:all= a.jpg

### canon owner name
exiftool -o a.jpg -Canon:OwnerName="Someone with quite a long name" "$IMAGES/Canon.jpg"
exiftool -o b.jpg -Canon:OwnerName= "$IMAGES/Canon.jpg"
exiftool -a -G1 -s -Canon:all a.jpg

### canon camera settings
exiftool -o a.jpg -Canon:MacroMode=Macro -SelfTimer="5 s, Custom" -Canon:Quality=RAW -ContinuousDrive=Continuous -LensType="Canon EF 50mm f/1.8" -FocusDistanceUpper=1.5 -FocusDistanceLower=inf -Canon:ISO=400 "$IMAGES/Canon.jpg"
exiftool -a -G1 -s -Canon:all a.jpg

### canon invalid values
exiftool -o a.jpg -Canon:MacroMode=Sometimes -LensType="No such lens" -FocusDistanceUpper=far -CanonFlashMode=9999 "$IMAGES/Canon.jpg"

### canon other changes
exiftool -o a.jpg -ImageDescription="A somewhat longer description" -Artist=me "$IMAGES/Canon.jpg"
exiftool -a -G1 -s -Canon:all a.jpg

### canon custom functions
exiftool -o a.jpg -ExposureLevelIncrements="1-stop set, 1/3-stop comp." -ISOSpeedRange="Enable; Max 1600; Min 200" -ShutterSpeedRange="Enable; Hi 1/4000; Lo 30" -AEBShotCount="3 shots" -AFMicroadjustment="Adjust all by same amount; 5; 0; 0; 0" -SafetyShift="Enable (ISO speed)" "$IMAGES/Canon1DmkIII.jpg"
exiftool -a -G1 -s -CanonCustom:all a.jpg

### canon custom functions with invalid values
exiftool -o a.jpg -SafetyShift=Perhaps -AEBShotCount=many -CanonCustom:FlashFiring= "$IMAGES/Canon1DmkIII.jpg"

### canon verbose
exiftool -o a.jpg -Canon:OwnerName=me -Canon:MacroMode=Macro -CanonCustom:FlashFiring="Does not fire" -v3 "$IMAGES/Canon1DmkIII.jpg"

### canon copy from another camera
exiftool -o a.jpg -tagsFromFile "$IMAGES/Canon.jpg" -Canon:all "$IMAGES/Canon1DmkIII.jpg"
exiftool -a -G1 -s -Canon:all a.jpg

### canon raw files
exiftool -o a.cr2 -Canon:OwnerName=Someone -Canon:MacroMode=Macro "$IMAGES/CanonRaw.cr2"
exiftool -o a.cr3 -Canon:OwnerName=Someone -Canon:LensModel="Some lens" "$IMAGES/CanonRaw.cr3"
exiftool -o a.crw -OwnerName=Someone "$IMAGES/CanonRaw.crw"
exiftool -a -G1 -s -Canon:all -CanonRaw:all a.cr2 a.cr3 a.crw
