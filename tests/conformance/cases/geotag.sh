# Geotagging: read track logs, and write the position for a date and time.

### gpx
cat > a.gpx <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="x"><trk><name>a</name><trkseg>
<trkpt lat="51.5" lon="-0.12"><ele>35.5</ele><time>2011-10-26T12:00:00Z</time><fix>3d</fix><sat>7</sat><hdop>1.2</hdop><vdop>2</vdop><pdop>2.5</pdop></trkpt>
<trkpt lat = "51.6" lon = '-0.10'><ele>40</ele><time>2011-10-26T12:00:10.5Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="51.7" lon="-0.08"><ele>abc</ele><time>2011-10-26T12:00:20+01:00</time><course>271.2</course><speed>5.5</speed><accuracy_horizontal>3</accuracy_horizontal></trkpt>
<trkpt lat="x" lon="-0.08"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>bad</time></trkpt>
<trkpt lat="51.9" lon="-0.07"><ele>0</ele><time>2011-10-26 13:00:30</time><pitch>-3</pitch><roll>4</roll></trkpt>
</trkseg></trk>
<wpt lat="10" lon="20"><time>2011-10-26T14:00:00Z</time></wpt>
<rtept lat="11" lon="21"><time>2011-10-26T14:00:00.25-05:30</time></rtept></gpx>
END
for i in 00Z 05.25Z 10.5Z 15Z 20Z 59+00:00; do
  echo "== $i"; exiftool -v4 -geotag a.gpx -geotime="2011:10:26 12:00:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 11:00:20Z 12:30:00Z 07:00:05 10:59:00Z 19:40:00Z 20:30:00Z 09:30:02.75-02:30; do
  echo "== $i"; exiftool -v4 -geotag a.gpx -geotime="2011:10:26 $i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### gpx-bad-month
cat > a.gpx <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="x"><trk><name>a</name><trkseg>
<trkpt lat="51.5" lon="-0.12"><ele>35.5</ele><time>2011-10-26T12:00:00Z</time><fix>3d</fix><sat>7</sat><hdop>1.2</hdop><vdop>2</vdop><pdop>2.5</pdop></trkpt>
<trkpt lat = "51.6" lon = '-0.10'><ele>40</ele><time>2011-10-26T12:00:10.5Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="51.7" lon="-0.08"><ele>abc</ele><time>2011-10-26T12:00:20+01:00</time><course>271.2</course><speed>5.5</speed><accuracy_horizontal>3</accuracy_horizontal></trkpt>
<trkpt lat="x" lon="-0.08"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>bad</time></trkpt>
<trkpt lat="51.9" lon="-0.07"><ele>0</ele><time>2011-10-26 13:00:30</time><pitch>-3</pitch><roll>4</roll></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>2011-13-26T12:00:30Z</time></trkpt></trkseg></trk>
<wpt lat="10" lon="20"><time>2011-10-26T14:00:00Z</time></wpt>
<rtept lat="11" lon="21"><time>2011-10-26T14:00:00.25-05:30</time></rtept></gpx>
END
for i in 00Z; do
  echo "== $i"; exiftool -v4 -geotag a.gpx -geotime="2011:10:26 12:00:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### gpx-bad-times
cat > a.gpx <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="x"><trk><name>a</name><trkseg>
<trkpt lat="51.5" lon="-0.12"><ele>35.5</ele><time>2011-10-26T12:00:00Z</time><fix>3d</fix><sat>7</sat><hdop>1.2</hdop><vdop>2</vdop><pdop>2.5</pdop></trkpt>
<trkpt lat = "51.6" lon = '-0.10'><ele>40</ele><time>2011-10-26T12:00:10.5Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="51.7" lon="-0.08"><ele>abc</ele><time>2011-10-26T12:00:20+01:00</time><course>271.2</course><speed>5.5</speed><accuracy_horizontal>3</accuracy_horizontal></trkpt>
<trkpt lat="x" lon="-0.08"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>bad</time></trkpt>
<trkpt lat="51.9" lon="-0.07"><ele>0</ele><time>2011-10-26 13:00:30</time><pitch>-3</pitch><roll>4</roll></trkpt>
</trkseg></trk>
<wpt lat="10" lon="20"><time>2011-10-26T14:00:00Z</time></wpt>
<rtept lat="11" lon="21"><time>2011-10-26T14:00:00.25-05:30</time></rtept></gpx>
END
for i in yesterday 2011 2011:13:26 12:00:05Z 2011:13:26\ 12:00:00Z 2011:10:26\ 25:00:00 2011-10-26T12:00:00Z; do
  echo "== $i"; exiftool  -geotag a.gpx -geotime="$i" a.xmp; echo $?; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### gpx-headers
cat > a.gpx <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="x"><trk><name>a</name><trkseg>
<trkpt lat="51.5" lon="-0.12"><ele>35.5</ele><time>2011-10-26T12:00:00Z</time><fix>3d</fix><sat>7</sat><hdop>1.2</hdop><vdop>2</vdop><pdop>2.5</pdop></trkpt>
<trkpt lat = "51.6" lon = '-0.10'><ele>40</ele><time>2011-10-26T12:00:10.5Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="51.7" lon="-0.08"><ele>abc</ele><time>2011-10-26T12:00:20+01:00</time><course>271.2</course><speed>5.5</speed><accuracy_horizontal>3</accuracy_horizontal></trkpt>
<trkpt lat="x" lon="-0.08"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>bad</time></trkpt>
<trkpt lat="51.9" lon="-0.07"><ele>0</ele><time>2011-10-26 13:00:30</time><pitch>-3</pitch><roll>4</roll></trkpt>
</trkseg></trk>
<wpt lat="10" lon="20"><time>2011-10-26T14:00:00Z</time></wpt>
<rtept lat="11" lon="21"><time>2011-10-26T14:00:00.25-05:30</time></rtept></gpx>
END
(printf '\357\273\277'; cat a.gpx) > bom.gpx
sed '1d' a.gpx > no-xml.gpx
tr '\n' '\r' < a.gpx > cr.gpx
sed 's/$/\r/' a.gpx > crlf.gpx
(printf 'comment\n\n'; cat a.gpx) > late.gpx
for i in bom no-xml cr crlf late; do
  echo "== $i"; exiftool -v4 -geotag $i.gpx -geotime='2011:10:26 12:00:03Z' a.xmp; exiftool -s -G1 -xmp:all a.xmp; rm -f a.xmp
done

