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
