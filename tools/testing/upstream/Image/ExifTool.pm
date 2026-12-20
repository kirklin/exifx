# SPDX-License-Identifier: GPL-3.0-or-later
#
# Replacement for the Perl module Image::ExifTool that runs exifx. With this in the search
# path, the unmodified test scripts of ExifTool test exifx (see `cargo xtask upstream`).
#
# All calls of methods and functions are forwarded to a server process, the command in the
# environment variable EXIFX_SERVER (`testtools serve`, see serve.rs), over a pair of
# pipes. Other modules, such as Image::ExifTool::Canon, are replaced as well.
#
# A message is its length (4 bytes, big-endian) followed by one value:
#
#   u            undef
#   s N BYTES    string (N: 4 bytes)
#   & VALUE      reference to a scalar
#   [ N VALUE... list
#   { N (LENGTH KEY VALUE)...     hash
#   O N          ExifTool object number N
#   P W POS N NAME                file that is open for reading: true if it can be written too (1
#                byte), position (8 bytes), and name
#   F N BYTES    contents of a file that is open for reading, if its name isn't known
#   W N          file that is open for writing: number N (1 is standard output)
#
# Requests are lists: name of the function, true if a list is wanted, and the arguments.
# The answer is a list of
#
#   0) error message if the call died
#   1) list of the returned values
#   2) list of arguments that have changed: index, new value, index, new value...
#   3) list of output: number of file, data, number of file, data...
#   4) list of warnings

package Image::ExifTool;

use strict;
use warnings;
require Exporter;
use Fcntl ();
use IPC::Open2 ();

our ($VERSION, $RELEASE, $configFile, %UserDefined, @langs, $AUTOLOAD);
our @ISA = qw(Exporter);
our @EXPORT_OK = qw(ImageInfo);
our %EXPORT_TAGS = (Public => [ 'ImageInfo' ]);

my ($from, $to, $pid);  # the server
my %files;              # files that are open for writing, by number
my $config = '';        # user-defined tags that have been sent

#------------------------------------------------------------------------------
# messages

sub _encode {
    my $v = shift;
    return 'u' unless defined $v;
    my $type = ref $v;
    unless ($type) {
        # (a file handle can also be given without a reference)
        return _encode_file(\$v) if ref(\$v) eq 'GLOB';
        utf8::encode($v) if utf8::is_utf8($v) and not utf8::downgrade($v, 1);
        return 's' . pack('N/a*', $v);
    }
    return 'O' . pack('N', $$v{ID}) if UNIVERSAL::isa($v, 'Image::ExifTool');
    return _encode_file($v) if $type eq 'GLOB' or UNIVERSAL::isa($v, 'GLOB');
    return '&' . _encode($$v) if $type eq 'SCALAR' or $type eq 'REF';
    return '[' . pack('N', scalar @$v) . join('', map _encode($_), @$v) if $type eq 'ARRAY';
    return '{' . pack('N', scalar keys %$v) . join('', map { pack('N/a*', $_) . _encode($$v{$_}) } sort keys %$v)
        if $type eq 'HASH';
    die "exifx: can't send a value of type $type\n";
}

sub _encode_file {
    my $fh = shift;
    no strict 'refs';
    my $access = (fcntl($fh, Fcntl::F_GETFL(), 0) || 0) & Fcntl::O_ACCMODE();
    my $pos = tell $fh;
    if ($access != Fcntl::O_WRONLY()) {
        my $name = _file_name($fh);
        return 'P' . pack('CQ>N/a*', $access == Fcntl::O_RDWR(), $pos, $name) if defined $name;
    }
    if ($access == Fcntl::O_RDONLY()) {
        local $/;
        my $data = <$fh>;
        seek $fh, $pos, 0;
        return 'F' . pack('N/a*', defined $data ? $data : '');
    }
    my $n = fileno $fh;
    $files{$n} = $fh;
    return 'W' . pack('N', $n);
}

# Get the name of an open file, or undef if there is no way to find it
sub _file_name {
    my $fh = shift;
    my $name;
    if ($^O eq 'darwin') {
        $name = "\0" x 1024;
        fcntl($fh, 50, $name) or return undef;  # F_GETPATH
        $name =~ s/\0.*//s;
    } else {
        $name = readlink '/proc/self/fd/' . fileno $fh;
        return undef unless defined $name;
    }
    # (it may have been renamed or replaced)
    my ($dev, $inode) = stat $name or return undef;
    my @open = stat $fh;
    return $dev == $open[0] && $inode == $open[1] ? $name : undef;
}

sub _decode {
    my $s = shift;      # reference to data; the position is that of the last match
    $$s =~ /\G(.)/gcs or die "exifx: incomplete message\n";
    my $type = $1;
    return undef if $type eq 'u';
    if ($type eq '&') { my $v = _decode($s); return \$v }
    my $n = _number($s);
    return _bytes($s, $n) if $type eq 's';
    return [ map _decode($s), 1..$n ] if $type eq '[';
    die "exifx: unknown type $type\n" unless $type eq '{';
    my %h;
    for (1..$n) { my $k = _bytes($s, _number($s)); $h{$k} = _decode($s) }
    return \%h;
}

sub _number { return unpack 'N', _bytes($_[0], 4) }

sub _bytes {
    my ($s, $n) = @_;
    my $pos = pos($$s) || 0;
    die "exifx: incomplete message\n" if $pos + $n > length $$s;
    pos($$s) = $pos + $n;
    return substr $$s, $pos, $n;
}

