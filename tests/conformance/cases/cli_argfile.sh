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
