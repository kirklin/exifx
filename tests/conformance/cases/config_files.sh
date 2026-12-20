# The configuration files of the distribution, used as their comments describe it.

### acdsee-write
C=$CORPUS/config_files/acdsee.config; cp $IMAGES/Writer.jpg a.jpg
exiftool -config $C -ACDSeeRegionName=me -ACDSeeRegionType=Face -ACDSeeRegionNameAssignType=Manual -ACDSeeRegionDLYAreaX=0.5 \
  -ACDSeeRegionDLYAreaY=0.25 -ACDSeeRegionDLYAreaW=0.1 -ACDSeeRegionDLYAreaH=0.2 a.jpg; echo $?
exiftool -config $C -a -G1 -s -xmp:all a.jpg
exiftool -config $C -s -RegionInfoACDSeeRegionListName -RegionInfoACDSeeRegionListDLYAreaX a.jpg
exiftool -config $C -s -struct -ACDSeeRegion2MWGRegion -MWGRegion2ACDSeeRegion a.jpg
exiftool -config $C '-RegionInfo<ACDSeeRegion2MWGRegion' a.jpg; echo $?
exiftool -s -j -struct -xmp:all a.jpg

### acdsee-convert
C=$CORPUS/config_files/acdsee.config
R='{AppliedToDimensions={W=100,H=50,Unit=pixel},RegionList=[{Area={X=0.5,Y=0.25,W=0.1,H=0.2,Unit=normalized},Name=One,Type=Face},{Name=Two},{Type=Pet}]}'
cp $IMAGES/Writer.jpg a.jpg; exiftool "-RegionInfo=$R" a.jpg; echo $?
exiftool -config $C '-RegionInfoACDSee<MWGRegion2ACDSeeRegion' a.jpg; echo $?
exiftool -s -j -struct -XMP-acdsee-rs:all a.jpg
R='{Regions=[{Rectangle="0.1, 0.2, 0.3, 0.4",PersonDisplayName=One},{PersonDisplayName=ffffffffffffffff},{Rectangle="1,2"}]}'
cp $IMAGES/Writer.jpg b.jpg; exiftool "-RegionInfoMP=$R" b.jpg; echo $?
exiftool -config $C '-RegionInfoACDSee<MPRegion2ACDSeeRegion' b.jpg; echo $?
exiftool -s -j -struct -XMP-acdsee-rs:all b.jpg
R='[{Name=One,RegionBoundary={RbShape=rectangle,RbUnit=pixel,RbX=2,RbY=3,RbW=4,RbH=5}},{Name=Two,RegionBoundary={RbShape=circle}},{RId=x}]'
cp $IMAGES/Writer.jpg c.jpg; exiftool "-ImageRegion=$R" c.jpg; echo $?
exiftool -config $C '-RegionInfoACDSee<IPTCRegion2ACDSeeRegion' c.jpg; echo $?
exiftool -s -j -struct -XMP-acdsee-rs:all c.jpg

### age
C=$CORPUS/config_files/age.config; cp $IMAGES/Writer.jpg a.jpg
exiftool -DateTimeOriginal='2005:08:27 18:21:00' a.jpg
for b in 1990:09:31 1990Y09M31D '2000:01:02 03:45' 2005:09:26 '2005:08:27 18:21:01' 2004:02:29 '2004-12-31 23:59:59' 2005 nothing '2005:08:27 18:21:00'; do
  exiftool -config $C -userparam "birthday=$b" -age a.jpg; echo $?
done
exiftool -config $C -userparam birthday=2000:01:02 -userparam ageformat='%d years' -age a.jpg
exiftool -config $C -userparam birthday=2000:01:02 -userparam ageformat='%d years %d months %d days %d' -age -age# a.jpg
exiftool -config $C -userparam Birthday=2000:01:02 -p '$filename: $age, $age#' $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/PNG.png
exiftool -config $C -userparam birthday=2000:01:02 -if '$age lt "03:"' -filename -s $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Sony.jpg

