# SPDX-License-Identifier: GPL-3.0-or-later
#
# Tests for files that ExifTool reads values, arguments or formats from.

package Input;

use strict;
use warnings;
use Gen;

my ($add, $count);

# Write an input file. Returns its name in the tests.
sub file {
    my ($name, $content) = @_;
    Sources::save("src/$name", $content);
    return "src/$name";
}

# Add a test. "FILE" is a new file made from src/exif.jpg, unless the first argument is a
# reference to the name of another one. The tags are printed afterwards.
sub test {
    my ($kind, $name, @args) = @_;
    my $from = ref $args[0] ? ${shift @args} : 'src/exif.jpg';
    (my $ext = $from) =~ s/.*\.//;
    my $file = "out/a.$ext";
    my $setup = "$file=$from";
    $setup .= ' alone' if Tags::keeps_state(@args);
    $setup .= ' out/b.jpg=images/Writer.jpg' if grep /out\/b\.jpg/, @args;
    $setup .= ' stdin=src/stdin.txt alone' if grep { $_ eq '-' or $_ =~ /=-$/ } @args;
    &$add($kind, uc $ext, "$kind: $name", 1, $setup, map({ my $a = $_; $a =~ s/\bFILE\b/$file/g; $a } @args),
        grep(/^(-o|-execute)$/, @args) ? () : ('-overwrite_original', $file, '-execute', '-a', '-G1', '-s', '-n',
            '--File:all', '--Composite:all', $file));
}

sub make_all {
    $add = shift;
    file('three.txt', '3');
    file('stdin.txt', "SourceFile,Artist\n*,x\n");
    csv();
    json();
    argument_files();
    geotag();
    copied_files();
    formats();
    values_from_files();
    configuration();
}

sub csv {
    my $c = sub { my ($name, $content, @args) = @_; test('CSV', $name,
        '-csv=' . file("csv-" . ++$count . ".csv", $content), @args) };
    my $all = "SourceFile,Artist,XMP:Title,Keywords\n*,Someone new,A title,new\n";
    &$c('all files', $all);
    &$c('named file', "SourceFile,Artist\nout/a.jpg,x\nout/b.jpg,y\n");
    &$c('other name of the file', "SourceFile,Artist\n./out/a.jpg,x\n");
    &$c('file is missing', "SourceFile,Artist\nout/c.jpg,x\n");
    &$c('several files', "SourceFile,Artist\nout/a.jpg,x\nout/b.jpg,y\n", 'out/b.jpg');
    &$c('without SourceFile', "Artist,Title\nx,y\n");
    &$c('SourceFile is not first', "Artist,SourceFile,Title\nx,*,y\n");
    &$c('groups in the header', "SourceFile,EXIF:Artist,IFD0:Copyright,XMP-dc:Creator,IPTC:City\n*,a,b,c,d\n");
    &$c('copy instead of write', $all, '-Artist', '-Keywords');
    &$c('selected tags', $all, '-tagsFromFile', '@', '-XMP:Title<Artist');
    &$c('excluded tags', $all, '-x', 'Artist', '--Keywords');
    &$c('quotes', "SourceFile,Artist,Title\n*,\"a \"\"b\"\", c\",\"line 1\nline 2\"\n");
    &$c('quoted header', "\"SourceFile\",\"Artist\"\n\"*\",\"x\"\n");
    &$c('missing end quote', "SourceFile,Artist\n*,\"abc\n");
    &$c('spaces', "SourceFile, Artist , Title\n*, a , \"b\" \n");
    &$c('empty values', "SourceFile,Artist,Copyright,Title\n*,,-,\n");
    &$c('empty values deleted', "SourceFile,Artist,Copyright,Title\n*,,-,\n", '-f');
    &$c('too few values', "SourceFile,Artist,Title\n*,x\n");
    &$c('too many values', "SourceFile,Artist\n*,x,y,z\n");
    &$c('CR LF', "SourceFile,Artist,Title\r\n*,x,y\r\n");
    &$c('CR', "SourceFile,Artist,Title\r*,x,y\r");
    &$c('byte order mark', "\xef\xbb\xbfSourceFile,Artist\n*,x\n");
    &$c('UTF-8', "SourceFile,XMP:Creator\n*,Zo\xc3\xab \xe6\x97\xa5\n");
    &$c('Latin-1', "SourceFile,XMP:Creator\n*,Zo\xeb\n", '-charset', 'Latin');
    &$c('semicolons', "SourceFile;Artist;Title\n*;x;y,z\n", '-csvDelim', ';');
    &$c('tabs', "SourceFile\tArtist\tTitle\n*\tx\ty\n", '-csvDelim', '\t');
    &$c('raw values', "SourceFile,Orientation#,EXIF:Flash#\n*,3,1\n");
    &$c('raw values with -n', "SourceFile,Orientation,EXIF:Flash\n*,3,1\n", '-n');
    &$c('lists', "SourceFile,Keywords,Subject\n*,\"a, b, c\",\"d, e\"\n", '-sep', ', ');
    &$c('lists without -sep', "SourceFile,Keywords,Subject\n*,\"a, b, c\",\"d, e\"\n");
    &$c('structures', "SourceFile,XMP-xmpMM:History\n*,\"[{Action=x,When=2024:02:29 12:34:56},{Action=y}]\"\n");
    &$c('dates', "SourceFile,DateTimeOriginal,CreateDate,GPSLatitude,GPSLatitudeRef\n"
        . "*,2024:02:29 12:34:56,29.02.2024,43 deg 30' 12\"\" N,N\n");
    &$c('dates with format', "SourceFile,DateTimeOriginal\n*,29.02.2024 12:34\n", '-d', '%d.%m.%Y %H:%M');
    &$c('unknown and invalid tags', "SourceFile,NoSuchTag,FileSize,ISO,Orientation\n*,x,5,abc,y\n");
    &$c('system tags', "SourceFile,FileModifyDate,FileName\n*,2024:02:29 12:34:56,a.jpg\n");
    &$c('empty file', '');
    &$c('only a header', "SourceFile,Artist\n");
    &$c('empty lines', "SourceFile,Artist\n\n*,x\n\n");
    &$c('two lines for a file', "SourceFile,Artist,Title\nout/a.jpg,x,\nout/a.jpg,,y\n");
    &$c('two columns for a tag', "SourceFile,Artist,Artist\n*,x,y\n");
    &$c('HTML', "SourceFile,Artist\n*,a&amp;b&#233;\n", '-E');
    &$c('MWG', "SourceFile,MWG:Creator\n*,x\n", '-use', 'MWG');
    my $file = file('csv-add.csv', "SourceFile,Keywords,Subject,Artist\n*,x,y,z\n");
    test('CSV', 'added values', "-csv+=$file");
    test('CSV', 'with other options', "-csv=$file", '-Title=x', '-Artist=y');
    test('CSV', 'missing file', '-csv=src/none.csv');
    test('CSV', 'two files', "-csv=$file", '-csv=src/csv-1.csv');
    test('CSV', 'exported', \'src/rich.jpg', '-csv', 'FILE', '-execute', '-csv', '-G1', '-a', 'FILE',
        'images/IPTC.jpg');
}

