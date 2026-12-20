# Changes of the EXIF data of JPEG files with maker notes of all manufacturers

### change-exif
ln -s "$IMAGES" i
exiftool -o a/ -Artist='A. Nonymous, with a longer name' -ExposureTime=1/30 i/Apple.jpg i/Canon.jpg i/Canon1DmkIII.jpg i/Casio.jpg i/Casio2.jpg i/CasioQVCI.jpg i/ExifTool.jpg i/FLIR.jpg i/FujiFilm.jpg i/GE.jpg
rm i

### change-exif-2
ln -s "$IMAGES" i
exiftool -o a/ -Artist='A. Nonymous, with a longer name' -ExposureTime=1/30 i/GPS.jpg i/GoPro.jpg i/Google.jpg i/Hasselblad.jpg i/InfiRay.jpg i/JVC.jpg i/JVC2.jpg i/Kodak.jpg i/Minolta.jpg i/Motorola.jpg i/Nikon.jpg i/NikonD2Hs.jpg i/NikonD70.jpg
rm i

### change-exif-3
ln -s "$IMAGES" i
exiftool -o a/ -Artist='A. Nonymous, with a longer name' -ExposureTime=1/30 i/Olympus.jpg i/Olympus2.jpg i/OlympusE1.jpg i/Panasonic.jpg i/Pentax.jpg i/PhotoMechanic.jpg i/Ricoh.jpg i/Ricoh2.jpg i/Sanyo.jpg i/Sigma.jpg i/Sony.jpg i/Unknown.jpg i/ExtendedXMP.jpg i/IPTC.jpg i/MWG.jpg
rm i

### verbose
ln -s "$IMAGES" i
exiftool -o a/ -v3 -Artist=x -FNumber=2.8 i/Canon.jpg i/Casio2.jpg i/Nikon.jpg i/OlympusE1.jpg i/Pentax.jpg i/Sony.jpg i/Panasonic.jpg
rm i

### rebuild
ln -s "$IMAGES" i
exiftool -o a/ -all= -tagsfromfile @ -all:all -unsafe i/Apple.jpg i/Canon.jpg i/Canon1DmkIII.jpg i/Casio.jpg i/Casio2.jpg i/CasioQVCI.jpg i/ExifTool.jpg i/FLIR.jpg i/FujiFilm.jpg i/GE.jpg i/GPS.jpg i/GoPro.jpg i/Google.jpg i/Hasselblad.jpg i/InfiRay.jpg i/JVC.jpg i/JVC2.jpg i/Kodak.jpg
rm i

### rebuild-2
ln -s "$IMAGES" i
exiftool -o a/ -all= -tagsfromfile @ -all:all -unsafe i/Minolta.jpg i/Motorola.jpg i/Nikon.jpg i/NikonD2Hs.jpg i/NikonD70.jpg i/Olympus.jpg i/Olympus2.jpg i/OlympusE1.jpg i/Panasonic.jpg i/Pentax.jpg i/PhotoMechanic.jpg i/Ricoh.jpg i/Ricoh2.jpg i/Sanyo.jpg i/Sigma.jpg i/Sony.jpg i/Unknown.jpg
rm i

### rebuild-exif
ln -s "$IMAGES" i
exiftool -o a/ -exif:all= -tagsfromfile @ -exif:all -unsafe -thumbnailimage -F i/Apple.jpg i/Canon.jpg i/Casio2.jpg i/FujiFilm.jpg i/JVC.jpg i/Kodak.jpg i/Minolta.jpg i/Nikon.jpg i/NikonD70.jpg i/Olympus2.jpg i/OlympusE1.jpg i/Panasonic.jpg i/Pentax.jpg i/Ricoh2.jpg i/Sanyo.jpg i/Sony.jpg
rm i