### bibble
C=$CORPUS/config_files/bibble.config; cp $IMAGES/Writer.jpg a.jpg
exiftool -config $C -DMFCount=2 '-DMF=[{software=a,versionName=b,settings={settingsVersion=5,layers=[{layerId=1,options={red=1,tint=5}},{layerId=2,name=n}]}}]' a.jpg; echo $?
exiftool -config $C -a -G1 -s -xmp:all a.jpg; exiftool -config $C -s -j -struct -xmp:all a.jpg
exiftool -config $C -listw -XMP-dmf:all | wc
exiftool -config $C -s -DMFSettingsLayersOptionsRed+=7 a.jpg; echo $?
exiftool -config $C -a -G1 -s -xmp:all a.jpg

### convert-regions
C=$CORPUS/config_files/convert_regions.config
R='{Regions=[{Rectangle="0.1, 0.2, 0.3, 0.4",PersonDisplayName=One},{PersonDisplayName=ffffffffffffffff},{Rectangle="1,2"},{PersonEmailDigest=x}]}'
cp $IMAGES/Writer.jpg a.jpg; exiftool "-RegionInfoMP=$R" a.jpg; echo $?
exiftool -config $C '-RegionInfo<MPRegion2MWGRegion' '-ImageRegion<MWGRegion2IPTCRegion' a.jpg; echo $?
exiftool -j -G1 -s -struct -xmp:all a.jpg; exiftool -a -G1 -s -xmp:all a.jpg
exiftool -config $C -a -G1 -s -struct -MyRegion -MyRegion2 -MyRegionMP -MyRegionMP2 -MyRegionIPTC -MyRegionIPTC2 a.jpg; echo $?
cp $IMAGES/Writer.jpg b.jpg; exiftool -tagsfromfile a.jpg -RegionInfo b.jpg; echo $?
exiftool -config $C '-RegionInfoMP<MWGRegion2MPRegion' b.jpg; echo $?
exiftool -config $C -a -G1 -s -struct -xmp:all -composite:all b.jpg
cp $IMAGES/Writer.jpg c.jpg; exiftool -tagsfromfile a.jpg -ImageRegion c.jpg; echo $?
exiftool -config $C '-RegionInfoMP<MWGRegion2MPRegion' '-RegionInfo<MPRegion2MWGRegion' c.jpg; echo $?
exiftool -config $C -a -G1 -s -struct -xmp:all -composite:all c.jpg

### cuepointlist
C=$CORPUS/config_files/cuepointlist.config
printf 'RIFF\302\0\0\0WAVEfmt \20\0\0\0\1\0\1\0\100\37\0\0\100\37\0\0\1\0\10\0data\4\0\0\0\200\200\200\200' > a.wav
printf 'cue \64\0\0\0\2\0\0\0\1\0\0\0\0\0\0\0data\0\0\0\0\0\0\0\0\100\37\0\0\2\0\0\0\2\0\0\0data\0\0\0\0\0\0\0\0\240\17\0\0' >> a.wav
printf 'LIST\112\0\0\0adtllabl\14\0\0\0\1\0\0\0Start 1\0note\12\0\0\0\2\0\0\0hello\0ltxt\34\0\0\0\2\0\0\0\100\37\0\0rgn \0\0\0\0\0\0\0\0Region2\0' >> a.wav
exiftool -config $C -cuepointlist -b a.wav; echo $?
exiftool -config $C -a -G1 -s a.wav --system:all; exiftool -config $C -s -s -s -cuepointlist $IMAGES/RIFF.wav; echo $?