### options
cat > a.gpx <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="x"><trk><name>a</name><trkseg>
<trkpt lat="51.5" lon="-0.12"><ele>35.5</ele><time>2011-10-26T12:00:00Z</time><fix>3d</fix><sat>7</sat><hdop>1.2</hdop><vdop>2</vdop><pdop>2.5</pdop></trkpt>
<trkpt lat = "51.6" lon = '-0.10'><ele>40</ele><time>2011-10-26T12:00:10.5Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="51.7" lon="-0.08"><ele>abc</ele><time>2011-10-26T12:00:20+01:00</time><course>271.2</course><speed>5.5</speed><accuracy_horizontal>3</accuracy_horizontal></trkpt>
<trkpt lat="x" lon="-0.08"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>bad</time></trkpt>
<trkpt lat="51.9" lon="-0.07"><ele>0</ele><time>2011-10-26 13:00:30</time><pitch>-3</pitch><roll>4</roll></trkpt>
</trkseg></trk>
<wpt lat="10" lon="20"><time>2011-10-26T14:00:00Z</time></wpt>
<rtept lat="11" lon="21"><time>2011-10-26T14:00:00.25-05:30</time></rtept></gpx>
END
cat > a.log <<'END'
$GPGGA,092204.999,4250.5589,S,14718.5084,E,1,04,24.4,19.7,M,,,,0000*1F
$GPGSA,A,3,04,05,,09,12,,,24,,,,,2.5,1.3,2.1*39
$GPRMC,092204.999,A,4250.5589,S,14718.5084,E,0.00,89.68,211200,,*25
$GPGGA,092205.999,4250.5600,S,14718.5100,E,1,05,1.4,20.7,M,,,,0000*1F
$GPRMC,092205.999,A,4250.5600,S,14718.5100,E,3.50,90.68,211200,,*25
$PTNTHPR,85.9,N,-0.9,N,0.8,N*HH
$GPGLL,4250.5589,S,14718.5084,E,092206.999,A*2D
$GPZDA,092207.000,21,12,2000,,*58
$GPVTG,,,,,,,,*00
$GNRMC,092230.000,V,4250.5600,S,14718.5100,E,3.50,90.68,211200,,*25
$GNRMC,092231.000,,4250.5700,N,14718.5200,W,,,320170,,*25
$GNRMC,092232.000,,4250.5700,N,14718.5200,W,,,310170,,*25
END
cat > a.csv <<'END'
Date,Time,Latitude,Longitude,Altitude,Heading,Pitch,Roll,Speed (km/h),Other
26/10/2011,12:00:00.5,51.5,-0.12,35.5,180,1,-2,50,x
26/10/2011,12:00:10,51.6,-0.13,36.5,190,,-3,55,y
2011-10-26,12:00:20+02:00,"51 deg 30' 10.5"" N",0 deg 7' 12" W,37.5,,,,,
2011.10.26,12:00:30-0530,51.6,-0.13
111026,120040,51.7,-0.14,1
bad,12:00:50,51.7,-0.14,1
26/10/2011,bad,51.7,-0.14,1
END
t() {
  echo "== $*"; exiftool -v3 "$@" a.xmp; exiftool -s -G1 -xmp:all a.xmp; rm -f a.xmp
}
t -api geomaxintsecs=7200 -geotag a.gpx -geotime='2011:10:26 12:30:00Z'
t -api geomaxintsecs=0 -geotag a.gpx -geotime='2011:10:26 12:00:05Z'
t -api geomaxextsecs=60 -geotag a.gpx -geotime='2011:10:26 12:30:00Z'
t -api geomaxextsecs=0 -geotag a.gpx -geotime='2011:10:26 10:59:00Z'
for i in K mph m/s x; do t -api geospeedref=$i -geotag a.csv -geotime='2011:10:26 12:00:05Z'; done
for i in 'GPSDOP * 5' '$gpsdop+1' 'gpsdop+' '$GPSDOP / 0' '"a"'; do t -api geohposerr="$i" -geotag a.log -geotime='2000:12:21 09:22:05Z'; done
t -api geomaxhdop=2 -geotag a.log -geotime='2000:12:21 09:22:05Z'
t -api geomaxpdop=2 -geotag a.gpx -geotime='2011:10:26 12:00:05Z'
t -api geominsats=5 -geotag a.log -geotime='2000:12:21 09:22:05Z'
t -api geominsats=9 -geotag a.log -geotime='2000:12:21 09:22:05Z'

### kml-timespan
cat > a.kml <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://earth.google.com/kml/2.2"><Document>
<Placemark><TimeStamp><when>2009-04-03T06:11:10Z</when></TimeStamp><Point><coordinates>-76.5,44.25,100.5</coordinates></Point></Placemark>
<Placemark><TimeSpan><begin>2009-04-03T06:12:00Z</begin><end>2009-04-03T06:13:00Z</end></TimeSpan><LineString><coordinates>-76.6,44.26,101</coordinates></LineString></Placemark>
<Placemark><TimeSpan><begin>2009-04-03T06:14:00Z</begin><end>2009-04-03T06:15:00Z</end></TimeSpan><LineString><coordinates>
-76.6,44.26,101 -76.7,44.27,102
-76.8,44.28,103</coordinates></LineString></Placemark>
<Placemark><TimeSpan><begin>2009-04-03T06:17:00Z</begin><end>2009-04-03T06:16:00Z</end></TimeSpan><Point><coordinates>-76.6,44.26</coordinates></Point></Placemark>
</Document></kml>
END
for i in 11:10Z 12:00Z 12:01Z 12:30Z 14:00Z 14:10Z 14:20Z 14:59Z 15:30Z 16:00Z; do
  echo "== $i"; exiftool -v4 -geotag a.kml -geotime="2009:04:03 06:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### kml
cat > 2.kml <<'END'
<?xml version='1.0' encoding='UTF-8'?>
<kml xmlns='http://www.opengis.net/kml/2.2' xmlns:gx='http://www.google.com/kml/ext/2.2'>
<Document><Placemark><open>1</open><gx:Track><altitudeMode>clampToGround</altitudeMode>
<when>2013-11-13T09:04:31Z</when>
<gx:coord>-76.5 44.25 100</gx:coord>
<when>2013-11-13T09:05:31Z</when>
<gx:coord>-76.6 44.26 0</gx:coord>
</gx:Track></Placemark></Document></kml>
END
cat > 3.kml <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2" xmlns:gx="http://www.google.com/kml/ext/2.2"><Document><Placemark><gx:Track>
<when>2018-01-01T10:00:00Z</when>
<when>2018-01-01T10:01:00Z</when>
<when>2018-01-01T10:02:00Z</when>
<gx:coord>-80.1 43.1 1000</gx:coord>
<gx:coord>-80.2 43.2 2000</gx:coord>
<gx:coord>-80.3 43.3 3000</gx:coord>
</gx:Track></Placemark></Document></kml>
END
cat > 4.kml <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<kml><Document><Placemark><name>1</name><description><table><tr><td>Time:</td><td>2010-02-03 04:05:06.5</td></tr></table></description>
<Point><coordinates>7.5,46.5,1000</coordinates></Point></Placemark></Document></kml>
END
for i in 04:31Z 05:00Z; do
  echo "== $i"; exiftool -v4 -geotag 2.kml -geotime="2013:11:13 09:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 00:30Z 01:45Z; do
  echo "== $i"; exiftool -v4 -geotag 3.kml -geotime="2018:01:01 10:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 05:06.5Z 05:10Z; do
  echo "== $i"; exiftool -v4 -geotag 4.kml -geotime="2010:02:03 04:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### garmin
cat > a.tcx <<'END'
<?xml version="1.0" encoding="UTF-8" standalone="no" ?>
<TrainingCenterDatabase><Activities><Activity Sport="Running"><Lap><Track>
<Trackpoint><Time>2012-03-04T05:06:07Z</Time><Position><LatitudeDegrees>45.1</LatitudeDegrees><LongitudeDegrees>7.6</LongitudeDegrees></Position><AltitudeMeters>239.2</AltitudeMeters><DistanceMeters>0</DistanceMeters></Trackpoint>
<Trackpoint><Time>2012-03-04T05:06:17Z</Time><Position><LatitudeDegrees>45.2</LatitudeDegrees><LongitudeDegrees>7.7</LongitudeDegrees></Position><AltitudeMeters>240</AltitudeMeters></Trackpoint>
</Track></Lap></Activity></Activities></TrainingCenterDatabase>
END
cat > a.xml <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<History><Run><Track><Trackpoint><Position><Latitude>42.5</Latitude><Longitude>-71.25</Longitude><Altitude>54.5</Altitude></Position><Time>2005-01-02T03:04:05Z</Time></Trackpoint></Track></Run></History>
END
for i in 07Z 12Z; do
  echo "== $i"; exiftool -v4 -geotag a.tcx -geotime="2012:03:04 05:06:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 05Z; do
  echo "== $i"; exiftool -v4 -geotag a.xml -geotime="2005:01:02 03:04:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### nmea