### byte-order
ln -s "$IMAGES" i
exiftool -o a/ -exifbyteorder=MM -Artist=x i/Apple.jpg i/Canon.jpg i/Casio.jpg i/Olympus.jpg i/Nikon.jpg i/Writer.jpg i/Panasonic.jpg i/Sony.jpg
exiftool -o b/ -exifbyteorder=II -Artist=x i/Apple.jpg i/Canon.jpg i/Casio.jpg i/Olympus.jpg i/Nikon.jpg i/Writer.jpg i/Panasonic.jpg i/Sony.jpg
exiftool -o c/ -all= -tagsfromfile @ -all:all -unsafe -exifbyteorder=II i/Canon.jpg i/Casio2.jpg i/Nikon.jpg i/ExifTool.jpg i/GPS.jpg i/OlympusE1.jpg i/Panasonic.jpg i/Sony.jpg i/Pentax.jpg
exiftool -o d/ -all= -tagsfromfile @ -all:all -unsafe -exifbyteorder=MM i/Canon.jpg i/Casio2.jpg i/Nikon.jpg i/ExifTool.jpg i/GPS.jpg i/OlympusE1.jpg i/Panasonic.jpg i/Sony.jpg i/Pentax.jpg
rm i

### copy-to-other-file
ln -s "$IMAGES" i
exiftool -o a/ -tagsfromfile i/%f.jpg -all:all -unsafe -srcfile i/Writer.jpg i/Canon.jpg
for f in Apple Canon Casio2 FujiFilm GE JVC Kodak Minolta Motorola Nikon NikonD70 Olympus2 Panasonic Pentax Ricoh2 Sanyo Sony Unknown; do
    echo "-o a/$f.jpg -tagsfromfile i/$f.jpg -all:all -unsafe i/Writer.jpg -execute" | tr ' ' '\n'
done > args
exiftool -@ args
for f in Canon Nikon Sony; do
    echo "-o a/$f.tif -tagsfromfile i/$f.jpg -all:all i/GeoTiff.tif -execute" | tr ' ' '\n'
done > args
exiftool -@ args
rm i args

### delete-maker-notes
ln -s "$IMAGES" i
exiftool -o a/ -makernotes:all= i/Apple.jpg i/Canon.jpg i/Casio.jpg i/Casio2.jpg i/FujiFilm.jpg i/Kodak.jpg i/Minolta.jpg i/Nikon.jpg i/Olympus.jpg i/Panasonic.jpg i/Pentax.jpg i/Ricoh.jpg i/Sanyo.jpg i/Sigma.jpg i/Sony.jpg i/Unknown.jpg
exiftool -o b/ -v2 -nikon:all= -canon:all= -sony:all= i/Canon.jpg i/Nikon.jpg i/Sony.jpg
exiftool -o c/ -exif:all= i/Canon.jpg i/Nikon.jpg i/Sony.jpg
exiftool -o d/ -exififd:all= i/Canon.jpg i/Nikon.jpg i/Sony.jpg
exiftool -o e/ -ifd1:all= -ifd0:all= i/Canon.jpg i/Nikon.jpg i/Sony.jpg
exiftool -o f/ -interopifd:all= -gps:all= -v i/Canon.jpg i/Nikon.jpg i/GPS.jpg
rm i

### change-canon
ln -s "$IMAGES" i
exiftool -o a.jpg -v3 -OwnerName='Somebody with a very long name' -Canon:SerialNumber=12345 -MacroMode=Macro i/Canon.jpg
exiftool -o b.jpg -CanonFirmwareVersion='Firmware 2' -CanonModelID='EOS 5D' -Canon:ColorTemperature=5000 i/Canon.jpg
exiftool -o c.jpg -v2 -Canon:LensType='Canon EF 50mm f/1.8' -Canon:WhiteBalance=Shade i/Canon1DmkIII.jpg
exiftool -o d.jpg -Canon:WhiteBalance=Shade -Canon:ISOExpansion=On -v2 i/Canon1DmkIII.jpg
exiftool -o e.jpg -tagsfromfile i/Canon1DmkIII.jpg -Canon:all -v2 i/Canon.jpg
exiftool -o f.jpg -Canon:all= -v i/Canon.jpg
exiftool -o g.jpg -CanonFlashMode= -OwnerName= -v i/Canon.jpg
rm i

### change-nikon
ln -s "$IMAGES" i
exiftool -o a.jpg -v2 -Nikon:Quality=NORMAL -Nikon:ShutterCount=1000 -Nikon:SerialNumber=12345 i/NikonD2Hs.jpg
exiftool -o b.jpg -v2 -Nikon:Quality=NORMAL -Nikon:Lens='18-55mm f/3.5-5.6' -ShootingMode=1 i/NikonD70.jpg
exiftool -o c.jpg -v2 -Nikon:Quality='a long value' i/Nikon.jpg
exiftool -o d.jpg -tagsfromfile i/NikonD70.jpg -Nikon:all i/NikonD2Hs.jpg
rm i

