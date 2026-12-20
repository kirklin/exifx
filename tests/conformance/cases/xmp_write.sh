# Writing XMP: all kinds of properties, existing XMP with mistakes, and the format of the result.

### xmp-new-file
exiftool -xmp:title=Hello -xmp:subject=a -xmp:subject=b -xmp-dc:creator=me -xmp:rating=3 a.xmp; echo $?
exiftool -G1 -s -XMP:all a.xmp; cat a.xmp
exiftool -o b.xmp -xmp:label=x; echo $?; cat b.xmp

### xmp-delete-all
exiftool -q -xmp:title=Hello -xmp-exif:exposuretime=1/20 a.xmp
exiftool -xmp:all= a.xmp; echo $?; cat a.xmp
exiftool -all= -xmp-dc:format=text/plain a.xmp; echo $?; cat a.xmp

### xmp-delete-namespace
cp $IMAGES/XMP.xmp a.xmp; exiftool -XMP-exif:all= -XMP-xmpMM:all= -v2 a.xmp | sort; cat a.xmp
cp $IMAGES/XMP.xmp b.xmp; exiftool -XMP:all= --XMP-dc:all --XMP-tiff:all b.xmp; echo $?; cat b.xmp

### xmp-types
exiftool -xmp:exposuretime=1/3 -xmp:fnumber=2.8 -xmp:gpslatitude='12 30 11.5 S' -xmp:gpsaltitude=-4.5 \
 -xmp:createdate='2020:01:02 03:04:05.67+08:00' -xmp-exif:flashfired=true -xmp-xmprights:marked=1 \
 -xmp:colormode=RGB -xmp-tiff:orientation='Rotate 180' -xmp-photoshop:urgency=9 a.xmp; echo $?
cat a.xmp
exiftool -xmp:createdate=nonsense -xmp:rating=x -xmp:exposuretime=y -xmp-tiff:orientation=z a.xmp; echo $?
exiftool -xmp-xmprights:marked=no -xmp:exposuretime=inf -xmp:rating=+3 -xmp:createdate=2020 \
 -xmp:metadatadate='11:12' a.xmp; echo $?; cat a.xmp

### xmp-toolkit-and-about
exiftool -xmp:title=x -xmptoolkit='my <toolkit>' -xmp-rdf:about="uuid:'1'" -v2 a.xmp; echo $?; cat a.xmp
exiftool -xmptoolkit= -xmp:about= -v2 a.xmp; echo $?; cat a.xmp
exiftool -xmp:about=y -xmp:title= a.xmp; echo $?; cat a.xmp

### xmp-languages
exiftool -q -title=default -title-de=deutsch -title-fr=français a.xmp; echo $?; cat a.xmp
exiftool -title-de=neu -v2 a.xmp; echo $?; cat a.xmp
exiftool -title-de= a.xmp; echo $?; exiftool -s -a -title a.xmp
exiftool -title-x-default=new a.xmp; echo $?; exiftool -s -a -title a.xmp; cat a.xmp
exiftool -title=only a.xmp; echo $?; cat a.xmp
exiftool -title-en-us=american -title-EN=english a.xmp; echo $?; cat a.xmp
exiftool -title= a.xmp; echo $?; cat a.xmp

### xmp-languages-conditional
exiftool -q -title=default -title-de=deutsch a.xmp
exiftool -title-de-=nothing -v2 a.xmp; echo $?
exiftool -title-de-=deutsch -title-de=x a.xmp; echo $?; cat a.xmp
exiftool -title-=default -title=y a.xmp; echo $?; cat a.xmp
exiftool -title-ja=z -title+=w a.xmp; echo $?; cat a.xmp

### xmp-languages-x-default-last
exiftool -q -title-de=deutsch -title-fr=f a.xmp; cat a.xmp; exiftool -v2 -title=default a.xmp; echo $?; cat a.xmp

### xmp-lists
exiftool -q -subject=1 -subject=2 -subject=3 -creator=a a.xmp
exiftool -subject-=2 -subject+=4 -subject+=5 -v2 a.xmp; echo $?; cat a.xmp
exiftool -subject-=1 -subject=6 -subject=7 -subject=8 -subject=9 a.xmp; echo $?; cat a.xmp
for i in 1 2 3; do exiftool -q -overwrite_original -creator+=$i$i -creator+=x$i a.xmp; done; cat a.xmp
exiftool -q -overwrite_original '-subject<${subject;$_=join ",", 1..15}' -sep , a.xmp; cat a.xmp
exiftool -subject=x a.xmp; echo $?; cat a.xmp

### xmp-list-of-languages
exiftool -q -xmp-plus:otherconstraints=a -xmp-iptcext:artworktitle=t -xmp-iptcext:artworktitle-de=d a.xmp; echo $?; cat a.xmp
exiftool -xmp-plus:custom1=one -xmp-plus:custom1=two -xmp-plus:custom1-de=eins a.xmp; echo $?; cat a.xmp
exiftool -xmp-plus:custom1+=three -v2 a.xmp; echo $?; cat a.xmp
exiftool -xmp-plus:custom1-de+=drei -v2 a.xmp; echo $?; cat a.xmp
exiftool -xmp-plus:custom1-=one a.xmp; echo $?; cat a.xmp

