# SPDX-License-Identifier: GPL-3.0-or-later
#------------------------------------------------------------------------------
# File:         ExifxCoverage.pm
#
# Description:  Records which lines of ExifTool run (see docs/TESTING.md, "Lines of ExifTool
#               that are tested")
#
# Usage:        EXIFX_COVERAGE=DIR perl -d:ExifxCoverage SCRIPT [ARGS]
#
# Notes:        There is a breakpoint in each line, which is removed when the line runs for the
#               first time. After that it is as fast as without this module.
#------------------------------------------------------------------------------
package Devel::ExifxCoverage;

package DB;

my (%ran, %all);     # lines by file: those that have run (as bits), and a list of all of them

# Called by Perl at a breakpoint, and for the first line of the script because of $DB::single
sub DB
{
    my (undef, $file, $line) = caller;
    if ($DB::single) {
        return if ${^GLOBAL_PHASE} eq 'START';  # (in a BEGIN block, so the script isn't complete)
        $DB::single = 0;
        Arm(substr($_, 2)) foreach grep /^_</, keys %main::;
        # (dump.pl reads each file in a process that ends with this function, without END blocks)
        if (defined &POSIX::_exit) {
            my $exit = \&POSIX::_exit;
            local $^W = 0;
            *POSIX::_exit = sub { Save(); $exit->(@_) };
        }
    }
    return unless $all{$file};
    ${"main::_<$file"}{$line} = 0;
    vec($ran{$file}, $line, 1) = 1;
}

# Set the breakpoints in a file of ExifTool
sub Arm
{
    my $file = shift;
    return if $all{$file} or $file !~ m{/(exiftool|Image/ExifTool[^:]*|File/RandomAccess\.pm)$};
    my $lines = \@{"main::_<$file"};
    my $break = \%{"main::_<$file"};
    my ($end, @all);
    local $^W = 0;
    foreach (1 .. $#$lines) {
        # (these statements don't exist any more after they have run)
        $end = $1 eq 'BEGIN' ? '^\}' : ';' if not $end and $$lines[$_] =~ /^\s*(use|no|BEGIN)\b/;
        if ($end) {
            $$lines[$_] =~ /$end/ and undef $end;
        } elsif ($$lines[$_] != 0) {    # (the number is the address of the statement)
            $$break{$_} = 1;
            push @all, $_;
        }
    }
    $all{$file} = \@all;
}

# Called by Perl after a file has been compiled
sub postponed
{
    my $glob = shift;
    Arm(substr($1, 2)) if ref \$glob eq 'GLOB' and "$glob" =~ /::(_<.*)/s;
}

# List of numbers as ranges, such as "3-5,8"
sub Ranges
{
    my @out;
    foreach (@_) {
        if (@out and $out[-1][1] == $_ - 1) { $out[-1][1] = $_ } else { push @out, [ $_, $_ ] }
    }
    return join ',', map { $$_[0] == $$_[1] ? $$_[0] : "$$_[0]-$$_[1]" } @out;
}

# Add the lines of this process to a file
sub Save
{
    $DB::single = $^P = $^W = 0;
    my $out = '';
    foreach my $file (sort keys %all) {
        my @all = @{$all{$file}};
        my $name = $file =~ m{/Image/(?:ExifTool/)?([^/]+(?:/[^/]+)?)$} ? $1 : substr($file, rindex($file, '/') + 1);
        $out .= join("\t", $name, Ranges(grep { vec($ran{$file}, $_, 1) } @all), Ranges(@all)) . "\n";
    }
    if (open my $fh, '>>', "$ENV{EXIFX_COVERAGE}/" . $$ % 64) {
        syswrite $fh, $out;
    }
}

END { Save() }

# (statements with a line number, also the first one of a block, which is optimized away otherwise,
# and DB::postponed; no calls of DB::sub)
BEGIN { $^P = 0x02 | 0x04 | 0x08; $DB::single = 1 }

1; #end
