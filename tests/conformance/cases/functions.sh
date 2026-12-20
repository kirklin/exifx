# Functions of ExifTool, and the operators of Perl, with all kinds of unusual values. The configuration files are
# in tools/testing/functions. They print each call with its result, warnings and errors.

### operators
exiftool -config $TOOLS/functions/operators.config -ver; echo $?

### maker-notes
exiftool -config $TOOLS/functions/maker_notes.config -ver; echo $?

### conversions
exiftool -config $TOOLS/functions/conversions.config -ver; echo $?

### cameras
exiftool -config $TOOLS/functions/cameras.config -ver; echo $?

### directories
exiftool -config $TOOLS/functions/directories.config -b -Composite:Directories $IMAGES/Writer.jpg; echo $?

### lenses
# (this has more than ninety thousand lines)
exiftool -config $TOOLS/functions/lenses.config -b -Composite:Lenses $IMAGES/Writer.jpg > a.txt; echo $?
cksum < a.txt; awk 'NR % 40 == 0' a.txt; rm a.txt

### tables
read="exiftool -config $TOOLS/functions/tables.config"
write="exiftool -config $TOOLS/functions/tables_data.config"
abc=abcdefghijklmnopqrstuvwxyz
$write -o a.jpg -MyData=${abc}0123456789 -MyDir=XYZ$abc -WithSelf=1234567890 "$IMAGES/Writer.jpg"
$read -a -G1 -s -UserDefined:all -Warning -Error a.jpg
$read -a -G1 -s -U -UserDefined:all a.jpg
$read -v3 a.jpg | grep -v Date
$read -p '$One' -if '$One' a.jpg; echo $?
$read -o b.jpg -Three="1 2" -Six=3 -Twelve=1000 -Four=7 a.jpg; echo $?
$write -b -MyData -MyDir b.jpg

### counts in tables
read="exiftool -config $TOOLS/functions/tables.config"
for n in 1 2 3 4 5 6 7 8 9 10 11 12 13 14; do
  for value in 1 "1 2" "1 2 3" "" abcd; do
    echo "Check$n = $value"
    $read -v3 "-Check$n=$value" -o /dev/null "$IMAGES/Writer.jpg" 2>&1 | grep Check
  done
done

### charsets
exiftool -config $TOOLS/functions/charsets.config -ver; echo $?

### shift-times
exiftool -config $TOOLS/functions/shift_times.config -ver; echo $?
