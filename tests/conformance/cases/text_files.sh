# Text formats: JSON, CSV, PLIST, vCard, HTML and plain text.

### calendar-with-nested-objects
# (ExifTool has no name for the outermost level, which gives warnings that make a condition fail)
printf '%s\r\n' BEGIN:VCALENDAR VERSION:2.0 BEGIN:VEVENT SUMMARY:x BEGIN:VALARM TRIGGER:-PT30M BEGIN:XFOO A:1 BEGIN:VBAR B:2 \
  END:VBAR END:XFOO BEGIN:VBAR B:3 END:VBAR END:VALARM BEGIN:VBAR B:4 END:VBAR END:VEVENT END:VCALENDAR > a.ics
exiftool -a -G1 -s -VCalendar:all a.ics
exiftool -if 1 -a -G1 -s -VCalendar:all a.ics; echo $?

### binary-values-between-dates
# (a value that isn't a date stays a reference to binary data, also if a date format is given)
cat > a.plist <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>Mixed</key><array><date>2021-02-03T04:05:06Z</date><data>QUJDREVG</data><string>text</string>
<string>+01:00</string></array><key>Data</key><data>QUJD</data><key>Empty</key><date></date></dict></plist>
EOF
exiftool -a -s -PLIST:all -d %Y a.plist
exiftool -a -s -PLIST:all -d %Y -j -b a.plist
exiftool -a -s -PLIST:all -d %Y -api StrictDate=1 a.plist

### rtf-unicode-without-number
# (a missing number is zero for Perl, with warnings that make a condition fail)
printf '%s' '{\rtf1\ansi {\info{\title a\u b}{\author \uc x\u8364 yz}{\subject \u-5 z}}}' > a.rtf
exiftool -s -a -RTF:all -warning a.rtf
exiftool -s -a -RTF:all -charset latin a.rtf
exiftool -if 1 -s -a -RTF:all a.rtf; echo $?

### deeply-nested-values
# (Perl warns about the 100th nested call of a subroutine, and this makes a condition fail)
perl -e 'print "{\"a\":[" x 60, 1, "]}" x 60' > a.json
perl -e 'print "<?xml version=\"1.0\"?>\n<r>", "<a>" x 110, 1, "</a>" x 110, "</r>\n"' > a.xml
perl -e 'print "<?xml version=\"1.0\"?>\n<plist version=\"1.0\">", "<dict><key>k</key>" x 110, "<true/>", "</dict>" x 110, "</plist>\n"' > b.plist
# (a binary property list with a dictionary that contains itself)
perl -e 'print "bplist00\xd1\1\0\x51a", "\x08\x0b", "\0" x 6, pack("CCx4Nx4Nx4N", 1, 1, 2, 0, 13)' > a.plist
for f in a.json a.xml a.plist b.plist; do
  exiftool -a -G1 -s --system:all $f
  exiftool -struct -j --system:all $f
  exiftool -struct -X --system:all $f
  exiftool -struct -args --system:all $f
  exiftool -if 1 -filetype $f; echo $?
done

### unusual-cbor-values
# (floating point numbers with 16 bits, unknown constants, and the end of a list in the wrong place give warnings)
cat > box.pl <<'EOF'
sub box { pack("N", 8 + length $_[1]) . $_[0] . $_[1] }
my $id = pack("H*", "00110010800000aa00389b71");
my $data = eval qq("$ARGV[0]");
print box("jumb", box("jumd", "c2pa$id\3c2pa\0") . box("jumb", box("jumd", "cbor$id\3part\0") . box("cbor", $data)));
EOF
n=0
for data in '\xa2\x61a\xf9\x3c\0\x61b\xf9\0\1' '\xa2\x61a\xe3\x61b\1' '\xff\xa1\x61a\1' '\x9f\1\xc0\xff\xa1\x61a\1' '\x9f\2\xc1\xff' \
  '\x9f\3\xc2\xff' '\xc0\xff\xa1\x61a\1' '@{[ "\x81" x 120 ]}\1' '@{[ "\xa1\x61a" x 101 ]}\1'; do
  n=$((n+1)); perl box.pl "$data" > $n.c2pa
  exiftool -a -s -CBOR:all -warning $n.c2pa
  exiftool -v2 $n.c2pa | grep CBOR -A9
  exiftool -if 1 -filetype $n.c2pa; echo $?