# Send a request and get the answer
sub _request {
    unless ($pid) {
        my $command = $ENV{EXIFX_SERVER} or die "The environment variable EXIFX_SERVER isn't set\n";
        $pid = IPC::Open2::open2($from, $to, $command, 'serve');
        binmode $_ foreach $from, $to;
    }
    my $msg = _encode([ @_ ]);
    local ($\, $,);
    {
        my $old = select $to; $| = 1; select $old;
    }
    local $SIG{PIPE} = 'IGNORE';
    print $to pack('N/a*', $msg);
    my $data = _read(unpack('N', _read(4, $_[0])), $_[0]);
    return @{_decode(\$data)};
}

# Read a number of bytes from the server
sub _read {
    my ($n, $name) = @_;
    my $data = '';
    while (length $data < $n) {
        read $from, $data, $n - length $data, length $data or die "exifx has crashed in $name\n";
    }
    return $data;
}

#------------------------------------------------------------------------------
# calls

# Call a function of exifx
# Inputs: 0) full name, 1-N) arguments
sub _call {
    my $name = shift;
    _send_config();
    my ($died, $results, $changed, $output, $warnings) = _request($name, wantarray ? 1 : 0, @_);
    while (@$changed) {
        my ($i, $v) = splice @$changed, 0, 2;
        if    (ref $_[$i] eq 'ARRAY') { @{$_[$i]} = @$v }
        elsif (ref $_[$i] eq 'HASH')  { %{$_[$i]} = %$v }
        elsif (ref $_[$i]) {
            # (it may be a constant)
            my $old = ${$_[$i]};
            ${$_[$i]} = $v unless defined $old and defined $v and not ref $v and $old eq $v;
        }
    }
    while (@$output) {
        my ($n, $data) = splice @$output, 0, 2;
        my $fh = $files{$n} || \*STDOUT;
        local ($\, $,);
        print $fh $data;
    }
    warn $_ foreach @$warnings;
    die $died if defined $died;
    return wantarray ? @$results : $$results[-1];
}

sub AUTOLOAD {
    my $name = $AUTOLOAD;
    return if $name =~ /::DESTROY$/ or not defined &_call;
    return _call($name, @_);
}

sub new {
    my $class = shift;
    return bless { ID => _call('Image::ExifTool::new', @_) }, $class;
}

sub DESTROY {
    my $self = shift;
    return if ${^GLOBAL_PHASE} eq 'DESTRUCT';
    local $@;
    eval { _call('Image::ExifTool::DESTROY', $self) };
}

# Some scripts use options that are deprecated, and that exifx doesn't have. They get their current names.
my %newOption = (
    IPTCCharset  => sub { return CharsetIPTC => $_[0] },
    ListSep      => sub { return ListJoin => $_[0] },
    XMPShorthand => sub { return Compact => $_[0] ? 'Shorthand' : 'None' },
);
sub Options {
    my ($self, @args) = @_;
    for (my $i = 0; $i + 1 < @args; $i += 2) {
        my $new = $newOption{$args[$i]} or next;
        @args[$i, $i + 1] = $new->($args[$i + 1]);
    }
    return _call('Image::ExifTool::Options', $self, @args);
}

# In scalar context, an error is printed as a warning
sub SetNewValue {
    my ($num, $err) = _call('Image::ExifTool::SetNewValue', @_);
    return @_ > 1 ? ($num, $err) : $num if wantarray;
    warn "$err\n" if defined $err and length $err;
    return $num;
}

#------------------------------------------------------------------------------
# variables

# Send user-defined tags as the text of a configuration file. The scripts may change them at
# any time before a table is used.
sub _send_config {
    my @names;
    {
        no strict 'refs';
        push @names, '%Image::ExifTool::UserDefined' if %UserDefined;
        foreach my $name (sort keys %Image::ExifTool::UserDefined::) {
            push @names, "\%Image::ExifTool::UserDefined::$name" if %{"Image::ExifTool::UserDefined::$name"};
        }
        return unless @names;
        require Data::Dumper;
        my $text = '';
        foreach my $name (@names) {
            my $d = Data::Dumper->new([ \%{substr $name, 1} ], [ 'd' ])->Terse(1)->Sortkeys(1)->Useqq(1)->Deparse(1)->Dump;
            $d =~ s/^\{/(/;
            $d =~ s/\}\s*$/)/;
            $text .= "$name = $d;\n";
        }
        $text .= "1;\n";
        return if $text eq $config;
        $config = $text;
    }
    my ($died) = _request('config', 0, $config);
    die $died if defined $died;
}

# Definitions of tags are only read by the scripts, so they are fetched when they are needed
sub TIEHASH { my ($class, $table) = @_; return bless { Table => $table }, $class }
sub FETCH { my ($self, $id) = @_; return _call('definition', $$self{Table}, $id) }

# These functions keep their state in the module. exifx has unit tests with the same data instead.
sub Image::ExifTool::PDF::DecryptInit { return 'DecryptInit is only tested by a unit test' }

# Replace all other modules
unshift @INC, sub {
    my (undef, $file) = @_;
    $file =~ m{^Image/ExifTool/(\w+)\.p[ml]$} or return;
    my $module = "Image::ExifTool::$1";
    my ($died) = _request('require', 0, $module);
    die $died if defined $died;
    my $code = "package $module; our \$AUTOLOAD; our %Composite; tie %Composite, 'Image::ExifTool', '${module}::Composite';\n" .
        "sub AUTOLOAD { return Image::ExifTool::_call(\$AUTOLOAD, \@_) } sub DESTROY { }\n1;\n";
    open my $fh, '<', \$code or die;
    return $fh;
};

{
    my ($died, $vars) = _request('variables', 1);
    die $died if defined $died;
    ($VERSION, $RELEASE) = splice @$vars, 0, 2;
    @langs = @$vars;
}

END {
    local $?;   # (this is the exit status of the script)
    close $to if $to;
    waitpid $pid, 0 if $pid;
}

1;
