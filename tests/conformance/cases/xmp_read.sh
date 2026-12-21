# Unusual XMP and XML files.
#
# "all" shows a file with the options that take different ways through the code.

### xmp-no-packet
printf '%s\n' '<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" dc:format="text/plain" dc:source="a &amp; b &#x41;&#66;&lt;&quot;&apos;&unknown;"/></rdf:RDF>' > a.xmp
all() { for o in '' '-G1 -a -s' '-struct -s' '-j -struct -G1' '-v3' '-X' '-u -a -s' '-validate -warning -a' '-api XMPAutoConv=0 -s' '-ee -b'; do echo "== $o"; exiftool $o -XMP:all -warning -error -charset utf8 "$1"; done | grep -v 'File[A-Za-z]*Date'; }
all a.xmp

### xmp-syntax
cat > a.xmp <<'END'
<?xml version='1.0' encoding='UTF-8'?>
<!-- a comment <with> tags -->
<!DOCTYPE x [ <!ENTITY e "value"> ]>
<x:xmpmeta xmlns:x='adobe:ns:meta/' x:xmptk = "tool 1">
<rdf:RDF xmlns:rdf = 'http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
 <rdf:Description rdf:about = 'uuid:1'
   xmlns:dc='http://purl.org/dc/elements/1.1/'
   xmlns:xmp='http://ns.adobe.com/xap/1.0/'
   xmlns:my='http://my.org/x/'
   xmlns:empty=''
   dc:format='a"b' dc:source="a'b"
   dc:relation=unquoted dc:type = 'x'>
  <dc:description><![CDATA[<b>not & escaped</b>]]></dc:description>
  <dc:rights>   white
     space   </dc:rights>
  <dc:coverage><!-- comment -->with comment</dc:coverage>
  <xmp:Label></xmp:Label>
  <xmp:Nickname/>
  <xmp:Rating >3</xmp:Rating >
  <my:Unknown>u1</my:Unknown>
  <my:lower-case>u2</my:lower-case>
  <my:_under.dot>u3</my:_under.dot>
  <my:x>u4</my:x>
  <my:binary>AAECAwQFBgcICQoLDA0ODw==</my:binary>
  <my:date>2020-01-02T03:04:05.678+08:00</my:date>
  <my:rational>1/3</my:rational>
  <my:Attr a='1' b='2' my:c='3'>text</my:Attr>
  <my:Empty a='1' my:c='3'/>
  <noprefix>u5</noprefix>
  <other:undeclared>u6</other:undeclared>
 </rdf:Description>
</rdf:RDF>
</x:xmpmeta>
END
all() { for o in '' '-G1 -a -s' '-struct -s' '-j -struct -G1' '-v3' '-X' '-X -b' '-u -a -s' '-U -G4' '-validate -warning -a' '-api XMPAutoConv=0 -s' '-ee -b' '-listItem 0' '-api RequestAll=3' '-lang de'; do echo "== $o"; exiftool $o -XMP:all -warning -error "$1"; done | grep -v 'File[A-Za-z]*Date'; }
all a.xmp