### change-others
ln -s "$IMAGES" i
exiftool -o a.jpg -v2 -Olympus:Quality=HQ -Olympus:ColorMatrix='1 2 3 4 5 6 7 8 9' -Olympus:SerialNumber=1 i/OlympusE1.jpg
exiftool -o b.jpg -v2 -Olympus:Macro=On -BWMode=On -Olympus:all= i/Olympus2.jpg
exiftool -o c.jpg -v2 -Panasonic:ImageQuality=High -Panasonic:Title=t -Panasonic:BabyAge='a long text' i/Panasonic.jpg
exiftool -o d.jpg -v2 -Pentax:Date=2020:01:02 -Pentax:Time=01:02:03 -PentaxModelID='K10D' -Pentax:Quality=Best i/Pentax.jpg
exiftool -o e.jpg -v2 -Sony:Quality=Fine -SonyModelID=ILCE-7 -Sony:WhiteBalance=Auto i/Sony.jpg
exiftool -o f.jpg -v2 -FujiFilm:Sharpness#=4 -FujiFilm:Saturation=High -FujiFilm:Quality='x ' i/FujiFilm.jpg
exiftool -o g.jpg -v2 -Casio:QualityMode=Fine -Casio:Contrast#=2 -Casio:PreviewImage= i/Casio2.jpg
exiftool -o h.jpg -v2 -Minolta:MinoltaQuality=Fine -Minolta:ColorMode=B\&W i/Minolta.jpg
exiftool -o i.jpg -v2 -Kodak:Quality=Fine -KodakModel=x -BurstMode=On i/Kodak.jpg
exiftool -o j.jpg -v2 -RunTimeFlags#=3 -HDRImageType='HDR Image' -Apple:ContentIdentifier=abc i/Apple.jpg
exiftool -o k.jpg -v2 -Ricoh:Sharpness#=1 -RicohRR1Subdir:all= i/Ricoh2.jpg
exiftool -o l.jpg -v2 -Sanyo:SanyoQuality='Fine/High' -Sanyo:Macro=Macro i/Sanyo.jpg
rm i

### preview-image
ln -s "$IMAGES" i
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o a/ -v2 '-PreviewImage<=p.jpg' i/Casio2.jpg i/Canon.jpg
exiftool -o b/ '-PreviewImage<=p.jpg' i/Canon.jpg i/Nikon.jpg i/Olympus.jpg i/OlympusE1.jpg i/Sony.jpg i/Casio2.jpg i/Pentax.jpg i/JVC.jpg i/Minolta.jpg i/PhotoMechanic.jpg i/Unknown.jpg i/ExifTool.jpg
exiftool -o c/ -PreviewImage= -v2 i/Canon.jpg i/Nikon.jpg i/Olympus.jpg i/OlympusE1.jpg i/Sony.jpg i/Casio2.jpg i/Pentax.jpg i/Minolta.jpg
rm i

### thumbnail-image
ln -s "$IMAGES" i
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o a/ '-ThumbnailImage<=p.jpg' i/Canon.jpg i/Nikon.jpg i/Olympus.jpg i/OlympusE1.jpg i/Sony.jpg i/Casio2.jpg i/Pentax.jpg i/Minolta.jpg i/Panasonic.jpg i/FujiFilm.jpg i/Writer.jpg
exiftool -o b/ -v2 -ThumbnailImage= i/Canon.jpg i/Nikon.jpg i/Olympus.jpg i/OlympusE1.jpg i/Sony.jpg i/Casio2.jpg i/Pentax.jpg i/Minolta.jpg i/Panasonic.jpg i/FujiFilm.jpg i/Writer.jpg
rm i

### fix-base
# (the option also takes text, for which Perl gives warnings, and its number is used)
for o in '' -12 7x abc; do for f in Canon Casio2 Pentax; do echo "== [$o] $f"
exiftool "-F$o" -a -G1 -s -MakerNotes:all -Warning $IMAGES/$f.jpg | cksum
exiftool "-F$o" -o a.jpg -artist=me $IMAGES/$f.jpg; echo $?; exiftool -a -G1 -s -MakerNotes:all -Warning a.jpg | cksum
exiftool -api "FixBase=$o" -v2 -o b.jpg -makernotes:all= -tagsfromfile @ -makernotes $IMAGES/$f.jpg; echo $?; rm -f a.jpg b.jpg; done; done