sub json {
    my $j = sub { my ($name, $content, @args) = @_; test('JSON', $name,
        '-json=' . file("json-" . ++$count . ".json", $content), @args) };
    my $all = '[{"SourceFile":"*","Artist":"Someone new","XMP:Title":"A title","Keywords":["a","b"]}]';
    &$j('all files', $all);
    &$j('named file', '[{"SourceFile":"out/a.jpg","Artist":"x"},{"SourceFile":"out/b.jpg","Artist":"y"}]', 'out/b.jpg');
    &$j('single object', '{"SourceFile":"*","Artist":"x"}');
    &$j('several objects', "{\"SourceFile\":\"out/a.jpg\",\"Artist\":\"x\"}\n"
        . "{\"SourceFile\":\"out/a.jpg\",\"Title\":\"y\"}");
    &$j('without SourceFile', '[{"Artist":"x"}]');
    &$j('groups', '[{"SourceFile":"*","EXIF:Artist":"a","XMP-dc:Creator":["b","c"],"IPTC:City":"d"}]');
    &$j('nested groups', '[{"SourceFile":"*","EXIF":{"Artist":"a"},"XMP":{"Title":"b","Subject":["c","d"]}}]');
    &$j('types', '[{"SourceFile":"*","ISO":400,"XMP:Marked":true,"FNumber":5.6,"Rating":-1,"Copyright":null,'
        . '"Artist":false,"XMP:Title":1e3}]');
    &$j('escapes', '[{"SourceFile":"*","Artist":"a\"b\\\\c\/d\te\u00e9\u65e5","Title":"line 1\nline 2",'
        . '"Copyright":"\ud83d\ude00"}]');
    &$j('structures', '[{"SourceFile":"*","XMP:History":[{"Action":"x","When":"2024:02:29 12:34:56"},'
        . '{"Action":"y"}],"XMP:Flash":{"Fired":true,"Mode":1}}]');
    &$j('nested structures', '[{"SourceFile":"*","RegionInfo":{"AppliedToDimensions":{"W":8,"H":8,"Unit":"pixel"},'
        . '"RegionList":[{"Name":"A","Area":{"X":0.5,"Y":0.5}},{"Name":"B"}]}}]');
    &$j('languages', '[{"SourceFile":"*","XMP:Title":"a","XMP:Title-de":"b","XMP:Title-fr":"c"}]');
    &$j('raw values', '[{"SourceFile":"*","Orientation#":3,"EXIF:Flash#":1}]');
    &$j('raw values with -n', '[{"SourceFile":"*","Orientation":3,"EXIF:Flash":1}]', '-n');
    &$j('base64', '[{"SourceFile":"*","XMP:Title":"base64:YWJj","Comment":"base64:AAEC"}]');
    &$j('long format', '[{"SourceFile":"*","Orientation":{"desc":"Orientation","val":"Rotate 180","num":3},'
        . '"Artist":{"val":"x"}}]');
    &$j('empty values', '[{"SourceFile":"*","Artist":"","Copyright":"-","Keywords":[]}]');
    &$j('empty values deleted', '[{"SourceFile":"*","Artist":"","Copyright":"-","Keywords":[]}]', '-f');
    &$j('white space', "[ {\n  \"SourceFile\" : \"*\" ,\n\t\"Artist\" : \"x\"\n} ]\n\n");
    &$j('CR LF', "[{\r\n\"SourceFile\": \"*\",\r\n\"Artist\": \"x\"\r\n}]\r\n");
    &$j('byte order mark', "\xef\xbb\xbf[{\"SourceFile\":\"*\",\"Artist\":\"x\"}]");
    &$j('missing bracket', '[{"SourceFile":"*","Artist":"x"');
    &$j('missing quote', '[{"SourceFile":"*","Artist":"x}]');
    &$j('missing comma', '[{"SourceFile":"*" "Artist":"x"}]');
    &$j('extra comma', '[{"SourceFile":"*","Artist":"x",},]');
    &$j('single quotes', "[{'SourceFile':'*','Artist':'x'}]");
    &$j('empty file', '');
    &$j('no JSON', 'abc');
    &$j('empty list', '[]');
    &$j('unknown tags', '[{"SourceFile":"*","NoSuchTag":"x","FileSize":5,"ISO":"abc"}]');
    &$j('same tag twice', '[{"SourceFile":"*","Artist":"x","Artist":"y"}]');
    &$j('selected tags', $all, '-Keywords', '-XMP:Creator<Artist');
    &$j('Latin-1', "[{\"SourceFile\":\"*\",\"XMP:Title\":\"Zo\xeb\"}]", '-charset', 'Latin');
    &$j('separator', '[{"SourceFile":"*","Keywords":"a, b","Subject":["c, d","e"]}]', '-sep', ', ');
    my $file = file('json-add.json', '[{"SourceFile":"*","Keywords":["x","y"],"Subject":"z","Artist":"a"}]');
    test('JSON', 'added values', "-json+=$file");
    test('JSON', 'short option', "-j=$file");
    test('JSON', 'missing file', '-json=src/none.json');
    test('JSON', 'written back', \'src/rich.jpg', '-j', '-struct', '-G1', '-w', 'out/%f.json', 'FILE', '-execute',
        '-all=', '-overwrite_original', 'FILE', '-execute', '-json=out/a.json', '-overwrite_original', 'FILE',
        '-execute', '-a', '-G1', '-s', 'FILE');
    test('JSON', 'exported', \'src/rich.jpg', '-j', 'FILE', '-execute', '-j', '-G', '-a', '-n', 'FILE',
        'images/XMP.xmp', '-execute', '-j', '-b', 'FILE');
}

