# SPDX-License-Identifier: GPL-3.0-or-later
#
# Writes PDF files for tests: cross-reference tables and streams, object streams,
# incremental updates, and all kinds of encryption that ExifTool can read.
#
#   my $pdf = PdfFile->new(version => 1.5, encrypt => { V => 2, R => 3, bits => 128 });
#   my $info = $pdf->add('<< /Title ' . PdfFile::str('A title') . ' >>');
#   my $data = $pdf->finish("/Info $info 0 R");
#
# Strings must be made with str() or hexstr(), so that they can be encrypted.

package PdfFile;

use strict;
use warnings;
use Digest::MD5 qw(md5);
use Digest::SHA qw(sha256);

my $padding = "\x28\xBF\x4E\x5E\x4E\x75\x8A\x41\x64\x00\x4E\x56\xFF\xFA\x01\x08" .
              "\x2E\x2E\x00\xB6\xD0\x68\x3E\x80\x2F\x0C\xA9\xFE\x64\x53\x69\x7A";

# Start a file
# Options: version, nl => how lines end, before => data in front of the header,
#          id => document ID (undef for none), stream => 1 for cross-reference streams,
#          widths => sizes of the values in them, encrypt => see encryption()
sub new {
    my ($class, %opt) = @_;
    my $self = bless { version => '1.4', nl => "\n", before => '', id => 'ABCDEFGHIJKLMNOP', next => 1, %opt }, $class;
    my $nl = $$self{nl};
    $$self{out} = "$$self{before}%PDF-$$self{version}$nl%\xe2\xe3\xcf\xd3$nl";
    $self->encryption(%{$opt{encrypt}}) if $opt{encrypt};
    return $self;
}

sub str { return "\x02" . unpack('H*', $_[0]) . "\x03" }        # string in brackets
sub hexstr { return "\x02" . unpack('H*', $_[0]) . "\x04" }     # hexadecimal string

# Reserve the number of an object that is added later
sub reserve { return $_[0]{next}++ }

# Current position, relative to the header
sub pos { return length($_[0]{out}) - length($_[0]{before}) }

