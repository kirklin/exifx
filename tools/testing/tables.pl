#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write test cases for the conversions of all tags in ExifTool's tables, with the results
# of ExifTool. "cargo xtask tables" runs this and compares the results with exifx.
#
# Usage: tables.pl EXIFTOOL_DIR OUTPUT_DIR PROCESSES [PART...]
#
# The files are text, with fields separated by tabs. Values are written as described in
# Gen.pm. The first letter of a line gives its type:
#
#   R DATA                          content of the file that conversions can read from
#   T TABLE                         the following lines are for this table
#   S N STATE                       members and options (!NAME) of the ExifTool object
#   G ID INDEX NAME                 the following lines are for this tag. INDEX is the number
#                                   of the definition if there are several with the same ID.
#   C STATE FORMAT COUNT DATA  INDEX
#                                   which definition is used for a value: "-" none, "?" more
#                                   must be known. DATA is "-" if the value isn't given.
#   V STATE RAW  RESULT             conversion of a raw value
#   D N TABLE ID INDEX              a tag to calculate Composite tags from
#   X STATE {I=[N,RAW]}  RESULT     conversion of a Composite tag from the raw values of others
#   P STATE TYPE VALUE  RESULT ERROR WARNINGS
#                                   inverse conversion. TYPE is PrintConv or ValueConv.
#   B STATE ORDER START LENGTH RAF  TAG...
#                                   all tags that are found when a part of the file with the
#                                   extension .bin is processed as a directory with this table.
#                                   ORDER is the byte order; RAF is 1 if the data is also
#                                   available as a file.
#
# RESULT stands for these fields: raw value that is stored ("-" if none), result of
# ValueConv ("=" if it is the same), result of PrintConv ("=" if it is the same as the
# one before), other tags including warnings, members of the ExifTool object that have been
# changed.
#
# TAG has these fields separated by "|": tag key, the first three fields of RESULT, and groups
# that differ from those of the table ("G1=...").

use strict;
use warnings;
use FindBin;
use lib $FindBin::Bin;
use Gen;
use POSIX ();
$^W = 1;     # (the exiftool script enables warnings as well)

# show the warnings of the modules too, as the exiftool application does
$^W = 1;

# start again with a fixed order of hash keys
unless (defined $ENV{PERL_HASH_SEED} and $ENV{PERL_HASH_SEED} eq '0') {
    @ENV{'PERL_HASH_SEED', 'PERL_PERTURB_KEYS'} = (0, 0);
    exec $^X, $0, @ARGV or die "Can't run $^X: $!\n";
}

my ($dir, $out, $jobs, @only) = @ARGV;
defined $jobs or die "Usage: $0 EXIFTOOL_DIR OUTPUT_DIR PROCESSES [PART...]\n";

# conversions with a result that isn't always the same
my $varies = qr/\btime\(|\btime\b\s*[;),]|TimeNow|NewGUID|\brand\b|localtime\(\)|\$\$\s*[.,]/;

my $data;       # content of the file that conversions can read from
my $et;
my $fh;
my $bin;        # file with binary data
my $table;
my $module;
my $address = qr/\(0x[0-9a-f]{6,}\)/;     # (part of a reference as text)
my %seen;       # conversions that have been tested with all values
my %states;     # number of each state
my $last = {};
my %by_name;    # tag name => list of [ table name, ID, index, definition ]
my %cand;       # tags used for Composite tags => number

# Exif tags first since these are the most common ones
sub sort_tables {
    my @t = sort keys %Image::ExifTool::allTables;
    return +(grep(/::Exif::Main$/, @t), grep(!/::Exif::Main$/, @t));
}

# Divide the work into parts of about the same size
sub parts {
    my $mods = Gen::tables_by_module();
    my @parts;
    foreach my $mod (sort keys %$mods) {
        my ($n, $size) = (0, 1e9);
        foreach my $name (@{$$mods{$mod}}) {
            my $weight = 3 + scalar Gen::tags(Image::ExifTool::GetTagTable($name));
            $weight *= 6 if $name =~ /::Composite$/;
            if ($size + $weight > 800) {
                push @parts, { name => $mod . '-' . ++$n, module => $mod, size => 0, tables => [] };
                $size = 0;
            }
            $size += $weight;
            $parts[-1]{size} = $size;
            push @{$parts[-1]{tables}}, $name;
        }
    }
    return sort { $$b{size} <=> $$a{size} or $$a{name} cmp $$b{name} } @parts;
}

