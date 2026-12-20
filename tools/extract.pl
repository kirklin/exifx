#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Extract the static data of ExifTool (tag tables, lookups, constants) from its
# Perl modules into the text files under crates/exifx/data.
#
# Usage: extract.pl EXIFTOOL_DIR OUT_DIR
#
# Every package variable and every file-scope lexical of the ExifTool modules is
# written, with one JSON value per line:
#
#   {"hash": NAME}         start of a hash; followed by [KEY, VALUE] lines
#   {"array": NAME}        start of an array; followed by [VALUE] lines
#   {"scalar": NAME, "value": VALUE}
#
# NAME is "Image::ExifTool::Canon::Main" for a package variable, or
# "Canon.pm/name" for a file-scope lexical ("my %name" in Canon.pm).
#
# Values are plain JSON except for these single-key objects:
#
#   {"$code": NAME}        reference to a named subroutine
#   {"$sub": SOURCE}       anonymous subroutine (file name, colon, Perl source)
#   {"$ref": [NAME,KEY..]} the same reference as found at this other place
#   {"$scalar": VALUE}     reference to a scalar
#   {"$bin": TEXT}         byte string that isn't valid UTF-8 (one char per byte)
#   {"$glob": NAME}        reference to a file handle
#   {"$hash": [[K,V]..]}   hash with keys that aren't valid UTF-8

use strict;
use warnings;
no warnings qw(once redefine prototype);
use B ();
use Scalar::Util qw(refaddr reftype blessed);

my ($src, $out) = @ARGV;
defined $out and -d "$src/lib/Image/ExifTool" or die "Usage: extract.pl EXIFTOOL_DIR OUT_DIR\n";
my $lib = "$src/lib";

#------------------------------------------------------------------------------
# load the modules, making file-scope lexicals reachable

our %LEX;       # file => { '%name' => ref }
my %source;     # file => source code
my %deps;       # file => [ modules loaded at file scope ]

sub slurp { my $f = shift; open my $fh, '<:raw', $f or die "$f: $!"; local $/; my $d = <$fh>; $d }