### depthmap
C=$CORPUS/config_files/depthmap.config; cp $IMAGES/Writer.jpg a.jpg
exiftool '-ContainerDirectory=[{Item={Mime=image/jpeg,Length=0,DataURI=primary_image}},{Item={Mime=image/jpeg,Length=6,DataURI=android/depthmap}},{Item={Mime=image/jpeg,Length=4,DataURI=android/confidencemap}}]' a.jpg; echo $?
exiftool -a -G1 -s -xmp:all a.jpg; printf 'DEPTH!CONF' >> a.jpg
exiftool -config $C -a -G1 -s -depthmap -confidencemap -trailer a.jpg; echo $?
exiftool -config $C -b -depthmap a.jpg; echo; exiftool -config $C -b -confidencemap a.jpg; echo
exiftool -config $C -W '%f_%t.%s' -depthmap -confidencemap -b a.jpg; echo $?; ls; cat a_*
exiftool -config $C -a -G1 -s -depthmap -trailer $IMAGES/Canon.jpg $IMAGES/Google.jpg; echo $?

### example-read
C=$CORPUS/config_files/example.config
for f in Canon.jpg CanonRaw.crw Nikon.jpg Nikon.nef DNG.dng Panasonic.rw2 XMP.xmp MWG.jpg QuickTime.mov RIFF.avi PDF.pdf ZIP.zip; do
  exiftool -config $C -a -G1 -s -composite:all -MyShortcut -MyAlias $IMAGES/$f; echo $?
done
exiftool -config $C -b -bigimage $IMAGES/ExifTool.jpg | cksum

### example-write
C=$CORPUS/config_files/example.config; cp $IMAGES/Writer.jpg a.jpg
exiftool -config $C -v2 -NewEXIFTag=12 -GPSPitch=1.5 -GPSRoll=-2 -NewIPTCTag=abcdefghijklmnopqrstuvwxyz -NewXMPxmpTag=x a.jpg; echo $?
exiftool -config $C -xmp-exif:GPSPitch=1.5 -NewXMPxxxTag1=one -NewXMPxxxTag1-de=eins -NewXMPxxxTag2=two -NewXMPxxxTag3=a -NewXMPxxxTag3=b a.jpg; echo $?
exiftool -config $C '-NewXMPxxxStruct=[{X=1,Y=2,Things=[{What=a,Where=b},{What=c}]},{X=3}]' a.jpg; echo $?
exiftool -config $C -G1 -s a.jpg --system:all --exiftool:all --macos:all; exiftool -a -G1 -s -unknown a.jpg --system:all --exiftool:all --macos:all
exiftool -config $C -struct -G1 -s -xmp:all a.jpg; exiftool -config $C -X -xmp:all a.jpg
exiftool -config $C -SomeOtherName=5 -NewXMPxxxStructThingsWhat-=c -NewXMPxxxStructThingsWhere+=d a.jpg; echo $?
exiftool -config $C -struct -G1 -s -xmp:all a.jpg; exiftool -config $C -xmp -b a.jpg
exiftool -config $C -NewXMPxxxStructX=5 a.jpg; echo $?; exiftool -config $C -NewEXIFTag=70000 -NewXMPxxxStructY=1.5 a.jpg; echo $?

### example-write-png
C=$CORPUS/config_files/example.config; cp $IMAGES/PNG.png a.png
exiftool -config $C -v2 -NewPngTag1=one -NewPngTag2=two -NewPngTag3=three -NewPngTag2-de=zwei a.png; echo $?
exiftool -config $C -G1 -s -png:all a.png; exiftool -G1 -s -png:all a.png; exiftool -htmldump a.png | cksum

### example-write-mie
C=$CORPUS/config_files/example.config; cp $IMAGES/MIE.mie a.mie
exiftool -config $C -v2 -NewMieTag1='1.5 (in)' -NewMieTag2=test a.mie; echo $?
exiftool -config $C -G1 -s -mie:all a.mie; exiftool -v3 a.mie | tail -40
exiftool -config $C -NewMieTag1='2.5 cm' a.mie; echo $?; exiftool -config $C -G1 -s -n -NewMieTag1 a.mie
exiftool -config $C -NewMieTag1='2(ft)' a.mie; echo $?

