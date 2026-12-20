# Configuration files that call functions of ExifTool which aren't part of its documented interface, as people do
# in longer programs. The files are in tools/testing/configs, and print what each call returns.
# (Name each file, because the results of ExifTool are only renewed if one of these has changed.)

### data
cp $TOOLS/configs/show.pl $TOOLS/configs/internal_data.config .
exiftool -config internal_data.config -ver; echo $?

### files
cp $TOOLS/configs/show.pl $TOOLS/configs/internal_files.config $IMAGES/Canon.jpg $IMAGES/AFCP.jpg $IMAGES/PhotoMechanic.jpg .
exiftool -config internal_files.config -ver; echo $?

### write
cp $TOOLS/configs/show.pl $TOOLS/configs/internal_write.config $IMAGES/Canon.jpg .
exiftool -config internal_write.config -ver; echo $?

### reading-csv-and-json-files
cp $TOOLS/configs/show.pl $TOOLS/configs/csv_json.config .
exiftool -config csv_json.config -ver; echo $?

### random-access
cp $TOOLS/configs/show.pl $TOOLS/configs/random_access.config $IMAGES/Canon.jpg .
exiftool -config random_access.config -ver; echo $?

### packages
cp $TOOLS/configs/packages.config .
exiftool -config packages.config -ver; echo $?

### loaded
cp $TOOLS/configs/loaded.config .
exiftool -config loaded.config -ver; echo $?

### isa-can
cp $TOOLS/configs/show.pl $TOOLS/configs/isa_can.config .
exiftool -config isa_can.config -ver; echo $?

### verbose-handle
cp $TOOLS/configs/verbose_handle.config .
exiftool -config verbose_handle.config -ver; echo $?

### env
cp $TOOLS/configs/env.config .
exiftool -config env.config -ver; echo $?

### survey
# (a type of file of its own, with encrypted records, tables, and tags that need another file)
cp $TOOLS/configs/survey.config $TOOLS/configs/survey_files.config .; cp $IMAGES/Writer.jpg a.jpg
exiftool -config survey_files.config -ver; ls *.slg
exiftool -config survey.config -a -G1 -s --System:all mm.slg ii.slg cut.slg bad.slg short.slg long.slg; echo $?
# (the order of the warnings isn't always the same)
exiftool -config survey.config -v3 --System:all mm.slg | grep -v 'File.*Date\|Warning ='
exiftool -config survey.config -j -n -a -G1 -struct --System:all mm.slg ii.slg
exiftool -config survey.config -GPSLatitude=47.41 -GPSLongitude=8.61 -GPSAltitude=900 -GPSLatitudeRef=N -GPSLongitudeRef=E -GPSAltitudeRef=0 a.jpg
exiftool -config survey.config -s -NearestPoint -HeightAbovePoint a.jpg; exiftool -config survey.config -s -n -NearestPoint -HeightAbovePoint a.jpg
exiftool -config survey.config -FileType -MIMEType -ext slg -r .; exiftool -config survey.config -b -Thumbnail mm.slg | xxd
exiftool -config survey.config -if '$StationNumber > 5' -StationNumber -T mm.slg ii.slg; exiftool -config survey.config -Operator=x mm.slg; echo $?

### imports
cp $TOOLS/configs/imports.config .
exiftool -config imports.config -ver; echo $?

### die
cp $TOOLS/configs/die.config .; cp $IMAGES/Writer.jpg a.jpg
exiftool -config die.config -Make=Foo -Model=Bar -Software=Baz -Artist=Me -Copyright=You a.jpg
all() { exiftool -config die.config -s -G1 -a -Maker -Caught -Model -Software -Artist -Copyright -Warning -Error "$@" a.jpg a.jpg; echo "status $?"; }
all; for w in value raw other method process nested again; do echo "-- $w"; WHERE=$w all; done
WHERE=value all -n; WHERE=inverse exiftool -config die.config -Model=x -o b.jpg a.jpg; echo $?; WHERE=otherinverse exiftool -config die.config -Artist=x -o b.jpg a.jpg; echo $?; ls
