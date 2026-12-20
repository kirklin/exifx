# Conditions, format strings and values with Perl code, as they are posted in forums.

### if-simple
I="$IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/ExifTool.jpg $IMAGES/Writer.jpg $IMAGES/PNG.png $IMAGES/GPS.jpg $IMAGES/XMP.jpg"
t() { echo "== $*"; exiftool -s3 -filename "$@" $I; echo $?; }
t -if '$ISO > 400'
t -if '$iso and $iso <= 200'
t -if 'not $datetimeoriginal'
t -if '$make eq "Canon" and $model =~ /digital/i'
t -if '$GPSLatitude# > 0'
t -if '$createdate ge "2003:01:01" && $createdate lt "2004"'
t -if '($datetimeoriginal =~ /^2003/) || ($createdate =~ /^2001/)'
t -if 'defined $xmp:rating'
t -if '$ImageWidth# * $ImageHeight# > 1e4'
t -if '$keywords =~ /exif/i'
t -if '$Aperture < 5.6'
t -if '$FocalLength# == 34'
t -if '$filetype eq "JPEG" or $fileType eq "PNG"'
t -if '$directory !~ m{/images$}'
t -if '$filename =~ /^[A-F]/'
t -if '$self->{FILE_TYPE} eq "PNG"'
t -if '$$self{ImageWidth} > 10'
t -if 'my ($y,$m) = split /:/, $datetimeoriginal; $m == 12'
t -if '$error'
t -if '$warning'
t -if '$ok'
t -if '$exif:all'
t -if '$iptc:all or $xmp:all'
t -if '$orientation# == 1' -n
t -if '$orientation =~ /Horizontal/' -if '$make'
t -if '$megapixels < 1' -if2 '$imagewidth'
t -if3 '$filename eq "GPS.jpg"'
t -if '$model !~ /./'
t -if 'length($comment) > 5'
t -if '$FileSize# > 10000' -if '$FileSize# < 20000'
t -if '$filesize > 10'
t -if 'exists $$self{VALUE}{Make}'
t -if '$jpg:comment'
t -if '$file:comment ne ""'

### if-errors
t() { echo "== $*"; exiftool -s3 -filename "$@" $IMAGES/Canon.jpg $IMAGES/PNG.png; echo $?; }
t -if '$make = "Canon"'
t -if '$make eq Canon'
t -if '$make == "Canon"'
t -if '$make eq "Canon'
t -if '$make =~ /Canon'
t -if '$make && '
t -if '($make'
t -if '$make)'
t -if '$make eq "Canon" and and $model'
t -if 'make eq "Canon"'
t -if '$foo:bar'
t -if '$self->Foo()'
t -if 'Foo($make)'
t -if 'die "stop\n"'
t -if 'die'
t -if 'warn "careful\n"; 1'
t -if '1/0'
t -if '$make->[0]'
t -if '$$make'
t -if '@make'
t -if '%make'
t -if '$make{x}'
t -if '$make[0]'
t -if 'use strict; $foo'
t -if 'use strict; $make'
t -if 'exit 3'
t -if 'return 0'
t -if '' 
t -if '0'
t -if '#'
t -if '$_'
t -if '"$make"'
t -if '"$make@home.com"'
t -if 'last'
t -if 'next; 1'
t -if '$FileSize > "10 kB"'
t -if '$datetimeoriginal > "2003:01:01"'
t -if '$datetimeoriginal > 2003:01:01'
t -if '$file:all'
t -if '${make}'
t -if '${make;s/C/K/} eq "Kanon"'
t -if '$make ~~ "Canon"'
t -if '$make eq ''Canon'''
t -if '\$make eq "Canon"'
t -if '$make eq “Canon”'
t -if '$createdate lt $now'
t -fast -if '$make'
t -if 'open(F, "/no/such/file") or $! =~ /No such/'
t -if 'my $x = "a" x 3; $x eq "aaa"'
t -if '$model ge "Canon" ? 1 : 0'
t -if '!$make'
t -if 'undef $make; !defined $make'
t -if 'sprintf("%.1f", $make)'
t -if '$aperture + $make'

