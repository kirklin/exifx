package Test2::EventFacet::Render;
use strict;
use warnings;

our $VERSION = '1.302183';

sub is_list { 1 }

BEGIN { require Test2::EventFacet; our @ISA = qw(Test2::EventFacet) }
use Test2::Util::HashBase qw{ -tag -facet -mode };

1;
