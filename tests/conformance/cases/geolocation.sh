# Cities for the position or place names in a file, and other databases.

### position
exiftool -api geolocation -geolocation* $IMAGES/GPS.jpg $IMAGES/Garmin.fit $IMAGES/QuickTime.mov
exiftool -api geolocation -geolocation* -n -G1 -s $IMAGES/GPS.jpg

### place-names
exiftool -api geolocation -geolocation* -warning -a $IMAGES/IPTC.jpg $IMAGES/PhotoMechanic.jpg $IMAGES/XMP.jpg
exiftool -api geolocation='$XMP:City,$State' -geolocation* -warning $IMAGES/PhotoMechanic.jpg

### defaults
exiftool -api geolocation='44.23,-76.48' -geolocation* $IMAGES/Writer.jpg
exiftool -api geolocation='Kingston,CA,Ontario' -geolocation* $IMAGES/Writer.jpg
exiftool -api geolocation='Kingston,Ontario,both,45.4,-75.7' -geolocation* $IMAGES/Writer.jpg $IMAGES/GPS.jpg
exiftool -api geolocation='San Jose,CR,num=3' -geolocation* -a -G3 $IMAGES/Writer.jpg
exiftool -api geolocation='Kingston' -geolocation* -warning -a $IMAGES/Writer.jpg
exiftool -api geolocation='Kingston' -api ignoreMinorErrors -geolocation* -warning -a -G3 $IMAGES/Writer.jpg
exiftool -api geolocation='Kingston' -m -geolocation* -warning $IMAGES/Writer.jpg
exiftool -api geolocation='nosuch' -geolocation* -warning $IMAGES/Writer.jpg
exiftool -api geolocation='44.23' -geolocation* -warning $IMAGES/Writer.jpg
exiftool -api geolocation='/^Kingston$/,cc/CA/' -geolocation* -warning $IMAGES/Writer.jpg
exiftool -api geolocation='$nosuch' -geolocation* -warning $IMAGES/GPS.jpg

### options
for i in 'geolocminpop=100000' 'geolocmaxdist=3' 'geolocfeature=PPLA,PPLC' 'geolocfeature=-PPL' 'geolocminpop=1e6' 'geolocaltnames'; do
  echo "== $i"; exiftool -api geolocation -api "$i" -geolocation* -warning $IMAGES/GPS.jpg
done

### all-tags
exiftool -api geolocation -a -G1 -s -x system:all $IMAGES/GPS.jpg
exiftool -api geolocation -json -x system:all $IMAGES/GPS.jpg
exiftool -api geolocation -api verbose=1 -s -geolocationcity $IMAGES/GPS.jpg | grep -v Loaded
exiftool -api geolocation -v2 $IMAGES/GPS.jpg | grep -v Loaded

### languages
exiftool -lang de -api geolocation -geolocation* $IMAGES/GPS.jpg
exiftool -lang fr -api geolocation -geolocation* $IMAGES/GPS.jpg