sub argument_files {
    my $a = sub { my ($name, $content, @args) = @_; test('arguments', $name, '-@',
        file("args-" . ++$count . ".args", $content), @args) };
    &$a('simple', "-Artist=x\n-XMP:Title=y z\n");
    &$a('comments and empty lines', "# comment\n\n-Artist=x\n  # another\n   -Title=y\n#-Copyright=z\n");
    &$a('spaces', "-Artist = x\n-Title= y \n-Copyright =z\n  -Keywords+= a\n-Keywords +=b\n-XMP:Subject\t=\tc\n");
    &$a('CR LF', "-Artist=x\r\n-Title=y\r\n");
    &$a('C strings', "#[CSTR]-Artist=a\\tb\\nc\n#[CSTR]-Title=\\\\x\\\"y\\\$z\n#[CSTR]-Copyright=\\x41\n"
        . "#[other]-Make=x\n");
    &$a('byte order mark', "\xef\xbb\xbf-Artist=x\n");
    &$a('without line feed at the end', "-Artist=x\n-Title=y");
    &$a('UTF-8', "-XMP:Creator=Zo\xc3\xab\n-IPTC:By-line=Zo\xc3\xab\n");
    &$a('redirections', "-XMP:Creator < Artist\n-Title<\$Make \$Model\n-Comment < \$ISO\n-Copyright <=src/abc.txt\n");
    &$a('several commands', "-Artist=x\n-overwrite_original\nout/a.jpg\n-execute\n-Title=y\n-overwrite_original\n"
        . "out/a.jpg\n-execute2\n-s\n-Artist\n-Title\nout/a.jpg\n");
    &$a('common arguments', "-Artist=x\n-execute\n-Title=y\n-common_args\n-overwrite_original\nout/a.jpg\n");
    my $inner = file('args-inner.args', "-Title=inner\n");
    &$a('nested', "-Artist=x\n-\@\n$inner\n-Copyright=y\n");
    &$a('nothing', '');
    &$a('missing nested file', "-Artist=x\n-\@\nsrc/none.args\n");
    &$a('files', "-Artist=x\n-overwrite_original\nout/a.jpg\nout/b.jpg\n", '-Title=y', 'out/b.jpg');
    &$a('options', "-sep\n, \n-Keywords=a, b\n-api\nCompact\n-q\n");
    test('arguments', 'missing file', '-@', 'src/none.args', '-Artist=x');
    test('arguments', 'missing name', '-Artist=x', '-overwrite_original', 'FILE', '-execute', '-@');
    foreach (qw(exif2xmp xmp2exif iptc2xmp xmp2iptc exif2iptc iptc2exif gps2xmp xmp2gps pdf2xmp xmp2pdf iptcCore)) {
        test('arguments', "$_.args", \'src/rich.jpg', '-tagsFromFile', '@', '-@', "arg_files/$_.args");
        test('arguments', "$_.args to other file", '-tagsFromFile', 'images/IPTC.jpg', '-@', "arg_files/$_.args");
    }
    test('arguments', 'numbered -execute', '-Artist=x', '-overwrite_original', 'FILE', '-execute5', '-s', '-Artist',
        'FILE');
    test('arguments', 'echo', '-echo', 'a b', '-echo2', 'c', '-echo3', 'd ${status}', '-echo4', 'e', '-Artist=x');
}