done

### cbor-names-of-fields
# (the file has its own list of the names, and one of them doesn't exist; keys can also be numbers)
cat > box.pl <<'EOF'
sub box { pack("N", 8 + length $_[1]) . $_[0] . $_[1] }
my $id = pack("H*", "00110010800000aa00389b71");
my $data = eval qq("$ARGV[0]");
print box("jumb", box("jumd", "c2pa$id\3c2pa\0") . box("jumb", box("jumd", "cbor$id\3part\0") . box("cbor", $data)));
EOF
fields='\xa2\x61a\1\x6e_ordered_keys_\x83\x61a\x62id\x64gone'
perl box.pl '\xa1\x61k\x82\x61x'"$fields" > 1.c2pa
perl box.pl '\xa1\x61k'"$fields" > 2.c2pa
perl box.pl '\xa4\5\x61a\x20\x61b\xf5\x61c\xc1\1\x61d' > 3.c2pa
perl box.pl '\xbb\x80\0\0\0\0\0\0\0\x61a\1\x61b\2' > 4.c2pa
for f in 1 2 3 4; do
  for o in -s -j -php -X '-X -E' '-X -L' '-j -b' '-php -b' '-j -H' '-j -api StructFormat=JSONQ' -E -h -csv -v2; do
    echo "== $o"; exiftool -struct -a $o -CBOR:all -warning $f.c2pa | grep -v 'File[A-Za-z]*Date' | sed 's/(0x[0-9a-f]*)/(address)/'
  done
  exiftool -if 1 -struct -j -CBOR:all $f.c2pa; echo $?
done

### dates-out-of-range
# (Perl gives several warnings for them)
cat > a.plist <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>a</key><date>x</date></dict></plist>
EOF
perl -e 'print "bplist00\xd2\1\2\3\4\x51a\x51b\x33", pack("d>", 1e300), "\x33", pack("d>", -1e300), "\x08\x0d\x0f\x11\x1a", "\0" x 6,
  pack("CCx4Nx4Nx4N", 1, 1, 5, 0, 35)' > b.plist
exiftool -a -s -PLIST:all -warning a.plist b.plist
exiftool -a -s -n -PLIST:all -api KeepUTCTime b.plist
exiftool -p '${filesize#;$_=ConvertUnixTime(1e300)}|${filesize#;$_=ConvertUnixTime(1e300,1)}|${filesize#;$_=ConvertUnixTime(-1e300,1,3)}' b.plist

### flif-cut-in-a-size
printf 'FLIF31\x0f\x0feXmp\x82' > 1.flif; printf 'FLIF31\x0f\x0fiabc\x82' > 2.flif; printf 'FLIF31\x0f\x0fiCCP' > 3.flif
for f in 1 2 3; do
  exiftool -a -G1 -s -FLIF:all -warning $f.flif
  exiftool -v3 $f.flif | grep -v 'File[A-Za-z]*Date'
  exiftool -a -G1 -s -FLIF:all -warning - < $f.flif
  cat $f.flif | exiftool -v3 - | grep -v 'File[A-Za-z]*Date'
  exiftool -xmp:title=x -o $f.out.flif $f.flif; echo $?
done

### rtf-characters-with-unusual-numbers
# (Perl writes numbers above 32 bits with up to 13 bytes, and a negative number of characters to skip isn't a quantifier)
n=0
while IFS= read -r text; do
  n=$((n+1)); printf '%s\n' "{\\rtf1\\ansi\\ansicpg1252{\\info{\\title $text}{\\subject \\uc-1 \\u233\\u233 x}}}" > $n.rtf
  for c in UTF8 Latin cp932 Cyrillic; do exiftool -charset $c -a -s -RTF:all -warning $n.rtf; done
  exiftool -if 1 -j -Title $n.rtf; echo $?
done <<'EOF'
a\u99999999999 bc
a\u4294967296 bc
a\u2147483648 bc
a\u1114112 bc
a\uc-1 \u233\'e9 b
a\uc-1 \u233x{-1}b
a\uc0 \u233 b\uc2 \u233 \'e9\par b\uc \u233 xy
\u0 a
EOF
