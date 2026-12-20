# SPDX-License-Identifier: GPL-3.0-or-later
#
# Stand-in for the module of the same name, to run the code of ExifTool for Windows on another
# system. Only the functions that ExifTool calls.
package Win32::API;

use strict;
use Encode;
use POSIX ();
use Win32API::File;

use constant EPOCH => ((1970 - 1601) * 365 + 89) * 24 * 3600;

sub new { my ($class, undef, $name) = @_; return bless { name => $name }, $class }

sub Call
{
    my $self = shift;
    my $func = Win32::API->can($$self{name}) or die "No $$self{name}";
    return &$func;
}

sub GetFileTime
{
    my @stat = stat $_[0];
    my $i = 1;
    foreach (@stat[10, 8, 9]) {
        my $time = ($_ + EPOCH) * 1e7;
        my $high = int($time / 4294967296);
        $_[$i++] = pack 'LL', int($time - $high * 4294967296), $high;
    }
    return 1;
}

sub SetFileTime
{
    my ($file, undef, @times) = @_;
    my @stat = stat $file;
    foreach my $i (0, 1) {
        $times[$i] or $times[$i] = $stat[8 + $i], next;
        my ($low, $high) = unpack 'LL', $times[$i];
        $times[$i] = ($high * 4294967296 + $low) * 1e-7 - EPOCH;
    }
    return utime @times, $file;
}

sub GetFullPathNameW
{
    my $path = decode('UTF-16LE', $_[0]);
    $path =~ s/\0.*//s;
    return 0 if $path eq '';
    $path =~ tr/\\/\//;
    $path = POSIX::getcwd() . "/$path" unless $path =~ m{^/};
    1 while $path =~ s{/(\.?/)+}{/} or $path =~ s{/(?!\.\./)[^/]+/\.\.(?=/|$)}{};
    $path =~ s{(?<=.)/\.?$}{};
    $path =~ tr/\//\\/;
    my $text = encode('UTF-16LE', $path);
    $_[2] = "$text\0\0" if $_[1];
    return length($text) / 2;
}

sub CreateDirectoryW { return mkdir Win32API::File::path($_[0]) }

1;
