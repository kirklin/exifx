# SPDX-License-Identifier: GPL-3.0-or-later
#
# Numbers of errors. The constants are defined by Rust.
package Errno;

require Exporter;
require XSLoader;

our $VERSION = "1.33";
our @ISA = "Exporter";

XSLoader::load();

our @EXPORT_OK = grep { /^E[A-Z0-9]+$/ and defined &$_ } sort keys %Errno::;
our %EXPORT_TAGS = (POSIX => [@EXPORT_OK]);

1;
