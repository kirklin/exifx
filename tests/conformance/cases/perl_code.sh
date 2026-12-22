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

### arguments
export SNIPPETS=$TOOLS/snippets/arguments.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### local
export SNIPPETS=$TOOLS/snippets/local.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### overload
export SNIPPETS=$TOOLS/snippets/overload.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### tie
export SNIPPETS=$TOOLS/snippets/tie.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### destroy
export SNIPPETS=$TOOLS/snippets/destroy.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### methods
export SNIPPETS=$TOOLS/snippets/methods.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### file-tests
mkdir dir; echo text > f.txt; echo 'more text' > f2.txt; ln -s f.txt link; : > empty; printf 'a\0\001\002\377' > bin
echo ro > ro.txt; chmod 444 ro.txt; echo wo > wo.txt; chmod 222 wo.txt; echo 1 > prog; chmod 755 prog
# text and other data
n=10
for t in 'a\0bcdefgh' 'abc\001' 'ab\001' 'a\001\001\001' '\303\251\303\251\001\002' 'caf\351' '\351\350\352' 'abc\033[1m' \
    'a\013bb' '\013\013\013' '\b\b\b' '\177\177\177' '\200\201\202' '\223abc\224' 'a\205' '\342\202' 'abc\342\202' '\355\240\200' \
    '\364\220\200\200' '\300\200' '\340\200\200' '\370\210\200\200\200' '\376\200' '\377\200' '\032' 'abc\032' '\f\f\f' '\a\a\a' \
    '\240\240' '\303\251\0\0\0'; do
    printf "$t" > t$n.bin; n=$((n+1))
done
awk 'BEGIN { for (i = 0; i < 510; i++) printf "x"; printf "\342\202\254" }' > t$n.bin
awk 'BEGIN { for (i = 0; i < 512; i++) printf "x"; printf "\001\001\001" }' > t$((n+1)).bin
awk 'BEGIN { for (i = 0; i < 512; i++) printf "\001"; for (i = 0; i < 2000; i++) printf "x" }' > t$((n+2)).bin
export SNIPPETS=$TOOLS/snippets/filetests.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### handles
mkdir dir; echo text > f.txt; echo 'more text' > f2.txt
export SNIPPETS=$TOOLS/snippets/handles.txt
exiftool -config $TOOLS/snippets/run.config -ver < /dev/null; echo $?

### files
awk -v RS='----\n' '{ printf "%s", $0 > sprintf("%03d.config", NR) }' $TOOLS/snippets/files.txt
for c in *.config; do echo "== $c"; exiftool -config $c -ver; done

### glob
export SNIPPETS=$TOOLS/snippets/glob.txt
mkdir dir sub; for f in dir/a.txt a.exe Canon.jpg Nikon.jpg b.txt x.txt 'a b' .hidden Aa ab 'x[1]' _u '~x' é; do echo > "$f"; done
HOME=/home/me exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### file_names
export SNIPPETS=$TOOLS/snippets/file_names.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### functions-of-files
export SNIPPETS=$TOOLS/snippets/file_functions.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### handles-that-are-not-open
export SNIPPETS=$TOOLS/snippets/open_handles.txt
exiftool -config $TOOLS/snippets/run.config -ver < /dev/null; echo $?

### streams
export SNIPPETS=$TOOLS/snippets/streams.txt IMAGES
exiftool -config $TOOLS/snippets/run.config -ver < /dev/null; echo $?

### forms-of-open
export SNIPPETS=$TOOLS/snippets/open_forms.txt
exiftool -config $TOOLS/snippets/run.config -ver < /dev/null; echo $?

### features
export SNIPPETS=$TOOLS/snippets/features.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### formats
export SNIPPETS=$TOOLS/snippets/formats.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### start-blocks
cat > a.config <<'END'
print "body\n";
INIT { print "init 1\n" } CHECK { print "check 1\n" } INIT { print "init 2\n" } CHECK { print "check 2\n" }
UNITCHECK { print "unit 1\n" } UNITCHECK { print "unit 2\n" } BEGIN { print "begin\n" } END { print "end\n" }
eval q{ INIT { print "init in string\n" } UNITCHECK { print "unit in string\n" } print "string\n"; };
print "end of body\n";
%Image::ExifTool::UserDefined = ('Image::ExifTool::Composite' => {
    Foo => { Require => 'FileName', ValueConv => 'INIT { print "late\n" } 1' } });
1;
END
exiftool -config a.config -foo $IMAGES/Canon.jpg

### rest-of-a-file
printf 'package Foo;\nmy @l = <DATA>;\nprint "n=", scalar(@l), " $l[0]", tell(DATA), "\\n";\n1;\n__DATA__\nfirst\nsecond\n' > a.config
printf 'while (<main::DATA>) { print "main: $_" }\nwhile (<DATA>) { print "own: $_" }\n1;\n__END__\nfirst\n' > b.config
for c in a b; do exiftool -config $c.config -ver; done

