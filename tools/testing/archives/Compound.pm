# SPDX-License-Identifier: GPL-3.0-or-later
#
# Compound files of Microsoft Windows: documents of old versions of Office, FlashPix images, and
# the files of other programs. Their streams are also in FPXR segments of JPEG images.

package Compound;

use strict;
use warnings;
use Common;

# Sector numbers with a special meaning
my ($end, $free) = (0xfffffffe, 0xffffffff);

# Types of directory entries
my ($storage, $stream, $root) = (1, 2, 5);

# Types of properties
my ($int16, $int32, $variant, $string, $wide, $filetime, $blob) = (2, 3, 12, 30, 31, 64, 65);
my $vector = 0x1000;
my $time = 133500000000000000;

sub write_files {
    images();
    office_files();
    word_files();
    property_files();
    special_names();
    embedded_objects();
    flash_files();
    vignettes();
    directories();
    sectors();
    damaged_files();
    segments();
}

# ---- structure of the file -------------------------------------------------------------------

# A compound file
# Inputs: 0) list of entries: a name and data, a name and a list of entries (a storage), or a
#         reference to a hash with "name", "data", "list" and what is wrong with the entry
#         1-N) options:
#   shift, mini, cutoff - size of sectors and of small sectors, minimum size of streams in sectors
#   dif - number of the sector numbers for the FAT that are in the header (others in own sectors)
#   root - values for the root, chain - use a chain of siblings instead of a tree
#   order - byte order mark, head - changes of the header (list of position and bytes)
sub compound {
    my ($list, %opt) = @_;
    my $size = 1 << ($opt{shift} // 9);
    my $small = 1 << ($opt{mini} // 6);
    my $cutoff = $opt{cutoff} // 4096;
    my ($file, $ministream) = ('', '');
    my (@fat, @minifat, @entries);

    # add data to the sectors, and return the number of the first one
    my $add = sub {
        my ($data, $size, $all, $fat) = @_;
        length $data or return $end;
        $$all .= pad($data, $size);
        my $first = @$fat;
        push @$fat, $first + 1 .. length($$all) / $size - 1, $end;
        return $first;
    };
    # add an entry with everything below it, and return its number
    my $enter;
    $enter = sub {
        my $entry = shift;
        my $index = @entries;
        push @entries, $entry;
        $$entry{type} //= $$entry{list} ? $storage : $stream;
        my $data = $$entry{data} // '';
        if ($$entry{type} == $stream) {
            $$entry{size} //= length $data;
            $$entry{sector} //= $$entry{size} >= $cutoff ? $add->($data, $size, \$file, \@fat) :
                $add->($data, $small, \$ministream, \@minifat);
        }
        no warnings 'recursion';
        $$entry{child} //= link_entries([ map { [ $enter->($_), $_ ] } entries($$entry{list}) ], $opt{chain});
        return $index;
    };
    my %first = (name => 'Root Entry', type => $root, list => $list, %{$opt{root} || {}});
    $enter->(\%first);
    $first{sector} //= $add->($ministream, $size, \$file, \@fat);
    $first{size} //= length $ministream;

    my $minifat = $add->(pack('V*', @minifat), $size, \$file, \@fat);
    my $directory = $add->(join('', map { directory_entry($_) } @entries), $size, \$file, \@fat);
    # the FAT has a number for each sector, also for its own sectors and those with their numbers
    my $header = $opt{dif} // 109;
    my ($count, $extra) = (0, 0);
    for (;;) {
        my $more = @fat * 4 > $count * $size;
        $more or $count > $header + $extra * ($size / 4 - 1) or last;
        if ($more) { ++$count } else { ++$extra }
        push @fat, $more ? 0xfffffffd : 0xfffffffc;
    }
    my $total = length($file) / $size;
    my (@numbers, @difs);
    push @{$fat[$_] == 0xfffffffd ? \@numbers : \@difs}, $_ foreach $total .. $#fat;
    my @in_header = splice @numbers, 0, $header;
    my $table = pack 'V*', @fat;
    $table .= "\xff" x (-length($table) % $size);
    my ($next, %dif) = (0);
    foreach my $i (0 .. $#difs) {
        my @part = splice @numbers, 0, $size / 4 - 1;
        push @part, $free while @part < $size / 4 - 1;
        $dif{$difs[$i]} = pack 'V*', @part, $difs[$i + 1] // $end;
    }
    foreach ($total .. $#fat) {
        $file .= $dif{$_} // substr($table, $size * $next++, $size);
    }
    my $head = pack 'a8 x16 v5 x6 V9 V109', "\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", 0x3e, $size > 512 ? 4 : 3, $opt{order} // 0xfffe,
        $opt{shift} // 9, $opt{mini} // 6, 0, $count, $directory, 0, $cutoff, $minifat, $minifat == $end ? 0 : 1,
        $difs[0] // $end, scalar @difs, map { $in_header[$_] // $free } 0 .. 108;
    return pad(changed($head, @{$opt{head} || []}), $size) . $file;
}

# Entries as hashes
sub entries {
    my $list = shift or return;
    my @list = @$list;
    my @entries;
    while (@list) {
        my $entry = shift @list;
        $entry = ref $list[0] ? { name => $entry, list => shift @list } : { name => $entry, data => shift @list } unless ref $entry;
        push @entries, { %$entry };
    }
    return @entries;
}

# Link entries with the same parent, and return the number of the first one.
sub link_entries {
    my ($list, $chain) = @_;
    @$list or return $free;
    my $middle = $chain ? 0 : @$list >> 1;
    my ($index, $entry) = @{$$list[$middle]};
    $$entry{left} //= link_entries([ @$list[0 .. $middle - 1] ], $chain);
    $$entry{right} //= link_entries([ @$list[$middle + 1 .. $#$list] ], $chain);
    return $index;
}

sub directory_entry {
    my $entry = shift;
    my $name = utf16($$entry{name});
    return pack 'a64 v C2 V3 a16 V a16 V3', $name, $$entry{length} // length($name) + 2, $$entry{type}, $$entry{color} // 1,
        (map { $$entry{$_} // $free } qw(left right child)), '', 0, '', $$entry{sector} // 0, $$entry{size} // 0, 0;
}

sub ole { my ($name, @compound) = @_; put("ole/$name", compound(@compound)) }

# ---- property sets ---------------------------------------------------------------------------

# Property values: type and data
sub short { return pack 'V s< x2', $int16, @_ }
sub long { return pack 'V l<', $int32, @_ }
sub counted { my ($type, $data) = @_; return pack('V', $type) . pad(pack('V', length $data) . $data, 4) }
sub str { return counted($string, "$_[0]\0") }
sub wstr { my $text = utf16("$_[0]\0"); return pack('V2', $wide, length($text) / 2) . pad($text, 4) }
sub date { return pack 'V Q<', $filetime, @_ }
sub list { my ($type, @values) = @_; return pack('V2', $type | $vector, scalar @values) . join '', @values }

# A section: pairs of property number and value. The dictionary has the number 0.
sub section {
    my ($pairs, %opt) = @_;
    my ($table, $data) = ('', '');
    for (my $i = 0; $i < @$pairs; $i += 2) {
        my ($id, $value) = @$pairs[$i, $i + 1];
        $table .= pack 'V2', $id, 8 + @$pairs * 4 + length $data;
        $data .= $value;
    }
    my $size = 8 + length($table) + length $data;
    return pack('V2', $opt{size} // $size, $opt{count} // @$pairs / 2) . $table . $data;
}

# Dictionary: pairs of number and name
sub dictionary {
    my @pairs = @_;
    my $data = pack 'V', @pairs / 2;
    while (my ($id, $name) = splice @pairs, 0, 2) {
        $data .= pack('V2', $id, 1 + length $name) . "$name\0";
    }
    return pad($data, 4);
}

# A property set with one or more sections
sub properties {
    my @sections = map { ref $_ ? section($_) : $_ } @_;
    my $pos = 28 + 20 * @sections;
    my $head = pack 'v2 V a16 V', 0xfffe, 0, 0x20005, '', scalar @sections;
    foreach (@sections) {
        $head .= pack 'a16 V', '', $pos;
        $pos += length;
    }
    return $head . join '', @sections;
}

my ($summary, $document) = ("\5SummaryInformation", "\5DocumentSummaryInformation");
my @summary = (1 => short(1252), 2 => str(latin("T\x{ef}tle")), 3 => str('subject'), 4 => str('author'), 5 => str('key, words'), 6 => str("com\r\nments"),
    7 => str('Normal.dot'), 8 => str('modifier'), 9 => str(3), 0x0a => date(6000000000), 0x0b => date($time), 0x0c => date($time - 10**15),
    0x0d => date($time + 10**10), 0x0e => long(2), 0x0f => long(345), 0x10 => long(6789), 0x11 => counted(71, 'clip data'),
    0x12 => str('Microsoft Program'), 0x13 => long(5));
my @document = (1 => short(-535), 2 => str('category'), 3 => str('screen'), 4 => long(1234), 5 => long(5), 6 => long(6), 7 => long(7), 8 => long(8), 9 => long(9),
    0x0a => long(10), 0x0b => pack('V2', 11, 0), 0x0c => list($variant, str('Title'), long(1)), 0x0d => pack('V2', $string | $vector, 1) . pack('V a*', 8, "a title\0"),
    0x0e => str('manager'), 0x0f => str(utf8("Comp\x{e4}ny")), 0x10 => pack('V2', 11, 1), 0x11 => long(17), 0x13 => pack('V2', 11, 0xffff), 0x16 => pack('V2', 11, 1),
    0x17 => long(786432 + 4518), 0x1a => str('type'), 0x1b => str('status'), 0x1c => str('de'), 0x1d => str('1.0'));

# Program that wrote a file
sub comp_obj { my $name = "$_[0]\0"; return "\0" x 28 . pack('V a* V', length $name, $name, 0) }

# Links: six variants for each
sub links { return pack('V', @_ * 6) . join '', map { long(1), long(2), long(3), long(4), wstr($$_[0]), wstr($$_[1]) } @_ }

my @user = (0 => dictionary(2 => '_PID_LINKBASE', 3 => '_PID_HLINKS', 4 => 'my own  value', 5 => 'x', 6 => 'Client-No. 1'), 1 => short(1252),
    2 => counted($blob, utf16("http://base/\x{20ac}\0")), 3 => counted($blob, links([ 'http://a/b', '' ], [ 'c.doc', 'sub' ], [ '', "\x{e9}\x{20ac}" ])),
    4 => str('mine'), 5 => date($time), 6 => pack('V2', 11, 0xffff));

# ---- files -----------------------------------------------------------------------------------

# Images in a file, in the names of the FlashPix format
sub images {
    my $name = sub { return "\5$_[0]" };
    my @info = (1 => short(1200), 0x21000000 => long(3), 0x21000001 => long(1), 0x21000002 => list($int32, 1, 2), 0x21000003 => wstr('software'), 0x21000004 => wstr('id'),
        0x21000005 => pack('V f<', 4, .5), 0x22000000 => wstr("\x{a9} me"), 0x22000001 => wstr('broker'), 0x23000000 => long(2), 0x23000002 => wstr('caption'),
        0x23000004 => list($wide, map { my $t = utf16("$_\0"); pack('V a*', length($t) / 2, $t) } 'ab', 'cde', 'f'), 0x2300000a => date($time),
        0x24000000 => wstr('Make'), 0x24000001 => wstr('Model'), 0x25000000 => date($time), 0x25000001 => pack('V f<', 4, 1 / 125), 0x25000002 => pack('V f<', 4, 2.8),
        0x25000003 => long(2), 0x25000005 => pack('V f<', 4, -.33), 0x25000006 => list(4, pack 'f<', 1.5), 0x25000007 => long(5), 0x25000008 => long(1),
        0x25000009 => pack('V f<', 4, 35), 0x2500000a => pack('V f<', 4, 3), 0x2500000b => long(2), 0x2500000d => long(1), 0x2500000e => long(3), 0x25000011 => long(4),
        0x26000000 => long(2), 0x26000003 => long(2), 0x26000004 => counted($blob, 'sfr'), 0x26000007 => long(100), 0x27000001 => long(9), 0x28000000 => wstr('scanner'),
        0x28000004 => date($time), 0x28000008 => date(0), 0x28000009 => date($time), 0x29000000 => list(4, pack 'f<2', 1, 2), 0x29000002 => long(1), 0x29000003 => long(7), 0x80000000 => long(0x409));
    my @contents = (1 => short(1200), 0x01000000 => long(2), 0x01000002 => long(640), 0x01000003 => long(480), 0x01000006 => long(1));
    foreach my $n (0, 1, 0xff) {
        my $id = 0x02000000 | $n << 16;
        push @contents, $id => long(640 >> $n), $id + 1 => long(480 >> $n), $id + 2 => counted($blob, pack 'V4', 1, 3, 0x30000 + $n, 0x30001), $id + 3 => list($int32, 17, 17, 18),
            $id + 4 => long(8), $id + 5 => long(3), $id + 6 => long(9), $id + 7 => short(1);
        push @contents, 0x03000001 | $n << 16 => counted($blob, "tables$n");
    }
    push @contents, 0x03000002 => long(1);
    my @extensions = (0x10000000 => list(18, 1, 2), map { my $n = $_ << 16; $n | 1 => wstr("name$_"), $n | 2 => pack('V a16', 72, guid('12345678-1234-1234-1234-123456789abc')),
        $n | 3 => short($_), $n | 4 => date($time), $n | 0x1000 => wstr('path'), $n | 0x2000 => wstr('stream'), $n | 0x3001 => list($int32, 1), $n | 0x3021 => long(33),
        $n | 0x3ff2 => long(34), $n | 0x4000 => long(4) } 1, 2);
    my @object = (0x10000 => pack('V a16', 72, random(1, 16)), 0x10003 => wstr('title'), 0x10006 => date($time), 0x10100 => long(1), 0x10101 => long(0), 0x10102 => list(19, 1, 2),
        0x10000000 => long(48), 0x10000001 => long(64));
    my $sub = "\0" x 28 . pack 'V9', 36, 640, 480, 80, 64, 64, 3, 36, 16;
    my $profile = "\0" x 28 . substr image('ICC_Profile.icc'), 0;
    my $jpeg = "\xff\xd8\xff\xe0 jpeg";
    my @all = ("\1CompObj" => comp_obj('FlashPix Object'), $name->('Global Info') => properties([ 0x10002 => list(19, 1, 2), 0x10003 => wstr('image'), 0x10101 => long(3) ]),
        $name->('Data Object 000001') => properties(\@object), $name->('Data Object 000002') => properties([ @object[0 .. 5], 0x10100 => long(0x10000), 0x10101 => long(2) ]),
        $name->('Transform 000003') => properties([ 0x10000 => pack('V a16', 72, random(2, 16)), 0x10100 => list(19, 1), 0x10000000 => pack('V f<', 4, 1.5), 0x10000004 => list(4, pack 'f<16', 1 .. 16) ]),
        $name->('Operation 000001') => properties([ 0x10000 => pack('V a16', 72, random(3, 16)) ]), $name->('Extension List') => properties(\@extensions),
        $name->('Screen Nail_bd0100609719a180') => "\0" x 28 . "nail$jpeg", $name->('Audio Info') => properties([ 1 => short(1252), 2 => long(3), 0x80000000 => long(1033) ]),
        'Audio Stream 000000' => "\0" x 28 . 'RIFF', $summary => properties(\@summary),
        'Image 000001' => [ $name->('Image Info') => properties(\@info), $name->('Image Contents') => properties(\@contents), 'Resolution 0000' => [ 'Subimage 0000 Header' => $sub,
            'Subimage 0000 Data' => 'data' ], 'Resolution 0001' => [ 'Subimage 0000 Header' => substr $sub, 0, 48 ], 'ICC Profile 0001' => $profile ]);
    ole('image.fpx', \@all);
    ole('image2.fpx', \@all, chain => 1, shift => 12);
    ole('nail.fpx', [ $name->('Screen Nail') => 'short', $name->('Screen Nail_0123456789abcdef') => "\0" x 28, $name->('Screen Nail_0123456789ABCDEF') => 'x', 'Audio Stream' => 'audio',
        'Audio Stream 12345' => 'x', 'Audio Stream 123456 ' => 'y', 'ICC Profile 0001' => 'too short', 'ICC Profile 0002' => 'other', 'Subimage 0000 Header' => 'x' ]);
    # names that end with a new line
    ole('newline.fpx', [ "Audio Stream 000001\n" => 'audio1', "Audio Stream 000001\n\n" => 'audio2', $name->("Screen Nail_0123456789abcdef\n") => 'nail', "IeImg_0001\n" => 'image',
        "Audio Stream\n" => 'audio3', "IeImg_1\n" => 'image2', "\nAudio Stream 000002" => 'audio4', "0\n" => 'x' ]);
    # preview of cameras by FujiFilm
    ole('fuji.fpx', [ 'Preview' => 'x' x 47 . "\xff\xd8\xff preview", 'Property' => pack 'x13 n x8 n x12', 640, 480 ]);
    ole('fuji2.fpx', [ 'Preview' => 'x' x 47 . "\xff\xd9\xff preview", 'Property' => pack 'x13 n x8 C', 640, 48 ]);
    ole('fuji3.fpx', [ 'Preview' => 'x' x 47, 'Property' => '' ]);
    ole("revit_$_.$_", [ 'BasicFileInfo' => utf16("\0\0Path: C:\\x.$_ end") ]) foreach qw(rfa rft rte rvt rxx);
}

sub office_files {
    my %program = (doc => 'Microsoft Word 97-Dokument', ppt => 'Microsoft PowerPoint', xls => 'Microsoft Excel', max => '3ds Max', 'xls2' => 'Word for Excel', other => 'a 3ds Max');
    foreach my $type (sort keys %program) {
        # the type is known by the program that wrote the file, unless there is an extension
        foreach my $name ("comp_$type.fpx", "comp_$type.bin", "comp_$type.xls") {
            ole($name, [ "\1CompObj" => comp_obj($program{$type}) ]);
        }
        ole("soft_$type.fpx", [ $summary => properties([ 0x12 => str($program{$type}) ]) ]);
        ole("both_$type.fpx", [ "\1CompObj" => comp_obj(''), $summary => properties([ 0x12 => str($program{$type}) ]) ]);
        ole("part_$type.fpx", [ $document => properties([ 0x0d => list($string, map { pack 'V a*', length, $_ } "$program{$type} 9\0", "b\0") ]) ]);
        ole("part1_$type.fpx", [ $document => properties([ 0x0d => str($program{$type}) ]) ]);
    }
    ole("name.$_", [ $summary => properties([ 0x12 => str('Microsoft Excel') ]) ]) foreach qw(docx vsd fla msg pub mpp msi thmx pps DB);
    ole('office.xls', [ 'Workbook' => 'x' x 5000, $summary => properties(\@summary), $document => properties(\@document, \@user) ]);
    ole('utf16.xls', [ $summary => properties([ 1 => short(1200), 2 => counted($string, utf16("t\x{ef}tle\x{20ac}\0")), 3 => wstr("\x{20ac}"), 4 => str('ab') ]) ]);
    foreach my $page (0, 437, 932, 936, 949, 950, 1250, 1251, 1252, 10000, 20127, 28591, 65000, 65001, -535, -1, 12) {
        ole("page$page.xls", [ $summary => properties([ 2 => str("before\xe9"), 1 => short($page), 3 => str("s\x83\x65\xe9\xa4"), 4 => list($string, map { pack 'V a*', length, $_ } "\xe9\0", "\x81\x40\0") ]) ]);
    }
    ole('page_long.xls', [ $summary => properties([ 1 => long(65001), 3 => str("\xc3\xa9") ]) ]);
    ole('page_text.xls', [ $summary => properties([ 1 => str('1251'), 3 => str("\xc3\xa9") ]) ]);
    ole('page_text2.xls', [ $summary => properties([ 1 => str('Latin'), 3 => str("\xc3\xa9") ]) ]);
    ole('page_text3.xls', [ $summary => properties([ 1 => str('-300'), 3 => str("\xc3\xa9") ]) ]);
    ole('page_text4.xls', [ $summary => properties([ 1 => str('1200.0'), 3 => str("a\0\xe9\0") ]) ]);
    ole('page_list.xls', [ $summary => properties([ 1 => list($int16, pack 's<2', 1251, 2), 3 => str("\xc3\xa9") ]) ]);
    ole('page_none.xls', [ $summary => properties([ 1 => pack('V', 1), 3 => str("\xc3\xa9") ]) ]);
    # presentations
    my $user = sub { my ($name, $size, $pos) = @_; return pack 'x4 V2 a* a*', $size // length($name) + 20, $pos // 16, 'x' x 12, $name };
    ole("user.ppt", [ 'Current User' => $user->('Some User'), 'PowerPoint Document' => 'x', $summary => properties(\@summary) ]);
    ole("user1.ppt", [ 'Current User' => 'short' ]);
    ole("user2.ppt", [ 'Current User' => $user->('Some User', 5) ]);
    ole("user3.ppt", [ 'Current User' => $user->('Some User', 500) ]);
    ole("user4.ppt", [ 'Current User' => $user->('Some User', 20, 16) ]);
    ole("user5.ppt", [ 'Current User' => $user->("\xe9\0b") ]);
    ole('security.doc', [ $summary => properties([ map { (0x13 => long($_)) } 0, 1, 2, 4, 8, 15, 16, 255 ]) ]);
    ole('times.doc', [ $summary => properties([ map { (0x0a => date($_)) } 0, 1, 10, 6 * 10**9, 36 * 10**9, 86400 * 10**7, 10**13, 315 * 10**12, 316 * 10**12, 4 * 10**17 ]) ]);
    ole('times2.doc', [ $summary => properties([ map { (0x0c => $_) } date(0), date(1), date($time), date(-1), date(1 << 63), pack('V N2', $filetime, $time >> 32, $time & 0xffffffff),
        date(116444736000000000), date(116444735999999999), date(147979008 * 10**9), date(147979008 * 10**9 + 1), date(3 * 10**17), date(10**16), date(2 * 10**16), str('2020:01:02 03:04:05'), long(5), date($time + 1234567) ]) ]);
    ole('version.doc', [ $document => properties([ map { (0x17 => $_) } long(0), long(0x100000), long(0x10ffff), long(-1), str('abc'), str('1048580.7'), pack('V d<', 5, 1048577.5), list($int32, 65537, 2), pack('V Q<', 21, 2**40 + 9) ]) ]);
}

# ---- documents of Word -----------------------------------------------------------------------

# Date and time of Word
sub dttm { my ($year, $month, $day, $hour, $min) = @_; return $year - 1900 << 20 | $month << 16 | $day << 11 | $hour << 6 | $min }

# File information block
sub word {
    my %opt = (id => 0xa5ec, flags => 0x1200, count => 183, lists => [ 14, 22 ], @_);
    my $data = pack 'v6 V C2 v2 V2', $opt{id}, 0xc1, 0, $opt{language} // 0x409, 0, $opt{flags}, 0, 0, $opt{system} // 0x10, 0, 0, 0, 0;
    $data .= pack('v', $_) . 'x' x ($_ * ($_ == 14 ? 2 : 4)) foreach @{$opt{lists}};
    my $blob = "\0" x ($opt{count} * 8);
    my $add = sub { my ($pos, $bytes) = @_; substr($blob, $pos, length $bytes) = $bytes if length $blob >= $pos + length $bytes };
    $add->(0xf8, pack 'V2', @{$opt{properties} || [ 0, 0 ]});
    $add->(0x120, pack 'V2', @{$opt{comments} || [ 0, 0 ]});
    $add->(0x238, pack 'V2', @{$opt{saved} || [ 0, 0 ]});
    $add->(0x2b8, pack 'Q<', $opt{modified} // $time);
    return $data . pack('v', $opt{count}) . $blob . ($opt{tail} // '');
}

# Streams of a document: its table has the properties, comments and names
sub word_streams {
    my %opt = @_;
    my $properties = $opt{dop} // pack 'x20 V3 v V3 v V x4 V x100', dttm(2020, 1, 2, 3, 4), dttm(2021, 5, 6, 17, 58), dttm(2022, 12, 31, 23, 59), 7, 75, 100, 500, 3, 20, 40;
    my $comments = $opt{comments} // join '', map { my $t = utf16($_); pack('v a*', length($t) / 2, $t) } 'First Author', "S\x{e9}cond \x{20ac}", '';
    my $saved = $opt{saved} // join '', pack('v3', 0xffff, 4, 0), map { my $t = utf16($_); pack('v a*', length($t) / 2, $t) } 'me', 'C:\\doc1.doc', "y\x{f6}u", "D:\\\x{20ac}.doc";
    my @parts = map { my $pos = $_; $pos } 16, 16 + length $properties, 16 + length($properties) + length $comments;
    my $number = $opt{number} // 1;
    my $flags = $opt{flags} // ($number ? 0x1200 : 0x1000);
    return ('WordDocument' => word(properties => [ $parts[0], length $properties ], comments => [ $parts[1], length $comments ], saved => [ $parts[2], length $saved ], flags => $flags,
        %{$opt{word} || {}}), "${number}Table" => 'x' x 16 . $properties . $comments . $saved);
}

sub word_files {
    ole('word.doc', [ word_streams(), $summary => properties(\@summary), $document => properties(\@document, \@user), "\1CompObj" => comp_obj('Microsoft Word 97-Dokument') ]);
    ole('word0.doc', [ word_streams(number => 0) ]);
    ole('word1.doc', [ word_streams(number => 0, flags => 0x1200) ]);
    ole('word2.doc', [ word_streams(number => 1, flags => 0x1000) ]);
    # both tables, and the table in front of the document
    my @first = word_streams(number => 0);
    my @second = word_streams(saved => pack('v3', 0xffff, 2, 0) . join '', map { my $t = utf16($_); pack('v a*', length($t) / 2, $t) } 'second', 'table');
    ole('word3.doc', [ @first, @second[2, 3] ]);
    ole('word4.doc', [ @second[2, 3], @first[2, 3], @second[0, 1] ]);
    ole('word5.doc', [ @first[0, 1], @second ]);
    ole('flags.doc', [ 'WordDocument' => word(flags => 0xffff, system => 0x11, language => 0x807), '1Table' => '' ]);
    ole('flags2.doc', [ 'WordDocument' => word(flags => 0, system => 0, language => 0x999), '0Table' => '0' ]);
    foreach my $id (0x6a62, 0x626a, 0xa5dc, 0xa5ec, 0) {
        ole(sprintf('id%.4x.doc', $id), [ 'WordDocument' => word(id => $id) ]);
    }
    # list of comments and names
    my $names = sub { return join '', map { my $t = utf16($_); pack('v a*', length($t) / 2, $t) } @_ };
    my %saved = (none => '', short => "\xff\xff\2", empty => pack('v3', 0xffff, 0, 0), odd => pack('v3', 0xffff, 3, 0) . $names->('a', 'b', 'c', 'd'), one => pack('v3', 0xffff, 1, 0) . $names->('a', 'b'),
        more => pack('v3', 0xffff, 20, 0) . $names->('a', 'b', 'c', 'd'), cut => pack('v3', 0xffff, 4, 0) . $names->('a', 'b', 'c') . "\5\0ab", cut2 => pack('v3', 0xffff, 4, 0) . $names->('a') . "\5\0ab",
        cut3 => pack('v3', 0xffff, 4, 0) . $names->('a') . 'x', cut4 => pack('v3', 0xffff, 4, 0) . 'x');
    ole("saved_$_.doc", [ word_streams(saved => $saved{$_}) ]) foreach sort keys %saved;
    my %comments = (none => '', byte => 'x', two => "\1\0", empty => "\0\0\0", cut => $names->('a') . "\5\0ab", last => $names->('a', ''), three => "\0\0\1\0a\0\1");
    ole("comment_$_.doc", [ word_streams(comments => $comments{$_}) ]) foreach sort keys %comments;
    ole("dop$_.doc", [ word_streams(dop => substr pack('x20 V3 v V3 v V x4 V', 1, 0xffffffff, 0, 1 .. 7), 0, $_) ]) foreach 1, 19, 22, 24, 34, 37, 60;
    # sizes of the lists in front of the positions
    my @word = word_streams();
    foreach my $count (0, 1, 31, 32, 36, 37, 71, 72, 87, 88) {
        ole("count$count.doc", [ word_streams(word => { count => $count }) ]);
    }
    ole("cut$_.doc", [ 'WordDocument' => substr($word[1], 0, $_), @word[2, 3] ]) foreach 1, 2, 3, 12, 31, 32, 33, 34, 60, 62, 63, 150, 153, 154, 155, 200, 852, 856, 860, 1617;
    ole('lists.doc', [ word_streams(word => { lists => [ 0, 0 ] }) ]);
    ole('lists2.doc', [ word_streams(word => { lists => [ 3, 14 ] }) ]);
    ole('modified.doc', [ word_streams(word => { modified => 0 }) ]);
    ole('modified2.doc', [ word_streams(word => { modified => 5 * 10**18 }) ]);
    ole('modified3.doc', [ word_streams(word => { modified => 116444736000000001 }) ]);
    ole('beyond.doc', [ word_streams(word => { properties => [ 5000, 50 ], comments => [ 0, 500000 ], saved => [ 0xffffffff, 1 ] }) ]);
    # documents in a document
    my $inner = sub {
        my $n = shift;
        return [ word_streams(comments => $names->("Inner $n"), number => $n % 2), "\1CompObj" => comp_obj("Inner $n"), $summary => properties([ 2 => str("title $n"), 0x12 => str("software $n") ]), @_ ];
    };
    my @outer = (word_streams(), $summary => properties(\@summary));
    ole('nested.doc', [ @outer, 'ObjectPool' => [ map { ("_$_" => $inner->($_)) } 1 .. 3 ] ]);
    ole('nested2.doc', [ 'ObjectPool' => [ map { ("_$_" => $inner->($_, 'ObjectPool' => [ map { ("_$_" => $inner->($_)) } 10 * $_ + 1, 10 * $_ + 2 ])) } 1 .. 2 ], @outer ]);
    ole('nested3.doc', [ 'ObjectPool' => [ '_1' => [ 'WordDocument' => word(), '0Table' => 'no' ], '_2' => [ '1Table' => 'only' ], '_3' => $inner->(3) ] ], chain => 1);
    ole('nested4.doc', [ 'ObjectPool' => [ '_1' => $inner->(1) ] ]);
    foreach my $count (12, 300) {
        my $deep = [ $summary => properties([ 2 => str('deepest') ]) ];
        $deep = [ "level$_" => [ $summary => properties([ 2 => str("level $_") ]), 'pool' => $deep ] ] foreach reverse 1 .. $count;
        ole("deep$count.doc", $deep);
    }
}

# ---- properties ------------------------------------------------------------------------------

sub property_files {
    # one property of each type, of all types with each flag, and lists of them
    my %data = (2 => pack('s<x2', -5), 3 => pack('l<', -70000), 4 => pack('f<', 1.1), 5 => pack('d<', 1.1), 7 => pack('d<', 44333.573), 8 => pack('V a4', 3, "bs\0"), 10 => pack('l<', -7),
        11 => pack('s<x2', -1), 12 => long(12), 16 => pack('c x3', -3), 17 => pack('C x3', 200), 18 => pack('v x2', 65535), 19 => pack('V', 4000000000), 20 => pack('q<', -2**62), 21 => pack('Q<', ~0),
        30 => pack('V a4', 4, "str\0"), 31 => pack('V a*', 3, utf16("w\x{20ac}\0") . "\0\0"), 64 => pack('Q<', $time), 65 => pack('V a4', 3, 'blo'), 71 => pack('V a4', 2, 'cf'), 72 => random(4, 16));
    my @types = sort { $a <=> $b } keys %data;
    foreach my $n (0 .. 24, 30, 31, 64 .. 73, 4095) {
        my $value = $data{$n} // 'abcdefgh';
        ole("type$n.doc", [ $summary => properties([ 2 => pack('V', $n) . $value, 3 => pack('V2', $n | $vector, 3) . $value x 3, 4 => pack('V2', $n | $vector, 0), 5 => pack('V', $variant) . pack('V', $n) . $value,
            6 => list($variant, map { pack('V', $_) . ($data{$_} // '') } $n, 3, $n), 7 => str('after') ]) ]);
        ole("cut$n.doc", [ $summary => properties([ 2 => pack('V', $n) . substr $value, 0, $_ ]) ]) foreach 0 .. 0;
        foreach my $length (1, 2, 5, 7) {
            next if $length >= length $value;
            ole("cut${n}_$length.doc", [ $summary => properties([ 2 => pack('V', $n) . substr $value, 0, $length ]) ]);
            ole("cutlist${n}_$length.doc", [ $summary => properties([ 2 => pack('V2', $n | $vector, 2) . $value . substr $value, 0, $length ]) ]);
        }
    }
    ole('flags.xls', [ $summary => properties([ map { (0x50 => pack 'V2', $_, 7) } map { $_ | 3, $_ | 30 } 0x2000, 0x3000, 0x4000, 0x8000, 0xf000, 0x10000, 0x7fff0000 ]) ]);
    ole('unknown.xls', [ $summary => properties([ map { ($_ => long($_)) } 0x14 .. 0x25, 0x81000000, 0xffffffff ]) ]);
    ole('wide.xls', [ $summary => properties([ 0x10002 => long(1), 0x10003 => pack('V', 0x10003) . pack('V', 5), 4 => pack('V a4', 0x1001e, "ab\0\0"), 5 => pack('V a4', 0x10000, 'abcd') ]) ]);
    ole('variants.xls', [ $summary => properties([ 2 => pack('V3', 12, 12, 3) . "\7\0\0\0", 3 => pack('V2', 12, 0), 4 => pack('V2', 12, 1), 5 => pack('V', 12), 6 => long(6) ]) ]);
    ole('variants2.xls', [ $document => properties([ 0x0c => list($variant, str('a'), long(1), list($variant, str('b'), str('cde')), list($int32, map { pack 'V', $_ } 5, 6), pack('V', 0), str('end')), 0x0f => str('after') ]) ]);
    ole('variants3.xls', [ $document => properties([ 0x0c => list($variant, str('a'), pack('V', 1), long(1)), 0x0f => str('after') ]) ]);
    # text in lists with and without padding
    my $list = sub { my $n = shift; return pack('V2', $string | $vector, scalar @_) . join '', map { my $t = "$_\0"; pack('V a*', length $t, $t) . "\0" x (-length($t) % $n) } @_ };
    ole('padding.xls', [ $document => properties([ 0x0d => $list->(4, 'a', 'bc', 'def', 'ghij', 'k'), 0x0e => $list->(1, 'a', 'bc', 'def', 'ghij', 'k'), 0x0f => $list->(2, 'a', 'bc', 'def', 'ghij', 'k'),
        0x1a => $list->(1, 'a' x 255, 'b'), 0x1b => pack('V6', $string | $vector, 3, 1, 1, 1, 0), 0x1c => str('end') ]) ]);
    ole('nulls.xls', [ $document => properties([ 0x0d => str("a\0b\0"), 0x0e => str(''), 0x0f => counted($string, ''), 0x1a => counted($string, 'no null'), 0x1b => counted($wide, '') ]) ]);
    # numbers of days
    my @days = (0, 1, -1, 25569, 25569.5, 44333.5730324, 1e9, -1e6, 1e300, 9**9**9, -9**9**9, -sin(9**9**9), 2958466, 1e-300, -0.0, 767010, 767011, 24836.1);
    ole('days.xls', [ $summary => properties([ map { (0x0d => pack 'V d<', 7, $_) } @days ]) ]);
    ole('days2.xls', [ $summary => properties([ map { (0x0f => pack 'V d<', 7, $_) } @days ]) ]);
    ole('floats.xls', [ $summary => properties([ map { (0x0f => pack 'V d<', 5, $_) } @days ]) ]);

    # sections and lists of properties
    my @sections = (section([ @document ]), section([ @user ]));
    my $head = properties('');
    ole('two.xls', [ $document => properties(@sections), $summary => properties(section([ @summary ]), section([ 3 => str('second') ])) ]);
    ole('three.xls', [ $document => properties(@sections, section([ 3 => str('third') ])) ]);
    ole('empty.xls', [ $document => properties([]), $summary => properties(section([], size => 0)) ]);
    ole('empty2.xls', [ $document => properties(section([], size => 0), $sections[1]) ]);
    ole('size.xls', [ $document => properties(section([ @document ], size => 12), $sections[1]) ]);
    ole('size2.xls', [ $document => properties(section([ @document ], size => 1 << 31), $sections[1]) ]);
    ole('count1.xls', [ $document => properties(section([ @document[0 .. 5] ], count => 4), $sections[1]) ]);
    ole('count2.xls', [ $document => properties(section([ @document[0 .. 5] ], count => 400), $sections[1]) ]);
    ole('count3.xls', [ $document => properties(section([ @document[0 .. 5] ], count => 0xffffffff)) ]);
    ole('count4.xls', [ $document => properties(section([ @document[0 .. 5] ], count => 1)) ]);
    my $set = properties([ @document ]);
    ole("short$_.xls", [ $document => substr $set, 0, $_ ]) foreach 1, 47, 48, 51, 52, 55, 56, 60, 64, 300, 400, 500, 600;
    ole('swapped.xls', [ $document => changed(pack('n v', 0xfffe) . pack('x40 N', 48), 0, pack 'n', 0xfffe) . pack('N8', 100, 2, 2, 24, 3, 32, 3, 77) . pack 'N n', 2, 88 ]);
    ole('order.xls', [ $document => changed($set, 0, 'xx') ]);
    ole('offset.xls', [ $document => changed($set, 44, pack 'V', 47) ]);
    ole('offset2.xls', [ $document => changed($set, 44, pack 'V', 60000) ]);
    ole('offset3.xls', [ $document => changed($set, 44, pack 'V', 0xffffffff) ]);
    ole('past.xls', [ $document => changed($set, 48 + 8 + 12, pack 'V', 6000), $summary => properties(\@summary) ]);
    ole('past2.xls', [ $document => changed($set, 48 + 8 + 12, pack 'V', length($set) - 48 - 4) ]);
    ole('past3.xls', [ $document => changed($set, 48 + 8 + 12, pack 'V', length($set) - 48 - 5) ]);
    ole('same.xls', [ $document => properties([ (0x0e => str('one'), 0x0e => str('two'), 1 => short(1252), 0x80000000 => long(1), 1 => short(1251)) x 2 ]) ]);

    # dictionaries
    my $user = sub { my ($name, @pairs) = @_; ole("user_$name.xls", [ $document => properties([ 2 => str('main') ], [ @pairs ]) ]) };
    $user->('names', 0 => dictionary(map { ($_ + 2 => "$_") } 0 .. 9), map { ($_ + 2 => long($_)) } 0 .. 9);
    my @names = ('a', 'B', '-', '_', '1a', 'a b', 'a  b', ' a', 'a ', "\xe9t\xe9", '???', 'title', 'Company', 'Category', 'x' x 300, 'a.b', "new\nline", 'Z-1', '0', '00', '1', '2', '14', '-5', 'Warning', 'Error', 'FileName', 'e1x');
    $user->('names2', 0 => dictionary(map { ($_ + 2 => $names[$_]) } 0 .. $#names), map { ($_ + 2 => str("value $_")) } 0 .. $#names);
    $user->('special', 0 => dictionary(map { ($_ + 2 => (qw(GROUPS NOTES VARS PROCESS_PROC WRITE_PROC CHECK_PROC TABLE_NAME SHORT_NAME PRIORITY FORMAT FIRST_ENTRY TAG_PREFIX PRINT_CONV AVOID TABLE_DESC NAMESPACE PREFERRED WRITABLE SRC_TABLE LANG_INFO DATAMEMBER INIT_TABLE))[$_]) } 0 .. 21),
        map { ($_ + 2 => str("value $_")) } 0 .. 21);
    $user->('numbers', 0 => dictionary(1 => 'one', 0x80000000 => 'locale', 0 => 'zero', 2 => 'two', 2 => 'again', 5 => 'missing'), 1 => str('1'), 0x80000000 => long(2), 2 => str('b'), 3 => str('c'));
    $user->('twice', 0 => dictionary(2 => 'first'), 2 => str('a'), 0 => dictionary(2 => 'second', 3 => ''), 2 => str('b'), 3 => str('c'));
    $user->('after', 2 => str('a'), 0 => dictionary(2 => 'first'));
    $user->('cut', 0 => pack('V3 a4', 5, 2, 4, 'abcd'), 2 => str('a'));
    $user->('cut2', 0 => pack('V3 a4', 1, 2, 5000, 'abcd'), 2 => str('a'));
    $user->('cut3', 0 => pack('V', 0xffffffff), 2 => str('a'));
    $user->('cut4', 0 => pack('V V2 a4 V2 a4', 2, 3, 4, "abc\0", 2, 0xffffffff, 'defg'), 3 => str('a'), 2 => str('b'));
    $user->('wide', 1 => short(1200), 0 => pack('V V2 a*', 1, 2, 4, utf16("ab\0\0")), 2 => str('a'));
    ole('dictionary.xls', [ $summary => properties([ 0 => dictionary(2 => 'own title', 0x30 => 'other'), 2 => str('t'), 0x30 => str('o') ]), $document => properties([ 0 => dictionary(2 => 'other'), 2 => str('u') ]) ]);
    # links
    my $links = sub { my ($name, $value) = @_; $user->("links_$name", 0 => dictionary(2 => '_PID_HLINKS', 3 => '_PID_LINKBASE'), 2 => $value, 3 => str("a\0b\0")) };
    my $all = links([ 'a', '' ], [ 'b', 'c' ]);
    $links->('none', counted($blob, pack 'V', 0));
    $links->('short', counted($blob, 'abc'));
    $links->('empty', counted($blob, ''));
    $links->('text', str('abcdefgh'));
    $links->('number', long(5));
    $links->('double', pack 'V d<', 5, 1.5);
    $links->('list', list($int32, pack 'V2', 1, 2));
    $links->("part$_", counted($blob, pack('V', $_) . substr $all, 4)) foreach 1, 3, 4, 5, 6, 7, 10, 11, 12, 13, 100;
    $links->("cut$_", counted($blob, substr $all, 0, $_)) foreach 4, 8, 12, 36, 40, 44, 48, 60, 80, 90, 100;
    $links->('null', counted($blob, pack('V', 12) . join '', map { pack('V', 0) } 1 .. 12));
    $links->('texts', counted($blob, pack('V', 12) . join '', map { str("s$_") } 1 .. 12));
}

# Names that ExifTool uses for other things in its tables
sub special_names {
    my @names = qw(GROUPS NOTES VARS PROCESS_PROC WRITE_PROC CHECK_PROC TABLE_NAME SHORT_NAME PRIORITY FORMAT FIRST_ENTRY TAG_PREFIX);
    ole('special.fpx', [ map { ($_ => "data of $_") } @names ]);
    ole('special2.fpx', [ map { ("$_ 000001" => 'data', "${_}_0123456789abcdef" => 'data', "${_}_0001" => 'data') } @names ]);
    ole('names.fpx', [ '' => 'empty', 'IeImg_rect' => '1 2', 'IeImg_class' => 'abc', 'IeImg_class 000001' => 'def', '_eeJPG' => 'jpg', '_eeLink_1234' => 'link', '0' => 'zero', '1' => 'one', 'a' => 'ten',
        "\x{e9}\x{20ac}" => 'utf', 'x' x 32 => 'long', 'y' x 31 => 'long' ]);
}

# ---- other files -----------------------------------------------------------------------------

# PNG Plus files have objects with hexadecimal numbers as their names.
sub embedded_objects {
    my $png = "\x89PNG\r\n\x1a\n";
    my $jpeg = "\xff\xd8\xff\xe0";
    my $link = sub { my ($name, $length) = @_; my $text = utf16($name); return "\0\x80\0\0\1\0\0\0\x0e\0" . 'x' x 7 . pack('C a*', $length // length $text, $text) };
    my @objects = ('h' x 19 . "${jpeg}first", 'h' x 40 . "${png}second", 'h' x 18 . "${jpeg}early", 'h' x 41 . "${png}late", $link->("C:\\pict\x{fc}re.png"), $link->('x' x 100, 199), $link->(''), $link->('odd', 5),
        'h' x 20 . $jpeg . 'x' x 10 . "${png}both", 'nothing', '', $link->('cut', 100), "\0\x80\0\0\1\0\0\0\x0e\0" . 'x' x 8, 'h' x 30 . $jpeg, "\0\x80\0\0\1\0\0\0\x0e\0" . 'x' x 8 . 'ab', 'x' x 5000, 'h' x 25 . $png . 'x' x 5000, 'last');
    ole('objects.pub', [ map { (sprintf('%x', $_) => $objects[$_]) } 0 .. $#objects ]);
    ole('objects2.pub', [ 'pool' => [ map { (sprintf('%x', $_) => $objects[$_]) } 0, 1, 2 ], 'other' => [ map { (sprintf('%x', $_) => $objects[$_]) } 2, 3, 4, 5 ] ]);
    ole('objects3.pub', [ '1' => $objects[0], '0' => $objects[1], '3' => $objects[4], '2' => $objects[4], '1' => $objects[0] ], chain => 1);
    ole('objects4.pub', [ '0' => [ '1' => $objects[0], '0' => $objects[1] ], '1' => $objects[4] ]);
    ole('objects5.pub', [ map { (sprintf('%x', $_) => 'h' x 19 . $jpeg . $_) } 0 .. 40 ]);
    ole('objects6.pub', [ '00' => $objects[0], '0A' => $objects[0], 'zero' => $objects[0], '01' => $objects[0] ]);
}

# "Contents" of Flash projects
sub flash_files {
    my $start = sub { return "\x47\1" . "\0" x $_[0] . "\xff\xff\1\0\x0d\0CDocumentPage" };
    my $xmp = sub {
        my ($format, $encode, $bom) = @_;
        my $text = "<?xpacket begin=\"\x{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">" .
            "<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:format>$format</dc:format><dc:creator><rdf:Seq><rdf:li>\x{e9}\x{20ac}</rdf:li></rdf:Seq></dc:creator>" .
            "</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>";
        return $encode->($text);
    };
    my $fla = 'application/vnd.adobe.fla';
    my %contents = (plain => $start->(24), xmp => $start->(24) . 'junk' . $xmp->($fla, \&utf16) . "\0after", big => $start->(24) . "ab" . $xmp->('x', \&utf16be) . "\0after", other => "\0\0abc" . $xmp->($fla, \&utf16),
        notfla => 'abcd' . $xmp->('image/x', \&utf16), first => $xmp->($fla, \&utf16), firstbig => $xmp->($fla, \&utf16be), short => $start->(0) . 'x', cut => $start->(5) . substr($xmp->($fla, \&utf16), 0, 500),
        two => $xmp->($fla, \&utf16) . 'xx' . $xmp->('second', \&utf16), second => substr($xmp->('a', \&utf16), 0, 200) . $xmp->($fla, \&utf16), none => 'nothing', minus => substr($xmp->($fla, \&utf16be), 1),
        single => $start->(1) . $xmp->($fla, sub { (my $t = shift) =~ tr/"/'/; return utf16($t) }), read => $xmp->($fla, sub { (my $t = shift) =~ s/end="w"/end="r"/; return utf16($t) }),
        nobom => $xmp->($fla, sub { (my $t = shift) =~ s/\x{feff}//; return utf16($t) }));
    foreach my $name (sort keys %contents) {
        ole("flash_$name.fla", [ 'Contents' => $contents{$name}, 'Page 1' => 'x' ]);
        ole("flash_$name.fpx", [ 'Contents' => $contents{$name}, 'Page 1' => 'x' ]);
    }
}

# Vignettes of Scene7 have images, and a list of their positions.
sub vignettes {
    my $sep = "\x60\xa1\x3f\x22\0\0\0\0\0";
    my $head = sub { my ($name, $icc, $size) = @_; return "\0\0\0\0\5$name$sep" . pack('V2', 640, 480) . "\1\0\0\0\0" . pack('V3', 3, 0, $size // length $icc) . $icc };
    my $image = sub {
        my ($index, $class, @rect) = @_;
        return "\x0bTargetRole1" . (defined $class ? "\xff\xff\x3b\0\5\0Vn$class" : "\x0d\x80") . "\0\0\1abcd" . pack('V x4 V4', $index, @rect) . 'between';
    };
    my $icc = substr image('ICC_Profile.icc'), 0;
    my @streams = map { ($_ => "image $_") } 'IeImg_0000', 'IeImg_0001', 'IeImg_0002', 'IeImg_0010', 'IeImg_0123456789abcdef', 'IeImg_0000000000000007', 'IeImg_12345', 'IeImg', 'IeImg_1';
    my %contents = (full => $head->('file name.vnt', $icc) . join('', $image->(0, undef, 0, 0, 10, 20), $image->(1, 'Mask', 1, 2, 3, 4), $image->(2, 'Cache', 5, 6, 7, 8), $image->(0xffffffff, 'None', 1 .. 4), $image->(10, 'x_1', 9, 9, 9, 9), $image->(7, '0', 7, 7, 7, 7)),
        rest => $head->('a', '') . $image->(5, undef, 1 .. 4) . $image->(0, 'A-B', 1 .. 4) . $image->(1, '', 1 .. 4), twice => $head->("n\xe9", '') . $image->(1, 'Mask', 1 .. 4) . $image->(1, undef, 5 .. 8) . $image->(1, 'Cache', 4 .. 7),
        icc => $head->('x' x 255, 'not a profile', 5000), long => $head->('x' x 256, ''), short => substr($head->('abc', ''), 0, 22), nolist => "\0\0\0\0\5abc$sep" . pack('V2', 1, 2) . "\2\0\0\0\0" . 'x' x 40,
        cut => $head->('abc', '') . substr($image->(1, 'Mask', 1 .. 4), 0, 50), sep => $head->("ab${sep}cdefghij", ''), edge => $head->('abc', $icc) , edge2 => $head->('abc', $icc) . 'x', empty => $head->('', ''));
    foreach my $name (sort keys %contents) {
        ole("vignette_$name.vnt", [ 'Contents' => $contents{$name}, @streams ]);
        ole("vignette_$name.fpx", [ @streams[0, 1], 'Contents' => $contents{$name}, @streams[2 .. 5] ], chain => 1);
    }
}

# ---- structure -------------------------------------------------------------------------------

# Hierarchy of the entries
sub directories {
    my $title = sub { return ($summary => properties([ 2 => str("title $_[0]"), 1 => short(1252), 0x12 => str("software $_[0]") ])) };
    ole('dir_chain.doc', [ $title->('main'), map { ("obj$_" => [ $title->($_), "sub$_" => [ $title->("$_ sub"), "low$_" => [ $title->("$_ low") ] ] ]) } 1 .. 4 ], chain => 1);
    ole('dir_tree.doc', [ (map { ("obj$_" => [ $title->($_), "sub$_" => [ $title->("$_ sub"), "low$_" => [ $title->("$_ low") ] ] ]) } 1 .. 4), $title->('main') ]);
    ole('dir_wide.doc', [ 'pool' => [ map { ("obj$_" => [ $title->($_) ]) } 1 .. 30 ], $title->('main') ]);
    my @list = ($title->('a'), 'x' => 'y');
    my $entry = sub { return { name => $summary, data => ($title->($_[0]))[1], @_[1 .. $#_] } };
    # links to entries that are already in the tree, or don't exist
    ole('dir_loop.doc', [ $entry->('a', left => 0, right => 1), $entry->('b', left => 1, right => 2) ], chain => 1);
    ole('dir_loop2.doc', [ { name => 'a', list => [ $title->('a') ], child => 0 }, { name => 'b', list => [ $title->('b') ], child => 1 } ]);
    ole('dir_loop3.doc', [ { name => 'a', list => [ 'b' => [ $title->('a') ] ], left => 2 }, $title->('main') ]);
    ole('dir_past.doc', [ $entry->('a', left => 500, right => 0xfffffffe), $title->('b') ]);
    ole('dir_none.doc', [ $title->('a'), 'x' => [ $title->('b') ] ], root => { child => $free });
    ole('dir_root.doc', [ $title->('a') ], root => { left => 1, right => 1, name => 'other', color => 0 });
    # types and colors of entries
    ole("dir_type$_.doc", [ $title->('a'), $entry->('b', type => $_, size => 40, sector => 1), $title->('c') ]) foreach 0, 1, 3, 4, 5, 6, 255;
    ole("dir_color$_.doc", [ $entry->('b', color => $_) ]) foreach 0, 1, 2, 77;
    ole("dir_root$_.doc", [ $title->('a') ], root => { type => $_ }) foreach 0, 1, 2, 3, 6;
    ole('dir_rootname.doc', [ $title->('a') ], root => { name => 'Audio Stream' });
    ole('dir_rootname2.doc', [ $title->('a') ], root => { name => 'Audio Stream', size => 5000 });
    ole('dir_rootname3.doc', [ $title->('a') ], root => { name => 'Audio Stream', size => 50 });
    # lengths of names and streams
    ole("dir_name$_.doc", [ $entry->('b', length => $_), $title->('c') ]) foreach 0, 1, 5, 19, 20, 32, 33, 64, 65535;
    ole("dir_size$_.doc", [ { name => 'Audio Stream 000001', data => 'some audio data', size => $_ }, $title->('c') ]) foreach 0, 1, 14, 63, 64, 65, 200, 4095, 4096, 0xffffffff;
    ole('dir_zero.doc', [ 'Audio Stream 000001' => '0', 'Audio Stream 000002' => '00', 'Audio Stream 000003' => '' ]);
    ole("dir_sector$_.doc", [ { name => 'Audio Stream 000001', data => 'audio', sector => $_ }, $title->('c') ]) foreach 1, 500, 0xfffffffc, 0xfffffffd, 0xfffffffe, 0xffffffff;
    ole("dir_large$_.doc", [ { name => 'Audio Stream 000001', data => 'x' x 6000, sector => $_ }, 'other' => 'y' x 5000, $title->('c') ]) foreach 1, 500, 0x400000, 0xffffff, 0xfffffffd, 0xfffffffe, 0xffffffff;
    ole('dir_storage.doc', [ { name => 'Audio Stream 000001', list => [ $title->('a') ], size => 5 }, { name => 'Preview', list => [] } ]);
    ole('dir_none.xls', []);
}

# Sizes of sectors, and files with many of them
sub sectors {
    my @list = ($summary => properties(\@summary), 'large' => 'x' x 9000, $document => properties(\@document, \@user), 'Audio Stream 000001' => 'large audio ' x 800);
    ole("sector$_.xls", \@list, shift => $_) foreach 7, 8, 10, 12, 15;
    ole("mini$_.xls", \@list, mini => $_) foreach 2, 3, 7, 9;
    ole("cutoff$_.xls", \@list, cutoff => $_) foreach 0, 1, 64, 100000;
    # numbers of the FAT sectors in their own sectors
    my @large = (@list, 'larger' => 'z' x 70000);
    ole("dif$_.xls", \@large, dif => $_) foreach 0, 1, 2;
    ole('dif_many.xls', [ @list, 'larger' => 'z' x 400000 ], shift => 7, dif => 1);
    ole("dif_count$_.xls", \@large, dif => 1, head => [ 0x48, pack 'V', $_ ]) foreach 0, 2;
    ole("dif_start$_.xls", \@large, dif => 1, head => [ 0x44, pack 'V', $_ ]) foreach 0, 5, 5000, 0xfffffffd, 0xfffffffe;
    my $many = compound([ @list, 'larger' => 'z' x 400000 ], shift => 7, dif => 1);
    my $first = unpack 'x68 V', $many;
    my $end = 512 + $first * 128 + 124;
    put('ole/dif_loop.xls', changed($many, $end, pack 'V', $first));
    put('ole/dif_past.xls', changed($many, $end, pack 'V', 100000));
    put('ole/dif_stop.xls', changed($many, $end, pack 'V', $free));
}

sub damaged_files {
    my @list = ($summary => properties(\@summary), 'Audio Stream 000001' => 'audio ' x 1000, $document => properties(\@document, \@user));
    # wrong numbers in the header
    my @values = (0, 1, 2, 3, 5, 6, 8, 10, 16, 31, 32, 33, 63, 64, 65, 255, 65535);
    ole("head1e_$_.xls", \@list, head => [ 0x1e, pack 'v', $_ ]) foreach 3 .. 8, 10 .. 13, 16, 20, 30 .. 33, 40;
    ole("head20_$_.xls", \@list, head => [ 0x20, pack 'v', $_ ]) foreach @values;
    foreach my $pos (0x2c, 0x30, 0x38, 0x3c, 0x40, 0x44, 0x48, 0x4c, 0x50) {
        ole(sprintf('head%.2x_%d.xls', $pos, $_), \@list, head => [ $pos, pack 'V', $_ ]) foreach 0, 1, 2, 7, 5000, 0x7fffffff, 0xfffffffc .. 0xffffffff;
    }
    ole("order_$_.xls", \@list, order => $_) foreach 0, 0xfeff;
    ole('version.xls', \@list, head => [ 0x18, pack 'v2', 1, 9 ]);
    my $file = compound(\@list);
    put('ole/magic.xls', changed($file, 7, 'x'));
    put('ole/size511.xls', substr $file, 0, 511);
    put('ole/size512.xls', substr $file, 0, 512);
    my $size = length $file;
    put("ole/end$_.xls", substr $file, 0, $size - $_) foreach 1, 511, 512, 513, 1024, 1500, 2048, 4096;
    # loops and wrong numbers in the FAT, which is at the end
    foreach my $i (0 .. 16) {
        put("ole/fat${i}_$_.xls", changed($file, $size - 512 + 4 * $i, pack 'V', $_)) foreach $i, $i + 1, 0, 127, 128, $free, $end;
    }
}

# ---- FPXR segments of JPEG images ------------------------------------------------------------

sub segments {
    my $segment = sub { my ($data, $marker) = @_; return pack 'n2 a*', $marker // 0xffe2, 2 + length $data, $data };
    my $jpeg = sub { my $name = shift; put("ole/$name.jpg", "\xff\xd8" . join('', @_) . "\xff\xdb\0\5abc\xff\xda\0\2\xff\xd9") };
    my $list = sub {
        my ($version, @streams) = @_;
        my $data = "FPXR\0" . pack 'C2 n', $version, 1, scalar @streams;
        foreach (@streams) {
            my ($name, $size, $class) = @$_;
            $data .= pack('N a', $size, '0') . utf16("$name\0") . ($class // '');
        }
        return $segment->($data);
    };
    my $stream = sub { my ($index, $pos, $data, $marker) = @_; return $segment->("FPXR\0\0\2" . pack('n N', $index, $pos) . $data, $marker) };
    my $title = properties([ 1 => short(1252), 2 => str('from a segment') ]);
    my $audio = "\0" x 28 . 'the audio data';
    my ($size, $length) = (length $title, length $audio);
    my @streams = ([ '/', 0xffffffff, 'c' x 16 ], [ "/$summary", $size ], [ "/a/b/Audio Stream 000001", $length ], [ "/\5Screen Nail_bd0100609719a180", 40 ], [ "/unknown \x{e9}\x{20ac}", 7 ], [ '/Preview', 60 ]);
    my $contents = $list->(0, @streams);
    my @all = ($contents, $stream->(1, 0, $title), $stream->(2, 0, substr $audio, 0, 30), $stream->(2, 30, substr $audio, 30), $stream->(3, 0, "\0" x 28 . "nail\xff\xd8\xff end"), $stream->(4, 0, 'unknown'), $stream->(5, 0, 'x' x 47 . "\xff\xd8\xff jpeg prev"));
    $jpeg->('segments', @all);
    $jpeg->('segments_app4', map { (my $s = $_) =~ s/^\xff\xe2/\xff\xe4/; $s } @all);
    $jpeg->('version', $list->(3, @streams), @all[1, 2]);
    $jpeg->('lists', $contents, $contents, @all[1, 2]);
    $jpeg->('nolist', @all[1, 2]);
    $jpeg->('listlast', $all[1], $contents);
    $jpeg->('overlap', $contents, $stream->(2, 5, substr $audio, 0, 30), $stream->(2, 20, substr $audio, 20));
    $jpeg->('gap', $contents, $stream->(2, 0, substr $audio, 0, 30), $stream->(2, 31, substr $audio, 30));
    $jpeg->('before', $contents, $stream->(2, 0, substr $audio, 0, 30), $stream->(2, 0, 'short'));
    $jpeg->('more', $contents, $stream->(2, 0, "$audio and more"), $stream->(2, 0, 'again'), $stream->(1, 0, $title));
    $jpeg->('less', $contents, $stream->(1, 0, substr $title, 0, 70), $stream->(2, 0, $audio));
    $jpeg->('empty', $contents, $stream->(1, 0, ''), $stream->(2, 0, $audio));
    $jpeg->('reserved', $contents, $segment->("FPXR\0\0\3" . 'x' x 10), $segment->("FPXR\0\0\4" . 'x' x 10), $stream->(2, 0, $audio));
    $jpeg->('small', $contents, $stream->(2, 0, substr $audio, 0, 30), $segment->("FPXR\0\0\2abc"));
    $jpeg->('small2', $segment->("FPXR\0\0\1"), $segment->("FPXR\0\0\1\0\0xxxx"));
    $jpeg->('index', $contents, $stream->(255, 0, 'x'), $stream->(6, 0, 'x'), $stream->(0, 0, 'root'), $stream->(65535, 0, 'x'));
    $jpeg->('separate', $contents, $all[2], $segment->('something'), $all[3], $all[1]);
    my $raw = substr $contents, 4;
    $jpeg->("cut$_", $segment->(substr $raw, 0, $_), @all[1, 2]) foreach 9, 12, 13, 14, 16, 18, 20, 30, 34, 35, 38, 39, 40, 41, 60, length($raw) - 1;
    $jpeg->('name', $list->(0, [ 'noslash', 5 ], $streams[1]), $all[1]);
    $jpeg->('odd', $segment->("FPXR\0\0\1\0\1\0\0\0\5x/\0a\0b\0\0c\0\0\0"), $stream->(0, 0, 'abcde'));
    $jpeg->('names', $list->(0, map { [ "/$_", 4 ] } "Audio Stream 000001\n", 'GROUPS', 'Audio Stream_0001', 'Audio Stream', 'VARS 000001', '', 'IeImg_0001', 'Audio Stream 000001/'), map { $stream->($_, 0, "str$_") } 0 .. 7);
    # preview of cameras by FujiFilm that isn't in a list
    my $preview = 'x' x 47 . "\xff\xd8\xff\xdb preview";
    $jpeg->('fuji', $stream->(512, 0, $preview), $stream->(512, 0, 'y' x 47 . ' second part'), $stream->(512, 0, 'z' x 47 . 'end'));
    $jpeg->('fuji2', $stream->(512, 0, 'x' x 60), $stream->(512, 0, $preview), $stream->(512, 0, 'y' x 47), $stream->(512, 0, 'y' x 48));
    $jpeg->('fuji3', $contents, $stream->(512, 0, $preview), $stream->(512, 0, 'y' x 51 . ' second part'));
}

1;
