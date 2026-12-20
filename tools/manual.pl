#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# manual.pl: make the manual of exifx from the documentation in the exiftool script
#
#   tools/manual.pl EXIFTOOL_DIR
#
# Writes docs/exifx.pod, docs/exifx.1 (man page) and crates/exifx/data/manual.txt (shown
# by the program itself). Stops with an error if a passage that must be changed isn't
# found, which can happen with a new version of ExifTool.

use strict;
use warnings;
use FindBin;
use Pod::Man;
use Pod::Text;

my $dir = shift or die "Usage: manual.pl EXIFTOOL_DIR\n";
my $root = "$FindBin::Bin/..";
open my $in, '<', "$dir/exiftool" or die "$dir/exiftool: $!\n";
my $pod = do { local $/; <$in> };
close $in;
my ($version) = $pod =~ /^my \$version = '([\d.]+)';/m or die "Version not found\n";
my ($years) = $pod =~ /^Copyright ([-\d]+), Phil Harvey/m or die "Copyright not found\n";
$pod =~ s/^.*?\n__END__\n+//s;
$pod =~ s/\n=cut\n.*/\n/s;

# passages with a different text (white space in the first one matches any white space;
# ~ stands for ExifTool, which isn't replaced by exifx below)
my @passages = (
    'A command-line interface to L<Image::ExifTool|Image::ExifTool>, used for
     reading and writing meta information in a variety of file types.' =>
    "A command-line application for reading and writing meta information in a
variety of file types.  It is a port of ~ by Phil Harvey (see
L<https://exiftool.org/>), and takes the same arguments and gives the same
output as version $version of ~.",

    'Note that ExifTool uses Unicode::LineBreak if available to help preserve the
     column alignment of the plain text output for languages with a variable-width
     character set.' => '',

    'Currently, the language support is not complete, but users are welcome to
     help improve this by submitting their own translations.' =>
    'The translations are those of ~, and are not complete.',

    'is a Perl-like logic expression containing tag names prefixed by C<$> symbols.' =>
    'is a Perl-like logic expression containing tag names prefixed by C<$>
symbols.  (Perl expressions are evaluated by exifx itself.  Perl does not
need to be installed.)',

    'See "geotag.html" in the full ExifTool distribution for more information.' =>
    'See L<https://exiftool.org/geotag.html> for more information.',

    'Also see "geotag.html" in the full ExifTool distribution and the' =>
    'Also see L<https://exiftool.org/geotag.html> and the',

    'Print exiftool version number.  The B<-v> option may be added to print addition
     system information (see the README file of the full distribution for more
     details about optional libraries), or B<-v2> to also list the Perl include
     directories.' =>
    'Print the version number, which is that of the corresponding version of
~.  The B<-v> option may be added to print additional information about
the program and the system.',

    'ExifTool 12.64 adds an API NoDups option which makes the NoDups helper function' =>
    'The API NoDups option makes the NoDups helper function',

    'ExifTool 9.79 and later allow the file name encoding to be specified with' =>
    'The file name encoding may be specified with',

    'iptc2xmp.args, which is a file included with the ExifTool distribution that' =>
    'iptc2xmp.args, which is a file included with exifx that',

    'Also included with the distribution are xmp2iptc.args' => 'Also included are xmp2iptc.args',

    'config_files/example.config in the full ExifTool distribution for details' =>
    'config_files/example.config in the exifx distribution for details',

    'uses the C<gpx.fmt> file included in the full ExifTool distribution package' =>
    'uses the C<gpx.fmt> file included with exifx',
);
while (my ($old, $new) = splice @passages, 0, 2) {
    my $re = join '\s+', map quotemeta, split ' ', $old;
    $new =~ s/~/\x01/g;
    $pod =~ s/$re/$new/ or die "Not found in the documentation: $old\n";
}
# how to submit a translation
$pod =~ s/\s+To submit a\s+translation, follow these steps.*?\n8\. Thank you!!\n/\n/s
    or die "Translation steps not found\n";

# references to the documentation of the Perl modules
my $web = 'https://exiftool.org';
my %page = (
    'Image::ExifTool' => "$web/ExifTool.html",
    'Image::ExifTool::TagNames' => "$web/TagNames/index.html",
    'Image::ExifTool::Shortcuts' => "$web/TagNames/Shortcuts.html",
    'Image::ExifTool::Shift.pl' => "$web/Shift.html",
);
sub Link
{
    my ($text, $name, $section) = @_;
    my $url = $page{$name} or die "Unknown reference: $name\n";
    if (defined $section) {
        $url = $section =~ /^(\w+) Tags$/ ? "$web/TagNames/$1.html" : "$url#$section";
    }
    $text =~ s/^Image::ExifTool Options$/API Options/;
    return $text =~ /^Image::ExifTool/ ? "L<$url>" : "L<$text|$url>";
}
$pod =~ s/L<([^|>]+)\|(Image::ExifTool[\w:.]*)(?:\/([^>]+))?>/Link($1, $2, $3)/ge;

# the name of the program, except in addresses and where ExifTool itself is meant
$pod =~ s/(?<![\w.\/])exiftool(?![\w.@])/exifx/g;
$pod =~ s/(?<![\w.\/])exiftool(?=\.(?:\s|$))/exifx/g;
my $keep = qr{
    \.ExifTool_config | C<ExifTool> | "ExifTool\ %p | Generated\ by\ ExifTool
    | \/ExifTool\.html | ExifTool\s+(?:tag\s+names?|family)
}x;
$pod =~ s/($keep)|\bExifTool\b/$1 || 'exifx'/ge;
$pod =~ s/\x01/ExifTool/g;
$pod =~ s/INTERRUPTING EXIFTOOL/INTERRUPTING EXIFX/;

# author and license
$pod =~ s/\n=head1 AUTHOR\n.*//s or die "Author not found\n";
$pod .= <<"END";

=head1 AUTHORS

exifx is written by Kirk Lin.  It is derived from ExifTool, which is
Copyright $years, Phil Harvey, and so is this manual.

exifx is free software: you can redistribute it and/or modify it under the
terms of the GNU General Public License as published by the Free
Software Foundation, either version 3 of the License, or (at your option) any
later version.

=head1 SEE ALSO

L<https://github.com/kirklin/exifx>, L<https://exiftool.org/>,
L<https://exiftool.org/TagNames/index.html>
END

sub Save
{
    my ($file, $text) = @_;
    open my $out, '>', "$root/$file" or die "$file: $!\n";
    print $out $text;
    close $out or die "$file: $!\n";
    print "$file\n";
}
my $note = "=begin comment\n\nMade by tools/manual.pl from the documentation of ExifTool $version.\n\n=end comment\n\n";
Save('docs/exifx.pod', "=pod\n\n$note$pod\n=cut\n");

my $man = Pod::Man->new(name => 'EXIFX', section => 1, center => 'exifx', release => $version, date => '');
$man->output_string(\my $roff);
$man->parse_string_document("=pod\n\n$pod");
$roff =~ s/^\.\\" Automatically generated.*\n/.\\" Made by tools\/manual.pl from the documentation of ExifTool $version.\n/m;
Save('docs/exifx.1', $roff);

# (plain text without marks for emphasis)
sub Pod::Text::Plain::cmd_i { return $_[2] }
@Pod::Text::Plain::ISA = ('Pod::Text');
my $text = Pod::Text::Plain->new(width => 78);
$text->output_string(\my $plain);
$text->parse_string_document("=pod\n\n$pod");
Save('crates/exifx/data/manual.txt', $plain);