### xmp-flattened
exiftool -q -xmp-iptccore:creatorcity=Paris -xmp-iptccore:creatorcountry=France a.xmp; echo $?; cat a.xmp
exiftool -creatorcity= -v2 a.xmp; echo $?; cat a.xmp
exiftool -creatorcountry= -v2 a.xmp; echo $?; cat a.xmp
exiftool -regionname=x -regiontype=Face -regionareax=.5 -regionareay=.5 -regionareaunit=normalized a.xmp; echo $?; cat a.xmp
exiftool -regionname+=y -regionname=z -regiontype=Pet a.xmp; echo $?; cat a.xmp

### xmp-structures
exiftool -v2 -creatorcontactinfo='{CiAdrCity=Rome,ciAdrCtry=Italy,CiUrlWork=http://a|,b}' a.xmp; echo $?; cat a.xmp
exiftool -struct -s -XMP:all a.xmp
exiftool -creatorcontactinfo='{CiAdrCity=Oslo}' a.xmp; echo $?; cat a.xmp
exiftool -creatorcontactinfo-='{CiAdrCity=Rome}' a.xmp; echo $?
exiftool -creatorcontactinfo-='{CiAdrCity=Oslo}' -v2 a.xmp; echo $?; cat a.xmp
exiftool -creatorcontactinfo='{}' a.xmp; echo $?; cat a.xmp
exiftool -creatorcontactinfo='{NoSuch=1}' a.xmp; echo $?
exiftool -creatorcontactinfo='{NoSuch=1,CiAdrCity=Oslo}' a.xmp; echo $?
exiftool -creatorcontactinfo='{CiAdrCity=[a,b]}' a.xmp; echo $?
exiftool -creatorcontactinfo='{CiAdrCity={x=1}}' a.xmp; echo $?
exiftool -creatorcontactinfo='nothing' a.xmp; echo $?
exiftool -creatorcontactinfo='[{CiAdrCity=Oslo}]' a.xmp; echo $?

### xmp-lists-of-structures
exiftool -q -history='[{Action=a,When=2020:01:02 03:04:05},{action=b,Changed=/x}]' a.xmp; echo $?; cat a.xmp
exiftool -history+='{Action=c,softwareAgent=me}' -v2 a.xmp; echo $?; cat a.xmp
exiftool -history-='{Action=b}' -v2 a.xmp; echo $?; cat a.xmp
exiftool -history-='{action=a}' -history='{action=d}' -history+='{action=e}' a.xmp; echo $?; cat a.xmp
exiftool -historyaction=new a.xmp; echo $?; cat a.xmp
exiftool -history='[{Action=a},{When=bad}]' a.xmp; echo $?; exiftool -struct -s -history a.xmp
exiftool -history='[{Action=a},text]' a.xmp; echo $?
exiftool -history= a.xmp; echo $?; cat a.xmp

### xmp-structures-in-structures
exiftool -q -regioninfo='{AppliedToDimensions={W=10,H=20,Unit=pixel},RegionList=[{Name=n,Type=Face,Area={X=.1,Y=.2,W=.3,H=.4,Unit=normalized}},{Name=m,Type=Pet,Description=d,Extensions={XMP-dc:Title=t,XMP-xmp:Rating=4,XMP-dc:Subject=[p,q],XMP-dc:Title-de=u,Nothing=1}}]}' a.xmp; echo $?; cat a.xmp
exiftool -struct -G1 -a -s -XMP:all a.xmp
exiftool -regionname= a.xmp; echo $?; cat a.xmp
exiftool -artworkorobject='{AOTitle=x,AOTitle-de=y,AOCreator=[1,2],AODateCreated=2020:01:02}' a.xmp
echo $?; cat a.xmp
exiftool -artworkorobject+='{AOTitle=z}' a.xmp; echo $?; cat a.xmp

### xmp-copy-structures
exiftool -q -history='[{Action=a,When=2020:01:02 03:04:05},{action=b,Changed=/x}]' -creatorcity=Rom -title=x -title-de=y a.xmp
exiftool -tagsfromfile a.xmp b.xmp; echo $?; cat b.xmp
exiftool -tagsfromfile a.xmp -struct -xmp:all c.xmp; echo $?; cat c.xmp
exiftool -tagsfromfile a.xmp '-xmp-xmpMM:historyaction' '-xmp-dc:description<title' d.xmp; echo $?; cat d.xmp

### xmp-shorthand
exiftool -q -api compact=shorthand -title=x -format=y -rating=3 -creatorcity=Rom -history='[{Action=a,When=2020:01:02 03:04:05},{action=b,Changed=/x}]' \
 -regioninfo='{AppliedToDimensions={W=10,H=20,Unit=pixel},RegionList=[{Name=n,Type=Face,Description=1,Extensions={XMP-dc:Title=t,XMP-xmp:Rating=4}}]}' \
 a.xmp; echo $?; cat a.xmp