### p-expressions
I="$IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/ExifTool.jpg $IMAGES/GPS.jpg $IMAGES/IPTC.jpg"
p() { echo "== $*"; exiftool -p "$@" $I; echo $?; }
p '${datetimeoriginal;s/:.*//}'
p '${filename;$_=uc}'
p '${filename;s/\.[^.]*$//} ${filename;s/.*\.//}'
p '${keywords;s/, /;/g}'
p '${keywords@;tr/a-z/A-Z/}'
p '${keywords@;$_=undef if /two/i}'
p '${keywords@;$_="<$_>"}' -sep ' '
p '${filesize#;$_ = int($_/1000)." kB"}'
p '${createdate;ShiftTime("1:00")}'
p '${createdate;ShiftTime("-0:1:0 0")}' -m
p '${datetimeoriginal#;DateFmt("%Y")}' -m
p '${datetimeoriginal;DateFmt("%d %b %Y, %H.%M")}' -m
p '$datetimeoriginal' -d '%A' -m
p '${datetimeoriginal#}' -d '%A' -m
p '${gpslatitude;s/ deg/°/}' -m
p '${model;tr/ /_/;s/__+/_/g}'
p '${keywords;NoDups}' -sep , -m
p '${keywords;NoDups(1)}' -m
p '${keywords;$_=join("|",sort split(/, /))}' -m
p '${comment;$_="none" unless $_}' -m
p '${comment;$_="none" unless $_}'
p '${lensid;my @a=split;$_=$a[0]}' -m
p '${datetimeoriginal;$_=$self->GetValue("Make","ValueConv")}' -m
p '${datetimeoriginal;$_=$$self{Make}}' -m
p '${make;$_ .= " ".$self->GetValue("Model")}' -m
p '${make;tr/a-zA-Z//dc;$_=length}' -m
p '${make;$_=sprintf("%-20s|", $_)}${model;$_=sprintf("%20s|", $_)}'
p '${make;$_=ucfirst lc}' -m
p '${exposuretime;$_ = eval}' -m
p '${exposuretime#;$_ = $_ < 1 ? "fast" : "slow"}' -m
p '${fnumber;$_="f/$_"} ${iso;$_ = "ISO$_"}' -m
p '${gpslatitude#} ${gpslongitude#;$_=sprintf("%.3f",$_)}' -c %.6f -m
p '${gpslatitude#;$_ = Image::ExifTool::GPS::ToDMS($self, $_, 1, "N")}' -m
p '$filename;$make' -m
p '${filename;}'
p '${filename;$_="${make}"}'
p '${filename;$_ = "$$self{Model} ${\(1+1)} @{[2*3]}"}' -m
p '${filename;$_=(/(\d+)/)[0]}' -m
p '${filename;m/^(.)(.)/;$_=$2.$1}'
p '${filename;$_=reverse}'
p '${filename;$_=join ",", map { ord } split //}'
p '${filename;$_=join ",", unpack("C*",$_)}'
p '$$ ${filename} $${filename} $$filename'
p '${exif:all;tr/a-z/_/}' -m
p '${exif:datetimeoriginal} ${ifd0:model} ${exififd:iso#}' -m
p '${file:filename} ${system:filename;s/^/x/} ${file1:filename}' -m
p '${nosuch;$_="x"} ${nosuch-tag}' -m
p '${nosuch}'
p '${make;$_ = 5 +}'
p '${make;die "oops\n"}'
p '${make;warn "oops\n"}'
p '${make;foo()}'
p '${make;$_ = $nope}'
p '${make;$_ = undef}'
p '${make;$_ = undef}' -f
p '${make;@$_}'
p '${make;s/a/{/;$_ .= "}"}'
p '${make;s/(\w)/$1-/g if /{?/}'
p '${make' 
p '${make;'
p '$make:$model $make-$model $make_$model ${make}_$model' -m
p '#[IF] $gpslatitude' 
p '$directory/$basename.$filetypeextension' -m
p '${rdf:about} ${warning} ${error}' -m
p '${make;$_ = Get16u(\"AB", 0)}' -m
p '${model;$_=substr($_,0,5)}...${model;$_=substr($_,-3)}' -m
p '${filename;$_ = $advFmtSelf ? ref $advFmtSelf : "no"}'
p '${filename;$_ = join "|", __PACKAGE__, wantarray ? 1 : 0}'

