# New values: every way to name a tag, a group or a value, and every message about a wrong one.

### names-of-tags-and-groups-1
try() { echo "== $*"; exiftool -v3 "$@" -o new.jpg $IMAGES/Writer.jpg | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)\|^JPEG\|^ *[0-9a-f]\{4\}: '; exiftool -a -G1 -s -x System:all -x File:all -x ExifTool:all new.jpg; rm -f new.jpg; }
for t in -Author:all= -Time:all= -Camera:all= -2Author:all= -Preview:all= -Image:Artist=x -2Image:Artist=x -Author:Artist=x -2Author:Artist=x -1IFD0:Artist=x \
  -0EXIF:Artist=x -0IFD0:Artist=x -1EXIF:Artist=x -3Main:Artist=x -4x:Artist=x -7ID-315:Artist=x -ID-315:Artist=x -7:Artist=x -0ID-315:Artist=x \
  -id-315:artist=x -ID-dc:creator=x -XMP:ID-creator:all=x -ID-Subject:Subject=x -ID-315:all=x -7ID-315:all= '-*:Artist=x' -all:Artist=x \
  -EXIF:all:Artist=x -EXIF:IFD0:Artist=x -EXIF:IFD1:Artist=x -EXIF:XMP:Artist=x -:Artist=x -tag=x -TAG= -TAG-en=x -xmp:TAG=x '-$make=x' '-${make}=x'; do try "$t"; done

### names-of-tags-and-groups-2
try() { echo "== $*"; exiftool -v3 "$@" -o new.jpg $IMAGES/Writer.jpg | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)\|^JPEG\|^ *[0-9a-f]\{4\}: '; exiftool -a -G1 -s -x System:all -x File:all -x ExifTool:all new.jpg; rm -f new.jpg; }
for t in -xyz=x -xyz= -xmp:xyz=x -xyz-de=x -Title-de=x -xmp:Title-DE-ch=x -xmp:Title-x-default=x -xmp:Title-deutsch=x -Artist-de=x -Make-de=x -EXIF:Artist-de=x \
  -Title-de_CH=x -exif:xyz=x -exif:Subject=x -Aperture=x -FileType=x -exif:FileType=x -IFD5:Artist=x -SubIFD1:Artist=x -SubIFD12:Artist=x \
  -Version2:Artist=x -GlobParamIFD:Artist=x -Track1:Title=x -Track2:TrackCreateDate=now -MIE1:Title=x -MIE-Doc:Title=x -MIE2-Doc:Title=x -MIE:Title=x \
  -MIE3:Title-de=x -XMP-dc:Title=x -XMP-xyz:Title=x -xmp-dc:creator=x -XMP-tiff:Make=x -xmp-exif:Make=x -Composite:all=x '-Composite:GPSPosition=1 2' \
  -Canon:ISO=5 -MakerNotes:ISO=; do try "$t"; done

### names-of-tags-and-groups-3
try() { echo "== $*"; exiftool -v3 "$@" -o new.jpg $IMAGES/Writer.jpg | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)\|^JPEG\|^ *[0-9a-f]\{4\}: '; exiftool -a -G1 -s -x System:all -x File:all -x ExifTool:all new.jpg; rm -f new.jpg; }
for t in -Nikon:all= -PreviewIFD:Compression=1 -PreviewIFD:PreviewImage= -System:FileName= -Main:Artist=x -Doc1:Artist=x -Copy1:Artist=x -File:Comment=x \
  -File1:Artist=x '-Artist (1)=x' '-IFD0:Artist (2)=x' -File:all= -JFIF:all= -JFIF:XResolution=5 -ICC_Profile:all= -ICC_Profile:ProfileCopyright=x \
  -Photoshop:all= -Photoshop:XResolution=1 '-ICC*:all=' '-X?P:Title=x' -IPTC:all=x -all:all= '-*=' '-*:*=' -exif:all=x -Trailer:all= \
  -Trailer:Title=x -SEAL:all= -C2PA:all= -JUMBF:all= -ZIP:all= -PNG:Title=x -QuickTime:Title=x -ItemList:Title=x -Keys:Title=x -UserData:Title=x; do try "$t"; done

### all-tags-of-a-group
# (tags with the same name are written in random order)
for t in -all=x -xmp:all=x; do echo "== $t"; exiftool -v3 "$t" -o new.jpg $IMAGES/Writer.jpg | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)\|^JPEG\|^ *[0-9a-f]\{4\}: ' | sort; exiftool -a -G1 -s -x System:all -x File:all -x ExifTool:all new.jpg | sort; rm -f new.jpg; done

### wildcards-in-names
try() { echo "== $*"; exiftool -v3 "$@" -o new.jpg $IMAGES/Writer.jpg | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)\|^JPEG\|^ *[0-9a-f]\{4\}: ' | sed -n 1,200p; exiftool -a -G1 -s -x System:all -x File:all -x ExifTool:all new.jpg; rm -f new.jpg; }
for t in '-iso*=5' '-xmp:*date*=2020:01:02' '-*:iso=5' '-?=x' '-??=x' '-xyz*=x' '-exif:xyz*=x' '-File*=x' '-GPSImg*=5' '-canon:*iso*=5' '-Artis?=me' '-xmp-dc:*=x' '-xmp-dc:*=' '-exif:*by*=x' '-exif:*Resolution=72' '-composite:*=1' '-*Mode*-=1' '-iptc:*Name+=x' '-xmp-xmp:*Date+=1:0' '-*title-de=x' '-ICC_Profile:*=x' '-JFIF:*=1' '-MIE:*=x'; do
  try "$t"; try -wm c "$t"; try -wm g "$t"
done 2>&1 | head -c 3000000