sub geotag {
    my $g = sub { my ($name, @args) = @_; test('geotag', $name, @args) };
    my %tracks = (
        'Geotag.gpx' => [ '2003:05:24 17:09:31Z', '2003:05:24 13:09:35' ],
            'Geotag.log' => [ '2009:04:03 06:11:30-05:00', '2009:04:03 08:00:00-05:00' ],
            'Geotag.kml' => [ '2013:11:13 09:04:31Z', '2013:11:13 09:20:00Z' ],
        'Geotag2.log' => [ '2010:04:24 06:27:30-05:00', '2010:04:24 06:27:31.5-05:00' ],
            'Geotag3.log' => [ '2014:04:21 07:06:42Z', '2014:04:21 07:06:43.25Z' ],
            'Geotag.xml' => [ '2005:06:19 10:11:12Z', '2009:01:01 00:00:00Z' ],
        'Geotag.igc' => [ '2010:01:05 08:00:00Z', '2010:01:05 09:01:00Z' ],
            'Geotag_DJI_2020-12-02_[07-50-31].csv' => [ '2020:12:02 07:50:35.3', '2020:12:02 07:50:31' ],
        'Garmin.fit' => [ '2026:04:01 10:00:44.5-04:00', '2026:04:01 10:00:50-04:00' ],
    );
    foreach my $track (sort keys %tracks) {
        my @file = ('-geotag', "images/$track");
        my ($a, $b) = @{$tracks{$track}};
        &$g($track, @file, "-geotime=$a");
        &$g("$track, other time", @file, "-geotime=$b");
        &$g("$track to XMP", @file, "-XMP:geotime=$a");
        &$g("$track without interpolation", @file, '-api', 'GeoMaxIntSecs=0', '-api', 'GeoMaxExtSecs=0', "-geotime=$b");
        &$g("$track, verbose", '-v2', @file, "-geotime=$a");
        &$g("$track with time shift", @file, '-geosync=+30', "-geotime=$a");
        &$g("$track from tag", @file, '-DateTimeOriginal=' . substr($a, 0, 19), '-overwrite_original', 'FILE',
            '-execute', @file, '-geotime<${DateTimeOriginal}' . substr($a, 19), '-overwrite_original', 'FILE',
            '-execute', '-GPS:all', '-s', 'FILE');
    }
    my @gpx = ('-geotag', 'images/Geotag.gpx');
    my $time = '2003:05:24 17:09:31Z';
    &$g('as tag', '-Geotag<=images/Geotag.gpx', "-Geotime=$time");
    &$g('as tag with name', '-Geotag=images/Geotag.gpx', "-Geotime=$time");
    &$g('deleted', '-geotag=');
    &$g('deleted by time', '-Geotime=');
    &$g('several tracks', @gpx, '-geotag', 'images/Geotag.log', "-geotime=$time");
    &$g('wildcard', '-geotag', 'images/Geotag*.log', '-geotime=2010:04:24 06:27:30-05:00');
    &$g('missing track', '-geotag', 'images/none.gpx', "-geotime=$time");
    &$g('no track', '-geotag', 'src/abc.txt', "-geotime=$time");
    &$g('far outside', @gpx, '-geotime=1990:01:01 00:00:00Z');
    &$g('invalid time', @gpx, '-geotime=x');
    &$g('without zone', @gpx, '-geotime=2003:05:24 13:09:31');
    &$g('default time', @gpx);
    &$g('only the date', '-geotag', 'DATETIMEONLY', '-geotime=2010:01:01 01:00:00Z');
    &$g('time drift', '-geosync=2009:01:01 01:00:00Z@2009:01:01 01:00:00Z',
        '-geosync=2011:01:01 02:00:00Z@2011:01:01 01:00:00Z', '-geotag', 'DATETIMEONLY',
        '-geotime=2010:01:01 01:00:00Z');
    &$g("geosync $_", @gpx, "-geosync=$_", "-geotime=$time") foreach '-10', '0:0:5', '1:00', '+1 00:00:00',
        '12:00:00@12:00:30', '2003:05:24 17:09:35Z@2003:05:24 13:09:31', 'x', '0';
    &$g("option $_", @gpx, '-api', $_, "-geotime=$time") foreach 'GeoMaxHDOP=2', 'GeoMaxPDOP=1', 'GeoMinSats=20',
        'GeoHPosErr=5*$GPSDOP', 'GeoSpeedRef=k', 'GeoSpeedRef=m', 'GeoUserTag=x', 'GPSQuadrant=SW';
    &$g('with own tags', @gpx, "-geotime=$time", '-GPSAltitude=5', '-GPSMapDatum=x');
    &$g('geolocation', '-geolocate=44.2312,-76.4860');
    &$g('geolocation of a city', '-geolocate=Paris, France');
    &$g('geolocation with groups', '-XMP:geolocate=Kingston,Ontario', '-IPTC:geolocate=Kingston,Ontario');
    &$g('geolocation from tags', '-geolocate<gpsposition');
    &$g('geolocation from track', @gpx, "-geotime=$time", '-geolocate=geotag');
    &$g('geolocation, no city', '-geolocate=NoSuchCityAnywhere');
    &$g("geolocation $_", '-api', $_, '-geolocate=44.2312,-76.4860') foreach 'GeolocMinPop=100000', 'GeolocMaxDist=1',
        'GeolocFeature=PPLA', 'GeolocAltNames=0';
    test('geotag', 'geolocation, reading', '-api', 'geolocation', '-GPSPosition', '-Geolocation*', 'FILE', '-execute',
        '-api', 'geolocation=Paris', '-Geolocation*', 'FILE', '-execute', '-api', 'geolocation=44,-76,num=3', '-a',
        '-Geolocation*', 'FILE');
}

