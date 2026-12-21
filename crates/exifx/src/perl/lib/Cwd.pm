# SPDX-License-Identifier: GPL-3.0-or-later
#
# The functions that do the work are written in Rust: see perl/modules/system.rs.
package Cwd;

require Exporter;
require XSLoader;

our $VERSION = "3.80";
our @ISA = "Exporter";
our @EXPORT = qw(cwd getcwd fastcwd fastgetcwd);
push @EXPORT, "getdcwd" if $^O eq "MSWin32";
our @EXPORT_OK = qw(chdir abs_path fast_abs_path realpath fast_realpath);

XSLoader::load();

*fastcwd = \&getcwd;
*fastgetcwd = \&cwd;
*fast_abs_path = *fast_realpath = \&abs_path;

sub chdir { CORE::chdir(@_ ? $_[0] : $ENV{HOME}) }

1;