### p-files
cat > a.fmt <<'END'
#[HEAD]<head>
#[HEAD]$filename
#[SECT]== $directory;s/.*\///
#[ENDS]-- end of section
#[BODY]$filename: ${make;$_=lc} \
#[BODY]$model
#[IF]  $gpslatitude $gpslongitude
#[IF]${comment;s/\n.*//s}
[$filename]${imagesize;s/x/ by /}
#
# a comment
#[TAIL]Total: ${filename}
END
exiftool -m -p a.fmt $IMAGES/Canon.jpg $IMAGES/GPS.jpg $IMAGES/ExifTool.jpg; echo $?
exiftool -p a.fmt $IMAGES/Canon.jpg $IMAGES/PNG.png; echo $?
exiftool -p '#[BODY]$filename' -p '#[TAIL]$filename;' $IMAGES/PNG.png $IMAGES/Canon.jpg
exiftool -p- '$filename,' $IMAGES/PNG.png $IMAGES/Canon.jpg; echo

### user-param
exiftool -userparam foo=Canon -if '$make eq $foo' -filename $IMAGES/Canon.jpg $IMAGES/Nikon.jpg; echo $?
exiftool -userparam foo=bar -userparam lens -p '$foo|${foo;$_=uc}|$lens|${filename;$_=$self->Options(UserParam => "foo")}' $IMAGES/Canon.jpg
exiftool -api userparam=x=5 -api userparam='y=a b' -p '$x $y ${x;$_*=2} ${userparam:x} ${UserParam:all}' $IMAGES/Canon.jpg; echo $?
exiftool -userparam foo=1 -userparam foo= -p '$foo.' $IMAGES/Canon.jpg; echo $?
exiftool -userparam foo=1 -userparam foo^= -p '$foo.' $IMAGES/Canon.jpg; echo $?
exiftool -userparam Foo=1 -s -foo -userparam:all -a -G1 $IMAGES/Canon.jpg; echo $?
cp $IMAGES/Writer.jpg a.jpg; exiftool -userparam who=me '-artist<by $who' '-copyright<$who' '-comment<who' a.jpg; exiftool -artist -copyright -comment a.jpg
exiftool -userparam 'n!=5' -p '$n' $IMAGES/Canon.jpg; echo $?
exiftool -userparam 'a.b=5' -userparam '=6' -userparam '9x=7' -p '$a $b' -m $IMAGES/Canon.jpg; echo $?

### write-expressions
cp $IMAGES/Canon.jpg a.jpg; cp $IMAGES/IPTC.jpg b.jpg
exiftool '-comment<${filename;s/\..*//}' '-artist<$make ${model;s/ .*//}' '-xmp:title<${createdate#;DateFmt("%Y")}' a.jpg b.jpg; echo $?
exiftool -s -comment -artist -title a.jpg b.jpg
exiftool '-keywords+<${filename;$_ = uc}' '-subject<${keywords@;$_ .= "!"}' -sep '|' b.jpg; echo $?
exiftool -s -sep '|' -keywords -subject b.jpg
exiftool '-comment<${make' a.jpg; echo $?
exiftool '-comment<${make;$_=5 +}' a.jpg; echo $?
exiftool '-comment<${nosuch}' '-artist<$nosuch' a.jpg; echo $?
exiftool -m '-comment<a $nosuch b' '-artist<$nosuch' a.jpg; echo $?
exiftool -s -comment -artist a.jpg
exiftool '-exif:imagedescription<${make;$_ = $self->Decode($_, "Latin", undef, "UTF8")}' '-datetimeoriginal<${createdate;ShiftTime("1")}' a.jpg; echo $?
exiftool -s -imagedescription -datetimeoriginal a.jpg
exiftool '-filename<${createdate;DateFmt("%Y%m%d")}%-c.%e' a.jpg b.jpg -m; echo $?; ls
exiftool '-testname<${model;tr/ /_/}_${filename;s/.*?(\w)\./$1./}' *.jpg; echo $?
exiftool -if '$make' '-usercomment<$make was $model' -execute -if 'not $make' '-usercomment<none' -common_args *.jpg; exiftool -usercomment *.jpg
exiftool -tagsfromfile $IMAGES/Nikon.jpg '-artist<${model;$_ .= " ($$self{FILENAME})" if 0}' '-software<$filename' -artist2=x *.jpg; echo $?; exiftool -s -artist -software *.jpg

