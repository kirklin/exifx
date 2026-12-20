# Functions of ExifTool, and the operators of Perl, with all kinds of unusual values. The configuration files are
# in tools/testing/functions. They print each call with its result, warnings and errors.

### operators
exiftool -config $TOOLS/functions/operators.config -ver; echo $?

### maker-notes
exiftool -config $TOOLS/functions/maker_notes.config -ver; echo $?
