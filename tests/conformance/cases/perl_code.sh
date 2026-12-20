# Snippets of Perl code, evaluated like code in configuration files: values, warnings and errors.
# Each file in tools/testing/snippets says what it is about.

### values
export SNIPPETS=$TOOLS/snippets/values.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### containers
export SNIPPETS=$TOOLS/snippets/containers.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### numbers
export SNIPPETS=$TOOLS/snippets/numbers.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### language
export SNIPPETS=$TOOLS/snippets/language.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### warnings
export SNIPPETS=$TOOLS/snippets/warnings.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### errors
export SNIPPETS=$TOOLS/snippets/errors.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### order
export SNIPPETS=$TOOLS/snippets/order.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### slices
export SNIPPETS=$TOOLS/snippets/slices.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### jumps
export SNIPPETS=$TOOLS/snippets/jumps.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### special
export SNIPPETS=$TOOLS/snippets/special.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### library
export SNIPPETS=$TOOLS/snippets/library.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### files
awk -v RS='----\n' '{ printf "%s", $0 > sprintf("%03d.config", NR) }' $TOOLS/snippets/files.txt
for c in *.config; do echo "== $c"; exiftool -config $c -ver; done

### glob
export SNIPPETS=$TOOLS/snippets/glob.txt
mkdir dir sub; for f in dir/a.txt a.exe Canon.jpg Nikon.jpg b.txt x.txt 'a b' .hidden Aa ab 'x[1]' _u '~x' é; do echo > "$f"; done
HOME=/home/me exiftool -config $TOOLS/snippets/run.config -ver; echo $?