### many-expressions
exiftool -p '${datetimeoriginal;
  # with a comment
  my %mon = (12 => "Dec", "01" => "Jan");
  my ($y, $m, $d) = /^(\d+):(\d+):(\d+)/ or $_ = "none", return;
  $_ = join "-", $d, $mon{$m} || "?$m", $y;
}' -m $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/PNG.png
exiftool -p '${exif:all@;$_ = "[$_]" if $_ && /^\d+$/}' -m $IMAGES/Canon.jpg
exiftool -p '$basename ${filename;my @w = /([A-Z][a-z]*)/g; $_ = "@w[0..$#w] ".@w." $#w"}' $IMAGES/*.jpg
exiftool -api 'filter=$_ = uc if defined' -s -make -model -iso $IMAGES/Canon.jpg
exiftool -api 'filter=s/(\d)/<$1>/g' -s -make -imagesize -createdate $IMAGES/Canon.jpg
exiftool -api 'filter=$_ = $tag . ":" . $_' -s -make $IMAGES/Canon.jpg; exiftool -api 'filter=s/(/' -make -model $IMAGES/Canon.jpg

### functions-of-modules
# (each command is another process, as it matters what has been loaded before)
t() { echo "== $1"; exiftool -s3 -p '${make;'"$1"'}' $IMAGES/Canon.jpg; }
t '$_=POSIX::floor(2.5)'
t '$_=POSIX::floor 2.5'
t 'use POSIX; $_=floor 2.5'
t 'use POSIX qw(floor); $_=floor(2.5)'
t 'require POSIX; $_=POSIX::ceil(2.5)'
t '$_=Time::Local::timegm(0,0,0,1,0,100)'
t 'require Time::Local; $_=Time::Local::timegm(0,0,0,1,0,100)'
t '$_=Digest::MD5::md5_hex("a")'
t '$_=MIME::Base64::encode_base64("a")'
t '$_=Data::Dumper::Dumper(1)'
t '$_=List::Util::max(1,2)'
t '$_=List::Util::max 1,2'
t '$_=Scalar::Util::reftype([])'
t '$_=File::Basename::basename("a/b")'
t '$_=defined &POSIX::floor ? 1 : 0'
t '$_=defined &List::Util::max ? 1 : 0'
t '$_=join ",", map { exists &$_ ? 1 : 0, defined &$_ ? 1 : 0 } qw(ShiftTime SetNewValue DaysInMonth IsInt NoDups)'
t '$_=DaysInMonth(1,2000)'
t '$_="2020:01:01"; ShiftTime()'
t '$_="2020:01:01 10:00:00"; ShiftTime "1"'
t '$_="2020:01:01 10:00:00"; ShiftTime undef'
t '$_="2020:01:01 10:00:00"; ShiftTime("")'
t 'ShiftTime(1,2,3,4,5)'
t '$_=NoDups()'
t '$_=NoDups "a a"'
t '$_=DateFmt "%Y"'
t '$_=IsInt "5"'
t '$_=Image::ExifTool::IsInt "5"'
t '$_=Image::ExifTool::GPS::ToDMS(5)'
t '$_=Image::ExifTool::Canon::CanonEv(5)'
t 'SetTags "a"=>1'
