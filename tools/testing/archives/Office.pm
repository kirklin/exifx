# SPDX-License-Identifier: GPL-3.0-or-later
#
# Documents that are ZIP archives: Office Open, OpenDocument, IDML, EPUB, iWork and Capture One.

package Office;

use strict;
use warnings;
use Common;
use Zip;

my $xml = qq(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n);
my ($jpeg, $tiff);

sub write_files {
    ($jpeg, $tiff) = (image('Writer.jpg'), image('ExifTool.tif'));
    office_open();
    open_document();
    books();
    iwork();
    capture_one();
}

# Write an archive
# Inputs: 0) its name, 1) reference to a list of names and data, 2) files with a damaged header, 3) comment
sub archive {
    my ($name, $files, $bad, $comment) = @_;
    my $zip = Zip->new;
    for (my $i = 0; $i < @$files; $i += 2) {
        my $file = $$files[$i];
        my $data = $$files[$i + 1];
        my %bad = grep({ $_ eq $file } @{$bad || []}) ? (local => { crc => 1 }, raw => "\xff" x 20) : ();
        $zip->add($file, $data, method => length $data > 20 ? 8 : 0, %bad);
    }
    put("office/$name", $zip->data(comment => $comment // ''));
}

my $office = 'http://schemas.openxmlformats.org/officeDocument/2006';
my $app = $xml . <<"END";
<Properties xmlns="$office/extended-properties" xmlns:vt="$office/docPropsVTypes">
<Template>Normal.dotm</Template><TotalTime>62</TotalTime><Pages>1</Pages><Words>5</Words><Characters>30</Characters>
<Application>Microsoft Office Word</Application><DocSecurity>4</DocSecurity><Lines>1</Lines><ScaleCrop>false</ScaleCrop>
<HeadingPairs><vt:vector size="4" baseType="variant"><vt:variant><vt:lpstr>Title</vt:lpstr></vt:variant><vt:variant><vt:i4>1</vt:i4>
</vt:variant><vt:variant><vt:lpstr>Heads</vt:lpstr></vt:variant><vt:variant><vt:i4>3</vt:i4></vt:variant></vt:vector></HeadingPairs>
<TitlesOfParts><vt:vector size="3" baseType="lpstr"><vt:lpstr>One</vt:lpstr><vt:lpstr></vt:lpstr><vt:lpstr>Three &amp; four</vt:lpstr>
</vt:vector></TitlesOfParts><Company>Ex &lt;am&gt; ple_x000d__x000A_line2_x20ac_</Company><LinksUpToDate>true</LinksUpToDate>
<SharedDoc>maybe</SharedDoc><HyperlinksChanged>false</HyperlinksChanged><AppVersion>12.0000</AppVersion><newThing>abc</newThing>
<Sub><part>1</part><other>2</other></Sub></Properties>
END
my $core = $xml . utf8(<<"END");
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties"
 xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/"
 xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>A title \x{e9}\x{4e2d}</dc:title><dc:subject>Subj</dc:subject>
<dc:creator>Me</dc:creator><cp:keywords>a, b</cp:keywords><dc:description>Desc
two</dc:description><cp:lastModifiedBy>You</cp:lastModifiedBy><cp:revision>3</cp:revision>
<cp:lastPrinted>2020-01-02T03:04:05Z</cp:lastPrinted><dcterms:created xsi:type="dcterms:W3CDTF">2021-05-17T13:45:00Z</dcterms:created>
<dcterms:modified xsi:type="dcterms:W3CDTF">2021-05-18T13:45:00Z</dcterms:modified><cp:category>Cat</cp:category>
<cp:contentStatus>Final</cp:contentStatus><dc:language>en</dc:language><dc:foo>unknown dc</dc:foo></cp:coreProperties>
END

# User-defined properties: name, type and value of each one
sub custom_properties {
    my $id = 1;
    return $xml . qq(<Properties xmlns="$office/custom-properties" xmlns:vt="$office/docPropsVTypes">) . join('', map {
        my ($name, $type, $value) = @$_;
        ++$id;
        utf8(qq(<property fmtid="{D5CDD505-2E9C-101B-9397-08002B2CF9AE}" pid="$id" name="$name"><vt:$type>$value</vt:$type></property>));
    } @_) . '</Properties>';
}

# List of the types of all files in an archive
# Inputs: 0) file, 1) its type, 2) quotes
sub content_types {
    my ($part, $type, $quote) = (@_, '"');
    return qq($xml<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ) .
        qq(ContentType="application/xml"/><Override PartName=$quote$part$quote ContentType=$quote$type$quote/></Types>);
}

sub office_open {
    my $types = '[Content_Types].xml';
    my $ox = 'application/vnd.openxmlformats-officedocument.';
    my $word = "${ox}wordprocessingml.document";
    my $main = '.main+xml';
    my @word = ($types => content_types('/word/document.xml', $word . $main));
    my $custom = custom_properties([ 'Checked by', 'lpwstr', 'Bob' ], [ 'my date', 'filetime', '2020-02-03T04:05:06Z' ],
        [ "a-b_c 9 \x{e9}", 'i4', 7 ], [ "\x{4e2d}", 'lpwstr', 'no ascii' ], [ 'is it', 'bool', 'true' ],
        [ 'Client', 'lpwstr', 'existing' ], [ 'num', 'r8', 1.5 ], [ '', 'lpwstr', 'no name' ], [ '0', 'lpwstr', 'zero' ],
        [ 'my date', 'filetime', 'again' ], [ 'Date completed', 'filetime', '2020-02-03T04:05:06Z' ], [ 'blob', 'blob', 'QUJD' ]);
    my @doc = ('docProps/app.xml' => $app, 'docProps/core.xml' => $core, 'docProps/custom.xml' => $custom, 'word/document.xml' => '<w/>');
    my @app = @doc[0, 1];
    archive('full.docx', [ @word, @doc, 'docProps/thumbnail.jpeg' => substr($jpeg, 0, 500), 'docProps/thumbnail.xml' => '<a/>',
        '_rels/.rels' => $xml ], [], 'doc comment');
    archive('single.docx', [ $types => content_types('/word/document.xml', "$word.main", "'"), @doc ]);
    my $ms = 'application/vnd.ms-';
    my %type = (pptx => "${ox}presentationml.presentation", xlsx => "${ox}spreadsheetml.sheet", ppsx => "${ox}presentationml.slideshow",
        docm => "${ms}word.document.macroEnabled", xlsb => "${ms}excel.sheet.binary.macroEnabled", vsdx => "${ms}visio.drawing",
        dotx => "${ox}wordprocessingml.template", thmx => "${ox}presentationml.presentation",
        potm => "${ms}powerpoint.template.macroEnabled", xlam => "${ms}excel.addin.macroEnabled");
    archive("type.$_", [ $types => content_types('/other/part.xml', $type{$_} . $main), @app ]) foreach sort keys %type;
    archive("unknown.$_", [ $types => content_types('/word/document.xml', "application/x-foo$main"), @app ]) foreach qw(docx xlsx zip);
    archive('default.docx', [ $types => qq($xml<Types><Default Extension="xml" ContentType="$word$main"/></Types>), @app ]);
    archive('nomime.docx', [ $types => "$xml<Types/>", @app ]);
    archive('nomime.zip', [ 'docProps/app.XML' => $app, 'docProps/thumbnail.jpeg' => substr $jpeg, 0, 500 ]);
    archive('nomimenodoc.docx', [ $types => "$xml<Types/>", 'word/document.xml' => '<w/>' ]);
    archive('mimenodoc.docx', [ @word, 'word/document.xml' => '<w/>' ]);
    archive('badct.docx', [ @word, @doc ], [ $types ]);
    archive('badapp.docx', [ @word, @doc ], [ 'docProps/app.xml', 'docProps/custom.xml' ]);
    archive('thumb.docx', [ @word, 'docProps/thumbnail.JPG' => substr($jpeg, 0, 300), 'docProps/thumbnail.png' => "\x89PNG",
        'docProps/thumbnail.emf' => 'emf', 'docProps/sub/thumbnail.jpg' => 'x', 'ppt/media/image1.jpeg' => $jpeg ]);
    # lists with a wrong size, namespaces of XMP, and other unusual XML
    my $vector = sub { my ($size, @items) = @_; "<vt:vector$size>" . join('', map { "<vt:lpstr>$_</vt:lpstr>" } @items) . '</vt:vector>' };
    archive('vector.docx', [ 'docProps/app.xml' => qq($xml<Properties xmlns:vt="x"><A>) . $vector->(' size="2" baseType="lpstr"', 'One') .
        '</A><B>b</B><C>' . $vector->(' size="1" baseType="lpstr"', 'x', 'y') . '</C><D>' . $vector->('', 'q') . '</D><E>' .
        $vector->(' size="0"', 'q') . '</E></Properties>' ]);
    archive('xmpns.docx', [ 'docProps/core.xml' => $xml . <<'END' ]);
<cp:coreProperties xmlns:cp="c" xmlns:tiff="t" xmlns:xmp="x" xmlns:exif="e" xmlns:photoshop="p" xmlns:GPano="g" xmlns:mwg-rs="m"
 xmlns:x="x"><tiff:Make>M</tiff:Make><xmp:CreateDate>2020-01-02</xmp:CreateDate><exif:FNumber>28/10</exif:FNumber>
<photoshop:City>C</photoshop:City><GPano:ProjectionType>eq</GPano:ProjectionType><mwg-rs:Foo>1</mwg-rs:Foo><x:y>2</x:y>
<xmp:Rating>5</xmp:Rating><xmp:new>n</xmp:new></cp:coreProperties>
END
    archive('notxml.docx', [ 'docProps/app.xml' => 'just text', 'docProps/b.xml' => '', 'docProps/c.xml' => '<a><b>c</b>',
        'docProps/d.xml' => qq(\xef\xbb\xbf<?xml version="1.0"?><Properties><Pages>5</Pages></Properties>) ]);
    archive('utf16.docx', [ 'docProps/app.xml' => "\xff\xfe" . utf16($app), 'docProps/core.xml' => utf16be(Encode::decode('UTF-8', $core)) ]);
    archive('attrs.docx', [ 'docProps/app.xml' =>
        qq($xml<Properties xmlns="a" foo="bar"><Pages x="1" y="2">5</Pages><Words z="3"/><Notes/></Properties>) ]);
}

my $meta = $xml . <<'END';
<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
 xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/"
 xmlns:xlink="http://www.w3.org/1999/xlink" office:version="1.2"><office:meta><meta:generator>LibreOffice</meta:generator>
<dc:title>T</dc:title><meta:creation-date>2020-01-02T03:04:05</meta:creation-date><dc:date>2020-01-03T03:04:05.123</dc:date>
<meta:keyword>k1</meta:keyword><meta:keyword>k2</meta:keyword><meta:document-statistic meta:page-count="1" meta:word-count="5"/>
<meta:user-defined meta:name="Info 1">x</meta:user-defined>
<meta:user-defined meta:name="Info 2" meta:value-type="float">5</meta:user-defined></office:meta></office:document-meta>
END

sub open_document {
    my $od = 'application/vnd.oasis.opendocument.';
    my $text = "${od}text";
    my $idml = 'application/vnd.adobe.indesign-idml-package';
    my %type = (odt => $text, ods => "${od}spreadsheet", odp => "${od}presentation", odg => "${od}graphics", odi => "${od}image",
        odf => "${od}formula", odc => "${od}chart", odb => "${od}database", idml => $idml);
    my @meta = ('meta.xml' => $meta);
    my @png = ('Thumbnails/thumbnail.png' => "\x89PNG" . "\0" x 30);
    archive("od.$_", [ mimetype => $type{$_}, @meta, @png, 'content.xml' => $xml ]) foreach sort keys %type;
    archive('case.odt', [ mimetype => uc($text) . "\r\n junk", @meta, 'Thumbnails/thumbnail.jpg' => substr($jpeg, 0, 300), @png ]);
    archive('nometa.odt', [ mimetype => $text, 'content.xml' => $xml ]);
    archive('badmeta.odt', [ mimetype => $text, @meta ], [ 'meta.xml' ]);
    archive('badthumb.odt', [ mimetype => $text, @meta, @png ], [ 'Thumbnails/thumbnail.png' ]);
    archive('badmime.odt', [ mimetype => $text, @meta ], [ 'mimetype' ]);
    archive('unkmime.zip', [ mimetype => 'image/openraster', 'stack.xml' => '<x/>' ]);
    archive('unkmimemeta.zip', [ mimetype => 'application/x-krita', @meta ]);
    archive('bytemime.zip', [ mimetype => "application/X-\x85\xc3\xa9", @meta ]);
    archive('emptymime.zip', [ mimetype => '', @meta ]);
    archive('nlmime.zip', [ mimetype => "\n\n", @meta ]);
    my $xmp = $xml . <<'END';
<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/">
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/"
 xmlns:xmpMM="http://ns.adobe.com/xap/1.0/mm/" xmlns:stRef="http://ns.adobe.com/xap/1.0/sType/ResourceRef#">
<xmp:CreatorTool>InDesign</xmp:CreatorTool><xmpMM:DerivedFrom stRef:instanceID="i" stRef:documentID="d"/></rdf:Description></rdf:RDF>
</x:xmpmeta><?xpacket end="r"?>
END
    archive('real.idml', [ mimetype => $idml, 'META-INF/metadata.xml' => $xmp, 'META-INF/container.xml' =>
        qq($xml<container><rootfiles><rootfile full-path="designmap.xml"/></rootfiles></container>), 'designmap.xml' => '<a><b>c</b></a>' ]);
}

sub books {
    my $container = sub {
        my ($path, $quote) = (@_, '"');
        return ('META-INF/container.xml' => $xml . '<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">' .
            qq(<rootfiles><rootfile media-type="application/oebps-package+xml" full-path=$quote$path$quote/></rootfiles></container>));
    };
    my $package = $xml . <<'END';
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"
 xmlns:opf="http://www.idpf.org/2007/opf"><dc:title>Book</dc:title><dc:creator opf:role="aut" opf:file-as="Doe, J">J Doe</dc:creator>
<dc:identifier id="id" opf:scheme="UUID">1234</dc:identifier><dc:date opf:event="publication">2010-01-02</dc:date>
<dc:date opf:event="creation">2009-01-02</dc:date><dc:date opf:event="publication">2011</dc:date><dc:date>2012-05</dc:date>
<dc:language>en</dc:language><dc:subject>a</dc:subject><dc:subject>b</dc:subject><meta name="cover" content="c1"/>
<meta property="dcterms:modified">2020-01-01T00:00:00Z</meta></metadata><manifest><item id="a" href="b.html"/></manifest></package>
END
    my @type = (mimetype => 'application/epub+zip');
    my @root = ('c.opf' => $package);
    archive('book.epub', [ @type, $container->('OEBPS/content.opf'), 'OEBPS/content.opf' => $package ]);
    archive('booksq.epub', [ @type, $container->('c.opf', "'"), @root, 'meta.xml' => $meta ]);
    archive('nocont.epub', [ @type, @root ]);
    archive('noroot.epub', [ @type, $container->('missing.opf'), @root ]);
    archive('nopath.epub', [ @type, 'META-INF/container.xml' => "$xml<container/>" ]);
    archive('badroot.epub', [ @type, $container->('c.opf'), @root ], [ 'c.opf' ]);
    archive('badcont.epub', [ @type, $container->('c.opf'), @root ], [ 'META-INF/container.xml' ]);
    archive('unkcont.zip', [ mimetype => 'application/x-foo', $container->('c.opf'), @root ]);
}

# Main file of an iWork document
# Inputs: 0) name of the first element, 1) namespace of the others
sub iwork_index {
    my ($root, $ns) = (@_, 'sf');
    my $list = sub { my $name = shift; "<$ns:$name>" . join('', map { qq(<$ns:string sfa:string="$_"/>) } @_) . "</$ns:$name>\n" };
    return qq($xml<$root xmlns:sf="http://developer.apple.com/namespaces/sf" xmlns:sfa="http://developer.apple.com/namespaces/sfa">) .
        "<$ns:metadata>" . $list->('authors', 'Me') . $list->('comment', 'com &amp; ment') . $list->('title', 'T') .
        $list->('projects', 'p1', 'p2') . $list->('newOne', 'n') . $list->('keywords', 'k1', 'k2') . "</$ns:metadata><rest/></$root>";
}

sub iwork {
    my @look = ('QuickLook/Thumbnail.jpg' => substr($jpeg, 0, 300), 'QuickLook/Preview.pdf' => '%PDF');
    my %root = (n => 'ls:document', p => 'sl:document', k => 'key:presentation', u => 'foo:bar');
    my @pages = ('index.xml' => iwork_index('sl:document'));
    archive('w.numbers', [ 'index.xml' => iwork_index('ls:document'), @look ]);
    archive('w.pages', [ @pages, @look ]);
    archive('w.key', [ 'index.apxl' => iwork_index('key:presentation', 'key'), @look ]);
    archive('w.kth', [ 'index.apxl' => iwork_index('key:presentation'), @look ]);
    archive('w.nmbtemplate', [ 'index.xml' => iwork_index('ls:document'), @look ]);
    archive("iw$_.zip", [ 'index.xml' => iwork_index($root{$_}), @look ]) foreach sort keys %root;
    archive('iwtwo.zip', [ 'index.apxl' => iwork_index('key:presentation'), @pages, @look ]);
    archive('iwql.zip', \@look);
    # a directory in the archive
    archive('iwdir.zip', [ 'Foo.pages/Index.xml' => $pages[1], 'Foo.pages/preview.jpg' => 'p1', 'Foo.pages/preview-web.jpg' => 'p2',
        'Foo.pages/preview-micro.jpg' => 'p3', 'Foo.pages/preview-web.JPG' => 'p4' ]);
    archive('iwdirn.zip', [ 'Foo.numbers/Index.zip' => 'PK', 'a/preview.jpg' => 'p1' ]);
    archive('iwdirk.zip', [ 'Foo.KEY/index.apxl' => iwork_index('key:presentation'), 'Foo.key/preview.jpg' => 'p1' ]);
    archive('iwbad.zip', [ @pages, @look ], [ 'index.xml', 'QuickLook/Thumbnail.jpg' ]);
    archive('iwbad.pages', [ @pages, @look ], [ 'index.xml' ]);
    archive('iwnometa.pages', [ 'index.xml' => qq($xml<sl:document xmlns:sl="x"><a>b</a></sl:document>) ]);
    archive('iwmetaopen.pages', [ 'index.xml' => qq($xml<sl:document xmlns:sl="x"><sf:metadata><a>b</a></sl:document>) ]);
    # newer versions
    my @doc = ('Index/Document.iwa' => 'iwa');
    archive('iw13.pages', [ @doc, 'preview.jpg' => substr($jpeg, 0, 200), 'preview-micro.jpg' => 'm', 'preview-web.jpg' => 'w' ]);
    archive('iw13.numbers', [ @doc, 'Index/Slide.iwa' => 's' ]);
    archive('iw13a.zip', \@doc);
    archive('iw13b.zip', [ 'Index/Slide.iwa' => 'iwa', @doc ]);
    archive('iw13c.zip', [ @doc, 'Index/Tables/DataList.iwa' => 'iwa' ]);
    archive('iw13d.zip', [ 'Index/CalculationEngine.iwa' => 'iwa', @doc ]);
    archive('iw13e.zip', [ @doc, 'Index/Slide.iwa' => 'iwa' ]);
}

sub capture_one {
    my $manifest = sub {
        my ($raw, $settings) = @_;
        return "$xml<EIPManifest><RawPath>$raw</RawPath><SettingsPath>$settings</SettingsPath></EIPManifest>";
    };
    my $settings = $xml . utf8(<<"END");
<CO xmlns="x"><DL v="1"/><E K="WhiteBalance" V="1;2;3"/><E K="ImportDate" V="2020-01-02T03:04:05"/><E K="Dated" V="5"/>
<E K="my tag" V="a &amp; b"/><E K="ColorCorrections" V="1,2,3,4"/><E K="x" W="2" V="3"/><E K="y">text</E><Date>2021-05-17</Date>
<E K="" V="e"/><E K="\x{e9}" V="\x{e9}"/><MetaDate2>5</MetaDate2></CO>
END
    my @jpeg = ('0.jpg' => $jpeg);
    my @settings = ('CaptureOne/0.cos' => $settings);
    archive('c.eip', [ 'manifest.xml' => $manifest->('0.IIQ', 'CaptureOne/Settings/0.cos'),
        'manifest50.xml' => $manifest->('0.jpg', 'CaptureOne/Settings50/0.IIQ.cos'), @jpeg, '0.IIQ' => $tiff,
        'CaptureOne/Settings/0.cos' => $settings, 'CaptureOne/Settings50/0.IIQ.cos' => $settings ]);
    archive('noman.eip', [ @jpeg, 'b/0.jpg' => $jpeg, 'x.TIFF' => $tiff, 'CaptureOne/Settings/0.cos' => $settings,
        'CaptureOne/a.COS' => $settings ]);
    archive('badman.eip', [ 'manifest.xml' => $manifest->('0.png', 'CaptureOne/0.cos'), @jpeg, @settings ]);
    archive('badman2.eip', [ 'manifest.xml' => $manifest->('0.jpg', 'CaptureOne/0.cos'), @jpeg, @settings ],
        [ 'manifest.xml', '0.jpg', 'CaptureOne/0.cos' ]);
    archive('notimg.eip', [ '0.jpg' => 'not an image', 'CaptureOne/0.cos' => 'not xml' ]);
}

1;
