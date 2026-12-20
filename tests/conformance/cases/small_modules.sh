# AFCP trailers, PrintIM information, Ducky segments and the checks of -validate with unusual and damaged data. The
# files are made by blocks.pl.

### afcp-trailers
afcp() { f=$1; shift; perl $TOOLS/blocks.pl $f 'sub afcp { my ($pos, $fix, @items) = @_; my ($dir, $data) = ("", ""); my $start = $pos + 12 + 6 * @items; while (@items) { my ($t, $d) = splice @items, 0, 2; $dir .= $t . be32(length $d, $start + length($data) + $fix); $data .= $d } return "AXS!\1\0" . be16(length($dir) / 12) . be32(0) . $dir . $data . "AXS!" . be32($pos + $fix, 0) } $j = jpeg(); $n = length $j; @all = ("IPTC", iptc(5 => "title"), "TEXT", "some text", "Nail", "thumb", "PrVw", "preview", "abcd", "unknown"); ()' "$@"; }
afcp a.jpg '$j, afcp($n, 0, @all)'; afcp b.jpg '$j, afcp($n, 100, @all)'; afcp c.jpg '$j, bytes(70000), afcp($n + 70000, -50, @all)'; afcp d.jpg '$j, bytes(65533), afcp($n + 65533, 7, @all)'; afcp e.jpg '$a = afcp($n, 0, @all); substr($a, 6, 2) = "\1\0"; $j, $a'
afcp f.jpg '$a = afcp($n, 0, @all); substr($a, 16, 4) = be32(100000); $j, $a'; afcp g.jpg '$a = afcp($n, 0, @all); substr($a, 28, 4) = be32(0x80000000); $j, $a'; afcp h.jpg '$j, bytes(200), "AXS!", be32(5, 0)'; afcp i.jpg '$j, afcp($n, 0)'; afcp j.jpg '$j, "AXS*\1\0\1\0\0\0\0\0", "TEXT", le32(4, $n + 24), "text", "AXS*", le32($n, 0)'
afcp k.jpg '$j, afcp($n, 0, @all), mie(el("0Type", 0x20, "x"))'; afcp l.jpg '$a = afcp($n, 0, @all); $j, $a, afcp($n + length $a, 3, "TEXT", "second")'; afcp m.jpg '$j, afcp($n, 0, "IPTC", "bad", "TEXT", "")'
exiftool -a -G1 -s -u -x System:all *.jpg; exiftool -v3 *.jpg | grep -av 'File[A-Za-z]*Date =' | head -c 1000000; exiftool -b -trailer a.jpg | cksum; exiftool -b -afcp:all b.jpg; for f in *.jpg; do exiftool -htmldump $f | grep -v 'File[A-Za-z]*Date' | cksum; done; exiftool -fast -afcp:all -warning b.jpg c.jpg; exiftool -validate -warning -a *.jpg
for a in -iptc:city=x -afcp:all= -trailer:all= -all= -comment=c -iptc:all= '-all= -trailer:all=' '-all= --afcp:all' -mie:title=t; do
  echo "== $a"; mkdir new; exiftool -v2 $a -o new/ *.jpg | grep -av 'File[A-Za-z]*Date ='; exiftool -a -G1 -s -u -x System:all new; cat new/* | cksum; exiftool $a -o - a.jpg | cksum; rm -rf new
done

### printim-data
pim() { perl $TOOLS/blocks.pl $1.jpg "jpeg(app(1, EXIF, exif('MM', 0x10f => 'x', 0xc4a5 => \\($2))))"; }
pim a '"PrintIM\0" . "0300" . be16(0, 2) . be16(1) . be32(5) . be16(9) . be32(0x11223344)'; pim b '"PrintIM\0" . "0250" . le16(0, 1) . le16(2) . le32(7)'; pim c '"PrintIM\0" . "0300" . be16(0, 9)'; pim d '"short"'; pim e '"Printim\0" . "0300" . be16(0, 0)'; pim f '""'; pim g '"PrintIM\0" . "0300" . be16(0, 0)'; pim h '"PrintIM\0" . "0300" . be16(0, 1) . be16(1)'
exiftool -a -G1 -s -U -x System:all *.jpg; exiftool -v3 *.jpg | grep -av 'File[A-Za-z]*Date ='; exiftool -validate -warning -a *.jpg; for f in *.jpg; do exiftool -htmldump $f | grep -v 'File[A-Za-z]*Date' | cksum; done
for a in -artist=x -printim:all= -ifd0:all= '-exif:printim='; do echo "== $a"; mkdir new; exiftool -v2 $a -o new/ *.jpg | grep -av 'File[A-Za-z]*Date ='; exiftool -a -G1 -s -U -x System:all new; rm -rf new; done

### ducky-segments
d() { perl $TOOLS/blocks.pl $1.jpg "jpeg(app(12, 'Ducky', $2))"; }
d a 'be16(1, 4), be32(60), be16(2, 6), be32(1), be16(65), be16(3, 6), be32(1), be16(66), be16(0)'; d b 'be16(1, 4), be32(60), be16(2, 60), be32(1)'; d c 'be16(9, 3), "abc", be16(0)'; d d '""'; d e 'be16(1, 2), be16(60), be16(2, 1), "x", "\0"'; d f 'be16(1, 4), be32(60), be16(1, 4), be32(70), be16(2, 14), be32(5), be16(65, 0x20ac, 0xd83d, 0xde00, 0)'; d g 'be16(1)'
perl $TOOLS/blocks.pl h.jpg 'jpeg(app(12, "[picture info]\r\nTimeDate=934567890\nShutter=100 \r\nFnumber= 2.8\nZoom = \r\nResolution=1 2\n[camera info]\nID=test\nType=x\0y\r\n[diag info]\nabc=1=2\n[end]"))'; perl $TOOLS/blocks.pl i.jpg 'jpeg(app(12, "OLYMPUS OPTICAL CO.,LTD.\0", bytes(50)), app(12, "Ducky\0"), app(12, "other"), app(12, "PictureInfo[x]\nA=b"))'
exiftool -a -G1 -s -U -x System:all *.jpg; exiftool -v3 *.jpg | grep -av 'File[A-Za-z]*Date ='; exiftool -n -ducky:all -app12:all *.jpg
for a in -ducky:quality=50 '-ducky:comment=new' '-ducky:quality= -ducky:copyright=caf\303\251' '-ducky:all=' '-ducky:quality-=60 -ducky:quality=5' -ducky:quality=x -ducky:quality=200 '-ducky:comment-=A -ducky:comment=b' -app12:all= -all=; do
  echo "== $a"; mkdir new; exiftool -v2 $a -o new/ *.jpg | grep -av 'File[A-Za-z]*Date ='; exiftool -a -G1 -s -U -x System:all new; rm -rf new; done

### validation-of-tags
e() { perl $TOOLS/blocks.pl $1 "$2"; }
e a.jpg 'jpeg(app(1, EXIF, exif("MM", 0x10f => "x", 0x111 => "#1", 0x117 => "#0", 0x132 => "2020:13:32 25:61:61", 0x9003 => "2020:01:01 00:00:00", 0x9004 => "    :  :     :  :  ", 0x1234 => "x", 0xc7a1 => "#1", 0x8827 => "#5")))'
e b.jpg 'jpeg(app(1, EXIF, exif("II", 0x132 => "not a date", 0x111 => \be32(1, 2, 3), 0x117 => \be32(1, 2), 0x0201 => "#4294967295", 0x0202 => "#5", 0x9000 => "0230")))'; e c.jpg 'jpeg(app(1, EXIF, exif("II", 0x0201 => "#100000", 0x0202 => "#5", 0x132 => "                   ")))'; e d.jpg 'jpeg(app(1, EXIF, exif("II", 0x0201 => "#30", 0x0202 => "#50000", 0x132 => "2020:02:30 12:00:00", 0x9209 => "text")))'
e e.tif 'exif("II", 0x100 => "#5", 0x101 => "#5", 0x111 => "#0", 0x117 => "#0")'; e f.tif 'exif("MM", 0x100 => "#5", 0x103 => "#1", 0x111 => "#4294967295", 0x117 => "#5", 0x132 => "2020:01:01 12:00:00")'; e g.dng 'exif("II", 0xc612 => \"\1\1\0\0", 0x100 => "#5", 0xc614 => "x", 0xc621 => "#1")'; e h.nef 'exif("II", 0x100 => "#5", 0x1234 => "x")'
exiftool -validate -warning -a -G1 -s *.*; exiftool -validate -error -warning -a -G1 -api ignoreminorerrors=1 *.*; exiftool -validate -v2 *.* | grep -av 'File[A-Za-z]*Date ='; exiftool -api validate=1 -a -G1 -s -warning *.*
