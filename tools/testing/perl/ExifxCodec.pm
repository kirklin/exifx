# SPDX-License-Identifier: GPL-3.0-or-later
#
# The replacements for Perl modules in this directory are used when the conformance tests run
# ExifTool. exifx always does what ExifTool does if these optional modules are installed, but
# many Perl installations don't have them. They only have the functions that ExifTool calls,
# and leave the work to the program given by the environment variable EXIFX_CODEC (see
# crates/exifx/examples/testserver.rs). So this tests everything except the compression.

package ExifxCodec;

use strict;
use warnings;
use IPC::Open2;

defined $ENV{EXIFX_CODEC} and -x $ENV{EXIFX_CODEC} or die "The program in EXIFX_CODEC doesn't exist\n";

# Convert data
# Inputs: 0) data, 1-N) arguments of the program: name of a function and its parameters
# Returns: the result, or undef if there was an error
sub run {
    my ($data, @args) = @_;
    # (these functions are written in C, so Perl has no name for the argument)
    defined $data or $data = '', warn "Use of uninitialized value in subroutine entry\n";
    local $SIG{PIPE} = 'IGNORE';
    # (the program reads all of its input before it writes anything)
    my $pid = open2(my $from, my $to, $ENV{EXIFX_CODEC}, @args);
    binmode $_ foreach $from, $to;
    print $to $data;
    close $to;
    my $result = do { local $/; <$from> };
    waitpid $pid, 0;
    return $? ? undef : $result;
}

1;
