#!/usr/bin/perl
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Write small PDF, PostScript and InDesign files for the parts of the code that the test
# images of ExifTool don't reach: encryption, unusual ways to write the same thing, metadata
# in other places, and damaged files.
#
# Usage: documents.pl EXIFTOOL_DIR OUTPUT_DIR [TEXT...]     (only files whose name contains a TEXT)

use strict;
use warnings;
use Compress::Zlib qw(compress);
use File::Basename qw(dirname);
use lib dirname(__FILE__);
use PdfFile;

@ARGV >= 2 or die "Usage: documents.pl EXIFTOOL_DIR OUTPUT_DIR [TEXT...]\n";
my ($exiftool, $out, @only) = @ARGV;
unshift @INC, "$exiftool/lib";
{ no warnings 'once'; $Image::ExifTool::configFile = '' }
require Image::ExifTool;
require Image::ExifTool::PDF;
my $images = "$exiftool/t/images";

*str = \&PdfFile::str;
*hexstr = \&PdfFile::hexstr;

# Is a file wanted? (used to skip files that take long to write)
sub wanted {
    my $name = shift;
    return !@only || grep { index($name, $_) >= 0 } @only;
}

sub slurp {
    my $path = shift;
    open my $fh, '<', $path or die "Can't read $path: $!\n";
    binmode $fh;
    local $/;
    return scalar <$fh>;
}

sub xmp {
    my ($title, $size) = @_;
    my $xmp = "<?xpacket begin='\xef\xbb\xbf' id='W5M0MpCehiHzreSzNTczkc9d'?>\n" .
        "<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\n" .
        "<rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/'>\n" .
        "<dc:title><rdf:Alt><rdf:li xml:lang='x-default'>$title</rdf:li></rdf:Alt></dc:title>\n" .
        "</rdf:Description></rdf:RDF></x:xmpmeta>\n";
    $xmp .= ((' ' x 50) . "\n") x ($size || 0);
    return $xmp . "<?xpacket end='w'?>";
}

#------------------------------------------------------------------------------
# PDF

my $info = '/Title ' . str('A title') . ' /Author ' . str('Some (one)') . ' /CreationDate ' . str("D:20050711123456+01'00'");
my $meta = '<< /Type /Metadata /Subtype /XML >>';

# A file with the usual objects
# Inputs: 0) options for PdfFile, 1) hash reference: info, root, pages, trailer => more entries,
#         page => entries of a page, xmp => title, objects => function that adds other
#         objects and returns more of these options, finish => options for finish()
sub pdf {
    my ($opt, $add) = @_;
    my $pdf = PdfFile->new(%$opt);
    my %add = ( %{$add || {}} );
    %add = ( %add, $add{objects}->($pdf) ) if $add{objects};
    $_ = defined $_ ? $_ : '' foreach @add{qw(info root pages page trailer)};
    my ($page, $pages) = ($pdf->reserve, $pdf->reserve);
    $pdf->add("<< /Type /Page /Parent $pages 0 R $add{page} >>", undef, $page);
    $pdf->add("<< /Type /Pages /Kids [ $page 0 R ] /Count 1 $add{pages} >>", undef, $pages);
    my $root = "/Type /Catalog /Pages $pages 0 R $add{root}";
    $root .= ' /Metadata ' . $pdf->add($meta, xmp($add{xmp})) . ' 0 R' if defined $add{xmp};
    $root = $pdf->add("<< $root >>");
    my $n = $pdf->add("<< $info $add{info} >>");
    $pdf->finish("/Root $root 0 R /Info $n 0 R $add{trailer}", %{$add{finish} || {}});
    return $pdf;
}

# Set the positions of the objects and the table in a file with a simple structure
sub repaired {
    my $data = shift;
    my %pos;
    $pos{$1} = $-[1] while $data =~ /^(\d+)\s+0\s+obj\b/mg;
    my $num = 0;
    $data =~ s/^\d{10} 00000 n/sprintf '%.10d 00000 n', $pos{++$num} || 0/mge;
    my $start = index($data, "\nxref\n") + 1;
    $data =~ s/startxref\n\d+/startxref\n$start/;
    return $data;
}

# (ExifTool gets the last bytes wrong if the length isn't a multiple of 4)
sub ascii85 {
    my ($data, $pad) = @_;
    $data .= "\0" x (-length($data) % 4) if $pad;
    my $out = '';
    foreach (unpack '(a4)*', $data) {
        my $n = length;
        my $v = unpack 'N', $_ . "\0" x (4 - $n);
        $out .= 'z', next if $n == 4 and not $v;
        my $s = '';
        foreach (0..4) { $s = chr(33 + $v % 85) . $s; $v = int($v / 85) }
        $out .= substr($s, 0, $n + 1);
    }
    return "$out~>";
}

# Compress with LZW (and clear the table after some codes)
sub lzw {
    my ($data, $clear) = @_;
    my ($bits, $last, %codes, $next, $width) = ('', '');
    my $reset = sub { %codes = map { chr($_) => $_ } 0..255; $next = 258; $width = 9 };
    my $put = sub { $bits .= substr(unpack('B32', pack('N', $_[0])), -$width) };
    &$reset();
    &$put(256);
    my $n = 0;
    foreach my $c (split //, $data) {
        if (defined $codes{"$last$c"}) { $last .= $c; next }
        &$put($codes{$last});
        $codes{"$last$c"} = $next++;
        ++$width if $next >= 1 << $width and $width < 12;
        $last = $c;
        if ($clear and ++$n % $clear == 0) {
            &$put($codes{$last});
            $last = '';
            &$put(256);
            &$reset();
        }
    }
    &$put($codes{$last}) if length $last;
    &$put(257);
    return pack('B*', $bits . '0' x (-length($bits) % 8)) . "\0\0";
}

# Data with the "up" predictor of PNG images
sub predicted {
    my ($data, $columns) = @_;
    my ($out, @last) = ('', (0) x $columns);
    foreach (unpack "(a$columns)*", $data) {
        my @row = unpack 'C*', $_ . "\0" x ($columns - length);
        $out .= pack 'C*', 2, map { ($row[$_] - $last[$_]) & 0xff } 0..$#row;
        @last = @row;
    }
    return $out;
}

