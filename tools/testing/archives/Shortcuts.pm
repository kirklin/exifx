# SPDX-License-Identifier: GPL-3.0-or-later
#
# Shortcuts of Windows: all kinds of items in the list of the target, volumes and network shares,
# strings, extra data, and damaged files. Internet shortcuts, too.

package Shortcuts;

use strict;
use warnings;
use Common;

my $time = 133500000000000000;
my $end = "\0" x 4;
my $computer = guid('20D04FE0-3AEA-1069-A2D8-08002B30309D');
my $guid = guid('12345678-1234-1234-1234-123456789abc');
# (here the date is in the low word)
my $date = unpack 'V', pack 'v2', unpack 'n2', pack 'N', dos_date(2021, 5, 17, 13, 45, 12);

sub write_files {
    item_files();
    special_items();
    extension_blocks();
    damaged_lists();
    link_info();
    string_files();
    extra_data();
    headers();
    internet_shortcuts();
}

sub shortcut { my $name = shift; put("lnk/$name.lnk", join '', @_) }

# Header of a shortcut
# Inputs: 0) flags, 1-N) attributes, size, icon, window, hot_key, times, and length of the header
sub header {
    my ($flags, %o) = (shift // 0, attributes => 0x20, size => 1234, icon => 0, window => 1, hot_key => 0, length => 0x4c,
        times => [ $time, $time + 10**12, $time + 2 * 10**12 ], @_);
    return pack 'VH32V2Q<3V4x8', $o{length}, '0114020000000000c000000000000046', $flags, $o{attributes}, @{$o{times}},
        @o{qw(size icon window hot_key)};
}

# Item: type and data
sub item { return pack 'vCa*', 3 + length $_[1], @_ }

# List of items
# Inputs: 0) reference to the items, 1) what follows them
sub item_list {
    my ($items, $end) = @_;
    my $data = join '', @$items, $end // "\0\0";
    return pack 'va*', length $data, $data;
}

# Shortcut with a list of items
sub with_items { my $name = shift; shortcut($name, header(0x81), item_list([ @_ ]), $end) }

my $root = item(0x1f, "\x50$computer");
my $volume = item(0x2f, "C:\\\0" . "\0" x 18);

# Item for a file or directory
# Inputs: 0) short name, 1) long name, 2-N) type, attributes, date, unicode => 1 for a short name in UTF-16,
#         version of the block with the long name, and second => localized name
sub target {
    my ($name, $long, %o) = (shift, shift, type => 0x32, attributes => 0x20, date => $date, version => 9, @_);
    my $data = pack 'xV2va*', 1234, $o{date}, $o{attributes}, $o{unicode} ? utf16("$name\0") : latin("$name\0");
    $data .= "\0" unless length($data) % 2;
    if (defined $long) {
        my $version = $o{version};
        my $more = ($version >= 7 ? 18 : 0) + ($version >= 3 ? 2 : 0) + ($version >= 9 ? 4 : 0) + ($version >= 8 ? 4 : 0);
        my $names = utf16("$long\0") . (defined $o{second} ? utf16("$o{second}\0") : '');
        $data .= pack 'v2V3va*v', 20 + $more + length $names, $version, 0xbeef0004, $date, $date + 5, 0x2e, "\0" x $more . $names,
            3 + length $data;
    }
    return item($o{type}, $data);
}

sub item_files {
    shortcut('plain', header(), $end);
    with_items('ids', $root, $volume, target('DOCUME~1', 'Documents and Settings', type => 0x31, attributes => 0x10),
        target('test.txt', 'test file.txt'));
    with_items("beef4v$_", target('test.txt', 'test file.txt', version => $_)) foreach 3, 4, 7, 8, 9;
    with_items('two', target('test.txt', 'test file.txt', second => "localized \x{e9}"), target('uni.txt', undef, unicode => 1),
        target('nodate.txt', undef, date => 0));
    # other types with data that looks like the usual one
    foreach my $type (0x20 .. 0x4f) {
        with_items(sprintf('item%02x', $type), item($type, pack 'xV2va*', 5, $date, 0x20, "NAME one\0more text\0$computer"));
    }
    foreach my $type (1 .. 0x1f, 0x50, 0x52, 0x60, 0x61, 0x70 .. 0x75, 0x80, 0xa0, 0xb1, 0xc3, 0xfe, 0xff) {
        with_items(sprintf('item%02x', $type), item($type, pack 'Cv2Va*C40', 0x80, 0, 9, 3,
            "some text\0ab\0" . utf16("unicode\0"), 0 .. 39));
    }
    with_items('short2e', item(0x2e, "\x80abc"));
    with_items('short52', item(0x52, "\x80"));
    with_items('short01', item(0x01, "\x80"));
}

