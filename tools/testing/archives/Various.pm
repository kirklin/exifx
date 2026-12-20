# SPDX-License-Identifier: GPL-3.0-or-later
#
# RTF documents, torrents, captured network traffic, and disk images.

package Various;

use strict;
use warnings;
use Common;

sub write_files {
    rtf_files();
    torrents();
    captures();
    disk_images();
}

# RTF document
# Inputs: 0) information, 1) start of the document, 2) user-defined properties
sub rtf {
    my ($info, $head, $user) = @_;
    return '{\\rtf1' . ($head // '\\ansi\\ansicpg1252') . "\\deff0{\\fonttbl;}\n{\\info$info}" .
        (defined $user ? "{\\*\\userprops $user}" : '') . 'text}';
}

sub rtf_files {
    my $put = sub { put("rtf/$_[0].rtf", $_[1]) };
    my $info = <<'END';
{\title A title \u233?with \'e9 and \{braces\} \\ backslash}{\subject multi\
line\par next\tab tab}{\author J\'f6rg}{\*\copyright \'a9 2020}{\company X}{\operator op}{\keywords a, b}{\doccomm c \emdash  d\endash e}
{\creatim\yr2020\mo5\dy17\hr13\min45\sec11}{\revtim\yr2021}{\printim\yr2021\mo1\dy2\hr3\min4}{\buptim\yr1999\mo12\dy31 \foo5}
{\edmins 75}{\nofpages 3}{\nofwords 100}{\nofchars 500}{\nofcharsws 599}{\version2}{\vern12345}{\id77}{\custom Something}{\hlinkbase http://x}
END
    $put->('full', rtf($info));
    $put->($_, rtf($info, "\\$_")) foreach qw(mac pc pca ansi foo);
    $put->('cp' . ($_ || 'none'), rtf($info, "\\ansi\\ansicpg$_")) foreach 1250, 1251, 932, 65001, 999, '', 437, 850, 10000;
    # characters: \uc is the number of bytes after each one for programs that don't know Unicode
    $put->('uc', rtf('{\title \uc0\u8364 x\uc2\u8364 ab\uc1\u8364?y\u8364\par z\u8364\\\'41w\uc3\u8364 a\\\'41\{v}' .
        '{\author \u-10179?\u-8704?end}{\subject \u8364}{\keywords \u8364 }{\comment \uc4\u8364 ab}'));
    $put->('uc2', rtf('{\title \uc\u8364 x}{\author \uc-1\u8364 xyz}{\subject \u99999?a}{\keywords \u65?\u66 \u67?}{\comment \uc40000\u65 a}'));
    $put->('esc', rtf('{\title \\\'}{\author \\\'4}{\subject \\\'zz x}{\keywords a\~b\_c\-d\*e}{\comment end\\\\}' .
        '{\category \lquote q\rquote \ldblquote r\rdblquote \bullet s\unknown t\unknown5 u}'));
    $put->('nl', rtf("{\\title one\ntwo\r\nthree\\par\nfour\\\nfive\\b0\r\nsix}{\\author plain\ntext}{\\subject \\\r\nx}"));
    $put->('nested', rtf('{\title a {\b bold} c}{\author {\*\foo bar} x}{\subject \\\\{x\\\\}}'));
    $put->('unterm', '{\rtf1\ansi{\info{\title abc');
    $put->('unterm2', '{\rtf1\ansi{\info{\title abc}{\author x \}');
    $put->('user', rtf('{\title x}', undef, '{\propname my prop name}\proptype30{\staticval value 1}{\linkval b}' .
        '{\propname other-1_\\\'e9}\proptype3{\staticval 5}{\propname ???}{\staticval none}{\staticval again}'));
    $put->('user2', rtf('{\title x}', undef, '{{\propname a}\proptype30{\staticval b}}{\propname title}\proptype30{\staticval T}{\staticval U}'));
    $put->('userunterm', '{\rtf1\ansi{\info{\title x}}{\*\userprops {\propname a');
    $put->('usernoinfo', '{\rtf1\ansi {\*\userprops {\propname a}\proptype30{\staticval b}}}');
    $put->('usernl', "{\\rtf1\\ansi {\n\\*\r\\userprops\n{\n\\propname a}\\proptype30{\r\\staticval b}}}");
    # (names that ExifTool uses in its tables)
    $put->('special', '{\rtf1\ansi{\info{\GROUPS g}{\FORMAT int8u}{\VARS v}{\PRIORITY 0}{\title t}}{\*\userprops{\propname NOTES}' .
        '\proptype30{\staticval a}{\propname GROUPS}\proptype30{\staticval b}{\propname Format}{\staticval c}}}');
    # information in other places: the file is read in blocks of 64 kB
    $put->('two', rtf('{\title x}') . ' ' x 70000 . rtf('{\title y}{\author z}'));
    $put->("split$_", '{\rtf1\ansi' . 'x' x (65524 - $_) . '{\info{\title late}}}') foreach 0 .. 7, 9;
    $put->('big', rtf('{\title ' . 'long ' x 20000 . '}{\author after}'));
    $put->('bigesc', rtf('{\title ' . 'x' x 65483 . '\\' x 9 . '} tail}{\author after}'));
    $put->('leadnl', "\n\r{\n\\rtf1\\ansi{\\info {\\title x}}}");
    $put->('noinfo', '{\rtf1\ansi nothing}');
    $put->('notrtf', '{\rtfa1\ansi nothing}');
    $put->('tiny', '{\rtf1');
    $put->('infofmt', '{\rtf1\ansi{\infofoo x}{\info1{\title x}}}');
    $put->('dates', rtf('{\creatim\yr0\mo0\dy0}{\revtim}{\printim\yr12345678901\mo5}{\buptim\yr-5\mo-3\dy7}'));
    $put->('id', rtf('{\title }{\author\b0 }{\1abc x}{\Title upper}{\title second}'));
}

# Value in a torrent: numbers are references, and dictionaries are lists of keys and values in a
# reference to a reference
sub bencoded {
    my $value = shift;
    my $type = ref $value or return length($value) . ":$value";
    return "i${$value}e" if $type eq 'SCALAR';
    return 'l' . join('', map { bencoded($_) } @$value) . 'e' if $type eq 'ARRAY';
    return 'd' . join('', map { bencoded($_) } @$$value) . 'e';
}
sub dictionary { return \[ @_ ] }

sub torrents {
    my $put = sub { put("torrent/$_[0].torrent", $_[1]) };
    my @info = (length => \1234, name => 'file.txt', 'piece length' => \16384, pieces => random(1, 40), private => \1, md5sum => 'abc');
    my @start = (announce => 'http://tracker/', 'announce-list' => [ [ 'http://a/', 'http://b/' ], [ 'http://c/' ] ],
        comment => utf8("c\x{f6}mment \x{20ac}"), 'created by' => 'me', 'creation date' => \1600000000, encoding => 'UTF-8');
    # a torrent with more values
    my $with = sub { return bencoded(dictionary(@start, info => dictionary(@info), @_)) };
    my $files = sub { return bencoded(dictionary(@start, info => dictionary(files => [ @{$_[0]} ], @_[1 .. $#_]))) };
    $put->('one', $with->());
    $put->('junk', $with->() . 'junk after');
    $put->('multi', $files->([ dictionary(length => \1, path => [ 'a', 'b.txt' ]),
        dictionary(length => \2, path => [ 'c.txt' ], md5sum => 'x', attr => 'p'),
        dictionary(length => \3, path => [ 'd', "\xc3\xa9", 'f' ]) ], name => 'dir', 'piece length' => \1, pieces => 'x' x 20));
    $put->('other', $with->('zz top' => \1, x => \5, '1abc' => 'digit', 'url-list' => [ 'u1', 'u2' ], url => '',
        nodes => [ [ 'h', \1 ], [ 'i', \2 ] ], dict => dictionary(a => \1, b => [ \1, \2, [ \3, \4 ] ], 'c d' => dictionary(e => 'f')),
        empty => [], emptyd => dictionary(), 'v 1 1' => [ \7, \8 ]));
    $put->('lists', $with->(a1b1c => [ [ \1, \2 ], [ \3, [ \4, \5 ] ], [] ], q => [ [ [ \1 ] ] ], r => [ [], [], \5 ], l9 => [ \1, \2 ],
        ld => [ dictionary(k1 => [ \1, \2 ]), dictionary(k1 => \3, m => dictionary(n => [ \4 ])) ], '#tag#' => [ \1, \2 ]));
    $put->('bin', $with->(bin => "\xff\xfe", long => 'x' x 257, len256 => 'y' x 256, ctl => "a\nb", tab => "a\tb", utf => "z\xc3\xa9",
        nul => "a\0b", longutf => "\xc3\xa9" x 200, cut => "abc\xc3", list => [ "\xff", 'a' ]));
    $put->('binkey', bencoded(dictionary("\xff\xfe\xfd" => 'a', @start)));
    $put->('binkey2', bencoded(dictionary(announce => 'a', "\xff\xfe\xfd" => 'b', 'k' x 300 => \5, zz => 'c')));
    # (names that ExifTool uses in its tables)
    $put->('special', $with->(NOTES => 'n', GROUPS => \5, PROCESS_PROC => 'x', VARS => dictionary(a => \1), FORMAT => 'int8u',
        TABLE_NAME => 'q', PRIORITY => \0));
    $put->('binpath', $files->([ dictionary(length => \1, path => [ "\xff\xff", 'b' ]), dictionary(path => 'str'), dictionary(path => []),
        dictionary(path => [ [ 'x', 'y' ], dictionary(a => \1), \5 ]) ], name => [ \1, \2 ]));
    $put->('order', bencoded(dictionary(info => dictionary(@info), announce => 'x', B => \1, a => \2, Announce => \3)));
    $put->("p$_", $with->(pieces => random($_, $_), x => 'after', y => [ \1, \2 ])) foreach 65400, 65536, 65545, 70000, 131072;
    $put->('manyfiles', $files->([ map { dictionary(length => \"$_", path => [ "dir$_", 'x' x ($_ % 50) ]) } 0 .. 1500 ], name => 'n'));
    # numbers, and unusual or damaged structures
    my $a = 'd8:announce1:a';
    $put->('int64', $a . join('', map { my $key = "k$_"; length($key) . ":${key}i1" . '0' x $_ . 'e' } 1 .. 24) . 'e');
    my %data = (
        dup => "d8:announce1:a8:announce1:be", noinfo => 'd8:announce0:4:infoi0ee', notdict => 'li1ei2ee', notdict2 => '5:hello',
        info => 'd4:infoi5ee', infostr => 'd4:info3:abc10:created by3:xyze', negint => "${a}1:bi-5e1:ci-0e1:di007e1:ei99999999999999999999ee",
        badint => "${a}1:bi5x1:ci1ee", badint2 => "${a}1:bie1:ci1ee", badkey => 'd8:announce1:ali1ee1:be', badkey2 => 'd8:announce1:adee',
        intkey => 'd8:announce1:ai5e3:abce', badfmt => "${a}1:bx1:c1:de", badfmt2 => "${a}1:b5xe", trunc => "${a}1:b500:abc",
        truncbig => "${a}1:b20000000:abc", noend => "${a}1:b1:c", nokey => "${a}1:be1:ce", nl => "${a}1:b1:c\n1:d1:ee",
        # (the position after these strings doesn't fit in 64 bits, or is negative)
        (map { ("long$_" => "${a}1:b${_}:abc1:ci5ee") } '18446744073709551516', '18446744073709551616', '9223372036854775807',
            '99999999999999999999999'), "longkey" => "${a}18446744073709551516:abci5ee",
        longint => "${a}1:bi" . '1' x 100 . 'e1:c1:de', deep => "${a}1:b" . 'l' x 60 . 'i1e' . 'e' x 60 . '1:ci5ee',
        deepd => "${a}1:b" . 'd1:x' x 50 . 'i1e' . 'e' x 50 . '1:ci5ee', bom => "\xef\xbb\xbf${a}e",
    );
    $put->($_, $data{$_}) foreach sort keys %data;
}

# File of tcpdump
# Inputs: 0) byte order: < or >, 1-N) nano => 1 for nanoseconds, link, version and time
sub pcap {
    my ($end, %o) = (shift, link => 1, version => [ 2, 4 ], time => [ 1600000000, 123456 ], @_);
    return pack "(LS2L4L4)${end}x100", $o{nano} ? 0xa1b23c4d : 0xa1b2c3d4, @{$o{version}}, 0, 0, 65535, $o{link}, @{$o{time}}, 100, 100;
}

# File of Wireshark
# Inputs: 0) byte order, 1-N) section and interface: lists of options (number and data), time => high and low half,
#         or undef for no packet, interfaces => number of them, more => other blocks, and version
sub pcapng {
    my ($end, %o) = (shift, section => [], interface => [], time => [ 0x5b, 0xb0000000 ], interfaces => 1, more => '',
        version => [ 1, 0 ], @_);
    my $block = sub { my $size = 12 + length $_[1]; pack("(L2)$end", $_[0], $size) . $_[1] . pack "L$end", $size };
    my $options = sub { join('', map { pack("(S2)$end", $$_[0], length $$_[1]) . pad($$_[1], 4) } @{$_[0]}) . "\0" x 4 };
    my $out = $block->(0x0a0d0d0a, pack("(LS2q)$end", 0x1a2b3c4d, @{$o{version}}, -1) . $options->($o{section}));
    $out .= $block->(1, pack("(S2L)$end", 1, 0, 65535) . $options->($o{interface})) foreach 1 .. $o{interfaces};
    $out .= $o{more};
    $out .= $block->(6, pack("(L5)$end", 0, @{$o{time}}, 60, 60) . "\0" x 64) if $o{time};
    return $out;
}

# File of the network monitor of Windows
# Inputs: 0-N) link, time, comment, and other values for its position
sub netmon {
    my %o = (link => 1, time => [ 2020, 5, 0, 17, 13, 45, 11, 123 ], comment => "A comment\0", pos => 60, @_);
    return pack 'a4C2v9x16V2x12a*', 'GMBU', 0, 2, $o{link}, @{$o{time}}, $o{pos}, length $o{comment}, $o{comment};
}

sub captures {
    my $put = sub { put("pcap/$_[0]", $_[1]) };
    $put->('le.pcap', pcap('<'));
    $put->('be.pcap', pcap('>'));
    $put->('nle.pcap', pcap('<', nano => 1, time => [ 1600000000, 123456789 ]));
    $put->('nbe.pcap', pcap('>', nano => 1, link => 113, time => [ 1600000000, 999999999 ]));
    $put->('link.pcap', pcap('<', link => 9999));
    $put->('link2.pcap', pcap('>', link => 0x10001));
    $put->('ver.pcap', pcap('<', version => [ 2, 300 ]));
    $put->("short$_.pcap", substr pcap('<'), 0, $_) foreach 23, 24, 28;
    $put->('unanchored.pcap', 'abcd' . substr(pcap('<'), 0, 12) . "\0" x 40);
    my $section = [ [ 1, 'a comment' ], [ 2, 'x86' ], [ 3, 'Linux' ], [ 4, 'Dumpcap' ], [ 77, 'unknown' ] ];
    my $resolution = [ 9, "\6" ];
    $put->('full.pcapng', pcapng('<', section => $section, interface => [ [ 2, 'eth0' ], [ 3, 'desc' ], [ 4, "\xc0\xa8\1\1\xff\xff\xff\0" ],
        [ 5, pack 'C*', 0 .. 16 ], [ 6, "\0" x 6 ], [ 7, "\0" x 8 ], [ 8, pack 'Q<', 10**9 ], [ 9, "\x09" ], [ 10, "\0\0\0\1" ],
        [ 11, "\0tcp" ], [ 12, 'Linux 5' ], [ 13, "\4" ], [ 14, pack 'Q<', 100 ], [ 15, 'hw' ], [ 16, pack 'Q<', 5 ], [ 17, pack 'Q<', 6 ],
        [ 99, 'other' ], [ 2, '' ] ]));
    $put->('be.pcapng', pcapng('>', section => $section, interface => [ $resolution, [ 14, pack 'q>', -5 ], [ 2, 'en0' ] ]));
    $put->('plain.pcapng', pcapng('<'));
    $put->('res2.pcapng', pcapng('<', interface => [ [ 9, "\x94" ] ]));
    $put->('res0.pcapng', pcapng('<', interface => [ [ 9, "\0" ] ]));
    $put->('if2.pcapng', pcapng('<', interface => [ [ 2, 'eth0' ], $resolution ], interfaces => 2));
    $put->('noepd.pcapng', pcapng('<', interface => [ $resolution ], time => undef));
    $put->('block.pcapng', pcapng('<', interface => [ $resolution ], more => pack 'V3', 5, 12, 12));
    $put->('optbad.pcapng', substr pcapng('<', section => [ [ 2, 'x' x 40 ] ]), 0, 50);
    $put->('optbad2.pcapng', substr pcapng('<', section => $section, interface => [ [ 2, 'x' x 40 ] ]), 0, -150);
    $put->('ver.pcapng', pcapng('<', version => [ 1, 2 ]));
    $put->('short.pcapng', substr pcapng('<'), 0, 26);
    $put->('nolen.pcapng', pcapng('<', section => [ [ 1, '' ], [ 2, 'a' ], [ 3, 'abc' ] ]));
    $put->('one.cap', netmon());
    $put->('link.cap', netmon(link => 4));
    $put->('long.cap', netmon(comment => 'x' x 1024));
    $put->('none.cap', netmon(comment => ''));
    $put->('pos.cap', netmon(pos => 5000));
    $put->('short.cap', substr netmon(), 0, 44);
    $put->('zero.cap', netmon(time => [ (0) x 8 ]));
}

# Descriptor of a disk image
# Inputs: 0) its type, 1-N) system, volume, blocks, block_size, root => date of the root directory,
#         texts => other values for some of the texts, dates => the same for the dates
sub descriptor {
    my ($type, %o) = @_;
    my $data = pack 'Ca6x2041', $type, "CD001\1";
    return changed($data, 7, pack 'a32A32', 'EL TORITO SPECIFICATION', 'boot id') if $type == 0;
    return $data unless $type == 1 or $type == 2;
    my $both = sub { my ($format, $n) = @_; pack "$format<$format>", $n, $n };
    my @texts = map { $o{texts}{$_} // "TEXT $_" } 0 .. 6;
    my @dates = map { $o{dates}{$_} // "2020051713451${_}00" . chr($_ * 4) } 0 .. 3;
    return changed($data, 8, pack('A32A32', $o{system} // 'LINUX', $o{volume} // 'MY_VOLUME'), 80, $both->('L', $o{blocks} // 1000),
        120, $both->('S', 1) x 2 . $both->('S', $o{block_size} // 2048),
        156, "\x22\0" . $both->('L', 20) . $both->('L', 2048) . pack('C7', @{$o{root} || [ 120, 5, 17, 13, 45, 11, 0 ]}) . "\2\0\0" .
            $both->('S', 1) . "\1\0",
        190, pack('A128A128A128A128A38A36A37', @texts), 813, join('', @dates) . "\1");
}

sub disk_images {
    my $put = sub { my $name = shift; put("iso/$name.iso", join '', "\0" x 32768, @_) };
    my $end = descriptor(255);
    $put->('std', descriptor(1), $end);
    $put->('boot', descriptor(0), descriptor(1), descriptor(2, volume => utf16be('My Volume')), $end);
    $put->('part', descriptor(1), descriptor(3), $end, descriptor(1, volume => 'AFTER'));
    $put->('noend', descriptor(1));
    $put->('trunc', descriptor(1), substr descriptor(2), 0, 2047);
    $put->('end', $end);
    $put->('type4', descriptor(1), descriptor(4), descriptor(1, volume => 'AFTER'));
    $put->('none', descriptor(4));
    $put->('short', "\1CD001");
    put('iso/tiny.iso', "\0" x 100);
    $put->('dates', descriptor(1, root => [ (0) x 7 ], dates => { 0 => '0' x 16 . "\0", 1 => "2020051713451199\xf0", 2 => "\0" x 17,
        3 => "2020051713451100\x14" }), $end);
    $put->('dates2', descriptor(1, root => [ 255, 13, 32, 25, 61, 61, 0xe4 ], dates => { 0 => ' ' x 17, 1 => 'garbage garbage!!' }), $end);
    $put->('text', descriptor(1, system => " lead\0 \0", volume => "\xe9t\xe9", blocks => 0xffffffff, block_size => 65535,
        texts => { 0 => '', 1 => "\0" x 128, 4 => '_COPYRIGHT.TXT;1' }), $end);
    $put->('udf', descriptor(1), $end, map { pack 'a2048', "\0$_\1" } 'BEA01', 'NSR02');
}

1;
