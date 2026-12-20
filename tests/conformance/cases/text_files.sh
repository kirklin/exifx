# Text formats: JSON, CSV, PLIST, vCard, HTML and plain text.

### calendar-with-nested-objects
# (ExifTool has no name for the outermost level, which gives warnings that make a condition fail)
printf '%s\r\n' BEGIN:VCALENDAR VERSION:2.0 BEGIN:VEVENT SUMMARY:x BEGIN:VALARM TRIGGER:-PT30M BEGIN:XFOO A:1 BEGIN:VBAR B:2 \
  END:VBAR END:XFOO BEGIN:VBAR B:3 END:VBAR END:VALARM BEGIN:VBAR B:4 END:VBAR END:VEVENT END:VCALENDAR > a.ics
exiftool -a -G1 -s -VCalendar:all a.ics
exiftool -if 1 -a -G1 -s -VCalendar:all a.ics; echo $?