### example-files
C=$CORPUS/config_files/example.config; cp $IMAGES/ExifTool.tif a.xxx; echo 0123abcd > a.yyy; echo x > a.zzz; cp $IMAGES/Writer.jpg a.ttt; cp a.yyy .hidden.yyy
exiftool -config $C -s -filetype -mimetype -filetypeextension -filetypedescription -imagesize a.xxx a.yyy a.zzz a.ttt; echo $?
exiftool -config $C -artist=x a.xxx a.yyy a.zzz a.ttt; echo $?
exiftool -config $C -s -filename .; exiftool -config $C -listf | grep -o 'XXX\|YYY\|ZZZ\|TTT'
exiftool -config $C -listd 2>&1 | head -3; exiftool -config $C -api geolocation=42.06,27.98 -s '-geolocation*' $IMAGES/Canon.jpg

### example-list
C=$CORPUS/config_files/example.config
exiftool -config $C -list -user:all; exiftool -config $C -listw -xmp-xxx:all; exiftool -config $C -list -mie-test:all
exiftool -config $C -f -listx -xmp-xxx:all; exiftool -config $C -f -listx -mie-test:all; exiftool -config $C -listx -exif:NewEXIFTag
exiftool -config $C -listg1 | grep -o 'XMP-xxx\|MIE-Test'

### fotoware
C=$CORPUS/config_files/fotoware.config; cp $IMAGES/Writer.jpg a.jpg
exiftool -config $C -CreatedTime=01234567890123456789 -ProgramVersion=0123456789abc -ProgramVersion#=0123456789abc -ReferenceDate='2020:01:02 03:04:05' a.jpg; echo $?
exiftool -config $C -ReleaseDate=2020:01:02 -CustomField1=one -CustomField20=twenty -UserDefined1=a -UserDefined255=z -JobId=5 a.jpg; echo $?
exiftool -config $C -CustomField21=x -UserDefined256=y a.jpg; echo $?
exiftool -config $C -a -G1 -s -xmp:all a.jpg; exiftool -config $C -ReleaseDate+='0:0:1 0' -ReferenceDate-='1:30' a.jpg; echo $?
exiftool -config $C -d '%d.%m.%Y' -a -G1 -s -xmp-fwl:all a.jpg
exiftool -config $C -listw -xmp-fwu:all | wc; exiftool -config $C -ReferenceDate=yesterday a.jpg; echo $?

### framecount
C=$CORPUS/config_files/frameCount.config
exiftool -config $C -s -G1 -frameCount -SampleSizes $IMAGES/QuickTime.mov $IMAGES/QuickTime.m4a $IMAGES/QuickTime.heic $IMAGES/Canon.jpg; echo $?
exiftool -config $C $IMAGES/QuickTime.mov | wc -l

### gps2utm
C=$CORPUS/config_files/gps2utm.config
exiftool -config $C '-utm*' $IMAGES/GPS.jpg; echo $?
cp $IMAGES/Writer.jpg a.jpg
for i in '60 5' '78 10' '-33.5 151.2' '0 0' '-80 -180' '84.5 0' '-85 12' '83.99 41.99' '45 180'; do
  set -- $i; exiftool -q "-GPSLatitude*=$1" "-GPSLongitude*=$2" a.jpg
  exiftool -config $C -n -s '-utm*' -warning a.jpg; echo $?
done
for d in 'NAD 27' WGS-84 'wgs84' 'Clarke 1880' 'Airy (1830)' 23 'Everest Pakistan' nowhere; do
  exiftool -q '-GPSLatitude*=50.1' '-GPSLongitude*=8.6' "-GPSMapDatum=$d" a.jpg; exiftool -config $C -s '-utm*' -warning a.jpg; echo $?
done
exiftool -config $C -p '$utmzone;$utmeasting;$utmnorthing' $IMAGES/GPS.jpg