cat > a.log <<'END'
$GPGGA,092204.999,4250.5589,S,14718.5084,E,1,04,24.4,19.7,M,,,,0000*1F
$GPGSA,A,3,04,05,,09,12,,,24,,,,,2.5,1.3,2.1*39
$GPRMC,092204.999,A,4250.5589,S,14718.5084,E,0.00,89.68,211200,,*25
$GPGGA,092205.999,4250.5600,S,14718.5100,E,1,05,1.4,20.7,M,,,,0000*1F
$GPRMC,092205.999,A,4250.5600,S,14718.5100,E,3.50,90.68,211200,,*25
$PTNTHPR,85.9,N,-0.9,N,0.8,N*HH
$GPGLL,4250.5589,S,14718.5084,E,092206.999,A*2D
$GPZDA,092207.000,21,12,2000,,*58
$GPVTG,,,,,,,,*00
$GNRMC,092230.000,V,4250.5600,S,14718.5100,E,3.50,90.68,211200,,*25
$GNRMC,092231.000,,4250.5700,N,14718.5200,W,,,320170,,*25
$GNRMC,092232.000,,4250.5700,N,14718.5200,W,,,310170,,*25
END
for i in 22:04.999Z 22:05.5Z 22:07Z 22:20Z 22:31Z 23:00Z; do
  echo "== $i"; exiftool -v4 -geotag a.log -geotime="2000:12:21 09:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### nmea-no-date
cat > a.log <<'END'
$GPGGA,235958.000,4250.5589,N,14718.5084,W,1,04,24.4,19.7,M,,,,0000*1F
$GPGGA,235959.500,4250.5600,N,14718.5000,W,1,04,2.4,19.7,M,,,,0000*1F
$GPGGA,000001.000,4250.5700,N,14718.4900,W,1,,,,M,,,,0000*1F
$GPGGA,000012.000,.5700,N,8.4900,W,1,3,.5,-19.7,M,,,,0000*1F
END
for i in 23:59:59Z 2011:10:26\ 23:59:59Z 2011:01:26\ 18:59:58.5 2011:01:26\ 01:59:58+02:00 2011:01:26\ 00:00:05Z 18:59:58.75-05:00 2011:01:26\ 12:00:00Z; do
  echo "== $i"; exiftool -v4 -geotag a.log -geotime="$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### nmea-magellan
cat > a.log <<'END'
garbage line
$PMGNTRK,4415.026,N,07631.091,W,00092,M,185031.06,A,,020409*65
$PMGNTRK,4415.036,S,07631.191,E,00092,F,185041.06,A,name,020409*65
$PMGNTRK,4415.046,S,07631.291,E,-10.5,F,185051.06,A,*65
$PMGNTRK,4415.046,S,07631.291,E,-10.5,F,185151.06,A,*65
$PMGNTRK,4415.046,S,07631.291,E,-10.5,F,185152.06,A,x,320409*65
END
for i in 50:31.06Z 50:36Z 50:51Z 51:51.1Z; do
  echo "== $i"; exiftool -v4 -geotag a.log -geotime="2009:04:02 18:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### nmea-next-day
cat > a.log <<'END'
xx$GPRMC,235958.000,A,4250.5589,N,14718.5084,W,0.00,89.68,311299,,*25
xx$GPGGA,235958.000,4250.5589,N,14718.5084,W,1,04,24.4,19.7,M,,,,0000*1F
xx$GPGGA,235959.000,4250.5589,N,14718.5084,W,1,04,24.4,19.7,M,,,,0000*1F
xx$GPGGA,000000.000,4250.5589,N,14718.5084,W,1,04,24.4,19.7,M,,,,0000*1F
xx$GPGGA,000030.000,4250.5589,N,14718.5084,W,1,04,24.4,19.7,M,,,,0000*1F
xx$GPRMC,000040.000,A,4250.5589,N,14718.5084,W,0.00,89.68,010100,,*25
xx$PTNTHPR,-85.9,N,-0.9,L,0.8,N*HH
xx$PTNTHPR,85.9,M,1.9,O,0.8,N*HH
END
for i in 1999:12:31\ 23:59:58Z 1999:12:31\ 23:59:59.5Z 2000:01:01\ 00:00:00Z 2000:01:01\ 00:00:35Z; do
  echo "== $i"; exiftool -v4 -geotag a.log -geotime="$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### nmea-zda
cat > a.log <<'END'
$GPGLL,4250.5589,S,14718.5084,E,092206.999,A*2D
$GPRMC,092207.000,A,4250.5600,S,14718.5100,E,3.50,90.68,211200,,*25
$GPGLL,4250.5589,S,14718.5084,E,092216.999,A*2D
$GPZDA,092217.000,21,12,2000,,*58
$GPGLL,4250.5589,S,14718.5084,E,235959.0,A*2D
$GPZDA,000001.000,22,12,2000,,*58
END
for i in 09:22:07Z 09:22:17Z 23:59:59Z 23:59:50Z; do
  echo "== $i"; exiftool -v4 -geotag a.log -geotime="2000:12:21 $i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### igc
cat > 1.igc <<'END'
AFLA001Flight
HFDTE020912
HFPLTPILOT:x
B2359564531208N00557021EA007670089100207
B2359594531208S00557021WV007670089100207
B0000014531208S00557021WA00767-089100207
B0000024531208S00557021WA007670000000207
END
cat > 2.igc <<'END'
AXSY001
HFDTEDATE:020972,01
B1000004531208N00557021EA007670089100207
B0959594531218N00557021EA007670089200207
B0959574531228N00557021EA007670089300207
END
cat > 3.igc <<'END'
AFIL
B1000004531208N00557021EA007670089100207
B1000054531218N00557021EA007670089200207
END
for i in 23:59:57Z 23:59:59.5Z; do
  echo "== $i"; exiftool -v4 -geotag 1.igc -geotime="2012:09:02 $i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 00:00:01Z; do
  echo "== $i"; exiftool -v4 -geotag 1.igc -geotime="2012:09:03 $i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 09:59:58Z 10:00:00Z; do
  echo "== $i"; exiftool -v4 -geotag 2.igc -geotime="1972:09:02 $i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 10:00:02Z; do
  echo "== $i"; exiftool -v4 -geotag 3.igc -geotime="2012:09:02 $i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### text-formats
cat > a.txt <<'END'
Winplus header
TP,D, 44.933666667, -93.186555556, 10/26/2011, 19:07:28, 0
TP,D, +44.9, -93.2, 10/26/2011, 19:08:28, 0
TP,A, 44.9, -93.2, 10/26/2011, 19:08:28, 0
TP,D,44.8,-93.3,1/2/2012,1:2:3, 0
END
cat > b.txt <<'END'
TP,D, 44.933666667, -93.186555556, 26/10/2011, 19:07:28, 0
END
cat > c.txt <<'END'
  1 0015   18.723675   50.672752  149 169.31 22/04/2015 07:06:55 169.31    8.88   28.07 ypr
  2 0016   18.723775   50.672852  150 169.41 22/04/2015 07:06:56.5 169.41    8.98   28.17 ypr
  3 0016   18.723775   50.672852  150 169.41 22/04/2015 07:06 169.41    8.98   28.17 ypr
  4 0016   18.723775   50.672852  150 169.41 22/04/2015 07:06:57 169.41    8.98   ypr
END
cat > d.txt <<'END'
$V02
1763366400,A,45.123456,-75.654321,27110,1500,0,0,0
1763366401.5,A,45.123556,-75.654421,27120,1600,0,0,0
1763366402,V,45.123556,-75.654421,27120,1600,0,0,0
17633664,A,45.123556,-75.654421,27120,1600,0,0,0
END
for i in 07:28Z 07:58Z; do
  echo "== $i"; exiftool -v4 -geotag a.txt -geotime="2011:10:26 19:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 07:28Z; do
  echo "== $i"; exiftool -v4 -geotag b.txt -geotime="2011:10:26 19:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 06:55Z 06:55.75Z; do
  echo "== $i"; exiftool -v4 -geotag c.txt -geotime="2015:04:22 07:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 00:00Z 00:00.6Z; do
  echo "== $i"; exiftool -v4 -geotag d.txt -geotime="2025:11:17 08:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### csv