sub copied_files {
    my @from = ('src/rich.xmp', 'src/rich.mie', 'src/exif.exif', 'src/rich.exv', 'images/ICC_Profile.icc',
        'images/CanonVRD.vrd', 'images/CanonVRD.dr4', 'images/XMP.xmp', 'images/MIE.mie', 'images/JSON.json',
        'images/PLIST-xml.plist',
        'images/XMP.svg', 'src/csv-1.csv', 'images/Text.csv', 'images/HTML.html', 'images/OOXML.docx',
            'images/VCard.vcf', 'src/abc.txt', 'src/empty.txt');
    foreach my $from (@from) {
        (my $name = $from) =~ s/.*\///;
        my $c = sub { my ($what, @args) = @_; test('copied from file', "$name $what", '-tagsFromFile', $from, @args) };
        &$c('');
        &$c('all:all', '-all:all');
        &$c('all:all, unsafe', '-all:all', '-unsafe', '-ICC_Profile');
        &$c('to XMP', '-XMP:all<all');
        &$c('some tags', '-Artist', '-Title', '-Keywords', '-XMP:Description<$FileName $FileType');
        &$c('blocks', '-ICC_Profile', '-CanonVRD', '-CanonDR4', '-EXIF', '-XMP');
    }
    my $n = sub { my ($name, @args) = @_; test('copied from file', $name, @args) };
    &$n('directory and name', '-tagsFromFile', '%d%f.xmp', '-XMP:all', '-overwrite_original', 'FILE', '-execute',
        '-o', 'out/a.xmp', 'src/rich.xmp', '-execute', '-tagsFromFile', '%d%f.xmp', '-XMP:all', '-overwrite_original',
        'FILE',
        '-execute', '-XMP:all', 'FILE');
    &$n('extension', '-o', 'out/a.xmp', '-Artist=x', 'src/rich.xmp', '-execute', '-ext', 'jpg', '-tagsFromFile',
        'out/%f.xmp', '-XMP:all', '-overwrite_original', 'out', '-execute', '-XMP:all', 'FILE');
    &$n('back to the sidecar', '-o', '%d%f.xmp', '-XMP:all<EXIF:all', 'FILE', '-execute', '-s', '-XMP:all',
        'out/a.xmp');
    &$n('sidecar as source', '-o', 'out/a.xmp', 'src/rich.xmp', '-execute', '-srcfile', '%d%f.xmp', '-s', '-Title',
        '-Artist', 'FILE', '-execute', '-Title=x', '-srcfile', '%d%f.xmp', '-srcfile', '@', '-overwrite_original',
        'FILE', '-execute', '-s', '-Title', 'out/a.xmp');
}