exiftool -s -G1 -struct -XMP:all a.xmp
exiftool -q -api compact=shorthand -format= -label=z a.xmp; echo $?; cat a.xmp

### xmp-compact
for c in NoPadding NoIndent NoNewline OneDesc AllSpace AllFormat All Shorthand,NoIndent 0 1 2 3 4 5; do
echo "== $c"; exiftool -api compact=$c -title=x -format=y -rating=3 -creatorcity=Rom -subject=1 -subject=2 -xmp-exif:fnumber=2 -o $c.xmp; cat $c.xmp; echo
cp $IMAGES/Writer.jpg $c.jpg; exiftool -q -overwrite_original -all= -api compact=$c -title=x -format=y -rating=3 -subject=1 $c.jpg; done

### xmp-fix-list-type
cat > a.xmp <<XMP
<x:xmpmeta xmlns:x='adobe:ns:meta/'>
<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
 <rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:xmp='http://ns.adobe.com/xap/1.0/'
  xmlns:MicrosoftPhoto='http://ns.microsoft.com/photo/1.0/'>
  <dc:creator><rdf:Bag><rdf:li>a</rdf:li><rdf:li>b</rdf:li></rdf:Bag></dc:creator>
  <dc:subject>only</dc:subject>
  <dc:title>text</dc:title>
  <dc:format><rdf:Alt><rdf:li xml:lang='de'>f</rdf:li></rdf:Alt></dc:format>
  <xmp:rating>2</xmp:rating>
  <dc:Description><rdf:Alt><rdf:li xml:lang='x-default'>d</rdf:li></rdf:Alt></dc:Description>
 </rdf:Description>
</rdf:RDF>
</x:xmpmeta>
XMP
cp a.xmp b.xmp; cp a.xmp c.xmp; cp a.xmp d.xmp
exiftool -creator=x -subject+=y -title-de=t -format=g -rating=5 -description=e a.xmp; echo $?; cat a.xmp
exiftool -v2 -creator+=x -subject-=only -title=t -format-=f -rating= -description-de=e b.xmp; echo $?; cat b.xmp
exiftool -m -creator+=x c.xmp; echo $?; exiftool -creator+=x d.xmp; echo $?

### xmp-fix-structure
cat > a.xmp <<XMP
<x:xmpmeta xmlns:x='adobe:ns:meta/'>
<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
 <rdf:Description rdf:about='' xmlns:xmpMM='http://ns.adobe.com/xap/1.0/mm/'
  xmlns:stEvt='http://ns.adobe.com/xap/1.0/sType/ResourceEvent#'>
  <xmpMM:History><rdf:Bag><rdf:li rdf:parseType='Resource'><stEvt:action>a</stEvt:action></rdf:li>
  <rdf:li rdf:parseType='Resource'><stEvt:action>b</stEvt:action><stEvt:When>2020-01-02</stEvt:When></rdf:li></rdf:Bag></xmpMM:History>
 </rdf:Description>
</rdf:RDF>
</x:xmpmeta>
XMP
cp a.xmp b.xmp; cp a.xmp c.xmp
exiftool -historyaction=x a.xmp; echo $?; cat a.xmp
exiftool -historywhen+=2021 b.xmp; echo $?; cat b.xmp
exiftool -history+='{action=z}' c.xmp; echo $?; cat c.xmp

### xmp-other-prefixes
cat > a.xmp <<XMP
<?xpacket begin='' id='W5M0MpCehiHzreSzNTczkc9d'?>
<x:xapmeta xmlns:x='adobe:ns:meta/' x:xaptk='XMP toolkit 2.8'>
<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#' xmlns:iX='http://ns.adobe.com/iX/1.0/'>
 <rdf:Description about='uuid:1' xmlns:pur='http://purl.org/dc/elements/1.1/' xmlns:xap='http://ns.adobe.com/xap/1.0/'
  xmlns:zz='http://example.com/zz/' xap:Label='old' zz:one='1'>
  <pur:title><rdf:Alt><rdf:li xml:lang='x-default'>t</rdf:li></rdf:Alt></pur:title>
  <zz:two zz:attr='q'>2</zz:two>
 </rdf:Description>
</rdf:RDF>
</x:xapmeta>
<?xpacket end='r'?>
XMP
cp a.xmp b.xmp
exiftool -title=x -label=y -subject=s -rating=1 a.xmp; echo $?; cat a.xmp
exiftool -xmp-zz:all= -v2 b.xmp | sort; exiftool -xmp:all= -title=x b.xmp; echo $?; cat b.xmp

### xmp-resources-and-types
cat > a.xmp <<XMP
<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#' xmlns:cc='http://creativecommons.org/ns#'
 xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:s='http://example.com/s/'>
 <rdf:Description rdf:about=''>
  <cc:license rdf:resource='http://a/b'/>
  <s:thing><rdf:Description><rdf:type rdf:resource='http://example.com/T'/><s:x>1</s:x></rdf:Description></s:thing>
  <dc:relation rdf:value='v' s:q='w'/>
  <dc:source rdf:parseType='Resource'><rdf:value>src</rdf:value><s:qual>y</s:qual></dc:source>
 </rdf:Description>