# Add an object
# Inputs: 0) self, 1) text, 2) optional stream, 3) number if it has been reserved
# Returns: object number
sub add {
    my ($self, $text, $stream, $num) = @_;
    $num ||= $self->reserve;
    my $nl = $$self{nl};
    $$self{entries}{$num} = [ 1, $self->pos, 0 ];
    if (defined $stream) {
        my $is_plain = $text =~ m{/Type */XRef|/Filter *\[? */Crypt} || ($text =~ m{/Type */Metadata} && $$self{plain_metadata});
        $stream = $self->crypt($stream, $num) unless $is_plain or $$self{plain_streams};
        my $len = length $stream;
        $text =~ s{^<<}{<< /Length $len} unless $text =~ m{/Length\b};
        $text .= "${nl}stream\r\n$stream${nl}endstream";
    }
    $text =~ s/\x02([0-9a-f]*)([\x03\x04])/$self->string(pack('H*', $1), $2 eq "\x04", $num)/ge;
    $$self{out} .= "$num 0 obj$nl$text${nl}endobj$nl";
    return $num;
}

# Add an object that contains other objects
# Inputs: 0) self, 1) hash reference: more entries, filter => function, 2-N) texts
# Returns: object numbers
sub add_compressed {
    my ($self, $opt, @texts) = @_;
    my $stm = $self->reserve;
    my ($index, $data, @nums) = ('', '');
    foreach my $i (0..$#texts) {
        my $num = $$opt{nums} ? $$opt{nums}[$i] : $self->reserve;
        push @nums, $num;
        $index .= "$num " . length($data) . ' ';
        # (strings are not encrypted on their own)
        $texts[$i] =~ s/\x02([0-9a-f]*)([\x03\x04])/quoted(pack('H*', $1), $2 eq "\x04")/ge;
        $data .= "$texts[$i] ";
        $$self{entries}{$num} = [ 2, $stm, $i ];
    }
    my $text = '<< /Type /ObjStm /N ' . @texts . ' /First ' . length($index) . ($$opt{entries} || '') . ' >>';
    $data = $index . $data;
    $data = $$opt{filter}->($data) if $$opt{filter};
    $self->add($text, $data, $stm);
    return @nums;
}

# String as it is written
# Inputs: 0) string, 1) flag for hexadecimal
sub quoted {
    my ($str, $hex) = @_;
    return '<' . unpack('H*', $str) . '>' if $hex;
    $str =~ s/([()\\\r\n])/sprintf '\\%.3o', ord $1/ge;
    return "($str)";
}

sub string {
    my ($self, $str, $hex, $num) = @_;
    $str = $self->crypt($str, $num) unless $$self{plain_strings};
    return quoted($str, $hex);
}

# Write the cross-reference table and the trailer of the file (or of an update)
# Inputs: 0) self, 1) entries for the trailer dictionary, 2) options: free => list of
#         objects, null => the same for entries of an unknown type, comment => after the
#         position of the table, size
# Returns: the file up to here
sub finish {
    my ($self, $trailer, %opt) = @_;
    my $nl = $$self{nl};
    my $entries = $$self{entries} || { };
    my $start = $self->pos;
    $$entries{0} = [ 0, 0, 65535 ];
    $$entries{$_} = [ 0, 0, 1 ] foreach @{$opt{free} || []};
    $$entries{$_} = [ 9, 0, 0 ] foreach @{$opt{null} || []};
    if ($$self{stream}) {
        my $num = $$self{xref_number} || $self->reserve;
        $$entries{$num} = [ 1, $start, 0 ];
        $$self{number} = $num;
    }
    my $size = $opt{size} || $$self{next};
    $trailer .= " /Size $size";
    $trailer .= " /Prev $$self{prev}" if defined $$self{prev};
    $trailer .= " /Encrypt $$self{encrypt_text}" if $$self{encrypt_text};
    my $id = $$self{id};
    $trailer .= ' /ID [ <' . unpack('H*', $id) . '> <' . unpack('H*', $id) . '> ]' if defined $id;
    # contiguous sections
    my @sections;
    foreach my $num (sort { $a <=> $b } keys %$entries) {
        if (@sections and $sections[-1][-1] == $num - 1) { push @{$sections[-1]}, $num } else { push @sections, [ $num ] }
    }
    if ($$self{stream}) {
        my @width = @{$$self{widths} || [ 1, 4, 2 ]};
        my ($data, $index) = ('', '');
        foreach my $section (@sections) {
            $index .= " $$section[0] " . @$section;
            foreach my $num (@$section) {
                my $entry = $$entries{$num};
                $data .= substr(pack('N', $$entry[$_]), 4 - $width[$_]) foreach 0..2;
            }
        }
        $index = $index eq " 0 $size" ? '' : " /Index [$index ]";
        my $text = "<< /Type /XRef /W [ @width ]$index $trailer" . ($$self{xref_entries} || '') . ' >>';
        $data = $$self{xref_filter}->($data) if $$self{xref_filter};
        $self->add($text, $data, $$self{number});
    } else {
        my $end = length $nl == 1 ? " $nl" : $nl;
        $$self{out} .= "xref$nl";
        foreach my $section (@sections) {
            $$self{out} .= "$$section[0] " . @$section . $nl;
            foreach my $num (@$section) {
                my ($type, $pos, $gen) = @{$$entries{$num}};
                $$self{out} .= sprintf '%.10d %.5d %s%s', $pos, $gen, $type ? 'n' : 'f', $end;
            }
        }
        $$self{out} .= "trailer$nl<< $trailer >>$nl";
    }
    my $comment = defined $opt{comment} ? $opt{comment} : '';
    $$self{out} .= "startxref$nl$start$nl$comment%%EOF$nl";
    $$self{prev} = $start;
    $$self{entries} = { };
    return $$self{out};
}

#------------------------------------------------------------------------------
# encryption (ISO 32000)

sub rc4 { my ($data, $key) = @_; Image::ExifTool::PDF::RC4Crypt(\$data, $key); return $data }

# AES in CBC mode without padding, and without the vector at the start
sub aes {
    my ($data, $key, $iv) = @_;
    require Image::ExifTool::AES;
    Image::ExifTool::AES::Crypt(\$data, $key, $iv || "\0" x 16, 1);
    return substr($data, 16);
}

sub padded { return substr("$_[0]$padding", 0, 32) }

# Prepare the encryption
# Options: V, R, bits, method => V2, AESV2 or AESV3, user, owner => passwords,
#          plain_metadata, plain_strings, plain_streams => flags,
#          direct => 1 for a dictionary in the trailer, entries => more entries
sub encryption {
    my ($self, %opt) = @_;
    my ($v, $r, $bits, $user, $owner) = map { defined $_ ? $_ : '' } @opt{qw(V R bits user owner)};
    $$self{$_} = $opt{$_} foreach qw(plain_metadata plain_strings plain_streams);
    my $p = -1340;
    my ($o, $u, $more) = ('', '', '');
    my $id = defined $$self{id} ? $$self{id} : '';
    $$self{method} = $opt{method} || 'V2';
    $owner = $user unless length $owner;
    if ($v < 5) {
        my $n = $v == 1 ? 5 : ($bits || 40) / 8;
        my $rounds = $r >= 3 ? 19 : 0;
        my $twist = sub { my ($key, $i) = @_; return join '', map { chr(ord($_) ^ $i) } split //, $key };
        # owner password
        my $key = md5(padded($owner));
        if ($r >= 3) { $key = md5($key) foreach 1..50 }
        $key = substr($key, 0, $n);
        $o = padded($user);
        $o = rc4($o, &$twist($key, $_)) foreach 0..$rounds;
        # encryption key
        $key = padded($user) . $o . pack('V', $p) . $id;
        $key .= "\xff" x 4 if $r >= 4 and $opt{plain_metadata};
        $key = substr(md5($key), 0, $n) foreach 0..($r >= 3 ? 50 : 0);
        $$self{key} = $key;
        # user password
        $u = $r >= 3 ? md5($padding . $id) : $padding;
        $u = rc4($u, &$twist($key, $_)) foreach 0..$rounds;
        $u .= "\0" x 16 if $r >= 3;
    } else {
        my $hash = sub { Image::ExifTool::PDF::GetHash($_[0], $_[1], $_[2], $r) };
        require Image::ExifTool::AES;
        $$self{key} = sha256('file key');
        $u = &$hash($user, 'usersalt', '') . 'usersaltuserkey1';
        my $ue = aes($$self{key}, &$hash($user, 'userkey1', ''));
        $o = &$hash($owner, 'ownrsalt', $u) . 'ownrsaltownrkey1';
        my $oe = aes($$self{key}, &$hash($owner, 'ownrkey1', $u));
        $more = ' /UE ' . quoted($ue, 1) . ' /OE ' . quoted($oe, 1);
    }
    if ($v >= 4) {
        my $len = $v == 4 ? 16 : 32;
        $more .= " /CF << /StdCF << /CFM /$$self{method} /AuthEvent /DocOpen /Length $len >> >>";
        $more .= ' /StmF ' . ($opt{plain_streams} ? '/Identity' : '/StdCF');
        $more .= ' /StrF ' . ($opt{plain_strings} ? '/Identity' : '/StdCF');
        $more .= ' /EncryptMetadata false' if $opt{plain_metadata};
    }
    $more .= " /Length $bits" if $bits;
    $more .= " $opt{entries}" if $opt{entries};
    my $text = "<< /Filter /Standard /V $v /R $r /P $p /O " . quoted($o, 1) . ' /U ' . quoted($u, 1) . "$more >>";
    if ($opt{direct}) {
        $$self{encrypt_text} = $text;
    } else {
        $$self{encrypt_text} = $self->add($text) . ' 0 R';
    }
}

# Encrypt a string or stream of an object
# Inputs: 0) self, 1) data, 2) object number (undef to use the key of the file)
sub crypt {
    my ($self, $data, $num) = @_;
    my $key = $$self{key};
    return $data unless defined $key;
    if ($$self{method} ne 'AESV3') {
        $key .= substr(pack('V', $num), 0, 3) . "\0\0" if defined $num;
        my $n = length $key;
        $key .= 'sAlT' if $$self{method} eq 'AESV2';
        $key = substr(md5($key), 0, $n < 16 ? $n : 16);
        return rc4($data, $key) if $$self{method} eq 'V2';
    }
    my $iv = md5((defined $num ? $num : '') . length $data);
    my $n = 16 - length($data) % 16;
    return $iv . aes($data . chr($n) x $n, $key, $iv);
}

1;  # end