### guano
C=$CORPUS/config_files/guano.config
T='GUANO|Version: 1.0\nMake: Wildlife Acoustics\nModel: SM4\nSerial: S4U01\nFirmware Version: 2.1\nTimestamp: 2021-04-05T21:22:23+02:00\nLoc Position: 47.5 -8.25\nLoc Elevation: 412.5\nNote: two words\nAnabat|Battery voltage: 12.1\nSB|Version: 4.2\nSamplerate: 256000\nLength: 5.0\nTE: 1\nFilter HP: 12.0\nSpecies Auto ID: MYO,PIP\n\n'
printf "$T" > g.txt; N=$(wc -c < g.txt)
printf 'RIFF\0\2\0\0WAVEfmt \20\0\0\0\1\0\1\0\100\37\0\0\100\37\0\0\1\0\10\0data\4\0\0\0\200\200\200\200guan' > a.wav
printf "\\$(printf %o $((N % 256)))\\$(printf %o $((N / 256)))\\0\\0" >> a.wav; cat g.txt >> a.wav
exiftool -config $C '-Guano*' a.wav; echo $?; exiftool -config $C -s -d %Y -a -G1 -GuanoTimestamp -GuanoLocPosition# -warning a.wav

### local-time
C=$CORPUS/config_files/local_time.config; cp $IMAGES/Writer.jpg a.jpg
exiftool -q '-GPSLatitude*=40.7' '-GPSLongitude*=-74' -GPSDateStamp=2024:07:01 -GPSTimeStamp=12:34:56.789 -DateTimeOriginal='2024:01:02 03:04:05' -OffsetTimeOriginal=+09:00 -SubSecTimeOriginal=25 a.jpg
exiftool -config $C -s -localtime a.jpg $IMAGES/GPS.jpg $IMAGES/Canon.jpg; echo $?
for t in SubSecDateTimeOriginal datetimeoriginal createdate gpsdatetime EXIF:DateTimeOriginal nosuch; do
  exiftool -config $C -userparam localtag=$t -s -localtime -datetimeoriginal a.jpg; echo $?
done

### nksc
C=$CORPUS/config_files/nksc.config
cat > a.nksc << 'END'
<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about="" xmlns:ast="http://ns.nikon.com/asteroid/1.0/" xmlns:sdc="http://ns.nikon.com/sdc/1.0/" xmlns:nine="http://ns.nikon.com/nine/1.0/">
<ast:about>x</ast:about><ast:version>1.0</ast:version><ast:GPSVersionID>AgMAAA==</ast:GPSVersionID>
<ast:GPSLatitude>AAAAAAAASEAAAAAAAAA+QAAAAAAAAPg/</ast:GPSLatitude><ast:GPSLatitudeRef>AQAAAAAAAAAAAAAA</ast:GPSLatitudeRef>
<ast:GPSLongitude>AAAAAAAAIkAAAAAAAAAkQAAAAAAAAAAA</ast:GPSLongitude><ast:GPSLongitudeRef>AwAAAAAAAAAAAAAA</ast:GPSLongitudeRef>
<ast:GPSAltitude>AAAAAAAAWUA=</ast:GPSAltitude><ast:GPSAltitudeRef>AA==</ast:GPSAltitudeRef><ast:GPSMapDatum>WGS84</ast:GPSMapDatum>
<ast:XMLPackets>PHg6eG1wbWV0YSB4bWxuczp4PSJhZG9iZTpuczptZXRhLyI+PHJkZjpSREYgeG1sbnM6cmRmPSJodHRwOi8vd3d3LnczLm9yZy8xOTk5LzAyLzIyLXJkZi1zeW50YXgtbnMjIj48cmRmOkRlc2NyaXB0aW9uIHhtbG5zOnRpZmY9Imh0dHA6Ly9ucy5hZG9iZS5jb20vdGlmZi8xLjAvIiB0aWZmOk1ha2U9Ik1lIi8+PC9yZGY6UkRGPjwveDp4bXBtZXRhPg==</ast:XMLPackets>
<ast:IPTC>HAIFAAVUaXRsZRwCGQAEV29yZA==</ast:IPTC>
<sdc:appname>ViewNX</sdc:appname><nine:Label>1</nine:Label><nine:Rating>5</nine:Rating><nine:Trim>AAEC</nine:Trim><nine:NineEdits>abc</nine:NineEdits>
</rdf:Description></rdf:RDF></x:xmpmeta>
END
exiftool -config $C -ext nksc -a -G1 -s . --system:all; echo $?; exiftool -config $C -n -a -G1 -s a.nksc --system:all; exiftool -config $C -v a.nksc | grep -v 'File.*Date'; exiftool -a -G1 -s a.nksc --system:all

