#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Copy the modules of Perl's library that are written in Perl to crates/exifx/data/perl. They are a part of exifx, so that
# configuration files can use them, and run in its interpreter.
#
# Usage: perl_modules.pl [--check] [MODULE ...]
#
# The files are taken from the Perl that runs this script (5.34 at the moment). Documentation and comments are removed, but
# all lines keep their number, because messages contain it. With --check, the script compares the code of the original
# with that of the copy (B::Deparse), and tells what is different.
#
# Functions that Perl has in C are in crates/exifx/src/perl/modules. This directory also has the source of modules that
# are different in exifx, such as Config. The file order.txt has the names of all files in the order of the list below.
use strict;
use warnings;
use FindBin;
use File::Path;

# The first ones are used most often: the program only unpacks the archive up to the module that it needs.
my @modules = qw(
    strict warnings warnings::register vars constant integer bytes bytes_heavy.pl utf8 feature
    Exporter Exporter::Heavy overload overload::numbers Carp POSIX Fcntl List::Util Scalar::Util Time::Local Symbol SelectSaver Tie::Hash
    Data::Dumper Text::ParseWords File::Copy File::Find File::Path Class::Struct File::stat File::Temp
    Time::Seconds Time::Piece Time::HiRes Time::tm Time::localtime Time::gmtime IO IO::Handle IO::Seekable IO::File
    File::Compare FindBin Text::Wrap Text::Tabs Text::Abbrev English Env Sys::Hostname
    Digest Digest::base Digest::file Digest::MD5 Digest::SHA MIME::Base64 MIME::QuotedPrint Storable
    parent base fields re mro attributes if subs sort less locale open overloading filetest deprecate experimental sigtrap autouse version version::regex Sub::Util List::Util::XS
    Math::Complex Math::Trig JSON::PP JSON::PP::Boolean Getopt::Std Getopt::Long
    Hash::Util::FieldHash Text::Balanced Term::ANSIColor I18N::Langinfo File::Glob FileHandle DirHandle
    IO::Dir IO::Pipe IO::Poll IO::Select
    Tie::Array Tie::Handle Tie::Memoize Tie::RefHash Tie::Scalar Tie::StdHandle Tie::SubstrHash Tie::File
    IPC::Open3 IPC::Open2 Search::Dict Memoize Memoize::Expire Benchmark Dumpvalue NEXT
    Math::BigInt::Lib Math::BigInt::Calc Math::BigInt Math::BigFloat Math::BigRat bigint bignum bigrat
    Encode Encode::Config Encode::Alias Encode::Encoding Encode::MIME::Name Encode::Unicode Encode::Byte Encode::Symbol
    Encode::CJKConstants Encode::CN Encode::CN::HZ Encode::EBCDIC Encode::Encoder Encode::GSM0338 Encode::Guess
    Encode::JP Encode::JP::H2Z Encode::JP::JIS7 Encode::KR Encode::KR::2022_KR Encode::MIME::Header
    Encode::MIME::Header::ISO_2022_JP Encode::TW Encode::Unicode::UTF7 PerlIO::encoding PerlIO::scalar
    Unicode::Normalize charnames _charnames unicore::Name encoding encoding::warnings
    AutoLoader SelfLoader User::pwent User::grent Term::Cap Term::ReadLine Term::Complete
    I18N::LangTags I18N::LangTags::List I18N::LangTags::Detect I18N::Collate
    Params::Check Module::Load Module::Loaded Module::Load::Conditional Module::Metadata Perl::OSType IPC::Cmd
    Locale::Maketext Locale::Maketext::Guts Locale::Maketext::GutsLoader Locale::Maketext::Simple
    Socket IO::Socket IO::Socket::INET IO::Socket::UNIX IO::Socket::IP HTTP::Tiny
    Net::hostent Net::netent Net::protoent Net::servent Carp::Heavy PerlIO DB UNIVERSAL
    threads::shared Thread::Queue Thread::Semaphore
    Test::Builder Test::Builder::Module Test::Builder::Formatter Test::Builder::TodoDiag Test::Builder::Tester
    Test::Builder::IO::Scalar Test::Simple Test::More Test::Tester Test::Tester::Capture Test::Tester::CaptureRunner
    Test::Tester::Delegate
    Test2::API Test2::API::Breakage Test2::API::Context Test2::API::Instance Test2::API::Stack Test2::Event
    Test2::Event::Bail Test2::Event::Diag Test2::Event::Encoding Test2::Event::Exception Test2::Event::Fail
    Test2::Event::Generic Test2::Event::Note Test2::Event::Ok Test2::Event::Pass Test2::Event::Plan Test2::Event::Skip
    Test2::Event::Subtest Test2::Event::TAP::Version Test2::Event::V2 Test2::Event::Waiting
    Test2::EventFacet Test2::EventFacet::About Test2::EventFacet::Amnesty Test2::EventFacet::Assert
    Test2::EventFacet::Control Test2::EventFacet::Error Test2::EventFacet::Hub Test2::EventFacet::Info
    Test2::EventFacet::Info::Table Test2::EventFacet::Meta Test2::EventFacet::Parent Test2::EventFacet::Plan
    Test2::EventFacet::Render Test2::EventFacet::Trace Test2::Formatter Test2::Formatter::TAP
    Test2::Hub Test2::Hub::Interceptor Test2::Hub::Interceptor::Terminator Test2::Hub::Subtest
    Test2::Util Test2::Util::ExternalMeta Test2::Util::Facets2Legacy Test2::Util::HashBase Test2::Util::Trace
);