</rdf:RDF>
XMP
cp a.xmp b.xmp
exiftool -xmp-cc:license=http://c/d -title=x a.xmp; echo $?; cat a.xmp
exiftool '-xmp-cc:license=not a uri' -xmp-cc:morepermissions=http://x -source=new -relation+=r b.xmp; echo $?; cat b.xmp

### xmp-node-ids
cat > a.xmp <<XMP
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
 <rdf:Description rdf:about='' xmlns:xmpMM='http://ns.adobe.com/xap/1.0/mm/' xmlns:dc='http://purl.org/dc/elements/1.1/'>
  <xmpMM:DerivedFrom rdf:nodeID='n1'/><dc:format>f</dc:format></rdf:Description>
 <rdf:Description rdf:nodeID='n1' xmlns:stRef='http://ns.adobe.com/xap/1.0/sType/ResourceRef#'>
  <stRef:instanceID>i</stRef:instanceID><stRef:documentID>d</stRef:documentID></rdf:Description>
</rdf:RDF></x:xmpmeta>
XMP
exiftool -derivedfrominstanceid=x -title=y a.xmp; echo $?; cat a.xmp

### xmp-damaged
printf '<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">' > a.xmp
printf '<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:format>a</dc:format>' >> a.xmp
cp a.xmp b.xmp; exiftool -title=x a.xmp; echo $?; cat a.xmp
printf '<dc:format>b</dc:format></rdf:Description></rdf:RDF></x:xmpmeta>' >> b.xmp; cp b.xmp c.xmp
exiftool -title=x b.xmp; echo $?; exiftool -m -title=x c.xmp; echo $?; cat c.xmp
printf '<x:xmpmeta xmlns:x="adobe:ns:meta/"><a:b>c</a:b></x:xmpmeta>' > d.xmp; exiftool -title=x d.xmp; echo $?
: > e.xmp; exiftool -title=x e.xmp; echo $?; cat e.xmp
printf 'nothing' > f.xmp; exiftool -title=x f.xmp; echo $?

### xmp-duplicates
cat > a.xmp <<XMP
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
 <rdf:Description rdf:about='a' xmlns:dc='http://purl.org/dc/elements/1.1/'><dc:format>f</dc:format></rdf:Description>
 <rdf:Description rdf:about='b' xmlns:dc='http://purl.org/dc/elements/1.1/'><dc:source>s</dc:source></rdf:Description>
</rdf:RDF></x:xmpmeta>
XMP
cp a.xmp b.xmp; exiftool -title=x a.xmp; echo $?; exiftool -m -title=x a.xmp; echo $?; cat a.xmp

### xmp-unknown-namespace
cat > a.xmp <<XMP
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
 <rdf:Description rdf:about='a' xmlns:dc='http://purl.org/dc/elements/1.1/'><dc:format>f</dc:format><no:such>1</no:such></rdf:Description>
</rdf:RDF></x:xmpmeta>
XMP
exiftool -title=x a.xmp; echo $?; cat a.xmp

### xmp-shift-dates
exiftool -q -createdate='2020:01:31 03:04:05' -datecreated=2020:01:31 -gpsaltitude=10 -xmp:rating=3 a.xmp
exiftool -createdate+='0:1:0 1:0:0' -datecreated-=1 -xmp:rating+=1 -v2 a.xmp; echo $?; cat a.xmp
exiftool -alldates+=1 -xmp:all a.xmp; echo $?; exiftool -createdate-='2020:01:01 00:00:00' -createdate=2000 a.xmp; echo $?; cat a.xmp

### xmp-create-and-edit-only
exiftool -q -title=a a.xmp
exiftool -wm w -title=b -format=c a.xmp; echo $?; exiftool -wm c -title=d -label=e a.xmp; echo $?; cat a.xmp
exiftool -wm cg -subject=1 -title-de=f -creatorcity=x a.xmp; echo $?; cat a.xmp
exiftool -wm wc -history='{action=a}' -creatorcontactinfo='{CiAdrCity=Oslo}' a.xmp; echo $?; cat a.xmp

### xmp-block
exiftool -q -title=a a.xmp; cp $IMAGES/Writer.jpg a.jpg; exiftool '-xmp<=a.xmp' a.jpg; echo $?; exiftool -G1 -s -XMP:all a.jpg
exiftool -xmp -b a.jpg; echo; exiftool '-xmp<=nosuch' b.xmp; printf '<x:xmpmeta>' > c.xmp; exiftool '-xmp<=c.xmp' a.jpg; echo $?
exiftool '-xmp<=a.xmp' -v2 c.xmp; echo $?; cat c.xmp; exiftool -xmp= a.jpg; echo $?; exiftool -G1 -s -XMP:all a.jpg
exiftool -q -title=b a.xmp; exiftool -tagsfromfile a.xmp -xmp a.jpg; echo $?; exiftool -G1 -s -XMP:all a.jpg