# Items with type 0
sub special_items {
    my $type = 0xffffff37;
    with_items('cpl', item(0, pack 'xVx4a*', $type, "C:\\Windows\\foo.cpl\0Name\0Comment\0"));
    with_items('cplu', item(0, pack 'xVx16a*', $type, utf16("C:\\Windows\\foo.cpl\0Name \x{e9}\0\0Com")));
    with_items('game', item(0, "\0GFSI" . "\0" x 30));
    with_items('prop', item(0, pack 'x3Vx4a16x10', 0x23febbee, $computer));
    # storage of a phone, with a list of properties
    foreach my $count (0, 1, 3, 9) {
        my @text = ('Storage', 'SID-{10001,SECZ9519043CHOHB}', 'FAT32');
        my $guids = join '', map { '{00000000-0000-0000-' . $_ x 4 . '-' . $_ x 12 . "}\0" } 0 .. $count - 1;
        with_items("mtp$count", item(0, pack 'x3Vx28V4a*x2a*', 0x10312005, map({ length } @text), $count,
            utf16(join '', @text), utf16($guids)));
    }
    my $texts = sub { my ($first, $second) = @_; pack 'x17v2a*', length $first, length $second, utf16("$first$second") };
    with_items('props', item(0, $texts->('first', 'second property')));
    with_items('props1', item(0, $texts->('first', '')));
    with_items('props2', item(0, $texts->('', 'second')));
    with_items('propsno', item(0, $texts->('first', 'second') . "\0" x 3));
}

