# SPDX-License-Identifier: GPL-3.0-or-later
#
# Stand-in for the module of the same name, to run the code of ExifTool for Windows on another
# system. Only what ExifTool uses.
package Win32::FindFile;

use strict;
use overload '""' => sub { $_[0]->cFileName }, fallback => 1;

sub new { my ($class, $name) = @_; return bless { name => $name }, $class }
sub cFileName { return $_[0]{name} }

# all entries of a directory
sub ReadDir
{
    my $dir = shift;
    opendir(my $dh, $dir) or die "$dir: $!";
    return map { Win32::FindFile->new($_) } readdir $dh;
}

# entries that match a pattern, which may only have wildcards in the name (case doesn't matter)
sub FindFile
{
    my $path = shift;
    my ($dir, $name) = $path =~ m{(.*[:/])(.*)} ? ($1, $2) : ('', $path);
    my $re = quotemeta $name;
    $re =~ s/\\\*/.*/g;
    $re =~ s/\\\?/./g;
    opendir(my $dh, $dir eq '' ? '.' : $dir) or return ();
    return map { Win32::FindFile->new($_) } grep { /^$re$/i } readdir $dh;
}

1;