### xmp-structures-and-qualifiers
cat > a.xmp <<'END'
<x:xmpmeta xmlns:x='adobe:ns:meta/'>
<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
 <rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:xmpMM='http://ns.adobe.com/xap/1.0/mm/'
   xmlns:stRef='http://ns.adobe.com/xap/1.0/sType/ResourceRef#' xmlns:stEvt='http://ns.adobe.com/xap/1.0/sType/ResourceEvent#'
   xmlns:my='http://my.org/x/' xmlns:q='http://my.org/q/' xmlns:Iptc4xmpExt='http://iptc.org/std/Iptc4xmpExt/2008-02-29/'>
  <xmpMM:DerivedFrom rdf:parseType='Resource'><stRef:instanceID>i1</stRef:instanceID><stRef:documentID>d1</stRef:documentID></xmpMM:DerivedFrom>
  <xmpMM:ManagedFrom><rdf:Description stRef:instanceID='i2'><stRef:documentID>d2</stRef:documentID></rdf:Description></xmpMM:ManagedFrom>
  <xmpMM:RenditionOf stRef:instanceID='i3' stRef:documentID='d3'/>
  <xmpMM:History><rdf:Seq>
    <rdf:li rdf:parseType='Resource'><stEvt:action>a1</stEvt:action><stEvt:when>2020-01-01</stEvt:when></rdf:li>
    <rdf:li><rdf:Description stEvt:action='a2'/></rdf:li>
    <rdf:li stEvt:action='a3' stEvt:softwareAgent='s3'/>
    <rdf:li/>
    <rdf:li>text</rdf:li>
  </rdf:Seq></xmpMM:History>
  <dc:subject><rdf:Bag><rdf:li rdf:parseType='Resource'><rdf:value>one</rdf:value><q:lang>x</q:lang></rdf:li><rdf:li>two</rdf:li></rdf:Bag></dc:subject>
  <dc:source rdf:resource='http://a.b/c?d=e&amp;f'/>
  <dc:publisher><rdf:Bag><rdf:li rdf:resource='http://x.y'/><rdf:li>name</rdf:li></rdf:Bag></dc:publisher>
  <my:Nested><rdf:Bag><rdf:li><rdf:Seq><rdf:li>1.1</rdf:li><rdf:li>1.2</rdf:li></rdf:Seq></rdf:li><rdf:li><rdf:Seq><rdf:li>2.1</rdf:li></rdf:Seq></rdf:li></rdf:Bag></my:Nested>
  <my:Struct rdf:parseType='Resource'><my:A>a</my:A><my:B rdf:parseType='Resource'><my:C>c</my:C><my:D><rdf:Alt><rdf:li xml:lang='en'>d</rdf:li><rdf:li xml:lang='fr'>e</rdf:li></rdf:Alt></my:D></my:B></my:Struct>
  <my:List><rdf:Bag><rdf:li rdf:parseType='Resource'><my:E>e1</my:E></rdf:li><rdf:li rdf:parseType='Resource'><my:F>f2</my:F><my:E>e2</my:E></rdf:li></rdf:Bag></my:List>
  <my:EmptyBag><rdf:Bag/></my:EmptyBag>
  <my:EmptyStruct rdf:parseType='Resource'/>
  <my:Literal rdf:parseType='Literal'><b>bold</b> text</my:Literal>
  <my:Lang xml:lang='de-ch'>wort</my:Lang>
  <my:Lang xml:lang='fr'>mot</my:Lang>
  <my:Typed rdf:parseType='Resource'><rdf:type rdf:resource='http://my.org/type'/><my:G>g</my:G></my:Typed>
  <Iptc4xmpExt:ArtworkOrObject><rdf:Bag><rdf:li rdf:parseType='Resource'><Iptc4xmpExt:AOTitle><rdf:Alt><rdf:li xml:lang='x-default'>t</rdf:li><rdf:li xml:lang='de'>u</rdf:li></rdf:Alt></Iptc4xmpExt:AOTitle><Iptc4xmpExt:AOCreator><rdf:Seq><rdf:li>c1</rdf:li><rdf:li>c2</rdf:li></rdf:Seq></Iptc4xmpExt:AOCreator><my:Extra>x</my:Extra></rdf:li></rdf:Bag></Iptc4xmpExt:ArtworkOrObject>
 </rdf:Description>
</rdf:RDF>
</x:xmpmeta>
END
all() { for o in '' '-G1 -a -s' '-struct -s' '-struct -G1 -a' '-j -struct -G1' '-j -struct -G3 -a' '-j -G1' '-php -struct' '-v3' '-v3 -struct' '-X' '-X -struct' '-X -t -l' '-u -a -s' '-validate -warning -a' '-api XMPAutoConv=0 -s' '-ee -b' '-listItem 0' '-api RequestAll=3' '-lang de' '-api Struct=2 -G1 -a' '-api StructFormat=JSON -struct' '-api StructFormat=JSONQ -struct' '-H -a' '-D' '-G5 -a'; do echo "== $o"; exiftool $o -XMP:all -warning -error "$1"; done | grep -v 'File[A-Za-z]*Date'; }
all a.xmp

