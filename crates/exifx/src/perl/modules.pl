# SPDX-License-Identifier: GPL-3.0-or-later
#
# Functions of the modules that come with Perl, for the code in configuration files. Those that are used
# more often are written in Rust: see modules.rs. The format is described in library.pl.

package POSIX;

sub EXIT_FAILURE() { 1 }
sub EXIT_SUCCESS() { 0 }
sub EOF() { -1 }
sub NULL() { 0 }
sub BUFSIZ() { 1024 }
sub RAND_MAX() { 2147483647 }
sub CHAR_BIT() { 8 }
sub CHAR_MAX() { 127 }
sub CHAR_MIN() { -128 }
sub SCHAR_MAX() { 127 }
sub SCHAR_MIN() { -128 }
sub UCHAR_MAX() { 255 }
sub SHRT_MAX() { 32767 }
sub SHRT_MIN() { -32768 }
sub USHRT_MAX() { 65535 }
sub ULONG_MAX() { 18446744073709551615 }
sub SSIZE_MAX() { 9223372036854775807 }
sub PATH_MAX() { 1024 }
sub NAME_MAX() { 255 }
sub DBL_DIG() { 15 }
sub DBL_MANT_DIG() { 53 }
sub DBL_MAX_EXP() { 1024 }
sub DBL_MIN_EXP() { -1021 }
sub DBL_MAX_10_EXP() { 308 }
sub DBL_MIN_10_EXP() { -307 }
sub FLT_DIG() { 6 }
sub FLT_MANT_DIG() { 24 }
sub FLT_MAX_EXP() { 128 }
sub FLT_MIN_EXP() { -125 }
sub FLT_RADIX() { 2 }
sub HUGE_VAL() { 9**9**9 }
sub INFINITY() { 9**9**9 }
sub NAN() { -sin(9**9**9) }
sub M_PI() { 4 * CORE::atan2(1, 1) }
sub M_PI_2() { 2 * CORE::atan2(1, 1) }
sub M_PI_4() { CORE::atan2(1, 1) }
sub M_1_PI() { 0.318309886183790671537767526745 }
sub M_2_PI() { 0.636619772367581343075535053490 }
sub M_E() { 2.71828182845904523536028747135 }
sub M_LN2() { 0.693147180559945309417232121458 }
sub M_LN10() { 2.30258509299404568401799145468 }
sub M_LOG2E() { 1.44269504088896340735992468100 }
sub M_LOG10E() { 0.434294481903251827651128918917 }
sub M_SQRT2() { 1.41421356237309504880168872421 }
sub M_SQRT1_2() { 0.707106781186547524400844362105 }
sub SEEK_SET() { 0 }
sub SEEK_CUR() { 1 }
sub SEEK_END() { 2 }
sub STDIN_FILENO() { 0 }
sub STDOUT_FILENO() { 1 }
sub STDERR_FILENO() { 2 }
sub F_OK() { 0 }
sub R_OK() { 4 }
sub W_OK() { 2 }
sub X_OK() { 1 }
sub LC_COLLATE() { 1 }
sub LC_MONETARY() { 3 }
sub LC_MESSAGES() { 6 }
sub WNOHANG() { 1 }
sub WUNTRACED() { 2 }
sub CLK_TCK() { 100 }
sub CLOCKS_PER_SEC() { 1000000 }

sub WIFEXITED { ($_[0] & 0x7f) == 0 ? 1 : '' }
sub WEXITSTATUS { ($_[0] >> 8) & 0xff }
sub WIFSIGNALED { ($_[0] & 0x7f) != 0 && ($_[0] & 0x7f) != 0x7f ? 1 : '' }
sub WTERMSIG { $_[0] & 0x7f }
sub WIFSTOPPED { ($_[0] & 0x7f) == 0x7f ? 1 : '' }
sub WSTOPSIG { ($_[0] >> 8) & 0xff }

sub S_ISREG { ($_[0] & 0170000) == 0100000 ? 1 : '' }
sub S_ISDIR { ($_[0] & 0170000) == 0040000 ? 1 : '' }
sub S_ISCHR { ($_[0] & 0170000) == 0020000 ? 1 : '' }
sub S_ISBLK { ($_[0] & 0170000) == 0060000 ? 1 : '' }
sub S_ISFIFO { ($_[0] & 0170000) == 0010000 ? 1 : '' }

