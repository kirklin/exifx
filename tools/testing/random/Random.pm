# SPDX-License-Identifier: GPL-3.0-or-later
#
# Random numbers, and small pieces of data for the files that random.pl writes. The numbers are
# the same each time for the same seed.

package Random;

use strict;
use warnings;
use Encode ();
use Exporter 'import';
our @EXPORT = qw(rnd chance pick choose times num random_bytes b16 b24 b32 b64 l16 l32 l64 pad
    text raw utf16le utf16be xmp tiff $jpeg $png hex_data bits_to_bytes);

my $state = 1;

# Start a new sequence of numbers
sub seed { $state = (shift() * 2654435761 + 1) & 0x7fffffff; rnd(2) foreach 1 .. 9 }

# Call a function several times with the same random numbers
# Inputs: 0) function, 1-N) argument for each call
# Returns: results of the last call
sub again {
    my ($f, @args) = @_;
    my ($start, @result) = $state;
    foreach (@args) {
        $state = $start;
        @result = $f->($_, @result);
    }
    return @result;
}

# Random number below a limit, which can have up to 53 bits
sub rnd {
    my $n = shift;
    my $val = 0;
    for (my $size = 1; $size < $n * 16; $size *= 1 << 15) {
        $state = ($state * 1103515245 + 12345) & 0x7fffffff;
        $val = ($val * (1 << 15) + ($state >> 16)) % (1 << 52);
    }
    return $val % $n;
}

# True in this many of 100 cases
sub chance { return rnd(100) < $_[0] }

# One of the values
sub pick { return $_[rnd(scalar @_)] }

# Result of one of the functions
sub choose { return pick(@_)->() }

# Results of calling a function several times: less than a maximum
sub times { my ($max, $f) = @_; return map { $f->() } 1 .. rnd($max) }

sub random_bytes { my $n = shift; return pack 'C*', map { rnd(256) } 1 .. $n }

# Unsigned number with some bits: often a small one, or one at the limits
sub num {
    my $bits = shift;
    my $max = $bits >= 64 ? ~0 : (1 << $bits) - 1;
    my $random = $bits > 32 ? rnd(1 << ($bits - 32)) << 32 | rnd(1 << 32) : rnd(1 << $bits);
    return pick(0, 1, 2, 5, 255, $max, 1 << ($bits - 1), $random, rnd(256)) & $max;
}

# Integers in big-endian and little-endian order
sub b16 { return pack 'n*', map { $_ & 0xffff } @_ }
sub b24 { return join '', map { substr pack('N', $_ & 0xffffff), 1 } @_ }
sub b32 { return pack 'N*', map { $_ & 0xffffffff } @_ }
sub b64 { return pack 'Q>*', @_ }
sub l16 { return pack 'v*', map { $_ & 0xffff } @_ }
sub l32 { return pack 'V*', map { $_ & 0xffffffff } @_ }
sub l64 { return pack 'Q<*', @_ }

# Value with a fixed length, filled with zeros or another character
sub pad { my ($s, $len, $c) = @_; return substr $s . (defined $c ? $c : "\0") x $len, 0, $len }

# Data from hexadecimal digits, which may be separated by other characters
sub hex_data { my $s = shift; $s =~ tr/0-9a-fA-F//cd; return pack 'H*', $s }

# Data from a string of binary digits
sub bits_to_bytes { my $s = shift; return pack 'B*', $s . '0' x (-length($s) % 8) }

my @text = (
    'Title', 'an artist', '3', '3/12', '', '0', '2024', '2024-05-06', '2024:05:06 07:08:09', "caf\xc3\xa9",
    "\xe6\x97\xa5\xe6\x9c\xac\xe8\xaa\x9e", 'x=y', 'a;b', 'http://example.com/', '-1.5', '1e5', '(17)',
    '(4)Eurodisco', '17', '255', 'Rock', 'TRUE', 'en', "\xf0\x9f\x98\x80", ' lead', 'trail ', '123456789012',
    "two\nlines", '2024-05-06T07:08:09Z', '2024-05-06T07:08', '20240506',
);
# Text in UTF-8
sub text { return pick(@text) }
# Text that may have another encoding, or random data
sub raw {
    return choose(\&text, \&text, sub { Encode::encode('iso-8859-1', Encode::decode('UTF-8', text())) },
        sub { random_bytes(rnd(12)) });
}
sub utf16le { return Encode::encode('UTF-16LE', Encode::decode('UTF-8', @_ ? shift : text())) }
sub utf16be { return Encode::encode('UTF-16BE', Encode::decode('UTF-8', @_ ? shift : text())) }

sub xmp {
    my $more = pick('', '', '<tiff:Artist>me</tiff:Artist>',
        '<dc:subject><rdf:Bag><rdf:li>a</rdf:li><rdf:li>b</rdf:li></rdf:Bag></dc:subject>');
    my $s = '<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">'
        . '<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"'
        . " xmlns:tiff=\"http://ns.adobe.com/tiff/1.0/\"><dc:format>x</dc:format>$more</rdf:Description>"
        . '</rdf:RDF></x:xmpmeta>';
    return chance(70) ? "<?xpacket begin=\"\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>$s<?xpacket end=\"w\"?>" : $s;
}

# TIFF data with a few tags
sub tiff {
    my ($order, $s, $l) = @{pick([ 'II', 'v', 'V' ], [ 'MM', 'n', 'N' ])};
    my @tags = ([ 0x10e, "Desc\0" ], [ 0x10f, "Make\0\0" ], [ 0x112, 1 + rnd(8) ], [ 0x13b, "An Artist\0" ]);
    @tags = grep { chance(70) } @tags;
    @tags = [ 0x10e, 'abc' ] unless @tags;
    my ($dir, $data) = (pack($s, scalar @tags), '');
    foreach (@tags) {
        my ($tag, $val) = @$_;
        if ($val =~ /^\d+$/) {
            $dir .= pack("$s$s$l$s$s", $tag, 3, 1, $val, 0);
        } else {
            my $size = length $val;
            $dir .= pack("$s$s$l", $tag, 2, $size)
                . ($size > 4 ? pack($l, 14 + 12 * @tags + length $data) : pad($val, 4));
            $data .= $val . "\0" x ($size % 2) if $size > 4;
        }
    }
    return $order . pack("$s$l", 42, 8) . $dir . "\0\0\0\0" . $data;
}

our $jpeg = hex_data('ffd8 ffe0 0010 4a464946 00 0101 00 0001 0001 0000 ffd9');
our $png = "\x89PNG\r\n\x1a\n" . b32(13) . 'IHDR' . b32(1, 1) . "\x08\0\0\0\0\0\0\0\0";

1;