### xmp-qualifiers
cat > a.xmp <<'END'
<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
 <rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:q='http://my.org/q/'>
  <dc:creator rdf:parseType='Resource'><rdf:value>qualified</rdf:value><q:role>author</q:role></dc:creator>
 </rdf:Description>
</rdf:RDF>
END
for o in '' '-G1 -a -s' '-struct -s' '-j -struct -G1' '-v3' '-X -struct' '-validate -warning -a'; do echo "== $o"; exiftool $o -XMP:all -warning -error a.xmp; done | grep -v 'File[A-Za-z]*Date'

### xmp-blank-nodes
cat > a.xmp <<'END'
<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
 <rdf:Description rdf:about='' xmlns:my='http://my.org/x/' xmlns:dc='http://purl.org/dc/elements/1.1/'>
  <my:Ref rdf:nodeID='n1'/>
  <my:Refs><rdf:Bag><rdf:li rdf:nodeID='n2'/><rdf:li rdf:nodeID='n1'/></rdf:Bag></my:Refs>
  <my:Unused rdf:nodeID='n3'/>
  <my:Inner><rdf:Description rdf:nodeID='n4'><my:Own>o</my:Own></rdf:Description></my:Inner>
 </rdf:Description>
 <rdf:Description rdf:nodeID='n1' my:X='x1'><my:Y>y1</my:Y></rdf:Description>
 <rdf:Description rdf:nodeID='n2'><my:X>x2</my:X><my:Again rdf:nodeID='n1'/></rdf:Description>
 <rdf:Description rdf:nodeID='n4'><my:Other>p</my:Other></rdf:Description>
 <rdf:Description rdf:nodeID='n5'><my:Lost>q</my:Lost></rdf:Description>
</rdf:RDF>
END
all() { for o in '' '-G1 -a -s' '-struct -s' '-j -struct -G1' '-v3' '-X' '-u -a -s' '-validate -warning -a'; do echo "== $o"; exiftool $o -XMP:all -warning -error "$1"; done | grep -v 'File[A-Za-z]*Date'; }
all a.xmp

### xmp-encodings
printf '%s' "<?xpacket begin='$(printf '\357\273\277')' id='W5M0MpCehiHzreSzNTczkc9d'?><x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/'><dc:format>äöü €</dc:format><dc:source>漢字 &#x1f600; &#65533;</dc:source></rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end='w'?>" > a.xmp
for e in UTF-16BE UTF-16LE UTF-16 UTF-32BE UTF-32LE UTF-32; do perl -MEncode -0777 -pe '$_=encode($ARGV[0]||"'$e'",decode("UTF-8",$_))' a.xmp > $e.xmp; done
perl -MEncode -0777 -pe '$_=encode("UTF-8",decode("cp1252",$_))' a.xmp > double.xmp
perl -0777 -pe 's/\xef\xbb\xbf//; s/\xc3\xa4/\xe4/' a.xmp > latin.xmp
perl -0777 -pe '$_="\xef\xbb\xbf$_"' a.xmp > bom.xmp
perl -0777 -pe '$_="\0$_"' a.xmp > null.xmp
perl -0777 -pe '$_="\n \t$_"' a.xmp > space.xmp
perl -0777 -pe "s/begin='...'/begin=''/" a.xmp > nobegin.xmp
exiftool -a -G1 -s -filetype -xmp:all -warning -error *.xmp
exiftool -v3 UTF-16BE.xmp double.xmp latin.xmp space.xmp | grep -v '^  \(File\|Zone\)'
exiftool -charset latin -s -xmp:all a.xmp UTF-16LE.xmp latin.xmp
exiftool -charset xmp=latin -s -xmp:all a.xmp latin.xmp
exiftool -validate -a -warning -error *.xmp

