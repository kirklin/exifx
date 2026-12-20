# A replacement for the module of this name, which ExifTool uses to read the time when a file was created on Linux.
# It isn't part of Perl, but the tests need the result of a complete installation.
package File::StatX;

use strict;
use warnings;
use POSIX ();

use constant STATX_BTIME => 0x800;

# the number of the system call depends on the processor
my %number = (x86_64 => 332, aarch64 => 291);

sub call
{
    my ($fd, $path, $flags, $mask) = @_;
    my $number = $number{(POSIX::uname())[4]} or die "statx isn't supported here\n";
    my $result = "\0" x 256;
    syscall($number, $fd + 0, "$path", $flags + 0, $mask + 0, $result) == 0 or die "Could not statx: $!\n";
    my ($found, $sec, $nsec) = unpack 'L x76 q L', $result;
    return bless { btime => $found & STATX_BTIME ? $sec + $nsec / 1e9 : undef }, __PACKAGE__;
}

sub statx
{
    my ($path, $flags, $mask) = @_;
    return call(-100, $path, $flags, $mask);
}

sub fstatx
{
    my ($file, $flags, $mask) = @_;
    return call(fileno $file, '', $flags | 0x1000, $mask);
}

sub btime { return shift->{btime} }

1;
