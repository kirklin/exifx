# SPDX-License-Identifier: GPL-3.0-or-later
#
# Lets ExifTool put structures together in the same order each time.
#
# RestoreStruct goes through the tags in the order of the keys of a hash, which is random in
# Perl. It determines the order of the fields if a structure isn't from XMP, and the result if
# the parts of a structure contradict each other. exifx uses the order in which the tags were
# found, and so does ExifTool with this module.

package ExifxTagOrder;

use strict;
use warnings;

my $file = 'Image/ExifTool/XMPStruct.pl';

sub load {
    my (undef, $name) = @_;
    return unless $name eq $file;
    my ($path) = grep { -e } map { "$_/$file" } grep { not ref } @INC;
    open my $in, '<', $path or die "$file: $!\n";
    my $code = do { local $/; <$in> };
    $code =~ s/foreach \$key \(\K(?=keys %\{\$\$et\{TAG_INFO\}\}\))/sort { \$\$fileOrder{\$a} <=> \$\$fileOrder{\$b} } /
        or die "$path has changed\n";
    # (for messages with the name of the file)
    $code = "#line 1 \"$path\"\n$code";
    open my $fh, '<', \$code or die;
    return $fh;
}

# This has to come before the directory of ExifTool, which programs add to the list first
sub install { @INC = (\&load, grep { not ref or $_ != \&load } @INC) }

INIT { install() }

1;
