# Writing PDF files: tags of a configuration file, and files that none of the generated files shows

### user-defined
# Tags may have other formats than those of ExifTool. How they are written depends on the version.
cat > config <<'X'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::PDF::Info' => {
        MyInteger => { Writable => 'integer', PrintConv => { 1 => 'one', 2 => 'two' } },
        MyReal => { Writable => 'real' },
        MyBoolean => { Writable => 'boolean' },
        MyName => { Writable => 'name' },
        MyDate => { Writable => 'date' },
        MyString => { },
        MyOther => { Writable => 'other' },
        MyNothing => { Writable => 0 },
        MyIntegers => { Writable => 'integer', List => 'array' },
        MyNames => { Writable => 'name', List => 'array' },
        MyText => { List => 1, PDF2 => 1 },
        MyNameText => { Writable => 'name', List => 1 },
        'My Key' => { Name => 'MyKey' },
        'My#Key' => { Name => 'MyHash' },
        'My/Key' => { Name => 'MySlash', Writable => 'name' },
    },
);
1;
X
perl -e '
    foreach my $version ("1.0", "1.1", "1.4", "2.0") {
        my $data = "%PDF-$version\n";
        my @pos;
        foreach ("<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Count 0 /Kids [ ] >>", "<< /Title (Old) /MyInteger 1 /MyName /a /MyNames [ /b /c#20d ] >>") {
            push @pos, length $data;
            $data .= @pos . " 0 obj\n$_\nendobj\n";
        }
        my $xref = length $data;
        $data .= "xref\n0 4\n0000000000 65535 f \n" . join("", map sprintf("%.10d 00000 n \n", $_), @pos);
        open my $fh, ">", "$version.pdf" or die;
        print $fh $data, "trailer\n<< /Size 4 /Root 1 0 R /Info 3 0 R /ID [ <12> (3) ] >>\nstartxref\n$xref\n%%EOF\n";
    }'
n=0
change() {
    n=$((n + 1))
    exiftool -config config -v2 -o $n.pdf "$@" $file; echo $?
}
for file in 1.0.pdf 1.1.pdf 1.4.pdf 2.0.pdf; do
    change -MyInteger=two -MyReal=.5 -MyBoolean=x -MyName=ab -MyDate='2005:01:02 03:04:05.67+08:00' -MyString=é
    change -MyInteger= -MyReal=-1. -MyBoolean=False '-MyName=a b/c(#)' -MyDate=2005:01:02 -MyString=
    change -MyInteger#=1.5 -MyReal=1e3 -MyDate=today -MyOther=1 -MyNothing=1
    change -MyIntegers=1 -MyIntegers=2 -MyNames=a -MyNames=b -MyText=a -MyText=b -MyNameText=a -MyNameText=b
    change -MyNames=a '-MyNames=b c' -MyNames=d -MyNameText=x
    change -MyNames-=b -MyNames+=e -MyKey=a -MyHash=b -MySlash=c
    change -Title=New -MyBoolean=0
done
exiftool -config config -a -G1 -s -PDF:all -r . | grep -v -e PDFVersion -e Linearized
cat 1.pdf 8.pdf 11.pdf 18.pdf 27.pdf | strings
exiftool -config config -s -MyName -MyNames -validate -warning -a 1.0.pdf 1.4.pdf

### previous-updates
# Each change replaces the previous one, which starts at the position in the comment at the end.
perl -e '
    my $data = "%PDF-1.4\n";
    my @pos;
    foreach ("<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Count 0 /Kids [ ] >>", "<< /Title (Old) >>") {
        push @pos, length $data;
        $data .= @pos . " 0 obj\n$_\nendobj\n";
    }
    my $xref = length $data;
    $data .= "xref\n0 4\n0000000000 65535 f \n" . join("", map sprintf("%.10d 00000 n \n", $_), @pos);
    open my $fh, ">", "a.pdf" or die;
    print $fh $data, "trailer\n<< /Size 4 /Root 1 0 R /Info 3 0 R >>\nstartxref\n$xref\n%%EOF\n";'
exiftool -o b.pdf -Title=New -XMP:Title=x a.pdf
# without the start of the update, with another position, without the older trailer, with the comment
# at the end like in old versions, with other numbers of objects, and with a direct dictionary
sed 's/%BeginExifTool/%BeginSomething/' b.pdf > c.pdf
perl -pe 's/(%EndExifToolUpdate )\d+/${1}20/' b.pdf > d.pdf
perl -pe 's{/Prev \d+}{/Prev 9999}' b.pdf > e.pdf
perl -0777 -pe 's{(%EndExifToolUpdate \d+\n)(startxref.*)}{$2$1}s' b.pdf > f.pdf
perl -0777 -pe 's{/Size 4}{/Size 9}' b.pdf > g.pdf
perl -0777 -pe 's{/Size 4}{/Size 3}' b.pdf > h.pdf
perl -pe 's{(%EndExifToolUpdate \d+)}{$1   }' b.pdf > i.pdf
perl -pe 's{/Info \d 0 R}{/Info << /Subject (direct) >>} if $. > 24' b.pdf > j.pdf
perl -pe 's{/Info \d 0 R}{/Info << /Subject (direct) >>} if $. < 24' b.pdf > k.pdf
(cat b.pdf; echo) > l.pdf
(cat b.pdf; printf '%64s' x) > m.pdf
(printf 'before'; cat b.pdf) > n.pdf
for file in ?.pdf; do
    exiftool -v2 -o out/1_$file -Title=Newer -XMP:Title= $file; echo $?
    exiftool -v2 -o out/2_$file -PDF-update:all= $file; echo $?
    exiftool -v2 -o out/3_$file -all= $file; echo $?
    exiftool -v2 -o out/4_$file -XMP:Title=x $file; echo $?
    exiftool -v2 -o out/5_$file -Author=x -PDF-update:all= $file; echo $?
done
exiftool -a -G1 -s -Title -Author -Warning -Error a.pdf -r .
cat out/3_*.pdf | strings | grep -v '^<rdf\|^ '