cat > a.csv <<'END'
Date,Time,Latitude,Longitude,Altitude,Heading,Pitch,Roll,Speed (km/h),Other
26/10/2011,12:00:00.5,51.5,-0.12,35.5,180,1,-2,50,x
26/10/2011,12:00:10,51.6,-0.13,36.5,190,,-3,55,y
2011-10-26,12:00:20+02:00,"51 deg 30' 10.5"" N",0 deg 7' 12" W,37.5,,,,,
2011.10.26,12:00:30-0530,51.6,-0.13
111026,120040,51.7,-0.14,1
bad,12:00:50,51.7,-0.14,1
26/10/2011,bad,51.7,-0.14,1
END
for i in 00:00Z 00:05Z 00:15Z 00:40Z; do
  echo "== $i"; exiftool -v4 -geotag a.csv -geotime="2011:10:26 12:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### csv-tag-names
cat > a.csv <<'END'
GPSDateTime,GPSLatitude,GPSLatitudeRef,GPSLongitude,GPSLongitudeRef,GPSAltitude,GPSSpeed,GPSTrack,GPSPitch,GPSRoll,GPSImgDirection,CameraElevationAngle
2016:07:24 13:47:30Z,51.5,South,0.12,West,10,5.5,1,2,3,4,5
24.07.2016 13:47:40,51.6,N,0.13,E,11,6.5,2,3,4,5,6
2016:07:24 13:47:50.25+02:00,51.6,N,0.13,E,11,6.5,2,3,4,5,6
2016-07-24T13:48:00-05:00,-51.6,S,0.13,E
END
for i in 47:30Z 47:35Z 47:45Z 47:49Z; do
  echo "== $i"; exiftool -v4 -geotag a.csv -geotime="2016:07:24 13:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### csv-columbus
cat > a.csv <<'END'
INDEX,TAG,DATE,TIME,LATITUDE N/S,LONGITUDE E/W,HEIGHT,SPEED,HEADING,VOX
1,T,110622,151515,43.123456N,079.123456W,100,36,180,
2,T,110622,151520,43.123556N,079.123556W,101,72,181,
END
for i in 15:15Z 15:17Z; do
  echo "== $i"; exiftool -v4 -geotag a.csv -geotime="2011:06:22 15:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### csv-delimiters
cat > a.csv <<'END'
Date;Time;Latitude;Longitude;Pitch
26/10/2011;12:00:00;51.5;-0.12;1
26/10/2011;12:00:10;51.6;-0.13;2
END
printf 'Date\tTime\tLat\tLon\tSpeed (m/s)\n26/10/2011\t12:00:00\t51.5\t-0.12\t10\n' > b.csv
printf '\357\273\277Date,Time,Lat,Lon,Speed (mph)\r\n26/10/2011,12:00:00,51.5,-0.12,10\r\n26/10/2011,12:00:10,51.6,-0.13,20\r\n' > c.csv
for i in 05Z; do
  echo "== $i"; exiftool -v4 -csvdelim ';' -geotag a.csv -geotime="2011:10:26 12:00:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 05Z; do
  echo "== $i"; exiftool -v4 -csvdelim '\t' -geotag b.csv -geotime="2011:10:26 12:00:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 05Z; do
  echo "== $i"; exiftool -v4 -geotag c.csv -geotime="2011:10:26 12:00:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 05Z; do
  echo "== $i"; exiftool -v4 -geotag a.csv -geotime="2011:10:26 12:00:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### csv-angles
cat > a.csv <<'END'
Date,Time,Latitude,Longitude,Altitude,Heading,Pitch,Roll,Dir
26/10/2011,12:00:00,10,-170,1,10,-170,170,350
26/10/2011,12:00:10,11,170,2,350,170,-170,10
26/10/2011,12:00:20,12,-170,3,10,-175,175,350
END
for i in 02Z 05Z 08Z 12Z 15Z 18Z; do
  echo "== $i"; exiftool -v4 -geotag a.csv -geotime="2011:10:26 12:00:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### dji
cat > 'DJI_2020-12-02_[07-50-31].csv' <<'END'
Time(seconds),Time(text),Latitude,Longitude,FlightMode,Altitude(m),Speed(m/s),Heading,Pitch,Roll
0,0m 0s,42.1,-71.1,P-GPS,1.5,0,10,1,2
0.1,0m 0.1s,42.2,-71.2,P-GPS,2.5,1,20,2,3
0.2,0m 0.2s,42.3,-71.3,P-GPS,3.5,0,30,3,4
END
cp DJI* a.csv; cp DJI* 'DJI_2020-13-02_[07-50-31].csv'
for i in 31 31.05; do
  echo "== $i"; exiftool -v4 -geotag 'DJI_2020-12-02_[07-50-31].csv' -geotime="2020:12:02 07:50:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 31; do
  echo "== $i"; exiftool -v4 -geotag a.csv -geotime="2020:12:02 07:50:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 31; do
  echo "== $i"; exiftool -v4 -geotag 'DJI_2020-13-02_[07-50-31].csv' -geotime="2020:12:02 07:50:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
sed 's/^0.2,/bad,/' a.csv > 'DJI_2020-12-03_[07-50-31].csv'
for i in 31; do
  echo "== $i"; exiftool -v4 -geotag 'DJI_2020-12-03_[07-50-31].csv' -geotime="2020:12:03 07:50:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### json
cat > 1.json <<'END'
{
  "timelineObjects": [{
    "activitySegment": {
      "startLocation": { "latitudeE7": 451234567, "longitudeE7": -756543210 },
      "waypointPath": { "waypoints": [{
          "latE7": 451234567,
          "lngE7": -756543210
        }] },
      "simplifiedRawPath": { "points": [{
          "latE7": 451244567,
          "lngE7": -756553210,
          "accuracyMeters": 20,
          "timestamp": "2022-11-07T18:00:20.123Z"
        }, {
          "latE7": 451254567,
          "lngE7": -756563210,
          "accuracyMeters": 20,
          "timestamp": "2022-11-07T18:00:10Z"
        }] }
    }
  }]
}
END
cat > 2.json <<'END'
{
  "locations": [{
    "latitudeE7": 451234567,
    "longitudeE7": -756543210,
    "accuracy": 20,
    "timestamp": "2022-11-07T18:00:20.123Z"
  }, {
    "latitudeE7": 451234667,
    "longitudeE7": -756543310,
    "timestamp": "2022-11-07T18:01:20"
  }, {
    "latitudeE7": 0,
    "longitudeE7": -756543310,
    "timestamp": "2022-11-07T18:02:20Z"
  }]
}
END
cat > 3.json <<'END'
[
  {
    "endTime" : "2024-10-30T10:00:00.000-04:00",
    "startTime" : "2024-10-30T08:00:00.000-04:00",
    "timelinePath" : [
      {
        "point" : "geo:45.123456,-75.654321",
        "durationMinutesOffsetFromStartTime" : "5"
      },
      {
        "point" : "geo:45.123556,-75.654421",
        "durationMinutesOffsetFromStartTime" : "10"
      }
    ]
  }
]
END
printf '{\n  "semanticSegments": [\n    {\n      "startTime": "2024-10-30T08:00:00.000-04:00",\n      "endTime": "2024-10-30T10:00:00.000-04:00",\n      "timelinePath": [\n        {\n          "point": "45.123456\302\260, -75.654321\302\260",\n          "time": "2024-10-30T08:05:00.000-04:00"\n        },\n        {\n          "point": "45.123556\302\260, -75.654421\302\260",\n          "time": "2024-10-30T08:15:00.000-04:00"\n        }\n      ]\n    }\n  ]\n}\n' > 4.json
for i in 00:05Z 00:20Z; do
  echo "== $i"; exiftool -v4 -geotag 1.json -geotime="2022:11:07 18:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 01:00Z; do
  echo "== $i"; exiftool -v4 -geotag 2.json -geotime="2022:11:07 18:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 07:30Z; do
  echo "== $i"; exiftool -v4 -geotag 3.json -geotime="2024:10:30 12:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done
for i in 07:30Z; do
  echo "== $i"; exiftool -v4 -geotag 4.json -geotime="2024:10:30 12:$i" a.xmp; exiftool -s -G1 -exif:all -xmp:all a.xmp; rm -f a.xmp
done

