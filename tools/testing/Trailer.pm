# SPDX-License-Identifier: GPL-3.0-or-later
#
# What phones and programs append to images, for synth.pl, and formats that are used there.

package Build;

use strict;
use warnings;
use Gen;
use Build;
use Media;
use Formats;
use Raw;
use IO::Compress::Gzip ();
use MIME::Base64 ();

our %builder;

*Set32u = \&Image::ExifTool::Set32u;

#------------------------------------------------------------------------------
# JSON

sub json_string {
    my $s = shift;
    $s =~ s/([\\"])/\\$1/g;
    $s =~ s/([\0-\x1f])/sprintf('\\u%.4x', ord $1)/ge;
    return "\"$s\"";
}

# Object with all tags of a table. (Sub-directories are strings with JSON in them.)
$builder{'JSON::ProcessJSON'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my @items;
    foreach my $id (ids($table, qr/^[A-Za-z][\w.]*$/)) {
        my ($info) = $self->choose($table, $id) or next;
        my $val;
        if ($$info{SubDirectory}) {
            ($val) = $self->content($table, $id);
            next unless defined $val;
            $val = json_string($val);
        } else {
            my @v = grep { defined and not ref and /^[\x20-\x7e]*$/ } Gen::raw_values({ Format => 'string', %$info }, $table, 0);
            my $v = @v && ($$info{PrintConv} || $$info{ValueConv} || Gen::rnd(2)) ? Gen::pick(@v) : Gen::pick(0, 1, -5, 90, 0.25, 'text', 'a "b" \\c', '');
            $val = $v =~ /^-?(0|[1-9]\d*)(\.\d+)?$/ && Gen::rnd(4) ? $v : json_string($v);
            $val = Gen::pick('true', 'false', 'null', "[$val,$val]", "{\"a\":$val,\"b2\":[1,{\"c\":\"d\"}]}", $val) unless Gen::rnd(6);
            ++$$self{used}{$info};
        }
        push @items, "\"$id\":$val";
    }
    return '{' . join(Gen::pick(',', ', ', ",\n  "), @items) . '}';
};

#------------------------------------------------------------------------------
# Samsung

$builder{'Samsung::ProcessSamsungMeta'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my ($data, $n) = ('', 0);
    foreach my $id (ids($table, qr/^[A-Za-z]\w*$/)) {
        # (values with another length aren't numbers)
        my $val = Gen::rnd(25) ? pack('V', Gen::pick(0, 1, 2, 90, 270, 4000, 4294967295)) : "\1\2\3";
        $data .= pack('CC/a*v/a*', 0, $id, $val);
        ++$n;
        ++$$self{used}{$_} foreach defs($table, $id);
    }
    return 'DOFS' . pack('VVVv', 3, 0, 18 + length $data, $n) . $data;
};

# Blocks with a type and a name, and a directory after them
$builder{'Samsung::ProcessSamsung'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $et = $$self{et};
    return with_order('II', sub {
        my ($data, $dir, $n) = ('', '', 0);
        my @blocks;
        foreach my $id (sort(ids($table, qr/^0x[0-9a-f]{4}$/))) {
            my @infos = defs($table, $id);
            # (some definitions depend on the name)
            my @names = map { my $f = condition_facts($_, $table); grep { defined and length } @{$$f{SamsungTagName} || []}, @{$$f{DepthMapName} || []} } @infos;
            my %seen;
            foreach my $name (grep { not $seen{$_}++ } @names, 'Image_Data') {
                local @$et{qw(SamsungTagName DepthMapName)} = ($name, $name);
                my ($val) = $self->content($table, $id);
                next unless defined $val;
                push @blocks, [ hex $id, pack('vvV', 0, hex $id, length $name) . $name . $val ];
            }
            ++$$self{used}{$_} foreach defs($table, "$id-name");
        }
        push @blocks, [ 0x0fff, pack('vvV', 0, 0x0fff, 4) . 'Newx' . '1234' ];
        my $total = 0;
        $total += length $$_[1] foreach @blocks;
        foreach (@blocks) {
            my ($type, $block) = @$_;
            # (offsets are counted backwards from the directory)
            $dir .= pack('vvVV', 0, $type, $total - length $data, length $block);
            $data .= $block;
            ++$n;
        }
        $dir = 'SEFH' . pack('VV', 101, $n) . $dir;
        return $data . $dir . pack('V', length $dir) . 'SEFT';
    });
};

# Trailer of an image. The older form has another block after it.
sub samsung_trailer {
    my ($self, $start) = @_;
    my $data = &{$builder{'Samsung::ProcessSamsung'}}($self, table('Samsung::Trailer'), 0, { });
    return $data if Gen::rnd(3);
    return $data . 'QDIO' . pack('VVVV', 101, 1, $start, $start + 100) . pack('V', 20) . 'QDIOBS';
}

#------------------------------------------------------------------------------
# trailers of programs

# AXS File Concatenation Protocol
# Inputs: 0) self, 1) position in the file
sub afcp_trailer {
    my ($self, $start) = @_;
    my $table = table('AFCP::Main');
    my $order = Gen::pick('II', 'MM');
    return with_order($order, sub {
        my $head = $order eq 'MM' ? 'AXS!' : 'AXS*';
        my @ids = ids($table, qr/^.{4}$/s);
        my ($dir, $data) = ('', '');
        my $at = $start + 12 + 12 * @ids;
        # (sometimes the file has been changed, so that the offsets are wrong)
        my $shift = Gen::rnd(4) ? 0 : 6;
        foreach my $id (@ids) {
            my ($val) = $id =~ /^(Nail|PrVw)$/ ? Gen::noise(18) . image() : $self->content($table, $id);
            $val = '' unless defined $val;
            ++$$self{used}{$_} foreach defs($table, $id);
            $dir .= $id . Set32u(length $val) . Set32u($at + length($data) - $shift);
            $data .= $val;
        }
        return $head . "\1\0" . Image::ExifTool::Set16u(scalar @ids) . "\0\0\0\0" . $dir . $data . $head . Set32u($start - $shift) . "\0\0\0\0";
    });
}

sub fotostation_trailer {
    my $self = shift;
    my $table = table('FotoStation::Main');
    return with_order('MM', sub {
        my $data = '';
        foreach my $id (ids($table, qr/^\d+$/)) {
            my ($val) = $id == 3 || $id == 4 ? image() : $self->content($table, $id);
            next unless defined $val;
            ++$$self{used}{$_} foreach defs($table, $id);
            $data .= $val . pack('nNN', $id, 10 + length $val, 0xa1b2c3d4);
        }
        return $data;
    });
}

sub photo_mechanic_trailer {
    my $self = shift;
    my $table = table('PhotoMechanic::SoftEdit');
    my $data = '';
    with_order('MM', sub {
        foreach my $id (ids($table, qr/^\d+$/)) {
            my ($val) = $self->content($table, $id);
            $data .= pack('CCCn/a*', 0x1c, 2, $id, substr $val, 0, 4) if defined $val;
        }
    });
    ++$$self{used}{$_} foreach defs(table('PhotoMechanic::Main'), 2);
    return $data . pack('N', length $data) . 'cbipcbbl';
}

sub nikon_app_trailer {
    my $self = shift;
    my $data = substr("NIKON APP\0" . "\0" x 64, 0, 64);
    my $xmp = $self->xmp(Gen::rnd(3), 12, some(3, xmp_tables()));
    $data .= pack('NN', 1, length $xmp) . $xmp;
    $data .= pack('NN', 2, 4) . 'abcd' unless Gen::rnd(4);
    $data .= "\0" x 8;
    return $data . pack('N', 20 + length $data) . "\0\0\0\0\0\0/NIKON APP";
}

# MIE group with the length at its end
sub mie_trailer {
    my $self = shift;
    my $data = $self->mie();
    # (the element at the end of the group is empty in a file)
    $data =~ s/~\0+$//;
    return $data . "~\0\x04\0zmie~\0\0\x06" . pack('N', length($data) + 18) . "\x10\x04";
}

#------------------------------------------------------------------------------
# trailers of phones and cameras

sub vivo_trailer {
    my $self = shift;
    my $data = Gen::rnd(4) ? 'streamdata' . image() . 'streaminfo' . Gen::noise(10) : '';
    $data .= 'vivo{"a":1,"version":"2.0","list":[1,2]}' . "\0" if Gen::rnd(4) or not length $data;
    ++$$self{used}{$_} foreach map defs(table('Trailer::Vivo'), $_), qw(HDRImage JSONInfo);
    return $data . "\xff\xff\xff\xff\x1b*9HWfu\x84\x93\xa2\xb1";
}

sub oneplus_trailer {
    my $self = shift;
    my $table = table('Trailer::OnePlus');
    my @items = ([ 'watermark.device', "\0\1\2\3\4CPH2449\0" ], [ 'private.emptyspace', pack 'N', 1234 ], [ 'unknown.item', 'abcd' ]);
    my ($data, @list) = ('');
    $data .= $$_[1] foreach @items;
    my $at = 0;
    foreach (@items) {
        my ($name, $val) = @$_;
        # (offsets are counted backwards from the start of this list)
        push @list, sprintf('{"length":%d,"name":"%s","offset":%d,"version":1}', length $val, $name, length($data) - $at);
        $at += length $val;
        ++$$self{used}{$_} foreach defs($table, $name);
    }
    ++$$self{used}{$_} foreach defs($table, 'JSONInfo');
    my $json = Gen::rnd(5) ? '[' . join(',', @list) . ']' : '[{"length":4,';
    $json .= "\0" x Gen::rnd(4);
    return $data . $json . 'jxrs' . pack('V', 8 + length $json);
}

# Images and videos that are listed in the XMP of the file
# Returns: XMP, trailer
sub google_trailer {
    my $self = shift;
    my $table = table('Trailer::Google');
    my $old = !Gen::rnd(3);
    my ($items, $data) = ('', '');
    my @names = $old ? qw(android/depthmap android/confidencemap) : (grep(!m{/}, ids($table, qr/^\w/)), 'New Thing');
    foreach my $name (@names) {
        my $video = $name eq 'MotionPhoto';
        my $block = $video ? "\0\0\0\x18ftypmp42\0\0\0\0mp42isom" . pack('N', 8) . 'mdat' : image();
        my $pad = $old || Gen::rnd(3) ? 0 : 4;
        my $mime = $video ? 'video/mp4' : 'image/jpeg';
        my $padding = $pad ? " Item:Padding='$pad'" : '';
        $items .= $old ? "<rdf:li rdf:parseType='Resource'><Container:Item Item:Mime='$mime' Item:Length='" . length($block) . "' Item:DataURI='$name'/></rdf:li>\n" :
            "<rdf:li rdf:parseType='Resource'><Container:Item Item:Semantic='$name' Item:Mime='$mime' Item:Length='" . length($block) . "'$padding/></rdf:li>\n";
        $data .= $block . "\0" x $pad;
        ++$$self{used}{$_} foreach defs($table, $name);
    }
    my $ns = $old ? 'http://ns.google.com/photos/dd/1.0/container/' : 'http://ns.google.com/photos/1.0/container/';
    my $first = $old ? "Item:Mime='image/jpeg' Item:Length='0' Item:DataURI='primary_image'" : "Item:Semantic='Primary' Item:Mime='image/jpeg'";
    my $item = $old ? 'http://ns.google.com/photos/dd/1.0/item/' : 'http://ns.google.com/photos/1.0/container/item/';
    my $dir = "<Container:Directory><rdf:Seq>\n<rdf:li rdf:parseType='Resource'><Container:Item $first/></rdf:li>\n$items</rdf:Seq></Container:Directory>";
    # (the directory is part of a structure in older files)
    $dir = "<Device:Container rdf:parseType='Resource'>$dir</Device:Container>" if $old;
    my $xmp = "<?xpacket begin='\xef\xbb\xbf' id='W5M0MpCehiHzreSzNTczkc9d'?>\n<x:xmpmeta xmlns:x='adobe:ns:meta/'>\n" .
        "<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\n<rdf:Description rdf:about='' xmlns:Container='$ns' xmlns:Item='$item'" .
        " xmlns:Device='http://ns.google.com/photos/dd/1.0/device/'>\n$dir\n</rdf:Description>\n</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end='w'?>";
    return ($xmp, $data);
}

# Records with an ID and a length after each of them
sub insta360_trailer {
    my $self = shift;
    my $d = sub { return pack 'd<*', @_ };
    my $time = sub { return pack 'Q<', 1000 * shift };
    my %rec = (
        0x200 => image(300),
        0x300 => Gen::rnd(2) ? join('', map { &$time($_) . &$d(0.1 * $_, -1, 9.8, 0, 0.25, -3) } 1..3) : join('', map { &$time($_) . pack('v6', 0x8000, 0x8000 + $_, 0, 65535, 33000, 100) } 1..3),
        0x400 => join('', map { &$time($_) . &$d(1 / (30 * $_)) } 1..3),
        0x600 => join('', map { &$time($_) } 1..4),
        0x700 => join('', map { pack('VVv', 1600000000 + $_, 0, 100 * $_) . Gen::pick('A', 'A', 'V') . &$d(43.5) . Gen::pick('N', 'S') . &$d(79.25) . Gen::pick('E', 'W', 'O') . &$d(2.5 * $_, 270, 100.5) } 0..3),
    );
    my $table = table('QuickTime::INSV_MakerNotes');
    $rec{0x101} = '';
    foreach my $id (sort { $a <=> $b } ids($table, qr/^\d+$/)) {
        $rec{0x101} .= pack('CC/a*', $id, $id == 0x2a ? '2_1056.25_1503.1_0_0_90_5760' : text());
        ++$$self{used}{$_} foreach defs($table, $id);
    }
    my ($data, $dir) = ('', '');
    foreach my $id (sort { $a <=> $b } keys %rec) {
        $dir .= pack('vVV', $id, length $rec{$id}, length $data);
        $data .= $rec{$id} . pack('vV', $id, length $rec{$id});
    }
    # (newer files have a directory as the last record)
    $data .= $dir . pack('vV', 0, length $dir) if Gen::rnd(2);
    # the ID and length of the last record are part of the footer
    my $last = substr $data, -6, 6, '';
    return $data . $last . "\0" x 32 . pack('VV', length($data) + 78, 3) . '8db42d694ccc418790edff439fe026bf';
}

#------------------------------------------------------------------------------
# HDR+ data of Google

# Encrypt data. (The same function decrypts it.)
sub hdrp_crypt {
    no warnings 'portable';
    my $data = shift;
    my $pad = -length($data) & 7;
    my $state = 0x2515606b4a7791cd;
    my $out = '';
    foreach my $word (unpack 'Q<*', $data . "\0" x $pad) {
        $state ^= $state >> 12;
        $state ^= ($state << 25) & 0xffffffffffffffff;
        $state ^= $state >> 27;
        { use integer; $state = $state * 0x2545f4914f6cdd1d; }
        $state &= 0xffffffffffffffff;   # (not negative)
        $out .= pack 'Q<', $word ^ $state;
    }
    return substr $out, 0, length($out) - $pad;
}

$builder{'Google::ProcessHDRP'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my $info = $$o{info} || { };
    my $version = defined $$o{head} && $$o{head} =~ /^HDRP([\2\3])/ ? ord $1 : Gen::pick(2, 3);
    my $data;
    if ($version == 3 or $$info{IsProtobuf}) {
        # fields with all known tags
        my %f = map { my ($i) = $self->choose($table, $_); $i ? ($_ => $self->protobuf_field($table, $_, $i)) : () } ids($table, qr/^\d+(-\d+)*$/);
        $f{'9-99'} = [ 0, varint(7) ];
        $data = protobuf(\%f);
    } else {
        # text: "Name: value" or a name in a line of its own
        my $text = table('Google::HDRPMakerNote');
        $data = '';
        foreach my $id (ids($text, qr/^[A-Z][\w ]+$/)) {
            next if $id eq 'ProcessingNotes';
            my $long = $id =~ /^\w+$/ && Gen::rnd(2);
            $data .= $long ? "$id\n lines of\n  text\n" : Gen::rnd(4) ? "$id: a value\n" : "$id (base64): " . MIME::Base64::encode_base64('decoded', '') . "\n";
            ++$$self{used}{$_} foreach defs($text, $id);
        }
        $data .= "Some notes without a value here\nNewTag: 5\n";
    }
    IO::Compress::Gzip::gzip(\$data, \my $zip, -Minimal => 1);
    my $result = 'HDRP' . chr($version) . hdrp_crypt($zip);
    # (it is text in XMP)
    return defined $$o{head} ? $result : MIME::Base64::encode_base64($result, '');
};

#------------------------------------------------------------------------------
# Kandao

$builder{'Kandao::ProcessKandao'} = sub {
    my ($self, $table, $pos, $o) = @_;
    my %type = (string => 'CHAR', int8u => 'U8', int16u => 'U16', int32u => 'U32', int64u => 'U64', int32s => 'S32', float => 'FLOAT', double => 'DOUBLE');
    return with_order('II', sub {
        my ($data, $n) = ('', 0);
        foreach my $id (ids($table, qr/^[A-Z]\w*$/)) {
            my ($info, $head) = $self->choose($table, $id) or next;
            my ($fmt, $val);
            if ($$info{RecordSize}) {
                my $t = Image::ExifTool::GetTagTable($$info{SubDirectory}{TagTable});
                my $size = $$info{RecordSize};
                my $order = Image::ExifTool::GetByteOrder();
                ($fmt, $val) = ('int8u', "\xff" x ($$info{SubDirectory}{Start} || 0));
                $val .= substr Gen::binary_data($t, $size, $order, $$self{et}) . "\0" x $size, 0, $size foreach 1..3;
            } elsif ($id eq 'PTS') {
                ($fmt, $val) = ('int64u', pack 'Q<*', 1000, 2000, 3000);
            } else {
                ($fmt, my $count, $val) = $self->value($table, $id, { %$info, Writable => Gen::pick($$info{PrintConv} || $$info{ValueConv} ? 'int32u' : qw(string int32u int8u double)) });
                ($fmt, $val) = ('string', text()) unless $type{$fmt};
            }
            ++$$self{used}{$info};
            $data .= pack('a32a8V', $id, $type{$fmt}, length($val) / Image::ExifTool::FormatSize($fmt)) . $val;
            ++$n;
        }
        $data .= pack('a32a8V', 'NEW_TAG', 'U16', 2) . "\1\0\2\0";
        return Set32u($n + 1) . $data;
    });
};

#------------------------------------------------------------------------------
# InfiRay

# Segments that are only recognized after the first one
sub infiray_segments {
    my $self = shift;
    my $table = table('JPEG::Main');
    local $$self{et}{HasIJPEG} = 1;
    my @out;
    foreach my $id (map "APP$_", 2..9) {
        foreach my $info (grep { $$_{Name} =~ /^(InfiRay|ImagingData)/ } defs($table, $id)) {
            my $data = $$info{SubDirectory} ? $self->subdir($info, $table, 0) : Gen::noise(100);
            next unless defined $data;
            $data .= "\0" x (768 - length $data) if length $data < 768;     # (the least length for any of them)
            substr($data, 4, 6) = "IJPEG\0" if $id eq 'APP2';
            ++$$self{used}{$info};
            push @out, [ 0xe0 + substr($id, 3), $data ];
        }
    }
    return @out;
}

#------------------------------------------------------------------------------

# JPEG image with a trailer
sub trailer_jpeg {
    my ($self, $name) = @_;
    if ($name eq 'google') {
        my ($xmp, $data) = $self->google_trailer();
        return jpeg([ 0xe1, "http://ns.adobe.com/xap/1.0/\0$xmp" ]) . $data;
    }
    my $image = jpeg([ 0xe1, "Exif\0\0" . $self->small_exif(8) ]);
    my $make = $self->can($name . '_trailer') or die "Unknown trailer $name\n";
    return $image . $self->$make(length $image);
}

1;