sub formats {
    my $n = 0;
    my $f = sub {
        my ($name, $content, @args) = @_;
        my $file = file("format-" . ++$n . ".fmt", $content);
        my $setup = Tags::keeps_state(@args) ? 'alone' : '-';
        &$add('formats', 'JPG', "formats: $name", 1, $setup, @args, '-p', $file, 'src/rich.jpg');
        &$add('formats', 'JPG', "formats: $name, several files", 1, $setup, @args, '-p', $file, 'src/rich.jpg',
            'images/Writer.jpg', 'images/Canon.jpg');
    };
    &$f('simple', "Name: \$FileName\nMake: \$Make\n");
    &$f('sections', "#[HEAD]start\n#[SECT]section \$directory\n#[ENDS]end of section\n#[BODY]\$FileName: \$Artist\n"
        . "#[TAIL]end\n# comment\n#[other]x\n");
    &$f('conditions', "#[IF]\$Artist \$Keywords\n#[BODY]\$FileName: \$Artist\n");
    &$f('several conditions', "#[IF]\$ISO\n#[IF]\$NoSuchTag\n\$FileName\n");
    &$f('missing tags', "\$FileName: \$NoSuchTag\n\$FileName: \$Make\n");
    &$f('missing tags with -f', "\$FileName: \$NoSuchTag\n", '-f');
    &$f('missing tags with -m', "\$FileName: \$NoSuchTag\n", '-m');
    &$f('groups', "\$EXIF:Artist \$XMP-dc:Creator \${IPTC:Keywords} \$0EXIF:Make \$1IFD0:Model\n");
    &$f('raw values', "\$Orientation \$Orientation# \${ExposureTime#} \$FNumber#\n");
    &$f('expressions', "\${Make;tr/a-z/A-Z/} \${Model;s/ .*//} \${CreateDate;DateFmt('%Y')} "
        . "\${Keywords;\$_=length} \${Artist;\$_ .= 'x'}\n");
    &$f('expressions with lists', "\${Keywords\@;s/^/#/} \${Subject\@;tr/a-z/A-Z/}\n");
    &$f('expressions with errors', "\${Make;x y z}\n\$FileName\n");
    &$f('functions', "\${FileName;ReplaceInvalidChars()} \${Make;ucfirst lc} \${ISO;\$_ * 2} \${Artist;substr(\$_,"
        . "0,3)} \${Subject;NoDups}\n");
    &$f('all tags of a group', "\${GPS:all}\n\${XMP-dc:all;s/,/;/g}\n");
    &$f('dollar signs', "\$\$ \$/a\$/ \$\$Make \$ \$1 \${Make}s \$Make's \$Make-\$Model.\n");
    &$f('own variables', "\${self:Make} \${Make;\$self->{Model}} \$x\n", '-userParam', 'x=5');
    &$f('beginning and end', "#[BEGIN]first\n#[HEAD]head \$FileName\n#[BODY]\$FileName\n#[TAIL]tail \$FileName\n"
        . "#[END]last\n");
    &$f('CR LF', "\$FileName\r\n\$Make\r\n");
    &$f('no line feed', "#[HEAD]a\$/\n#[BODY]\$FileName \$/\n", '-p-');
    &$f('dates', "\$CreateDate \${CreateDate#} \${DateTimeOriginal;ShiftTime('1:0:0 0')}\n", '-d', '%Y-%m-%d');
    &$f('byte order mark', "\xef\xbb\xbf\$FileName\n");
    &$f('empty', '');
    &$f('with other options', "\$Make \$ISO\n", '-n', '-sep', '|', '-j');
    &$f('include', "#[HEAD]a\n#[INCLUDE src/format-1.fmt]\n\$ISO\n");
    foreach my $text ('$FileName', '$FileName\n$Make', '${Make}', '$make/$model', 'a b', '$NoSuchTag',
        '${Keywords;s/one/1/}', '$FileName: ${ISO;$_>100?"high":"low"}', '$Subject$/$Creator', '') {
        &$add('formats', 'JPG', "formats: text $text", 1, '-', '-p', $text, 'src/rich.jpg', 'images/Canon.jpg');
        &$add('formats', 'JPG', "formats: text $text without line feed", 1, '-', '-p-', $text, 'src/rich.jpg',
            'images/Canon.jpg');
        &$add('formats', 'JPG', "formats: condition $text", 1, '-', '-if', $text, '-s', '-Make', 'src/rich.jpg',
            'images/Canon.jpg', 'images/Writer.jpg');
    }
    foreach (qw(gpx gpx_wpt kml kml_track)) {
        &$add('formats', 'JPG', "formats: $_.fmt", 1, '-', '-p', "fmt_files/$_.fmt", 'src/rich.jpg', 'images/GPS.jpg',
            'images/Writer.jpg');
        &$add('formats', 'MP4', "formats: $_.fmt for videos", 1, '-', '-ee', '-p', "fmt_files/$_.fmt", 'src/rich.mp4');
    }
    foreach my $cond ('$ISO > 100', '$Make eq "Canon"', '$Artist =~ /some/i', '$Make and $Model',
        'not defined $NoSuchTag', '$ISO# == 200', '$FileName =~ /rich/', '$$self{Make}', '$', '1 +',
        '$EXIF:ISO lt "3"', '${XMP:all}', '$gps:all', '($a = $ISO) * 2 > 300') {
        &$add('formats', 'JPG', "formats: condition $cond", 1, '-', '-if', $cond, '-s', '-Make', 'src/rich.jpg',
            'images/Canon.jpg', 'images/Writer.jpg');
        &$add('formats', 'JPG', "formats: fast condition $cond", 1, '-', '-if2', $cond, '-s', '-Make', 'src/rich.jpg',
            'images/Canon.jpg', 'images/Writer.jpg');
    }
}

