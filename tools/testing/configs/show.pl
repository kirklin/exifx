# SPDX-License-Identifier: GPL-3.0-or-later
#
# Functions for the configuration files in this directory, which print what ExifTool's functions
# return. Run them with: exiftool -config NAME.config -ver

# print a name and values
sub show
{
    my $name = shift;
    my @vals = map { defined $_ ? $_ : 'undef' } @_;
    foreach (@vals) {
        s/([^\x20-\x7e])/sprintf('\\x%.2x', ord $1)/ge;
        s/\(0x[0-9a-f]+\)/(ADDR)/g;
    }
    print "$name: ", join('|', @vals), "\n";
}


# text for a hash, which doesn't depend on the order of its keys
sub keysof
{
    my $hash = shift;
    return defined $hash ? $hash : 'undef' unless ref $hash eq 'HASH';
    my @items;
    foreach my $key (sort keys %$hash) {
        my $val = $$hash{$key};
        if (ref $val eq 'ARRAY') {
            $val = '[' . join(' ', map { defined $_ ? $_ : 'undef' } @$val) . ']';
        } elsif (ref $val) {
            $val = ref $val;
        }
        push @items, "$key=" . (defined $val ? $val : 'undef');
    }
    return join ',', @items;
}
1;
