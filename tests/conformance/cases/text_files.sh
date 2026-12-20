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