### novelty-onone-pix4d
for c in novelty onone pix4d; do
  C=$CORPUS/config_files/$c.config; cp $IMAGES/Writer.jpg $c.jpg
  exiftool -config $C -NoveltyIndex=0.123 -Seal=s -XMP-novelty:Seal=t -Mantra=m -UserFlag=1 -XMP-camera:Yaw=1.25 -XMP-camera:Pitch=x -BandName=Red -BandName=Green \
    -GPSXYAccuracy=0.02 -RigCameraIndex=3 -IMUAngularVelocity=abc -SunSensorRelativeRotation=1.5 -SunSensorRelativeRotation=2 $c.jpg; echo $?
  exiftool -config $C -a -G1 -s -b -xmp:all $c.jpg; exiftool -config $C -XMP -b $c.jpg; exiftool -config $C -listw -user:all | cksum
done

### photoshop-paths
C=$CORPUS/config_files/photoshop_paths.config; cp $IMAGES/Writer.jpg a.jpg
P='\0\2\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\1\0\200\0\0\0\100\0\0\0\200\0\0\0\100\0\0\0\200\0\0\0\100\0\0\0\5\0\0\0\0\377\0\0\0\1\0\0\0\0\300\0\0\1\0\0\0\0\300\0\0'
printf "\\0\\0$P" > p1; printf "\\0\\0$P/#Second path#/" > p2; printf 'origin' > o; printf "\\0\\3$P" > p3
exiftool -config $C '-Path7d0#<=p1' '-Path7d1#<=p2' '-OriginPathInfo#<=o' '-WorkingPath#<=p3' a.jpg; echo $?
exiftool -config $C -allpaths a.jpg; echo $?; exiftool -config $C -userparam anchor -allpaths -workingpath a.jpg; exiftool -config $C -userparam anchoronly -a -G1 -s -allpaths a.jpg
exiftool -config $C -allpathpix -workingpathpix a.jpg; exiftool -config $C -s -PathCount -TotalPathPoints -UniquePathPoints a.jpg $IMAGES/Photoshop.psd
cp $IMAGES/Writer.jpg b.jpg; exiftool -config $C -tagsfromfile a.jpg '-allpaths#' -originpathinfo b.jpg; echo $?
exiftool -config $C -userparam anchor -a -G1 -s -photoshop:all -composite:all b.jpg; exiftool -config $C -b -path7d1 b.jpg | cksum
cp $IMAGES/Writer.jpg c.jpg; exiftool -config $C -tagsfromfile a.jpg -allpaths c.jpg; echo $?; exiftool -config $C -allpaths c.jpg
cp $IMAGES/Photoshop.psd d.psd; exiftool -config $C -tagsfromfile a.jpg '-allpaths#' d.psd; echo $?; exiftool -config $C -a -G1 -s -allpaths -pathcount d.psd; exiftool -config $C -v2 -path7d0= d.psd

### picasa-faces
C=$CORPUS/config_files/picasa_faces.config; cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/Writer.jpg b.jpg; cp $IMAGES/CanonRaw.cr2 c.cr2; cp $IMAGES/Writer.jpg d.jpg
cat > contacts.xml << 'END'
<contacts>
 <contact id="1234567890abcdef" name="Ann &amp; Bob" modified_time="x"/>
 <contact id="fedcba0987654321" display="C" name="Carl"/>
