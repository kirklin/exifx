# Functions of Exif.pm, and what depends on the camera.

### lens-ids
# The lens is found by its number, the focal lengths and the apertures.
cat > a.config <<'END'
require Image::ExifTool::Exif;
require Image::ExifTool::Canon;
require Image::ExifTool::Sony;
require Image::ExifTool::Minolta;
require Image::ExifTool::Pentax;
require Image::ExifTool::Sigma;
require Image::ExifTool::Olympus;
my $seed = 1;
sub rnd { $seed = ($seed * 1103515245 + 12345) % 2147483648; return int($seed / 65536) % shift }
sub pick { return $_[rnd(scalar @_)] }
sub Lenses($$$)
{
    my ($et, $num, $user) = @_;
    my @tables = (\%Image::ExifTool::Canon::canonLensTypes, \%Image::ExifTool::Minolta::minoltaLensTypes, \%Image::ExifTool::Sony::sonyLensTypes2,
        \%Image::ExifTool::Pentax::pentaxLensTypes, \%Image::ExifTool::Sigma::sigmaLensTypes);
    my @keys = map { my $t = $_; [ sort { $a cmp $b } grep !/OTHER|Notes/, keys %$t ] } @tables;
    my @out;
    my @save = @$et{qw(Make Model)};
    %Image::ExifTool::userLens = ();
    for (my $i=0; $i<$num; ++$i) {
        my $n = rnd(5);
        my ($table, $keys) = ($tables[$n], $keys[$n]);
        my @multi = grep exists $$table{"$_.1"}, @$keys;
        my $type = pick(@{rnd(4) && @multi ? \@multi : $keys});
        $type =~ s/\.\d+$// if rnd(3);
        my @names = map $$table{$_}, grep /^\Q$type\E(\.\d+)?$/, @$keys;
        @Image::ExifTool::userLens{map pick(@names), 1 .. 1 + rnd(3)} = (1) x 9 if $user and @names;
        $$et{Make} = pick('SONY', 'SONY', 'Canon', 'PENTAX', 'SIGMA', 'Konica');
        $$et{Model} = pick('ILCE-7M3', 'NEX-5N', 'SLT-A77', 'Canon EOS 5D', 'K-1');
        my $name = @names ? pick(@names) : 'Unknown';
        my ($sf, $lf, $sa, $la) = Image::ExifTool::Exif::GetLensInfo($name);
        ($sf, $lf, $sa, $la) = (24, 105, 3.5, 5.6) unless $sf;
        if (not rnd(5)) {
            $type = pick(65535, 0xef00 + rnd(400), 0xbc00 + rnd(400), 0x7700 + rnd(400), 0x4900 + rnd(4200), 0xff00, 0x4900 + pick(@{$keys[4]} ? int(pick(grep /^\d+$/, @{$keys[4]})) : 0), 'x', '');
            $table = $tables[pick(1, 2)];
        }
        my $spec = rnd(3) ? undef : pick("E $sf-${lf}mm F$sa-$la", "${sf}mm F$sa", 'DT 18-55mm F3.5-5.6 SAM', 'FE 24-105mm F4 G OSS', 'Unknown', '');
        my @args = ($$table{$type} || "Unknown ($type)", pick($table, $table, $table, [ $table ], undef), $spec, $type,
            pick(undef, 0, $sf, $lf, ($sf+$lf)/2, $sf*1.1, $lf*0.9, $sf+1, 50, 18), pick(undef, 0, $sa, $la, ($sa+$la)/2, 1, 2.8, 4, $sa+0.1, $la-0.2),
            pick(undef, $sa, $la, 5.6), pick(undef, $sf, 50), pick(undef, $lf, 200),
            pick(undef, undef, $name, 'TAMRON 18-200mm', "$sf-${lf}mm", 'EF24-105mm f/4L IS USM', ''), pick(undef, undef, "$sf to $lf", "$sf $lf", $sf, 'x'), undef);
        my $id = eval { Image::ExifTool::Exif::PrintLensID($et, @args) };
        push @out, join '|', $i, $$et{Make}, $type, map(defined $_ ? $_ : 'undef', @args[2,4..11], $id);
    }
    @$et{qw(Make Model)} = @save;
    return join "\n", @out;
}
%Image::ExifTool::UserDefined = ('Image::ExifTool::Composite' => {
    LensTest1 => { Require => 'FileName', ValueConv => 'Image::ExifTool::Lenses($self, 1500, 0)' },
    LensTest2 => { Require => 'FileName', ValueConv => 'Image::ExifTool::Lenses($self, 700, 1)' },
});
1;
END
exiftool -config a.config -b -LensTest1 $IMAGES/Writer.jpg
exiftool -config a.config -b -LensTest2 $IMAGES/Writer.jpg

