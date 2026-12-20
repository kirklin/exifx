# SPDX-License-Identifier: GPL-3.0-or-later
#
# Attachments in the format of Outlook (TNEF): all types of properties and attributes, code pages,
# compressed text, and damaged files.

package Mail;

use strict;
use warnings;
use Common;

my $time = 133500000000000000;

# Types of properties
my $string = 0x1e;
my $wide = 0x1f;
my $binary = 0x102;
my $many = 0x1000; # (is added to the type for lists)

sub write_files {
    messages();
    property_files();
    list_files();
    named_properties();
    attachments();
    compressed_text();
    damaged_files();
}

# Attribute: number, data, level, and length if it is wrong
sub attribute {
    my ($tag, $data, $level, $length) = @_;
    return pack 'CV2a*v', $level // 1, $tag, $length // length $data, $data, unpack '%16C*', $data;
}

# Start of a file: code page (undef for none), and version
sub head {
    my ($page, $version) = (@_ ? shift : 1252, shift);
    return "\x78\x9f\x3e\x22\x12\x34" . attribute(0x089006, $version // "\0\0\1\0") .
        (defined $page ? attribute(0x069007, pack 'V2', $page, 0) : '');
}

sub text { return latin("$_[0]\0") }
sub date { return pack 'v7', @_, 3 }
my $date = date(2021, 5, 17, 13, 45, 12);

# Values with a variable length
sub values_of { return pack('V', scalar @_) . join '', map { pack('V', length) . pad($_, 4) } @_ }

sub property {
    my ($type, $tag, $data, $class, $name) = @_;
    my $head = pack 'v2', $type, $tag;
    if (defined $class) {
        $head .= guid($class);
        $head .= ref $name ? pack 'V2', 0, $$name : do { my $text = utf16("$name\0"); pack('V2', 1, length $text) . pad($text, 4) };
    }
    return $head . $data;
}

# Attribute with properties: number of them if it is wrong, and the list
sub properties { my $count = shift; return attribute(0x069003, pack('V', $count // scalar @_) . join '', @_) }

sub mail { my $name = shift; put("tnef/$name.tnef", join '', @_) }

my @message = (
    attribute(0x078008, text('IPM.Note')), attribute(0x008000, text("Fr\x{f6}m")), attribute(0x018004, text("S\x{fc}bject")),
    attribute(0x038005, $date), attribute(0x038006, date(2021, 13, 32, 25, 61, 61)), attribute(0x068007, ' '),
    attribute(0x018009, text('0123456789ABCDEF')), attribute(0x02800c, text("message\r\nbody")), attribute(0x04800d, "\1\0"),
    attribute(0x038020, $date), attribute(0x069004, "\0" x 20), attribute(0x070600, text('IPM')), attribute(0x060000, text('owner')),
    attribute(0x060001, text('sent for')), attribute(0x060002, text('delegate')), attribute(0x030006, $date),
    attribute(0x030007, substr $date, 0, 12), attribute(0x050008, pack 'V', 5), attribute(0x040009, "\1\0"),
    attribute(0x123456, 'unknown attr'),
);

# One property of each type
my @properties = (
    property(1, 0x0002, ''), property(2, 0x1007, pack 's<x2', -5), property(3, 0x1008, pack 'l<', -70000),
    property(4, 0x1035, pack 'f<', 1.1), property(5, 0x10f4, pack 'd<', 1.1), property(6, 0x3ff1, pack 'q<', 123456),
    property(7, 0x3ff8, pack 'd<', 44333.573), property(0x0a, 0x3ffa, pack 'l<', -1), property(0x0b, 0x0e28, "\1\0\0\0"),
    property(0x0b, 0x0e29, "\0" x 4), property(0x0d, 0x4444, values_of("\1\2\3 object")), property(0x14, 0x5555, pack 'q<', -(1 << 62)),
    property($string, 0x0070, values_of(text("Subject \x{e9}"))), property($wide, 0x0040, values_of(utf16("Received \x{20ac}\0"))),
    property(0x40, 0x0039, pack 'Q<', $time), property(0x40, 0x0e06, pack 'Q<', $time + 1234567),
    property(0x48, 0x6666, guid('00000000-0000-0000-0000-000000003039')), property($binary, 0x1000, values_of('binary body')),
    property($binary, 0x7777, values_of(pack 'C*', 0 .. 29)), property($binary, 0x007f, values_of("key\0")),
    property($binary, 0x0c1d, values_of("SMTP:X\0")), property($string, 0x0c1d, values_of("str key\0")),
    property($string, 0x1013, values_of("<html>\0")),
);
my $number = $properties[2];

sub messages {
    mail('msg', head(), @message);
    my $author = '00020329-0000-0000-c000-000000000046';
    foreach my $page (437, 932, 936, 949, 950, 1250, 1251, 65001, 20127, 28591, 10000, 99999, undef) {
        mail('cp' . ($page // 'None'), head($page), @message[0 .. 2], properties(undef,
            property($string, 0x70, values_of(text("subj\x{e9}ct"))), property($wide, 0xe1d, values_of(utf16("n\x{f6}rm\x{20ac}\0"))),
            property($string, 0x9999, values_of(text("named \x{e9}")), $author, 'Author')));
    }
    mail('ver', head(1252, "\1\2\3\4"), attribute(0x04800d, "\2\0\0\0"), attribute(0x04800d, "\x09\0"),
        attribute(0x038005, substr $date, 0, 11), attribute(0x04800d, ''));
}

sub property_files {
    mail('props', head(), properties(undef, @properties));
    mail('type', head(), properties(undef, $number, property(0x99, 0x1111, "\0" x 4), $properties[3]));
    mail('count', head(), properties(50, @properties[0 .. 2]));
    mail('count2', head(), properties(2, @properties[0 .. 2]));
    # missing data
    mail('strbig', head(), properties(undef, property($string, 0x4002, pack 'V2a*', 1, 5000, 'abc'), $properties[3]));
    mail('strnone', head(), properties(undef, property($string, 0x4002, '')));
    mail('fixpast', head(), properties(undef, property(5, 0x4002, 'abc')));
    mail('fixpast2', head(), properties(undef, property(3, 0x4002, 'ab')));
    mail('guidpast', head(), properties(undef, property(0x48, 0x4002, 'abcdefgh')));
    mail('tiny', head(), attribute(0x069003, "\0" x 4));
    mail('tiny2', head(), attribute(0x069003, "\1\0\0\0\2"));
}

sub list_files {
    my @list = (
        property($many + 2, 0x4002, pack 'Vs<4', 4, 1 .. 4), property($many + 3, 0x4003, pack 'Vl<3', 3, 1, -2, 3),
        property($many + 4, 0x4004, pack 'Vf<2', 2, .5, 1.5), property($many + 5, 0x4005, pack 'Vd<2', 2, .5, 1.5),
        property($many + 6, 0x4006, pack 'Vq<2', 2, 10000, 15000), property($many + 7, 0x4007, pack 'Vd<3', 3, 0, 1, 40000.5),
        property($many + 0x0b, 0x400b, pack 'Vs<2', 2, 1, 0), property($many + 0x14, 0x4014, pack 'Vq<2', 2, 10**15, 15000),
        property($many + 0x40, 0x4040, pack 'VQ<2', 2, $time, 0), property($many + 0x48, 0x4048, pack 'VC*', 2, 0 .. 31),
        property($many + $string, 0x401e, values_of("one\0", "two\0", "\0")),
        property($many + $wide, 0x401f, values_of(utf16("eins\0"), utf16('zwei'))),
        property($many + $binary, 0x4102, values_of('b1', '', 'b3xyz')), property($many + 0x0d, 0x400d, values_of('ob')),
        property($many + 1, 0x4001, "\0" x 4), property($many + $string, 0x4999, "\0" x 4),
    );
    mail('multi', head(), properties(undef, @list));
    mail("multi$_", head(), properties(undef, $list[$_], $number)) foreach 0 .. $#list;
    mail('multistr', head(), properties(undef, @list[grep { !/^[2359]$/ } 0 .. $#list]));
    mail('multinull', head(), properties(undef, property($many + 1, 0x4001, "\3\0\0\0"), $list[0]));
    mail('multicount', head(), properties(undef, property($many + 2, 0x4002, "\1\0")));
    # numbers that aren't in the data: type, count, and number of bytes
    # (ExifTool can't read the file if there are more of those with 64 bits)
    my @missing = map { my $type = $_; map { my $count = $_; map { [ $type, $count, $_ ] } 0, 3, 6 } 1, 2, 3, 5 } 2, 3, 0x0a, 0x0b;
    foreach (@missing, [ 6, 1, 0 ], [ 6, 1, 6 ], [ 6, 2, 12 ], [ 0x40, 1, 6 ], [ 0x40, 2, 12 ], [ 2, 70000, 3 ]) {
        my ($type, $count, $size) = @$_;
        mail(sprintf('missing%.2x_%d_%d', $type, $count, $size), head(),
            properties(undef, property($many + $type, 0x4002, pack 'Va*', $count, substr "\1\0\0\0\2\0" x 2, 0, $size)));
    }
    mail('multibig2', head(), properties(undef, property($many + $string, 0x4002, pack 'V2a4', 1 << 31, 1, 'a'), $properties[3]));
}

sub named_properties {
    my ($class, $contact) = ('00062008-0000-0000-c000-000000000046', '00062004-0000-0000-c000-000000000046');
    my $other = '12345678-1234-1234-1234-123456789abc';
    my $x = values_of("x\0");
    my @named = (
        property($string, 0x8001, values_of("home\0"), $contact, \0x801a), property(3, 0x8002, "\7\0\0\0", $class, \0x8554),
        property($wide, 0x8003, values_of(utf16("jane\0")), '00020329-0000-0000-c000-000000000046', 'Author'),
        property(0x0b, 0x8004, "\0" x 4, $class, \0x8510), property($string, 0x8005, $x, $other, 'my-name with spaces'),
        property($string, 0x8006, $x, $other, "\x{e9}t\x{e9} 1"), property($string, 0x8007, $x, $other, ''),
        property($string, 0x8005, values_of("again\0"), $other, 'my-name with spaces'),
        property($string, 0x8008, values_of("odd\0"), $other, 'abc'),
    );
    mail('named', head(), properties(undef, @named));
    # damaged names
    my $start = pack('v2', 3, 0x8002) . guid($class);
    mail('namedbad', head(), properties(undef, @named[0, 1], property(3, 0x8002, "\0" x 4 . guid($class) . pack 'V2', 2, 5)));
    mail('namedbad2', head(), properties(undef, $start . pack 'V2', 1, 1));
    mail('namedbad3', head(), properties(undef, $start . pack 'V2', 1, 1000));
    mail('namedbad4', head(), properties(undef, $start));
}

# Attributes of an attachment: title and properties
sub attachment {
    my ($title, @properties) = @_;
    my $list = pack('V', scalar @properties) . join '', @properties;
    return attribute(0x069002, "\0" x 14, 2) . attribute(0x018010, text($title), 2) . attribute(0x06800f, 'data', 2) .
        attribute(0x068011, 'meta', 2) . attribute(0x038012, $date, 2) . attribute(0x038013, $date, 2) .
        attribute(0x069001, text('transport'), 2) . attribute(0x069005, $list, 2);
}

sub attachments {
    my $text = sub { return property($string, $_[0], values_of(text($_[1]))) };
    mail('att', head(), attachment('one.txt', property(3, 0x0e20, pack 'V', 100), property(3, 0x0e21, "\0" x 4), $text->(0x3001, 'one.txt'),
        $text->(0x3703, '.txt'), property($binary, 0x3701, values_of('binary')), property(3, 0x3705, pack 'V', 1),
        property($wide, 0x3707, values_of(utf16("one long.txt\0"))), $text->(0x3708, 'p'), $text->(0x370d, 'lp'),
        $text->(0x370e, 'text/plain'), property(0x40, 0x7ffb, pack 'Q<', 915151392000000000), property(0x40, 0x7ffc, pack 'Q<', $time),
        property($binary, 0x0ff8, values_of("\0" x 16))),
        attachment('two.txt', map { property(3, 0x3705, pack 'V', $_) } 0 .. 8), attribute(0x018004, text('after')));
    mail('attnoend', head(), map { attribute(0x069002, "\0" x 14, 2) . attribute(0x018010, "$_\0", 2) } qw(a b));
    mail('atttrunc', substr head() . attachment('one.txt', @properties), 0, -20);
}

# Text that is in the dictionary at the start
my $dictionary = '{\\rtf1\\ansi\\mac\\deff0\\deftab720{\\fonttbl;}{\\f0\\fnil \\froman \\fswiss \\fmodern \\fscript \\fdecor ' .
    'MS Sans SerifSymbolArialTimes New RomanCourier{\\colortbl\\red0\\green0\\blue0' . "\r\n" . '\\par \\pard\\plain\\f0\\fs20\\b\\i\\u\\tab\\tx';

# Compress text in the way of Outlook
# Inputs: 0) text, 1) name of the method, 2) true to leave out the mark for the end
sub compressed {
    my ($text, $method, $no_end) = @_;
    my $known = $dictionary . $text;
    my $start = length $dictionary;
    my ($pos, @tokens) = (0);
    while ($pos < length $text) {
        # the longest match with 2-17 characters that ends before the current position
        my $here = $start + $pos;
        my ($length, $offset) = (1);
        my $from = $here > 4095 ? $here - 4095 : 0;
        for (my $n = 2; $n <= 17 and $pos + $n <= length $text; ++$n) {
            my $found = index substr($known, $from, $here - $from), substr($text, $pos, $n);
            last if $found < 0;
            ($length, $offset) = ($n, $from + $found);
        }
        push @tokens, defined $offset ? \pack 'n', ($offset & 0xfff) << 4 | $length - 2 : substr $text, $pos, 1;
        $pos += $length;
    }
    push @tokens, \pack 'n', ($start + $pos & 0xfff) << 4 unless $no_end;
    my $out = '';
    while (my @group = splice @tokens, 0, 8) {
        # (a bit for each of them tells whether it is a match)
        $out .= pack 'b8a*', join('', map { ref $_ ? 1 : 0 } @group), join '', map { ref $_ ? $$_ : $_ } @group;
    }
    return pack 'V2a4Va*', length($out) + 12, length $text, $method // 'LZFu', 0x1234, $out;
}

sub compressed_text {
    my $put = sub { my ($name, $data) = @_; mail("rtf$name", head(), properties(undef, property($binary, 0x1009, values_of($data)), $number)) };
    my $text = '{\\rtf1\\ansi\\ansicpg1252\\fromtext \\deff0{\\fonttbl {\\f0\\fswiss Arial;}} Hello Hello Hello hello world, hello world\\par }';
    $put->('', compressed($text));
    $put->('long', compressed(join '', map { 'line ' . $_ * $_ . " of the text\\par\r\n" } 0 .. 399));
    $put->('noend', compressed($text, undef, 1));
    $put->('trunc', substr compressed($text), 0, -9);
    $put->('trunc1', substr compressed($text), 0, -3);
    $put->('raw', pack 'V2a4x4a*', 100, 100, 'MELA', $text);
    $put->('bad', compressed($text, 'XXXX'));
    $put->($_, substr compressed($text), 0, $_) foreach 16, 17;
    # (references to text that isn't there yet, and to the current position)
    my $head = substr compressed('abc'), 0, 16;
    $put->('off', "$head\2a\xff\xf0bcdefg");
    $put->('overlap', "$head\2a" . pack('n', length($dictionary) << 4 | 9) . 'bcdefg');
}

sub damaged_files {
    mail('nohead', "\x78\x9f\x3e\x22\1\2", attribute(0x069007, "\0" x 8));
    mail('short', substr head(), 0, 0x14);
    mail('min', head(undef));
    mail('trunc', substr join('', head(), @message), 0, -15);
    mail('truncval', head(), attribute(0x018004, 'abc', 1, 100));
    mail('level', head(), attribute(0x018004, "abc\0def", 9));
    mail('huge', head(), attribute(0x018004, "abc\0def", 1, 0xffffffff));
}

1;