### geodir
mkdir db db/GeoLang
printf 'Geolocation1.03\0117\n# Test database, cities with > 1000 people\nO\325\027\353\206\000e`\000\000\000\000\000Sydney\n\231\230\202Id\001Y@\001\000\000\001\001Kingston\n\273\224j\210\345\002b0\002\000\001\002\001Rome\n\276\347\221I\235\003Q0\003\000\002\003\002Kingston\n\300\225\271J+\003a\000\003\000\003\003\001Ottawa\n\300\271LK\253\003a\200\004\000\004\003\003Montr\303\251al\n\305{\011\201\253\004b\020\005\000\005\004\001Paris\n\000\000\000\000\001\nAUAustralia\nJMJamaica\nITItaly\nCACanada\nFRFrance\n\000\000\000\000\002\nNew South Wales\nKingston\nLazio\nOntario\nQuebec\n\303\216le-de-France\n\000\000\000\000\003\n\nCitt\303\240 metropolitana di Roma Capitale\nFrontenac County\nOttawa\nMontr\303\251al\nParis\n\000\000\000\000\004\nAustralia/Sydney\nAmerica/Jamaica\nEurope/Rome\nAmerica/Toronto\nEurope/Paris\n\000\000\000\000\005\nPPLA Seat of a First-order Administrative Division\nPPLC Capital of a Political Entity\nPPL Populated Place\nPPLA2 Seat of a Second-order Administrative Division\n\000\000\000\000\000\n' > db/Geolocation.dat
printf 'Town\nThe Harbour City\0000Port\0Citt\303\240 Eterna\0Limestone City\nTown\0Bytown\0\0City of Light\0' > db/AltNames.dat
printf '%%Image::ExifTool::GeoLang::de::Translate = (\n  "CAOntario,Kingston" => "K\303\266nigsstadt",\n  "CA," => "Kanada", Rome => "Rom", "ITLazio," => "Latium", PPLC => "Hauptstadt",\n  ",Paris" => "Paris!", "Ottawa" => "Ottawa*", "CAQuebec,Montr\303\251al," => "Insel",\n);\n1;\n' > db/GeoLang/de.pm
exiftool -api geodir=db -listgeo
exiftool -api geodir=db -listgeo -sort -lang de
exiftool -api geodir=db -listgeo -api geolocaltnames -sort -lang fr
for i in '44,-76' 'kingston,ca' 'Town' 'Bytown' 'City of .*' '/a/,num=5' '41,12,num=4' '44,-76,ci/^[KM]/,both'; do
  for o in '' geolocaltnames; do
    echo "== $i $o"; exiftool -lang de -api geodir=db -api geolocation="$i" -api "$o" -geolocation* -warning -G3 -a $IMAGES/Writer.jpg
  done
done

### geodir-old-version
mkdir db
printf 'Geolocation1.02\0117\n# Test database, cities with > 1000 people\nO\325\027\353\206\000e`\000\000\000\000\002Sydney\n\231\230\202Id\001Y@\001\000\000\001\007Kingston\n\273\224j\210\345\002b0\002\000\001\002\007Rome\n\276\347\221I\235\003Q0\003\000\002\003\001Kingston\n\300\225\271J+\003a\000\003\000\003\003\007Ottawa\n\300\271LK\253\003a\200\004\000\004\003\003Montr\303\251al\n\305{\011\201\253\004b\020\005\000\005\004\007Paris\n\000\000\000\000\001\nAUAustralia\nJMJamaica\nITItaly\nCACanada\nFRFrance\n\000\000\000\000\002\nNew South Wales\nKingston\nLazio\nOntario\nQuebec\n\303\216le-de-France\n\000\000\000\000\003\n\nCitt\303\240 metropolitana di Roma Capitale\nFrontenac County\nOttawa\nMontr\303\251al\nParis\n\000\000\000\000\004\nAustralia/Sydney\nAmerica/Jamaica\nEurope/Rome\nAmerica/Toronto\nEurope/Paris\n\000\000\000\000\000\n' > db/Geolocation.dat
printf 'x\0y\0' > db/AltNames.dat
exiftool -api geodir=db -listgeo
exiftool -api geodir=db -listgeo -api geolocaltnames -sort
exiftool -api geodir=db -api geolocation="44,-76" -geolocation* $IMAGES/Writer.jpg

### geodir-bad
exiftool -api geodir=nosuch -api geolocation -s3 -geolocationcity $IMAGES/GPS.jpg
exiftool -api geodir= -api geolocation -geolocationcity -warning $IMAGES/GPS.jpg
mkdir db
for i in 'junk\n' 'Geolocation1.01\0110\n' 'Geolocation1.04\0110\n' 'Geolocation1.03\0110\n# no number\n' 'Geolocation1.03\0111\n# cities > 5 people\n\0\0\0\0\001\n' ''; do
  printf "$i" > db/Geolocation.dat
  exiftool -api geodir=db -api geolocation -s3 -geolocationcity $IMAGES/GPS.jpg
done

