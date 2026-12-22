# SPDX-License-Identifier: GPL-3.0-or-later
#
# Restricted hashes, with the functions and messages of the module of Perl 5.34. There, a hash and its values have flags
# for this. Here, the hash is tied to an object (modules/restricted.rs), so the functions are different. Those that
# show how Perl stores a hash (bucket_ratio and others) are missing.
package Hash::Util;

use strict;
use warnings;
use warnings::register;
use Carp;
use Scalar::Util qw(reftype);
require Exporter;

our $VERSION = '0.25';
our @ISA = qw(Exporter);
our @EXPORT_OK = qw(
    fieldhash fieldhashes all_keys lock_keys unlock_keys lock_value unlock_value lock_hash unlock_hash lock_keys_plus
    hash_locked hash_unlocked hashref_locked hashref_unlocked hidden_keys legal_keys lock_ref_keys unlock_ref_keys
    lock_ref_value unlock_ref_value lock_hashref unlock_hashref lock_ref_keys_plus hidden_ref_keys legal_ref_keys
    hash_seed hash_value hv_store bucket_stats bucket_stats_formatted bucket_info bucket_array lock_hash_recurse
    unlock_hash_recurse lock_hashref_recurse unlock_hashref_recurse hash_traversal_mask bucket_ratio used_buckets
    num_buckets
);

require XSLoader;
XSLoader::load();

sub import
{
    my $class = shift;
    if (grep /fieldhash/, @_) {
        require Hash::Util::FieldHash;
        Hash::Util::FieldHash->import(':all');
    }
    unshift @_, $class;
    goto &Exporter::import;
}

# allow only the keys that exist, or the given ones
sub lock_ref_keys
{
    my ($hash, @keys) = @_;
    _clear_placeholders($hash);
    my %known = map { $_ => 1 } keys %$hash;
    if (@keys) {
        my %keys = map { $_ => 1 } @keys;
        foreach (keys %known) {
            croak "Hash has key '$_' which is not in the new key set" unless $keys{$_};
        }
    }
    _allow($hash, grep { !$known{$_} } @keys);
    return $hash;
}

sub lock_ref_keys_plus
{
    my ($hash, @keys) = @_;
    _clear_placeholders($hash);
    _allow($hash, grep { !exists $$hash{$_} } @keys);
    return $hash;
}

# restrict a hash, which can also get values for these keys
sub _allow
{
    my ($hash, @keys) = @_;
    $$hash{$_} = undef foreach @keys;
    _restrict($hash, 1);
    delete $$hash{$_} foreach @keys;
}

sub unlock_ref_keys
{
    my $hash = shift;
    _restrict($hash, 0);
    return $hash;
}

sub lock_ref_value
{
    my ($hash, $key) = @_;
    carp "Cannot usefully lock values in an unlocked hash" if !_is_restricted($hash) && warnings::enabled;
    _restrict_value($hash, $key, 1);
    return $hash;
}

sub unlock_ref_value
{
    my ($hash, $key) = @_;
    _restrict_value($hash, $key, 0);
    return $hash;
}

sub lock_hashref
{
    my $hash = shift;
    lock_ref_keys($hash);
    _restrict_value($hash, $_, 1) foreach keys %$hash;
    return $hash;
}

sub unlock_hashref
{
    my $hash = shift;
    return unlock_ref_keys($hash);
}

sub lock_hashref_recurse
{
    my $hash = shift;
    lock_ref_keys($hash);
    foreach (keys %$hash) {
        lock_hashref_recurse($$hash{$_}) if (reftype($$hash{$_}) || '') eq 'HASH';
        _restrict_value($hash, $_, 1);
    }
    return $hash;
}

sub unlock_hashref_recurse
{
    my $hash = shift;
    foreach (values %$hash) {
        unlock_hashref_recurse($_) if (reftype($_) || '') eq 'HASH';
    }
    return unlock_ref_keys($hash);
}

sub hashref_locked { return _is_restricted(shift) }
sub hashref_unlocked { return !_is_restricted(shift) }

sub all_keys (\%\@\@)
{
    my ($hash, $keys, $hidden) = @_;
    @$keys = keys %$hash;
    @$hidden = hidden_ref_keys($hash);
    return $hash;
}

sub hv_store (\%$$)
{
    my ($hash, $key, $value) = @_;
    $$hash{$key} = $value;
    return 1;
}

# the same for hashes instead of references
sub lock_keys (\%;@) { lock_ref_keys(@_) }
sub unlock_keys (\%) { unlock_ref_keys(@_) }
sub lock_keys_plus (\%;@) { lock_ref_keys_plus(@_) }
sub lock_value (\%$) { lock_ref_value(@_) }
sub unlock_value (\%$) { unlock_ref_value(@_) }
sub lock_hash (\%) { lock_hashref(@_) }
sub unlock_hash (\%) { unlock_hashref(@_) }
sub lock_hash_recurse (\%) { lock_hashref_recurse(@_) }
sub unlock_hash_recurse (\%) { unlock_hashref_recurse(@_) }
sub hash_locked (\%) { hashref_locked(@_) }
sub hash_unlocked (\%) { hashref_unlocked(@_) }
sub hidden_keys (\%) { hidden_ref_keys(@_) }
sub legal_keys (\%) { legal_ref_keys(@_) }

1;
