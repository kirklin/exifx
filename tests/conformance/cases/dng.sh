# Information of the original raw file in DNG images.

### original-raw-file
# The original raw file in a DNG file has compressed blocks of 64 KB.
cat > make.pl <<'END'
use Compress::Zlib qw(compress);
my @blocks = @ARGV;
my $data = '';
foreach (@blocks) {
    if (/^\d+$/) {      # an image with this size
        my $raw = substr('the original image ' x ($_ / 19 + 1), 0, $_);
        my @parts = map { compress($_) } $raw =~ /.{1,65536}/gs;
        my $pos = 4 * (@parts + 2);
        $data .= pack('N*', $_, $pos, map { $pos += length } @parts) . join '', @parts;
    } elsif (/^hex:(.*)/) {
        $data .= pack 'H*', $1;
    } elsif (/^cut:(.*)/) {
        $data = substr($data, 0, $1);
    } elsif (/^at:(\d+):(.*)/) {
        substr($data, $1, length($2) / 2) = pack 'H*', $2;
    } else {
        $data .= $_;
    }
}
print unpack 'H*', $data;
END
n=0
while read -r i; do
  n=$((n+1)); echo "== $i"
  perl $TOOLS/tiff.pl a.dng "MM
ifd A
0x100 int16u 10
0xc612 int8u 1 4 0 0
0xc68b string test.crw
0xc68c undef hex:$(perl make.pl $i)"
  exiftool -a -G1 -s -DNG:all -Warning a.dng
  exiftool -a -G1 -s -DNG:all -Warning -Error -v3 -b a.dng | grep -av 'File.*Date' | head -c 3000
  exiftool -b -OriginalRawImage a.dng | cksum
  exiftool -b --OriginalRawImage -OriginalRawResource -OriginalRawFileType -OriginalTHMImage a.dng | cksum
  exiftool -b -W %d%f_%t_%s.dat -all -x System:all a.dng; cksum *.dat; rm -f *.dat
done <<'END'
100 hex:00000000 CRW_ ttxt 50 200 THM_ ogle
65536 100 CRW_ ttxt
65537 hex:00000000 CRW_ ttxt hex:00000000 70 hex:4a504547 hex:00000000
200000 hex:00000000 CRW_ ttxt hex:0000000000000000 hex:00000000 hex:00000000
hex:0000000000000000 hex:00000000 CRW_
hex:00000000 hex:00000000 CRW_ ttxt 100 100 THM_ xxxx more data
100 cut:10
100 cut:12
100 cut:30
100 hex:00000000 CRW_ at:20:ffffffff
200000 hex:00000000 CRW_ at:200:ffffffff
100 hex:00000000 CRW_ at:8:00000005
100 hex:00000000 CRW_ at:8:0000000c
100 hex:00000000 CRW_ at:8:00ffffff
100 hex:00000000 CRW_ at:4:00ffffff
100 hex:00000000 CRW_ at:0:ffffffff
100 hex:00000000 CRW_ at:0:7fffffff
hex:
hex:00
hex:0000
END

### private-data-records
# All kinds of records that Adobe programs put in DNGPrivateData, also damaged ones.
cat > rec.pl <<'END'
my $data = "Adobe\0";
$data = shift if @ARGV and $ARGV[0] =~ s/^header://;
while (@ARGV) {
    my ($tag, $value) = splice @ARGV, 0, 2;
    my $size = $tag =~ s/:(\d+)$// ? $1 : undef;
    $tag =~ tr/_/ /;
    $value = $value =~ /^hex:(.*)/ ? pack('H*', $1) : $value;
    $data .= pack('a4N', $tag, defined $size ? $size : length $value) . $value;
    $data .= "\0" if length($value) & 1 and $tag ne 'last';
}
print unpack 'H*', $data;
END
cat > a.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::DNG::AdobeData' => { 'Text' => { Name => 'AdobeText', ValueConv => '"<$val>"' } },
);
1;
END
k=49490002000200030000000205000600000300040000000107000000
while read -r i; do
  echo "== $i"
  perl $TOOLS/tiff.pl a.dng "MM
