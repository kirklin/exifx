#!/usr/bin/env perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Make a file that consists of blocks, such as a JPEG, PNG or GIF image, from Perl expressions.
# This is used by the conformance cases for sequences of blocks that aren't in any of the test
# images.
#
# Usage: blocks.pl OUTFILE EXPRESSION...
#
# Everything that the expressions return is written to the file. They can use variables, which don't
# have to be declared, and these functions:
#
#   JPEG  jpeg(BLOCK...)            image with these segments before the image data
#         app(N, DATA...)           APPn segment
#         com(DATA...)              comment
#         seg(MARKER, DATA...)      any other segment
#         image()                   everything from the SOF marker to the end of the image
#         sof(WIDTH, HEIGHT)        only the SOF segment
#         sos()                     only the image data with its end
#         EXIF, XMP, XMPEXT, ICC, PS     headers of the segments
#         xmpext(GUID, SIZE, OFFSET, DATA)   segment with extended XMP
#   PNG   png(BLOCK...)             image with these chunks before the image data
#         signature(), ihdr(), idat(), iend()    its parts
#         chunk(TYPE, DATA...)      chunk with its CRC
#         text(KEYWORD, TEXT)       tEXt chunk
#         ztext(KEYWORD, TEXT)      zTXt chunk
#         itext(KEYWORD, LANGUAGE, TEXT, ZIP)   iTXt chunk, compressed if ZIP is true
#         raw(NAME, DATA)           text of a raw profile as written by ImageMagick
#   GIF   gif(BLOCK...)             image with these blocks before the image data
#         gif_header(VERSION), frame()    its parts
#         ext(LABEL, DATA...)       extension; each item is a sub-block (or several)
#   HEIC  heic(TYPE => DATA...)     image with these items: "Exif", "mime" (XMP) and others
#         box(TYPE, DATA...)        box with its size
#   J2C   j2c(BLOCK...)             codestream of JPEG 2000 with these segments
#   MIE   mie(ELEMENT...)           file or trailer, in the other byte order with mie2
#         el(NAME, FORMAT, DATA)    element; the code for the length and its additional bytes can follow
#         group(NAME, ELEMENT...)   group, compressed with elz
#   Data  exif(ORDER, ID => VALUE...)    TIFF header and an IFD with text, numbers ("#5") or data (\"\1\2")
#         ifd(ORDER, START, ID => VALUE...)    only the IFD, for this position
#         xmp(XML)                  XMP packet with these properties of "dc" and "xmpNote"
#         iptc(DATASET => VALUE...) IPTC records of the application record
#         photoshop(ID => DATA...)  Photoshop resources
#         icc(SIZE)                 color profile
#         be16(N...), be32(N...), le16(N...), le32(N...)    numbers
#         bytes(N)                  N bytes that are all different at first
#         file(NAME)                contents of a file
#         zip(DATA)                 compressed data
#         part(DATA, START, LENGTH) the same as substr

use strict;
use warnings;

use constant {
    EXIF => "Exif\0\0",
    XMP => "http://ns.adobe.com/xap/1.0/\0",
    XMPEXT => "http://ns.adobe.com/xmp/extension/\0",
    ICC => "ICC_PROFILE\0",
    PS => "Photoshop 3.0\0",
};

sub be16 { return pack 'n*', @_ }
sub be32 { return pack 'N*', @_ }
sub le16 { return pack 'v*', @_ }
sub le32 { return pack 'V*', @_ }
sub bytes { return join '', map chr($_ * 7 % 251), 1 .. shift }
sub part { return @_ > 2 ? substr($_[0], $_[1], $_[2]) : substr($_[0], $_[1]) }

sub file {
    my $name = shift;
    open my $fh, '<', $name or die "$name: $!\n";
    binmode $fh;
    local $/;
    return scalar <$fh>;
}

sub zip { require Compress::Zlib; return Compress::Zlib::compress(shift) }

#------------------------------------------------------------------------------
# JPEG

sub seg { my ($marker, @data) = @_; my $data = join '', @data; return "\xff" . chr($marker) . be16(2 + length $data) . $data }
sub app { my ($n, @data) = @_; return seg(0xe0 + $n, @data) }
sub com { return seg(0xfe, @_) }
sub sof { my ($width, $height) = @_; return seg(0xc0, "\x08", be16($height, $width), "\x01\x01\x11\0") }
sub sos { return seg(0xda, "\x01\x01\0\0\x3f\0") . "\x12\xff\0\x34\xff\xd0\x56\xff\xd9" }
sub image { return sof(16, 8) . seg(0xc4, "\0" x 17) . sos() }
sub jpeg { return join '', "\xff\xd8", @_, image() }
sub xmpext { my ($guid, $size, $offset, $data) = @_; return app(1, XMPEXT, $guid, be32($size, $offset), $data) }

