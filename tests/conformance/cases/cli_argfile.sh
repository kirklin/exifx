# Argument files, several commands on one line, -stay_open, and configuration files.

### argfile
printf '# comment\n-s\n-make\n\n  -model\n' > a.args
exiftool -@ a.args $IMAGES/Canon.jpg; echo $?

### argfile-missing
exiftool -@ nosuch.args -s -make $IMAGES/Canon.jpg; echo $?

### argfile-stdin
printf -- '-s\n-make\n%s\n' $IMAGES/Canon.jpg | exiftool -@ -; echo $?

### argfile-crlf-and-bom
printf '\357\273\277-s\r\n-make\r\n' > a.args; exiftool -@ a.args $IMAGES/Canon.jpg; echo $?

### argfile-nested
printf -- '-s\n' > a.args; printf -- '-@\na.args\n-make\n' > b.args; exiftool -@ b.args $IMAGES/Canon.jpg; echo $?

### argfile-assign
cp $IMAGES/Writer.jpg a.jpg; printf -- '-xmp:title = a title \n-artist=\xc3\xa9\n#[CSTR]-xmp:description=a\\tb\\nc\n' > a.args
exiftool -@ a.args a.jpg; echo $?
exiftool -s -xmp:all -artist -b a.jpg; exiftool -j -xmp:all -artist a.jpg

### argfile-files
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/Nikon.jpg "b c.jpg"; printf 'a.jpg\nb c.jpg\n' > files; exiftool -s -make -@ files; echo $?

### argfile-distribution
cp $IMAGES/Canon.jpg a.jpg; exiftool -tagsfromfile @ -@ $CORPUS/arg_files/exif2xmp.args a.jpg; echo $?
exiftool -a -G1 -s -xmp:all a.jpg

### execute
exiftool -s -make $IMAGES/Canon.jpg -execute -s -model $IMAGES/Canon.jpg; echo $?
exiftool -s -make $IMAGES/Canon.jpg -execute -s -model nosuch.jpg; echo $?
exiftool -s -make nosuch.jpg -execute -s -model $IMAGES/Canon.jpg; echo $?
exiftool -s -make $IMAGES/Canon.jpg -execute; echo $?

### execute-number
exiftool -s -make $IMAGES/Canon.jpg -execute5 -s -model $IMAGES/Canon.jpg; echo $?

### common-args
exiftool -make -execute -model -common_args -s $IMAGES/Canon.jpg; echo $?
exiftool -make -common_args -s $IMAGES/Canon.jpg; echo $?

### common-args-echo
exiftool -make -echo one -execute -model -echo two -common_args -s $IMAGES/Canon.jpg; echo $?

### options-reset
exiftool -n -s -orientation $IMAGES/Canon.jpg -execute -s -orientation $IMAGES/Canon.jpg

### stay-open
printf -- '-s\n-make\n%s\n-execute\n-s\n-model\n%s\n-execute12\n-ver\n-execute\n-stay_open\nFalse\n' $IMAGES/Canon.jpg $IMAGES/Canon.jpg > a.args
exiftool -stay_open True -@ a.args; echo $?

### stay-open-stdin
printf -- '-s\n-make\n%s\n-execute\n-stay_open\n0\n' $IMAGES/Canon.jpg | exiftool -stay_open 1 -@ -; echo $?

### stay-open-errors
printf -- '-s\n-make\nnosuch.jpg\n-echo3\nstatus ${status}\n-execute1\n-s\n-make\n%s\n-echo4\nstatus ${status}\n-execute2\n-stay_open\nFalse\n' $IMAGES/Canon.jpg > a.args
exiftool -stay_open True -@ a.args; echo $?

### stay-open-quiet
printf -- '-q\n-s\n-make\n%s\n-execute\n-q\n-s\n-make\n%s\n-execute3\n-stay_open\nFalse\n' $IMAGES/Canon.jpg $IMAGES/Canon.jpg > a.args
exiftool -stay_open True -@ a.args; echo $?

### stay-open-common
printf -- '-make\n%s\n-execute\n-model\n%s\n-execute\n-stay_open\nFalse\n' $IMAGES/Canon.jpg $IMAGES/Canon.jpg > a.args
exiftool -stay_open True -@ a.args -common_args -s; echo $?

### stay-open-write
cp $IMAGES/Writer.jpg a.jpg
printf -- '-artist=x\na.jpg\n-execute\n-artist\na.jpg\n-execute\n-stay_open\nFalse\n' > a.args
exiftool -stay_open True -@ a.args; echo $?

