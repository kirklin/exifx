# SPDX-License-Identifier: GPL-3.0-or-later
#
# Two test scripts skip tests if this module isn't installed. The replacement for
# Image::ExifTool doesn't use it, since exifx has its own functions for this format, so all
# they need is that it exists.

package IO::Uncompress::Brotli;

use strict;
use warnings;

our $VERSION = '0.018';

1;