</contacts>
END
printf '[Picasa]\nname=x\n[a.jpg]\nbackuphash=1\nfaces=rect64(3f845bcb59418507),1234567890abcdef;rect64(1bcb59418507),fedcba0987654321;rect64(80000000ffffffff),ffffffffffffffff\r\n[c.cr2]\nfaces=rect64(3f845bcb59418507),fedcba0987654321;rect64(1),abc\n[b.jpg]\nfaces=\n' > .picasa.ini
exiftool -q -n -orientation=8 c.cr2
exiftool -config $C -userparam picasacontactsfile=contacts.xml -a -G1 -s -struct '-picasa*' -warning a.jpg b.jpg c.cr2 d.jpg; echo $?
exiftool -config $C -a -G1 -s -struct '-picasa*' -warning a.jpg; echo $?
exiftool -config $C -userparam picasacontactsfile=contacts.xml '-RegionInfo<PicasaToMWGRegion' '-RegionInfoMP<PicasaToMPRegion' '-XMP:Subject<PicasaRegionNames' -ext jpg -ext cr2 .; echo $?
exiftool -a -G1 -s -xmp:all a.jpg c.cr2; exiftool -config $C -userparam picasacontactsfile=contacts.xml '-RegionInfo<PicasaToMWGRegionUnfiltered' '-RegionInfoMP<PicasaToMPRegionUnfiltered' a.jpg c.cr2; echo $?
exiftool -j -struct -G1 -s -xmp:all a.jpg c.cr2

### rotate-regions
C=$CORPUS/config_files/rotate_regions.config; cp $IMAGES/Writer.jpg a.jpg
exiftool '-RegionInfo={AppliedToDimensions={W=100,H=50,Unit=pixel},RegionList=[{Area={X=0.5,Y=0.25,W=0.1,H=0.2,Unit=normalized},Name=One,Type=Face},{Name=Two}]}' \
  '-RegionInfoMP={Regions=[{Rectangle="0.1, 0.2, 0.3, 0.4",PersonDisplayName=One},{PersonDisplayName=Two}]}' a.jpg; echo $?
exiftool -config $C -a -G1 -s -struct '-rotate*' -warning a.jpg; echo $?
for d in 90 180 270; do
  cp a.jpg b.jpg; exiftool -config $C "-RegionInfo<RotateMWGRegionCW$d" "-RegionInfoMP<RotateMPRegionCW$d" b.jpg; echo $?; exiftool -a -G1 -s -xmp:all b.jpg
done

### tiff-version
C=$CORPUS/config_files/tiff_version.config
exiftool -config $C -s -tiffversion $IMAGES/ExifTool.tif $IMAGES/GeoTiff.tif $IMAGES/BigTIFF.btf $IMAGES/Canon.jpg; echo $?
exiftool -config $C -s -api SaveFormat=0 -tiffversion -warning $IMAGES/ExifTool.tif; exiftool -config $C -a -s -G1 -TiffVersion5Tags -TiffVersion6Tags $IMAGES/GeoTiff.tif
cp $IMAGES/ExifTool.tif a.tif; exiftool -all= a.tif; exiftool -config $C -s -tiffversion a.tif; exiftool -Software=x a.tif; exiftool -config $C -s -tiffversion a.tif

### time-zone
C=$CORPUS/config_files/time_zone.config
for f in Canon.jpg GPS.jpg Nikon.jpg NikonD70.jpg Sony.jpg QuickTime.mov QuickTime.heic GoPro.jpg Apple.jpg IPTC.jpg XMP.xmp MWG.jpg Panasonic.jpg Google.jpg; do
  exiftool -config $C -a -G1 -s -timezone -warning $IMAGES/$f
done
cp $IMAGES/Writer.jpg a.jpg
zone() { exiftool -q -all= "$@" a.jpg; exiftool -config $C -a -G1 -s -composite:timezone -warning a.jpg; echo $?; }
zone -OffsetTimeOriginal=+05:30; zone -OffsetTime=-03:00; zone '-TimeZoneOffset=-4 1'
zone -GPSTimeStamp=10:01:00 '-DateTimeOriginal=2020:01:01 18:00:00'
zone -GPSTimeStamp=23:00:00 -GPSDateStamp=2020:01:01 '-CreateDate=2020:01:02 08:46:00'; zone -IPTC:TimeCreated=120000-0330
