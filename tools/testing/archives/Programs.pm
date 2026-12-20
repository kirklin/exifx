# SPDX-License-Identifier: GPL-3.0-or-later
#
# Programs of all systems: DOS and Windows files with version information and debug data, Mach-O,
# ELF, PEF, static libraries, scripts, and help files.

package Programs;

use strict;
use warnings;
use Common;

sub write_files {
    dos_files();
    pe_files();
    version_files();
    resource_files();
    debug_files();
    mach_files();
    elf_files();
    libraries();
    scripts();
    help_files();
}

# Header of a DOS program
# Inputs: 0) position of the next header, 1) bytes in the last block, 2) number of blocks
sub dos_header {
    my ($next, $last, $count) = @_;
    $next //= 0x80;
    return pad(pack('a2v2x18vx34V', 'MZ', $last // 0x90, $count // 3, 0x40, $next), $next > 0x1000 ? 1 : $next);
}

sub dos_files {
    put('exe/dos.exe', dos_header() . 'just DOS');
    put('exe/dossmall.exe', dos_header(undef, 5, 1));
    put('exe/dossmall2.exe', dos_header(10000, 0, 0));
    put('exe/dosneg.exe', dos_header(undef, 1, 0));
    put('exe/short.exe', substr dos_header(), 0, 0x3f);
    put('exe/ne.exe', dos_header() . 'NE' . "\0" x 62);
    put('exe/ne.dll', dos_header() . pack 'a12Ca51', 'NE', 0x80, '');
    put('exe/neshort.exe', dos_header() . "NE\5");
    put('exe/le.386', dos_header() . 'LE' . "\0" x 62);
}

# Block of version information
# Inputs: 0) name, 1) value, 2) blocks inside, 3-N) other values for type, length and size (of the value)
sub block {
    my ($name, $value, $inside, %o) = @_;
    my $data = pad(pack('x6a*', utf16("$name\0")), 4) . $value;
    $data = pad($data, 4) . $inside if defined $inside and length $inside;
    return pack('v3', $o{length} // length $data, $o{size} // length $value, $o{type} // 1) . substr $data, 6;
}

# Strings of a version resource
# Inputs: 0) list of names and values, 1) language and code page
sub string_table {
    my ($list, $key) = @_;
    my $strings = '';
    for (my $i = 0; $i < @$list; $i += 2) {
        my $value = defined $$list[$i + 1] ? utf16("$$list[$i + 1]\0") : '';
        $strings = pad($strings, 4) . block($$list[$i], $value, '', size => length($value) / 2);
    }
    return block($key // '040904B0', '', $strings);
}
sub strings { return pad(block('StringFileInfo', '', string_table(@_)), 4) }

my @strings = (CompanyName => "Example \x{e9}", FileDescription => 'Test', FileVersion => '1.2.3', 'Unknown Tag' => 'xyz',
    Empty => undef, OriginalFilename => 'test.exe', Comments => "line1\nline2");
my $fixed = pack 'V13', 0xfeef04bd, 0x10000, 0x20001, 0x40003, 0x60005, 0x80007, 0x3f, 9, 0x40004, 2, 0, 0, 0;
my $translation = pad(block('VarFileInfo', '', block('Translation', pack('v2', 0x409, 1200), '', type => 0)), 4);

# Version resource
# Inputs: 0) blocks inside, 1-N) fixed => numbers, key => name, other values of the block
sub version {
    my ($inside, %o) = @_;
    return block($o{key} // 'VS_VERSION_INFO', $o{fixed} // $fixed, $inside // strings(\@strings) . $translation, type => 0, %o);
}

# Section with resources: each type has one with one language
# Inputs: 0) data of all of them, 1) address of the section, 2-N) types => numbers, names => how
#         many of the types have a name, change => list of positions and bytes
sub resources {
    my ($data, $address, %o) = @_;
    my @types = @{$o{types} || [ 16 ]};
    my $count = @types;
    my @base = map { 16 + 8 * $count + 24 * $count * $_ } 0 .. 2;
    my $names = $o{names} // 0;
    my $directory = sub { return pack 'x12v2', $_[0], $_[1] };
    my $dir = $directory->($names, $count - $names);
    $dir .= pack 'V2', $types[$_], 0x80000000 | $base[0] + $_ * 24 foreach 0 .. $count - 1;
    $dir .= $directory->(0, 1) . pack 'V2', 1, 0x80000000 | $base[1] + $_ * 24 foreach 0 .. $count - 1;
    $dir .= $directory->(0, 1) . pack 'V2', 0x409, $base[2] + $_ * 16 foreach 0 .. $count - 1;
    $dir .= pack('V4', $address + $base[2] + $count * 16, length $data, 0, 0) x $count;
    return changed($dir, @{$o{change} || []}) . $data;
}

# Windows program
# Inputs: 0-N) machine, magic (0x20b for 64 bits), flags, subsystem and time; text, resources and
#         debug: functions that return a section for its address and its position in the file, or
#         data; debug_size => size of the debug directory; option_size and sections: wrong numbers
sub pe {
    my %o = (machine => 0x14c, magic => 0x10b, flags => 0x102, subsystem => 3, time => 0x5e0be100, @_);
    my $is_64 = $o{magic} == 0x20b;
    my $options = "\0" x ($is_64 ? 240 : 224);
    substr($options, 0, 24) = pack 'vC2V5', $o{magic}, 14, 20, 0x1000, 0x2000, 0x3000, 0x1234, 0x1000;
    substr($options, 40, 12) = pack 'v6', 6, 1, 1, 2, 5, 3;
    substr($options, 68, 2) = pack 'v', $o{subsystem};
    substr($options, ($is_64 ? 112 : 96) + 48, 8) = pack 'V2', 0x3000, $o{debug_size} if $o{debug};
    my ($table, $data, $count) = ('', '', 0);
    foreach ([ 'text', '.text', 0x1000 ], [ 'resources', '.rsrc', 0x2000 ], [ 'debug', '.debug', 0x3000 ]) {
        my ($key, $name, $address) = @$_;
        next unless defined $o{$key};
        my $pos = 0x400 + length $data;
        my $section = ref $o{$key} ? $o{$key}->($address, $pos) : $o{$key};
        $table .= pack 'a8V4x12V', $name, length $section, $address, length $section, $pos, 0x40000040;
        $data .= pad($section, 16);
        ++$count;
    }
    my $head = pack 'a4v2Vx8v2', 'PE', $o{machine}, $o{sections} // $count, $o{time}, $o{option_size} // length $options, $o{flags};
    return pack('a1024', dos_header() . $head . $options . $table) . $data;
}

# Function that returns the section with resources
sub with {
    my ($version, @more) = @_;
    $version //= version();
    return sub { resources($version, $_[0], @more) };
}

sub pe_files {
    my $res = with();
    my @x64 = (machine => 0x8664, magic => 0x20b);
    put('exe/pe32.exe', pe(resources => $res));
    put('exe/pe64.exe', pe(@x64, flags => 0x22, resources => $res));
    put('exe/pe32.dll', pe(flags => 0x2102, resources => $res));
    put('exe/arm64.dll', pe(machine => 0xaa64, magic => 0x20b, flags => 0x2022, resources => $res));
    put('exe/ia64.exe', pe(machine => 0x200, resources => $res));
    put('exe/rom.exe', pe(magic => 0x107, resources => $res));
    put('exe/machine.exe', pe(machine => 0x1234, resources => $res, subsystem => 99));
    put('exe/magic.exe', pe(magic => 0x999, resources => $res));
    put('exe/nores.exe', pe());
    # version information in the section with the code
    put('exe/text.exe', pe(text => $res));
    put('exe/textbad.exe', pe(text => "\xff" x 200));
    put('exe/textres.exe', pe(text => "\xff" x 200, resources => $res));
    put('exe/types.exe', pe(resources => with(undef, types => [ 1, 2, 3, 16, 24, 99 ])));
    put('exe/named.exe', pe(resources => with(undef, types => [ 0x80000100, 16 ], names => 1)));
    put('exe/twover.exe', pe(resources => with(undef, types => [ 16, 16 ])));
    put("exe/opt$_.exe", pe(option_size => $_, resources => $res)) foreach 0, 40, 44, 5000;
    put("exe/trunc$_.exe", substr pe(resources => $res), 0, $_) foreach 0x80 + 124, 0x80 + 254, 0x480, 0x500;
    put('exe/nsec.exe', pe(resources => $res, sections => 200));
    put('exe/time0.exe', pe(resources => $res, time => 0));
}

sub version_files {
    my $table = strings(\@strings);
    my %version = (
        key => version(undef, key => 'VS_VERSION'), fixed => version(undef, fixed => ''),
        len => version(undef, length => 20), len2 => version(undef, length => 5000), vallen => version(undef, size => 2000),
        zero => "\0" x 40, empty => '', nokids => version(''), onlyvar => version($translation), short => substr(version(), 0, -300),
        # (the key is the language and the code page)
        (map { ("lang$_" => version(strings(\@strings, (qw(0407 041 04070), "0411x\x{e9}")[$_]))) } 0 .. 3),
        strzero => version($table . pad(block('StringFileInfo', '', "\0" x 16), 4)),
        strlen => version(strings_with_length(0xffff)),
        strval => version(pad(block('StringFileInfo', 'ab', block('040904B0', '')), 4)),
        other => version(pad(block('Other', 'abcd'), 4) . $table),
        two => version($table . strings([ CompanyName => 'Second', A => 'b' ], '040C04E4')),
        odd => version(pad(block('StringFileInfo', '', block('040904B0', '', block('Odd', "a\0b\0c", '', size => 3))), 4)),
    );
    put("exe/ver$_.exe", pe(resources => with($version{$_}))) foreach sort keys %version;
}

# Strings with a wrong length for one of them
sub strings_with_length {
    my $table = string_table(\@strings);
    substr($table, 40, 2) = pack 'v', shift;
    return pad(block('StringFileInfo', '', $table), 4);
}

# Damaged directories of resources
sub resource_files {
    my $put = sub { my ($name, @change) = @_; put("exe/dir$name.exe", pe(resources => with(undef, change => \@change))) };
    $put->('count', 14, pack 'v', 10001);
    $put->('count2', 14, pack 'v', 900);
    $put->('loop', 20, pack 'V', 0x80000000);
    $put->('pos', 20, pack 'V', 0x80100000);
    $put->('leaf', 20, pack 'V', 0x40);
    $put->('addr', 16 + 8 + 48, pack 'V', 0x9000);
    $put->('size', 16 + 8 + 52, pack 'V', 0x9000);
}

sub debug_files {
    # section with debug data: type, data and maybe another size for each entry
    my $debug = sub {
        my @entries = @_;
        return sub {
            my $pos = $_[1] + 28 * @entries;
            my ($dir, $data) = ('', '');
            foreach (@entries) {
                my ($type, $bytes, $size) = @$_;
                $dir .= pack 'V2v2V4', 0, 0x5f000000 + $type, 1, 2, $type, $size // length $bytes, 0, $pos + length $data;
                $data .= $bytes;
            }
            return $dir . $data;
        };
    };
    my $rsds = pack 'a4C16Va*', 'RSDS', 0 .. 15, 7, "C:\\build\\test.pdb\0";
    my $nb10 = pack 'a4V3a*', 'NB10', 0, 0x5f123456, 3, "old.pdb\0";
    my $misc = pack 'V2x4a*', 1, 40, "program.exe\0junk\nmore";
    my $misc_wide = pack 'V3a*', 1, 40, 1, utf16("program.exe\0") . "x\0";
    my @all = ([ 1, 'coff' ], [ 2, $rsds ], [ 2, $nb10 ], [ 4, $misc ], [ 4, $misc_wide ], [ 2, 'XXXX' . "\0" x 20 ],
        [ 4, "\0" x 12 ], [ 12, 'vc' ], [ 2, $rsds, 100000 ], [ 2, $rsds, 9000 ]);
    my @debug = (debug => $debug->(@all), debug_size => 28 * @all);
    put('exe/debug32.exe', pe(@debug, resources => with()));
    put('exe/debug64.exe', pe(@debug, resources => with(), machine => 0x8664, magic => 0x20b));
    put('exe/debugrom.exe', pe(@debug, magic => 0x107));
    put('exe/debugbig.exe', pe(@debug, debug_size => 2800));
    put('exe/debugsize.exe', pe(@debug, debug_size => 28 * 5 + 20));
    put('exe/debugshort.exe', pe(debug => $debug->([ 2, "RSDS\0\0" ], [ 2, 'NB' ], [ 4, "\0" x 13 ]), debug_size => 84));
}

# Mach-O file
# Inputs: 0) byte order: < or >, 1-N) magic number, processor, subtype, type, and flags
sub mach {
    my ($end, %o) = (shift, magic => 0xfeedface, cpu => 7, subtype => 3, type => 2, flags => 0x85, @_);
    return pack "(Ll2L4)${end}x40", @o{qw(magic cpu subtype type)}, 1, 56, $o{flags};
}

# Mach-O file for several processors
# Inputs: 0) list of processor, subtype and data for each of them, 1) wrong position of the data
sub fat {
    my ($items, $wrong) = @_;
    my $pos = 8 + 20 * @$items;
    $pos += -$pos % 16;
    my ($dir, $data) = ('', '');
    foreach (@$items) {
        $dir .= pack '(l2L3)>', @$_[0, 1], $wrong // $pos + length $data, length $$_[2], 4;
        $data .= $$_[2];
    }
    return pack("N2a@{[ $pos - 8 ]}", 0xcafebabe, scalar @$items, $dir) . $data;
}

sub mach_files {
    my ($x64, $arm64, $ppc64) = (0x1000007, 0x100000c, 0x1000012);
    put('exe/ppc.macho', mach('>', cpu => 18, subtype => 0));
    put('exe/i386.macho', mach('<'));
    put('exe/x64.macho', mach('<', magic => 0xfeedfacf, cpu => $x64));
    put('exe/arm64.macho', mach('<', magic => 0xfeedfacf, cpu => $arm64, subtype => 0x80000002 - (1 << 32)));
    put('exe/ppc64.macho', mach('>', magic => 0xfeedfacf, cpu => $ppc64, subtype => 100));
    put("exe/type$_.macho", mach('<', type => $_)) foreach 1 .. 12;
    # (ExifTool dies if there is less than this)
    put("exe/short$_.macho", substr mach('>'), 0, $_) foreach 24, 27, 28;
    put('exe/unknown.macho', mach('>', cpu => 99, subtype => -1, type => 77, flags => 0xffffffff));
    my $library = "!<arch>\n" . "\0" x 60;
    put('exe/fat2.macho', fat([ [ 7, 3, mach('<') ], [ 18, 0, mach('>', cpu => 18) ] ]));
    put('exe/fat4.macho', fat([ [ 7, 3, mach('<', type => 6) ], [ 18, 0, mach('>') ], [ $x64, 3, mach('>') ], [ 12, 9, mach('>') ] ]));
    put('exe/fatlib.macho', fat([ [ 7, 3, $library ], [ 18, 0, $library ] ]));
    put('exe/fatobj.macho', fat([ [ 7, 3, mach('>', type => 1) ], [ 18, 0, mach('>', type => 1) ] ]));
    put('exe/fatbad.macho', fat([ [ 7, 3, "\0" x 60 ] ]));
    put('exe/fatread.macho', fat([ [ 7, 3, mach('>') ] ], 100000));
    put('exe/fatshort.macho', substr fat([ ([ 7, 3, mach('>') ]) x 5 ]), 0, 90);
    put('exe/fat0.macho', fat([]) . "\0" x 60);
    put('exe/fat30.macho', fat([ map { [ 7, $_, mach('>') ] } 0 .. 29 ]));
    put('exe/java.class', pack 'Nn2x100', 0xcafebabe, 0, 52);
}

# ELF file
# Inputs: 0) class, 1) byte order (1 for little endian), 2) system, 3) type, 4) machine
sub elf {
    my ($class, $order, $system, $type, $machine) = @_;
    return pack 'a64', pack 'a4C4x8' . ($order == 1 ? '(v2V)' : '(n2N)'), "\x7fELF", $class, $order, 1, $system, $type, $machine, 1;
}

sub elf_files {
    put('exe/pef.bin', pack 'a12N5n2Nx40', 'Joy!peffpwpc', 1, 0xb5000000, 0x1000000, 0x1010000, 0xf00000, 3, 2, 0);
    put('exe/pefshort.bin', "Joy!peffm68k\0");
    put("exe/type$_.elf", elf(2, 1, 0, $_, 62)) foreach 0 .. 4, 77, 0xfe00, 0xffff;
    put('exe/be.elf', elf(1, 2, 3, 2, 20));
    put('exe/end0.elf', elf(1, 0, 6, 1, 8));
    put('exe/abi.elf', elf(3, 1, 200, 3, 9999));
    put("exe/elf$_.elf", substr elf(2, 1, 0, 2, 62), 0, $_) foreach 15, 16, 18;
}

# File in a static library
# Inputs: 0) name, 1) data, 2-N) size, date and end: other values
sub member {
    my ($name, $data, %o) = @_;
    return pack('A16A12A6A6A8A10a2', $name, $o{date} // 1600000000, 501, 20, 100644, $o{size} // length $data, $o{end} // "`\n") .
        $data . "\n" x (length($data) % 2);
}

sub libraries {
    my $put = sub { my $name = shift; put("exe/$name.a", join '', "!<arch>\n", @_) };
    my $object = mach('<', type => 1);
    my $zeros = "\0" x 40;
    $put->('gnu', member('/', $zeros), member('a.o/', elf(2, 1, 0, 1, 62)));
    $put->('mach', member('__.SYMDEF', "\0" x 41), member('a.o', $object));
    # (long names are in front of the data)
    $put->('bsd', member('#1/20', pack('a20', '__.SYMDEF SORTED') . $zeros),
        member('#1/12', pack('a12', 'a.o') . mach('<', magic => 0xfeedfacf, cpu => 0x100000c, subtype => 0, type => 1)));
    $put->('bsdlen', member('#1/300', "\0" x 400));
    $put->('bsdlenbig', member('#1/999999999999', "\0" x 400));
    $put->('bsdread', member('#1/200', "\0" x 10));
    $put->('many', map({ member("f$_", "\0" x 30) } 0 .. 11), member('z.o', $object));
    $put->('many9', map({ member("f$_", "\0" x 31) } 0 .. 8), member('z.o', $object));
    $put->('badend', member('a.o', $zeros, end => 'xx'));
    $put->('badend2', member('a.o', $zeros), member('b.o', $zeros, end => 'xx'));
    $put->('badsize', member('a.o', $zeros, size => 'x'));
    $put->('hugesize', member('a.o', $zeros, size => 9999999999));
    $put->('baddate', member('a.o', $zeros, date => 'hello'));
    $put->('only');
    $put->('short', member('a.o', "\0" x 20));
}

sub scripts {
    my %script = (
        'a.pl' => "#!/usr/bin/perl -w\nprint 1;\n", 'b.sh' => "#!/bin/sh\n", 'c.py' => "#! /usr/bin/env python3\n",
        'd.rb' => "#!/usr/local/bin/ruby\n", 'e.php' => "#!/usr/bin/env -S php -q\n", 'f.zsh' => '#!/bin/zsh',
        'g.awk' => "#!/usr/bin/awk -f\n", 'h.env' => "#!/usr/bin/env node\n", 'i.txt' => "#! /opt/my dir/bin/perl\n",
        'j.bash' => "#!/bin/env perl\n#!python", 'k.fish' => "#!/usr/bin/fish\n", 'l.csh' => "#!\n/bin/csh\n",
        'm.pl' => "#!/usr/bin/env\n# perl", 'n.py' => "#!/usr/bin/python3.11\n",
    );
    put("exe/script_$_", $script{$_}) foreach sort keys %script;
}

sub help_files {
    my $help = pack 'a4V5C16x40', 'ITSF', 3, 0x60, 1, 0x12345678, 0x409,
        0x10, 0xfd, 1, 0x7c, 0xaa, 0x7b, 0xd0, 0x11, 0x9e, 0x0c, 0, 0xa0, 0xc9, 0x22, 0xe6, 0xec;
    put('exe/help.chm', $help);
    put('exe/lang.chm', changed($help, 20, pack 'V', 0x9999));
    put('exe/bad.chm', changed($help, 30, 'x'));
    put('exe/short.chm', substr $help, 0, 55);
}

1;
