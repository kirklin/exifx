# SPDX-License-Identifier: GPL-3.0-or-later
#
# The functions of this module are written in Rust: see perl/file_names.rs.
package File::Spec;

require Cwd;
require XSLoader;

our $VERSION = "3.80";
our @ISA = $^O eq "MSWin32" ? "File::Spec::Win32" : "File::Spec::Unix";
require File::Spec::Unix;
require File::Spec::Win32 if $^O eq "MSWin32";

XSLoader::load();

1;
