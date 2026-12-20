# Files of cameras that tools/testing/cameras.pl makes, with options that `cargo xtask synth` doesn't use

### firmware versions with other characters
# (the version of Reconyx cameras ends with a character of 16 bits)
perl $TOOLS/cameras.pl $EXIFTOOL_DIR d Reconyx_
for options in "-a -G1 -s" -E -h -j -X -php -csv "-csv -charset Latin" "-csv -b -charset UTF8" -T "-t -G -D" "-l -lang de" -args -L; do
  echo "== $options"
  exiftool $options -Reconyx:all d/*
done
exiftool -p 'é$FirmwareVersion é' -p '${FirmwareVersion;$_=length} $WifiFirmwareVersion' d/*
for tag in Comment XMP-dc:Title IPTC:Keywords EXIF:UserComment; do
  exiftool -o "$tag/" -tagsFromFile d/%f.jpg "-$tag<FirmwareVersion" d/*_MF_*
  exiftool -j "-$tag" "$tag"
done
exiftool -overwrite_original '-XMP-dc:Description<é$FirmwareVersion é' -FirmwareVersion=5.6B d/*
exiftool -s -G1 -FirmwareVersion -XMP:all -Warning d
rm -r d

### raw files of Fujifilm with unusual headers
# (the positions in the header change when a longer preview image is written)
perl $TOOLS/cameras.pl $EXIFTOOL_DIR d Fuji_write
for option in "-Artist=me" "-UserComment=$(printf '%5000d' 1)" "-ThumbnailImage=" "-all="; do
  echo "== $option" | cut -c1-30
  exiftool -o out/ "$option" d/*
  exiftool -a -G1 -s -ee --File:all out/* | grep -v 'RAF.*Date'
  cksum out/*
  rm -r out
done
rm -r d

### encrypted positions of dash cams
perl $TOOLS/timed.pl d ligo
exiftool -a -G1 -s -Warning -GPS:all -LIGO:all --System:all d/*
for options in -api\ LigoGPSScale=2 -api\ LigoGPSScale=1.5 -api\ GPSQuadrant=nw -api\ GPSQuadrant=SE -api\ GPSQuadrant=N; do
  echo "== $options"
  exiftool $options -ee -G3 -s -p '$gpslatitude# $gpslongitude#' -Warning d/* 2>&1
  exiftool $options -ee -a -G3 -s -Warning -GPSLatitude -GPSLongitude d/*
done
rm -r d

### infrared images
perl $TOOLS/cameras.pl $EXIFTOOL_DIR d Flir_
exiftool -a -G3:1 -s -ee --System:all d/*
exiftool -a -G1 -s -b -RawThermalImage -EmbeddedImage -PaletteFile d/*.fff d/*.jpg | cksum
exiftool -v3 -ee d/*.seq d/*.fpf | grep -av 'File[A-Za-z]*Date ='
exiftool -validate -warning -error -a d/*
rm -r d

### images of MPF
perl $TOOLS/cameras.pl $EXIFTOOL_DIR d MPF_
exiftool -a -G3:1 -s -ee --System:all d/*
exiftool -a -G3:1 -s -ee3 -MPImage:all -PreviewImage d/*
for tag in MPImage2 MPImage3 PreviewImage MPImage; do
  echo "== $tag"
  exiftool -b "-$tag" d/* | cksum
  exiftool -b -a -ee "-$tag" d/* | cksum
done
exiftool -v3 d/*nested* | grep -av 'File[A-Za-z]*Date ='
exiftool -o out/ -Artist=me d/*
exiftool -a -G1 -s -MPF:all -Composite:all -Warning out
exiftool -overwrite_original -MPF:all= out
exiftool -a -G1 -s -MPF:all -Warning -FileSize# out
rm -r d out

### maker notes of Leica in a trailer
perl $TOOLS/cameras.pl $EXIFTOOL_DIR d Leica_
for options in -F -F100 "-F -v2" -htmldump; do
  echo "== $options"
  exiftool $options -x System:all d/*.jpg | grep -av "File[A-Za-z]*Date ="
done
exiftool -b -MakerNotes d/*.jpg | cksum
exiftool -o out/ -Artist=me -Copyright=x d/*.jpg
exiftool -a -G1 -s --System:all -Warning -Error out
exiftool -v3 out/*S2* | grep -av 'File[A-Za-z]*Date ='
rm -r d out

### maker notes of Phase One
perl $TOOLS/cameras.pl $EXIFTOOL_DIR d Phase_
exiftool -htmldump d/*
exiftool -a -b -G1 -s -MakerNotes:all d/* | cksum
exiftool -o out/ -Artist=me -Phase:SerialNumber=12 -FocalLength=33 d/*
exiftool -a -u -G1 -s --System:all out
rm -r d out

### formats of protobuf data
perl $TOOLS/timed.pl d protobuf
read="exiftool -config $TOOLS/configs/protobuf.config"
$read -a -G3:1 -s -ee --System:all d/unknown*
$read -a -G1 -s -ee -U -n --System:all d/unknown*
$read -v3 -ee d/unknown* | grep -av 'File[A-Za-z]*Date ='
rm -r d

### tags of the windows explorer in videos
perl $TOOLS/cameras.pl $EXIFTOOL_DIR d Microsoft_xtra
for change in Category=new Category+=three Category-=two "SharedUserRating=50" "EncodingTime=2024:01:02 03:04:05.5" \
  Title= "MediaClassPrimaryID=01020304-0506-0708-090A-0B0C0D0E0F10" Other=x all=; do
  echo "== $change"
  exiftool -v2 -o out/ "-Microsoft:$change" d/* | grep -a '^  *[-+] Micro\|image files'
  exiftool -a -G1 -s -Microsoft:all -Warning -Error -Validate out/*
  cksum out/*
  rm -r out
done
rm -r d

### trailers of phones
perl $TOOLS/cameras.pl $EXIFTOOL_DIR d Samsung_ Google_ Vivo OnePlus
for options in "-Artist=me" "-Trailer:all=" "-Samsung:all=" "-Google:all=" "-XMP:all= -XMP:Title=x" "-all="; do
  echo "== $options"
  exiftool -o out/ $options d/*.jpg
  exiftool -a -G1 -s --System:all -Warning -Error out
  cksum out/*
  rm -r out
done
rm d/Google_padding2.jpg # (the verbose output isn't the same for a length with a fraction)
exiftool -v3 d/*.jpg | grep -av 'File[A-Za-z]*Date ='
exiftool -validate -warning -error -a d/*
rm -r d

### status of the extender of olympus cameras
for extender in "0 04 00" "0 08 00" "0 10 00" "0 00 00" "1 04 00" "0 04"; do
  for aperture in 2.8 3 3.01 4; do
    exiftool -q -o a.jpg -n "-Olympus:Extender=$extender" "-MaxApertureValue=$aperture" "$IMAGES/OlympusE1.jpg"
    exiftool -s -G1 -Extender -MaxApertureValue -ExtenderStatus "-ExtenderStatus#" a.jpg
    rm -f a.jpg
  done
done
exiftool -o a.jpg -n "-Olympus:Extender=0 04 00" "-Olympus:LensType=0 99 99" -MaxApertureValue=9 "$IMAGES/OlympusE1.jpg"
exiftool -s -G1 -LensType -Extender -MaxApertureValue -ExtenderStatus a.jpg

### thumbnail of canon before other exif data
# (its embedded information can't be read while a file is written, which has an effect on what follows)
perl $TOOLS/cameras.pl $EXIFTOOL_DIR d Canon_thumbnail
exiftool -a -G1 -s --System:all d/*
for mode in wcg cg; do
  exiftool -v3 -o out/ -wm $mode "-Canon:ThumbnailImage<=$IMAGES/Writer.jpg" -Artist=me d/*
  exiftool -a -G1 -s --System:all out/*
  cksum out/*
  rm -r out
done
rm -r d
