# SPDX-License-Identifier: GPL-3.0-or-later
#
# Fonts: names in all encodings and languages, collections, web fonts, PostScript fonts and their
# metrics, and damaged files of all kinds.

package Fonts;

use strict;
use warnings;
use utf8;
use Compress::Zlib qw(compress);
use Encode qw(encode);
use Common;

sub write_files {
    name_tables();
    collections();
    woff_files();
    woff2_files();
    metrics();
    postscript_fonts();
}

# Names: platform, encoding, language, ID of the name, and the bytes
my @windows = map { [ 3, 1, 0x409, $$_[0], utf16be($$_[1]) ] } [ 0, 'Copyright © 2020' ], [ 1, 'Test Font' ], [ 2, 'Regular' ],
    [ 4, 'Test Font Regular' ], [ 5, 'Version 1.0' ], [ 6, 'TestFont' ];
my @mac = (
    [ 1, 0, 0, 0, "Copyright \xa9 2020" ], [ 1, 0, 0, 1, 'Test Font' ], [ 1, 0, 1, 1, encode('MacRoman', 'Fonte démo') ],
    [ 1, 1, 11, 1, encode('shiftjis', 'テスト') ], [ 1, 32, 0, 3, "uninterpreted \xff" ], [ 1, 99, 0, 4, 'unknown enc' ],
    [ 1, 98, 200, 5, 'unknown enc 2' ], [ 1, 7, 32, 7, encode('MacCyrillic', 'Тест') ], [ 1, 2, 19, 8, encode('big5-eten', '測試') ],
);
my @languages = (
    [ 3, 1, 0x40c, 1, utf16be('Police') ], [ 3, 1, 0x411, 1, utf16be('フォント') ], [ 3, 1, 0x804, 2, utf16be('常规') ],
    [ 3, 1, 0x809, 2, utf16be('UK') ], [ 3, 1, 0x1234, 3, utf16be('unknown language') ], [ 3, 0, 0x409, 4, utf16be('sym') ],
    [ 3, 10, 0x409, 5, utf16be("\x{1f600} ucs4?") ], [ 3, 2, 0x411, 9, encode('shiftjis', 'テスト') ],
    [ 3, 3, 0x804, 10, encode('gbk', '测试') ], [ 3, 4, 0x404, 11, encode('big5-eten', '測試') ],
    [ 3, 5, 0x412, 12, encode('euc-kr', '한국') ], [ 3, 6, 0x412, 13, encode('johab', '한국') ], [ 3, 7, 0x409, 14, utf16be('enc 7') ],
    [ 0, 3, 0, 16, utf16be('Unicode BMP') ], [ 0, 4, 0, 17, utf16be("Full \x{1f600}") ], [ 0, 5, 0, 18, utf16be('variation') ],
    [ 0, 0, 5, 19, utf16be('Sample text') ], [ 2, 1, 0, 20, utf16be('ISO') ], [ 4, 0, 0, 21, 'custom' ], [ 5, 0, 0, 22, 'platform 5' ],
    [ 3, 1, 0x409, 25, utf16be('variations prefix') ], [ 3, 1, 0x409, 99, utf16be('unknown name') ],
    [ 3, 1, 0x409, 256, utf16be('Font feature') ], [ 3, 1, 0x409, 23, '' ], [ 3, 1, 0x409, 24, utf16be("a\0b") ],
);