sub pdf_files {
    my @files;
    my $save = sub { my ($name, $data, $ext) = @_; push @files, [ $name, $ext || 'pdf', ref $data ? $$data{out} : $data ] };

    # versions, line breaks, and places of the header
    &$save('pdf_simple', pdf());
    &$save('pdf_cr', pdf({ nl => "\r", version => '1.0' }, { xmp => 'With CR' }));
    &$save('pdf_crlf', pdf({ nl => "\r\n", version => '1.3' }, { xmp => 'With CR and LF' }));
    &$save('pdf_offset', pdf({ before => "\n \r\n" }, { xmp => 'Offset' }));
    &$save('pdf_version2', pdf({ version => '2.0', stream => 1 }, { info => '/Foo ' . str('Bar') . ' /ModDate ' . str('D:2005'), xmp => 'Version 2' }));
    &$save('pdf_version3', pdf({ version => '3.1' }));
    &$save('pdf_root_version', pdf({ version => '1.4' }, { root => '/Version /1.7 /PageLayout /TwoColumnLeft /PageMode /UseOutlines /Lang ' . str('en-US') }));
    &$save('pdf_seal', pdf({ }, { finish => { comment => "%<seal seal=\"1\" ka=\"rsa\" kv=\"1\" d=\"example.com\" s=\"abc\"/>\r%other\n" } }));

    # strings, names and other values
    my $values = join ' ', '/Subject', "(a\\(b\\) (nested) \\\\ \\101\\7z \\\nnext \\r\\t\\b\\f\\q)",
        '/Producer', "<48 65 6c\n6c6f2>", '/Creator', '<feff00630061006600e9d83dde00>',
        '/Euro', "(\\200\\240\\222 \\030\\031)", '/Utf8', "(\xef\xbb\xbfcaf\xc3\xa9)", '/Trapped /True', '/A#20Name /With#20Space#23',
        '/Integer 12', '/Real -1.50', '/Bool true', '/Null null', '/Empty ()', '/Array [ (a) (b) /c 4 ]',
        '/Dict << /A (b) >>', '/ModDate (D:20060102)', '/SourceModified (20070809101112Z)', '/Date#23 (D:20050711)';
    &$save('pdf_values', pdf({ version => '1.4' }, { info => $values }));
    &$save('pdf_old_names', pdf({ version => '1.1' }, { info => $values }));
    my $n = 0;
    foreach my $keywords ('one two  three', 'one, two,three', 'one; two, three; four', 'a,;b;c', '') {
        &$save('pdf_keywords' . $n++, pdf({ }, { info => '/Keywords ' . str($keywords) . ' /AAPL:Keywords [ ' . str('x, y') . ' ' . str('z') . ' ]' }));
    }
    &$save('pdf_indirect', pdf({ }, { objects => sub { my $pdf = shift;
        my $title = $pdf->add(str('Another title'));
        my $list = $pdf->add('[ ' . str('p') . ' ' . str('q') . ' ]');
        return (info => "/Subject $title 0 R /AAPL:Keywords $list 0 R /Missing 99 0 R /Producer $title 1 R") } }));

    # cross-reference streams and object streams
    foreach my $widths ([ 1, 4, 2 ], [ 1, 2, 1 ], [ 1, 3, 0 ]) {
        &$save('pdf_stream' . join('', @$widths), pdf({ version => '1.5', stream => 1, widths => $widths }, { xmp => 'Stream' }));
    }
    my $flate = sub { compress($_[0]) };
    &$save('pdf_stream_flate', pdf({ version => '1.5', stream => 1, xref_filter => $flate, xref_entries => ' /Filter /FlateDecode' }));
    &$save('pdf_stream_predictor', pdf({ version => '1.5', stream => 1, xref_filter => sub { compress(predicted($_[0], 7)) },
        xref_entries => ' /Filter /FlateDecode /DecodeParms << /Columns 7 /Predictor 12 >>' }));
    foreach my $encrypt (undef, { V => 1, R => 2 }, { V => 4, R => 4, bits => 128, method => 'AESV2' }, { V => 2, R => 3, bits => 128, user => 'test' }) {
        my $pdf = PdfFile->new(version => '1.5', stream => 1, widths => [ 1, 3, 2 ], encrypt => $encrypt, xref_filter => $flate, xref_entries => ' /Filter /FlateDecode');
        my $xmp = $pdf->add($meta, xmp('Compressed'));
        my @nums = map { $pdf->reserve } 1..4;
        $pdf->add_compressed({ nums => \@nums, filter => $flate, entries => ' /Filter /FlateDecode' },
            "<< /Type /Catalog /Pages $nums[1] 0 R /Metadata $xmp 0 R /Lang " . str('de') . ' >>', '<< /Type /Pages /Count 0 /Kids [] >>',
            "<< $info /Keywords " . str('a b') . " /Subject $nums[3] 0 R >>", str('In a stream'));
        $pdf->finish("/Root $nums[0] 0 R /Info $nums[2] 0 R");
        &$save('pdf_compressed' . ($encrypt ? "_V$$encrypt{V}" : ''), $pdf);
    }

    # references to objects that are free, null, or have another generation number
    my $missing = sub { my $pdf = shift;
        my @n = map { $pdf->reserve } 1..3;
        my $xmp = $pdf->add($meta, xmp('Not found'));
        return (root => "/Metadata $n[0] 0 R /MarkInfo $n[1] 0 R /AcroForm $xmp 3 R", pages => "/Kids2 $n[0] 1 R",
            info => "/Subject $n[0] 1 R /Keywords $n[1] 0 R /Producer $n[2] 0 R /Creator $n[1] 0 R",
            finish => { free => [ $n[0] ], null => [ $n[1] ] }) };
    &$save('pdf_stream_missing', pdf({ version => '1.5', stream => 1 }, { objects => $missing }));
    &$save('pdf_table_missing', pdf({ version => '1.5' }, { objects => $missing }));
    # table and stream for the same version of the file
    foreach my $free (0, 1) {
        my $pdf = PdfFile->new(version => '1.5', stream => 1);
        my @nums = map { $pdf->reserve } 1..2;
        $pdf->add_compressed({ nums => \@nums }, '<< /Type /Pages /Count 0 /Kids [] >>', "<< $info >>");
        $pdf->finish('');
        my $start = delete $$pdf{prev};
        $$pdf{stream} = 0;
        my $root = $pdf->add("<< /Type /Catalog /Pages $nums[0] 0 R >>");
        &$save('pdf_hybrid' . ($free ? '_free' : ''), $pdf->finish("/Root $root 0 R /Info $nums[1] 0 R /XRefStm $start", free => $free ? \@nums : []));
    }

    # encryption
    my %user = (user => 'test', owner => 'owner');
    foreach my $encrypt ({ V => 1, R => 2 }, { V => 1, R => 2, %user }, { V => 2, R => 3 }, { V => 2, R => 3, bits => 128 }, { V => 2, R => 3, bits => 128, %user },
        { V => 2, R => 3, bits => 128, user => 'secret' }, { V => 4, R => 4, bits => 128, method => 'V2' }, { V => 4, R => 4, bits => 128, method => 'AESV2' },
        { V => 4, R => 4, bits => 128, method => 'AESV2', plain_metadata => 1, %user }, { V => 4, R => 4, bits => 128, method => 'AESV2', plain_strings => 1 },
        { V => 4, R => 4, bits => 128, method => 'AESV2', plain_streams => 1 }, { V => 5, R => 5, bits => 256, method => 'AESV3' },
        { V => 5, R => 5, bits => 256, method => 'AESV3', %user }, { V => 5, R => 6, bits => 256, method => 'AESV3' },
        { V => 5, R => 6, bits => 256, method => 'AESV3', user => 'other', owner => 'test' }, { V => 2, R => 3, bits => 128, direct => 1 })
    {
        my $name = join '_', "pdf_encrypted_V$$encrypt{V}R$$encrypt{R}", map { !$$encrypt{$_} ? () : $_ eq 'bits' ? $$encrypt{bits} : $_ eq 'method' ? $$encrypt{method} : $_ }
            qw(bits method user plain_metadata plain_strings plain_streams direct);
        $name .= "_$$encrypt{user}" if $$encrypt{user};
        next unless wanted("$name.pdf");
        &$save($name, pdf({ version => '1.6', encrypt => $encrypt }, { xmp => 'Encrypted', info => '/Subject ' . hexstr("caf\xe9") }));
    }
    foreach my $encrypt ({ V => 4, R => 4, bits => 128, method => 'AESV2' }, { V => 4, R => 4, bits => 128, method => 'V2', plain_streams => 1 }, { V => 5, R => 5, bits => 256, method => 'AESV3' }) {
        &$save("pdf_crypt_filter_$$encrypt{method}", pdf({ version => '1.6', encrypt => $encrypt }, { objects => sub {
            my $pdf = shift;
            my $data = $pdf->crypt(xmp('Own filter'));
            return (root => '/Metadata ' . $pdf->add('<< /Type /Metadata /Subtype /XML /Filter [ /Crypt ] /DecodeParms [ << /Name StdCF >> ] >>', $data) . ' 0 R') } }));
    }
    my $good = pdf({ version => '1.6', encrypt => { V => 4, R => 4, bits => 128, method => 'AESV2' } }, { xmp => 'Encrypted' })->{out};
    my %change = (
        filter => [ '/Filter /Standard', '/Filter /Other /SubFilter /adbe.pkcs7.s4' ], version => [ '/V 4', '/V 3' ], revision => [ '/R 4', '' ],
        cfm => [ '/CFM /AESV2', '/CFM /Foo' ], cf => [ '/StdCF <<', '/OtherCF <<' ], strf => [ '/StrF /StdCF', '/StrF /Other' ], length => [ '/Length 128', '/Length 32' ],
        user => [ '/U <', '/X <' ], nofilter => [ '/Filter /Standard', '' ], noid => [ '/ID [', '/XX [' ], null => [ '/Encrypt 1 0 R', '/Encrypt null ' ],
        missing => [ '/Encrypt 1 0 R', '/Encrypt 9 1 R' ], block => [ '/Length 128', '/Length 256' ],
    );
    foreach (sort keys %change) {
        my ($old, $new) = @{$change{$_}};
        (my $data = $good) =~ s/\Q$old/$new/ or die "No $old\n";
        &$save("pdf_encrypt_bad_$_", repaired($data));
    }

    # filters of the metadata stream
    my $xmp = xmp('Filtered', 3);
    my @filters = (
        [ 'flate', '/FlateDecode', compress($xmp) ], [ 'flate2', '[ /FlateDecode ]', compress($xmp) ], [ 'lzw', '/LZWDecode', lzw($xmp) ],
        [ 'lzw_clear', '/LZWDecode', lzw($xmp, 60) ], [ 'lzw_long', '/LZWDecode', lzw($xmp . join(' ', 1..3000)) ], [ 'ascii85', '/ASCII85Decode', ascii85($xmp) ],
        [ 'hex', '/ASCIIHexDecode', join("\n", unpack('(a60)*', unpack 'H*', $xmp)) . '>' ],
        [ 'two', '[ /ASCII85Decode /FlateDecode ]', ascii85(compress($xmp), 1) ], [ 'three', '[/ASCII85Decode/LZWDecode/FlateDecode]', ascii85(lzw(compress($xmp)), 1) ],
        [ 'ascii85_length', '[ /ASCII85Decode /FlateDecode ]', ascii85(compress($xmp)) ],
        [ 'predictor', '/FlateDecode /DecodeParms << /Predictor 12 /Columns 20 >>', compress(predicted($xmp, 20)) ],
        [ 'predictor1', '/FlateDecode /DecodeParms [ << /Predictor 1 >> ]', compress($xmp) ], [ 'predictor15', '/FlateDecode /DecodeParms << /Predictor 15 /Columns 20 >>', compress($xmp) ],
        [ 'no_columns', '/FlateDecode /DecodeParms << /Predictor 12 >>', compress($xmp) ], [ 'png_filter', '/FlateDecode /DecodeParms << /Predictor 12 /Columns 20 >>', compress($xmp) ],
        [ 'lzw_predictor', '/LZWDecode /DecodeParms << /Predictor 2 >>', lzw($xmp) ], [ 'lzw_early', '/LZWDecode /DecodeParms << /EarlyChange 1 >>', lzw($xmp) ],
        [ 'lzw_bad', '/LZWDecode', substr(lzw($xmp), 0, 200) ], [ 'flate_bad', '/FlateDecode', substr(compress($xmp), 0, 200) ], [ 'flate_worse', '/FlateDecode', $xmp ],
        [ 'unknown', '/FooDecode', $xmp ], [ 'crypt', '[ /Crypt ]', $xmp ], [ 'crypt_name', '[ /Crypt ] /DecodeParms [ << /Name /Identity >> ]', $xmp ],
        [ 'crypt_std', '[ /Crypt ] /DecodeParms [ << /Name StdCF >> ]', $xmp ], [ 'ascii85_1', '/ASCII85Decode', "abcdea~>" ], [ 'ascii85_2', '/ASCII85Decode', "abz~>" ],
        [ 'ascii85_3', '/ASCII85Decode', "abcde{" ],
    );
    foreach (@filters) {
        my ($name, $filter, $data) = @$_;
        &$save("pdf_filter_$name", pdf({ }, { objects => sub {
            return (root => '/Metadata ' . $_[0]->add("<< /Type /Metadata /Subtype /XML /Filter $filter >>", $data) . ' 0 R') } }));
    }

    # length of a stream
    foreach (qw(indirect missing short long none)) {
        my $kind = $_;
        &$save("pdf_length_$kind", pdf({ }, { objects => sub {
            my $pdf = shift;
            my $n = $pdf->reserve;
            $pdf->add($kind eq 'none' ? '/x' : length $xmp, undef, $n) unless $kind eq 'missing';
            my $len = { short => 100, long => 100000 }->{$kind} || "$n 0 R";
            return (root => '/Metadata ' . $pdf->add("<< /Type /Metadata /Subtype /XML /Length $len >>", $xmp) . ' 0 R') } }));
    }

    # incremental updates
    my $update = sub {
        my ($opt, $free, %more) = @_;
        my $pdf = pdf($opt, { xmp => 'Old', %more });
        # (these are the numbers of the objects in pdf())
        my $n = $pdf->add("<< /Type /Catalog /Pages 2 0 R /Metadata 3 0 R /PageMode /UseNone >>", undef, 4);
        $pdf->add('<< /Title ' . str('Newer title') . ' >>', undef, 5) unless $free;
        $pdf->add($meta, xmp('New'), 3);
        $pdf->finish('/Root 4 0 R' . ($free ? '' : ' /Info 5 0 R'), free => $free);
        return $pdf;
    };
    &$save('pdf_update', &$update({ }));
    &$save('pdf_update_stream', &$update({ version => '1.5', stream => 1 }));
    &$save('pdf_update_free', &$update({ }, [ 5 ]));
    my $pdf = &$update({ });
    my $first = $$pdf{prev};
    $pdf->add('<< /Title ' . str('Third title') . ' >>');
    &$save('pdf_update_new_info', $pdf->finish('/Root 4 0 R /Info 6 0 R'));
    $$pdf{prev} = $pdf->pos;
    &$save('pdf_prev_loop', $pdf->finish('/Root 4 0 R /Info 6 0 R'));
    $pdf = pdf();
    $$pdf{prev} = 5;
    &$save('pdf_prev_bad', $pdf->finish('/Root 3 0 R /Info 4 0 R'));
    $$pdf{prev} = 1000000;
    &$save('pdf_prev_after_end', $pdf->finish('/Root 3 0 R /Info 4 0 R'));
    $$pdf{prev} = -20;
    &$save('pdf_prev_negative', $pdf->finish('/Root 3 0 R /Info 4 0 R'));
    # (the first table and its trailer are replaced)
    my %bad = (array => "trailer\n[ 1 ]", string => 'trailer (x)', number => 'trailer 1', short => "xref\n0 9\n", other => "xref\nfoo");
    foreach (sort keys %bad) {
        $pdf = pdf();
        (my $data = $$pdf{out}) =~ s/trailer.*?>>/$bad{$_}/s;
        $data =~ s/xref\n.*/$bad{$_}\n/s if $bad{$_} =~ /^xref/;
        $$pdf{out} = $data;
        &$save("pdf_prev_$_", $pdf->finish('/Root 3 0 R /Info 4 0 R'));
    }
    foreach my $entry ('/W [ 1 4 ]', '/W2 [ 1 4 2 ]', '/Type /Other', '/Filter /FooDecode') {
        $pdf = PdfFile->new(version => '1.5', stream => 1);
        my $root = $pdf->add('<< /Type /Catalog >>');
        $pdf->finish("/Root $root 0 R");
        my ($key) = $entry =~ m{(\w+)};
        $$pdf{out} =~ s{/$key\b *(\[.*?\]|\S+)}{$entry} or $$pdf{out} =~ s{/Root}{$entry /Root};
        &$save('pdf_prev_stream_' . lc(join '', $entry =~ /(\w+)/g), $pdf->finish("/Root $root 0 R /Info " . $pdf->add("<< $info >>") . ' 0 R'));
    }

    # damaged files
    my $simple = pdf({ }, { xmp => 'Damaged' })->{out};
    my %damage = (
        no_eof => sub { s/%%EOF\n//g }, no_startxref => sub { s/startxref/startxxxx/ }, bad_startxref => sub { s/startxref\n\d+/startxref\n12/ },
        far_startxref => sub { s/startxref\n\d+/startxref\n999999/ }, bad_xref => sub { s/ 00000 n/ 00000 x/ }, short_xref => sub { s/xref\n0 \d+\n/xref\n0 99\n/ },
        no_trailer => sub { s/trailer/trayler/ }, no_root => sub { s{/Root}{/Ruut} }, no_size => sub { s{/Size}{/Sice} }, small_size => sub { s{/Size \d+}{/Size 2} },
        text_size => sub { s{/Size (\d+)}{/Size $1x} }, text_size_no_info => sub { s{/Size (\d+)}{/Size $1x}; s{/Info \d+ 0 R}{} },
        bad_offset => sub { s/(\n00000000)(\d\d)( 00000 n)/$1 . sprintf('%.2d', ($2 + 7) % 100) . $3/ge }, bad_object => sub { s/5 0 obj/7 0 obj/ },
        spaces => sub { s/5 0 obj/5\n0\r\nobj/ }, comment => sub { s/5 0 obj\n/5 0 obj % comment\n\n% (more\n/ }, no_end => sub { s/Some.*?>>//s },
        in_dict => sub { s{/Author}{/Author /Foo % /Bar >>\n} }, truncated => sub { $_ = substr($_, 0, 300) }, tail => sub { $_ .= "\0" x 500 },
        long_tail => sub { $_ .= "x" x 1100 }, header => sub { s/%PDF-1.4/%PDF-x.4/ }, garbage => sub { $_ = "junk$_" }, no_stream => sub { s/endstream|stream/xxxxxx/g },
        not_dict => sub { s{/Root \d+}{/Root 2} }, empty => sub { $_ = "%PDF-1.4\n" },
    );
    foreach my $name (sort keys %damage) {
        local $_ = $simple;
        $damage{$name}->();
        &$save("pdf_damaged_$name", $_);
        # (once more with correct positions, for changes that move what follows)
        $_ = $simple;
        $damage{$name}->();
        &$save("pdf_repaired_$name", repaired($_)) if $name =~ /^(comment|in_dict|no_end|no_stream|long_tail|spaces)$/;
    }

    # linearized files
    foreach my $name (qw(yes no no_length)) {
        my $write = sub { my $len = shift;
            my $pdf = PdfFile->new(version => '1.4');
            $pdf->add($name eq 'no_length' ? '<< /Linearized 1 >>' : "<< /Linearized 1 /L $len /O 3 >>");
            my $pages = $pdf->add('<< /Type /Pages /Kids [ ] /Count 0 >>');
            my $root = $pdf->add("<< /Type /Catalog /Pages $pages 0 R >>");
            return $pdf->finish("/Root $root 0 R");
        };
        &$save("pdf_linearized_$name", &$write($name eq 'yes' ? length &$write(100) : 999));
    }

    push @files, pdf_values(), pdf_embedded();
    return @files;
}

# PDF files with values of another type than expected, and unusual syntax
sub pdf_values {
    my @files;
    my $save = sub { my ($name, $data) = @_; push @files, [ "pdf_$name", 'pdf', ref $data ? $$data{out} : $data ] };
    # change the first match in a file, and set the positions of the objects again
    my $changed = sub { my ($pdf, $re, $new) = @_; (my $data = $$pdf{out}) =~ s/$re/$new/s or die "No $re\n"; return repaired($data) };

    # numbers that aren't integers
    my %numbers = (half => '.5', fraction => '4.5', plus => '+3', exp => '1e3', text => '(x)', empty => '()', list => '[ 1 2 ]', none => '');
    foreach (sort keys %numbers) {
        my $n = $numbers{$_};
        &$save("size_$_", &$changed(pdf({ }, { xmp => 'x' }), qr{/Size \d+}, "/Size $n"));
        next if /list/;
        my $pdf = PdfFile->new(version => '1.5', stream => 1);
        my @nums = map { $pdf->reserve } 1..3;
        $pdf->add_compressed({ nums => \@nums }, "<< /Type /Catalog /Pages $nums[1] 0 R /Lang (de) >>", '<< /Type /Pages /Count 0 /Kids [ ] >>', "<< $info >>");
        $pdf->finish("/Root $nums[0] 0 R /Info $nums[2] 0 R");
        my $data = $$pdf{out};
        $data =~ s{/N 3}{/N $n} or die;
        &$save("count_$_", $data);
    }
    # cross-reference streams with other widths and groups of objects
    my $stream = PdfFile->new(version => '1.5', stream => 1);
    my $pages = $stream->add('<< /Type /Pages /Count 0 /Kids [ ] >>');
    my $xref = $stream->finish('/Root ' . $stream->add("<< /Type /Catalog /Pages $pages 0 R /Lang (de) >>") . ' 0 R /Info ' . $stream->add("<< $info >>") . ' 0 R');
    my $n = 0;
    foreach my $w ('1 4 -1', '1 4 0 2', '1 4 x', '(a) 4 1', '0 4 2', '1 2.5 2', '1 4 1.5', '-1 -1 8', '1 4 1e0', '.5 .5 5', '8 8 8', '(x) (y) (z)', '1 5 0', '1 9 1', 'null 5 1') {
        (my $data = $xref) =~ s{/W \[.*?\]}{/W [ $w ]} or die;
        &$save('width' . $n++, $data);
    }
    $n = 0;
    foreach my $index ('0 2 x 4', '0 x 2 4', '0', '(a) 6', '0 (b) 0 6', '1 5', '0 .5 .5 6', '3 3 0 3', '0 1e1', '0 -1 0 6', '0 1 () 5', '', '0 1 1 1 2 1 3 1 4 1 5 1') {
        (my $data = $xref) =~ s{(/W \[)}{/Index [ $index ] $1} or die;
        &$save('index' . $n, $data);
        $data =~ s{/Size \S+}{'/Size ' . (qw(3 4.5 1e1 99 +5))[$n % 5]}e;
        &$save('index_size' . $n++, $data);
    }
    my $encrypted = pdf({ encrypt => { V => 2, R => 3, bits => 128 } }, { xmp => 'x' });
    &$save('encrypted_V1.5', &$changed($encrypted, qr{/V 2}, '/V 1.5'));
    &$save('encrypted_R3.5', &$changed($encrypted, qr{/R 3}, '/R 3.5'));
    # the version in the Root dictionary
    foreach my $version ('/2.1', '3', '(12)', '[ 1 2 ]') {
        (my $name = $version) =~ s/\W+/_/g;
        &$save("root_version$name", pdf({ }, { root => "/Version $version", xmp => 'x' }));
    }
    # strings that continue on the next line, and other escape sequences
    $n = 0;
    foreach my $string ("(a\\\r\nb)", "(a\\\rb\\\n\rc)", "(a\\)", "(\\8\\12\\1234)", "<414 2>", "<41zz42>", "<FEFF0041>", "(\xff\xfea\0b\0)", "(\\376\\377\\000a)", "(\xfe\xff\0a\0)", "(\x18\x1f\x7f\x9f\xad)") {
        &$save('string' . $n++, pdf({ }, { info => "/Subject $string /Keywords $string /AAPL:Keywords [ $string $string ]" }));
    }
    # entries of dictionaries
    $n = 0;
    foreach my $entry ('/Foo (a) /Foo (b)', '/Foo << /A (a) >>>', '/Foo', '/Foo 1 0 R 2 0 R', '/Foo 1 R', '/Foo [1 0 R(a)[[(b)]]]', '(a) (b)', '/ (empty) /Bar (b)', '/Foo/Bar(b)/Baz<</A 1>>/Qux 5', "/Foo\0(a)", '/Foo endobj') {
        &$save('entry' . $n++, pdf({ }, { info => $entry, root => $entry, trailer => $entry, page => $entry, xmp => 'x' }));
    }
    # objects that aren't dictionaries, or only references to them
    foreach my $key (qw(Root Info Metadata Pages)) {
        $n = 0;
        foreach my $object ('NUM 0 R', '[ NUM 0 R ]', '(x)', '[ /Title (in an array) /Count 5 ]', "% comment\n<< /Title (after a comment) >>", '') {
            my $pdf = PdfFile->new;
            my %text = (Info => "<< $info >>", Pages => '<< /Type /Pages /Kids [ ] /Count 0 >>');
            my $pages = $pdf->reserve;
            $text{Root} = "<< /Type /Catalog /Pages $pages 0 R /Metadata " . ($pages + 1) . ' 0 R >>';
            my $num = { Pages => $pages, Metadata => $pages + 1, Root => $pages + 2, Info => $pages + 3 };
            (my $other = $object) =~ s/NUM/$pages + 4/e;
            $pdf->reserve foreach 1..3;
            foreach (qw(Pages Metadata Root Info)) {
                if ($_ eq $key) { $pdf->add($other, undef, $$num{$_}) }
                elsif ($_ eq 'Metadata') { $pdf->add($meta, xmp('x'), $$num{$_}) }
                else { $pdf->add($text{$_}, undef, $$num{$_}) }
            }
            $pdf->add($text{$key} || $meta);
            &$save(lc("object_$key") . $n++, $pdf->finish("/Root $$num{Root} 0 R /Info $$num{Info} 0 R"));
        }
    }
    # items of lists that are linked with each other
    my %next = (
        array => sub { my ($pdf, @n) = @_; return "<< /Title (a) /Next [ $n[0] 0 R $n[1] 0 R ] /Last $n[2] 0 R >>" },
        array_ref => sub { my ($pdf, @n) = @_; return '<< /Title (a) /Next ' . $pdf->add("[ $n[0] 0 R $n[1] 0 R $n[2] 0 R ]") . ' 0 R /Count 4 >>' },
        fetched => sub { my ($pdf, @n) = @_; return "<< /First $n[0] 0 R /Next $n[0] 0 R /Count 1 >>" },
        later => sub { my ($pdf, @n) = @_; return "<< /Next $n[0] 0 R /First $n[0] 0 R /Count 1 >>" },
        missing => sub { return '<< /Title (a) /Next 99 0 R /Count 2 >>' },
        number => sub { my $pdf = shift; return '<< /Title (a) /Next ' . $pdf->add('12') . ' 0 R /Count 2 >>' },
        chain => sub { my ($pdf, @n) = @_; return "<< /First $n[3] 0 R /Next $n[1] 0 R >>" },
    );
    foreach (sort keys %next) {
        my $link = $next{$_};
        &$save("next_$_", pdf({ }, { objects => sub {
            my $pdf = shift;
            my @n = map { $pdf->add("<< /Title ($_) >>") } 1..3;
            my @chain = map { $pdf->reserve } 1..55;
            $pdf->add("<< /Title ($_) /Next $chain[$_ + 1] 0 R /Foo $_ >>", undef, $chain[$_]) foreach 0..53;
            $pdf->add('<< /Title (end) >>', undef, $chain[54]);
            return (root => '/Outlines ' . $link->($pdf, @n, $chain[0]));
        } }));
    }
    # entries which are deprecated in newer versions
    &$save('deprecated', pdf({ version => '2.0' }, { info => '/Keywords (a) /ModDate (D:20200102030405Z) /Foo (b) /Trapped /True', xmp => 'x' }));
    # values of the file ID, which is changed when the file is written
    $n = 0;
    foreach my $id ('[ (a) ]', '[ (a) (abc) ]', "[ (a) ('bc) ]", "[ (a) (\\)bc) ]", "[ (a) (\xfe) ]", '[ (a) () ]', '[ <aF> <aF> ]', '[ <f> <f> ]', '[ /a /b ]', '(abc)', '') {
        &$save('id' . $n++, &$changed(pdf({ }, { xmp => 'x' }), qr{/ID \[.*?\]}, $id && "/ID $id"));
    }
    # objects with strings that are encrypted again when the file is written
    foreach my $encrypt ({ V => 1, R => 2 }, { V => 4, R => 4, bits => 128, method => 'AESV2' }) {
        my $pdf = PdfFile->new(version => '1.5', stream => 1, nl => "\r", encrypt => $encrypt);
        my @nums = map { $pdf->reserve } 1..4;
        $pdf->add_compressed({ nums => \@nums }, "<< /Type /Catalog /Pages $nums[1] 0 R /Lang " . str('de') . ' >>', '<< /Type /Pages /Count 0 /Kids [ ] >>',
            "<< $info /Keywords " . str('a b ' x 30) . ' /Foo [ ' . str("x\n" x 50) . ' << /A ' . str('b' x 100) . " >> ] /Subject $nums[3] 0 R /Bar /baz >>", str("In a stream\n" x 10));
        &$save("encrypt_again_V$$encrypt{V}", $pdf->finish("/Root $nums[0] 0 R /Info $nums[2] 0 R"));
    }
    # dates
    my @dates = map { str($_) } 'D:', 'D:200507', "D:20050711123456+01'", "D:20050711123456+1'2", "D:20050711123456Z00'00'", 'D:2005-07-11', '191050711123456', 'D:2005 07 11 12 34 56', "\xfe\xff\0D\0:\0002\0000\0000\0005", "D:20050711123456+123'456";
    &$save('dates', pdf({ }, { info => join(' ', '/ModDate', $dates[0], map { "/Date#23$_ $dates[$_]" } 1..$#dates) }));
    foreach my $i (1..$#dates) { &$save("date$i", pdf({ }, { info => "/ModDate $dates[$i] /SourceModified $dates[$i]" })) }
    return @files;
}

# PDF files with other metadata and images
sub pdf_embedded {
    my @files;
    my $save = sub { my ($name, $data, $ext) = @_; push @files, [ $name, $ext || 'pdf', ref $data ? $$data{out} : $data ] };
    my $jpg = slurp("$images/Writer.jpg");
    my $icc = slurp("$images/ICC_Profile.icc");
    my $ps = "%!PS-Adobe-3.0\n%%Title: (In a stream)\n%%Creator: Test\n%%EndComments\n";
    $ps .= "%%BeginDocument: inner\n%%Title: (Inner)\n%%EndDocument\n";

    # everything on a page
    my $page = sub {
        my $pdf = shift;
        my $image = sub { my ($filter, $data, $more) = @_; return $pdf->add("<< /Type /XObject /Subtype /Image /Width 8 /Height 6 /Filter $filter $more >>", $data) . ' 0 R' };
        my @im = (&$image('/DCTDecode', $jpg, '/ColorSpace /DeviceRGB'), &$image('[ /ASCII85Decode /DCTDecode ]', ascii85($jpg), '/ColorSpace [ /ICCBased 1 0 R ]'),
            &$image('/FlateDecode', compress('x'), ''), &$image('/JPXDecode', 'not an image', ''));
        my $form = $pdf->add('<< /Type /XObject /Subtype /Form >>', 'q Q') . ' 0 R';
        my $profile = $pdf->add('<< /N 3 /Filter /FlateDecode >>', compress($icc)) . ' 0 R';
        my $piece = $pdf->add($meta, xmp('Piece')) . ' 0 R';
        my $mc = $pdf->add('<< /Metadata ' . $pdf->add($meta, xmp('Properties')) . ' 0 R >>') . ' 0 R';
        my $resources = "/XObject << /Im0 $im[0] /Im1 $im[1] /Fm0 $form /Im3 $im[2] /Im4 $im[3] /Im5 $im[0] /X6 $im[0] >> /ColorSpace << /CS0 [ /ICCBased $profile ] /CS1 $profile >>" .
            " /Properties << /MC0 $mc /MC1 $mc /MC2 << /Metadata $piece >> >>";
        return (page => "/MediaBox [ 0 0 10 20.5 ] /Metadata $piece /Resources << $resources >>", pages => '/MediaBox [ 0 0 612 792 ]');
    };
    &$save('pdf_page', pdf({ }, { objects => $page, xmp => 'Main' }));
    &$save('pdf_page_encrypted', pdf({ version => '1.6', encrypt => { V => 4, R => 4, bits => 128, method => 'AESV2' } }, { objects => $page, xmp => 'Main' }));
    # pages in pages
    &$save('pdf_kids', pdf({ }, { objects => sub { my $pdf = shift;
        my @kids;
        foreach my $i (1..3) {
            my $xmp = $pdf->add($meta, xmp("Page $i"));
            push @kids, $pdf->add("<< /Type /Page /Metadata $xmp 0 R >>") . ' 0 R';
        }
        return (page => "/Kids [ @kids ]") } }));
    # private data of applications
    my $piece = sub { my ($name, $data) = @_; return sub { my $pdf = shift;
        my @n = map { $pdf->add('<< >>', $_) . ' 0 R' } @$data;
        my $private = $name eq 'AdobePhotoshop' ? "/ImageResources $n[0]" : "/AIMetaData $n[0] /AIPrivateData1 $n[1] /AIPrivateData2 $n[2] /AIPDFPrivateData1 $n[3] /AIPrivateData9 $n[4] " .
            '/RoundTripVersion 11 /ContainerVersion 12 /CreatorVersion 13.5';
        return (page => "/PieceInfo << /$name << /LastModified " . str('D:2005') . " /Private << $private >> >> >>") } };
    my @ai = ($ps, "%AI Data\r\n%%Title: (Joined)\r\n%%Crea", "tor: Me\r\n", "%%Title: (PDF private)\n", 'unused');
    &$save('pdf_illustrator', pdf({ }, { objects => &$piece('Illustrator', \@ai) }));
    &$save('pdf_illustrator', pdf({ }, { objects => &$piece('Illustrator', \@ai) }), 'ai');
    &$save('pdf_photoshop', pdf({ }, { objects => &$piece('AdobePhotoshop', [ "8BIM\x04\x04\0\0\0\0\0\x0c\x1c\x02\x05\0\x07A title" ]) }));
    # permissions and signatures
    my $sign = '<< /Type /Sig /Name ' . str('Signer') . ' /Location ' . str('Here') . ' /M ' . str("D:20050711123456+01'00'") . ' /Reason ' . str('Test') . ' /ContactInfo ' . str('me') .
        ' /Prop_AuthTime 3700 /Prop_AuthType /PIN /Reference [ << /Type /SigRef /TransformParams << /P 2 /Annots [ /Create /Delete ] /Document [ /FullSave ] /Form [ /Export ] ' .
        '/EF [ /Create ] /Signature [ /Modify ] /Msg ' . str('Hello') . ' /Action /Include /Fields [ ' . str('f1') . ' ' . str('f2') . ' ] >> >> ] >>';
    &$save('pdf_signed', pdf({ }, { objects => sub { my $pdf = shift; my $n = $pdf->add($sign); my $m = $pdf->add($sign);
        return (root => "/Perms << /DocMDP $n 0 R /UR3 $m 0 R /FieldMDP $sign >> /MarkInfo << /Marked true >>") } }));
    foreach my $form ('/Fields [ ]', '/Fields [ 1 0 R ]', '/Fields [ 1 0 R ] /XFA [ ]', '/XFA 1 0 R') {
        (my $name = $form) =~ s/\W+/_/g;
        &$save("pdf_form$name", pdf({ }, { root => "/AcroForm << $form >> /MarkInfo << /Marked false >>" }));
    }
    # C2PA manifests in an embedded file
    my $jumbf = "\0\0\0\x2f" . 'jumb' . "\0\0\0\x27" . "jumdc2pa\0\x11\0\x10\x80\0\0\xaa\0\x38\x9b\x71\x03test name 1234\0";
    foreach my $relation ('/C2PA_Manifest', '/Data') {
        &$save('pdf_af_' . lc(substr $relation, 1, 4), pdf({ }, { objects => sub { my $pdf = shift;
            my $n = $pdf->add('<< /Type /EmbeddedFile >>', $jumbf);
            return (root => "/AF [ << /Type /Filespec /AFRelationship $relation /EF << /F $n 0 R >> >> ]") } }));
    }
    # arrays in place of dictionaries, and keys with a special meaning
    &$save('pdf_arrays', pdf({ }, { objects => sub { my $pdf = shift;
        my $pairs = $pdf->add('[ /Count 5 /Type /Page /Metadata ' . $pdf->add($meta, xmp('In an array')) . ' 0 R /Odd ]');
        my $short = $pdf->add('[ /Count ]');
        my $last = $pdf->add('<< /Count 7 >>');
        my $list = $pdf->add("[ $pairs 0 R $short 0 R (x) ]");
        return (page => "/Kids [ [ /Count 1 /Count 2 ] [ /Count ] $pairs 0 R $short 0 R 0 $last 0 R ]",
            pages => "/Resources << /ColorSpace [ /ICCBased 1 0 R ] >> /MediaBox $list 0 R") } }));
    &$save('pdf_special_keys', pdf({ }, { info => join(' ', map { "/$_ " . str("value of $_") } 0, 1, '00', '-', 'a', 'a_b-c', '_x', qw(NOTES GROUPS PROCESS_PROC WRITABLE EXTRACT_UNKNOWN
        VARS TABLE_NAME Title2 _tags _stream _needCrypt Main Info Error Warning FileType), "caf\xc3\xa9", "\xe9", 'A#e9', 'a%41', '#', '##', "A\\b", 'x:y'),
        root => '/0 1 /GROUPS << /0 1 >> /NOTES (x)' }));
    # streams that take ExifTool too long to decrypt
    foreach my $encrypt ({ V => 4, R => 4, bits => 128, method => 'AESV2' }, { V => 5, R => 5, bits => 256, method => 'AESV3' }) {
        next unless wanted("pdf_large_$$encrypt{method}.pdf");
        &$save("pdf_large_$$encrypt{method}", pdf({ version => '1.7', encrypt => $encrypt }, { objects => sub { my $pdf = shift;
            my $profile = $pdf->add('<< /N 3 >>', $icc . "\0" x 12000) . ' 0 R';
            my $large = $pdf->add($meta, xmp('Large', 2000)) . ' 0 R';
            my $small = $pdf->add($meta, xmp('Small', 300)) . ' 0 R';
            my $other = $pdf->add('<< /Subtype /XML >>', xmp('Without type', 300)) . ' 0 R';
            my $image = $pdf->add('<< /Type /XObject /Subtype /Image /Filter /DCTDecode >>', $jpg . "\0" x 12000) . ' 0 R';
            return (root => "/Metadata $large", page => "/Metadata $small /Resources << /ColorSpace << /CS0 [ /ICCBased $profile ] >> /XObject << /Im0 $image >> >>",
                pages => "/Metadata $other") } }));
    }
    # links that lead back, and deep nesting
    &$save('pdf_nested', pdf({ }, { page => '/Kids ' . '<< /Kids ' x 60 . '<< /Count 7 >>' . ' >>' x 60 }));
    &$save('pdf_next', pdf({ }, { objects => sub { my $pdf = shift;
        my @n = map { $pdf->reserve } 1..5;
        foreach (0..4) { $pdf->add('<< /Title ' . str("Item $_") . ($_ < 4 ? " /Next $n[$_+1] 0 R" : " /Next $n[0] 0 R") . " /Prev $n[$_-1] 0 R /Foo [ 1 2 [ /a ] ] >>", undef, $n[$_]) }
        return (root => "/Outlines << /First $n[0] 0 R /Last $n[4] 0 R /Count 5 >>") } }));
    return @files;
}

#------------------------------------------------------------------------------
# PostScript

# Block of hexadecimal data as Photoshop writes it
sub block {
    my ($name, $data, $start) = @_;
    my $end = $name;
    $end =~ s/Begin/End/;
    $end =~ s/begin/end/;
    return $name . (defined $start ? $start : ': ' . length $data) . "\n" . join('', map { "% $_\n" } unpack '(A64)*', uc unpack 'H*', $data) . "$end\n";
}

# File with a header in binary format
# Inputs: 0) PostScript, 1) hash reference: tif, wmf => data, end => bytes to add to the length,
#         start => position of the PostScript, tail => data at the end, swap => 1 to put it first
sub dos_eps {
    my ($ps, $opt) = @_;
    my ($tif, $wmf) = map { defined $_ ? $_ : '' } @$opt{qw(tif wmf)};
    my $tail = $$opt{tail} || '';
    my $len = length($ps) + ($$opt{end} || 0);
    my @pos = $$opt{swap} ? (30, 30 + length $ps) : (30 + length("$wmf$tif"), 30);
    my $start = defined $$opt{start} ? $$opt{start} : $pos[0];
    my $header = "\xc5\xd0\xd3\xc6" . pack('V6v', $start, $len, length $wmf ? ($pos[1], length $wmf) : (0, 0),
        length $tif ? ($$opt{base} || $pos[1] + length $wmf, length $tif) : (0, 0), 0xffff);
    return $$opt{swap} ? "$header$ps$wmf$tif$tail" : "$header$wmf$tif$ps$tail";
}

# Comments and code as Illustrator writes them, with compressed data
sub illustrator {
    my ($data, $header) = @_;
    return "%!PS-Adobe-3.0 \n%%Creator: Adobe Illustrator(R) 24.0\n%%AI8_CreatorVersion: 24.0.1\n%%Title: (Outer)\n%AI5_FileFormat 14.0\n%AI12_BuildNumber: 341\n" .
        "%AI9_ColorModel: 1\n%AI3_ColorUsage: Color\n%AI5_RulerUnits: 2\n%AI5_NumLayers: 1\n%%EndComments\n%AI12_CompressedData" . ($header || '') . $data;
}

sub postscript_files {
    my @files;
    my $save = sub { my ($name, $data, $ext) = @_; push @files, [ $name, $ext || 'ps', $data ] };
    my $icc = slurp("$images/ICC_Profile.icc");
    my $tif = slurp("$images/GeoTiff.tif");
    my $irb = "8BIM\x04\x04\0\0\0\0\0\x1c\x1c\x02\x05\0\x07A title\x1c\x02\x19\0\x03one\x1c\x02\x19\0\x03two" . "8BIM\x03\xed\0\0\0\0\0\x10\0\x48\0\0\0\1\0\1\0\x48\0\0\0\1\0\1";

    my $comments = join "\n", '%%Title: (A title)', '%%Creator: Someone', '%%CreationDate: (7/18/05 2:33 PM)', '%%ModDate: 2005:07:18 14:33:00', '%%For: (Me) (You)', '%%Pages: 2',
        '%%BoundingBox: 10 20 110 220', '%%Keywords: one', '%%+ two', '%%+ three', '%%Unknown: x', '%%Copyright: (c\) 2005', '%%Author:', '%%Subject:No space', '%%EndComments', '';
    my $rest = join "\n", '%%BeginProlog', '/x { } def', '%%EndProlog', '%%Page: 1 1', '0 0 moveto', '%%Title: (Second title)', 'showpage', '%%Trailer', '%%EOF', '';
    my $eps = "%!PS-Adobe-3.0 EPSF-3.0\n$comments$rest";
    my $ps = "%!PS-Adobe-3.0\n$comments$rest";

    # line breaks, and first lines
    &$save('ps_simple', $ps);
    &$save('eps_simple', $eps, 'eps');
    my %breaks = (cr => "\r", crlf => "\r\n", lfcr => "\n\r", crcr => "\r\r");
    foreach (sort keys %breaks) {
        (my $data = $eps) =~ s/\n/$breaks{$_}/g;
        &$save("eps_$_", $data, 'eps');
    }
    my $n = 0;
    (my $mixed = $eps) =~ s/\n/("\n", "\r", "\r\n", "\n", "\r\n", "\r", "\n\r")[$n++ % 7]/ge;
    &$save('eps_mixed', $mixed, 'eps');
    $n = 0;
    ($mixed = $eps) =~ s/\n/("\r", "\r", "\n", "\r\n", "\r")[$n++ % 5]/ge;
    &$save('eps_mixed2', $mixed, 'eps');
    &$save('ps_one_line', '%!PS-Adobe-3.0');
    &$save('ps_long_line', '%!PS-Adobe-3.0' . ' ' x 300 . "\n%%Title: x\n");
    &$save('ps_short', "%!PS\n%%Title: x\n");
    &$save('ps_tiny', "%!P");
    &$save('ps_adobe', "%!Adobe-PS\n%%Title: (Adobe)\n");
    &$save('ps_adobe_bad', "%!Adobe-XX\n%%Title: (Adobe)\n");
    &$save('ps_illustrator', "%!PS-Adobe-3.0\n%%Creator: Adobe Illustrator 88\n%%Title: (AI)\n", 'ai');
    &$save('ps_no_extension', "%!PS-Adobe-3.0\n%%Creator: Adobe Illustrator 88\n%%Title: (AI)\n", 'dat');

    # values
    &$save('ps_values', join "\n", '%!PS-Adobe-3.0', '%%Title: (Some \(text\) \\\\ \101\7z\t\n\q (nested (more)) end)', '%%Creator: (a) (b)(c\)) (d', '%%For: (a\\\\) (b\\\\\)c)',
        '%%Author: \101 (x)', '%%Subject: ()', '%%Keywords: (one)', '%%+(two)', '%%+ (three', '%%+four)', '%%Version: ((x)', '%%Routing: (x))', "%%Copyright: (caf\xe9 \\351)", '');
    &$save('ps_single_percent', join "\n", '%!PS-Adobe-3.0', '%Title: no', '%ImageData: 100 200 8 3 0 1 2 "beginimage"', '%AI9_ColorModel: 2', '%%AI5_TargetResolution: 800', '%AI8_CreatorVersion: 9', '');
    &$save('ps_image_data', join "\n", '%!PS-Adobe-3.0', '%%ImageData: 100 200 8 3 0 1 2 "beginimage"', '%%ImageData: 101 201 8', '%%BoundingBox: (atend)', '%%BoundingBox: -1 2 3 4', '');
    &$save('ps_atend', join "\n", '%!PS-Adobe-3.0', '%%BoundingBox: (atend)', '%%Pages: (atend)', '%%EndComments', '%%Trailer', '%%BoundingBox: 1 2 3 4', '%%Pages: 7', '');
    &$save('ps_special_keys', join "\n", '%!PS-Adobe-3.0', map({ "%%$_: 1" } qw(NOTES GROUPS PROCESS_PROC WRITE_PROC PREFERRED VARS TABLE_NAME SHORT_NAME TIFFPreview EmbeddedFileName begin_xml_packet)), '');
    &$save('ps_continued_end', "%!PS-Adobe-3.0\n%%Title: (a\n%%+b");

    # blocks
    my $xmp = xmp('In a block');
    my $xmp_block = '%begin_xml_packet: ' . length($xmp) . "\n$xmp\n%end_xml_packet\n";
    my $blocks = block('%BeginPhotoshop', $irb) . block('%%BeginICCProfile', $icc, ': (Photoshop Profile) -1 Hex') . "%begin_xml_code\n$xmp_block" . "%end_xml_code\n";
    &$save('eps_blocks', "%!PS-Adobe-3.0 EPSF-3.0\n$comments$blocks$rest", 'eps');
    (my $cr = "%!PS-Adobe-3.0 EPSF-3.0\n$comments$blocks$rest") =~ s/\n/\r/g;
    &$save('eps_blocks_cr', $cr, 'eps');
    &$save('eps_blocks_case', "%!PS-Adobe-3.0 EPSF-3.0\n" . block('%%beginphotoshop', $irb) . block('%BEGINICCPROFILE', $icc) . "%%Begin_XML_Packet: 10\n$xmp\n%%end_xml_packet\n", 'eps');
    &$save('eps_empty_blocks', "%!PS-Adobe-3.0 EPSF-3.0\n" . block('%BeginPhotoshop', '') . block('%%BeginICCProfile', '') . "%begin_xml_packet: 0\n%end_xml_packet\n%%Title: x\n", 'eps');
    &$save('eps_bad_blocks', "%!PS-Adobe-3.0 EPSF-3.0\n" . block('%BeginPhotoshop', "8BIM\x04\x04\0\0\0\0\xff") . block('%%BeginICCProfile', substr $icc, 0, 100) . "%begin_xml_packet: 5\n<xmp>\n%end_xml_packet\n", 'eps');
    foreach my $end (qw(EndPhotoshop EndICCProfile end_xml_packet)) {
        (my $data = "%!PS-Adobe-3.0 EPSF-3.0\n$comments$blocks$rest") =~ s/%+$end/%%Other/;
        &$save("eps_no_$end", $data, 'eps');
    }
    # XMP without a block around it
    &$save('eps_stray_xmp', "%!PS-Adobe-3.0 EPSF-3.0\n%%Title: x\nbefore\n$xmp\n%%Creator: after\n", 'eps');
    (my $one_line = $xmp) =~ s/\n/ /g;
    &$save('eps_stray_line', "%!PS-Adobe-3.0 EPSF-3.0\n%%Title: x\n$one_line\n%%Creator: after\n", 'eps');
    &$save('eps_stray_last', "%!PS-Adobe-3.0 EPSF-3.0\n%%Title: x\n$one_line", 'eps');
    &$save('eps_stray_open', "%!PS-Adobe-3.0 EPSF-3.0\n%%Title: x\n" . substr($xmp, 0, 300), 'eps');
    &$save('eps_stray_cr', "%!PS-Adobe-3.0 EPSF-3.0\r%%Title: x\r$xmp\r%%Creator: after\r", 'eps');

    # documents in documents
    my $inner = "%!PS-Adobe-3.0\n%%Title: (Inner)\n%%Creator: (Other)\n";
    my $docs = "%%BeginDocument: (first.eps)\n$inner$xmp_block" . "%%BeginDocument: second\n$inner%%EndDocument\n%%BeginDocument\n$inner%%EndDocument\n%%EndDocument\n%%BeginDocument: third.eps\n$inner%%EndDocument\n%%Title: (Not in there)\n";
    &$save('ps_documents', "%!PS-Adobe-3.0\n%%Title: (Outer)\n%%EndComments\n$docs");
    &$save('ps_documents_open', "%!PS-Adobe-3.0\n%%Title: (Outer)\n%%EndComments\n%%BeginDocument: a\n%%BeginDocument: b\n$inner%%EndDocument\n");
    &$save('ps_documents_case', "%!PS-Adobe-3.0\n%%Title: (Outer)\n%%BEGINDOCUMENT: a\n$inner%%ENDDOCUMENT\n%%Creator: x\n");
    # binary data
    &$save('ps_binary', "%!PS-Adobe-3.0\n%%BeginBinary: 30\n%%Title: (Not a title, really)\n\0%%EndBinary\n%%Title: (The title)\n");
    &$save('ps_binary_none', "%!PS-Adobe-3.0\n%%BeginBinary:\n%%Title: (Still a title)\n%%EndBinary\n");
    &$save('ps_binary_long', "%!PS-Adobe-3.0\n%%BeginBinary: 3000\n%%Title: (Not a title)\n%%EndBinary\n");

    # compressed data of Illustrator
    my $long = "%%Title: (Compressed)\n%%Creator: (Inside)\n" . "%%Unknown: $xmp_block" . join('', map { "$_ $_ moveto\n" } 1..2000);
    my $header = "\n%%BeginData: 100 Binary Bytes\n%%EndData\r\n";
    (my $start = illustrator('')) =~ s/\n/\r/g;
    &$save('ai_compressed', $start . compress($long), 'ai');
    &$save('ai_compressed_ps', $start . compress("%!PS-Adobe-3.0\n$long"), 'ai');
    &$save('ai_compressed_header', illustrator(compress($long), $header), 'ai');
    &$save('ai_compressed_ends', illustrator(substr(compress($long), 0, 3000), $header), 'ai');
    &$save('ai_compressed_lf', illustrator(compress($long)), 'ai');
    &$save('ai_compressed_bad', illustrator("\n" . compress($long)), 'ai');
    &$save('ai_compressed_short', illustrator(substr compress($long), 0, 3000), 'ai');
    &$save('ai_compressed_twice', illustrator(compress(illustrator(compress("%%Title: (Deep)\n"), $header)), $header), 'ai');

    # headers in binary format
    my $wmf = "\xd7\xcd\xc6\x9a" . "\0" x 40;
    &$save('dos_tiff', dos_eps($eps, { tif => $tif }), 'eps');
    &$save('dos_tiff_end', dos_eps($eps, { tif => $tif, swap => 1 }), 'eps');
    &$save('dos_wmf', dos_eps($eps, { wmf => $wmf }), 'eps');
    &$save('dos_both', dos_eps($eps, { wmf => $wmf, tif => $tif }), 'eps');
    &$save('dos_none', dos_eps($eps, { }), 'eps');
    &$save('dos_tail', dos_eps($eps, { tail => "%%Title: (After the end)\n%%Subject: none\n" }), 'eps');
    &$save('dos_middle', dos_eps($eps, { end => -120 }), 'eps');
    &$save('dos_long', dos_eps($eps, { end => 1000 }), 'eps');
    &$save('dos_start', dos_eps($eps, { start => 33 }), 'eps');
    &$save('dos_bad_tiff', dos_eps($eps, { tif => 'II*' . 'x' x 50 }), 'eps');
    &$save('dos_bad_tiff2', dos_eps($eps, { tif => "II*\0\x80\0\0\0" . 'x' x 50 }), 'eps');
    &$save('dos_tiff_offset', dos_eps($eps, { tif => $tif, base => 1000000 }), 'eps');
    &$save('dos_short', substr(dos_eps($eps, { }), 0, 20), 'eps');
    &$save('dos_font', dos_eps("%!PS-AdobeFont-1.0: Test\n/FullName (Test) def\n", { }), 'eps');

    # fonts
    my $font = join "\n", '%%Title: Font', '% Some notes', '%  about it', '%', '%No space', '/FontInfo 9 dict dup begin', '/version (1.0) readonly def', '/Notice (Text \(c\) \101) readonly def',
        '/FullName (Test Font) def', '  /Weight (Bold) def', '/ItalicAngle -12.5 def', '/isFixedPitch false def', '/Unknown 1 def', 'currentdict end', '/FontName /TestFont def', '';
    &$save('font_adobe', "%!PS-AdobeFont-1.0: Test 1.0\n$font", 'pfa');
    &$save('font_type1', "%!FontType1-1.0: Test 1.0\n$font", 'pfa');
    &$save('font_bitstream', "%!PS-Bitstream 1.0: Test 1.0\n$font", 'ps');
    &$save('font_no_comment', "%!PS-AdobeFont-1.0: Test\n/FullName (Test) def\n%%Title: x\n", 'pfa');
    return @files;
}

#------------------------------------------------------------------------------
# InDesign

my $header_guid = pack 'H*', 'de39397951884b6c8e63eef8aee0dd38';
my $trailer_guid = pack 'H*', 'fdcedb70f7864b4fa4d3c728b3417106';

# Contiguous object with a stream
# Inputs: 0) data, 1) hash reference: class, len => values for the header
sub object {
    my ($data, $opt) = @_;
    my $class = defined $$opt{class} ? $$opt{class} : 0x40000001;
    my $ids = pack 'V2', 7, $class;
    my $len = defined $$opt{len} ? $$opt{len} : length $data;
    return $header_guid . $ids . pack('V2', $len, 0) . $data . ($$opt{trailer} || $trailer_guid) . ($$opt{ids} || $ids) . pack('V2', $len, 0);
}

# Inputs: 0) list of objects, 1) hash reference: order => N or V, seq => numbers of the two
#         master pages, pages => number of pages, count => number in the master page if it is
#         wrong, tail => data at the end, no_padding => flag
sub indesign {
    my ($objects, $opt) = @_;
    my $guid = pack 'H*', '0606edf5d81d46e5bd31efe7fe74b71d';
    my ($order, $seq, $pages) = ($$opt{order} || 'V', $$opt{seq} || [ 1, 2 ], defined $$opt{pages} ? $$opt{pages} : 2);
    my $count = $$opt{count} || $pages;
    my $data = '';
    foreach my $i (0, 1) {
        my $page = $guid . ($$opt{type} || 'DOCUMENT') . chr($order eq 'V' ? 1 : 2);
        $page = "\0" x 16 . substr($page, 16) if $i and $$opt{no_second};
        $page .= "\0" x (264 - length $page) . pack('V2', $$seq[$i], 0) . "\0" x 8 . pack('V', $i == ($$seq[1] > $$seq[0] ? 1 : 0) ? $count : 99);
        $data .= $page . "\0" x (4096 - length $page);
    }
    $data .= 'x' x (4096 * ($pages - 2)) if $pages > 2;
    $data .= join '', @$objects;
    $data .= $$opt{tail} if defined $$opt{tail};
    $data .= "\0" x (-length($data) % 4096) unless $$opt{no_padding};
    return $data;
}

sub indesign_files {
    my @files;
    my $save = sub { my ($name, $data) = @_; push @files, [ $name, 'indd', $data ] };
    my $xmp = xmp('InDesign', 2);
    my $stream = sub { my ($order, $more) = @_; return pack($order, length($xmp) + ($more || 0)) . $xmp };
    my $other = object('some other data' x 10);
    my $short = object('short');

    &$save('ind_little', indesign([ $short, $other, object(&$stream('V')), $other ]));
    &$save('ind_big', indesign([ $other, object(&$stream('N')) ], { order => 'N', seq => [ 5, 4 ], pages => 3 }));
    &$save('ind_book', indesign([ object(&$stream('V')) ], { type => 'BOOKFILE' }));
    &$save('ind_two', indesign([ object(&$stream('V')), object(&$stream('V')) ]));
    &$save('ind_no_xmp', indesign([ $other ]));
    &$save('ind_no_objects', indesign([ ]));
    &$save('ind_read_only', indesign([ object(&$stream('V'), { class => 1 }) ]));
    &$save('ind_long_word', indesign([ object(&$stream('V', 10)) ]));
    &$save('ind_short_word', indesign([ object(&$stream('V', -30)) ]));
    &$save('ind_order', indesign([ object(&$stream('N')) ]));
    &$save('ind_bad_trailer', indesign([ object(&$stream('V'), { trailer => 'x' x 16 }), $other ]));
    &$save('ind_other_trailer', indesign([ object(&$stream('V'), { ids => "\1" x 8 }), $other ]));
    &$save('ind_no_padding', indesign([ object(&$stream('V')) ], { no_padding => 1 }));
    &$save('ind_garbage', indesign([ object(&$stream('V')) ], { tail => 'garbage' x 10 }));
    &$save('ind_long_garbage', indesign([ object(&$stream('V')) ], { tail => 'garbage' x 800 }));
    &$save('ind_short_garbage', indesign([ object(&$stream('V')) ], { tail => 'garbage', no_padding => 1 }));
    &$save('ind_long_object', indesign([ object('some data' x 10, { len => 100000 }) ], { no_padding => 1 }));
    &$save('ind_truncated', substr indesign([ object(&$stream('V')) ]), 0, 8192 + 200);
    &$save('ind_pages', indesign([ object(&$stream('V')) ], { pages => 1 }));
    &$save('ind_many_pages', indesign([ object(&$stream('V')) ], { count => 0xffff }));
    &$save('ind_large', indesign([ object(&$stream('V')) ], { count => 0xfffff }));
    &$save('ind_second_page', indesign([ object(&$stream('V')) ], { no_second => 1 }));
    &$save('ind_one_page', substr indesign([ ]), 0, 5000);
    my $data = indesign([ object(&$stream('V')) ]);
    substr($data, 24, 1) = substr($data, 4096 + 24, 1) = "\3";
    &$save('ind_byte_order', $data);
    return @files;
}

#------------------------------------------------------------------------------

-d $out or mkdir $out or die "Can't create $out: $!\n";
my %seen;
foreach (pdf_files(), postscript_files(), indesign_files()) {
    my ($name, $ext, $data) = @$_;
    die "There are two files $name.$ext\n" if $seen{"$name.$ext"}++;
    next unless wanted("$name.$ext");
    open my $fh, '>:raw', "$out/$name.$ext" or die "Can't write $out/$name.$ext: $!\n";
    print $fh $data or die;
    close $fh or die;
}
