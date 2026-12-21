# SPDX-License-Identifier: GPL-3.0-or-later
#
# The functions of this module are written in Rust: see perl/file_names.rs.
package File::Basename;

require Exporter;
require XSLoader;

our $VERSION = "2.85";
our @ISA = "Exporter";
our @EXPORT = qw(fileparse fileparse_set_fstype basename dirname);

XSLoader::load();

1;