unshift @INC, sub {
    my ($self, $file) = @_;
    my $path = "$lib/$file";
    return undef unless $file =~ m{^Image/ExifTool} and -f $path;
    my $code = slurp($path);
    $source{$file} = $code;
    (my $body = $code) =~ s/^__END__.*//ms;
    my %names;
    while ($body =~ /^my\s*(?:\(([^)]*)\)|([%\@\$]\w+))/mg) {
        my $list = defined $1 ? $1 : $2;
        $names{$_} = 1 foreach $list =~ /[%\@\$]\w+/g;
    }
    while ($body =~ /^(?:use|require)\s+(Image::ExifTool[\w:]*)/mg) {
        push @{$deps{$file}}, $1;
    }
    # changes made to the tables when the writer is loaded are done by the port
    if ($file eq 'Image/ExifTool/WriteQuickTime.pl') {
        $code =~ s/^\{\n(    my \$itemList)/if (0) {\n$1/m or die "WriteQuickTime.pl has changed";
    }
    my $reg = join ', ', map { "'$_' => \\$_" } sort keys %names;
    my $n = 0;
    # line of the final "1;"
    my $pos;
    while ($code =~ /^1;/mg) { $pos = $-[0]; last }
    defined $pos or die "$file: no final 1;";
    my $line = 1 + (substr($code, 0, $pos) =~ tr/\n//);
    substr($code, $pos, 0) = "\$main::LEX{'$file'} = { $reg };\n#line $line \"$path\"\n";
    $code = "#line 1 \"$path\"\n$code";
    $INC{$file} = $path;
    open my $fh, '<', \$code or die;
    return $fh;
};

push @INC, $lib;
$Image::ExifTool::configFile = '';              # no configuration file
$Image::ExifTool::Geolocation::geoDir = '';     # don't load the database

require Image::ExifTool;

my (@composite, @added);
*Image::ExifTool::AddCompositeTags = sub { push @composite, $_[0] };
*Image::ExifTool::AddTagToTable = sub { push @added, [@_] };

my (@pm, @pl);
{
    opendir my $dh, "$lib/Image/ExifTool" or die;
    my @all = sort readdir $dh;
    @pm = grep { /\.pm$/ and not /^BuildTagLookup/ } @all;
    @pl = grep /\.pl$/, @all;
}
{
    local $SIG{__WARN__} = sub { print STDERR "load: @_" };
    require "Image/ExifTool/$_" foreach @pm, @pl;
}
@added == 1 or die "unexpected number of tags added when loading modules: " . @added;

# these depend on how and from where the modules were loaded
undef $Image::ExifTool::Geolocation::geoDir;
undef ${$LEX{'Image/ExifTool/Geolocation.pm'}{'$defaultDir'}};

#------------------------------------------------------------------------------
# name every variable

my %root;       # address => name
my %rootRef;    # name => ref
my %rootFile;   # name => output file
my %alias;

sub add_root {
    my ($name, $ref, $file) = @_;
    my $addr = refaddr $ref;
    if ($root{$addr}) { $alias{$name} = $root{$addr}; return }
    $root{$addr} = $name;
    $rootRef{$name} = $ref;
    $rootFile{$name} = $file;
}

sub out_file {      # package => output file name
    my $pkg = shift;
    return 'ExifTool' if $pkg eq 'Image::ExifTool';
    $pkg =~ /^Image::ExifTool::(\w+)/ or return undef;
    return $1;
}

my (%skipPkg) = map { $_ => 1 } qw(EXPORT EXPORT_OK EXPORT_TAGS EXPORT_FAIL ISA BEGIN INC ENV);
my %seenPkg;

sub scan_package {
    my $pkg = shift;
    return if $seenPkg{$pkg}++;
    no strict 'refs';
    my $stash = \%{"${pkg}::"};
    my @sub;
    foreach my $sym (sort keys %$stash) {
        if ($sym =~ /^(\w+)::$/) { push @sub, "${pkg}::$1"; next }
        next if $skipPkg{$sym} or $sym !~ /^\w+$/ or $sym =~ /^_/;
        next unless ref(\$$stash{$sym}) eq 'GLOB';
        my $file = out_file($pkg) or next;
        my $h = *{$$stash{$sym}}{HASH};
        my $a = *{$$stash{$sym}}{ARRAY};
        my $s = *{$$stash{$sym}}{SCALAR};
        add_root("${pkg}::$sym", $h, $file) if $h and %$h;
        add_root("\@${pkg}::$sym", $a, $file) if $a and @$a;
        add_root("\$${pkg}::$sym", $s, $file) if $s and defined $$s;
    }
    scan_package($_) foreach @sub;
}

# lexicals come first so that data shared with a table is named after its variable
foreach my $file (sort keys %LEX) {
    (my $base = $file) =~ s{^Image/(ExifTool/)?}{};
    (my $of = $base) =~ s/\.p[lm]$//;
    foreach my $var (sort keys %{$LEX{$file}}) {
        my $ref = $LEX{$file}{$var};
        my $t = reftype $ref;
        next if $t eq 'HASH' and not %$ref or $t eq 'ARRAY' and not @$ref;
        next if $t eq 'SCALAR' and not defined $$ref;
        my ($sigil, $name) = $var =~ /^(.)(.*)/;
        add_root(($sigil eq '%' ? '' : $sigil) . "$base/$name", $ref, $of);
    }
}
scan_package('Image::ExifTool');

#------------------------------------------------------------------------------
# find data that is referenced from more than one place

my %count;      # address => number of references found
my %home;       # address => [ root name, key, ... ] of the first place
my %special = %Image::ExifTool::specialTags;

sub sort_keys {
    my ($h) = @_;
    my @k = keys %$h;
    my %rank;
    foreach (@k) {
        $rank{$_} = $special{$_} ? 0 : $_ eq 'Name' ? 1 : /^(?:0|-?[1-9]\d{0,17})$/ ? 2 : 3;
    }
    return sort { $rank{$a} <=> $rank{$b} or ($rank{$a} == 2 ? $a <=> $b : $a cmp $b) } @k;
}

my %dropTable = map { $_ => 1 } qw(NOTES TABLE_DESC_NOTES);

# documentation that has no effect on ExifTool itself
sub is_doc {
    my ($path, $key, $val) = @_;
    return 0 if ref $val;
    # (NOTES is also a key of %specialTags and %specialStruct, with a value of 1)
    return 1 if $key eq 'NOTES' and @$path == 1 and $val ne '1';
    # (the Notes entry of a tag, but not one belonging to a PrintConv or tag table)
    return 1 if $key eq 'Notes' and @$path >= 2 and $$path[-1] !~ /Conv$/;
    return 0;
}

sub survey {
    my ($ref, $path) = @_;
    my $addr = refaddr $ref;
    if ($root{$addr} and @$path > 1) { return }     # has a name of its own
    if ($count{$addr}++) { return }
    $home{$addr} = $path;
    my $t = reftype $ref;
    if ($t eq 'HASH') {
        foreach (sort_keys($ref)) {
            next if is_doc($path, $_, $$ref{$_});
            survey($$ref{$_}, [ @$path, $_ ]) if ref $$ref{$_};
        }
    } elsif ($t eq 'ARRAY') {
        foreach (0..$#$ref) { survey($$ref[$_], [ @$path, $_ ]) if ref $$ref[$_] }
    } elsif ($t eq 'REF' or $t eq 'SCALAR') {
        survey($$ref, [ @$path, '$' ]) if ref $$ref;
    }
}

sub root_order {
    my ($x, $y) = map { m{/} ? "0$_" : "1$_" } @_;
    return $x cmp $y;
}
my @roots = sort { root_order($a, $b) } keys %rootRef;
survey($rootRef{$_}, [ $_ ]) foreach @roots;

#------------------------------------------------------------------------------
# JSON output

my (%anon, $anonCount);

# key of a hash (a reference used as a key is replaced by the name of the variable)
sub key_name {
    my $key = shift;
    return $key =~ /^[A-Z]+\((0x[0-9a-f]+)\)$/ && $root{hex $1} || $key;
}

sub is_text { my $s = shift; return utf8::decode(my $t = $s) }

sub jstr {
    my $s = shift;      # (must be valid UTF-8)
    die "wide character in string" if utf8::is_utf8($s) and $s =~ /[^\0-\xff]/;
    utf8::downgrade($s);
    $s =~ s/([\x00-\x1f"\\\x7f])/$1 eq '"' ? '\\"' : $1 eq '\\' ? '\\\\' : $1 eq "\n" ? '\\n' : $1 eq "\t" ? '\\t' : sprintf('\\u%.4x', ord $1)/eg;
    return "\"$s\"";
}

sub jval_str {
    my $s = shift;
    die "wide character in string" if utf8::is_utf8($s) and $s =~ /[^\0-\xff]/;
    utf8::downgrade($s);
    return jstr($s) if is_text($s);
    (my $t = $s) =~ s/([\x80-\xff])/chr(0xc0 | ord($1) >> 6) . chr(0x80 | ord($1) & 0x3f)/eg;
    return '{"$bin":' . jstr($t) . '}';
}

sub scalar_json {
    my $r = \$_[0];
    return 'null' unless defined $$r;
    my $b = B::svref_2object($r);
    my $f = $b->FLAGS;
    if ($f & B::SVf_POK) { return jval_str("$$r") }
    if ($f & B::SVf_IOK) { return sprintf($f & B::SVf_IVisUV ? '%u' : '%d', $$r) }
    if ($f & B::SVf_NOK) {
        my $n = sprintf('%.17g', $$r);
        for (1..16) { my $m = sprintf("%.${_}g", $$r); if ($m == $$r) { $n = $m; last } }
        $n .= '.0' unless $n =~ /[.eE]/;
        die "bad number $n" unless $n =~ /^-?\d/;
        return $n;
    }
    return jval_str("$$r");
}

# get Perl source of an anonymous subroutine
sub sub_source {
    my $cv = shift;
    my $b = B::svref_2object($cv);
    my $addr = refaddr $cv;
    return $anon{$addr} if $anon{$addr};
    my $op = $b->START;
    $op = $op->next while $$op and not $op->can('line');
    my ($file, $line) = ($op->file, $op->line);
    $file =~ s{^\Q$lib\E/}{};
    my @lines = split /^/, $source{$file} or die "no source for $file";
    my $n = $line - 1;
    --$n until $n < 0 or $lines[$n] =~ /\bsub\s*(\([^)]*\)\s*)?(\{|$)/;
    $n >= 0 or die "$file:$line: sub not found";
    my @m = $lines[$n] =~ /\bsub\b/g;
    @m == 1 or die "$file:$n: more than one sub on this line";
    my $text = join '', @lines[$n .. ($n + 400 > $#lines ? $#lines : $n + 400)];
    $text =~ s/^.*?\bsub\b/sub/;
    require PPI;
    my $doc = PPI::Document->new(\$text) or die;
    my $block = $doc->find_first('PPI::Structure::Block') or die "$file:$line: no block";
    ++$anonCount;
    $file =~ s{^Image/(ExifTool/)?}{};
    return $anon{$addr} = "$file:sub " . $block->content;
}

sub is_marker { my @k = keys %{$_[0]}; return @k == 1 && $k[0] =~ /^\$/ }

sub json {
    my ($path, $top) = @_[1,2];
    return scalar_json($_[0]) unless ref $_[0];
    my $ref = $_[0];
    my $addr = refaddr $ref;
    if (reftype $ref eq 'CODE') {
        my $gv = B::svref_2object($ref)->GV;
        my $name = $gv->STASH->NAME . '::' . $gv->NAME;
        return '{"$code":' . jstr($name) . '}' unless $name =~ /__ANON__$/;
        return '{"$sub":' . jstr(sub_source($ref)) . '}';
    }
    unless ($top) {
        if ($root{$addr}) { return '{"$ref":[' . jstr($root{$addr}) . ']}' }
        my $h = $home{$addr} or die "no home for @$path";
        if ("@$h" ne "@$path") {
            return '{"$ref":[' . join(',', map jval_str($_), @$h) . ']}';
        }
    }
    my $t = reftype $ref;
    if ($t eq 'HASH') {
        die "blessed hash at @$path" if blessed $ref;
        my @items;
        my $odd = is_marker($ref) || grep { not is_text($_) } keys %$ref;
        foreach (sort_keys($ref)) {
            next if is_doc($path, $_, $$ref{$_});
            my $v = json($$ref{$_}, [ @$path, $_ ]);
            my $k = key_name($_);
            push @items, $odd ? '[' . jval_str($k) . ",$v]" : jstr($k) . ":$v";
        }
        my $j = join ',', @items;
        return $odd ? "{\"\$hash\":[$j]}" : "{$j}";
    } elsif ($t eq 'ARRAY') {
        return '[' . join(',', map { json($$ref[$_], [ @$path, $_ ]) } 0..$#$ref) . ']';
    } elsif ($t eq 'SCALAR' or $t eq 'REF') {
        return '{"$scalar":' . json($$ref, [ @$path, '$' ]) . '}';
    } elsif ($t eq 'REGEXP') {
        return '{"$re":' . jstr("$ref") . '}';
    } elsif ($t eq 'GLOB') {
        return '{"$glob":' . jstr(*$ref{NAME}) . '}';
    }
    die "can't write $t at @$path";
}

my %text;       # output file => text

sub write_root {
    my $name = shift;
    my $ref = $rootRef{$name};
    my $t = reftype $ref;
    my $fh = \$text{$rootFile{$name}};
    (my $n = $name) =~ s/^[\$\@]//;
    if ($t eq 'HASH') {
        $$fh .= '{"hash":' . jstr($n) . "}\n";
        foreach (sort_keys($ref)) {
            next if is_doc([ $name ], $_, $$ref{$_});
            $$fh .= '[' . jval_str(key_name($_)) . ',' . json($$ref{$_}, [ $name, $_ ]) . "]\n";
        }
    } elsif ($t eq 'ARRAY') {
        $$fh .= '{"array":' . jstr($n) . "}\n";
        $$fh .= '[' . json($$ref[$_], [ $name, $_ ]) . "]\n" foreach 0..$#$ref;
    } else {
        return if $t eq 'GLOB';
        $$fh .= '{"scalar":' . jstr($n) . ',"value":' . json($$ref, [ $name, '$' ]) . "}\n";
    }
}

write_root($_) foreach @roots;

#------------------------------------------------------------------------------
# character sets and languages

sub load_dir {
    my ($dir, $prefix) = @_;
    opendir my $dh, "$lib/Image/ExifTool/$dir" or die;
    foreach my $f (sort grep /\.pm$/, readdir $dh) {
        require "Image/ExifTool/$dir/$f";
        (my $m = $f) =~ s/\.pm$//;
        no strict 'refs';
        my $ref = $dir eq 'Lang' ? \%{"Image::ExifTool::Lang::${m}::Translate"} : \%{"Image::ExifTool::Charset::$m"};
        %$ref or die "$dir/$f: nothing loaded";
        my $name = $dir eq 'Lang' ? "Image::ExifTool::Lang::${m}::Translate" : "Image::ExifTool::Charset::$m";
        add_root($name, $ref, $dir eq 'Lang' ? "lang/$m" : 'Charset');
        next unless $rootRef{$name};
        survey($ref, [ $name ]);
        write_root($name);
    }
}
load_dir('Charset');
load_dir('Lang');

#------------------------------------------------------------------------------
# what happens when modules are loaded

{
    my $t = '';
    $t .= qq({"array":"module/composite"}\n);
    $t .= '[' . jstr($_) . "]\n" foreach sort @composite;
    $t .= qq({"hash":"module/deps"}\n);
    foreach (sort keys %deps) {
        my %h = ('Image::ExifTool' => 1);
        my @d = grep { not $h{$_}++ } @{$deps{$_}};     # (in the order they are loaded)
        (my $m = $_) =~ s{^Image/(ExifTool/)?}{};
        $t .= '[' . jstr($m) . ',[' . join(',', map jstr($_), @d) . "]]\n" if @d;
    }
    # tables that are defined in the .pl files, and those of other modules in ExifTool.pm
    $t .= qq({"hash":"module/tables"}\n);
    foreach (sort grep m{^Image/ExifTool\.pm$|\.pl$}, keys %source) {
        my @t = $source{$_} =~ /^%(Image::ExifTool::\w+::[\w:]+)\s*=/mg or next;
        (my $m = $_) =~ s{^Image/(ExifTool/)?}{};
        $t .= '[' . jstr($m) . ',[' . join(',', map jstr($_), @t) . "]]\n";
    }
    # Perl package of each file
    $t .= qq({"hash":"module/package"}\n);
    foreach (sort keys %source) {
        $source{$_} =~ /^package\s+([\w:]+);/m or next;
        my $pkg = $1;
        (my $m = $_) =~ s{^Image/(ExifTool/)?}{};
        $t .= '[' . jstr($m) . ',' . jstr($pkg) . "]\n";
    }
    $t .= qq({"hash":"module/alias"}\n);
    $t .= '[' . jstr($_) . ',' . jstr($alias{$_}) . "]\n" foreach sort keys %alias;
    $text{modules} = $t;
}

mkdir $out unless -d $out;
mkdir "$out/lang" unless -d "$out/lang";
my $total = 0;
foreach (sort keys %text) {
    open my $fh, '>:raw', "$out/$_.jsonl" or die "$out/$_.jsonl: $!";
    print $fh $text{$_};
    close $fh or die $!;
    $total += length $text{$_};
}
printf "%d variables in %d files, %d bytes, %d anonymous subs\n", scalar(@roots), scalar(keys %text), $total, $anonCount || 0;