# Run each part in a process of its own
sub run_parts {
    my @parts = @_;
    my ($running, $failed, %name) = (0, 0);
    while (@parts or $running) {
        if (@parts and $running < $jobs) {
            my $part = shift @parts;
            my $pid = fork;
            defined $pid or die "Can't fork: $!\n";
            unless ($pid) {
                eval { run_part($part); 1 } or do { print STDERR "$$part{name}: $@"; POSIX::_exit(1) };
                POSIX::_exit(0);
            }
            ++$running;
            $name{$pid} = $$part{name};
            next;
        }
        my $pid = wait;
        $? and print(STDERR "$name{$pid} failed (status $?)\n"), ++$failed;
        --$running;
    }
    exit($failed ? 1 : 0);
}

sub run_part {
    my $part = shift;
    my $path = "$out/$$part{name}.txt";
    open $fh, '>', "$path.tmp" or die "Can't write $path.tmp: $!\n";
    binmode $fh;
    open $bin, '>', "$out/$$part{name}.bin" or die "Can't write $path: $!\n";
    binmode $bin;
    $module = $$part{module};
    Gen::seed($$part{name});
    $data = "\xff\xd8\xff\xdb" . Gen::noise(400) . "\xff\xd9" . Gen::noise(1500);
    print $fh "R\t", Gen::esc($data), "\n";
    $et = Image::ExifTool->new;
    foreach my $name (@{$$part{tables}}) {
        Gen::seed($name);
        test_table($name);
    }
    close $bin or die "Can't write $path: $!\n";
    close $fh or die "Can't write $path: $!\n";
    rename "$path.tmp", $path or die "Can't rename $path.tmp: $!\n";
}

#------------------------------------------------------------------------------

sub test_table {
    my $name = shift;
    $table = Image::ExifTool::GetTagTable($name) or return;
    print $fh "T\t$name\n";
    foreach (Gen::tags($table)) {
        my ($id, $i, $info, $n) = @$_;
        ref $info eq 'HASH' or next;
        print $fh join("\t", 'G', Gen::esc($id), $i, Gen::esc($$info{Name})), "\n";
        conditions($id) if $i == 0;
        my @src = Gen::sources(map $$info{$_}, qw(RawConv ValueConv PrintConv));
        next if grep /$varies/, @src;
        my $printed = $$info{IsComposite} ? composite($info, @src) : forward($info, @src);
        inverse($info, $printed);
    }
    Gen::seed("$name directory");
    directories();
}

sub state_num {
    my $text = Gen::enc(shift);
    unless ($states{$text}) {
        $states{$text} = keys(%states) + 1;
        print $fh "S\t$states{$text}\t$text\n";
    }
    return $states{$text};
}

# Prepare the ExifTool object
# Inputs: 0) state, 1) optional reference to the content of the file being read
sub begin {
    my ($state, $file) = @_;
    delete $$et{$_} foreach grep !/^!/, keys %$last;
    Gen::reset_options($et, $last);
    Gen::set_state($et, $state);
    $last = $state;
    $$et{RAF} = File::RandomAccess->new($file || \$data);
    # (without a name, ExtractInfo gets a list of all types from GetFileType)
    $$et{FILENAME} = '';
}

# Run some code, but not for longer than a few seconds
# Inputs: 0) code reference, 1) description for the message
sub limited {
    my ($code, $what) = @_;
    my $timeout;
    # (Perl calls the handler between two operations, so this is safe)
    local $SIG{ALRM} = sub { $timeout = 1; die "timeout\n" };
    local $SIG{__WARN__} = sub { };
    alarm 2;
    my $ok = eval { &$code(); 1 };
    alarm 0;
    print STDERR "timeout: $$table{TABLE_NAME} $what\n" if $timeout;
    return $ok && !$timeout;
}