sub getpid { $$ }
sub getppid { CORE::getppid() }
sub getuid { $< }
sub geteuid { $> }
sub getgid { (split ' ', $()[0] }
sub getegid { (split ' ', $))[0] }
sub getgroups { my @list = split ' ', $(; shift @list; @list }
sub getenv { $ENV{$_[0]} }
sub strerror { local $! = @_ ? $_[0] : $_; "$!" }
sub errno { $! + 0 }
sub perror { print STDERR @_ ? "@_: " : '', $!, "\n" }
sub strstr { my $i = CORE::index($_[0], $_[1]); $i }
sub strcoll { $_[0] cmp $_[1] }
sub fabs { CORE::abs($_[0]) }
sub hypot { CORE::sqrt($_[0] ** 2 + $_[1] ** 2) }
sub exp2 { 2 ** $_[0] }
sub asinh { CORE::log($_[0] + CORE::sqrt($_[0] ** 2 + 1)) }
sub acosh { CORE::log($_[0] + CORE::sqrt($_[0] ** 2 - 1)) }
sub atanh { CORE::log((1 + $_[0]) / (1 - $_[0])) / 2 }
sub isnan { $_[0] != $_[0] ? 1 : 0 }
sub isinf { CORE::abs($_[0]) == 9**9**9 ? 1 : 0 }
sub isfinite { $_[0] == $_[0] && CORE::abs($_[0]) != 9**9**9 ? 1 : 0 }
sub signbit { CORE::unpack('B', CORE::pack('d>', $_[0])) }
sub fdim { $_[0] > $_[1] ? $_[0] - $_[1] : 0 }
sub fma { $_[0] * $_[1] + $_[2] }
sub nearbyint { rint($_[0]) }
sub lrint { rint($_[0]) }
sub ldexp { $_[0] * 2 ** $_[1] }
sub clock { CORE::int((CORE::times())[0] * 1000000) }
sub ttyname { undef }
sub ctermid { '/dev/tty' }
sub localeconv { { decimal_point => '.' } }
sub access { my ($f, $m) = @_; (-e $f and (!($m & 4) or -r $f) and (!($m & 2) or -w $f) and (!($m & 1) or -x $f)) ? '0 but true' : undef }
sub _exit { exit $_[0] }
sub dup2 { $_[1] == 0 ? '0 but true' : $_[1] }

sub frexp
{
    my $val = shift;
    return ($val, 0) if $val == 0 or isinf($val) or isnan($val);
    my $exp = 0;
    my $abs = CORE::abs($val);
    ($abs /= 2, ++$exp) while $abs >= 1;
    ($abs *= 2, --$exp) while $abs < 0.5;
    return ($val < 0 ? -$abs : $abs, $exp);
}

sub modf
{
    my $int = CORE::int($_[0]);
    return ($_[0] - $int, $int);
}

sub uname
{
    require Sys::Hostname;
    my %name = (darwin => 'Darwin', linux => 'Linux', MSWin32 => 'Windows NT', freebsd => 'FreeBSD');
    my @part = map { my $v = $^O eq 'MSWin32' ? '' : `uname -$_ 2>/dev/null`; chomp $v; $v } qw(s n r v m);
    return ($part[0] || $name{$^O} || $^O, $part[1] || Sys::Hostname::hostname(), @part[2 .. 4]);
}

package Fcntl;

sub S_ISREG { ($_[0] & 0170000) == 0100000 ? 1 : '' }
sub S_ISDIR { ($_[0] & 0170000) == 0040000 ? 1 : '' }
sub S_ISLNK { ($_[0] & 0170000) == 0120000 ? 1 : '' }
sub S_ISSOCK { ($_[0] & 0170000) == 0140000 ? 1 : '' }
sub S_ISBLK { ($_[0] & 0170000) == 0060000 ? 1 : '' }
sub S_ISCHR { ($_[0] & 0170000) == 0020000 ? 1 : '' }
sub S_ISFIFO { ($_[0] & 0170000) == 0010000 ? 1 : '' }
sub S_IMODE { $_[0] & 07777 }
sub S_IFMT { @_ ? $_[0] & 0170000 : 0170000 }

package List::Util;

sub sample
{
    my $n = shift;
    my @list = List::Util::shuffle(@_);
    return @list > $n ? @list[0 .. $n - 1] : @list;
}

package Scalar::Util;

sub isdual($) { '' }
sub isvstring($) { '' }
sub tainted($) { '' }

package Time::HiRes;

sub CLOCK_REALTIME() { 0 }
sub CLOCK_MONOTONIC() { 6 }
sub clock_gettime { Time::HiRes::time() }
sub clock { (CORE::times())[0] }
sub nanosleep { Time::HiRes::sleep($_[0] / 1e9) * 1e9 }
sub stat { CORE::stat(@_ ? $_[0] : $_) }
sub lstat { CORE::lstat(@_ ? $_[0] : $_) }
sub utime { CORE::utime($_[0], $_[1], @_[2 .. $#_]) }

package File::Basename;

sub fileparse_set_fstype { 'Unix' }

package Cwd;

sub fastcwd { Cwd::cwd() }
sub fastgetcwd { Cwd::cwd() }
sub fast_abs_path { Cwd::abs_path(@_) }
sub fast_realpath { Cwd::abs_path(@_) }
sub chdir { CORE::chdir(@_ ? $_[0] : $ENV{HOME}) }

package File::Spec;

sub case_tolerant { 0 }
sub join { shift->catfile(@_) }
sub path { map { $_ eq '' ? '.' : $_ } split /:/, $ENV{PATH}, -1 }
sub no_upwards { shift; grep { !/^\.{1,2}\z/s } @_ }

sub catpath
{
    my ($self, $volume, $dir, $file) = @_;
    $dir .= '/' if $dir ne '' and $file ne '' and substr($dir, -1) ne '/' and substr($file, 0, 1) ne '/';
    return $dir . $file;
}

sub abs2rel
{
    my ($self, $path, $base) = @_;
    $base = Cwd::cwd() unless defined $base and length $base;
    ($path, $base) = map { $self->canonpath($self->rel2abs($_)) } $path, $base;
    my @path = grep { length } split m{/}, $path;
    my @base = grep { length } split m{/}, $base;
    while (@path and @base and $path[0] eq $base[0]) {
        shift @path;
        shift @base;
    }
    my $rel = CORE::join('/', ('..') x @base, @path);
    return length $rel ? $rel : '.';
}

package File::Spec::Functions;

sub case_tolerant { 0 }
sub path { File::Spec->path }
sub no_upwards { File::Spec->no_upwards(@_) }
sub catpath { File::Spec->catpath(@_) }
sub abs2rel { File::Spec->abs2rel(@_) }

package Encode;

sub FB_DEFAULT() { 0 }
sub FB_CROAK() { 1 }
sub FB_QUIET() { 4 }
sub FB_WARN() { 6 }
sub FB_PERLQQ() { 0x100 }
sub FB_HTMLCREF() { 0x200 }
sub FB_XMLCREF() { 0x400 }
sub LEAVE_SRC() { 8 }
sub str2bytes { encode(@_) }
sub bytes2str { decode(@_) }
sub encodings { ('ascii', 'ascii-ctrl', 'iso-8859-1', 'null', 'utf-8-strict', 'utf8') }

sub resolve_alias
{
    my $name = lc shift;
    return 'utf-8-strict' if $name eq 'utf-8';
    return 'utf8' if $name eq 'utf8';
    return 'iso-8859-1' if $name =~ /^(latin-?1|iso[-_ ]?8859-1)$/;
    return $name if $name =~ /^(ascii|cp\d+|iso-8859-\d+|utf-?(16|32)(le|be)?|mac\w+|shiftjis|euc-\w+|gb\w+|big5\w*)$/;
    return '';
}

sub find_encoding
{
    my $name = Encode::resolve_alias($_[0]);
    return length $name ? bless({ Name => $name }, 'Encode::XS') : undef;
}

package Encode::XS;

sub name { $_[0]{Name} }
sub mime_name { uc $_[0]{Name} }
sub encode { Encode::encode($_[0]{Name}, $_[1]) }
sub decode { Encode::decode($_[0]{Name}, $_[1]) }

package MIME::Base64;

sub encoded_base64_length { length MIME::Base64::encode_base64($_[0], defined $_[1] ? $_[1] : "\n") }
sub decoded_base64_length { length MIME::Base64::decode_base64($_[0]) }

sub encode_base64url
{
    my $text = MIME::Base64::encode_base64($_[0], '');
    $text =~ s/=+\z//;
    $text =~ tr{+/}{-_};
    return $text;
}

sub decode_base64url
{
    my $text = shift;
    $text =~ tr{-_}{+/};
    $text .= '=' while length($text) % 4;
    return MIME::Base64::decode_base64($text);
}

package MIME::QuotedPrint;

sub decode_qp
{
    my $text = shift;
    $text =~ s/[ \t]+(\r?\n|\z)/$1/g;
    $text =~ s/=\r?\n//g;
    $text =~ s/=([\da-fA-F]{2})/chr hex $1/ge;
    return $text;
}

sub encode_qp
{
    my ($text, $eol) = @_;
    $eol = "\n" unless defined $eol;
    $text =~ s/([^ \t\n!"#\$%&'()*+,\-.\/0-9:;<>?\@A-Z[\\\]^_`a-z{|}~])/sprintf '=%02X', ord $1/ge;
    $text =~ s/([ \t]+)$/join '', map { sprintf '=%02X', ord $_ } split '', $1/gme;
    return $text if $eol eq '';
    my $out = '';
    foreach my $line (split /^/, $text) {
        my $end = $line =~ s/\n\z// ? $eol : '';
while (length $line > 76) {
            my $part = substr($line, 0, 75);
            $part =~ s/=[\dA-F]?\z//;
            $out .= "$part=$eol";
            substr($line, 0, length $part) = '';
        }
        $out .= $line . $end;
    }
    $out .= "=$eol" if length $out and $text !~ /\n\z/;
    return $out;
}

package Digest::SHA;

sub sha1_hex { unpack 'H*', Digest::SHA::sha1(@_) }
sub sha224_hex { unpack 'H*', Digest::SHA::sha224(@_) }
sub sha384_hex { unpack 'H*', Digest::SHA::sha384(@_) }
sub sha1_base64 { Digest::SHA::Base64(Digest::SHA::sha1(@_)) }
sub sha224_base64 { Digest::SHA::Base64(Digest::SHA::sha224(@_)) }
sub sha256_base64 { Digest::SHA::Base64(Digest::SHA::sha256(@_)) }
sub sha384_base64 { Digest::SHA::Base64(Digest::SHA::sha384(@_)) }
sub sha512_base64 { Digest::SHA::Base64(Digest::SHA::sha512(@_)) }
sub hmac_sha1 { Digest::SHA::Hmac(\&Digest::SHA::sha1, 64, @_) }
sub hmac_sha256 { Digest::SHA::Hmac(\&Digest::SHA::sha256, 64, @_) }
sub hmac_sha512 { Digest::SHA::Hmac(\&Digest::SHA::sha512, 128, @_) }
sub hmac_sha1_hex { unpack 'H*', Digest::SHA::hmac_sha1(@_) }
sub hmac_sha256_hex { unpack 'H*', Digest::SHA::hmac_sha256(@_) }
sub hmac_sha512_hex { unpack 'H*', Digest::SHA::hmac_sha512(@_) }
sub new { my ($class, $type) = @_; ($type = defined $type ? $type : 1) =~ s/^sha-?//i; bless { type => $type, data => '' }, ref $class || $class }
sub add { my $self = shift; $$self{data} .= join '', @_; $self }
sub algorithm { $_[0]{type} }
sub hashsize { $_[0]{type} == 1 ? 160 : $_[0]{type} }
sub reset { $_[0]{data} = ''; $_[0] }
sub clone { my $self = shift; bless { %$self }, ref $self }
sub hexdigest { unpack 'H*', $_[0]->digest }
sub b64digest { Digest::SHA::Base64($_[0]->digest) }

# (not a function of the module)
sub Base64
{
    require MIME::Base64;
    my $text = MIME::Base64::encode_base64($_[0], '');
    $text =~ s/=+\z//;
    return $text;
}

# (not a function of the module)
sub Hmac
{
    my ($hash, $size, @data) = @_;
    my $key = pop @data;
    $key = '' unless defined $key;
    $key = &$hash($key) if length $key > $size;
    $key .= "\0" x ($size - length $key);
    return &$hash($key ^ ("\x5c" x $size), &$hash($key ^ ("\x36" x $size), @data));
}

sub digest
{
    my $self = shift;
    my $data = $$self{data};
    $$self{data} = '';
    no strict 'refs';
    return &{"Digest::SHA::sha$$self{type}"}($data);
}

sub addfile
{
    my ($self, $file) = @_;
    my $fh = $file;
    unless (ref $file or ref \$file eq 'GLOB') {
        undef $fh;
        open($fh, '<', $file) or do { require Carp; Carp::croak("$file: Open failed") };
        binmode $fh;
    }
    my $buff;
    $$self{data} .= $buff while read($fh, $buff, 65536);
    return $self;
}

package Digest::MD5;

sub new { my $class = shift; bless { data => '' }, ref $class || $class }
sub add { my $self = shift; $$self{data} .= join '', @_; $self }
sub reset { $_[0]{data} = ''; $_[0] }
sub clone { my $self = shift; bless { %$self }, ref $self }
sub digest { my $data = $_[0]{data}; $_[0]{data} = ''; Digest::MD5::md5($data) }
sub hexdigest { unpack 'H*', $_[0]->digest }
sub b64digest { my $data = $_[0]{data}; $_[0]{data} = ''; Digest::MD5::md5_base64($data) }

sub addfile
{
    my ($self, $fh) = @_;
    my $buff;
    $$self{data} .= $buff while read($fh, $buff, 65536);
    return $self;
}

package Symbol;

sub ungensym($) { undef }
sub qualify_to_ref($;$) { no strict 'refs'; \*{ Symbol::qualify($_[0], @_ > 1 ? $_[1] : caller) } }

sub qualify($;$)
{
    my ($name) = @_;
    if (!ref(\$name) or ref(\$name) eq 'GLOB' or ref $name) {
        return $name;
    }
    if ($name !~ /'|::/) {
        # (names of these variables are always in the package main)
        my $pkg = $name =~ /^(([^a-z])|(\^[a-z_]+)|ARGV|INC|ENV|SIG|ARGVOUT|STDIN|STDOUT|STDERR)\z/i && $name !~ /^[a-z]\z/i
            ? 'main' : @_ > 1 ? $_[1] : caller;
        $name = "${pkg}::$name";
    }
    return $name;
}

package Text::ParseWords;

sub quotewords
{
    my ($delim, $keep, @lines) = @_;
    my @all;
    foreach my $line (@lines) {
        my @words = Text::ParseWords::parse_line($delim, $keep, $line);
        return () unless @words or !length $line;
        push @all, @words;
    }
    return @all;
}

sub nested_quotewords
{
    my ($delim, $keep, @lines) = @_;
    return map { [ Text::ParseWords::quotewords($delim, $keep, $_) ] } @lines;
}

sub parse_line
{
    my ($delim, $keep, $line) = @_;
    my ($word, @pieces);
    return () unless length $line;
    pos($line) = 0;
    while (pos($line) < length $line) {
        if ($line =~ /\G(?:(")((?:[^\\"]|\\.)*)"|(')((?:[^\\']|\\.)*)')/gcs) {
            my ($quote, $text) = defined $1 ? ($1, $2) : ($3, $4);
            if ($keep) {
                $text = "$quote$text$quote";
            } elsif ($quote eq '"') {
                $text =~ s/\\(.)/$1/gs;
            }
            $word .= $text;
        } elsif ($line =~ /\G($delim)/gcs) {
            my $between = $1;
            push @pieces, defined $word ? $word : '';
            push @pieces, $between if $keep and $keep eq 'delimiters';
            undef $word;
        } elsif ($line =~ /\G(\\?)([^\\"']|(?<=\\).)/gcs) {
            $word .= $keep ? "$1$2" : $2;
        } else {
            return ();
        }
    }
    return (@pieces, $word);
}

package Math::Trig;

sub pi4() { 16 * CORE::atan2(1, 1) }
sub pip4() { CORE::atan2(1, 1) }
sub Inf() { 9**9**9 }
sub cosec { 1 / CORE::sin($_[0]) }
sub csc { 1 / CORE::sin($_[0]) }
sub cot { 1 / Math::Trig::tan($_[0]) }
sub cotan { 1 / Math::Trig::tan($_[0]) }
sub asec { Math::Trig::acos(1 / $_[0]) }
sub acsc { Math::Trig::asin(1 / $_[0]) }
sub acosec { Math::Trig::asin(1 / $_[0]) }
sub acot { Math::Trig::atan(1 / $_[0]) }
sub acotan { Math::Trig::atan(1 / $_[0]) }
sub sech { 1 / Math::Trig::cosh($_[0]) }
sub csch { 1 / Math::Trig::sinh($_[0]) }
sub cosech { 1 / Math::Trig::sinh($_[0]) }
sub coth { 1 / Math::Trig::tanh($_[0]) }
sub cotanh { 1 / Math::Trig::tanh($_[0]) }
sub asinh { CORE::log($_[0] + CORE::sqrt($_[0] ** 2 + 1)) }
sub acosh { CORE::log($_[0] + CORE::sqrt($_[0] ** 2 - 1)) }
sub atanh { CORE::log((1 + $_[0]) / (1 - $_[0])) / 2 }
sub asech { Math::Trig::acosh(1 / $_[0]) }
sub acsch { Math::Trig::asinh(1 / $_[0]) }
sub acosech { Math::Trig::asinh(1 / $_[0]) }
sub acoth { Math::Trig::atanh(1 / $_[0]) }
sub acotanh { Math::Trig::atanh(1 / $_[0]) }
sub asin_real { $_[0] >= 1 ? 2 * CORE::atan2(1, 1) : $_[0] <= -1 ? -2 * CORE::atan2(1, 1) : Math::Trig::asin($_[0]) }
sub acos_real { $_[0] >= 1 ? 0 : $_[0] <= -1 ? 4 * CORE::atan2(1, 1) : Math::Trig::acos($_[0]) }
sub deg2grad { Math::Trig::Wrap($_[0], 360, $_[1]) * 400 / 360 }
sub grad2deg { Math::Trig::Wrap($_[0], 400, $_[1]) * 360 / 400 }
sub rad2grad { my $full = 8 * CORE::atan2(1, 1); Math::Trig::Wrap($_[0], $full, $_[1]) * 400 / $full }
sub grad2rad { Math::Trig::Wrap($_[0], 400, $_[1]) * 8 * CORE::atan2(1, 1) / 400 }

# (not a function of the module)
sub Wrap
{
    my ($val, $full, $keep) = @_;
    return $val if $keep;
    return $val - $full * int($val / $full);
}

sub cartesian_to_spherical
{
    my ($x, $y, $z) = @_;
    my $rho = CORE::sqrt($x * $x + $y * $y + $z * $z);
    return ($rho, CORE::atan2($y, $x), $rho ? Math::Trig::acos_real($z / $rho) : 0);
}

sub spherical_to_cartesian
{
    my ($rho, $theta, $phi) = @_;
    return ($rho * cos($theta) * sin($phi), $rho * sin($theta) * sin($phi), $rho * cos($phi));
}

sub cartesian_to_cylindrical
{
    my ($x, $y, $z) = @_;
    return (CORE::sqrt($x * $x + $y * $y), CORE::atan2($y, $x), $z);
}

sub cylindrical_to_cartesian
{
    my ($rho, $theta, $z) = @_;
    return ($rho * cos($theta), $rho * sin($theta), $z);
}

sub great_circle_direction { Math::Trig::great_circle_bearing(@_) }

sub great_circle_bearing
{
    my ($theta0, $phi0, $theta1, $phi1) = @_;
    my $quarter = 2 * CORE::atan2(1, 1);
    my ($lat0, $lat1) = ($quarter - $phi0, $quarter - $phi1);
    my $direction = CORE::atan2(
        sin($theta0 - $theta1) * cos($lat1),
        cos($lat0) * sin($lat1) - sin($lat0) * cos($lat1) * cos($theta0 - $theta1),
    );
    my $full = 4 * $quarter;
    return $full - $direction if $direction > 0;
    return -$direction;
}

sub great_circle_midpoint
{
    my ($theta0, $phi0, $theta1, $phi1) = @_;
    return Math::Trig::great_circle_waypoint($theta0, $phi0, $theta1, $phi1, 0.5);
}

sub great_circle_waypoint
{
    my ($theta0, $phi0, $theta1, $phi1, $point) = @_;
    $point = 0.5 unless defined $point;
    my $d = Math::Trig::great_circle_distance($theta0, $phi0, $theta1, $phi1);
    my $quarter = 2 * CORE::atan2(1, 1);
    return undef if $d == 2 * $quarter;
    my $sd = sin($d);
    return ($theta0, $phi0) if $sd == 0;
    my ($a, $b) = (sin((1 - $point) * $d) / $sd, sin($point * $d) / $sd);
    my ($lat0, $lat1) = ($quarter - $phi0, $quarter - $phi1);
    my $x = $a * cos($lat0) * cos($theta0) + $b * cos($lat1) * cos($theta1);
    my $y = $a * cos($lat0) * sin($theta0) + $b * cos($lat1) * sin($theta1);
    my $z = $a * sin($lat0) + $b * sin($lat1);
    return (CORE::atan2($y, $x), Math::Trig::acos_real($z));
}

sub great_circle_destination
{
    my ($theta0, $phi0, $dir0, $dst) = @_;
    my $quarter = 2 * CORE::atan2(1, 1);
    my $lat0 = $quarter - $phi0;
    my $phi1 = Math::Trig::asin_real(sin($lat0) * cos($dst) + cos($lat0) * sin($dst) * cos($dir0));
    my $theta1 = $theta0 + CORE::atan2(sin($dir0) * sin($dst) * cos($lat0), cos($dst) - sin($lat0) * sin($phi1));
    my $dir1 = Math::Trig::great_circle_bearing($theta1, $phi1, $theta0, $phi0) + 2 * $quarter;
    $dir1 -= 4 * $quarter if $dir1 > 4 * $quarter;
    return ($theta1, $phi1, $dir1);
}

package Carp;

sub shortmess { my $text = join('', @_); my @c = caller(1); @c = caller(0) unless @c; "$text at $c[1] line $c[2].\n" }

sub longmess
{
    my $text = join('', @_);
    my @c = caller(0);
    my $out = "$text at $c[1] line $c[2].\n";
    for (my $i = 1; my @up = caller($i); ++$i) {
        $out .= "\t$up[3]" . ($up[4] ? '()' : '') . " called at $up[1] line $up[2]\n";
    }
    return $out;
}

package Data::Dumper;

# all settings with their values for a new object
sub _settings {
    no strict 'refs';
    map { lc $_ => ${"Data::Dumper::$_"} } qw(Indent Trailingcomma Purity Pad Varname Useqq Terse Freezer Toaster
        Deepcopy Quotekeys Bless Maxdepth Pair Useperl Sortkeys Deparse Sparseseen);
}
sub new {
    my ($class, $values, $names) = @_;
    Carp::croak('Usage:  PACKAGE->new(ARRAYREF, [ARRAYREF])') unless defined $values and ref $values eq 'ARRAY';
    my $self = bless { _settings(), todump => $values, names => $names || [] }, $class;
    return $self;
}
sub Dump {
    my $self = shift;
    $self = $self->new(@_) unless ref $self;
    my @text = _dump($self);
    return wantarray ? @text : join('', @text);
}
sub Dumpxs { goto &Dump }
sub Dumpperl { goto &Dump }
sub DumperX { Data::Dumper->new([@_])->Dump }

# get a setting, or change it and return the object
sub _option {
    my ($name, $self, @value) = @_;
    return $$self{$name} unless @value;
    $$self{$name} = $value[0];
    return $self;
}
sub Indent { _option(indent => @_) }
sub Trailingcomma { _option(trailingcomma => @_) }
sub Pair { _option(pair => @_) }
sub Pad { _option(pad => @_) }
sub Varname { _option(varname => @_) }
sub Purity { _option(purity => @_) }
sub Useqq { _option(useqq => @_) }
sub Terse { _option(terse => @_) }
sub Freezer { _option(freezer => @_) }
sub Toaster { _option(toaster => @_) }
sub Deepcopy { _option(deepcopy => @_) }
sub Quotekeys { _option(quotekeys => @_) }
sub Bless { _option(bless => @_) }
sub Maxdepth { _option(maxdepth => @_) }
sub Useperl { _option(useperl => @_) }
sub Sortkeys { _option(sortkeys => @_) }
sub Deparse { _option(deparse => @_) }
sub Values {
    my ($self, $values) = @_;
    return @{$$self{todump}} if @_ < 2;
    $$self{todump} = $values || [];
    return $self;
}
sub Names {
    my ($self, $names) = @_;
    return @{$$self{names}} if @_ < 2;
    $$self{names} = $names || [];
    return $self;
}
sub Reset { $_[0] }
sub Seen { $_[0] }
