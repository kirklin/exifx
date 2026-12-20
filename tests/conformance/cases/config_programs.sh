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

### maker-notes
# (maker notes of an unknown camera in front of all others, with encrypted data, and an XMP namespace)
cp $TOOLS/configs/maker_notes.config $TOOLS/configs/maker_notes_files.config .
exiftool -config maker_notes_files.config -ver; et() { exiftool -config maker_notes.config "$@"; }
et -a -G1 -s -ACME:all -AcmeInfo mm.jpg ii.jpg; et -a -G1 -n -s -ACME:all mm.jpg; et -v3 -MakerNotes ii.jpg | grep -v Date
et -SerialNumber=1111-2222-3333-4444 -Quality="Level 77" -Flags=Tripod,Test -Levels="1.5 -2 Full" -o a.jpg mm.jpg
et -Temperature="-5.5 C" -Mode=Night -Stabilizer=On -Points="1 2 3" -ACME:Comment=äöü -o b.jpg mm.jpg
et -LensType="Other 28mm" -FocalRange="28-35 mm" -MaxAperture=4 -LensName=abcd -o c.jpg ii.jpg
et -LensType=ACME -Quality=Foo -Mode=xx -Temperature=abc -NumPoints=5 -MakerNoteVersion=1 -o d.jpg ii.jpg; echo $?
et -AcmeOwner=Me -XMP-acme:Count=5 -Price="12.5 EUR" -Bought="2020:02:03 04:05" -XMP-acme:Tags=a -XMP-acme:Tags=b -XMP-acme:Title-de=Titel -Checked=yes -XMP-acme:Size=1.5 -o e.jpg mm.jpg
et -Repair="[{When=2020:01:02,What=Lens,Cost=5,Parts=[a,b]},{What-de=Kabel}]" -RepairCost=3 -o f.jpg mm.jpg
et -AcmeOwner= -Count=x -Price=y -Bought=never -Checked=maybe -Size=big -Repair="{Foo=1}" -o g.jpg mm.jpg; echo $?
et -MakerNotes:all= -o h.jpg mm.jpg; et -tagsfromfile mm.jpg "-XMP-acme:Owner<ACME:SerialNumber" '-comment<$AcmeInfo' -o i.jpg ii.jpg
et -listx -ACME:all; et -a -G1 -s -ACME:all -XMP-acme:all -AcmeOwner -Comment ?.jpg

### tag-lists
# (definitions of maker notes in the lists that ExifTool has)
new='{ Name => "Mine", Condition => q($$self{Make} =~ /^Canon/), SubDirectory => { TagTable => "Image::ExifTool::UserDefined::mine" } }'
use='%Image::ExifTool::UserDefined::mine = (GROUPS => { 1 => "Mine" }, 1 => "One", 6 => "Six"); require Image::ExifTool::MakerNotes; require Image::ExifTool::Exif;'
echo "$use unshift @Image::ExifTool::MakerNotes::Main, $new; 1;" > a.config
echo "$use unshift @{\$Image::ExifTool::Exif::Main{0x927c}}, $new; 1;" > b.config
echo "$use \$Image::ExifTool::Exif::Main{0x927c} = [ $new, @Image::ExifTool::MakerNotes::Main ]; 1;" > c.config
echo "$use splice @Image::ExifTool::MakerNotes::Main, 0, 1, $new; print scalar(@Image::ExifTool::MakerNotes::Main), ' ', \$Image::ExifTool::MakerNotes::Main[1]{Name}, qq(\\n); 1;" > d.config
echo 'require Image::ExifTool::Exif; require Image::ExifTool::MakerNotes; $Image::ExifTool::MakerNotes::Main[0]{Name} = "Other"; print ref $Image::ExifTool::Exif::Main{0x927c}, qq(\n); 1;' > e.config
for c in a b c d e; do exiftool -config $c.config -a -G1 -s -Mine:all -MakerNoteApple -Other -Canon:ImageSize -Nikon:Quality $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Apple.jpg; done

### report
# (a summary of all photos after the last one, with settings from a file)
cp $TOOLS/configs/report.config $TOOLS/configs/report.ini $IMAGES/{Canon,Nikon,CasioQVCI,FujiFilm,Olympus,Pentax,Sony,ExifTool}.jpg .; cp $IMAGES/CaptureOne.eip .
REPORT=1 exiftool -config report.config -s -ReportEntry -Project -ExposureLine -ext jpg -ext eip . 2> err.txt; echo $?; sort err.txt; rm err.txt
exiftool -config report.config -n -p '$filename: ${ReportEntry;s/, Time.*//} ${Project#}' -q -q *.jpg *.eip 2> /dev/null
exiftool -config report.config -if '$Project ne "(no project)"' -T -filename -project -exposureline *.jpg 2> /dev/null; echo $?

### dumper
cp $TOOLS/configs/dumper.config .
exiftool -config dumper.config -ver; echo $?

### byte-order
# (functions that read little-endian data don't change the byte order for others)
cat > a.config <<'END'
use Image::ExifTool qw(:DataAccess);
require Image::ExifTool::Canon;
for my $order (qw(MM II)) {
    for my $call (['AFTrackingHistory'], ['AFTrackingHistory128'], ['AFTrackingHistory128', 1], ['AFTrackingHistory128', 2]) {
        my ($name, @more) = @$call;
        SetByteOrder($order);
        no strict 'refs';
        my $list = &{"Image::ExifTool::Canon::$name"}("\x05\0\x10\0" x 128, @more);
        print "$name(@more): $order ", GetByteOrder(), ' ', ref $list ? $$list[0] : 'undef', "\n";
    }
}
1;
END
exiftool -config a.config -ver
