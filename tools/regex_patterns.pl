#!/usr/bin/perl
# regex_patterns.pl: collect the regular expressions of ExifTool by walking the compiled code
#
#   regex_patterns.pl EXIFTOOL_DIR DATA_DIR > PATTERNS
#
# EXIFTOOL_DIR is the directory of the exiftool script, DATA_DIR contains the tag tables
# as made by extract.pl (crates/exifx/data), for the expressions in their conversions.
#
# Each line of the output has the flags and a pattern, separated by a tab. Special characters
# are encoded like in URLs. Patterns that are put together at run time aren't included.
use strict;
use warnings;
no warnings 'once';
use B ();
use JSON::PP ();

my ($dir, $data) = @ARGV;
die "Usage: $0 EXIFTOOL_DIR DATA_DIR\n" unless defined $data and -d $data;
unshift @INC, "$dir/lib";

my %patterns;   # flags, tab, pattern
my %done;       # subroutines
my @keep;       # (or the address would be used again)
my @flags = ([1, 'm'], [2, 's'], [4, 'i'], [8, 'x'], [16, 'xx'], [32, 'n']);

# find the patterns in the tree of operations
sub walk_op {
    my $op = shift;
    return unless $$op;
    if (B::class($op) eq 'PMOP') {
        my $pattern = $op->precomp;
        if (defined $pattern) {
            my $bits = $op->reflags || $op->pmflags;
            $pattern =~ s/([%\0-\x1f\x7f-\xff])/sprintf('%%%02x', ord $1)/ge;
            $patterns{join('', map { $bits & $$_[0] ? $$_[1] : '' } @flags) . "\t$pattern"} = 1;
        }
        # the code of a replacement
        if ($op->name eq 'subst') {
            my $code = $op->pmreplroot;
            walk_op($code) if ref $code and B::class($code) ne 'SPECIAL';
        }
    }
    return unless $op->can('first') and $op->flags & B::OPf_KIDS();
    for (my $kid = $op->first; $$kid; $kid = $kid->sibling) { walk_op($kid) }
}

# the same for a subroutine and the anonymous ones in it
sub walk_sub {
    my $cv = shift;
    return if not $$cv or B::class($cv) ne 'CV' or $done{$$cv}++ or $cv->XSUB;
    walk_op($cv->ROOT);
    my $pads = $cv->PADLIST;
    return unless ref $pads and $$pads;
    foreach my $pad ($pads->ARRAY) {
        next unless ref $pad and $$pad and $pad->can('ARRAY');
        ref $_ and walk_sub($_) foreach $pad->ARRAY;
    }
}

# all subroutines of a package and the ones below
sub walk_package {
    my $package = shift;
    no strict 'refs';
    foreach my $name (sort keys %{"${package}::"}) {
        if ($name =~ /^(.*)::$/) {
            walk_package("${package}::$1");
        } elsif (defined &{"${package}::$name"}) {
            my $cv = B::svref_2object(\&{"${package}::$name"});
            walk_sub($cv) if $cv->STASH->can('NAME') and $cv->STASH->NAME =~ /^(Image::ExifTool|File::RandomAccess)/;
        }
    }
}

# source code, which is compiled only
sub walk_code {
    my ($package, $code) = @_;
    my $sub = do {
        no strict;
        no warnings;
        local $SIG{__WARN__} = sub { };
        eval "package $package; sub { $code\n }";
    };
    return 0 unless ref $sub;
    push @keep, $sub;
    walk_sub(B::svref_2object($sub));
    return 1;
}

# expressions in the tables
sub walk_json {
    my $value = shift;
    if (ref $value eq 'HASH') {
        walk_json($_) foreach values %$value;
    } elsif (ref $value eq 'ARRAY') {
        walk_json($_) foreach @$value;
    } elsif (defined $value and $value =~ /[=!]~|split|grep|[({]\s*(m|s|tr)?\//) {
        # (this isn't always an expression, but then it doesn't compile)
        walk_code('Image::ExifTool', "my (\$self, \$val, \$valPt, \$tag, \@val, \@prt, \@raw, \%val); $value");
    }
}

$Image::ExifTool::configFile = '';
require Image::ExifTool;
Image::ExifTool->import(qw(:DataAccess :Public :Utils :Vars));
Image::ExifTool::LoadAllTables();
foreach my $file (sort glob "$dir/lib/Image/ExifTool/*.p[ml]") {
    local $SIG{__WARN__} = sub { };
    eval { require $file } or warn "Can't load $file: $@";
}
walk_package('Image::ExifTool');
walk_package('File::RandomAccess');

foreach my $file ("$dir/exiftool", sort(glob("$dir/config_files/*"), glob("$dir/t/*.t"))) {
    open my $in, '<', $file or die "Can't read $file\n";
    my $code = do { local $/; <$in> };
    $code =~ s/\n__END__\n.*//s;
    $code =~ s/^(BEGIN|END)(?=\s*\{)//mg;
    walk_code($file =~ /exiftool$/ ? 'main' : 'Other', $code) or warn "Can't compile $file: $@";
}
{
    no strict 'refs';
    foreach my $name (sort keys %main::) {
        next if $name =~ /^walk_/ or not defined &{"main::$name"};
        walk_sub(B::svref_2object(\&{"main::$name"}));
    }
}
my $json = JSON::PP->new->allow_nonref->latin1;
foreach my $file (sort glob "$data/*.jsonl") {
    open my $in, '<', $file or die "Can't read $file\n";
    while (my $line = <$in>) {
        next unless $line =~ /~|split|grep|[({]\s*(m|s|tr)?\//;
        walk_json($json->decode($line));
    }
}
binmode STDOUT;
print "$_\n" foreach sort keys %patterns;
