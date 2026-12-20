# Plots of tag values in SVG format.

### files
exiftool -plot -iso -fnumber -exposuretime# $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Sony.jpg $IMAGES/Olympus.jpg
exiftool -plot -iso $IMAGES/Canon.jpg

### types
for i in type=scatter type=hist type=hist,multi multi=2 multi=2,type=scatter multi=2-2,type=line type=x type= split; do
  exiftool -plot -api plot="$i" -iso -fnumber -focallength# $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Sony.jpg $IMAGES/Olympus.jpg
done

### styles
for i in line marker line+marker point fill marker+fill line+fill bad; do
  exiftool -plot -api plot="style=$i" -iso -fnumber $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Sony.jpg
  exiftool -plot -api plot="style=$i,type=h" -iso $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Sony.jpg
done

### settings
for i in 'size=400x300,margin=10 20 30 40' 'size=50x50' 'legend=-100x20,txtpad=0,linespacing=12' 'cols=blue/none/#ff0000,marks=s-f/t--red/c-f-green-80,style=l+m' \
  'stroke=2,grid=none,text=blue,bkg=white' 'title=a & b,xlabel=&#65;<,ylabel="y"' 'title=,xlabel=x' 'nbins=5,type=h' 'nbins=0,type=h' 'xmin=0,xmax=2,ymin=-10,ymax=1000' 'type=s,xmin=50' 'marks=foo,style=m' 'foo=1,Title=T'; do
  exiftool -plot -api plot="$i" -iso -fnumber $IMAGES/Canon.jpg $IMAGES/Nikon.jpg $IMAGES/Sony.jpg
done

### lists
printf '{"A":[1,2,3,4,5,6],"B":"5 4 3 2 1 0","C":"1,2,x,4","D":-1.5e3,"E":"3 mm","F":true}\n' > a.json
printf '{"A":[3,4,5],"B":"9 8 7","D":2,"G":7}\n' > b.json
for i in '' split split=2 split=3,type=s type=h type=h,split type=h,split,multi=2 type=s split,multi=3-2-1; do
  exiftool -plot -api plot="$i" -json:all a.json b.json
done
exiftool -plot -a -A -B -D a.json b.json
exiftool -plot -nosuch a.json; echo $?
exiftool -plot -F a.json; echo $?

### many
printf '{' > a.json; i=0; while [ $i -lt 26 ]; do printf '"T%d":%d,' $i $((i * i % 17)); i=$((i + 1)); done >> a.json; printf '"Z":1}\n' >> a.json
exiftool -plot -json:all a.json a.json
exiftool -plot -api plot=type=s,style=m -json:all a.json a.json
exiftool -plot -api plot=type=h -json:all a.json a.json
exiftool -plot -api plot=type=h,multi=6 -json:all a.json a.json

### embedded
exiftool -plot -ee -gpslatitude# -gpslongitude# $IMAGES/Garmin.fit
exiftool -plot -ee -api plot=type=scatter -gpslongitude# -gpslatitude# $IMAGES/Garmin.fit
exiftool -plot -gpslatitude# -gpslongitude# $IMAGES/Garmin.fit
exiftool -plot -ee -a -gpsaltitude# -gpsspeed# $IMAGES/Garmin.fit $IMAGES/Garmin.fit

### output-file
exiftool -plot -W a.svg -iso $IMAGES/Canon.jpg $IMAGES/Nikon.jpg; echo $?
exiftool -plot -w svg -iso $IMAGES/Canon.jpg; echo $?
exiftool -q -plot -iso $IMAGES/Canon.jpg $IMAGES/Nikon.jpg | head -5
