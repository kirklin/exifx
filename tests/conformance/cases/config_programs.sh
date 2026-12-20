# Configuration files that call functions of ExifTool which aren't part of its documented interface, as people do
# in longer programs. The files are in tools/testing/configs, and print what each call returns.
# (Name each file, because the results of ExifTool are only renewed if one of these has changed.)

### data
cp $TOOLS/configs/show.pl $TOOLS/configs/internal_data.config .
exiftool -config internal_data.config -ver; echo $?

### files
cp $TOOLS/configs/show.pl $TOOLS/configs/internal_files.config $IMAGES/Canon.jpg $IMAGES/AFCP.jpg $IMAGES/PhotoMechanic.jpg .
exiftool -config internal_files.config -ver; echo $?

### write
cp $TOOLS/configs/show.pl $TOOLS/configs/internal_write.config $IMAGES/Canon.jpg .
exiftool -config internal_write.config -ver; echo $?

### random-access
cp $TOOLS/configs/show.pl $TOOLS/configs/random_access.config $IMAGES/Canon.jpg .
exiftool -config random_access.config -ver; echo $?

### packages
cp $TOOLS/configs/packages.config .
exiftool -config packages.config -ver; echo $?

### loaded
cp $TOOLS/configs/loaded.config .
exiftool -config loaded.config -ver; echo $?

### isa-can
cp $TOOLS/configs/show.pl $TOOLS/configs/isa_can.config .
exiftool -config isa_can.config -ver; echo $?

### verbose-handle
cp $TOOLS/configs/verbose_handle.config .
exiftool -config verbose_handle.config -ver; echo $?

### env
cp $TOOLS/configs/env.config .
exiftool -config env.config -ver; echo $?