### xmp-force-write
cp $IMAGES/XMP.xmp a.xmp; exiftool -forcewrite=xmp a.xmp; echo $?; cat a.xmp
cp $IMAGES/XMP5.xmp b.xmp; exiftool -forcewrite=xmp b.xmp; echo $?; cat b.xmp
cp $IMAGES/XMP.jpg c.jpg; exiftool -forcewrite=xmp c.jpg; echo $?; exiftool -xmp -b c.jpg

### xmp-exiftool-xml
exiftool -X $IMAGES/Writer.jpg > a.xml; exiftool -title=x -IFD0:make=y a.xml; echo $?
mv a.xml a.xmp; exiftool -title=x a.xmp; echo $?; head -30 a.xmp; exiftool -IFD0:all= -v2 a.xmp; echo $?; cat a.xmp

### xmp-extended
perl -e 'print "x" x 40000' > big.txt; perl -e 'print "y" x 50000' > big2.txt; cp $IMAGES/Writer.jpg a.jpg
exiftool '-xmp:description<=big.txt' '-xmp-dc:source<=big2.txt' -xmp:title=t -rating=2 -v2 a.jpg; echo $?
exiftool -a -G1 -s -XMP:all a.jpg | cut -c1-150; exiftool -v3 a.jpg | grep -v 'File[A-Za-z]*Date' | cut -c1-150
exiftool -title=u a.jpg; echo $?; exiftool -a -G1 -s -XMP:all a.jpg | cut -c1-150
exiftool -source= a.jpg; echo $?; exiftool -a -G1 -s -XMP:all a.jpg | cut -c1-150
cp $IMAGES/ExtendedXMP.jpg b.jpg; exiftool -title=x -api compact=shorthand b.jpg; echo $?

### xmp-many-files
for f in XMP.xmp XMP2.xmp XMP3.xmp XMP4.xmp XMP5.xmp XMP6.xmp XMP7.xmp XMP8.xmp XMP9.xmp PLUS.xmp XMP.jpg XMP.svg XMP.inx; do
cp $IMAGES/$f $f; echo "== $f"; exiftool -xmp:title=new -xmp:subject+=item -xmp:label= $f; echo $?; done

### xmp-special-characters
exiftool -title="a & b <c> \"d\" 'e' ü € 	tab" -format='&amp;' -rating=1 a.xmp; echo $?; cat a.xmp
exiftool -E -title='&lt;&#x20ac;&eacute;' -ex -label='&lt;&amp;&#65;' a.xmp; echo $?; cat a.xmp
printf 'a\001b\377c\r\nd' > t.txt; exiftool '-title<=t.txt' '-label<=t.txt' a.xmp; echo $?; cat a.xmp
exiftool -charset latin -title="$(printf 'd\344')" a.xmp; echo $?; cat a.xmp

### xmp-utf16
exiftool -q -title=ü -format=f b.xmp
perl -MEncode -0777 -pe '$_=encode("UTF-16",decode("UTF-8",$_))' b.xmp > a.xmp; exiftool -s -xmp:all a.xmp
exiftool -format=g a.xmp; echo $?; cat a.xmp
perl -MEncode -0777 -pe '$_=encode("UTF-32LE",decode("UTF-8",$_))' b.xmp > c.xmp; exiftool -s -xmp:all c.xmp
exiftool -format=g c.xmp; echo $?; cat c.xmp

### xmp-options
exiftool -q -title=a -subject=1 a.xmp
exiftool -overwrite_original -P -m -subject+=2 -if '$title eq "a"' a.xmp; echo $?
exiftool -nop -title=x -title=y -subject=, -sep , a.xmp; echo $?; cat a.xmp
exiftool -title-=y -v3 a.xmp; echo $?; exiftool -api xmpautoconv=0 -title=t a.xmp; echo $?
exiftool -api strictxmp=1 -title=t2 a.xmp; echo $?; exiftool -n -xmp-tiff:orientation=6 -xmp-tiff:orientation#=3 a.xmp; echo $?; cat a.xmp

### xmp-list-without-property
cat > a.xmp <<EOF
<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>
<rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/'>
<rdf:Alt><rdf:Seq><rdf:li>me</rdf:li></rdf:Seq></rdf:Alt><dc:format>f</dc:format></rdf:Description></rdf:RDF></x:xmpmeta>
EOF
cp a.xmp b.xmp; exiftool -all= -xmp-dc:source=x a.xmp; echo $?; cat a.xmp
exiftool -xmp-dc:source=x -xmp-dc:format= b.xmp; echo $?; cat b.xmp

### xmp-names-of-related-tags
exiftool -v2 -tagsfromfile $IMAGES/XMP.xmp -Flash -o a.xmp | grep -v 'File[A-Za-z]*Date'; exiftool -s -XMP:all a.xmp
exiftool -use MWG -v3 -tagsfromfile $IMAGES/IPTC.jpg -all:all -o b.xmp | grep 'WriteAlso\|^+'

### xmp-related-tags-of-text
# (Perl warns only once that a value isn't a number, so only the first of the related tags isn't written)
exiftool -n -v3 -Flash=x a.xmp; echo $?; cat a.xmp
exiftool -v3 -Composite:Flash-= a.xmp; echo $?
exiftool -v2 '-Flash-={Mode=1.5}' a.xmp; echo $?; cat a.xmp

