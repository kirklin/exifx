# SPDX-License-Identifier: GPL-3.0-or-later
#
# Conversion of character sets. The functions that do most of the work are written in Rust.
package Encode;

require Carp;
require Exporter;
require Storable;
require XSLoader;

our $VERSION = "3.08";
our @ISA = "Exporter";
our @EXPORT = qw(
    decode decode_utf8 encode encode_utf8 str2bytes bytes2str encodings find_encoding find_mime_encoding clone_encoding
);
my @flags = qw(DIE_ON_ERR WARN_ON_ERR RETURN_ON_ERR LEAVE_SRC HTMLCREF PERLQQ XMLCREF STOP_AT_PARTIAL);
my @checks = qw(FB_DEFAULT FB_CROAK FB_QUIET FB_WARN FB_PERLQQ FB_HTMLCREF FB_XMLCREF);
our @EXPORT_OK = (qw(_utf8_off _utf8_on define_encoding from_to is_16bit is_8bit is_utf8 perlio_ok resolve_alias
    encode_bytes decode_bytes), @flags, @checks);
our %EXPORT_TAGS = (all => [@EXPORT, @EXPORT_OK], default => [@EXPORT], fallbacks => [@checks],
    fallback_all => [@checks, @flags]);

XSLoader::load();

sub FB_DEFAULT() { 0 }
sub FB_CROAK() { 1 }
sub FB_QUIET() { 4 }
sub FB_WARN() { 6 }
sub FB_PERLQQ() { 0x100 }
sub FB_HTMLCREF() { 0x200 }
sub FB_XMLCREF() { 0x400 }
sub LEAVE_SRC() { 8 }
sub str2bytes { encode(@_) }
sub bytes2str { decode(@_) }
sub encodings { ('ascii', 'ascii-ctrl', 'iso-8859-1', 'null', 'utf-8-strict', 'utf8') }

sub resolve_alias
{
    my $name = lc shift;
    return 'utf-8-strict' if $name eq 'utf-8';
    return 'utf8' if $name eq 'utf8';
    return 'iso-8859-1' if $name =~ /^(latin-?1|iso[-_ ]?8859-1)$/;
    return $name if $name =~ /^(ascii|cp\d+|iso-8859-\d+|utf-?(16|32)(le|be)?|mac\w+|shiftjis|euc-\w+|gb\w+|big5\w*)$/;
    return '';
}

sub find_encoding
{
    my $name = Encode::resolve_alias($_[0]);
    return length $name ? bless({ Name => $name }, 'Encode::XS') : undef;
}

package Encode::XS;

sub name { $_[0]{Name} }
sub mime_name { uc $_[0]{Name} }
sub encode { Encode::encode($_[0]{Name}, $_[1]) }
sub decode { Encode::decode($_[0]{Name}, $_[1]) }

1;