### xmp-namespaces
cat > a.xmp <<'END'
<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
 <rdf:Description rdf:about='' xmlns:a='http://purl.org/dc/elements/1.1/' a:format='one'/>
 <rdf:Description rdf:about='' xmlns:dc='http://my.org/dc/' dc:format='two'/>
 <rdf:Description rdf:about='' xmlns:b='http://ns.adobe.com/xap/1.0/' b:Rating='3'/>
 <rdf:Description rdf:about='' xmlns:exif='http://NS.adobe.com/EXIF/1.0/' exif:FNumber='28/10'/>
 <rdf:Description rdf:about='' xmlns:photoshop='http://ns.adobe.com/photoshop/1.0' photoshop:City='c'/>
 <rdf:Description rdf:about='' xmlns:tiff='http://ns.adobe.com/tiff/1.0/' xmlns:t2='http://ns.adobe.com/tiff/1.0/' tiff:Make='m' t2:Model='n'/>
 <rdf:Description rdf:about='' xmlns:foo='http://foo.org/1/' foo:Rating='4' foo:Make='x'/>
 <rdf:Description rdf:about='' xmlns:foo='http://foo.org/2/' foo:Rating='5'/>
 <rdf:Description rdf:about='' xmlns:Iptc4xmpCore='http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/' Iptc4xmpCore:Location='l'/>
 <rdf:Description rdf:about='' xmlns:long-name_1.x='http://foo.org/3/' long-name_1.x:Prop='p'/>
</rdf:RDF>
END
all() { for o in '' '-G1 -a -s' '-struct -s' '-j -struct -G1' '-v3' '-X' '-u -a -s' '-validate -warning -a'; do echo "== $o"; exiftool $o -XMP:all -warning -error "$1"; done | grep -v 'File[A-Za-z]*Date'; }
all a.xmp

### xmp-damaged-files
start="<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/'>"
end='</rdf:Description></rdf:RDF></x:xmpmeta>'
i=0; while read -r s; do i=$((i+1)); printf '%s' "$start$s$end" > $i.xmp; done <<'END'
<dc:format>a
<dc:format>a</dc:source>
<dc:format>a</dc:format
<dc:format a='b>a</dc:format>
<dc:format>a < b</dc:format><dc:source>c</dc:source>
<dc:format>a &broken b</dc:format>
<dc:format/a>
</dc:format>
<dc:format>a</dc:format><dc:format>b</dc:format>
<dc:title><rdf:Alt><rdf:li>a</rdf:li><rdf:li xml:lang=''>b</rdf:li><rdf:li xml:lang='x-default'>c</rdf:li><rdf:li xml:lang='x-default'>d</rdf:li></rdf:Alt></dc:title>
<dc:title>plain</dc:title><dc:subject>single</dc:subject><dc:creator/>
<dc:format>&#0;&#xD800;&#x110000;&#xffffffffff;</dc:format>
<><dc:format>a</dc:format></>
< dc:format>a</dc:format>
<dc:format xml:lang='de'/>
<!-- <dc:format>a</dc:format>
END
printf '%s' "$start<dc:format>cut" > cut.xmp; printf '%s' "$start" > start.xmp; printf '' > empty.xmp; printf '<' > one.xmp
exiftool -a -G1 -s -xmp:all -warning -error -validate *.xmp
exiftool -v3 *.xmp | grep -v '^  \(File\|Zone\)'
exiftool -struct -j *.xmp | grep -v '"\(File\|ExifTool\|Directory\|SourceFile\)'

### xmp-in-other-files
exiftool -xmp:all -a -G1 -s -ext xmp -ext jpg -ext png -ext pdf -ext tif -ext psd -r $IMAGES; echo $?
exiftool -xmp:all -struct -j --ext jxl -r $IMAGES; echo $?