### xmp-structures-by-several-values
# (the fields of the previous values are compared with the following ones if the structure isn't in a list)
exiftool -q -CreatorContactInfo='{CiAdrCity=x}' a.xmp
exiftool '-CreatorContactInfo-={CiAdrCity=a}' '-CreatorContactInfo-={CiAdrCtry=b}' a.xmp; echo $?
exiftool '-CreatorContactInfo-={CiAdrCity=a}' '-CreatorContactInfo-={CiAdrCtry=x}' a.xmp; echo $?; cat a.xmp

### xmp-field-without-structure
# (the path of a structure field that was written before is used for a flattened tag that is created later)
exiftool -q '-LocationShown={CountryName=b}' b.xmp -execute -LocationCreatedCountryName+=a a.xmp \
  -execute -LocationCreatedCountryName-=b a.xmp -execute -LocationCreatedCountryName-=a a.xmp -execute -s a.xmp -XMP:all; cat a.xmp

### xmp-after-a-file-that-is-not-xmp
# (after this, ExifTool doesn't find the XMP of the next file that is read)
cp "$IMAGES/XMP.jpg" a.jpg; exiftool -o a.xmp a.jpg
echo hello > text.xmp; printf '<svg></svg>' > svg.xmp; printf '<?xml version="1.0"?><foo>x</foo>' > xml.xmp
for f in text svg xml; do
  exiftool -if '$filename =~ /^(text|svg|xml)/ or $xmp:creator' -XMP:Title=x -overwrite_original $f.xmp a.jpg a.xmp; echo $?
  exiftool -v -if 1 -XMP:Title=x -overwrite_original $f.xmp a.jpg a.xmp | grep -v 'File[A-Za-z]*Date'
  exiftool -XMP:Title=y -p '$filename: $xmp:creator' -overwrite_original $f.xmp a.jpg a.xmp
done

### tag-names-with-other-parts-of-expressions
# (ExifTool only replaces the wildcards of a name and uses the rest as it is)
for tag in 'N.*igest' 'native(digest)*' '\w*digest' 'n.?ivedigest' 'titl[e]*' 'nati{*' '*:N.*igest' 'XMP-*:t.tle*' 't.tle-de*'; do
  exiftool -m "-$tag=x" -o a.xmp; exiftool -s -G1 -a -XMP:all a.xmp; rm -f a.xmp
  exiftool -m -Title=1 -NativeDigest=2 -o b.xmp; exiftool -m -TagsFromFile b.xmp "-XMP:$tag" "-Source<$tag" -o a.xmp
  exiftool -s -G1 -a -XMP:all a.xmp; exiftool -s -G1 -XMP:all "--$tag" b.xmp; exiftool -s "-$tag" b.xmp; rm -f a.xmp b.xmp
done

### xmp-fields-with-other-parts-of-expressions
# (possible only for the names in JSON format)
for name in 'Ci.*City' 'CiAdr(City|Ctry)' 'ciadrcity#' 'x|CiAdrCity' '^CiAdrCity' 'a{' '\\x43iAdrCity' 'é' '.*' 'ciadrcity#\n' 'stuff'; do
  printf '[{"SourceFile":"*","CreatorContactInfo":{"%s":"x"},"RegionInfo":{"RegionList":[{"Name":"n","Extensions":{"%s":"y"}}]}}]' "$name" "$name" > a.json
  exiftool -m -j=a.json -o a.xmp; exiftool -struct -j -XMP:all a.xmp; rm -f a.xmp
  exiftool -m -api StructFormat=JSON "-CreatorContactInfo={\"$name\":\"z\"}" -o a.xmp; exiftool -struct -j -XMP:all a.xmp; rm -f a.xmp
done

### write-xmp-of-all-kinds
# Files in all encodings, with comments before the XMP, other namespace prefixes, unusual or damaged parts.
perl $TOOLS/formats.pl $CORPUS d xmp_
exiftool -XMP-dc:Title=x -XMP-dc:Subject+=y -XMP-tiff:Model=z -ext '*' -o o/ d
exiftool -a -G1 -s -XMP:all -ext '*' o
exiftool -XMP-xmp:Rating=1 -XMP-dc:all= -api Compact=All,NoPadding -ext xmp -ext jpg -ext nxd -o p/ d
exiftool -api Struct=1 -a -G1 -s -XMP:all p
rm -r d