my $check = @ARGV && $ARGV[0] eq '--check' && shift;
@modules = @ARGV if @ARGV;
my $target = "$FindBin::Bin/../crates/exifx/data/perl";

# the file of a module (the list can also contain the name of a file)
sub file_name {
    my $module = shift;
    return $module =~ /\.pl$/ ? $module : $module =~ s{::}{/}gr . '.pm';
}

sub find {
    my $name = shift;
    foreach my $dir (@INC) { return "$dir/$name" if !ref $dir && -f "$dir/$name" }
    die "Can't find $name\n";
}

# remove documentation and comments
sub strip {
    my ($text, $keep_comments) = @_;
    my $uses_data = $text =~ /<(?:\w+::)*DATA>|\*DATA\b|\bDATA\)/;
    my (@out, $tag, $pod, $in_data);
    foreach (split /^/, $text) {
        chomp;
        if ($in_data) {
            push @out, $_;
        } elsif (defined $tag) {
            my $line = $tag =~ s/^~// ? s/^\s+//r : $_;
            undef $tag if $line eq $tag;
            push @out, $_;
        } elsif ($pod) {
            undef $pod if /^=cut\b/;
            push @out, '';
        } elsif (/^=[a-zA-Z]/) {
            $pod = 1;
            push @out, '';
        } elsif (/^__(?:END|DATA)__$/) {
            last unless $uses_data;
            $in_data = 1;
            push @out, $_;
        } elsif (/^\s*#/ and !$keep_comments) {
            push @out, '';
        } else {
            $tag = $+ if /<<(?:"([^"\n]+)"|'([^'\n]+)'|(~?[A-Z_]\w*))/;
            push @out, $_;
        }
    }
    pop @out while !$in_data && @out && $out[-1] eq '';
    return join("\n", @out) . "\n";
}

# the code of a file as Perl has understood it, with line numbers. (Files must be compared at the same place: a module
# that B::Deparse uses itself is also loaded from the original directory, and appears twice then.)
sub code_of {
    my $file = shift;
    local $ENV{PERL_HASH_SEED} = 0;
    open my $fh, '-|', "$^X -MO=Deparse,-l '$file' 2>/dev/null" or die "$!\n";
    local $/;
    my $code = <$fh>;
    close $fh;
    return $code;
}

sub write_file {
    my ($file, $text) = @_;
    open my $out, '>', $file or die "$file: $!\n";
    print $out $text;
    close $out;
}

unless (@ARGV) {
    # start again, so that nothing is left of modules that have been removed from the list
    rmtree($target);
    mkpath($target);
    open my $list, '>', "$target/order.txt" or die "$!\n";
    print $list map { file_name($_) . "\n" } @modules;
    close $list;
}

foreach my $module (@modules) {
    my $name = file_name($module);
    my $file = find($name);
    open my $in, '<', $file or die "$file: $!\n";
    my $text = do { local $/; <$in> };
    close $in;
    my $new = "$target/$name";
    mkpath($new =~ s{/[^/]+$}{}r);
    write_file($new, $text);
    my $original = $check && code_of($new);
    foreach my $keep_comments (0, 1) {
        write_file($new, strip($text, $keep_comments));
        last if !$check or code_of($new) eq $original;
        print "$module: the code ", $keep_comments ? 'is different' : 'needs its comments', "\n";
    }
}
