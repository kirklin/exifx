#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write small archives, office documents, disk images, programs, shortcuts, fonts and other
# files for which ExifTool has no test image, or only one that doesn't reach all of the code:
# other versions, all kinds of values, and damaged files.
#
# Usage: archives.pl EXIFTOOL_DIR OUTPUT_DIR [TEXT...]     (only files whose name contains a TEXT)
#
# The files are in one directory for each kind of file.

use strict;
use warnings;
use File::Basename qw(dirname);
use lib dirname(__FILE__) . '/archives';
use Common;
use Compound;
use Compressed;
use Fonts;
use Mail;
use Office;
use Programs;
use SevenZip;
use Shortcuts;
use Various;
use Zip;

@ARGV >= 2 or die "Usage: archives.pl EXIFTOOL_DIR OUTPUT_DIR [TEXT...]\n";
my ($exiftool, $out, @only) = @ARGV;
Common::setup("$exiftool/t/images", $out, @only);

Zip::write_files();
Compressed::write_files();
SevenZip::write_files();
Office::write_files();
Compound::write_files();
Fonts::write_files();
Programs::write_files();
Shortcuts::write_files();
Mail::write_files();
Various::write_files();