### config-cities
cat > a.config <<'END'
%Image::ExifTool::UserDefined = ();
@Image::ExifTool::UserDefined::Geolocation = (
    ['Sinemorets','burgas','Obshtina Tsarevo','BG','','Europe/Sofia','',400,42.06115,27.97833],
    ['Nowhere','Some Region','Some Sub','XX','Xland','Xland/Capital','PPLZ odd place',1234567,-0.0001,179.9999,'Nada,Nichts','Rien'],
    ['Bad','x'],
    ['Bad2','r','s','CAN','Canada','America/Toronto','',1,2,3],
);
%Image::ExifTool::Geolocation::geoLang = (de => { 'Nowhere' => 'Nirgendwo', 'XX,' => 'X-Land', PPLZ => 'komischer Ort' });
$Image::ExifTool::Geolocation::geoDir = 'db';
1;
END
mkdir db
printf 'Geolocation1.03\0117\n# Test database, cities with > 1000 people\nO\325\027\353\206\000e`\000\000\000\000\000Sydney\n\231\230\202Id\001Y@\001\000\000\001\001Kingston\n\273\224j\210\345\002b0\002\000\001\002\001Rome\n\276\347\221I\235\003Q0\003\000\002\003\002Kingston\n\300\225\271J+\003a\000\003\000\003\003\001Ottawa\n\300\271LK\253\003a\200\004\000\004\003\003Montr\303\251al\n\305{\011\201\253\004b\020\005\000\005\004\001Paris\n\000\000\000\000\001\nAUAustralia\nJMJamaica\nITItaly\nCACanada\nFRFrance\n\000\000\000\000\002\nNew South Wales\nKingston\nLazio\nOntario\nQuebec\n\303\216le-de-France\n\000\000\000\000\003\n\nCitt\303\240 metropolitana di Roma Capitale\nFrontenac County\nOttawa\nMontr\303\251al\nParis\n\000\000\000\000\004\nAustralia/Sydney\nAmerica/Jamaica\nEurope/Rome\nAmerica/Toronto\nEurope/Paris\n\000\000\000\000\005\nPPLA Seat of a First-order Administrative Division\nPPLC Capital of a Political Entity\nPPL Populated Place\nPPLA2 Seat of a Second-order Administrative Division\n\000\000\000\000\000\n' > db/Geolocation.dat
exiftool -config a.config -listgeo
exiftool -config a.config -listgeo -lang de -api geolocaltnames
for i in '0,180' 'Sinemorets' 'nichts' 'Nowhere,num=2'; do
  exiftool -config a.config -api geolocation="$i" -lang de -api geolocaltnames -G3 -a -geolocation* -warning $IMAGES/Writer.jpg
done

### search-many
for i in '0,0' '90,0' '-90,180' '35.68 N 139.69 E' '-33.9S 151.2' '51.5,-0.12,num=4' 'Paris,TX' 'Paris,both,48,2' 'sr/^Front/,ci/^K/' '-sr/^F/,re/^Ontario$/,ci/^K/' 'co/^Vat/i,//' 'Qu\303\251bec' '/^Springfield$/,both,40,-90,num=5' 'x,num=2' '-/a/,-/e/,-/i/,-/o/'; do
  echo "== $i"; exiftool -api geolocation="$(printf '%b' "$i")" -geolocation* -warning -a -G3 -s $IMAGES/Writer.jpg
done

### write-options
cp $IMAGES/Writer.jpg a.jpg
exiftool -o b.jpg -api geolocminpop=1000000 -geolocate=44,-72 -iptc:geolocate='48.338, 2.074' a.jpg
exiftool -o c.jpg -api geolocmaxdist=1 -geolocate=44,-72 a.jpg
exiftool -o d.jpg -api geolocfeature=PPLC -geolocate=44,-72 a.jpg
exiftool -o e.jpg -api geolocfeature=-PPL,PPLX -api geolocmaxdist=200 -xmp:geolocate='44,-72,both' a.jpg
exiftool -o f.jpg -api geolocmulti -geolocate=London a.jpg
exiftool -G1 -s -xmp:all -iptc:all -gps:all .

