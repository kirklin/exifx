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
