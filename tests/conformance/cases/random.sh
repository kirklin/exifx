# Audio and video files with a valid structure and random parts and values, which reach most lines of
# the code for these formats. `cargo xtask random` compares more of them, tag by tag.

### random-aiff
perl $TOOLS/random.pl d aiff 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-ape
perl $TOOLS/random.pl d ape 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-asf
perl $TOOLS/random.pl d asf 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-audible
perl $TOOLS/random.pl d audible 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-audio
perl $TOOLS/random.pl d audio 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-avi
perl $TOOLS/random.pl d avi 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-dsf
perl $TOOLS/random.pl d dsf 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-dv
perl $TOOLS/random.pl d dv 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-flac
perl $TOOLS/random.pl d flac 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-flv
# (lists in lists are shown with their random addresses)
perl $TOOLS/random.pl d flv 25
exiftool -a -G1 -s -ee3 -U --system:all d/* | sed 's/(0x[0-9a-f]*)//g'
exiftool -v3 d/* | grep -av 'File.*Date =' | sed 's/(0x[0-9a-f]*)//g'
rm -r d

### random-gopro
# (none of these files has a scale factor of 0, which stops ExifTool)
perl $TOOLS/random.pl d gopro 25 17
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-heic
# (the order of warnings about values is random with -v3)
perl $TOOLS/random.pl d heic 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date =\|^  Warning = '
rm -r d

### random-jp2
perl $TOOLS/random.pl d jp2 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-jxl
perl $TOOLS/random.pl d jxl 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-m2ts
perl $TOOLS/random.pl d m2ts 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
# (the order of two warnings is random)
exiftool -v3 d/* | grep -av 'File.*Date =' > d.txt; grep -av ' Warning = ' d.txt; grep -a ' Warning = ' d.txt | sort; rm d.txt
rm -r d

### random-m4p
# (the order of warnings about values is random with -v3)
perl $TOOLS/random.pl d m4p 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date =\|^  Warning = '
rm -r d

### random-mkv
perl $TOOLS/random.pl d mkv 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-mov
# (the order of warnings about values is random with -v3)
perl $TOOLS/random.pl d mov 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date =\|^  Warning = '
rm -r d

### random-mp3
perl $TOOLS/random.pl d mp3 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-mpeg
perl $TOOLS/random.pl d mpeg 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-mxf
perl $TOOLS/random.pl d mxf 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-ogg
perl $TOOLS/random.pl d ogg 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-real
perl $TOOLS/random.pl d real 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-swf
perl $TOOLS/random.pl d swf 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-wav
perl $TOOLS/random.pl d wav 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-webp
perl $TOOLS/random.pl d webp 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-freegps
perl $TOOLS/random.pl d freegps 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-samples
perl $TOOLS/random.pl d samples 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-camera
perl $TOOLS/random.pl d camera 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-marl
perl $TOOLS/random.pl d marl 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d

### random-kandao
# (the order of the warnings for values is random in the output of -v3)
perl $TOOLS/random.pl d kandao 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date =\|Warning = ValueConv'
rm -r d

### random-phone
perl $TOOLS/random.pl d phone 25
exiftool -a -G1 -s -ee3 -U --system:all d/*
exiftool -v3 d/* | grep -av 'File.*Date ='
rm -r d
