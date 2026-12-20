# Lists of tags, groups and file types.

### list-groups
exiftool -listg
exiftool -listg1
exiftool -listg2
exiftool -listg3

### list-groups-others
for i in 4 5 6 7 8 9; do echo "[$i]"; exiftool -listg$i; echo $?; done

### list-delete-groups
exiftool -listd

### list-file-types
exiftool -listf
exiftool -listr
exiftool -listwf

### list-file-types-long
exiftool -s -listf; echo; exiftool -l -listf | head -30
exiftool -v -listwf | head -30

### list-writable
exiftool -listw | cksum
exiftool -listw | head -30

### list-all
exiftool -list | cksum
exiftool -list | head -30

### list-of-group
exiftool -list -exif:all
exiftool -listw -xmp-dc:all
exiftool -list -time:all | cksum
exiftool -list -nosuch:all; echo $?
exiftool -list1 -exif:all | head -3; echo $?

### list-of-group-families
exiftool -listw -gps:all
exiftool -list -ifd0:all | head -20
exiftool -list -EXIF:GPS:all | head -20
exiftool -list -EXIF:Time:all | head -20

### list-quiet
exiftool -q -listd; exiftool -q -listg2

### list-group-option
exiftool -list -g; exiftool -list -d; exiftool -list -f | head -2; exiftool -list -r | head -2; exiftool -list -wf | head -2

### list-and-files
exiftool -listd -s -make $IMAGES/Canon.jpg; echo $?

### list-with-execute
exiftool -listg2 -execute -listd; echo $?

### list-geolocation
exiftool -listgeo | head -20
exiftool -listgeo | wc -l
exiftool -listgeo | cksum

### list-geolocation-options
exiftool -listgeo -api geolocminpop=5000000
exiftool -listgeo -api geolocminpop=5000000 -sort -lang de
exiftool -listgeo -api geolocfeature=PPLC -api geolocminpop=3000000
exiftool -listgeo -api geolocminpop=8000000 -api geolocaltnames

### listx-group
exiftool -listx -exif:gps:all | head -200
exiftool -listx -s -xmp-dc:all
exiftool -listx -f -xmp-dc:all
exiftool -listx -f -s -iptc:all | head -50

### listx-lang
exiftool -listx -lang de -s -xmp-dc:all
exiftool -listx -lang de -file:all | head -60

### listx-writable
exiftool -listx -w -xmp-dc:all | head -40

### listx-other
exiftool -listx -composite:all | cksum
exiftool -listx -canon:all | cksum
exiftool -listx -nosuch:all; echo $?
