# SPDX-License-Identifier: GPL-3.0-or-later
#
# Stand-in for the module of the same name, to run the code of ExifTool for Windows on another
# system. Only what ExifTool uses. Handles are file handles of Perl.
package Win32API::File;

use strict;
use Encode;
use Fcntl;

use constant {
    GENERIC_READ => 0x80000000, GENERIC_WRITE => 0x40000000, FILE_APPEND_DATA => 4,
    FILE_SHARE_READ => 1, FILE_SHARE_WRITE => 2,
    CREATE_ALWAYS => 2, OPEN_EXISTING => 3, OPEN_ALWAYS => 4,
    MOVEFILE_REPLACE_EXISTING => 1, MOVEFILE_COPY_ALLOWED => 2,
    INVALID_FILE_ATTRIBUTES => 0xffffffff, FILE_ATTRIBUTE_READONLY => 1, FILE_ATTRIBUTE_DIRECTORY => 0x10,
};

my %open;   # handles by number

# name in UTF-16 as a path for this system
sub path
{
    my $name = shift;
    $name =~ s/^((?:..)*?)\0\0(?:..)*.?$/$1/s;
    $name = encode('UTF-8', decode('UTF-16LE', $name));
    $name =~ s/^\\\\\?\\//;
    $name =~ tr/\\/\//;
    return $name;
}

sub CreateFileW
{
    my ($name, $access, undef, undef, $create) = @_;
    my $path = path($name);
    return undef if -d $path;
    my $flags = $access & GENERIC_WRITE ? ($access & GENERIC_READ ? O_RDWR : O_WRONLY) : O_RDONLY;
    $flags |= O_APPEND if $access & FILE_APPEND_DATA;
    $flags |= O_CREAT if $create != OPEN_EXISTING;
    $flags |= O_TRUNC if $create == CREATE_ALWAYS;
    sysopen(my $fh, $path, $flags) or return undef;
    $open{fileno $fh} = $fh;
    return fileno $fh;
}

# (the caller opens this number, and closes it)
sub OsFHandleOpenFd
{
    my $fh = delete $open{$_[0]} or return -1;
    require POSIX;
    return POSIX::dup(fileno $fh);
}

sub CloseHandle { return delete $open{$_[0]} ? 1 : 0 }
sub GetOsFHandle { return $_[0] }
sub DeleteFileW { return unlink path($_[0]) }
sub MoveFileExW { return rename path($_[0]), path($_[1]) }

sub GetFileAttributes
{
    my $path = shift;
    return INVALID_FILE_ATTRIBUTES unless -e $path;
    return FILE_ATTRIBUTE_DIRECTORY if -d _;
    return 0x20 | (-w _ ? 0 : FILE_ATTRIBUTE_READONLY);
}
sub GetFileAttributesW { return GetFileAttributes(path($_[0])) }

1;