# Table with names
# Inputs: 0) names, 1-N) tags => languages that the names refer to, format, count and start: other
#         values than the right ones
sub name_table {
    my ($names, %o) = @_;
    my ($entries, $strings, $tags) = ('', '', '');
    foreach (@$names) {
        $entries .= pack 'n6', @$_[0 .. 3], length $$_[4], length $strings;
        $strings .= $$_[4];
    }
    if ($o{tags}) {
        $tags = pack 'n', scalar @{$o{tags}};
        foreach (map { ref $_ ? $$_ : utf16be($_) } @{$o{tags}}) {
            $tags .= pack 'n2', length $_, length $strings;
            $strings .= $_;
        }
    }
    my $start = $o{start} // 6 + length $entries . $tags;
    return pack('n3', $o{format} // 0, $o{count} // scalar @$names, $start) . $entries . $tags . $strings;
}

sub names { return [ name => name_table(@_) ] }

# TrueType or OpenType font
# Inputs: 0) list of tables (name and data), 1-N) type, count => number of tables, base => position in the file
sub font {
    my ($tables, %o) = @_;
    my $pos = ($o{base} // 0) + 12 + 16 * @$tables;
    my ($dir, $data) = ('', '');
    foreach (@$tables) {
        $dir .= pack 'a4N3', $$_[0], 0, $pos + length $data, length $$_[1];
        $data .= pad($$_[1], 4);
    }
    return pack('a4nx6', $o{type} // "\0\1\0\0", $o{count} // scalar @$tables) . $dir . $data;
}

my @other = ([ cmap => "\0" x 20 ], [ head => "\0" x 54 ]);
my $c2pa = [ C2PA => pack 'x20Na4x8', 16, 'jumb' ];

sub name_tables {
    my $put = sub { my ($name, @args) = @_; put("font/$name.ttf", font(@args)) };
    $put->('win', [ @other, names(\@windows) ]);
    $put->('mac', [ @other, names(\@mac) ], type => 'true');
    $put->('langs', [ names(\@languages), @other ]);
    put('font/langs.otf', font([ names([ @languages, @mac ]), @other ], type => 'OTTO'));
    $put->('typ1', [ names(\@windows) ], type => 'typ1');
    # languages that are given as text
    my @tagged = ([ 3, 1, 0x8000, 1, utf16be('Klingon') ], [ 3, 1, 0x8001, 1, utf16be('Second') ],
        [ 3, 1, 0x8002, 2, utf16be('Third') ], [ 0, 3, 0x8000, 3, utf16be('id') ]);
    my $tags = sub { return name_table(\@tagged, format => 1, tags => [ @_ ]) };
    my $odd = 'abc';
    $put->('langtag', [ [ name => $tags->('x-klingon', 'de-CH-1901', 'fr!') ] ]);
    $put->('langtagbad', [ [ name => $tags->('tlh', \$odd, 'fr') ] ]);
    $put->('langtaglong', [ [ name => $tags->('tlh', 'x' x 21, 'fr') ] ]);
    $put->('langtagempty', [ [ name => $tags->('tlh', '', 'fr') ] ]);
    $put->('langtagnone', [ [ name => $tags->() ] ]);
    $put->('langtagfmt0', [ names(\@tagged, tags => [ 'tlh', 'de', 'fr' ]) ]);
    $put->('langtagpast', [ [ name => substr $tags->('tlh', 'de', 'fr'), 0, -4 ] ]);
    $put->('langtagcnt', [ [ name => substr $tags->('tlh'), 0, -60 ] ]);
    # damaged tables
    $put->('truncname', [ names(\@windows, count => 60) ]);
    $put->('badstr', [ names(\@windows, start => 20) ]);
    $put->('badstr2', [ names(\@windows, start => 5000) ]);
    $put->('strpast', [ [ name => substr name_table(\@windows), 0, -20 ] ]);
    $put->('nonames', [ [ name => name_table([]) . "\0" x 4 ] ]);
    $put->('shortname', [ [ name => "\0" x 4 ] ]);
    $put->('c2pa', [ $c2pa, names(\@windows) ]);
    $put->('weird', [ [ "a\1\xffz", "\0" x 9 ], names(\@windows), [ zzzz => 'abc' ] ]);
    $put->('twonames', [ names(\@windows), names(\@mac) ]);
    $put->('notables', []);
    $put->('manytables', [ names(\@windows) ], count => 0x200);
    put('font/trunctables.ttf', substr font([ names(\@windows) ], count => 100), 0, 200);
    put('font/readerr.ttf', substr font([ @other, names(\@windows) ]), 0, -100);
    put('font/short.ttf', substr font([ names(\@windows) ]), 0, 11);
}

sub collections {
    # Inputs: 0) name, 1) functions that return a font for its position, 2) version, 3) number of fonts
    my $put = sub {
        my ($name, $fonts, $version, $count) = @_;
        my $pos = 12 + 4 * @$fonts;
        my ($head, $data) = ('', '');
        foreach (@$fonts) {
            my $start = $pos + length $data;
            $head .= pack 'N', $start;
            $data .= $_->($start);
        }
        put("font/$name.ttc", pack('a4n2N', 'ttcf', $version // 1, 0, $count // scalar @$fonts) . $head . $data);
    };
    my ($windows, $mac, $languages) = map { my $names = $_; sub { font([ names($names) ], base => $_[0]) } } \(@windows, @mac, @languages);
    $put->('two', [ $windows, sub { font([ names(\@mac) ], type => 'OTTO', base => $_[0]) } ]);
    $put->('ver2', [ ($languages) x 3 ], 2);
    $put->('bad', [ $windows, sub { "\0" x 20 }, $mac ]);
    $put->('many', [ $windows ], 1, 256);
    $put->('trunc', [ $windows ], 1, 200);
}

# Information about a web font
my $xml = utf8(<<'END');
<?xml version="1.0" encoding="UTF-8"?>
<metadata version="1.0">
 <uniqueid id="org.example.font" />
 <vendor name="Example &amp; Co" url="http://example.org" dir="ltr" class="v"/>
 <credits><credit name="Jane" url="http://j.example" role="Lead" dir="ltr" class="c"/><credit name="Joe" role="Contributor"/></credits>
 <description url="http://example.org/d"><text xml:lang="en">A font</text><text xml:lang="de">Eine Schrift ü</text></description>
 <license url="http://example.org/l" id="L-1"><text xml:lang="en">Free</text></license>
 <copyright><text>© 2020</text></copyright><trademark><text xml:lang="en">TM</text></trademark>
 <licensee name="Bob" dir="ltr" class="x"/>
 <extension id="ext1"><name xml:lang="en">Ext</name><item id="i1"><name>n1</name><value>v1</value></item>
 <item><name>n2</name><value>v2</value></item></extension>
 <other foo="bar">text</other>
</metadata>
END

# Fields for the metadata in the header of a web font
# Inputs: 0) compressed metadata, 1) its position, 2) size without compression, 3) other compressed size
sub metadata_fields {
    my ($packed, $pos, $size, $length) = @_;
    return pack 'N5', length $packed ? $pos : 0, $length // length $packed, $size, 0, 0;
}

# WOFF file
# Inputs: 0) list of tables, 1-N) meta => metadata, packed_meta => compressed metadata, meta_size =>
#         wrong size of it, stored => 1 for no compression, raw => compressed data for some tables
sub woff {
    my ($tables, %o) = @_;
    my $pos = 44 + 20 * @$tables;
    my ($dir, $data) = ('', '');
    foreach (@$tables) {
        my ($name, $table) = @$_;
        my $packed = $o{stored} ? $table : compress($table);
        $packed = $table if length $packed >= length $table;
        $packed = $o{raw}{$name} if $o{raw} and $o{raw}{$name};
        $dir .= pack 'a4N4', $name, $pos + length $data, length $packed, length $table, 0;
        $data .= pad($packed, 4);
    }
    my $meta = $o{packed_meta} // (defined $o{meta} ? compress($o{meta}) : '');
    return pack('a4a4Nn2Nn2', 'wOFF', "\0\1\0\0", 0, scalar @$tables, 0, 0, 1, 2) .
        metadata_fields($meta, $pos + length $data, length($o{meta} // 'x'), $o{meta_size}) . $dir . $data . $meta;
}

sub woff_files {
    my $put = sub { my ($name, @args) = @_; put("font/$name.woff", woff(@args)) };
    my @tables = (@other, names(\@windows));
    my $names = [ names(\@windows) ];
    $put->('win', \@tables);
    $put->('meta', \@tables, meta => $xml);
    $put->('nocomp', [ @$names, @other ], meta => $xml, stored => 1);
    $put->('badmeta', $names, packed_meta => 'not zlib');
    $put->('truncmeta', $names, packed_meta => substr compress($xml), 0, -20);
    $put->('metalen', $names, meta => $xml, meta_size => 100000);
    $put->('metaraw', $names, packed_meta => compress('<metadata><vendor name="x"/>'));
    $put->('metanoxml', $names, packed_meta => compress('just text'));
    $put->('badname', \@tables, meta => $xml, raw => { name => 'garbage garbage' });
    $put->('badhead', \@tables, meta => $xml, raw => { head => 'garbage garbage' });
    $put->('c2pa', [ $c2pa, names(\@languages) ]);
    $put->('truncnames', [ names(\@windows, count => 60), @$names ], meta => $xml);
    put('font/entry.woff', substr woff(\@tables, meta => $xml), 0, 170);
    put('font/dir.woff', substr woff(\@tables, meta => $xml), 0, 80);
    put('font/short.woff', substr woff([]), 0, 47);
}

# Brotli stream without compression
sub brotli {
    my $data = shift;
    return $data eq '' ? "\6" : substr(pack('V', length($data) - 1 << 4 | 1 << 20), 0, 3) . $data . "\3";
}

# Number in 7-bit bytes, the highest first
sub base128 {
    my $n = shift;
    my $out = chr($n & 0x7f);
    $out = chr($n & 0x7f | 0x80) . $out while $n >>= 7;
    return $out;
}

# WOFF2 file
# Inputs: 0) list of tables, 1-N) meta, packed_meta and meta_size as for woff(); flags => for some
#         tables, fonts => directory of a collection, dir => other directory, packed => compressed
#         data, size => wrong size of it
sub woff2 {
    my ($tables, %o) = @_;
    my @known = ('cmap', 'head', 'hhea', 'hmtx', 'maxp', 'name', 'OS/2', 'post', 'cvt ', 'fpgm', 'glyf', 'loca');
    my %known = map { $known[$_] => $_ } 0 .. $#known;
    my ($dir, $data) = ('', '');
    foreach (@$tables) {
        my ($name, $table) = @$_;
        my $flags = ($o{flags}{$name} // 0) << 6;
        $dir .= (defined $known{$name} ? chr($known{$name} | $flags) : chr(63 | $flags) . $name) . base128(length $table);
        # (there is another size if the table has been transformed)
        $dir .= base128(length $table) if ($name =~ /^(glyf|loca)$/ xor $flags);
        $data .= $table;
    }
    my $packed = $o{packed} // brotli($data);
    my $meta = $o{packed_meta} // (defined $o{meta} ? brotli($o{meta}) : '');
    my $body = pad(($o{dir} // $dir) . ($o{fonts} // '') . $packed, 4);
    return pack('a4a4Nn2N2n2', 'wOF2', $o{fonts} ? 'ttcf' : "\0\1\0\0", 0, scalar @$tables, 0, 0, $o{size} // length $packed, 1, 0) .
        metadata_fields($meta, 48 + length $body, length($o{meta} // 'x'), $o{meta_size}) . $body . $meta;
}

sub woff2_files {
    my $put = sub { my ($name, @args) = @_; put("font/$name.woff2", woff2(@args)) };
    my @glyphs = ([ glyf => random(1, 50) ], [ loca => "\0" x 10 ]);
    my @tables = (@other, @glyphs, names(\@windows));
    my $names = [ names(\@windows) ];
    my @first = (@$names, @other);
    $put->('win', \@tables);
    $put->('meta', [ @other, names(\@languages), @glyphs ], meta => $xml);
    $put->('custom', [ [ abcd => "\0" x 300 ], @$names, $c2pa ]);
    $put->('flags', \@tables, meta => $xml, flags => { glyf => 3, loca => 3, head => 1 });
    $put->('nameflag', \@first, meta => $xml, flags => { name => 1 });
    $put->('comp', $names, meta => $xml, packed => "\xff" x 30);
    $put->('compsize', $names, meta => $xml, size => 100000);
    $put->('badmeta', $names, packed_meta => "\xff" x 5);
    $put->('metalen', $names, meta => $xml, meta_size => 100000);
    # numbers of fonts and tables in a collection
    my $version = "\0\1\0\0";
    $put->('coll', \@first, meta => $xml, fonts => "$version\1$version\0\1\0\0\3");
    $put->('collnum', \@first, meta => $xml, fonts => "$version\xfd\0\2" . $version x 2 . "\xfe\1\xff\2");
    $put->('collnum2', \@first, meta => $xml, fonts => "$version\2" . $version x 2 . "\xfd\1\1\xfe\1");
    put('font/collbad.woff2', substr woff2($names, meta => $xml, fonts => "$version\xff"), 0, 62);
    put('font/collcut.woff2', substr woff2($names, meta => $xml, fonts => "$version\2$version\1\xfe", packed => '', size => 5), 0, 60);
    # directories that are damaged, or have unusual numbers
    put('font/baddir.woff2', substr woff2($names, meta => $xml, dir => "\5\x80\1"), 0, 60);
    $put->('baddir2', $names, meta => $xml, dir => "\5\xff\xff\xff\xff\xff\1");
    put('font/truncdir.woff2', substr woff2([ (@$names) x 100 ], meta => $xml), 0, 51);
    $put->('len', [ [ head => "\0" x 20 ], @$names ], meta => $xml, dir => "\1\x14\5" . base128(4000));
    # (tables behind the end of the data)
    $put->('behind', [ [ head => "\0" x 20 ], @$names ], meta => $xml, dir => "\1" . base128(4000) . "\5\x14\x4a\1\x14\5\x14",
        flags => {});
    $put->('longlen', $names, meta => $xml, dir => "\5\x81\x80\x80\x80\x80\1");
    $put->('longlen2', $names, meta => $xml, dir => "\5\x81\x80\x80\x80\1");
}

sub metrics {
    (my $afm = image('Font.afm')) =~ s/\r\n?/\n/g;
    foreach ([ crlf => "\r\n" ], [ cr => "\r" ], [ lfcr => "\n\r" ]) {
        my ($name, $end) = @$_;
        (my $text = $afm) =~ s/\n/$end/g;
        put("font/$name.afm", $text);
    }
    put('font/comp.acfm', <<'END');
StartCompFontMetrics 4.0
Comment one
Comment two (2)
FontName (Foo Bar)
Comment Creation Date: Today
Weight Bold
UnknownThing 5
Version 1.2
StartDirection 0
StartCharMetrics 5
Notice no
END
    put('font/master.amfm', "StartMasterFontMetrics 4.1\nCreation Date nothing\nNotice (c) all\nFontName\nVersion\t\t2 \nComment last\n");
    put('font/noeol.afm', 'StartFontMetrics 2.0 ' . 'x' x 300 . "\nVersion 1\n");
    put('font/oneline.afm', 'StartFontMetrics 2.0');
    # Windows metrics: the name of the device is at the first of these positions
    my $pfm = image('Font.pfm');
    my $device = unpack 'x101V', $pfm;
    my %change = (lower => [ $device, "postscript\0" ], dev => [ $device, "Something\0\0" ], size => [ 2, pack 'V', 5 ],
        face => [ 105, pack 'V', 10000000 ], face0 => [ 105, pack 'V', 0 ], ver2 => [ 0, pack 'v', 0x200 ],
        devpos => [ 101, pack 'V', 10000000 ]);
    put("font/$_.pfm", changed($pfm, @{$change{$_}})) foreach sort keys %change;
}

sub postscript_fonts {
    my $first = sub { my ($data, $old, $new) = @_; $data =~ s/\Q$old/$new/; return $data };
    put('font/bitstream.pfa', $first->(image('Font.pfa'), '%!PS-AdobeFont-', '%!PS-Bitstream '));
    put("font/fonttype1.$_", $first->(image("Font.$_"), '%!PS-AdobeFont-1.0', '%!FontType1-1.0')) foreach qw(pfa pfb);
}

1;