### xmp-groups-and-exclusion
for a in '-XMP-dc:all' '-XMP-dc:title' '--XMP-dc:all' '-all --XMP-dc:title' '-xmp:title -xmp:title-de' '-title-*' '-history*' '-struct -history*' '-xmp:creator -struct' '-XMP-exif:all --exif:all' '-xmp-*:all' '-family:xmp' '-0xmp:all' '-1xmp-dc:all' '-7id-title:all' '-xmp:all#' '-xmp:rating#' '-xmp:geotag' '-b -xmp' '-xmp -v'; do
  echo "== $a"; exiftool -G1 -s $a $IMAGES/XMP.xmp $IMAGES/XMP5.xmp $IMAGES/ExtendedXMP.jpg | grep -v 'File[A-Za-z]*Date' | head -c 5000; done

### xmp-as-block
exiftool -b -xmp $IMAGES/XMP.jpg | exiftool -s -G1 -XMP:all -; exiftool -b -xmp $IMAGES/Writer.jpg | wc -c
exiftool -api BlockExtract=1 -a -s -G1 $IMAGES/XMP.jpg | head -50; exiftool -api BlockExtract=2 -a -s -G1 $IMAGES/XMP.jpg | head -50
exiftool -tagsfromfile $IMAGES/XMP.jpg -xmp a.xmp; cat a.xmp | head -20
exiftool -s -xmp:all -htmldump $IMAGES/XMP.xmp | head -40

### xmp-xml-formats
printf '<?xml version="1.0"?>\n<gpx version="1.1" xmlns="http://www.topografix.com/GPX/1/1"><metadata><name>n</name></metadata><trk><trkseg><trkpt lat="1.5" lon="-2.25"><ele>3</ele><time>2020-01-02T03:04:05Z</time></trkpt><trkpt lat="1.6" lon="-2.26"/></trkseg></trk></gpx>' > a.gpx
printf '<?xml version="1.0"?>\n<kml xmlns="http://www.opengis.net/kml/2.2"><Placemark><name>x</name><Point><coordinates>1,2,3</coordinates></Point></Placemark></kml>' > a.kml
printf '<?xml version="1.0"?>\n<root><a b="c" d="1">text</a><Empty/><nested><inner>5</inner><inner>6</inner></nested><list><rdf:li>x</rdf:li></list></root>' > a.xml
printf '<svg xmlns="http://www.w3.org/2000/svg" width="1" height="2" viewBox="0 0 1 2"><title>t</title><desc>d &amp; e</desc><metadata><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" dc:format="f"/></rdf:RDF></metadata><g id="x"><path d="M 0 0"/></g></svg>' > a.svg
printf '<?xml version="1.0"?>\n<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n<plist version="1.0"><dict><key>a</key><string>b</string></dict></plist>' > a.plist
printf '<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "x"><svg width="5"/>' > b.svg
printf '<html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title></head></html>' > a.xhtml
for o in '-s' '-G1 -a -s' '-v3' '-X' '-j' '-u -a -s' '-U -s' '-api IgnoreTags=all -api RequestAll=2 -s' '-ee -s' '-validate -warning -a' '-fast2 -s'; do
  echo "== $o"; exiftool $o -charset filename=utf8 -x FileModifyDate -x FileAccessDate -x FileInodeChangeDate a.gpx a.kml a.xml a.svg b.svg a.plist a.xhtml | grep -v '^  File[A-Z].*Date'; done
exiftool -j -struct -x System:all a.kml a.svg b.svg a.plist a.xhtml

### xmp-many-items
perl -e 'print "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><photoshop:DocumentAncestors><rdf:Bag>"; print "<rdf:li>id$_</rdf:li>" for 1..1500; print "</rdf:Bag></photoshop:DocumentAncestors><dc:subject><rdf:Bag>"; print "<rdf:li>s$_</rdf:li>" for 1..1500; print "</rdf:Bag></dc:subject></rdf:Description></rdf:RDF>"' > a.xmp
exiftool -s -XMP:all -warning a.xmp | cut -c1-300; exiftool -m -s -XMP:all -warning a.xmp | cut -c1-300; exiftool -m -v3 a.xmp | tail -3; exiftool -DocumentAncestors -sep , -m a.xmp | md5sum 2>/dev/null