# Get a conversion result as text
sub result {
    my ($key, $val, $prt, $state, @known) = @_;
    my @f = ('-', '=', '=');
    if (defined $key) {
        $f[0] = Gen::out($$et{VALUE}{$key});
        $val = defined $val ? Gen::out($val) : '-';
        $prt = defined $prt ? Gen::out($prt) : '-';
        $f[1] = $val unless $val eq $f[0];
        $f[2] = $prt unless $prt eq $val;
    }
    my %known = map { $_ => 1 } @known;
    $known{$key} = 1 if defined $key;
    my @others = map { Gen::esc($_) . '=' . Gen::out($$et{VALUE}{$_}) } sort grep { not $known{$_} } keys %{$$et{VALUE}};
    if (defined $key and my $extra = $$et{TAG_EXTRA}{$key}) {
        push @others, map "*$_=" . Gen::out($$extra{$_}), grep defined $$extra{$_}, sort keys %$extra;
    }
    my @members;
    foreach my $name (sort grep /[a-z]/, keys %$et) {
        my $new = Gen::out($$et{$name});
        my $old = $$state{$name};
        next if defined $old ? Gen::out($old) eq $new : $name =~ /^(Make|Model|CameraType|FileType)$/ && $$et{$name} eq '';
        push @members, "$name=$new";
    }
    return ($f[0], $f[1], $f[2], @others ? join(',', @others) : '-', @members ? join(',', @members) : '-');
}

# Call a function with pairs of values and states so that all values and all states are used
sub combine {
    my ($values, $states, $code) = @_;
    my ($v, $s) = (scalar @$values, scalar @$states);
    return unless $v;
    my $n = $s > 1 ? ($v * 2 > $s * 3 ? $v * 2 : $s * 3) : $v;
    for (my $k = 0; $k < $n; ++$k) {
        my $i = $k % $v;
        &$code($$values[$i], $$states[($k + int($k / $v)) % $s]);
    }
}

# Identify a combination of conversions
sub signature { return join "\0", map { defined $_ ? ref $_ ? $_ + 0 : $_ : '' } @_ }

#------------------------------------------------------------------------------
# conditions

sub conditions {
    my $id = shift;
    my $entry = $$table{$id};
    my @list = ref $entry eq 'ARRAY' ? @$entry : $entry;
    my @cond = grep defined, map $$_{Condition}, @list or return;
    my $facts = Gen::facts({ }, $module, 60, @cond);
    my @states = Gen::states($facts, 200);
    $_ = { %$_, '!Unknown' => 1 } foreach @states;
    my @val = grep !/^-?[\d.]+$/, @{$$facts{'$val'} || []};
    push @val, "\0" x 20, Gen::noise(3), Gen::noise(60), Gen::noise(700);
    my @format = (@{$$facts{'$format'} || []}, 'int16u', 'undef', 'string', 'int32s');
    my @count = (@{$$facts{'$count'} || []}, 1, 100);
    my $n = 0;
    foreach (scalar @states, map 2 * $_, scalar @val, scalar @format, scalar @count) { $n = $_ if $n < $_ }
    my $needs = grep /\$(count|format|\$valPt)/, @cond;
    $n *= 2 if $needs;
    for (my $k = 0; $k < $n; ++$k) {
        my $state = $states[$k % @states];
        # (some members are only set in real files)
        my @arg;
        my $p = Gen::rnd(8);
        if ($p or $needs) {
            my $val = $val[($k + int($k / @val)) % @val];
            @arg = (\$val, $format[Gen::rnd(scalar @format)], $count[Gen::rnd(scalar @count)]);
            $#arg = 0 if $p == 1;
        }
        test_condition($state, $id, \@list, @arg);
    }
}

sub test_condition {
    my ($state, $id, $list, @arg) = @_;
    my $num = state_num($state);
    begin($state);
    my $info;
    limited(sub { $info = $et->GetTagInfo($table, $id, @arg) }, "condition of $id") or return;
    my $index = '-';
    if (ref $info) {
        ($index) = grep $$list[$_] == $info, 0..$#$list;
        $index = '*' unless defined $index;
    } elsif (defined $info) {
        $index = '?';
    }
    my ($val, $format, $count) = @arg;
    print $fh join("\t", 'C', $num, defined $format ? $format : '-', defined $count ? $count : '-',
        $val ? Gen::esc($$val) : '-', $index), "\n";
}

#------------------------------------------------------------------------------
# raw value to printed value

