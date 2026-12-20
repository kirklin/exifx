# Lists of tags, groups and file types.

### list-groups
exiftool -listg
exiftool -listg1
exiftool -listg2
exiftool -listg3

### list-groups-others
for i in 4 5 8 9 00 01 03; do echo "[$i]"; exiftool -listg$i; echo $?; done
# (the order of "undef" and "binary" is random, as is that of names that are equal except for
# their case)
exiftool -listg6 | tr ' ' '\n' | sort
exiftool -listg7 | tr ' ' '\n' | sort | cksum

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
for o in -g -f -r -wf -d -w; do echo "[$o]"; exiftool -list $o > out; echo $?; head -2 out; done; rm out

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

### deeply-nested-directories
# (Perl warns about the 100th nested call of a subroutine)
d=a; for i in 1 2 3 4 5 6 7 8 9 10 11; do d=$d/b/b/b/b/b/b/b/b/b/b; done
mkdir -p $d; echo x > $d/x.txt; echo y > a/y.txt
exiftool -r -s3 -filename a
exiftool -r -s3 -filename a/b/b/b/b/b/b/b/b/b/b/b/b
