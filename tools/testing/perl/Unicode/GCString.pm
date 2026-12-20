# A replacement for the module of this name, which ExifTool uses to align text with wide
# characters. It isn't part of Perl, but the tests need the result of a complete installation.
package Unicode::GCString;

use strict;
use warnings;

sub new
{
    my ($class, $str) = @_;
    return bless \$str, $class;
}

# number of columns on a terminal
sub columns
{
    my $self = shift;
    my $columns = 0;
    foreach (split //, $$self) {
        next if /[\p{Mn}\p{Me}\p{Cf}\x{1160}-\x{11ff}\x{d7b0}-\x{d7ff}]/;
        $columns += /[\p{EA=W}\p{EA=F}]/ ? 2 : 1;
    }
    return $columns;
}

1;