#------------------------------------------------------------------------------
# PNG

sub crc {
    my $crc = 0xffffffff;
    foreach my $byte (unpack 'C*', shift) {
        $crc ^= $byte;
        $crc = $crc & 1 ? 0xedb88320 ^ ($crc >> 1) : $crc >> 1 foreach 1 .. 8;
    }
    return $crc ^ 0xffffffff;
}
sub chunk { my ($type, @data) = @_; my $data = join '', @data; return be32(length $data) . $type . $data . be32(crc($type . $data)) }
sub signature { return "\x89PNG\r\n\x1a\n" }
sub ihdr { return chunk('IHDR', be32(2, 1), "\x08\0\0\0\0") }
sub idat { return chunk('IDAT', zip("\0\x12\x34")) }
sub iend { return chunk('IEND') }
sub text { my ($keyword, $text) = @_; return chunk('tEXt', "$keyword\0", $text) }
sub ztext { my ($keyword, $text) = @_; return chunk('zTXt', "$keyword\0\0", zip($text)) }
sub itext {
    my ($keyword, $language, $text, $zip) = @_;
    return chunk('iTXt', "$keyword\0", $zip ? "\x01" : "\0", "\0$language\0\0", $zip ? zip($text) : $text);
}
sub raw {
    my ($name, $data) = @_;
    return sprintf("\n%s profile\n%8d\n", $name, length $data) . join '', map "$_\n", unpack '(A72)*', unpack 'H*', $data;
}
sub png { return join '', signature(), ihdr(), @_, idat(), iend() }

#------------------------------------------------------------------------------
# GIF

sub ext {
    my ($label, @data) = @_;
    my $ext = '!' . chr $label;
    foreach my $data (@data) {
        for (my $i = 0; $i < length $data; $i += 255) {
            my $n = length($data) - $i;
            $n = 255 if $n > 255;
            $ext .= chr($n) . substr($data, $i, $n);
        }
    }
    return "$ext\0";
}
sub gif_header { return 'GIF' . (shift || '89a') . le16(2, 1) . "\x80\0\0" . "\0\0\0\xff\xff\xff" }
sub frame { return ',' . le16(0, 0, 2, 1) . "\0\x02\x02\x44\x0a\0" }
sub gif { return join '', gif_header(), @_, frame(), ';' }

#------------------------------------------------------------------------------
# HEIC and JPEG 2000

sub box { my ($type, @data) = @_; my $data = join '', @data; return be32(8 + length $data) . $type . $data }
sub heic {
    my @items = ('hvc1' => 'the image', @_);
    my ($id, $infe, $data, @places) = (0, '', '');
    while (@items) {
        my ($type, $value) = splice @items, 0, 2;
        push @places, [ ++$id, length $data, length $value ];
        $data .= $value;
        $infe .= box('infe', "\x02\0\0\0", be16($id, 0), $type, "\0", $type eq 'mime' ? "application/rdf+xml\0" : '');
    }
    my $meta = sub {
        my $start = shift;
        my $iloc = join '', map { be16($$_[0], 0, 1) . be32($start + $$_[1], $$_[2]) } @places;
        return box('meta', "\0" x 4, box('hdlr', "\0" x 8, 'pict', "\0" x 13), box('pitm', "\0" x 4, be16(1)),
            box('iinf', "\0" x 4, be16($id), $infe),
            # (without this box, new items make ExifTool fail or not, by chance)
            box('iref', "\0" x 4, map box('cdsc', be16($_, 1, 1)), 2 .. $id),
            box('iloc', "\0" x 4, "\x44\0", be16($id), $iloc));
    };
    my $ftyp = box('ftyp', 'heic', "\0" x 4, 'mif1heic');
    return $ftyp . $meta->(length($ftyp . $meta->(0)) + 8) . box('mdat', $data);
}

