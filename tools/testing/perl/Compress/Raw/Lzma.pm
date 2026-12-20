# SPDX-License-Identifier: GPL-3.0-or-later
#
# Replacement for the module Compress::Raw::Lzma, see ExifxCodec.pm.

package Compress::Raw::Lzma;

use strict;
use warnings;
use ExifxCodec;

# (the only filter that ExifTool uses, with the default parameters)
sub Lzma::Filter::Lzma1 { return 'lzma1' }

package Compress::Raw::Lzma::RawDecoder;

sub new {
    my ($class, %opts) = @_;
    return bless { %opts }, $class;
}

# Decompress data
# Inputs: 0) decoder, 1) compressed data (is empty afterwards), 2) variable for the result
# (what this variable had before is only kept with the option AppendOutput, like in the other
#  modules of Compress::Raw. So ExifTool never gets to the end of data with more than one filter.)
sub code {
    my $self = shift;
    my $result = length $_[0] ? ExifxCodec::run($_[0], 'lzma') : '';
    $_[0] = '';
    $_[1] = ($$self{AppendOutput} && defined $_[1] ? $_[1] : '') . (defined $result ? $result : '');
    return 0;
}

1;