# Returns: list of results
sub forward {
    my ($info, @src) = @_;
    my @conv = map $$info{$_}, qw(RawConv ValueConv PrintConv);
    $conv[2] = $$table{PRINT_CONV} unless defined $conv[2];
    my $all = 0;
    if (grep defined, @conv and not $seen{signature(@conv, Gen::format_of($info, $table), $$info{List})}++) {
        # (lookups are simple)
        $all = grep(defined && ref ne 'HASH', @conv) ? 2 : 1;
    }
    my $facts = Gen::facts({ }, $module, 12, @src);
    my @values = $$info{Struct} ? map(Gen::struct_value($$info{Struct}, 0), 1..4) :
        Gen::raw_values($info, $table, $all, $$facts{'$val'});
    @values = map [ $_, Gen::struct_value($$info{Struct}, 0) ], @values if $$info{Struct} and $$info{List};
    my @states = Gen::states($facts, $all ? 40 : 3);
    my $no_ref = (defined $conv[0] and not ref $conv[0] and $conv[0] !~ /\bref\b|\$\$val|\@\$val/ and not $$info{Struct});
    my (@val, @prt, %val, %prt);
    combine(\@values, \@states, sub {
        my ($raw, $state) = @_;
        # (binary data is only passed as a reference if RawConv can handle it)
        return if ref $raw and $no_ref;
        my $text = Gen::enc($raw);
        my $num = state_num($state);
        my ($key, $val, $prt, @result, @in);
        # (some conversions use the address of a reference as a number, which is
        # different the second time)
        foreach my $try (0 .. (ref $raw ? 1 : 0)) {
            begin($state);
            push @in, Gen::dec($text);
            limited(sub {
                $key = $et->FoundTag($info, $in[-1]);
                ($val, $prt) = $et->GetValue($key, 'Both') if defined $key;
            }, "$$info{Name} $text") or return;
            $result[$try] = join "\t", result($key, $val, $prt, $state);
        }
        return if @result > 1 and $result[0] ne $result[1];
        print $fh join("\t", 'V', $num, $text, $result[0]), "\n";
        push @val, $val if defined $val and not ref $val and $val !~ $address and not $val{$val}++;
        push @prt, $prt if defined $prt and not ref $prt and $prt !~ $address and not $prt{$prt}++;
    });
    return [ \@val, \@prt ];
}

#------------------------------------------------------------------------------
# Composite tags

# Get tags that match a name in Require or Desire
sub find_sources {
    my $name = shift;
    my $group = $name =~ s/^(.*):// ? $1 : '';
    my @list = grep { not ref $$_[3]{SubDirectory} } @{$by_name{$name} || []};
    my %groups = map { $_ => 1 } split /:/, $group;
    delete $groups{Main};
    my @match = grep {
        my ($info, $t) = ($$_[3], Image::ExifTool::GetTagTable($$_[0]));
        my $g = $$t{GROUPS} || { };
        my %have = map { defined $_ ? ($_ => 1) : () } values(%$g), values(%{$$info{Groups} || { }}), $$_[0] =~ /(\w+)::\w+$/;
        not grep { not $have{$_} } keys %groups;
    } @list;
    @match = @list unless @match;
    $#match = 3 if @match > 4;
    return @match;
}

sub candidate {
    my ($name, $id, $i) = @_;
    my $text = join "\t", $name, Gen::esc($id), $i;
    unless ($cand{$text}) {
        $cand{$text} = keys(%cand) + 1;
        print $fh "D\t$cand{$text}\t$text\n";
    }
    return $cand{$text};
}