### xmp-structures-in-json-format
# (escaped quotes, base64, numbers, true and false, null, and mistakes)
j() { exiftool -api StructFormat=JSON "$@" -o j.xmp; echo $?; exiftool -struct -a -G1 -s -XMP:all j.xmp; rm -f j.xmp; }
j -XMP:RegionInfo='{"AppliedToDimensions":{"W":4000,"H":1.5e3,"Unit":"pi\"x\\\"el"},"RegionList":[{"Name":"base64:TsOkbWU=","Area":{"X":.5,"Y":-0.25}},{"Name":true,"Type":false,"Description":null}]}'
j -XMP:RegionInfo='{"RegionList":[{"Name":"a\nb\tc\u00e4\/d","Type":none,"Area":5}]}'
j -XMP:RegionInfo='{"RegionList":[{"Name":"no end'
j -XMP:RegionInfo='{"RegionList":{"Name":"one"}}'
j -XMP:RegionInfo='{"RegionList":[["Name"],"x"]}'
j -XMP:RegionInfo='{"RegionList":["", " ", {}]}'
j -XMP:RegionInfo='{"RegionList":[""], "AppliedToDimensions":"5"}'
j -XMP:RegionInfo='{"regionlist":[{"NAME":"a","name":"b"}]}'
j -XMP:RegionInfo='{"RegionList":"","AppliedToDimensions":[{"W":1}]}'
j -XMP:RegionInfo='{"RegionList":[[{"Name":"a"}]]}'
j -XMP:RegionInfo='{Name=1'
j -XMP:RegionInfo='{"a b":1,,}'
j -XMP:RegionInfo='{=}'
j -XMP:RegionInfo='{W=5
,}'
# types of values
j -XMP-exif:ExifImageWidth=0x10 -XMP-exif:ExifImageHeight=+7 -XMP-tiff:Orientation=1.5
j -n -XMP-xmpRights:Marked=true -XMP-xmpDM:good=yes -XMP-photoshop:Urgency=0x
j -XMP-xmpRights:Marked=0 -XMP-xmpDM:good=FALSE -XMP-crs:HasCrop=no

### xmp-of-spherical-videos
# (metadata of spherical videos, which is XMP without a packet)
cp $IMAGES/QuickTime.mov a.mov
exiftool -XMP-GSpherical:Spherical=true -XMP-GSpherical:Stitched=true -XMP-GSpherical:StitchingSoftware="A & B" a.mov
exiftool -a -G1 -s -XMP-GSpherical:all a.mov
exiftool -b -SphericalVideoXML a.mov
exiftool -XMP-GSpherical:Stitched=false -XMP-GSpherical:SourceCount=3 -XMP-GSpherical:StitchingSoftware= a.mov
exiftool -b -SphericalVideoXML a.mov
exiftool -v3 -XMP-GSpherical:SourceCount=4 a.mov | grep -v 'File[A-Za-z]*Date'
exiftool -a -G1 -s -XMP:all -SphericalVideoXML a.mov
exiftool -XMP-GSpherical:all= a.mov
exiftool -a -G1 -s -XMP:all -SphericalVideoXML a.mov

### xmp-too-long-for-a-segment
# (XMP that is too long for one segment)
for c in Shorthand AllSpace OneDesc NoNewline NoIndent All Shorthand,NoPadding,OneDesc NoSuch; do
    cp $IMAGES/Writer.jpg b.jpg
    exiftool -api Compact=$c -XMP-dc:Title="$(printf '%040000d' 1)" -XMP-dc:Description="$(printf '%040000d' 2)" -XMP-xmp:Rating=3 -XMP-dc:Format=f -XMP-dc:Subject=a -XMP-dc:Subject=b b.jpg
    exiftool -v3 -XMP:all b.jpg | grep -A3 'APP1.*XMP\|HasExt' | cut -c1-120
    exiftool -b -XMP b.jpg | sed 's/0\{99,\}/ZEROS/g'
done