### xmp-formats-of-values
cat > a.xmp <<'END'
<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
 <rdf:Description rdf:about='' xmlns:exif='http://ns.adobe.com/exif/1.0/' xmlns:tiff='http://ns.adobe.com/tiff/1.0/' xmlns:xmp='http://ns.adobe.com/xap/1.0/' xmlns:aux='http://ns.adobe.com/exif/1.0/aux/' xmlns:crs='http://ns.adobe.com/camera-raw-settings/1.0/'
  exif:ExposureTime='1/250' exif:FNumber='28/10' exif:FocalLength='50/0' exif:ExposureBiasValue='-1/3' exif:ShutterSpeedValue='7965784/1000000' exif:ApertureValue='0/0'
  exif:GPSLatitude='12,34.5N' exif:GPSLongitude='1,2,3W' exif:GPSAltitude='100/3' exif:GPSAltitudeRef='1' exif:GPSTimeStamp='2020-01-02T03:04:05Z' exif:GPSImgDirection='1.5'
  exif:DateTimeOriginal='2020-01-02T03:04' exif:DateTimeDigitized='2020-01-02' exif:SubjectDistance='4294967295/1' exif:MeteringMode='5' exif:LightSource='99' exif:ExifVersion='0231'
  tiff:Orientation='6' tiff:XResolution='72/1' tiff:ResolutionUnit='2' tiff:Compression='abc' tiff:ImageWidth='10' tiff:ImageLength='20'
  xmp:CreateDate='2020-13-45T99:99:99' xmp:ModifyDate='2020' xmp:MetadataDate='nonsense' xmp:Rating='-1' aux:LensInfo='24/1 70/1 28/10 28/10' aux:LensID='-1' aux:Lens='x' aux:ApproximateFocusDistance='1/0' crs:Exposure2012='+1.50' crs:HasSettings='True' crs:Version='10.0'>
  <exif:ISOSpeedRatings><rdf:Seq><rdf:li>100</rdf:li><rdf:li>200</rdf:li></rdf:Seq></exif:ISOSpeedRatings>
  <exif:ComponentsConfiguration><rdf:Seq><rdf:li>1</rdf:li><rdf:li>2</rdf:li><rdf:li>3</rdf:li><rdf:li>0</rdf:li></rdf:Seq></exif:ComponentsConfiguration>
  <exif:Flash rdf:parseType='Resource'><exif:Fired>True</exif:Fired><exif:Return>0</exif:Return><exif:Mode>3</exif:Mode><exif:Function>False</exif:Function><exif:RedEyeMode>False</exif:RedEyeMode></exif:Flash>
  <tiff:BitsPerSample><rdf:Seq><rdf:li>8</rdf:li><rdf:li>8</rdf:li></rdf:Seq></tiff:BitsPerSample>
  <crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 0</rdf:li><rdf:li>255, 255</rdf:li></rdf:Seq></crs:ToneCurvePV2012>
 </rdf:Description>
</rdf:RDF>
END
for o in '' '-n' '-G1 -a -s' '-s -n -G0' '-v3' '-X' '-X -n' '-j' '-j -n -struct' '-validate -warning -a' '-c %.6f -gps*' '-d %Y -time:all' '-lang fr' '-l' '-D -a' '-api XMPAutoConv=0 -a'; do echo "== $o"; exiftool $o -x System:all a.xmp; done | grep -v 'File[A-Za-z]*Date'