sub composite {
    my ($info, @src) = @_;
    my @need;
    foreach my $set (qw(Inhibit Desire Require)) {
        my $names = $$info{$set} or next;
        $need[$_] = [ $set, $$names{$_} ] foreach keys %$names;
    }
    # (ExifTool stops at the first number that isn't used)
    my ($gap) = grep { not $need[$_] } 0..$#need;
    $#need = $gap - 1 if defined $gap;
    my $facts = Gen::facts({ }, $module, 12, @src);
    my @states = Gen::states($facts, 12);
    my @plain = (@{$$facts{'$val'} || []}, 1, 2, 0, '2023:05:17 12:34:56', '12:34:56', 'abc', '1.5 2.5 3.5', '35', '0.5', 'N', '+02:00', '78');
    my (@sources, @values);
    foreach my $i (0..$#need) {
        my @found = find_sources($need[$i][1]);
        foreach my $src (@found) {
            my ($name, $id, $n, $def) = @$src;
            my $t = Image::ExifTool::GetTagTable($name);
            # (take values that the tag accepts)
            my $f = Gen::facts({ }, $module, 6, Gen::sources(map $$def{$_}, qw(RawConv ValueConv PrintConv)));
            my @raw = grep { not ref $_ or $$def{List} } Gen::raw_values($def, $t, 1, $$f{'$val'});
            @raw = map { $raw[@raw * $_ / 30] } 0..29 if @raw > 30;
            push @{$sources[$i]}, [ candidate($name, $id, $n), $def, \@raw ];
        }
    }
    my $plain = candidate('Image::ExifTool::Extra', 'Comment', 0);
    my $comment = Image::ExifTool::GetTagTable('Image::ExifTool::Extra')->{Comment};
    my (@val, @prt, %val, %prt);
    my $n = @need ? 60 + 10 * @need : 1;
    $n = @states * 6 if $n < @states * 6;
    CASE: for (my $k = 0; $k < $n; ++$k) {
        my $state = $states[$k % @states];
        my %in;
        my $missing = Gen::rnd(4) == 0;
        foreach my $i (0..$#need) {
            next if $need[$i][0] eq 'Inhibit' or $missing and Gen::rnd(3) == 0;
            my $s = $sources[$i];
            if (not $s or Gen::rnd(4) == 0) {
                $in{$i} = [ $plain, $comment, Gen::pick(@plain) ];
            } else {
                my ($num, $def, $raw) = @{Gen::pick(@$s)};
                $in{$i} = [ $num, $def, Gen::pick(@$raw) ];
            }
        }
        my $text = Gen::enc({ map { $_ => [ $in{$_}[0], $in{$_}[2] ] } keys %in });
        my $args = Gen::dec($text);
        my $num = state_num($state);
        begin($state);
        my ($key, $val, $prt, %keys);
        limited(sub {
            my %order;
            foreach my $i (sort { $a <=> $b } keys %in) {
                my $k = $et->FoundTag($in{$i}[1], $$args{$i}[1]);
                $order{$$et{FILE_ORDER}{$k}} = $i if defined $k;
            }
            # (keys change when a tag with the same name is found)
            foreach my $k (keys %{$$et{FILE_ORDER}}) {
                my $i = $order{$$et{FILE_ORDER}{$k}};
                $keys{$i} = $k if defined $i;
            }
            foreach my $i (0..$#need) {
                next if defined $keys{$i} or $need[$i][0] eq 'Inhibit';
                # (this is how BuildCompositeTags marks missing tags)
                if ($need[$i][0] eq 'Require') { undef %keys; return }
                (my $name = $need[$i][1]) =~ s/.*://;
                $keys{$i} = "$name (0)";
            }
            # (the key of a source changes if it has the same name as the Composite tag)
            push @{$$et{COMP_KEYS}{$keys{$_}}}, [ \%keys, $_ ] foreach keys %keys;
            $key = $et->FoundTag($info, \%keys);
            ($val, $prt) = $et->GetValue($key, 'Both') if defined $key;
        }, "$$info{Name} $text") or next;
        next if @need and not %keys;
        print $fh join("\t", 'X', $num, $text, result($key, $val, $prt, $state, values %keys)), "\n";
        push @val, $val if defined $val and not ref $val and $val !~ $address and not $val{$val}++;
        push @prt, $prt if defined $prt and not ref $prt and $prt !~ $address and not $prt{$prt}++;
    }
    return [ \@val, \@prt ];
}

#------------------------------------------------------------------------------
# printed value to raw value

my @input = (
    '', ' ', 'abc', 'Unknown (5)', 'Unknown (0x12)', 'unknown (abc)', '0', '1', '7', '-3', '2.5', '1/60', '0x1f', '100000', '-0.01', '1e3',
    '+1.7', '1 2', '1 2 3', '1, 2, 3', '3.5 m', '50 mm', '10%', 'inf', 'undef', 'n/a', 'none', 'None', 'Off', 'on', 'Yes', 'no', 'n', 'Auto', 'auto',
    '2023:05:17 12:34:56', '2023:05:17 12:34:56.78-05:00', '2023-05-17 12:34', '2023:05', '2023', '12:34:56', '12:34:56+01:00', '20230517',
    'now', 'today', '43 deg 30\' 12.00" N', '43.5', '-118.25 W', '43 30 12.5 S', '18-55mm f/3.5-5.6', '18 55 3.5 5.6', "caf\xc3\xa9", "\0\1\2",
    'a very long value that does not fit into many of the fields of fixed size that exist in some of the maker notes',
    '[bit 3]', '(none)', '5; 6', '1;2', 'D850', "line\nfeed", '12345678901234567890', 'R98', 'N', 'S', 'True', 'false',
);

