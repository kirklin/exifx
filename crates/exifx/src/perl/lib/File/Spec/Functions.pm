# SPDX-License-Identifier: GPL-3.0-or-later
#
# The functions of this module are written in Rust: see perl/file_names.rs.
package File::Spec::Functions;

require Exporter;
require File::Spec;
require XSLoader;

our $VERSION = "3.80";
our @ISA = "Exporter";
our @EXPORT = qw(canonpath catdir catfile curdir rootdir updir no_upwards file_name_is_absolute path);
our @EXPORT_OK = qw(devnull tmpdir splitpath splitdir abs2rel rel2abs catpath case_tolerant);
our %EXPORT_TAGS = (ALL => [@EXPORT_OK, @EXPORT]);

XSLoader::load();

1;