### not-a-track
touch empty; printf 'no end of line' > noeol; printf 'line 1\nline 2\n' > text; printf '\377\376<\0?\0x\0m\0l\0\n\0' > utf16
i=0; while [ $i -lt 60 ]; do echo "line $i"; i=$((i+1)); done > long
(cat long; echo '$GPGLL,4250.5589,S,14718.5084,E,092206.999,A*2D') > late
for i in empty noeol text utf16 long late nosuch . $IMAGES/Canon.jpg $IMAGES/PNG.png; do
  echo "== $i"; exiftool -v2 -geotag $i -geotime='2011:10:26 12:00:03Z' a.xmp; echo $?
done

### position-of-files
for i in "$IMAGES/GPS.jpg 2002:07:13\ 19:58:28Z" "$IMAGES/Garmin.fit 2026:04:01\ 10:00:44.5-04:00" "$IMAGES/Garmin.fit 2026:04:01\ 14:00:50Z" "$IMAGES/iPhone.jpg 2020:01:01\ 00:00:00Z"; do
  eval "set -- $i"; echo "== $i"; exiftool -v4 -geotag "$1" -geotime="$2" a.xmp; echo $?; exiftool -s -G1 -xmp:all a.xmp; rm -f a.xmp
done

### samples
t() {
  echo "== $*"; exiftool -v3 "$@" a.xmp; exiftool -n -s -G1 -xmp:all a.xmp; rm -f a.xmp
}
t -geotag $IMAGES/Geotag.gpx -geotime='2003:05:24 17:09:31Z'
t -geotag $IMAGES/Geotag.log -xmp:geotime='2009:04:03 06:11:30-05:00'
t -geotag $IMAGES/Geotag.xml -geotime='2010:07:01 14:00:00+02:00' -geosync=1:30
t -geotag $IMAGES/Geotag.igc -geotime='2001:08:01 12:00:30-02:00' -geosync='2010:01:05 07:00:00Z@2001:08:01 12:00:00-02:00' -geosync='2010:01:05 09:01:00Z@2001:08:01 14:00:00-02:00'
t -geotag $IMAGES/Geotag2.log -geotime='2010:04:24 06:27:30-05:00'
t -geotag $IMAGES/Geotag.kml -geotime='2013:11:13 09:04:31Z'
t -geotag $IMAGES/Geotag3.log -geotime='2014:04:21 07:06:42Z'
t -geotag "$IMAGES/Geotag_DJI_2020-12-02_[07-50-31].csv" -geotime='2020:12:02 07:50:35.3'

### geosync
cat > a.gpx <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="x"><trk><name>a</name><trkseg>
<trkpt lat="51.5" lon="-0.12"><ele>35.5</ele><time>2011-10-26T12:00:00Z</time><fix>3d</fix><sat>7</sat><hdop>1.2</hdop><vdop>2</vdop><pdop>2.5</pdop></trkpt>
<trkpt lat = "51.6" lon = '-0.10'><ele>40</ele><time>2011-10-26T12:00:10.5Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="51.7" lon="-0.08"><ele>abc</ele><time>2011-10-26T12:00:20+01:00</time><course>271.2</course><speed>5.5</speed><accuracy_horizontal>3</accuracy_horizontal></trkpt>
<trkpt lat="x" lon="-0.08"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>bad</time></trkpt>
<trkpt lat="51.9" lon="-0.07"><ele>0</ele><time>2011-10-26 13:00:30</time><pitch>-3</pitch><roll>4</roll></trkpt>
</trkseg></trk>
<wpt lat="10" lon="20"><time>2011-10-26T14:00:00Z</time></wpt>
<rtept lat="11" lon="21"><time>2011-10-26T14:00:00.25-05:30</time></rtept></gpx>
END
t() {
  echo "== $*"; exiftool -v3 -geotag a.gpx "$@" a.xmp; echo $?; exiftool -s -G1 -gps:all -xmp:gps* a.xmp; rm -f a.xmp
}
for i in 5 -5 1:30 -1:02:03.5 '1 00:00:00' .5 abc '' '12:34:56@12:34:50' '2011:01:02 12:34:56.5@12:34:50' '2011:01:02 12:34:56Z@2011:01:02 12:34:50' '23:59:00@2011:01:02 00:01:00' '00:01:00@2011:01:02 23:59:00' 'x@y' '@12:00:00'; do
  t -geosync="$i" -geotime='2011:10:26 12:00:05Z'
done

### geosync-files
cat > a.gpx <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="x"><trk><name>a</name><trkseg>
<trkpt lat="51.5" lon="-0.12"><ele>35.5</ele><time>2011-10-26T12:00:00Z</time><fix>3d</fix><sat>7</sat><hdop>1.2</hdop><vdop>2</vdop><pdop>2.5</pdop></trkpt>
<trkpt lat = "51.6" lon = '-0.10'><ele>40</ele><time>2011-10-26T12:00:10.5Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="51.7" lon="-0.08"><ele>abc</ele><time>2011-10-26T12:00:20+01:00</time><course>271.2</course><speed>5.5</speed><accuracy_horizontal>3</accuracy_horizontal></trkpt>
<trkpt lat="x" lon="-0.08"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>bad</time></trkpt>
<trkpt lat="51.9" lon="-0.07"><ele>0</ele><time>2011-10-26 13:00:30</time><pitch>-3</pitch><roll>4</roll></trkpt>
</trkseg></trk>
<wpt lat="10" lon="20"><time>2011-10-26T14:00:00Z</time></wpt>
<rtept lat="11" lon="21"><time>2011-10-26T14:00:00.25-05:30</time></rtept></gpx>
END
cp $IMAGES/Canon.jpg $IMAGES/GPS.jpg $IMAGES/Nikon.jpg .
for i in GPS.jpg Canon.jpg nosuch.jpg a.gpx 12:00:00@Canon.jpg "2003:12:04 06:46:52Z@Canon.jpg" 12:00:00@nosuch.jpg; do
  echo "== $i"; exiftool -v3 -geotag a.gpx -geosync="$i" -geotime='2011:10:26 12:00:05Z' a.xmp; echo $?; exiftool -s -G1 -xmp:gps* a.xmp; rm -f a.xmp
done

### geosync-drift
for i in 2009:06:01 2010:01:01 2010:12:31 2012:01:01; do
  echo "== $i"; exiftool -v2 -geotag DATETIMEONLY -geosync='2009:01:01 01:00:00Z@2009:01:01 01:00:00Z' -geosync='2011:01:01 02:00:00Z@2011:01:01 01:00:00Z' \
    -geosync='2010:01:01 01:00:00Z@2010:01:01 01:00:00Z' -geotime="$i 01:00:00Z" a.xmp; exiftool -s -G1 -xmp:all a.xmp; rm -f a.xmp
done

### groups
cat > a.gpx <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="x"><trk><name>a</name><trkseg>
<trkpt lat="51.5" lon="-0.12"><ele>35.5</ele><time>2011-10-26T12:00:00Z</time><fix>3d</fix><sat>7</sat><hdop>1.2</hdop><vdop>2</vdop><pdop>2.5</pdop></trkpt>
<trkpt lat = "51.6" lon = '-0.10'><ele>40</ele><time>2011-10-26T12:00:10.5Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="51.7" lon="-0.08"><ele>abc</ele><time>2011-10-26T12:00:20+01:00</time><course>271.2</course><speed>5.5</speed><accuracy_horizontal>3</accuracy_horizontal></trkpt>
<trkpt lat="x" lon="-0.08"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>bad</time></trkpt>
<trkpt lat="51.9" lon="-0.07"><ele>0</ele><time>2011-10-26 13:00:30</time><pitch>-3</pitch><roll>4</roll></trkpt>
</trkseg></trk>
<wpt lat="10" lon="20"><time>2011-10-26T14:00:00Z</time></wpt>
<rtept lat="11" lon="21"><time>2011-10-26T14:00:00.25-05:30</time></rtept></gpx>
END
cp $IMAGES/Writer.jpg a.jpg; cp a.jpg b.jpg; cp $IMAGES/QuickTime.mov a.mov
for i in '' exif: gps: xmp: xmp-exif: iptc: quicktime:; do
  echo "== $i"; exiftool -v2 -geotag a.gpx -"${i}geotime=2011:10:26 12:00:05Z" a.jpg; echo $?
  exiftool -s -G1 -gps:all -xmp:all a.jpg
  exiftool -s -G1 -"${i}geotime=" a.jpg; echo $?; exiftool -s -G1 -gps:all -xmp:all a.jpg; cp b.jpg a.jpg