ifd A
0x100 int16u 10
0xc612 int8u 1 4 0 0
0xc634 undef hex:$(perl rec.pl $i)"
  exiftool -a -G1 -s -x System:all -x File:all a.dng
  exiftool -a -u -v3 a.dng | grep -v 'File.*Date'
  exiftool -htmlDump a.dng
  exiftool -config a.config -a -G1 -s -Adobe'*' -Warning a.dng
  exiftool -config a.config -v2 -Artist=x -ISO=100 -Make=Canon -SensorWidth=8 -o b.dng a.dng
  exiftool -a -G1 -s -x System:all -x File:all b.dng; exiftool -b -DNGPrivateData -DNGAdobeData b.dng | cksum
  exiftool -config a.config -v2 -MakerNotes:all= -o c.dng a.dng; exiftool -b -DNGPrivateData -DNGAdobeData c.dng | cksum
  rm -f b.dng c.dng
done <<'END'
Text abc Pano hex:49490002000200030000000205000600000300040000000107000000
Pano hex:4949000100020063000000020500 Koda hex:4d4d000200020003000000010005
Pano hex:494900010002000000000002 Leaf hex:4d4d000100020003000000100005
Pano hex:49 Koda hex:4949 Leaf hex:494900 last hex:49490001
Pano hex:4a490001000200030000000205000600
Koda hex:4949000203f3000400000001010000000fff000200000004616263
RAF_ hex:4949 RAF_ hex:4a49 RAF_ hex:49 RAF_ hex:
SR2_ hex:49490000 SR2_ hex:4a4900000000 SR2_ hex:4949000000000000 SR2_ hex:4d4d000000100001
SR2_ hex:4d4d00000010000173030003000000020001000200000000
MRW_ hex:49490000 MRW_ hex:494900 MRW_ hex: MRW_ hex:4d4d000100505244000000180000000000000000
CRW_ hex:4949 CRW_ hex:49490000 CRW_ hex:4d4d000100 CRW_ hex:4a490000
CRW_ hex:494900011807000000040a000000
CRW_ hex:4949000200000000000430313233
CRW_ hex:494900015807000000040a000000aabbcc
CRW_ hex:4949000308050000000474657374080500000004746573740805000000050a0b0c0d0e
MakN hex:4949 MakN hex:4949000000000000 MakN hex:4a49000000000000 MakN hex:4949000000000000000100000000000000000000
MakN hex:4949000000000100010100030000000105000000
XXXX abc Text:200 abc
header:Adobe Text abc
Text abc last a
END

### private-maker-notes
# Maker notes in DNGPrivateData can be deleted, changed and extracted.
exiftool -v2 -MakerNotes:all= -o a.dng $IMAGES/DNG.dng
exiftool -a -G1 -s -x System:all -x File:all a.dng; exiftool -b -DNGPrivateData -DNGAdobeData a.dng | cksum
exiftool -v2 -MakerNotes:OwnerName=x -MakerNotes:FirmwareVersion='1.0' -Artist=y -o b.dng $IMAGES/DNG.dng
exiftool -a -G1 -s -MakerNotes:all b.dng; exiftool -b -MakerNoteCanon $IMAGES/DNG.dng | cksum; exiftool -b -MakerNoteCanon b.dng | cksum
exiftool -v2 -tagsFromFile $IMAGES/DNG.dng -MakerNotes:all -MakerNotes -o c.jpg $IMAGES/Writer.jpg
exiftool -v2 -tagsFromFile $IMAGES/Canon.jpg -MakerNotes -o d.dng $IMAGES/DNG.dng
exiftool -a -G1 -s -MakerNotes:all d.dng
exiftool -v2 -ExifIFD:MakerNotes= -DNGPrivateData= -o e.dng $IMAGES/DNG.dng
exiftool -v2 -AdobeMakN:all= -Adobe:all= -Canon:all= -o f.dng $IMAGES/DNG.dng
# (deleting the only tag)
cat > a.config <<'END'
%Image::ExifTool::UserDefined = (
    'Image::ExifTool::Canon::Main' => { 0x9999 => { Name => 'MyTag', Writable => 'int16u', Permanent => 0 } },
);
1;
END
perl $TOOLS/tiff.pl g.dng "MM
ifd A
0x10f string Canon
0x110 string 'Canon EOS'
0xc612 int8u 1 4 0 0
0xc634 undef hex:41646f6265004d616b4e000000184d4d00000000000199990003000000010005000000000000"
exiftool -config a.config -a -G1 -s -MyTag -Warning g.dng
exiftool -config a.config -v2 -MyTag= -o h.dng g.dng; exiftool -v3 h.dng | grep -v 'File.*Date'
exiftool -config a.config -v2 -MyTag=7 -o i.dng g.dng; exiftool -v3 i.dng | grep -v 'File.*Date'
exiftool -config a.config -b -MakerNoteCanon g.dng i.dng | cksum