### stay-open-end-of-line
printf -- '-s\n-make\n%s\n-execute\n-s\n-model\n%s' $IMAGES/Canon.jpg $IMAGES/Canon.jpg | exiftool -stay_open True -@ -; echo $?

### stay-open-bad-value
exiftool -stay_open x -ver; echo $?

### config-tag
exiftool -config $CORPUS/config_files/example.config -s -bigimage -megapixels $IMAGES/Canon.jpg; echo $?

### config-missing
exiftool -config nosuch.config -s -make $IMAGES/Canon.jpg; echo $?

### config-empty
exiftool -config '' -s -make $IMAGES/Canon.jpg; echo $?

### config-late
exiftool -s -config nosuch.config -make $IMAGES/Canon.jpg; echo $?

### config-options
printf '%%Image::ExifTool::UserDefined::Options = ( PrintConv => 0, Duplicates => 1, CoordFormat => "%%.2f" );\n1;\n' > a.config
exiftool -config a.config -s -orientation -xresolution $IMAGES/Canon.jpg; echo $?

### config-arguments
printf '@Image::ExifTool::UserDefined::Arguments = ("-s", "-G1");\n1;\n' > a.config
exiftool -config a.config -make $IMAGES/Canon.jpg; echo $?

### config-shortcuts
printf '%%Image::ExifTool::UserDefined::Shortcuts = ( mine => ["make","model"], other => "iso" );\n1;\n' > a.config
exiftool -config a.config -s -mine -other $IMAGES/Canon.jpg; echo $?

### config-composite
printf '%%Image::ExifTool::UserDefined = ( "Image::ExifTool::Composite" => { MyTag => { Require => "Make", Desire => { 1 => "Model" }, ValueConv => q{"$val[0]/$val[1]"}, PrintConv => q{uc $val} } } );\n1;\n' > a.config
exiftool -config a.config -s -mytag -mytag# $IMAGES/Canon.jpg; echo $?

### config-xmp
cat > a.config << 'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::XMP::Main' => {
        xxx => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::xxx' } },
    },
);
%Image::ExifTool::UserDefined::xxx = (
    GROUPS => { 0 => 'XMP', 1 => 'XMP-xxx', 2 => 'Image' },
    NAMESPACE => { 'xxx' => 'http://ns.myname.com/xxx/1.0/' },
    WRITABLE => 'string',
    NewTag1 => { Writable => 'lang-alt' },
    NewTag2 => { Groups => { 2 => 'Author' }, List => 'Bag' },
);
1;
END
cp $IMAGES/Writer.jpg a.jpg
exiftool -config a.config -newtag1=abc -xmp-xxx:newtag2=x -newtag2=y a.jpg; echo $?
exiftool -config a.config -a -G1 -s -xmp:all a.jpg; exiftool -a -G1 -s -xmp:all a.jpg

### config-file-type
printf '%%Image::ExifTool::UserDefined::FileTypes = ( XXX => { BaseType => "JPEG", MIMEType => "image/xxx", Description => "Xxx file" } );\n1;\n' > a.config
cp $IMAGES/Canon.jpg a.xxx; exiftool -config a.config -s -filetype -mimetype -make a.xxx .; echo $?

### config-file-type-magic
cat > a.config << 'END'
%Image::ExifTool::UserDefined::FileTypes = (
    XXX => { BaseType => 'JPG', MIMEType => 'image/xxx', Writable => 0 },
    YYY => { Magic => 'YYY\d', Description => 'Y file', MIMEType => 'image/yyy' },
    ZZZ => 'YYY',
);
1;
END
cp $IMAGES/Canon.jpg a.xxx; echo YYY1 > a.yyy; echo YYYY > b.yyy; cp a.yyy a.zzz; cp a.yyy other
for f in a.xxx a.yyy b.yyy a.zzz other; do exiftool -config a.config -s -filetype -mimetype -filetypeextension $f; echo $?; done
exiftool -config a.config -o b.xxx a.xxx; echo $?
exiftool -config a.config -s -filename -ext xxx -ext+ yyy .
exiftool -config a.config -listr | grep -n 'XXX\|YYY\|ZZZ'; exiftool -config a.config -listf | grep -n 'XXX\|YYY\|ZZZ'
exiftool -config a.config -listwf | grep -c 'XXX\|YYY\|ZZZ'