### functions
# Functions of the module that are called by code in the configuration file.
cat > a.config <<'END'
require Image::ExifTool::Geolocation;
package Image::ExifTool::Geolocation;
print "add: ", AddEntry('Sinemorets','Burgas','Obshtina Tsarevo','BG','Bulgaria','Europe/Sofia','',400,42.06115,27.97833), "\n";
my @entry = ('My Town','My Region','My Sub','XX','My Country','My/Zone','XYZ my type',12345,-1.25,-2.5,'one,two', "three\n");
print "add: ", AddEntry(@entry), "\n";
print "add: ", AddEntry('My Town','My Region'), "\n";
print "add: ", AddEntry('My Town','My Region','My Sub','XXX','My Country','My/Zone','XYZ my type',12345,-1.25,-2.5), "\n";
foreach my $field ('Latitude', 'City', 'Country', 'Other', 'Country') {
    print "sort $field: ", SortDatabase($field), "\n";
    foreach my $n (0..3, 100, 25000, 1000000) {
        my @entry = GetEntry($n, undef, 1);
        print join('|', map { defined $_ ? $_ : 'undef' } @entry), "\n";
        print join('|', map { defined $_ ? $_ : 'undef' } GetEntry($n, 'fr')), "\n";
        my $alt = GetAltNames($n, 1);
        print defined $alt ? length $alt : 'undef', "\n";
    }
}
1;
END
exiftool -config a.config -api geolocation=42.06,27.97 -ver
exiftool -config a.config -s -G1 -Geolocation'*' -api geolocation=-1.25,-2.5 -ver
exiftool -config a.config -a -s -G1 -api geolocation='My Town' $IMAGES/Writer.jpg -Geolocation'*'
exiftool -config a.config -a -s -G1 -api geolocation='two,both' -api geolocaltnames=1 $IMAGES/Writer.jpg -Geolocation'*'
exiftool -config a.config -listgeo -lang fr | head -5

### geodir-incomplete
# The sections of the database end too early, or there are no alternate names.
mkdir db db/GeoLang
printf 'Geolocation1.03\0117\n# Test database, cities with > 1000 people\nO\325\027\353\206\000e`\000\000\000\000\000Sydney\n\231\230\202Id\001Y@\001\000\000\001\001Kingston\n\273\224j\210\345\002b0\002\000\001\002\001Rome\n\276\347\221I\235\003Q0\003\000\002\003\002Kingston\n\300\225\271J+\003a\000\003\000\003\003\001Ottawa\n\300\271LK\253\003a\200\004\000\004\003\003Montr\303\251al\n\305{\011\201\253\004b\020\005\000\005\004\001Paris\n\000\000\000\000\001\nAUAustralia\nJMJamaica\nITItaly\nCACanada\nFRFrance\n\000\000\000\000\002\nNew South Wales\nKingston\nLazio\nOntario\nQuebec\n\303\216le-de-France\n\000\000\000\000\003\n\nCitt\303\240 metropolitana di Roma Capitale\nFrontenac County\nOttawa\nMontr\303\251al\nParis\n\000\000\000\000\004\nAustralia/Sydney\nAmerica/Jamaica\nEurope/Rome\nAmerica/Toronto\nEurope/Paris\n\000\000\000\000\005\nPPLA Seat of a First-order Administrative Division\nPPLC Capital of a Political Entity\nPPL Populated Place\nPPLA2 Seat of a Second-order Administrative Division\n\000\000\000\000\000\n' > db/Geolocation.dat
cp db/Geolocation.dat all.dat
for n in 5 60 100 250 300 330 380 460 600 640 700 790 820 850; do
  head -c $n all.dat > db/Geolocation.dat
  echo "== $n"
  exiftool -api geodir=db -api geolocation='44,-76' -s3 -geolocationcity -geolocationregion $IMAGES/Writer.jpg
