# SPDX-License-Identifier: GPL-3.0-or-later
#
# More functions of Build.pm: metadata formats other than IFDs, and the files that contain
# them. The functions in %builder make a directory of a format, and can therefore also
# be used for sub-directories in EXIF data. Those with names of file types make a whole file.

package Build;

use strict;
use warnings;
use Gen;

our %builder;

#------------------------------------------------------------------------------
# tags in containers that have an ID and a length

# Choose the definition for a tag that has been used least often
# Inputs: 0) self, 1) table, 2) tag ID, 3) format, 4) sample of the value
# Returns: definition, and the beginning of the value if the condition depends on it
sub choose {
    my ($self, $table, $id, $fmt, $sample) = @_;
    my $used = $$self{used};
    my @list = map [ $_, $$used{$_} || 0, Gen::rnd(1000) ], defs($table, $id);
    foreach my $info (map $$_[0], sort { $$a[1] <=> $$b[1] or $$a[2] <=> $$b[2] } @list) {
        my @key = $self->key($table, $id, $info, $fmt || 'undef', 1, defined $sample ? $sample : "\0" x 16);
        return ($info, $key[2]) if @key;
    }
    return ();
}

# Data of a tag: a sub-directory, or a value (text unless there is a format)
# Inputs: 0) self, 1) table, 2) tag ID, 3) optional length limit
# Returns: data, or undef if the tag can't be used; and the definition
sub content {
    my ($self, $table, $id, $max) = @_;
    my ($info, $head) = $self->choose($table, $id);
    return undef unless $info;
    if ($$info{SubDirectory}) {
        return undef if $$self{level} >= ($$self{max_level} || 8);
        local $$self{level} = $$self{level} + 1;
        local $$self{et}{DIR_NAME} = $$info{Name};
        my $data = $self->subdir($info, $table, 0, $head);
        return undef unless defined $data;
        $self->accept($info, \ '', 'undef');
        return ($data, $info);
    }
    my ($fmt, $count, $data, $read) = $self->value($table, $id, $info, $max);
    $self->accept($info, \$data, $read);
    return ($data, $info);
}

# IDs of all tags in a table that match a pattern, in a fixed order
sub ids {
    my ($table, $pattern) = @_;
    my %seen;
    return grep { (not $pattern or $_ =~ $pattern) and not $seen{$_}++ } map $$_[0], Gen::tags($table);
}

# Leave out random elements of a list if there are too many
sub some {
    my $max = shift;
    splice @_, Gen::rnd(scalar @_), 1 while @_ > $max;
    return @_;
}

sub table { return Image::ExifTool::GetTagTable("Image::ExifTool::$_[0]") }

# EXIF data with a few tags
sub small_exif {
    my ($self, $max) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder(Gen::pick('II', 'MM'));
    # (no sub-directories)
    my $exif = table('Exif::Main');
    my $want = sub { my ($i) = defs($exif, $_[0]); return !$$i{SubDirectory} && $_[0] != 0x14a && $_[0] != 0x2bc };
    my ($make, $model) = @{$$self{et}}{qw(Make Model)};
    my %fixed;
    if (defined $make and defined $model and $model ne 'Test') {
        # (tags after it may depend on the camera)
        %fixed = (0x10f => [ 'string', length($make) + 1, "$make\0" ], 0x110 => [ 'string', length($model) + 1, "$model\0" ]);
    }
    my $data = $self->tiff(sub { $self->ifd($exif, $_[0], name => 'IFD0', max => $max, want => $want, fixed => \%fixed) });
    Image::ExifTool::SetByteOrder($order);
    return $data;
}

my @text = ('Text', 'two words', "Gr\xc3\xbc\xc3\x9fe", '12', '0', '-1.5', '2023:05:17 12:34:56', ' with spaces ', 'A' x 70, 'x;y, z',
            "\xe6\x97\xa5\xe6\x9c\xac", 'http://example.com/?a=1&b=2', '"quoted" <tag>', 'True');
sub text { return $text[Gen::rnd(scalar @text)] }

#------------------------------------------------------------------------------
# XMP

# Escape text for XML in one of several ways
sub xml {
    my $s = shift;
    my $kind = Gen::rnd(12);
    return "<![CDATA[$s]]>" if $kind == 0 and $s !~ /\]\]>/;
    $s =~ s/&/&amp;/g;
    $s =~ s/</&lt;/g;
    $s =~ s/>/&gt;/g if $kind & 1;
    $s =~ s/"/&quot;/g;
    $s =~ s/'/&#39;/g;
    $s =~ s/([a-e])/sprintf('&#x%x;', ord $1)/e if $kind == 2;
    return $s;
}

# Simple value of an XMP property
sub xmp_value {
    my ($self, $info, $table) = @_;
    my $conv = $$info{PrintConv};
    if (ref $conv eq 'HASH' and Gen::rnd(8)) {
        my @keys = Gen::sort_ids(grep !/^(OTHER|BITMASK|Notes|Print\w+|SeparateTable)$/, keys %$conv);
        return Gen::pick(@keys) if @keys;
    }
    if ($$info{ValueConv} or $$info{RawConv} or $conv and Gen::rnd(2)) {
        my @raw = grep { defined and not ref and !/[\0-\x08\x0b-\x1f]/ } Gen::raw_values($info, $table, 0);
        return Gen::pick(@raw) if @raw and Gen::rnd(4);
    }
    my $type = $$info{Writable} || '';
    return Gen::pick(0, 1, 2, 3, 17, -1, 65535, 1e6, '+5', '1.5') if $type eq 'integer';
    return Gen::pick('0.5', '1', '-2.25', '1e-3', '100000.125', '+0.33', '3/4', 'x') if $type eq 'real';
    return Gen::pick('1/125', '28/10', '0/1', '-1/3', '4294967295/1', '1/0', '0/0', '50', '2.8') if $type eq 'rational';
    return Gen::pick('True', 'False', 'true', 'false', '1', '0') if $type eq 'boolean';
    return Gen::pick('2023-05-17T12:34:56', '2023-05-17T12:34:56.789+02:00', '2023-05-17', '2023-05', '2023', '2023-05-17T12:34Z',
                     '2023-05-17T12:34:56-0500', '20230517T123456') if $type eq 'date';
    return text();
}

# Namespace prefix, with a note that it is used
# Inputs: 0) self, 1) prefix or hash reference with prefix and URI
sub xmp_prefix {
    my ($self, $ns) = @_;
    my ($prefix, $uri);
    if (ref $ns) { ($prefix, $uri) = %$ns } else { ($prefix, $uri) = ($ns, $Image::ExifTool::XMP::nsURI{$ns}) }
    $$self{xmp_ns}{$prefix} = $uri || $Image::ExifTool::XMP::nsURI{$prefix} || "http://example.com/$prefix/";
    return $prefix;
}

# Content of a property: value, list, structure...
# Inputs: 0) self, 1) definition, 2) table, 3) namespace, 4) level
# Returns: attributes, content
sub xmp_content {
    my ($self, $info, $table, $ns, $level) = @_;
    my $list = $$info{List};
    my $struct = $$info{Struct};
    if ($list and Gen::rnd(12)) {
        my $type = $list =~ /^(Bag|Seq|Alt)$/ ? $list : Gen::pick(qw(Bag Seq));
        my $li = '';
        foreach (0..Gen::rnd(3)) {
            my ($attr, $val) = $self->xmp_content({ %$info, List => undef }, $table, $ns, $level + 1);
            $li .= "<rdf:li$attr>$val</rdf:li>\n";
        }
        return ('', "<rdf:$type>\n$li</rdf:$type>");
    }
    if (ref $struct eq 'HASH') {
        return ('', '') if $level > 5;
        my ($elem, $attrs) = ('', '');
        my $sns = $$struct{NAMESPACE} || $ns;
        foreach my $key (sort grep !/^(NAMESPACE|STRUCT_NAME|TYPE|GROUPS|NOTES|SORT_ORDER)$/, keys %$struct) {
            my $field = $$struct{$key};
            next unless ref $field eq 'HASH' and Gen::rnd($level > 1 ? 3 : 8);
            my $p = $self->xmp_prefix($$field{Namespace} || $sns);
            (my $name = $key) =~ s/-$//;
            my ($attr, $val) = $self->xmp_content($field, $table, $sns, $level + 1);
            if ($$self{xmp_style} == 1 and not $attr and $val !~ /[<\n]/) { $attrs .= " $p:$name=\"$val\"" }
            else { $elem .= "<$p:$name$attr>$val</$p:$name>\n" }
        }
        my $type = $$struct{TYPE} && Gen::rnd(2) ? "<rdf:type>" . $$struct{TYPE} . "</rdf:type>\n" : '';
        return (" rdf:parseType=\"Resource\"$attrs", "\n$type$elem") if $$self{xmp_style} == 0 and not $attrs;
        return ($attrs, '') if $attrs and not $elem;
        return ('', "\n<rdf:Description$attrs>\n$type$elem</rdf:Description>");
    }
    if (($$info{Writable} || '') eq 'lang-alt' and Gen::rnd(10)) {
        my $li = '';
        foreach my $lang ('x-default', Gen::rnd(2) ? ('de-DE') : (), Gen::rnd(3) ? () : ('fr', 'zh-tw')) {
            $li .= "<rdf:li xml:lang=\"$lang\">" . xml(text()) . "</rdf:li>\n";
        }
        return ('', "<rdf:Alt>\n$li</rdf:Alt>");
    }
    if ($$info{SubDirectory}) {
        # (binary data in XMP is encoded)
        require MIME::Base64;
        my $data = $self->subdir($info, $table, 0);
        return ('', MIME::Base64::encode_base64(defined $data ? $data : '', '')) if defined $data;
    }
    my $val = $self->xmp_value($info, $table);
    return (" rdf:resource=\"" . xml_attr($val) . '"', '') if $$info{Resource} and Gen::rnd(4);
    return ('', xml($val));
}

