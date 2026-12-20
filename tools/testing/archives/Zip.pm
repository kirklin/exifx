# SPDX-License-Identifier: GPL-3.0-or-later
#
# ZIP files. An object of this class makes one of them:
#
#   put('zip/a.zip', Zip->new->add('a.txt', $text)->add('b.txt', 'x', method => 0)->data);
#
# Each field can have another value than the one that fits the data.

package Zip;

use strict;
use warnings;
use Compress::Zlib qw(crc32);
use Common;

my $date = dos_date(2024, 5, 17, 13, 45, 22);

sub new { return bless { body => '', dir => '', count => 0 }, shift }

# Raw deflate data
sub deflate {
    my $stream = Compress::Zlib::deflateInit(-Level => 9, -WindowBits => -15);
    return $stream->deflate($_[0]) . $stream->flush;
}

# Add a file
# Inputs: 0) name, 1) data, 2) fields of both headers: method, flags, crc, size, packed, date, and
#         extra; dir_extra, comment and offset for the directory; local => the same fields for the
#         local header only; raw => data as it is stored; descriptor => what follows the data
# Returns: the object
sub add {
    my ($self, $name, $data, %field) = @_;
    my %f = (method => 8, flags => 0, date => $date, extra => '', comment => '', size => length $data,
        crc => crc32($data), offset => length $$self{body}, %field);
    my $raw = $f{raw} // ($f{method} == 8 ? deflate($data) : $data);
    $f{packed} //= length $raw;
    # (with a data descriptor, the local header doesn't have the sizes)
    my $streamed = $f{flags} & 8;
    my %l = (%f, $streamed ? (crc => 0, size => 0, packed => 0) : (), %{$f{local} || {}});
    $$self{body} .= pack('Vv3V4v2', 0x04034b50, 20, @l{qw(flags method date crc packed size)}, length $name, length $l{extra}) .
        $name . $l{extra} . $raw;
    $$self{body} .= $f{descriptor} // ($streamed ? pack('V4', 0x08074b50, @f{qw(crc packed size)}) : '');
    my $extra = $f{dir_extra} // $f{extra};
    $$self{dir} .= pack('VC2v3V4v5V2', 0x02014b50, 20, 3, 20, @f{qw(flags method date crc packed size)}, length $name,
        length $extra, length $f{comment}, 0, 0, 0100644 << 16, $f{offset}) . $name . $extra . $f{comment};
    ++$$self{count};
    return $self;
}

# The complete file
# Inputs: 0) fields of the end record: comment, count, dir_size and dir_offset; pad => data in
#         front of the directory, records => data after it, tail => data at the end
sub data {
    my ($self, %field) = @_;
    my %f = (comment => '', count => $$self{count}, dir_size => length $$self{dir}, dir_offset => length $$self{body},
        pad => '', records => '', tail => '', %field);
    return $$self{body} . $f{pad} . $$self{dir} . $f{records} .
        pack('Vv4V2v', 0x06054b50, 0, 0, $f{count}, $f{count}, $f{dir_size}, $f{dir_offset}, length $f{comment}) .
        $f{comment} . $f{tail};
}