done
for i in quicktime: keys: itemlist: userdata: xmp:; do
  echo "== $i"; exiftool -overwrite_original -geotag a.gpx -"${i}geotime=2011:10:26 12:00:05Z" a.mov; echo $?
  exiftool -s -G1 -gpscoordinates -xmp:all a.mov
done

### images
cat > a.gpx <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="x"><trk><name>a</name><trkseg>
<trkpt lat="51.5" lon="-0.12"><ele>35.5</ele><time>2011-10-26T12:00:00Z</time><fix>3d</fix><sat>7</sat><hdop>1.2</hdop><vdop>2</vdop><pdop>2.5</pdop></trkpt>
<trkpt lat = "51.6" lon = '-0.10'><ele>40</ele><time>2011-10-26T12:00:10.5Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="51.7" lon="-0.08"><ele>abc</ele><time>2011-10-26T12:00:20+01:00</time><course>271.2</course><speed>5.5</speed><accuracy_horizontal>3</accuracy_horizontal></trkpt>
<trkpt lat="x" lon="-0.08"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>bad</time></trkpt>
<trkpt lat="51.9" lon="-0.07"><ele>0</ele><time>2011-10-26 13:00:30</time><pitch>-3</pitch><roll>4</roll></trkpt>
</trkseg></trk>
<wpt lat="10" lon="20"><time>2011-10-26T14:00:00Z</time></wpt>
<rtept lat="11" lon="21"><time>2011-10-26T14:00:00.25-05:30</time></rtept></gpx>
END
cp $IMAGES/Writer.jpg a.jpg; cp $IMAGES/Writer.jpg b.jpg; cp $IMAGES/Writer.jpg c.jpg; cp $IMAGES/PNG.png d.png
exiftool -q -overwrite_original -datetimeoriginal='2011:10:26 08:00:05' a.jpg; exiftool -q -overwrite_original -datetimeoriginal='2012:10:26 08:00:05' b.jpg
exiftool -v2 -geotag a.gpx a.jpg b.jpg c.jpg d.png; echo $?; exiftool -s -G1 -gps:all -xmp:gps* a.jpg b.jpg c.jpg d.png
exiftool -geotag a.gpx -overwrite_original '-geotime<${datetimeoriginal}-05:00' a.jpg b.jpg; exiftool -s -G1 -gps:all a.jpg
exiftool -geotag= a.jpg; echo $?; exiftool -s -G1 -gps:all a.jpg
exiftool -geotag a.gpx '-xmp:geotime<datetimeoriginal' -globaltimeshift -0:0:1 a.jpg; exiftool -s -G1 -gps:all -xmp:gps* a.jpg

### several-tracks
cat > a1.gpx <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="x"><trk><name>a</name><trkseg>
<trkpt lat="51.5" lon="-0.12"><ele>35.5</ele><time>2011-10-26T12:00:00Z</time><fix>3d</fix><sat>7</sat><hdop>1.2</hdop><vdop>2</vdop><pdop>2.5</pdop></trkpt>
<trkpt lat = "51.6" lon = '-0.10'><ele>40</ele><time>2011-10-26T12:00:10.5Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="51.7" lon="-0.08"><ele>abc</ele><time>2011-10-26T12:00:20+01:00</time><course>271.2</course><speed>5.5</speed><accuracy_horizontal>3</accuracy_horizontal></trkpt>
<trkpt lat="x" lon="-0.08"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>bad</time></trkpt>
<trkpt lat="51.9" lon="-0.07"><ele>0</ele><time>2011-10-26 13:00:30</time><pitch>-3</pitch><roll>4</roll></trkpt>
</trkseg></trk>
<wpt lat="10" lon="20"><time>2011-10-26T14:00:00Z</time></wpt>
<rtept lat="11" lon="21"><time>2011-10-26T14:00:00.25-05:30</time></rtept></gpx>
END
cat > a2.csv <<'END'
Date,Time,Latitude,Longitude,Altitude,Heading,Pitch,Roll,Speed (km/h),Other
26/10/2011,12:00:00.5,51.5,-0.12,35.5,180,1,-2,50,x
26/10/2011,12:00:10,51.6,-0.13,36.5,190,,-3,55,y
2011-10-26,12:00:20+02:00,"51 deg 30' 10.5"" N",0 deg 7' 12" W,37.5,,,,,
2011.10.26,12:00:30-0530,51.6,-0.13
111026,120040,51.7,-0.14,1
bad,12:00:50,51.7,-0.14,1
26/10/2011,bad,51.7,-0.14,1
END
cat > a3.log <<'END'
$GPGGA,235958.000,4250.5589,N,14718.5084,W,1,04,24.4,19.7,M,,,,0000*1F
$GPGGA,235959.500,4250.5600,N,14718.5000,W,1,04,2.4,19.7,M,,,,0000*1F
$GPGGA,000001.000,4250.5700,N,14718.4900,W,1,,,,M,,,,0000*1F
$GPGGA,000012.000,.5700,N,8.4900,W,1,3,.5,-19.7,M,,,,0000*1F
END
exiftool -v4 -geotag a1.gpx -geotag a2.csv -geotime='2011:10:26 12:00:05Z' a.xmp; exiftool -s -G1 -xmp:all a.xmp
exiftool -v2 -geotag 'a[1-3].*' -geotime='2011:10:26 12:00:05Z' b.xmp; exiftool -s -G1 -xmp:all b.xmp
exiftool -v2 -geotag 'a[1-3].*' -geotime='2012:10:26 23:59:59Z' c.xmp; exiftool -s -G1 -xmp:all c.xmp
exiftool -v2 -geotag 'nosuch*.gpx' -geotime='2012:10:26 23:59:59Z' d.xmp; echo $?
exiftool -v4 -geotag "$(cat a2.csv)" -geotime='2011:10:26 12:00:05Z' e.xmp; exiftool -s -G1 -xmp:all e.xmp

### user-tags
cat > a.gpx <<'END'
<?xml version="1.0"?>
<gpx><trk><trkseg>
<trkpt lat="51.5" lon="-0.12" foo="1"><time>2011-10-26T12:00:00Z</time><bar>two</bar><x:Baz>3</x:Baz></trkpt>
<trkpt lat="51.6" lon="-0.13" foo="2"><time>2011-10-26T12:00:10Z</time><bar>four</bar><x:Baz>5</x:Baz></trkpt>
</trkseg></trk></gpx>
END
cat > a.csv <<'END'
Date,Time,Lat,Lon,Foo,Bar
26/10/2011,12:00:00,51.5,-0.12,1,two
26/10/2011,12:00:10,51.6,-0.13,2,four
END
t() {
  echo "== $*"; exiftool -v3 "$@" a.xmp; exiftool -s -G1 -xmp:all -iptc:all a.xmp; rm -f a.xmp
}
t -api 'geousertag=XMP:Title=foo, XMP:Description=bar,XMP-xmp:Label=baz , IPTC:Keywords=bar' -geotag a.gpx -geotime='2011:10:26 12:00:04Z'
t -api geousertag=title=foo -geotag a.gpx -geotime='2011:10:26 12:00:06Z'
t -api geousertag=title=foo,description=Bar -geotag a.csv -geotime='2011:10:26 12:00:10Z'
t -api geousertag=title=time,description=lat,label=trkpt -geotag a.csv -geotime='2011:10:26 12:00:10Z'
cat > a.config <<'END'
%Image::ExifTool::UserDefined = ('Image::ExifTool::GPS::Main' => {
    0xd000 => { Name => 'GPSPitch', Writable => 'rational64s' },
    0xd001 => { Name => 'GPSRoll', Writable => 'rational64s' },
});
%Image::ExifTool::UserDefined::Options = (GeoUserTag => 'XMP:Title=Foo');
1;
END
printf 'Date,Time,Lat,Lon,Pitch,Roll,Foo\n26/10/2011,12:00:00,51.5,-0.12,1,-2,x\n26/10/2011,12:00:10,51.6,-0.13,2,-4,y\n' > b.csv
cp $IMAGES/Writer.jpg a.jpg; exiftool -config a.config -v2 -geotag b.csv -geotime='2011:10:26 12:00:06Z' a.jpg; exiftool -config a.config -s -G1 -gps:all -xmp:all a.jpg
exiftool -config a.config -geotime= a.jpg; exiftool -config a.config -s -G1 -gps:all -xmp:all a.jpg