### files-of-arguments
printf 'a1\na2\n' > a.txt; printf 'b1\nb2\n' > b.txt
cat > a.config <<'END'
{ local @ARGV = ('a.txt', 'b.txt'); while (<<>>) { print "$ARGV $.: $_"; close ARGV if eof } }
{ local @ARGV = ('a.txt', 'b.txt'); while (<>) { print "$.: $_"; print "last\n" if eof(); } print "end $.\n" }
{ local @ARGV = ('a.txt', 'b.txt'); while (<>) { print "$_"; print "next\n" if eof; print "all\n" if eof() } }
{ local @ARGV = ('echo hi |'); while (<<>>) { print "x: $_" } }
{ local @ARGV = ('none.txt', 'a.txt'); while (<>) { print "y: $_" } }
1;
END
exiftool -config a.config -ver < /dev/null

### programs-with-another-name
cat > a.config <<'END'
$| = 1;
my @args = ('name', '-c', 'echo "$0: $1"', 'zero', 'one');
system { '/bin/sh' } @args; my $p = '/bin/sh'; system $p @args;
system({$p} 'x', '-c', 'exit 3'); print $? >> 8, "\n";
my $r = system { '/no/such' } 'a', 'b'; print "$r ", ($! + 0), "\n";
exec {$p} 'x', '-c', 'echo done';
END
exiftool -config a.config -ver

### strings-of-characters
export SNIPPETS=$TOOLS/snippets/characters.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### unicode-in-code
export SNIPPETS=$TOOLS/snippets/unicode.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### modifiers-for-characters
export SNIPPETS=$TOOLS/snippets/modifiers.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### encode-module
export SNIPPETS=$TOOLS/snippets/encode.txt
exiftool -config $TOOLS/snippets/run.config -ver; echo $?

### encodings-and-normal-forms
SEED=7 N=2000 exiftool -config $TOOLS/snippets/encodings.config -ver; echo $?

### modules-of-perl
export SNIPPETS=$TOOLS/snippets/modules.txt
exiftool -config $TOOLS/snippets/run.config -ver

### integers-and-functions-with-other-code
export SNIPPETS=$TOOLS/snippets/integer.txt
exiftool -config $TOOLS/snippets/run.config -ver

### layers-of-files
export SNIPPETS=$TOOLS/snippets/layers.txt
exiftool -config $TOOLS/snippets/run.config -ver 2>&1; echo $?

### damaged-files
# (each line has the name of a file, a position, the number of characters that are missing there, and what is there instead)
while read -r file at missing added; do
  { head -c $at $CORPUS/config_files/$file.config; printf %s "$added"; tail -c +$((at + missing + 1)) $CORPUS/config_files/$file.config; } > a.config
  echo "$file $at"; exiftool -config a.config -ver
done < $TOOLS/damaged_configs.txt

### functions-of-exiftool
SEED=5 N=40 exiftool -config $TOOLS/snippets/functions.config -ver; echo $?

### functions-in-files-loaded-later
cat > a.config <<'END'
require Image::ExifTool::XMP;
my $p = 'Image::ExifTool::XMP::';
sub state { join ' ', map { "$_=" . (defined &{"$p$_"} ? 1 : 0) } qw(SerializeStruct InflateStruct EscapeJSON) }
print state(), "\n", eval { Image::ExifTool::XMP::EscapeJSON("a") } // $@ =~ s/ at .*//sr, "\n";
require 'Image/ExifTool/XMPStruct.pl';
print state(), "\n", eval { Image::ExifTool::XMP::EscapeJSON("a") } // $@, "\n";
1;
END
exiftool -config a.config -ver

### layers-of-standard-files
cp $IMAGES/Writer.jpg a.jpg
cat > a.config <<'END'
use open ':std', ':utf8';
%Image::ExifTool::UserDefined = ('Image::ExifTool::Composite' => {
    MyT => { Require => 'FileName', ValueConv => sub {
        my $s = "caf\xc3\xa9 \xe2\x98\xba";
        utf8::decode($s);
        warn "w $s\n";
        return $s;
    } },
    MyB => { Require => 'FileName', ValueConv => sub { return "caf\xc3\xa9" } },
});
print "\x{e9} \x{263a}\n";
print STDERR "\x{e9} \x{263a}\n";
1;
END
for a in '-MyT -MyB' '-j -MyT -MyB' '-php -MyT -MyB' '-csv -MyT -MyB' '-T -MyT -MyB' '-p $MyT,$MyB' '-h -MyT -MyB' '-X -MyB' '-b -MyB' '-MyB -W+ %f.txt' '-Comment=x -o -'; do
  echo "== $a"
  exiftool -config a.config $a a.jpg 2>&1 | head -c 300
done
cat a.txt

### characters-after-the-code
code='my $l = <DATA>; chomp $l; print length($l), " ", join(",", PerlIO::get_layers(*DATA)), "\n"; 1;'
printf 'use utf8;\n%s\n__DATA__\n\303\251\342\230\272\n' "$code" > a.config
printf '{ use utf8; }\n%s\n__DATA__\n\303\251\342\230\272\n' "$code" > b.config
for c in a b; do exiftool -config $c.config -ver; done

### incomplete-characters
export SNIPPETS=$TOOLS/snippets/partial.txt
exiftool -config $TOOLS/snippets/run.config -ver < /dev/null; echo $?

### compiling-code-with-errors
export SNIPPETS=$TOOLS/snippets/compile.txt
exiftool -config $TOOLS/snippets/run.config -ver < /dev/null; echo $?
