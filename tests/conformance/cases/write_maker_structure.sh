# Unusual structures of maker notes. The files are made by tiff.pl.

### leica-trailer
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0 next=IFD1
0x10f string "Leica Camera AG"
0x110 string S2
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[#Head+#Leica+#preview] @Head+12
0xa002 int16u 5
ifd IFD1
0x103 int16u 6
0x201 int32u @thumb
0x202 int32u #thumb
hex thumb ffd8ffdb0004000100ffd9
trailer
hex Head 4c454943410002ff
ifd Leica base=-12
0x300 !undef[#preview] @preview+12
0x303 string "Summarit-S 1:2.5/70 CS"
0x304 int32u 1000
0x321 string 12345
hex preview ffd8ffdb000400010000000000ffd9'
exiftool -v3 a.jpg | grep -v 'File.*Date'
exiftool -o b.jpg -Artist=x a.jpg
exiftool -o c.jpg -v2 -Leica:LensType='another lens' a.jpg
exiftool -o d.jpg -v2 -makernotes:all= a.jpg
exiftool -o e.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg
printf '\377\330\377\333\000\004\000\001\377\331' > p.jpg
exiftool -o f.jpg -v2 '-Leica:PreviewImage<=p.jpg' a.jpg
exiftool -o g.jpg -trailer:all= a.jpg
exiftool -o h.jpg -tagsfromfile a.jpg -makernotes -makernotes:all $IMAGES/Writer.jpg

### leica-trailer-2
for model in "LEICA M (Typ 240)" "LEICA S (Typ 006)" "LEICA M MONOCHROM (Typ 246)"; do
rm -f a.jpg
perl $TOOLS/tiff.pl a.jpg "II
jpeg
ifd IFD0
0x10f string \"Leica Camera AG\"
0x110 string \"$model\"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[#Head+#Leica+#preview] @Head+12
trailer
hex Head 4c454943410002ff
ifd Leica base=-12
0x300 !undef[#preview] @preview+12
0x303 string \"Summarit-S 1:2.5/70 CS\"
0x304 int32u 1000
hex preview ffd8ffdb000400010000000000ffd9"
exiftool -a -G1 -s a.jpg | grep -v File
exiftool -o - -Artist=x a.jpg | cksum
exiftool -o - -v2 -Leica:LensType='another lens' a.jpg | cksum
exiftool -o - -all= -tagsfromfile @ -all:all -unsafe a.jpg | cksum
done

### kodak-directories
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string "EASTMAN KODAK COMPANY"
0x110 string "KODAK EASYSHARE Z1085 IS Digital Camera"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Kodak] @Kodak
ifd Kodak
0xfc00 int32u @Sub0
0xfc01 int32u @Sub1
0xfc02 int32u 0
0xfc03 int32u @Sub3
0xfd00 string text
ifd Sub0
0xfa02 int16u 2
hex Sub1 4949
ifd Sub1a base=@Sub1
0x27 int16u 1
0xfb00 string "a string"
hex Sub3 4949
ifd Sub3a base=@Sub3
0x1000 int16u 5
0x2007 !int16u[1] @v7-@Sub3
0x2008 !int16u[1] @v8-@Sub3
0x2009 !int16u[1] @v9-@Sub3
0x200a !int16u[4] @va-@Sub3
0x200b 0[7] 5
data v7 1234
data v8 123456
data v9 12
data va 12345678
data end'
exiftool -v3 a.jpg | grep -v 'File.*Date'
exiftool -o b.jpg -Artist=x a.jpg
exiftool -o c.jpg -v2 -SceneModeUsed=Portrait -OpticalZoom=3 a.jpg
exiftool -o d.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg

### kodak-undef-directories
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string "EASTMAN KODAK COMPANY"
0x110 string "KODAK EASYSHARE M580 Digital Camera"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 49492a0008000000
ifd Kodak base=@Head
0xfc00 !undef[#Sub0Head+#Sub0] @Sub0Head-@Head
0xfc01 !undef[#Sub1Head+#Sub1] @Sub1Head-@Head
0xfd00 string text
hex Sub0Head 4d4d
ifd Sub0 order=MM base=@Sub0Head
0xfa02 int16u 2
0xfa03 string "a text"
hex Sub1Head 4949
ifd Sub1 base=@Sub1Head
0x27 int16u 1
0xfb00 string "a string"
data end'
exiftool -v3 a.jpg | grep -v 'File.*Date'
exiftool -o b.jpg -Artist=x a.jpg
exiftool -o c.jpg -v2 -SceneModeUsed=Portrait -OpticalZoom=3 a.jpg
exiftool -o d.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg

### sony-bad-entries
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string SONY
0x110 string DSC-P10
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
data Head "SONY DSC \0\0\0"
hex Head 534f4e592044534320000000
ifd Sony next=none
0x9001 undef "some data"
0x9002 undef "some more data"
0x9003 int32u 1
0xb000 int8u 1 2 3 4
0xb001 int16u 5
0xb020 string Standard
0xb021 int32u 6500
0xb022 int32u 0
0xb023 77[1] 1
0xb024 99[2] 4
0xb025 0[0]
0xb026 0[1]
data end'
exiftool -o b.jpg -Artist=x a.jpg
exiftool -o c.jpg -v2 -Sony:ColorTemperature=5000 -Sony:Quality=Fine a.jpg
exiftool -o d.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg

### entry-based
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string KYOCERA
0x110 string "FC-S3"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
data Head "KYOCERA           1234"
ifd Kyocera next=none
0x1 !string[8] @v1-@Kyocera-2
0xe00 !undef[#pim] @pim-@Kyocera-14
0x2 !string[10] @v2-@Kyocera-26
0x3 int16u 3
hex v1 3132333435363700
hex pim 5072696e74494d00303330300000010002000100000000
data v2 1234567890
data end'
exiftool -v3 a.jpg | grep -v 'File.*Date'
exiftool -o b.jpg -Artist=x a.jpg
exiftool -o c.jpg -v2 -PrintIM:all= a.jpg
exiftool -o d.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg

### entry-based-2
perl $TOOLS/tiff.pl a.jpg 'MM
jpeg
ifd IFD0
0x10f string "CASIO COMPUTER CO.,LTD"
0x110 string "QV-3000EX"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Casio] @Casio
ifd Casio
0x1 int16u 2
0x2 int16u 2
0x14 int16u 100
0xe00 !undef[#pim] @pim-@Casio-2-36
hex pim 5072696e74494d00303330300000000100020000000100
data end'
exiftool -v3 a.jpg | grep -v 'File.*Date'
exiftool -o b.jpg -Artist=x a.jpg
exiftool -o c.jpg -v2 -Casio:RecordingMode#=3 a.jpg
exiftool -o d.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg

### buggy-samsung
perl $TOOLS/tiff.pl a.srw 'II
ifd IFD0
0x100 int16u 4
0x10f string SAMSUNG
0x110 string EK-GN120
0x111 int32u @one
0x117 int32u #one
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Samsung] @Samsung
ifd Samsung values=SamsungValues
0x1 undef 0100
0x2 int32u 0x2000
0x3 int32u 0x1234567
0xa002 string 1234567
raw 0000000000000000
data SamsungValues
data end
data one x'
exiftool -o b.srw -Artist=x a.srw
exiftool -o c.srw -m -Artist=x a.srw
sed 's/EK-GN120/EK-GN121/' a.srw > d.srw
exiftool -o e.srw -v2 -Artist=x d.srw

### canon-40d
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string Canon
0x110 string "Canon EOS 40D"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Canon] @Canon
ifd Canon
0x1 int16u 10 2 0 3 0 0 0 0
0x6 string "Canon EOS 40D"
0x9 string owner
0 0[1] 1
data end'
exiftool -o b.jpg -Artist=x a.jpg
exiftool -o c.jpg -v2 -OwnerName=y a.jpg
exiftool -o d.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg

### sanyo-offsets
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string "SANYO Electric Co.,Ltd."
0x110 string S4
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 53414e594f000100
ifd Sanyo
0x100 !undef[20000] 10
0x200 !int32u[3] 500
0x201 int16u 2
0x20f !string[10] 20
0xf00 !undef[20] 5000
hex values 000000000100000002000000
data text 1234567890
data end'
exiftool -v3 a.jpg | grep -v 'File.*Date'
exiftool -o b.jpg -Artist=x a.jpg
exiftool -o c.jpg -m -v2 -Sanyo:SanyoQuality='Fine/High' a.jpg
exiftool -o d.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg

### ge2
perl $TOOLS/tiff.pl a.jpg 'II
jpeg
ifd IFD0
0x10f string GENERAL
0x110 string E1035
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0221
0x927c !undef[@end-@Head] @Head
hex Head 47450c000000160000000000
ifd GE base=@Head+6
0x1000 string NORMAL
0x1001 int16u 3
0x1303 !string[10] @text-@Head-6+210
data text 1234567890
data end'
exiftool -v3 a.jpg | grep -v 'File.*Date'
exiftool -o b.jpg -Artist=x a.jpg
exiftool -o c.jpg -v2 -FujiFilm:Sharpness='Normal' a.jpg
exiftool -o d.jpg -all= -tagsfromfile @ -all:all -unsafe a.jpg

### make-not-replaced
# (maker notes are written for the existing make and model if the new values aren't used)
exiftool -Make-=x -Model-=x -o a/ $IMAGES/Canon1DmkIII.jpg $IMAGES/CanonRaw.cr2 $IMAGES/Kodak.jpg $IMAGES/Minolta.mrw
exiftool -Make-=x -Model-=x -o a/ $IMAGES/OlympusE1.jpg $IMAGES/Panasonic.rw2 $IMAGES/SigmaDP2.x3f $IMAGES/Sony.jpg
exiftool -wm c -Make=y -Model=z -o b/ $IMAGES/GE.jpg $IMAGES/JVC.jpg $IMAGES/Minolta.jpg $IMAGES/Ricoh.jpg

### unknown-filter-settings
# (after they were written, settings that aren't known have no name for the files that follow)
perl $TOOLS/tiff.pl a.jpg 'MM
jpeg
ifd IFD0
0x10f string PENTAX
0x110 string "PENTAX K-5"
0x8769 int32u @Exif
ifd Exif
0x9000 undef 0230
0x927c !undef[@end-@Head] @Head
hex Head 414f43004d4d
ifd Pentax
0x1 int16u 1
0x22a !undef[277] @filters-@Head-6
hex filters 0000000000
hex one 03080437003905000000000000000000
hex two 003737024e0000000000000000000000
hex three 00fc043301000000000000000000000000
hex rest 00 x227
hex end'
exiftool -a -G1 -s '-DigitalFilter*' -warning a.jpg
exiftool -v3 -o b.jpg -tagsFromFile @ '-DigitalFilter*' a.jpg -execute -a -G1 -s '-DigitalFilter*' -warning a.jpg
exiftool -o c/ -tagsFromFile @ -all:all a.jpg b.jpg
exiftool -a -G1 -s '-DigitalFilter*' c/a.jpg c/b.jpg

### corrected-maker-notes
# (the number of entries of FocusInfo is impossible. ExifTool corrects it in memory, and copies that)
perl $TOOLS/tiff.pl a.dng 'II
ifd IFD0
0x100 int16u 4
0x10f string OLYMPUS
0x110 string E-M1
0xc612 int8u 1 4 0 0
0xc634 !undef[#adobe+#notes+#focus] @adobe
hex adobe 41646f6265004d616b4e00000034494900001000
hex notes 4f4c594d5055530049490300010050200700100000001e00000000000000
hex focus 4267722c414d6f6d0000000000000105'
exiftool -v3 -U a.dng | grep -v 'File.*Date'
exiftool -o b.jpg -tagsFromFile a.dng -MakerNotes -Make -Model $IMAGES/Writer.jpg
exiftool -o c.dng -all= -tagsFromFile @ -all:all -unsafe a.dng
exiftool -b -MakerNotes a.dng > notes
