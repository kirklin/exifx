# Values of EXIF tags that are converted in an unusual way.

### mwg-creators
# Several creators are stored as one string
cp $IMAGES/Writer.jpg a.jpg
exiftool -use MWG -o b.jpg -MWG:Creator=One -MWG:Creator='Two; Three' -MWG:Creator='with "quotes"' a.jpg
exiftool -use MWG -o c.jpg -MWG:Creator+=Four -MWG:Creator-=One b.jpg
exiftool -use MWG -o d.jpg -EXIF:Artist=x -EXIF:Artist=y a.jpg
exiftool -use MWG -o e.jpg -EXIF:Artist-=y d.jpg
exiftool -o f.jpg -EXIF:Artist=x -EXIF:Artist=y a.jpg
exiftool -a -G1 -s -Artist -Creator -By-line b.jpg c.jpg d.jpg e.jpg f.jpg

### conversion-messages
# The code of some tags leaves a message for the case that the value is wrong
cp $IMAGES/Writer.jpg a.jpg
exiftool -o b.jpg -ExifIFD:LearningOptOutIn=20 a.jpg
exiftool -o c.jpg -ExifIFD:LearningOptOutIn='All Data Mining' -XMP-plus:DataMining=x a.jpg
exiftool -o d.jpg -ExposureTime=1/00 -FNumber=1/0 -ExposureCompensation=1/00 -FlashEnergy=0/0 a.jpg
exiftool -o e.jpg -ExposureTime=1/0x a.jpg
exiftool -a -G1 -s -LearningOptOutIn -ExposureTime -FNumber -ExposureCompensation -FlashEnergy c.jpg d.jpg e.jpg

### geolocate
# Setting this tag sets others
cp $IMAGES/Writer.jpg a.jpg
exiftool -o b.jpg -Geolocate=44.23,-76.48 a.jpg
exiftool -o c.jpg -XMP:Geolocate='Berlin,DE' -v2 a.jpg
exiftool -o d.jpg -EXIF:Geolocate='Paris,FR' a.jpg
exiftool -o e.jpg -Geolocate=nowhere a.jpg
exiftool -o f.jpg -Geolocate=London a.jpg
exiftool -o g.jpg -Geolocate= b.jpg
exiftool -a -G1 -s -XMP:all -GPS:all b.jpg c.jpg d.jpg e.jpg f.jpg g.jpg

### gps-coordinates-and-times
# All ways to write coordinates and times, also in one value for both coordinates.
cp $IMAGES/Writer.jpg a.jpg
while read -r i; do
  echo "== $i"
  exiftool -q -gps:all= -overwrite_original a.jpg
  exiftool -v2 -GPSLatitude="$i" -GPSLongitude="$i" -GPSLatitudeRef="$i" -GPSLongitudeRef="$i" -XMP:GPSLatitude="$i" -XMP:GPSLongitude="$i" \
    -GPSDestLatitude="$i" -GPSDestLongitude="$i" -GPSDestLatitudeRef="$i" -GPSDestLongitudeRef="$i" -overwrite_original a.jpg
  exiftool -a -G1 -s -'GPS*' a.jpg; exiftool -a -G1 -s -n -'GPS*' a.jpg; exiftool -a -G1 -s -c '%+.6f' -'GPS*' a.jpg
  exiftool -q -gps:all= -xmp:all= -overwrite_original a.jpg
  exiftool -Composite:GPSLatitude="$i" -Composite:GPSLongitude="$i" -Composite:GPSPosition="$i" -overwrite_original a.jpg; exiftool -a -G1 -s -n -'GPS*' a.jpg
  exiftool -q -gps:all= -overwrite_original a.jpg
  exiftool -GPSPosition="$i" -overwrite_original a.jpg; exiftool -a -G1 -s -'GPS*' a.jpg
done <<'END'
51.5 N, 0.1 W
51 deg 30' 0.00" North, 0 deg 6' 0.00" West
51.5S,0.1E
51.5 south, 179.99999999999 east
51.5, -0.1
51 30 0 S 0 6 0 W
-51 59 59.9999999 S
12.5 S
12.5 s
12.5 West
inf
12 undef
abc
+12.5e+1 N
N 12.5
.5
5.
1,2,3,4
12 deg 30' N, 13 deg 30' E, more
90 N, 180 E
91 N, 181 E
-0
0 S, 0 W
END
while read -r i; do
  echo "== $i"
  exiftool -GPSTimeStamp="$i" -XMP:GPSTimeStamp="$i" -GPSDateStamp="$i" -GPSDateTime="$i" -overwrite_original a.jpg
  exiftool -a -G1 -s -'GPS*' a.jpg; exiftool -a -G1 -s -n -'GPS*' a.jpg
done <<'END'
12:30:45
12:30:45.123456789
23:59:59.9999999
12:59:59.99999999999
2024:12:31 23:59:59.9999999Z
12:30
12
1:2:3
99:99:99
-1:2:3
abc
2024:01:02 03:04:05+06:00
END