done
cp all.dat db/Geolocation.dat
printf '%%Image::ExifTool::GeoLang::de::Translate = (\n  "CAOntario,Kingston" => "K\303\266nigsstadt",\n  "CA," => "Kanada", Rome => "Rom", "ITLazio," => "Latium", PPLC => "Hauptstadt",\n  ",Paris" => "Paris!", "Ottawa" => "Ottawa*", "CAQuebec,Montr\303\251al," => "Insel",\n);\n1;\n' > db/GeoLang/de.pm
cat > a.config <<'END'
$Image::ExifTool::Geolocation::geoDir = 'db';
$Image::ExifTool::Geolocation::altDir = 'nosuch';
%Image::ExifTool::Geolocation::geoLang = (
    de => { 'Ottawa' => 'Hauptstadt', 'CA,' => 'KANADA' }, es => { 'Rome' => 'Roma', }, it => 'no hash', nl => { },
);
1;
END
for i in de es it nl fr en xx; do
  echo "== $i"
  exiftool -config a.config -lang $i -api geolocation='Ottawa' -api geolocaltnames -geolocation'*' $IMAGES/Writer.jpg
  exiftool -config a.config -lang $i -api geolocation='41,12' -geolocation'*' $IMAGES/Writer.jpg
done

### geodir-many-time-zones
# The number of the time zone has 9 bits, which are stored in another place in old databases.
mkdir db
printf 'Geolocation1.02\0117\n# Test database, cities with > 1000 people\nO\325\027\353\206\000e`\000\000\000\000\002Sydney\n\231\230\202Id\001Y@\001\000\000\001\007Kingston\n\273\224j\210\345\002b0\002\000\001\002\007Rome\n\276\347\221I\235\003Q0\003\000\002\003\001Kingston\n\300\225\271J+\003a\000\003\000\003\003\007Ottawa\n\300\271LK\253\003a\200\004\000\004\003\003Montr\303\251al\n\305{\011\201\253\004b\020\005\000\005\004\007Paris\n\000\000\000\000\001\nAUAustralia\nJMJamaica\nITItaly\nCACanada\nFRFrance\n\000\000\000\000\002\nNew South Wales\nKingston\nLazio\nOntario\nQuebec\n\303\216le-de-France\n\000\000\000\000\003\n\nCitt\303\240 metropolitana di Roma Capitale\nFrontenac County\nOttawa\nMontr\303\251al\nParis\n\000\000\000\000\004\nAustralia/Sydney\nAmerica/Jamaica\nEurope/Rome\nAmerica/Toronto\nEurope/Paris\n\000\000\000\000\000\n' > db/Geolocation.dat
cat > a.config <<'END'
@Image::ExifTool::UserDefined::Geolocation = map { ["City$_", "Region$_", "Sub$_", 'AU', '', "Zone/$_", 'PPL', $_, $_ / 10, $_ / 5] } 1..520;
$Image::ExifTool::Geolocation::geoDir = 'db';
1;
END
exiftool -config a.config -listgeo | tail -n 15
exiftool -config a.config -api geolocation='City300' -geolocation'*' $IMAGES/Writer.jpg
printf 'Geolocation1.03\0117\n# Test database, cities with > 1000 people\nO\325\027\353\206\000e`\000\000\000\000\000Sydney\n\231\230\202Id\001Y@\001\000\000\001\001Kingston\n\273\224j\210\345\002b0\002\000\001\002\001Rome\n\276\347\221I\235\003Q0\003\000\002\003\002Kingston\n\300\225\271J+\003a\000\003\000\003\003\001Ottawa\n\300\271LK\253\003a\200\004\000\004\003\003Montr\303\251al\n\305{\011\201\253\004b\020\005\000\005\004\001Paris\n\000\000\000\000\001\nAUAustralia\nJMJamaica\nITItaly\nCACanada\nFRFrance\n\000\000\000\000\002\nNew South Wales\nKingston\nLazio\nOntario\nQuebec\n\303\216le-de-France\n\000\000\000\000\003\n\nCitt\303\240 metropolitana di Roma Capitale\nFrontenac County\nOttawa\nMontr\303\251al\nParis\n\000\000\000\000\004\nAustralia/Sydney\nAmerica/Jamaica\nEurope/Rome\nAmerica/Toronto\nEurope/Paris\n\000\000\000\000\005\nPPLA Seat of a First-order Administrative Division\nPPLC Capital of a Political Entity\nPPL Populated Place\nPPLA2 Seat of a Second-order Administrative Division\n\000\000\000\000\000\n' > db/Geolocation.dat
exiftool -config a.config -listgeo | tail -n 15
exiftool -config a.config -api geolocation='30,60' -geolocation'*' $IMAGES/Writer.jpg