### modes-of-writing
# (the order in which new values are removed is random in ExifTool)
try() { echo "== $*"; exiftool -v3 "$@" -o new.jpg a.jpg | grep -v '^ *Removed new value\|^  \(FileName\|Directory\|File[A-Za-z]*Date\)\|^JPEG\|^ *[0-9a-f]\{4\}: '; exiftool -a -G1 -s -x System:all -x File:all -x ExifTool:all new.jpg; rm -f new.jpg; }
exiftool -q -exif:artist=old -xmp:subject=one -xmp:subject=two -o a.jpg $IMAGES/Writer.jpg
for m in w c g wc wg cg wcg cw x '' W C; do
  try -wm "$m" -artist=new -copyright=new -xmp:subject+=three -xmp:title=t -iptc:city=c -iptc:all= ; try -wm "$m" -xmp:subject-=one -artist-=old -artist=newer -exif:all= -exif:make=m; try -wm "$m" -all= -artist=x
  try -wm "$m" -createdate+=1 -iso=5 -orientation#=3 -gpslatitude=5 -jfif:xresolution=5 -comment=c -tagsfromfile $IMAGES/Canon.jpg -make -model '-title<make' -gps:all; try -wm "$m" '-*artist=x' '-iso*=5'
done

### values-that-are-wrong-1
try() { echo "== $*"; exiftool -v3 "$@" -o new.jpg a.jpg | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)\|^JPEG\|^ *[0-9a-f]\{4\}: '; exiftool -a -G1 -s -x System:all -x File:all -x ExifTool:all new.jpg; rm -f new.jpg; }
cp $IMAGES/Canon.jpg a.jpg
for t in -Artist+= -Artist-= -Subject+= -Subject-= -Make+=x -Make+= -Make-= -Make-=Canon -ISO+=5 -ISO+=x -ISO-=5 -ISO-= -CreateDate+=x -CreateDate-=1 \
  -CreateDate+=1:2:3:4 -CreateDate+= -CreateDate-=2003:12:04\ 06:46:52 -ExposureTime+=1 -ExposureTime+=abc -Orientation+=1 -Orientation#+=1 \
  -Canon:WhiteBalance= -Canon:WhiteBalance=x -Canon:WhiteBalance+=1 -Canon:ISO= '-LocationShown={City=x}' '-Make={a=b}' '-Make={}' '-Make={' \
  '-LocationShown=x' '-LocationShown={x' '-LocationShown={City=x' '-LocationShown={Nope=x}' '-LocationShown+={City=y}' '-LocationShown-={City=y}' \
  '-LocationShownCity=x' '-Subject={a=b}' -Flash=x -Flash=Fired -Flash#=300 -Flash#=70000 -Flash=0x5 -FNumber=x -FNumber=-1 -FNumber=1/0 -FNumber=inf \
  -FNumber=undef -FNumber=1.2.3 -Orientation=x -Orientation=Rotate -Orientation=5 -Orientation=mirror -MeteringMode=s -MeteringMode=Spot \
  -MeteringMode=spo -ExifVersion=1 -ExifVersion=0230 -ExifVersion=02300 -GPSLatitude=x -GPSLatitude=100 -GPSLatitude=-100 -GPSLatitudeRef=x \
  -GPSLatitudeRef=s -GPSAltitude=-5 -GPSAltitudeRef=5 -GPSTimeStamp=x -GPSDateStamp=x -DateTimeOriginal=x -DateTimeOriginal=2020 -SubSecTime=x; do try "$t"; done

### values-that-are-wrong-2
try() { echo "== $*"; exiftool -v3 "$@" -o new.jpg a.jpg | grep -v '^  \(FileName\|Directory\|File[A-Za-z]*Date\)\|^JPEG\|^ *[0-9a-f]\{4\}: '; exiftool -a -G1 -s -x System:all -x File:all -x ExifTool:all new.jpg; rm -f new.jpg; }
cp $IMAGES/Canon.jpg a.jpg
for t in -OffsetTime=x -OffsetTime=+5 -ComponentsConfiguration=x -ComponentsConfiguration=1 -ComponentsConfiguration=1,2,3,0 -UserComment= -UserComment= \
  -XResolution=x -Rating=x -Rating=6 -xmp:Rating=-1 -xmp:MetadataDate=x -xmp:Marked=x -xmp:Marked=true -xmp:Marked=1 \
  -IPTC:City=012345678901234567890123456789012345 -IPTC:DateCreated=x -IPTC:DateCreated=2020 -IPTC:TimeCreated=1 -IPTC:Urgency=x -IPTC:Urgency=9 \
  -IPTC:Keywords+=x -IPTC:CodedCharacterSet=x -ThumbnailImage=x -ThumbnailImage= -PreviewImage=x -JFIF:XResolution=x -JFIF:XResolution=70000 \
  -Photoshop:XResolution=x -Comment= -Comment+=x -Comment-=x -FocalPlaneResolutionUnit=x -SceneCaptureType=x -LensInfo=x -LensInfo='1 2 3' \
  -LensInfo='1 2 3 4' -LensInfo=24-70mm\ f/2.8 -CFAPattern=x -BitsPerSample=x -BitsPerSample='8 8' -BitsPerSample='8 8 8' -MakerNotes=x -MakerNotes= \
  -Exif=x -Exif= -XMP=x -XMP= -ICC_Profile=x -IPTC= -IPTC=x -Now=x -FileSize=5 -FileName=/ -Directory= -FileModifyDate=x -FilePermissions=x \
  -FilePermissions=999 -FileUserID=nosuchuser -FileGroupID=nosuchgroup -HardLink= -SymLink= -Geotag=nosuch.gpx -Geotag= -Geosync=x -Geotime=x \
  -Geolocate=x -ProcessingTime=1 -Error=x -Warning=x; do try "$t"; done