### functions-of-exif-and-geotag
# Functions that aren't used in the tag tables can be called too.
cat > a.config <<'END'
require Image::ExifTool::Exif;
require Image::ExifTool::Geotag;
require Image::ExifTool::MWG;
require Time::Local;
sub Show { join ' ', map { defined $_ ? ref $_ eq 'ARRAY' ? '[' . join('|', @$_) . ']' : "($_)" : 'undef' } @_ }
sub Calls($)
{
    my $et = shift;
    my @out;
    push @out, Show("lens $_", Image::ExifTool::Exif::GetLensInfo($_), '-', Image::ExifTool::Exif::GetLensInfo($_, 1))
        foreach 'EF 24-105mm f/4L IS USM', '18-55 mm F3.5-5.6', '50mm 1.4', '50mm F1.4', '?-? mm f/?', '0-50mm f/2.8-0', '70-200mm f/4 (x 1.4)', '', 'x-10mm F5';
    foreach ('EF 24-105mm f/4L IS USM', '50mm F1.8 II', '50mm', 'F/4', 'x', '', undef, '50mm USM', 'III', '1:1.8') {
        my @try = ('Canon EF 50mm f/1.8', 'Canon EF 50mm f/1.8 II', 'EF 24-105mm f/4L IS USM', 'EF 50mm f/1.8 USM', 'Sigma 50mm 1:1.8 III');
        Image::ExifTool::Exif::MatchLensModel(\@try, $_);
        push @out, Show("match", $_, \@try);
    }
    push @out, Show('tag', Image::ExifTool::Exif::TagName(0x10f), Image::ExifTool::Exif::TagName(0x10f, { Name => 'Make' }), Image::ExifTool::Exif::TagName(70000));
    push @out, Show('offset', Image::ExifTool::Exif::NextOffsetName($et), Image::ExifTool::Exif::NextOffsetName($et, 'A B'));
    push @out, Show('limit', Image::ExifTool::Exif::BINARY_DATA_LIMIT(), Image::ExifTool::Geotag::JITTER());
    my $image = 'abc';
    foreach my $order ('II', 'MM') {
        Image::ExifTool::SetByteOrder($order);
        push @out, Show('tiff', map unpack('H*', defined $_ ? $_ : 'undef'), Image::ExifTool::Exif::GenerateTIFF({ 0x100 => 1, 0x101 => 3, 0x102 => '8 8 8', 0x111 => 0, 0x117 => 3, 0x10f => 'Me', 0xfff => 7 }, \$image),
            Image::ExifTool::Exif::GenerateTIFF({ 0x100 => 1 }, \$image));
    }
    push @out, Show("time $_", Image::ExifTool::Geotag::GetTime($_)) foreach '2020-01-02T03:04:05Z', '2020-01-02T03:04:05.25+01:30', '2020-1-2T3:4:5-0230', '2020-01-02 03:04:05', '', '2020-01-02T03:04:05+7', '2020-01-02T03:04:05-07';
    push @out, Show("time $_", eval { Image::ExifTool::Geotag::GetTime($_) }, $@ ? 'error' : '') foreach '2020-13-02T03:04:05Z', '2020-02-30T03:04:05';
    push @out, Show("fix $_", Image::ExifTool::Geotag::PrintFixTime($_)) foreach 0, 1577934245, 1577934245.125, -1.5;
    push @out, Show("csv $_", Image::ExifTool::Geotag::SplitCSV($_, ',')) foreach 'a,b , c', '"a,b",c', '"a""b" ,"","x', ',,', '', '"a"b,"c""",d';
    push @out, Show("csv", Image::ExifTool::Geotag::SplitCSV('a;b,c;"d;e"', ';'), Image::ExifTool::Geotag::SplitCSV("a\tb", "\t"));
    push @out, Show('list', Image::ExifTool::MWG::ListToString([ 'a', 'b; c', '"d"', 'e"f', '' ]), Image::ExifTool::MWG::ListToString([]));
    push @out, Show('string', map Image::ExifTool::MWG::StringToList($_, $et), 'a; "b; c"; """d"""; e"f', 'a', '');
    return join "\n", @out;
}
%Image::ExifTool::UserDefined = ('Image::ExifTool::Composite' => {
    CallTest => { Require => 'FileName', ValueConv => 'Image::ExifTool::Calls($self)' },
});
1;
END
exiftool -config a.config -b -CallTest $IMAGES/Writer.jpg

### thumbnail-of-dslr-a100
# The offset of the thumbnail is too low by 0x10000 in some files of this camera.
make() {
  perl $TOOLS/tiff.pl $1 "II
ifd A next=B
0x10f string SONY
0x110 string $2
ifd B
0x201 int32u $3
0x202 int32u #T
data X \"abcdefghijklmnop\" x4096
hex T ffd8ffe000104a46494600010100000100010000ffd9
data Y \"abcdefghijklmnop\""
}
for i in 'a.arw DSLR-A100 @T-65536' 'b.arw DSLR-A100 @T' 'c.arw DSLR-A200 @T-65536' 'd.tif DSLR-A100 @T-65536' 'e.arw DSLR-A100 @T-65535' 'f.arw DSLR-A100 @T-1' 'g.arw DSLR-A100 65536' 'h.arw DSLR-A100 65535'; do
  echo "== $i"; make $i; f=${i%% *}
  exiftool -a -G1 -s -IFD1:all -Composite:ThumbnailImage -Warning $f; exiftool -b -ThumbnailImage $f | cksum
  exiftool -v2 -Artist=x -o x$f $f; exiftool -a -G1 -s -IFD1:all -Warning x$f; exiftool -b -ThumbnailImage x$f | cksum
  exiftool -validate -warning -a $f
done

### decryption-of-cut-data
# A word that is cut at the end of the data is dropped, and a start after the data is an error.
for v in abcdefgh abcdefg abcdef abcde abcd abc a ''; do
  for a in 0,8 0,12 1,8 2,4 0,6 0,3 3,8 8,4; do
    echo "$v $a: \${Make;my \$x='$v'; Image::ExifTool::Sony::Decrypt(\\\$x,$a,12345); \$_=unpack('H*',\$x)}"
  done
done > fmt.txt
exiftool -p fmt.txt $IMAGES/Sony.jpg