### xmp-from-config
cat > my.config <<'END'
%Image::ExifTool::UserDefined = (
  'Image::ExifTool::XMP::Main' => { my => { SubDirectory => { TagTable => 'Image::ExifTool::UserDefined::my' } } },
  'Image::ExifTool::XMP::dc' => { mine => { Writable => 'integer', List => 'Seq' } },
);
%Image::ExifTool::UserDefined::my = (
  GROUPS => { 0 => 'XMP', 1 => 'XMP-my', 2 => 'Image' }, NAMESPACE => { 'my' => 'http://my.org/x/' }, WRITABLE => 'string',
  One => { }, Two => { Writable => 'lang-alt' }, Three => { List => 'Bag', Struct => { STRUCT_NAME => 'My', A => { }, B => { Writable => 'integer', List => 'Seq' } } }, Four => { Name => 'FourthTag', PrintConv => { 1 => 'one', 2 => 'two' } },
);
1;
END
exiftool -config my.config -one=1 -two=2 -two-de=zwei -three='{A=a,B=[1,2]}' -three+='{A=c}' -fourthtag=two -mine=5 -mine=6 a.xmp; echo $?; cat a.xmp
exiftool -config my.config -G1 -a -s a.xmp | grep XMP; exiftool -config my.config -struct -j a.xmp | grep -v File; exiftool -G1 -a -s a.xmp | grep XMP

### xmp-validate-outside-of-directory
cat > a.xmp <<EOF
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
<rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/' dc:format='undef' dc:source='inf'/>
</rdf:RDF></x:xmpmeta>
EOF
exiftool -validate -warning -a -XMP:all a.xmp; echo $?

### xmp-prefix-like-a-table-key
# (the table of all namespaces also has a key with this name, which isn't a namespace)
cat > a.xmp <<'EOF'
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
<rdf:Description rdf:about='' xmlns:GROUPS='http://foo.org/' GROUPS:Format='a'>
 <GROUPS:List><rdf:Bag><rdf:li>a</rdf:li><rdf:li>b</rdf:li></rdf:Bag></GROUPS:List>
 <GROUPS:Struct rdf:parseType='Resource'><GROUPS:Field>1</GROUPS:Field></GROUPS:Struct>
</rdf:Description></rdf:RDF></x:xmpmeta>
EOF
exiftool -a -G1 -s -XMP:all a.xmp
exiftool -struct -j -XMP:all a.xmp
exiftool -if 1 -XMP:all a.xmp; echo $?

### xmp-validate-boolean-values
# (binary values are validated, too)
n=0
while read -r type value; do
  n=$((n+1)); cat > $n.xmp <<EOF
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
<rdf:Description rdf:about='' xmlns:xmpRights='http://ns.adobe.com/xap/1.0/rights/'>
<xmpRights:Marked rdf:datatype='$type'>$value</xmpRights:Marked></rdf:Description></rdf:RDF></x:xmpmeta>
EOF
  exiftool -validate -warning -a -Marked $n.xmp
done <<'EOF'
base64 VHJ1ZQ==
base64 AAEC
base64 dHJ1ZQ==
text True
text true
text xFalse
text yes
EOF

### xmp-names-of-nodes-with-special-characters
# (the name of a blank node is used in a regular expression)
n=0
while read -r id; do
  n=$((n+1)); cat > $n.xmp <<EOF
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#' xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:xmp='http://ns.adobe.com/xap/1.0/'>
<rdf:Description rdf:about=''><dc:creator rdf:nodeID='$id'/><dc:source rdf:nodeID='b'>2</dc:source></rdf:Description>
<rdf:Description rdf:nodeID='$id'><xmp:Rating>3</xmp:Rating><dc:title>x</dc:title></rdf:Description></rdf:RDF></x:xmpmeta>
EOF
  exiftool -a -G1 -s -XMP:all -warning $n.xmp
  exiftool -v2 $n.xmp | grep -v 'File[A-Za-z]*Date'
  exiftool -XMP:Label=new $n.xmp; echo $?
  exiftool -a -G1 -s -XMP:all -warning $n.xmp
