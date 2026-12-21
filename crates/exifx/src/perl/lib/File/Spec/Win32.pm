# SPDX-License-Identifier: GPL-3.0-or-later
#
# The functions of this module are written in Rust: see perl/file_names.rs.
package File::Spec::Win32;

require Cwd;
require File::Spec::Unix;
require XSLoader;

our $VERSION = "3.80";
our @ISA = "File::Spec::Unix";

XSLoader::load();

1;