# Item with extension blocks. The last two bytes are the position of the first one.
# Inputs: 0) type, 1) data, 2) list of number and data for each block, 3) data after them, 4) error of the position
sub extended {
    my ($type, $data, $blocks, $tail, $error) = @_;
    my $pos = 3 + length($data) + ($error // 0);
    foreach my $i (0 .. $#$blocks) {
        my ($id, $block) = @{$$blocks[$i]};
        $data .= pack 'v2Va*', 8 + length($block) + ($i == $#$blocks ? 2 : 0), 1, $id, $block;
    }
    return item($type, $data . ($tail // '') . pack 'v', $pos);
}

sub extension_blocks {
    my $class = [ 0xbeef0003, $guid ];
    my $times = [ 0xbeef0025, pack 'x4Q<2', $time, $time + 5 ];
    my $zeros = "\0" x 9;
    with_items('beef3', extended(0xb1, $zeros, [ $class ]));
    # parts of an address: type and text
    my $uri = sub {
        my ($list, $count, $tail) = @_;
        return pack('a16x28V', guid('df2fce13-25ec-45bb-9d4c-cecd47c2430c'), $count // scalar @$list) .
            join('', map { my $text = utf16($$_[1]); pack 'V2a*', $$_[0], length $text, $text } @$list) . ($tail // '');
    };
    my $parts = [ map({ [ $_, "uri part $_ \x{e9}" ] } 0 .. 19), [ 8, '' ], [ 9, 'last' ] ];
    my $address = "\x80\0\0\0\0" . utf16('http://example.org/') . "\0" x 3;
    with_items('beef14', extended(0x61, $address, [ [ 0xbeef0014, $uri->($parts) ] ]));
    with_items('beef14n', extended(0x61, $address, [ [ 0xbeef0014, $uri->($parts, 100) ] ]));
    with_items('beef14s', extended(0x61, "\x80\0\0\0\0a\0", [ [ 0xbeef0014, $uri->([ [ 1, 'abc' ] ], 5, pack 'V2', 4, 1000) ] ]));
    with_items('beef14x', extended(0x61, "\x80\0\0\0\0a\0", [ [ 0xbeef0014, "\0" x 40 ] ]));
    with_items('beef25', extended(0x2e, "\x80" . "\0" x 16, [ $times ]));
    my $three = pack 'Q<3', $time, $time + 5, $time + 10**10;
    with_items('beef26', extended(0x1f, "\x50$guid", [ [ 0xbeef0026, "\x11\0\0\0$three" ] ]));
    with_items('beef26b', extended(0x1f, "\x50$guid", [ [ 0xbeef0026, "\x99\0\0\0$three" ] ]));
    with_items('beefmany', extended(0x31, $zeros, [ $class, [ 0xbeef0099, 'abc' ], $times ]));
    with_items('beefoff', extended(0x31, $zeros, [ $class ], '', 1));
    with_items('beefend', extended(0x31, $zeros, [ $class ], 'abcde'));
    with_items('beefbad', extended(0x31, $zeros, [ $class, [ 0xdead0003, $guid ] ]));
    with_items('beeflen', item(0x31, $zeros . pack 'v2Va*v', 1000, 1, 0xbeef0003, $guid, 12));
    with_items('beefstart', pack 'vCxVx28', 36, 0x31, 0xbeef0003);
    with_items('beefnl', extended(0x31, "\n" x 9, [ [ 0xbeef0003, "\n" x 16 ] ]));
}

sub damaged_lists {
    shortcut('noterm', header(1), item_list([ $root, $volume ], ''), $end);
    shortcut('more', header(1), item_list([ $root, $volume ], "\0\0abc"), $end);
    shortcut('size3', header(1), item_list([ $root, "\3\0\x31" ]), $end);
    shortcut('truncitem', header(1), substr item_list([ $root, $volume ]), 0, -10);
    shortcut('truncitem2', header(1), item_list([ $root, "\x50\0\x31" . "\0" x 20 ]), $end);
    # (the list ends in front of the ID)
    shortcut('noid', header(1), item_list([ $root, "\x14\0" ], ''), $end);
    shortcut('noid2', header(1), item_list([ "\xff\xff" ], ''), $end);
    shortcut('noid3', header(1), item_list([ item(0x2e, "\x80abc"), item(0x51, 'abc'), "\x05\0" ], ''), $end);
    # GUIDs that aren't complete
    shortcut("shortguid$_", header(1), item_list([ substr item(0x71, "\x80" . "\0" x 10 . $computer), 0, $_ ]), $end) foreach 14, 15, 29;
    shortcut('nolist', header(1));
    shortcut('nolist1', header(1), "\5");
    shortcut('emptylist', header(1), "\0\0", $end);
}

# Information about the place of the target
# Inputs: 0-N) flags, header => its size, volume, base, network, suffix, wide_base, and wide_suffix:
#         data, or undef if there is none; length => other length, change => positions and bytes
sub info {
    my %o = (flags => 1, header => 0x1c, base => "C:\\foo\\bar.txt\0", suffix => "suffix.txt\0", @_);
    my $data = '';
    my @pos = map {
        my $pos = $o{header} + length $data;
        $data .= $_ // '';
        defined $_ ? $pos : 0;
    } @o{qw(volume base network suffix)}, $o{header} >= 0x24 ? @o{qw(wide_base wide_suffix)} : ();
    return changed(pack('V*', $o{length} // $o{header} + length $data, $o{header}, $o{flags}, @pos) . $data, @{$o{change} || []});
}

# Volume
# Inputs: 0) label, 1) type, 2) label in UTF-16
sub volume {
    my ($label, $type, $wide) = @_;
    return pack 'V5a16', 20 + length $wide, $type, 0x1234abcd, 0x14, 0x14, $wide if defined $wide;
    return pack('V4', 16 + length $label, $type, 0x1234abcd, 0x10) . pack 'a' . (length $label > 16 ? length $label : 16), $label;
}

# Network share
# Inputs: 0-N) flags, provider, size: other values, wide => 1 to add names in UTF-16, second => position of the device name
sub network {
    my %o = (flags => 3, provider => 0x20000, @_);
    my @names = ("\\\\server\\share\0", "Z:\0", $o{wide} ? (utf16("\\\\s\x{e9}rver\0"), utf16("Y:\0")) : ());
    my $pos = my $header = $o{wide} ? 0x1c : 0x14;
    my @pos = map { my $start = $pos; $pos += length; $start } @names;
    $pos[1] = $o{second} if $o{second};
    return pack('V*', $o{size} // $pos, $o{flags}, @pos[0, 1], $o{provider}, @pos[2 .. $#pos]) . join '', @names;
}

sub link_info {
    my $put = sub { my $name = shift; shortcut("info$name", header(2), info(@_), $end) };
    my $volume = volume("LABEL\0", 3);
    $put->('', volume => $volume);
    $put->('u', volume => volume(undef, 3, utf16("L\x{e4}bel\0")), header => 0x24, wide_base => utf16("C:\\f\x{f6}\x{f6}\0"),
        wide_suffix => utf16("suf\x{20ac}\0"));
    $put->('net', flags => 2, network => network(), volume => $volume);
    $put->('both', flags => 3, network => network(), volume => volume("LABEL\0", 4));
    $put->('netu', flags => 2, network => network(wide => 1));
    $put->('net0', flags => 2, network => network(flags => 0));
    $put->('netbad', flags => 2, network => network(size => 10000));
    $put->('netprov', flags => 2, network => network(provider => 0x990000, flags => 2));
    $put->('netdev', flags => 2, network => network(wide => 1, second => 0x14));
    $put->('nolabel', volume => volume('', 3));
    $put->('past', volume => $volume, change => [ 0x10, pack 'V', 5000 ]);
    $put->('past2', volume => $volume, change => [ 0x0c, pack 'V2', 5000, 0 ]);
    $put->('noterm', volume => $volume, suffix => 'no terminator');
    $put->('odd', base => undef, suffix => undef, header => 0x24, wide_suffix => "a\0b\0c");
    shortcut('infoshort', header(2), pack('Vx28', 0x20), $end);
    shortcut('info3', header(2), pack('V', 3), $end);
    shortcut('infonone', header(2), 'ab');
    shortcut('infotrunc', header(2), substr info(volume => $volume), 0, -5);
    shortcut('infotrunc2', header(2), info(volume => $volume, length => 5000));
    shortcut('infoempty', header(2), pack 'V', 100);
}

sub string_files {
    my $text = sub { return pack 'va*', length $_[0], latin($_[0]) };
    my $wide = sub { return pack 'va*', length $_[0], utf16($_[0]) };
    my $all = 0x7c;
    my @text = ("A description \x{e9}", '..\\file.txt', 'C:\\dir', '-a -b "c"', '%SystemRoot%\\icon.dll');
    shortcut('str', header($all | 0x80, icon => 5), map({ $wide->($_) } @text), $end);
    shortcut('stra', header($all, icon => 0xffffffff), map({ $text->($_) } @text), $end);
    shortcut('strsome', header(0xc8), $wide->($text[1]), $wide->($text[4]), $end);
    shortcut('strempty', header(0x8c), $wide->(''), $wide->('x'), $end);
    # (up to 260 characters are used of some of them)
    shortcut('str260', header($all | 0x80), map({ $wide->('x' x 259 . 'y') } @text), $end);
    shortcut('str261', header(0x84), $wide->('x' x 260 . 'y'), $end);
    shortcut('str261a', header(4), $text->('x' x 260 . 'y'), $end);
    shortcut('str500', header(0x60), $text->('x' x 499 . 'y'), $text->('icon'), $end);
    shortcut('strtrunc', header(0x0c), substr $text->('abcdef'), 0, -3);
    shortcut('strtruncu', header(0x84), substr $wide->('abcdef'), 0, -3);
    shortcut('strnone', header(0x0c), $text->('abcdef'));
    shortcut('strnone2', header(0x0c), $text->('abcdef'), "\5\0");
}

sub extra_data {
    my $block = sub { return pack 'V2a*', 8 + length $_[1], @_ };
    my $console = sub {
        return pack 'v8x8v2V2a64V25', 7, 0xf5, 80, 300, 80, 25, 10, 20, 8, 12, 0x36, 400, $_[0], 25, 0, 1, 1, 0, 50, 4, 0, 0,
            map { $_ * 0x10101 } 0 .. 15;
    };
    my $tracker = pack 'V2a16a*', 0x58, 0, 'machine-name', $guid . reverse($guid) . $guid x 2;
    my $icon = sub { return pack 'a260a520', latin($_[0]), utf16($_[1]) };
    shortcut('extra', header(), $block->(0xa0000002, $console->(utf16('Consolas'))), $block->(0xa0000003, $tracker),
        $block->(0xa0000004, pack 'V', 932), $block->(0xa0000001, $icon->('%windir%\\x.exe', "%windir%\\x\x{e9}.exe")),
        $block->(0xa0000005, "\0" x 8), $block->(0xa0000099, 'unknown data'), $block->(0x12345678, 'other data'),
        $block->(0x14, "\1\2\3\4"), $block->(0x10000, "\1\2\3\4"), $block->(0x20000, "\0" x 50), $end);
    shortcut('extracon', header(), $block->(0xa0000002, $console->('')), $end);
    shortcut('extranoend', header(), $block->(0xa0000003, $tracker));
    shortcut('extratrunc', header(), substr $block->(0xa0000003, $tracker), 0, -5);
    shortcut('extrasmall', header(), pack('V4', 8, 0xa0000003, 5, 0), $end);
    shortcut('extrasmall2', header(), pack('Va4Va3Va5', 8, 'abcd', 7, 'abc', 9, 'abcde'), $end);
    shortcut('overlay', header(), $end, 'some overlay');
    shortcut('padding', header(), $end, "\0" x 70000);
    shortcut('overlaybig', header(), $end, "\0" x 70000, 'x');
}

sub headers {
    shortcut('hdrlen', header(0, length => 0x60), '0123456789abcdefghij', $end);
    shortcut('hdrshort', header(0, length => 0x4b), $end);
    shortcut('hdrtrunc', header(0, length => 0x100), $end);
    shortcut('short', substr header(), 0, 0x4b);
    my @keys = (0x41, 0x230, 0x631, 0x770, 0x187, 0x90, 0x491, 0x05, 0x7ff, 0x100, 0x200);
    shortcut("hot$_", header(0, hot_key => $keys[$_], window => $_, attributes => 1 << $_ | 1 << $_ + 8), $end) foreach 0 .. $#keys;
    shortcut('flags', header(0x7ffff00), $end);
    shortcut('times', header(0, times => [ 0, 1, (1 << 63) + 5 ], size => 0xffffffff), $end);
}

sub internet_shortcuts {
    my $url = join "\r\n", '[InternetShortcut]', 'URL=http://example.org/a?b=c', 'Modified=20F06BA06D07BD014D', 'IconIndex=1',
        'ShowCommand=7', 'HotKey=1601', 'IconFile=C:\\x.ico', 'WorkingDirectory=C:\\', 'IDList=',
        '[{000214A0-0000-0000-C000-000000000046}]', 'Prop3=19,2', 'Roamed=-1', ' Author = me', 'BaseURL=x', '  Whatever=y z ',
        'nothing', 'Last=no newline';
    (my $lf = $url) =~ s/\r//g;
    put('lnk/a.url', $url);
    put('lnk/lf.url', $lf);
    put('lnk/b.url', "[S$url");
    put('lnk/c.url', "[x$url");
    put('lnk/mod.url', "[InternetShortcut]\r\nModified=xyz\r\nIconIndex=a\r\nURL=\r\nModified=" . '00' x 9 . "\r\n" . 'x' x 100 . "\r\n");
    put('lnk/short.url', "[InternetShortcut]\r\nURL=a\r\n");
}

1;
