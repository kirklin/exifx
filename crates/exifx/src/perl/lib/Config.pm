# SPDX-License-Identifier: GPL-3.0-or-later
#
# How Perl was built. These are the values that code asks for, as they are for the Perl of this system. There is no
# fork and there are no threads.
package Config;

use strict;

our $VERSION = "5.034001";
our @EXPORT = qw(%Config);
our @EXPORT_OK = qw(myconfig config_sh config_vars config_re);

my $windows = $^O eq "MSWin32";
my $mac = $^O eq "darwin";
my $arch = $windows ? "MSWin32-x64-multi-thread" : $mac ? "darwin-thread-multi-2level" : "x86_64-linux-gnu-thread-multi";
my $lib = $mac ? "/System/Library/Perl/5.34" : $windows ? "C:\\Strawberry\\perl\\lib" : "/usr/share/perl/5.34";
my $site = $mac ? "/Library/Perl/5.34" : $windows ? "C:\\Strawberry\\perl\\site\\lib" : "/usr/local/share/perl/5.34.1";
my $bin = $windows ? "C:\\Strawberry\\perl\\bin" : "/usr/bin";
# numbers of the signals, in their order
my $signals = $windows ? "ZERO HUP INT QUIT ILL NUM05 NUM06 NUM07 FPE KILL NUM10 SEGV NUM12 PIPE ALRM TERM NUM16 NUM17"
        . " NUM18 NUM19 CHLD BREAK ABRT STOP NUM24 CONT CLD"
    : $mac ? "ZERO HUP INT QUIT ILL TRAP ABRT EMT FPE KILL BUS SEGV SYS PIPE ALRM TERM URG STOP TSTP CONT CHLD TTIN"
        . " TTOU IO XCPU XFSZ VTALRM PROF WINCH INFO USR1 USR2 IOT"
    : "ZERO HUP INT QUIT ILL TRAP ABRT BUS FPE KILL USR1 SEGV USR2 PIPE ALRM TERM STKFLT CHLD CONT STOP TSTP TTIN"
        . " TTOU URG XCPU XFSZ VTALRM PROF WINCH IO PWR SYS NUM32 NUM33 RTMIN "
        . join(" ", map { "NUM$_" } 35 .. 63) . " RTMAX IOT CLD POLL";
my @again = $windows ? (20) : $mac ? (6) : (6, 17, 29);
my $count = () = $signals =~ /\S+/g;

our %Config = (
    PERL_REVISION => 5,
    PERL_SUBVERSION => 1,
    PERL_VERSION => 34,
    _a => $windows ? ".lib" : ".a",
    _exe => $windows ? ".exe" : "",
    _o => $windows ? ".obj" : ".o",
    alignbytes => 8,
    api_revision => 5,
    api_subversion => 0,
    api_version => 34,
    api_versionstring => "5.34.0",
    archlib => $mac ? "$lib/$arch" : $windows ? $lib : "/usr/lib/x86_64-linux-gnu/perl/5.34",
    archname => $arch,
    bin => $bin,
    binexp => $bin,
    byteorder => 12345678,
    cc => $windows ? "gcc" : "cc",
    charsize => 1,
    d_alarm => undef,
    d_double_has_inf => "define",
    d_double_has_nan => "define",
    d_flock => "define",
    d_grpasswd => $windows ? undef : "define",
    d_fork => undef,
    d_gettimeod => "define",
    d_link => "define",
    d_lstat => $windows ? undef : "define",
    d_pwage => undef,
    d_pwchange => $mac ? "define" : undef,
    d_pwclass => $mac ? "define" : undef,
    d_pwcomment => undef,
    d_pwexpire => $mac ? "define" : undef,
    d_pwgecos => $windows ? undef : "define",
    d_pwpasswd => $windows ? undef : "define",
    d_pwquota => undef,
    d_quad => "define",
    d_readlink => $windows ? undef : "define",
    d_setlocale => "define",
    d_strftime => "define",
    d_symlink => $windows ? undef : "define",
    d_truncate => $windows ? undef : "define",
    d_umask => "define",
    dlext => $mac ? "bundle" : $windows ? "xs.dll" : "so",
    dlsrc => $windows ? "dl_win32.xs" : "dl_dlopen.xs",
    dont_use_nlink => undef,
    doublesize => 8,
    exe_ext => $windows ? ".exe" : "",
    gidsize => 4,
    installprefix => $windows ? "C:\\Strawberry\\perl" : "/usr",
    inc_version_list => " ",
    intsize => 4,
    ivsize => 8,
    ivtype => $windows ? "long long" : "long",
    ldlibpthname => $mac ? "DYLD_LIBRARY_PATH" : $windows ? "" : "LD_LIBRARY_PATH",
    lib_ext => $windows ? ".lib" : ".a",
    longdblsize => 16,
    longsize => $windows ? 4 : 8,
    lseeksize => 8,
    nv_preserves_uv_bits => 53,
    nvsize => 8,
    nvtype => "double",
    obj_ext => $windows ? ".obj" : ".o",
    osname => $^O,
    osvers => "",
    path_sep => $windows ? ";" : ":",
    perlpath => $windows ? "$bin\\perl.exe" : "/usr/bin/perl",
    prefix => $windows ? "C:\\Strawberry\\perl" : "/usr",
    privlib => $lib,
    ptrsize => 8,
    scriptdir => $bin,
    sh => $windows ? "cmd /x /c" : "/bin/sh",
    shortsize => 2,
    sig_count => $mac ? 32 : $windows ? 27 : 65,
    sig_name => "$signals ",
    sig_num => join(" ", 0 .. $count - @again - 1, @again, ""),
    sig_size => $count,
    sitearch => $mac ? "$site/$arch" : $site,
    sitelib => $site,
    sizesize => 8,
    so => $mac ? "dylib" : $windows ? "dll" : "so",
    startperl => $windows ? "#!perl" : "#!/usr/bin/perl",
    taint_support => undef,
    uidsize => 4,
    use64bitall => $windows ? undef : "define",
    use64bitint => "define",
    useithreads => undef,
    uselargefiles => "define",
    uselongdouble => undef,
    useperlio => "define",
    usequadmath => undef,
    usethreads => undef,
    usevendorprefix => "define",
    uvsize => 8,
    uvtype => $windows ? "unsigned long long" : "unsigned long",
    version => "5.34.1",
);
$Config{"${_}exp"} = $Config{$_} foreach qw(archlib privlib sitearch sitelib);

sub import
{
    shift;
    my $package = caller;
    no strict "refs";
    foreach my $name (@_ ? @_ : @EXPORT) {
        if ($name eq '%Config') {
            *{"${package}::Config"} = \%Config;
        } elsif (grep { $_ eq $name } @EXPORT_OK) {
            *{"${package}::$name"} = \&{$name};
        } else {
            die qq{"$name" is not exported by the Config module\n};
        }
    }
}

sub config_re
{
    my $re = shift;
    return map { "$_='" . (defined $Config{$_} ? $Config{$_} : "UNKNOWN") . "'" } grep { /^(?:$re)$/ } sort keys %Config;
}

sub config_sh
{
    return join "", map { "$_\n" } config_re(".*");
}

sub config_vars
{
    foreach (@_) {
        print defined $Config{$_} ? "$_='$Config{$_}';\n" : exists $Config{$_} ? "$_='undef';\n" : "$_='UNKNOWN';\n";
    }
}

sub myconfig
{
    return "Summary of my perl5 (revision 5 version 34 subversion 1) configuration:\n";
}

1;