sub inverse {
    my ($info, $printed) = @_;
    my $w = $$info{Writable};
    $w = $$table{WRITABLE} && !$$info{SubDirectory} unless defined $w;
    return unless $w;
    my @conv = map $$info{$_}, qw(PrintConv PrintConvInv ValueConv ValueConvInv WriteCheck);
    my @src = Gen::sources(@conv[1,3,4]);
    return if grep /$varies/, @src;
    my $sig = signature(@conv, Gen::format_of($info, $table), $w, map $$info{$_}, qw(List Struct RawConvInv));
    my $all = not $seen{"inverse $sig"}++;
    my $facts = Gen::facts({ }, $module, 8, @src);
    my @states = Gen::states($facts, $all ? 8 : 2);
    my ($val, $prt) = @$printed;
    foreach my $type ('PrintConv', 'ValueConv') {
        my @in = @{$type eq 'PrintConv' ? $prt : $val};
        my $max = $all ? $type eq 'PrintConv' ? 60 : 15 : 3;
        @in = map $in[@in * $_ / $max], 0..$max-1 if @in > $max;
        if ($type eq 'PrintConv') {
            if (ref $$info{PrintConv} eq 'HASH') {
                my @names = grep { defined and not ref } map $$info{PrintConv}{$_}, Gen::lookup_keys($$info{PrintConv}, $all ? 300 : 3);
                push @in, @names;
                push @in, map { lc, substr($_, 0, 3), length > 4 ? substr($_, 2) : () } @names[0 .. ($#names > 4 ? 4 : $#names)] if $all;
                push @in, map $$info{PrintConv}{BITMASK}{$_}, sort keys %{$$info{PrintConv}{BITMASK} || { }} if $all;
            }
            push @in, struct_texts($$info{Struct}) if ref $$info{Struct};
        } elsif (not defined $conv[0] and not defined $conv[1]) {
            next;       # same as before
        }
        push @in, @{$$facts{'$val'} || []}, $type eq 'PrintConv' ? @input : @input[0..20] if $all;
        push @in, 'text', '12' unless $all;
        push @in, [ 'one', '2' ] if $$info{List};
        my %have;
        @in = grep { not $have{Gen::enc($_)}++ } @in;
        combine(\@in, \@states, sub {
            my ($value, $state) = @_;
            my $text = Gen::enc($value);
            my $num = state_num($state);
            begin($state);
            my ($raw, $err);
            limited(sub {
                ($raw, $err) = $et->ConvInv(Gen::dec($text), $info, $$info{Name}, 'Grp', $type);
            }, "$$info{Name} $type inverse $text") or return;
            my @warn = map { Gen::esc($_) . '=' . Gen::out($$et{VALUE}{$_}) } sort keys %{$$et{VALUE}};
            print $fh join("\t", 'P', $num, $type, $text, Gen::out($raw), Gen::out($err), @warn ? join(',', @warn) : '-'), "\n";
        });
    }
}

#------------------------------------------------------------------------------
# directories

my $longest = 20000;    # (a few tables have much larger offsets)

sub directories {
    my $proc = Gen::sub_name($$table{PROCESS_PROC}) or return;
    my $binary = $proc =~ /::Process(BinaryData|Enciphered|NikonEncrypted)$/;
    # the length that is needed for all tags
    my @tags = Gen::tags($table);
    my $inc = Image::ExifTool::FormatSize($$table{FORMAT} || 'int8u') || 1;
    my $full = 0;
    if ($binary) {
        foreach (@tags) {
            next unless $$_[0] =~ /^\d+(\.\d+)?$/;
            my $end = (int($$_[0]) + 1) * $inc + 8;
            $full = $end if $full < $end and $end < $longest;
        }
    }
    $full = 200 if $full < 200 and not $binary;
    # everything that conditions depend on
    my @src = map { @{$$_[2]}{qw(Condition Hook RawConv)} } grep { ref $$_[2] eq 'HASH' } @tags;
    push @src, $$table{PROCESS_PROC} unless $proc =~ /::ProcessBinaryData$/;
    my @text = Gen::sources(@src);
    return if grep /$varies/, @text;
    my $facts = Gen::facts({ }, $module, 12, @text);
    delete $$facts{'!Unknown'};     # (this is slow, so only use it with short data)
    my @states = Gen::states($facts, 10);
    # each run has new data
    my $runs = @states > 6 ? scalar @states : 6;
    for (my $k = 0; $k < $runs; ++$k) {
        my $order = $k % 2 ? 'II' : 'MM';
        my $data = Gen::binary_data($table, $full, $order);
        directory($states[$k % @states], $order, $data, $full, not $binary && $k % 3 == 2);
        next if $k;
        # incomplete data
        my %seen = ($full => 1);
        foreach my $len (0, 1, 2, 5, 10, 30, int($full / 2), $full - 1) {
            directory($states[-1], $order, $data, $len, 0) if $len >= 0 and $len < $full and not $seen{$len}++;
        }
        # tags that aren't known
        my $short = $full < 120 ? $full : 120;
        directory({ %{$states[-1]}, '!Unknown' => 2 }, $order, $data, $short, 0);
    }
    my $len = $full > 1000 ? 1000 : $full;
    directory($states[0], 'MM', Gen::noise($len + 20), $len + 20, 0);
    directory($states[-1], 'II', "\0" x $len, $len, 0);
}

# Process data with the current table
# Inputs: 0) state, 1) byte order, 2) data, 3) length to use, 4) true to give access to the file
my ($saved, $saved_pos) = ('', 0);
sub directory {
    my ($state, $order, $all, $len, $raf) = @_;
    my $num = state_num($state);
    my $data = substr $all, 0, $len;
    begin($state, \$data);
    Image::ExifTool::SetByteOrder($order);
    my %dir = (DataPt => \$data, DataPos => 0, DataLen => $len, DirStart => 0, DirLen => $len, Base => 0, DirName => 'Test', Parent => 'Test');
    $dir{RAF} = $$et{RAF} if $raf;
    my @found;
    limited(sub {
        $et->ProcessDirectory(\%dir, $table);
        my $place = $$et{FILE_ORDER};
        my @keys = sort { $$place{$a} <=> $$place{$b} } keys %{$$et{VALUE}};
        foreach my $key (grep !/^(Warning|Error)/, @keys) {
            my ($val, $prt) = $et->GetValue($key, 'Both');
            my @r = result($key, $val, $prt, {});
            my $extra = $$et{TAG_EXTRA}{$key} || { };
            my @groups = map "$_=" . Gen::esc($$extra{$_}), grep { defined $$extra{$_} } qw(G0 G1 G3);
            push @found, join '|', Gen::esc($key), @r[0..2], @groups ? join(',', @groups) : '-';
        }
        # (conversions may add warnings)
        push @found, map { join '|', Gen::esc($_), Gen::out($$et{VALUE}{$_}), '=', '=', '-' }
            sort { $$place{$a} <=> $$place{$b} } grep /^(Warning|Error)/, keys %{$$et{VALUE}};
    }, "directory of $len bytes") or return;
    return if grep /$address/, @found;
    unless ($saved eq $all) {
        $saved = $all;
        $saved_pos = tell $bin;
        print $bin $all;
    }
    print $fh join("\t", 'B', $num, $order, $saved_pos, $len, $raf ? 1 : 0, @found), "\n";
}

# Structures as they are written on the command line
sub struct_texts {
    my $struct = shift;
    my @fields = grep { ref $$struct{$_} eq 'HASH' and not /^GROUPS$/ } sort keys %$struct;
    my @out = ('{}', '{abc=1}', 'not a structure', '{');
    push @out, '{' . join(',', map "$_=1", @fields) . '}' if @fields;
    push @out, '{' . lc($fields[0]) . "=a|,b,$fields[-1]=[x,y]}" if @fields;
    return @out;
}

#------------------------------------------------------------------------------
# (at the end, after all variables have been set)

Gen::load($dir);
foreach my $name (sort_tables()) {
    my @tags = Gen::tags(Image::ExifTool::GetTagTable($name));
    next if $name =~ /::Composite$/;
    push @{$by_name{$$_[2]{Name}}}, [ $name, @$_[0..2] ] foreach @tags;
}
run_parts(grep { my $name = $$_{name}; not @only or grep { $_ eq $name } @only } parts());