### geolocate
cat > a.gpx <<'END'
<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="x"><trk><name>a</name><trkseg>
<trkpt lat="51.5" lon="-0.12"><ele>35.5</ele><time>2011-10-26T12:00:00Z</time><fix>3d</fix><sat>7</sat><hdop>1.2</hdop><vdop>2</vdop><pdop>2.5</pdop></trkpt>
<trkpt lat = "51.6" lon = '-0.10'><ele>40</ele><time>2011-10-26T12:00:10.5Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>21.5</gpxtpx:atemp></gpxtpx:TrackPointExtension></extensions></trkpt>
<trkpt lat="51.7" lon="-0.08"><ele>abc</ele><time>2011-10-26T12:00:20+01:00</time><course>271.2</course><speed>5.5</speed><accuracy_horizontal>3</accuracy_horizontal></trkpt>
<trkpt lat="x" lon="-0.08"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.8" lon="-0.08"><time>bad</time></trkpt>
<trkpt lat="51.9" lon="-0.07"><ele>0</ele><time>2011-10-26 13:00:30</time><pitch>-3</pitch><roll>4</roll></trkpt>
</trkseg></trk>
<wpt lat="10" lon="20"><time>2011-10-26T14:00:00Z</time></wpt>
<rtept lat="11" lon="21"><time>2011-10-26T14:00:00.25-05:30</time></rtept></gpx>
END
t() {
  echo "== $*"; exiftool -geotag a.gpx -geotime='2011:10:26 12:00:10Z' "$@" a.xmp; echo $?; exiftool -s -G1 -xmp:all a.xmp; rm -f a.xmp
}
t -geolocate=geotag; t -api geolocation=geotag; t -xmp-iptcext:geolocate=geotag; t -geolocate='geotag,/US/'; t -geolocate='geotag,cc/GB/'; t -geolocate=44,-76; t -geolocate=Kingston,CA
t -xmp:geolocate='Paris,TX'; t -geolocate=nosuch
cp $IMAGES/Writer.jpg a.jpg; exiftool -geolocate=44,-76 a.jpg; exiftool -s -G1 -gps:all -iptc:all -xmp:all a.jpg; exiftool -geolocate= a.jpg; exiftool -s -G1 -gps:all -iptc:all -xmp:all a.jpg
cp $IMAGES/GPS.jpg b.jpg; exiftool '-iptc:geolocate<gpsposition' b.jpg; exiftool -s -G1 -iptc:all -xmp:all b.jpg

### interpolation
# Interpolated and copied values for special positions in a track.
t() {
  echo "== $*"; exiftool -v3 "$@" a.xmp; exiftool -s -G1 -xmp:all a.xmp; rm -f a.xmp
}
cat > a.csv <<'END'
Date,Time,Latitude,Longitude,Altitude,Heading,Speed (km/h),Pitch,Roll,Other
26/10/2011,12:00:00.5,51.5,-0.12,35.5,350,50,1,-2,x
26/10/2011,12:00:10,"51,6",-0.13,36.5,10,55,170,-170,y
26/10/2011,12:00:20,51.6,"-0.14",37.5,20,60,-170,"17"0""
26/10/2011,12:00:30,51.7,"-0.15",38.5,30,65,-160,"abc
END
for i in K k M m km/h mph N m/s x ''; do
    t -api geospeedref=$i -geotag a.csv -geotime='2011:10:26 12:00:05Z'
    t -api geospeedref=$i -geotag a.csv -geotime='2011:10:26 11:59:55Z'
done
t -geotag a.csv -geotime='2011:10:26 12:00:15Z'
t -geotag a.csv -geotime='2011:10:26 12:00:25Z'
# fixes without a position
cat > a.log <<'END'
$GPZDA,092200.000,21,12,2000,,*58
$GPGLL,4250.5589,S,14718.5084,E,092200.999,A*2D
$GPZDA,092211.000,21,12,2000,,*58
$GPZDA,092222.000,21,12,2000,,*58
$GPGLL,4251.5589,S,14719.5084,E,092222.500,A*2D
$GPZDA,092233.000,21,12,2000,,*58
END
for i in 09:22:05 09:22:12 09:22:21 09:22:30 09:22:40; do t -geotag a.log -geotime="2000:12:21 ${i}Z"; done
# an altitude that is only found with the larger limit
cat > a.gpx <<'END'
<gpx><trk><trkseg>
<trkpt lat="51.0" lon="-0.10"><ele>10</ele><time>2011-10-26T12:00:00Z</time></trkpt>
<trkpt lat="51.1" lon="-0.11"><time>2011-10-26T12:00:20Z</time></trkpt>
<trkpt lat="51.2" lon="-0.12"><time>2011-10-26T12:00:30Z</time></trkpt>
<trkpt lat="51.3" lon="-0.13"><ele>40</ele><time>2011-10-26T12:00:55Z</time></trkpt>
</trkseg></trk></gpx>
END
for i in 21 24 26 29; do t -api geomaxintsecs=15 -geotag a.gpx -geotime="2011:10:26 12:00:${i}Z"; done
t -api geomaxintsecs=15 -api geomaxextsecs=15 -geotag a.gpx -geotime='2011:10:26 12:00:24Z'
t -api geomaxintsecs=5 -geotag a.gpx -geotime='2011:10:26 12:00:24Z'

### errors
echo 'some text' > a.txt
exiftool -v3 -geotag a.txt -geotime='2011:10:26 12:00:05Z' -o a.xmp
printf '\001\002\nabc\003\004\005' > a.bin
exiftool -v3 -geotag a.bin -geotime='2011:10:26 12:00:05Z' -o a.xmp
exiftool -v3 -geotime='2011:10:26 12:00:05Z' -o a.xmp
exiftool -v3 -geotag= -geotime='2011:10:26 12:00:05Z' -o a.xmp
exiftool -v3 -geotag DATETIMEONLY -geotime='2011:10:26 12:00:05Z' -o b.xmp
exiftool -v3 -geotag DATETIMEONLY -geotime='12:00:05' -o c.xmp
exiftool -v3 -geotag DATETIMEONLY -geotime='x' -o c.xmp
exiftool -v3 -geotag a.txt -geotag DATETIMEONLY -geotime='2011:10:26 12:00:05.25+01:30' -o c.xmp
exiftool -a -s -G1 -XMP:all b.xmp c.xmp

### dilution-of-precision
t() {
  echo "== $*"; exiftool -v3 "$@" a.xmp; exiftool -s -G1 -xmp:all a.xmp; rm -f a.xmp
}
for i in '<hdop>1.5</hdop>' '<hdop>1.5</hdop><vdop>2</vdop>' '<vdop>2</vdop>' '<pdop>3</pdop><hdop>1.5</hdop>' \
    '<hdop>x</hdop><vdop>y</vdop>' '<pdop>z</pdop>' '<pdop>0</pdop>' '<hdop/>' '<hdop>1.5</hdop><sat>4</sat>'; do
