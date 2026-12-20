#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Show everything about files: the tags, what -validate finds, the verbose output, and the page of -htmldump.
# The conformance cases use this for files with an unusual structure. Times are left out.
#
# Usage: read_file.sh FILE...

for file in "$@"; do
  echo "== $file"
  exiftool -a -u -G1 -s -x System:all "$file"
  exiftool -validate -warning -error -a "$file"
  exiftool -v3 "$file" | head -c 10000000 | LC_ALL=C grep -av 'File[A-Za-z]*Date = '
  exiftool -htmldump "$file"
done