sub values_from_files {
    my $v = sub { my ($name, @args) = @_; test('values from files', $name, @args) };
    foreach my $file (qw(abc.txt lines.txt empty.txt utf8.txt latin.txt utf16.txt data.bin plist.xml none.txt)) {
        &$v("$file for $_", "-$_<=src/$file") foreach 'Artist', 'XMP:Title', 'IPTC:Caption-Abstract', 'Comment',
            'UserComment', 'ISO', 'Keywords', 'ThumbnailImage', 'ExifIFD:MakerNoteUnknownBinary', 'XMP', 'ICC_Profile';
    }
    &$v('added', '-Keywords+<=src/abc.txt', '-Keywords-<=src/abc.txt', '-Subject+<=src/abc.txt');
    &$v('several', '-Keywords<=src/abc.txt', '-Keywords<=src/utf8.txt', '-Artist<=src/abc.txt');
    &$v('name with codes', '-o', 'out/a.txt', '-Artist', 'FILE', '-execute', '-Comment<=out/%f.txt',
        '-overwrite_original', 'FILE', '-execute', '-Comment', 'FILE');
    &$v('from a tag', '-Comment<=$FileName', '-Title<=$directory/none.txt');
    &$v('redirection of tags', '-Comment<ImageDescription', '-XMP:Title<Make', '-Artist<NoSuchTag');
    &$v('raw values', '-Orientation#<=src/three.txt', '-ISO<=src/three.txt', '-n');
    &$v('lists', '-sep', '\n', '-Keywords<=src/lines.txt');
    &$v('blocks', '-EXIF<=src/exif.exif', '-XMP<=src/rich.xmp', '-IPTC<=src/iptc.dat',
        '-ICC_Profile<=images/ICC_Profile.icc');
    &$v('EXIF of a JPEG file', '-EXIF<=src/exif.jpg');
    &$v('standard input', '-Artist<=-');
    &$v('arguments from standard input', '-@', '-');
    &$v('CSV from standard input', '-csv=-');
}