cat > a.gpx <<END
<gpx><trk><trkseg>
<trkpt lat="51.0" lon="-0.10"><ele>10</ele><time>2011-10-26T12:00:00Z</time>$i</trkpt>
<trkpt lat="51.1" lon="-0.11">$i<time>2011-10-26T12:00:20Z</time></trkpt>
<trkpt lat="51.2" lon="-0.12"><hdop>4</hdop><vdop>5</vdop><pdop>6</pdop><sat>7</sat><time>2011-10-26T12:00:30Z</time></trkpt>
</trkseg></trk></gpx>
END
t -geotag a.gpx -geotime='2011:10:26 12:00:05Z'
t -geotag a.gpx -geotime='2011:10:26 12:00:25Z'
t -geotag a.gpx -geotime='2011:10:26 11:59:00Z' -api geohposerr='$gpsdop*2'
t -geotag a.gpx -geotime='2011:10:26 12:00:15Z' -api geomaxpdop=5
t -geotag a.gpx -geotime='2011:10:26 12:00:15Z' -api geomaxhdop=2 -api geomaxpdop=2
t -geotag a.gpx -geotime='2011:10:26 12:00:15Z' -api geominsats=5
done
for i in 'GPSDOP * 5' '$gpsdop+1' 'gpsdop+' '$GPSDOP / 0' '"a"' '"a"+1' 'undef' '""' 'die "x\n"' '0' '-1' '$GPSDOP ** 2' '($GPSDOP > 2) ? 3 : 4'; do
t -api geohposerr="$i" -geotag a.gpx -geotime='2011:10:26 12:00:40Z'
done

### xml-attributes-and-text
t() {
  echo "== $*"; exiftool -v3 "$@" a.xmp; exiftool -s -G1 -xmp:all a.xmp; rm -f a.xmp
}
cat > a.gpx <<'END'
<?xml version="1.0"?><gpx><trk><trkseg>
<trkpt lat="51.0" lon="-0.10" ele="10" atemp="20.5" speed="3" accuracy_horizontal="7" course="33" time="2011-10-26T12:00:00Z"/>
<trkpt lat="51.1" lon="-0.11" ele="abc" atemp="21.5" speed="4" accuracy_horizontal="8" course="34" pitch="1" roll="2" track="5" hdop="1.5" time="2011-10-26T12:00:10Z"></trkpt>
<trkpt lat="51.2" x:lon='-0.12' ele="0"><time>2011-10-26T12:00:20Z</time></trkpt>
</trkseg></trk></gpx>
END
for i in 11:59:58 12:00:03 12:00:12 12:00:18 12:00:25; do t -geotag a.gpx -geotime="2011:10:26 ${i}Z"; done
# the track is given as the value of the tag
t -Geotag='<gpx><trkpt lat="1" lon="2"><time>2011-10-26T12:00:00Z</time></trkpt></gpx>' -geotime='2011:10:26 12:00:00Z'
t -Geotag='<?xml version="1.0"?><gpx><trkpt lat="1" lon="2"><time>2011-10-26T12:00:00Z</time></trkpt></gpx>' -geotime='2011:10:26 12:00:00Z'
t -Geotag='$GPGGA,092204.999,4250.5589,S,14718.5084,E,1,04,24.4,19.7,M,,,,0000*1F
$GPRMC,092204.999,A,4250.5589,S,14718.5084,E,0.00,89.68,211200,,*25' -geotime='2000:12:21 09:22:05Z'
t -Geotag='abc
def' -geotime='2000:12:21 09:22:05Z'
# several positions in one place
cat > a.kml <<'END'
<?xml version="1.0"?><kml><Document><Placemark><when>2011-10-26T12:00:00Z</when><when>2011-10-26T12:00:10Z</when><when>2011-10-26T12:00:20Z</when>
<Point><coordinates>1,2,3</coordinates><coordinates>4,5,6</coordinates><coordinates>7,8,9</coordinates></Point></Placemark>
<Placemark><when>2011-10-26T12:01:00Z</when><Point><coordinates>10,20</coordinates><coordinates>40,50,60</coordinates></Point></Placemark></Document></kml>
END
for i in 12:00:00 12:00:05 12:00:15 12:00:59; do t -geotag a.kml -geotime="2011:10:26 ${i}Z"; done

cat > b.kml <<'END'
<?xml version="1.0"?><kml><Document><Placemark><Point><coordinates>1,2,3</coordinates><coordinates>4,5,6</coordinates><coordinates>7,8,9</coordinates></Point>
<TimeSpan><begin>2011-10-26T12:00:00Z</begin><end>2011-10-26T12:00:20Z</end></TimeSpan></Placemark>
<Placemark><Point><coordinates>10,20</coordinates><coordinates>40,50,60</coordinates></Point>
<TimeSpan><begin>2011-10-26T12:00:20Z</begin><end>2011-10-26T12:01:00Z</end></TimeSpan></Placemark>
<Placemark><Point><coordinates>11,21</coordinates></Point>
<TimeSpan><begin>2011-10-26T12:02:00Z</begin><end>2011-10-26T12:01:00Z</end></TimeSpan></Placemark></Document></kml>
END
for i in 12:00:00 12:00:05 12:00:15 12:00:22 12:00:45 12:01:10; do t -geotag b.kml -geotime="2011:10:26 ${i}Z"; done

### nmea-without-date
t() {
  echo "== $*"; exiftool -v3 "$@" a.xmp; exiftool -s -G1 -xmp:all a.xmp; rm -f a.xmp
}
# the first sentence has no time
cat > a.log <<'END'
$PTNTHPR,85.9,N,-0.9,N,0.8,N*HH
$GPGLL,4250.5589,S,14718.5084,E,092206.999,A*2D
$PTNTHPR,86.9,N,-1.9,N,1.8,N*HH
$GPGLL,4250.6589,S,14718.6084,E,092207.999,A*2D
END
t -geotag a.log -geotime='2000:12:21 09:22:07Z'
t -geotag a.log -geotime='09:22:07'
t -geotag a.log -geotime='09:22:07Z'
# fixes with and without a date
cat > b.log <<'END'
$GPGGA,092204.999,4250.5589,S,14718.5084,E,1,04,24.4,19.7,M,,,,0000*1F
$GPGGA,092214.999,4250.6589,S,14718.6084,E,1,04,24.4,20.7,M,,,,0000*1F
$GPGGA,102204.999,4250.7589,S,14718.7084,E,1,04,24.4,21.7,M,,,,0000*1F
$GPRMC,102204.999,A,4250.7589,S,14718.7084,E,0.00,89.68,211200,,*25
$GPGGA,102214.999,4250.8589,S,14718.8084,E,1,04,24.4,22.7,M,,,,0000*1F
$GPGGA,112214.999,4250.9589,S,14718.9084,E,1,04,24.4,23.7,M,,,,0000*1F
END
for i in 09:22:10 10:22:10 10:22:14 11:22:10; do t -geotag b.log -geotime="2000:12:21 ${i}Z"; t -geotag b.log -geotime="2010:12:21 ${i}Z"; t -geotag b.log -geotime="${i}Z"; done
# a new day begins in a fix
cat > c.log <<'END'
$GPGGA,235959.500,4250.5589,S,14718.5084,E,1,04,24.4,19.7,M,,,,0000*1F
$GPRMC,000000.500,A,4250.7589,S,14718.7084,E,0.00,89.68,221200,,*25
$GPGGA,000001.500,4250.6589,S,14718.6084,E,1,04,24.4,20.7,M,,,,0000*1F
END
for i in '2000:12:21 23:59:59Z' '2000:12:22 00:00:00Z' '2000:12:22 00:00:01Z'; do t -geotag c.log -geotime="$i"; done

### video-same-time
# Several positions of a video have the same time.
perl $TOOLS/timed.pl d gopro
perl -pe 's/2101(11|12)120000/210110120000/g' d/mdat.mp4 > a.mp4
exiftool -ee -G3 -a -s -GPSDateTime -GPSLatitude a.mp4
exiftool -v3 -geotag a.mp4 -geotime='2021:01:10 12:00:00Z' b.xmp
exiftool -v3 -geotag d/mdat.mp4 -geotime='2021:01:10 18:00:00Z' -api geomaxintsecs=90000 c.xmp
exiftool -s -G1 -xmp:all b.xmp c.xmp
rm -r d
