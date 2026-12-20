# Configuration files that call functions of ExifTool which aren't part of its documented interface, as people do
# in longer programs. The files are in tools/testing/configs, and print what each call returns.

### data
cp $TOOLS/configs/* $IMAGES/Canon.jpg $IMAGES/AFCP.jpg $IMAGES/PhotoMechanic.jpg .
exiftool -config internal_data.config -ver; echo $?

### files
cp $TOOLS/configs/* $IMAGES/Canon.jpg $IMAGES/AFCP.jpg $IMAGES/PhotoMechanic.jpg .
exiftool -config internal_files.config -ver; echo $?

### write
cp $TOOLS/configs/* $IMAGES/Canon.jpg $IMAGES/AFCP.jpg $IMAGES/PhotoMechanic.jpg .
exiftool -config internal_write.config -ver; echo $?

### random-access
cp $TOOLS/configs/* $IMAGES/Canon.jpg $IMAGES/AFCP.jpg $IMAGES/PhotoMechanic.jpg .
exiftool -config random_access.config -ver; echo $?

### packages
cp $TOOLS/configs/* .
exiftool -config packages.config -ver; echo $?

### loaded
cp $TOOLS/configs/* .
exiftool -config loaded.config -ver; echo $?

### isa-can
cp $TOOLS/configs/* .
exiftool -config isa_can.config -ver; echo $?

### verbose-handle
cp $TOOLS/configs/* $IMAGES/Canon.jpg .
exiftool -config verbose_handle.config -ver; echo $?
