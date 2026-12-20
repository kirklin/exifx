# SPDX-License-Identifier: GPL-3.0-or-later
#
# Replacement for the module IO::Uncompress::Brotli, see ExifxCodec.pm.

package IO::Uncompress::Brotli;

use strict;
use warnings;
use ExifxCodec;

sub unbro {
    my ($data, $limit) = @_;
    my $result = ExifxCodec::run($data, 'unbro', $limit);
    defined $result or die "Error in unbro\n";
    return $result;
}

1;
