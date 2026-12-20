# Print values of any type so that they can be compared
package Show;
use strict;
use warnings;
require Exporter;
our @ISA = 'Exporter';
our @EXPORT = qw(show run);

sub text {
    my ($v, $level) = @_;
    return 'undef' unless defined $v;
    my $type = ref $v;
    return '\\' . text($$v, 1) if $type eq 'SCALAR' or $type eq 'REF';
    return '[' . join(', ', map text($_, 1), @$v) . ']' if $type eq 'ARRAY';
    return '{' . join(', ', map "$_ => " . text($$v{$_}, 1), sort keys %$v) . '}' if $type eq 'HASH';
    return $type if $type;
    utf8::encode($v) if utf8::is_utf8($v);
    $v =~ s/\b0x[0-9a-f]{6,}/ADDRESS/g;
    $v =~ s/([^\x20-\x7e]|\\)/sprintf '\\x%02x', ord $1/ge;
    $v = substr($v, 0, 200) . '[...' . length($v) . ']' if length $v > 210;
    return "'$v'";
}

sub show { my $name = shift; print "$name: ", join(', ', map text($_), @_), "\n" }

# Call a function in list and in scalar context, and show what it returns, its warnings and errors
sub run {
    my ($name, $code) = @_;
    foreach my $list (1, 0) {
        my @warn;
        local $SIG{__WARN__} = sub { push @warn, @_ };
        my @r = eval { $list ? $code->() : scalar $code->() };
        my $died = $@;
        s/( at \S+ line \d+.*|\n)//s foreach @warn, $died;   # (exifx has no line numbers)
        show($name . ($list ? ' (list)' : ' (scalar)'), @r);
        show('  warning', $_) foreach @warn;
        show('  died', $died) if $died;
    }
}
1;