sub xml_attr { my $s = xml(shift); $s =~ s/^<!\[CDATA\[(.*)\]\]>$/$1/s; $s =~ s/[<"&]/_/g if $s =~ /[<"]/ or $s =~ /&(?!#?\w+;)/; return $s }

# Properties of all tags in a table
# Inputs: 0) self, 1) table, 2) optional maximum number
# Returns: attributes, elements
sub xmp_properties {
    my ($self, $table, $max) = @_;
    my ($attrs, $elem) = ('', '');
    my @ids = grep { my ($i) = defs($table, $_); $i and not $$i{Flat} } ids($table);
    foreach my $id (some($max || 1000, @ids)) {
        my ($info) = $self->choose($table, $id) or next;
        my $p = $self->xmp_prefix($$info{Namespace} || $$table{NAMESPACE} || 'unknown');
        ++$$self{used}{$info};
        (my $name = $id) =~ s/-$//;
        next unless $name =~ /^[A-Za-z_][\w.-]*$/;
        my ($attr, $val) = $self->xmp_content($info, $table, $$table{NAMESPACE}, 0);
        if ($$self{xmp_style} == 1 and not $attr and $val !~ /[<\n]/) { $attrs .= "\n  $p:$name=\"$val\"" }
        else { $elem .= " <$p:$name$attr>$val</$p:$name>\n" }
    }
    return ($attrs, $elem);
}

# Tables of all namespaces
sub xmp_tables {
    my $main = table('XMP::Main');
    my %seen;
    my @tables = grep defined, map { my ($i) = defs($main, $_); $i && $$i{SubDirectory} && $$i{SubDirectory}{TagTable} } ids($main);
    return map Image::ExifTool::GetTagTable($_), grep !$seen{$_}++, @tables;
}

# XMP packet
# Inputs: 0) self, 1) style: 0=elements, 1=attributes and nested descriptions, 2=mixed,
#         2) maximum number of tags for each table, 3-N) tables
sub xmp {
    my ($self, $style, $max, @tables) = @_;
    $$self{xmp_style} = $style;
    my $rdf = '';
    foreach my $table (@tables) {
        $$self{xmp_ns} = { };
        my ($attrs, $elem) = $self->xmp_properties($table, $max);
        my $ns = $$self{xmp_ns};
        my $about = $style == 1 ? 'about=""' : $style == 2 ? "rdf:about='uuid:12345678-1234-1234-1234-123456789abc'" : 'rdf:about=""';
        my $q = $style == 2 ? "'" : '"';
        my $decl = join '', map "\n  xmlns:$_=$q$$ns{$_}$q", sort keys %$ns;
        $rdf .= "<rdf:Description $about$decl$attrs>\n$elem</rdf:Description>\n";
    }
    my $bom = $style == 2 ? '' : "\xef\xbb\xbf";
    my $s = "<?xpacket begin=\"$bom\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n" .
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Test\">\n" .
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n$rdf</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>";
    # (without the container)
    $s =~ s/<\/?x:xmpmeta[^>]*>\n//g if $style == 1;
    return $s;
}

$builder{'XMP::ProcessXMP'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my @tables = table_name($table) eq 'XMP::Main' ? some(6, xmp_tables()) : ($table);
    return $self->xmp(Gen::rnd(3), 25, @tables);
};

#------------------------------------------------------------------------------
# IPTC

# Value of an IPTC tag
sub iptc_value {
    my ($self, $table, $id, $info) = @_;
    my $fmt = $$info{Format} || $$table{FORMAT} || 'string';
    if ($fmt =~ /^(string|digits)(?:\[(\d+)(?:,(\d+))?\])?/) {
        my ($type, $min, $max) = ($1, $2 || 0, $3 || $2 || 40);
        my $val;
        my @raw = $$info{PrintConv} || $$info{ValueConv} ?
            grep { defined and not ref and length $_ <= $max } Gen::raw_values({ %$info, Format => 'string' }, $table, 0) : ();
        if (@raw and Gen::rnd(5)) { $val = Gen::pick(@raw) }
        elsif ($type eq 'digits') { $val = $min == 8 ? Gen::pick('20230517', '00000000', '19991231') : join '', map Gen::rnd(10), 1..$min }
        elsif ($min == 11) { $val = Gen::pick('123456+0200', '000000-0500', '235959+0000') }
        else { $val = text() }
        $val .= ' ' x ($min - length $val) if length $val < $min;
        return substr $val, 0, $max;
    }
    return Gen::noise(1 + Gen::rnd(30)) if $fmt =~ /^undef/;
    $fmt =~ s/\[.*//;
    my @raw = grep { defined and /^\d+$/ } Gen::raw_values({ %$info, Format => $fmt }, $table, 0);
    my $data = quiet(sub { Image::ExifTool::WriteValue(@raw ? Gen::pick(@raw) : 1, $fmt) });
    return defined $data ? $data : "\0\1";
}

$builder{'IPTC::ProcessIPTC'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('MM');
    my $data = '';
    my $record = sub {
        my ($rec, $set, $val) = @_;
        # (long values have the number of bytes of their length)
        my $len = length $val;
        my $size = $len > 0x7fff || !Gen::rnd(40) ? pack('nN', 0x8004, $len) : pack('n', $len);
        $data .= pack('CCC', 0x1c, $rec, $set) . $size . $val;
    };
    my $main = table('IPTC::Main');
    foreach my $rec (ids($main, qr/^\d+$/)) {
        my ($i) = defs($main, $rec);
        next unless $$i{SubDirectory};
        my $t = Image::ExifTool::GetTagTable($$i{SubDirectory}{TagTable}) or next;
        foreach my $set (ids($t, qr/^\d+$/)) {
            my ($info) = $self->choose($t, $set) or next;
            next unless Gen::rnd(8);
            ++$$self{used}{$info};
            my $val = $rec == 1 && $set == 90 ? (Gen::rnd(2) ? "\x1b%G" : next) : undef;
            &$record($rec, $set, defined $val ? $val : $self->iptc_value($t, $set, $info)) foreach 0..($$info{List} ? Gen::rnd(3) : 0);
        }
    }
    Image::ExifTool::SetByteOrder($order);
    return $data;
};

#------------------------------------------------------------------------------
# Photoshop

# Image resources
$builder{'Photoshop::ProcessPhotoshop'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('MM');
    my $data = '';
    foreach my $id (ids($table, qr/^\d+$/)) {
        my ($val, $info) = $self->content($table, $id);
        next unless defined $val and Gen::rnd(10);
        my $name = Gen::rnd(6) ? '' : text();
        $name = pack('C/a*', substr $name, 0, 250);
        $name .= "\0" if length($name) & 1;
        my $sig = Gen::rnd(40) ? '8BIM' : Gen::pick(qw(PHUT DCSR AgHg MeSa));
        $data .= $sig . pack('n', $id) . $name . pack('N', length $val) . $val;
        $data .= "\0" if length($val) & 1;
    }
    Image::ExifTool::SetByteOrder($order);
    return $data;
};

# Photoshop document
sub psd {
    my $self = shift;
    my $t = table('Photoshop::Main');
    my $res = &{$builder{'Photoshop::ProcessPhotoshop'}}($self, $t, 0, { });
    my $big = !Gen::rnd(3);
    my $layers = $self->photoshop_layers($big);
    return '8BPS' . pack('n', $big ? 2 : 1) . "\0" x 6 . pack('nNNnn', 3, 20, 30, 8, 3) . pack('N', 0) . pack('N/a*', $res) .
        ($big ? pack('NN', 0, length $layers) : pack('N', length $layers)) . $layers . pack('n', 0) . "\0" x 60;
}

# Layers and additional layer information
sub photoshop_layers {
    my ($self, $big) = @_;
    my $size = sub { return $big ? pack('NN', 0, $_[0]) : pack('N', $_[0]) };
    my $table = table('Photoshop::Layers');
    my ($layer, $channels) = ('', '');
    my $n = 1 + Gen::rnd(3);
    foreach my $i (1..$n) {
        my $extra = pack('N', 0) . pack('N', 0);        # layer mask, blending ranges
        my $name = pack('C/a*', "Layer $i");
        $name .= "\0" while length($name) & 3;
        $extra .= $name;
        foreach my $id (ids($table, qr/^\w{4}$/)) {
            my ($val) = $self->content($table, $id);
            next unless defined $val;
            $val .= "\0" while length($val) & 3;
            $extra .= '8BIM' . $id . pack('N', length $val) . $val;
        }
        $layer .= pack('N4n', 0, 0, 10, 10, 1) . pack('n', 0) . &$size(2) . '8BIM' .
            Gen::pick('norm', 'mul ', 'scrn', 'dark') . pack('CCCx', Gen::rnd(256), Gen::rnd(2), Gen::rnd(32)) . pack('N/a*', $extra);
        $channels .= "\0\0";
    }
    my $info = pack('n', $n) . $layer . $channels;
    $info .= "\0" while length($info) & 3;
    return &$size(length $info) . $info . pack('N', 0);
}

#------------------------------------------------------------------------------
# ICC profiles

# Value of a tag in a profile
sub icc_value {
    my ($self, $id, $info) = @_;
    my $xyz = sub { return pack 'N*', map { Gen::rnd(0x20000) } 1..3 };
    my $utf16 = sub { my $s = shift; $s =~ s/[^\x20-\x7e]//g; return pack 'n*', unpack 'C*', $s };
    my $sub = $$info{SubDirectory};
    if ($sub) {
        my $data = $self->subdir($info, table('ICC_Profile::Main'), 0);
        # (the data begins with the name of the type)
        my ($type) = ($$sub{Validate} || '') =~ /eq "(\w{4})"/;
        substr($data, 0, 4) = $type if $type and defined $data and length $data > 8 and Gen::rnd(20);
        return $data if defined $data;
    }
    my @desc = (    # (name of the type, function that makes the rest)
        sub { my $s = text(); return 'desc' . "\0" x 4 . pack('N/a*', "$s\0") . "\0" x 78 },
        sub { return 'text' . "\0" x 4 . text() . "\0" },
        sub {
            my @rec = map [ $_, &$utf16(text()) ], some(3, qw(enUS deDE frFR zhTW));
            my $pos = 16 + 12 * @rec;
            my ($dir, $str) = ('', '');
            foreach (@rec) { $dir .= $$_[0] . pack('NN', length $$_[1], $pos + length $str); $str .= $$_[1] }
            return 'mluc' . "\0" x 4 . pack('NN', scalar @rec, 12) . $dir . $str;
        },
    );
    my @other = (
        sub { return 'XYZ ' . "\0" x 4 . join '', map &$xyz(), 0..Gen::rnd(2) },
        sub { my $n = Gen::pick(0, 1, 1, 4); return 'curv' . "\0" x 4 . pack('N', $n) . pack('n*', map Gen::rnd(65536), 1..$n) },
        sub { return 'sf32' . "\0" x 4 . pack 'N*', map { Gen::rnd(0x20000) } 1..9 },
        sub { return 'dtim' . "\0" x 4 . pack 'n6', 2023, 5, 17, 12, 34, 56 },
        sub { return 'sig ' . "\0" x 4 . Gen::pick('fscn', 'CRT ', 'vidm', 'KPCD', "\0\0\0\0") },
        sub { return 'uf32' . "\0" x 4 . pack 'N*', map { Gen::rnd(0x20000) } 1..2 },
        sub { return 'para' . "\0" x 4 . pack 'nnN*', 3, 0, map { Gen::rnd(0x20000) } 1..5 },
        sub { return 'ui' . Gen::pick('08', '16', '32') . "\0" x 4 . pack 'N*', map { Gen::rnd(300) } 1..3 },
        sub { return 'mft2' . "\0" x 4 . Gen::noise(60) },
        sub { return 'data' . "\0" x 4 . Gen::noise(30) },
    );
    my $name = $$info{Name} || '';
    my @first = $name =~ /Desc|Copyright|Text|Model|Info|Name|Make/ ? @desc : $name =~ /Point|Column|Luminance/ ? ($other[0]) :
        $name =~ /TRC|Curve/ ? @other[1,6] : $name =~ /Time|Date/ ? ($other[3]) : $name =~ /Technology|Intent|Gamut/ ? ($other[4]) : ();
    return &{Gen::pick(@first && Gen::rnd(6) ? @first : (@desc, @other))}();
}

$builder{'ICC_Profile::ProcessMetadata'} = sub {
    my ($self, $table) = @_;
    my $utf16 = sub { my $s = shift; $s =~ s/[^\x20-\x7e]//g; return pack 'n*', unpack 'C*', $s };
    my @ids = (ids($table), 'Other name');
    my ($dir, $data) = ('', '');
    foreach my $id (@ids) {
        my ($info) = $self->choose($table, $id);
        ++$$self{used}{$info} if $info;
        my ($name, $val) = (&$utf16($id), &$utf16($info ? $self->text_for($info, $table) : text()));
        my $pos = 16 + 16 * @ids + length $data;
        $dir .= pack 'N4', $pos, length $name, $pos + length $name, length $val;
        $data .= $name . $val;
    }
    return 'dict' . pack('NNN', 0, scalar @ids, 16) . $dir . $data;
};

$builder{'ICC_Profile::ProcessICC_Profile'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('MM');
    my $header = $self->binary(table('ICC_Profile::Header'), 0, { len => 128 });
    $header .= "\0" x (128 - length $header) if length $header < 128;
    my @ids = grep { length $_ == 4 } ids($table);
    push @ids, 'test';
    my ($dir, $data) = (pack('N', scalar @ids), '');
    my $start = 132 + 12 * @ids;
    foreach my $id (@ids) {
        my ($info) = $id eq 'test' ? ({ Name => 'Test' }) : $self->choose($table, $id);
        ++$$self{used}{$info} if $info;
        my $val = $self->icc_value($id, $info || { });
        $val .= "\0" while length($val) & 3;
        $dir .= $id . pack('NN', $start + length $data, length $val);
        $data .= $val;
    }
    # (ExifTool checks these)
    substr($header, 12, 12) = Gen::pick('scnr', 'mntr', 'prtr', 'spac', 'abst', 'link', 'nmcl', 'mid ', 'mvis') .
        Gen::pick('RGB ', 'GRAY', 'CMYK', 'Lab ', '3CLR') . Gen::pick('XYZ ', 'Lab ');
    substr($header, 36, 4) = 'acsp';
    substr($header, 0, 4) = pack 'N', $start + length $data;
    Image::ExifTool::SetByteOrder($order);
    return substr($header, 0, 128) . $dir . $data;
};

#------------------------------------------------------------------------------
# GeoTiff

# Entries of an IFD with all GeoTiff keys. The keys refer to values in the other two tags.
# Returns: list of tag ID and entry
sub geotiff {
    my $self = shift;
    my $table = table('GeoTiff::Main');
    my ($dir, $ascii, @double, $n) = ('', '');
    foreach my $id (ids($table, qr/^\d+$/)) {
        next if $id == 1;
        my ($info) = $self->choose($table, $id) or next;
        next unless Gen::rnd(8);
        ++$$self{used}{$info};
        ++$n;
        my $fmt = $$info{Format} || '';
        my $kind = $fmt eq 'string' || $$info{Name} =~ /Citation/ ? 0 : ref $$info{PrintConv} eq 'HASH' ? 2 : Gen::rnd(8) ? 1 : Gen::rnd(3);
        if ($kind == 0) {
            my $s = text() . '|';
            $dir .= pack 'n4', $id, 0x87b1, length $s, length $ascii;
            $ascii .= $s;
        } elsif ($kind == 1) {
            my $k = Gen::rnd(6) ? 1 : 3;
            $dir .= pack 'n4', $id, 0x87b0, $k, scalar @double;
            push @double, map { Gen::pick(0, 1, -1.5, 6378137, 298.257223563, 0.0174532925199433) } 1..$k;
        } else {
            my @keys = ref $$info{PrintConv} eq 'HASH' ? grep /^\d+$/, keys %{$$info{PrintConv}} : ();
            $dir .= pack 'n4', $id, 0, 1, @keys && Gen::rnd(8) ? Gen::pick(sort { $a <=> $b } @keys) : 32767;
        }
    }
    my @dir = (pack('n4', 1, 1, Gen::rnd(3), $n) . $dir);
    # (the values were packed in big-endian order)
    @dir = map { pack 'v*', unpack 'n*', $_ } @dir if Image::ExifTool::GetByteOrder() eq 'II';
    my $double = quiet(sub { Image::ExifTool::WriteValue(join(' ', @double), 'double') });
    return (0x87af => [ 'int16u', length($dir[0]) / 2, $dir[0] ], 0x87b0 => [ 'double', scalar @double, $double ],
            0x87b1 => [ 'string', length($ascii) + 1, "$ascii\0" ]);
}

#------------------------------------------------------------------------------
# containers with an ID and a length: RIFF, QuickTime...

# Chunks of a RIFF file
sub riff_chunks {
    my ($self, $table, $max) = @_;
    my $data = '';
    # (lists can contain the same kind of lists)
    local $$self{active}{$table} = ($$self{active}{$table} || 0) + 1;
    $max = 5 if $$self{active}{$table} > 1;
    foreach my $id (some($max || 1000, ids($table))) {
        my ($type, $list);
        if ($id =~ /^LIST_(.{4})$/s) { ($type, $list) = ('LIST', $1) }
        elsif ($id =~ /^.{4}$/s) { $type = $id }
        else { next }
        my ($val) = $self->content($table, $id);
        next unless defined $val;
        $val = $list . $val if defined $list;
        $data .= $type . pack('V', length $val) . $val;
        $data .= "\0" if length($val) & 1;
    }
    return $data;
}

$builder{'RIFF::ProcessChunks'} = sub { my ($self, $table) = @_; return $self->riff_chunks($table) };

# File of a type like "AVI ", "WAVE" or "WEBP"
sub riff {
    my ($self, $type) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('II');
    local $$self{default_format} = 'string';
    my $data = $self->riff_chunks(table('RIFF::Main'));
    Image::ExifTool::SetByteOrder($order);
    return 'RIFF' . pack('V', 4 + length $data) . $type . $data;
}

#------------------------------------------------------------------------------
# QuickTime

sub atom { return pack('N', 8 + length $_[1]) . $_[0] . $_[1] }

# Language code of three letters, as used by QuickTime
sub qt_lang { my @c = map { ord($_) - 0x60 } split //, shift; return ($c[0] << 10) | ($c[1] << 5) | $c[2] }

# Contents of an atom that isn't a directory
# Inputs: 0) self, 1) table, 2) tag ID, 3) definition, 4) beginning of the data
sub atom_value {
    my ($self, $table, $id, $info, $head) = @_;
    my $name = table_name($table);
    # 'data' atoms with a type and a language
    if ($name eq 'QuickTime::ItemList' or $$self{has_data}) {
        my $data = '';
        foreach (0..(Gen::rnd(8) ? 0 : 1)) {
            my ($type, $val);
            my $fmt = $$info{Format} || '';
            if ($fmt =~ /^int|^rat|^fix/ or $$info{ValueConv} and Gen::rnd(2)) {
                (undef, undef, $val) = $self->value($table, $id, $info, 8);
                $type = Gen::pick(0, 21, 21, 22);
            } elsif ($$info{Binary} or $id eq 'covr') {
                ($type, $val) = (Gen::pick(13, 14, 0, 27), Gen::noise(20));
            } else {
                my @num = ([ 21, pack('N', 0xfffffffe) ], [ 21, "\1\2" ], [ 22, "\xff" ], [ 23, pack('N', 0x3fc00000) ],
                           [ 24, pack('NN', 0x3ff80000, 0) ], [ 0, Gen::noise(5) ], [ 21, "\0\0\0\0\0\0\1\0" ]);
                my @keys = ref $$info{PrintConv} eq 'HASH' ? Gen::sort_ids(grep !/^(OTHER|BITMASK|Notes|Print\w+)$/, keys %{$$info{PrintConv}}) : ();
                if (@keys and Gen::rnd(5)) {
                    my $key = Gen::pick(@keys);
                    ($type, $val) = $key =~ /^\d+$/ ? (21, $key < 256 ? pack('C', $key) : pack('N', $key)) : (1, $key);
                } elsif (Gen::rnd(4)) {
                    ($type, $val) = (1, text());
                    if (!Gen::rnd(6)) { ($type, $val) = (2, "\0T\0e\0x\0t\0 \x20\xac") }
                } else {
                    ($type, $val) = @{Gen::pick(@num)};
                }
            }
            my ($country, $lang) = Gen::rnd(6) ? (0, 0) : (unpack('n', 'DE'), qt_lang('deu'));
            $data .= atom('data', pack('NnnA*', $type, $country, $lang, '') . $val);
        }
        return $data;
    }
    # international text
    if ($id =~ /^\xa9/ and not $$info{Format}) {
        my $data = '';
        foreach (0..(Gen::rnd(6) ? 0 : 1)) {
            my $s = $self->text_for($info, $table);
            my $lang = Gen::pick(0, 0, 0, qt_lang('eng'), qt_lang('fra'), 1, 11, 0x7fff);
            $data .= pack('nn', length $s, $lang) . $s;
        }
        return $data;
    }
    if (my $n = $$info{IText}) {
        my $s = $self->text_for($info, $table);
        $s = "\xfe\xff\0T\0e\0x\0t" if !Gen::rnd(8);
        return $n >= 6 ? "\0" x ($n - 2) . pack('n', Gen::pick(0, qt_lang('eng'), qt_lang('jpn'))) . "$s\0" :
            pack('nn', length $s, 0) . $s;
    }
    my (undef, undef, $val, $read) = $self->value($table, $id, $info);
    $val = $head . substr($val, length $head) if defined $head and length $head and length $val > length $head;
    return $val;
}

# Text that fits the conversions of a tag
sub text_for {
    my ($self, $info, $table) = @_;
    if ($$info{PrintConv} or $$info{ValueConv}) {
        my @raw = grep { defined and not ref and /^[\x20-\x7e]+$/ } Gen::raw_values({ %$info, Format => 'string' }, $table, 0);
        return Gen::pick(@raw) if @raw and Gen::rnd(4);
    }
    return Gen::rnd(6) ? text() : "Caf\xe9 M\xfcller";
}

# Atoms of all tags in a table
# Inputs: 0) self, 1) table, 2) hash with options: only (list of IDs), first (list of atoms
#         that are written first), max (number of tags)
sub atoms {
    my ($self, $table, $o) = @_;
    my %first = map { $_ => 1 } @{$$o{first} || [ ]};
    my @ids = $$o{only} ? @{$$o{only}} : ids($table, qr/^.{4}$/s);
    @ids = (@{$$o{first} || [ ]}, some($$o{max} || 1000, grep !$first{$_}, @ids));
    my $data = '';
    # (few tags in an atom inside of one of the same kind)
    local $$self{active}{$table} = ($$self{active}{$table} || 0) + 1;
    @ids = some(5, @ids) if $$self{active}{$table} > 1 and not $$o{only};
    foreach my $id (@ids) {
        next if $$o{skip} and $id =~ $$o{skip};
        my @defs = defs($table, $id) or next;
        # each definition if there are several and they depend on the data
        my $n = @defs > 1 ? 2 : 1;
        foreach (1..$n) {
            my ($info, $head) = $self->choose($table, $id) or last;
            my $val;
            if ($$info{SubDirectory}) {
                last if $$self{level} >= ($$self{max_level} || 8);
                local $$self{level} = $$self{level} + 1;
                local $$self{has_data} = $$info{SubDirectory}{HasData};
                local $$self{et}{DIR_NAME} = $$info{Name};
                $val = $self->subdir($info, $table, 0, $head, undef, 'QuickTime::ProcessMOV');
            } else {
                $val = $self->atom_value($table, $id, $info, $head);
            }
            next unless defined $val;
            $self->accept($info, \$val, 'undef');
            # (these have a fixed name inside)
            $data .= atom($id, $val);
        }
    }
    return $data;
}

$builder{'QuickTime::ProcessMOV'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $name = table_name($table);
    return $self->meta_atom() if $name eq 'QuickTime::Meta';
    return $self->itunes_info() if $name eq 'QuickTime::iTunesInfo';
    return $self->sample_table() if $name eq 'QuickTime::SampleTable';
    return $self->atoms($table, { max => $$self{level} > 5 ? 10 : 1000 });
};

# User-defined tags of iTunes: mean, name and data
sub itunes_info {
    my $self = shift;
    my $table = table('QuickTime::iTunesInfo');
    my @names = grep !/^(mean|name|data)$/, ids($table);
    my $name = @names ? Gen::pick(@names) : 'TEST';
    my ($info) = defs($table, $name);
    ++$$self{used}{$info} if $info;
    my $mean = $name =~ s/^(com\..*|[^\/]*)\/// ? $1 : 'com.apple.iTunes';
    my $val = $info && $$info{SubDirectory} ? $self->subdir($info, $table, 0) : undef;
    $val = $info ? $self->text_for($info, $table) : text() unless defined $val;
    return atom('mean', "\0\0\0\0$mean") . atom('name', "\0\0\0\0$name") . atom('data', pack('NN', 1, 0) . $val);
}

# All user-defined tags of iTunes, each in its own atom
sub itunes_all {
    my $self = shift;
    my $table = table('QuickTime::iTunesInfo');
    return join '', map atom('----', $self->itunes_info()), ids($table);
}

# Metadata with a list of keys
# Inputs: 0) self, 1) handler: mdir, mdta, pict...
sub meta_atom {
    my ($self, $handler) = @_;
    $handler ||= Gen::pick('mdir', 'mdta');
    my $list = table('QuickTime::ItemList');
    my $data = atom('hdlr', "\0" x 8 . $handler . "\0" x 12 . "\0");
    if ($handler eq 'mdta') {
        my $keys = table($$self{keys_table} || 'QuickTime::Keys');
        my ($dir, $items, $n) = ('', '', 0);
        foreach my $id (some(150, ids($keys))) {
            next if $id =~ /^\d+$/;
            my ($info) = $self->choose($keys, $id) or next;
            ++$$self{used}{$info};
            ++$n;
            my $key = $id =~ /^com\./ || $id =~ /^.{4}$/s ? $id : "com.apple.quicktime.$id";
            $key = "com.$id" if $id =~ /^(apple|android|samsung|xiaomi)\./;
            $dir .= pack('N', 8 + length $key) . ($id =~ /^.{4}$/s && $id !~ /^\w{4}$/ ? 'udta' : 'mdta') . $key;
            local $$self{has_data} = 1;
            my $val = $$info{SubDirectory} ? atom('data', pack('NN', 0, 0) . do { my $d = $self->subdir($info, $keys, 0); defined $d ? $d : '' }) :
                $self->atom_value($keys, $id, $info);
            $items .= atom(pack('N', $n), $val);
        }
        $data .= atom('keys', pack('NN', 0, $n) . $dir) . atom('ilst', $items);
    } elsif ($handler eq 'mdir') {
        $data .= atom('ilst', $self->atoms($list, { skip => qr/^----$/ }) . $self->itunes_all());
    } else {
        $data .= $self->atoms(table('QuickTime::Meta'), { skip => qr/^(hdlr|ilst|keys|iloc|iinf|pitm)$/ });
    }
    return "\0\0\0\0" . $data;
}

# Entries of a table with sample descriptions
$builder{'QuickTime::ProcessHybrid'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = $self->binary($table, $pos, { len => 86, %{$o || { }} });
    substr($data, 0, 4) = "\0\0\0\0" if length $data > 4;
    my $atoms = $$self{level} > 7 ? '' : $self->atoms($table, { only => [ ids($table, qr/^[\w ]{4}$/) ] });
    return $data . $atoms;
};
$builder{'QuickTime::ProcessSampleDesc'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $data = '';
    my $n = 1 + Gen::rnd(2);
    foreach (1..$n) {
        my $entry = &{$builder{'QuickTime::ProcessHybrid'}}($self, $table, 0, $o);
        substr($entry, 0, 8) = pack('N', length $entry) . Gen::pick('avc1', 'hvc1', 'mp4a', 'mebx', 'tmcd', 'text', 'twos', 'jpeg');
        $data .= $entry;
    }
    return pack('NN', 0, $n) . $data;
};
$builder{'QuickTime::ProcessRights'} = sub {
    my ($self, $table) = @_;
    return join '', map { my ($v) = $self->content($table, $_, 4); defined $v ? $_ . substr("$v\0\0\0\0", 0, 4) : '' } ids($table, qr/^.{4}$/s);
};
$builder{'QuickTime::ProcessEncodingParams'} = sub {
    my ($self, $table) = @_;
    my $data = '';
    foreach my $id (ids($table, qr/^.{4}$/s)) {
        my ($info) = $self->choose($table, $id) or next;
        ++$$self{used}{$info};
        my @raw = grep { defined and /^\d+$/ } Gen::raw_values({ %$info, Format => 'int32u' }, $table, 0);
        $data .= $id . pack('N', @raw ? Gen::pick(@raw) : 1);
    }
    return $data;
};
$builder{'QuickTime::ProcessMetaData'} = sub {
    my ($self, $table) = @_;
    my ($n, $data) = (0, '');
    foreach my $id (ids($table, qr/^\d+$/)) {
        my ($info) = $self->choose($table, $id) or next;
        ++$$self{used}{$info};
        my $enc = Gen::rnd(2);
        my $s = $self->text_for($info, $table);
        $s = join '', map "\0$_", grep /[\x20-\x7e]/, split //, $s if $enc;
        $data .= pack('nNnn', 10 + length $s, $id, qt_lang(Gen::pick('eng', 'und', 'jpn')), $enc) . $s;
        ++$n;
    }
    return pack('n', $n) . $data;
};
$builder{'QuickTime::ProcessNextbase'} = sub {
    my ($self, $table) = @_;
    return join '', map { my ($i) = $self->choose($table, $_); ++$$self{used}{$i} if $i; "$_: " . ($i ? $self->text_for($i, $table) : 'x') . "\r\n" } ids($table);
};

# Tables that say where the samples of a track are
# Inputs: 0) self, 1) format of the samples, 2-N) [ offset, size ] of each sample
sub sample_table {
    my ($self, $format, @samples) = @_;
    my $table = table('QuickTime::SampleTable');
    my $known = qr/^(stsd|stts|stsc|stsz|stz2|stco|co64)$/;
    ++$$self{used}{$_} foreach map defs($table, $_), grep /$known/, ids($table);
    my $other = $self->atoms($table, { skip => $known });
    my $n = @samples;
    my $stsd;
    if (defined $format) {
        $stsd = pack('NN', 0, 1) . pack('Na4x6n', 16, $format, 1);
    } else {
        # (depends on the type of the handler)
        my ($info) = $self->choose($table, 'stsd');
        my $desc = $info && $$info{SubDirectory} ? Image::ExifTool::GetTagTable($$info{SubDirectory}{TagTable}) : table('QuickTime::OtherSampleDesc');
        $stsd = &{$builder{'QuickTime::ProcessSampleDesc'}}($self, $desc, 0, { });
    }
    my @size = map $$_[1], @samples;
    my @at = map $$_[0], @samples;
    return atom('stsd', $stsd) . atom('stts', pack('N4', 0, 1, $n, 1000)) . atom('stsc', pack('N5', 0, 1, 1, 1, 1)) .
        (Gen::rnd(4) ? atom('stsz', pack('N*', 0, 0, $n, @size)) : atom('stz2', pack('NNNn*', 0, 16, $n, @size))) .
        (Gen::rnd(4) ? atom('stco', pack('N*', 0, $n, @at)) : atom('co64', pack('NN', 0, $n) . join '', map pack('NN', 0, $_), @at)) . $other;
}

# QuickTime file with timed metadata
# Inputs: 0) self, 1) format of the samples: a tag ID in the table QuickTime::Stream
# Returns: data, or undef if this format isn't in a track
sub timed {
    my ($self, $format, $brand) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('MM');
    my $stream = table('QuickTime::Stream');
    my $handler = $format eq 'camm' ? 'camm' : $format eq 'text' ? Gen::pick('text', 'sbtl') : $format eq 'tx3g' ? 'sbtl' :
        $format eq 'data' ? 'data' : 'meta';
    my $et = $$self{et};
    @$et{'TIFF_TYPE', 'HandlerType', 'MetaFormat', 'KeysCount'} = ('', $handler, $format, 0);
    local $$self{level} = 1;
    my $ftyp = atom('ftyp', $brand . pack('N', 512) . $brand . 'isom');
    my ($mdat, @samples) = ('');
    my $n = 3 * (my @defs = defs($stream, $format));
    foreach my $i (1..($n < 6 ? 6 : $n)) {
        my ($val) = $self->content($stream, $format);
        # (text has a 2-byte length word)
        $val = pack 'n/a*', $self->text_sample($format eq 'text' ? $i : (7, 8, 9, 12)[$i % 4]) if $format eq 'text' and $i > 2 or $format eq 'tx3g';
        next unless defined $val and length $val;
        push @samples, [ 8 + length($ftyp) + length($mdat), length $val ];
        $mdat .= $val;
    }
    my $header = sub { my $t = shift; return $self->binary(table("QuickTime::$t"), 0, @_) };
    my $data;
    if (@samples) {
        my $mdhd = pack('N6', 0, 3.7e9, 3.7e9, 1000, 60000, 0);
        my $mdia = atom('mdhd', $mdhd) . atom('hdlr', "\0" x 8 . $handler . "\0" x 12 . "Handler\0") .
            atom('minf', atom('stbl', $self->sample_table($format, @samples)));
        my $trak = atom('tkhd', &$header('TrackHeader', { len => 84 })) . atom('mdia', $mdia);
        $data = $ftyp . atom('mdat', $mdat) . atom('moov', atom('mvhd', &$header('MovieHeader', { len => 100 })) . atom('trak', $trak));
    }
    Image::ExifTool::SetByteOrder($order);
    return $data;
}

# Formats of timed metadata
sub timed_formats { return ids(table('QuickTime::Stream'), qr/^.{4}$/s) }

# QuickTime file
# Inputs: 0) self, 1) kind (user, list, keys, track, meta, sample, other), 2) brand
sub mov {
    my ($self, $kind, $brand) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('MM');
    my $et = $$self{et};
    @$et{'TIFF_TYPE', 'HandlerType', 'KeysCount'} = ('', '', 0);
    local $$self{level} = 1;
    my $header = sub { my $t = shift; return $self->binary(table("QuickTime::$t"), 0, @_) };
    my $mvhd = atom('mvhd', &$header('MovieHeader', { len => 100 }));
    my $data = '';
    if ($kind eq 'user') {
        # (in several atoms because there are many tags)
        my $user = table('QuickTime::UserData');
        my @ids = ids($user, qr/^.{4}$/s);
        $data = atom('moov', $mvhd . atom('udta', $self->atoms($user, { only => \@ids, skip => qr/^meta$/ })));
    } elsif ($kind eq 'list' or $kind eq 'keys') {
        my $meta = atom('meta', $self->meta_atom($kind eq 'list' ? 'mdir' : 'mdta'));
        $data = atom('moov', $mvhd . (Gen::rnd(2) ? $meta : atom('udta', $meta)));
    } elsif ($kind =~ /^(vide|soun|meta|hint|text|tmcd|sbtl|subp|priv|camm|url )$/) {
        # track with a handler of this type
        $$et{HandlerType} = $kind;
        my $minf = table('QuickTime::MediaInfo');
        my $stbl = $self->sample_table();
        # (the data handler; other types would replace the type of the media)
        my $hdlr = atom('hdlr', "\0\0\0\0dhlr" . Gen::pick('alis', 'url ') . "\0" x 12 . "\x0cData Handler");
        my $media = $hdlr . $self->atoms($minf, { skip => qr/^(stbl|hdlr)$/ }) . atom('stbl', $stbl);
        my $keys = $kind eq 'soun' ? 'QuickTime::AudioKeys' : $kind eq 'vide' ? 'QuickTime::VideoKeys' : 'QuickTime::Keys';
        local $$self{keys_table} = $keys;
        my $mdia = atom('mdhd', &$header('MediaHeader', { len => 24 })) .
            atom('hdlr', "\0" x 8 . $kind . "\0" x 12 . "Handler\0") . atom('minf', $media);
        my $trak = atom('tkhd', &$header('TrackHeader', { len => 84 })) .
            $self->atoms(table('QuickTime::Track'), { skip => qr/^(tkhd|mdia|meta|udta)$/ }) .
            atom('mdia', $mdia) . atom('meta', $self->meta_atom('mdta')) .
            atom('udta', $self->atoms(table('QuickTime::UserData'), { max => 30 }));
        $data = atom('moov', $mvhd . atom('trak', $trak));
    } elsif ($kind eq 'item') {
        $data = $self->items($$self{number} % 3);
    } elsif ($kind eq 'movie') {
        $data = atom('moov', $mvhd . $self->atoms(table('QuickTime::Movie'), { skip => qr/^(mvhd|trak|udta|meta)$/ }));
    } else {
        $data = $self->atoms(table('QuickTime::Main'), { skip => qr/^(ftyp|moov|mdat|idat|meta|wide)$/ });
    }
    my $ftyp = atom('ftyp', $brand . pack('N', 512) . $brand . Gen::pick('mp42', 'isom', 'mif1', 'qt  '));
    my $mdat = atom('mdat', Gen::noise(100));
    Image::ExifTool::SetByteOrder($order);
    return Gen::rnd(2) ? $ftyp . $data . $mdat : $ftyp . $mdat . $data;
}

# Items of a HEIF file, with their properties and the metadata of an image
sub items {
    my ($self, $version) = @_;
    my $prop = table('QuickTime::ItemPropCont');
    my @ids = ids($prop, qr/^.{4}$/s);
    my ($ipco, $assoc, $n) = ('', '', 0);
    foreach my $id (@ids) {
        my $a = $self->atoms($prop, { only => [ $id ] });
        next unless length $a;
        for (my $p = 0; $p < length $a; $p += unpack "x${p}N", $a) {
            ++$n;
            # (the last ones belong to the second item)
            $assoc .= pack 'C', $n if $n < 120;
        }
        $ipco .= $a;
    }
    my $half = int(length($assoc) / 2);
    # (IDs have 4 bytes in the other version of each atom, and properties 2 bytes)
    my $id = $version ? 'N' : 'n';
    my $list = sub { return $version ? join('', map { pack 'n', $_ | 0x8000 } unpack 'C*', $_[0]) : $_[0] };
    my $ipma = pack('NN', $version ? 0x01000001 : 0, 2) . pack("${id}C", 1, $half) . &$list(substr($assoc, 0, $half)) .
        pack("${id}C", 2, length($assoc) - $half) . &$list(substr($assoc, $half));
    my @infe = ([ 1, 'hvc1' ], [ 2, 'hvc1' ], [ 3, 'Exif' ], [ 4, 'mime' ], [ 5, 'uri ' ]);
    my $iinf = pack($version ? 'NN' : 'Nn', $version ? 0x01000000 : 0, scalar @infe) . join '', map {
        my $entry = $$_[1] . "\0" . ($$_[1] eq 'mime' ? "application/rdf+xml\0\0" : $$_[1] eq 'uri ' ? "urn:test\0" : '');
        atom('infe', $version == 2 && $$_[1] eq 'mime' ? pack('Nnn', 0, $$_[0], 0) . "XMP\0application/rdf+xml\0\0" :
            pack("N${id}n", $version ? 0x03000000 : 0x02000000, $$_[0], 0) . $entry)
    } @infe;
    my $exif = pack('N', 6) . "Exif\0\0" . $self->small_exif(60);
    my $xmp = $self->xmp(Gen::rnd(3), 5, some(3, xmp_tables()));
    # (items 3 and 4 are stored in the 'idat' atom)
    my $idat = $exif . $xmp;
    my $iloc = pack("NCC$id", $version ? 0x02000000 : 0x01000000, 0x44, 0, 2) . pack("${id}nnnNN", 3, 1, 0, 1, 0, length $exif) .
        pack("${id}nnnNN", 4, 1, 0, 1, length $exif, length $xmp);
    my $iref = pack('N', $version ? 0x01000000 : 0) . join '', map atom($$_[0], pack("${id}n$id", $$_[1], 1, $$_[2])),
        [ 'cdsc', 3, 1 ], [ 'cdsc', 4, 1 ], [ 'thmb', 2, 1 ], [ 'auxl', 2, 1 ], [ 'dimg', 1, 2 ];
    my $meta = table('QuickTime::Meta');
    my @others = grep { !/^(hdlr|ilst|keys|iloc|iinf|pitm|iref|iprp|idat)$/ } ids($meta, qr/^.{4}$/s);
    return atom('meta', "\0\0\0\0" . atom('hdlr', "\0" x 8 . 'pict' . "\0" x 13) . atom('pitm', pack("N$id", $version ? 0x01000000 : 0, 1)) .
        atom('iinf', $iinf) . atom('iref', $iref) . atom('iprp', atom('ipco', $ipco) . atom('ipma', $ipma)) . atom('iloc', $iloc) .
        ($version ? $self->atoms($meta, { only => \@others }) : '') . atom('idat', $idat));
}

#------------------------------------------------------------------------------
# ID3 and other tags in audio files

# Encoded string (encoding byte first)
sub id3_string {
    my ($enc, @s) = @_;
    my @out = map {
        my $s = $_;
        if ($enc == 1 or $enc == 2) {
            $s =~ s/[^\x20-\x7e]//g;
            $s = ($enc == 1 ? "\xff\xfe" : '') . pack($enc == 1 ? 'v*' : 'n*', unpack 'C*', $s);
        } elsif ($enc == 0) { $s =~ s/[\x80-\xff]+/\xe9/g }
        $s;
    } @s;
    return pack('C', $enc) . join $enc == 1 || $enc == 2 ? "\0\0" : "\0", @out;
}

# Contents of a frame
sub id3_frame {
    my ($self, $table, $id, $info) = @_;
    my $enc = Gen::rnd(4);
    my $text = Gen::rnd(8) ? $self->text_for($info, $table) : join "\0", text(), text();
    return id3_string($enc, Gen::pick('', 'Description', 'replaygain_track_gain'), $text) if $id =~ /^TXXX?$/;
    return id3_string($enc, $text) if $id =~ /^T/ or $id =~ /^(IPL|IPLS|GP1|MVI|MVN|GRP1|MVNM|MVIN)$/;
    return id3_string($enc, Gen::pick('', 'Link')) . ($enc == 1 || $enc == 2 ? "\0\0" : "\0") . 'http://example.com/' if $id =~ /^WXXX?$/;
    return "http://example.com/\0rest" if $id =~ /^W/;
    if ($id =~ /^(COMM?|ULT|USLT)$/) {
        my $s = id3_string($enc, Gen::pick('', 'Description'), $text);
        return substr($s, 0, 1) . Gen::pick('eng', 'deu', 'XXX', "\0\0\0") . substr($s, 1);
    }
    if ($id eq 'USER') { my $s = id3_string($enc, $text); return substr($s, 0, 1) . 'fra' . substr($s, 1) }
    return pack('N', Gen::rnd(100000)) . (Gen::rnd(2) ? '' : "\5") if $id =~ /^P?CNT$/;
    if ($id =~ /^A?PIC$/) {
        $enc = 0 if $enc == 1;      # (the pattern for the description doesn't expect a byte order mark)
        my $s = id3_string($enc, 'Picture') . ($enc == 2 ? "\0\0" : "\0");
        my $type = $id eq 'PIC' ? Gen::pick('JPG', 'PNG') : Gen::pick('image/jpeg', 'image/png') . "\0";
        return substr($s, 0, 1) . $type . pack('C', Gen::rnd(22)) . substr($s, 1) . Gen::noise(20);
    }
    return "user\@example.com\0" . pack('CN', Gen::rnd(256), Gen::rnd(1000)) if $id =~ /^POPM?$/;
    return id3_string(0, 'USD9.99', '20230517Seller') if $id eq 'OWNE';
    return pack('CC', Gen::rnd(64), 16) . Gen::noise(Gen::pick(8, 16, 24)) if $id =~ /^RVAD?$/;
    return "Album\0" . join '', map pack('CnC', Gen::rnd(10), Gen::rnd(65536), 16) . "\1\2", 0..Gen::rnd(3) if $id eq 'RVA2';
    if ($id eq 'PRIV') {
        my $priv = table('ID3::Private');
        my ($i, $name, $val);
        foreach (1..5) {
            $name = Gen::pick(ids($priv));
            ($val, $i) = $self->content($priv, $name);
            last if defined $val;
        }
        return "$name\0" . (defined $val ? $val : 'x');
    }
    if ($id eq 'GEOB') {
        my $s = id3_string($enc, 'file.bin', 'Description') . ($enc == 1 || $enc == 2 ? "\0\0" : "\0");
        return substr($s, 0, 1) . "application/octet-stream\0" . substr($s, 1) . Gen::noise(20);
    }
    if ($$info{SubDirectory}) { my $d = $self->subdir($info, $table, 0); return $d if defined $d }
    my (undef, undef, $val) = $self->value($table, $id, $info);
    return $val;
}

sub syncsafe { my $n = shift; return pack 'C4', map { ($n >> $_) & 0x7f } 21, 14, 7, 0 }

# ID3 version 2 header with all frames
sub id3v2 {
    my ($self, $ver) = @_;
    my $table = table("ID3::v2_$ver");
    my $data = '';
    my $len = $ver == 2 ? 3 : 4;
    foreach my $id (ids($table, qr/^\w{$len}$/), $ver == 4 ? 'ZZZZ' : ()) {
        my ($info) = $id eq 'ZZZZ' ? ({ Name => 'Test' }) : $self->choose($table, $id);
        next unless $info;
        ++$$self{used}{$info};
        foreach (0..($id =~ /^(TXX|WXX|COM|PRI|POP)/ ? 3 : 0)) {
            my $val = $self->id3_frame($table, $id, $info);
            if ($ver == 2) {
                $data .= $id . substr(pack('N', length $val), 1) . $val;
                next;
            }
            my $flags = 0;
            if (!Gen::rnd(12)) {
                # grouping identity, data length, unsynchronisation
                if ($ver == 3) { ($flags, $val) = (0x20, "\1$val") }
                else {
                    ($flags, $val) = (0x40 | 1, "\1" . syncsafe(length $val) . $val);
                    if (Gen::rnd(2)) { $flags |= 2; $val =~ s/\xff/\xff\0/g }
                }
            }
            $data .= $id . ($ver == 4 && Gen::rnd(10) ? syncsafe(length $val) : pack('N', length $val)) . pack('n', $flags) . $val;
        }
    }
    $data .= "\0" x 20;
    my $flags = 0;
    if ($ver < 4 and !Gen::rnd(3)) { $flags = 0x80; $data =~ s/\xff/\xff\0/g }
    return "ID3" . pack('CCC', $ver, 0, $flags) . syncsafe(length $data) . $data;
}

# MP3 file
sub mp3 {
    my ($self, $ver) = @_;
    local $$self{level} = 1;
    Image::ExifTool::SetByteOrder('MM');
    my $audio = "\xff\xfb\x90\x64" . "\0" x 32 . 'Xing' . pack('NNN', 15, 100, 40000) . "\0" x 100 . pack('N', 50) . 'LAME3.99r' . Gen::noise(27) . "\0" x 200;
    my $v1 = 'TAG' . $self->binary(table('ID3::v1'), 0, { len => 128, start => 3 });
    $v1 = substr($v1 . "\0" x 128, 0, 127) . pack('C', Gen::rnd(200));
    my $enh = 'TAG+' . substr($self->binary(table('ID3::v1_Enh'), 0, { len => 227 }) . "\0" x 227, 0, 223);
    my $lyrics = '';
    foreach my $id (ids(table('ID3::Lyrics3'), qr/^.{3}$/)) {
        my ($info) = $self->choose(table('ID3::Lyrics3'), $id) or next;
        ++$$self{used}{$info};
        my $s = text();
        $lyrics .= $id . sprintf('%.5d', length $s) . $s;
    }
    $lyrics = "LYRICSBEGIN$lyrics";
    $lyrics .= sprintf('%.6d', length $lyrics) . 'LYRICS200';
    return $self->id3v2($ver) . $audio . (Gen::rnd(3) ? $lyrics : '') . (Gen::rnd(2) ? $enh : '') . $v1;
}

# Comments of Ogg and FLAC files
sub vorbis_comments {
    my $self = shift;
    my $table = table('Vorbis::Comments');
    my @list;
    foreach my $id (ids($table)) {
        next if $id eq 'vendor';
        my ($info) = $self->choose($table, $id) or next;
        ++$$self{used}{$info};
        next if $id =~ /PICTURE/;
        my $name = Gen::rnd(3) ? $id : lc $id;
        push @list, "$name=" . $self->text_for($info, $table) foreach 0..($$info{List} ? 1 : 0);
    }
    push @list, 'Unknown Tag=value', 'novalue';
    return pack('V/a*', 'Test vendor') . pack('V', scalar @list) . join '', map pack('V/a*', $_), @list;
}

# FLAC file
sub flac {
    my $self = shift;
    local $$self{level} = 1;
    Image::ExifTool::SetByteOrder('MM');
    my $picture = pack('N', 3) . pack('N/a*', 'image/jpeg') . pack('N/a*', "Gr\xc3\xbc\xc3\x9fe") . pack('N5', 10, 20, 24, 0, 10) . Gen::noise(10);
    my @blocks = ([ 0, Gen::noise(34) ], [ 4, $self->vorbis_comments() ], [ 6, $picture ], [ 2, 'riff' . Gen::noise(10) ], [ 1, "\0" x 10 ]);
    my $data = 'fLaC';
    foreach my $i (0..$#blocks) {
        my ($type, $val) = @{$blocks[$i]};
        $data .= pack('N', (($type | ($i == $#blocks ? 0x80 : 0)) << 24) | length $val) . $val;
    }
    ++$$self{used}{$_} foreach map defs(table('FLAC::Main'), $_), 0, 4, 6;
    return $data . "\xff\xf8" . "\0" x 20;
}

# APE tags after audio data
sub ape {
    my $self = shift;
    my $table = table('APE::Main');
    my ($data, $n) = ('', 0);
    foreach my $id (ids($table), 'Unknown Item') {
        my ($info) = $self->choose($table, $id);
        ++$$self{used}{$info} if $info;
        my $bin = $id =~ /Cover/;
        my $val = $bin ? "file.jpg\0" . Gen::noise(20) : $info ? $self->text_for($info, $table) : text();
        $data .= pack('VV', length $val, $bin ? 2 : 0) . "$id\0$val";
        ++$n;
    }
    my $frame = sub { return 'APETAGEX' . pack('V4', 2000, 32 + length $data, $n, $_[0]) . "\0" x 8 };
    my $header = 'MAC ' . pack('v', 3990) . pack('v', 0) . pack('V8', 52, 24, 44, 0, 1000, 0, 0, 0) . "\0" x 12 . Gen::noise(24);
    return $header . "\0" x 100 . &$frame(0xa0000000) . $data . &$frame(0x80000000);
}

#------------------------------------------------------------------------------
# Matroska

# Number with variable length
sub vint {
    my $n = shift;
    return pack 'C', 0x80 | $n if $n < 0x7f;
    return pack 'n', 0x4000 | $n if $n < 0x3fff;
    return substr pack('N', 0x200000 | $n), 1 if $n < 0x1fffff;
    return pack 'N', 0x10000000 | $n;
}

# ID of an element: number without the bits that give the length
sub ebml_id {
    my $n = shift;
    foreach ([ 0x7f, 0x80, 1 ], [ 0x3fff, 0x4000, 2 ], [ 0x1fffff, 0x200000, 3 ], [ 0xfffffff, 0x10000000, 4 ]) {
        return substr pack('N', $n | $$_[1]), 4 - $$_[2] if $n < $$_[0];
    }
    return '';
}

# Value of an element
sub ebml_value {
    my ($self, $table, $id, $info) = @_;
    my $fmt = $$info{Format} || '';
    return $self->text_for($info, $table) . (Gen::rnd(4) ? '' : "\0") if $fmt eq 'string' or $fmt eq 'utf8';
    return Gen::rnd(2) ? pack('N', 0x3fc00000 + Gen::rnd(100000)) : pack('NN', 0x40590000 + Gen::rnd(1000), 0) if $fmt eq 'float';
    return pack('NN', Gen::rnd(200000000), Gen::rnd(2**31)) if $fmt eq 'date';
    if ($fmt) {
        my @keys = ref $$info{PrintConv} eq 'HASH' ? grep /^\d+$/, Gen::sort_ids(keys %{$$info{PrintConv}}) : ();
        my $n = @keys && Gen::rnd(6) ? Gen::pick(@keys) : Gen::pick(0, 1, 2, 200, 1000, 1000000, 48000);
        return $n < 256 ? pack('C', $n) : $n < 65536 ? pack('n', $n) : pack('N', $n);
    }
    return Gen::noise(Gen::pick(1, 4, 16, 20));
}

# Matroska file. Elements are nested as the table lists them: each directory gets the
# elements that follow it in the table up to the next one on the same level.
sub mkv {
    my $self = shift;
    my $table = table('Matroska::Main');
    Image::ExifTool::SetByteOrder('MM');
    my $element = sub { return ebml_id($_[0]) . vint(length $_[1]) . $_[1] };
    my %id;
    foreach (Gen::tags($table)) { $id{$$_[2]{Name}} = $$_[0] if ref $$_[2] and $$_[0] =~ /^\d+$/ }
    my $leaf = sub {
        my @out;
        foreach my $name (@_) {
            my $n = $id{$name};
            next unless defined $n;
            my ($info) = $self->choose($table, $n) or next;
            ++$$self{used}{$info};
            push @out, &$element($n, $self->ebml_value($table, $n, $info));
        }
        return join '', @out;
    };
    # (names in the order of the table, split at the directories)
    my (@dirs, %in);
    my $dir = '';
    foreach my $id (sort { $a <=> $b } ids($table, qr/^\d+$/)) {
        my ($info) = defs($table, $id);
        push @dirs, $$info{Name} if $$info{SubDirectory} and not $$info{NotEBML};
    }
    my %is_dir = map { $_ => 1 } @dirs;
    my @leaves = grep { not $is_dir{$_} and not /^(TrackNumber|TrackUID|TagTrackUID|TagName|TagString|TagLanguage|TagDefault|TagBinary)$/ }
        map { my ($i) = defs($table, $_); $$i{Name} } sort { $a <=> $b } ids($table, qr/^\d+$/);
    my $simple = sub {
        my ($name, $val, $more) = @_;
        return &$element($id{SimpleTag}, &$element($id{TagName}, $name) . &$element($id{TagString}, $val) . ($more || ''));
    };
    my $std = table('Matroska::StdTag');
    my $tags = '';
    foreach my $name (ids($std)) {
        my ($info) = $self->choose($std, $name) or next;
        ++$$self{used}{$info};
        $tags .= &$simple($name, $self->text_for($info, $std), Gen::rnd(8) ? '' : &$simple('SORT_WITH', 'nested'));
    }
    $tags .= &$simple('UNKNOWN_NAME', 'value');
    my $header = $id{EBMLHeader} ? &$element($id{EBMLHeader}, &$leaf(grep /^(EBML|DocType)/, @leaves)) : '';
    $header = "\x1a\x45\xdf\xa3" . vint(12) . "\x42\x86\x81\1\x42\x82\x85webm\0" unless length $header > 5;
    my $seek = '';
    my @parts;
    my $n = 0;
    my $track = sub {
        my $type = shift;
        return &$element($id{TrackEntry}, &$element($id{TrackNumber}, pack 'C', ++$n) . &$element($id{TrackUID}, pack 'N', 1000 + $n) .
            &$element($id{TrackType}, pack 'C', $type) . join '', map {
                $is_dir{$_} ? &$element($id{$_}, &$leaf(@leaves[map Gen::rnd(scalar @leaves), 1..12])) : &$leaf($_)
            } grep { defined $id{$_} } qw(Video Audio ContentEncodings), grep /^(Track|Codec|Min|Max|Default|Language)/ && $_ ne 'TrackType', @leaves);
    };
    push @parts, &$element($id{Info}, &$leaf(grep /^(Seg|Prev|Next|Chapter|Time|Duration|Date|Title|Mux|Writ)/, @leaves)) if $id{Info};
    push @parts, &$element($id{Tracks}, join '', map &$track($_), 1, 2, 17) if $id{Tracks} and $id{TrackEntry};
    foreach my $name (grep !/^(EBMLHeader|SegmentHeader|Info|Tracks|TrackEntry|Cluster|Tags|Tag|SimpleTag|SeekHead)$/, @dirs) {
        push @parts, &$element($id{$name}, &$leaf(@leaves[map Gen::rnd(scalar @leaves), 1..25]));
    }
    push @parts, &$element($id{Tags}, &$element($id{Tag}, $tags)) if $id{Tags} and $id{Tag};
    push @parts, &$element($id{Cluster}, &$leaf('TimeCode', 'SimpleBlock')) if $id{Cluster};
    return $header . &$element($id{SegmentHeader}, join '', @parts);
}

#------------------------------------------------------------------------------
# DICOM

# Value for a value representation
sub dicom_value {
    my ($self, $vr) = @_;
    my $num = sub { my ($n, $v, $b) = @_; return join '', map { Image::ExifTool::GetByteOrder() eq 'II' ? pack($v, Gen::rnd(65536)) : pack($b, Gen::rnd(65536)) } 1..$n };
    my $v = $vr eq 'DA' ? Gen::pick('20230517', '19991231') : $vr eq 'TM' ? Gen::pick('123456', '123456.789', '12') :
        $vr eq 'DT' ? Gen::pick('20230517123456', '20230517123456.123+0200') : $vr eq 'US' ? &$num(1 + Gen::rnd(3), 'v', 'n') :
        $vr eq 'SS' ? &$num(1, 'v', 'n') : $vr eq 'UL' || $vr eq 'SL' ? &$num(1 + Gen::rnd(2), 'V', 'N') : $vr eq 'AT' ? &$num(2, 'v', 'n') :
        $vr eq 'FL' ? &$num(1, 'f<', 'f>') : $vr eq 'FD' ? &$num(1, 'd<', 'd>') : $vr eq 'IS' ? Gen::pick('12', ' -5', '1\\2\\3') :
        $vr eq 'DS' ? Gen::pick('1.5', '-2e3', '0.5\\0.25') : $vr eq 'UI' ? Gen::pick('1.2.840.10008.1.2.1', '1.2.840.10008.5.1.4.1.1.2', '1.2.3.4') :
        $vr =~ /^(OB|OW|OF|UN)$/ ? Gen::noise(2 * (1 + Gen::rnd(10))) : $vr eq 'AS' ? '042Y' : $vr eq 'CS' ? Gen::pick('ORIGINAL', 'CT', ' YES') : text();
    $v = substr $v, 0, 1000;
    $v .= $vr =~ /^(UI|OB|UN)$/ ? "\0" : ' ' if length($v) & 1;
    return $v;
}

# DICOM file with a part of the data elements
# Inputs: 0) self, 1) transfer syntax, 2) number of the part, 3) number of parts
sub dicom {
    my ($self, $syntax, $part, $parts) = @_;
    my $table = table('DICOM::Main');
    my @ids = ids($table);
    my $data = '';
    my $element = sub {
        my ($id, $vr, $val, $implicit) = @_;
        my ($g, $e) = map hex, split /,/, $id;
        my ($s, $l) = Image::ExifTool::GetByteOrder() eq 'II' ? ('v', 'V') : ('n', 'N');
        return pack("$s$s$l", $g, $e, length $val) . $val if $implicit or $g == 0xfffe;
        return pack("$s$s", $g, $e) . $vr . "\0\0" . pack($l, length $val) . $val if $vr =~ /^(OB|OW|OF|SQ|UT|UN)$/;
        return pack("$s$s", $g, $e) . $vr . pack($s, length $val) . $val;
    };
    Image::ExifTool::SetByteOrder('II');
    my $meta = &$element('0002,0001', 'OB', "\0\1") . &$element('0002,0002', 'UI', "1.2.840.10008.5.1.4.1.1.2\0") .
        &$element('0002,0010', 'UI', length($syntax) & 1 ? "$syntax\0" : $syntax) . &$element('0002,0012', 'UI', "1.2.3\0");
    $meta = &$element('0002,0000', 'UL', pack 'V', length $meta) . $meta;
    my $implicit = $syntax eq '1.2.840.10008.1.2';
    Image::ExifTool::SetByteOrder('MM') if $syntax eq '1.2.840.10008.1.2.2';
    for (my $i = $part; $i < @ids; $i += $parts) {
        my $id = $ids[$i];
        next if $id =~ /^(0002|FFFE)/;
        my ($info) = $self->choose($table, $id) or next;
        ++$$self{used}{$info};
        $id =~ s/x/sprintf '%X', 2 * Gen::rnd(8)/ge;     # (wildcards)
        my $vr = $$info{VR} || 'LO';
        $vr = 'LO' unless $vr =~ /^[A-Z]{2}$/;
        if ($vr eq 'SQ') {
            # a sequence with an item
            my $item = &$element('0008,0050', 'SH', 'ITEM', $implicit);
            $data .= &$element($id, 'SQ', '', $implicit) . &$element('FFFE,E000', '', '') . $item . &$element('FFFE,E00D', '', '');
            next;
        }
        $data .= &$element($id, $vr, $self->dicom_value($vr), $implicit);
    }
    Image::ExifTool::SetByteOrder('II');
    return "\0" x 128 . 'DICM' . $meta . $data;
}

#------------------------------------------------------------------------------
# PNG

sub png_chunk { return pack('N', length $_[1]) . $_[0] . $_[1] . pack('N', crc32($_[0] . $_[1])) }

sub crc32 {
    require Compress::Zlib;
    return Compress::Zlib::crc32(shift);
}

# PNG file with all chunks and text entries
sub png {
    my $self = shift;
    require Compress::Zlib;
    local $$self{level} = 1;
    Image::ExifTool::SetByteOrder('MM');
    my $main = table('PNG::Main');
    my $text = table('PNG::TextualData');
    my $data = '';
    foreach my $id (ids($text)) {
        next if $id =~ /^(Raw profile|XML:com)/;
        my ($info) = $self->choose($text, $id) or next;
        next if $$info{SubDirectory};
        ++$$self{used}{$info};
        my $s = $self->text_for($info, $text);
        my $kind = Gen::rnd(4);
        (my $latin = $s) =~ s/[\x80-\xff]+/\xe9/g;
        $data .= $kind == 0 ? png_chunk('zTXt', "$id\0\0" . Compress::Zlib::compress($latin)) :
            $kind == 1 ? png_chunk('iTXt', "$id\0\0\0" . Gen::pick('', 'de', 'x-default') . "\0Titel\0$s") :
            $kind == 2 ? png_chunk('iTXt', "$id\0\1\0fr\0\0" . Compress::Zlib::compress($s)) : png_chunk('tEXt', "$id\0$latin");
    }
    my $xmp = $self->xmp(Gen::rnd(3), 10, some(4, xmp_tables()));
    $data .= png_chunk('iTXt', "XML:com.adobe.xmp\0\0\0\0\0$xmp");
    $data .= png_chunk('tEXt', "Unknown Keyword\0value");
    # profiles of ImageMagick in hexadecimal
    my $iptc = &{$builder{'IPTC::ProcessIPTC'}}($self, table('IPTC::Main'), 0, { });
    my $hex = join "\n", '', 'iptc', sprintf('%8d', length $iptc), (unpack '(A72)*', unpack 'H*', $iptc), '';
    $data .= png_chunk('zTXt', "Raw profile type iptc\0\0" . Compress::Zlib::compress($hex));
    foreach my $id (ids($main, qr/^\w{4}$/)) {
        next if $id =~ /^(IHDR|IDAT|IEND|tEXt|zTXt|iTXt|iCCP|eXIf|zxIf|caBX|JDAT|JDAA|JHDR|fdAT)$/;
        my ($val) = $self->content($main, $id);
        $data .= png_chunk($id, $val) if defined $val;
    }
    my $icc = &{$builder{'ICC_Profile::ProcessICC_Profile'}}($self, table('ICC_Profile::Main'), 0, { });
    $data = png_chunk('iCCP', "Profile name\0\0" . Compress::Zlib::compress($icc)) . $data;
    $data .= png_chunk('eXIf', $self->small_exif(40));
    my $ihdr = pack('NNC5', 10, 20, 8, Gen::pick(0, 2, 3, 4, 6), 0, 0, Gen::rnd(2));
    return "\x89PNG\r\n\x1a\n" . png_chunk('IHDR', $ihdr) . $data . png_chunk('IDAT', Compress::Zlib::compress("\0" x 100)) . png_chunk('IEND', '');
}

#------------------------------------------------------------------------------
# others

$builder{'Qualcomm::ProcessQualcomm'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my @ids = ids($table);
    # (a part of the tags, since a segment has a limited size)
    my $n = @ids > 200 ? 8 : 1;
    my $part = Gen::rnd($n);
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder('II');
    my $data = '';
    my @fmt = qw(int8u int8s int16u int16s int32u int32s float double);
    foreach my $i (grep $_ % $n == $part, 0..$#ids) {
        my $id = $ids[$i];
        my ($info) = $self->choose($table, $id) or next;
        ++$$self{used}{$info};
        my $f = Gen::pick(0, 2, 4, 5, 6, 7, 1, 3, 8);
        my $val = $f == 8 ? Gen::noise(6) : join '', map {
            my $d = quiet(sub { Image::ExifTool::WriteValue(Gen::pick(0, 1, 2, 5, 100), $fmt[$f]) });
            defined $d ? $d : '';
        } 0..(Gen::rnd(5) ? 0 : 3);
        $data .= pack('vC', length $val, length $id) . $id . pack('Cvv', $f, 1, 1) . $val;
        last if length $data > 60000;
    }
    Image::ExifTool::SetByteOrder($order);
    return $data;
};

#------------------------------------------------------------------------------
# TIFF and JPEG files with these formats

# TIFF file with GeoTiff keys and other metadata
sub geotiff_file {
    my $self = shift;
    my $exif = table('Exif::Main');
    my %keys = $self->geotiff();
    my $iptc = &{$builder{'IPTC::ProcessIPTC'}}($self, table('IPTC::Main'), 0, { });
    my $res = &{$builder{'Photoshop::ProcessPhotoshop'}}($self, table('Photoshop::Main'), 0, { });
    my $icc = &{$builder{'ICC_Profile::ProcessICC_Profile'}}($self, table('ICC_Profile::Main'), 0, { });
    my $xmp = $self->xmp(Gen::rnd(3), 8, some(3, xmp_tables()));
    $iptc .= "\0" while length($iptc) & 3;
    my %fixed = (%keys, 0x100 => [ 'int16u', 1, Image::ExifTool::Set16u(10) ], 0x101 => [ 'int16u', 1, Image::ExifTool::Set16u(20) ]);
    $fixed{0x83bb} = Gen::rnd(2) ? [ 'undef', length $iptc, $iptc ] : [ 'int32u', length($iptc) / 4, $iptc ] if Gen::rnd(3);
    $fixed{0x8649} = [ 'undef', length $res, $res ] if Gen::rnd(3);
    $fixed{0x8773} = [ 'undef', length $icc, $icc ] if Gen::rnd(3);
    $fixed{0x2bc} = [ 'int8u', length $xmp, $xmp ] if Gen::rnd(3);
    return $self->tiff(sub { $self->ifd($exif, $_[0], name => 'IFD0', fixed => \%fixed, want => sub { 0 } ) });
}

# Segments of a JPEG file for all definitions in the table
# Inputs: 0) self, 1) optional pattern for the names
# Returns: list of [ marker, data ]
sub segments {
    my ($self, $pattern) = @_;
    my $table = table('JPEG::Main');
    my @out;
    foreach my $id (ids($table, qr/^(APP\d+|COM|SOF|DQT|DAC)$/)) {
        my $marker = $id =~ /^APP(\d+)/ ? 0xe0 + $1 : $id eq 'COM' ? 0xfe : next;
        foreach my $info (defs($table, $id)) {
            next if $pattern and $$info{Name} !~ $pattern;
            # (these have files of their own)
            next if $$info{Name} =~ /^(EXIF|XMP|ExtendedXMP)$/ and not $pattern;
            my @key = $self->key($table, $id, $info, 'undef', 1, "\0" x 16) or next;
            my $head = defined $key[2] ? $key[2] : '';
            local $$self{level} = 1;
            local $$self{et}{DIR_NAME} = $id;
            my $data = $$info{SubDirectory} ? $self->subdir($info, $table, length $head) : text();
            next unless defined $data;
            ++$$self{used}{$info};
            $data = $head . $data;
            next if length $data > 65000;
            push @out, [ $marker, $data ];
        }
    }
    return @out;
}

# XMP in a JPEG file, with a part that is too long for one segment
sub xmp_jpeg {
    my $self = shift;
    my $long = $self->xmp(0, 30, some(20, xmp_tables()));
    $long =~ s/^<\?xpacket.*?\?>\n//;
    $long =~ s/<\?xpacket end.*//s;
    require Digest::MD5;
    my $md5 = uc unpack 'H*', Digest::MD5::md5($long);
    my $main = $self->xmp(Gen::rnd(3), 10, some(4, xmp_tables()));
    my $note = "<rdf:Description rdf:about=\"\" xmlns:xmpNote=\"http://ns.adobe.com/xmp/note/\" xmpNote:HasExtendedXMP=\"$md5\"/>\n";
    $main =~ s/(<\/rdf:RDF>)/$note$1/;
    my @seg = ([ 0xe1, "http://ns.adobe.com/xap/1.0/\0$main" ]);
    for (my $pos = 0; $pos < length $long; $pos += 20000) {
        push @seg, [ 0xe1, "http://ns.adobe.com/xmp/extension/\0$md5" . pack('NN', length $long, $pos) . substr($long, $pos, 20000) ];
    }
    return Build::jpeg(@seg);
}

# IPTC in a JPEG file
sub iptc_jpeg {
    my $self = shift;
    my $iptc = &{$builder{'IPTC::ProcessIPTC'}}($self, table('IPTC::Main'), 0, { });
    my $data = '8BIM' . pack('n', 0x404) . "\0\0" . pack('N/a*', $iptc) . (length($iptc) & 1 ? "\0" : '');
    require Digest::MD5;
    $data .= '8BIM' . pack('n', 0x425) . "\0\0" . pack('N/a*', Digest::MD5::md5($iptc)) if Gen::rnd(2);
    return Build::jpeg([ 0xed, "Photoshop 3.0\0$data" ]);
}

# ICC profile in a JPEG file, in two segments
sub icc_jpeg {
    my $self = shift;
    my $icc = &{$builder{'ICC_Profile::ProcessICC_Profile'}}($self, table('ICC_Profile::Main'), 0, { });
    my $half = int(length($icc) / 2);
    return Build::jpeg([ 0xe2, "ICC_PROFILE\0\1\2" . substr($icc, 0, $half) ], [ 0xe2, "ICC_PROFILE\0\2\2" . substr($icc, $half) ]);
}

#------------------------------------------------------------------------------
# Ricoh

# Records of the same length
$builder{'Ricoh::ProcessRicohRDT'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    Image::ExifTool::SetByteOrder(Gen::pick('II', 'MM'));
    my $n = 1 + Gen::rnd(4);
    my $len = table_name($table) =~ /RDTG/ ? 8 : 0;
    my @rec = map { $self->binary($table, 0, $len ? { len => $len } : { }) } 1..$n;
    $len ||= length $rec[0];
    my $data = Image::ExifTool::Set32u($n) . Image::ExifTool::Set16u(0) . Image::ExifTool::Set16u($len) .
        (Image::ExifTool::GetByteOrder() eq 'II' ? "\x23\x01" : "\x01\x23") . "\0" x 6;
    $data .= substr($_ . "\0" x $len, 0, $len) foreach @rec;
    Image::ExifTool::SetByteOrder($order);
    return $data;
};

# Names of tags, their values as text, and numbers of menu items
$builder{'Ricoh::ProcessRicohRMETA'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $order = Image::ExifTool::GetByteOrder();
    my $own = Gen::pick('II', 'MM');
    Image::ExifTool::SetByteOrder($own);
    my @ids = (grep(!/^_/, ids($table)), 'My tag', 'other');
    my (@vals, @nums);
    foreach my $id (@ids) {
        my ($info) = $self->choose($table, $id);
        ++$$self{used}{$info} if $info;
        push @vals, Gen::rnd(4) ? Gen::pick('Yes', 'No', 'Blue', '12', 'A value') : '';
        push @nums, Gen::pick(0, 1, 2, 5, 0xffff);
    }
    my $section = sub { my ($type, $dat) = @_; return Image::ExifTool::Set16u($type) . Image::ExifTool::Set16u(2 + length $dat) . $dat };
    my $data = $own . Image::ExifTool::Set16u(1) . Image::ExifTool::Set16u(0) . Image::ExifTool::Set16u(0) . Image::ExifTool::Set16u(12) . "\0\0" .
        Image::ExifTool::Set16u(scalar @ids) . "\0" x 8 .
        &$section(1, join('', map "$_\0", @ids)) . &$section(Gen::pick(2, 18), join('', map "$_\0", @vals)) .
        &$section(3, join('', map Image::ExifTool::Set16u($_), @nums)) . "\0" x 4;
    Image::ExifTool::SetByteOrder($order);
    return $data;
};

#------------------------------------------------------------------------------
# GM Marlin

# Values with a format
$builder{'GM::Process_mrlv'} = sub {
    my ($self, $table) = @_;
    my %len = (strs => 64, lang => 64, strl => 256, time => 32, date => 32, tmzn => 32, tstm => 8, focc => 4, "kvp\0" => 320);
    my $data = '';
    foreach my $id (ids($table, qr/^.{4}$/s)) {
        my ($info) = $self->choose($table, $id) or next;
        ++$$self{used}{$info};
        my $name = $$info{Name};
        my $fmt = $name =~ /Time/ ? Gen::pick('time', 'tstm') : $name =~ /Date/ ? 'date' : Gen::pick('strs', 'lang', 'strl', "kvp\0", 'focc', 'tmzn');
        $data .= $id . $fmt . substr($self->text_for($info, $table) . "\0" x $len{$fmt}, 0, $len{$fmt});
    }
    return $data;
};

# Descriptions of channels
$builder{'GM::Process_mrld'} = sub {
    my ($self, $table) = @_;
    my $data = '';
    my @units = ('', '%', 'm/s', 'km/h', 'mph', 'deg', "\xc2\xb0C", 'V', 'rpm', 'kPa', 'G', 'ft', 'Nm', 'L');
    foreach my $n (1..6) {
        my $text = sub { return pack 'a64', shift };
        $data .= pack('NNN', $n, Gen::rnd(4), Gen::rnd(4)) . &$text(Gen::pick(@units)) . pack('NNNNN', Gen::rnd(8), 0, 100000, Gen::rnd(100), 100 + Gen::rnd(100)) .
            join('', map pack('d>', $_), 0, 100, Gen::pick(1, 0.5, 0.01), Gen::pick(0, -40)) . &$text("Channel $n") . &$text("Description of $n");
    }
    return $data;
};

1;
