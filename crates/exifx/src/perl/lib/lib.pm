# SPDX-License-Identifier: GPL-3.0-or-later
#
# The directories where modules are looked for.
package lib;

use Config;

our $VERSION = "0.65";
our @ORIG_INC = @INC;

sub import
{
    shift;
    foreach (reverse @_) {
        my $path = $_;
        if ($path eq '') {
            require Carp;
            Carp::carp("Empty compile time value given to use lib");
        }
        if ($path !~ /\.par$/i and -e $path and not -d _) {
            require Carp;
            Carp::carp("Parameter to use lib must be directory, not file");
        }
        unshift @INC, $path;
        my ($auto, @dirs) = _directories($path);
        unshift @INC, $dirs[0] if -d $auto;
        -d $_ and unshift @INC, $_ foreach @dirs[1,2];
    }
    my %seen;
    @INC = grep { not $seen{$_}++ } @INC;
    return;
}

sub unimport
{
    shift;
    my %names;
    foreach my $path (@_) {
        my ($auto, @dirs) = _directories($path);
        $names{$path} = 1;
        $names{$dirs[0]} = 1 if -d $auto;
        -d $_ and $names{$_} = 1 foreach @dirs[1,2];
    }
    @INC = grep { not exists $names{$_} } @INC;
    return;
}

# directories for the architecture and version of Perl within another one
sub _directories
{
    my $dir = shift;
    my ($arch, $version) = @Config{qw(archname version)};
    return "$dir/$arch/auto", "$dir/$arch", "$dir/$version", "$dir/$version/$arch";
}

1;
