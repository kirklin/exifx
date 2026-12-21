# SPDX-License-Identifier: GPL-3.0-or-later
#
# The functions of this module are written in Rust: see perl/file_names.rs.
package File::Spec::Unix;

require Cwd;
require XSLoader;

our $VERSION = "3.80";

XSLoader::load();

1;
