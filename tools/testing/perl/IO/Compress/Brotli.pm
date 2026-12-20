# SPDX-License-Identifier: GPL-3.0-or-later
#
# Replacement for the module IO::Compress::Brotli, see ExifxCodec.pm.

package IO::Compress::Brotli;

use strict;
use warnings;
use ExifxCodec;

sub bro {
    my $data = shift;
    my $result = ExifxCodec::run($data, 'bro');
    defined $result or die "Error in bro\n";
    return $result;
}

1;