# The complete file with zip64 records
# Inputs: 0) comment; marker => the end record says that its fields are in the other record,
#         record_size and record_offset => wrong values, more => data at the end of the record
sub data64 {
    my ($self, %f) = @_;
    my $more = $f{more} // '';
    my ($dir, $body) = map { length $$self{$_} } qw(dir body);
    my $record = pack('VQ<v2V2Q<4', 0x06064b50, ($f{record_size} // 44) + length $more, 45, 45, 0, 0,
        $$self{count}, $$self{count}, $dir, $body) . $more;
    my $locator = pack('VVQ<V', 0x07064b50, 0, $f{record_offset} // $body + $dir, 1);
    my %marker = (count => 0xffff, dir_size => 0xffffffff, dir_offset => 0xffffffff);
    return $self->data(comment => $f{comment} // '', records => $record . $locator, $f{marker} ? %marker : ());
}

# Zip64 extra field with some of its values. The last one, the number of the disk, has 32 bits.
sub extra64 {
    my ($values, $disk) = @_;
    my $data = pack('Q<*', @$values) . (defined $disk ? pack('V', $disk) : '');
    return pack('v2', 1, length $data) . $data;
}

# A file with the given files in it
# Inputs: 0) list of names and data, 1) comment, 2) names of files with a damaged local header
sub archive {
    my ($files, $comment, @damaged) = @_;
    my $zip = Zip->new;
    my @files = @$files;
    while (@files) {
        my ($name, $data) = splice @files, 0, 2;
        $zip->add($name, $data, method => length($data) > 20 ? 8 : 0);
    }
    my $data = $zip->data(comment => $comment // '');
    substr($data, index($data, $_) - 28, 1) = "\xfc" foreach @damaged;
    return $data;
}

sub write_files {
    my $text = "some text that is long enough to be compressed, compressed, compressed\n";
    my $packed = length deflate($text);
    # one file with this text
    my $one = sub { return Zip->new->add('a.txt', $text, @_) };

    put('zip/plain.zip', $one->()->add('b/c.txt', 'x', method => 0)->data);
    put('zip/comment.zip', $one->(comment => 'file comment')->data(comment => 'archive comment'));
    put('zip/comment0.zip', $one->(comment => '0')->data(comment => '0'));
    put('zip/stored.zip', $one->(method => 0, size => 5)->data);
    put('zip/methods.zip', Zip->new->add('a.bz2', $text, method => 12)->add('b.lzma', $text, method => 14)->add('c', $text, method => 99)->data);
    put('zip/desc.zip', $one->(flags => 8)->add('b.txt', $text, method => 0, flags => 8)->data);
    put('zip/empty.zip', Zip->new->add('empty.txt', '', method => 0)->add('empty2.txt', '')->add('empty3.txt', '', method => 0, flags => 8)->data);

    # names and comments with other characters
    my ($cafe, $wide) = map { utf8($_) } "caf\xe9.txt", "\x{4e2d}\x{6587}.txt";
    put('zip/latin.zip', Zip->new->add($cafe, $text, flags => 0x800, comment => utf8("\xe9t\xe9"))->data);
    put('zip/latinraw.zip', Zip->new->add($cafe, $text)->data(comment => utf8("\xe9t\xe9")));
    put('zip/latinbad.zip', Zip->new->add("caf\xe9.txt", $text, flags => 0x800)->data);
    put('zip/wide.zip', Zip->new->add($wide, $text, flags => 0x800)->data);
    put('zip/widemix.zip', Zip->new->add(utf8("caf\xe9\x{4e2d}.txt"), $text, flags => 0x800)->add(utf8("\xe9.txt"), $text, flags => 0x800)->data);
    # (all names in one line, or in one value)
    my @names = ([ $cafe, $text, flags => 0x800 ], [ $wide, $text, flags => 0x800 ], [ $cafe, $text ], [ "\xe4.txt", $text ], [ 'a.txt', $text ]);
    foreach my $first (0 .. $#names) {
        my $zip = Zip->new;
        $zip->add(@$_) foreach map { $names[($first + $_) % @names] } 0 .. $#names;
        put("zip/namemix$first.zip", $zip->data);
    }
    put('zip/asciiutf.zip', Zip->new->add('plain.txt', $text, flags => 0x800)->data);

    # directories
    my %stored = (method => 0);
    put('zip/dirs.zip', Zip->new->add('d/', '', %stored)->add('d/a.txt', $text)->add('e\\\\f\\', '', %stored)->add('g\\h/', '', %stored)->data);
    put('zip/dirdesc.zip', Zip->new->add('d/', '', %stored, flags => 8)->add('d/a.txt', $text, flags => 8)->data);
    put('zip/dirbad.zip', Zip->new->add('d/', '', %stored, local => { crc => 5 })->add('a.txt', $text)->data);
    put('zip/dirutf.zip', Zip->new->add(utf8("\xe9/"), '', %stored, flags => 0x800)->add(utf8("\x{4e2d}/"), '', %stored, flags => 0x800)->data);
    put('zip/dirdeflate.zip', Zip->new->add('d/', '')->add('e/', '', flags => 8)->data);

    # damaged files, or without a directory at the end
    my $two = $one->()->add('b.txt', $text)->data;
    put('zip/garbage.zip', $one->()->data(tail => 'garbage at the end'));
    put('zip/notzip.zip', "PK\x03\x04" . "\0" x 100);
    put('zip/short.zip', "PK\x03\x04" . "\0" x 26);
    put('zip/tiny.zip', "PK\x03\x04" . "\0" x 17);
    put('zip/trunc1.zip', substr $two, 0, -10);
    put('zip/trunc2.zip', substr $two, 0, -60);
    put('zip/trunc3.zip', substr $two, 0, length($two) >> 1);
    put('zip/cutfront.zip', substr $two, 4);
    put('zip/streamcut.zip', $one->(flags => 8)->add('b.txt', $text)->{body});
    put('zip/streamcut2.zip', $one->()->add('b.txt', $text, flags => 8)->add('c.txt', $text)->{body});
    put('zip/nodir.zip', $one->()->add('b.txt', $text)->add('c.txt', '')->{body});
    put('zip/pad.zip', $one->()->add('meta.json', '{"x":1}')->data(pad => 'padding in front of the directory'));
    put('zip/cdoff.zip', $one->()->data(dir_offset => 5));
    put('zip/cdsize.zip', $one->()->data(dir_size => 5));
    put('zip/cdsizebig.zip', $one->()->data(dir_size => 5000));
    put('zip/marker.zip', $one->()->data(count => 0xffff));
    put('zip/combad.zip', substr $one->()->data(comment => 'abcdef'), 0, -3);

    # zip64
    put('zip/z64.zip', $one->()->data64);
    put('zip/z64marker.zip', $one->()->data64(comment => 'comment', marker => 1));
    put('zip/z64pad.zip', $one->()->data64(more => 'extensible data'));
    put('zip/z64recsize.zip', $one->()->data64(record_size => 40));
    put('zip/z64recsize2.zip', $one->()->data64(marker => 1, record_size => 40));
    put('zip/z64locoff.zip', $one->()->data64(record_offset => 3));
    put('zip/z64locoff2.zip', $one->()->data64(record_offset => 99999));
    my %large = (size => 0xffffffff, packed => 0xffffffff);
    my @size = (length $text, $packed);
    my $local = { size => $size[0], packed => $size[1] };
    put('zip/z64extra.zip', $one->(%large, extra => extra64(\@size))->data64);
    put('zip/z64extra2.zip', $one->(%large, dir_extra => extra64([ @size, 0 ]), local => $local)->data64);
    put('zip/z64extra3.zip', $one->(%large, dir_extra => extra64([ @size, 0 ], 0))->data64);
    put('zip/z64extrabad.zip', $one->(dir_extra => extra64([ $size[0] ]))->data64);
    put('zip/z64extrashort.zip', $one->(dir_extra => "\1\0\x20\0abc")->data64);
    put('zip/z64extraleft.zip', $one->(dir_extra => "\5\0\0\0ab")->data64);

    # Sketch files, for which ExifTool reads the data of a member
    my $json = '{"App":"Sketch 1","x":"y"}';
    my $sketch = sub { return Zip->new->add('meta.json', $json, @_) };
    my @json = (length $json, length deflate($json));
    put('zip/z64local.zip', $sketch->(extra => extra64(\@json), dir_extra => '', local => \%large)->data64);
    put('zip/z64local2.zip', $sketch->(extra => extra64([ @json, 0 ], 0), dir_extra => '')->data64);
    put('zip/z64local3.zip', $sketch->(extra => extra64([ @json, 0 ]), dir_extra => '')->data64);
    put('zip/z64localdesc.zip', $sketch->(flags => 8, extra => extra64([ 0, 0 ]), dir_extra => '',
        descriptor => pack('V2Q<2', 0x08074b50, crc32($json), reverse @json))->data64);
    put('zip/z64localnon1.zip', $sketch->(extra => "UT\5\0abcde", dir_extra => '')->data64);
    put('zip/z64dir.zip', Zip->new->add('d/', '', method => 0, extra => extra64([ 0, 0 ]), dir_extra => '')->data64);
    put('zip/n64localextra.zip', $sketch->(extra => extra64(\@json), dir_extra => '')->data);
    put('zip/sketch.zip', $sketch->()->add('previews/preview.png', "\x89PNG...")->data);
    put('zip/sketchdesc.zip', $sketch->(flags => 8)->add('previews/preview.png', "\x89PNG...", method => 0, flags => 8)->data);
    put('zip/sketchnosig.zip', $sketch->(flags => 8, descriptor => pack('V3', crc32($json), reverse @json))->data);
    put('zip/sketchbadcrc.zip', $sketch->(flags => 8, descriptor => pack('V3', 1, reverse @json))->data);
    put('zip/sketchbadhdr.zip', $sketch->(offset => 7)->data);
    put('zip/sketchbadhdr2.zip', $sketch->(offset => 700000)->data);
    put('zip/sketchshift.zip', "PK\x03\x04" . "\0" x 26 . $sketch->()->add('preview.jpg', 'jpg', method => 0)->data);
    put('zip/sketchtrunc.zip', $sketch->(raw => substr deflate($json), 0, -8)->data);
    put('zip/sketchbad.zip', $sketch->(raw => "\xff" x 5)->add('preview.jpg', '', raw => '')->data);
    put('zip/sketchlong.zip', $sketch->(raw => deflate($json) . 'more data')->data);
    put('zip/sketchbz.zip', $sketch->(method => 12)->data);
    put('zip/sketchenc.zip', $sketch->(flags => 1)->add('preview.jpg', '0123456789ab', method => 0, flags => 1)->data);
    put('zip/sketchencdesc.zip', $sketch->(flags => 9, size => 12 + length $json,
        descriptor => pack('V4', 0x08074b50, crc32($json), reverse @json))->data);
    put('zip/sketchempty.zip', Zip->new->add('meta.json', '', method => 0)->add('preview.jpg', '')->add('preview-web.jpg', '', method => 99, flags => 8)->data);
    my @digits = ('preview.jpg', '0123456789');
    put('zip/sketchusize.zip', Zip->new->add(@digits, size => 3)->add('preview-web.jpg', $digits[1], method => 0, size => 3)->data);
    put('zip/sketchcsize.zip', Zip->new->add(@digits, packed => 5000)->add('preview-web.jpg', '', method => 0, size => 3, packed => 3)->data);
    put('zip/sketcheof.zip', Zip->new->add(@digits, packed => 50)->data);
}

1;