### config-geolocation
cat > a.config << 'END'
@Image::ExifTool::UserDefined::Geolocation = (
    # city, region, subregion, country code, country, timezone, feature code, population, lat, lon
    ['Sinemorets','burgas','Obshtina Tsarevo','BG','','Europe/Sofia','',400,42.06115,27.97833],
    ['Nowhere','Middle','','XX','Testland','Etc/UTC','PPLX',12,-80,100],
    ['Few', 'arguments'],
);
1;
END
exiftool -config a.config -api geolocation=42.06,27.98 -s '-geolocation*' $IMAGES/Canon.jpg; echo $?
exiftool -config a.config -api geolocation=nowhere,xx -s '-geolocation*' $IMAGES/Canon.jpg; echo $?
exiftool -config a.config -listgeo -api geolocminpop=1 | grep -n 'Sinemorets\|Nowhere'

### config-lenses
cat > a.config << 'END'
@Image::ExifTool::UserDefined::Lenses = ('My Canon Lens 18-55mm', 'Sigma 18-55mm');
1;
END
exiftool -config a.config -s -lensid -lens -lenstype $IMAGES/Canon.jpg $IMAGES/CanonRaw.cr2 $IMAGES/CanonRaw.crw; echo $?

### config-several
echo '%Image::ExifTool::UserDefined::Options = ( PrintConv => 0 ); 1;' > a.config
echo '%Image::ExifTool::UserDefined::Shortcuts = ( mine => ["orientation"] ); 1;' > b.config
exiftool -config a.config -config b.config -s -mine $IMAGES/Canon.jpg; echo $?
exiftool -config a.config -config '' -config b.config -s -mine -orientation $IMAGES/Canon.jpg; echo $?

### config-in-home
echo '%Image::ExifTool::UserDefined::Options = ( PrintConv => 0 ); 1;' > .ExifTool_config
HOME=$PWD exiftool -s -orientation $IMAGES/Canon.jpg; echo $?
HOME=/nosuch EXIFTOOL_HOME=$PWD exiftool -s -orientation $IMAGES/Canon.jpg; echo $?
HOME=$PWD exiftool -config '' -s -orientation $IMAGES/Canon.jpg; echo $?

### config-stdin
echo '%Image::ExifTool::UserDefined::Options = ( PrintConv => 0 ); 1;' | exiftool -config - -s -orientation $IMAGES/Canon.jpg; echo $?

### config-die
echo '%Image::ExifTool::UserDefined::Options = ( PrintConv => 0 ); die "Something is wrong\n"; 1;' > a.config
exiftool -config a.config -s -orientation $IMAGES/Canon.jpg; echo $?
echo 'warn "Take care\n"; 1;' > b.config; exiftool -config b.config -s -orientation $IMAGES/Canon.jpg; echo $?

### config-subroutine
cat > a.config << 'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Composite' => {
        MyDate => {
            Require => { 0 => 'DateTimeOriginal', 1 => 'FileName' },
            RawConv => 'defined $val[1] ? $val : undef',
            ValueConv => \&MyConvert,
            PrintConv => '$self->ConvertDateTime($val)',
        },
        MyPart => { Require => 'Composite:MyDate', ValueConv => 'substr($val[0], 0, 7)' },
    },
    'Image::ExifTool::Exif::Main' => {
        0xd000 => { Name => 'NewEXIFTag', Writable => 'int16u', WriteGroup => 'IFD0' },
    },
);
sub MyConvert {
    my ($val, $et) = @_;
    my ($date, $name) = @$val;
    $name =~ s/\..*//;
    return $date . ' ' . lc $name;
}
%Image::ExifTool::UserDefined::Options = ( DateFormat => '%Y%m%d' );
1;
END
exiftool -config a.config -s -mydate -mydate# -mypart $IMAGES/Canon.jpg $IMAGES/Nikon.jpg; echo $?
exiftool -config a.config -s -listw -exif:all | grep -c NewEXIFTag
exiftool -config a.config -list -composite:all | grep -o 'MyDate\|MyPart'

### config-distribution
for c in $CORPUS/config_files/*; do
  case $c in */age.config) continue;; esac  # (depends on the current time)
  echo "[$(basename $c)]"
  exiftool -config $c -a -G1 -s -composite:all $IMAGES/Canon.jpg $IMAGES/GPS.jpg $IMAGES/XMP.jpg
done