# Configuration files with own tags and options
sub configuration {
    my $c = sub { my ($name, @args) = @_; test('configuration', $name, '-config', @args) };
    my $own = file('own.config', <<'END');
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Exif::Main' => {
        0xd000 => { Name => 'OwnText', Writable => 'string', WriteGroup => 'IFD0' },
        0xd001 => { Name => 'OwnNumber', Writable => 'int16u', WriteGroup => 'ExifIFD',
            PrintConv => { 1 => 'One', 2 => 'Two' } },
    },
    'Image::ExifTool::XMP::Main' => { own => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::own' } } },
    'Image::ExifTool::IPTC::ApplicationRecord' => { 160 => { Name => 'OwnIPTC', Format => 'string[0,20]' } },
    'Image::ExifTool::Composite' => {
        OwnSum => { Require => { 0 => 'ISO', 1 => 'FNumber' }, ValueConv => '$val[0] + $val[1]',
            PrintConv => '"sum $val"' },
        OwnName => { Desire => { 0 => 'Artist', 1 => 'Copyright' }, ValueConv => '$val[0] || $val[1]' },
    },
);
%Image::ExifTool::UserDefined::own = (
    GROUPS => { 0 => 'XMP', 1 => 'XMP-own', 2 => 'Image' },
    NAMESPACE => { 'own' => 'http://example.com/own/' },
    WRITABLE => 'string',
    OwnTitle => { Writable => 'lang-alt' },
    OwnList => { List => 'Bag' },
    OwnDate => { Writable => 'date', Groups => { 2 => 'Time' }, Shift => 'Time' },
    OwnStruct => { Struct => { NAMESPACE => 'own', A => { }, B => { Writable => 'integer' } }, List => 'Seq' },
);
%Image::ExifTool::UserDefined::Options = (CoordFormat => '%.6f', Duplicates => 1);
@Image::ExifTool::UserDefined::Arguments = ('-api', 'Compact');
1;
END
    &$c('own tags', $own, '-OwnText=x', '-OwnNumber=Two', '-XMP-own:OwnTitle=a', '-OwnTitle-de=b', '-OwnList=c',
        '-OwnList=d', '-OwnDate=2024:02:29 12:34:56', '-OwnStruct={A=e,B=5}', '-OwnIPTC=f');
    &$c('own tags, errors', $own, '-OwnNumber=Three', '-OwnStruct={C=1}', '-OwnDate=x', '-OwnIPTC=' . 'x' x 30);
    &$c('own Composite tags', $own, '-OwnSum', '-OwnName', '-GPSPosition', 'FILE', '-execute', '-OwnSum#', 'FILE');
    &$c('own shortcuts', file('shortcuts.config', "%Image::ExifTool::UserDefined::Shortcuts = (MyTags => ['Artist',"
        . "'EXIF:ISO','XMP:Title']);\n1;\n"), '-MyTags=5', '-overwrite_original', 'FILE',
        '-execute', '-s', '-MyTags', 'FILE');
    &$c('syntax error', file('bad.config', "this is not Perl (\n"), '-Artist=x');
    &$c('missing file', 'src/none.config', '-Artist=x');
    &$c('empty name', '', '-Artist=x');
    foreach (qw(acdsee age bibble convert_regions cuepointlist depthmap example fotoware frameCount gps2utm guano
        local_time nksc novelty onone photoshop_paths picasa_faces pix4d rotate_regions tiff_version time_zone)) {
        &$add('configuration', 'JPG', "configuration: $_.config", 1, 'alone', '-config', "config_files/$_.config",
            '-a', '-G1', '-s', '--ExifTool:all', 'src/rich.jpg');
        &$add('configuration', 'JPG', "configuration: $_.config, writing", 1, 'alone', '-config',
            "config_files/$_.config", '-Artist=x', '-XMP:Title=y', '-o', 'out/x.jpg', 'src/rich.jpg');
    }
}

1;