# (SIZ: capabilities, size, offset, tile size and offset, one component with 8 bits)
sub j2c { return join '', "\xff\x4f", seg(0x51, be16(0), be32(16, 8, 0, 0, 16, 8, 0, 0), be16(1), "\x07\x01\x01"), @_, "\xff\x93", bytes(20), "\xff\xd9" }

#------------------------------------------------------------------------------
# MIE

sub el {
    my ($name, $format, $data, $code, @size) = @_;
    my $size = length $data;
    ($code, @size) = $size < 253 ? ($size) : $size < 65536 ? (255, be16($size)) : (254, be32($size)) unless defined $code;
    return join '', '~', chr $format, chr length $name, chr $code, $name, @size, $data;
}
sub group { my ($name, @elements) = @_; return join '', el($name, 0x10, ''), @elements, "~\0\0\0" }
sub elz { my ($name, @elements) = @_; return el($name, 0x14, zip(join '', @elements, "~\0\0\0")) }
sub mie { my $data = join '', "~\x10\x04\xfe0MIE", be32(0), @_, "~\0\0\x06"; return $data . be32(6 + length $data) . "\x10\x04" }
sub mie2 { my $data = join '', "~\x18\x04\xfe0MIE", be32(0), @_, "~\0\0\x06"; return $data . le32(6 + length $data) . "\x18\x04" }

#------------------------------------------------------------------------------
# metadata

sub ifd {
    my ($order, $start, @tags) = @_;
    my ($n, $N) = $order eq 'II' ? ('v', 'V') : ('n', 'N');
    my $count = @tags / 2;
    my $offset = $start + 2 + 12 * $count + 4;
    my ($entries, $values) = ('', '');
    while (@tags) {
        my ($id, $value) = splice @tags, 0, 2;
        if (not ref $value and $value =~ /^#(\d+)$/) {
            $entries .= pack "$n$n${N}${n}x2", $id, 3, 1, $1;
            next;
        }
        my $type = ref $value ? 7 : 2;
        $value = ref $value ? $$value : "$value\0";
        $entries .= pack "$n$n$N", $id, $type, length $value;
        if (length $value <= 4) {
            $entries .= pack 'a4', $value;
        } else {
            $entries .= pack $N, $offset + length $values;
            $values .= $value;
            $values .= "\0" if length($values) & 1;
        }
    }
    return pack($n, $count) . $entries . pack($N, 0) . $values;
}
sub exif { my ($order, @tags) = @_; return $order . pack($order eq 'II' ? 'vV' : 'nN', 42, 8) . ifd($order, 8, @tags) }

sub xmp {
    my $properties = shift;
    return "<?xpacket begin='\xef\xbb\xbf' id='W5M0MpCehiHzreSzNTczkc9d'?>\n"
        . "<x:xmpmeta xmlns:x='adobe:ns:meta/'>\n<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\n"
        . "<rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/'"
        . " xmlns:xmpNote='http://ns.adobe.com/xmp/note/'>\n$properties\n"
        . "</rdf:Description>\n</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end='w'?>";
}

sub iptc {
    my $data = '';
    while (@_) {
        my ($id, $value) = splice @_, 0, 2;
        $data .= pack('CCCn', 0x1c, 2, $id, length $value) . $value;
    }
    return $data;
}

sub photoshop {
    my $data = '';
    while (@_) {
        my ($id, $value) = splice @_, 0, 2;
        $data .= '8BIM' . be16($id, 0) . be32(length $value) . $value;
        $data .= "\0" if length($value) & 1;
    }
    return $data;
}

sub icc {
    my $size = shift;
    my $header = pack 'N a4 N a4 a4 a4 n6 a4 a4 N', $size, 'test', 0x02100000, 'mntr', 'RGB ', 'XYZ ',
        2024, 2, 29, 12, 34, 56, 'acsp', 'APPL', 0;
    my $profile = pack('a128', $header) . be32(1) . 'cprt' . be32(144, $size - 144) . "text\0\0\0\0";
    return $profile . part(bytes($size), 0, $size - length $profile);
}

#------------------------------------------------------------------------------

my ($out, @expressions) = @ARGV;
@expressions or die "Usage: blocks.pl OUTFILE EXPRESSION...\n";
my $data = '';
foreach my $expression (@expressions) {
    my @blocks = eval "no strict 'vars'; $expression";
    die "$expression: $@" if $@;
    $data .= join '', @blocks;
}
open my $fh, '>', $out or die "$out: $!\n";
binmode $fh;
print $fh $data;
close $fh or die "$out: $!\n";