### xmp-values-where-structures-should-be
# (values where a structure or list should be, and duplicates)
x() { printf '%s' "<?xpacket begin='' id='W5M0MpCehiHzreSzNTczkc9d'?><x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:xmpMM='http://ns.adobe.com/xap/1.0/mm/' xmlns:stRef='http://ns.adobe.com/xap/1.0/sType/ResourceRef#' xmlns:stEvt='http://ns.adobe.com/xap/1.0/sType/ResourceEvent#' xmlns:Iptc4xmpExt='http://iptc.org/std/Iptc4xmpExt/2008-02-29/'>$1</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end='w'?>" > $2; }
r() { exiftool "$@" -o y.xmp x.xmp; echo $?; cat y.xmp; echo; rm -f y.xmp; }
x '<xmpMM:DerivedFrom>text</xmpMM:DerivedFrom><xmpMM:History>text</xmpMM:History><xmpMM:Ingredients><rdf:Bag><rdf:li>text</rdf:li></rdf:Bag></xmpMM:Ingredients><dc:subject>one</dc:subject><dc:title>t</dc:title>' x.xmp
r -XMP-xmpMM:DerivedFromDocumentID=1
r -m -XMP-xmpMM:DerivedFromDocumentID=1
r -XMP-xmpMM:DerivedFrom='{DocumentID=1}'
r -XMP-xmpMM:History+='{Action=a}'
r -m -XMP-xmpMM:History+='{Action=a}'
r -XMP-xmpMM:Ingredients+='{DocumentID=a}'
r -m -XMP-xmpMM:Ingredients+='{DocumentID=a}'
r -XMP-xmpMM:HistoryAction=a
r -XMP-xmpMM:IngredientsDocumentID=5
r -XMP-xmpMM:Ingredients-='{DocumentID=a}'
r -XMP-dc:Subject+=two -XMP-dc:Title-de=u
x '<xmpMM:DerivedFrom/><xmpMM:History><rdf:Seq><rdf:li/><rdf:li rdf:parseType="Resource"><stEvt:action>a</stEvt:action><stEvt:when>2020</stEvt:when></rdf:li></rdf:Seq></xmpMM:History><Iptc4xmpExt:ArtworkOrObject><rdf:Bag><rdf:li rdf:parseType="Resource"><Iptc4xmpExt:AOTitle><rdf:Alt><rdf:li xml:lang="x-default">a</rdf:li><rdf:li xml:lang="de">b</rdf:li></rdf:Alt></Iptc4xmpExt:AOTitle><Iptc4xmpExt:AOCreator><rdf:Seq><rdf:li>c</rdf:li><rdf:li>d</rdf:li></rdf:Seq></Iptc4xmpExt:AOCreator></rdf:li><rdf:li rdf:parseType="Resource"><Iptc4xmpExt:AOTitle><rdf:Alt><rdf:li xml:lang="x-default">a</rdf:li></rdf:Alt></Iptc4xmpExt:AOTitle></rdf:li></rdf:Bag></Iptc4xmpExt:ArtworkOrObject>' x.xmp
r -XMP-xmpMM:DerivedFromDocumentID=1
r -XMP-xmpMM:History+='{Action=b}' -XMP-xmpMM:History-='{Action=a}'
r -XMP-xmpMM:HistoryAction=c -XMP-xmpMM:HistoryAction=d -XMP-xmpMM:HistoryAction=e
r -XMP-xmpMM:HistoryAction-=a -XMP-xmpMM:HistoryAction+=f
r -XMP-xmpMM:HistoryAction+=f -XMP-xmpMM:HistoryAction+=g
r -v3 -XMP-iptcExt:ArtworkOrObject-='{AOTitle-de=b}'
r -XMP-iptcExt:ArtworkOrObject-='{AOTitle-de=a}'
r -XMP-iptcExt:ArtworkOrObject-='{AOTitle=a}' -XMP-iptcExt:ArtworkOrObject='{AOTitle-fr=g}'
r -XMP-iptcExt:ArtworkOrObject-='{AOTitle=a,AOCreator=[d,c]}'
r -XMP-iptcExt:ArtworkOrObject-='{AOTitle=a,AOCreator=[e,c]}'
r -XMP-iptcExt:ArtworkTitle=n -XMP-iptcExt:ArtworkCreator=o
r -XMP-iptcExt:ArtworkTitle-de=n -XMP-iptcExt:ArtworkCreator-=c

### xmp-default-language-is-added
# (it comes first, so that others have to move)
x() { printf '%s' "<?xpacket begin='' id='W5M0MpCehiHzreSzNTczkc9d'?><x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:zz='http://zz.org/'>$1</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end='w'?>" > $2; }
r() { exiftool "$@" -o y.xmp x.xmp; echo $?; cat y.xmp; echo; rm -f y.xmp; }
x '<dc:title><rdf:Alt><rdf:li xml:lang="de">d</rdf:li><rdf:li xml:lang="fr">f</rdf:li></rdf:Alt></dc:title><zz:t><rdf:Alt><rdf:li xml:lang="de">z</rdf:li><rdf:li xml:lang="fr">y</rdf:li></rdf:Alt></zz:t><zz:u><rdf:Bag><rdf:li><rdf:Alt><rdf:li xml:lang="de">z</rdf:li><rdf:li xml:lang="fr">y</rdf:li></rdf:Alt></rdf:li></rdf:Bag></zz:u><zz:v><rdf:Bag><rdf:li xml:lang="de">z</rdf:li><rdf:li>y</rdf:li></rdf:Bag></zz:v>' x.xmp
r -XMP-dc:Title-x-default=new
r -XMP-dc:Title-x-default+=new
r -XMP-dc:Title-x-default=new -XMP-dc:Title-it=i
r -XMP-dc:Title=new
r -XMP-dc:Title+=new
r -XMP-dc:Title-de-=d -XMP-dc:Title-de=e
r -XMP-dc:Title-de-=d -XMP-dc:Title-x-default=e
for a in "" -struct "-struct -j" "-struct -X" "-struct -api StructFormat=JSON"; do exiftool -a -G1 $a -XMP:all x.xmp; done

### xmp-missing-values-in-json
cat > n.json <<'EOF'
[{"SourceFile":"*","XMP:RegionInfo":{"RegionList":[null,{"Name":null}],"AppliedToDimensions":null},"XMP-dc:Subject":[null,"x"],"XMP-dc:Title":null}]
EOF
for f in 0 1 JSON JSONQ; do exiftool -j=n.json -v3 -api StructFormat=$f -o y.xmp; cat y.xmp; rm -f y.xmp; exiftool -j=n.json -api StructFormat=$f -api MissingTagValue=null -o y.xmp; cat y.xmp; rm -f y.xmp; done