done <<'EOF'
a{b
a|b
|
\Qa
\y
x{-1}
a.*
a+?
^a$
EOF

### xmp-names-like-attributes-of-a-table
# (the hash with the tags of a namespace also has these keys)
for ns in dc=http://purl.org/dc/elements/1.1/ acdsee-rs=http://ns.acdsee.com/regions/ foo=http://foo.org/; do
  for name in NOTES GROUPS WRITABLE SHORT_NAME AVOID STRUCT_NAME; do
    p=${ns%%=*}; cat > a.xmp <<EOF
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
<rdf:Description rdf:about='' xmlns:$p='${ns#*=}'>
 <$p:$name rdf:parseType='Resource'><$p:x>1</$p:x><$p:y>2</$p:y></$p:$name>
 <$p:z rdf:parseType='Resource'><$p:$name>1</$p:$name><$p:y>2</$p:y></$p:z></rdf:Description></rdf:RDF></x:xmpmeta>
EOF
    exiftool -a -G1 -s -XMP:all a.xmp; exiftool -struct -j -a -G1 -XMP:all a.xmp; exiftool -struct -X -XMP:all a.xmp
  done
done

### xmp-of-all-kinds-with-other-options
# (search for XMP in unknown files, validation, and only XMP where it should be)
perl $TOOLS/formats.pl $CORPUS d xmp_
exiftool -scanForXMP -a -G1 -s -XMP:all -FileType -Warning d/xmp_in_unknown* d/xmp_after*; echo $?
exiftool -scanForXMP -v3 d/xmp_in_unknown_nulls.zzz d/xmp_after_bmp_nulls.bmp | grep -v 'File[A-Za-z]*Date'
exiftool -validate -warning -a -s -ext '*' d
exiftool -use mwg -a -G1 -s -XMP:all -Warning -ext jpg -ext xmp d
rm -r d

### xmp-escaped-for-html
# (with characters that aren't in the character set of the output)
x() { printf '%s' "<?xpacket begin='' id='W5M0MpCehiHzreSzNTczkc9d'?><x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:zz='http://zz.org/'>$1</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end='w'?>" > $2; }
x '<dc:title>aä€ж"&amp;&lt;&#x1f600;</dc:title><zz:l><rdf:Bag><rdf:li>ö€</rdf:li><rdf:li>&#xe9;</rdf:li></rdf:Bag></zz:l>' x.xmp
for c in UTF8 Latin Cyrillic Greek MacRoman cp437 ShiftJIS UTF16; do
  for a in "" -h -j -X -php -t "-p \$zz:l:\$dc:title" -T; do echo "$c $a"; exiftool -E -charset $c -a -G1 $a -XMP:all x.xmp; echo; done
done
exiftool -ex -L -XMP:all x.xmp; exiftool -ec -L -XMP:all x.xmp; exiftool -E -L -listw -XMP-dc:all | head -5

### xmp-lens-values-that-are-not-numbers
# (-v shows the last warning about the values that ExifTool compares)
lens() {
  cat > a.xmp <<EOF
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
<rdf:Description rdf:about='' xmlns:aux='http://ns.adobe.com/exif/1.0/aux/' xmlns:exif='http://ns.adobe.com/exif/1.0/'
 xmlns:tiff='http://ns.adobe.com/tiff/1.0/' tiff:Make='$1' aux:LensID='$2' aux:LensInfo='$3' exif:FocalLength='$4'
 exif:MaxApertureValue='$5'/></rdf:RDF></x:xmpmeta>
EOF
  echo "== $*"
  exiftool -v a.xmp | grep -a 'Warning ='
  exiftool -s3 -Composite:LensID a.xmp
  exiftool -if '$lensid' -s3 -LensInfo a.xmp
}
for make in Canon SONY PENTAX SIGMA; do
  lens $make 128 '18/1 8/1 200/1 35/10 63/10' 50/1 4/1
  lens $make 33 '18/1 200/1 35/10 63/10' x 4/1
  lens $make 33 'a b c d' 50/1 y
  lens $make abc '24mm 70mm f/2.8 f/2.8' 0/0 3
done
